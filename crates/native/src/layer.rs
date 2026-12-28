//! Geometry and material constraints for native layers.
use crate::{appearance, render};
use stave_doc::Id;
use stave_intent::{Intent, Layer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub vertices: u32,
    pub instances: u32,
    pub strip: bool,
}

/// Omitted vertices place the layer over existing runs.
pub fn geometry(it: &Intent<'_>, layer: &Layer) -> Result<Option<Geometry>, (Id, String)> {
    if layer.vertices.is_none() {
        if let Some(at) = layer.topology.or(layer.instances) {
            return Err((
                at,
                format!("`{}` draws nothing without `vertices`", it.key(at)),
            ));
        }
        return Ok(None);
    }
    let mut why = None;
    let mut fault = |at, msg| why = Some((at, msg));
    let vertices = render::count(it, layer.vertices, None, &mut fault);
    let strip = render::strip(it, layer.topology, &mut fault);
    let instances = render::count(it, layer.instances, Some(1), &mut fault);
    match (vertices, strip, instances) {
        (Some(vertices), Some(strip), Some(instances)) => Ok(Some(Geometry {
            vertices,
            strip,
            instances,
        })),
        _ => Err(why.expect("invalid count or topology emits a fault")),
    }
}

pub fn opacity(it: &Intent<'_>, at: Id, material: &str, blends: bool) -> Result<f32, String> {
    if blends {
        return Err(format!(
            "opacity is drawn by no build, as `{material}` blends by its own `blend`"
        ));
    }
    appearance::layer(&it.tree, at)
}

/// A placed draw generates its own vertices. Other layers can use exported
/// triangles or draw over the selected runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Placed,
    Owned,
    Runs,
}

pub fn surface(
    on: &str,
    piece: bool,
    placed: bool,
    own: Option<bool>,
    material: &str,
    shared: impl FnOnce() -> bool,
) -> Result<Surface, String> {
    match (placed, own, piece) {
        (false, Some(false), _) => Err("draws triangles of a source its mesh does not have".into()),
        (true, _, true) => Err(format!(
            "is on `{on}`, a piece, where a placed layer is drawn beside a whole part"
        )),
        (false, Some(true), true) => Err(format!(
            "targets the piece `{on}` but needs a whole part because it supplies its own triangles"
        )),
        (true, _, _) if shared() => Err(format!(
            "wears `{material}`, which a run or a layer over runs wears too: a placed layer's material is its own"
        )),
        (true, _, _) => Ok(Surface::Placed),
        (false, Some(true), _) => Ok(Surface::Owned),
        _ => Ok(Surface::Runs),
    }
}

pub fn unclaimed(name: &str, number: u32, mesh: &str) -> String {
    format!(
        "the export gives `{name}` triangles of its own on part {number} of mesh `{mesh}`, which no `[layer]` there takes"
    )
}
