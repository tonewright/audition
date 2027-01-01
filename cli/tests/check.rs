#[macro_use]
#[path = "../../tests/headers/mod.rs"]
mod headers;

use audition::{Checker, DESCRIPTION, EXPORT};
use std::{
    fs,
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};

#[test]
fn version_uses_the_installed_command_name() {
    let output = Command::new(env!("CARGO_BIN_EXE_audition"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("audition {}", env!("CARGO_PKG_VERSION"))
    );
}

fn folder(description: &str) -> TempDir {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join(".overtone")).unwrap();
    fs::write(dir.path().join(DESCRIPTION), description).unwrap();
    fs::write(dir.path().join(EXPORT), exported!("[mesh.main]\n")).unwrap();
    dir
}

fn cli(root: &TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_audition"))
        .arg("check")
        .arg(root.path())
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn json_is_deterministic_and_matches_library_without_writing() {
    let dir = folder(described!("id='demo'\n[mesh.main]\nmodel='missing.glb'\n"));
    let r = Checker::new().check(dir.path()).unwrap();
    let first = cli(&dir, &["--json"]);
    assert_eq!(first.status.code(), Some(1));
    assert_eq!(first.stdout, cli(&dir, &["--json"]).stdout);
    let json: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(json, serde_json::to_value(r).unwrap());
    assert_eq!(json["findings"][0]["code"], "FILE001");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(
        fs::read_to_string(dir.path().join(DESCRIPTION)).unwrap(),
        described!("id='demo'\n[mesh.main]\nmodel='missing.glb'\n")
    );
}

#[test]
fn strict_changes_policy_only() {
    let dir = folder(described!(""));
    let normal = cli(&dir, &["--json"]);
    let strict = cli(&dir, &["--json", "--strict"]);
    assert_eq!(normal.status.code(), Some(0));
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(strict.stdout, normal.stdout);
    assert!(
        String::from_utf8(cli(&dir, &[]).stdout)
            .unwrap()
            .contains("Warning ID001")
    );
}

#[test]
fn human_output_prioritizes_errors_and_explains_the_next_step() {
    let dir = folder(described!(
        "[mesh.main]\nmodel='gone.glb'\n[material.Idle]\nover='game'\n"
    ));
    let run = cli(&dir, &[]);
    let text = String::from_utf8(run.stdout).unwrap();
    let error = text.find("Error FILE001  overtone.mod.toml:3:7").unwrap();
    let warning = text.find("Warning ID001").unwrap();
    let advice = text.find("Advice REF001").unwrap();
    assert!(
        error < warning && warning < advice && text.contains("Help  Restore"),
        "{text}"
    );
    assert!(text.contains("Failed  |  1 error  |  1 warning  |  1 advisory  |  0 skipped"));
    let run = cli(&folder(described!("")), &["--strict"]);
    assert_eq!(run.status.code(), Some(1));
    assert!(
        String::from_utf8(run.stdout)
            .unwrap()
            .contains("Failed under --strict")
    );
}

#[test]
fn skipped_groups_expand_in_json() {
    let example = |json| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_audition"));
        command
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["check", "../examples/two-forms"]);
        if json {
            command.arg("--json");
        }
        let run = command.output().unwrap();
        assert_eq!(run.status.code(), Some(3));
        String::from_utf8(run.stdout).unwrap()
    };
    let human = example(false);
    assert!(human.contains("1 more in this group. Use --json") && human.contains("4 skipped"));
    let report: serde_json::Value = serde_json::from_str(&example(true)).unwrap();
    assert_eq!(report["skipped"].as_array().unwrap().len(), 4);
}

#[test]
fn incomplete_is_distinct_from_failed_and_operational_errors() {
    let dir = folder(described!("id='demo'\n"));
    fs::remove_file(dir.path().join(EXPORT)).unwrap();
    let out = cli(&dir, &["--json"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("incomplete")
    );
    fs::remove_file(dir.path().join(DESCRIPTION)).unwrap();
    let out = cli(&dir, &["--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

#[test]
fn checks_example_with_explicit_target() {
    let out = Command::new(env!("CARGO_BIN_EXE_audition"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "check",
            "../examples/two-forms",
            "--target",
            "../examples/target.toml",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    for token in [
        "PHYS001",
        "BONE001",
        "BONE003",
        "Suggested spelling \"cuff.R\"",
    ] {
        assert!(text.contains(token), "{text}")
    }
}

#[cfg(unix)]
#[test]
fn linked_file_is_never_treated_as_an_asset() {
    let dir = folder(described!(
        "id='demo'\n[mesh.main]\nmodel='nested/model.glb'\n"
    ));
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("model.glb"), b"data").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("nested")).unwrap();
    assert_eq!(cli(&dir, &[]).status.code(), Some(3));
}

#[test]
fn shared_assets_need_a_containing_library_and_stay_under_it() {
    let library = tempdir().unwrap();
    let root = library.path().join("mod");
    fs::create_dir_all(root.join(".overtone")).unwrap();
    fs::write(
        root.join(EXPORT),
        exported!("[mesh.main]\n[mesh.main.component.4]\nruns=[]\n"),
    )
    .unwrap();
    fs::write(
        root.join(DESCRIPTION),
        described!("id='demo'\n[part.4]\ndiffuse='../shared.dds'"),
    )
    .unwrap();
    fs::write(library.path().join("shared.dds"), [1]).unwrap();
    let run = |boundary: Option<&std::path::Path>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_audition"));
        cmd.arg("check").arg(&root);
        if let Some(dir) = boundary {
            cmd.arg("--library-root").arg(dir);
        }
        cmd.output().unwrap()
    };
    assert_eq!(run(None).status.code(), Some(1));
    assert_eq!(run(Some(library.path())).status.code(), Some(0));
    let elsewhere = tempdir().unwrap();
    assert_eq!(run(Some(elsewhere.path())).status.code(), Some(2));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(elsewhere.path(), library.path().join("link")).unwrap();
        fs::write(
            root.join(DESCRIPTION),
            described!("id='demo'\n[part.4]\ndiffuse='../link/lost.dds'"),
        )
        .unwrap();
        assert_eq!(run(Some(library.path())).status.code(), Some(3));
    }
}

#[test]
fn snapshot_is_opt_in_versioned_and_bound_to_both_records() {
    use audition::{Evidence, native::runtime::*};
    let text = described!("id='demo'\n");
    let dir = folder(text);
    let file = dir.path().join("facts.json");
    let mut facts = Evidence::new("build-7".into(), text, exported!("[mesh.main]\n"));
    facts.plan = Some(Default::default());
    facts.observed = Some(Observations {
        builds: [1, 2].into(),
        ..Default::default()
    });
    facts.textures = Some(Textures::default());
    facts.pulls = Some(Pulls::default());
    fs::write(&file, serde_json::to_vec(&facts).unwrap()).unwrap();
    let run = || cli(&dir, &["--json", "--facts", file.to_str().unwrap()]);
    let parsed = || serde_json::from_slice::<serde_json::Value>(&run().stdout).unwrap();
    let got = parsed();
    assert_eq!(got["runtime"], "build-7");
    assert_eq!(got["findings"][0]["code"], "OBSERVED001");
    assert_eq!(
        got,
        serde_json::to_value(
            Checker::new()
                .with_facts(facts.clone())
                .unwrap()
                .check(dir.path())
                .unwrap()
        )
        .unwrap()
    );
    for key in [DESCRIPTION, EXPORT] {
        let path = dir.path().join(key);
        let old = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{old}\n")).unwrap();
        assert_eq!(run().status.code(), Some(3));
        assert_eq!(parsed()["skipped"][0]["check"], "runtime");
        assert_eq!(parsed()["findings"], serde_json::json!([]));
        fs::write(&path, old).unwrap();
    }
    facts.schema = 99;
    fs::write(&file, serde_json::to_vec(&facts).unwrap()).unwrap();
    assert_eq!(run().status.code(), Some(2));
}

#[test]
fn conflicts_report_both_locations() {
    let dir = folder(described!(
        "id='demo'\n[material.Test]\nparams.x=1\nparams.x0=2\n"
    ));
    let run = cli(&dir, &[]);
    let text = String::from_utf8(run.stdout).unwrap();
    assert!(
        text.contains("Error ROWS002  overtone.mod.toml:5:8")
            && text.contains("Related  overtone.mod.toml:4:8"),
        "{text}"
    );
}

#[test]
fn syntax_errors_name_the_problem_without_parser_debug_names() {
    let dir = folder(described!("id='one'\nid='two'\n"));
    let text = String::from_utf8(cli(&dir, &[]).stdout).unwrap();
    assert!(
        text.contains("Duplicate key.") && !text.contains("KeyTwice"),
        "{text}"
    );
}

#[test]
fn component_diagnostics_match_the_library_and_keep_schema_one() {
    let dir = folder(described!("id='demo'\n"));
    let export = exported!(
        "[mesh.main.component.4]\nbones=[0,65534]\n[mesh.main.component.04]\nbones=[65535]\n"
    );
    fs::write(dir.path().join(EXPORT), export).unwrap();
    let result = cli(&dir, &["--json"]);
    assert_eq!(result.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let expected = Checker::new().check(dir.path()).unwrap();
    assert_eq!(report, serde_json::to_value(expected).unwrap());
    assert_eq!(report["schema"], 1);
    let part = serde_json::json!({"mesh":"main","number":4});
    for finding in report["findings"].as_array().unwrap() {
        assert_eq!(finding["component"], part);
    }
    let skip = &report["skipped"][0];
    assert_eq!(skip["check"], "palette");
    assert_eq!(skip["component"], part);
    assert_eq!(skip["cause"], "missing_palette_minimum");
}
