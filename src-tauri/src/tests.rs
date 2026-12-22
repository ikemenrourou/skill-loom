use super::*;
use rusqlite::Connection;
use std::{fs, path::PathBuf};
use storage::*;
use tempfile::TempDir;

struct Lab(TempDir);
impl Lab {
    fn new() -> Self {
        let lab = Self(tempfile::tempdir().unwrap());
        for p in [
            ".cc-switch/skills/demo",
            ".claude/skills",
            ".codex/skills",
            ".pi/agent/skills",
            ".gemini/config/skills",
            ".agents/skills",
        ] {
            fs::create_dir_all(lab.path(p)).unwrap();
        }
        fs::write(
            lab.path(".cc-switch/settings.json"),
            r#"{"skillStorageLocation":"cc_switch"}"#,
        )
        .unwrap();
        fs::write(
            lab.path(".cc-switch/skills/demo/SKILL.md"),
            "---\nname: demo\ndescription: Test version\n---\nHello",
        )
        .unwrap();
        lab.cc().execute_batch("PRAGMA user_version=31;CREATE TABLE skills (id TEXT PRIMARY KEY,directory TEXT,name TEXT,description TEXT,installed_at INTEGER,updated_at INTEGER,content_hash TEXT,repo_owner TEXT,repo_name TEXT,repo_branch TEXT,repo_host TEXT,readme_url TEXT,enabled_claude INTEGER DEFAULT 0,enabled_codex INTEGER DEFAULT 0,enabled_agy INTEGER DEFAULT 0); INSERT INTO skills (id,directory,name,description,installed_at) VALUES('local:demo','demo','demo','original',123);").unwrap();
        lab
    }
    fn cc(&self) -> Connection {
        Connection::open(self.path(".cc-switch/cc-switch.db")).unwrap()
    }
    fn path(&self, p: &str) -> PathBuf {
        self.0.path().join(p)
    }
    fn call(&self, req: Value) -> Result<Value> {
        dispatch_at(serde_json::from_value(req)?, self.0.path())
    }
    fn apply(&self, mut req: Value) -> Value {
        let preview = self.call(req.clone()).unwrap();
        req["apply"] = json!(true);
        req["token"] = preview["token"].clone();
        let res = self.call(req).unwrap();
        assert_eq!(res["failed"], 0, "{res}");
        res
    }
    fn put(&self, dir: &str, body: &str) {
        fs::create_dir_all(self.path(dir)).unwrap();
        fs::write(self.path(dir).join("SKILL.md"), body).unwrap()
    }
}
#[test]
fn pack_exit_never_turns_off_preexisting_skill_even_on_another_agent() {
    let t = Lab::new();
    t.apply(json!({"op":"enable","keys":["demo"],"agents":["claude"]}));
    let original = t.path(".claude/skills/demo");
    let before = crate::packs::identity(&original).unwrap();
    t.call(json!({"op":"pack-save","source":"Web 游戏","keys":["demo"],"agents":["claude","pi"]}))
        .unwrap();
    let result = t.apply(json!({"op":"pack-on","source":"Web 游戏"}));
    assert_eq!(result["done"], 1);
    assert_eq!(result["skipped"], 1);
    assert!(t.path(".pi/agent/skills/demo/SKILL.md").is_file());
    assert_eq!(
        t.apply(json!({"op":"pack-off","source":"Web 游戏"}))["done"],
        1
    );
    assert!(!t.path(".pi/agent/skills/demo").exists());
    assert_eq!(before, crate::packs::identity(&original).unwrap());
    assert!(
        t.cc()
            .query_row("SELECT enabled_claude FROM skills", [], |r| r
                .get::<_, bool>(0))
            .unwrap()
    );
}
#[test]
fn original_a_and_new_b_in_the_same_pack_and_agent() {
    let t = Lab::new();
    t.put(".cc-switch/skills/second", "---\nname: second\n---\nB");
    t.cc()
        .execute_batch(
            "INSERT INTO skills (id,directory,name) VALUES('local:second','second','second')",
        )
        .unwrap();
    // Existing unmanaged directory, not installed by Loom, and no ownership row.
    t.put(".pi/agent/skills/demo", "User version A");
    t.call(json!({"op":"pack-save","source":"游戏开发","keys":["ccs:local:demo","ccs:local:second"],"agents":["pi"]})).unwrap();
    let run = t.apply(json!({"op":"pack-on","source":"游戏开发"}));
    assert_eq!(run["done"], 1);
    assert_eq!(run["skipped"], 1);
    assert!(t.path(".pi/agent/skills/second/SKILL.md").is_file());
    let off = t.apply(json!({"op":"pack-off","source":"游戏开发"}));
    assert_eq!(off["done"], 1);
    assert_eq!(
        document(&t.path(".pi/agent/skills/demo")).unwrap(),
        "User version A"
    );
    assert!(stat(&t.path(".pi/agent/skills/second")).unwrap().is_none());
}
#[test]
fn two_packs_sharing_new_skill_release_only_after_last_exit() {
    let t = Lab::new();
    for name in ["one", "two"] {
        t.call(json!({"op":"pack-save","source":name,"keys":["demo"],"agents":["codex"]}))
            .unwrap();
        assert_eq!(t.apply(json!({"op":"pack-on","source":name}))["done"], 1);
    }
    let p = t.path(".codex/skills/demo");
    let before = crate::packs::identity(&p).unwrap();
    t.apply(json!({"op":"pack-off","source":"one"}));
    assert_eq!(before, crate::packs::identity(&p).unwrap());
    t.apply(json!({"op":"pack-off","source":"two"}));
    assert!(stat(&p).unwrap().is_none());
}
#[test]
fn user_reenabled_link_and_edited_copy_survive_pack_exit() {
    let t = Lab::new();
    t.call(json!({"op":"pack-save","source":"work","keys":["demo"],"agents":["pi","agy"]}))
        .unwrap();
    t.apply(json!({"op":"pack-on","source":"work"}));
    for op in ["disable", "enable"] {
        t.apply(json!({"op":op,"keys":["ccs:local:demo"],"agents":["pi"]}));
    }
    t.put(".gemini/config/skills/demo", "edited by user");
    t.apply(json!({"op":"pack-off","source":"work"}));
    assert!(t.path(".pi/agent/skills/demo/SKILL.md").exists());
    assert_eq!(
        document(&t.path(".gemini/config/skills/demo")).unwrap(),
        "edited by user"
    );
    assert_eq!(t.call(json!({"op":"packs"})).unwrap()[0]["claims"], 0);
}
#[test]
fn deploy_disable_only_verified_links() {
    let t = Lab::new();
    let mut r = json!({"op":"enable","keys":["demo"],"agents":["claude","pi"],"mode":"symlink"});
    let dst = t.path(".claude/skills/demo");
    t.call(r.clone()).unwrap();
    assert!(!dst.exists());
    assert_eq!(t.apply(r.clone())["done"], 2);
    assert!(points_to(&dst, &t.path(".cc-switch/skills/demo")));
    assert_eq!(
        t.call(json!({"op":"list"})).unwrap()["skills"][0]["enabled"],
        json!(["claude"])
    );
    r["op"] = json!("disable");
    assert_eq!(t.apply(r)["done"], 2);
    assert!(stat(&dst).unwrap().is_none());
    assert!(t.path(".cc-switch/skills/demo/SKILL.md").is_file());
}
#[test]
fn external_collision_and_stale_plan() {
    let t = Lab::new();
    let mut r = json!({"op":"enable","keys":["ccs:local:demo"],"agents":["codex"]});
    let p = t.call(r.clone()).unwrap();
    t.put(".codex/skills/demo", "private");
    r["token"] = p["token"].clone();
    r["apply"] = json!(true);
    assert!(t.call(r.clone()).is_err());
    r["apply"] = json!(false);
    assert_eq!(t.call(r.clone()).unwrap()["items"][0]["skip"], true);
    r["op"] = json!("disable");
    assert_eq!(t.apply(r)["skipped"], 1);
    assert_eq!(document(&t.path(".codex/skills/demo")).unwrap(), "private");
}
#[test]
fn manual_edits_stop_copy_updates_and_removal() {
    let t = Lab::new();
    let r = json!({"op":"enable","agents":["agy"],"keys":["ccs:local:demo"]});
    assert_eq!(t.apply(r)["results"][0]["detail"]["actual"], "copy");
    t.put(".cc-switch/skills/demo", "Version 2");
    assert_eq!(t.call(json!({"op":"autofollow"})).unwrap()["done"], 1);
    assert_eq!(
        document(&t.path(".gemini/config/skills/demo")).unwrap(),
        "Version 2"
    );
    fs::write(t.path(".gemini/config/skills/demo/.mine"), "personal").unwrap();
    t.put(".cc-switch/skills/demo", "Version 3");
    assert_eq!(t.call(json!({"op":"autofollow"})).unwrap()["done"], 0);
    assert_eq!(
        t.apply(json!({"op":"disable","agents":["agy"],"keys":["ccs:local:demo"]}))["skipped"],
        1
    );
    assert!(t.path(".gemini/config/skills/demo/.mine").exists());
}
#[test]
fn translation_is_scoped_and_invalidated() {
    let t = Lab::new();
    let old = t.call(json!({"op":"show","keys":["demo"]})).unwrap();
    let r = json!({"op":"translate","keys":["demo"],"digest":old["skill"]["digest"],"text":"中文"});
    t.call(r.clone()).unwrap();
    assert_eq!(
        t.call(json!({"op":"show","keys":["demo"]})).unwrap()["skill"]["zh"],
        "中文"
    );
    assert_eq!(
        t.cc()
            .query_row("SELECT description FROM skills", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "original"
    );
    t.put(
        ".cc-switch/skills/demo",
        "---\nname: demo\ndescription: New\n---",
    );
    assert!(t.call(r).is_err());
    assert_eq!(
        t.call(json!({"op":"show","keys":["demo"]})).unwrap()["skill"]["zh"],
        ""
    );
}
#[test]
fn names_are_searchable_separate_and_scoped() {
    let t = Lab::new();
    let original = t.call(json!({"op":"show","keys":["demo"]})).unwrap();
    let id = original["skill"]["key"].clone();
    let cmd = json!({"op":"translate","keys":[id],"field":"name","digest":original["skill"]["nameDigest"],"text":"示例技能"});
    let mut bad = cmd.clone();
    bad["text"] = json!("两行\n译名");
    assert!(t.call(bad).is_err());
    t.call(cmd.clone()).unwrap();
    let current = t.call(json!({"op":"show","keys":[id]})).unwrap();
    assert_eq!(current["skill"]["nameZh"], "示例技能");
    assert_eq!(current["body"], original["body"]);
    assert_eq!(current["skill"]["zh"], original["skill"]["zh"]);
    assert_eq!(
        t.cc()
            .query_row("SELECT name FROM skills", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "demo"
    );
    t.put(".pi/agent/skills/demo", "---\nname: demo\n---");
    t.put(
        ".cc-switch/skills/demo",
        "---\nname: demo\ndescription: Different text\n---",
    );
    let results = t.call(json!({"op":"list","query":"示例技能"})).unwrap();
    assert_eq!(results["skills"].as_array().unwrap().len(), 1);
    assert_eq!(results["skills"][0]["key"], id);
    t.put(".cc-switch/skills/demo", "---\nname: frontend-design\n---");
    assert!(t.call(cmd).is_err());
    assert_eq!(
        t.call(json!({"op":"show","keys":[id]})).unwrap()["skill"]["nameZh"],
        "前端界面设计"
    );
}
#[test]
fn import_scattered_and_ignore() {
    let t = Lab::new();
    t.put(".claude/skills/extra", "local");
    t.put(".agents/skills/shared", "shared");
    t.call(json!({"op":"ignore","keys":["extra"]})).unwrap();
    assert_eq!(
        t.call(json!({"op":"list","scope":"ignored"})).unwrap()["skills"][0]["directory"],
        "extra"
    );
    t.call(json!({"op":"restore","keys":["extra"]})).unwrap();
    let res = t.apply(json!({"op":"import","keys":["extra","shared"]}));
    assert_eq!(res["done"], 2);
    assert_eq!(
        document(&t.path(".cc-switch/skills/extra")).unwrap(),
        "local"
    );
    assert!(t.path(".agents/skills/shared/SKILL.md").is_file());
    assert!(
        t.cc()
            .query_row(
                "SELECT enabled_claude FROM skills WHERE directory='extra'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap()
    );
}
#[test]
fn simple_links_are_quick_but_unowned_or_modified_copies_are_not() {
    let t = Lab::new();
    let enable = json!({"op":"enable","keys":["ccs:local:demo"],"agents":["claude"]});
    let disable = json!({"op":"disable","keys":["ccs:local:demo"],"agents":["claude"]});
    assert_eq!(t.call(enable).unwrap()["quick"], true);
    let p = t.path(".claude/skills/demo");
    tree(&t.path(".cc-switch/skills/demo"), Some(&p), false).unwrap();
    t.cc()
        .execute_batch("UPDATE skills SET enabled_claude=1")
        .unwrap();
    let plan = t.call(disable.clone()).unwrap();
    assert_eq!(plan["quick"], false);
    assert_eq!(plan["items"][0]["skip"], false);
    fs::write(p.join(".local"), "private").unwrap();
    assert_eq!(t.apply(disable)["skipped"], 1);
    assert!(p.join(".local").is_file());
}
#[test]
fn avatar_cache_does_not_fetch_or_touch_the_ccs_db() {
    let t = Lab::new();
    let st = Store::open(t.0.path()).unwrap();
    st.state
        .execute(
            "INSERT INTO avatars VALUES('github:publisher',?,?)",
            rusqlite::params![vec![123u8], now()],
        )
        .unwrap();
    assert_eq!(market::avatar(&st.state, "Publisher").unwrap(), vec![123u8]);
    assert!(market::avatar(&st.state, "../other").is_err());
    assert!(t.cc().prepare("SELECT * FROM avatars").is_err());
}
#[test]
#[ignore = "uses the public GitHub service; only writes to a temporary test home"]
fn marketplace_install_stays_in_test_home() {
    let t = Lab::new();
    let res = t.apply(json!({"op":"install","source":"vercel-labs/skills","keys":["find-skills"]}));
    assert_eq!(res["done"], 1, "{res}");
    let doc = document(&t.path(".cc-switch/skills/find-skills")).unwrap();
    assert_eq!(front(&doc).0, "find-skills");
    assert!(!t.path(".claude/skills/find-skills").exists());
    let skill = t.call(json!({"op":"show","keys":["find-skills"]})).unwrap();
    assert_eq!(skill["skill"]["githubOwner"], "vercel-labs");
}
#[test]
#[ignore = "network: GitHub in disposable library"]
fn upstream_detects_an_old_install_backs_up_and_preserves_edits() {
    let t = Lab::new();
    t.apply(json!({"op":"install","source":"vercel-labs/skills","keys":["find-skills"]}));
    let path = t.path(".cc-switch/skills/find-skills");
    let latest = document(&path).unwrap();
    t.put(
        ".cc-switch/skills/find-skills",
        "---\nname: find-skills\n---\nold version",
    );
    let old = tree(&path, None, true).unwrap();
    t.cc()
        .execute(
            "UPDATE skills SET content_hash=? WHERE directory='find-skills'",
            [old],
        )
        .unwrap();
    t.apply(json!({"op":"enable","keys":["find-skills"],"agents":["claude","agy"]}));
    let result = t.call(json!({"op":"check-updates"})).unwrap();
    assert_eq!(result["items"][0]["state"], "available", "{result}");
    let req = json!({"op":"update","keys":["find-skills"]});
    let plan = t.call(req.clone()).unwrap();
    let edit = t.path(".gemini/config/skills/find-skills/.user");
    fs::write(&edit, "mine").unwrap();
    assert!(
        t.call(json!({"op":"update","keys":["find-skills"],"token":plan["token"],"apply":true}))
            .is_err()
    );
    assert!(edit.exists());
    fs::remove_file(edit).unwrap();
    let report = t.apply(req);
    assert_eq!(report["done"], 1);
    let backup = PathBuf::from(report["results"][0]["detail"]["backup"].as_str().unwrap());
    assert!(
        document(&backup.join("previous"))
            .unwrap()
            .contains("old version")
    );
    assert_eq!(document(&path).unwrap(), latest);
    assert_eq!(
        document(&t.path(".gemini/config/skills/find-skills")).unwrap(),
        latest
    );
    assert_eq!(
        document(&t.path(".claude/skills/find-skills")).unwrap(),
        latest
    );
}
#[test]
fn identical_native_pi_copies_are_managed_and_can_be_toggled() {
    let t = Lab::new();
    let skill = document(&t.path(".cc-switch/skills/demo")).unwrap();
    t.put(".pi/agent/skills/demo", &skill);
    let snap = t.call(json!({"op":"list"})).unwrap();
    let pi = snap["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["managed"] == true)
        .unwrap();
    let loc = pi["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["agent"] == "pi")
        .unwrap();
    assert_eq!(loc["status"], "verified");
    let res = t.apply(json!({"op":"disable","keys":["ccs:local:demo"],"agents":["pi"]}));
    assert_eq!(res["done"], 1);
    assert!(!t.path(".pi/agent/skills/demo").exists());
    assert!(t.path(".cc-switch/skills/demo/SKILL.md").is_file());
    t.put(".pi/agent/skills/demo", "different");
    assert_eq!(
        t.call(json!({"op":"enable","keys":["ccs:local:demo"],"agents":["pi"]}))
            .unwrap()["items"][0]["skip"],
        true
    );
    assert_eq!(
        document(&t.path(".pi/agent/skills/demo")).unwrap(),
        "different"
    );
}

#[test]
fn resync_restores_missing_managed_link_and_leaves_external_copies_alone() {
    let t = Lab::new();
    t.apply(json!({"op":"enable","keys":["ccs:local:demo"],"agents":["claude"]}));
    let link = t.path(".claude/skills/demo");
    assert!(points_to(&link, &t.path(".cc-switch/skills/demo")));
    fs::remove_dir(&link).unwrap();
    assert!(!link.exists());
    let preview = t.call(json!({"op":"resync"})).unwrap();
    assert!(
        preview["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["agent"] == "claude" && i["op"] == "enable" && i["skip"] == false),
        "{preview}"
    );
    let result = t.apply(json!({"op":"resync"}));
    assert_eq!(result["done"], 1);
    assert!(points_to(&link, &t.path(".cc-switch/skills/demo")));
    t.put(".pi/agent/skills/demo", "user copy");
    let again = t.call(json!({"op":"resync"})).unwrap();
    assert_eq!(again["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        document(&t.path(".pi/agent/skills/demo")).unwrap(),
        "user copy"
    );
}

#[test]
fn remove_backs_up_library_and_managed_places_but_keeps_external() {
    let t = Lab::new();
    t.apply(json!({"op":"enable","keys":["ccs:local:demo"],"agents":["claude","agy"]}));
    t.put(".pi/agent/skills/demo", "external copy");
    let preview = t
        .call(json!({"op":"remove","keys":["ccs:local:demo"]}))
        .unwrap();
    assert!(
        preview["items"][0]["note"]
            .as_str()
            .unwrap()
            .contains("备份")
    );
    let result = t.apply(json!({"op":"remove","keys":["ccs:local:demo"]}));
    assert_eq!(result["done"], 1);
    let backup = PathBuf::from(result["results"][0]["detail"]["backup"].as_str().unwrap());
    assert!(backup.join("removed.json").is_file());
    assert!(backup.join("library-demo/SKILL.md").is_file());
    assert!(backup.join("copy-agy-demo/SKILL.md").is_file());
    assert!(!t.path(".cc-switch/skills/demo").exists());
    assert!(!t.path(".claude/skills/demo").exists());
    assert!(!t.path(".gemini/config/skills/demo").exists());
    assert_eq!(
        document(&t.path(".pi/agent/skills/demo")).unwrap(),
        "external copy"
    );
    assert_eq!(
        t.cc()
            .query_row("SELECT count(*) FROM skills", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(t.call(json!({"op":"remove","keys":["demo"]})).is_err());
}

#[test]
fn incompatible_schema_is_readonly() {
    let t = Lab::new();
    t.cc().execute_batch("PRAGMA user_version=32").unwrap();
    assert!(t.call(json!({"op":"list"})).unwrap()["blocked"].is_string());
    assert!(
        t.call(json!({"op":"enable","keys":["demo"],"agents":["pi"]}))
            .is_err()
    );
}
#[test]
fn failed_transaction_restores_original() {
    let t = Lab::new();
    t.put(".claude/skills/extra", "local");
    t.cc()
        .execute_batch(
            "CREATE TRIGGER fail BEFORE UPDATE ON skills BEGIN SELECT RAISE(ABORT,'cancel'); END;",
        )
        .unwrap();
    let mut r = json!({"op":"import","keys":["extra"]});
    let p = t.call(r.clone()).unwrap();
    r["token"] = p["token"].clone();
    r["apply"] = json!(true);
    assert_eq!(t.call(r).unwrap()["failed"], 1);
    assert!(!t.path(".cc-switch/skills/extra").exists());
    assert_eq!(document(&t.path(".claude/skills/extra")).unwrap(), "local");
}
#[test]
fn reject_paths_and_plugin_ownership() {
    for bad in [
        "", "..", "../abc", ".system", "abc\\x", "C:bad", "aux.txt", "x..", "foo ", "/etc",
    ] {
        assert!(!valid_dir(bad))
    }
    let t = Lab::new();
    t.put(".dsh/skills/sillytavern", "plugin");
    assert_eq!(
        t.apply(json!({"op":"import","keys":["sillytavern"]}))["skipped"],
        1
    );
    assert!(!market::valid("../project", "ok"));
    assert!(!market::valid("repo/dir", ".."));
}
