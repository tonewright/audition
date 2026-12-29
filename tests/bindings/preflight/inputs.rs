use super::*;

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
