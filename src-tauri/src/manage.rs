//! One plan/commit path for the desktop and CLI. The preview token covers both
//! ends of each operation. Scan never schedules writes; only owned, unchanged
//! copies participate in the optional foreground follow-up.
mod pack_plan;
mod remove;
pub(crate) mod upstream;
use crate::{
    Request,
    inventory::{Skill, Snapshot, relation},
    market, packs,
    storage::*,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Serialize, Debug)]
struct Item {
    key: String,
    dir: String,
    agent: String,
    op: String,
    note: String,
    skip: bool,
    method: Mode,
    src: PathBuf,
    dst: PathBuf,
    before: String,
    after: String,
    enabled: bool,
}
impl Item {
    fn new(key: &str, dir: &str, op: &str) -> Self {
        Self {
            key: key.into(),
            dir: dir.into(),
            agent: String::new(),
            op: op.into(),
            note: String::new(),
            skip: false,
            method: Mode::Auto,
            src: PathBuf::new(),
            dst: PathBuf::new(),
            before: String::new(),
            after: String::new(),
            enabled: false,
        }
    }
    fn skip(&mut self, why: &str) {
        self.skip = true;
        self.note = why.into()
    }
}

fn check_root(st: &Store, a: &Agent) -> Result<()> {
    ensure!(a.writable() && a.detected, "未检测到 Agent 或此来源只读");
    let root = &a.root;
    let parent = root.parent().context("无效的 Agent 根目录")?;
    ensure!(
        parent.is_dir() && norm(&resolved(parent)) == norm(parent),
        "Agent 上级目录有重定向，暂不写入"
    );
    if let Some(m) = stat(root)? {
        ensure!(
            m.is_dir() && !link(&m),
            "Agent 的 skills 目录本身是链接或文件"
        )
    }
    ensure!(
        !root.starts_with(&st.lib) && !st.lib.starts_with(root) && !root.starts_with(&st.base),
        "目录重叠"
    );
    ensure!(
        !st.agents
            .iter()
            .any(|other| other.id != a.id && norm(&other.root) == norm(root)),
        "多个 Agent 共用同一个目录，不可独立操作"
    );
    Ok(())
}
pub(crate) fn stamp(path: &Path) -> Result<String> {
    let Some(m) = stat(path)? else {
        return Ok(String::new());
    };
    if link(&m) {
        return Ok(format!("link:{}", norm(&fs::read_link(path)?)));
    }
    ensure!(m.is_dir(), "已存在同名文件");
    tree(path, None, false)
}
fn check_deploy(st: &Store, s: &Skill, a: &Agent, item: &mut Item) -> Result<()> {
    ensure!(
        s.managed && valid_dir(&s.directory) && s.available,
        "中央副本不可用"
    );
    check_root(st, a)?;
    item.src = s.path.clone();
    item.dst = a.root.join(&s.directory);
    item.enabled = s.has(&a.id);
    item.before = stamp(&item.dst)?;
    item.after = tree(&item.src, None, false)?;
    let direct = points_to(&item.dst, &item.src);
    let owner = relation(st, &item.dst, &item.src)?;
    let copy = owner
        .as_ref()
        .is_some_and(|v| v != "link" && *v == item.before);
    let approved = direct && (item.enabled || owner.as_deref() == Some("link") || !a.db());
    match item.op.as_str() {
        "disable" => {
            if item.before.is_empty() && !item.enabled {
                item.skip("已停用");
                return Ok(());
            }
            // Existing CCS copies are eligible only with both an enabled flag and
            // an identical full tree. They always require an explicit preview.
            let ccs_copy = owner.is_none() && item.enabled && !direct && item.before == item.after;
            ensure!(
                item.before.is_empty() || approved || copy || ccs_copy,
                "不是可核验的受管链接或副本，保留原位置"
            );
            item.note = if item.before.is_empty() {
                "仅关闭 CCS 开关"
            } else if ccs_copy {
                "CCS 已启用且完整内容与中央库相同。确认后将此目录移入备份并关闭开关"
            } else if direct {
                "移除已核实指向中央库的链接，保留主文件"
            } else {
                "备份并移走受管副本，保留主文件"
            }
            .into();
        }
        "enable" => {
            if !item.before.is_empty() {
                if direct && !item.enabled && a.db() {
                    item.op = "register".into();
                    item.note = "链接已指向中央库，仅登记开关".into();
                    return Ok(());
                }
                if approved || copy || (item.enabled && item.before == item.after) {
                    item.skip("已部署");
                    return Ok(());
                }
                bail!("同名位置已有外部目录、其他链接或手改副本，跳过")
            }
            if a.id == "agy" {
                item.method = Mode::Copy;
            }
            item.note = match item.method {
                Mode::Auto => "优先链接，不支持时复制",
                Mode::Symlink => "创建链接（Windows 可用目录联接）",
                Mode::Copy => "创建受管副本",
            }
            .into();
        }
        "sync" => {
            ensure!(
                copy && (!a.db() || item.enabled),
                "目标已变更或开关已关闭，不覆盖"
            );
            if item.before == item.after {
                item.skip("已是最新")
            } else {
                item.note = "备份旧副本，按中央库更新".into()
            }
            item.method = Mode::Copy;
        }
        _ => bail!("未知部署操作"),
    }
    Ok(())
}

fn check_install(
    st: &Store,
    snap: &Snapshot,
    source: Option<&Skill>,
    item: &mut Item,
) -> Result<()> {
    ensure!(valid_dir(&item.dir), "无效目录名");
    ensure!(
        !snap
            .skills
            .iter()
            .any(|s| s.managed && s.directory.eq_ignore_ascii_case(&item.dir)),
        "CCS 已有同名记录"
    );
    item.dst = st.lib.join(&item.dir);
    ensure!(stat(&item.dst)?.is_none(), "中央库已存在同名路径，拒绝覆盖");
    if let Some(s) = source {
        ensure!(
            !s.managed && !s.plugin && s.available,
            "插件自带、已受管或失效的技能不能导入"
        );
        item.src = s.path.clone();
        item.after = tree(&s.path, None, false)?;
        item.note = "复制进中央库，保留原目录，不新增 Agent".into();
    } else {
        item.note = "从 GitHub 下载到中央库，不启用、不运行仓库脚本".into();
    }
    // A disabled CCS flag can cause re-sync to clean a same-name native folder.
    // Refuse such installs except for a single explicitly imported local folder.
    for a in st.agents.iter().filter(|a| a.db()) {
        let p = a.root.join(&item.dir);
        if stat(&p)?.is_none() {
            continue;
        }
        ensure!(
            item.agent.is_empty()
                && source.is_some_and(|s| s.locations.iter().any(|l| l.path == p))
                && norm(&resolved(&p)) == norm(&item.src),
            "{} 有同名外部技能，不能安全纳管",
            a.name
        );
        check_root(st, a)?;
        item.agent = a.id.clone();
        item.before = stamp(&p)?;
        item.method = if a.id == "agy" { Mode::Copy } else { st.mode };
        item.note = format!(
            "导入并接管 {} 的原位置：先备份、再替换为受管{}；不删除外部源",
            a.name,
            if item.method == Mode::Copy {
                "副本"
            } else {
                "部署"
            }
        );
    }
    Ok(())
}
fn resync_plan(st: &Store, snap: &Snapshot) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for s in snap.skills.iter().filter(|s| s.managed) {
        for a in st.agents.iter().filter(|a| a.writable() && a.detected) {
            let loc = s.locations.iter().find(|l| l.agent == a.id);
            let dst = a.root.join(&s.directory);
            let owned_missing = loc.is_none()
                && st
                    .state
                    .query_row(
                        "SELECT 1 FROM deployments WHERE path=? AND source=?",
                        params![norm(&dst), norm(&s.path)],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
            let mut i = Item::new(&s.key, &s.directory, "enable");
            i.agent = a.id.clone();
            i.method = st.mode;
            if !s.available {
                if a.db() && (s.has(&a.id) || loc.is_some()) {
                    i.skip("中央副本不可用，未改动");
                    items.push(i);
                }
                continue;
            }
            if let Some(l) = loc {
                if a.db() {
                    if !s.has(&a.id) {
                        i.op = "disable".into();
                        if let Err(e) = check_deploy(st, s, a, &mut i) {
                            i.skip(&format!("{e:#}"));
                        }
                        items.push(i);
                    } else if l.status == "outdated" {
                        i.op = "sync".into();
                        if let Err(e) = check_deploy(st, s, a, &mut i) {
                            i.skip(&format!("{e:#}"));
                        }
                        items.push(i);
                    } else if matches!(l.status.as_str(), "modified" | "broken") {
                        i.skip("位置异常或已手改，保留");
                        items.push(i);
                    }
                } else if l.status == "outdated" {
                    i.op = "sync".into();
                    if let Err(e) = check_deploy(st, s, a, &mut i) {
                        i.skip(&format!("{e:#}"));
                    }
                    items.push(i);
                }
            } else if (a.db() && s.has(&a.id)) || (!a.db() && owned_missing) {
                if let Err(e) = check_deploy(st, s, a, &mut i) {
                    i.skip(&format!("{e:#}"));
                }
                items.push(i);
            }
        }
    }
    Ok(items)
}
fn plan(st: &Store, snap: &Snapshot, r: &Request) -> Result<Vec<Item>> {
    let mut result = vec![];
    if matches!(r.op.as_str(), "pack-on" | "pack-off") {
        return pack_plan::plan_pack(st, snap, r);
    }
    if r.op == "resync" {
        return resync_plan(st, snap);
    }
    if r.op == "remove" {
        return remove::plan(st, snap, r);
    }
    if r.op == "install" {
        ensure!(
            (1..=100).contains(&r.keys.len()),
            "请从一个仓库选择 1～100 个技能"
        );
        let mut seen = HashSet::new();
        for dir in &r.keys {
            ensure!(
                market::valid(&r.source, dir) && seen.insert(dir.to_lowercase()),
                "无效或重复的技能名"
            );
            let mut i = Item::new(&r.source, dir, "install");
            if let Err(e) = check_install(st, snap, None, &mut i) {
                i.skip(&format!("{e:#}"));
            }
            result.push(i);
        }
        return Ok(result);
    }
    let sync = matches!(r.op.as_str(), "sync" | "autofollow");
    ensure!(sync || !r.keys.is_empty(), "还没有选择技能");
    let skills = if r.keys.is_empty() {
        snap.skills.iter().filter(|s| s.managed).collect()
    } else {
        r.keys
            .iter()
            .map(|k| snap.find(k))
            .collect::<Result<Vec<_>>>()?
    };
    let mut seen = HashSet::new();
    for s in skills {
        if r.op == "import" {
            let mut i = Item::new(&s.key, &s.directory, "import");
            if !seen.insert(s.directory.to_lowercase()) {
                i.skip("同批次有同名目录");
            } else if let Err(e) = check_install(st, snap, Some(s), &mut i) {
                i.skip(&format!("{e:#}"))
            }
            result.push(i);
            continue;
        }
        let agents: Vec<_> = if sync {
            s.locations
                .iter()
                .filter(|l| {
                    l.mode == "copy"
                        && (l.status == "outdated" || l.status == "modified" && r.op == "sync")
                        && (r.agents.is_empty() || r.agents.contains(&l.agent))
                })
                .map(|l| &l.agent)
                .collect()
        } else {
            ensure!(!r.agents.is_empty(), "请选择 Agent");
            r.agents.iter().collect()
        };
        for id in agents {
            let a = st.agent(id)?;
            if !seen.insert(format!("{}:{}", s.key, id)) {
                continue;
            }
            let mut i = Item::new(&s.key, &s.directory, if sync { "sync" } else { &r.op });
            i.agent = id.clone();
            i.method = r.mode.unwrap_or(st.mode);
            if let Err(e) = check_deploy(st, s, a, &mut i) {
                i.skip(&format!("{e:#}"))
            }
            result.push(i);
        }
    }
    Ok(result)
}

fn create_link(src: &Path, out: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        match std::os::windows::fs::symlink_dir(src, out) {
            Err(e) if e.raw_os_error() == Some(1314) => junction::create(src, out),
            other => other,
        }
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(src, out)
    }
}
fn make_deployment(src: &Path, path: &Path, method: Mode, digest: &str) -> Result<String> {
    ensure!(stat(path)?.is_none(), "目标已被占用");
    if method != Mode::Copy {
        match create_link(src, path) {
            Ok(()) => return Ok("link".into()),
            Err(e) if method == Mode::Symlink => return Err(e.into()),
            Err(_) => ensure!(stat(path)?.is_none(), "链接目标已被占用，不回退复制"),
        }
    }
    ensure!(
        tree(src, Some(path), false)? == digest,
        "复制过程中源文件发生了改变"
    );
    Ok(digest.into())
}

// Moves are reversible, never recursively remove a deployed directory. Even if
// a rollback collides with another editor the previous files remain on disk.
struct Moves {
    dir: PathBuf,
    undo: Vec<(PathBuf, PathBuf)>,
    committed: bool,
}
impl Moves {
    fn rename(&mut self, from: &Path, to: &Path) -> Result<()> {
        ensure!(stat(to)?.is_none(), "新目标已被占用");
        fs::rename(from, to)
            .with_context(|| format!("移动失败：{} → {}", from.display(), to.display()))?;
        self.undo.push((to.to_owned(), from.to_owned()));
        Ok(())
    }
    fn backup(&mut self, from: &Path, expected: &str) -> Result<()> {
        ensure!(stamp(from)? == expected, "预览后文件被修改");
        let backup = self.dir.join("previous");
        self.rename(from, &backup)?;
        ensure!(stamp(&backup)? == expected, "目录内容在备份中发生变化");
        Ok(())
    }
}
impl Drop for Moves {
    fn drop(&mut self) {
        if !self.committed {
            for (from, to) in self.undo.iter().rev() {
                if matches!(stat(to), Ok(None)) {
                    let _ = fs::rename(from, to);
                }
            }
        }
    }
}

fn commit(
    st: &Store,
    snap: &Snapshot,
    i: &Item,
    pack: &str,
    archive: Option<&(String, Vec<u8>)>,
) -> Result<Value> {
    if !pack.is_empty() {
        if matches!(i.op.as_str(), "share" | "release") {
            return packs::reference(&st.state, pack, &i.key, &i.agent, &i.dst, i.op == "share");
        }
        if i.op == "disable" {
            pack_plan::verify_removal(st, pack, i)?;
        }
    }
    st.guard()?;
    let installing = matches!(i.op.as_str(), "import" | "install");
    let mut branch = None;
    let mut url = None;
    let stage = tempfile::Builder::new()
        .prefix(".loom-")
        .tempdir_in(&st.lib)?;
    let new_skill = stage.path().join("incoming");
    if i.op == "install" {
        let (b, bytes) = archive.context("缺少仓库文件")?;
        let path = market::extract(bytes, &i.dir, &new_skill, None)?;
        branch = Some(b.clone());
        url = Some(format!("https://github.com/{}/blob/{b}/{path}", i.key));
    } else if i.op == "import" {
        ensure!(
            tree(&i.src, Some(&new_skill), false)? == i.after,
            "来源已变化"
        );
    }
    let src = if installing { &i.dst } else { &i.src };
    let digest = if installing {
        tree(&new_skill, None, false)?
    } else {
        i.after.clone()
    };
    let metadata = if installing {
        Some((front(&document(&new_skill)?), tree(&new_skill, None, true)?))
    } else {
        None
    };
    let a = if i.agent.is_empty() {
        None
    } else {
        Some(st.agent(&i.agent)?)
    };
    let target = if let Some(a) = a {
        check_root(st, a)?;
        if stat(&a.root)?.is_none() {
            fs::create_dir(&a.root)?;
        }
        check_root(st, a)?;
        Some(a.root.join(&i.dir))
    } else {
        None
    };
    let skill = if i.op == "install" {
        None
    } else {
        Some(snap.find(&i.key)?)
    };
    let id = match i.op.as_str() {
        "install" => format!("{}/{}", i.key, i.dir),
        "import" => format!("local:{}", i.dir),
        _ => i.key.strip_prefix("ccs:").context("不是中央库记录")?.into(),
    };
    let mut cc = Connection::open_with_flags(&st.db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    cc.busy_timeout(Duration::from_secs(2))?;
    cc.execute(
        "ATTACH DATABASE ? AS loom",
        [st.base.join("state.db").to_str().context("状态路径无效")?],
    )?;
    let tx = cc.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_schema(&tx)?;
    if installing {
        ensure!(
            tx.query_row(
                "SELECT count(*) FROM skills WHERE id=? OR directory=? COLLATE NOCASE",
                params![id, i.dir],
                |r| r.get::<_, i64>(0)
            )? == 0,
            "同名记录已出现"
        );
        let mut fresh = Item::new(&i.key, &i.dir, &i.op);
        check_install(st, snap, skill, &mut fresh)?;
        ensure!(json!(fresh) == json!(i), "导入位置在预览后改变");
    } else {
        ensure!(stamp(src)? == digest, "源文件在预览后已变更");
        let a = a.context("未指定 Agent")?;
        if a.db() {
            let column = format!("enabled_{}", a.id);
            let enabled: bool = tx.query_row(
                &format!("SELECT {column} FROM skills WHERE id=? AND directory=?"),
                params![id, i.dir],
                |r| r.get(0),
            )?;
            ensure!(enabled == i.enabled, "CCS 开关已改变，请重新预览");
        }
        let mut check = Item::new(
            &i.key,
            &i.dir,
            if i.op == "register" { "enable" } else { &i.op },
        );
        check.agent = a.id.clone();
        check.method = i.method;
        check_deploy(st, skill.unwrap(), a, &mut check)?;
        ensure!(json!(check) == json!(i), "部署状态已改变，请重新预览");
    }
    let backups = st.base.join("backups");
    fs::create_dir_all(&backups)?;
    let dir = tempfile::Builder::new()
        .prefix(&format!("{}-", now()))
        .tempdir_in(backups)?
        .keep();
    fs::write(
        dir.join("change.json"),
        serde_json::to_vec_pretty(
            &json!({"id":id,"intent":i,"target":target,"previousSkill":skill}),
        )?,
    )?;
    let mut moves = Moves {
        dir: dir.clone(),
        undo: vec![],
        committed: false,
    };
    if let Some(((name, desc), ccs_hash)) = metadata {
        let repo = i.key.split_once('/').filter(|_| i.op == "install");
        tx.execute("INSERT INTO skills (id,directory,name,description,repo_owner,repo_name,repo_branch,readme_url,installed_at,updated_at,content_hash) VALUES(?,?,?,?,?,?,?,?,?,0,?)",
            params![id,i.dir,if name.is_empty(){&i.dir}else{&name},desc,repo.map(|r|r.0),repo.map(|r|r.1),branch,url,now(),ccs_hash])?;
        moves.rename(&new_skill, src)?;
    }
    let mut method = String::new();
    if let (Some(a), Some(dst)) = (a, target.as_deref()) {
        check_root(st, a)?;
        if i.op == "register" {
            ensure!(points_to(dst, src), "链接已改变");
            method = "link".into();
        } else {
            let temp = tempfile::Builder::new()
                .prefix(".loom-")
                .tempdir_in(&a.root)?;
            let prepared = temp.path().join("entry");
            if i.op != "disable" {
                method = make_deployment(src, &prepared, i.method, &digest)?;
            }
            if !i.before.is_empty() {
                moves.backup(dst, &i.before)?;
            }
            if i.op != "disable" {
                moves.rename(&prepared, dst)?;
                // Preserve a rollback destination outside the expiring staging folder.
                moves.undo.last_mut().unwrap().1 = dir.join("uncommitted");
                ensure!(
                    if method == "link" {
                        points_to(dst, src)
                    } else {
                        stamp(dst)? == digest
                    },
                    "部署校验失败"
                );
            } else {
                ensure!(stat(dst)?.is_none(), "目标已被重新创建");
            }
        }
        if a.db() {
            // a.id is selected exclusively from the built-in agent registry.
            let count = tx.execute(
                &format!(
                    "UPDATE skills SET enabled_{}=? WHERE id=? AND directory=?",
                    a.id
                ),
                params![i.op != "disable", id, i.dir],
            )?;
            ensure!(count == 1, "CCS 记录已变化");
        }
        packs::record(&tx, dst, &i.key, &i.agent, &i.op, pack)?;
        if method.is_empty() {
            tx.execute("DELETE FROM loom.deployments WHERE path=?", [norm(dst)])?;
        } else {
            tx.execute(
                "INSERT OR REPLACE INTO loom.deployments(path,source,fingerprint) VALUES(?,?,?)",
                params![norm(dst), norm(src), method],
            )?;
        }
    }
    tx.commit()?;
    moves.committed = true;
    let _ = fs::write(dir.join("committed"), now().to_string());
    Ok(
        json!({"backup":dir,"actual":match method.as_str(){"link"=>"link",""=>if installing{"installed"}else{"disabled"},_=>"copy"}}),
    )
}

pub fn run(st: &Store, snap: &Snapshot, r: &Request) -> Result<Value> {
    let auto = r.op == "autofollow";
    if auto
        && (!st.autosync
            || snap.blocked.is_some()
            || !snap
                .skills
                .iter()
                .any(|s| s.locations.iter().any(|l| l.status == "outdated")))
    {
        return Ok(json!({"done":0,"failed":0}));
    }
    if let Some(why) = &snap.blocked {
        bail!("{why}")
    }
    let _guard = packs::guard(st)?;
    let pack = if matches!(r.op.as_str(), "pack-on" | "pack-off") {
        r.source.as_str()
    } else {
        ""
    };
    let items = plan(st, snap, r)?;
    let token = hash(serde_json::to_vec(&(pack, &r.op, &items))?);
    if !r.apply && !auto {
        // Only a new, vacant destination or a verified direct link qualifies
        // for one-click changes. Never bypass the second, token-bound check.
        let quick = pack.is_empty()
            && items.len() == 1
            && !items[0].skip
            && match items[0].op.as_str() {
                "enable" => items[0].before.is_empty() && !items[0].enabled,
                "disable" => {
                    items[0].before.starts_with("link:")
                        && (items[0].enabled
                            || relation(st, &items[0].dst, &items[0].src)?.as_deref()
                                == Some("link"))
                }
                _ => false,
            };
        return Ok(json!({"items":items,"token":token,"quick":quick}));
    }
    ensure!(auto || r.token == token, "状态已变化，请重新预览后再确认");
    let (mut done, mut failed, mut skipped) = (0, 0, 0);
    let mut results = vec![];
    if r.op == "remove" {
        for i in &items {
            let mut res = json!({"dir":i.dir,"agent":i.agent});
            if i.skip {
                res["skipped"] = json!(i.note);
                skipped += 1;
            } else {
                match remove::apply(st, snap, i) {
                    Ok(detail) => {
                        res["detail"] = detail;
                        done += 1;
                    }
                    Err(e) => {
                        res["error"] = json!(format!("{e:#}"));
                        failed += 1;
                    }
                }
            }
            results.push(res);
        }
        return Ok(json!({"done":done,"failed":failed,"skipped":skipped,"results":results}));
    }
    let archive = if r.op == "install" && items.iter().any(|i| !i.skip) {
        Some(market::archive(&r.source, None)?)
    } else {
        None
    };
    for i in &items {
        let mut res = json!({"dir":i.dir,"agent":i.agent});
        if i.skip {
            res["skipped"] = json!(i.note);
            skipped += 1;
        } else {
            match commit(st, snap, i, pack, archive.as_ref()) {
                Ok(detail) => {
                    res["detail"] = detail;
                    done += 1;
                }
                Err(e) => {
                    res["error"] = json!(format!("{e:#}"));
                    failed += 1;
                }
            }
        }
        results.push(res);
    }
    Ok(json!({"done":done,"failed":failed,"skipped":skipped,"results":results}))
}
