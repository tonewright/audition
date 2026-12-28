//! Contract tests across the typed and folder entry points.
use audition::{
    Checker, DESCRIPTION, EXPORT, Files,
    native::{Pieces, materials, references},
};
use stave_intent::Intent;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

struct Snapshot<'a>(&'a str, &'a str);
impl Files for Snapshot<'_> {
    fn text(&self, key: &str) -> io::Result<String> {
        Ok(match key {
            DESCRIPTION => self.0,
            EXPORT => self.1,
            _ => panic!("unexpected input"),
        }
        .into())
    }
    fn size(&self, _: &str) -> io::Result<u64> {
        panic!("references need no asset reads")
    }
}

#[test]
fn the_folder_reports_each_decoded_reference_once_at_the_same_span() {
    let description = "format=98\nid='example'\n[option.style]\non.show=['Missing']\non.wear.Cape='Absent'\n[piece.Cape]\n[material.Idle]\nover='own'\n";
    let export =
        "export=35\n[mesh.main]\n[mesh.main.component.4]\nruns=[{piece='Cape',at=[0,3]}]\n";
    let intent = Intent::read(description);
    let mut inventory = Pieces::default();
    inventory.insert(Some("4"), "Cape");
    let active = BTreeMap::from([(intent.options[0].content[0].table, 1)]);
    let mut issues = Vec::new();
    references::pieces(
        &intent,
        &active,
        Some(&inventory),
        |name| name == "4",
        &mut issues,
    );
    let declared = materials::read(&intent, &mut issues);
    let known = materials::Inventory {
        names: BTreeSet::new(),
        worn: BTreeSet::new(),
    };
    materials::check(&intent, &declared, &active, Some(known), &mut issues);
    let mut typed: Vec<_> = issues
        .iter()
        .map(|i| (i.code, i.span.from as usize, i.span.to as usize))
        .collect();
    typed.sort();
    assert_eq!(
        typed.iter().map(|v| v.0).collect::<Vec<_>>(),
        ["PIECE002", "REF001", "REF003"]
    );
    let report = Checker::new()
        .check_files(&Snapshot(description, export))
        .unwrap();
    let mut folder: Vec<_> = report
        .findings()
        .iter()
        .map(|f| (f.code.as_str(), f.location.start, f.location.end))
        .collect();
    folder.sort();
    assert_eq!(folder, typed);
}

#[test]
fn a_host_receives_the_same_binding_that_generated_the_warning() {
    let it = Intent::read(
        "format=98\nid='sample'\n[option.toggle]\non.wear.Cape='game'\noff.wear.Cape='neutral'",
    );
    let active = it.options[0].content.iter().map(|c| (c.table, 1)).collect();
    let mut inventory = Pieces::default();
    inventory.insert(Some("Cape"), "Cape");
    let mut issues = Vec::new();
    let bindings = references::pieces(
        &it,
        &active,
        Some(&inventory),
        |key| key == "Cape",
        &mut issues,
    );
    assert_eq!(bindings["Cape"], references::Target::Component);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].code, "WEAR002");
    assert_eq!(issues[0].level, references::Level::Advice);
}

#[test]
fn a_long_material_chain_marks_only_the_cycle_and_never_uses_recursion() {
    const CHAIN_LENGTH: usize = 4096;
    let last = CHAIN_LENGTH - 1;
    let cycle_start = last - 1;
    let mut text = String::from("format=98\nid='sample'\n[part.4]\nmaterial='m0'\n");
    for i in 0..CHAIN_LENGTH {
        let next = if i == last { cycle_start } else { i + 1 };
        text.push_str(&format!("[material.m{i}]\nlike='m{next}'\n"));
    }
    let it = Intent::read(&text);
    let mut issues = Vec::new();
    let declared = materials::read(&it, &mut issues);
    materials::check(
        &it,
        &declared,
        &BTreeMap::new(),
        Some(materials::Inventory {
            names: BTreeSet::new(),
            worn: BTreeSet::new(),
        }),
        &mut issues,
    );
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].related.len(), 1);
    let parent = |i: usize| declared[&format!("m{i}")].parent();
    assert_eq!(
        parent(cycle_start - 1),
        Some(format!("m{cycle_start}").as_str())
    );
    assert_eq!(parent(cycle_start), None);
    assert_eq!(parent(last), None);
}

#[test]
fn the_host_can_supply_resolved_masks_lazily() {
    use audition::native::appearance::mask_conflict;
    assert_eq!(mask_conflict("Cape", false, || panic!("unused")), None);
    assert_eq!(mask_conflict("Cape", true, || false), None);
    assert!(
        mask_conflict("Cape", true, || true)
            .unwrap()
            .contains("Cape")
    );
}

#[test]
fn the_card_reader_and_preview_loader_share_a_path_policy() {
    use audition::native::card::{Unpictured, picture_path};
    for file in ["cover.JPEG", "cover.png", "look.DDS", "choice.jpg"] {
        assert_eq!(picture_path(&format!("./{file}")).as_deref(), Ok(file));
    }
    assert!(matches!(
        picture_path("../cover.png"),
        Err(Unpictured::Outside(_))
    ));
    assert_eq!(picture_path("cover.webp"), Err(Unpictured::Kind));
    for file in ["../cover.png", "cover.webp"] {
        let why = picture_path(file).unwrap_err();
        let text = format!("format=98\nid='sample'\n[card]\npicture='{file}'");
        let report = Checker::new()
            .check_files(&Snapshot(&text, "export=35"))
            .unwrap();
        let mut findings = report.findings().iter().filter(|f| f.code == "CARD002");
        assert!(findings.next().unwrap().message.contains(&why.to_string()));
        assert!(findings.next().is_none());
    }
}
