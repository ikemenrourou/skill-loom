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
  board [--scope all|weeks|rising|trending|hot]   热门榜单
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
            flag if flag.starts_with('-') => bail!("未知参数 {flag}"),
            _ if r.op == "search" => r.query = format!("{} {arg}", r.query).trim().into(),
            _ if (r.op == "install" || r.op.starts_with("pack-")) && r.source.is_empty() => {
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
