//! A pack stores references, not copies. Claims only exist for destinations
//! originally created by a pack; pre-existing user installations never get one.
use crate::{Request, inventory::Snapshot, storage::*};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashSet, fs, path::Path, time::UNIX_EPOCH};

#[derive(Debug, Serialize)]
pub struct Pack {
    pub name: String,
    pub skills: Vec<String>,
    pub agents: Vec<String>,
    pub claims: usize,
}
pub fn list(db: &Connection) -> Result<Vec<Pack>> {
    let mut q=db.prepare("SELECT name,skills,agents,(SELECT COUNT(*) FROM pack_claims c WHERE c.pack=p.name) FROM skill_packs p ORDER BY name COLLATE NOCASE")?;
    let mut rows = q.query([])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        out.push(Pack {
            name: row.get(0)?,
            skills: serde_json::from_str(&row.get::<_, String>(1)?)?,
            agents: serde_json::from_str(&row.get::<_, String>(2)?)?,
            claims: row.get(3)?,
        });
    }
    Ok(out)
}
pub fn change(st: &Store, snap: &Snapshot, r: &Request) -> Result<Value> {
    let _guard = guard(st)?;
    let name = r.source.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control),
        "请输入 1～64 字的组合包名称"
    );
    let db = &st.state;
    let current = list(db)?.into_iter().find(|p| p.name == name);
    if let Some(p) = &current {
        ensure!(p.claims == 0, "请先撤回此组合包新增的部署");
    }
    if r.op == "pack-delete" {
        ensure!(
            db.execute("DELETE FROM skill_packs WHERE name=?", [name])? == 1,
            "没有找到组合包"
        );
    } else {
        ensure!(
            current.is_some() == (r.scope == "edit"),
            "组合包已存在或已被删除，请刷新"
        );
        let mut keys = vec![];
        let mut agents = vec![];
        for key in &r.keys {
            let s = snap.find(key)?;
            ensure!(s.managed, "只能保存中央库里的技能");
            if !keys.contains(&s.key) {
                keys.push(s.key.clone())
            }
        }
        for id in &r.agents {
            let a = st.agent(id)?;
            ensure!(a.writable() && a.detected, "{} 不是可部署的应用", a.name);
            if !agents.contains(id) {
                agents.push(id.clone())
            }
        }
        ensure!(
            !keys.is_empty() && !agents.is_empty(),
            "至少选择一个技能和一个 Agent"
        );
        db.execute(
            "INSERT OR REPLACE INTO skill_packs VALUES(?,?,?)",
            params![
                name,
                serde_json::to_string(&keys)?,
                serde_json::to_string(&agents)?
            ],
        )?;
    }
    Ok(json!({"ok":true}))
}
pub fn guard(st: &Store) -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(st.base.join("changes.lock"))?;
    f.try_lock().context("另一个管理操作正在执行")?;
    Ok(f)
}
pub fn identity(path: &Path) -> Result<String> {
    let md = fs::symlink_metadata(path)?;
    let created = md
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|t| t.as_nanos());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{}:{}:{created:?}", md.dev(), md.ino()))
    }
    #[cfg(not(unix))]
    {
        Ok(created.context("无法确认部署的创建时间")?.to_string())
    }
}
pub fn deployed(db: &Connection, path: &Path, meta: &fs::Metadata) -> Result<(i64, bool)> {
    let recorded = db
        .query_row(
            "SELECT identity,deployed FROM placement_events WHERE path=?",
            [norm(path)],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    if let Some((id, time)) = recorded
        && identity(path).ok() == Some(id)
    {
        return Ok((time, false));
    }
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_secs() as i64);
    Ok((created, created > 0))
}
// Called within the same ATTACH transaction as the CCS flag + relation.
pub fn record(
    tx: &Connection,
    dst: &Path,
    skill: &str,
    agent: &str,
    op: &str,
    pack: &str,
) -> Result<()> {
    let path = norm(dst);
    if op == "sync" {
        let id = identity(dst)?;
        tx.execute(
            "UPDATE loom.placement_events SET identity=? WHERE path=?",
            params![id, path],
        )?;
        tx.execute(
            "UPDATE loom.pack_claims SET identity=? WHERE path=?",
            params![id, path],
        )?;
        return Ok(());
    }
    tx.execute("DELETE FROM loom.pack_claims WHERE path=?", [&path])?;
    tx.execute("DELETE FROM loom.placement_events WHERE path=?", [&path])?;
    if !matches!(op, "disable" | "register") {
        let id = identity(dst)?;
        tx.execute(
            "INSERT INTO loom.placement_events VALUES(?,?,?)",
            params![path, id, now()],
        )?;
        if !pack.is_empty() {
            tx.execute(
                "INSERT INTO loom.pack_claims VALUES(?,?,?,?,?)",
                params![pack, skill, agent, path, id],
            )?;
        }
    }
    Ok(())
}
pub fn holders(db: &Connection, skill: &str, agent: &str, dst: &Path) -> Result<HashSet<String>> {
    let Some(id) = identity(dst).ok() else {
        return Ok(HashSet::new());
    };
    let mut stmt = db.prepare(
        "SELECT pack FROM pack_claims WHERE skill=? AND agent=? AND path=? AND identity=?",
    )?;
    Ok(stmt
        .query_map(params![skill, agent, norm(dst), id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn claimed(db: &Connection, pack: &str, skill: &str, agent: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pack_claims WHERE pack=? AND skill=? AND agent=?)",
        params![pack, skill, agent],
        |r| r.get(0),
    )?)
}
pub fn reference(
    db: &Connection,
    pack: &str,
    skill: &str,
    agent: &str,
    dst: &Path,
    share: bool,
) -> Result<Value> {
    if share {
        let id = identity(dst)?;
        let path = norm(dst);
        ensure!(db.execute("INSERT OR IGNORE INTO pack_claims SELECT ?,skill,agent,path,identity FROM pack_claims WHERE skill=? AND agent=? AND path=? AND identity=? LIMIT 1",params![pack,skill,agent,path,id])?==1,"原组合包部署已改变");
    } else {
        db.execute(
            "DELETE FROM pack_claims WHERE pack=? AND skill=? AND agent=?",
            params![pack, skill, agent],
        )?;
    }
    Ok(json!({"actual":if share{"shared"}else{"preserved"}}))
}
