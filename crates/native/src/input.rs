//! Native input bindings. A bare picture and a path always have different identities.
use crate::references::Issue;
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Material,
    Pass,
    Replacement,
    Composition,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    File(String),
    Typed(String, dxgi_family::Element),
    Picture(String),
    Off,
    Worn(String),
    Register(String),
    Word(String, Option<String>),
}

/// Worn material roles occupy the first 64 pixel textures.
pub const WORN_LIMIT: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    Vertex,
    Pixel,
    Geometry,
    Compute,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Slot(Stage, bool, u32),
    Parameter(u8, u32),
    Output(u32),
}
fn number(s: &str) -> Option<u32> {
    if !s.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    s.parse().ok()
}
pub(crate) fn key(name: &str) -> Option<Key> {
    let lower = stave_condition::folded(name);
    if let Some((stage, slot)) = lower.split_once('-') {
        let stage = match stage {
            "vs" => Stage::Vertex,
            "ps" => Stage::Pixel,
            "gs" => Stage::Geometry,
            "cs" => Stage::Compute,
            _ => return None,
        };
        // D3D11 exposes 128 shader resources, 14 application constant buffers
        // and 64 compute output slots. An output is never a readable input.
        const TEXTURES: u32 = 128;
        const CONSTANTS: u32 = 14;
        const OUTPUTS: u32 = 64;
        if stage == Stage::Compute
            && let Some(n) = slot.strip_prefix('u')
        {
            return number(n).filter(|&i| i < OUTPUTS).map(Key::Output);
        }
        let (buffer, index) = if let Some(n) = slot.strip_prefix("cb") {
            (true, n)
        } else {
            (false, slot.strip_prefix('t')?)
        };
        let limit = if buffer { CONSTANTS } else { TEXTURES };
        return number(index)
            .filter(|&i| i < limit)
            .map(|i| Key::Slot(stage, buffer, i));
    }
    let &channel = lower.as_bytes().first()?;
    if !matches!(channel, b'x' | b'y' | b'z' | b'w') {
        return None;
    }
    Some(Key::Parameter(
        channel,
        if lower.len() == 1 {
            0
        } else {
            number(&lower[1..])?
        },
    ))
}

pub(crate) fn compute_texture(name: &str) -> bool {
    matches!(key(name), Some(Key::Slot(Stage::Compute, false, _)))
}
pub(crate) fn compute_output(name: &str) -> bool {
    matches!(key(name), Some(Key::Output(_)))
}

fn register_value(name: &str) -> Value {
    // Normalize only typed registers. A game's word may be case-sensitive.
    let lower = name.to_ascii_lowercase();
    let prefix = lower.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = lower[prefix.len()..].trim_start_matches('0');
    let index = if digits.is_empty() { "0" } else { digits };
    Value::Register(format!("{prefix}{index}"))
}

pub fn same_slot(left: &str, right: &str) -> bool {
    key(left).is_some_and(|k| Some(k) == key(right))
}

pub fn parameter_row(name: &str) -> Option<u32> {
    match key(name)? {
        Key::Parameter(_, row) => Some(row),
        _ => None,
    }
}
pub fn parameter(name: &str) -> bool {
    parameter_row(name).is_some()
}

impl Scope {
    pub fn render(into: bool) -> Self {
        if into {
            Self::Composition
        } else {
            Self::Replacement
        }
    }
    fn slot(self, name: &str) -> Option<(Stage, bool, u32)> {
        match key(name)? {
            Key::Slot(stage, buffer, index)
                if (self == Self::Pass) == (stage == Stage::Compute) =>
            {
                Some((stage, buffer, index))
            }
            _ => None,
        }
    }
    pub fn reads(self, name: &str) -> bool {
        match key(name) {
            Some(Key::Parameter(..)) => true,
            Some(Key::Output(_)) => self == Self::Pass,
            Some(Key::Slot(stage, ..)) => (self == Self::Pass) == (stage == Stage::Compute),
            None => false,
        }
    }
    pub fn input(self, name: &str) -> bool {
        self.slot(name).is_some()
    }
    pub fn local(self) -> bool {
        matches!(self, Self::Replacement | Self::Composition)
    }
}

/// Return the registers a shader can leave unknown. The caller supplies
/// successfully bound inputs and parameters, including their original spelling.
pub fn unknown<'a>(
    it: &Intent<'_>,
    at: Id,
    scope: Scope,
    stated: impl Iterator<Item = &'a str>,
    fault: &mut impl FnMut(Id, String),
) -> Vec<String> {
    let t = &it.tree;
    if t.shape(at) != Shape::Array {
        fault(
            at,
            "`unknown` is not a list of registers and parameters".into(),
        );
        return Vec::new();
    }
    let known: BTreeSet<_> = stated.filter_map(key).collect();
    t.children(at)
        .filter_map(|one| {
            let Some(name) = it.string(one).filter(|name| scope.reads(name)) else {
                fault(
                    one,
                    format!(
                        "`unknown` holds `{}`, no register or parameter a stage reads",
                        it.text(one)
                    ),
                );
                return None;
            };
            if key(&name).is_some_and(|k| known.contains(&k)) {
                fault(one, format!("`unknown` names `{name}`, which it states"));
                return None;
            }
            Some(name.into_owned())
        })
        .collect()
}

#[derive(Debug)]
pub struct Error {
    pub at: Id,
    pub code: &'static str,
    pub message: String,
}
impl Error {
    pub fn issue(self, it: &Intent<'_>) -> Issue {
        let mut issue = Issue::new(it, self.at, self.code, self.message);
        issue.span = it.tree.span(self.at);
        issue
    }
}

/// A host may grant access to neighboring library files for material and pass inputs.
/// Render targets, render inputs and compute shaders are always mod-local.
pub fn path(it: &Intent<'_>, at: Id, local: bool) -> Result<String, Error> {
    let Some(name) = it.string(at) else {
        return Err(Error {
            at,
            code: "PATH001",
            message: format!("{} is not a file", it.text(at)),
        });
    };
    if name.trim().is_empty() || matches!(name.rsplit(['/', '\\']).next(), Some("" | "." | "..")) {
        return Err(Error {
            at,
            code: "PATH001",
            message: format!("`{name}` does not name a file"),
        });
    }
    let value = if local {
        contained::inside(&name)
    } else {
        contained::local(&name)
            .map(|p| contained::inside(p).unwrap_or_else(|_| p.replace('\\', "/")))
    };
    value.map_err(|why| Error {
        at,
        code: "PATH001",
        message: format!("`{name}` is {why}"),
    })
}

pub fn picture(name: &str) -> bool {
    !name.is_empty()
        && !crate::materials::BUILT_IN.contains(&name)
        && !name.starts_with(['!', '#', '@'])
        && !name.contains(['.', '/', '\\'])
}

pub fn read(it: &Intent<'_>, scope: Scope, register: &str, at: Id) -> Result<Value, Error> {
    let t = &it.tree;
    let fail = |at, message: String| Error {
        at,
        code: "INPUT001",
        message,
    };
    let Some((stage, buffer, index)) = scope.slot(register) else {
        if scope.local() {
            return Err(fail(
                at,
                format!("`inputs.{register}` is no register or parameter a stage reads"),
            ));
        }
        let reads = if scope == Scope::Pass {
            "a compute shader's texture or constant buffer, `cs-tN` or `cs-cbN`"
        } else {
            "a stage's texture or constant buffer"
        };
        return Err(fail(
            at,
            format!("`inputs.{register}` is no register a shader reads: {reads}"),
        ));
    };
    if scope == Scope::Pass && buffer {
        if t.boolean(at) == Some(false) {
            return Ok(Value::Off);
        }
        if t.len(at) == 1
            && let Some(from) = t.get(at, "game").and_then(|id| it.string(id))
            && matches!(key(&from), Some(Key::Slot(Stage::Pixel, true, _)))
        {
            return Ok(register_value(&from));
        }
        return Err(fail(
            at,
            format!(
                "`inputs.{register}` requires `false` or a game pixel constant buffer, such as `{{ game = \"ps-cb3\" }}`"
            ),
        ));
    }
    if let Some(name) = it.string(at) {
        let name = name.trim();
        if picture(name) {
            return Ok(Value::Picture(name.to_owned()));
        }
        return path(it, at, scope.local()).map(Value::File);
    }
    if t.boolean(at) == Some(false) {
        return Ok(Value::Off);
    }
    if t.is_table(at)
        && t.len(at) == 2
        && !buffer
        && let (Some(file), Some(format)) = (t.get(at, "file"), t.get(at, "format"))
    {
        if scope == Scope::Replacement {
            return Err(fail(
                at,
                format!(
                    "`{}` is a typed buffer, which only a render drawing textures of its own, by `into`, reads",
                    it.text(at)
                ),
            ));
        }
        let format = it
            .string(format)
            .and_then(|word| dxgi_family::Element::parse(&word))
            .ok_or_else(|| {
                fail(
                    format,
                    format!("{} is no format a buffer's elements take", it.text(format)),
                )
            })?;
        return Ok(Value::Typed(path(it, file, scope.local())?, format));
    }
    if matches!(scope, Scope::Replacement | Scope::Composition) {
        let why = if t.get(at, "worn").is_some() {
            "names a sheet worn in a role: a render reads the part's own sheet where it leaves the register out"
        } else {
            "is neither a file of the mod nor `false`"
        };
        return Err(fail(at, format!("`{}` {why}", it.text(at))));
    }
    if t.len(at) == 1
        && let Some(role) = t.get(at, "worn").and_then(|id| it.string(id))
    {
        if buffer || !(stage == Stage::Compute || stage == Stage::Pixel && index < WORN_LIMIT) {
            return Err(fail(
                at,
                format!(
                    "`inputs.{register}` names a worn sheet, which a shader reads only at a pixel texture below `ps-t{WORN_LIMIT}`"
                ),
            ));
        }
        return Ok(Value::Worn(role.into_owned()));
    }
    if let Some(word) = t
        .get(at, "game")
        .and_then(|id| it.string(id))
        .filter(|s| !s.is_empty())
    {
        if t.len(at) == 1 {
            if !buffer {
                return Ok(Value::Word(word.into_owned(), None));
            }
            if Scope::Material.input(&word) {
                return Ok(register_value(&word));
            }
        }
        if !buffer
            && t.len(at) == 2
            && let Some(id) = t.get(at, "part")
        {
            if scope == Scope::Pass {
                return Err(fail(
                    id,
                    format!(
                        "`inputs.{register}` names a part, where a pass reads the game's textures of its own part only"
                    ),
                ));
            }
            if let Some(name) = it
                .string(id)
                .map(|s| s.into_owned())
                .or_else(|| t.integer(id).filter(|&n| n >= 0).map(|n| n.to_string()))
            {
                return Ok(Value::Word(word.into_owned(), Some(name)));
            }
        }
    }
    Err(fail(
        at,
        format!(
            "`inputs.{register}` is none of a file, `false`, `{{ game = \"<register>\" }}` at a constant buffer, `{{ game = \"<word>\", part = \"<part>\" }}`, `{{ worn = \"<role>\" }}` and `{{ file = \"<file>\", format = \"<format>\" }}` at a texture, or rows of them"
        ),
    ))
}

/// Each mesh wearing the material must resolve the referenced part at the same slot.
pub fn part(
    register: &str,
    name: &str,
    slots: impl IntoIterator<Item = Option<u32>>,
) -> Result<u32, String> {
    let mut slots = slots.into_iter();
    if let Some(Some(slot)) = slots.next()
        && slots.all(|v| v == Some(slot))
    {
        return Ok(slot);
    }
    Err(format!(
        "`inputs.{register}` names part `{name}`, which is no one part of each mesh wearing it"
    ))
}

/// Part spellings belong to a mesh. Only meshes using the material participate.
#[derive(Default)]
pub struct Parts {
    slots: std::collections::BTreeMap<usize, std::collections::BTreeMap<String, u32>>,
    worn: std::collections::BTreeMap<String, BTreeSet<usize>>,
}
impl Parts {
    pub fn insert(&mut self, mesh: usize, key: Option<&str>, number: u32, slot: u32) {
        let key = stave_piece_names::PartRef::spelled(key, number);
        self.slots
            .entry(mesh)
            .or_default()
            .entry(key)
            .or_insert(slot);
    }

    pub fn wear(&mut self, mesh: usize, material: &str) {
        if let Some(set) = self.worn.get_mut(material) {
            set.insert(mesh);
        } else {
            self.worn
                .insert(material.to_owned(), BTreeSet::from([mesh]));
        }
    }

    pub fn resolve(&self, material: &str, register: &str, name: &str) -> Result<u32, String> {
        let slots = self
            .worn
            .get(material)
            .into_iter()
            .flatten()
            .map(|mesh| self.slots.get(mesh)?.get(name).copied());
        part(register, name, slots)
    }

    pub fn check(
        &self,
        it: &Intent<'_>,
        requests: &[crate::shader::Part],
        complete: bool,
        issues: &mut Vec<Issue>,
    ) {
        for request in requests {
            let failure = if !complete {
                let mut issue = Issue::new(
                    it,
                    request.at,
                    "input_parts",
                    format!(
                        "Cannot establish every mesh wearing {:?}.",
                        request.material
                    ),
                );
                issue.level = crate::references::Level::Unknown;
                Some(issue)
            } else {
                self.resolve(&request.material, &request.register, &request.name)
                    .err()
                    .map(|why| Issue::new(it, request.at, "INPUT001", why))
            };
            if let Some(mut issue) = failure {
                issue.span = it.tree.span(request.at);
                issues.push(issue)
            }
        }
    }
}
