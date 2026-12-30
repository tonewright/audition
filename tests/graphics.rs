//! End-to-end author checks, each with a concrete export and no renderer.
#[macro_use]
mod headers;

use audition::{Checker, DESCRIPTION, EXPORT, Files, Status};
use std::io;

const HEAD: &str = described!("");

struct Mod<'a>(&'a str);
impl Files for Mod<'_> {
    fn text(&self, key: &str) -> io::Result<String> {
        Ok(match key {
            DESCRIPTION => format!("{HEAD}id='sample'\n{}", self.0),
            EXPORT => exported!(
                r#"[mesh.main]
vertices=3
[mesh.main.buffers]
index={file="Index.buf",format="DXGI_FORMAT_R32_UINT",stride=12}
position={file="Position.buf",stride=12}
[mesh.main.component.4]
replaces={first=0,count=3}
runs=[{piece="Cape",at=[0,3]}]
"#
            )
            .into(),
            _ => panic!("unexpected input {key}"),
        })
    }
    fn size(&self, key: &str) -> io::Result<u64> {
        match key {
            "Index.buf" => Ok(12),
            "Position.buf" => Ok(36),
            "test.hlsl" | "Ink.dds" | "./Ink.dds" => Ok(10),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

fn check(text: &str, codes: &[&str]) {
    let report = Checker::new().check_files(&Mod(text)).unwrap();
    assert!(report.skipped().is_empty(), "{:?}", report.skipped());
    let got: Vec<_> = report.findings().iter().map(|f| f.code.as_str()).collect();
    assert_eq!(got, codes, "{:?}", report.findings());
    assert_eq!(
        report.status(),
        if codes.is_empty() {
            Status::Passed
        } else {
            Status::Failed
        }
    );
}

#[test]
fn unknown_parameter_source() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
params.w172='Missing'"#,
        &["PARAM001"],
    );
}

#[test]
fn plain_mesh() {
    check(r#""#, &[]);
}

#[test]
fn invalid_blend() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
blend='screen'"#,
        &["DESC002"],
    );
}

#[test]
fn buf_ok() {
    check(
        r#"[buffer.foo]
rows=1
[pass.A]
runs='before Cape'
threads={groups=[1,1,1]}
into=['foo']
hlsl='test.hlsl'"#,
        &[],
    );
}

#[test]
fn buffer_without_a_writer() {
    check(
        r#"[buffer.foo]
rows=1"#,
        &["RESOURCE002"],
    );
}

#[test]
fn invalid_depth() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
depth='invalid'"#,
        &["DESC002"],
    );
}

#[test]
fn disjoint_parameter_rows() {
    check(
        r#"[option.Shoe]
choices=[0,1]
key='8'
[piece.Cape]
material='Style'
[material.Style]
params.w172=[{when='Shoe is 0',value=1.8},{when='Shoe is 1',value=1.0}]"#,
        &[],
    );
}

#[test]
fn finish_ok() {
    check(
        r#"[finish.a]
like='oil'
on='Cape'"#,
        &[],
    );
}

#[test]
fn finish_on() {
    check(
        r#"[finish.a]
like='oil'
on='Gone'"#,
        &["ON001"],
    );
}

#[test]
fn finish_slider() {
    check(
        r#"[finish.a]
like='oil'
strength='Shine'
on='Cape'"#,
        &["FINISH001"],
    );
}

#[test]
fn unknown_layer_target() {
    check(
        r#"[material.Test]
over='game'
[layer.Trim]
material='Test'
on='Missing'"#,
        &["ON001"],
    );
}

#[test]
fn layer_ok() {
    check(
        r#"[material.Test]
over='game'
[layer.Trim]
material='Test'
on='Cape'"#,
        &[],
    );
}

#[test]
fn material_ok() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
blend='alpha'
write='rgb'"#,
        &[],
    );
}

#[test]
fn conflicting_parameter_rows() {
    check(
        r#"[option.Shoe]
choices=[0,1]
key='8'
[piece.Cape]
material='Style'
[material.Style]
params.w172=[{when='Shoe is 1',value=1.8},{when='Shoe is 1',value=1.0}]"#,
        &["ROWS001"],
    );
}

#[test]
fn invalid_parameter_key() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
params.q1=2"#,
        &["REGISTER001"],
    );
}

#[test]
fn pass_ok() {
    check(
        r#"[texture.foo]
size=[8,8]
[pass.A]
runs='before Cape'
threads={groups=[1,1,1]}
into=['foo']
hlsl='test.hlsl'"#,
        &[],
    );
}

#[test]
fn pass_output() {
    check(
        r#"[pass.A]
runs='before Cape'
threads={groups=[1,1,1]}
into=['Absent']
hlsl='test.hlsl'"#,
        &["OUTPUT001"],
    );
}

#[test]
fn render_ok() {
    check(
        r#"[texture.foo]
size=[8,8]
[render.A]
into=['foo']
hlsl='test.hlsl'"#,
        &[],
    );
}

#[test]
fn render_output() {
    check(
        r#"[render.A]
into=['Absent']
hlsl='test.hlsl'"#,
        &["OUTPUT001"],
    );
}

#[test]
fn shader_ok() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
hlsl={only=true,vertex='test.hlsl'}"#,
        &[],
    );
}

#[test]
fn slider_ok() {
    check(
        r#"[finish.a]
like='oil'
strength='Shine'
on='Cape'
[slider.Shine]
range=[0.0,1.0]"#,
        &[],
    );
}

#[test]
fn only_requires_a_shader_stage() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
hlsl={only=true}"#,
        &["SHADER001"],
    );
}

#[test]
fn tear_no_effect() {
    check(
        r#"[tear.A]
on=['Cape']
at=[0.0,0.0,0.0]"#,
        &["TEAR001"],
    );
}

#[test]
fn tear_ok() {
    check(
        r#"[tear.A]
hole=2
at=[0.0,0.0,0.0]
on=['Cape']"#,
        &[],
    );
}

#[test]
fn tear_on() {
    check(
        r#"[tear.A]
hole=2
at=[0.0,0.0,0.0]
on=['Gone']"#,
        &["ON001"],
    );
}

#[test]
fn tex_format() {
    check(
        r#"[texture.foo]
size=[8,8]
format='Bad'
[pass.A]
runs='before Cape'
threads={groups=[1,1,1]}
into=['foo']
hlsl='test.hlsl'"#,
        &["RESOURCE001"],
    );
}

#[test]
fn texture_without_a_writer() {
    check(
        r#"[texture.foo]
size=[8,8]"#,
        &["RESOURCE002"],
    );
}

#[test]
fn invalid_write_order() {
    check(
        r#"[piece.Cape]
material='Style'
[material.Style]
write='bgr'"#,
        &["DESC002"],
    );
}

#[test]
fn conditional_inputs_compare_decoded_values() {
    let source = r#"[option.Shoe]
choices=[0,1]
key='8'
[piece.Cape]
material='Style'
[material.Style]
inputs.ps-t50=[{when='Shoe is 1',value='Ink.dds'},{when='Shoe is 1',value={worn='lightmap'}}]"#;
    check(source, &["ROWS001"]);
    check(&source.replacen("Shoe is 1", "Shoe is 0", 1), &[]);
    check(&source.replace("{worn='lightmap'}", "'./Ink.dds'"), &[]);
}

#[test]
fn invalid_guard_is_reported_once() {
    check(
        "[piece.Cape]\nmaterial='Style'\n[material.Style]\nparams.w172=[{when='Bogus',value=2}]",
        &["CTRL001"],
    );
}

#[test]
fn parameter_switches_are_exact() {
    let source = "[option.Shoe]\nchoices=[0,1]\nkey='8'\n[piece.Cape]\nmaterial='Style'\n[material.Style]\nparams.w172='shoe'";
    check(source, &["PARAM001"]);
    check(&source.replace("'shoe'", "'Shoe'"), &[]);
}

#[test]
fn invalid_render_does_not_claim_a_target() {
    let source = "[texture.foo]\nsize=[8,8]\n[render.A]\ninto=['foo']\nhlsl={vertex='test.hlsl'}";
    check(source, &["RESOURCE002", "SHADER001"]);
    check(
        &format!("{source}\n[render.B]\ninto=['foo']\nhlsl='test.hlsl'"),
        &["SHADER001"],
    );
}

#[test]
fn a_texture_writer_leaves_a_shadowed_buffer_unwritten() {
    check(
        "[texture.foo]\nsize=[8,8]\n[buffer.foo]\nrows=1\n[render.A]\ninto=['foo']\nhlsl='test.hlsl'",
        &["RESOURCE002"],
    );
}

#[test]
fn render_modes_own_their_settings() {
    check(
        "[texture.foo]\nsize=[8,8]\n[render.A]\ninto=['foo']\nhlsl='test.hlsl'\nsrgb=true",
        &["RENDER001"],
    );
    check(
        "[render.A]\nreplaces='Ink.dds'\nhlsl='test.hlsl'\nsize=[16385,1]",
        &["RENDER001"],
    );
}

#[test]
fn a_pass_cannot_write_a_render_target() {
    check(
        "[texture.foo]\nsize=[8,8]\n[render.A]\ninto=['foo']\nhlsl='test.hlsl'\n[pass.B]\nruns='before Cape'\nthreads={groups=[1,1,1]}\ninto=['foo']\nhlsl='test.hlsl'",
        &["OUTPUT001"],
    );
}

#[test]
fn tear_units_scatter_and_width() {
    for fields in ["hole=0.01", "hole=2\nat=[0,0,0]\ncount=1", "up=1\nwidth=0"] {
        check(&format!("[tear.A]\non='Cape'\n{fields}"), &["TEAR001"]);
    }
    check("[tear.A]\non='Cape'\nhole=0.1\ncount=64", &[]);
}

#[test]
fn pass_placement_needs_a_drawn_piece() {
    check(
        "[buffer.foo]\nrows=1\n[pass.B]\nruns='before Gone'\nthreads={groups=[1,1,1]}\ninto=['foo']\nhlsl='test.hlsl'",
        &["ON001"],
    );
}

#[test]
fn repeated_guards_keep_each_register_and_its_location() {
    let source =
        "[option.Shoe]\nchoices=[0,1]\nkey='8'\n[piece.Cape]\nmaterial='Style'\n[material.Style]";
    let rows = "[{when='Shoe is 1',value=1},{when='Shoe is 1',value=2}]";
    let text = format!("{source}\nparams.w172={rows}\nparams.x172={rows}");
    let report = Checker::new().check_files(&Mod(&text)).unwrap();
    let errors: Vec<_> = report
        .findings()
        .iter()
        .filter(|f| f.code == "ROWS001")
        .map(|f| f.location.line)
        .collect();
    assert_eq!(errors, [9, 10]);
}
