# Checking a native mod

Audition reads `overtone.mod.toml` format 98 and `.overtone/export.toml` version 35.
Both are UTF-8 files with a limit of 16 MiB each. A host that migrates older
descriptions can pass the resulting snapshot through `Checker::check_files`.

## Coverage

A check can find a compatibility problem, suggest an authoring improvement or
explain which evidence is missing. Keep skipped checks visible even when the
same report contains errors.

| Subject | What Audition checks |
| --- | --- |
| Description | Syntax, version, required fields, spelling, controls, conditions and mod identity |
| Export | Record structure, mesh and material references, piece names, visibility, wear targets and driven shapes |
| Parts | Mesh selection, replacement ownership and conflicts between underlayers and exported meshes |
| Materials | Built-in names, missing references, inheritance cycles and unused declarations |
| Render and compute | Texture dimensions, buffer rows, formats, pass groups, render modes, output names and missing or conflicting writers |
| Shaders | Stage selection, typed inputs, parameter sources and conflicting conditional rows |
| Effects | Layer, finish and tear selectors, finish sliders, tear dimensions and scatter settings |
| Appearance | Opacity, gradients, outlines, shadows, color spaces and card metadata |
| Files | Declared buffers, sources, textures, wear assignments, pass inputs, resource initializers, remaps and shape data |
| Layout | Stride, position length when the vertex count is known and alignment of typed 16-bit and 32-bit unsigned indices |
| Target | Figure and form names, bone selectors, explicit palette lengths and resolved spring capacity |

A missing, blank or non-string mod ID produces the warning `ID001` even
when the export is unavailable. The warning points to the value or to the
start of the file if the key is absent. A non-string ID also fails schema
validation. Assign a unique ID before activation. Audition checks one mod
at a time and cannot establish uniqueness across a library.

A material counts as used if the mod or export wears it, directly or through a
chain of materials. An unused child cannot keep its parent in use. When a
part and a piece share a name, a wear assignment targets the part. Audition
reports the ambiguity. If component records are missing, Audition can still
check an explicit mesh name, but cannot infer every replacement.

A render binds named textures. A pass may also bind buffers. Audition reports
invalid declarations as `RESOURCE001`, unwritten resources as `RESOURCE002` and
invalid output bindings as `OUTPUT001`. A partial output list cannot claim a writer.
`PASS001` and `RENDER001` identify invalid pass or render settings.

`SHADER001` identifies a stage mismatch and `PARAM001` an invalid parameter source.
`INPUT001` covers the input type, register, stage and part binding. `REGISTER001`
covers invalid parameter names and `unknown` entries. A render cannot mark a
stated register as unknown. Equivalent spellings such as `ps-t050` and `PS-T50`
refer to one slot.

`ROWS001` requires two different values whose conditions can hold at the same time.
A missing condition cannot hide a conflict between two other rows. A bare picture
name and a file path are distinct values. Invalid rows prevent binding the register.
A compute constant buffer accepts `false` or a game pixel constant buffer.
A named compute texture input must identify a persistent buffer used by an
exported pass on the selected mesh. A bare sheet name must match a successful
render output, or Audition reports `TEXTURE002`. A host can supply resolved
inputs, supported target formats and allocation results.

`ON001` identifies a missing or ambiguous target. A layer selector must resolve
to one visible part or piece. A run needs a pair of unsigned indices, a known
source if specified, and compatible option and piece conditions. Removed
components do not count. `LAYER001`
covers geometry, material sharing and blend conflicts. A layer that generates
vertices needs a whole part and its own material. Finishes and tears can span several. Without the component
inventory, target resolution is incomplete. `FINISH001` and `TEAR001` can still
identify an undeclared slider or invalid tear geometry.

A model can be built on demand when the export names the same GLB on the same
mesh, carries a 32-digit hexadecimal model digest and lists position and index
buffers without a stored model stamp or embedded model. Audition still checks
those buffers. Without a digest, an otherwise matching absent source model
produces `MODEL001` and incomplete coverage. An absent required file produces
`FILE001`. An empty file produces `FILE002`.

Shader sources, replacement files and shader input files use the same metadata
cache. A named game shader may omit its files. If supplied, its vertex and pixel
containers and material constants must come together. Its textures are checked
individually. Render files and compute shader sources must stay inside the mod. Material
files and pass inputs may use the host's authorized library root. A missing shader
source can use an exported stage key when `Files::compiled_shader` confirms that
stage. Hosts with a resolved plan can supply the paths and stages directly to
`native::decoded::Bindings`. A key alone leaves the check incomplete. Without a usable source or
compiled stage, a confirmed absence produces `FILE001`.

Checks use metadata. They do not decode binary payloads, execute shaders, resolve
outfit members or predict which choices draw the same result in game.

## Runtime snapshots

By default, a folder check covers portable rules and any supplied target.
To include resolved behavior, pass a trusted JSON snapshot with `--facts` or
give `Checker::with_facts` an [Evidence](../crates/native/src/runtime.rs) value.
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

A [plan](../crates/native/src/plan.rs) lists complete switch positions, including
secondary assignments. Supply output functions for every relevant channel.
Call `Plan::sample` with the host’s resolved draws and sheets before serialization.
A pair requires equal draws and sheets, including opacity, and equivalent
outputs for passes, layers and other channels outside the sample. Two
branches may issue the same draw. Unknown variable domains cannot prove that a draw is dead.

Hosts with a native reader can use [decoded::Check](../crates/native/src/decoded/check.rs)
directly. Its constructor checks identity on a supported description. If the
export fails before you can construct a check, call `decoded::identity` on
the description and include its result alongside the read failure.
The in-process adapter also consumes host-specific compiler, object,
face, outfit and merge data. These checks require the host and are outside
the four replay sections.

## Asset access

`Checker::check` confines paths to the mod. A part texture starts in its mesh
folder. A leading slash on a texture starts at the mod root. When the description
omits the folder, the most specific declared folder containing the position
buffer wins. An unresolved owner can leave the texture check incomplete.

`Checker::check_in` and `--library-root` allow relative asset references to
siblings inside an explicitly chosen ancestor. Model paths remain local.
The disk reader rejects links and reparse points below the selected roots.
It expects a stable tree during the check.

For unsaved edits or concurrent updates, implement [`Files`](../src/files.rs)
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
- Each entry in `skipped` has a `check` and a `reason`.

Readers should accept additional fields. Changing the meaning of an existing
field or diagnostic requires a new schema version or diagnostic code.

## Target schema 1

Pass a trusted [target file](../examples/target.toml) with `--target`.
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
- `resolved.fingerprint` must match [`audition::fingerprint`](../src/lib.rs)
  for the exact description and export bytes. The host must refresh its counts
  when external assets or runtime settings change. The fingerprint covers only
  those two text files.
