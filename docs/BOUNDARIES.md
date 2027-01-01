# Crate boundaries

A tool that has already resolved a mod can call the same checks as a tool that
starts from a folder. Each rule has one implementation.

| Owner | Input | Responsibility |
| --- | --- | --- |
| [Stave](https://github.com/tonewright/stave) | Description and export text | Syntax, typed records, names, controls, conditions and source spans |
| [audition-native](../crates/native/src/lib.rs) | Typed records and resolved values | Reference binding, appearance, card metadata, decoded checks, switch behavior, draw reachability and runtime diagnostics |
| [audition](../src/lib.rs) | Files, optional target and runtime facts | Collect inventories and resolve paths, gather evidence, apply checks and group findings |
| [audition-cli](../cli/src/main.rs) | Command line | Select inputs, render a report and set exit status |
| Host | Game data and runtime state | Supply game lookups, compiler results, layouts, capacity and resolved output functions |

## Format compatibility

Audition takes the description version from `stave_schema::FORMAT` and reads
exports with `stave_records::File::read_located` and `Kind::Export`. Stave defines which
headers its readers accept. Its stream and draw views retain the source nodes of
malformed fields and the original draw order. Audition uses those fields for
source inheritance, layer ownership and capacity checks. The catalog and geometry checks
reuse decoded ranges through `Component::projected_runs` and `Run::range_field`.

[Export evidence](../crates/native/src/export.rs) checks decimal bone slots once
and distinguishes explicit lists, implicit mappings and malformed lists.
[Target checks](../src/target.rs) compare explicit counts with host minima and
report component numbers within each mesh. Audition reports checks that lack evidence.
Hosts handle migrations before validation.

The [format tests](../tests/native/formats.rs) compare the
[documented headers](../README.md#formats) with the pinned Stave revision and
exercise the checker at the version boundaries. The [report schema](../API.md#report-schema-1)
is versioned independently of the files it describes.

## Adding a check

Start with the evidence the rule needs. If a host can already supply it, expose
a function in `audition-native`. Pass the smallest useful typed value. For example,
`file_problem` accepts a byte length and an optional vertex layout. It can detect
an empty file even when the layout is unknown.

Use `native::runtime::Locations` once per review to resolve its findings against
the matching description. It indexes typed use sites for the requested diagnostics.

Resolve the input once in the library. Attach the finding to the source statement,
give it a stable code and record any missing evidence. The CLI consumes the report
without rechecking the mod. An embedding host can use the typed result with its
own source map and wording.

Use the binding that produced the finding. For example, `references::pieces`
returns the target of each wear assignment. A host uses that result when a
part and a piece share a name. The folder checker and a host both pass
the declared materials and available export inventory to
[materials](../crates/native/src/materials.rs). Missing evidence is distinct
from an inventory known to be empty.

Read resource declarations once with [Inventory](../crates/native/src/resources.rs).
Resolve each render before binding passes. Record its outputs only after the
host accepts the entire operation. The host supplies format support and resource
allocation. [Shader rows](../crates/native/src/shader.rs) compare decoded values
under resolved conditions. [Selectors](../crates/native/src/placement.rs) accept
exported components or the host's active draw runs.

Keep game tables and asset contents outside the rules. A host that needs to check
an unsaved edit supplies a coherent snapshot through `Files`. A host that already
has a resolved draw plan supplies values directly to the shared functions.
