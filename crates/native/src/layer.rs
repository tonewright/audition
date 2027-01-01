//! Geometry and material constraints for native layers.
use crate::{appearance, render};
use stave_doc::Id;
use stave_intent::{Intent, Layer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub vertices: u32,
    pub instances: u32,
    pub strip: bool,
    /// Drawn once over the lit scene, not in its part's colour pass.
    pub scene: bool,
}

/// Omitted vertices place the layer over existing runs.
pub fn geometry(it: &Intent<'_>, layer: &Layer) -> Result<Option<Geometry>, (Id, String)> {
    if layer.vertices.is_none() {
        if let Some(at) = layer.after {
            return Err((
                at,
                "`after` needs `vertices`: without them a layer lies over its part's own triangles"
                    .into(),
            ));
        }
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
    let scene = match layer.after {
        None => Some(false),
        Some(at) if it.string(at).as_deref() == Some("scene") => Some(true),
        Some(at) => {
            fault(
                at,
                format!(
                    "`after` is {}, where only `\"scene\"` is read: leave `after` out to draw the layer beside its part",
                    it.text(at)
                ),
            );
            None
        }
    };
    match (vertices, strip, instances, scene) {
        (Some(vertices), Some(strip), Some(instances), Some(scene)) => Ok(Some(Geometry {
            vertices,
            strip,
            instances,
            scene,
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

/// An absent list supplies no draws. An invalid container has a location
/// for diagnostics, but none of its children are layer draws.
pub fn rows(
    tree: &stave_doc::Tree<'_>,
    component: Id,
) -> Result<Option<Id>, crate::export::Problem> {
    let Some(list) = tree.get(component, "layers") else {
        return Ok(None);
    };
    if tree.shape(list) == stave_doc::Shape::Array {
        Ok(Some(list))
    } else {
        Err(bad_rows(tree, list))
    }
}

pub(crate) fn bad_rows(tree: &stave_doc::Tree<'_>, list: Id) -> crate::export::Problem {
    crate::export::Problem {
        at: tree.span(list),
        code: "LAYER002",
        message:
            "Expected an array of layer draws. Give each draw a layer name and an index range."
                .into(),
    }
}

/// Only a readable layer row can take ownership of triangles. A named
/// source may still be unresolved, which is a separate binding diagnostic.
pub fn owns_draw(tree: &stave_doc::Tree<'_>, item: Id) -> bool {
    owns(
        crate::geometry::layer_range(tree, item),
        tree.get(item, "source")
            .is_some_and(|id| tree.shape(id) != stave_doc::Shape::String),
    )
}

/// Apply the same ownership rule to a decoded layer without reading its fields again.
pub fn owns_layer(layer: &stave_records::Draw<'_>) -> bool {
    owns(
        layer.range.value(),
        matches!(layer.source, stave_records::Field::Malformed(_)),
    )
}

fn owns(range: Option<[u32; 2]>, malformed_source: bool) -> bool {
    range.is_some() && !malformed_source
}

/// A row is identified within its component, even if a layer name repeats.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Draw {
    pub mesh: String,
    pub number: u32,
    pub row: usize,
    pub name: String,
}

/// Exported triangles that no placed layer consumed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Orphan(pub(crate) Draw);

impl Orphan {
    pub const CODE: &'static str = "LAYER001";

    /// Supply the zero-based row in the original layers array, including
    /// ignored siblings. Invalid names have their own declaration error.
    pub fn check(mesh: &str, number: u32, row: usize, name: &str, claimed: bool) -> Option<Self> {
        (!claimed && !name.trim().is_empty()).then(|| {
            Self(Draw {
                mesh: mesh.into(),
                number,
                row,
                name: name.into(),
            })
        })
    }

    pub fn message(&self) -> String {
        format!(
            "{} Bind a matching layer to this part or remove entry {} from `layers`.",
            unclaimed(&self.0.name, self.0.number, &self.0.mesh),
            self.0.row.saturating_add(1)
        )
    }
}

pub fn unclaimed(name: &str, number: u32, mesh: &str) -> String {
    format!("No layer owns draw {name:?} on part {number} of mesh {mesh:?}.")
}
