//! Interpret authored render modes before a host allocates targets.
use crate::resources::dimensions;
use stave_doc::{Id, Shape};
use stave_intent::{Intent, Render};

pub struct Drawing {
    pub pieces: Vec<String>,
    pub clear: [f32; 4],
}

pub fn drawing(
    intent: &Intent<'_>,
    r: &Render,
    draws: Id,
    fault: &mut impl FnMut(Id, String),
) -> Option<Drawing> {
    let tree = &intent.tree;
    for (key, at) in [
        ("replaces", r.replaces),
        ("into", r.into),
        ("when", r.when),
        ("hlsl", r.hlsl),
        ("inputs", r.inputs),
        ("params", r.params),
        ("srgb", r.srgb),
        ("vertices", r.vertices),
        ("topology", r.topology),
        ("unknown", r.unknown),
    ] {
        if let Some(at) = at {
            fault(
                at,
                format!(
                    "`{key}` is not read where it `draws` pieces: each piece is drawn in its own material"
                ),
            );
        }
    }
    if let Some(size) = r
        .size
        .filter(|at| intent.string(*at).as_deref() != Some("game"))
    {
        fault(
            size,
            String::from("`size` is not `\"game\"`, the one size a render drawing pieces takes"),
        );
    }
    let pieces: Vec<String> = intent
        .strings(draws)
        .map(|piece| piece.into_owned())
        .collect();
    let listed =
        tree.shape(draws) == Shape::Array && pieces.len() == tree.len(draws) && !pieces.is_empty();
    if !listed {
        fault(
            draws,
            String::from("`draws` is not a list of the mod's pieces"),
        );
    }
    let Some(clear) = r.clear else {
        fault(
            r.table,
            String::from("states no `clear`: a render drawing pieces is cleared at each use"),
        );
        return None;
    };
    let colour = || {
        let mut out = [0.; 4];
        if intent.string(clear).as_deref() == Some("transparent") {
            return Some(out);
        }
        if tree.shape(clear) != Shape::Array || tree.len(clear) != out.len() {
            return None;
        }
        for (one, dst) in tree.children(clear).zip(&mut out) {
            *dst = tree.float(one).filter(|v| (0.0..=1.0).contains(v))? as f32;
        }
        Some(out)
    };
    let Some(clear) = colour() else {
        fault(
            clear,
            String::from(
                "`clear` is neither `\"transparent\"` nor `[red, green, blue, alpha]`, each 0 to 1",
            ),
        );
        return None;
    };
    listed.then_some(Drawing { pieces, clear })
}

pub struct Settings {
    pub size: Option<[u32; 2]>,
    pub srgb: Option<bool>,
    pub vertices: Option<u32>,
    pub strip: bool,
}

/// Non-drawing renders either replace a file or compose named textures.
pub fn settings(
    it: &Intent<'_>,
    r: &Render,
    fault: &mut impl FnMut(Id, String),
) -> Option<Settings> {
    if let Some(clear) = r.clear {
        fault(clear, "`clear` is read only where it `draws` pieces".into())
    }
    if r.into.is_some() {
        for (key, one) in [("replaces", r.replaces), ("size", r.size), ("srgb", r.srgb)] {
            if let Some(one) = one {
                fault(
                    one,
                    format!(
                        "`{key}` is not read where it draws `into` textures, whose own tables state them"
                    ),
                );
            }
        }
    }
    let size = r
        .size
        .and_then(|at| dimensions(it, at).map_err(|why| fault(at, why)).ok());
    let vertices = count(it, r.vertices, None, fault);
    let srgb = r.srgb.and_then(|at| {
        it.tree.boolean(at).or_else(|| {
            fault(at, "`srgb` is not true or false".into());
            None
        })
    });
    let strip = strip(it, r.topology, fault)?;
    if r.size.is_some() && size.is_none()
        || r.vertices.is_some() && vertices.is_none()
        || r.srgb.is_some() && srgb.is_none()
        || r.unknown
            .is_some_and(|at| it.tree.shape(at) != Shape::Array)
    {
        return None;
    }
    Some(Settings {
        size,
        srgb,
        vertices,
        strip,
    })
}

pub fn count(
    it: &Intent<'_>,
    at: Option<Id>,
    fallback: Option<u32>,
    fault: &mut impl FnMut(Id, String),
) -> Option<u32> {
    let Some(at) = at else { return fallback };
    let n = it
        .tree
        .integer(at)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0);
    if n.is_none() {
        fault(at, format!("`{}` is not a count", it.key(at)));
    }
    n
}

pub fn strip(
    it: &Intent<'_>,
    topology: Option<Id>,
    fault: &mut impl FnMut(Id, String),
) -> Option<bool> {
    let Some(at) = topology else {
        return Some(true);
    };
    let word = it
        .string(at)
        .filter(|word| matches!(&**word, "strip" | "list"));
    if word.is_none() {
        fault(
            at,
            format!("`topology = {}` is neither strip nor list", it.text(at)),
        );
    }
    word.map(|word| word != "list")
}
