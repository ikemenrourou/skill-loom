//! Check exact GitHub subdirectories, not the date of the last repo commit.
//! Listing uses the cached result only. Download and replace require a second
//! verification of the upstream manifest, local files, copies and database row.
use super::*;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::{
    collections::{BTreeMap, HashMap},
    io,
};

type Files = BTreeMap<String, String>;
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub state: String,
    pub message: String,
    pub checked: i64,
    pub local: String,
    pub remote: String,
}
#[derive(Serialize, Debug, PartialEq)]
struct Origin {
    repo: String,
    branch: String,
    folder: String,
    baseline: String,
}
fn origin(db: &Connection, s: &Skill) -> Result<Origin> {
    let id = s.key.strip_prefix("ccs:").context("不是受管技能")?;
    let (repo,url,branch,baseline):(String,String,String,String)=db.query_row("SELECT repo_owner||'/'||repo_name,readme_url,COALESCE(repo_branch,''),COALESCE(content_hash,'') FROM skills WHERE id=? AND directory=?",params![id,s.directory],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    ensure!(
        s.github_owner.is_some() && repo == s.source && market::valid(&repo, "skill"),
        "缺少明确的 GitHub 来源"
    );
    let prefix = format!("https://github.com/{repo}/blob/");
    let (branch_url, manifest) = url
        .strip_prefix(&prefix)
        .and_then(|v| v.split_once('/'))
        .context("无法核实仓库路径")?;
    let branch = if branch.is_empty() {
        branch_url.to_owned()
    } else {
        branch
    };
    ensure!(
        market::valid(&repo, &branch) && (branch == branch_url || branch_url == "HEAD"),
        "分支不一致或不支持"
    );
    let folder = if manifest == "SKILL.md" {
        String::new()
    } else {
        manifest
            .strip_suffix("/SKILL.md")
            .context("缺少明确的原始目录")?
            .to_owned()
    };
    ensure!(
        folder.is_empty() || folder.split('/').all(plain_component),
        "原始目录无效"
    );
    Ok(Origin {
        repo,
        branch,
        folder,
        baseline,
    })
}
#[derive(Deserialize)]
struct Tree {
    truncated: bool,
    tree: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    path: String,
    mode: String,
    sha: String,
}
fn fetch(info: &Origin) -> Result<Tree> {
    let url = format!(
        "https://api.github.com/repos/{}/git/trees/{}?recursive=1",
        info.repo, info.branch
    );
    let r = market::client(true)?
        .get(url)
        .timeout(Duration::from_secs(18))
        .send()?;
    // The unauthenticated GitHub API can exhaust its shared quota. Compare the
    // public archive instead, with the same size and file-type restrictions.
    if matches!(r.status().as_u16(), 403 | 429) {
        let (_, bytes) = market::archive(&info.repo, Some(&info.branch))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        ensure!(zip.len() <= 60000, "上游仓库文件太多");
        let mut rows = Vec::new();
        let mut remaining = 384 * 1024 * 1024u64;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let (_, path) = f.name().split_once('/').context("无效的仓库归档")?;
            let path = path.to_string();
            let bits = f.unix_mode().unwrap_or_default() & 0o170000;
            let size = f.size();
            ensure!(size <= remaining, "上游清单过大");
            let mut h = Sha1::new();
            h.update(format!("blob {size}\0"));
            let n = io::copy(&mut std::io::Read::take(&mut f, size + 1), &mut h)?;
            ensure!(n == size, "上游归档内容异常");
            remaining -= size;
            rows.push(Node {
                path,
                mode: if matches!(bits, 0 | 0o100000) {
                    "100644"
                } else {
                    "unsupported"
                }
                .into(),
                sha: format!("{:x}", h.finalize()),
            });
        }
        return Ok(Tree {
            truncated: false,
            tree: rows,
        });
    }
    let tree: Tree = serde_json::from_slice(&market::response(r, 12 * 1024 * 1024)?)?;
    ensure!(!tree.truncated, "GitHub 返回的文件清单不完整");
    Ok(tree)
}
fn remote_files(tree: &Tree, folder: &str) -> Result<Files> {
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let mut map = Files::new();
    for entry in &tree.tree {
        let Some(path) = entry.path.strip_prefix(&prefix) else {
            continue;
        };
        if entry.mode == "040000" {
            continue;
        }
        ensure!(
            matches!(entry.mode.as_str(), "100644" | "100755")
                && path.split('/').all(plain_component),
            "来源包含链接或不支持的路径"
        );
        map.insert(path.to_owned(), entry.sha.clone());
    }
    ensure!(
        map.contains_key("SKILL.md"),
        "上游目录已移动或不再提供 SKILL.md"
    );
    Ok(map)
}
fn local_files(root: &Path) -> Result<Files> {
    fn collect(root: &Path, p: &Path, files: &mut Files) -> Result<()> {
        for entry in fs::read_dir(p)? {
            let path = entry?.path();
            let m = fs::symlink_metadata(&path)?;
            ensure!(!link(&m), "目录包含外部链接，停止检查");
            if m.is_dir() {
                collect(root, &path, files)?;
                continue;
            }
            ensure!(m.is_file(), "不是普通文件");
            // Git's blob object ID is used only for interoperability with the Git Trees API.
            let mut h = Sha1::new();
            h.update(format!("blob {}\0", m.len()));
            io::copy(&mut fs::File::open(&path)?, &mut h)?;
            files.insert(
                path.strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/"),
                format!("{:x}", h.finalize()),
            );
        }
        Ok(())
    }
    let mut files = Files::new();
    collect(root, root, &mut files)?;
    Ok(files)
}
fn fingerprint(files: &Files) -> Result<String> {
    Ok(hash(serde_json::to_vec(files)?))
}
fn inspect(
    s: &Skill,
    info: &Origin,
    trees: &mut HashMap<(String, String), Result<Tree, String>>,
) -> Result<Check> {
    ensure!(s.available && valid_dir(&s.directory), "缺少中央副本");
    let mut c = Check {
        checked: now(),
        ..Default::default()
    };
    if info.baseline.is_empty() || tree(&s.path, None, true)? != info.baseline {
        c.state = "modified".into();
        c.message = "本机文件与安装记录不同或缺少基线，未覆盖".into();
        return Ok(c);
    }
    c.local = tree(&s.path, None, false)?;
    let tree = trees
        .entry((info.repo.clone(), info.branch.clone()))
        .or_insert_with(|| fetch(info).map_err(|e| format!("{e:#}")))
        .as_ref()
        .map_err(|msg| anyhow::anyhow!("{msg}"))?;
    let theirs = remote_files(tree, &info.folder)?;
    let ours = local_files(&s.path)?;
    let changed = theirs
        .iter()
        .filter(|(file, sha)| ours.get(*file) != Some(*sha))
        .count();
    let removed = ours
        .keys()
        .filter(|file| !theirs.contains_key(*file))
        .count();
    c.remote = fingerprint(&theirs)?;
    if ours == theirs {
        c.state = "current".into();
        c.message = "已是最新".into()
    } else if ours.keys().any(|p| {
        p.split('/')
            .any(|part| part.starts_with('.') || part == "__pycache__" || part.ends_with(".pyc"))
            && ours.get(p) != theirs.get(p)
    }) {
        c.state = "modified".into();
        c.message = "目录含本地隐藏文件或缓存，保留原样".into();
    } else {
        c.state = "available".into();
        c.message = format!("新增或变更 {changed} 个文件，移除 {removed} 个")
    }
    Ok(c)
}
pub fn load(st: &Store, skill: &Skill) -> Result<Option<Check>> {
    let result: Option<String> = st
        .state
        .query_row(
            "SELECT result FROM skill_checks WHERE skill=? AND source=?",
            params![skill.key, skill.source],
            |r| r.get(0),
        )
        .optional()?;
    Ok(result.and_then(|s| serde_json::from_str(&s).ok()))
}
pub fn check(st: &Store, snap: &Snapshot, r: &Request) -> Result<Value> {
    let mut trees = HashMap::new();
    let mut rows = vec![];
    let cc = st.read_ccs()?;
    let keys = r
        .keys
        .iter()
        .map(|k| snap.find(k).map(|s| s.key.clone()))
        .collect::<Result<HashSet<_>>>()?;
    let _lock = {
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(st.base.join("upstream.lock"))?;
        f.try_lock().context("已有上游检查在运行")?;
        f
    };
    for s in snap.skills.iter().filter(|s| {
        s.managed && s.github_owner.is_some() && (keys.is_empty() || keys.contains(&s.key))
    }) {
        if r.scope == "due"
            && s.check
                .as_ref()
                .is_some_and(|c| now() - c.checked < 12 * 3600)
        {
            continue;
        }
        let c = origin(&cc, s)
            .and_then(|info| inspect(s, &info, &mut trees))
            .unwrap_or_else(|e| Check {
                state: "error".into(),
                checked: now(),
                message: format!("{e:#}"),
                ..Default::default()
            });
        st.state.execute(
            "INSERT OR REPLACE INTO skill_checks VALUES(?,?,?)",
            params![s.key, s.source, serde_json::to_string(&c)?],
        )?;
        rows.push(json!({"key":s.key,"state":c.state,"message":c.message}));
    }
    Ok(json!({"checked":rows.len(),"items":rows}))
}

#[derive(Serialize)]
struct Target {
    agent: String,
    path: PathBuf,
    identity: String,
}
#[derive(Serialize)]
struct Update<'a> {
    dir: &'a str,
    key: &'a str,
    dst: &'a Path,
    agent: &'static str,
    skip: bool,
    note: String,
    origin: Origin,
    copies: Vec<Target>,
    check: &'a Check,
}
fn prepare<'a>(st: &Store, cc: &Connection, s: &'a Skill) -> Result<Update<'a>> {
    let c = s.check.as_ref().context("请先检查更新")?;
    ensure!(
        s.available
            && s.managed
            && c.state == "available"
            && s.issues.is_empty()
            && s.path == st.lib.join(&s.directory),
        "{} 暂不可更新，请检查本机状态",
        s.directory
    );
    let info = origin(cc, s)?;
    ensure!(
        tree(&s.path, None, false)? == c.local && tree(&s.path, None, true)? == info.baseline,
        "{} 在检查后被修改，请重新检查",
        s.directory
    );
    let mut copies = vec![];
    for l in &s.locations {
        if l.mode == "link" {
            ensure!(points_to(&l.path, &s.path), "链接已变化");
            continue;
        }
        let a = st.agent(&l.agent)?;
        check_root(st, a)?;
        ensure!(
            l.mode == "copy"
                && l.path == a.root.join(&s.directory)
                && tree(&l.path, None, false)? == c.local,
            "{} 有不同的本机副本，不覆盖",
            a.name
        );
        copies.push(Target {
            agent: l.agent.clone(),
            path: l.path.clone(),
            identity: packs::identity(&l.path)?,
        });
    }
    Ok(Update {
        key: &s.key,
        dir: &s.directory,
        dst: &s.path,
        agent: "",
        skip: false,
        note: format!(
            "{} · {}。备份后替换中央库和 {} 个一致副本，链接随主库生效",
            s.source,
            c.message,
            copies.len()
        ),
        origin: info,
        copies,
        check: c,
    })
}
fn apply(st: &Store, s: &Skill, u: &Update, archive: &[u8]) -> Result<Value> {
    let stage = tempfile::Builder::new()
        .prefix(".loom-update-")
        .tempdir_in(&st.lib)?;
    let new = stage.path().join("source");
    market::extract(archive, u.dir, &new, Some(&u.origin.folder))?;
    ensure!(
        fingerprint(&local_files(&new)?)? == u.check.remote,
        "上游内容与预览不一致，重新检查后再更新"
    );
    let hash_new = tree(&new, None, false)?;
    let ccs_new = tree(&new, None, true)?;
    let mut staged = vec![];
    for target in &u.copies {
        let temp = tempfile::Builder::new()
            .prefix(".loom-")
            .tempdir_in(target.path.parent().context("无效目录")?)?;
        ensure!(
            tree(&new, Some(&temp.path().join("item")), false)? == hash_new,
            "新副本校验失败"
        );
        staged.push(temp);
    }
    let _guard = packs::guard(st)?;
    st.guard()?;
    let mut db = Connection::open_with_flags(&st.db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute(
        "ATTACH DATABASE ? AS loom",
        [st.base.join("state.db").to_str().context("无效路径")?],
    )?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_schema(&tx)?;
    ensure!(
        json!(prepare(st, &tx, s)?) == json!(u),
        "本地部署发生变化，停止更新"
    );
    let id = s.key.strip_prefix("ccs:").context("无效安装记录")?;
    for a in st.agents.iter().filter(|a| a.db()) {
        let column = format!("enabled_{}", a.id);
        if tx
            .prepare("SELECT * FROM skills LIMIT 0")?
            .column_names()
            .contains(&column.as_str())
        {
            let on: bool = tx.query_row(
                &format!("SELECT {column} FROM skills WHERE id=?"),
                [id],
                |r| r.get(0),
            )?;
            ensure!(on == s.has(&a.id), "部署开关已变化");
        }
    }
    let backups = st.base.join("backups");
    fs::create_dir_all(&backups)?;
    let dir = tempfile::Builder::new()
        .prefix(&format!("{}-update-", now()))
        .tempdir_in(backups)?
        .keep();
    fs::write(
        dir.join("change.json"),
        serde_json::to_vec_pretty(&json!({"skill":s,"update":u}))?,
    )?;
    let mut moves = Moves {
        dir: dir.clone(),
        undo: vec![],
        committed: false,
    };
    moves.backup(u.dst, &u.check.local)?;
    moves.rename(&new, u.dst)?;
    for (t, tmp) in u.copies.iter().zip(&staged) {
        ensure!(
            packs::identity(&t.path)? == t.identity && tree(&t.path, None, false)? == u.check.local,
            "副本已变化"
        );
        let saved = dir.join(&t.agent);
        moves.rename(&t.path, &saved)?;
        ensure!(tree(&saved, None, false)? == u.check.local, "备份校验失败");
        moves.rename(&tmp.path().join("item"), &t.path)?;
        tx.execute(
            "UPDATE loom.deployments SET fingerprint=? WHERE path=? AND source=? AND fingerprint=?",
            params![hash_new, norm(&t.path), norm(u.dst), u.check.local],
        )?;
        packs::record(&tx, &t.path, u.key, &t.agent, "sync", "")?;
    }
    ensure!(tree(u.dst, None, false)? == hash_new, "新文件校验失败");
    ensure!(
        tx.execute(
            "UPDATE skills SET content_hash=?,updated_at=? WHERE id=? AND content_hash=?",
            params![ccs_new, now(), id, u.origin.baseline]
        )? == 1,
        "CCS 记录已变化"
    );
    let c = Check {
        state: "current".into(),
        message: "已是最新".into(),
        local: hash_new,
        remote: u.check.remote.clone(),
        checked: now(),
    };
    tx.execute(
        "INSERT OR REPLACE INTO loom.skill_checks VALUES(?,?,?)",
        params![s.key, s.source, serde_json::to_string(&c)?],
    )?;
    tx.commit()?;
    moves.committed = true;
    let _ = fs::write(dir.join("committed"), now().to_string());
    Ok(json!({"backup":dir,"actual":"updated"}))
}
pub fn run(st: &Store, snap: &Snapshot, r: &Request) -> Result<Value> {
    st.guard()?;
    ensure!(
        snap.blocked.is_none() && !r.keys.is_empty(),
        "需要选择可更新的技能"
    );
    let cc = st.read_ccs()?;
    let items = r
        .keys
        .iter()
        .map(|k| prepare(st, &cc, snap.find(k)?))
        .collect::<Result<Vec<_>>>()?;
    let token = hash(serde_json::to_vec(&items)?);
    if !r.apply {
        return Ok(json!({"token":token,"quick":false,"items":items}));
    }
    ensure!(r.token == token, "更新预览过期，请重新确认");
    let mut done = 0;
    let mut results = vec![];
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for item in &items {
        groups
            .entry((&item.origin.repo, &item.origin.branch))
            .or_default()
            .push(item)
    }
    for ((repo, branch), list) in groups {
        let downloaded = market::archive(repo, Some(branch));
        for u in list {
            let s = snap.find(u.key)?;
            let result = match &downloaded {
                Ok((_, bytes)) => apply(st, s, u, bytes),
                Err(e) => Err(anyhow::anyhow!("{e:#}")),
            };
            results.push(match result {
                Ok(detail) => {
                    done += 1;
                    json!({"dir":u.dir,"agent":"","detail":detail})
                }
                Err(e) => json!({"dir":u.dir,"agent":"","error":format!("{e:#}")}),
            });
        }
    }
    Ok(json!({"done":done,"failed":items.len()-done,"skipped":0,"results":results}))
}
