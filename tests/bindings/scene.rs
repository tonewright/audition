//! Layers drawn after the scene, what reads it, structured buffers and moving parameters.
use super::*;

case!(
    scene_read_beside_its_part,
    "",
    "LAYER001",
    9,
    r#"[material.Base]
over='game'
inputs.ps-t1={scene='depth'}
[material.Test]
like='Base'
[layer.Trim]
material='Test'
on='4'
vertices=3"#
);
case!(
    depth_written_over_the_scene,
    "",
    "LAYER001",
    9,
    r#"[material.Base]
over='game'
depth_write=true
[material.Test]
like='Base'
[layer.Trim]
material='Test'
on='4'
vertices=3
after='scene'"#
);
case!(
    scene_read_over_the_scene,
    "",
    "",
    0,
    r#"[material.Base]
over='game'
depth_write=true
inputs.ps-t1={scene='depth'}
[material.Test]
like='Base'
depth_write=false
[layer.Trim]
material='Test'
on='4'
vertices=3
after='scene'"#
);

#[test]
fn a_material_of_both_moments_is_refused_to_each_placed_layer_wearing_it() {
    let text = r#"[material.Base]
over='game'
two_sided=true
[material.Test]
like='Base'
[layer.Trim]
material='Test'
on='4'
vertices=3
[layer.Haze]
material='Test'
on='4'
vertices=3
after='scene'
[layer.Over]
material='Test'
on='4'"#;
    let report = Checker::new().check_files(&Fixture(text, "")).unwrap();
    let found = report.findings().iter();
    let found: Vec<_> = found.map(|f| (f.code.as_str(), f.location.line)).collect();
    assert_eq!(found, [("LAYER001", 9), ("LAYER001", 13)]);
}

case!(
    a_child_lets_go_of_the_scene_by_another_spelling_of_the_register,
    "",
    "",
    0,
    r#"[material.Base]
over='game'
inputs.ps-t1={scene='depth'}
[material.Test]
like='Base'
inputs.ps-t01=false
[layer.Trim]
material='Test'
on='4'
vertices=3"#
);
case!(
    scene_read_in_a_row_beside_its_part,
    "",
    "LAYER001",
    9,
    r#"[option.Shoe]
choices=[0,1]
[material.Test]
over='game'
inputs.ps-t1=[{when='Shoe is 1',value={scene='depth'}}]
[layer.Trim]
material='Test'
on='4'
vertices=3"#
);
case!(
    missing_structured_buffer,
    "",
    "FILE001",
    6,
    r#"[piece.Cape]
material='Test'
[material.Test]
inputs.vs-t2={file='Gone.buf',stride=48}"#
);

fn found(text: &str, export: &str) -> Vec<(String, usize)> {
    let report = Checker::new().check_files(&Fixture(text, export)).unwrap();
    let found = report.findings().iter();
    found
        .map(|f| (f.code.to_string(), f.location.line))
        .collect()
}

#[test]
fn whatever_wears_a_material_that_reads_the_scene_is_refused_where_it_is_stated() {
    const JET: &str = "\n[material.Jet]\nover='game'\ninputs.ps-t1={scene='depth'}";
    const RUN: &str = "[mesh.main.component.5]\nreplaces={first=3,count=3}\nruns=[{piece='Skirt',at=[3,3],material='Jet'}]\n";
    let refused = |text: &str, export: &str| -> Vec<usize> {
        let found = found(text, export).into_iter();
        found
            .filter(|(code, _)| code == "LAYER001")
            .map(|(_, line)| line)
            .collect()
    };
    for (wearer, export, line) in [
        ("[part.Body]\nreplaces=4\nmaterial='Jet'", "", 5),
        ("[piece.Cape]\nmaterial='Jet'", "", 4),
        (
            "[option.Shoe]\nchoices=[0,1]\n[[rule]]\nwhen='Shoe is 1'\nwear.Cape='Jet'",
            "",
            7,
        ),
        ("", RUN, 4),
    ] {
        assert_eq!(
            refused(&format!("{wearer}{JET}"), export),
            [line],
            "{wearer}"
        );
    }
    let sheets = "[option.Shoe]\nchoices=[0,1]\n[[rule]]\nwhen='Shoe is 1'\nwear.Cape={over='Jet',diffuse='Ink.dds'}";
    assert!(refused(&format!("{sheets}{JET}"), "").is_empty());
    let dressed = format!("[piece.Skirt]\nmaterial='game'{JET}");
    assert!(refused(&dressed, RUN).is_empty());
}

#[test]
fn a_layer_read_past_shares_its_material_with_none() {
    let text = "[material.Jet]\nover='game'\n[layer.A]\nmaterial='Jet'\non='4'\nvertices=3\n[layer.B]\nmaterial='Jet'\non='4'\nvertices=3\nafter='part'";
    let found = found(text, "");
    assert!(found.iter().all(|&(_, line)| line == 13), "{found:?}");
}

#[test]
fn a_layers_moment_is_checked_without_an_export() {
    use audition::native::{materials, placement};
    let it = Intent::read(
        "[material.Jet]\ninputs.ps-t1={scene='depth'}\n[layer.Trim]\nmaterial='Jet'\non='4'\nvertices=3",
    );
    let mut issues = Vec::new();
    let materials = materials::read(&it, &mut issues);
    placement::check(&it, &materials, None, &mut issues);
    assert_eq!(
        issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        ["LAYER001"]
    );
}

#[test]
fn a_refused_input_is_told_the_forms_its_register_takes() {
    let text = "[material.Jet]\ninputs.ps-t1={file='Grains.buf',stride=48,format='R32_FLOAT'}\ninputs.cs-t1={scene='depth'}\n";
    let it = Intent::read(text);
    let inputs = it.materials[0].inputs.unwrap();
    let told = |scope, register: &str| {
        let at = it.tree.get(inputs, register).unwrap();
        audition::native::input::read(&it, scope, register, at)
            .unwrap_err()
            .message
    };
    assert!(told(Scope::Material, "ps-t1").contains("keep `format`"));
    let pass = told(Scope::Pass, "cs-t1");
    assert!(
        pass.contains("stride = <bytes>") && !pass.contains("scene"),
        "{pass}"
    );
}

#[test]
fn a_layer_drawn_after_the_scene_states_it_and_a_material_reads_the_scene_and_a_structured_buffer()
{
    use audition_native::{input, layer};
    let source = "[material.Jet]\ninputs.vs-t100={file='Grains.buf',stride=48}\ninputs.ps-t1={scene='depth'}\ninputs.ps-t2={scene='normals'}\ninputs.vs-t3={file='Grains.buf',stride=6}\ninputs.ps-cb1={scene='colour'}\n[layer.Jet]\nvertices=3\nafter='scene'\n[layer.Late]\nvertices=3\nafter='part'\n[layer.Over]\nafter='scene'\n";
    let intent = Intent::read(source);
    let inputs = intent.materials[0].inputs.unwrap();
    let read = |register: &str| {
        let at = intent.tree.get(inputs, register).unwrap();
        input::read(&intent, Scope::Material, register, at).map_err(|error| error.code)
    };
    assert_eq!(
        read("vs-t100"),
        Ok(input::Value::Structured("Grains.buf".into(), 48))
    );
    assert_eq!(read("ps-t1"), Ok(input::Value::Scene(input::Scene::Depth)));
    for refused in ["ps-t2", "vs-t3", "ps-cb1"] {
        assert_eq!(read(refused), Err("INPUT001"));
    }
    let drawn: Vec<_> = (intent.layers.iter())
        .map(|one| layer::geometry(&intent, one).map(|drawn| drawn.map(|drawn| drawn.scene)))
        .map(|drawn| drawn.map_err(|(at, _)| intent.tree.key(at).to_string()))
        .collect();
    assert_eq!(
        drawn,
        [Ok(Some(true)), Err("after".into()), Err("after".into())]
    );
}

#[test]
fn a_parameter_moves_by_the_clock_past_a_start_by_frames_or_by_a_frames_length() {
    use shader::{Moving, Parameter};
    let source = "[material.Jet]\nparams={x0={time=2.0},y0={time=1.0,plus=100.0},z0={frames=1.0},w0={step=1.0,most=0.1},x1={step=1.0},y1={time=1.0,most=2.0},z1={plus=1.0},w1={frames='one'}}\n";
    let intent = Intent::read(source);
    let params = intent.materials[0].params.unwrap();
    let read = |name: &str| {
        shader::parameter(&intent, intent.tree.get(params, name).unwrap(), |_| None).ok()
    };
    let moving = |one| Some(Parameter::Moving(one));
    assert_eq!(read("x0"), Some(Parameter::Time(2.0)));
    assert_eq!(
        read("y0"),
        moving(Moving::Clock {
            scale: 1.0,
            plus: 100.0
        })
    );
    assert_eq!(read("z0"), moving(Moving::Frames(1.0)));
    assert_eq!(
        read("w0"),
        moving(Moving::Step {
            scale: 1.0,
            most: Some(0.1)
        })
    );
    assert_eq!(
        read("x1"),
        moving(Moving::Step {
            scale: 1.0,
            most: None
        })
    );
    for refused in ["y1", "z1", "w1"] {
        assert_eq!(read(refused), None);
    }
}
