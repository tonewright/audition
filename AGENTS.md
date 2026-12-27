# Working on Audition

Audition checks native mods only. Never import Clef, Libretto, XXMI or any XXMI-related product, parser, adapter or feature, including through optional, transitive, build or test dependencies. Do not copy their implementation or add INI discovery. This applies to every crate, tool and example.

Review the resolved Cargo graph and enabled features on every dependency change. Run `python tools/dependencies.py` before building. Only explicitly reviewed native and general-purpose packages belong on the allowlist. Keep the optional XXMI functionality of Lexicon disabled.

Keep diagnostics in the Rust library. The CLI handles arguments, presentation and process status. No launcher or game dependency belongs in the core. Pass game and runtime facts as data. Mark missing evidence as incomplete. A new rule needs a failing example, a valid counterexample and explicit behavior when inputs are missing. Keep examples synthetic and free of private game assets.

Use descriptive branch names without a codex prefix. Omit attribution trailers and generated footers.
