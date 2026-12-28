use crate::references::Issue;
use stave_doc::{Id, Tree};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

/// Resolve named role values at the declaration. Direct files and indirect
/// values retain their folder context for the caller's file checks.
pub fn sheets(
    it: &Intent<'_>,
    drawn: impl Fn(&str) -> bool,
    mut other: impl FnMut(Option<&str>, Id),
    issues: &mut Vec<Issue>,
) {
    let t = &it.tree;
    let mut visit = |owner: Option<&str>, id| {
        if let Some(value) = it.string(id)
            && crate::input::picture(value.trim())
        {
            let name = value.trim();
            if !drawn(name) {
                let why = format!(
                    "no `[render]` draws `{name}`: a sheet is a file of the mod, or a texture a `[render]` draws `into`"
                );
                let mut issue = Issue::new(it, id, "TEXTURE002", why);
                issue.span = t.span(id);
                issues.push(issue);
            }
        } else {
            other(owner, id)
        }
    };
    for part in &it.components {
        for &id in &part.roles {
            visit(Some(it.key(part.table)), id)
        }
    }
    for mat in &it.materials {
        for &id in &mat.roles {
            visit(None, id)
        }
    }
    for wear in it.wears().filter(|&id| t.is_table(id)) {
        for (key, id) in t.entries(wear) {
            if texture_words::TextureWord::of_key(key).is_some() {
                visit(Some(it.key(wear)), id)
            }
        }
    }
}

/// A persistent buffer in an export is a set of float4 rows, never a file-backed stream.
fn kept_name(t: &Tree<'_>, row: Id) -> Option<String> {
    let field = |key: &str| t.string(t.get(row, key)?);
    let rows = u32::try_from(t.integer(t.get(row, "rows")?)?).ok()?;
    if rows == 0
        || field("whose")? != "body"
        || field("format")? != "R32G32B32A32_FLOAT"
        || t.get(row, "start").is_some()
        || t.get(row, "kind")
            .is_some_and(|id| t.string(id).as_deref() != Some("buffer"))
        || t.get(row, "readers").is_some_and(|readers| {
            t.children(readers)
                .any(|reader| t.get(reader, "material").is_none())
        })
    {
        return None;
    }
    Some(field("name")?.into_owned())
}

/// Only buffers used by an exported pass are retained when the mesh is loaded.
/// An invalid output table cannot claim any of its writes.
pub fn kept_in_export(t: &Tree<'_>, resources: &[Id], passes: &[Id]) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for &pass in passes {
        if let Some(reads) = t.get(pass, "reads") {
            for (register, value) in t.entries(reads) {
                if crate::input::compute_texture(register)
                    && let Some(name) = t.string(value)
                {
                    used.insert(name);
                }
            }
        }
        if let Some(writes) = t.get(pass, "writes")
            && t.entries(writes).all(|(register, value)| {
                crate::input::compute_output(register) && t.string(value).is_some()
            })
        {
            used.extend(t.entries(writes).filter_map(|(_, id)| t.string(id)));
        }
    }
    resources
        .iter()
        .filter_map(|&row| kept_name(t, row))
        .filter(|n| used.contains(n.as_str()))
        .collect()
}

#[derive(Clone)]
pub struct PassRead {
    pub at: Id,
    pub register: String,
    pub name: String,
}

/// A named dispatch input can only read a persistent buffer on the selected mesh.
/// Ask the host for that inventory once, even when several passes share a mesh.
#[derive(Default)]
pub struct PassBuffers(BTreeMap<usize, BTreeSet<String>>);

impl PassBuffers {
    pub fn problem(
        &mut self,
        mesh: usize,
        read: &PassRead,
        kept: impl FnOnce() -> BTreeSet<String>,
    ) -> Option<String> {
        let buffers = self.0.entry(mesh).or_insert_with(kept);
        (!buffers.contains(&read.name)).then(|| {
            format!(
                "`inputs.{}` reads `{}`, which is not a buffer kept at the body on this mesh",
                read.register, read.name
            )
        })
    }
    pub fn check(
        &mut self,
        it: &Intent<'_>,
        mesh: usize,
        reads: &[PassRead],
        kept: impl Fn() -> BTreeSet<String>,
        issues: &mut Vec<Issue>,
    ) {
        for read in reads {
            if let Some(why) = self.problem(mesh, read, &kept) {
                let mut issue = Issue::new(it, read.at, "INPUT001", why);
                issue.span = it.tree.span(read.at);
                issues.push(issue);
            }
        }
    }
}
