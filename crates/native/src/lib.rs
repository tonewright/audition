#![forbid(unsafe_code)]
//! Shared rules for hosts that already resolved a native description.
//! These functions accept typed evidence. Callers own file access and presentation.
use stave_doc::Id;
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};
use tacet::Condition;

/// A mod needs an identity before a launcher can select it. A missing key
/// belongs at the beginning of the file, a bad value at its own span.
pub fn missing_id(intent: &Intent<'_>) -> Option<stave_doc::Span> {
    if !intent.tree.faults().is_empty() {
        return None;
    }
    match intent.id {
        Some(id) if intent.string(id).is_some_and(|s| !s.trim().is_empty()) => None,
        Some(id) => Some(intent.tree.span(id)),
        None => Some(stave_doc::Span::default()),
    }
}

pub const ID_CODE: &str = "ID001";
pub const ID_MESSAGE: &str = "No usable mod id. Have the launcher assign one before activation.";

/// Select the most specific declared folder containing a position buffer.
pub fn mesh_folder<'a>(position: &str, folders: &'a [String]) -> &'a str {
    folders
        .iter()
        .map(String::as_str)
        .filter(|f| {
            position
                .strip_prefix(f)
                .is_some_and(|tail| tail.starts_with(['/', '\\']))
        })
        .max_by_key(|f| f.len())
        .unwrap_or_default()
}

/// Missing shape names in switch choices and slider drives, once per name
/// at the earliest value offset. Expression keys use another namespace.
pub fn missing_shapes<'a>(
    it: &Intent<'_>,
    names: impl IntoIterator<Item = &'a str>,
) -> BTreeMap<String, usize> {
    let held: BTreeSet<_> = names.into_iter().collect();
    let mut missing = BTreeMap::new();
    let weighted = it.weighed_keys().map(|id| (it.key(id).into(), id));
    let driven = it.driven_keys().filter_map(|id| Some((it.string(id)?, id)));
    for (name, id) in weighted.chain(driven) {
        if !held.contains(name.as_ref()) {
            let offset = it.tree.span(id).from as usize;
            missing
                .entry(name.into_owned())
                .and_modify(|first: &mut usize| *first = (*first).min(offset))
                .or_insert(offset);
        }
    }
    missing
}

/// Report pieces with two owners of visibility. Supply resolved (piece, option)
/// pairs in declaration order. The first matching option owns the message.
pub fn visibility_conflicts<'a, 'b>(
    it: &'a Intent<'_>,
    shows: impl IntoIterator<Item = (&'b str, &'b str)>,
) -> Vec<(&'a stave_intent::Piece, &'b str)> {
    let mut by = BTreeMap::new();
    for (piece, option) in shows {
        by.entry(piece).or_insert(option);
    }
    it.pieces
        .iter()
        .filter(|p| p.when.is_some())
        .filter_map(|p| Some((p, *by.get(it.key(p.table))?)))
        .collect()
}

/// Width in bytes for supported unsigned index formats.
pub fn index_width(format: &str) -> Option<u32> {
    let format = format.trim();
    const PREFIX: &str = "DXGI_FORMAT_";
    let name = match format.split_at_checked(PREFIX.len()) {
        Some((head, name)) if head.eq_ignore_ascii_case(PREFIX) => name,
        _ => format,
    };
    if name.eq_ignore_ascii_case("R16_UINT") {
        Some(2)
    } else if name.eq_ignore_ascii_case("R32_UINT") {
        Some(4)
    } else {
        None
    }
}

/// A host can supply a typed stream after resolving its logical path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileProblem {
    Missing,
    Empty,
    Size {
        bytes: u64,
        vertices: u32,
        stride: u32,
    },
}

/// Author-facing diagnostic for a missing or empty file.
pub fn file_diagnostic(path: &str, empty: bool) -> (&'static str, String) {
    if empty {
        ("FILE002", format!("File {path:?} is empty."))
    } else {
        ("FILE001", format!("Missing file {path:?}."))
    }
}

/// Distinguish zero bytes from absence. A vertex count applies only to
/// vertex streams whose complete layout the caller knows.
pub fn file_problem(size: Option<u64>, vertices: Option<(u32, u32)>) -> Option<FileProblem> {
    match size {
        None => Some(FileProblem::Missing),
        Some(0) => Some(FileProblem::Empty),
        Some(bytes) => vertices
            .filter(|&(n, s)| n != 0 && s != 0 && u64::from(n) * u64::from(s) != bytes)
            .map(|(vertices, stride)| FileProblem::Size {
                bytes,
                vertices,
                stride,
            }),
    }
}

/// One resolved switch or slider. Hosts choose their own key representation.
pub struct Shortcut<'a, K> {
    pub table: Id,
    pub keys: Vec<K>,
    pub when: Option<&'a Condition>,
    pub writes: Vec<&'a str>,
}

/// A look's table, forward and reverse shortcuts, and activation condition.
pub type LookKeys<'a, K> = (Id, &'a [K], &'a [K], Option<&'a Condition>);

/// Return (conflicting key, earlier table) pairs. A prior press can change
/// a variable read by the next look even when the initial conditions are disjoint.
pub fn shortcut_conflicts<'a, K: Copy + Eq + std::hash::Hash + 'a>(
    it: &Intent<'_>,
    controls: impl IntoIterator<Item = Shortcut<'a, K>>,
    looks: impl IntoIterator<Item = LookKeys<'a, K>>,
    variable: impl Fn(&str) -> Option<&'a str>,
) -> Vec<(Id, Id)> {
    if it.looks.is_empty() {
        return Vec::new();
    }
    let declarations: std::collections::HashMap<_, _> =
        it.looks.iter().map(|l| (l.table, l)).collect();
    let mut previous = Vec::new();
    let mut index: std::collections::HashMap<K, Vec<usize>> = std::collections::HashMap::new();
    for control in controls {
        for &key in &control.keys {
            index.entry(key).or_default().push(previous.len());
        }
        previous.push(control);
    }
    let mut conflicts = vec![];
    for (table, forward, back, when) in looks {
        let Some(stated) = declarations.get(&table) else {
            continue;
        };
        let writes = stated
            .wears
            .iter()
            .filter_map(|&at| variable(it.key(at)))
            .collect();
        previous.push(Shortcut {
            table,
            keys: vec![],
            when,
            writes,
        });
        let current = previous.len() - 1;
        for &at in &stated.stated {
            let keys = match it.key(at) {
                "key" => forward,
                "back" => back,
                _ => continue,
            };
            for &key in keys {
                let bucket = index.entry(key).or_default();
                if let Some(first) =
                    bucket
                        .iter()
                        .map(|&i| &previous[i])
                        .find(|prior| match (prior.when, when) {
                            (Some(a), Some(b)) => {
                                a.meets(b)
                                    || b.variables().iter().any(|name| {
                                        prior.writes.iter().any(|w| w.eq_ignore_ascii_case(name))
                                    })
                            }
                            _ => true,
                        })
                {
                    conflicts.push((at, first.table));
                }
                if bucket.last() != Some(&current) {
                    bucket.push(current)
                }
            }
        }
    }
    conflicts
}

/// Find the unconditional switch whose single choice is the entire rule guard.
/// Pass each switch's variable, guard and available values in declaration order.
pub fn choice_owner<'a, I: Iterator<Item = i32>>(
    guard: &Condition,
    switches: impl IntoIterator<Item = (&'a str, Option<&'a Condition>, I)>,
) -> Option<(usize, i32)> {
    let [clause] = guard.clauses() else {
        return None;
    };
    let [term] = clause.as_slice() else {
        return None;
    };
    if term.compare != tacet::Compare::Eq {
        return None;
    }
    let index = switches.into_iter().position(|(name, when, mut values)| {
        when.is_none() && name == term.variable && values.any(|v| v == term.value)
    })?;
    Some((index, term.value))
}

/// Names in the exported run inventory. A slash can be part of a name,
/// so try the bare spelling and each possible part qualification.
pub struct Pieces<N> {
    bare: std::collections::HashSet<N>,
    within: std::collections::HashMap<N, std::collections::HashSet<N>>,
}
impl<N> Default for Pieces<N> {
    fn default() -> Self {
        Self {
            bare: Default::default(),
            within: Default::default(),
        }
    }
}
impl<N: std::borrow::Borrow<str> + std::hash::Hash + Eq + Clone> Pieces<N> {
    pub fn insert(&mut self, part: Option<N>, name: N) {
        if let Some(part) = part {
            self.within.entry(part).or_default().insert(name.clone());
        }
        self.bare.insert(name);
    }
    pub fn bare(&self, name: &str) -> bool {
        self.bare.contains(name)
    }
    pub fn qualified<'a>(&self, name: &'a str) -> impl Iterator<Item = &'a str> {
        name.match_indices('/').filter_map(move |(at, _)| {
            self.within
                .get(&name[..at])
                .is_some_and(|group| group.contains(&name[at + 1..]))
                .then_some(&name[..at])
        })
    }
    pub fn known(&self, name: &str) -> bool {
        self.bare(name) || self.qualified(name).next().is_some()
    }
}

/// Wildcards apply to piece declarations only.
pub fn selects(name: &str, part: impl FnOnce(&str) -> bool) -> bool {
    use stave_piece_names::Reference;
    match Reference::of(name) {
        Reference::Mod => true,
        Reference::Part(key) => part(key),
        Reference::Piece { .. } => false,
    }
}

pub mod motion;
pub mod plan;

pub mod runtime;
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

pub mod decoded;

pub mod appearance;
pub mod card;
pub mod export;
pub mod geometry;
pub mod input;
pub mod layer;
pub mod materials;
pub mod models;
pub mod parts;
pub mod references;

pub mod placement;
pub mod render;
pub mod resources;
pub mod scene;
pub mod selection;
pub mod shader;
pub mod tear;
