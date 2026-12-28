use crate::{
    Files, Location,
    Severity::{Error, Warning},
    catalog::{Catalog, Model},
    files::resolve,
    native,
    report::{Output, Source},
};
use native::shader::{Fallback, fallback};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::Export;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Entry {
    size: Option<u64>,
    problem: Option<native::FileProblem>,
    sites: Vec<Location>,
    pending_shader: Option<String>,
}

enum Use<'a> {
    Texture,
    Shader(&'a mut dyn FnMut() -> Option<bool>),
    Buffer,
    Model(Model),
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
        usage: Use<'_>,
        at: impl Fn() -> Location,
        out: &mut Output,
    ) -> Option<u64> {
        let local = resolve(base, name).map(|p| (false, p));
        let shared = || {
            if matches!(usage, Use::Model(_)) || base.starts_with(['/', '\\']) {
                return None;
            }
            let prefix = self.files.library_prefix()?;
            resolve(&format!("{prefix}/{base}"), name).map(|p| (true, p))
        };
        let Some((library, path)) = local.or_else(shared) else {
            out.add(
                at(),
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
                    ..Entry::default()
                }
            });
        match (entry.problem, usage) {
            (Some(native::FileProblem::Missing), Use::Shader(compiled)) => {
                match fallback(name, [compiled()]) {
                    Fallback::Available => {}
                    Fallback::Missing => entry.sites.push(at()),
                    Fallback::Unknown(why) => entry.pending_shader = Some(why),
                }
            }
            (Some(native::FileProblem::Missing), Use::Model(Model::Deferred)) => {}
            (Some(native::FileProblem::Missing), Use::Model(Model::Unverified)) => {
                out.advise(
                    at(),
                    "MODEL001",
                    format!("Source model {name:?} is absent. Check the original before editing."),
                );
                out.skip(
                    "model",
                    format!("No evidence that {name:?} can be regenerated."),
                );
            }
            (Some(_), _) => entry.sites.push(at()),
            _ => {}
        }
        entry.size
    }

    pub fn emit(self, out: &mut Output) {
        for ((shared, path), mut e) in self.entries {
            if e.sites.is_empty() {
                if let Some(why) = e.pending_shader {
                    out.skip("shader", why);
                }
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

    pub fn bindings(
        &mut self,
        it: &Intent<'_>,
        src: &Source<'_>,
        refs: &native::shader::References,
        export: Option<(&Export, &Tree<'_>)>,
        out: &mut Output,
    ) {
        if refs.files.is_empty() {
            return;
        }
        let mut compiled = BTreeMap::new();
        if let Some((ex, t)) = export {
            for &table in &ex.shaders {
                let Some(path) = contained::local(t.key(table)).ok() else {
                    continue;
                };
                let name = contained::inside(path).unwrap_or_else(|_| path.replace('\\', "/"));
                for (stage, id) in t.entries(table) {
                    if let Some(key) = t.string(id).filter(|s| native::shader::compiled_key(s)) {
                        compiled
                            .entry(name.clone())
                            .or_insert_with(BTreeMap::new)
                            .insert(stage, key);
                    }
                }
            }
        }
        let mut known = BTreeMap::new();
        let files = self.files;
        for file in &refs.files {
            let mut available = || {
                let Some(stage) = file.stage else {
                    return Some(false);
                };
                let Some(key) = compiled
                    .get(&file.path)
                    .and_then(|stages| stages.get(stage))
                else {
                    return Some(false);
                };
                *known
                    .entry((key, stage))
                    .or_insert_with(|| files.compiled_shader(key, stage))
            };
            let usage = if file.stage.is_some() {
                Use::Shader(&mut available)
            } else {
                Use::Buffer
            };
            self.inspect("", &file.path, usage, || src.at(it.tree.span(file.at)), out);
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
        let mut issues = Vec::new();
        native::models::check(it, &mut issues, |key, id, file| {
            self.inspect(
                "",
                file,
                Use::Model(catalog.model(key, file)),
                || src.at(t.span(id)),
                out,
            );
        });
        crate::catalog::emit(issues, it, src, out);
        for mesh in &it.meshes {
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
            if native::materials::BUILT_IN.contains(&name.as_ref())
                || pictures.contains(name.as_ref())
            {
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
            self.inspect(base, file, Use::Texture, || src.at(t.span(id)), out);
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
                    let at = || src.at(t.span(id));
                    let size = self.inspect("", &file, Use::Buffer, at, out);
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
                    if Some(table) == mesh.buffers
                        && key == "position"
                        && let Some(native::FileProblem::Size {
                            bytes,
                            vertices,
                            stride,
                        }) = native::file_problem(size, mesh.vertices.map(|n| (n, stride)))
                    {
                        let message = format!(
                            "Position file {file:?} has {bytes} bytes. Expected {vertices} vertices at stride {stride}."
                        );
                        out.add(at(), "BUFFER005", Error, message).counts = Some(crate::Counts {
                            actual: bytes,
                            limit: u64::from(vertices) * u64::from(stride),
                            constraint: crate::Constraint::Exact,
                        });
                    } else if let Some(size) = size
                        && size % u64::from(stride) != 0
                    {
                        if width.is_some() {
                            let message = format!(
                                "Index file {file:?} has {size} bytes, incompatible with {stride}-byte indices."
                            );
                            out.add(at(), "BUFFER004", Error, message);
                        } else {
                            let message = format!(
                                "Stream {key:?} has {size} bytes. Check padding for {stride}-byte records."
                            );
                            out.add(at(), "BUFFER003", Warning, message);
                        }
                    }
                }
            }
            let mut input = |id: Id| {
                if let Some(name) = t.string(id) {
                    self.inspect("", &name, Use::Buffer, || src.at(t.span(id)), out);
                } else {
                    out.add(
                        src.at(t.span(id)),
                        "BUFFER001",
                        Error,
                        "Expected an input file name.",
                    );
                }
            };
            for &(_, row) in &mesh.remaps {
                for key in ["forward", "reverse"] {
                    if let Some(id) = t.get(row, key) {
                        input(id)
                    }
                }
            }
            for &row in &mesh.resources {
                if let Some(id) = t.path(row, &["start", "file"]) {
                    input(id)
                }
            }
            if let Some(shape) = mesh.shapekeys {
                for key in ["starts", "ids", "deltas"] {
                    if let Some(id) = t.get(shape, key) {
                        input(id)
                    }
                }
                if let Some(list) = t.get(shape, "from") {
                    for id in t.children(list) {
                        input(id)
                    }
                }
                if let Some(list) = t.get(shape, "recorded") {
                    for row in t.children(list) {
                        for key in ["starts", "channels", "deltas"] {
                            if let Some(id) = t.get(row, key) {
                                input(id)
                            }
                        }
                    }
                }
            }
            for &pass in &mesh.passes {
                for key in ["hlsl", "reads"] {
                    let Some(id) = t.get(pass, key) else { continue };
                    if t.shape(id) == Shape::Table {
                        for (_, row) in t.entries(id) {
                            if let Some(id) = t.get(row, "file") {
                                input(id)
                            }
                        }
                    } else {
                        input(id)
                    }
                }
            }
        }
    }
}
