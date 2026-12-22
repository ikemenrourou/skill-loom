//! Permanently remove a managed skill from the library after first moving its
//! files into the local backup directory. Unmanaged copies and plugin folders
//! are never touched.
use super::*;

pub(super) fn plan(st: &Store, snap: &Snapshot, r: &Request) -> Result<Vec<Item>> {
    ensure!(!r.keys.is_empty(), "还没有选择技能");
    let mut items: Vec<Item> = Vec::new();
    for key in &r.keys {
        let s = snap.find(key)?;
        ensure!(s.managed, "只能从技能库移除主库技能；外部技能请用忽略");
        if items.iter().any(|i| i.key == s.key) {
            continue;
        }
        let mut i = Item::new(&s.key, &s.directory, "remove");
        i.src = s.path.clone();
        i.dst = s.path.clone();
        let managed_locs = s
            .locations
            .iter()
            .filter(|l| l.mode == "link" || l.mode == "copy")
            .count();
        i.note = if !s.available && managed_locs == 0 {
            "清理失效的技能记录（主库文件已不存在）".into()
        } else if managed_locs > 0 {
            format!(
                "备份后移除主库和 {} 个受管位置；内容不同的外部同名文件保持不动",
                managed_locs
            )
        } else {
            "备份后移除主库；外部同名文件保持不动".into()
        };
        // Record a short shape of the skill so a stale confirmation token cannot
        // remove a different skill after a same-name replacement.
        i.before = if s.available {
            tree(&s.path, None, false)?
        } else {
            String::new()
        };
        items.push(i);
    }
    Ok(items)
}

fn remove_link(path: &Path) -> Result<()> {
    #[cfg(windows)]
    fs::remove_dir(path)?;
    #[cfg(unix)]
    fs::remove_file(path)?;
    Ok(())
}

fn commit_remove(st: &Store, snap: &Snapshot, i: &Item) -> Result<Value> {
    st.guard()?;
    let s = snap.find(&i.key)?;
    ensure!(s.managed, "不是受管技能");
    ensure!(i.op == "remove", "不是移除操作");
    let id = i.key.strip_prefix("ccs:").context("不是 CCS 记录")?;
    let mut central_backup = None;
    let mut link_paths = Vec::new();
    let mut copy_moves = Vec::new();
    let mut preserved = Vec::new();
    for l in &s.locations {
        let agent = st.agent(&l.agent)?;
        if !agent.writable() {
            continue;
        }
        if l.mode == "link" {
            let known = relation(st, &l.path, &s.path)?.as_deref() == Some("link");
            if points_to(&l.path, &s.path) || known {
                link_paths.push(l.path.clone());
            } else {
                preserved.push(format!("{}: 外部链接未动", agent.name));
            }
        } else if l.mode == "copy" {
            if l.status == "modified" {
                preserved.push(format!("{}: 已手改的副本保留", agent.name));
                continue;
            }
            // Attached copies always live directly under the agent's own skills
            // directory. Refuse anything that does not match that placement.
            ensure!(
                l.path == agent.root.join(&s.directory),
                "{} 的副本路径不在该 Agent 的 skills 目录内，已取消",
                agent.name
            );
            if stat(&l.path)?.is_some() {
                copy_moves.push((l.path.clone(), agent.id.clone()));
            }
        } else {
            preserved.push(format!("{}: 外部位置未动", agent.name));
        }
    }
    let backups = st.base.join("backups");
    fs::create_dir_all(&backups)?;
    let backup = tempfile::Builder::new()
        .prefix(&format!("remove-{}-", now()))
        .tempdir_in(&backups)?
        .keep();
    let mut moves = Moves {
        dir: backup.clone(),
        undo: vec![],
        committed: false,
    };
    let mut removed_links = Vec::new();
    let result = (|| -> Result<()> {
        if stat(&s.path)?.is_some() {
            let md = fs::symlink_metadata(&s.path)?;
            ensure!(!link(&md), "主库目录本身是链接，已取消移除");
            let dst = backup.join(format!("library-{}", s.directory));
            moves.rename(&s.path, &dst)?;
            central_backup = Some(dst);
        }
        for (path, agent) in &copy_moves {
            let dst = backup.join(format!("copy-{}-{}", agent, s.directory));
            moves.rename(path, &dst)?;
        }
        for path in &link_paths {
            ensure!(
                points_to(path, &s.path) || relation(st, path, &s.path)?.as_deref() == Some("link"),
                "链接在移除前发生变化，已取消"
            );
            remove_link(path)?;
            removed_links.push(path.clone());
        }
        let mut cc = Connection::open_with_flags(&st.db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        cc.busy_timeout(Duration::from_secs(3))?;
        let backup_db = backup.join("cc-switch-before.db");
        if !backup_db.exists() {
            cc.execute(
                "VACUUM INTO ?",
                [backup_db.to_str().context("备份路径无效")?],
            )?;
        }
        cc.execute(
            "ATTACH DATABASE ? AS loom",
            [st.base.join("state.db").to_str().context("状态路径无效")?],
        )?;
        let tx = cc.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_schema(&tx)?;
        let found: Option<String> = tx
            .query_row("SELECT directory FROM skills WHERE id=?", [id], |r| {
                r.get(0)
            })
            .optional()?;
        ensure!(
            found.as_deref() == Some(i.dir.as_str()),
            "CCS 记录已变化，请重新预览"
        );
        for l in &s.locations {
            let path = norm(&l.path);
            tx.execute("DELETE FROM loom.deployments WHERE path=?", [&path])?;
            tx.execute("DELETE FROM loom.placement_events WHERE path=?", [&path])?;
            tx.execute("DELETE FROM loom.pack_claims WHERE path=?", [&path])?;
        }
        tx.execute(
            "DELETE FROM loom.deployments WHERE source=?",
            [norm(&s.path)],
        )?;
        tx.execute("DELETE FROM loom.notes WHERE key=?", [&s.key])?;
        tx.execute("DELETE FROM loom.ignored WHERE key=?", [&s.key])?;
        tx.execute("DELETE FROM loom.pack_claims WHERE skill=?", [&s.key])?;
        // Remove the skill from saved packs; delete packs that become empty.
        let mut pack_updates = Vec::new();
        {
            let mut q = tx.prepare("SELECT name,skills FROM loom.skill_packs")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (name, raw) = row?;
                if let Ok(mut keys) = serde_json::from_str::<Vec<String>>(&raw) {
                    if keys.contains(&s.key) {
                        keys.retain(|k| k != &s.key);
                        pack_updates.push((name, keys));
                    }
                }
            }
        }
        for (name, keys) in pack_updates {
            if keys.is_empty() {
                tx.execute("DELETE FROM loom.skill_packs WHERE name=?", [&name])?;
            } else {
                tx.execute(
                    "UPDATE loom.skill_packs SET skills=? WHERE name=?",
                    params![serde_json::to_string(&keys)?, name],
                )?;
            }
        }
        ensure!(
            tx.execute(
                "DELETE FROM skills WHERE id=? AND directory=?",
                params![id, i.dir]
            )? == 1,
            "CCS 记录已变化，请重新预览"
        );
        tx.commit()?;
        Ok(())
    })();
    if let Err(e) = result {
        drop(moves);
        for p in removed_links {
            let _ = create_link(&s.path, &p);
        }
        return Err(e);
    }
    moves.committed = true;
    let manifest = json!({
        "action": "remove", "key": s.key, "directory": s.directory, "name": s.name,
        "description": s.description, "source": s.source, "central": central_backup,
        "copies": copy_moves, "links": link_paths, "preserved": preserved, "at": now()
    });
    let _ = fs::write(
        backup.join("removed.json"),
        serde_json::to_vec_pretty(&manifest)?,
    );
    let _ = fs::write(backup.join("committed"), now().to_string());
    Ok(json!({"backup": backup, "actual": "removed"}))
}

pub(super) fn apply(st: &Store, snap: &Snapshot, i: &Item) -> Result<Value> {
    commit_remove(st, snap, i)
}
