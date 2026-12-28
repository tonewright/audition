//! Part numbers, implicit aliases and deterministic ownership of export components.
use super::references::{Issue, Level};
use stave_doc::Id;
use stave_intent::Intent;
use stave_piece_names::Reference;
use std::collections::{BTreeMap, BTreeSet};

/// Resolve the implicit part namespace from referenced numeric spellings only.
pub fn implicit<'a>(
    it: &Intent<'_>,
    only: Option<&str>,
    components: impl Iterator<Item = (&'a str, u32)>,
    reserved: impl Fn(&str) -> bool,
) -> BTreeMap<String, u32> {
    let Some(only) = only else {
        return BTreeMap::new();
    };
    let mut available: BTreeSet<_> = components
        .filter_map(|(mesh, n)| (mesh == only).then_some(n))
        .collect();
    for p in &it.components {
        if p.mesh
            .and_then(|id| it.string(id))
            .is_none_or(|m| m == only)
            && let Some(n) = part_number(it, it.key(p.table), p.replaces)
        {
            available.remove(&n);
        }
    }
    let mut names = BTreeMap::new();
    if available.is_empty() {
        return names;
    }
    let mut add = |name: &str, wear: bool| {
        let key = match Reference::of(name).part() {
            Some(key) => key,
            None if wear => name,
            None => return,
        };
        if let Ok(number) = key.parse::<u32>()
            && available.contains(&number)
            && key == number.to_string()
            && !reserved(key)
        {
            names.insert(key.to_owned(), number);
        }
    };
    for at in it.wears() {
        add(it.key(at), true)
    }
    for p in &it.pieces {
        add(it.key(p.table), false)
    }
    for show in it
        .options
        .iter()
        .flat_map(|o| &o.content)
        .filter_map(|c| c.show)
    {
        for name in it.strings(show) {
            add(&name, false)
        }
    }
    names
}

pub struct Inventory<'a> {
    pub meshes: &'a BTreeSet<&'a str>,
    pub components: &'a BTreeSet<(&'a str, u32)>,
}
fn part_number(it: &Intent<'_>, key: &str, replaces: Option<Id>) -> Option<u32> {
    match replaces {
        Some(id) => it.integer(id).and_then(|n| u32::try_from(n).ok()),
        None => key.parse().ok(),
    }
}

pub struct Part<'a> {
    pub name: &'a str,
    pub table: Option<Id>,
    pub mesh: Option<&'a str>,
    pub number: u32,
}

pub type Owners = BTreeMap<(String, u32), String>;

/// Explicit aliases win over implied numeric names. Ties use lexical order,
/// independent of declaration order and of the caller's map implementation.
pub fn owners<'a>(
    it: &Intent<'_>,
    only: Option<&str>,
    parts: impl IntoIterator<Item = Part<'a>>,
    inventory: Option<Inventory<'_>>,
    issues: &mut Vec<Issue>,
) -> Owners {
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_unstable_by_key(|p| (p.table.is_none(), p.name));
    let mut owners = Owners::new();
    let mut skipped = false;
    for Part {
        name,
        table,
        mesh,
        number,
    } in parts
    {
        let Some(mesh) = mesh.or(only) else {
            if let Some(at) = table
                && inventory.is_some()
            {
                issues.push(Issue::new(
                    it,
                    at,
                    "PART001",
                    format!("[part.{name}] has no unambiguous mesh in its export"),
                ));
            }
            continue;
        };
        if let (Some(at), Some(set)) = (table, &inventory)
            && set.meshes.contains(mesh)
            && !set.components.is_empty()
            && !set.components.contains(&(mesh, number))
        {
            let message = format!(
                "[part.{name}] replaces part {number} of `{mesh}`, which its export does not have"
            );
            issues.push(Issue::new(it, at, "PART002", message));
        }
        if let Some(at) = table
            && !skipped
            && inventory
                .as_ref()
                .is_some_and(|set| set.meshes.contains(mesh) && set.components.is_empty())
        {
            let mut issue = Issue::new(
                it,
                at,
                "components",
                "No component inventory to resolve part replacements.".into(),
            );
            skipped = true;
            issue.level = Level::Unknown;
            issues.push(issue);
        }
        let first = owners
            .entry((mesh.to_owned(), number))
            .or_insert_with(|| name.into());
        if let Some(at) = table
            && first != name
        {
            let message = format!(
                "[part.{name}] replaces the part [part.{first}] does, and only [part.{first}] is read"
            );
            issues.push(Issue::new(it, at, "PART003", message));
        }
    }
    owners
}

pub fn number(it: &Intent<'_>, table: Id, replaces: Option<Id>) -> Result<u32, Issue> {
    let key = it.key(table);
    part_number(it, key, replaces).ok_or_else(|| {
        let message = match replaces {
            Some(id) => format!(
                "[part.{key}] replaces {}, which is not a part's number",
                it.tree.text(id)
            ),
            None => format!("[part.{key}] has no `replaces`"),
        };
        let mut issue = Issue::new(it, table, "PART004", message);
        if let Some(id) = replaces {
            issue.span = it.tree.span(id)
        }
        issue
    })
}
