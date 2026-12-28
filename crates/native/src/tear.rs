//! Decode authored tear geometry without constructing a surface or a field.
use stave_doc::{Id, Shape};
use stave_intent::Intent;

// Native field limits. A smaller positive distance usually means metres were supplied.
pub const MAX_MM: f64 = 2000.0;
pub const MAX_SCATTER: u32 = 64;
const MIN_MM: f64 = 0.1;

pub struct Tear {
    pub at: Option<[f32; 3]>,
    pub count: Option<u32>,
    pub seed: Option<u32>,
    pub hole: f32,
    pub up: f32,
    pub down: f32,
    pub width: Option<f32>,
    pub rungs: Option<f32>,
}

pub fn read(it: &Intent<'_>, table: Id) -> Result<Tear, (Id, String)> {
    let t = &it.tree;
    let size = |key: &str| {
        let Some(id) = t.get(table, key) else {
            return Ok(None);
        };
        let Some(mm) = t.float(id).filter(|v| v.is_finite()) else {
            return Err((id, format!("`{key}` is not a number of millimetres")));
        };
        if mm < 0.0 {
            return Err((id, format!("`{key}` is below 0")));
        }
        if mm > MAX_MM {
            return Err((id, format!("`{key}` is {mm} millimetres: at most {MAX_MM}")));
        }
        if mm > 0.0 && mm < MIN_MM {
            return Err((
                id,
                format!("`{key}` is {mm} millimetres: write millimetres, not metres"),
            ));
        }
        Ok(Some(mm as f32))
    };
    let hole = size("hole")?.unwrap_or_default();
    let up = size("up")?.unwrap_or_default();
    let down = size("down")?.unwrap_or_default();
    let width = size("width")?;
    let rungs = size("rungs")?;
    let at = t
        .get(table, "at")
        .map(|id| {
            let mut point = [0.; 3];
            let error = || {
                (
                    id,
                    "`at` is not three numbers, a point in metres as Blender shows it".to_owned(),
                )
            };
            if t.shape(id) != Shape::Array || t.len(id) != point.len() {
                return Err(error());
            }
            for (one, dst) in t.children(id).zip(&mut point) {
                *dst = t
                    .float(one)
                    .map(|v| v as f32)
                    .filter(|v| v.is_finite())
                    .ok_or_else(error)?;
            }
            Ok(point)
        })
        .transpose()?;
    if let Some(id) = t.get(table, "count")
        && at.is_some()
    {
        return Err((
            id,
            "`count` is beside `at`: a tear is at a point or scattered".into(),
        ));
    }
    let whole = |key: &str, least, most| {
        t.get(table, key)
            .map(|id| {
                t.integer(id)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| (least..=most).contains(n))
                    .ok_or_else(|| {
                        (
                            id,
                            format!("`{key}` is not a whole number from {least} to {most}"),
                        )
                    })
            })
            .transpose()
    };
    let count = whole("count", 1, MAX_SCATTER)?;
    let seed = whole("seed", 0, u32::MAX)?;
    if width == Some(0.) && (up > 0. || down > 0.) {
        return Err((
            t.get(table, "width").unwrap_or(table),
            "`width` is 0: leave it out for ladders as wide as the hole".into(),
        ));
    }
    if hole == 0. && up == 0. && down == 0. {
        return Err((
            table,
            "`hole`, `up` and `down` are all 0: it opens nothing".into(),
        ));
    }
    Ok(Tear {
        at,
        count,
        seed,
        hole,
        up,
        down,
        width,
        rungs,
    })
}
