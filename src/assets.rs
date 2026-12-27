use crate::{
    Files, Location,
    Severity::{Error, Warning},
    files::resolve,
    report::{Output, Source},
};
use stave_doc::Tree;
use stave_intent::Intent;
use stave_records::Export;
use std::collections::BTreeMap;

pub(crate) struct Assets<'a> {
    files: &'a dyn Files,
    sizes: BTreeMap<String, Result<u64, std::io::Error>>,
}
impl<'a> Assets<'a> {
    pub fn new(files: &'a dyn Files) -> Self {
        Self {
            files,
            sizes: BTreeMap::new(),
        }
    }

    fn inspect(&mut self, base: &str, name: &str, at: Location, out: &mut Output) -> Option<u64> {
        let Some(path) = resolve(base, name) else {
            out.add(
                at,
                "PATH001",
                Error,
                format!("Use a portable path inside the mod for {name:?} (base {base:?})."),
            );
            return None;
        };
        match self
            .sizes
            .entry(path.clone())
            .or_insert_with(|| self.files.size(&path))
        {
            Ok(0) => {
                out.add(at, "FILE002", Error, format!("File {path:?} is empty."));
            }
            Ok(size) => return Some(*size),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                out.add(at, "FILE001", Error, format!("Missing file {path:?}."));
            }
            Err(e) => out.skip("file", format!("Cannot inspect {path:?} ({e}).")),
        }
        None
    }

    pub fn description(&mut self, it: &Intent<'_>, src: &Source<'_>, out: &mut Output) {
        let t = &it.tree;
        for mesh in &it.meshes {
            if let Some(id) = mesh.model
                && let Some(file) = it.string(id)
            {
                if let Err(why) = contained::plain(&file) {
                    out.add(
                        src.at(t.span(id)),
                        "PATH001",
                        Error,
                        format!("Invalid model path {file:?} ({why})."),
                    );
                } else {
                    self.inspect("", &file, src.at(t.span(id)), out);
                }
            }
            if let Some(id) = mesh.folder
                && let Some(folder) = it.string(id)
                && resolve(&folder, "probe").is_none()
            {
                out.add(
                    src.at(t.span(id)),
                    "PATH001",
                    Error,
                    format!("Mesh folder {folder:?} must be inside the mod."),
                );
            }
        }
        for part in &it.components {
            let mesh = match part.mesh {
                Some(id) => it
                    .string(id)
                    .and_then(|name| it.meshes.iter().find(|m| it.key(m.table) == name)),
                None if it.meshes.len() == 1 => it.meshes.first(),
                _ => None,
            };
            let folder = mesh.and_then(|m| m.folder).and_then(|v| it.string(v));
            let base = folder.as_deref().or_else(|| {
                (it.folders.is_none() && it.meshes.iter().all(|m| m.folder.is_none())).then_some("")
            });
            for &id in &part.roles {
                self.texture(it, id, base, src, out);
            }
        }
        for mat in &it.materials {
            for &id in &mat.roles {
                self.texture(it, id, Some(""), src, out)
            }
        }
    }

    fn texture(
        &mut self,
        it: &Intent<'_>,
        id: stave_doc::Id,
        base: Option<&str>,
        src: &Source<'_>,
        out: &mut Output,
    ) {
        let Some(name) = it.string(id) else {
            out.skip("texture", "Only direct texture strings are checked.");
            return;
        };
        if matches!(name.as_ref(), "game" | "neutral") {
            return;
        }
        if name.starts_with('#')
            && (name.len() == 7 || name.len() == 9)
            && name.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        {
            return;
        }
        if name.starts_with('!') || !name.contains(['/', '\\', '.']) {
            out.skip(
                "texture",
                format!("Cannot resolve indirect texture {name:?}."),
            );
            return;
        }
        let (base, file) = match name.strip_prefix('/') {
            Some(file) => ("", file),
            None => match base {
                Some(folder) => (folder, name.as_ref()),
                None => {
                    out.skip("texture", format!("Ambiguous mesh folder for {name:?}."));
                    return;
                }
            },
        };
        self.inspect(base, file, src.at(it.tree.span(id)), out);
    }

    pub fn buffers(&mut self, ex: &Export, t: &Tree<'_>, src: &Source<'_>, out: &mut Output) {
        for mesh in &ex.meshes {
            for table in mesh.buffers.into_iter().chain(mesh.sources.iter().copied()) {
                for (key, stream) in t.entries(table) {
                    let Some((id, file)) = t
                        .get(stream, "file")
                        .and_then(|id| t.string(id).map(|name| (id, name)))
                    else {
                        out.add(
                            src.at(t.key_span(stream)),
                            "BUFFER001",
                            Error,
                            format!("Expected a file name for stream {key:?}."),
                        );
                        continue;
                    };
                    let at = src.at(t.span(id));
                    let size = self.inspect("", &file, at.clone(), out);
                    let Some(stride) = t
                        .get(stream, "stride")
                        .and_then(|id| t.integer(id))
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|&n| n > 0)
                    else {
                        out.add(
                            src.at(t.key_span(stream)),
                            "BUFFER002",
                            Error,
                            format!("Expected a positive stride for stream {key:?}."),
                        );
                        continue;
                    };
                    if let Some(size) = size
                        && size % u64::from(stride) != 0
                    {
                        let message = format!(
                            "Stream {key:?} has {size} bytes. Check padding for {stride}-byte records."
                        );
                        out.add(at, "BUFFER003", Warning, message);
                    }
                }
            }
        }
    }
}
