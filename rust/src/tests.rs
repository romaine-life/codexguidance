//! The Go package's tests (guidance_test.go), carried over one for one.

use std::path::Path;

use netfs::filepath;

use crate::*;

fn put(file: &str, text: &str) {
    std::fs::create_dir_all(Path::new(file).parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn at(root: &str, rel: &str) -> String {
    filepath::join(&[root, &filepath::from_slash(rel)])
}

struct Fixture {
    o: Options,
    _dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let o = Options {
        shell_config: filepath::join(&[&root, "shell config"]),
        profile_root: filepath::join(&[&root, "profile5"]),
        home_profile_root: filepath::join(&[&root, "home layer"]),
        codex_home: filepath::join(&[&root, "codex"]),
    };
    for (file, text) in [
        ("setup/codex/guidance.json", r#"{"format":1}"#),
        ("setup/codex/claude-compat.md", "NATIVE TOOL ADAPTATION"),
        (
            "setup/codex/AGENTS.md",
            "Read repository CLAUDE.md even with AGENTS.md.",
        ),
        ("setup/claude/CLAUDE.md", "GLOBAL\n@topics/nested.md"),
        ("setup/claude/topics/nested.md", "NESTED IMPORT"),
        (
            "setup/claude/skills/done/SKILL.md",
            "---\nname: done\ndescription: Also run unasked once finished.\n---\nCANONICAL DONE BODY",
        ),
        ("setup/codex/adapters/done.md", "CODEX THREAD ID ADAPTATION"),
        ("setup/claude/skills/done/references/detail.md", "RESOURCE"),
    ] {
        put(&at(&o.shell_config, file), text);
    }
    put(
        &at(&o.home_profile_root, "claude/CLAUDE.md"),
        "HOME\n@topics/quality.md",
    );
    put(
        &at(&o.home_profile_root, "claude/topics/quality.md"),
        "QUALITY IMPORT",
    );
    put(&at(&o.profile_root, "claude/CLAUDE.md"), "PROFILE FIVE");
    Fixture { o, _dir: dir }
}

fn text(p: &Plan, file: &str) -> String {
    String::from_utf8(p.files[file].clone()).unwrap()
}

#[test]
fn shared_chain_and_workflow_stay_authoritative() {
    let f = fixture();
    let p = build(f.o.clone()).unwrap();
    let core = text(&p, "AGENTS.md");
    let mut last = None;
    for part in [
        "GLOBAL",
        "NESTED IMPORT",
        "HOME",
        "QUALITY IMPORT",
        "PROFILE FIVE",
    ] {
        let i = core.find(part);
        assert!(i.is_some() && i > last, "chain order lost for {part:?}");
        last = i;
    }
    assert!(!core.contains("@topics/"), "unexpanded import");
    let skill = text(&p, "skills/done/SKILL.md");
    for part in [
        "Also run unasked",
        "CODEX THREAD ID ADAPTATION",
        "CANONICAL DONE BODY",
    ] {
        assert!(skill.contains(part), "missing {part}");
    }
    assert!(
        text(&p, "skills/done/agents/openai.yaml").contains("allow_implicit_invocation: true"),
        "automatic done was disabled"
    );
    assert_eq!(
        text(&p, "skills/done/references/detail.md"),
        "RESOURCE",
        "resource lost"
    );
}

#[test]
fn preview_repair_policy_refresh_and_ownership() {
    let f = fixture();
    let o = &f.o;
    put(&at(&o.codex_home, "skills/unrelated/SKILL.md"), "UNRELATED");
    put(
        &at(&o.codex_home, "skills/done/agents/openai.yaml"),
        "policy:\n  allow_implicit_invocation: false\n",
    );
    let p = build(o.clone()).unwrap();
    let r = p.reconcile(true).unwrap();
    assert!(!r.current);
    assert!(
        !Path::new(&at(&o.codex_home, "AGENTS.md")).exists(),
        "preview wrote guidance"
    );
    p.reconcile(false).unwrap();
    let r = build(o.clone()).unwrap().reconcile(true).unwrap();
    assert!(r.current, "not converged: {r:?}");
    put(&at(&o.codex_home, "AGENTS.md"), "CORRUPTED");
    let r = build(o.clone()).unwrap().reconcile(true).unwrap();
    assert!(!r.current, "local drift undetected");
    put(
        &at(&o.shell_config, "setup/claude/skills/done/SKILL.md"),
        "---\nname: done\ndescription: Updated workflow.\ndisable-model-invocation: true\n---\nNEW CANONICAL BODY",
    );
    std::fs::remove_file(at(
        &o.shell_config,
        "setup/claude/skills/done/references/detail.md",
    ))
    .unwrap();
    let p = build(o.clone()).unwrap();
    let r = p.reconcile(false).unwrap();
    assert_eq!(r.removed.len(), 1, "stale owned resource retained: {r:?}");
    assert!(
        text(&p, "skills/done/agents/openai.yaml").contains("false"),
        "new source invocation policy not propagated"
    );
    assert_eq!(
        std::fs::read_to_string(at(&o.codex_home, "skills/unrelated/SKILL.md")).unwrap(),
        "UNRELATED",
        "unrelated skill changed"
    );
}

#[test]
fn native_fork_is_rejected_before_writing() {
    let f = fixture();
    let o = &f.o;
    put(
        &at(&o.shell_config, "setup/codex/skills/done/SKILL.md"),
        "---\nname: done\ndescription: Stale fork.\n---\nEXPLICIT ONLY",
    );
    let err = build(o.clone()).unwrap_err();
    assert!(
        err.to_string().contains("use codex/adapters"),
        "native fork accepted: {err}"
    );
    assert!(
        !Path::new(&o.codex_home).exists(),
        "failed build mutated target"
    );
}

#[test]
fn home_skill_wins_and_metadata_is_preserved() {
    let f = fixture();
    let o = &f.o;
    for root in [&o.profile_root, &o.home_profile_root] {
        put(
            &at(root, "claude/skills/done/SKILL.md"),
            &format!(
                "---\nname: done\ndescription: Layer workflow.\n---\n{}",
                filepath::base(root)
            ),
        );
    }
    put(
        &at(
            &o.home_profile_root,
            "claude/skills/done/agents/openai.yaml",
        ),
        "interface:\n  display_name: Done\npolicy:\n  allow_implicit_invocation: false\n",
    );
    let p = build(o.clone()).unwrap();
    assert!(
        text(&p, "skills/done/SKILL.md").contains("home layer"),
        "home workflow did not win"
    );
    let m = text(&p, "skills/done/agents/openai.yaml");
    assert!(
        m.contains("display_name: Done") && m.contains("allow_implicit_invocation: true"),
        "{m}"
    );
}

#[test]
fn config_preserves_existing_settings() {
    let input = b"# keep this comment\nmodel = 'existing-model'\nproject_doc_fallback_filenames = [\n 'TEAM.md',\n]\nproject_doc_max_bytes = 262144\n[features]\nhooks = true\n";
    let out = merge_config(input, 40000).unwrap();
    let s = String::from_utf8(out.clone()).unwrap();
    for part in [
        "# keep this comment",
        "model = 'existing-model'",
        "TEAM.md",
        "CLAUDE.md",
        "262144",
        "[features]\nhooks = true",
    ] {
        assert!(s.contains(part), "lost config {part}: {s}");
    }
    let again = merge_config(&out, 40000).unwrap();
    assert_eq!(out, again, "config edit not idempotent");
}

#[test]
fn missing_imports_cycles_and_global_overrides_are_visible() {
    let f = fixture();
    let o = &f.o;
    put(
        &at(&o.shell_config, "setup/claude/topics/nested.md"),
        "@../CLAUDE.md",
    );
    let err = build(o.clone()).unwrap_err();
    assert!(err.to_string().contains("cycle"), "cycle hidden: {err}");
    put(
        &at(&o.shell_config, "setup/claude/topics/nested.md"),
        "@missing.md",
    );
    assert!(build(o.clone()).is_err(), "missing import ignored");
    put(&at(&o.shell_config, "setup/claude/topics/nested.md"), "OK");
    put(
        &at(&o.codex_home, "AGENTS.override.md"),
        "EXISTING OVERRIDE",
    );
    assert!(
        build(o.clone()).unwrap().reconcile(false).is_err(),
        "global shadowing override hidden"
    );
}
