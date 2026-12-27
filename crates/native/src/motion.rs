//! Switch behavior over the host's resolved output functions.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use tacet::{Diagram, Reach};

/// An output channel changes when its terminal identity changes. Identity is local to this channel.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub reads: Diagram<u32>,
    pub meshes: BTreeSet<usize>,
    pub kinds: BTreeSet<Output>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Output {
    /// Branch identity only. The sample contains its resolved ordered draw.
    Run,
    Geometry,
    Colour,
    Textures,
    Hides,
}

pub type Position = Vec<(String, i32)>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    pub variable: String,
    /// All variables written together, including secondary assignments.
    pub variables: Vec<String>,
    pub positions: Vec<Position>,
    pub detected: bool,
    pub moves: bool,
    pub effects: Vec<String>,
    pub weights: Vec<Vec<f64>>,
    pub guard_reads: Vec<String>,
    /// Interned visual state per position. Required for isolated position comparisons only.
    pub states: Option<Vec<usize>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub switches: Vec<Switch>,
    pub channels: Vec<Channel>,
    pub domains: BTreeMap<String, BTreeSet<i32>>,
    pub defaults: BTreeMap<String, i32>,
    pub detected: BTreeMap<String, i32>,
    pub shader_inputs: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    Works { with: Vec<String> },
    Detected { on: Vec<String> },
    Inert,
}
impl Live {
    pub fn offered(&self) -> bool {
        matches!(self, Self::Works { .. })
    }
}

pub struct Reading {
    pub index: usize,
    pub live: Live,
    pub when: Diagram<bool>,
    pub meshes: Vec<usize>,
    pub colour_only: bool,
}

pub(crate) fn select(d: &Diagram<u32>, position: &Position) -> Diagram<u32> {
    position
        .iter()
        .fold(d.clone(), |d, (key, value)| d.fixed(key, *value))
}

/// Compare all positions to the first, leaving every other variable free.
/// Restrict the difference to the declared domains without enumerating their product.
fn difference(
    d: &Diagram<u32>,
    pos: &[Position],
    reach: &Reach,
    masks: &mut HashMap<Vec<String>, Diagram<bool>>,
    resets: &BTreeSet<String>,
) -> Diagram<bool> {
    let mut changes = differs(d, pos);
    // A reset can write the same values at every position. Compare the
    // independent variables before the write to their values afterwards.
    if !resets.is_empty()
        && let Some(first) = pos.first()
    {
        let before = first
            .iter()
            .filter(|(k, _)| !resets.contains(&k.to_ascii_lowercase()))
            .fold(d.clone(), |d, (k, v)| d.fixed(k, *v));
        changes = changes.or(&before.apply(&select(d, first), |a, b| a != b));
    }
    if changes.constant().is_some() {
        return changes;
    }
    let names = changes.support().into_iter().map(String::from).collect();
    changes.and(
        masks
            .entry(names)
            .or_insert_with_key(|support| reach.over(support)),
    )
}

/// States of other controls where at least two positions produce distinct outputs.
pub fn differs(d: &Diagram<u32>, pos: &[Position]) -> Diagram<bool> {
    let Some((head, others)) = pos.split_first() else {
        return Diagram::never();
    };
    let base = select(d, head);
    let mut distinct = HashSet::new();
    let mut changes = Diagram::never();
    for p in others {
        let next = select(d, p);
        if base != next && distinct.insert(next.clone()) {
            changes = changes.or(&base.apply(&next, |a, b| a != b));
            if changes.is_always() {
                break;
            }
        }
    }
    changes
}

impl Motion {
    /// Evaluate each user-controlled switch once. The result is independent of host display names.
    pub fn readings(&self) -> Vec<Reading> {
        let reach = Reach::new(
            self.domains
                .iter()
                .map(|(k, vs)| (k.clone(), vs.iter().copied())),
        );
        let opened: HashSet<_> = self
            .switches
            .iter()
            .flat_map(|s| &s.guard_reads)
            .map(|k| k.to_ascii_lowercase())
            .collect();
        let mut by_var: HashMap<String, Vec<usize>> = HashMap::new();
        let mut standing = Vec::with_capacity(self.channels.len());
        for (i, c) in self.channels.iter().enumerate() {
            for name in c.reads.support() {
                by_var.entry(name.to_ascii_lowercase()).or_default().push(i)
            }
            standing.push(
                self.detected
                    .iter()
                    .fold(c.reads.clone(), |d, (k, v)| d.fixed(k, *v)),
            );
        }
        let controlled: BTreeSet<_> = self
            .switches
            .iter()
            .filter(|s| !s.detected && s.moves)
            .map(|s| s.variable.to_ascii_lowercase())
            .collect();
        let mut seen = HashSet::new();
        let mut masks = HashMap::new();
        let mut readings = Vec::new();
        for (index, s) in self.switches.iter().enumerate() {
            if s.detected || !seen.insert(s.variable.to_ascii_lowercase()) {
                continue;
            }
            let mine: BTreeSet<_> = s.variables.iter().map(|v| v.to_ascii_lowercase()).collect();
            let resets: BTreeSet<_> = mine
                .iter()
                .filter(|v| !v.eq_ignore_ascii_case(&s.variable) && controlled.contains(*v))
                .cloned()
                .collect();
            let direct = s.moves
                && (!s.effects.is_empty()
                    || mine
                        .iter()
                        .any(|v| opened.contains(v) || self.shader_inputs.contains(v))
                    || s.weights.iter().any(|w| w.windows(2).any(|p| p[0] != p[1])));
            let mut when = if direct {
                Diagram::always()
            } else {
                Diagram::never()
            };
            let mut colour_only = !direct;
            let mut meshes = BTreeSet::<usize>::new();
            let mut dependencies = BTreeSet::new();
            let mut games = BTreeSet::new();
            let riding = mine.iter().any(|v| self.detected.contains_key(v));
            let mut cache = HashMap::new();
            let mut deltas = HashSet::new();
            if s.positions.len() > 1 || !resets.is_empty() {
                let affected: BTreeSet<_> = mine
                    .iter()
                    .flat_map(|v| by_var.get(v).into_iter().flatten().copied())
                    .collect();
                for i in affected {
                    let channel = &self.channels[i];
                    let fixed = if riding {
                        self.detected
                            .iter()
                            .filter(|(k, _)| !mine.contains(*k))
                            .fold(channel.reads.clone(), |d, (k, v)| d.fixed(k, *v))
                    } else {
                        standing[i].clone()
                    };
                    let delta = cache.entry(fixed).or_insert_with_key(|f| {
                        difference(f, &s.positions, &reach, &mut masks, &resets)
                    });
                    if delta.is_never() {
                        if !self.detected.is_empty() {
                            let possible = difference(
                                &channel.reads,
                                &s.positions,
                                &reach,
                                &mut masks,
                                &resets,
                            );
                            games.extend(
                                possible
                                    .support()
                                    .into_iter()
                                    .filter(|v| self.detected.contains_key(*v))
                                    .map(String::from),
                            );
                        }
                    } else {
                        if !when.is_always() && deltas.insert(delta.clone()) {
                            dependencies.extend(
                                delta
                                    .support()
                                    .into_iter()
                                    .filter(|v| !mine.contains(*v))
                                    .map(String::from),
                            );
                            when = when.or(delta)
                        }
                        colour_only &= channel.kinds.iter().all(|k| *k == Output::Colour);
                        meshes.extend(&channel.meshes);
                    }
                }
            }
            let live = if when.is_never() {
                if games.is_empty() {
                    Live::Inert
                } else {
                    Live::Detected {
                        on: games.into_iter().collect(),
                    }
                }
            } else {
                let alone = *when.at(|v| self.defaults.get(v).copied().unwrap_or_default());
                let with = if alone {
                    Vec::new()
                } else {
                    dependencies.into_iter().collect()
                };
                Live::Works { with }
            };
            colour_only &= live.offered();
            readings.push(Reading {
                index,
                live,
                when,
                meshes: meshes.into_iter().collect(),
                colour_only,
            });
        }
        readings
    }
}
