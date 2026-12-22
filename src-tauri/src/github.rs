//! GitHub discovery and repository health signals. Unauthenticated GitHub API
//! allows only 60 requests/hour, so all responses are cached and failures keep
//! serving the last good data.
use crate::market;
use crate::storage::{Store, front, hash, now};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::time::Duration;
use zip::ZipArchive;

const DISCOVER_TTL: i64 = 12 * 3600;
const REPO_TTL: i64 = 24 * 3600;
const DISCOVER_DAYS: i64 = 180;
const MIN_STARS: u64 = 200;

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub source: String,
    pub name: String,
    pub description: String,
    pub stars: u64,
    pub forks: u64,
    pub created: i64,
    pub pushed: i64,
    pub archived: bool,
    pub topics: Vec<String>,
    pub velocity: f64,
    pub age_days: i64,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    full_name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    forks_count: u64,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    pushed_at: String,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    fork: bool,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    topics: Vec<String>,
}

fn parse_iso(s: &str) -> Option<i64> {
    fn num(s: &str, a: usize, b: usize) -> Option<i64> {
        s.get(a..b)?.parse().ok()
    }
    if s.len() < 20 || !s.ends_with('Z') {
        return None;
    }
    let (y, m, d) = (num(s, 0, 4)?, num(s, 5, 7)?, num(s, 8, 10)?);
    let (h, mi, se) = (num(s, 11, 13)?, num(s, 14, 16)?, num(s, 17, 19)?);
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + se)
}

fn format_date(ts: i64) -> String {
    let days = ts.div_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn info_from_item(item: SearchItem) -> Option<RepoInfo> {
    let created = parse_iso(&item.created_at)?;
    let pushed = parse_iso(&item.pushed_at).unwrap_or(created);
    let age_days = ((now() - created) / 86400).max(1);
    let velocity = item.stargazers_count as f64 / age_days as f64;
    let name = item
        .full_name
        .split_once('/')
        .map(|(_, r)| r.to_owned())
        .unwrap_or_else(|| item.full_name.clone());
    Some(RepoInfo {
        source: item.full_name,
        name,
        description: item.description.unwrap_or_default().trim().to_owned(),
        stars: item.stargazers_count,
        forks: item.forks_count,
        created,
        pushed,
        archived: item.archived,
        topics: item.topics,
        velocity,
        age_days,
    })
}

fn client() -> Result<reqwest::blocking::Client> {
    market::client(true)
}

fn api_json(r: reqwest::blocking::Response, max: u64) -> Result<Value> {
    let status = r.status().as_u16();
    if matches!(status, 403 | 429) {
        bail!("GitHub API 请求受限（匿名每小时 60 次），请稍后再试");
    }
    ensure!(status != 404, "GitHub 仓库不存在或不可访问");
    let bytes = market::response(r, max)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn search(query: &str) -> Result<Vec<RepoInfo>> {
    let r = client()?
        .get("https://api.github.com/search/repositories")
        .query(&[
            ("q", query),
            ("sort", "stars"),
            ("order", "desc"),
            ("per_page", "30"),
        ])
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(18))
        .send()
        .context("连接 GitHub 失败")?;
    let value = api_json(r, 3 * 1024 * 1024)?;
    let res: SearchResponse = serde_json::from_value(value)?;
    Ok(res
        .items
        .into_iter()
        .filter(|i| !i.fork && !i.archived && !i.disabled)
        .filter_map(info_from_item)
        .collect())
}

fn cache_get(db: &Connection, key: &str) -> Result<Option<(i64, Value)>> {
    let row = db
        .query_row(
            "SELECT fetched,content FROM github_cache WHERE key=?",
            [key],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(at, raw)| serde_json::from_str(&raw).ok().map(|v| (at, v))))
}

fn cache_put(db: &Connection, key: &str, value: &Value) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO github_cache VALUES(?,?,?)",
        params![key, now(), serde_json::to_string(value)?],
    )?;
    Ok(())
}

pub fn cached_stars(db: &Connection) -> Result<HashMap<String, u64>> {
    let mut map = HashMap::new();
    let mut q = db.prepare("SELECT key,content FROM github_cache WHERE key LIKE 'repo:%'")?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, raw) = row?;
        if let Ok(value) = serde_json::from_str::<Value>(&raw)
            && let Some(stars) = value.get("stars").and_then(Value::as_u64)
        {
            map.insert(
                key.strip_prefix("repo:").unwrap_or(&key).to_lowercase(),
                stars,
            );
        }
    }
    Ok(map)
}
fn repo_desc_zh(db: &Connection, source: &str, description: &str) -> Result<Option<String>> {
    if description.trim().is_empty() {
        return Ok(None);
    }
    let key = format!("repo-desc:{}", source.to_lowercase());
    Ok(db
        .query_row(
            "SELECT text FROM notes WHERE key=? AND field='description' AND digest=?",
            params![key, hash(description)],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
}
fn enrich_repo(db: &Connection, value: &mut Value) -> Result<()> {
    let Some(obj) = value.as_object_mut() else {
        return Ok(());
    };
    let source = obj
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(text) = repo_desc_zh(db, &source, &description)? {
        obj.insert("descriptionZh".into(), json!(text));
    } else {
        obj.remove("descriptionZh");
    }
    Ok(())
}
fn enrich_repos(db: &Connection, value: &mut Value) -> Result<()> {
    if let Some(items) = value.as_array_mut() {
        for item in items {
            enrich_repo(db, item)?;
        }
    }
    Ok(())
}
fn seed_repo_cache(db: &Connection, value: &Value) -> Result<()> {
    if let Some(items) = value.as_array() {
        for item in items {
            let Some(source) = item.get("source").and_then(Value::as_str) else {
                continue;
            };
            let key = format!("repo:{}", source.to_lowercase());
            if cache_get(db, &key)?.is_none() {
                cache_put(db, &key, item)?;
            }
        }
    }
    Ok(())
}
pub fn stars(st: &Store, sources: &[String], force: bool) -> Result<Value> {
    let mut seen = HashSet::new();
    let mut checked = 0;
    let mut errors = Vec::new();
    for source in sources {
        let source = source.trim();
        if !seen.insert(source.to_lowercase()) {
            continue;
        }
        if checked >= 60 {
            errors.push("一次最多查询 60 个仓库".into());
            break;
        }
        checked += 1;
        if let Err(e) = repo(st, source, force) {
            errors.push(format!("{source}: {e:#}"));
        }
    }
    Ok(json!({"checked": checked, "errors": errors}))
}
pub fn translate_repo(st: &Store, source: &str, text: &str) -> Result<Value> {
    let source = source.trim();
    ensure!(!text.trim().is_empty(), "译文不能为空");
    let info = repo(st, source, false)?;
    let description = info
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    ensure!(!description.is_empty(), "这个仓库没有简介，无法保存译文");
    let key = format!("repo-desc:{}", source.to_lowercase());
    let digest = hash(description);
    st.state.execute(
        "INSERT OR REPLACE INTO notes VALUES(?,?,?,?)",
        params![key, "description", digest, text.trim()],
    )?;
    let mut out = info;
    out["descriptionZh"] = json!(text.trim());
    Ok(out)
}

fn fetch_discover() -> Result<(Vec<RepoInfo>, Vec<String>)> {
    let cutoff = format_date(now() - DISCOVER_DAYS * 86400);
    let queries = [
        format!("topic:claude-skills created:>{cutoff} archived:false"),
        format!("topic:agent-skills created:>{cutoff} archived:false"),
        format!("topic:codex-skills created:>{cutoff} archived:false"),
        format!("\"SKILL.md\" in:readme created:>{cutoff} archived:false"),
        format!("skill in:name,description created:>{cutoff} archived:false"),
    ];
    let mut seen = HashSet::new();
    let mut repos = Vec::new();
    let mut warnings = Vec::new();
    for q in queries {
        match search(&q) {
            Ok(items) => {
                for info in items {
                    let key = info.source.to_lowercase();
                    if info.stars < MIN_STARS || seen.insert(key) {
                        if info.stars >= MIN_STARS {
                            repos.push(info);
                        }
                    }
                }
            }
            Err(e) => warnings.push(format!("{e:#}")),
        }
    }
    if repos.is_empty() && !warnings.is_empty() {
        bail!("{}", warnings.join("；"));
    }
    repos.sort_by(|a, b| {
        b.velocity
            .partial_cmp(&a.velocity)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    repos.truncate(40);
    Ok((repos, warnings))
}

pub fn board(st: &Store, force: bool) -> Result<Value> {
    let current = now();
    let cache = cache_get(&st.state, "discover:new")?;
    let cache_fresh = cache
        .as_ref()
        .is_some_and(|(at, _)| current - at < DISCOVER_TTL);
    if !force && cache_fresh {
        let (at, value) = cache.unwrap();
        seed_repo_cache(&st.state, &value)?;
        let mut out = value;
        enrich_repos(&st.state, &mut out)?;
        return Ok(json!({"items":out, "fetched":at, "cached":true}));
    }
    match fetch_discover() {
        Ok((repos, warnings)) => {
            let value = json!(repos);
            seed_repo_cache(&st.state, &value)?;
            cache_put(&st.state, "discover:new", &value)?;
            let mut out = value;
            enrich_repos(&st.state, &mut out)?;
            Ok(json!({
                "items": out,
                "fetched": current,
                "warning": (!warnings.is_empty()).then(|| warnings.join("；"))
            }))
        }
        Err(e) => match cache {
            Some((at, value)) => {
                let mut out = value;
                enrich_repos(&st.state, &mut out)?;
                Ok(json!({
                    "items": out,
                    "fetched": at,
                    "cached": true,
                    "warning": format!("{e:#}")
                }))
            }
            None => Err(e),
        },
    }
}

pub fn repo(st: &Store, source: &str, force: bool) -> Result<Value> {
    let source = source.trim();
    ensure!(market::valid(source, "skill"), "无效的 GitHub 仓库");
    let key = format!("repo:{}", source.to_lowercase());
    let current = now();
    let cache = cache_get(&st.state, &key)?;
    if !force
        && let Some((at, value)) = &cache
        && current - at < REPO_TTL
    {
        let mut out = value.clone();
        enrich_repo(&st.state, &mut out)?;
        return Ok(out);
    }
    let result = (|| -> Result<Value> {
        let url = format!("https://api.github.com/repos/{source}");
        let r = client()?
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(15))
            .send()
            .context("连接 GitHub 失败")?;
        let value = api_json(r, 1024 * 1024)?;
        let item: SearchItem = serde_json::from_value(value)?;
        let info = info_from_item(item).context("GitHub 返回数据异常")?;
        let raw = json!(info);
        cache_put(&st.state, &key, &raw)?;
        Ok(raw)
    })();
    match result {
        Ok(raw) => {
            let mut out = raw;
            enrich_repo(&st.state, &mut out)?;
            Ok(out)
        }
        Err(e) => match cache {
            Some((_, mut value)) => {
                enrich_repo(&st.state, &mut value)?;
                value["warning"] = json!(format!("{e:#}"));
                Ok(value)
            }
            None => Err(e),
        },
    }
}

pub fn repo_skills(source: &str) -> Result<Value> {
    let source = source.trim();
    ensure!(market::valid(source, "skill"), "无效的 GitHub 仓库");
    let (branch, bytes) = market::archive(source, None)?;
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= 60000, "仓库文件太多");
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let name = f.name().to_owned();
        let Some(prefix) = name.strip_suffix("/SKILL.md") else {
            continue;
        };
        ensure!(
            prefix.split('/').all(crate::storage::plain_component),
            "仓库中存在非法路径"
        );
        ensure!(f.size() <= 512 * 1024, "SKILL.md 过大");
        let mut raw = String::new();
        (&mut f).take(512 * 1024).read_to_string(&mut raw)?;
        let (declared, description) = front(&raw);
        let folder = prefix.rsplit('/').next().unwrap_or(prefix);
        let skill_name = if declared.is_empty() {
            folder
        } else {
            &declared
        };
        let key = skill_name.to_lowercase();
        if !seen.insert(key) || items.len() >= 100 {
            continue;
        }
        items.push(json!({
            "skillId": skill_name,
            "name": skill_name,
            "description": description,
            "folder": prefix
        }));
    }
    Ok(json!({"source":source, "branch":branch, "items":items}))
}

pub fn dispatch(st: &Store, req: &crate::Request) -> Result<Value> {
    match req.op.as_str() {
        "github-board" => board(st, req.query == "refresh"),
        "github-repo" => repo(st, &req.source, req.query == "refresh"),
        "github-skills" => repo_skills(&req.source),
        "github-stars" => stars(st, &req.keys, req.query == "refresh"),
        "translate-repo" => translate_repo(st, &req.source, &req.text),
        _ => bail!("未知 GitHub 操作"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_dates_and_computes_velocity() {
        let ts = parse_iso("2026-09-26T10:10:41Z").unwrap();
        assert_eq!(format_date(ts), "2026-09-26");
        let info = info_from_item(SearchItem {
            full_name: "acme/skills".into(),
            description: Some(" demo ".into()),
            stargazers_count: 1000,
            forks_count: 10,
            created_at: format!("{}T00:00:00Z", format_date(now() - 10 * 86400)),
            pushed_at: format!("{}T00:00:00Z", format_date(now())),
            archived: false,
            fork: false,
            disabled: false,
            topics: vec![],
        })
        .unwrap();
        assert!(info.velocity > 90.0 && info.velocity <= 100.0);
        assert_eq!(info.description, "demo");
    }
}
