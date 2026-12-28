use audition::{
    Checker, DESCRIPTION, EXPORT, Files, Report, Severity, Status, Target, fingerprint,
};
use std::io;

const MOD: &str = include_str!("../examples/two-forms/overtone.mod.toml");
const EXPORTS: &str = include_str!("../examples/two-forms/.overtone/export.toml");
const FACTS: &str = include_str!("../examples/target.toml");
const SIMPLE: &str = "format=98\nid='demo'\n";
const MAIN: &str = "export=35\n[mesh.main]\n";

struct Memory<'a>(&'a str, Option<&'a str>);
impl Files for Memory<'_> {
    fn text(&self, key: &str) -> io::Result<String> {
        match key {
            DESCRIPTION => Some(self.0),
            EXPORT => self.1,
            _ => panic!("unexpected text lookup {key}"),
        }
        .map(String::from)
        .ok_or(io::ErrorKind::NotFound.into())
    }
    fn size(&self, path: &str) -> io::Result<u64> {
        match path {
            "A/skin.dds" | "shared.dds" | "A/model.glb" | "B/model.glb" | "main.buf" => Ok(48),
            "empty.glb" => Ok(0),
            "locked.glb" => Err(io::ErrorKind::PermissionDenied.into()),
            "missing.glb" | "B/skin.dds" => Err(io::ErrorKind::NotFound.into()),
            _ => panic!("unexpected asset lookup {path}"),
        }
    }
}

fn check(text: &str, export: Option<&str>) -> Report {
    Checker::new().check_files(&Memory(text, export)).unwrap()
}
fn codes(r: &Report) -> Vec<&str> {
    r.findings().iter().map(|f| f.code.as_str()).collect()
}
fn capacity(text: &str, export: &str, count: u32) -> Checker {
    let mut t = Target::from_toml(FACTS).unwrap();
    t.resolved = Some(audition::Resolved {
        fingerprint: fingerprint(text, export),
        spring_slots: [("base".into(), 32), ("stage".into(), count)].into(),
    });
    Checker::new().with_target(t).unwrap()
}

#[test]
fn two_independent_meshes_can_each_use_all_slots() {
    let text = MOD.replace("cuf.R", "cuff.R");
    let export = EXPORTS.replace("[0, 1]", "[0, 1, 2]");
    let r = capacity(&text, &export, 32)
        .check_files(&Memory(&text, Some(&export)))
        .unwrap();
    assert_eq!(r.status(), Status::Passed, "{r:?}");
    assert!(r.findings().is_empty());
    let r = capacity(&text, &export, 33)
        .check_files(&Memory(&text, Some(&export)))
        .unwrap();
    assert_eq!(codes(&r), ["PHYS001"]);
    let counts = r.findings()[0].counts.as_ref().unwrap();
    assert_eq!((counts.actual, counts.limit), (33, 32));
}

#[test]
fn one_typo_one_short_list_and_one_overflow() {
    let r = capacity(MOD, EXPORTS, 33)
        .check_files(&Memory(MOD, Some(EXPORTS)))
        .unwrap();
    assert_eq!(codes(&r), ["PHYS001", "BONE003", "BONE001"], "{r:?}");
    assert_eq!(r.findings()[1].location.line, 7);
    assert_eq!(r.findings()[2].location.line, 13);
    assert_eq!(r.status(), Status::Failed);
}

#[test]
fn changing_either_file_invalidates_slot_evidence() {
    let c = capacity(MOD, EXPORTS, 33);
    for (m, e) in [
        (format!("{MOD}\n"), EXPORTS.into()),
        (MOD.into(), format!("{EXPORTS}\n")),
    ] {
        let r = c.check_files(&Memory(&m, Some(&e))).unwrap();
        assert!(!codes(&r).contains(&"PHYS001"));
        assert!(
            r.skipped()
                .iter()
                .any(|s| s.check == "spring_capacity" && s.reason.contains("stale"))
        );
    }
}

#[test]
fn no_target_never_guesses_from_statement_count() {
    let r = check(MOD, Some(EXPORTS));
    assert_eq!(r.status(), Status::Incomplete, "{r:?}");
    assert_eq!(
        r.skipped()
            .iter()
            .map(|s| s.check.as_str())
            .collect::<Vec<_>>(),
        ["bone_names", "palette", "palette", "spring_capacity"]
    );
}

#[test]
fn target_mismatch_blocks_compatibility_findings() {
    for wrong in [
        MOD.replace("sample", "other"),
        MOD.replace("Dancer", "Other"),
    ] {
        let r = capacity(&wrong, EXPORTS, 33)
            .check_files(&Memory(&wrong, Some(EXPORTS)))
            .unwrap();
        assert_eq!(codes(&r), ["TARGET001"]);
    }
}

#[test]
fn bad_or_unknown_target_contract_is_rejected() {
    for text in [
        FACTS.replace("schema = 1", "schema = 2"),
        FACTS.replace("spring_limit", "spring_limt"),
        FACTS.replace("4 = 3", "04 = 3"),
    ] {
        assert!(Target::from_toml(&text).is_err(), "{text}");
    }
}

#[test]
fn spelling_offsets_are_bytes_and_columns_are_characters() {
    let text =
        "format=98\r\nid='demo'\r\n[bones.Body]\r\nbones=['腕']\r\nlike='soft'\r\nsetle=0.3\r\n";
    let r = check(text, Some(MAIN));
    let f = r
        .findings()
        .iter()
        .find(|f| f.suggestion.as_deref() == Some("settle"))
        .unwrap_or_else(|| panic!("{r:?}"));
    let at = &f.location;
    assert_eq!((at.line, at.column), (6, 1));
    assert_eq!(&text[at.start..at.end], "setle");
}

#[test]
fn missing_id_warns_even_when_export_is_absent() {
    let r = check("format=98\n", None);
    assert_eq!(codes(&r), ["ID001"]);
    assert_eq!(r.findings()[0].severity, Severity::Warning);
    assert_eq!(r.status(), Status::Incomplete);
}

#[test]
fn syntax_and_format_fail_before_touching_assets() {
    for (text, code) in [
        ("format=98\nformat=98", "DESC001"),
        ("format=99", "FORMAT001"),
        ("", "FORMAT001"),
    ] {
        let r = check(&format!("{text}\n[mesh.main]\nmodel='never.glb'"), None);
        assert!(codes(&r).contains(&code));
        assert_eq!(r.status(), Status::Failed);
    }
}

#[test]
fn rejected_export_is_not_used_for_cross_checks() {
    for e in [
        "export=36\n",
        "export=35\nexport=35\n",
        "export=35\n[mesh.main.component.abc]\n",
    ] {
        let r = check(MOD, Some(e));
        assert_eq!(r.status(), Status::Failed);
        assert!(codes(&r).iter().any(|s| s.starts_with("EXPORT")));
        assert!(r.fingerprint().is_none());
    }
}

#[test]
fn models_are_root_relative_and_part_textures_mesh_relative() {
    let text = format!(
        "{SIMPLE}[mesh.a]\nfolder='A'\nmodel='A/model.glb'\n[mesh.b]\nfolder='B'\nmodel='B/model.glb'\n[part.1]\nmesh='a'\ndiffuse='skin.dds'\nnormal='/shared.dds'\n[part.2]\nmesh='b'\ndiffuse='skin.dds'\neffectmask='#00000000'\n"
    );
    let r = check(&text, Some("export=35\n[mesh.a]\n[mesh.b]\n"));
    assert_eq!(codes(&r), ["FILE001"], "{r:?}");
    assert!(r.findings()[0].message.contains("B/skin.dds"));
}

#[test]
fn ambiguous_folders_are_never_resolved_by_guessing() {
    let text = format!(
        "{SIMPLE}[mesh.a]\nfolder='A'\n[mesh.b]\nfolder='B'\n[part.1]\ndiffuse='unknown.dds'\n"
    );
    let r = check(&text, Some("export=35\n[mesh.a]\n[mesh.b]\n"));
    assert!(r.skipped().iter().any(|s| s.check == "texture"));
}

#[test]
fn unsafe_paths_never_reach_the_host() {
    for name in [
        "../bad",
        "NUL.glb",
        "A/../model.glb",
        "A/../../bad",
        "C:/bad",
        "//share/mod",
        "a:stream",
        "/outside",
        r"..\bad",
        r"\bad",
    ] {
        let r = check(&format!("{SIMPLE}[mesh.main]\nmodel='{name}'"), Some(MAIN));
        assert!(codes(&r).contains(&"PATH001"), "{name} {r:?}");
    }
}

#[test]
fn missing_empty_and_inaccessible_assets_are_distinct() {
    for (name, result) in [
        ("missing.glb", Some("FILE001")),
        ("empty.glb", Some("FILE002")),
        ("locked.glb", None),
    ] {
        let r = check(&format!("{SIMPLE}[mesh.main]\nmodel='{name}'"), Some(MAIN));
        assert_eq!(codes(&r), result.into_iter().collect::<Vec<_>>());
        assert_eq!(
            r.status(),
            if result.is_none() {
                Status::Incomplete
            } else {
                Status::Failed
            }
        );
    }
}

#[test]
fn reject_reserved_slots_and_wrong_types() {
    for value in ["[65535]", "[-1]", "[2.0]", "[1,'2']", "1"] {
        let r = check(
            SIMPLE,
            Some(&format!("{MAIN}[mesh.main.component.1]\nbones={value}")),
        );
        assert_eq!(codes(&r), ["BONE002"], "{value}");
    }
}

#[test]
fn buffer_records_must_have_a_positive_stride() {
    for (stride, code) in [(0, Some("BUFFER002")), (13, Some("BUFFER003")), (12, None)] {
        let e =
            format!("{MAIN}[mesh.main.buffers]\nposition={{file='main.buf',stride={stride}}}\n");
        assert_eq!(
            codes(&check(SIMPLE, Some(&e))),
            code.into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn unusable_ids_keep_their_own_location_and_never_hide_schema_errors() {
    for value in ["''", "'  '", r#""\t""#, "123"] {
        let text = format!("format=98\nid={value}\n");
        for export in [None, Some(MAIN)] {
            let r = check(&text, export);
            let mut ids = r.findings().iter().filter(|f| f.code == "ID001");
            let id = ids.next().unwrap();
            assert!(ids.next().is_none());
            assert_eq!(id.severity, Severity::Warning);
            assert_eq!(id.location.line, 2);
            assert_eq!(&text[id.location.start..id.location.end], value);
            assert_eq!(codes(&r).contains(&"DESC002"), value == "123");
        }
    }
    for export in [None, Some(MAIN)] {
        assert!(!codes(&check(SIMPLE, export)).contains(&"ID001"));
    }
}
