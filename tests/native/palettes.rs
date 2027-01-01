use super::{EXPORT, EXPORTS, MAIN, MOD, Memory, SIMPLE, capacity, check, codes};
use audition::{ComponentRef, SkipCause};

#[test]
fn reject_reserved_slots_and_wrong_types() {
    for value in ["[65535]", "[-1]", "[2.0]", "[1,'2']", "1"] {
        let r = check(
            SIMPLE,
            Some(&format!("{MAIN}[mesh.main.component.1]\nbones={value}")),
        );
        assert_eq!(codes(&r), ["BONE002"], "{value}");
        let finding = &r.findings()[0];
        let part = finding.component.as_ref().unwrap();
        assert_eq!((part.mesh.as_str(), part.number), ("main", 1));
        assert!(r.skipped().iter().all(|skip| skip.check != "palette"));
    }
}

#[test]
fn palette_context_distinguishes_meshes_and_missing_evidence() {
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

#[test]
fn duplicate_numbers_link_back_to_the_first_declaration_in_the_same_mesh() {
    let export = exported!(
        "[mesh.main.component.4]\n[mesh.main.component.04]\n[mesh.main.component.004]\n[mesh.other.component.4]\n"
    );
    let r = check(SIMPLE, Some(export));
    assert_eq!(codes(&r), ["EXPORT003", "EXPORT003"]);
    for (finding, duplicate) in r.findings().iter().zip(["04", "004"]) {
        let part = finding.component.as_ref().unwrap();
        assert_eq!((part.mesh.as_str(), part.number), ("main", 4));
        let at = &finding.location;
        assert_eq!(&export[at.start..at.end], duplicate);
        let [first] = finding.related.as_slice() else {
            panic!("Missing first declaration")
        };
        assert_eq!(first.file, EXPORT);
        assert_eq!(&export[first.start..first.end], "4");
        assert!(first.start < at.start);
    }
}

#[test]
fn explicit_empty_and_implicit_palettes_have_different_evidence() {
    use audition::native::export::{self, Palette};
    let text = exported!(
        "[mesh.main.component.0]\n[mesh.main.component.1]\nbones=[]\n[mesh.main.component.2]\nbones=[0,65534]\n[mesh.main.component.3]\nbones=[65535]\n"
    );
    let (file, record) = export::read(text).unwrap();
    let tree = file.tree();
    let parts = &record.meshes[0].components;
    let palette = |i: usize| export::palette(tree, &parts[i]);
    assert_eq!(palette(0), Palette::Implicit);
    for (i, slots, list) in [(1, 0, "[]"), (2, 2, "[0,65534]")] {
        let Palette::Explicit { at, slots: count } = palette(i) else {
            panic!("Expected explicit palette for {list}")
        };
        assert_eq!(count, slots);
        assert_eq!(at.of(text), list);
    }
    let Palette::Invalid(at) = palette(3) else {
        panic!("Expected reserved slot")
    };
    assert_eq!(at.of(text), "[65535]");
}
