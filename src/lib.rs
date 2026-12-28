#![forbid(unsafe_code)]
//! Read-only checks for native Overtone mod folders. See [Checker] and [Files].
//! A report describes only supported checks. It cannot certify in-game rendering.

mod assets;
mod catalog;
mod description;
mod files;
pub use audition_native as native;
mod report;
mod runtime;
pub use native::runtime::Evidence;
mod target;

pub use files::Files;
pub use stave_condition::figure::FormNames;

/// Names resolved by the host for one snapshot, including any historical form keys.
pub struct Figures {
    pub names: Vec<String>,
    pub forms: Vec<FormNames>,
}
pub use report::{
    Category, Constraint, Counts, Finding, Location, Report, Severity, Skipped, Status,
};
pub use target::{Form, MeshFacts, Resolved, Target};

use assets::Assets;
use files::{Disk, MAX_TEXT};
use report::{Output, Source};
use stave_intent::Intent;
use stave_records::{File, Kind};
use std::{io, path::Path};

pub const DESCRIPTION: &str = "overtone.mod.toml";
pub const EXPORT: &str = ".overtone/export.toml";

/// Configuration can be reused across snapshots and threads.
#[derive(Default)]
pub struct Checker {
    target: Option<Target>,
    facts: Option<Evidence>,
}
impl Checker {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_target(mut self, target: Target) -> Result<Self, String> {
        target.validate()?;
        self.target = Some(target);
        Ok(self)
    }
    /// Replay one host snapshot. Review checks both input records before using it.
    pub fn with_facts(mut self, facts: Evidence) -> Result<Self, String> {
        facts.validate()?;
        self.facts = Some(facts);
        Ok(self)
    }
    /// Inspect a stable local directory. Does not follow links within it.
    pub fn check(&self, root: impl AsRef<Path>) -> io::Result<Report> {
        self.check_files(&Disk::new(root.as_ref())?)
    }

    /// Allow a nested mod to refer to assets under an explicitly trusted library.
    pub fn check_in(
        &self,
        root: impl AsRef<Path>,
        library: impl AsRef<Path>,
    ) -> io::Result<Report> {
        self.check_files(&Disk::new(root.as_ref())?.within(library.as_ref())?)
    }

    /// Check a launcher-provided snapshot. Failed description reads are operational errors.
    /// Missing optional inputs are reflected in coverage.
    pub fn check_files(&self, files: &dyn Files) -> io::Result<Report> {
        let text = files.text(DESCRIPTION)?;
        if text.len() > MAX_TEXT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "description exceeds 16 MiB",
            ));
        }
        let mut out = Output::default();
        let src = Source::new(DESCRIPTION, &text);
        let it = Intent::read(&text);
        if !it.tree.faults().is_empty() {
            for fault in it.tree.faults() {
                out.add(
                    src.at(fault.span),
                    "DESC001",
                    Severity::Error,
                    format!("Invalid description syntax ({:?}).", fault.kind),
                );
            }
            out.skip(
                "dependent",
                "Fix the description syntax before checking references or compatibility.",
            );
            return Ok(out.finish());
        }
        if it.format.and_then(|id| it.tree.integer(id)) != Some(stave_schema::FORMAT.into()) {
            out.add(
                it.format
                    .map_or_else(|| src.beginning(), |id| src.at(it.tree.span(id))),
                "FORMAT001",
                Severity::Error,
                format!(
                    "This checker requires description format {}.",
                    stave_schema::FORMAT
                ),
            );
            out.skip("dependent", "Unsupported or missing format.");
            return Ok(out.finish());
        }
        let target = self
            .target
            .as_ref()
            .filter(|t| t.matches(&it, &src, &mut out));
        if let Some(t) = target {
            out.target = Some(format!("{} / {} / {}", t.game, t.object, t.runtime))
        }
        let mut assets = Assets::new(files);

        target::selectors(&it, &src, target, &mut out);
        let export = match files.text(EXPORT) {
            Ok(bytes) if bytes.len() <= MAX_TEXT => Some(bytes),
            Ok(_) => {
                out.skip("export", "Export exceeds 16 MiB.");
                None
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if it.outfit.is_none() {
                    out.skip(
                        "export",
                        "No .overtone/export.toml. Export-dependent checks unavailable.",
                    );
                }
                None
            }
            Err(e) => {
                out.skip("export", format!("Cannot read export ({e})."));
                None
            }
        };
        let record = export.as_deref().map(|text| Source::new(EXPORT, text));
        let valid = record
            .as_ref()
            .and_then(|src| read_export(src, &mut out).map(|pair| (src, pair)));
        let description::Checked {
            active,
            mut bindings,
            visibility,
        } = description::check(
            &it,
            &src,
            valid.as_ref().map(|(record, _)| record.text),
            target,
            files,
            &mut out,
        );
        let available = valid.is_some();
        if let Some((record, (file, ex))) = valid {
            let t = file.tree();
            let catalog = catalog::Catalog::read(
                &it,
                &ex,
                t,
                &active,
                (&mut bindings, &visibility.index()),
                record,
                &mut out,
            );
            assets.bindings(&it, &src, &bindings, Some((&ex, t)), &mut out);
            assets.description(&it, &src, &catalog, &bindings.drawn, &mut out);
            catalog.check(&it, &active, &src, &mut out);
            out.fingerprint = Some(fingerprint(it.tree.source(), record.text));
            assets.buffers(&ex, t, record, &mut out);
            target::palettes(&ex, t, record, target, &mut out);
            if !it.bones.is_empty() {
                target::springs(&ex, t, record, target, &mut out);
            }
        } else {
            assets.bindings(&it, &src, &bindings, None, &mut out);
            if !bindings.parts.is_empty() {
                out.skip(
                    "input_parts",
                    "No component inventory to resolve shader inputs.",
                );
            }
            catalog::partial_references(&it, &active, &src, &mut out);
            assets.description(
                &it,
                &src,
                &catalog::Catalog::partial(&it),
                &bindings.drawn,
                &mut out,
            );
        }
        assets.emit(&mut out);
        if !it.bones.is_empty() && !available {
            out.skip("spring_capacity", "A readable export is required.");
        }
        if it.outfit.is_some() {
            out.skip("outfit", "Members of an outfit are not inspected.");
        }
        if let Some(facts) = &self.facts {
            if target.is_some_and(|t| t.runtime != facts.runtime) {
                out.skip(
                    "runtime",
                    "The target and snapshot name different runtime builds.",
                );
            } else {
                runtime::check(facts, &it, &src, &mut out);
            }
        }
        Ok(out.finish())
    }
}

pub use native::fingerprint;

fn read_export<'a>(
    src: &Source<'a>,
    out: &mut Output,
) -> Option<(File<'a>, stave_records::Export)> {
    let file = match File::read(Kind::Export, src.text) {
        Ok(file) => file,
        Err(e) => {
            let at = match e {
                stave_records::Error::Syntax(f) => src.at(f.span),
                _ => src.beginning(),
            };
            out.add(
                at,
                "EXPORT001",
                Severity::Error,
                format!("Cannot read this export ({e:?})."),
            );
            out.skip("export", "Invalid or unsupported export.");
            return None;
        }
    };
    let t = file.tree();
    let ex = file.export().expect("checked export kind");
    if !ex.unread.is_empty() {
        for id in ex.unread {
            out.add(
                src.at(t.key_span(id)),
                "EXPORT002",
                Severity::Error,
                format!("Unrecognized or malformed export entry {:?}.", t.key(id)),
            );
        }
        out.skip("export", "Cannot rely on a partial export.");
        return None;
    }
    Some((file, ex))
}
