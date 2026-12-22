mod boards;
mod github;
mod inventory;
mod manage;
mod market;
mod packs;
mod storage;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use inventory::{scan, translation};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use storage::{Mode, Store, document, hash};

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub op: String,
    pub keys: Vec<String>,
    pub agents: Vec<String>,
    pub scope: String,
    pub query: String,
    pub source: String,
    pub field: String,
    pub text: String,
    pub digest: String,
    pub mode: Option<Mode>,
    pub autosync: Option<bool>,
    pub token: String,
    pub apply: bool,
    pub limit: Option<usize>,
}

fn limit_items(mut value: Value, limit: Option<usize>) -> Value {
    if let Some(n) = limit
        && let Some(items) = value.get_mut("items").and_then(Value::as_array_mut)
    {
        items.truncate(n);
    }
    value
}
fn dispatch_at(req: Request, home: &Path) -> Result<Value> {
    let st = Store::open(home)?;
    if req.op == "search" {
        let mut items = market::search(&req.query)?;
        let names = crate::inventory::market_names(&st.state).unwrap_or_default();
        for hit in &mut items {
            let key = format!("{}/{}", hit.source, hit.skill_id).to_lowercase();
            if let Some(text) = names.get(&key) {
                hit.name_zh = text.clone();
            }
        }
        if let Some(n) = req.limit {
            items.truncate(n);
        }
        return Ok(json!(items));
    }
    if req.op == "translate-market" {
        ensure!(!req.text.trim().is_empty(), "译文不能为空");
        let source = req.source.trim();
        ensure!(
            source.contains('/') && !source.contains(char::is_whitespace),
            "请提供 owner/repo"
        );
        ensure!(
            req.keys.len() == 1 && !req.keys[0].trim().is_empty(),
            "请提供 skillId"
        );
        let skill_id = req.keys[0].trim();
        let normalized = format!("{source}/{skill_id}").to_lowercase();
        let digest = hash(&normalized);
        st.state.execute(
            "INSERT OR REPLACE INTO notes VALUES(?,?,?,?)",
            params![
                format!("market:{normalized}"),
                "name",
                digest,
                req.text.trim()
            ],
        )?;
        return Ok(json!({"ok":true}));
    }
    if req.op == "board" {
        return Ok(limit_items(
            boards::board(&st.state, &req.scope, req.query == "refresh")?,
            req.limit,
        ));
    }
    if matches!(
        req.op.as_str(),
        "github-board" | "github-repo" | "github-skills" | "github-stars" | "translate-repo"
    ) {
        return Ok(limit_items(github::dispatch(&st, &req)?, req.limit));
    }
    if req.op == "packs" {
        return Ok(json!(packs::list(&st.state)?));
    }
    if req.op == "avatar" {
        return Ok(json!(market::avatar(&st.state, &req.source)?));
    }
    if req.op == "settings" {
        let tx = st.state.unchecked_transaction()?;
        for (k, v) in [
            ("method", req.mode.map(|m| json!(m))),
            ("auto", req.autosync.map(|a| json!(a))),
        ] {
            if let Some(v) = v {
                tx.execute(
                    "INSERT OR REPLACE INTO prefs VALUES(?,?)",
                    params![
                        k,
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    ],
                )?;
            }
        }
        tx.commit()?;
        return Ok(json!({"ok":true}));
    }
    let mut snapshot = scan(&st)?;
    match req.op.as_str() {
        "list" => {
            let q = req.query.trim().to_lowercase();
            ensure!(
                matches!(
                    req.scope.as_str(),
                    "" | "all"
                        | "managed"
                        | "external"
                        | "ignored"
                        | "issues"
                        | "missing-zh"
                        | "missing-name"
                ),
                "未知范围"
            );
            snapshot.skills.retain(|s| {
                let matches = match req.scope.as_str() {
                    "managed" => s.managed,
                    "external" => !s.managed && !s.ignored,
                    "ignored" => s.ignored,
                    "issues" => !s.issues.is_empty(),
                    "missing-name" => {
                        s.name_zh.is_empty()
                            && !s
                                .name
                                .chars()
                                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
                    }
                    "missing-zh" => {
                        s.zh.is_empty()
                            && !s
                                .description
                                .chars()
                                .take(12)
                                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
                    }
                    _ => true,
                };
                matches
                    && (req.agents.is_empty()
                        || s.locations.iter().any(|l| req.agents.contains(&l.agent)))
                    && (q.is_empty()
                        || [
                            &s.name,
                            &s.name_zh,
                            &s.directory,
                            &s.source,
                            &s.description,
                            &s.zh,
                        ]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&q)))
            });
            if let Some(n) = req.limit {
                snapshot.skills.truncate(n);
            }
            Ok(serde_json::to_value(snapshot)?)
        }
        #[cfg(windows)]
        "folder" => {
            ensure!(req.keys.len() == 1, "请选择一个技能");
            let s = snapshot.find(&req.keys[0])?;
            ensure!(
                s.available && s.path.is_absolute() && s.path.is_dir(),
                "技能目录不可用"
            );
            std::process::Command::new("explorer.exe")
                .arg(&s.path)
                .spawn()?;
            Ok(json!({"ok":true}))
        }
        "show" | "translate" => {
            ensure!(req.keys.len() == 1, "请指定一个技能");
            let s = snapshot.find(&req.keys[0])?;
            let body = req.field == "body" || req.op == "show";
            let raw = if body {
                ensure!(s.available, "没有可读的中央副本或外部文件");
                document(&s.path)?
            } else {
                String::new()
            };
            let (field, digest) = if body {
                ("body", hash(&raw))
            } else {
                match req.field.as_str() {
                    "name" => ("name", s.name_digest.clone()),
                    "" | "description" => ("description", s.digest.clone()),
                    _ => bail!("field 只能是 name / description / body"),
                }
            };
            if req.op == "show" {
                return Ok(
                    json!({"skill":s,"body":raw,"bodyDigest":digest,"bodyZh":translation(&st,&s.key,"body",&digest)?}),
                );
            }
            if field == "name" {
                let name = req.text.trim();
                ensure!(
                    name.chars().count() <= 48 && !name.chars().any(char::is_control),
                    "中文名需为不超过 48 字的单行文本"
                );
            }
            ensure!(
                !req.text.trim().is_empty() && req.text.len() <= 4 * 1024 * 1024,
                "译文为空或过长"
            );
            ensure!(
                req.digest == digest,
                "原文已变化或没有提供 digest；重新读取后再保存"
            );
            st.state.execute(
                "INSERT OR REPLACE INTO notes VALUES(?,?,?,?)",
                params![s.key, field, digest, req.text.trim()],
            )?;
            Ok(json!({"key":s.key,"ok":true}))
        }
        "ignore" | "restore" => {
            ensure!(!req.keys.is_empty(), "未选择外部技能");
            let tx = st.state.unchecked_transaction()?;
            for key in &req.keys {
                let s = snapshot.find(key)?;
                ensure!(!s.managed, "不能忽略中央库技能");
                if req.op == "ignore" {
                    tx.execute(
                        "INSERT OR IGNORE INTO ignored VALUES(?)",
                        [if req.scope == "source" {
                            &s.group
                        } else {
                            &s.key
                        }],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM ignored WHERE key=? OR key=?",
                        params![s.key, s.group],
                    )?;
                }
            }
            tx.commit()?;
            Ok(json!({"ok":true}))
        }
        "install-counts" => boards::resolve_counts(&st, &snapshot),
        "check-updates" => manage::upstream::check(&st, &snapshot, &req),
        "update" => manage::upstream::run(&st, &snapshot, &req),
        "resync" | "remove" => manage::run(&st, &snapshot, &req),
        "pack-save" | "pack-delete" => packs::change(&st, &snapshot, &req),
        "enable" | "disable" | "sync" | "import" | "install" | "autofollow" | "pack-on"
        | "pack-off" => manage::run(&st, &snapshot, &req),
        _ => bail!("未知操作：{}", req.op),
    }
}

pub fn dispatch(req: Request) -> Result<Value> {
    dispatch_at(req, &std::env::home_dir().context("无法定位用户主目录")?)
}

#[tauri::command]
async fn execute(request: Request) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || dispatch(request).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![execute])
        .run(tauri::generate_context!())
        .expect("Skill Loom 无法启动");
}
