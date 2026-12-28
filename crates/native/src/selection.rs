//! Ordered component and run lookup shared by authoring and runtime readers.
use stave_intent::Intent;
use stave_piece_names::{PartRef, Reference};
use std::collections::{BTreeMap, BTreeSet};

mod visibility;
pub use tacet::Condition;
pub use visibility::{Shows, Visibility, chosen};

/// Explicit removals do not change ownership of the underlying export records.
pub fn removed(it: &Intent<'_>, default: Option<&str>) -> BTreeMap<String, BTreeSet<u32>> {
    let t = &it.tree;
    let mut hidden = BTreeMap::<String, BTreeSet<u32>>::new();
    for claim in it.removes.iter().filter(|r| r.underlayer.is_none()) {
        let explicit = claim.mesh.and_then(|id| it.string(id));
        let Some(mesh) = explicit.as_deref().or(default) else {
            continue;
        };
        let set = hidden.entry(mesh.to_owned()).or_default();
        if let Some(id) = claim.replaces {
            set.extend(
                std::iter::once(id)
                    .chain(t.children(id))
                    .filter_map(|id| u32::try_from(t.integer(id)?).ok()),
            );
        } else if let Ok(number) = t.key(claim.table).parse() {
            set.insert(number);
        }
    }
    hidden
}

struct Part<T> {
    id: T,
    name: String,
    count: usize,
}

/// The order of insertion defines the first match, including across meshes.
/// Repeated labels select one component for placement but every run for drawing.
pub struct Index<T> {
    parts: Vec<Part<T>>,
    whole: BTreeMap<String, Vec<usize>>,
    labels: BTreeMap<String, Vec<(usize, usize)>>,
}
impl<T> Default for Index<T> {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            whole: BTreeMap::new(),
            labels: BTreeMap::new(),
        }
    }
}
impl<T: Copy> Index<T> {
    pub fn insert<'a>(
        &mut self,
        id: T,
        key: Option<&str>,
        number: u32,
        runs: impl Iterator<Item = Option<&'a str>>,
    ) {
        let index = self.parts.len();
        let mut count = 0;
        for (i, label) in runs.enumerate() {
            count += 1;
            if let Some(label) = label {
                if let Some(list) = self.labels.get_mut(label) {
                    list.push((index, i))
                } else {
                    self.labels.insert(label.to_owned(), vec![(index, i)]);
                }
            }
        }
        if count == 0 {
            return;
        }
        let name = PartRef::spelled(key, number);
        self.whole.entry(name.clone()).or_default().push(index);
        self.parts.push(Part { id, name, count });
    }

    fn matches(&self, on: &str) -> Vec<(usize, Option<usize>)> {
        let reference = Reference::of(on);
        if matches!(reference, Reference::Mod) {
            return (0..self.parts.len()).map(|i| (i, None)).collect();
        }
        let mut out = Vec::new();
        let mut all = |key: &str| {
            if let Some(parts) = self.whole.get(key) {
                out.extend(parts.iter().map(|&i| (i, None)))
            }
        };
        all(on);
        match reference {
            Reference::Part(key) => all(key),
            Reference::Piece { part, name, .. } => {
                if let Some(runs) = self.labels.get(on) {
                    out.extend(runs.iter().map(|&(i, r)| (i, Some(r))));
                }
                if let Some(key) = part
                    && let Some(runs) = self.labels.get(name)
                    && let Some(parts) = self.whole.get(key)
                {
                    // Both lists follow insertion order. Seek when many parts reuse a label.
                    if parts.len() < runs.len() {
                        for &part in parts {
                            let start = runs.partition_point(|&(i, _)| i < part);
                            out.extend(
                                runs[start..]
                                    .iter()
                                    .take_while(|&&(i, _)| i == part)
                                    .map(|&(i, r)| (i, Some(r))),
                            );
                        }
                    } else {
                        out.extend(
                            runs.iter()
                                .filter(|&&(i, _)| self.parts[i].name == key)
                                .map(|&(i, r)| (i, Some(r))),
                        );
                    }
                }
            }
            Reference::Mod => unreachable!(),
        }
        // Whole parts precede their own matching labels. Qualified and literal
        // slash-containing names may have selected different runs.
        out.sort_unstable();
        out
    }

    pub fn targets(&self, on: &str) -> Vec<(T, Option<usize>)> {
        let mut hits = self.matches(on);
        hits.dedup_by_key(|(i, _)| *i);
        hits.into_iter()
            .map(|(i, r)| (self.parts[i].id, r))
            .collect()
    }
    pub fn runs(&self, on: &str) -> Vec<(T, usize)> {
        let mut whole = None;
        let mut out = Vec::new();
        for (i, run) in self.matches(on) {
            if whole == Some(i) {
                continue;
            }
            let part = &self.parts[i];
            if let Some(run) = run {
                out.push((part.id, run))
            } else {
                whole = Some(i);
                out.extend((0..part.count).map(|r| (part.id, r)));
            }
        }
        out
    }
}
