//! Facts obtained by a host while loading a single native snapshot.
use crate::plan::{Finding, Plan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const RUNTIME_FACTS_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub first: u32,
    pub count: u32,
    pub buffer: u32,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observations {
    pub exported: BTreeMap<String, BTreeSet<Range>>,
    pub records: Vec<(String, Option<Range>)>,
    pub builds: BTreeSet<u64>,
    pub read_error: Option<String>,
}

impl Observations {
    pub fn issues(&self) -> Vec<String> {
        if let Some(error) = &self.read_error {
            return vec![error.clone()];
        }
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for (mesh, part) in &self.records {
            if !seen.insert((mesh, part)) {
                continue;
            }
            if self
                .exported
                .get(mesh)
                .is_some_and(|ranges| part.is_none_or(|p| ranges.contains(&p)))
            {
                continue;
            }
            out.push(match part {
                None => format!("the export has no mesh `{mesh}`"),
                Some(p) => {
                    let suffix = if p.buffer == 0 {
                        String::new()
                    } else {
                        format!(" of buffer {}", p.buffer)
                    };
                    format!(
                        "mesh `{mesh}` has no component replacing [{}, {}]{suffix}",
                        p.first, p.count
                    )
                }
            });
        }
        if self.builds.len() > 1 {
            out.push(format!("levels of {} builds of the game; an earlier build's are carried until the current one's replace them",self.builds.len()));
        }
        out
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pulls {
    pub meshes: Vec<BTreeSet<String>>,
    pub requests: Vec<(String, Vec<String>)>,
    pub current: Option<String>,
    pub baked: Option<String>,
    /// Per-slider refusals from the geometry compiler for the baked input.
    pub refusals: Vec<(String, String)>,
}

/// Find the meshes containing the complete garment, in source order.
pub fn holding(
    count: usize,
    pieces: &[String],
    has: impl Fn(usize, &str) -> bool,
) -> Result<Vec<usize>, String> {
    let mut group: Vec<_> = (0..count).collect();
    for piece in pieces {
        group.retain(|&mesh| has(mesh, piece));
        if group.is_empty() && !(0..count).any(|mesh| has(mesh, piece)) {
            return Err(format!("no piece of this mod is called `{piece}`"));
        }
    }
    if group.is_empty() {
        Err("its pieces are in two meshes, and a garment is pulled as one".into())
    } else {
        Ok(group)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Matches {
    None,
    One,
    Several,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Textures {
    pub object: String,
    pub lookups: Vec<(String, Matches)>,
}

/// The snapshot's fingerprint binds both text records. The host refreshes this
/// evidence after changes to the game, profile, compiler or observed data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub schema: u32,
    pub runtime: String,
    pub fingerprint: String,
    pub plan: Option<Plan>,
    pub observed: Option<Observations>,
    pub pulls: Option<Pulls>,
    pub textures: Option<Textures>,
    /// Internal variable to author-facing switch key.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Byte offsets in the description for source conditions and components.
    #[serde(default)]
    pub guards: Vec<(tacet::Condition, usize)>,
    #[serde(default)]
    pub parts: BTreeMap<String, BTreeMap<u32, usize>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Issue {
    Plan(Finding),
    Observed(String),
    Pull { slider: String, why: String },
    Texture { object: String, word: String },
}
impl Issue {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Plan(f) => f.code(),
            Self::Observed(_) => "OBSERVED001",
            Self::Pull { .. } => "PULL001",
            Self::Texture { .. } => "TEXTURE001",
        }
    }
}

#[derive(Default)]
pub struct Review {
    pub issues: Vec<Issue>,
    pub skipped: Vec<(&'static str, String)>,
}

impl Evidence {
    pub fn new(runtime: String, description: &str, export: &str) -> Self {
        Self {
            schema: RUNTIME_FACTS_SCHEMA,
            runtime,
            fingerprint: crate::fingerprint(description, export),
            plan: None,
            observed: None,
            pulls: None,
            textures: None,
            names: BTreeMap::new(),
            guards: Vec::new(),
            parts: BTreeMap::new(),
        }
    }

    fn rename(&self, finding: &mut Finding) {
        match finding {
            Finding::SwitchNamedByNothing { variable }
            | Finding::SwitchChangesNothing { variable }
            | Finding::SwitchPositionsAlike { variable, .. }
            | Finding::ConditionNamesNothing { variable, .. } => {
                if let Some(key) = self.names.get(variable) {
                    variable.clone_from(key)
                }
            }
            _ => {}
        }
    }

    /// Byte offset in the description, if this fact has an author-facing source.
    pub fn offset(&self, issue: &Issue, intent: &stave_intent::Intent<'_>) -> Option<usize> {
        let tree = &intent.tree;
        let literal = |text: &str| {
            tree.descendants(tree.root())
                .into_iter()
                .find(|at| tree.string(*at).as_deref() == Some(text))
                .map(|at| tree.span(at).from as usize)
        };
        match issue {
            Issue::Plan(f) => match f {
                Finding::SwitchNamedByNothing { variable }
                | Finding::SwitchChangesNothing { variable }
                | Finding::SwitchPositionsAlike { variable, .. } => intent
                    .options
                    .iter()
                    .find(|o| intent.key(o.table).eq_ignore_ascii_case(variable))
                    .map(|o| tree.key_span(o.table).from as usize),
                Finding::SheetsOnNothing { mesh, component } => {
                    self.parts.get(mesh)?.get(component).copied()
                }
                Finding::SheetsNeverLive { when, .. }
                | Finding::RunNeverLive { when, .. }
                | Finding::ConditionNamesNothing { when, .. } => {
                    stave_condition::record::read(when)
                        .ok()
                        .and_then(|wanted| {
                            self.guards
                                .iter()
                                .filter(|(cond, _)| *cond == wanted)
                                .map(|(_, offset)| *offset)
                                .min()
                        })
                        .or_else(|| literal(when))
                }
            },
            Issue::Pull { slider, .. } => {
                let table = intent
                    .sliders
                    .iter()
                    .copied()
                    .find(|&at| tree.key(at).eq_ignore_ascii_case(slider))?;
                let pull = tree.get(table, "drives").and_then(|drives| {
                    tree.children(drives)
                        .into_iter()
                        .find_map(|drive| tree.get(drive, "pull"))
                });
                Some(tree.span(pull.unwrap_or(table)).from as usize)
            }
            Issue::Texture { word, .. } => literal(word),
            Issue::Observed(_) => None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema != RUNTIME_FACTS_SCHEMA
            || self.runtime.trim().is_empty()
            || self.fingerprint.parse::<blake3::Hash>().is_err()
        {
            return Err(format!(
                "Expected runtime facts schema {RUNTIME_FACTS_SCHEMA} with a build and input fingerprint."
            ));
        }
        if let Some(p) = &self.plan {
            p.validate()?;
        }
        Ok(())
    }

    pub fn review(&self, fingerprint: &str, include_plan: bool) -> Review {
        let mut r = Review::default();
        if let Err(why) = self.validate() {
            r.skipped.push(("runtime", why));
            return r;
        }
        if self.fingerprint != fingerprint {
            r.skipped.push((
                "runtime",
                "Runtime facts are stale for these description and export bytes.".into(),
            ));
            return r;
        }
        if include_plan {
            if let Some(plan) = &self.plan {
                let review = plan.analyze();
                for name in review.incomplete {
                    r.skipped.push((
                        "positions",
                        format!("Incomplete visual states for {name:?}."),
                    ));
                }
                r.issues.extend(review.findings.into_iter().map(|mut f| {
                    self.rename(&mut f);
                    Issue::Plan(f)
                }));
            } else {
                r.skipped.push(("plan", "No resolved draw plan.".into()))
            }
        }
        if let Some(observed) = &self.observed {
            r.issues
                .extend(observed.issues().into_iter().map(Issue::Observed));
        } else {
            r.skipped
                .push(("observations", "No observed record inventory.".into()))
        }
        if let Some(p) = &self.pulls {
            let mut seen = HashSet::new();
            for (slider, pieces) in &p.requests {
                if let Err(why) =
                    holding(p.meshes.len(), pieces, |i, name| p.meshes[i].contains(name))
                    && seen.insert((slider, why.clone()))
                {
                    r.issues.push(Issue::Pull {
                        slider: slider.clone(),
                        why,
                    })
                }
            }
            if p.baked.is_some() && p.current == p.baked {
                for (slider, why) in &p.refusals {
                    if p.requests
                        .iter()
                        .any(|(s, _)| s.eq_ignore_ascii_case(slider))
                        && seen.insert((slider, why.clone()))
                    {
                        r.issues.push(Issue::Pull {
                            slider: slider.clone(),
                            why: why.clone(),
                        });
                    }
                }
            } else if !p.requests.is_empty() {
                r.skipped
                    .push(("pulls", "No matching baked pull index.".into()))
            }
        } else {
            r.skipped.push(("pulls", "No pull inventory.".into()))
        }
        if let Some(t) = &self.textures {
            let ambiguous: BTreeSet<_> = t
                .lookups
                .iter()
                .filter(|(_, count)| !matches!(count, Matches::One))
                .map(|(word, _)| word)
                .collect();
            r.issues
                .extend(ambiguous.into_iter().map(|word| Issue::Texture {
                    object: t.object.clone(),
                    word: word.clone(),
                }));
        } else {
            r.skipped
                .push(("textures", "No game texture lookups.".into()))
        }
        r
    }
}
