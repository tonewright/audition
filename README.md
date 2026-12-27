# Audition

Read-only preflight checks for **native Overtone mod folders**. A Rust library and a standalone CLI share one checker. Private development preview. No release yet.

## Try it

Use stable Rust with Cargo and Git. The build uses public dependencies, including [Stave 0.3.1](https://github.com/tonewright/stave/tree/v0.3.1).

```sh
cargo build --release --locked -p audition-cli
cargo run --locked -p audition-cli -- check examples/two-forms --target examples/target.toml
```

The example intentionally exits 1. Its stage form has two bone slots where the sample target needs three. The second sleeve selector is misspelled. The target supplies 33 resolved spring slots for that mesh and a limit of 32. The base mesh fits independently. All example data is synthetic.

```sh
audition check path/to/mod
audition check path/to/mod --target path/to/target.toml --json
audition check path/to/mod --strict
```

| Exit | Meaning |
| --- | --- |
| 0 | All applicable supported checks completed without errors. Warnings are allowed by default. |
| 1 | At least one error, or a warning under `--strict`. Takes precedence over incomplete coverage. |
| 2 | Invocation, configuration or operational failure. See stderr. |
| 3 | Incomplete coverage without a policy failure. Inspect `skipped`. |

`--json` writes one report on stdout. Strict mode changes the exit policy only. The report always describes the evidence. A passing result says nothing about checks outside [the current scope](docs/contract.md).

## Embed the library

```rust
use audition::{Checker, Status};

fn validate(root: &std::path::Path) -> std::io::Result<()> {
    let report = Checker::new().check(root)?;
    for item in report.findings() {
        println!("{}:{} {} {}", item.location.file, item.location.line,
                 item.code, item.message);
    }
    if report.status() == Status::Incomplete {
        eprintln!("Missing context: {:?}", report.skipped());
    }
    Ok(())
}
```

A launcher can pass `Target::from_toml` to `Checker::with_target` or construct the same typed facts in memory. Implement [Files](src/files.rs) to check an immutable editor snapshot or archive view through `check_files`. The checker reads the description and optional export and requests metadata for referenced assets. It never writes into the mod, executes it or launches a game.

## Development

```sh
python tools/dependencies.py
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

The [dependency policy](AGENTS.md) keeps the entire workspace native-only. Python is used for the development check. Authors need only the compiled executable.

[Report and target contracts](docs/contract.md) · [Example target](examples/target.toml) · [GPL-3.0-or-later](LICENSE)
