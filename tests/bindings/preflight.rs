use super::MAIN;
#[path = "preflight/inputs.rs"]
mod inputs;
#[path = "preflight/ranges.rs"]
mod ranges;
#[path = "preflight/streams.rs"]
mod streams;
use audition::native::runtime::{Matches, Textures};
use audition::{Checker, DESCRIPTION, EXPORT, Evidence, Files, Report, Target};
use std::io;

const PASS: &str = "[buffer.foo]\nrows=1\n[pass.B]\nruns='before Cape'\nthreads={groups=[1,1,1]}\ninto=['foo']\nhlsl='test.hlsl'\n";
const MATERIAL: &str = "[piece.Cape]\nmaterial='Style'\n[material.Style]\nhlsl='test.hlsl'\n";
const LAYER: &str = "[material.A]\nblend='alpha'\n[layer.Trim]\nmaterial='A'\non='Cape'";
const NEVER: &str =
    "[option.Shoe]\nchoices=[0,1]\nkey='8'\n[piece.Cape]\nwhen='Shoe is 1 and Shoe is 0'\n";
const WORD: &str = "[piece.Cape]\nmaterial='Style'\n[material.Style]\ninputs.ps-t5={game='sample'}";

struct Snapshot(String, String);
impl Files for Snapshot {
    fn text(&self, key: &str) -> io::Result<String> {
        match key {
            DESCRIPTION => Ok(self.0.clone()),
            EXPORT => Ok(self.1.clone()),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
    fn size(&self, path: &str) -> io::Result<u64> {
        Ok(match path {
            "Index.buf" => 12,
            "Odd.buf" => 13,
            "Position.buf" => 36,
            "Ink.dds" | "test.hlsl" => 16,
            _ => return Err(io::ErrorKind::NotFound.into()),
        })
    }
}

fn snapshot(body: &str) -> Snapshot {
    Snapshot(format!("format=98\nid='sample'\n{body}\n"), MAIN.into())
}

fn findings(report: &Report) -> Vec<(&str, usize)> {
    report
        .findings()
        .iter()
        .map(|f| (f.code.as_str(), f.location.line))
        .collect()
}

macro_rules! case {
    ($name:ident,$head:expr,$tail:expr,$code:literal,$line:literal $(,)?) => {
        case!(
            $name,
            $head,
            $tail,
            $code,
            $line,
            ",at=[0,3]",
            "id='sample'"
        );
    };
    ($name:ident,$head:expr,$tail:expr,$code:literal,$line:literal,$range:literal,$id:literal $(,)?) => {
        #[test]
        fn $name() {
            let files = Snapshot(
                format!("format=98\n{}\n{}{}\n", $id, $head, $tail),
                MAIN.replace(",at=[0,3]", $range),
            );
            let report = Checker::new().check_files(&files).unwrap();
            let mut expected = Vec::new();
            if $id == "id=23" {
                expected.push(("DESC002", 2))
            }
            if !$code.is_empty() {
                expected.push(($code, $line))
            }
            assert!(report.skipped().is_empty(), "{report:?}");
            assert_eq!(findings(&report), expected, "{report:?}");
        }
    };
}

case!(
    dispatch_buffer_file,
    PASS,
    "inputs.cs-cb5='Ink.dds'",
    "INPUT001",
    10
);
case!(
    dispatch_buffer_vertex,
    PASS,
    "inputs.cs-cb5={game='vs-cb3'}",
    "INPUT001",
    10
);
case!(
    dispatch_buffer_texture,
    PASS,
    "inputs.cs-cb5={game='ps-t0'}",
    "INPUT001",
    10
);
case!(
    dispatch_buffer_pixel,
    PASS,
    "inputs.cs-cb5={game='ps-cb3'}",
    "",
    0
);
case!(dispatch_buffer_off, PASS, "inputs.cs-cb5=false", "", 0);
case!(
    dispatch_picture_missing,
    PASS,
    "inputs.cs-t5='Absent'",
    "INPUT001",
    10
);
case!(dispatch_texture_file, PASS, "inputs.cs-t5='Ink.dds'", "", 0);
case!(material_row_limit, MATERIAL, "params.x256=1", "PARAM001", 7);
case!(
    material_row_leading_zero,
    MATERIAL,
    "params.w0256=1",
    "PARAM001",
    7
);
case!(dispatch_row_limit, PASS, "params.x256=1", "PARAM001", 10);
case!(material_last_row, MATERIAL, "params.x255=1", "", 0);
case!(dispatch_last_row, PASS, "params.x255=1", "", 0);
#[test]
fn layer_no_range() {
    let mut files = snapshot(LAYER);
    files.1 = MAIN.replace(",at=[0,3]", "");
    let r = Checker::new().check_files(&files).unwrap();
    assert_eq!(findings(&r), [("RANGE001", 9), ("ON001", 7)]);
}
#[test]
fn short_and_long_runs_explain_both_the_invalid_export_and_the_unresolved_layer() {
    for values in ["0", "0,3,6"] {
        let mut files = snapshot(LAYER);
        files.1 = MAIN.replace("at=[0,3]", &format!("at=[{values}]"));
        let report = Checker::new().check_files(&files).unwrap();
        let mut got = findings(&report);
        got.sort();
        assert_eq!(got, [("ON001", 7), ("RANGE001", 9)]);
    }
}
case!(layer_impossible_condition, NEVER, LAYER, "ON001", 12);
case!(layer_drawn, LAYER, "", "", 0);
case!(
    sheet_without_render,
    "",
    "[part.4]\ndiffuse='NeverDrawn'",
    "TEXTURE002",
    4
);
case!(absent_id, LAYER, "", "ID001", 1, ",at=[0,3]", "");
case!(blank_id, LAYER, "", "ID001", 2, ",at=[0,3]", "id='  '");
case!(numeric_id, LAYER, "", "ID001", 2, ",at=[0,3]", "id=23");

fn texture_report(body: &str) -> Report {
    let files = snapshot(body);
    let mut facts = Evidence::new("test".into(), &files.0, &files.1);
    facts.textures = Some(Textures {
        object: "M".into(),
        lookups: vec![("sample".into(), Matches::None)],
    });
    Checker::new()
        .with_facts(facts)
        .unwrap()
        .check_files(&files)
        .unwrap()
}

#[test]
fn game_lookup_points_to_input_instead_of_id() {
    assert_eq!(findings(&texture_report(WORD)), [("TEXTURE001", 6)]);
}

#[test]
fn repeated_game_words_keep_all_direct_and_conditional_sites() {
    let report = texture_report(&format!(
        "{WORD}\ninputs.ps-t6=[{{when='Mode is 1',value={{game='sample'}}}}]\n[option.Mode]\nchoices=[0,1]\nkey='9'"
    ));
    assert_eq!(findings(&report), [("TEXTURE001", 6)]);
    let issue = report
        .findings()
        .iter()
        .find(|f| f.code == "TEXTURE001")
        .unwrap();
    assert_eq!(issue.location.line, 6);
    assert_eq!(
        issue.related.iter().map(|l| l.line).collect::<Vec<_>>(),
        [7]
    );
}

#[test]
fn target_replaces_the_default_parameter_capacity() {
    let files = snapshot(&format!("game='g'\nobject='m'\n{MATERIAL}params.x2=1"));
    let target =
        Target::from_toml("schema=1\ngame='g'\nobject='m'\nruntime='demo'\nparameter_rows=2")
            .unwrap();
    assert_eq!(
        findings(
            &Checker::new()
                .with_target(target)
                .unwrap()
                .check_files(&files)
                .unwrap()
        ),
        [("PARAM001", 9)]
    );
}

#[test]
fn only_the_selected_mesh_can_supply_a_persistent_buffer() {
    let mut files = snapshot(&format!("{PASS}inputs.cs-t5='Shared'"));
    let buffer = "name='Shared'\nkind='buffer'\nwhose='body'\nrows=4\nformat='R32G32B32A32_FLOAT'";
    for (mesh, pass, good) in [
        ("main", "writes={cs-u0='Shared'}", true),
        ("main", "reads={cs-t1='Shared'}", true),
        ("main", "writes={cs-u0='Shared',cs-u64='Bad'}", false),
        ("main", "reads={cs-cb0='Shared'}", false),
        ("main", "", false),
        ("other", "writes={cs-u0='Shared'}", false),
    ] {
        files.1 =
            format!("{MAIN}\n[[mesh.{mesh}.resource]]\n{buffer}\n[[mesh.{mesh}.pass]]\n{pass}");
        let report = Checker::new().check_files(&files).unwrap();
        assert_eq!(
            report.findings().iter().any(|f| f.code == "INPUT001"),
            !good,
            "{report:?}"
        );
    }
}

#[test]
fn option_show_and_piece_when_must_share_a_reachable_state() {
    for (value, removed) in [(0, true), (1, false)] {
        let files = snapshot(&format!(
            "[option.Shoe]\nchoices=[0,1]\nkey='8'\n1.show=['Cape']\n[piece.Cape]\nwhen='Shoe is {value}'\n{LAYER}"
        ));
        let report = Checker::new().check_files(&files).unwrap();
        assert_eq!(
            report.findings().iter().any(|f| f.code == "ON001"),
            removed,
            "{report:?}"
        );
    }
}

#[test]
fn missing_mesh_source_cannot_supply_a_layer() {
    let mut files = snapshot(LAYER);
    files.1 = MAIN.replace("at=[0,3]", "at=[0,3],source='Gone'");
    let report = Checker::new().check_files(&files).unwrap();
    assert!(findings(&report).contains(&("ON001", 7)));
}

#[test]
fn malformed_ranges_cannot_supply_a_layer() {
    for range in ["[-1,3]", "[4294967296,3]", "[0,'x',3]"] {
        let mut files = snapshot(LAYER);
        files.1 = MAIN.replace("[0,3]", range);
        assert!(findings(&Checker::new().check_files(&files).unwrap()).contains(&("ON001", 7)));
    }
}

#[test]
fn rendering_a_named_texture_supplies_a_sheet() {
    let files = snapshot(
        "[part.4]\ndiffuse='Output'\n[texture.Output]\nsize=[8,8]\n[render.From]\ninto=['Output']\nhlsl='test.hlsl'",
    );
    let report = Checker::new().check_files(&files).unwrap();
    assert!(
        report.findings().is_empty() && report.skipped().is_empty(),
        "{report:?}"
    );
}

#[test]
fn missing_export_cannot_establish_a_pass_input() {
    let mut files = snapshot(&format!("{PASS}inputs.cs-t5='Shared'"));
    files.1.clear();
    let report = Checker::new().check_files(&files).unwrap();
    assert!(!report.skipped().is_empty());
    assert!(
        !findings(&report)
            .iter()
            .any(|(code, _)| *code == "INPUT001")
    );
}

#[test]
fn failed_bindings_cannot_steal_a_game_word_location() {
    let report = texture_report(
        "[piece.Cape]\nmaterial='Style'\n[material.Style]\ninputs.ps-t6=[{value={game='sample'}}]\ninputs.ps-t5={game='sample'}",
    );
    assert!(findings(&report).contains(&("TEXTURE001", 7)));
}

#[test]
fn per_mesh_resource_lookups_are_cached() {
    use audition::native::resources::{PassBuffers, PassRead};
    let text = format!("{PASS}inputs.cs-t0='Shared'");
    let it = stave_intent::Intent::read(&text);
    let read = PassRead {
        at: it.passes[0].table,
        register: "cs-t0".into(),
        name: "Shared".into(),
    };
    let mut index = PassBuffers::default();
    let mut loads = 0;
    for mesh in [0, 1, 1, 0] {
        let problem = index.problem(mesh, &read, || {
            loads += 1;
            (mesh == 0).then(|| "Shared".into()).into_iter().collect()
        });
        assert_eq!(problem.is_some(), mesh == 1);
    }
    assert_eq!(loads, 2);
}

#[test]
fn invalid_render_cannot_supply_a_sheet() {
    let files = snapshot(
        "[part.4]\ndiffuse='Output'\n[texture.Output]\nsize=[8,8]\n[render.From]\ninto=['Output','Absent']\nhlsl='test.hlsl'",
    );
    let report = Checker::new().check_files(&files).unwrap();
    assert!(findings(&report).contains(&("TEXTURE002", 4)));
}

#[test]
fn the_decoded_report_groups_repeated_inputs_by_line() {
    use audition::native::decoded::{Check, Found};
    let files = snapshot(&format!(
        "{WORD}\ninputs.ps-t6={{game='sample'}}\ninputs.ps-t7={{game='sample'}}"
    ));
    let mut facts = Evidence::new("test".into(), &files.0, &files.1);
    facts.textures = Some(Textures {
        object: "M".into(),
        lookups: vec![("sample".into(), Matches::Several)],
    });
    let intent = stave_intent::Intent::read(&files.0);
    let mut out = Check::<super::Host>::new(&intent);
    out.runtime(&files.1, facts, true, |_| {});
    let uses: Vec<_> = out
        .finish()
        .into_iter()
        .filter_map(|r| match r.found {
            Found::Unworded { related, .. } => Some((r.line, related)),
            _ => None,
        })
        .collect();
    assert_eq!(uses, [(6, vec![7, 8])]);
}
