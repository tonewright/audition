# Contributing to Audition

Use Rust 1.95, Git and Python 3. Start with [crate boundaries](docs/BOUNDARIES.md)
and the [report contract](docs/contract.md). Keep a change focused on one behavior.

## Reproducing a problem

Include the mod format, command, expected result and the smallest synthetic input
that shows the difference. For an incorrect finding, include its code and location.
Remove personal paths, third-party assets and local configuration.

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

Add a regression test that fails before the fix and a nearby example that must
remain valid. For changes to file access, exercise both the default boundary and
an explicitly authorized library. For changes to output, compare the CLI JSON
with the library report.
