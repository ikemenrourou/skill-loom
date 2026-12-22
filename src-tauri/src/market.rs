use crate::storage::{document, front, plain_component, valid_dir};
use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
    time::Duration,
};
use zip::ZipArchive;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub source: String,
    pub skill_id: String,
    pub name: String,
    #[serde(skip_deserializing)]
    pub name_zh: String,
    #[serde(default)]
    pub installs: u64,
}
#[derive(Deserialize)]
struct Results {
    skills: Vec<Hit>,
}

pub(crate) fn client(github: bool) -> Result<Client> {
    let mut builder = Client::builder()
        .user_agent(concat!("SkillLoom/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(55));
    // Respect an explicitly configured Git HTTPS proxy for GitHub only.
    // Do not apply it to the skills.sh search endpoint.
    if github
        && let Ok(proxy) = std::env::var("GIT_HTTPS_PROXY")
        && !proxy.trim().is_empty()
    {
        builder =
            builder.proxy(reqwest::Proxy::https(proxy.trim()).context("Git HTTPS 代理设置无效")?);
    }
    Ok(builder.build()?)
}
pub(crate) fn response(r: Response, max: u64) -> Result<Vec<u8>> {
    ensure!(r.status().is_success(), "远端返回 {}", r.status());
    let mut data = Vec::new();
    r.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= max, "下载内容过大");
    Ok(data)
}
pub fn valid(source: &str, dir: &str) -> bool {
    let Some((owner, repo)) = source.split_once('/') else {
        return false;
    };
    let safe = |s: &str| {
        valid_dir(s)
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    safe(owner) && !owner.contains('.') && safe(repo) && safe(dir)
}
// A publisher name is the only data sent; do not send repository or file paths.
pub fn avatar(state: &rusqlite::Connection, owner: &str) -> Result<Vec<u8>> {
    use crate::storage::now;
    use rusqlite::{OptionalExtension, params};
    ensure!(
        (1..=39).contains(&owner.len())
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "无效的 GitHub 用户名"
    );
    let owner = owner.to_ascii_lowercase();
    let cache_key = format!("github:{owner}");
    let cache = state
        .query_row(
            "SELECT bytes,fetched FROM avatars WHERE owner=?",
            [&cache_key],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    if let Some((bytes, ts)) = &cache
        && now() - ts < 30 * 86400
    {
        return Ok(bytes.clone());
    }
    let fetch = || -> Result<Vec<u8>> {
        // Login lookup on the CDN silently returns an identicon for many
        // organizations. Resolve the public user ID, never follow arbitrary URLs.
        let http = client(true)?;
        let profile = http
            .get(format!("https://github.com/{owner}.png?size=80"))
            .timeout(Duration::from_secs(7))
            .send()?;
        let id = profile
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("https://avatars.githubusercontent.com/u/"))
            .and_then(|v| v.split('?').next()?.parse::<u64>().ok())
            .context("无法识别发布者头像")?;
        let r = http
            .get(format!(
                "https://avatars.githubusercontent.com/u/{id}?s=80&v=4"
            ))
            .timeout(Duration::from_secs(7))
            .send()?;
        let b = response(r, 256 * 1024)?;
        ensure!(
            b.starts_with(b"\x89PNG\r\n\x1a\n")
                || b.starts_with(&[0xff, 0xd8, 0xff])
                || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP")),
            "不支持的头像格式"
        );
        Ok(b)
    };
    match fetch() {
        Ok(bytes) => {
            state.execute(
                "INSERT OR REPLACE INTO avatars VALUES(?,?,?)",
                params![cache_key, bytes, now()],
            )?;
            Ok(bytes)
        }
        Err(e) => cache.map(|(bytes, _)| bytes).ok_or(e),
    }
}
pub fn search(query: &str) -> Result<Vec<Hit>> {
    search_with(&client(false)?, query, 36)
}
pub(crate) fn search_with(http: &Client, query: &str, limit: u32) -> Result<Vec<Hit>> {
    ensure!(
        !query.trim().is_empty() && query.len() <= 256,
        "请输入搜索关键词"
    );
    let limit = limit.clamp(1, 100).to_string();
    let res = http
        .get("https://skills.sh/api/search")
        .query(&[("q", query.trim()), ("limit", limit.as_str())])
        .timeout(Duration::from_secs(12))
        .send()
        .context("连接 skills.sh 失败")?;
    let result: Results = serde_json::from_slice(&response(res, 2 * 1024 * 1024)?)?;
    let names = crate::inventory::name_catalog()?;
    Ok(result
        .skills
        .into_iter()
        .filter(|h| valid(&h.source, &h.skill_id))
        .take(limit.parse().unwrap_or(36))
        .map(|mut hit| {
            hit.name_zh = names
                .get(&hit.name.to_lowercase())
                .cloned()
                .unwrap_or_default();
            hit
        })
        .collect())
}

// Only extract the selected skill. Never execute a package's install hooks or
// accept links, path aliases, drive prefixes or unbounded decompression.
pub(crate) fn extract(bytes: &[u8], dir: &str, dest: &Path, exact: Option<&str>) -> Result<String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= 60000, "仓库文件太多");
    let mut prefixes = Vec::new();
    let mut root = None;
    let mut candidates = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        if let Some(prefix) = f.name().strip_suffix("/SKILL.md") {
            if let Some(path) = exact {
                if prefix.split_once('/').map_or("", |p| p.1) == path {
                    prefixes.push(prefix.to_owned());
                }
            } else if !prefix.contains('/') {
                root = Some(prefix.to_owned())
            } else if prefix.rsplit('/').next() == Some(dir) {
                prefixes.push(prefix.to_owned())
            } else {
                candidates.push(prefix.to_owned());
            }
        }
    }
    // skills.sh sometimes keys a skill by the frontmatter `name`, which can
    // differ from its directory (for example vercel-react-best-practices lives
    // in skills/react-best-practices). Fall back to a bounded frontmatter scan.
    if prefixes.is_empty() && exact.is_none() && candidates.len() <= 4000 {
        for prefix in &candidates {
            let Ok(mut f) = zip.by_name(&format!("{prefix}/SKILL.md")) else {
                continue;
            };
            let mut raw = String::new();
            use std::io::Read as _;
            if (&mut f).take(64 * 1024).read_to_string(&mut raw).is_err() {
                continue;
            }
            let (name, _) = front(&raw);
            if name.eq_ignore_ascii_case(dir) {
                prefixes.push(prefix.clone());
            }
        }
    }
    if prefixes.is_empty()
        && let Some(p) = root
    {
        prefixes.push(p)
    }
    ensure!(
        prefixes.len() == 1,
        "找不到唯一匹配的 {dir}/SKILL.md，已取消安装"
    );
    let prefix = format!("{}/", prefixes[0]);
    ensure!(prefixes[0].split('/').all(plain_component), "非法源路径");
    let mut remaining = 128 * 1024 * 1024u64;
    let mut count = 0;
    fs::create_dir(dest)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.name().strip_prefix(&prefix) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let rel = rel.trim_end_matches('/');
        ensure!(
            rel.split('/').all(plain_component) && f.enclosed_name().is_some(),
            "压缩包中存在非法路径"
        );
        let bits = f.unix_mode().unwrap_or_default() & 0o170000;
        ensure!(
            matches!(bits, 0 | 0o100000 | 0o040000),
            "不安装包含链接或特殊文件的技能"
        );
        let p = dest.join(rel);
        count += 1;
        ensure!(count <= 6000, "技能文件太多");
        if f.is_dir() {
            fs::create_dir_all(p)?;
            continue;
        }
        ensure!(f.size() <= remaining, "解压内容超过 128 MiB");
        fs::create_dir_all(p.parent().unwrap())?;
        let mut out = fs::File::create_new(p)?;
        let n = std::io::copy(&mut (&mut f).take(remaining + 1), &mut out)?;
        ensure!(n <= remaining && f.size() == n, "压缩包文件大小异常");
        remaining -= n;
    }
    let (name, _) = front(&document(dest)?);
    ensure!(
        prefixes[0].contains('/') || name.eq_ignore_ascii_case(dir),
        "仓库根技能名不匹配"
    );
    Ok(format!("{}SKILL.md", prefix.split_once('/').unwrap().1))
}
pub(crate) fn archive(repo: &str, reference: Option<&str>) -> Result<(String, Vec<u8>)> {
    ensure!(valid(repo, "skill"), "无效的仓库");
    let http = client(true)?;
    let refs = match reference {
        Some(v) => vec![v],
        None => vec!["main", "master"],
    };
    for branch in refs {
        ensure!(valid(repo, branch), "不支持的分支名");
        let suffix = if branch == "HEAD" {
            branch.to_string()
        } else {
            format!("refs/heads/{branch}")
        };
        let r = http
            .get(format!("https://codeload.github.com/{repo}/zip/{suffix}"))
            .send()
            .context("连接 GitHub 失败")?;
        if r.status().as_u16() == 404 {
            continue;
        }
        return Ok((branch.into(), response(r, 96 * 1024 * 1024)?));
    }
    bail!("找不到指定分支")
}
