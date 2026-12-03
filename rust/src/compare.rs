//! The crate side by side with the Go package (ATT-94). Go's `TestCompare`
//! (compare_test.go) writes generated guidance chains and Codex homes, and the Go's
//! answers, into `$CMP_DIR/go-cases.json`; this test builds each case at the same place,
//! `$CMP_DIR/work`, runs it through the crate, and prints how many it compared and every
//! difference. With no `CMP_DIR` it returns at once, so `cargo test` passes over it.
//! README.md, Testing, says how to run it.

use std::fmt::Write as _;

use netfs::filepath;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::*;

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn set_readonly(file: &str, on: bool) {
    if let Ok(m) = std::fs::metadata(file) {
        let mut p = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(on);
        let _ = std::fs::set_permissions(file, p);
    }
}

fn run_case(work: &str, c: &Value) -> String {
    let _ = std::fs::remove_dir_all(work);
    let files = c["files"].as_object().unwrap();
    for (rel, text) in files {
        let file = filepath::join(&[work, &filepath::from_slash(rel)]);
        std::fs::create_dir_all(filepath::dir(&file)).unwrap();
        std::fs::write(&file, text.as_str().unwrap()).unwrap();
    }
    let readonly: Vec<String> = c["readonly"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect())
        .unwrap_or_default();
    for rel in &readonly {
        set_readonly(&filepath::join(&[work, &filepath::from_slash(rel)]), true);
    }
    let root = |k: &str| -> String {
        let s = c[k].as_str().unwrap_or("");
        if s.is_empty() {
            String::new()
        } else {
            filepath::join(&[work, s])
        }
    };
    let mut out = String::new();
    if let Some(args) = c["main"].as_array() {
        let args: Vec<String> = args
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let mut w = Vec::new();
        let r = crate::main(&args, &mut w);
        let _ = writeln!(out, "main: {}", gostr::quote(&String::from_utf8_lossy(&w)));
        if let Err(e) = r {
            let _ = writeln!(out, "main error: {e}");
        }
    } else {
        let o = Options {
            shell_config: root("shell"),
            profile_root: root("profile"),
            home_profile_root: root("home"),
            codex_home: root("codex"),
        };
        let result = |out: &mut String, label: &str, p: &Plan, dry: bool| match p.reconcile(dry) {
            Err(e) => {
                let _ = writeln!(out, "{label} error: {e}");
            }
            Ok(r) => {
                let b = gojson::marshal(&r).unwrap();
                let _ = writeln!(out, "{label}: {}", String::from_utf8_lossy(&b));
            }
        };
        match build(o.clone()) {
            Err(e) => {
                let _ = writeln!(out, "build error: {e}");
            }
            Ok(p) => {
                for (f, b) in &p.files {
                    let _ = writeln!(out, "file {f} {}", hex(b));
                }
                result(&mut out, "dry", &p, true);
                result(&mut out, "real", &p, false);
                match build(o) {
                    Err(e) => {
                        let _ = writeln!(out, "again build error: {e}");
                    }
                    Ok(p2) => result(&mut out, "again", &p2, true),
                }
            }
        }
    }
    let codex = filepath::join(&[work, "codex"]);
    let fs = netfs::Fs::new(netfs::Options::default());
    let _ = fs.walk_dir(&codex, |path, d, err| {
        if err.is_some() {
            return Ok(());
        }
        let path = path.to_string_lossy().into_owned();
        let rel = if path == codex {
            ".".to_string()
        } else {
            filepath::to_slash(&rel_under(&codex, &path))
        };
        if d.is_some_and(|d| d.is_dir()) {
            let _ = writeln!(out, "tree {rel}/");
        } else {
            let b = std::fs::read(&path).unwrap_or_default();
            let _ = writeln!(out, "tree {rel} {}", hex(&b));
        }
        Ok(())
    });
    for rel in &readonly {
        set_readonly(&filepath::join(&[work, &filepath::from_slash(rel)]), false);
    }
    out
}

#[test]
fn every_answer_is_gos() {
    let Some(dir) = std::env::var("CMP_DIR").ok().filter(|d| !d.is_empty()) else {
        return;
    };
    let text = std::fs::read(format!("{dir}/go-cases.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_slice(&text).unwrap();
    let work = filepath::join(&[&dir, "work"]);
    let (mut compared, mut unstable, mut toml_wording, mut diffs) = (0, 0, 0, 0);
    for (i, c) in cases.iter().enumerate() {
        let want = c["out"].as_str().unwrap();
        if want == "UNSTABLE" {
            unstable += 1;
            continue;
        }
        compared += 1;
        let got = run_case(&work, c);
        if got == want {
            continue;
        }
        // go-toml's error words differ from the toml crate's: the same refusal, worded
        // otherwise, is counted apart.
        let same_but_toml = got.lines().count() == want.lines().count()
            && got.lines().zip(want.lines()).all(|(g, w)| {
                g == w
                    || (g.contains("Codex config: toml: ")
                        && w.contains("Codex config: toml: ")
                        && g.split("Codex config: ").next() == w.split("Codex config: ").next())
            });
        if same_but_toml {
            toml_wording += 1;
            println!(
                "TOML WORDING case {i}:\n  go:   {}\n  rust: {}",
                want.lines()
                    .find(|l| l.contains("Codex config"))
                    .unwrap_or(""),
                got.lines()
                    .find(|l| l.contains("Codex config"))
                    .unwrap_or("")
            );
            continue;
        }
        diffs += 1;
        println!("DIFF case {i}: {}", c);
        for (g, w) in got.lines().zip(want.lines()) {
            if g != w {
                println!("  go:   {w}\n  rust: {g}");
            }
        }
        if got.lines().count() != want.lines().count() {
            println!(
                "  go lines {}, rust lines {}\n--go--\n{want}--rust--\n{got}",
                want.lines().count(),
                got.lines().count()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    println!(
        "{} cases: {compared} compared, {diffs} differences, {toml_wording} differing only in a TOML error's words; {unstable} unstable in Go, left out",
        cases.len()
    );
    assert_eq!(diffs, 0);
}

/// mergeConfig over generated TOML (Go's `TestCompareConfig`): the same documents taken
/// and refused, and the same text written; a refusal worded otherwise by the TOML reader
/// is counted apart.
#[test]
fn config_answers_as_go_does() {
    let Some(dir) = std::env::var("CMP_DIR").ok().filter(|d| !d.is_empty()) else {
        return;
    };
    let text = std::fs::read(format!("{dir}/go-config.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_slice(&text).unwrap();
    let (mut diffs, mut wording) = (
        0,
        std::collections::BTreeMap::<(String, String), usize>::new(),
    );
    for c in &cases {
        let input = c["in"].as_str().unwrap();
        let want = c["out"].as_str().unwrap();
        let got = match merge_config(input.as_bytes(), 1000) {
            Ok(b) => String::from_utf8(b).unwrap(),
            Err(e) => format!("error: {e}"),
        };
        if got == want {
            continue;
        }
        let toml = "error: Codex config: toml: ";
        if got.starts_with(toml) && want.starts_with(toml) {
            *wording
                .entry((
                    want[toml.len()..].to_string(),
                    got[toml.len()..].to_string(),
                ))
                .or_default() += 1;
            continue;
        }
        diffs += 1;
        println!("DIFF {input:?}\n  go:   {want:?}\n  rust: {got:?}");
    }
    let worded: usize = wording.values().sum();
    for ((g, r), n) in &wording {
        println!("WORDING x{n}: go {g:?} / rust {r:?}");
    }
    println!(
        "config: {} cases, {diffs} differences, {worded} refused by both in other words",
        cases.len()
    );
    assert_eq!(diffs, 0);
}
