# Checking a native mod

See [supported formats](../README.md#formats) for the description and export
headers. Both files use UTF-8 and have a limit of 16 MiB each. A host that
migrates older descriptions can pass the resulting snapshot through
`Checker::check_files`.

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
| Shaders | Stage selection, typed and structured inputs, the scene as an input, parameter sources and conflicting conditional rows |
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
refer to one slot. Within a single material, pass or render, `ROWS002`
points to two spellings of a destination that assign different values in an
overlapping state. Equal assignments, disjoint conditions and overrides in
a child material are valid.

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
vertices needs a whole part and its own material. Finishes and tears can span
several. Without the component inventory, target resolution is incomplete.
`FINISH001` and `TEAR001` can still identify an undeclared slider or invalid
tear geometry.

Only a layer drawn `after = "scene"` can wear a material that reads the lit
scene. It writes no depth, and a layer drawn beside its part needs a material of
its own. `LAYER001` also names a part, piece, rule, choice or exported run that
wears such a material. The material's `like` parents count. Exported runs need
the component inventory. Every other case is checked from the description alone.

## Draw ranges

Runs and layers use `at = [first, count]` in indices. Both values must fit an
unsigned 32-bit integer. An omitted list is valid. Each listed draw needs a
range, including the first and last rows of a mixed list. A missing or malformed
range produces `RANGE001`. A malformed layer list or a missing, blank or
non-string layer name produces `LAYER002`. An unclaimed layer draw produces
`LAYER001` at its name in the export. Entry numbers start at one within each
`layers` array, so repeated names on the same line remain distinguishable.

A zero count draws nothing. A nonempty draw without an effective index buffer
produces `BUFFER006`. Otherwise `first + count` must fit the selected buffer.
`RANGE002` shows the requested range and the available count.
An index file with a partial element produces `BUFFER004`.

A named source can override the mesh index buffer. Omitting its index
declaration inherits the mesh buffer. A missing override file remains a
missing file. A replacement range describes the game mesh and does not
limit the mod's draw. An unknown source name produces `SOURCE001`.

A stream needs a file name (`BUFFER001`) and a stride (`BUFFER002`).
An empty path produces `PATH001`. A typed index stream may declare zero stride.
Audition uses the width of `R16_UINT` or `R32_UINT` for alignment and bounds.
When this width is unknown, the draw check is incomplete. A declared triangle
stride cannot establish the index width. `BUFFER003` warns of possible padding
in other streams. `BUFFER005` reports a vertex file of the wrong length.

The folder reader uses physical file sizes. A buffer with a container trailer
requires a host that supplies the usable byte count for accurate bounds.

## Files

A model can be built on demand when the export names the same GLB on the same
mesh, carries a 32-digit hexadecimal model digest and lists position and index
buffers without a saved model stamp or save digest. A valid 32-digit hexadecimal
`model_glb` key identifies what generated a model. It can remain after the file
is removed. Audition still checks the buffers. Without a digest, an otherwise matching absent source model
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
