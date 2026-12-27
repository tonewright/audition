# Audition

[![Check Audition](https://github.com/tonewright/audition/actions/workflows/check.yml/badge.svg?branch=main&event=push)](https://github.com/tonewright/audition/actions/workflows/check.yml)
[![License GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

Audition checks native Overtone mods before you share or load them. It points to
missing files, broken references and incompatible settings in the description and
export. Run it from a terminal or use the same Rust library in an editor or launcher.

## Check a mod

Build the CLI from this checkout with Rust and Git.

```sh
cargo install --locked --path cli
audition check path/to/mod
```

Give Audition the folder containing `overtone.mod.toml`. It reads the description,
the export and file metadata without changing the mod. When several choices use
a missing texture, the report lists the file once with each place that names it.

To try a broken mod, run the [two-form example](examples/two-forms/overtone.mod.toml).

```sh
audition check examples/two-forms --target examples/target.toml
```

The example exits with code 1. One sleeve bone is misspelled. The stage mesh
lists two bone slots where it needs three and uses 33 spring slots on a target
that supports 32. The base mesh has its own budget.

## Read the result

| Exit | Meaning |
| ---: | --- |
| 0 | All applicable checks completed without errors. |
| 1 | An error, or any warning with `--strict`. |
| 2 | Invalid arguments, invalid input settings or a failure to run the check. |
| 3 | Some checks lacked evidence. See the skipped checks. |

Use `--json` for a machine-readable report. Errors take precedence over skipped
checks. `--strict` changes the exit code only. A pass covers the
[documented checks](docs/contract.md), including the target facts you supplied.

By default, assets must stay inside the mod. When a mod intentionally shares
assets with its neighbors, choose the smallest directory that contains them all.

```sh
audition check mods/collection/outfit --library-root mods/collection --json
```

A launcher can supply a [runtime snapshot](docs/contract.md#runtime-snapshots)
to check switch behavior, draw conditions and game records. Use a snapshot from
the same mod and runtime build.

```sh
audition check path/to/mod --facts snapshot.json --json
```

## Use the Rust library

```rust
use audition::Checker;

fn main() -> std::io::Result<()> {
    let report = Checker::new().check("path/to/mod")?;
    for finding in report.findings() {
        let at = &finding.location;
        println!("{}:{}  {}  {}", at.file, at.line, finding.code, finding.message);
    }
    for skipped in report.skipped() {
        println!("Skipped {}  {}", skipped.check, skipped.reason);
    }
    println!("{:?}", report.status());
    Ok(())
}
```

Editors can implement `Files` for a snapshot. Hosts with decoded data can call
[`audition-native`](crates/native) directly. See the [integration contract](docs/contract.md)
and [crate boundaries](docs/BOUNDARIES.md).

## Contributing

See [Contributing](CONTRIBUTING.md) for the development checks and [Security](SECURITY.md)
for private reports.

## License

[GPL-3.0-or-later](LICENSE)
