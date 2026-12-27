use crate::{
    Files, Location,
    Severity::{Error, Warning},
    catalog::Catalog,
    files::resolve,
    native,
    report::{Output, Source},
};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::Export;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Entry {
    size: Option<u64>,
    problem: Option<native::FileProblem>,
    sites: Vec<Location>,
}

enum Use {
    Texture,
    Buffer,
    Model { deferred: bool },
}

pub(crate) struct Assets<'a> {
    files: &'a dyn Files,
    entries: BTreeMap<(bool, String), Entry>,
}
impl<'a> Assets<'a> {
    pub fn new(files: &'a dyn Files) -> Self {
        Self {
            files,
            entries: BTreeMap::new(),
        }
    }

    fn inspect(
        &mut self,
        base: &str,
        name: &str,
        usage: Use,
        at: Location,
        out: &mut Output,
    ) -> Option<u64> {
        let local = resolve(base, name).map(|p| (false, p));
        let shared = || {
            if matches!(usage, Use::Model { .. }) || base.starts_with(['/', '\\']) {
                return None;
            }
            let prefix = self.files.library_prefix()?;
            resolve(&format!("{prefix}/{base}"), name).map(|p| (true, p))
        };
        let Some((library, path)) = local.or_else(shared) else {
            out.add(
                at,
                "PATH001",
                Error,
                format!("Path {name:?} from {base:?} must stay within the authorized root."),
            );
            return None;
        };
        let entry = self
            .entries
            .entry((library, path))
            .or_insert_with_key(|(_, path)| {
                let result = if library {
                    self.files.library_size(path)
                } else {
                    self.files.size(path)
                };
                let size = match result {
                    Ok(size) => Some(size),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => {
                        out.skip("file", format!("Cannot inspect {path:?} ({e})."));
                        return Entry::default();
                    }
                };
                Entry {
                    size,
                    problem: native::file_problem(size, None),
                    sites: Vec::new(),
                }
            });
        if entry.problem.is_some()
            && !(entry.size.is_none() && matches!(usage, Use::Model { deferred: true }))
        {
            entry.sites.push(at);
        }
        entry.size
    }

    pub fn emit(self, out: &mut Output) {
        for ((shared, path), mut e) in self.entries {
            if e.sites.is_empty() {
                continue;
            }
            e.sites.sort_unstable();
            e.sites.dedup();
            let mut sites = e.sites.into_iter();
            let (code, why) = if e.size == Some(0) {
                ("FILE002", format!("File {path:?} is empty."))
            } else {
                ("FILE001", format!("Missing file {path:?}."))
            };
            let finding = out.add(sites.next().unwrap(), code, Error, why);
            finding.path = Some(path);
            finding.library_relative = shared;
            finding.related = sites.collect();
        }
    }

    pub fn description(
        &mut self,
        it: &Intent<'_>,
        src: &Source<'_>,
        catalog: &Catalog,
        out: &mut Output,
    ) {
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
                    let deferred = catalog.deferred(it.key(mesh.table), &file);
                    self.inspect("", &file, Use::Model { deferred }, src.at(t.span(id)), out);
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
        let mut pictures = BTreeSet::new();
        for r in &it.renders {
            if let Some(id) = r.into {
                pictures.extend(t.string(id));
                pictures.extend(t.children(id).filter_map(|v| t.string(v)));
            }
        }
        let mut texture = |id: Id, base: Option<&str>| {
            let Some(name) = it.string(id) else {
                out.skip("texture", "Only direct texture strings are checked.");
                return;
            };
            if matches!(name.as_ref(), "game" | "neutral") || pictures.contains(name.as_ref()) {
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
            self.inspect(base, file, Use::Texture, src.at(t.span(id)), out);
        };
        for part in &it.components {
            let folder = catalog.folder(it.key(part.table));
            for &id in &part.roles {
                texture(id, folder)
            }
        }
        for mat in &it.materials {
            for &id in &mat.roles {
                texture(id, Some(""))
            }
        }
        for wear in it.wears().filter(|&id| t.is_table(id)) {
            let folder = catalog.folder(it.key(wear));
            for (key, id) in t.entries(wear) {
                if texture_words::TextureWord::of_key(key).is_some() {
                    texture(id, folder)
                }
            }
        }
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
                    let size = self.inspect("", &file, Use::Buffer, at.clone(), out);
                    let width = t
                        .get(stream, "format")
                        .and_then(|id| t.string(id))
                        .filter(|_| key == "index")
                        .and_then(|f| native::index_width(&f));
                    let stride = t
                        .get(stream, "stride")
                        .and_then(|id| t.integer(id))
                        .and_then(|n| u32::try_from(n).ok());
                    let stride = match (width, stride) {
                        (Some(w), Some(_)) => w,
                        (_, Some(s)) if s > 0 => s,
                        _ => {
                            out.add(
                                src.at(t.key_span(stream)),
                                "BUFFER002",
                                Error,
                                format!("Expected a positive stride for stream {key:?}."),
                            );
                            continue;
                        }
                    };
                    if let Some(size) = size
                        && size % u64::from(stride) != 0
                    {
                        if width.is_some() {
                            out.add(at,"BUFFER004",Error,format!("Index file {file:?} has {size} bytes, incompatible with {stride}-byte indices."));
                        } else {
                            out.add(at,"BUFFER003",Warning,format!("Stream {key:?} has {size} bytes. Check padding for {stride}-byte records."));
                        }
                    }
                }
            }
            for &pass in &mesh.passes {
                let Some(reads) = t.get(pass, "reads") else {
                    continue;
                };
                if t.shape(reads) != Shape::Table {
                    out.skip("pass", "Expected named pass reads.");
                    continue;
                }
                for (_, read) in t.entries(reads) {
                    if let Some(id) = t.get(read, "file") {
                        if let Some(name) = t.string(id) {
                            self.inspect("", &name, Use::Buffer, src.at(t.span(id)), out);
                        } else {
                            out.add(
                                src.at(t.span(id)),
                                "BUFFER001",
                                Error,
                                "Expected a file name for the pass input.",
                            );
                        }
                    }
                }
            }
        }
    }
}
