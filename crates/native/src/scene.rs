//! Which materials a layer drawn over the lit scene wears, and which nothing else does.
use crate::{
    input::{self, Key, Scope, Value},
    layer::geometry,
    materials::{Materials, order},
};
use stave_doc::Shape;
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

/// What a material states that depends on when its wearer is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wears {
    /// The material reads the scene at some register.
    pub reads_scene: bool,
    pub writes_depth: bool,
    /// A placed layer drawn at the other moment wears it too.
    pub at_both: bool,
}

/// Whether what wears `material` may, drawn after the scene where `after`. A part, a piece and a layer without
/// `vertices` are drawn before it.
pub fn wear(material: &str, after: bool, wears: Wears) -> Result<(), String> {
    let why = match wears {
        Wears {
            reads_scene: true, ..
        } if !after => "reads the scene, as only a layer drawn `after = \"scene\"` does",
        Wears { at_both: true, .. } => {
            "a layer drawn after the scene and one beside its part both wear: give each a material of its own"
        }
        Wears {
            writes_depth: true, ..
        } if after => {
            "writes depth, as no layer drawn after the scene does: state `depth_write = false`"
        }
        _ => return Ok(()),
    };
    Err(format!("wears `{material}`, which {why}"))
}

/// Whether any material names the scene at a register, before its parents are asked.
pub fn stated(it: &Intent<'_>) -> bool {
    let t = &it.tree;
    let mut inputs = (it.materials.iter().filter_map(|m| m.inputs)).flat_map(|id| t.children(id));
    let scene = |at| t.get(at, "scene").is_some();
    inputs.any(|at| {
        scene(at)
            || t.children(at)
                .any(|row| t.get(row, "value").is_some_and(scene))
    })
}

/// The materials that read the scene at some register, each with its parents' inputs taken in.
pub(crate) fn reading<'a>(it: &Intent<'_>, materials: &'a Materials) -> BTreeSet<&'a str> {
    if !stated(it) {
        return BTreeSet::new();
    }
    let t = &it.tree;
    let scene = |register: &str, at| {
        matches!(
            input::read(it, Scope::Material, register, at),
            Ok(Value::Scene(_))
        )
    };
    let reads = |register: &str, at| {
        let mut rows = t.children(at).filter(|_| t.shape(at) == Shape::Array);
        scene(register, at)
            || rows.any(|row| t.get(row, "value").is_some_and(|at| scene(register, at)))
    };
    let mut held = BTreeMap::<&str, BTreeSet<Key>>::new();
    for name in order(materials) {
        let m = &materials[name];
        let mut at = (m.parent().and_then(|p| held.get(p)).cloned()).unwrap_or_default();
        let inputs = t.get(m.table, "inputs");
        let inputs = || inputs.into_iter().flat_map(|id| t.entries(id));
        for key in inputs().filter_map(|(register, _)| input::key(register)) {
            at.remove(&key);
        }
        at.extend(
            inputs()
                .filter(|&(register, id)| reads(register, id))
                .filter_map(|(register, _)| input::key(register)),
        );
        if !at.is_empty() {
            held.insert(name, at);
        }
    }
    held.into_keys().collect()
}

/// What each layer's material states, its parents' statements taken in, and the placed layers that wear it.
pub(crate) fn worn(it: &Intent<'_>, materials: &Materials) -> BTreeMap<String, Wears> {
    let t = &it.tree;
    let reading = reading(it, materials);
    let mut depth = BTreeSet::new();
    for name in order(materials) {
        let m = &materials[name];
        let own = (t.get(m.table, "depth_write")).and_then(|at| t.boolean(at));
        if own.unwrap_or_else(|| m.parent().is_some_and(|p| depth.contains(p))) {
            depth.insert(name);
        }
    }
    let mut drawn = BTreeMap::<String, [bool; 2]>::new();
    for l in &it.layers {
        let Some(material) = l.material.and_then(|id| it.string(id)) else {
            continue;
        };
        let moments = drawn.entry(material.into_owned()).or_default();
        if let Ok(Some(placed)) = geometry(it, l) {
            moments[usize::from(placed.scene)] = true;
        }
    }
    (drawn.into_iter())
        .map(|(name, moments)| {
            let wears = Wears {
                reads_scene: reading.contains(name.as_str()),
                writes_depth: depth.contains(name.as_str()),
                at_both: moments == [true, true],
            };
            (name, wears)
        })
        .collect()
}
