//! How a description spells a register, a parameter and a compute output.
use super::Value;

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

pub(super) fn register_value(name: &str) -> Value {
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
