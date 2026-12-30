# Contributing to Audition

Use Rust 1.95, Git and Python 3. Start with [crate boundaries](docs/BOUNDARIES.md)
and the [report contract](API.md). Keep a change focused on one behavior.

## Reproducing a problem

Include the mod format, command, expected result and the smallest synthetic input
that shows the difference. For an incorrect finding, include its code and location.
Remove personal paths, third-party assets and local configuration.

## Updating Stave

Audition and [Stave](https://github.com/tonewright/stave) release independently.
When a change affects a file Audition reads, update the reader first.

1. Choose a Stave commit that includes the change. Pin all Stave crates to that
   revision in [Cargo.toml](Cargo.toml) and [the native manifest](crates/native/Cargo.toml).
   Refresh `Cargo.lock` and review the dependency changes. The dependency
   check rejects a build that resolves Stave crates from different revisions.
2. Review the [format contract](docs/BOUNDARIES.md#format-compatibility). Update
   affected checks, examples and the [supported headers](README.md#formats)
   together. Cover new behavior in the folder and decoded paths where applicable.
   Tests take their headers from Stave ([headers](tests/headers/mod.rs)). After a
   new version, run the format tests once with `AUDITION_BLESS=1` to rewrite the
   example mod's headers and its fingerprint.
3. Run `cargo test --locked --test native formats::` and the full checks below.
   A host that also uses Stave should pin the same revision when adopting Audition.

## Checks

From the repository root, run the dependency check first.

```sh
python tools/dependencies.py
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo doc --workspace --locked --no-deps
cargo build --release --locked -p audition-cli
```

## CLI archives

Run `python -B tools/package.py` from the repository root on Windows x64, Linux
x64 or macOS on Apple silicon. The script builds the native release, packages
the CLI with its notices and example, and runs the extracted executable.
The archives in `target/dist` use the version in the workspace manifest.
CI builds the same archives and leaves publication to maintainers.

## Regression tests

Add a regression test that fails before the fix and a nearby example that must
remain valid. For changes to file access, exercise both the default boundary and
an explicitly authorized library. For changes to output, compare the CLI JSON
with the library report.
