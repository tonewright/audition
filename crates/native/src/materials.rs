//! Resolve declarations and follow material dependencies from actual uses.
use crate::{
    references::{Issue, Level, wears},
    scene::{self, Wears},
};
use stave_doc::{Id, toml_key};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

pub const BUILT_IN: [&str; 2] = ["game", "neutral"];
pub const OWN: &str = "own";

pub fn reserved(name: &str) -> bool {
    name == OWN || BUILT_IN.contains(&name)
}

#[derive(Debug)]
pub struct Material {
    pub table: Id,
    pub over: Option<String>,
    like: Option<String>,
    cyclic: bool,
    pub roles: Vec<Id>,
    pub drawn: bool,
}

impl Material {
    /// A cyclic inheritance edge must not enter the renderer.
    pub fn parent(&self) -> Option<&str> {
        self.like.as_deref().filter(|_| !self.cyclic)
    }
}

pub type Materials = BTreeMap<String, Material>;

pub fn read(it: &Intent<'_>, issues: &mut Vec<Issue>) -> Materials {
    let mut materials = Materials::new();
    for m in &it.materials {
        let name = it.key(m.table);
        let head = || format!("[material.{}]", toml_key(name));
        let over = m.over.and_then(|id| it.string(id));
        let why = if name == OWN {
            Some(format!(
                "{} states `{name}`, the base a material's `over` names for the roles of what wears it",
                head()
            ))
        } else if reserved(name) {
            Some(format!(
                "{} states the built-in `{name}`, which is the game's own",
                head()
            ))
        } else if name.contains('/') {
            Some(format!(
                "{} has a `/` in its name, which only a piece's name takes",
                head()
            ))
        } else if m.over.is_some() && over.is_none() {
            Some(format!("{}'s `over` is not a material's name", head()))
        } else {
            None
        };
        if let Some(why) = why {
            issues.push(Issue::new(it, m.table, "REF005", why).ignored());
            continue;
        }
        let like = m.like.and_then(|id| it.string(id));
        if let Some(at) = m.like
            && like.is_none()
        {
            issues.push(
                Issue::new(
                    it,
                    at,
                    "REF005",
                    format!("{}'s `like` is not a material's name", head()),
                )
                .ignored(),
            );
        }
        materials.insert(
            name.to_owned(),
            Material {
                table: m.table,
                over: over.map(|s| s.into_owned()),
                like: like.map(|s| s.into_owned()),
                cyclic: false,
                roles: m.roles.clone(),
                drawn: m.drawn().next().is_some(),
            },
        );
    }
    for relation in ["over", "like"] {
        let cycles = cycles(&materials, relation);
        for members in cycles {
            let mut reports = members
                .into_iter()
                .map(|name| {
                    let m = materials.get_mut(&name).unwrap();
                    let effect = if relation == "like" {
                        m.cyclic = true;
                        crate::references::Effect::Ignored
                    } else {
                        crate::references::Effect::EndOfChain
                    };
                    let mut issue = Issue::new(
                        it,
                        m.table,
                        "REF002",
                        format!("[material.{name}]'s `{relation}` chain returns to it"),
                    );
                    issue.effect = effect;
                    issue.span = it.tree.span(it.tree.get(m.table, relation).unwrap());
                    issue
                })
                .collect::<Vec<_>>();
            let mut closing = reports.pop().unwrap();
            closing.related = reports;
            issues.push(closing);
        }
    }
    materials
}

// Each relation has at most one outgoing edge. Mark complete walks so a
// long shared tail is visited only once. The prefix leading into a cycle
// is not itself cyclic.
fn cycles(materials: &Materials, relation: &str) -> Vec<Vec<String>> {
    let mut done = BTreeSet::new();
    let mut result = Vec::new();
    for start in materials.keys() {
        if done.contains(start.as_str()) {
            continue;
        }
        let mut path: Vec<&str> = Vec::new();
        let mut seen = BTreeMap::new();
        let mut cursor = Some(start.as_str());
        while let Some(name) = cursor {
            let Some(m) = materials.get(name) else { break };
            if !done.insert(name) {
                if let Some(&i) = seen.get(name) {
                    result.push(path[i..].iter().map(|&s| s.to_owned()).collect());
                }
                break;
            }
            seen.insert(name, path.len());
            path.push(name);
            cursor = if relation == "like" {
                m.like.as_deref()
            } else {
                m.over.as_deref()
            };
        }
    }
    result
}

pub struct Inventory<'a> {
    pub names: BTreeSet<&'a str>,
    pub worn: BTreeSet<&'a str>,
}

/// Omitted export data cannot prove that a name is missing or unused.
/// Local inheritance links are independent of the export.
pub fn check(
    it: &Intent<'_>,
    materials: &Materials,
    active: &BTreeMap<Id, i32>,
    export: Option<Inventory<'_>>,
    issues: &mut Vec<Issue>,
) -> BTreeMap<Id, String> {
    let mut layers = BTreeMap::new();
    let t = &it.tree;
    let mut used = BTreeSet::new();
    let mut pending = Vec::new();
    if let Some(e) = &export {
        pending.extend(
            e.worn
                .iter()
                .filter_map(|s| materials.get_key_value(*s).map(|(k, _)| k.as_str())),
        );
    }
    for layer in &it.layers {
        if layer.material.and_then(|id| it.string(id)).is_none() {
            issues.push(Issue::new(
                it,
                layer.table,
                "REF006",
                format!(
                    "[layer.{}] needs a local material name",
                    it.key(layer.table)
                ),
            ));
        }
    }
    let reading = scene::reading(it, materials);
    let mut suggested = BTreeMap::new();
    let mut visit = |table: Id, at: Id, role: Role, label: &dyn Fn() -> String| {
        let Some(name) = it.string(at) else { return };
        if let Some((key, _)) = materials.get_key_value(name.as_ref()) {
            if role == Role::Layer {
                layers.insert(table, key.clone());
            }
            if matches!(role, Role::Wear | Role::Sheets | Role::Layer) {
                pending.push(key.as_str())
            }
            if role == Role::Wear
                && let Err(why) = scene::wear(
                    key,
                    false,
                    Wears {
                        reads_scene: reading.contains(key.as_str()),
                        ..Wears::default()
                    },
                )
            {
                let mut issue = Issue::new(it, table, "LAYER001", format!("{} {why}", label()));
                issue.span = t.span(at);
                issues.push(issue);
            }
            return;
        }
        let local_only = matches!(role, Role::Like | Role::Layer);
        if !local_only
            && (BUILT_IN.contains(&name.as_ref())
                || name == OWN && role == Role::Over
                || export
                    .as_ref()
                    .is_some_and(|e| e.names.contains(name.as_ref())))
        {
            return;
        }
        let mut issue = Issue::new(
            it,
            table,
            "REF003",
            format!(
                "{} {} `{name}`, and no material is called that",
                label(),
                role.verb()
            ),
        );
        issue.span = t.span(at);
        if export.is_none() && !local_only {
            issue.level = Level::Unknown
        } else {
            let local = materials.keys().map(String::as_str);
            let extra = export
                .iter()
                .filter(|_| !local_only)
                .flat_map(|e| e.names.iter().copied());
            issue.suggestion = suggested
                .entry((local_only, name.into_owned()))
                .or_insert_with_key(|(_, name)| {
                    stave_schema::correction(name, local.chain(extra)).map(str::to_owned)
                })
                .clone();
        }
        issues.push(issue);
    };
    for (table, id, kind) in it
        .components
        .iter()
        .map(|p| (p.table, p.material, "part"))
        .chain(it.pieces.iter().map(|p| (p.table, p.material, "piece")))
        .chain(it.adjusts.iter().flat_map(|a| {
            a.carries
                .iter()
                .filter(|&&id| t.key(id) == "material")
                .map(|&id| (a.table, Some(id), "adjust"))
        }))
    {
        if let Some(at) = id {
            visit(table, at, Role::Wear, &|| {
                format!("[{kind}.{}]", it.key(table))
            });
        }
    }
    for layer in &it.layers {
        if let Some(at) = layer.material {
            visit(layer.table, at, Role::Layer, &|| {
                format!("[layer.{}]", it.key(layer.table))
            });
        }
    }
    for (node, by) in wears(it, active) {
        let (at, role) = match t.get(node, "over") {
            Some(over) => (over, Role::Sheets),
            None => (node, Role::Wear),
        };
        visit(node, at, role, &|| by.to_string());
    }
    for (name, m) in materials {
        if let Some(at) = t.get(m.table, "over") {
            visit(m.table, at, Role::Over, &|| format!("[material.{name}]"))
        }
        if let Some(at) = t.get(m.table, "like") {
            visit(m.table, at, Role::Like, &|| format!("[material.{name}]"))
        }
    }
    if export.is_none() {
        return layers;
    }
    while let Some(name) = pending.pop() {
        if used.insert(name)
            && let Some(m) = materials.get(name)
        {
            pending.extend([m.like.as_deref(), m.over.as_deref()].into_iter().flatten());
        }
    }
    for (name, m) in materials {
        if !used.contains(name.as_str()) {
            issues.push(
                Issue::new(
                    it,
                    m.table,
                    "REF001",
                    format!("[material.{name}] is worn by nothing"),
                )
                .advice(),
            );
        }
    }
    layers
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Layer,
    Wear,
    /// Sheets laid over the material's own: its shader is not worn.
    Sheets,
    Like,
    Over,
}
impl Role {
    fn verb(self) -> &'static str {
        match self {
            Self::Layer => "needs a local material",
            Self::Wear | Self::Sheets => "wears",
            Self::Like => "is like",
            Self::Over => "is over",
        }
    }
}

/// Resolve piece overrides before the run's export and the component's fallback.
pub struct Overrides<'a>(stave_piece_names::Statements<'a, String>);
impl<'a> Overrides<'a> {
    pub fn read(it: &'a Intent<'_>) -> Self {
        Self(stave_piece_names::Statements::of(
            it.pieces
                .iter()
                .filter_map(|p| Some((it.key(p.table), it.string(p.material?)?.into_owned()))),
        ))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn resolve<'s>(
        &'s self,
        part: Option<&str>,
        piece: &str,
        exported: Option<&'s str>,
        defined: impl Fn(&str) -> bool,
    ) -> Option<&'s str> {
        self.0
            .for_piece(part, piece)
            .into_iter()
            .flatten()
            .next()
            .map(String::as_str)
            .filter(|m| defined(m))
            .or_else(|| exported.filter(|m| defined(m)))
    }
}

/// Parent first, following each local inheritance edge once without recursion.
pub fn order(materials: &Materials) -> Vec<&str> {
    let mut done = BTreeSet::new();
    let mut order = Vec::with_capacity(materials.len());
    for name in materials.keys() {
        let start = order.len();
        let mut next = Some(name.as_str());
        while let Some(key) = next
            && let Some(m) = materials.get(key)
            && done.insert(key)
        {
            order.push(key);
            next = m.parent();
        }
        order[start..].reverse();
    }
    order
}

pub(crate) fn blends<'a>(it: &Intent<'_>, materials: &'a Materials) -> BTreeSet<&'a str> {
    let mut result = BTreeSet::new();
    for name in order(materials) {
        let m = &materials[name];
        if it.tree.get(m.table, "blend").is_some() || m.parent().is_some_and(|p| result.contains(p))
        {
            result.insert(name);
        }
    }
    result
}
