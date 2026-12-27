use crate::{
    Severity::Error,
    native,
    report::{Output, Source},
};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::Export;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(crate) enum Model {
    Required,
    Deferred,
    Unverified,
}

#[derive(Default)]
pub(crate) struct Catalog {
    folders: BTreeMap<String, Option<String>>,
    parts: BTreeMap<String, String>,
    owners: BTreeMap<String, BTreeSet<String>>,
    pieces: native::Pieces<String>,
    models: BTreeMap<String, (String, Model)>,
    shapes: BTreeSet<String>,
    shape_incomplete: bool,
    complete: bool,
}

fn stated(it: &Intent<'_>, id: Option<Id>) -> Option<String> {
    it.string(id?).map(|s| s.into_owned())
}

impl Catalog {
    pub fn partial(it: &Intent<'_>) -> Self {
        let mut c = Self::default();
        for m in &it.meshes {
            c.folders.insert(
                it.key(m.table).to_owned(),
                stated(it, m.folder).or_else(|| it.folders.is_none().then(String::new)),
            );
        }
        let only = (c.folders.len() == 1).then(|| c.folders.keys().next().unwrap().clone());
        for p in &it.components {
            if let Some(key) = stated(it, p.mesh).or_else(|| only.clone()) {
                c.parts.insert(it.key(p.table).into(), key);
            }
        }
        c
    }

    pub fn read(it: &Intent<'_>, ex: &Export, t: &Tree<'_>) -> Self {
        let mut c = Self::default();
        let declared: BTreeMap<_, _> = it
            .meshes
            .iter()
            .map(|m| (it.key(m.table), stated(it, m.folder)))
            .collect();
        let folders: Vec<_> = it
            .folders
            .into_iter()
            .flat_map(|id| it.strings(id))
            .map(|s| s.into_owned())
            .collect();
        let only = ex.only().map(|m| t.key(m.table)).or_else(|| {
            let mut candidates = ex
                .meshes
                .iter()
                .filter(|m| m.vertices.is_some())
                .map(|m| t.key(m.table))
                .filter(|k| declared.contains_key(k));
            let one = candidates.next()?;
            candidates.next().is_none().then_some(one)
        });
        let mut aliases: BTreeMap<(String, u32), String> = BTreeMap::new();
        for p in &it.components {
            let name = it.key(p.table);
            let number = match p.replaces {
                Some(id) => it.integer(id).and_then(|n| u32::try_from(n).ok()),
                None => name.parse().ok(),
            };
            if let (Some(key), Some(n)) = (
                stated(it, p.mesh).or_else(|| only.map(String::from)),
                number,
            ) {
                c.parts.insert(name.into(), key.clone());
                aliases
                    .entry((key, n))
                    .and_modify(|saved| {
                        if name < saved.as_str() {
                            *saved = name.into()
                        }
                    })
                    .or_insert_with(|| name.into());
            }
        }
        c.complete = ex.meshes.iter().any(|m| !m.components.is_empty());
        for m in &ex.meshes {
            let key = t.key(m.table);
            let explicit = declared.get(key).cloned().flatten();
            let position = m
                .buffers
                .and_then(|id| t.path(id, &["position", "file"]))
                .and_then(|id| t.string(id));
            let folder = explicit
                .or_else(|| position.map(|p| native::mesh_folder(&p, &folders).to_owned()))
                .or_else(|| (folders.is_empty() || m.buffers.is_none()).then(String::new));
            c.folders.insert(key.into(), folder);
            let field = |name| t.get(m.table, name);
            if let Some(model) = field("model").and_then(|id| t.string(id))
                && model.to_ascii_lowercase().ends_with(".glb")
                && field("model_stamp").is_none()
                && field("model_glb").is_none()
                && m.buffers.is_some_and(|id| {
                    t.get(id, "position").is_some() && t.get(id, "index").is_some()
                })
            {
                let state = match field("model_digest") {
                    None => Model::Unverified,
                    Some(id)
                        if t.string(id).is_some_and(|d| {
                            d.len() == 32 && d.bytes().all(|b| b.is_ascii_hexdigit())
                        }) =>
                    {
                        Model::Deferred
                    }
                    _ => Model::Required,
                };
                c.models.insert(key.into(), (model.into_owned(), state));
            }
            if let Some(table) = m.shapekeys {
                match t
                    .get(table, "names")
                    .filter(|&id| t.shape(id) == Shape::Array)
                {
                    Some(names) => {
                        for id in t.children(names) {
                            if let Some(name) = t.string(id) {
                                c.shapes.insert(name.into_owned());
                            } else {
                                c.shape_incomplete = true;
                            }
                        }
                    }
                    None => c.shape_incomplete = true,
                }
            }
            for part in &m.components {
                let alias = aliases.remove(&(key.to_owned(), part.number)).or_else(|| {
                    let name = (only == Some(key)).then(|| part.number.to_string())?;
                    c.parts.entry(name.clone()).or_insert_with(|| key.into());
                    Some(name)
                });
                for (i, run) in part.runs.iter().enumerate() {
                    let name = match run.piece {
                        Some(id) => match t.string(id) {
                            Some(s) => s.into_owned(),
                            None => continue,
                        },
                        None if i == 0 => format!("Part {}", part.number),
                        None => format!("Part {}.{i:03}", part.number),
                    };
                    c.pieces.insert(alias.clone(), name.clone());
                    c.owners.entry(name).or_default().insert(key.into());
                }
            }
        }
        c
    }

    pub fn model(&self, mesh: &str, path: &str) -> Model {
        self.models
            .get(mesh)
            .filter(|(p, _)| p == path)
            .map_or(Model::Required, |(_, state)| *state)
    }

    pub fn folder(&self, name: &str) -> Option<&str> {
        let folder = |key: &String| self.folders.get(key)?.as_deref();
        if let Some(key) = self.parts.get(name) {
            return folder(key);
        }
        let mut keys = self.owners.get(name).into_iter().flatten().chain(
            self.pieces
                .qualified(name)
                .filter_map(|part| self.parts.get(part)),
        );
        if let Some(first) = keys.next() {
            let base = folder(first)?;
            return keys.all(|key| folder(key) == Some(base)).then_some(base);
        }
        if self.complete {
            return None;
        }
        let mut all = self.folders.values();
        let Some(first) = all.next() else {
            return Some("");
        };
        all.all(|f| f == first).then_some(first.as_deref()?)
    }

    pub fn check(&self, it: &Intent<'_>, src: &Source<'_>, out: &mut Output) {
        let t = &it.tree;
        if self.shape_incomplete {
            out.skip("shapes", "Incomplete exported shape names.");
        } else {
            for (name, offset) in native::missing_shapes(it, self.shapes.iter().map(String::as_str))
            {
                let at = offset as u32;
                out.add(
                    src.at(stave_doc::Span { from: at, to: at }),
                    "SHAPE001",
                    Error,
                    format!("No exported mesh has the driven shape {name:?}."),
                );
            }
        }
        let mut shown = Vec::new();
        for o in &it.options {
            for id in o
                .content
                .iter()
                .filter_map(|ch| ch.show)
                .flat_map(|list| t.children(list))
            {
                if let Some(name) = it.string(id) {
                    if self.complete && !self.pieces.known(name.as_ref()) {
                        out.add(
                            src.at(t.span(id)),
                            "PIECE002",
                            Error,
                            format!("Option {:?} shows unknown piece {name:?}.", it.key(o.table)),
                        );
                    }
                    shown.push((name, it.key(o.table)));
                }
            }
        }
        for (p, option) in
            native::visibility_conflicts(it, shown.iter().map(|(name, opt)| (name.as_ref(), *opt)))
        {
            let name = it.key(p.table);
            let message = format!(
                "Piece {name:?} has a condition and option {option:?} also shows it. Choose one visibility rule."
            );
            out.advise(src.at(t.key_span(p.table)), "PIECE003", message);
        }
        if !self.complete {
            if !it.pieces.is_empty() || !shown.is_empty() || it.wears().next().is_some() {
                out.skip(
                    "pieces",
                    "No component inventory to resolve piece references.",
                );
            }
            return;
        }
        for p in &it.pieces {
            let name = it.key(p.table);
            if !native::selects(name, |part| self.parts.contains_key(part))
                && !self.pieces.known(name)
            {
                out.add(
                    src.at(t.key_span(p.table)),
                    "PIECE001",
                    Error,
                    format!("No exported piece matches {name:?}."),
                );
            }
        }
        for id in it.wears() {
            let name = it.key(id);
            if !self.parts.contains_key(name) && !self.pieces.known(name) {
                out.add(
                    src.at(t.key_span(id)),
                    "WEAR001",
                    Error,
                    format!("No part or exported piece named {name:?} can wear this assignment."),
                );
            }
        }
    }
}
