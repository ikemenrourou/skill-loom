use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn plain_component(s: &str) -> bool {
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && s.len() <= 240
        && !s.contains(['/', '\\', '<', '>', ':', '"', '|', '?', '*'])
        && !s.chars().any(char::is_control)
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem.ends_with([
                '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
            ]))
}
pub fn valid_dir(s: &str) -> bool {
    plain_component(s) && !s.starts_with('.') && !s.starts_with(' ')
}

pub fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}
pub fn stat(p: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(p) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("无法检查 {}", p.display())),
    }
}
pub fn norm(p: &Path) -> String {
    let s = p.to_string_lossy();
    #[cfg(windows)]
    {
        s.trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}
pub fn resolved(p: &Path) -> PathBuf {
    let p = p
        .canonicalize()
        .or_else(|_| fs::read_link(p).map(|t| p.parent().unwrap_or(p).join(t)))
        .unwrap_or_else(|_| p.to_owned());
    #[cfg(windows)]
    if let Some(t) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && t.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(t);
    }
    p
}
pub fn points_to(p: &Path, src: &Path) -> bool {
    let Ok(t) = fs::read_link(p) else {
        return false;
    };
    let dest = p.parent().unwrap_or(p).join(t);
    norm(&dest) == norm(src) && norm(&resolved(p)) == norm(&resolved(src))
}

// No traversal through nested junctions, including hidden directories. The full
// snapshot is for copy ownership; CCS's update fingerprint has different rules.
pub fn tree(root: &Path, copy_to: Option<&Path>, ccs: bool) -> Result<String> {
    fn walk(
        root: &Path,
        dir: &Path,
        entries: &mut Vec<(PathBuf, bool)>,
        ccs: bool,
        depth: u32,
    ) -> Result<()> {
        ensure!(
            depth < 64 && !link(&fs::symlink_metadata(dir)?),
            "拒绝跟随目录内的链接或过深目录：{}",
            dir.display()
        );
        for child in fs::read_dir(dir)? {
            let p = child?.path();
            let md = fs::symlink_metadata(&p)?;
            let n = p
                .file_name()
                .and_then(|s| s.to_str())
                .context("文件名不可读")?;
            ensure!(
                plain_component(n) && !link(&md) && (md.is_file() || md.is_dir()),
                "不能安全处理：{}",
                p.display()
            );
            if ccs && (n.starts_with('.') || n == "__pycache__" || n.ends_with(".pyc")) {
                continue;
            }
            ensure!(entries.len() < 50000, "文件数超过限制");
            entries.push((p.strip_prefix(root)?.to_owned(), md.is_dir()));
            if md.is_dir() {
                walk(root, &p, entries, ccs, depth + 1)?;
            }
        }
        Ok(())
    }
    let mut entries = Vec::new();
    walk(root, root, &mut entries, ccs, 0)?;
    entries.sort();
    let mut h = Sha256::new();
    let mut total = 0u64;
    if let Some(to) = copy_to {
        fs::create_dir(to)?;
    }
    for (rel, dir) in entries {
        if ccs && dir {
            continue;
        }
        let p = root.join(&rel);
        let meta = fs::symlink_metadata(&p)?;
        ensure!(!link(&meta) && meta.is_dir() == dir, "文件在读取期间变化");
        if !ccs {
            h.update([dir as u8]);
        }
        h.update(rel.to_string_lossy().replace('\\', "/"));
        h.update([0]);
        if dir {
            if let Some(to) = copy_to {
                fs::create_dir(to.join(&rel))?;
            }
            continue;
        }
        total = total.saturating_add(meta.len());
        ensure!(total <= 1024 * 1024 * 1024, "单个技能超过 1 GiB");
        if !ccs {
            h.update(meta.len().to_le_bytes());
        }
        let mut f = fs::File::open(&p)?;
        let mut buf = [0; 65536];
        let mut out = copy_to
            .map(|to| fs::File::create_new(to.join(&rel)))
            .transpose()?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            if let Some(ref mut out) = out {
                std::io::Write::write_all(out, &buf[..n])?;
            }
        }
        #[cfg(unix)]
        if let Some(to) = copy_to {
            fs::set_permissions(to.join(&rel), meta.permissions())?;
        }
        h.update([0]);
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn document(path: &Path) -> Result<String> {
    let p = path.join("SKILL.md");
    let meta = fs::symlink_metadata(&p).context("找不到 SKILL.md")?;
    ensure!(
        meta.is_file() && !link(&meta) && meta.len() <= 2097152,
        "SKILL.md 不是普通文件或超过 2 MiB"
    );
    let mut raw = String::new();
    fs::File::open(p)?.take(2097153).read_to_string(&mut raw)?;
    ensure!(raw.len() <= 2097152, "SKILL.md 太大");
    Ok(raw.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

pub fn front(raw: &str) -> (String, String) {
    let Some(raw) = raw.strip_prefix("---\n") else {
        return Default::default();
    };
    let Some((head, _)) = raw.split_once("\n---") else {
        return Default::default();
    };
    let yaml = serde_yaml::from_str::<serde_yaml::Value>(head).ok();
    let get = |k: &str| -> String {
        if let Some(s) = yaml
            .as_ref()
            .and_then(|v| v.get(k))
            .and_then(|v| v.as_str())
        {
            return s.trim().into();
        }
        // Some skill authors leave a colon in an unquoted plain scalar.
        let prefix = format!("{k}:");
        let mut lines = head.lines();
        let Some(s) = lines.find_map(|line| line.strip_prefix(&prefix)) else {
            return String::new();
        };
        std::iter::once(s.trim().trim_matches(['\'', '"', '|', '>']))
            .chain(
                lines
                    .take_while(|s| s.starts_with([' ', '\t']))
                    .map(str::trim),
            )
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .into()
    };
    (get("name"), get("description"))
}

#[derive(Clone, Serialize, Debug)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub kind: String,
    pub detected: bool,
}
impl Agent {
    pub fn db(&self) -> bool {
        self.kind == "ccs"
    }
    pub fn writable(&self) -> bool {
        self.db() || self.kind == "direct"
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    Symlink,
    Copy,
}

pub struct Store {
    pub base: PathBuf,
    pub lib: PathBuf,
    pub db: PathBuf,
    pub agents: Vec<Agent>,
    pub state: Connection,
    pub ccs_mode: String,
    pub blocked: Option<String>,
    pub mode: Mode,
    pub autosync: bool,
}
impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        let cc = home.join(".cc-switch");
        let base = home.join(".skillsmgr");
        let lib = cc.join("skills");
        let db = cc.join("cc-switch.db");
        let cfg = fs::read(cc.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_slice::<Value>(&s).ok())
            .unwrap_or(Value::Null);
        let ccs_mode = cfg["skillSyncMethod"].as_str().unwrap_or("auto").to_owned();
        let mut blocked = if !cfg.is_object()
            || cfg["skillStorageLocation"]
                .as_str()
                .is_some_and(|v| v != "cc_switch")
        {
            Some("无法确认 CCS 私有库设置，已关闭部署和安装。".into())
        } else {
            None
        };
        let mut agents = Vec::new();
        for (id, label, default, kind) in [
            ("claude", "Claude Code", ".claude", "ccs"),
            ("codex", "Codex", ".codex", "ccs"),
            ("pi", "Pi", ".pi/agent", "direct"),
            ("gemini", "Gemini CLI", ".gemini", "ccs"),
            ("opencode", "OpenCode", ".config/opencode", "ccs"),
            ("agy", "Antigravity", ".gemini/config", "ccs"),
            ("grokbuild", "Grok Build", ".grok", "ccs"),
            ("zcode", "ZCode", ".zcode", "ccs"),
            ("hermes", "Hermes", ".hermes", "ccs"),
            ("dsh", "DSH", ".dsh", "ccs"),
            ("omp", "Omp", ".omp/agent", "direct"),
            ("kimi", "Kimi", ".kimi", "ccs"),
            ("copilot", "Copilot", ".copilot", "ccs"),
            ("mcode", "MiniMax", ".minimax", "ccs"),
            ("workbuddy", "WorkBuddy", ".workbuddy", "ccs"),
            ("codebuddy", "CodeBuddy", ".codebuddy", "ccs"),
            ("qoder", "Qoder", ".qoder", "ccs"),
            ("cursor", "Cursor", ".cursor", "direct"),
            ("qwen", "Qwen", ".qwen", "direct"),
            ("windsurf", "Windsurf", ".codeium/windsurf", "direct"),
            ("openclaw", "OpenClaw", ".openclaw", "read"),
            ("agents", "共享目录", ".agents", "shared"),
            ("magpie", "喜鹊旧库", ".config/magpie/library", "archive"),
        ] {
            let key = format!("{}ConfigDir", if id == "grokbuild" { "grok" } else { id });
            let mut parent = cfg[&key]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(default));
            if id == "agy" && cfg[&key].is_string() {
                parent.push("config");
            }
            if !parent.is_absolute() {
                blocked = Some(format!("无法确认 {label} 的目录覆盖设置"));
                continue;
            }
            let root = parent.join("skills");
            agents.push(Agent {
                id: id.into(),
                name: label.into(),
                detected: root.is_dir() || parent.is_dir(),
                root,
                kind: kind.into(),
            });
        }
        fs::create_dir_all(&base)?;
        ensure!(!link(&fs::symlink_metadata(&base)?), "状态目录不能是链接");
        let state = Connection::open(base.join("state.db"))?;
        state.busy_timeout(Duration::from_secs(3))?;
        state.execute_batch("CREATE TABLE IF NOT EXISTS notes (key TEXT,field TEXT,digest TEXT,text TEXT, PRIMARY KEY(key,field,digest));
           CREATE TABLE IF NOT EXISTS ignored (key TEXT PRIMARY KEY);
           CREATE TABLE IF NOT EXISTS deployments (path TEXT PRIMARY KEY,source TEXT NOT NULL, fingerprint TEXT NOT NULL);
           CREATE TABLE IF NOT EXISTS avatars (owner TEXT PRIMARY KEY, bytes BLOB NOT NULL, fetched INTEGER NOT NULL);
           CREATE TABLE IF NOT EXISTS skill_packs (name TEXT PRIMARY KEY, skills TEXT NOT NULL, agents TEXT NOT NULL);
           CREATE TABLE IF NOT EXISTS pack_claims (pack TEXT NOT NULL, skill TEXT NOT NULL, agent TEXT NOT NULL, path TEXT NOT NULL, identity TEXT NOT NULL, PRIMARY KEY(pack,skill,agent));
           CREATE TABLE IF NOT EXISTS placement_events (path TEXT PRIMARY KEY, identity TEXT NOT NULL, deployed INTEGER NOT NULL);
           CREATE TABLE IF NOT EXISTS market_boards (view TEXT PRIMARY KEY, fetched INTEGER NOT NULL, content TEXT NOT NULL);
           CREATE TABLE IF NOT EXISTS market_counts (key TEXT PRIMARY KEY, installs INTEGER, fetched INTEGER NOT NULL);
           CREATE TABLE IF NOT EXISTS github_cache (key TEXT PRIMARY KEY, fetched INTEGER NOT NULL, content TEXT NOT NULL);
           CREATE TABLE IF NOT EXISTS skill_checks (skill TEXT PRIMARY KEY, source TEXT NOT NULL, result TEXT NOT NULL);
           CREATE TABLE IF NOT EXISTS prefs (key TEXT PRIMARY KEY,value TEXT);")?;
        state.execute(
            "DELETE FROM market_boards WHERE view IN ('trending','hot')",
            [],
        )?;
        let pref = |k: &str| {
            state
                .query_row("SELECT value FROM prefs WHERE key=?", [k], |row| {
                    row.get::<_, String>(0)
                })
                .ok()
        };
        let mode = match pref("method").as_deref() {
            Some("symlink") => Mode::Symlink,
            Some("copy") => Mode::Copy,
            _ => Mode::Auto,
        };
        let autosync = pref("auto").as_deref() != Some("false");
        Ok(Self {
            base,
            lib,
            db,
            agents,
            state,
            blocked,
            ccs_mode,
            mode,
            autosync,
        })
    }
    pub fn agent(&self, id: &str) -> Result<&Agent> {
        self.agents
            .iter()
            .find(|a| a.id == id)
            .context("未知 Agent")
    }
    pub fn read_ccs(&self) -> Result<Connection> {
        Connection::open_with_flags(&self.db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .context("无法只读打开 CC Switch 数据库")
    }
    pub fn guard(&self) -> Result<()> {
        if let Some(msg) = &self.blocked {
            bail!("{msg}")
        }
        for p in [&self.lib, &self.db] {
            ensure!(
                !link(&fs::symlink_metadata(p)?),
                "CCS 库路径为链接，已拒绝写入"
            );
        }
        let cc = self.read_ccs()?;
        check_schema(&cc)?;
        Ok(())
    }
}
pub fn check_schema(db: &Connection) -> Result<()> {
    let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(v == 31, "CC Switch 数据库版本 {v} 尚未验证，只读模式");
    db.prepare("SELECT id,directory,name,description,installed_at,updated_at,content_hash,repo_owner,repo_name,repo_branch,repo_host,readme_url,enabled_claude,enabled_codex FROM skills LIMIT 0")?;
    Ok(())
}
