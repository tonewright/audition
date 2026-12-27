#![forbid(unsafe_code)]
//! Read-only checks for native Overtone mod folders. See [Checker] and [Files].
//! A report describes only supported checks. It cannot certify in-game rendering.

mod assets;
mod catalog;
mod description;
mod files;
pub use audition_native as native;
mod report;
mod target;

pub use files::Files;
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
    /// Inspect a stable local directory. Does not follow links within it.
    pub fn check(&self, root: impl AsRef<Path>) -> io::Result<Report> {
        self.check_files(&Disk::new(root.as_ref())?)
    }

    /// Allow a nested mod to refer to textures under an explicitly trusted library.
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
        let valid = export.as_deref().filter(|bytes| {
            let record = Source::new(EXPORT, bytes);
            inspect_export(&it, &src, &record, target, &mut assets, &mut out)
        });
        if valid.is_none() {
            assets.description(&it, &src, &catalog::Catalog::partial(&it), &mut out);
        }
        assets.emit(&mut out);
        if !it.bones.is_empty() && valid.is_none() {
            out.skip("spring_capacity", "A readable export is required.");
        }
        if it.outfit.is_some() {
            out.skip("outfit", "Members of an outfit are not inspected.");
        }
        description::check(&it, &src, valid, target, &mut out);
        Ok(out.finish())
    }
}

/// Digest of the exact UTF-8 bytes of the description and export, in that order.
/// Does not identify external game data or binary assets.
pub fn fingerprint(description: &str, export: &str) -> String {
    let mut hash = blake3::Hasher::new();
    hash.update(b"audition:input:v1\0");
    for text in [description, export] {
        hash.update(&(text.len() as u64).to_le_bytes())
            .update(text.as_bytes());
    }
    hash.finalize().to_string()
}

fn inspect_export(
    it: &Intent<'_>,
    input: &Source<'_>,
    src: &Source<'_>,
    target: Option<&Target>,
    assets: &mut Assets<'_>,
    out: &mut Output,
) -> bool {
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
            return false;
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
        return false;
    }
    if ex.meshes.is_empty() && !it.meshes.is_empty() {
        out.add(
            src.beginning(),
            "EXPORT004",
            Severity::Error,
            "No exported meshes for the declared mesh settings.",
        );
    }
    let catalog = catalog::Catalog::read(it, &ex, t);
    assets.description(it, input, &catalog, out);
    catalog.check(it, input, out);
    for mesh in &it.meshes {
        let name = it.key(mesh.table);
        if !ex.meshes.iter().any(|m| t.key(m.table) == name) && !ex.meshes.is_empty() {
            out.add(
                input.at(it.tree.key_span(mesh.table)),
                "EXPORT005",
                Severity::Error,
                format!("Mesh {name:?} is absent from the export."),
            );
        }
    }
    out.fingerprint = Some(fingerprint(it.tree.source(), src.text));
    assets.buffers(&ex, t, src, out);
    target::palettes(&ex, t, src, target, out);
    if !it.bones.is_empty() {
        target::springs(&ex, t, src, target, out);
    }
    true
}
