use anyhow::{Context, Result, bail};
use serde_json::json;
use skills_manager_lib::{Request, dispatch};
use std::io::Read;

const HELP: &str = r#"Skill Loom / skillsmgr
默认输出 JSON。可用精确 key，目录名仅在唯一时可用。
  list [--scope managed|external|ignored|issues|missing-zh|missing-name] [--agent pi] [--query 文本]
  show KEY
  translate KEY --field name --digest nameDigest --text 中文名
  translate KEY --digest digest --text 中文说明
  translate KEY --field body --digest bodyDigest --text 译文    （--text - 从标准输入读）
  ignore KEY... [--scope source] | restore KEY...
  search 关键词
  board [--scope all|weeks|rising]   热门榜单
  github-board      GitHub 新星：近 180 天创建的 skill 仓库（按 Star/天）
  github-repo owner/repo       查询仓库 Star、维护状态
  github-skills owner/repo     列出仓库里的 SKILL.md 技能
  github-stars owner/repo...   补查并缓存仓库 Star（供列表按 Star 排序）
  translate-market owner/repo skillId --text 中文名   翻译市场技能名
  translate-repo owner/repo --text 中文简介            翻译 GitHub 仓库简介
  install owner/repo skill-id...
  packs | pack-save 包名 KEY... --agent pi,codex [--scope edit]
  pack-on 包名 | pack-off 包名 | pack-delete 包名
  import KEY...
  remove KEY...   移除受管技能（先备份，不碰外部文件），追加 --apply 才执行
  enable KEY... --agent claude,codex,pi [--mode auto|symlink|copy]
  disable KEY... --agent pi
  sync [KEY...] [--agent agy]
  check-updates [KEY...] [--scope due]   检查上游（due 为间隔 12 小时）
  update KEY...   预览上游更新，追加 --apply <token> 才替换
  install-counts  补查未上榜技能的 skills.sh 安装量（缓存 24 小时）
  settings [--mode auto|symlink|copy] [--autosync true|false]
  --limit N   截断 list / search / board / github-board 的返回条数
  request    从标准输入读一条完整 JSON 请求
安装、导入、部署、停用、删除及同步默认仅预览；加 --apply <预览返回的 token> 才会执行。
"#;
fn stdin() -> Result<String> {
    let mut s = String::new();
    std::io::stdin()
        .take(5 * 1024 * 1024)
        .read_to_string(&mut s)?;
    Ok(s)
}
fn main() {
    match run() {
        Ok(status) => std::process::exit(status),
        Err(e) => {
            eprintln!("{}", json!({"error":format!("{e:#}")}));
            std::process::exit(1)
        }
    }
}
fn run() -> Result<i32> {
    let mut args = std::env::args().skip(1);
    let op = args.next().unwrap_or_else(|| "help".into());
    if matches!(op.as_str(), "--help" | "-h" | "help") {
        println!("{HELP}");
        return Ok(0);
    }
    let mut r = Request {
        op,
        ..Default::default()
    };
    while let Some(arg) = args.next() {
        let mut val = || args.next().with_context(|| format!("{arg} 缺少参数"));
        match arg.as_str() {
            "--json" => (),
            "--agent" | "--agents" => r.agents.extend(val()?.split(',').map(str::to_owned)),
            "--scope" => r.scope = val()?,
            "--query" => r.query = val()?,
            "--digest" => r.digest = val()?,
            "--field" => r.field = val()?,
            "--mode" => r.mode = Some(serde_json::from_value(json!(val()?))?),
            "--autosync" => r.autosync = Some(val()?.parse()?),
            "--text" => {
                let t = val()?;
                r.text = if t == "-" { stdin()? } else { t }
            }
            "--apply" => {
                r.apply = true;
                r.token = val()?
            }
            "--limit" => r.limit = Some(val()?.parse()?),
            flag if flag.starts_with('-') => bail!("未知参数 {flag}"),
            _ if r.op == "search" => r.query = format!("{} {arg}", r.query).trim().into(),
            _ if (r.op == "install"
                || r.op == "github-repo"
                || r.op == "github-skills"
                || r.op == "translate-market"
                || r.op == "translate-repo"
                || r.op.starts_with("pack-"))
                && r.source.is_empty() =>
            {
                r.source = arg
            }
            _ => r.keys.push(arg),
        }
    }
    if r.op == "request" {
        r = serde_json::from_str(&stdin()?)?;
    }
    if r.op == "autofollow" {
        bail!("请使用 sync 预览更新")
    }
    let result = dispatch(r)?;
    println!("{result}");
    Ok(if result["failed"].as_u64().unwrap_or_default() > 0 {
        2
    } else {
        0
    })
}
