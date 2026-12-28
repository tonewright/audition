//! Checks over a resolved draw plan. The caller supplies complete, ordered switch positions.
use crate::motion::{Live, Motion, Position, Switch};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use tacet::{Condition, Reach};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    pub condition: Condition,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub mesh: String,
    pub component: u32,
    pub first: u32,
    pub count: u32,
    pub guard: Guard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheets {
    pub mesh: String,
    pub component: u32,
    pub original: bool,
    pub removed: bool,
    pub runs: usize,
    /// One entry per assignment. None is an unconditional assignment.
    pub assignments: Vec<Option<Guard>>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub motion: Motion,
    pub gates: Vec<Guard>,
    pub reads: BTreeSet<String>,
    pub defaults: BTreeSet<String>,
    pub runs: Vec<Run>,
    pub sheets: Vec<Sheets>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    SwitchNamedByNothing {
        variable: String,
    },
    SwitchChangesNothing {
        variable: String,
    },
    SwitchPositionsAlike {
        variable: String,
        first: usize,
        second: usize,
    },
    ConditionNamesNothing {
        variable: String,
        when: String,
    },
    RunNeverLive {
        mesh: String,
        component: u32,
        first: u32,
        count: u32,
        when: String,
    },
    SheetsNeverLive {
        mesh: String,
        component: u32,
        when: String,
    },
    SheetsOnNothing {
        mesh: String,
        component: u32,
    },
}

impl Finding {
    pub fn code(&self) -> &'static str {
        match self {
            Self::SwitchNamedByNothing { .. } => "SWITCH001",
            Self::SwitchChangesNothing { .. } => "SWITCH002",
            Self::SwitchPositionsAlike { .. } => "SWITCH003",
            Self::ConditionNamesNothing { .. } => "SWITCH004",
            Self::RunNeverLive { .. } => "DRAW001",
            Self::SheetsNeverLive { .. } => "DRAW002",
            Self::SheetsOnNothing { .. } => "DRAW003",
        }
    }
}

impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SwitchNamedByNothing { variable } => write!(
                f,
                "{variable} changes nothing: no choice of it shows, hides or wears anything, and no `when` reads it"
            ),
            Self::SwitchChangesNothing { variable } => {
                write!(f, "${variable} draws the same at every value it cycles")
            }
            Self::SwitchPositionsAlike {
                variable,
                first,
                second,
            } => write!(
                f,
                "${variable} draws the same at positions {first} and {second}"
            ),
            Self::ConditionNamesNothing { variable, when } => write!(
                f,
                "${variable} is named by `{when}` and declared by nothing"
            ),
            Self::RunNeverLive {
                mesh,
                component,
                first,
                count,
                when,
            } => write!(
                f,
                "{mesh} part {component}: [{first}, {count}] is never live -- {when}"
            ),
            Self::SheetsNeverLive {
                mesh,
                component,
                when,
            } => write!(
                f,
                "{mesh} part {component}: sheets that are never live -- {when}"
            ),
            Self::SheetsOnNothing { mesh, component } => write!(
                f,
                "{mesh} part {component} is drawn by nothing, so its sheets are never seen"
            ),
        }
    }
}

#[derive(Default)]
pub struct Analysis {
    pub findings: Vec<Finding>,
    pub incomplete: Vec<String>,
}

fn fold(name: &str) -> String {
    name.to_ascii_lowercase()
}

// Host sampling includes concrete buffers and assigned sheets. A match alone
// cannot prove equivalence for a pass, layer or conditional texture.
fn pair(motion: &Motion, s: &Switch, states: &[usize]) -> Option<(usize, usize)> {
    if states.iter().all(|v| Some(v) == states.first()) {
        return None;
    }
    let mut counts = HashMap::new();
    for state in states {
        *counts.entry(*state).or_insert(0usize) += 1;
    }
    if counts.len() == states.len() {
        return None;
    }
    let mine: HashSet<_> = s.variables.iter().map(|v| fold(v)).collect();
    let channels: Vec<_> = motion
        .channels
        .iter()
        // Two branches can issue the exact same draw, including opacity.
        // Branch identity alone is irrelevant once its entire guard is fixed.
        .filter(|c| {
            c.kinds.len() != 1
                || !c.kinds.contains(&crate::motion::Output::Run)
                || c.reads.tests(|v| !mine.contains(&fold(v)))
        })
        .filter(|c| c.reads.tests(|v| mine.contains(&fold(v))))
        .collect();
    let mut first = HashMap::new();
    let mut result = None;
    for (i, (&state, pos)) in states.iter().zip(&s.positions).enumerate() {
        if counts[&state] == 1 {
            continue;
        }
        let outputs: Vec<_> = channels
            .iter()
            .map(|c| crate::motion::select(&c.reads, pos))
            .collect();
        let a = *first.entry((state, outputs)).or_insert(i);
        if a != i && result.is_none_or(|old| (a + 1, i + 1) < old) {
            result = Some((a + 1, i + 1))
        }
    }
    result
}

struct Dependencies {
    read: HashSet<String>,
    external: HashSet<String>,
    gates: HashMap<String, Vec<usize>>,
    support: Vec<Vec<String>>,
}

impl Dependencies {
    fn new(plan: &Plan) -> Self {
        let mut read: HashSet<_> = plan.reads.iter().map(|s| fold(s)).collect();
        let mut external: HashSet<_> = plan.motion.shader_inputs.iter().map(|s| fold(s)).collect();
        for s in &plan.motion.switches {
            external.extend(s.guard_reads.iter().map(|s| fold(s)));
            if !s.effects.is_empty() {
                read.insert(fold(&s.variable));
            }
        }
        read.extend(external.iter().cloned());
        let mut gates: HashMap<String, Vec<usize>> = HashMap::new();
        let mut support = Vec::with_capacity(plan.gates.len());
        for g in &plan.gates {
            let vars: Vec<_> = g.condition.variables().into_iter().map(fold).collect();
            for var in &vars {
                read.insert(var.clone());
                gates.entry(var.clone()).or_default().push(support.len());
            }
            support.push(vars);
        }
        Self {
            read,
            external,
            gates,
            support,
        }
    }

    fn comparable(&self, s: &Switch) -> bool {
        // Sampling only sees draws and sheets. Effects outside that sample
        // rule out an equivalence claim before invoking the host.
        if s.positions.len() < 2
            || !s.effects.is_empty()
            || !s.weights.is_empty()
            || s.variables.iter().any(|v| self.external.contains(&fold(v)))
        {
            return false;
        }
        let owned: HashSet<_> = s.variables.iter().map(|v| fold(v)).collect();
        let mut touched = HashSet::new();
        for &i in owned.iter().filter_map(|v| self.gates.get(v)).flatten() {
            if touched.insert(i) && !self.support[i].iter().all(|v| owned.contains(v)) {
                return false;
            }
        }
        !touched.is_empty()
    }
}

impl Plan {
    pub fn validate(&self) -> Result<(), String> {
        for switch in &self.motion.switches {
            if switch.variable.is_empty()
                || !switch
                    .variables
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case(&switch.variable))
            {
                return Err("A switch must list its own variable.".into());
            }
            let mut keys = None;
            for position in &switch.positions {
                let mut assigned = HashSet::new();
                if position.is_empty()
                    || position.iter().any(|(key, _)| !assigned.insert(fold(key)))
                {
                    return Err(format!(
                        "Empty or duplicate assignment in {:?}.",
                        switch.variable
                    ));
                }
                if keys.as_ref().is_some_and(|first| *first != assigned) {
                    return Err(format!(
                        "Inconsistent assignments in {:?}.",
                        switch.variable
                    ));
                }
                keys = Some(assigned);
            }
            if switch.positions.iter().flatten().any(|(name, value)| {
                !switch
                    .variables
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case(name))
                    || !self
                        .motion
                        .domains
                        .get(&fold(name))
                        .is_some_and(|values| values.contains(value))
            }) {
                return Err(format!(
                    "Invalid or missing position domain for {:?}.",
                    switch.variable
                ));
            }
        }
        Ok(())
    }

    /// Record equivalence classes of exact visual states. No file names or asset bytes
    /// are needed for replay. A shared guard prevents a default-only comparison.
    pub fn sample<T: PartialEq>(&mut self, mut draw: impl FnMut(&Position) -> T) {
        let deps = Dependencies::new(self);
        for s in &mut self.motion.switches {
            s.states = None;
            if !deps.comparable(s) {
                continue;
            }
            let mut seen: Vec<T> = Vec::new();
            s.states = Some(
                s.positions
                    .iter()
                    .map(|p| {
                        let output = draw(p);
                        seen.iter()
                            .position(|old| *old == output)
                            .unwrap_or_else(|| {
                                seen.push(output);
                                seen.len() - 1
                            })
                    })
                    .collect(),
            );
        }
    }

    pub fn analyze(&self) -> Analysis {
        let spell = |guard: &Guard| {
            if !guard.text.is_empty() {
                return guard.text.clone();
            }
            let names = self
                .motion
                .switches
                .iter()
                .flat_map(|s| &s.variables)
                .chain(&self.defaults);
            stave_condition::record::exact(&guard.condition, names.map(String::as_str))
        };
        let deps = Dependencies::new(self);
        let mut result = Analysis::default();
        let out = &mut result.findings;
        let inert: HashSet<_> = self
            .motion
            .readings()
            .into_iter()
            .filter(|r| r.live == Live::Inert)
            .map(|r| fold(&self.motion.switches[r.index].variable))
            .collect();
        let mut asked = HashSet::new();
        for s in &self.motion.switches {
            let key = fold(&s.variable);
            if !asked.insert(key.clone()) {
                continue;
            }
            let variable = s.variable.clone();
            if !s.variables.iter().any(|v| deps.read.contains(&fold(v))) && s.weights.is_empty() {
                out.push(Finding::SwitchNamedByNothing { variable });
            } else if s.positions.len() > 1 && inert.contains(&key) {
                out.push(Finding::SwitchChangesNothing { variable });
            } else if deps.comparable(s) {
                match &s.states {
                    Some(states) if states.len() == s.positions.len() => {
                        if let Some((first, second)) = pair(&self.motion, s, states) {
                            out.push(Finding::SwitchPositionsAlike {
                                variable,
                                first,
                                second,
                            })
                        }
                    }
                    _ => result.incomplete.push(variable),
                }
            }
        }
        let mut held: HashSet<_> = self.defaults.iter().map(|v| fold(v)).collect();
        held.extend(
            self.motion
                .switches
                .iter()
                .flat_map(|s| s.variables.iter().map(|v| fold(v))),
        );
        for g in &self.gates {
            if g.condition.is_always() {
                continue;
            }
            for v in g.condition.variables() {
                if v.contains('\\') && held.insert(fold(v)) {
                    out.push(Finding::ConditionNamesNothing {
                        variable: v.to_string(),
                        when: spell(g),
                    })
                }
            }
        }
        // A runtime default does not establish a variable's domain. Unknown axes
        // can be driven by the host and cannot prove an assignment unreachable.
        let mut positions = std::collections::BTreeMap::<_, BTreeSet<_>>::new();
        for s in &self.motion.switches {
            for (name, value) in s.positions.iter().flatten() {
                positions.entry(fold(name)).or_default().insert(*value);
            }
        }
        // A position may only be available on startup. A default for an unrelated
        // variable is still no proof that an external producer cannot change it.
        for (name, values) in &mut positions {
            values.extend(self.motion.domains.get(name).into_iter().flatten().copied());
            values.extend(self.motion.defaults.get(name).copied());
        }
        let reach = Reach::new(
            positions
                .iter()
                .map(|(key, vs)| (key.clone(), vs.iter().copied())),
        );
        let dead = |g: &Guard| {
            g.condition
                .variables()
                .iter()
                .all(|v| positions.contains_key(&fold(v)))
                && reach.never(g.condition.meaning())
        };
        for r in &self.runs {
            if dead(&r.guard) {
                out.push(Finding::RunNeverLive {
                    mesh: r.mesh.clone(),
                    component: r.component,
                    first: r.first,
                    count: r.count,
                    when: spell(&r.guard),
                })
            }
        }
        for s in &self.sheets {
            if s.removed || s.assignments.is_empty() {
                continue;
            }
            if !s.original && s.runs == 0 {
                out.push(Finding::SheetsOnNothing {
                    mesh: s.mesh.clone(),
                    component: s.component,
                });
            } else {
                for g in s.assignments.iter().flatten().filter(|g| dead(g)) {
                    out.push(Finding::SheetsNeverLive {
                        mesh: s.mesh.clone(),
                        component: s.component,
                        when: spell(g),
                    })
                }
            }
        }
        result
    }
}
