use crate::storage::*;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub skills: Vec<Skill>,
    pub packs: Vec<crate::packs::Pack>,
    pub agents: Vec<Agent>,
    pub library: PathBuf,
    pub state_dir: PathBuf,
    pub warnings: Vec<String>,
    pub blocked: Option<String>,
    pub mode: Mode,
    pub ccs_mode: String,
    pub autosync: bool,
    pub scanned: i64,
}
#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub key: String,
    pub directory: String,
    pub name: String,
    pub name_zh: String,
    pub name_digest: String,
    pub description: String,
    pub digest: String,
    pub zh: String,
    pub source: String,
    pub github_owner: Option<String>,
    pub path: PathBuf,
    pub managed: bool,
    pub ignored: bool,
    pub plugin: bool,
    pub archive: bool,
    pub available: bool,
    pub installed: i64,
    pub market_installs: Option<u64>,
    pub github_stars: Option<u64>,
    pub recent_installs: Option<u64>,
    pub recent_growth: Option<f64>,
    pub check: Option<crate::manage::upstream::Check>,
    pub updated: i64,
    pub enabled: Vec<String>,
    pub locations: Vec<Location>,
    pub issues: Vec<String>,
    pub group: String,
}
#[derive(Debug, Serialize)]
pub struct Location {
    pub agent: String,
    pub path: PathBuf,
    pub target: PathBuf,
    pub deployed: i64,
    pub estimated: bool,
    pub mode: String,
    pub status: String,
}
impl Snapshot {
    pub fn find(&self, key: &str) -> Result<&Skill> {
        if let Some(s) = self.skills.iter().find(|s| s.key == key) {
            return Ok(s);
        }
        let mut iter = self
            .skills
            .iter()
            .filter(|s| s.directory.eq_ignore_ascii_case(key));
        let s = iter.next().context("没有找到技能，请刷新列表")?;
        ensure!(
            iter.next().is_none(),
            "存在多个同名技能，请使用 list 返回的 key"
        );
        Ok(s)
    }
}
impl Skill {
    fn read(&mut self) {
        match document(&self.path) {
            Ok(raw) => {
                let (name, desc) = front(&raw);
                if !name.is_empty() {
                    self.name = name
                }
                if !desc.is_empty() {
                    self.description = desc
                }
                self.available = true;
            }
            Err(e) => self.issues.push(if self.managed {
                format!("中央副本不可用：{e}")
            } else {
                format!("链接失效或不可读：{e}")
            }),
        }
        if self.name.is_empty() {
            self.name = self.directory.clone()
        }
        self.digest = hash(&self.description);
    }
    pub fn has(&self, agent: &str) -> bool {
        self.enabled.iter().any(|a| a == agent)
    }
}

fn records(cc: &Connection, st: &Store) -> Result<Vec<Skill>> {
    let mut query =
        cc.prepare("SELECT * FROM skills ORDER BY installed_at DESC, directory COLLATE NOCASE")?;
    let names: HashSet<_> = query
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let flags: Vec<_> = st
        .agents
        .iter()
        .filter(|a| a.db())
        .map(|a| (&a.id, format!("enabled_{}", a.id)))
        .filter(|(_, col)| names.contains(col))
        .collect();
    Ok(query
        .query_map([], |row| {
            let string = |col: &str| row.get::<_, String>(col).unwrap_or_default();
            let (owner, repo) = (string("repo_owner"), string("repo_name"));
            let directory: String = row.get("directory")?;
            let mut enabled = Vec::new();
            for (id, col) in &flags {
                if row.get::<_, bool>(col.as_str())? {
                    enabled.push((*id).clone())
                }
            }
            Ok(Skill {
                key: format!("ccs:{}", row.get::<_, String>("id")?),
                name: string("name"),
                description: string("description"),
                github_owner: (!owner.is_empty()
                    && !repo.is_empty()
                    && matches!(string("repo_host").as_str(), "" | "github.com" | "github")
                    && (string("readme_url").is_empty()
                        || string("readme_url").starts_with("https://github.com/")))
                .then(|| owner.clone()),
                source: if owner.is_empty() || repo.is_empty() {
                    "本地导入".into()
                } else {
                    format!("{owner}/{repo}")
                },
                installed: row.get("installed_at").unwrap_or_default(),
                updated: row.get("updated_at").unwrap_or_default(),
                directory,
                managed: true,
                enabled,
                ..Default::default()
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn relation(st: &Store, path: &Path, src: &Path) -> Result<Option<String>> {
    Ok(st
        .state
        .query_row(
            "SELECT fingerprint FROM deployments WHERE path=? AND source=?",
            params![norm(path), norm(src)],
            |r| r.get(0),
        )
        .optional()?)
}
pub fn translation(st: &Store, key: &str, field: &str, digest: &str) -> Result<Option<String>> {
    Ok(st
        .state
        .query_row(
            "SELECT text FROM notes WHERE key=? AND field=? AND digest=?",
            params![key, field, digest],
            |r| r.get(0),
        )
        .optional()?)
}

// Names are separate from descriptions. A description update should not
// invalidate the short name, and a custom name belongs to one installation.
pub fn name_catalog() -> Result<HashMap<String, String>> {
    Ok(serde_json::from_str(include_str!("zh-names.json"))?)
}
/// Human/AI supplied Chinese short names for marketplace entries that are not
/// installed yet. Keys are lowercase "owner/repo/skillId".
pub fn market_names(db: &rusqlite::Connection) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    let mut q =
        db.prepare("SELECT key,text FROM notes WHERE field='name' AND key LIKE 'market:%'")?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, text) = row?;
        if let Some(k) = key.strip_prefix("market:") {
            map.insert(k.to_lowercase(), text);
        }
    }
    Ok(map)
}

pub fn scan(st: &Store) -> Result<Snapshot> {
    let mut warnings = vec![];
    let mut blocked = st.guard().err().map(|e| format!("{e:#}"));
    let mut skills = match st.read_ccs().and_then(|cc| records(&cc, st)) {
        Ok(list) => list,
        Err(e) => {
            blocked = Some(format!("未能读取 CCS 记录：{e:#}"));
            Vec::new()
        }
    };
    let mut index = HashMap::new();
    for (i, s) in skills.iter_mut().enumerate() {
        if !valid_dir(&s.directory) {
            s.issues.push("CCS 目录名无效".into());
            continue;
        }
        if index.insert(s.directory.to_lowercase(), i).is_some() {
            blocked = Some("CCS 存在重复目录记录，已暂停写入".into());
        }
        s.path = st.lib.join(&s.directory);
        if stat(&s.path).ok().flatten().is_some_and(|m| link(&m)) {
            s.issues.push("中央目录自身是链接，暂停管理".into());
            continue;
        }
        s.read();
    }
    let mut external: HashMap<String, usize> = HashMap::new();
    let mut roots = st.agents.clone();
    roots.push(Agent {
        id: "library".into(),
        name: "中央库未登记".into(),
        root: st.lib.clone(),
        kind: "read".into(),
        detected: true,
    });
    for a in roots {
        let entries = match fs::read_dir(&a.root) {
            Ok(read) => read,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    warnings.push(format!("{}：{e}", a.root.display()));
                }
                continue;
            }
        };
        for entry in entries {
            let de = match entry {
                Ok(d) => d,
                Err(e) => {
                    warnings.push(e.to_string());
                    continue;
                }
            };
            let name = de.file_name().to_string_lossy().to_string();
            if !valid_dir(&name) {
                continue;
            }
            let path = de.path();
            let found = index.get(&name.to_lowercase()).copied();
            if a.id == "library" && found.is_some() {
                continue;
            }
            let meta = match stat(&path) {
                Ok(Some(m)) => m,
                Ok(None) => continue,
                Err(e) => {
                    warnings.push(format!("{e:#}"));
                    continue;
                }
            };
            let is_link = link(&meta);
            if !is_link && !meta.is_dir() {
                continue;
            }
            let target = resolved(&path);
            let (deployed, estimated) =
                crate::packs::deployed(&st.state, &path, &meta).unwrap_or_default();
            let mut loc = Location {
                deployed,
                estimated,
                agent: a.id.clone(),
                path: path.clone(),
                target: target.clone(),
                mode: if is_link { "link" } else { "folder" }.into(),
                status: "external".into(),
            };
            if let Some(i) = found.filter(|_| a.id != "magpie") {
                let s = &mut skills[i];
                let expected = s.has(&a.id);
                let known = relation(st, &path, &s.path)?;
                let direct = is_link && points_to(&path, &s.path);
                let mut attach = direct;
                if direct {
                    loc.status = if !s.available {
                        "broken"
                    } else if a.db() && !expected {
                        "untracked"
                    } else if known.is_some() {
                        "managed"
                    } else {
                        "linked"
                    }
                    .into();
                    if a.db() && !expected {
                        s.issues.push(format!("{} 有链接，但 CCS 开关已关", a.name));
                    }
                } else if !is_link && (expected || known.is_some() || a.kind == "direct") {
                    let current = tree(&path, None, false).ok();
                    let source = if s.available {
                        tree(&s.path, None, false).ok()
                    } else {
                        None
                    };
                    if known.as_deref().is_some_and(|v| v != "link") {
                        attach = true;
                        loc.status = if current != known {
                            "modified"
                        } else if source.is_none() {
                            "broken"
                        } else if a.db() && !expected {
                            "untracked"
                        } else if current != source {
                            "outdated"
                        } else {
                            "managed"
                        }
                        .into();
                        match loc.status.as_str() {
                            "modified" => s
                                .issues
                                .push(format!("{} 副本已被修改，保留原文件", a.name)),
                            "outdated" => s.issues.push(format!("{} 副本待更新", a.name)),
                            "untracked" => {
                                s.issues.push(format!("{} 副本与 CCS 开关不一致", a.name))
                            }
                            "broken" => s.issues.push(format!("{} 的源目录不可用", a.name)),
                            _ => (),
                        }
                    } else if (expected || a.kind == "direct")
                        && current.is_some()
                        && source == current
                    {
                        // Pi/Omp have no desired-state flags: an identical native copy is
                        // already active. Adopt it as verified so it can be toggled safely.
                        // Differing external folders stay locked and are never overwritten.
                        attach = true;
                        loc.status = "verified".into();
                        if a.kind == "direct" && !s.enabled.contains(&a.id) {
                            s.enabled.push(a.id.clone());
                        }
                    }
                    if attach {
                        loc.mode = "copy".into();
                    }
                }
                if attach {
                    s.locations.push(loc);
                    continue;
                }
                if expected || known.is_some() {
                    s.issues
                        .push(format!("{} 同名位置由外部占用，未接管", a.name));
                }
            }
            if !is_link && !path.join("SKILL.md").is_file() {
                continue;
            }
            let identity = norm(&target);
            let idx = *external.entry(identity.clone()).or_insert_with(|| {
                let parent = target.parent().unwrap_or(&target);
                let group = norm(parent);
                let plugin = parent.components().any(|part| {
                    matches!(
                        part.as_os_str().to_string_lossy().to_lowercase().as_str(),
                        "node_modules" | ".dsh" | "ego" | "plugins"
                    )
                });
                let source = if let Some(package) = parent
                    .ancestors()
                    .find(|p| p.parent().is_some_and(|d| d.ends_with("node_modules")))
                {
                    package
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                } else if plugin && identity.contains("ego") {
                    "Ego Browser".to_owned()
                } else if plugin {
                    "外部工具".to_owned()
                } else if target.starts_with(&st.agent("magpie").unwrap().root) {
                    "喜鹊旧库".to_owned()
                } else {
                    a.name.clone()
                };
                let mut skill = Skill {
                    key: format!("ext:{}", &hash(&identity)[..24]),
                    directory: name,
                    plugin,
                    source,
                    group,
                    path: target,
                    archive: true,
                    ..Default::default()
                };
                skill.read();
                skills.push(skill);
                skills.len() - 1
            });
            let ext = &mut skills[idx];
            ext.archive &= a.kind == "archive";
            if !ext.available {
                loc.status = "broken".into()
            }
            ext.locations.push(loc);
        }
    }
    let ignored = st
        .state
        .prepare("SELECT key FROM ignored")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    let seed: HashMap<String, String> = serde_json::from_str(include_str!("zh.json"))?;
    let names = name_catalog()?;
    let totals = crate::boards::totals(&st.state).unwrap_or_default();
    let counts = crate::boards::cached_counts(&st.state).unwrap_or_default();
    let repo_stars = crate::github::cached_stars(&st.state).unwrap_or_default();
    let recent_stats = crate::boards::recent_stats(&st.state).unwrap_or_default();
    for s in &mut skills {
        for id in &s.enabled {
            if !s.locations.iter().any(|l| &l.agent == id)
                && !s
                    .issues
                    .iter()
                    .any(|msg| msg.starts_with(&st.agent(id).unwrap().name))
            {
                s.issues
                    .push(format!("{} 开关已开，目录中未找到", st.agent(id)?.name));
            }
        }
        s.ignored = !s.managed && (ignored.contains(&s.key) || ignored.contains(&s.group));
        if s.github_owner.is_some() {
            s.check = crate::manage::upstream::load(st, s)?;
            let key = format!("{}/{}", s.source, s.directory).to_lowercase();
            s.market_installs = totals
                .get(&key)
                .copied()
                .or_else(|| counts.get(&key).copied().flatten());
            s.github_stars = repo_stars.get(&s.source.to_lowercase()).copied();
            if let Some((recent, growth)) = recent_stats.get(&key).copied() {
                s.recent_installs = recent;
                s.recent_growth = growth;
            }
        }
        s.name_digest = hash(&s.name);
        s.name_zh = translation(st, &s.key, "name", &s.name_digest)?
            .or_else(|| names.get(&s.name.to_lowercase()).cloned())
            .filter(|text| text != &s.name)
            .unwrap_or_default();
        s.zh = translation(st, &s.key, "description", &s.digest)?
            .or_else(|| seed.get(&s.digest).cloned())
            .unwrap_or_default();
    }
    Ok(Snapshot {
        packs: crate::packs::list(&st.state)?,
        skills,
        agents: st.agents.clone(),
        library: st.lib.clone(),
        state_dir: st.base.clone(),
        warnings,
        blocked,
        mode: st.mode,
        ccs_mode: st.ccs_mode.clone(),
        autosync: st.autosync,
        scanned: now(),
    })
}
