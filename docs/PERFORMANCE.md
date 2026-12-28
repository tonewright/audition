# Performance

## Reproduce a cached check

```sh
cargo run --release --locked --example cached
```

The [example](../examples/cached.rs) checks one synthetic material, piece and
draw with two file lengths. It verifies the first report, then prints the median
time per check over nine batches of 1,000 checks. Each iteration supplies fresh
text from memory and builds a new report. It excludes process startup, disk
latency, target data and rendering.

## Measure your workload

Use the same inputs, evidence and build settings for each revision. Compare
findings, related locations and skipped checks before interpreting times.
Measure cold disk reads separately from repeated checks. Alternate revisions
to reduce the effect of changes in system load.

## Reuse work

- Reuse a configured `Checker`. An editor can implement [Files](../src/files.rs)
  over immutable text and metadata for one revision.
- Audition reads the export once per folder check. Controls, mesh references
  and draw ranges use the same parsed record.
- A host can retain [geometry::Plan](../crates/native/src/geometry.rs) for an
  unchanged export. Supply current payload sizes even if only a buffer changed.
  Rebuild the plan after any export edit, including whitespace changes that
  move source locations.
- Refresh [runtime evidence](../API.md#runtime-snapshots) after changes to the
  target, external files or resolved behavior. The text fingerprint covers
  only the description and export.
