#[macro_use]
mod headers;
#[path = "native/formats.rs"]
mod formats;

use audition::{
    Checker, DESCRIPTION, EXPORT, Files, Report, Severity, Status, Target, fingerprint,
};
use std::io;

const MOD: &str = include_str!("../examples/two-forms/overtone.mod.toml");
const EXPORTS: &str = include_str!("../examples/two-forms/.overtone/export.toml");
const FACTS: &str = include_str!("../examples/target.toml");
const HEAD: &str = described!("");
const SIMPLE: &str = described!("id='demo'\n");
const MAIN: &str = exported!("[mesh.main]\n");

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
    let text = stated!(
        "format=",
        stave_schema::FORMAT,
        "\r\nid='demo'\r\n[bones.Body]\r\nbones=['腕']\r\nlike='soft'\r\nsetle=0.3\r\n"
    );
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
    let r = check(described!(""), None);
    assert_eq!(codes(&r), ["ID001"]);
    assert_eq!(r.findings()[0].severity, Severity::Warning);
    assert_eq!(r.status(), Status::Incomplete);
}

#[test]
fn models_are_root_relative_and_part_textures_mesh_relative() {
    let text = format!(
        "{SIMPLE}[mesh.a]\nfolder='A'\nmodel='A/model.glb'\n[mesh.b]\nfolder='B'\nmodel='B/model.glb'\n[part.1]\nmesh='a'\ndiffuse='skin.dds'\nnormal='/shared.dds'\n[part.2]\nmesh='b'\ndiffuse='skin.dds'\neffectmask='#00000000'\n"
    );
    let r = check(&text, Some(exported!("[mesh.a]\n[mesh.b]\n")));
    assert_eq!(codes(&r), ["FILE001"], "{r:?}");
    assert!(r.findings()[0].message.contains("B/skin.dds"));
}

#[test]
fn ambiguous_folders_are_never_resolved_by_guessing() {
    let text = format!(
        "{SIMPLE}[mesh.a]\nfolder='A'\n[mesh.b]\nfolder='B'\n[part.1]\ndiffuse='unknown.dds'\n"
    );
    let r = check(&text, Some(exported!("[mesh.a]\n[mesh.b]\n")));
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
        let text = format!("{HEAD}id={value}\n");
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

const CAPE: &str = exported!(
    "[mesh.main]\n[mesh.main.buffers]\nindex={file='main.buf',format='R32_UINT',stride=12}\n[mesh.main.component.4]\nruns=[{piece='Cape',at=[0,3]}]\n"
);

#[test]
fn explicit_mesh_typos_are_independent_of_component_evidence() {
    let text = format!("{SIMPLE}[part.4]\nmesh='maim'\n");
    for export in [MAIN, CAPE] {
        let r = check(&text, Some(export));
        assert_eq!(codes(&r), ["REF004"], "{r:?}");
        let issue = &r.findings()[0];
        assert_eq!(issue.location.line, 4);
        assert_eq!(issue.suggestion.as_deref(), Some("main"));
    }
    let missing = check(&text, None);
    assert!(missing.findings().is_empty());
    assert!(missing.skipped().iter().any(|s| s.check == "references"));
}

#[test]
fn missing_ambiguous_and_repeated_parts_have_different_causes() {
    let missing = format!("{SIMPLE}[part.5]\n");
    assert_eq!(codes(&check(&missing, Some(CAPE))), ["PART002"]);
    let partial = check(&missing, Some(MAIN));
    assert!(partial.skipped().iter().any(|s| s.check == "components"));
    let multi = format!("{CAPE}[mesh.other]\n");
    assert_eq!(codes(&check(&missing, Some(&multi))), ["PART001"]);
    let repeated =
        format!("{SIMPLE}[part.Z]\nreplaces=4\n[part.A]\nreplaces=4\n[piece.'A/Cape']\n");
    let r = check(&repeated, Some(CAPE));
    assert_eq!(codes(&r), ["PART003"], "{r:?}");
    assert_eq!(r.findings()[0].location.line, 3);
}

#[test]
fn description_only_rules_survive_absent_export() {
    let text = format!(
        "{SIMPLE}[part.coat]\n[option.show]\non.show=['Cape']\n[piece.Cape]\nwhen='show'\n"
    );
    let r = check(&text, None);
    assert_eq!(codes(&r), ["PART004", "PIECE003"], "{r:?}");
    assert!(r.skipped().iter().any(|s| s.check == "pieces"));
}

#[test]
fn only_canonical_unclaimed_part_numbers_create_aliases() {
    let text = format!("{SIMPLE}[piece.'4/Cape']\n[piece.'04/Cape']\n");
    let r = check(&text, Some(CAPE));
    assert_eq!(codes(&r), ["PIECE001"], "{r:?}");
    assert!(r.findings()[0].message.contains("04/Cape"));
    let taken = format!("{SIMPLE}[part.Body]\nreplaces=4\n[piece.'4/Cape']\n");
    assert_eq!(codes(&check(&taken, Some(CAPE))), ["PIECE001"]);
}

#[test]
fn a_part_wins_over_a_piece_once_across_multiple_uses() {
    let text = format!(
        "{SIMPLE}[part.Cape]\nreplaces=4\n[option.style]\non.wear.Cape='neutral'\noff.wear.Cape='game'\n"
    );
    let r = check(&text, Some(CAPE));
    assert_eq!(codes(&r), ["WEAR002"], "{r:?}");
    assert_eq!(r.findings()[0].severity, Severity::Warning);
}

#[test]
fn a_layer_requires_a_local_material_even_when_the_name_is_exported() {
    let text = format!("{SIMPLE}[layer.top]\non='Cape'\nmaterial='Paint'\n");
    let drawn = CAPE.replace("[mesh.main]", "[mesh.main]\nvertices=3");
    let exported = format!("{drawn}[mesh.main.material.Paint]\n");
    for export in [None, Some(drawn.as_str()), Some(exported.as_str())] {
        let r = check(&text, export);
        assert_eq!(codes(&r), ["REF003"], "{r:?}");
        assert_eq!(r.findings()[0].location.line, 5);
    }
    let local = format!("{text}[material.Paint]\nover='own'\n");
    assert!(check(&local, Some(drawn.as_str())).findings().is_empty());
}

#[test]
fn own_is_a_material_base_and_cannot_be_worn_directly() {
    let text = format!("{SIMPLE}[option.style]\non.wear.Cape={{over='own'}}\n");
    assert_eq!(codes(&check(&text, Some(CAPE))), ["REF003"]);
}

#[test]
fn ignored_choices_do_not_contribute_visibility_or_material_roots() {
    let text = format!(
        "{SIMPLE}[material.Paint]\nover='own'\n[option.style]\nchoices=[0,1]\nGhost.show=['Cape']\nGhost.wear.Cape='Paint'\n[piece.Cape]\nwhen='style is 1'\n"
    );
    let r = check(&text, Some(CAPE));
    assert!(!codes(&r).contains(&"PIECE003"), "{r:?}");
    assert!(codes(&r).contains(&"REF001"), "{r:?}");
}

#[test]
fn a_model_key_is_checked_before_opening_the_file() {
    let text = format!("{SIMPLE}[mesh.'bad/key']\nmodel='never.glb'\n");
    assert_eq!(codes(&check(&text, None)), ["MODEL002"]);
}

#[test]
fn underlayer_claims_cannot_reuse_export_keys_or_specify_a_mesh() {
    let text = format!("{SIMPLE}[remove.main]\nunderlayer='vest'\n");
    assert_eq!(codes(&check(&text, Some(CAPE))), ["REMOVE001"]);
    assert!(!codes(&check(&text, None)).contains(&"REMOVE001"));
    assert_eq!(
        codes(&check(&format!("{text}mesh='main'\n"), None)),
        ["REMOVE001"]
    );
}

#[test]
fn opacity_uses_a_declared_slider_and_an_ordered_interval() {
    for (fields, code) in [
        ("opacity={from=0.8,to=0.2}", "OPACITY001"),
        ("opacity={wet=0.5,by='missing'}", "OPACITY002"),
        ("opacity={by='missing'}", "OPACITY003"),
        ("opacity={top=0.5,bottom=0.5,from=0.1}", "OPACITY003"),
        ("opacity=1.1", "OPACITY001"),
        ("outline=-1", "OUTLINE001"),
        ("shadow=42", "SHADOW001"),
    ] {
        let r = check(&format!("{SIMPLE}[piece.Cape]\n{fields}\n"), Some(CAPE));
        assert_eq!(
            r.findings()
                .iter()
                .filter(|f| f.code == code && f.location.line == 4)
                .count(),
            1,
            "{r:?}"
        );
    }
    let r = check(
        &format!(
            "{SIMPLE}[piece.Cape]\nopacity={{top=0.8,bottom=0.1,from=0.1,to=0.9}}\nshadow=true\noutline=1"
        ),
        Some(CAPE),
    );
    assert!(r.findings().is_empty(), "{r:?}");
}

#[test]
fn invalid_card_metadata_is_checked_without_loading_pictures() {
    let text = format!(
        "{SIMPLE}[card]\ncolour='red'\npicture='../card.png'\n[[card.section]]\ncontrols=['missing']\nas='grid'\n"
    );
    let r = check(&text, Some(CAPE));
    for code in ["CARD002", "CARD003", "CARD004", "CARD006"] {
        assert_eq!(codes(&r).iter().filter(|c| **c == code).count(), 1, "{r:?}");
    }
    let valid = format!(
        "{SIMPLE}[card]\ncolour='#c0ffee'\npicture='card.PNG'\n[[card.section]]\ncontrols=['style']\nas='chips'\n[option.style]\nchoices=[0,1]\n"
    );
    assert!(check(&valid, Some(CAPE)).findings().is_empty());
}

#[test]
fn exported_layer_and_reader_material_roots_are_live() {
    let text = format!("{SIMPLE}[material.Glow]\nover='own'\n");
    for extra in [
        "layers=[{layer='Trim',at=[0,3],material='Glow'}]",
        "[[mesh.main.resource]]\nreaders=[{material='Glow'}]",
    ] {
        let body = if extra.starts_with("layers") {
            format!("{text}[material.Base]\nover='game'\n[layer.Trim]\nmaterial='Base'\non='4'\n")
        } else {
            text.clone()
        };
        let mesh = CAPE.replace("[mesh.main]", "[mesh.main]\nvertices=3");
        let r = check(&body, Some(&format!("{mesh}{extra}\n")));
        assert!(r.findings().is_empty(), "{r:?}");
    }
}

#[test]
fn a_chain_entering_a_cycle_keeps_the_prefix_out_of_the_diagnostic() {
    let text = format!(
        "{SIMPLE}[part.4]\nmaterial='A'\n[material.A]\nlike='B'\n[material.B]\nlike='C'\n[material.C]\nlike='B'\n"
    );
    let r = check(&text, Some(CAPE));
    assert_eq!(codes(&r), ["REF002"], "{r:?}");
    let closing = &r.findings()[0];
    assert_eq!(closing.location.line, 10);
    assert_eq!(closing.related.len(), 1);
    assert_eq!(closing.related[0].line, 8);
}

#[test]
fn a_missing_layer_material_is_reported_once() {
    let r = check(&format!("{SIMPLE}[layer.top]\non='Cape'\n"), Some(CAPE));
    assert_eq!(
        codes(&r).iter().filter(|&&c| c == "REF006").count(),
        1,
        "{r:?}"
    );
}

#[test]
fn unknown_colour_space_and_invalid_still_are_not_ignored() {
    let text = format!("{SIMPLE}[color_space]\n'cape.dds'='gamma'\n[option.style]\non.still=1\n");
    let r = check(&text, Some(CAPE));
    for code in ["SPACE001", "STILL001"] {
        assert!(codes(&r).contains(&code), "{r:?}")
    }
}

#[test]
fn palette_context_distinguishes_meshes_and_missing_evidence() {
    use audition::{ComponentRef, SkipCause};
    let part = |mesh: &str| {
        Some(ComponentRef {
            mesh: mesh.into(),
            number: 4,
        })
    };
    let r = check(MOD, Some(EXPORTS));
    let skips: Vec<_> = r
        .skipped()
        .iter()
        .filter(|s| s.check == "palette")
        .map(|s| (s.component.clone(), s.cause))
        .collect();
    assert_eq!(
        skips,
        ["base", "stage"].map(|m| (part(m), Some(SkipCause::MissingPaletteMinimum)))
    );
    let export = EXPORTS.replace("bones = [0, 1, 2]", "");
    let r = capacity(MOD, &export, 32)
        .check_files(&Memory(MOD, Some(&export)))
        .unwrap();
    let skip = r.skipped().iter().find(|s| s.check == "palette").unwrap();
    assert_eq!(
        (skip.component.clone(), skip.cause),
        (part("base"), Some(SkipCause::ImplicitPalette))
    );
    let short = r.findings().iter().find(|f| f.code == "BONE003").unwrap();
    assert_eq!(short.component, part("stage"));
}
