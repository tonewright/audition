//! Native shader stage selection and conditional parameter values.
mod destination;
pub mod game;
pub mod sites;
use crate::{
    input::{self, Scope, Value},
    references::Issue,
};
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use tacet::{Condition, Rows};

pub type Fault<'f> = dyn FnMut(Id, String) + 'f;

#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    Number(f64),
    Switch(String),
    Time(f64),
    Width,
    Height,
}

pub fn parameter(
    it: &Intent<'_>,
    at: Id,
    switch: impl Fn(&str) -> Option<String>,
) -> Result<Parameter, String> {
    let t = &it.tree;
    let value = match t.shape(at) {
        Shape::Integer | Shape::Float => t.float(at).map(Parameter::Number),
        Shape::String => t.string(at).and_then(|s| switch(&s)).map(Parameter::Switch),
        Shape::Table if t.len(at) == 1 => match (t.get(at, "time"), t.get(at, "screen")) {
            (Some(id), _) => t.float(id).map(Parameter::Time),
            (_, Some(id)) => match t.string(id).as_deref() {
                Some("width") => Some(Parameter::Width),
                Some("height") => Some(Parameter::Height),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    value.ok_or_else(||format!(
        "`{}` is none of a number, a switch, `{{ time = <scale> }}` and `{{ screen = \"width\" }}`",
        it.text(at)
    ))
}

pub use destination::rows;

/// A single file supplies vertex and pixel stages. A stage table can explicitly
/// disable inheritance only when a file remains.
pub fn stages<T: Clone, F: FnMut(Id, String)>(
    it: &Intent<'_>,
    at: Id,
    fault: &mut F,
    read: impl Fn(Id, &mut F) -> Option<T>,
) -> (Option<T>, Option<T>, Option<T>, bool) {
    let t = &it.tree;
    if t.shape(at) == Shape::String {
        let file = read(at, fault);
        return (file.clone(), file, None, false);
    }
    let mut out = (None, None, None, false);
    if !t.is_table(at) {
        fault(
            at,
            "`hlsl` is neither a file nor `{ vertex, geometry, pixel }`".into(),
        );
        return out;
    }
    for (stage, one) in t.entries(at) {
        match stage {
            "vertex" => out.0 = read(one, fault),
            "pixel" => out.1 = read(one, fault),
            "geometry" => out.2 = read(one, fault),
            "only" => match t.boolean(one) {
                Some(on) => out.3 = on,
                None => fault(one, "`hlsl.only` is not true or false".into()),
            },
            _ => fault(
                one,
                format!("`hlsl.{stage}` is no stage: vertex, geometry or pixel"),
            ),
        }
    }
    if out.3 && out.0.is_none() && out.1.is_none() && out.2.is_none() {
        fault(at, "`hlsl.only` names no stage's file to draw by".into());
        out.3 = false;
    }
    out
}

pub fn render_stages<T: Clone, F: FnMut(Id, String)>(
    it: &Intent<'_>,
    at: Id,
    fault: &mut F,
    read: impl Fn(Id, &mut F) -> Option<T>,
) -> (Option<T>, Option<T>) {
    match stages(it, at, fault, read) {
        (Some(v), Some(p), None, false) => (Some(v), Some(p)),
        _ => {
            fault(
                at,
                "`hlsl` is neither a file nor `{ vertex, pixel }`, both".into(),
            );
            (None, None)
        }
    }
}

/// Evidence needed after declarations are bound, before accessing assets or mesh data.
#[derive(Default)]
pub struct References {
    pub mixed_case: Vec<Id>,
    pub drawn: std::collections::BTreeSet<String>,
    pub pass_reads: std::collections::BTreeMap<Id, Vec<crate::resources::PassRead>>,
    pub files: Vec<File>,
    pub parts: Vec<Part>,
}
pub struct File {
    pub at: Id,
    pub path: String,
    pub stage: Option<&'static str>,
}
#[derive(Clone)]
pub struct Part {
    pub at: Id,
    pub material: String,
    pub register: String,
    pub name: String,
    pub row: usize,
}

/// Copy part requests only where a child inherits the actual register.
pub fn inherit(
    materials: &crate::materials::Materials,
    parts: &mut Vec<Part>,
    states: impl Fn(&str, &str) -> bool,
) {
    if parts.is_empty() {
        return;
    }
    let mut by_name = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, p) in parts.iter().enumerate() {
        by_name.entry(p.material.clone()).or_default().push(i)
    }
    for name in crate::materials::order(materials) {
        let Some(parent) = materials[name].parent() else {
            continue;
        };
        let Some(indices) = by_name.get(parent) else {
            continue;
        };
        let start = parts.len();
        for &i in indices {
            let p = &parts[i];
            if !states(name, &p.register) {
                parts.push(Part {
                    material: name.to_owned(),
                    ..p.clone()
                });
            }
        }
        if parts.len() > start {
            by_name
                .entry(name.to_owned())
                .or_default()
                .extend(start..parts.len());
        }
    }
}

impl References {
    pub(crate) fn file(
        &mut self,
        it: &Intent<'_>,
        at: Id,
        local: bool,
        stage: Option<&'static str>,
    ) -> Result<(), input::Error> {
        let path = input::path(it, at, local)?;
        self.files.push(File { at, path, stage });
        Ok(())
    }
}

/// Successfully bound rows. Part references use the row order of the accepted register.
#[derive(Default)]
pub struct Bindings {
    pub mixed_case: Vec<Id>,
    pub pass_reads: Vec<crate::resources::PassRead>,
    pub inputs: Vec<(String, Rows<Value>)>,
    pub params: Vec<(String, Rows<Parameter>)>,
    pub unknown: Vec<String>,
    pub parts: Vec<Part>,
}

/// Row count in the native format 98 shader profile when no target overrides it.
pub const NATIVE_PARAMETER_ROWS: usize = 256;

pub struct Table {
    pub owner: Id,
    pub scope: Scope,
    pub parameter_rows: usize,
}

/// Bind a complete shader table before either reader constructs its own plan.
pub fn bindings(
    it: &Intent<'_>,
    table: Table,
    switch: impl Fn(&str) -> Option<String>,
    guard: impl FnMut(Id) -> Result<Option<Condition>, String>,
    file: impl FnMut(Id, &str),
    mut fault: impl FnMut(Id, &'static str, String),
) -> Bindings {
    collect(it, table, switch, guard, file, |id, code, why, related| {
        if let Some(other) = related {
            let line = stave_doc::Lines::of(it.tree.source())
                .at(it.tree.key_span(other).from as usize)
                + 1;
            fault(id, code, format!("{code}: {why} See also line {line}."))
        } else {
            fault(id, code, why)
        }
    })
}

fn collect(
    it: &Intent<'_>,
    Table {
        owner,
        scope,
        parameter_rows,
    }: Table,
    switch: impl Fn(&str) -> Option<String>,
    mut guard: impl FnMut(Id) -> Result<Option<Condition>, String>,
    mut file: impl FnMut(Id, &str),
    mut fault: impl FnMut(Id, &'static str, String, Option<Id>),
) -> Bindings {
    let t = &it.tree;
    let mut result = Bindings::default();
    for field in ["inputs", "params"] {
        let Some(table) = t.get(owner, field) else {
            continue;
        };
        if !t.is_table(table) {
            fault(
                table,
                "REGISTER001",
                format!("`{field}` is not a table"),
                None,
            );
            continue;
        }
        for group in destination::groups(t, table) {
            let at = group.first;
            let key = t.key(at);
            // The schema's general key pattern is narrower than typed register spelling.
            result.mixed_case.extend(group.entries().filter(|&id| {
                let name = t.key(id);
                name.bytes().any(|c| c.is_ascii_uppercase())
                    && if field == "inputs" {
                        scope.input(name)
                    } else {
                        input::parameter(name)
                    }
            }));
            let mut invalid = Vec::new();
            if field == "inputs" {
                let before = result.pass_reads.len();
                let (start, mut row) = (result.parts.len(), 0);
                let bound = group.bind(it, field, &mut guard, &mut fault, |member, id| {
                    let held = input::read(it, scope, t.key(member), id)
                        .map_err(|e| invalid.push((e.at, e.code, e.message)))
                        .ok()?;
                    match &held {
                        Value::File(path) | Value::Typed(path, _) => {
                            file(t.get(id, "file").unwrap_or(id), path)
                        }
                        Value::Picture(name) if scope == Scope::Pass => {
                            result.pass_reads.push(crate::resources::PassRead {
                                at: id,
                                register: key.to_owned(),
                                name: name.clone(),
                            })
                        }
                        Value::Word(_, Some(name)) => result.parts.push(Part {
                            at: t.get(id, "part").unwrap_or(id),
                            material: it.key(owner).to_owned(),
                            register: key.to_owned(),
                            name: name.clone(),
                            row,
                        }),
                        _ => {}
                    }
                    row += 1;
                    Some(held)
                });
                if let Some(rows) = bound {
                    result.inputs.push((key.to_owned(), rows));
                } else {
                    result.pass_reads.truncate(before);
                    result.parts.truncate(start)
                }
            } else if let Some(row) = input::parameter_row(key) {
                if row as usize >= parameter_rows {
                    fault(
                        at,
                        "PARAM001",
                        format!(
                            "`{field}.{key}` uses row {row}, but the target has {parameter_rows} rows numbered from zero"
                        ),
                        None,
                    );
                    continue;
                }
                if let Some(rows) = group.bind(it, field, &mut guard, &mut fault, |_, id| {
                    parameter(it, id, &switch)
                        .map_err(|why| invalid.push((id, "PARAM001", why)))
                        .ok()
                }) {
                    result.params.push((key.to_owned(), rows));
                }
            } else {
                fault(
                    at,
                    "REGISTER001",
                    format!("`{field}.{key}` is no register or parameter a stage reads"),
                    None,
                );
            }
            for (id, code, why) in invalid {
                fault(id, code, why, None)
            }
        }
    }
    if let Some(at) = t.get(owner, "unknown") {
        // Only a render's declaration is complete here. Materials can inherit inputs.
        let stated = result
            .inputs
            .iter()
            .map(|(k, _)| k.as_str())
            .chain(result.params.iter().map(|(k, _)| k.as_str()))
            .filter(|_| scope.local());
        result.unknown = input::unknown(it, at, scope, stated, &mut |id, why| {
            fault(id, "REGISTER001", why, None)
        });
    }
    result
}

/// Check conditional values once in the description's control namespace.
pub fn check(
    it: &Intent<'_>,
    parameter_rows: usize,
    switch: impl Fn(&str) -> Option<String>,
    mut condition: impl FnMut(Id) -> Option<Condition>,
    issues: &mut Vec<Issue>,
) -> References {
    let t = &it.tree;
    let issue = |at, code, message| {
        let mut f = Issue::new(it, at, code, message);
        f.span = t.span(at);
        f
    };
    let mut refs = References::default();
    crate::resources::check(it, &mut refs, issues);
    for at in it.materials.iter().filter_map(|m| m.game_shader) {
        let game = match game::read(it, at) {
            Ok(game) => game,
            Err(e) => {
                issues.push(e.issue(it));
                continue;
            }
        };
        let mut file = |id, stage| {
            if let Err(err) = refs.file(it, id, true, stage) {
                issues.push(err.issue(it));
            }
        };
        if let Some([vertex, pixel, words]) = game.containers {
            file(vertex, Some("vs"));
            file(pixel, Some("ps"));
            file(words, None);
        }
        for texture in game.textures {
            file(texture, None);
        }
    }
    for at in it.materials.iter().filter_map(|m| m.hlsl) {
        let (vs, ps, gs, _) = stages(
            it,
            at,
            &mut |id, why| issues.push(issue(id, "SHADER001", why)),
            |id, _| it.string(id).map(|_| id),
        );
        for (stage, source) in [("vs", vs), ("ps", ps), ("gs", gs)] {
            if let Some(id) = source
                && let Err(err) = refs.file(it, id, false, Some(stage))
            {
                issues.push(err.issue(it));
            }
        }
    }
    let tables = it
        .materials
        .iter()
        .filter(|m| m.inputs.is_some() || m.params.is_some() || m.unknown.is_some())
        .map(|m| (Scope::Material, m.table))
        .chain(
            it.renders
                .iter()
                .filter(|r| r.draws.is_none())
                .map(|r| (Scope::render(r.into.is_some()), r.table)),
        )
        .chain(it.passes.iter().map(|p| (Scope::Pass, p.table)));
    for (scope, owner) in tables {
        let bound = collect(
            it,
            Table {
                owner,
                scope,
                parameter_rows,
            },
            &switch,
            |id| Ok(condition(id)),
            |at, path| {
                refs.files.push(File {
                    at,
                    path: path.to_owned(),
                    stage: None,
                })
            },
            |id, code, why, related| {
                let mut problem = issue(id, code, why);
                if let Some(other) = related {
                    problem.span = t.key_span(id);
                    problem
                        .related
                        .push(Issue::new(it, other, code, String::new()));
                }
                issues.push(problem)
            },
        );
        refs.mixed_case.extend(bound.mixed_case);
        if !bound.pass_reads.is_empty() {
            refs.pass_reads.insert(owner, bound.pass_reads);
        }
        refs.parts.extend(bound.parts);
    }
    refs
}

/// Only a complete set of usable stages can replace a missing source.
#[derive(Debug, PartialEq, Eq)]
pub enum Fallback {
    Available,
    Missing,
    Unknown(String),
}

pub fn fallback(path: &str, stages: impl IntoIterator<Item = Option<bool>>) -> Fallback {
    let mut unknown = false;
    let mut available = false;
    for stage in stages {
        match stage {
            Some(false) => return Fallback::Missing,
            Some(true) => available = true,
            None => unknown = true,
        }
    }
    if unknown {
        Fallback::Unknown(format!(
            "Source {path:?} is missing and compiled stage availability is unknown."
        ))
    } else if available {
        Fallback::Available
    } else {
        Fallback::Missing
    }
}

/// Native export keys encode a 16-byte digest as lowercase hexadecimal.
pub fn compiled_key(text: &str) -> bool {
    const KEY_BYTES: usize = 16;
    text.len() == 2 * KEY_BYTES
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
