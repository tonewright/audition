use super::super::Host;
use super::*;
use audition::native::{decoded, geometry::Plan};

#[test]
fn shared_streams_use_one_lookup_and_the_first_site_per_snapshot() {
    let source = exported!(
        r#"[mesh.main]
[[mesh.main.pass]]
reads={t0={file='./data/index.buf'}}
[mesh.main.buffers]
index={file='data/index.buf',format='R32_UINT',stride=12}
[mesh.main.source.extra]
index={file='data\index.buf',format='R32_UINT',stride=12}
[mesh.main.component.4]
runs=[{piece='Cape',at=[0,3]}]
"#
    );
    let plan = Plan::read(source);
    for bytes in [None, Some(12), Some(8)] {
        let mut calls = 0;
        let findings = decoded::Files::default().export::<Host>(
            &plan,
            source,
            |_| false,
            |path| {
                assert_eq!(path, "data/index.buf");
                calls += 1;
                Ok(bytes)
            },
        );
        assert_eq!(calls, 1);
        match bytes {
            None => {
                assert_eq!(findings.len(), 1);
                assert_eq!(findings[0].line, 4);
                assert!(findings[0].found.to_string().contains("6, 8"));
            }
            Some(12) => assert!(findings.is_empty()),
            _ => assert!(matches!(
                &findings[..],
                [decoded::Report {
                    line: 10,
                    found: decoded::Found::Export {
                        code: "RANGE002",
                        ..
                    }
                }]
            )),
        }
    }
    let report = Checker::new()
        .check_files(&Snapshot(snapshot("").0, source.into()))
        .unwrap();
    assert_eq!(findings(&report), [("FILE001", 4)]);
    assert_eq!(
        report.findings()[0]
            .related
            .iter()
            .map(|p| p.line)
            .collect::<Vec<_>>(),
        [6, 8]
    );
}

#[test]
fn unknown_index_width_never_uses_triangle_stride_as_padding() {
    let text = MAIN
        .replace("DXGI_FORMAT_R32_UINT", "UNKNOWN")
        .replace("Index.buf", "Odd.buf");
    let report = Checker::new()
        .check_files(&Snapshot(snapshot("").0, text.clone()))
        .unwrap();
    assert_eq!(report.status(), audition::Status::Incomplete);
    assert!(report.findings().is_empty());
    let found = decoded::Files::default().export::<Host>(
        &Plan::read(&text),
        &text,
        |_| false,
        |name| Ok(Some(if name == "Position.buf" { 36 } else { 6 })),
    );
    assert_eq!(found.len(), 1);
    assert!(found[0].unchecked());
}

#[test]
fn a_padding_warning_and_an_unchecked_draw_retain_their_distinct_kinds() {
    let text = MAIN.replace("DXGI_FORMAT_R32_UINT", "UNKNOWN")
        + "[mesh.main.source.extra]\nposition={file='Odd.buf',stride=12}\n";
    let view = Snapshot(snapshot("").0, text);
    let found = decoded::Files::default().export::<Host>(
        &Plan::read(&view.1),
        &view.1,
        |_| false,
        |name| Ok(Some(view.size(name).unwrap())),
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found.iter().filter(|r| r.unchecked()).count(), 1);
    assert_eq!(found.iter().filter(|r| r.export_warning()).count(), 1);
    let r = Checker::new().check_files(&view).unwrap();
    assert_eq!(r.status(), audition::Status::Incomplete);
    assert_eq!(findings(&r), [("BUFFER003", 11)]);
    assert_eq!(r.findings()[0].severity, audition::Severity::Warning);
}

#[test]
fn empty_auxiliary_path_is_rejected_before_io() {
    let text = exported!("[mesh.main]\n[[mesh.main.pass]]\nhlsl=''\n");
    let found =
        decoded::Files::default().export::<Host>(&Plan::read(text), text, |_| false, |_| panic!());
    assert_eq!(found.len(), 1);
    assert!(matches!(
        found[0].found,
        decoded::Found::Export {
            code: "PATH001",
            ..
        }
    ));
}

#[test]
fn export_file_sites_cover_effects_and_derived_shapes() {
    let extra = r#"
[mesh.main.shapekeys]
starts = "starts.buf"
ids = "ids.buf"
deltas = "deltas.buf"
recorded = [{ starts = 's.buf', channels = 'c.buf', deltas = 'd.buf' }]
from = ['offsets.buf']
[mesh.main.source.extra]
position = { file = "scarf.buf", stride = 12 }
[[mesh.main.resource]]
start = { file = "seed.buf", stride = 12 }
[[mesh.main.pass]]
hlsl = "pass.hlsl"
reads = { cs-t50 = { file = "input.buf" } }
"#;
    let snapshot = snapshot("");
    let report = Checker::new()
        .check_files(&Snapshot(snapshot.0, snapshot.1 + extra))
        .unwrap();
    let mut missing = Vec::new();
    for f in report.findings() {
        assert_eq!(f.code, "FILE001", "{f:?}");
        assert_eq!(f.location.file, EXPORT);
        missing.push((f.path.as_deref().unwrap(), f.location.line));
    }
    missing.sort_unstable();
    assert_eq!(
        missing,
        [
            ("c.buf", 15),
            ("d.buf", 15),
            ("deltas.buf", 14),
            ("ids.buf", 13),
            ("input.buf", 23),
            ("offsets.buf", 16),
            ("pass.hlsl", 22),
            ("s.buf", 15),
            ("scarf.buf", 18),
            ("seed.buf", 20),
            ("starts.buf", 12)
        ]
    );
}
