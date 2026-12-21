use super::*;
use crate::packs;

pub(super) fn plan_pack(st: &Store, snap: &Snapshot, r: &Request) -> Result<Vec<Item>> {
    let p = packs::list(&st.state)?
        .into_iter()
        .find(|p| p.name == r.source)
        .context("没有找到组合包")?;
    let on = r.op == "pack-on";
    let mut items = Vec::new();
    for key in &p.skills {
        // A saved pack may outlive a skill. Never fall back to a directory-name match.
        let skill = snap.skills.iter().find(|s| &s.key == key && s.managed);
        for id in &p.agents {
            let mut i = Item::new(
                key,
                skill.map_or(key.as_str(), |s| &s.directory),
                if on { "enable" } else { "disable" },
            );
            i.agent = id.clone();
            i.method = st.mode;
            let own = packs::claimed(&st.state, &p.name, key, id)?;
            if let (Some(s), Ok(a)) = (skill, st.agent(id)) {
                if let Err(e) = check_deploy(st, s, a, &mut i) {
                    i.skip(&format!("{e:#}"))
                }
            } else {
                i.skip("技能或 Agent 已不存在")
            }
            let holders = packs::holders(&st.state, key, id, &i.dst)?;
            let known = skill.is_some()
                && !i.src.as_os_str().is_empty()
                && relation(st, &i.dst, &i.src)?.is_some_and(|v| {
                    if v == "link" {
                        points_to(&i.dst, &i.src)
                    } else {
                        v == i.before
                    }
                });
            if on {
                let already_deployed = i.skip
                    && known
                    && !i.before.is_empty()
                    && !i.after.is_empty()
                    && i.op == "enable";
                if !holders.is_empty() && !own && already_deployed {
                    i.op = "share".into();
                    i.skip = false;
                    i.note = "其他组合包已部署，添加共用记录，不改文件".into();
                } else if own {
                    i.skip("本包已有记录；若位置已变，先撤回再启用")
                } else if (i.op == "register" || i.enabled || !i.before.is_empty())
                    && (!i.skip || already_deployed || !i.before.is_empty() && i.before == i.after)
                {
                    i.skip("原本已启用或已有部署，保持不变，不纳入撤回范围")
                }
            } else if !own {
                i.skip("不是此包新增的部署，保持原样")
            } else if i.skip || !known || !holders.contains(&p.name) || holders.len() > 1 {
                i.op = "release".into();
                i.skip = false;
                i.note = if holders.len() > 1 {
                    "其他组合包仍在使用，只解除本包关联"
                } else {
                    "位置已变、文件有手改或技能缺失，只解除关联，保留现场"
                }
                .into();
            }
            items.push(i);
        }
    }
    Ok(items)
}

pub(super) fn verify_removal(st: &Store, pack: &str, i: &Item) -> Result<()> {
    let owners = packs::holders(&st.state, &i.key, &i.agent, &i.dst)?;
    ensure!(
        owners.len() == 1 && owners.contains(pack),
        "部署归属变化，未撤回"
    );
    Ok(())
}
