//! Native shader stage selection and conditional parameter values.
use crate::references::Issue;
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
    for row in t.children(at) {
        let (Some(when), Some(held)) = (t.get(row, "when"), t.get(row, "value")) else {
            fault(
                row,
                format!("`{key}` has a row that is not `{{ when, value }}`"),
            );
            return None;
        };
        let guard = condition(when)
            .map_err(|why| fault(when, format!("`{key}`'s `when` {why}")))
            .ok()??;
        resolved.push((guard, value(held, fault)?));
    }
    let rows = Rows::of(resolved);
    if rows.is_none() {
        fault(
            at,
            format!("`{key}` has rows of different values that hold at one state"),
        );
    }
    rows
}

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

/// Check authored parameters before the host translates them into registers.
pub fn check(
    it: &Intent<'_>,
    switch: impl Fn(&str) -> Option<String>,
    condition: impl Fn(Id) -> Option<Condition>,
    issues: &mut Vec<Issue>,
) {
    let t = &it.tree;
    let issue = |at, code, message| {
        let mut f = Issue::new(it, at, code, message);
        f.span = t.span(at);
        f
    };
    let file = |id| it.string(id).filter(|s| !s.is_empty()).map(|_| id);
    for at in it.materials.iter().filter_map(|m| m.hlsl) {
        stages(
            it,
            at,
            &mut |id, why| issues.push(issue(id, "SHADER001", why)),
            |id, _| file(id),
        );
    }
    let tables = it
        .materials
        .iter()
        .map(|m| (m.inputs, m.params))
        .chain(
            it.renders
                .iter()
                .filter(|r| r.draws.is_none())
                .map(|r| (r.inputs, r.params)),
        )
        .chain(it.passes.iter().map(|p| (p.inputs, p.params)));
    // Stave already reports unreadable conditions. Do not infer intersections from them.
    let guard = |at| Ok(condition(at));
    for (inputs, params) in tables {
        if let Some(table) = inputs {
            for (key, at) in t
                .entries(table)
                .filter(|(_, id)| t.shape(*id) == Shape::Array)
            {
                rows(
                    it,
                    at,
                    &format!("inputs.{key}"),
                    guard,
                    &mut |id, why| issues.push(issue(id, "ROWS001", why)),
                    |id, _| input(it, id),
                );
            }
        }
        let Some(table) = params else { continue };
        for (key, at) in t.entries(table) {
            let mut problem = None;
            let mut invalid = None;
            rows(
                it,
                at,
                &format!("params.{key}"),
                guard,
                &mut |id, why| problem = Some(issue(id, "ROWS001", why)),
                |id, _| {
                    parameter(it, id, &switch)
                        .map_err(|why| invalid = Some(issue(id, "PARAM001", why)))
                        .ok()
                },
            );
            issues.extend(problem.or(invalid));
        }
    }
}

#[derive(PartialEq)]
enum Input {
    Named(String),
    Off,
    Worn(String),
    Game(String),
}

// Leave typed buffers and host-specific bindings to the caller with that inventory.
fn input(it: &Intent<'_>, at: Id) -> Option<Input> {
    let t = &it.tree;
    match t.shape(at) {
        Shape::String => contained::inside(it.string(at)?.trim())
            .ok()
            .map(Input::Named),
        Shape::Boolean if t.boolean(at) == Some(false) => Some(Input::Off),
        Shape::Table if t.len(at) == 1 => {
            let (key, id) = t.entries(at).next()?;
            let value = it.string(id)?.into_owned();
            match key {
                "worn" => Some(Input::Worn(value)),
                "game" => Some(Input::Game(value)),
                _ => None,
            }
        }
        _ => None,
    }
}
