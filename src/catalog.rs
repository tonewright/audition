use crate::{
    Severity::Error,
    native,
    report::{Output, Source},
};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::Export;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Catalog {
    folders: BTreeMap<String, Option<String>>,
    parts: BTreeMap<String, String>,
    pieces: BTreeMap<String, BTreeSet<String>>,
    deferred: BTreeSet<(String, String)>,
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
        let mut c = Self::partial(it);
        let folders: Vec<_> = it
            .folders
            .into_iter()
            .flat_map(|id| it.strings(id))
            .map(|s| s.into_owned())
            .collect();
        let only = ex.only().map(|m| t.key(m.table));
        let mut aliases: BTreeMap<(String, u32), Vec<String>> = BTreeMap::new();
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
                aliases.entry((key, n)).or_default().push(name.into());
            }
        }
        c.complete = ex.meshes.iter().any(|m| !m.components.is_empty());
        for m in &ex.meshes {
            let key = t.key(m.table);
            let explicit = it
                .meshes
                .iter()
                .find(|x| it.key(x.table) == key)
                .and_then(|x| stated(it, x.folder));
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
                && field("model_digest")
                    .and_then(|id| t.string(id))
                    .is_some_and(|d| d.len() == 32 && d.bytes().all(|b| b.is_ascii_hexdigit()))
                && field("model_stamp").is_none()
                && field("model_glb").is_none()
                && m.buffers.is_some_and(|id| {
                    t.get(id, "position").is_some() && t.get(id, "index").is_some()
                })
            {
                c.deferred.insert((key.into(), model.into_owned()));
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
                let mut names = aliases
                    .remove(&(key.to_owned(), part.number))
                    .unwrap_or_default();
                if names.is_empty() && only == Some(key) {
                    let name = part.number.to_string();
                    c.parts.entry(name.clone()).or_insert_with(|| key.into());
                    names.push(name);
                }
                for name in part.runs.iter().filter_map(|r| t.string(r.piece?)) {
                    c.pieces
                        .entry(name.to_string())
                        .or_default()
                        .insert(key.into());
                    for alias in &names {
                        c.pieces
                            .entry(format!("{alias}/{name}"))
                            .or_default()
                            .insert(key.into());
                    }
                }
            }
        }
        c
    }

    pub fn deferred(&self, mesh: &str, path: &str) -> bool {
        self.deferred.contains(&(mesh.into(), path.into()))
    }

    pub fn folder(&self, name: &str) -> Option<&str> {
        let folder = |key: &String| self.folders.get(key)?.as_deref();
        if let Some(key) = self.parts.get(name) {
            return folder(key);
        }
        let mut keys = self
            .pieces
            .get(name)
            .map_or_else(
                || self.folders.keys().collect::<Vec<_>>(),
                |ks| ks.iter().collect(),
            )
            .into_iter();
        let Some(first) = keys.next() else {
            return Some("");
        };
        let base = folder(first)?;
        keys.all(|key| folder(key) == Some(base)).then_some(base)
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
                    if self.complete && !self.pieces.contains_key(name.as_ref()) {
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
            out.advise(src.at(t.key_span(p.table)),"PIECE003",format!("Piece {:?} has a condition and option {option:?} also shows it. Choose one visibility rule.",it.key(p.table)));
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
            if name != "*"
                && !name
                    .strip_suffix("/*")
                    .is_some_and(|part| self.parts.contains_key(part))
                && !self.pieces.contains_key(name)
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
            if !self.parts.contains_key(name) && !self.pieces.contains_key(name) {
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
