# Audition API

Add the library from Git at a release tag. To pin an exact commit, use `rev`
in place of `tag`.

```toml
[dependencies]
audition = { git = "https://github.com/tonewright/audition", tag = "v0.1.0" }
```

## Choose an entry point

| Input | Call |
| :--- | :--- |
| A local mod | `Checker::check` |
| A mod with shared assets | `Checker::check_in` |
| An editor or archive snapshot | `Checker::check_files` with a [Files](src/files.rs) implementation |
| Decoded inputs and game data | [audition-native](crates/native/src/lib.rs) |

Reuse a configured checker for the same target. Treat an I/O error returned by
the check separately from a completed report. Inspect both `Report::findings`
and `Report::skipped`. [Coverage](docs/CHECKED.md) lists the evidence each rule needs.

## Configure a target

```rust
use audition::{Checker, Target};

fn checker() -> Result<Checker, String> {
    let mut target = Target::new("sample", "Dancer", "1.0");
    target.selectors = Some(["cuff.L".into(), "cuff.R".into()].into());
    Checker::new().with_target(target)
}
```

Construct a target with `Target::new` and set only known facts. An omitted
inventory means unknown. An empty inventory asserts that there are no entries.
Use `Target::from_toml` for configuration files. Both that reader and
`Checker::with_target` validate the profile. The constructor supplies the
schema version and leaves optional limits unset.

## Present a finding

Show the file, line and column with the code and severity. Display the message,
then a suggested spelling or `Finding::help()` when available. Link every
related location. Keep advice separate from compatibility warnings. Present
skipped checks even if the report already contains errors. Use the complete
JSON report for automation. The CLI groups repeated reasons on screen.

## Runtime snapshots

By default, a folder check covers portable rules and any supplied target.
To include resolved behavior, pass a trusted JSON snapshot with `--facts` or
give `Checker::with_facts` an [Evidence](crates/native/src/runtime.rs) value.
The report records the accepted snapshot’s `runtime` identifier.

Create schema 1 with `Evidence::new` using the exact description and export
text, before any internal remapping. Supply the runtime build used for
`--target` if both are present. Regenerate after a game, build, profile,
observation or asset change. The fingerprint detects changes to the two text
records only. Keep snapshots local. They can contain source names, paths and
compiler messages.

| Evidence | Checks |
| --- | --- |
| `plan` | `SWITCH001–004` for unused, inert, equivalent or undeclared controls and `DRAW001–003` for unreachable draws and sheets |
| `observed` | `OBSERVED001` for unreadable records, obsolete mesh or component ranges and mixed builds |
| `pulls` | `PULL001` for missing or separated pieces and compiler refusals from a matching bake |
| `textures` | `TEXTURE001` when a game lookup has zero or multiple matches |

Texture warnings point to the material input that names the game word.
Other uses of that word appear as related locations. The decoded report
groups those uses by line in the same warning.

Supply empty collections for a known empty inventory. Omit an unavailable
section to mark its checks incomplete. A stale snapshot contributes no
findings. Invalid schema or malformed assignments are input errors.

A [plan](crates/native/src/plan.rs) lists complete switch positions, including
secondary assignments. Supply output functions for every relevant channel.
Call `Plan::sample` with the host’s resolved draws and sheets before serialization.
A pair requires equal draws and sheets, including opacity, and equivalent
outputs for passes, layers and other channels outside the sample. Two
branches may issue the same draw. Unknown variable domains cannot prove that a draw is dead.

Hosts with a native reader can use [decoded::Check](crates/native/src/decoded/check.rs)
directly. Its constructor checks identity on a supported description. If the
export fails before you can construct a check, call `decoded::identity` on
the description and include its result alongside the read failure.
The in-process adapter also consumes host-specific compiler, object,
face, outfit and merge data. These checks require the host and are outside
the four replay sections.

For a decoded export, [`native::export::palette`](crates/native/src/export.rs)
takes the export tree and a component from that record. An explicit list
provides a slot count and span, including for an empty list. An invalid list
provides its span. An implicit mapping has no list to measure.

For repeated checks of an immutable export, retain a
[`geometry::Plan`](crates/native/src/geometry.rs) with the original record.
Pass new payload lengths on each check. Rebuild the plan when the export
changes. Use the original text to locate findings even if the host remaps
the mesh before rendering. The folder reader uses file lengths from disk.
A host that recognizes optional container trailers can supply the length
of the usable data.

Use `native::decoded::Files::export` with a fresh file cache per snapshot. Supply
an additional vertex-slot predicate and a file probe. Return `Ok(None)` for
absence. I/O failures leave checks incomplete. The adapter locates each report
in the original export. `Report::unchecked()` identifies coverage gaps and
`Report::export_warning()` identifies nonblocking layout warnings. Count skipped
checks separately from findings. `Plan::review` also exposes these distinctions
through `geometry::Kind` for custom readers.

For layer draws, call `native::layer::Orphan::check` with the mesh key, part
number, zero-based position in the original `layers` array, name and whether
the layer took the draw. Count ignored rows when computing the position.
Pass the unclaimed draws to `native::decoded::unclaimed_layers` with the plan
and original export from the same snapshot. A missing location is unchecked.
`Files::export` alone cannot infer layer ownership.

## Asset access

`Checker::check` confines paths to the mod. A part texture starts in its mesh
folder. A leading slash on a texture starts at the mod root. When the description
omits the folder, the most specific declared folder containing the position
buffer wins. An unresolved owner can leave the texture check incomplete.

`Checker::check_in` and `--library-root` allow relative asset references to
siblings inside an explicitly chosen ancestor. Model paths remain local.
The disk reader rejects links and reparse points below the selected roots.
It expects a stable tree during the check.

For unsaved edits or concurrent updates, implement [`Files`](src/files.rs)
over an immutable snapshot. The checker requests normalized slash-separated
paths. Return `NotFound` for absence. Other asset I/O errors leave checks
incomplete. To authorize shared assets, provide the mod's `library_prefix` and
enforce the same boundary in `library_size`. A host that resolved the object
outside the description can supply the complete figure vocabulary in `figures`.

## Report schema 1

`--json` writes one report to standard output. Operational errors go to standard
error. Use the codes and structured fields for automation. Messages can change.

- `schema` identifies the report format. `version` identifies the checker.
- `status` is `failed` for any error, otherwise `incomplete` for any skipped
  check, otherwise `passed`. The CLI applies strict policy separately.
- `target` identifies an accepted target. `fingerprint` identifies a readable
  input pair. Either can be null.
- Each entry in `findings` has a `code`, `category` (`compatibility` or `advice`),
  `severity` (`error` or `warning`), `message` and `location`. Optional fields
  include a `suggestion` and `counts` with `actual`, `limit` and a `constraint`
  of `minimum`, `maximum` or `exact`.
- A location gives the mod-relative `file`, zero-based half-open UTF-8 byte
  offsets `start` and `end`, and one-based `line` and Unicode scalar `column`.
  Equal offsets mark a point. A file problem can include a normalized `path`
  and additional locations in `related`. The path is mod-relative unless
  `library_relative` is true.
- Each entry in `skipped` has a `check` and a `reason`. Palette checks also
  supply `cause` (`missing_palette_minimum` or `implicit_palette`).
- Palette skips and findings `EXPORT003`, `BONE002` and `BONE003` carry
  `component` with the export mesh name (`mesh`) and component `number`.
  Match both fields. For duplicate numbers, `EXPORT003` points to the repeated
  declaration and includes the first in `related`. Use these locations to tell
  the declarations apart. Treat absent context and unknown causes as unclassified.
  Display messages as text without parsing them.

Readers should accept additional fields. Changing the meaning of an existing
field or diagnostic requires a new schema version or diagnostic code.

## Target schema 1

Pass a trusted [target file](examples/target.toml) with `--target`.
The required fields are `schema = 1`, `game`, `object` and `runtime`. Use a specific
runtime build. Game and object must match the description exactly. Unknown
configuration fields are rejected. Omit optional facts you cannot establish.

- `figures` lists the object's names in table order. Optional `[[forms]]` rows
  each contain a unique 24-bit `id` and a nonempty `names` array. A name can
  belong to both a figure and a form.
- `parameter_rows` sets the number of shader parameter rows. The native
  profile defaults to 256 rows, indexed from 0 to 255. An out-of-range
  parameter produces `PARAM001`.
- `selectors` contains every accepted bone spelling, including aliases.
- `meshes.<key>.minimum_bones` maps decimal component numbers to minimum lengths
  for explicit bone lists.
- `spring_limit` is a per-mesh budget. Supply `resolved.spring_slots` for every
  exported mesh using the peak simultaneous count after expansion.
- `resolved.fingerprint` must match [`audition::fingerprint`](src/lib.rs)
  for the exact description and export bytes. The host must refresh its counts
  when external assets or runtime settings change. The fingerprint covers only
  those two text files.
