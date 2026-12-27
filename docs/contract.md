# Contracts for the development preview

## Scope

Audition reads `overtone.mod.toml` format 98 and optional `.overtone/export.toml` version 35. Unsupported input versions produce a blocking finding. Each text input is limited to 16 MiB. Stave supplies syntax, schema, naming and control semantics. Audition checks the relationship between those files, asset metadata and supplied facts. The CLI reads a target only from an explicit argument.

| Code | Evidence and action |
| --- | --- |
| DESC001–004, FORMAT001 | Repair syntax, schema, field spelling, drape settings or use a checker matching the format. |
| ID001 | A launcher may assign the missing identity. Confirm that happened before activation. |
| CTRL001–002, REF001–004 | Check controls, named conditions, meshes and material references. Unused declarations are warnings. |
| PATH001, FILE001–002 | Check the path, missing file or empty file. Models are relative to the mod root. Direct part textures follow the mesh folder. A leading slash on a texture selects the mod root. Material texture files are mod-relative. |
| EXPORT001–005 | Unreadable records, malformed blocks, duplicate component numbers or mesh settings without matching exported meshes. Regenerate the export with the owning tool. |
| BUFFER001–003 | Check the stream's file, positive byte stride and any trailing padding. Uneven division is a warning. |
| BONE001–003 | Unknown selector, malformed explicit bone list, or explicit list shorter than a supplied minimum for that mesh and component. |
| PHYS001 | Resolved peak slots for one mesh exceed its runtime budget. Check group activation and expansion. |
| TARGET001 | The supplied target conflicts with the stated game or object. Find matching facts before interpreting compatibility. |

No automatic repairs. Shared folders can be valid. A zero effect mask can be deliberate. Neither by itself proves an error. File presence and size do not prove a valid texture, GLB or animation. The checker does not simulate rendering, inspect game memory, derive a skeleton, resolve all outfit members, detect controller-specific mask behavior, or predict frame cost. Target-specific tests use supplied evidence only. No game data ships here.

## JSON report schema 1

Use `schema` to choose a reader. `version` is the library version. `target` is a display label or null. `fingerprint` is null until both native records are readable. The result is sorted by file, byte position and diagnostic details. Skipped reasons are sorted and deduplicated.

- `status` is `failed` for any error, otherwise `incomplete` for any skipped check, otherwise `passed`.
- `findings[]` carries a stable code, severity, author-facing message and location. A suggested spelling and numeric counts are optional. Counts carry actual, limit and the direction of comparison.
- A location has a mod-relative file, zero-based half-open UTF-8 byte offsets, and one-based line and Unicode scalar column. A missing statement may point at the beginning of a file.
- `skipped[]` identifies the check and why evidence was unavailable. Always show these even if there are also failures. Do not branch on prose.

A breaking change to an existing field or diagnostic meaning requires a schema bump or a new code. Readers should tolerate additional fields.

## Target schema 1

See [the example](../examples/target.toml). The author or host chooses a trusted target. No target is auto-loaded from a mod. Game and object must match the declarations exactly. Missing identity prevents applying the supplied facts. Runtime labels should identify a specific build and configuration. Unrecognized configuration keys are rejected.

- `selectors` is optional. When supplied it must include **every** accepted spelling, including aliases, region names and side suffixes. Comparison is exact. Omit it if a complete set is unavailable.
- `meshes.<key>.minimum_bones` maps decimal component numbers to minimum lengths of explicit bone lists. Only use minima valid for this particular mapping. Implicit mappings cannot be judged by a list length.
- `spring_limit` is the effective per-mesh budget for a runtime with a single set. Omit it for runtimes whose scheduling cannot be described by a scalar.
- `resolved.spring_slots` maps every exported mesh key to its maximum simultaneous slot count, including descendants, repeated placements and added bones. These values must come from an authoritative host. A count of description names cannot substitute. Partial or stale evidence is skipped.
- `resolved.fingerprint` comes from `audition::fingerprint` or the report for the exact description and export bytes. The domain prefix is `audition:input:v1` followed by a zero byte. Feed each file in that order as a little-endian u64 length followed by its bytes into BLAKE3. Line endings matter. This detects changes to the text pair only. The host must invalidate evidence on other asset, game, solver or setting changes. A digest cannot establish that the producer's facts are true.

## Extending the checker

Keep parsing in Stave. Put cross-file rules in the library, consume host facts through typed inputs, and emit the same report for every caller. The disk adapter expects a stable directory during a check and rejects links and reparse points below its root. It does not isolate a concurrently changing directory. Launchers with concurrent edits should provide an immutable view through `Files`.

Before a public release, compare with native runtime decisions on representative, authorized mod folders. Include intentional exceptions, stale exports and multi-form examples. Measure false positives, missed failures, skipped checks and large-folder cost separately. Synthetic tests alone cannot establish gameplay compatibility.
