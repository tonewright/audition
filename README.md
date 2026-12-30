<h1 align="center">Audition</h1>

<p align="center">Check native Overtone mods from the command line or a Rust application.</p>

<p align="center">
  <a href="https://github.com/tonewright/audition/actions/workflows/check.yml"><img src="https://github.com/tonewright/audition/actions/workflows/check.yml/badge.svg?branch=main&amp;event=push" alt="Check Audition"></a>
  <img src="https://img.shields.io/badge/Rust-1.95%2B-d9c08a?labelColor=161920" alt="Rust 1.95 or later">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-d9c08a?labelColor=161920" alt="GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#command-line">Command line</a> ·
  <a href="#library">Library</a> ·
  <a href="#formats">Formats</a> ·
  <a href="#performance">Performance</a> ·
  <a href="API.md">API</a>
</p>

Find missing textures, broken references and draws that run past an index buffer
before sharing a mod. Audition points to the file, line and column of each problem.
It runs without a launcher or game and leaves the mod untouched.

## Install

[Download the CLI](https://github.com/tonewright/audition/releases/latest)
for Windows x64, Linux x64 or macOS on Apple silicon. Extract the archive and
open a terminal in the extracted folder. Give Audition the folder containing
`overtone.mod.toml`.

```powershell
.\audition.exe check "C:\Mods\My Mod"
```

On Linux and macOS, run `./audition check path/to/mod`. To use `audition`
from any directory, put the executable on your `PATH`.

To build from source with Rust 1.95 and Git, run
`cargo install --locked --path cli` from the repository root.

## Command line

Try the [two-form example](examples/two-forms/overtone.mod.toml) with its
[example target](examples/target.toml).

```sh
audition check examples/two-forms --target examples/target.toml
```

The example deliberately fails three checks. One points to a typo in the description.

```text
Error BONE001  overtone.mod.toml:13:20
  Unknown bone selector "cuf.R" in group "Sleeves".
  Suggested spelling "cuff.R"
```

The other two point to the export. The stage mesh lists two bone slots where
it needs three and requires 33 spring slots on a target that allows 32.
Without the target, Audition lists the missing evidence under **Unchecked**.

| Exit | Meaning |
| ---: | --- |
| 0 | All applicable checks completed without errors. |
| 1 | At least one error, or a warning or advisory under `--strict`. |
| 2 | Invalid arguments, invalid settings or a failure to run. |
| 3 | Checks need more evidence and no finding caused exit 1. |

Use `--json` for [structured reports](API.md#report-schema-1). The strict policy
changes the exit code and human summary. The underlying report stays the same.

```sh
audition check path/to/mod --strict --json
audition check mods/collection/outfit --library-root mods/collection
audition check path/to/mod --facts snapshot.json
```

Choose the smallest containing library for shared assets. Supply a
[runtime snapshot](API.md#runtime-snapshots) to check resolved switch behavior,
draw conditions and game records.

## Library

```rust
use audition::Checker;

fn main() -> std::io::Result<()> {
    let report = Checker::new().check("path/to/mod")?;
    for finding in report.findings() {
        let at = &finding.location;
        println!("{}:{}:{}  {}  {}", at.file, at.line, at.column, finding.code, finding.message);
    }
    for skipped in report.skipped() {
        println!("Unchecked {}  {}", skipped.check, skipped.reason);
    }
    println!("{:?}", report.status());
    Ok(())
}
```

See the [Rust API](API.md) to add a target, check unsaved edits or supply host facts.

## Formats

Audition uses [Stave](https://github.com/tonewright/stave) to read hand-written
and generated mods. It checks references between files, asset metadata and
compatibility with the target you supply.

| File | Supported header |
| --- | --- |
| `overtone.mod.toml` | `format = 98` |
| `.overtone/export.toml` | `export = 36` |

See [validation coverage](docs/CHECKED.md) for the rules and the evidence each
one needs. A passing check cannot predict how a mod will look in game.

## Performance

A check reuses the parsed export across rules and groups references to the
same asset. Editors can supply an immutable snapshot. Hosts can reuse draw
locations until the export changes. [Measure cached checks](docs/PERFORMANCE.md)
with the included example.

## Crates

| Crate | Use it for |
| :--- | :--- |
| [audition](src/lib.rs) | Check a folder or a snapshot and get a structured report. |
| [audition-native](crates/native) | Check decoded records against host evidence. |
| [audition-cli](cli) | Run `audition check` in a terminal or CI. |

## Project

[Design](docs/BOUNDARIES.md) · [Contributing](CONTRIBUTING.md) · [Security](https://github.com/tonewright/audition/security) · [GPL-3.0-or-later](LICENSE)
