//! Conditions governing the visibility of an exported piece.
use stave_piece_names::Statements;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};
use tacet::{Compare, Condition, Term};

pub fn chosen(variable: &str, values: &[i32]) -> Condition {
    Condition::from_clauses(
        values
            .iter()
            .map(|&value| {
                vec![Term {
                    variable: variable.into(),
                    compare: Compare::Eq,
                    value,
                }]
            })
            .collect(),
    )
}

/// One switch in declaration order and the pieces each choice shows.
pub struct Shows<'a> {
    pub variable: &'a str,
    pub order: &'a [i32],
    pub names: &'a BTreeMap<i32, Vec<String>>,
}

type Choices = Vec<(usize, Vec<i32>)>;
type Placed = Option<Option<Rc<Condition>>>;

pub struct Visibility<'a> {
    switches: Vec<Shows<'a>>,
    by_choice: Statements<'a, Vec<(usize, i32)>>,
    guards: Statements<'a, Condition>,
    cache: RefCell<HashMap<Choices, Placed>>,
}

impl<'a> Visibility<'a> {
    pub fn new(
        switches: impl Iterator<Item = Shows<'a>>,
        guards: impl Iterator<Item = (&'a str, Condition)>,
    ) -> Self {
        let mut selections = HashMap::<_, Vec<_>>::new();
        let switches: Vec<_> = switches.collect();
        for (index, switch) in switches.iter().enumerate() {
            for (&value, names) in switch.names {
                for name in names {
                    selections
                        .entry(name.as_str())
                        .or_default()
                        .push((index, value));
                }
            }
        }
        Self {
            switches,
            by_choice: Statements::of(selections),
            guards: Statements::of(guards),
            cache: RefCell::default(),
        }
    }

    pub fn shown(&self, part: Option<&str>, name: &str) -> [Option<&Vec<(usize, i32)>>; 2] {
        let [qualified, bare, ..] = self.by_choice.for_piece(part, name);
        [qualified, bare]
    }

    pub fn names(&self, part: Option<&str>, name: &str) -> bool {
        self.shown(part, name).into_iter().any(|v| v.is_some())
            || self
                .guards
                .for_piece(part, name)
                .into_iter()
                .any(|v| v.is_some())
    }

    fn choices(&self, part: Option<&str>, name: &str) -> Choices {
        let mut choices = Choices::new();
        for &(at, value) in self.shown(part, name).into_iter().flatten().flatten() {
            if let Some((_, values)) = choices.iter_mut().find(|(i, _)| *i == at) {
                if !values.contains(&value) {
                    values.push(value)
                }
            } else {
                choices.push((at, vec![value]))
            }
        }
        choices.sort_by_key(|(at, _)| *at);
        for (at, values) in &mut choices {
            values.sort_by_key(|v| self.switches[*at].order.iter().position(|x| x == v));
        }
        choices
    }

    /// The folder checker needs only reachability. Without a piece guard each
    /// independent switch has at least one choice that shows the piece.
    pub fn visible(&self, part: Option<&str>, name: &str) -> bool {
        if self.guards.is_empty() {
            return true;
        }
        let mut guards = self.guards.for_piece(part, name).into_iter().flatten();
        let Some(first) = guards.next() else {
            return true;
        };
        let choices = self.choices(part, name);
        !self.guarded(&choices, first, guards).is_never()
    }

    /// The outer option excludes impossible runs. An inner None is unconditional.
    pub fn when(&self, part: Option<&str>, name: &str) -> Placed {
        if self.by_choice.is_empty() && self.guards.is_empty() {
            return Some(None);
        }
        let choices = self.choices(part, name);
        let mut guards = self.guards.for_piece(part, name).into_iter().flatten();
        let Some(first) = guards.next() else {
            if choices.is_empty() {
                return Some(None);
            }
            return self
                .cache
                .borrow_mut()
                .entry(choices)
                .or_insert_with_key(|choices| placed(self.condition(choices)))
                .clone();
        };
        placed(self.guarded(&choices, first, guards))
    }

    fn guarded<'g>(
        &self,
        choices: &Choices,
        first: &Condition,
        guards: impl Iterator<Item = &'g Condition>,
    ) -> Condition {
        let start = if choices.is_empty() {
            first.clone()
        } else {
            self.condition(choices).and(first)
        };
        guards.fold(start, |c, g| c.and(g))
    }

    // Choices on one switch are alternatives. Independent switches all have to match.
    fn condition(&self, choices: &Choices) -> Condition {
        choices.iter().fold(Condition::always(), |c, (at, values)| {
            c.and(&chosen(self.switches[*at].variable, values))
        })
    }
}
fn placed(c: Condition) -> Placed {
    (!c.is_never()).then(|| (!c.is_always()).then(|| Rc::new(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reachability_agrees_with_placed_conditions_without_expanding_choice_only_runs() {
        let names = BTreeMap::from([(0, vec!["Coat/Cape".into()]), (1, vec!["Lining".into()])]);
        let switches = [Shows {
            variable: "mode",
            order: &[0, 1],
            names: &names,
        }];
        let index = Visibility::new(
            switches.into_iter(),
            [("Cape", chosen("mode", &[1]))].into_iter(),
        );
        assert!(index.visible(Some("Coat"), "Lining"));
        assert!(index.cache.borrow().is_empty());
        for (part, piece, expected) in [
            ("Coat", "Cape", false),
            ("Other", "Cape", true),
            ("Coat", "Lining", true),
            ("Coat", "Trim", true),
        ] {
            assert_eq!(index.visible(Some(part), piece), expected);
            assert_eq!(index.when(Some(part), piece).is_some(), expected);
        }
        assert_eq!(index.cache.borrow().len(), 1);
    }
}
