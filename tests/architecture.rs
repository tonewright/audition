//! Contract tests across the typed and folder entry points.
#[macro_use]
mod headers;

use audition::{
    Checker, DESCRIPTION, EXPORT, Files,
    native::{Pieces, materials, references},
};
use stave_intent::Intent;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const HEAD: &str = described!("");
const EXPORTED: &str = exported!("");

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
    fn size(&self, path: &str) -> io::Result<u64> {
        assert_eq!(path, "i.buf");
        Ok(12)
    }
}

#[test]
fn the_folder_reports_each_decoded_reference_once_at_the_same_span() {
    let description = described!(
        "id='example'\n[option.style]\non.show=['Missing']\non.wear.Cape='Absent'\n[piece.Cape]\n[material.Idle]\nover='own'\n"
    );
    let export = exported!(
        "[mesh.main]\n[mesh.main.buffers]\nindex={file='i.buf',stride=12,format='R32_UINT'}\n[mesh.main.component.4]\nruns=[{piece='Cape',at=[0,3]}]\n"
    );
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
    let it = Intent::read(described!(
        "id='sample'\n[option.toggle]\non.wear.Cape='game'\noff.wear.Cape='neutral'"
    ));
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
    let mut text = String::from(described!("id='sample'\n[part.4]\nmaterial='m0'\n"));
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
        let text = format!("{HEAD}id='sample'\n[card]\npicture='{file}'");
        let report = Checker::new()
            .check_files(&Snapshot(&text, exported!("")))
            .unwrap();
        let mut findings = report.findings().iter().filter(|f| f.code == "CARD002");
        assert!(findings.next().unwrap().message.contains(&why.to_string()));
        assert!(findings.next().is_none());
    }
}

#[test]
fn failed_bindings_cannot_partially_commit_writers() {
    use audition::native::resources::Inventory;
    let it = Intent::read(
        "[texture.A]\nsize=[1,1]\n[texture.B]\nsize=[1,1]\n[render.R]\ninto=['A','B']\n[pass.P]\ninto=['B','A']",
    );
    let mut issues = Vec::new();
    let mut resources = Inventory::read(&it, &mut issues);
    let at = it.renders[0].into.unwrap();
    let mut errors = Vec::new();
    let mut calls = 0;
    let bound = resources.render(
        &it,
        at,
        |name, _, _| {
            calls += 1;
            if name == "B" {
                Err("unsupported".into())
            } else {
                Ok(name)
            }
        },
        &mut |at, why| errors.push((at, why)),
    );
    assert!(bound.is_none());
    assert_eq!(calls, 2);
    assert_eq!(errors.len(), 1);
    let bound = resources.pass(
        &it,
        it.passes[0].into.unwrap(),
        |name, _| {
            if name == "A" {
                Err("allocation".into())
            } else {
                Ok(())
            }
        },
        &mut |at, why| errors.push((at, why)),
    );
    assert!(bound.is_none());
    assert_eq!(errors.len(), 2);
    resources.unwritten(&it, &mut issues);
    assert_eq!(issues.len(), 2);
    issues.clear();
    let good = resources
        .render(&it, at, |name, _, _| Ok(name), &mut |_, _| panic!())
        .unwrap();
    resources.record_render(good);
    resources.unwritten(&it, &mut issues);
    assert!(issues.is_empty());
}

#[test]
fn placement_requires_evidence_and_preserves_each_selector_span() {
    use audition::native::placement;
    let text = described!("id='example'\n[finish.a]\nlike='oil'\non=['4/Cape','4/*','Gone']");
    let it = Intent::read(text);
    let mut issues = Vec::new();
    placement::check(&it, &Default::default(), None, &mut issues);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].level, references::Level::Unknown);
    issues.clear();
    let mut inv = placement::Inventory::default();
    inv.index.insert(0, None, 4, [Some("Cape")].into_iter());
    placement::check(&it, &Default::default(), Some(&inv), &mut issues);
    assert_eq!(issues.len(), 1);
    let span = issues[0].span;
    assert_eq!(&text[span.from as usize..span.to as usize], "'Gone'");
    let export = exported!(
        "[mesh.main]\nvertices=3\n[mesh.main.buffers]\nindex={file='i.buf',stride=12,format='R32_UINT'}\n[mesh.main.component.4]\nruns=[{piece='Cape',at=[0,3]}]\n"
    );
    let report = Checker::new().check_files(&Snapshot(text, export)).unwrap();
    let mut targets = report.findings().iter().filter(|f| f.code == "ON001");
    let at = &targets.next().unwrap().location;
    assert_eq!((at.start, at.end), (span.from as usize, span.to as usize));
    assert!(targets.next().is_none());
}

#[test]
fn layer_cardinality_uses_drawn_components() {
    let text = described!(
        "id='example'\n[material.Test]\nover='game'\n[layer.Trim]\nmaterial='Test'\non='*'"
    );
    for (runs, ambiguous) in [("[]", false), ("[{piece='Trim',at=[0,3]}]", true)] {
        let export = format!(
            "{EXPORTED}[mesh.main]\nvertices=3\n[mesh.main.buffers]\nindex={{file='i.buf',stride=12,format='R32_UINT'}}\n[mesh.main.component.4]\nruns=[{{piece='Cape',at=[0,3]}}]\n[mesh.main.component.5]\nruns={runs}"
        );
        let report = Checker::new()
            .check_files(&Snapshot(text, &export))
            .unwrap();
        assert_eq!(
            report.findings().iter().any(|f| f.code == "ON001"),
            ambiguous,
            "{:?}",
            report.findings()
        );
    }
}

#[test]
fn drawing_tracks_parts_across_selectors() {
    let mut drawing = audition::native::placement::Drawing::default();
    drawing.add("Cape", [4, 4].into_iter()).unwrap();
    assert!(drawing.add("Trim", [5].into_iter()).is_err());
    assert_eq!(drawing.first(), Some(&4));
    assert!(drawing.add("Missing", std::iter::empty()).is_err());
}
