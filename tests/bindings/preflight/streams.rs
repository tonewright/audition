use super::*;
use audition::native::layer::Orphan;

fn export() -> String {
    MAIN.to_owned()
}

fn verify(body: &str, export: String, expected: &[(&str, usize)], orphans: &[Orphan]) {
    let text = format!("format=98\nid='sample'\n{body}");
    let snapshot = Snapshot(text, export);
    let plan = audition::native::geometry::Plan::read(&snapshot.1);
    let embedded = audition::native::decoded::Files::default().export::<super::super::Host>(
        &plan,
        &snapshot.1,
        |_| false,
        |file| {
            snapshot
                .size(file)
                .map(Some)
                .map_err(audition::native::decoded::ReadError::Io)
        },
    );
    let layers = audition::native::decoded::unclaimed_layers::<super::super::Host>(
        &plan,
        &snapshot.1,
        orphans.iter(),
    );
    let reports = audition::native::decoded::finish(embedded.into_iter().chain(layers).collect());
    let mut actual = reports
        .iter()
        .map(|r| {
            use audition::native::decoded::Found;
            let code = match &r.found {
                Found::Export { code, .. } => *code,
                Found::UncheckedExport { check, .. } => *check,
                other => panic!("{other}"),
            };
            assert_eq!(r.unchecked(), code == "index_format");
            (code, r.line)
        })
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(actual, expected);
    let report = Checker::new().check_files(&snapshot).unwrap();
    if expected == [("index_format", 5)] {
        assert_eq!(report.status(), audition::Status::Incomplete);
        assert!(report.findings().is_empty());
        assert_eq!(report.skipped().len(), 1);
        assert_eq!(report.skipped()[0].check, "index_format");
        assert!(report.skipped()[0].reason.contains("Index.buf"));
        return;
    }
    assert!(report.skipped().is_empty(), "{report:?}");
    let mut actual = findings(&report);
    actual.sort_unstable();
    assert_eq!(actual, expected, "{report:?}");
    assert!(
        report
            .findings()
            .iter()
            .all(|f| f.location.file == EXPORT && f.severity == audition::Severity::Error)
    );
}

const MESH: &str = "[mesh.main]\nfolder=''\n";
const OWNER: &str = "[material.Test]\nover='game'\n[layer.Trim]\nmaterial='Test'\non='4'\n";
const INDEX: &str = "index={file=\"Index.buf\",format=\"DXGI_FORMAT_R32_UINT\",stride=12}";
const POS: &str = "position={file=\"Position.buf\",stride=12}";

fn without_index() -> String {
    export().replace(&format!("{INDEX}\n"), "")
}

fn runs(items: &str) -> String {
    export().replace("{piece=\"Cape\",at=[0,3]}", items)
}

fn owned(base: String) -> String {
    base.replace("at=[0,3]", "at=[0,0]") + "layers=[{layer='Trim',at=[0,3]}]\n"
}

fn named(base: String, first: u32, index: &str) -> String {
    let run = format!("at=[{first},3],source='other'");
    format!(
        "{}\n[mesh.main.source.other]\n{index}\n",
        base.replace("at=[0,3]", &run)
    )
}

macro_rules! stream {
    ($name:ident, $body:expr, $export:expr $(, ($code:literal, $line:literal))*) => {
        #[test]
        fn $name() {
            verify($body, $export, &[$(($code, $line)),*], &[]);
        }
    };
}

stream!(control, "", export());
stream!(
    mesh_position_missing,
    MESH,
    export().replace("Position.buf", "Missing.buf"),
    ("FILE001", 6)
);
stream!(
    mesh_index_missing,
    MESH,
    export().replace("Index.buf", "Absent.buf"),
    ("FILE001", 5)
);
stream!(
    missing_index_file,
    "",
    export().replace("Index.buf", "Absent.buf"),
    ("FILE001", 5)
);
stream!(
    missing_position_file,
    "",
    export().replace("Position.buf", "Missing.buf"),
    ("FILE001", 6)
);
stream!(
    missing_named_file,
    "",
    named(export(), 0, &INDEX.replace("Index.buf", "Absent.buf")),
    ("FILE001", 12)
);
stream!(owned_layer_only, OWNER, owned(export()));
stream!(
    owned_layer_no_index,
    OWNER,
    owned(without_index()),
    ("BUFFER006", 9)
);
stream!(
    layer_no_name,
    "",
    export() + "layers=[{at=[0,3]}]\n",
    ("LAYER002", 10)
);
stream!(
    layer_bad_name,
    "",
    export() + "layers=[{layer=4,at=[0,3]}]\n",
    ("LAYER002", 10)
);
stream!(
    layer_bad_container,
    "",
    export() + "layers=4\n",
    ("LAYER002", 10)
);
stream!(
    layer_no_range,
    "",
    export() + "layers=[{layer=\"Missing\"}]\n",
    ("RANGE001", 10)
);
stream!(
    no_runs,
    "",
    export().split_once("runs=").unwrap().0.to_owned()
);
stream!(
    no_range_zero_control,
    "",
    without_index().replace("at=[0,3]", "at=[0,0]")
);
#[test]
fn no_index_layer() {
    verify(
        "",
        without_index() + "layers=[{layer=\"Missing\",at=[0,3]}]\n",
        &[("BUFFER006", 8), ("BUFFER006", 9), ("LAYER001", 9)],
        &[Orphan::check("main", 4, 0, "Missing", false).unwrap()],
    );
}

#[test]
fn same_line_repeats_keep_distinct_draws() {
    let source = export() + "layers=[{layer='X',at=[0,3]},{layer='X',at=[0,3]}]\n";
    let rows = [0, 1].map(|row| Orphan::check("main", 4, row, "X", false).unwrap());
    verify("", source, &[("LAYER001", 10), ("LAYER001", 10)], &rows);
}

#[test]
fn a_table_cannot_supply_a_layer_draw() {
    verify(
        "",
        export() + "layers={row={layer='Trim',at=[0,3]}}\n",
        &[("LAYER002", 10)],
        &[],
    );
}

#[test]
fn malformed_sources_cannot_own_draws() {
    verify(
        "",
        export() + "layers=[{layer='X',at=[0,3],source=4}]\n",
        &[("SOURCE001", 10)],
        &[],
    );
}

#[test]
fn only_the_first_matching_draw_is_claimed() {
    let source = export() + "layers=[\n {layer='Trim',at=[0,3]},\n {layer='Trim',at=[0,3]}]\n";
    assert!(Orphan::check("main", 4, 0, "Trim", true).is_none());
    verify(
        OWNER,
        source,
        &[("LAYER001", 12)],
        &[Orphan::check("main", 4, 1, "Trim", false).unwrap()],
    );
}

#[test]
fn ignored_siblings_do_not_renumber_layers() {
    let source = export()
        + "layers=[\n {layer=' ',at=[0,3]},\n {layer='Trim'},\n {layer='Trim',at=[0,3]}]\n";
    assert!(Orphan::check("main", 4, 0, " ", false).is_none());
    verify(
        "",
        source,
        &[("LAYER001", 13), ("LAYER002", 11), ("RANGE001", 12)],
        &[Orphan::check("main", 4, 2, "Trim", false).unwrap()],
    );
}

#[test]
fn only_the_original_mesh_part_name_and_row_can_supply_the_site() {
    use audition::native::{decoded, geometry::Plan};
    let text = export() + "layers=[{\n layer='Trim',at=[0,3]}]\n";
    let plan = Plan::read(&text);
    for (mesh, part, row, name) in [
        ("other", 4, 0, "Trim"),
        ("main", 5, 0, "Trim"),
        ("main", 4, 1, "Trim"),
        ("main", 4, 0, "Gone"),
    ] {
        let orphan = Orphan::check(mesh, part, row, name, false).unwrap();
        let reports =
            decoded::unclaimed_layers::<super::super::Host>(&plan, &text, std::iter::once(&orphan));
        assert!(matches!(
            reports.as_slice(),
            [decoded::Report {
                found: decoded::Found::UncheckedExport {
                    check: "layer_location",
                    ..
                },
                ..
            }]
        ));
    }
    let orphan = Orphan::check("main", 4, 0, "Trim", false).unwrap();
    let reports =
        decoded::unclaimed_layers::<super::super::Host>(&plan, &text, std::iter::once(&orphan));
    let folder = Checker::new()
        .check_files(&Snapshot("format=98\nid='sample'\n".into(), text))
        .unwrap();
    let [finding] = folder.findings() else {
        panic!("{folder:?}")
    };
    assert_eq!(finding.location.file, EXPORT);
    assert_eq!(finding.location.line, 11);
    assert_eq!(reports[0].line, finding.location.line);
    assert_eq!(
        reports[0].found.to_string(),
        format!("{}: {}", finding.code, finding.message)
    );
}
stream!(
    bad_override_index,
    "",
    named(export(), 1, "index=42"),
    ("BUFFER001", 12)
);
stream!(
    known_width_named,
    "",
    named(export(), 1, INDEX),
    ("RANGE002", 9)
);
stream!(
    unknown_source,
    "",
    runs("{piece=\"Cape\",at=[0,3],source='absent'}"),
    ("SOURCE001", 9)
);
stream!(
    normal_partial,
    "",
    export().replace("at=[0,3]", "at=[1,3]"),
    ("RANGE002", 9)
);
stream!(
    unknown_width,
    "",
    export().replace("DXGI_FORMAT_R32_UINT", "UNKNOWN"),
    ("index_format", 5)
);
stream!(
    missing_width,
    "",
    export().replace(",format=\"DXGI_FORMAT_R32_UINT\"", ""),
    ("index_format", 5)
);
stream!(
    position_no_stride,
    "",
    export().replace(POS, "position={file=\"Position.buf\"}"),
    ("BUFFER002", 6)
);
stream!(
    position_no_file,
    "",
    export().replace(POS, "position={stride=12}"),
    ("BUFFER001", 6)
);
stream!(
    position_zero,
    "",
    export().replace(POS, "position={file=\"Position.buf\",stride=0}"),
    ("BUFFER002", 6)
);
stream!(
    index_no_stride,
    "",
    export().replace(INDEX, &INDEX.replace(",stride=12", "")),
    ("BUFFER002", 5)
);
stream!(
    index_stride_zero,
    "",
    export().replace(INDEX, &INDEX.replace("stride=12", "stride=0"))
);
stream!(
    index_empty_path,
    "",
    export().replace("Index.buf", ""),
    ("PATH001", 5)
);
stream!(source_valid_no_index, "", named(without_index(), 0, INDEX));
stream!(
    mixed_omitted,
    "",
    runs("{piece=\"Cape\",at=[0,3]},{piece=\"Trim\"}"),
    ("RANGE001", 9)
);
stream!(omitted, "", runs("{piece=\"Cape\"}"), ("RANGE001", 9));
stream!(
    unknown_source_no_at,
    "",
    runs("{piece=\"Cape\",source='absent'}"),
    ("RANGE001", 9),
    ("SOURCE001", 9)
);
stream!(no_index, "", without_index(), ("BUFFER006", 8));
stream!(
    bad_index,
    "",
    export().replace(INDEX, "index={format=\"R32_UINT\"}"),
    ("BUFFER001", 5)
);
stream!(
    bad_override,
    "",
    named(export(), 4, "index={format=\"R32_UINT\"}"),
    ("BUFFER001", 12)
);
stream!(empty_run, "", runs("{}"), ("RANGE001", 9));
stream!(zero, "", export().replace("at=[0,3]", "at=[0,0]"));
