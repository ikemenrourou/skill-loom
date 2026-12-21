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
pub fn board(db: &Connection, scope: &str, force: bool) -> Result<Value> {
    let path = match scope {
        "" | "repos" | "all" | "weeks" => "",
        "trending" => "trending",
        "hot" => "hot",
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
    }
    let names = crate::inventory::name_catalog()?;
    let entries:Vec<_>=items.iter().map(|r|json!({"source":r.source,"skillId":r.skill_id,"name":r.name,"nameZh":names.get(&r.name.to_lowercase()),"installs":if scope=="weeks"{recent(r).unwrap_or(0)}else{r.installs},"change":r.change})).collect();
    Ok(json!({"items":entries,"fetched":at,"warning":warning,"sample":sample}))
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
