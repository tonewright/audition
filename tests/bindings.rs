//! Author-facing declarations checked with synthetic metadata.
#[macro_use]
mod headers;

use audition::{Checker, DESCRIPTION, EXPORT, Files, Status};
use std::io;

const HEAD: &str = described!("");
const MAIN: &str = exported!(
    r#"[mesh.main]
vertices=3
[mesh.main.buffers]
index={file="Index.buf",format="DXGI_FORMAT_R32_UINT",stride=12}
position={file="Position.buf",stride=12}
[mesh.main.component.4]
replaces={first=0,count=3}
runs=[{piece="Cape",at=[0,3]}]
"#
);
const EXTRA: &str = r#"[mesh.main.component.5]
replaces={first=3,count=3}
runs=[{piece="Skirt",at=[3,3]}]
"#;

struct Fixture<'a>(&'a str, &'a str);
impl Files for Fixture<'_> {
    fn text(&self, key: &str) -> io::Result<String> {
        Ok(match key {
            DESCRIPTION => format!("{HEAD}id='sample'\n{}", self.0),
            EXPORT => format!("{MAIN}{}", self.1),
            _ => panic!("unexpected text lookup"),
        })
    }
    fn size(&self, key: &str) -> io::Result<u64> {
        Ok(match key {
            "Index.buf" if self.1.is_empty() => 12,
            "Index.buf" => 24,
            "Position.buf" => 36,
            "Ink.dds" | "Other.dds" | "Details.buf" | "Other.buf" | "test.hlsl" | "foo" => 32,
            _ => return Err(io::ErrorKind::NotFound.into()),
        })
    }
}
macro_rules! case {
    ($name:ident,$extra:expr,$code:literal,$line:literal,$text:literal) => {
        #[test]
        fn $name() {
            let report = Checker::new().check_files(&Fixture($text, $extra)).unwrap();
            assert!(report.skipped().is_empty(), "{:?}", report.skipped());
            let expected: Vec<(&str, usize)> = if $code.is_empty() {
                vec![]
            } else {
                vec![($code, $line)]
            };
            let got: Vec<_> = report
                .findings()
                .iter()
                .map(|f| (f.code.as_str(), f.location.line))
                .collect();
            assert_eq!(got, expected, "{:?}", report.findings());
            assert_eq!(
                report.status(),
                if expected.is_empty() {
                    Status::Passed
                } else {
                    Status::Failed
                }
            );
        }
    };
}

#[path = "bindings/declarations.rs"]
mod declarations;
#[path = "bindings/preflight.rs"]
mod preflight;
#[path = "bindings/scene.rs"]
mod scene;

use audition::native::{input::Scope, selection::Index, shader};
use stave_intent::Intent;

#[test]
fn selectors_preserve_order_whole_parts_and_literal_slashes() {
    let mut index = Index::default();
    index.insert(0, None, 4, [Some("Cape"), Some("Cape"), None].into_iter());
    index.insert(
        1,
        Some("Coat"),
        5,
        [Some("4/Cape"), Some("Cape"), Some("Coat")].into_iter(),
    );
    index.insert(2, Some("Empty"), 6, std::iter::empty());
    assert_eq!(index.targets("4/Cape"), [(0, Some(0)), (1, Some(0))]);
    assert_eq!(index.runs("4/Cape"), [(0, 0), (0, 1), (1, 0)]);
    assert_eq!(index.runs("Coat"), [(1, 0), (1, 1), (1, 2)]);
    assert_eq!(index.runs("Coat/Cape"), [(1, 1)]);
    assert_eq!(index.targets("*"), [(0, None), (1, None)]);
    assert_eq!(index.targets("4/*"), [(0, None)]);
    for missing in ["04", "04/Cape", "5", "Empty"] {
        assert!(index.targets(missing).is_empty());
    }
}

#[test]
fn compute_outputs_are_never_input_slots() {
    for name in ["cs-u0", "CS-U63", "x", "x0"] {
        assert!(Scope::Pass.reads(name));
        assert!(!Scope::Pass.input(name));
    }
    assert!(!Scope::Pass.reads("cs-u64"));
    assert!(!Scope::Material.reads("cs-u0"));
    assert!(Scope::Material.input("ps-t127"));
    assert!(Scope::Material.input("vs-cb13"));
    assert!(!Scope::Material.input("ps-t128"));
    assert!(!Scope::Material.input("vs-cb14"));
    assert!(Scope::Pass.input("cs-t127"));
    assert!(!Scope::Pass.local());
}

case!(
    bare_parameter,
    "",
    "REGISTER001",
    7,
    r#"[render.A]
replaces='Ink.dds'
hlsl='test.hlsl'
params.x=1
unknown=['x0']"#
);
case!(
    empty_source,
    "",
    "PATH001",
    5,
    r#"[render.A]
replaces='Ink.dds'
hlsl=''"#
);
case!(
    layer_wears,
    "",
    "",
    0,
    r#"[material.Test]
inputs.ps-t3={game='ramp',part='4'}
[layer.Trim]
material='Test'
on='Cape'"#
);
case!(
    owned_triangles,
    "layers=[{layer='Trim',at=[0,3]}]\n",
    "",
    0,
    r#"[material.Test]
over='game'
[layer.Trim]
material='Test'
on='4'"#
);
case!(
    owned_piece,
    "layers=[{layer='Trim',at=[0,3]}]\n",
    "LAYER001",
    7,
    r#"[material.Test]
over='game'
[layer.Trim]
material='Test'
on='Cape'"#
);
#[test]
fn missing_source_points_to_the_layer_and_the_unknown_export_source() {
    let report = Checker::new()
        .check_files(&Fixture(
            "[material.Test]\nover='game'\n[layer.Trim]\nmaterial='Test'\non='4'",
            "layers=[{layer='Trim',at=[0,3],source='absent'}]\n",
        ))
        .unwrap();
    let mut got: Vec<_> = report
        .findings()
        .iter()
        .map(|f| (f.code.as_str(), f.location.line))
        .collect();
    got.sort();
    assert_eq!(got, [("LAYER001", 7), ("SOURCE001", 10)]);
}
case!(
    orphan,
    "layers=[{layer='Trim',at=[0,3]}]\n",
    "LAYER001",
    10,
    ""
);
case!(
    override_wins,
    "",
    "",
    0,
    r#"[piece.'*']
material='Test'
[piece.Cape]
material='Other'
[material.Other]
over='game'
[material.Test]
over='game'
[layer.Trim]
material='Test'
vertices=3
on='4'"#
);

#[test]
fn typed_reader_and_folder_refuse_the_same_register() {
    let text = r#"[render.A]
replaces='Ink.dds'
hlsl='test.hlsl'
inputs.ps-t5='../Ink.dds'
inputs.ps-t6='Ink.dds'"#;
    let fixture = Fixture(text, "");
    let source = fixture.text(DESCRIPTION).unwrap();
    let intent = Intent::read(&source);
    let mut faults = Vec::new();
    let result = shader::bindings(
        &intent,
        shader::Table {
            owner: intent.renders[0].table,
            scope: Scope::Replacement,
            parameter_rows: shader::NATIVE_PARAMETER_ROWS,
        },
        |_| None,
        |_| Ok(None),
        |_, _| {},
        |id, code, why| faults.push((intent.tree.span(id), code, why)),
    );
    assert_eq!(result.inputs.len(), 1);
    assert_eq!(result.inputs[0].0, "ps-t6");
    assert_eq!(faults.len(), 1);
    let report = Checker::new().check_files(&fixture).unwrap();
    let issue = &report.findings()[0];
    assert_eq!(faults[0].1, issue.code);
    assert_eq!(faults[0].2, issue.message);
    assert_eq!(faults[0].0.from as usize, issue.location.start);
}

#[test]
fn compiled_evidence_is_lazy_stage_specific_and_cached() {
    use std::cell::{Cell, RefCell};
    const KEY: &str = "0123456789abcdef0123456789abcdef";
    struct Cache {
        present: bool,
        answer: Option<bool>,
        reads: Cell<usize>,
        stages: RefCell<Vec<String>>,
    }
    impl Files for Cache {
        fn text(&self, key: &str) -> io::Result<String> {
            let description = "[render.A]\nreplaces='Ink.dds'\nhlsl='source.hlsl'\n[render.B]\nreplaces='Other.dds'\nhlsl='./source.hlsl'";
            let export = format!("[shader.'source.hlsl']\nvs='{KEY}'\nps='{KEY}'");
            Fixture(description, &export).text(key)
        }
        fn size(&self, key: &str) -> io::Result<u64> {
            if key == "source.hlsl" {
                self.reads.set(self.reads.get() + 1);
                return if self.present {
                    Ok(20)
                } else {
                    Err(io::ErrorKind::NotFound.into())
                };
            }
            Fixture("", "").size(key)
        }
        fn compiled_shader(&self, key: &str, stage: &str) -> Option<bool> {
            assert_eq!(key, KEY);
            self.stages.borrow_mut().push(stage.to_owned());
            if stage == "vs" {
                Some(true)
            } else {
                self.answer
            }
        }
    }
    for (present, answer, expected) in [
        (true, None, Status::Passed),
        (false, None, Status::Incomplete),
        (false, Some(true), Status::Passed),
        (false, Some(false), Status::Failed),
    ] {
        let cache = Cache {
            present,
            answer,
            reads: Cell::default(),
            stages: RefCell::default(),
        };
        let report = Checker::new().check_files(&cache).unwrap();
        assert_eq!(report.status(), expected, "{:?}", report.findings());
        assert_eq!(cache.reads.get(), 1);
        let stages = cache.stages.into_inner();
        if present {
            assert!(stages.is_empty())
        } else {
            assert_eq!(stages, ["vs", "ps"])
        }
        if expected == Status::Failed {
            assert_eq!(report.findings().len(), 1);
            assert_eq!(report.findings()[0].code, "FILE001");
            assert_eq!(report.findings()[0].related.len(), 1);
        }
    }
}

#[test]
fn keyed_inputs_follow_inheritance_until_an_alias_overrides_them() {
    let text = "[material.Ink]\ninputs.ps-t5={game='ramp',part='4'}\n[material.Gray]\nlike='Ink'\n[material.Black]\nlike='Gray'\ninputs.ps-t05=false";
    let intent = Intent::read(text);
    let mut issues = Vec::new();
    let materials = audition::native::materials::read(&intent, &mut issues);
    let mut refs = shader::check(
        &intent,
        shader::NATIVE_PARAMETER_ROWS,
        |_| None,
        |_| None,
        &mut issues,
    );
    shader::inherit(&materials, &mut refs.parts, |name, key| {
        name == "Black" && audition::native::input::same_slot(key, "ps-t05")
    });
    assert_eq!(
        refs.parts
            .iter()
            .map(|p| p.material.as_str())
            .collect::<Vec<_>>(),
        ["Ink", "Gray"]
    );
    assert!(issues.is_empty());
}

struct Host;
impl audition::native::decoded::Host for Host {
    type Version = ();
    type Refused = String;
    type Shader = String;
    const OBSERVED: &'static str = "";
    fn version(_: ()) -> String {
        unreachable!()
    }
    fn unswitched(_: &str) -> String {
        unreachable!()
    }
}

#[test]
fn resolved_assets_probe_each_path_and_stage_once() {
    use audition::native::decoded::{self, Found};
    use std::path::Path;
    for (input, pixel, expected) in [
        (true, Some(true), "missing"),
        (false, Some(true), "ok"),
        (false, None, "unknown"),
        (false, Some(false), "missing"),
    ] {
        let path = Path::new("one.hlsl");
        let mut uses = decoded::Bindings::default();
        for stage in ["vs", "vs", "ps"] {
            uses.shader(path, stage);
        }
        if input {
            uses.file(path);
        }
        let (mut reads, mut stages) = (0, Vec::new());
        let mut files = decoded::Files::default();
        let faults = uses.inspect::<Host>(
            &mut files,
            |p| p.display().to_string(),
            |_| {
                reads += 1;
                Ok(None)
            },
            |_, stage| {
                stages.push(stage);
                if stage == "vs" { Some(true) } else { pixel }
            },
        );
        assert_eq!(reads, 1);
        assert!(stages.len() <= 2);
        let got = match faults.as_slice() {
            [] => "ok",
            [(_, Found::Missing { .. })] => "missing",
            [(_, Found::Doubt { .. })] => "unknown",
            _ => panic!("unexpected asset diagnosis"),
        };
        assert_eq!(got, expected);
        if got == "ok" {
            assert!(matches!(
                files.inspect::<Host>("one.hlsl", None, || Ok(None)),
                Some(Found::Missing { .. })
            ));
        }
    }
}

case!(
    material_file,
    "",
    "FILE001",
    6,
    r#"[piece.Cape]
material='Style'
[material.Style]
hlsl='Missing.hlsl'"#
);
case!(
    ordinary_input,
    "",
    "FILE001",
    6,
    r#"[piece.Cape]
material='Style'
[material.Style]
inputs.ps-t50='./Missing.dds'"#
);
case!(
    pass_source,
    "",
    "FILE001",
    9,
    r#"[buffer.foo]
rows=1
[pass.B]
runs='before Cape'
threads={groups=[1,1,1]}
into=['foo']
hlsl='Missing.hlsl'"#
);
case!(
    render_source,
    "",
    "FILE001",
    7,
    r#"[texture.foo]
size=[8,8]
[render.A]
into=['foo']
hlsl='Missing.hlsl'"#
);
case!(
    partial_game_shader,
    "",
    "SHADER001",
    6,
    r#"[piece.Cape]
material='Style'
[material.Style]
game_shader={object='M',part=3,pixel='Ink.dds'}"#
);

#[test]
fn game_shader_files_include_both_containers_constants_and_textures() {
    let description = "[piece.Cape]\nmaterial='Style'\n[material.Style]\ngame_shader={object='M',part=3,vertex='V.cso',pixel='P.cso',words='W.buf',textures=['T.dds']}";
    let report = Checker::new()
        .check_files(&Fixture(description, ""))
        .unwrap();
    assert_eq!(report.findings().len(), 4, "{:?}", report.findings());
    assert!(report.findings().iter().all(|f| f.code == "FILE001"));
}

#[test]
fn one_missing_stage_outweighs_unknown_compilation() {
    let description = "[piece.Cape]\nmaterial='Style'\n[material.Style]\nhlsl='Missing.hlsl'";
    let report = Checker::new()
        .check_files(&Fixture(
            description,
            "[shader.'Missing.hlsl']\nvs='0123456789abcdef0123456789abcdef'",
        ))
        .unwrap();
    assert!(report.skipped().is_empty());
    assert_eq!(report.findings().len(), 1);
    assert_eq!(report.findings()[0].code, "FILE001");
}

#[test]
fn the_first_file_declaration_owns_the_location() {
    let source =
        "[material.Style]\nparams.x='Ink.dds'\ninputs.ps-t5='./Ink.dds'\ninputs.ps-t6='Ink.dds'";
    let it = Intent::read(source);
    let at = shader::sites::files(&it)["Ink.dds"];
    assert_eq!(it.string(at).as_deref(), Some("./Ink.dds"));
}
