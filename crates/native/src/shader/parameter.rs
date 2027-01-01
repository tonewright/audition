//! What a shader's parameter holds: a value, a switch or what the frame moves.
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;

#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    Number(f64),
    Switch(String),
    Time(f64),
    Moving(Moving),
    Width,
    Height,
}

/// What a parameter holds from frame to frame, past the clock scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moving {
    /// Seconds of the game's clock by `scale`, and `plus`.
    Clock { scale: f64, plus: f64 },
    /// Frames since the game started, by this.
    Frames(f64),
    /// Seconds since the frame before by `scale`, never past `most`.
    Step { scale: f64, most: Option<f64> },
}

fn moving(t: &Tree<'_>, at: Id) -> Option<Parameter> {
    let number = |key: &str| t.get(at, key).map(|id| t.float(id));
    let stated: Vec<&str> = t.entries(at).map(|(key, _)| key).collect();
    let moving = match stated[..] {
        ["time", "plus"] | ["plus", "time"] => Moving::Clock {
            scale: number("time")??,
            plus: number("plus")??,
        },
        ["frames"] => Moving::Frames(number("frames")??),
        ["step"] | ["step", "most"] | ["most", "step"] => Moving::Step {
            scale: number("step")??,
            most: match number("most") {
                Some(most) => Some(most?),
                None => None,
            },
        },
        _ => return None,
    };
    Some(Parameter::Moving(moving))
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
            _ => moving(t, at),
        },
        Shape::Table => moving(t, at),
        _ => None,
    };
    value.ok_or_else(||format!(
        "`{}` is none of a number, a switch, `{{ time = <scale> }}`, `{{ time = <scale>, plus = <number> }}`, `{{ frames = <scale> }}`, `{{ step = <scale>, most = <number> }}` and `{{ screen = \"width\" }}`",
        it.text(at)
    ))
}
