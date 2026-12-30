use super::*;

#[test]
fn cached_plan_reads_fresh_lengths_and_never_uses_an_absent_override() {
    let plan = audition::native::geometry::Plan::read(&named(6));
    let check = |bytes| {
        let mut found = Vec::new();
        plan.check(
            |path| if path == "Ink.dds" { bytes } else { Some(36) },
            |issue| found.push(issue.code),
        );
        found
    };
    assert!(check(Some(18)).is_empty());
    assert_eq!(check(Some(16)), ["RANGE002"]);
    assert!(check(None).is_empty());
}

#[test]
fn raw_range_requires_one_pair() {
    let read = |s| audition::native::geometry::range(stave_doc::Value::of(s));
    assert_eq!(read("[0, 3, ]"), Some([0, 3]));
    assert_eq!(read("[0x10, 1_000]"), Some([16, 1000]));
    for bad in ["[1,,2]", "[,1,2]", "[1,2,,]", "[1,2]\nextra=1"] {
        assert_eq!(read(bad), None, "{bad}");
    }
}

#[test]
fn invalid_run_fields_point_to_their_own_values() {
    let source = "export=36\n[mesh.coat.component.0]\nruns=[{at=[0,0]},{at=[1,-2],source=false}]";
    let mut found = Vec::new();
    audition::native::geometry::Plan::read(source).check(
        |_| None,
        |issue| found.push((issue.code, issue.at.of(source))),
    );
    assert_eq!(found, [("RANGE001", "[1,-2]"), ("SOURCE001", "false")]);
}

#[test]
fn unknown_width_is_reported_once_and_partial_exports_are_explicit() {
    let check = |export: &str| {
        let mut found = Vec::new();
        audition::native::geometry::Plan::read(export).check(
            |name| Some(if name == "Position.buf" { 36 } else { 12 }),
            |issue| found.push(issue.code),
        );
        found
    };
    assert_eq!(
        check(&layer("0,3").replace("R32_UINT", "UNSUPPORTED")),
        ["index_format"]
    );
    assert_eq!(check("export=36\n???\n"), ["EXPORT001"]);
    assert_eq!(check("export=36\n[unknown]\n"), ["EXPORT002"]);
}

#[test]
fn only_a_conflicting_alias_is_related_and_an_invalid_spelling_stays_visible() {
    let run = |text: &str| {
        Checker::new()
            .check_files(&snapshot(&format!("{MATERIAL}{text}")))
            .unwrap()
    };
    let bad = run("inputs.PS-T50=false\ninputs.INVALID=false");
    assert_eq!(findings(&bad), [("INPUT001", 8)]);
    let bad = run("params.x=1\nparams.x0=2\nparams.x00=1");
    assert_eq!(findings(&bad), [("ROWS002", 8)]);
    let related = &bad.findings()[0].related;
    assert_eq!(related.len(), 1);
    assert_eq!(related[0].line, 7);
    let bad = Checker::new()
        .check_files(&snapshot(&format!(
            "{PASS}inputs.cs-cb0=false\ninputs.CS-CB00='Ink.dds'"
        )))
        .unwrap();
    assert!(
        bad.findings()
            .iter()
            .any(|f| f.code == "INPUT001" && f.message.contains("CS-CB00")),
        "{bad:?}"
    );
}

fn export() -> String {
    MAIN.to_owned()
}

fn verify(body: &str, export: String, code: &str, line: usize) {
    let report = Checker::new()
        .check_files(&Snapshot(
            format!("format=98\nid='sample'\n{body}\n"),
            export,
        ))
        .unwrap();
    assert!(report.skipped().is_empty(), "{report:?}");
    if code.is_empty() {
        assert!(report.findings().is_empty(), "{report:?}");
        return;
    }
    assert_eq!(findings(&report), [(code, line)], "{report:?}");
    let finding = &report.findings()[0];
    assert_eq!(
        finding.location.file,
        if code.starts_with("RANGE") || matches!(code, "BUFFER004" | "SOURCE001") {
            EXPORT
        } else {
            DESCRIPTION
        }
    );
    if code == "ROWS002" {
        assert_eq!(
            finding
                .related
                .iter()
                .map(|loc| loc.line)
                .collect::<Vec<_>>(),
            [line - 1]
        );
    }
}

macro_rules! example {
    ($name:ident, $body:expr, $export:expr, $code:literal, $line:literal) => {
        #[test]
        fn $name() {
            verify($body, $export, $code, $line);
        }
    };
}

example!(bad_run_without_layer, "", draw("-1,3"), "RANGE001", 9);
example!(floating_count, "", draw("0,3.0"), "RANGE001", 9);
example!(overflowing_count, "", draw("0,4294967296"), "RANGE001", 9);
example!(third_run_value, "", draw("0,3,6"), "RANGE001", 9);
example!(
    unknown_run_source,
    "",
    export().replace("at=[0,3]", "at=[0,3],source='Gone'"),
    "SOURCE001",
    9
);
example!(
    invalid_run_source,
    "",
    export().replace("at=[0,3]", "at=[0,3],source=7"),
    "SOURCE001",
    9
);

fn draw(range: &str) -> String {
    export().replace("at=[0,3]", &format!("at=[{range}]"))
}

fn layer(range: &str) -> String {
    format!("{}layers=[{{layer='Trim',at=[{range}]}}]\n", export())
}

const PART: &str = "[material.Test]\nover='game'\n[layer.Trim]\nmaterial='Test'\non='4'";
const PIECE: &str = "[material.Test]\nover='game'\n[layer.Trim]\nmaterial='Test'\non='Cape'";

example!(last_valid_draw, LAYER, draw("0,3"), "", 0);
example!(past_buffer, LAYER, draw("4,3"), "RANGE002", 9);
example!(one_too_many, LAYER, draw("0,4"), "RANGE002", 9);
example!(end_overflow, LAYER, draw("4294967295,3"), "RANGE002", 9);
example!(empty_draw, LAYER, draw("0,0"), "", 0);
example!(valid_layer, PART, layer("0,3"), "", 0);
example!(negative_layer, PART, layer("-1,3"), "RANGE001", 10);
example!(oversized_layer, PART, layer("0,4294967296"), "RANGE001", 10);
example!(long_layer, PART, layer("0,3,6"), "RANGE001", 10);
example!(valid_layer_on_piece, PIECE, layer("0,3"), "LAYER001", 7);
example!(
    negative_layer_on_piece,
    PIECE,
    layer("-1,3"),
    "RANGE001",
    10
);
example!(
    oversized_layer_on_piece,
    PIECE,
    layer("0,4294967296"),
    "RANGE001",
    10
);
example!(layer_past_end, PART, layer("2,3"), "RANGE002", 10);
example!(
    narrow_indices,
    LAYER,
    draw("3,3").replace("R32_UINT", "R16_UINT"),
    "",
    0
);
example!(
    narrow_indices_past_end,
    LAYER,
    draw("4,3").replace("R32_UINT", "R16_UINT"),
    "RANGE002",
    9
);

macro_rules! shader {
    ($name:ident,$fields:literal,$code:literal,$line:literal) => {
        example!(
            $name,
            &format!("{MATERIAL}{}", $fields),
            export(),
            $code,
            $line
        );
    };
}
shader!(same_lane_zero, "params.x=1\nparams.x0=2", "ROWS002", 8);
shader!(same_lane_one, "params.w01=3\nparams.w1=5", "ROWS002", 8);
shader!(
    same_texture_slot,
    "inputs.ps-t5='Ink.dds'\ninputs.ps-t05=false",
    "ROWS002",
    8
);
shader!(
    different_slots,
    "inputs.ps-t5='Ink.dds'\ninputs.ps-t6=false",
    "",
    0
);
shader!(different_lanes, "params.x1=3\nparams.y1=4", "", 0);
shader!(uppercase_slot, "inputs.PS-T50=false", "", 0);
shader!(lowercase_slot, "inputs.ps-t050=false", "", 0);
shader!(uppercase_lane, "params.X0=1", "", 0);
shader!(lowercase_lane, "params.x0=1", "", 0);
shader!(same_alias_value, "params.x=1\nparams.x0=1", "", 0);
example!(
    pass_alias,
    &format!("{PASS}params.x=1\nparams.x0=2"),
    export(),
    "ROWS002",
    11
);
example!(
    render_alias,
    "[render.A]\nreplaces='Ink.dds'\nhlsl='test.hlsl'\nparams.x=1\nparams.x0=2",
    export(),
    "ROWS002",
    7
);
example!(hex_layer, PART, layer("0x0,0b11"), "", 0);
example!(hex_run, LAYER, draw("0x0,0b11"), "", 0);
example!(float_layer, PART, layer("0,3.0"), "RANGE001", 10);
example!(
    partial_index,
    LAYER,
    export().replace("Index.buf", "Odd.buf"),
    "BUFFER004",
    5
);
fn named(first: u32) -> String {
    format!(
        "{}[mesh.main.source.extra]\nindex={{file='Ink.dds',format='R16_UINT',stride=2}}\n",
        export().replace("at=[0,3]", &format!("source='extra',at=[{first},3]"))
    )
}
example!(named_source, LAYER, named(5), "", 0);
example!(past_named_source, LAYER, named(6), "RANGE002", 9);
example!(
    same_register_source,
    &format!("{PASS}inputs.cs-cb0={{game='ps-cb3'}}\ninputs.CS-CB00={{game='PS-CB03'}}"),
    export(),
    "",
    0
);
example!(
    different_register_source,
    &format!("{PASS}inputs.cs-cb0={{game='ps-cb3'}}\ninputs.CS-CB00={{game='PS-CB04'}}"),
    export(),
    "ROWS002",
    11
);
fn choices(second: u32) -> String {
    format!(
        "[option.Shoe]\nchoices=[0,1]\nkey='8'\n{MATERIAL}params.x=[{{when='Shoe is 1',value=1}}]\nparams.x0=[{{when='Shoe is {second}',value=2}}]"
    )
}
example!(disjoint_aliases, &choices(0), export(), "", 0);
example!(overlapping_aliases, &choices(1), export(), "ROWS002", 11);
fn inherited(text: String) -> String {
    format!(
        "{}[mesh.main.source.extra]\nposition={{file='Position.buf',stride=12}}\n",
        text.replace("at=[1,3]", "source='extra',at=[1,3]")
    )
}
example!(
    inherits_default_index,
    LAYER,
    inherited(draw("1,3")),
    "RANGE002",
    9
);
example!(
    layer_inherits_default_index,
    PART,
    inherited(layer("1,3")),
    "RANGE002",
    10
);
example!(
    mixed_case_index,
    LAYER,
    draw("1,3").replace("DXGI_FORMAT_R32_UINT", " dxgi_format_r32_uint "),
    "RANGE002",
    9
);
example!(
    child_overrides_lane,
    "[piece.Cape]\nmaterial='Style'\n[material.Base]\nhlsl='test.hlsl'\nparams.x0=2\n[material.Style]\nlike='Base'\nparams.x=1",
    export(),
    "",
    0
);
