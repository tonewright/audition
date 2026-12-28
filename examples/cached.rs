//! Run with cargo run --release --locked --example cached.
use audition::{Checker, DESCRIPTION, EXPORT, Files};
use std::{hint::black_box, io, time::Instant};

struct Snapshot;

impl Files for Snapshot {
    fn text(&self, key: &str) -> io::Result<String> {
        match key {
            DESCRIPTION => Ok("format=98\nid='sample'\n[piece.Cape]\nmaterial='Linen'\n[material.Linen]\nover='game'\n".into()),
            EXPORT => Ok(r#"export=35
[mesh.main]
vertices=3
[mesh.main.buffers]
index={file="Index.buf",format="R32_UINT",stride=4}
position={file="Position.buf",stride=12}
[mesh.main.component.4]
replaces={first=0,count=3}
runs=[{piece="Cape",at=[0,3]}]
"#.into()),
            _=>Err(io::ErrorKind::NotFound.into())
        }
    }
    fn size(&self, path: &str) -> io::Result<u64> {
        match path {
            "Index.buf" => Ok(12),
            "Position.buf" => Ok(36),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

fn main() -> io::Result<()> {
    const CHECKS: u32 = 1_000;
    let checker = Checker::new();
    let first = checker.check_files(&Snapshot)?;
    assert_eq!(first.status(), audition::Status::Passed, "{first:?}");
    assert!(first.findings().is_empty(), "{first:?}");
    let mut samples = [std::time::Duration::ZERO; 9];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..CHECKS {
            black_box(checker.check_files(black_box(&Snapshot))?);
        }
        *sample = start.elapsed() / CHECKS;
    }
    samples.sort_unstable();
    println!("Median time per check  {:?}", samples[samples.len() / 2]);
    Ok(())
}
