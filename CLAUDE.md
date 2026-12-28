# Working in Audition

Audition tells a mod author what failed, where to look and which checks still
need evidence. Its CLI and embedding API give the same answer for the same inputs.

## Start with the subject

1. Inspect the working tree. Preserve changes made by others.
2. Follow [DECISIONS.md](DECISIONS.md) to the current contract and the owner of the rule.
3. Find the existing implementation and its tests before adding code.

## Keep one owner

- [Stave](https://github.com/tonewright/stave) reads the native format. Use its
  typed records, source spans and control diagnostics. Keep parsing fixes upstream.
- Put rules that work on decoded values in `crates/native`. A host can supply
  evidence directly. Keep disk access, target validation and reporting in `src`.
  Only arguments, presentation and process status belong in `cli`.
- Never import XXMI, Clef, Libretto or any related product, adapter or feature.
  This includes optional, transitive, development, build and test dependencies.
  Do not copy their code or add INI discovery. Review the resolved graph and
  enabled features before accepting a dependency. Keep the shared crate independent
  of keyboard implementations.
- Checks are read-only. Report missing evidence explicitly. Never infer a runtime
  limit from a declaration count or treat an I/O failure as proof of absence.

## Make the change

- Keep obvious numbers inline. Flag a numeric literal only when its meaning or rationale is unclear.
  Use a named constant for a domain rule, limit or shared value. For a one-off value whose purpose
  is clear but whose reason is subtle, add a short comment explaining why.
- Keep each module about one subject. Split files before 500 lines. Prefer a
  typed input and a small function over a new framework or a second traversal.
- Pin a failure, a valid counterexample and the missing-input case where applicable.
  Count lookups in tests. Measure elapsed time separately on equivalent inputs.
- Keep diagnostics deterministic and actionable. Preserve every relevant location
  when several statements name the same problem.
- Use only small synthetic examples. Keep local paths, private data, captures and
  comparison reports out of the repository, including test output and docs.
- Update the owning document in place. Give a new decision its own index entry
  only when it changes an enduring boundary or contract.

## Verify and submit

Run `python tools/dependencies.py` before building. Follow the remaining
[contributor checks](CONTRIBUTING.md#checks). Review the full diff, including the
lockfile. Use descriptive branch names such as `fix/asset-resolution` and omit
attribution trailers and generated footers.
