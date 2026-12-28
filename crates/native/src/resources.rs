//! Resolve declarations before binding writers. The host commits a writer only
//! after it has accepted the entire pass or render.
use crate::references::Issue;
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

/// Native texture dimensions and simultaneous render target count.
pub const MAX_SIDE: u32 = 16384;
pub const MAX_TARGETS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub enum Size {
    Texture([u32; 2]),
    Buffer(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Resource {
    pub size: Size,
    /// An omitted format uses the runtime default for the resource kind.
    pub format: Option<u32>,
}

#[derive(Default)]
pub struct Inventory {
    textures: BTreeMap<String, (Id, Option<Resource>)>,
    buffers: BTreeMap<String, (Id, Option<Resource>)>,
    renders: BTreeSet<String>,
    passes: BTreeSet<String>,
}

pub fn dimensions(it: &Intent<'_>, at: Id) -> Result<[u32; 2], String> {
    let t = &it.tree;
    let read = || {
        if t.shape(at) != Shape::Array || t.len(at) != 2 {
            return None;
        }
        let mut sides = t.children(at).map(|id| {
            u32::try_from(t.integer(id)?)
                .ok()
                .filter(|n| (1..=MAX_SIDE).contains(n))
        });
        Some([sides.next()??, sides.next()??])
    };
    read().ok_or_else(|| format!("`size` is not `[width, height]`, each 1 to {MAX_SIDE}"))
}

fn resource(
    it: &Intent<'_>,
    table: Id,
    size: Result<Size, (Id, String)>,
    format: Option<Id>,
    kind: &str,
    issues: &mut Vec<Issue>,
) -> Option<Resource> {
    let mut fail = |at, why: String| {
        let mut issue = Issue::new(
            it,
            at,
            "RESOURCE001",
            format!("[{kind}.{}]'s {why}", it.key(table)),
        );
        if at != table {
            issue.span = it.tree.span(at)
        }
        issues.push(issue.ignored());
    };
    let size = size.map_err(|(at, why)| fail(at, why)).ok();
    let format = if let Some(at) = format {
        let Some(parsed) = it
            .string(at)
            .and_then(|word| dxgi_family::Element::parse(&word))
        else {
            let item = if kind == "texture" {
                "a texture takes"
            } else {
                "a buffer's rows take"
            };
            fail(
                at,
                format!(
                    "`format` is `{}`, no format of whole-byte channels {item}",
                    it.text(at)
                ),
            );
            return None;
        };
        Some(parsed.dxgi())
    } else {
        None
    };
    Some(Resource {
        size: size?,
        format,
    })
}

impl Inventory {
    pub fn read(it: &Intent<'_>, issues: &mut Vec<Issue>) -> Self {
        let mut catalog = Self::default();
        for t in &it.textures {
            let size = match t.size {
                Some(at) => dimensions(it, at)
                    .map(Size::Texture)
                    .map_err(|why| (at, why)),
                None => Err((t.table, "no `size` specified".into())),
            };
            let entry = resource(it, t.table, size, t.format, "texture", issues);
            catalog
                .textures
                .insert(it.key(t.table).into(), (t.table, entry));
        }
        for b in &it.buffers {
            let size = match b.rows {
                Some(at) => it
                    .integer(at)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .map(Size::Buffer)
                    .ok_or_else(|| (at, "`rows` is not a whole number from 1".into())),
                None => Err((b.table, "no `rows` specified".into())),
            };
            let entry = resource(it, b.table, size, b.format, "buffer", issues);
            catalog
                .buffers
                .insert(it.key(b.table).into(), (b.table, entry));
        }
        catalog
    }

    /// The caller can supply a renderer's format support. Invalid declarations
    /// already have a finding, so their users do not get a second missing-name error.
    pub fn render<T>(
        &self,
        it: &Intent<'_>,
        at: Id,
        mut bind: impl FnMut(String, [u32; 2], Option<u32>) -> Result<T, String>,
        fault: &mut impl FnMut(Id, String),
    ) -> Option<Vec<T>> {
        let t = &it.tree;
        if t.shape(at) != Shape::Array || !(1..=MAX_TARGETS).contains(&t.len(at)) {
            fault(
                at,
                format!("`into` is not a list of 1 to {MAX_TARGETS} of the mod's textures"),
            );
            return None;
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::with_capacity(t.len(at));
        for id in t.children(at) {
            let Some(name) = it.string(id) else {
                fault(at, "`into` requires texture names".into());
                return None;
            };
            let Some((_, entry)) = self.textures.get(name.as_ref()).filter(|_| {
                !name.is_empty() && name.trim() == name && !name.contains(['.', '/', '\\'])
            }) else {
                fault(
                    id,
                    format!("`into` names `{name}`, which no `[texture]` states"),
                );
                return None;
            };
            if self.renders.contains(name.as_ref()) || !seen.insert(name.clone()) {
                fault(id, format!("`into` names `{name}`, which is drawn already"));
                return None;
            }
            let Resource {
                size: Size::Texture(size),
                format,
            } = (*entry)?
            else {
                return None;
            };
            out.push(
                bind(name.into_owned(), size, format)
                    .map_err(|why| fault(id, why))
                    .ok()?,
            );
        }
        Some(out)
    }

    pub fn record_render(&mut self, names: impl IntoIterator<Item = String>) {
        self.renders.extend(names);
    }

    pub fn pass<T>(
        &self,
        it: &Intent<'_>,
        at: Id,
        mut bind: impl FnMut(&str, Resource) -> Result<T, String>,
        fault: &mut impl FnMut(Id, String),
    ) -> Option<Vec<T>> {
        let t = &it.tree;
        if t.shape(at) != Shape::Array || t.len(at) == 0 {
            fault(at, "`into` is not a list of the mod's textures".into());
            return None;
        }
        let mut out = Vec::new();
        for id in t.children(at) {
            let Some(name) = it.string(id) else {
                fault(id, "`into` requires resource names".into());
                continue;
            };
            let name = name.as_ref();
            if self.renders.contains(name) {
                fault(
                    id,
                    format!("`into` names `{name}`, which a `[render]` draws"),
                );
                continue;
            }
            match self.textures.get(name).or_else(|| self.buffers.get(name)) {
                None => fault(
                    id,
                    format!("`into` names `{name}`, which no `[texture]` or `[buffer]` states"),
                ),
                Some((_, None)) => {}
                Some((_, Some(entry))) => match bind(name, *entry) {
                    Ok(value) => out.push(value),
                    Err(why) => fault(id, format!("`{name}`: {why}")),
                },
            }
        }
        (out.len() == t.len(at)).then_some(out)
    }

    pub fn record_pass(&mut self, names: impl IntoIterator<Item = String>) {
        self.passes.extend(names);
    }

    pub fn unwritten(&self, it: &Intent<'_>, issues: &mut Vec<Issue>) {
        for (kind, entries) in [("texture", &self.textures), ("buffer", &self.buffers)] {
            for (name, (at, entry)) in entries {
                // Passes bind textures first. A shadowed buffer has no writer.
                let written = if kind == "texture" {
                    self.renders.contains(name) || self.passes.contains(name)
                } else {
                    !self.textures.contains_key(name) && self.passes.contains(name)
                };
                if entry.is_some() && !written {
                    let why = format!("[{kind}.{name}] is written by no `[pass]` or `[render]`");
                    issues.push(Issue::new(it, *at, "RESOURCE002", why).ignored());
                }
            }
        }
    }
}

/// Check the declared graph without attempting shader compilation or allocation.
pub fn check(it: &Intent<'_>, refs: &mut crate::shader::References, issues: &mut Vec<Issue>) {
    let mut catalog = Inventory::read(it, issues);
    let report = |at, code, what| {
        let mut issue = Issue::new(it, at, code, what);
        issue.span = it.tree.span(at);
        issue
    };
    for r in &it.renders {
        let mut fault = |at, why| issues.push(report(at, "RENDER001", why));
        if let Some(draws) = r.draws {
            crate::render::drawing(it, r, draws, &mut fault);
            continue;
        }
        let settings = crate::render::settings(it, r, &mut fault);
        if r.into.is_none()
            && let Some(id) = r.replaces
            && let Err(err) = refs.file(it, id, true, None)
        {
            issues.push(err.issue(it))
        }
        let mut valid = false;
        if let Some(at) = r.hlsl {
            let (vs, ps) = crate::shader::render_stages(
                it,
                at,
                &mut |id, why| issues.push(report(id, "SHADER001", why)),
                |id, _| it.string(id).map(|_| id),
            );
            valid = vs.is_some() && ps.is_some();
            for (stage, source) in [("vs", vs), ("ps", ps)] {
                if let Some(id) = source
                    && let Err(err) = refs.file(it, id, true, Some(stage))
                {
                    issues.push(err.issue(it));
                    valid = false;
                }
            }
        }
        if let Some(at) = r.into
            && let Some(names) = catalog.render(it, at, |name, _, _| Ok(name), &mut |id, why| {
                issues.push(report(id, "OUTPUT001", why))
            })
            && settings.is_some()
            && valid
        {
            catalog.record_render(names)
        }
    }
    for pass in &it.passes {
        let groups = pass.threads.and_then(|id| {
            groups(it, id)
                .map_err(|why| issues.push(report(id, "PASS001", why.into())))
                .ok()
        });
        let runs = pass.runs.and_then(|id| {
            run_target(it, id)
                .map_err(|why| issues.push(report(id, "PASS001", why.into())))
                .ok()
        });
        let shader = pass.hlsl.and_then(|id| {
            refs.file(it, id, true, Some("cs"))
                .map_err(|err| issues.push(err.issue(it)))
                .ok()
        });
        if let Some(at) = pass.into
            && let Some(names) =
                catalog.pass(it, at, |name, _| Ok(name.to_owned()), &mut |id, why| {
                    issues.push(report(id, "OUTPUT001", why))
                })
            && groups.is_some()
            && runs.is_some()
            && shader.is_some()
        {
            catalog.record_pass(names)
        }
    }
    catalog.unwritten(it, issues);
    refs.drawn = catalog.renders;
}

mod sources;
pub use sources::{PassBuffers, PassRead, kept_in_export, sheets};

pub const BEFORE: &str = "before ";
pub fn before(runs: &str) -> Option<&str> {
    runs.strip_prefix(BEFORE)
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
}

pub fn run_target(it: &Intent<'_>, at: Id) -> Result<String, &'static str> {
    it.string(at)
        .and_then(|runs| before(&runs).map(str::to_owned))
        .ok_or(r#"`runs` is not `"before <piece>"`, the one place a pass runs yet"#)
}

pub fn groups(it: &Intent<'_>, at: Id) -> Result<[u32; 3], &'static str> {
    const WHY: &str = "`threads` is not `{ groups = [x, y, z] }`, each a whole number from 1";
    let t = &it.tree;
    let list = t.get(at, "groups").ok_or(WHY)?;
    let mut groups = [0; 3];
    if t.shape(at) != Shape::Table
        || t.len(at) != 1
        || t.shape(list) != Shape::Array
        || t.len(list) != groups.len()
    {
        return Err(WHY);
    }
    for (id, n) in t.children(list).zip(&mut groups) {
        *n = t
            .integer(id)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or(WHY)?;
    }
    Ok(groups)
}
