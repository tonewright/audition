use crate::{
    Files, Location,
    Severity::{Error, Warning},
    catalog::{Catalog, Model},
    files::resolve,
    native,
    report::{Output, Source},
};
use native::shader::{Fallback, fallback};
use stave_doc::{Id, Tree};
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
        pictures: &BTreeSet<String>,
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
        let mut texture = |id: Id, base: Option<&str>| {
            let Some(name) = it.string(id) else {
                out.skip("texture", "Only direct texture strings are checked.");
                return;
            };
            if native::materials::BUILT_IN.contains(&name.as_ref()) {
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
        let mut problems = Vec::new();
        native::resources::sheets(
            it,
            |name| pictures.contains(name),
            |owner, id| {
                let base = match owner {
                    Some(part) => catalog.folder(part),
                    None => Some(""),
                };
                texture(id, base)
            },
            &mut problems,
        );
        crate::catalog::emit(problems, it, src, out);
    }

    pub fn buffers(&mut self, ex: &Export, t: &Tree<'_>, src: &Source<'_>, out: &mut Output) {
        use native::geometry::{Kind, Plan};
        let mut diagnostics = Vec::new();
        Plan::of(t, ex).review(
            |file, span| self.inspect("", file, Use::Buffer, || src.at(span), out),
            |_| false,
            |issue| diagnostics.push(issue),
        );
        for issue in diagnostics {
            let at = src.at(issue.at);
            match issue.kind {
                Kind::Unchecked => out.skip(issue.code, issue.message),
                Kind::WrongSize { actual, expected } => {
                    out.add(at, issue.code, Error, issue.message).counts = Some(crate::Counts {
                        actual,
                        limit: expected,
                        constraint: crate::Constraint::Exact,
                    });
                }
                Kind::Error | Kind::Warning => {
                    let severity = if issue.kind == Kind::Warning {
                        Warning
                    } else {
                        Error
                    };
                    out.add(at, issue.code, severity, issue.message);
                }
            }
        }
    }
}
