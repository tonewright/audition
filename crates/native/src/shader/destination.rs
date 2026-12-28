//! Fold equivalent spellings before a host can overwrite an earlier binding.
use super::{Fault, input};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use std::collections::BTreeMap;
use tacet::{Condition, Rows};

pub(super) struct Destination {
    pub first: Id,
    aliases: Vec<Id>,
}

pub(super) fn groups(tree: &Tree<'_>, table: Id) -> Vec<Destination> {
    let mut groups = Vec::<Destination>::with_capacity(tree.len(table));
    let mut positions = BTreeMap::new();
    for (name, id) in tree.entries(table) {
        if let Some(key) = input::key(name) {
            let at = *positions.entry(key).or_insert(groups.len());
            if let Some(group) = groups.get_mut(at) {
                group.aliases.push(id);
                continue;
            }
        }
        groups.push(Destination {
            first: id,
            aliases: Vec::new(),
        });
    }
    groups
}

impl Destination {
    pub fn entries(&self) -> impl Iterator<Item = Id> + '_ {
        std::iter::once(self.first).chain(self.aliases.iter().copied())
    }

    pub fn bind<T: PartialEq + Clone>(
        &self,
        it: &Intent<'_>,
        field: &str,
        mut guard: impl FnMut(Id) -> Result<Option<Condition>, String>,
        mut fault: impl FnMut(Id, &'static str, String, Option<Id>),
        mut value: impl FnMut(Id, Id) -> Option<T>,
    ) -> Option<Rows<T>> {
        let t = &it.tree;
        let mut read = |at| {
            rows(
                it,
                at,
                &format!("{field}.{}", t.key(at)),
                &mut guard,
                &mut |id, why| fault(id, "ROWS001", why, None),
                |id, _| value(at, id),
            )
        };
        if self.aliases.is_empty() {
            return read(self.first);
        }
        let aliases: Vec<_> = self
            .entries()
            .filter_map(|at| read(at).map(|bound| (at, bound)))
            .collect();
        let combined = aliases
            .iter()
            .flat_map(|(_, bound)| bound.rows().iter().cloned())
            .collect();
        if let Some(valid) = Rows::of(combined) {
            return (aliases.len() == self.aliases.len() + 1).then_some(valid);
        }
        // Only a rejected set needs a second pass to find the two conflicting keys.
        for (i, (at, right)) in aliases.iter().enumerate() {
            for (before, left) in &aliases[..i] {
                if !right.rows().iter().any(|(when, held)| {
                    left.rows()
                        .iter()
                        .any(|(other, old)| old != held && when.meets(other))
                }) {
                    continue;
                }
                fault(
                    *at,
                    "ROWS002",
                    format!(
                        "`{field}.{}` and `{field}.{}` assign different values to the same destination in the same state. Keep one value or use mutually exclusive conditions.",
                        t.key(*before),
                        t.key(*at)
                    ),
                    Some(*before),
                );
                return None;
            }
        }
        None
    }
}

/// Bind only rows that agree on every intersecting state. Hosts resolve
/// conditions and typed values in their own namespaces.
pub fn rows<T: PartialEq>(
    it: &Intent<'_>,
    at: Id,
    key: &str,
    mut condition: impl FnMut(Id) -> Result<Option<Condition>, String>,
    fault: &mut Fault<'_>,
    mut value: impl FnMut(Id, &mut Fault<'_>) -> Option<T>,
) -> Option<Rows<T>> {
    let t = &it.tree;
    if t.shape(at) != Shape::Array {
        return value(at, fault).map(Rows::always);
    }
    let mut resolved = Vec::with_capacity(t.len(at));
    let mut complete = true;
    for row in t.children(at) {
        let (Some(when), Some(held)) = (t.get(row, "when"), t.get(row, "value")) else {
            fault(
                row,
                format!("`{key}` has a row that is not `{{ when, value }}`"),
            );
            complete = false;
            continue;
        };
        let guard = condition(when)
            .map_err(|why| fault(when, format!("`{key}`'s `when` {why}")))
            .ok()
            .flatten();
        match (guard, value(held, fault)) {
            (Some(guard), Some(value)) => resolved.push((guard, value)),
            _ => complete = false,
        }
    }
    let rows = Rows::of(resolved);
    if rows.is_none() {
        fault(
            at,
            format!("`{key}` has rows of different values that hold at one state"),
        );
    }
    rows.filter(|_| complete)
}
