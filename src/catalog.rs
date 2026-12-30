mod diagnostics;
pub(crate) use diagnostics::emit;

use crate::native::{materials, parts, references as links};
use crate::{
    Severity::Error,
    native,
    report::{Output, Source},
};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::{DrawKind, Export, Field};
use std::collections::{BTreeMap, BTreeSet};

const MODEL_DIGEST_HEX_LENGTH: usize = 32;

fn model_key(tree: &Tree<'_>, id: Id) -> bool {
    tree.string(id).is_some_and(|d| {
        d.len() == MODEL_DIGEST_HEX_LENGTH && d.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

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
    issues: Vec<links::Issue>,
}

fn stated(it: &Intent<'_>, id: Option<Id>) -> Option<String> {
    it.string(id?).map(|s| s.into_owned())
}

pub(crate) fn needs_placement(it: &Intent<'_>) -> bool {
    !it.layers.is_empty()
        || !it.tears.is_empty()
        || !it.finishes.is_empty()
        || !it.passes.is_empty()
        || it.renders.iter().any(|r| r.draws.is_some())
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

    pub fn read(
        it: &Intent<'_>,
        ex: &Export,
        t: &Tree<'_>,
        active: &BTreeMap<Id, i32>,
        (references, visibility): (
            &mut native::shader::References,
            &native::selection::Visibility<'_>,
        ),
        record: &Source<'_>,
        out: &mut Output,
    ) -> Self {
        let mut c = Self::default();
        let mut requests = std::mem::take(&mut references.parts);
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
        let only = links::default_mesh(
            it,
            ex.meshes
                .iter()
                .map(|m| (t.key(m.table), m.vertices.is_some())),
        );
        let mut issues = Vec::new();
        let mut meshes: BTreeSet<_> = ex.meshes.iter().map(|m| t.key(m.table)).collect();
        for r in it.removes.iter().filter(|r| r.underlayer.is_some()) {
            match links::underlayer(it, r, |name| meshes.contains(name)) {
                Ok(()) => {
                    meshes.insert(it.key(r.table));
                }
                Err(issue) => issues.push(issue),
            }
        }
        links::meshes(it, Some(&meshes), only, &mut issues);
        let materials = materials::read(it, &mut issues);
        let worn: Vec<_> = ex
            .meshes
            .iter()
            .flat_map(|m| m.worn(t))
            .filter_map(|id| t.string(id))
            .collect();
        let exported = materials::Inventory {
            names: ex
                .meshes
                .iter()
                .flat_map(|m| &m.materials)
                .map(|&id| t.key(id))
                .collect(),
            worn: worn.iter().map(|s| s.as_ref()).collect(),
        };
        materials::check(it, &materials, active, Some(exported), &mut issues);
        let components: BTreeSet<_> = ex
            .meshes
            .iter()
            .flat_map(|m| {
                m.components
                    .iter()
                    .map(move |part| (t.key(m.table), part.number))
            })
            .collect();
        let mut parts = Vec::new();
        for p in &it.components {
            let name = it.key(p.table);
            match parts::number(it, p.table, p.replaces) {
                Ok(n) => {
                    let mesh = stated(it, p.mesh);
                    if let Some(key) = mesh.as_deref().or(only) {
                        c.parts.insert(name.to_owned(), key.into());
                    }
                    parts.push((name, p.table, mesh, n));
                }
                Err(issue) => issues.push(issue),
            }
        }
        let bindings = parts.iter().map(|(name, at, mesh, number)| parts::Part {
            name,
            table: Some(*at),
            mesh: mesh.as_deref(),
            number: *number,
        });
        c.complete = !components.is_empty();
        let implicit = parts::implicit(it, only, components.iter().copied(), |key| {
            materials.contains_key(key) || c.parts.contains_key(key)
        });
        let bindings = bindings.chain(implicit.iter().map(|(name, &number)| parts::Part {
            name,
            table: None,
            mesh: None,
            number,
        }));
        if let Some(key) = only {
            c.parts
                .extend(implicit.keys().map(|name| (name.clone(), key.into())))
        }
        let mut aliases = parts::owners(
            it,
            only,
            bindings,
            Some(parts::Inventory {
                meshes: &meshes,
                components: &components,
            }),
            &mut issues,
        );
        c.issues = issues;
        let placement = needs_placement(it);
        let hidden = native::selection::removed(it, only);
        let mut inventory = native::placement::Inventory::default();
        let mut owners = Vec::new();
        let mut triangles = Vec::new();
        let wearing = !requests.is_empty() || it.layers.iter().any(|l| l.vertices.is_some());
        let overrides = wearing.then(|| materials::Overrides::read(it));
        let mut fallback = BTreeMap::new();
        if wearing {
            for part in &it.components {
                if let Some(name) = part.material.and_then(|id| it.string(id))
                    && materials.get(name.as_ref()).is_some_and(|m| m.drawn)
                {
                    fallback.insert(it.key(part.table), name);
                }
            }
        }
        let mut slots = native::input::Parts::default();
        for (mesh, m) in ex.meshes.iter().enumerate() {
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
                && field("model_taken").is_none()
                // A generated model can retain its writer key after the file is removed.
                && field("model_glb").is_none_or(|id| model_key(t,id))
                && m.buffers.is_some_and(|id| {
                    t.get(id, "position").is_some() && t.get(id, "index").is_some()
                })
            {
                let state = match field("model_digest") {
                    None => Model::Unverified,
                    Some(id) if model_key(t, id) => Model::Deferred,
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
            let names = wearing.then(|| {
                m.materials
                    .iter()
                    .map(|&a| t.key(a))
                    .collect::<BTreeSet<_>>()
            });
            let sources: BTreeSet<_> = m.sources.iter().map(|&id| t.key(id)).collect();
            for (slot, part) in m.components.iter().enumerate() {
                let alias = aliases.remove(&(key.to_owned(), part.number));
                if !requests.is_empty() {
                    slots.insert(mesh, alias.as_deref(), part.number, slot as u32);
                }
                let mut labels = Vec::new();
                let visible = m.vertices.is_some()
                    && !hidden
                        .get(key)
                        .is_some_and(|ids| ids.contains(&part.number));
                let eligible = placement && visible;
                let ordinal = owners.len();
                if let Field::Value(_, layers) = part.draws(t, DrawKind::Layer) {
                    for draw in layers {
                        if !native::layer::owns_layer(&draw) {
                            continue;
                        }
                        let Field::Value(id, layer) = draw.name else {
                            continue;
                        };
                        let source = draw
                            .source
                            .value()
                            .is_none_or(|name| sources.contains(name.as_ref()));
                        inventory
                            .owned
                            .entry(ordinal)
                            .or_default()
                            .entry(layer.to_string())
                            .or_insert(source);
                        triangles.push((ordinal, layer, id, part.number, key, draw.ordinal));
                    }
                }
                for run in part.projected_runs(t).value().into_iter().flatten() {
                    let name = run.name.value().unwrap_or_else(|| {
                        let i = run.ordinal;
                        if i == 0 {
                            format!("Part {}", part.number).into()
                        } else {
                            format!("Part {}.{i:03}", part.number).into()
                        }
                    });
                    c.pieces.insert(alias.clone(), name.to_string());
                    c.owners
                        .entry(name.to_string())
                        .or_default()
                        .insert(key.into());
                    if !(eligible || wearing)
                        || !visible
                        || run.range.value().is_none()
                        || match run.source {
                            Field::Absent => false,
                            Field::Malformed(_) => true,
                            Field::Value(_, source) => !sources.contains(source.as_ref()),
                        }
                        || !visibility.visible(alias.as_deref(), &name)
                    {
                        continue;
                    }
                    if let Some(overrides) = &overrides {
                        let exported = run.material.value();
                        let defined = |n: &str| {
                            materials::BUILT_IN.contains(&n)
                                || materials.contains_key(n)
                                || names.as_ref().is_some_and(|names| names.contains(n))
                        };
                        let worn = overrides
                            .resolve(alias.as_deref(), &name, exported.as_deref(), defined)
                            .or_else(|| {
                                alias
                                    .as_deref()
                                    .and_then(|k| fallback.get(k).map(|s| s.as_ref()))
                            });
                        if let Some(mat) = worn {
                            if !requests.is_empty() {
                                slots.wear(mesh, mat);
                            }
                            if placement {
                                inventory.worn.insert(mat.to_owned());
                            }
                        }
                    }
                    if eligible {
                        labels.push(name)
                    }
                }
                if eligible {
                    inventory.index.insert(
                        ordinal,
                        alias.as_deref(),
                        part.number,
                        labels.iter().map(|v| Some(v.as_ref())),
                    );
                }
                if placement || inventory.owned.contains_key(&ordinal) {
                    owners.push(mesh);
                }
            }
        }
        let resolved = native::placement::check(
            it,
            &materials,
            c.complete.then_some(&inventory),
            &mut c.issues,
        );
        let mut kept = native::resources::PassBuffers::default();
        for (table, reads) in &references.pass_reads {
            let Some(&part) = resolved.passes.get(table) else {
                continue;
            };
            let mesh = owners[part];
            kept.check(
                it,
                mesh,
                reads,
                || {
                    native::resources::kept_in_export(
                        t,
                        &ex.meshes[mesh].resources,
                        &ex.meshes[mesh].passes,
                    )
                },
                &mut c.issues,
            );
        }
        if !requests.is_empty() {
            for (part, material) in resolved.worn {
                slots.wear(owners[part], &material);
            }
            native::shader::inherit(&materials, &mut requests, |name, register| {
                it.tree
                    .get(materials[name].table, "inputs")
                    .is_some_and(|at| {
                        it.tree
                            .entries(at)
                            .any(|(key, _)| native::input::same_slot(key, register))
                    })
            });
            slots.check(it, &requests, c.complete, &mut c.issues);
        }
        let mut claimed = resolved.claimed;
        for (part, layer, id, number, mesh, row) in triangles {
            let taken = claimed.remove(&(part, layer.to_string()));
            if let Some(issue) = native::layer::Orphan::check(mesh, number, row, &layer, taken) {
                out.add(
                    record.at(t.span(id)),
                    native::layer::Orphan::CODE,
                    Error,
                    issue.message(),
                );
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

    pub fn check(
        self,
        it: &Intent<'_>,
        active: &BTreeMap<Id, i32>,
        src: &Source<'_>,
        out: &mut Output,
    ) {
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
        let mut issues = self.issues;
        links::pieces(
            it,
            active,
            self.complete.then_some(&self.pieces),
            |key| self.parts.contains_key(key),
            &mut issues,
        );
        emit(issues, it, src, out);
    }
}

pub fn partial_references(
    it: &Intent<'_>,
    active: &BTreeMap<Id, i32>,
    src: &Source<'_>,
    out: &mut Output,
) {
    let mut issues = Vec::new();
    let materials = materials::read(it, &mut issues);
    materials::check(it, &materials, active, None, &mut issues);
    for r in &it.removes {
        if let Err(issue) = links::underlayer(it, r, |_| false) {
            issues.push(issue)
        }
    }
    for p in &it.components {
        if let Err(issue) = parts::number(it, p.table, p.replaces) {
            issues.push(issue)
        }
    }
    native::placement::check(it, &materials, None, &mut issues);
    links::pieces::<String>(it, active, None, |_| false, &mut issues);
    links::meshes(it, None, None, &mut issues);
    emit(issues, it, src, out);
}
