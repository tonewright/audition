use super::{Evidence, Finding, Issue};
use crate::input::{self, Scope, Value};
use stave_doc::Shape;
use stave_intent::Intent;
use std::collections::HashMap;

/// Source indexes for one review. Build only the tables its diagnostics use.
pub struct Locations<'a> {
    facts: &'a Evidence,
    words: HashMap<String, Vec<usize>>,
    switches: HashMap<String, usize>,
    pulls: HashMap<String, usize>,
    guards: HashMap<&'a tacet::Diagram<bool>, usize>,
    literals: HashMap<String, usize>,
}

impl<'a> Locations<'a> {
    pub fn new(facts: &'a Evidence, it: &Intent<'_>, issues: &[Issue]) -> Self {
        let t = &it.tree;
        let mut words = HashMap::<String, Vec<usize>>::new();
        if issues.iter().any(|i| matches!(i, Issue::Texture { .. })) {
            // Game words come from material texture inputs. A game register, ID
            // or unrelated string with the same spelling is never a use site.
            for table in it.materials.iter().filter_map(|m| m.inputs) {
                for (key, at) in t.entries(table) {
                    let mut note = |id| {
                        if let Some(game) = t.get(id, "game")
                            && let Ok(Value::Word(word, _)) =
                                input::read(it, Scope::Material, key, id)
                        {
                            words
                                .entry(word)
                                .or_default()
                                .push(t.span(game).from as usize);
                        }
                    };
                    if t.shape(at) == Shape::Array {
                        if !t.children(at).all(|row| {
                            t.get(row, "when").and_then(|id| t.string(id)).is_some()
                                && t.get(row, "value").is_some()
                        }) {
                            continue;
                        }
                        for value in t.children(at).filter_map(|row| t.get(row, "value")) {
                            note(value)
                        }
                    } else {
                        note(at)
                    }
                }
            }
            for uses in words.values_mut() {
                uses.sort_unstable();
                uses.dedup();
            }
        }
        let mut switches = HashMap::new();
        let mut guards = HashMap::new();
        let mut literals = HashMap::new();
        if issues.iter().any(|i| matches!(i, Issue::Plan(_))) {
            for o in &it.options {
                switches
                    .entry(it.key(o.table).to_ascii_lowercase())
                    .or_insert(t.key_span(o.table).from as usize);
            }
            if issues.iter().any(|i| {
                matches!(
                    i,
                    Issue::Plan(
                        Finding::SheetsNeverLive { .. }
                            | Finding::RunNeverLive { .. }
                            | Finding::ConditionNamesNothing { .. }
                    )
                )
            }) {
                for (condition, offset) in &facts.guards {
                    let first = guards.entry(condition.meaning()).or_insert(*offset);
                    *first = (*first).min(*offset);
                }
                for at in t
                    .descendants(t.root())
                    .into_iter()
                    .filter(|&id| t.key(id) == "when")
                    .chain(it.named.iter().copied())
                {
                    if let Some(text) = it.string(at) {
                        literals
                            .entry(text.into_owned())
                            .or_insert(t.span(at).from as usize);
                    }
                }
            }
        }
        let mut pulls = HashMap::new();
        if issues.iter().any(|i| matches!(i, Issue::Pull { .. })) {
            for &table in &it.sliders {
                let pull = t
                    .get(table, "drives")
                    .and_then(|d| t.children(d).find_map(|drive| t.get(drive, "pull")));
                pulls
                    .entry(t.key(table).to_ascii_lowercase())
                    .or_insert(t.span(pull.unwrap_or(table)).from as usize);
            }
        }
        Self {
            facts,
            words,
            switches,
            pulls,
            guards,
            literals,
        }
    }

    pub fn offset(&self, issue: &Issue) -> Option<usize> {
        match issue {
            Issue::Plan(f) => match f {
                Finding::SwitchNamedByNothing { variable }
                | Finding::SwitchChangesNothing { variable }
                | Finding::SwitchPositionsAlike { variable, .. } => {
                    self.switches.get(&variable.to_ascii_lowercase()).copied()
                }
                Finding::SheetsOnNothing { mesh, component } => {
                    self.facts.parts.get(mesh)?.get(component).copied()
                }
                Finding::SheetsNeverLive { when, .. }
                | Finding::RunNeverLive { when, .. }
                | Finding::ConditionNamesNothing { when, .. } => {
                    stave_condition::record::read(when)
                        .ok()
                        .and_then(|wanted| self.guards.get(wanted.meaning()).copied())
                        .or_else(|| self.literals.get(when).copied())
                }
            },
            Issue::Pull { slider, .. } => self.pulls.get(&slider.to_ascii_lowercase()).copied(),
            Issue::Texture { word, .. } => self.words.get(word)?.first().copied(),
            Issue::Observed(_) => None,
        }
    }

    pub fn related(&self, issue: &Issue) -> &[usize] {
        if let Issue::Texture { word, .. } = issue
            && let Some(uses) = self.words.get(word)
        {
            return &uses[1..];
        }
        &[]
    }
}
