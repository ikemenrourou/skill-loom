//! Read the public leaderboard embedded in skills.sh's rendered page. No
//! authenticated API or site JavaScript is needed. Never replace good data with
//! an empty response when the site's payload changes.
use crate::{market, storage::now};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    source: String,
    skill_id: String,
    name: String,
    installs: u64,
    #[serde(default)]
    weekly_installs: Option<Vec<u64>>,
    #[serde(default)]
    change: Option<i64>,
}
fn decode(html: &str) -> Result<Vec<Entry>> {
    let mut model = String::new();
    for chunk in html.split("self.__next_f.push(").skip(1) {
        let mut de = serde_json::Deserializer::from_str(chunk);
        if let Ok((1, s)) = <(u32, String)>::deserialize(&mut de) {
            model.push_str(&s);
        }
    }
    let raw = model
        .split_once("\"initialSkills\":")
        .context("skills.sh 页面格式变化，未找到榜单")?
        .1;
    let mut entries = Vec::<Entry>::deserialize(&mut serde_json::Deserializer::from_str(raw))?;
    let mut seen = std::collections::HashSet::new();
    entries.retain(|h| {
        market::valid(&h.source, &h.skill_id)
            && h.name.len() <= 256
            && seen.insert((h.source.to_lowercase(), h.skill_id.to_lowercase()))
    });
    entries.truncate(1000);
    ensure!(!entries.is_empty(), "榜单暂无有效数据");
    Ok(entries)
}
fn cached(db: &Connection, view: &str) -> Result<Option<(i64, Vec<Entry>)>> {
    let row = db
        .query_row(
            "SELECT fetched,content FROM market_boards WHERE view=?",
            [view],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(at, s)| serde_json::from_str(&s).ok().map(|v| (at, v))))
}
fn fetch(path: &str) -> Result<Vec<Entry>> {
    let response = market::client(false)?
        .get(format!("https://www.skills.sh/{path}"))
        .timeout(Duration::from_secs(16))
        .send()?;
    let bytes = market::response(response, 6 * 1024 * 1024)?;
    decode(std::str::from_utf8(&bytes)?)
}
fn recent(row: &Entry) -> Option<u64> {
    let weeks = row.weekly_installs.as_ref()?;
    weeks
        .get(weeks.len().checked_sub(4)?..)?
        .iter()
        .try_fold(0u64, |a, &b| a.checked_add(b))
}
/// Growth of the most recent week compared with the average of the previous
/// four weeks. Only meaningful when at least five weekly points are present.
fn growth(row: &Entry) -> Option<f64> {
    let weeks = row.weekly_installs.as_ref()?;
    if weeks.len() < 5 {
        return None;
    }
    let last = *weeks.last()? as f64;
    let start = weeks.len() - 5;
    let base = weeks[start..start + 4].iter().sum::<u64>() as f64 / 4.0;
    (base > 0.0).then_some((last - base) / base)
}
const RISING_MIN_WEEKLY: u64 = 1000;
pub fn board(db: &Connection, scope: &str, force: bool) -> Result<Value> {
    let path = match scope {
        "" | "repos" | "all" | "weeks" | "rising" => "",
        _ => bail!("不支持的榜单"),
    };
    let mut data = cached(db, path)?;
    let mut warning = None;
    if force
        || data
            .as_ref()
            .is_none_or(|(at, _)| now() - at > if path.is_empty() { 3600 } else { 900 })
    {
        match fetch(path) {
            Ok(items) => {
                let ts = now();
                db.execute(
                    "INSERT OR REPLACE INTO market_boards VALUES(?,?,?)",
                    params![path, ts, serde_json::to_string(&items)?],
                )?;
                data = Some((ts, items));
            }
            Err(e) => warning = Some(format!("{e:#}")),
        }
    }
    let (at, mut items) =
        data.with_context(|| warning.clone().unwrap_or_else(|| "无法加载市场".into()))?;
    let sample = items.len();
    if scope == "weeks" {
        items.retain(|r| recent(r).is_some());
        items.sort_by_key(|r| std::cmp::Reverse(recent(r)));
        ensure!(!items.is_empty(), "来源暂无可汇总的四周数据");
    } else if scope == "rising" {
        items.retain(|r| {
            r.weekly_installs
                .as_ref()
                .and_then(|w| w.last())
                .is_some_and(|&last| last >= RISING_MIN_WEEKLY)
                && growth(r).is_some_and(|g| g > 0.0)
        });
        items.sort_by(|a, b| {
            growth(b)
                .partial_cmp(&growth(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // Keep one fast-growing repository from flooding the entire ranking.
        let mut per_repo = HashMap::new();
        items.retain(|r| {
            let count = per_repo.entry(r.source.to_lowercase()).or_insert(0usize);
            if *count >= 2 {
                false
            } else {
                *count += 1;
                true
            }
        });
    }
    let names = crate::inventory::name_catalog()?;
    let market_names = crate::inventory::market_names(db).unwrap_or_default();
    let entries: Vec<_> = items
        .iter()
        .map(|r| {
            let recent4 = recent(r);
            let last_week = r.weekly_installs.as_ref().and_then(|w| w.last().copied());
            let growth = growth(r);
            let weekly = r
                .weekly_installs
                .as_ref()
                .map(|w| w[w.len().saturating_sub(8)..].to_vec());
            let key = format!("{}/{}", r.source, r.skill_id).to_lowercase();
            json!({
                "source": r.source,
                "skillId": r.skill_id,
                "name": r.name,
                "nameZh": market_names
                    .get(&key)
                    .or_else(|| names.get(&r.name.to_lowercase())),
                "installs": if scope == "weeks" { recent4.unwrap_or(0) } else { r.installs },
                "recent4": recent4,
                "lastWeek": last_week,
                "growth": growth,
                "weekly": weekly,
                "change": r.change
            })
        })
        .collect();
    Ok(json!({"items":entries,"fetched":at,"warning":warning,"sample":sample}))
}
pub fn cached_counts(db: &Connection) -> Result<HashMap<String, Option<u64>>> {
    let mut map = HashMap::new();
    let mut q = db.prepare("SELECT key,installs FROM market_counts")?;
    let rows = q.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
    })?;
    for row in rows {
        let (key, installs) = row?;
        map.insert(key, installs.and_then(|v| u64::try_from(v).ok()));
    }
    Ok(map)
}
/// Fill install counts for sourced skills that are not in the cached global
/// board. Only exact source + skill-id matches from the public search API are
/// accepted. Both hits and misses are cached; network failures are not.
pub fn resolve_counts(
    st: &crate::storage::Store,
    snap: &crate::inventory::Snapshot,
) -> Result<Value> {
    let collect = |db: &Connection| -> Result<Vec<(String, String, String)>> {
        let top = totals(db)?;
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for s in &snap.skills {
            if s.github_owner.is_none() || !market::valid(&s.source, &s.directory) {
                continue;
            }
            let key = format!("{}/{}", s.source, s.directory).to_lowercase();
            if top.contains_key(&key) || !seen.insert(key.clone()) {
                continue;
            }
            let fresh: Option<i64> = db
                .query_row(
                    "SELECT fetched FROM market_counts WHERE key=?",
                    [&key],
                    |r| r.get(0),
                )
                .optional()?;
            if fresh.is_some_and(|at| now() - at < 24 * 3600) {
                continue;
            }
            out.push((key, s.source.clone(), s.directory.clone()));
            if out.len() >= 80 {
                break;
            }
        }
        Ok(out)
    };
    let mut targets = collect(&st.state)?;
    if targets.is_empty() {
        return Ok(json!({"checked":0,"updated":0,"errors":0}));
    }
    // Use one cached leaderboard request when it may cover some candidates.
    let _ = board(&st.state, "all", false);
    targets = collect(&st.state)?;
    if targets.is_empty() {
        return Ok(json!({"checked":0,"updated":0,"errors":0}));
    }
    let http = market::client(false)?;
    let checked = targets.len();
    let (mut updated, mut errors) = (0, 0);
    for (key, source, dir) in targets {
        let hits = match market::search_with(&http, &dir, 36) {
            Ok(hits) => hits,
            Err(_) => {
                errors += 1;
                if errors >= 2 {
                    break;
                }
                continue;
            }
        };
        let hit = hits.iter().find(|h| {
            h.source.eq_ignore_ascii_case(&source) && h.skill_id.eq_ignore_ascii_case(&dir)
        });
        let installs = hit.map(|h| i64::try_from(h.installs).unwrap_or(i64::MAX));
        st.state.execute(
            "INSERT OR REPLACE INTO market_counts VALUES(?,?,?)",
            params![key, installs, now()],
        )?;
        if hit.is_some() {
            updated += 1;
        }
    }
    Ok(json!({"checked":checked,"updated":updated,"errors":errors}))
}
pub fn recent_stats(db: &Connection) -> Result<HashMap<String, (Option<u64>, Option<f64>)>> {
    let mut map = HashMap::new();
    if let Some((_, items)) = cached(db, "")? {
        for item in items {
            map.insert(
                format!("{}/{}", item.source, item.skill_id).to_lowercase(),
                (recent(&item), growth(&item)),
            );
        }
    }
    Ok(map)
}
pub fn totals(db: &Connection) -> Result<HashMap<String, u64>> {
    let mut map = HashMap::new();
    if let Some((_, items)) = cached(db, "")? {
        for item in items {
            map.insert(
                format!("{}/{}", item.source, item.skill_id).to_lowercase(),
                item.installs,
            );
        }
    }
    Ok(map)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_public_data_and_recent_four_only() {
        let raw = r#"x:{"initialSkills":[{"source":"acme/tools","skillId":"slides","name":"slides","installs":99,"weeklyInstalls":[500,200,1,2,3,4]},{"source":"acme/../tools","skillId":"skip","name":"skip","installs":9}]}"#;
        let html = format!("<script>self.__next_f.push({})</script>", json!([1, raw]));
        let rows = decode(&html).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(recent(&rows[0]), Some(10));
        assert!(decode("Website down").is_err());
        let entry = |weekly: Vec<u64>| Entry {
            source: "acme/tools".into(),
            skill_id: "x".into(),
            name: "x".into(),
            installs: 0,
            weekly_installs: Some(weekly),
            change: None,
        };
        assert_eq!(growth(&entry(vec![100, 100, 100, 100, 200])), Some(1.0));
        assert_eq!(growth(&entry(vec![0, 0, 0, 0, 200])), None);
        assert_eq!(growth(&entry(vec![100, 100, 100, 100])), None);
        assert_eq!(recent(&entry(vec![1, 2, 3, 4, 5])), Some(14));
    }
    #[test]
    fn caches_hits_and_misses_for_install_counts() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE market_counts (key TEXT PRIMARY KEY, installs INTEGER, fetched INTEGER NOT NULL)",
        )
        .unwrap();
        db.execute(
            "INSERT INTO market_counts VALUES('acme/tools/pdf',123,1)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO market_counts VALUES('acme/tools/miss',NULL,1)",
            [],
        )
        .unwrap();
        let counts = cached_counts(&db).unwrap();
        assert_eq!(counts.get("acme/tools/pdf"), Some(&Some(123)));
        assert_eq!(counts.get("acme/tools/miss"), Some(&None));
        assert_eq!(counts.get("acme/tools/absent"), None);
    }
    #[test]
    #[ignore = "network: skills.sh public boards"]
    fn live_boards() {
        let temp = tempfile::tempdir().unwrap();
        let st = crate::storage::Store::open(temp.path()).unwrap();
        for section in ["all", "weeks", "trending", "hot"] {
            let b = board(&st.state, section, false).unwrap();
            assert!(b["items"].as_array().unwrap().len() > 10);
        }
    }
}
