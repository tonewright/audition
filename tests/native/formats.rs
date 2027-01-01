use super::{DESCRIPTION, EXPORT, MOD, Status, check, codes};
use stave_records::Kind;
use stave_schema::FORMAT;

#[test]
fn readme_headers_match_stave() {
    let rows: Vec<_> = include_str!("../../README.md")
        .lines()
        .skip_while(|line| *line != "## Formats")
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter_map(|line| line.trim_matches('|').split_once('|'))
        .filter(|(file, _)| file.trim().starts_with('`'))
        .map(|(file, header)| {
            (
                file.trim().trim_matches('`'),
                header.trim().trim_matches('`'),
            )
        })
        .collect();
    let description = format!("format = {FORMAT}");
    let export = Kind::Export.header();
    assert_eq!(
        rows,
        [(DESCRIPTION, description.as_str()), (EXPORT, export.trim())]
    );
}

#[test]
fn the_example_states_the_versions_stave_reads() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let bless = std::env::var_os("AUDITION_BLESS").is_some();
    let held = |file: &str, want: &dyn Fn(&str) -> String| {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let want = want(&text);
        if bless && text != want {
            std::fs::write(root.join(file), &want).unwrap();
        }
        assert!(
            bless || text == want,
            "examples/{file} is not at Stave's version: AUDITION_BLESS=1 writes it"
        );
        want
    };
    let headed =
        |header: String| move |text: &str| header.clone() + text.split_once('\n').unwrap().1;
    let description = held(
        "two-forms/overtone.mod.toml",
        &headed(format!("format = {FORMAT}\n")),
    );
    let export = held(
        "two-forms/.overtone/export.toml",
        &headed(Kind::Export.header()),
    );
    held("target.toml", &|text| {
        let (before, rest) = text.split_once("fingerprint = \"").unwrap();
        let digest = audition::fingerprint(&description, &export);
        format!("{before}fingerprint = \"{digest}{}", &rest[digest.len()..])
    });
}

#[test]
fn current_headers_pass_without_host_facts() {
    let text = format!("format = {FORMAT}\nid = 'sample'\n");
    let export = format!("{}[mesh.main]\n", Kind::Export.header());
    let report = check(&text, Some(&export));
    assert_eq!(report.status(), Status::Passed, "{report:?}");
    assert!(report.fingerprint().is_some());
}

#[test]
fn unsupported_descriptions_fail_before_touching_assets() {
    for header in [
        String::new(),
        format!("format={}", FORMAT - 1),
        format!("format={}", FORMAT + 1),
    ] {
        let text = format!("{header}\nid='sample'\n[mesh.main]\nmodel='never.glb'");
        let report = check(&text, None);
        assert_eq!(report.status(), Status::Failed, "{header}");
        assert_eq!(codes(&report), ["FORMAT001"]);
        assert_eq!(report.findings()[0].location.file, DESCRIPTION);
        assert!(report.skipped().iter().any(|s| s.check == "dependent"));
    }
}

#[test]
fn unsupported_exports_cannot_supply_evidence() {
    let (key, versions) = Kind::Export.versions();
    let current = versions.version();
    for version in [None, Some(current - 1), Some(current + 1)] {
        // A wider reader needs an explicit compatibility review and updated documentation.
        assert_eq!(
            versions.read_at(versions.judge(version)),
            None,
            "Review support for export {version:?}"
        );
        let header = version.map_or_else(String::new, |v| format!("{key}={v}"));
        let export = format!("# generated\n{header}\n[mesh.main]\n");
        let report = check(super::SIMPLE, Some(&export));
        assert_eq!(report.status(), Status::Failed, "{header}");
        assert_eq!(codes(&report), ["EXPORT001"]);
        let finding = &report.findings()[0];
        let location = &finding.location;
        assert_eq!(location.file, EXPORT);
        match version {
            Some(value) => {
                assert!(finding.message.starts_with("Unsupported export version."));
                assert_eq!(location.line, 2);
                assert_eq!(&export[location.start..location.end], value.to_string());
            }
            None => {
                assert!(finding.message.starts_with("Missing export version."));
                assert_eq!((location.start, location.end), (0, 0));
            }
        }
        assert!(report.fingerprint().is_none());
        assert!(report.skipped().iter().any(|s| s.check == "export"));
    }
}

#[test]
fn syntax_errors_fail_before_touching_assets() {
    let text = format!("format={FORMAT}\nformat={FORMAT}\n[mesh.main]\nmodel='never.glb'");
    let report = check(&text, None);
    assert!(codes(&report).contains(&"DESC001"));
    assert_eq!(report.status(), Status::Failed);
}

#[test]
fn malformed_exports_are_not_used_for_cross_checks() {
    let header = Kind::Export.header();
    for export in [
        format!("{header}{header}"),
        format!("{header}[mesh.main.component.abc]\n"),
    ] {
        let report = check(MOD, Some(&export));
        assert_eq!(report.status(), Status::Failed);
        assert!(codes(&report).iter().any(|s| s.starts_with("EXPORT")));
        assert!(report.fingerprint().is_none());
    }
}
