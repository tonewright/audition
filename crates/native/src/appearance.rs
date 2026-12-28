//! Description values shared between author checks and the rendering host.
use crate::references::Issue;
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use std::collections::{BTreeMap, BTreeSet};

const MIN_WET_OPACITY: f64 = 0.1;

#[derive(Debug)]
pub struct Opacity {
    pub density: f32,
    pub masked: bool,
    pub edge: f32,
    pub gradient: Option<Gradient>,
    pub wet: Option<(String, f32)>,
}
#[derive(Debug)]
pub struct Gradient {
    pub top: f32,
    pub bottom: f32,
    pub from: f32,
    pub to: f32,
}
#[derive(Debug, Clone, Copy)]
pub enum Space {
    Srgb,
    Linear,
}

#[derive(Default)]
pub struct Appearance {
    pub opacity: BTreeMap<Id, Opacity>,
    pub outlines: BTreeMap<Id, f32>,
    pub shadows: BTreeMap<Id, bool>,
    pub stills: BTreeMap<Id, Vec<String>>,
    pub spaces: Vec<(String, Space)>,
}

fn fraction(tree: &Tree<'_>, at: Id, key: &str) -> Result<f32, String> {
    tree.float(at)
        .filter(|v| (0.0..=1.0).contains(v))
        .map(|v| v as f32)
        .ok_or_else(|| format!("{key} = {} is not a number from 0 to 1", tree.text(at)))
}

/// Layers accept a single fraction. Shader blend support is a host fact.
pub fn layer(tree: &Tree<'_>, at: Id) -> Result<f32, String> {
    if tree.is_table(at) {
        return Err("a layer's opacity is a number from 0 to 1, never a table".into());
    }
    fraction(tree, at, "opacity")
}

fn opacity(it: &Intent<'_>, at: Id, issues: &mut Vec<Issue>) -> Result<Opacity, String> {
    let t = &it.tree;
    let mut value = Opacity {
        density: 1.0,
        masked: false,
        edge: 0.0,
        gradient: None,
        wet: None,
    };
    if !t.is_table(at) {
        value.density = fraction(t, at, "opacity")?;
        return Ok(value);
    }
    let mut g = Gradient {
        top: 1.0,
        bottom: 1.0,
        from: 0.0,
        to: 1.0,
    };
    let (mut wet, mut by) = (None, None);
    for (key, node) in t.entries(at) {
        match key {
            "density" => value.density = fraction(t, node, "opacity")?,
            "edge" => value.edge = fraction(t, node, key)?,
            "top" => g.top = fraction(t, node, key)?,
            "bottom" => g.bottom = fraction(t, node, key)?,
            "from" => g.from = fraction(t, node, key)?,
            "to" => g.to = fraction(t, node, key)?,
            "mask" => {
                value.masked = t
                    .boolean(node)
                    .ok_or_else(|| format!("mask = {} is not true or false", t.text(node)))?
            }
            "wet" => {
                wet = Some(
                    t.float(node)
                        .filter(|v| (MIN_WET_OPACITY..=1.0).contains(v))
                        .ok_or_else(|| {
                            format!(
                                "wet = {} is not a number from {MIN_WET_OPACITY} to 1",
                                t.text(node)
                            )
                        })? as f32,
                )
            }
            "by" => {
                by = Some((
                    node,
                    t.string(node)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| format!("by = {} is not a slider's name", t.text(node)))?,
                ))
            }
            _ => return Err(format!("opacity has no key `{key}`")),
        }
    }
    if g.from >= g.to {
        return Err(format!("from = {} is not below to = {}", g.from, g.to));
    }
    match (wet, by) {
        (Some(w), None) => return Err(format!("opacity's wet = {w} names no value in by")),
        (Some(w), Some((node, slider))) if w < 1.0 => {
            if it.declares_value(&slider) {
                value.wet = Some((slider.into_owned(), w))
            } else {
                let message = format!(
                    "opacity's by names {slider}, which is no slider of the mod, so it stays dry"
                );
                issues.push(Issue::new(it, node, "OPACITY002", message));
            }
        }
        (None, Some((node, _))) => issues.push(
            Issue::new(
                it,
                node,
                "OPACITY003",
                "opacity's by changes nothing without wet".into(),
            )
            .advice(),
        ),
        _ => {}
    }
    if g.top == g.bottom {
        value.density *= g.top;
        if t.get(at, "from").is_some() || t.get(at, "to").is_some() {
            issues.push(
                Issue::new(
                    it,
                    at,
                    "OPACITY003",
                    "its top and bottom are as see-through, so from and to change nothing".into(),
                )
                .advice(),
            );
        }
    } else {
        value.gradient = Some(g)
    }
    Ok(value)
}

impl Appearance {
    /// Supply resolved choice values and the host's path comparison key.
    pub fn read<K: Ord>(
        it: &Intent<'_>,
        choices: &BTreeMap<Id, i32>,
        path_key: impl Fn(&str) -> K,
        issues: &mut Vec<Issue>,
    ) -> Self {
        let mut out = Self::default();
        let tree = &it.tree;
        let mut seen = BTreeSet::new();
        for &at in &it.spaces {
            let file = it.key(at).trim_start_matches('/');
            let space = match it.string(at).as_deref() {
                Some(s) if s.eq_ignore_ascii_case("linear") => Space::Linear,
                Some(s) if s.eq_ignore_ascii_case("srgb") => Space::Srgb,
                _ => {
                    let message = format!(
                        "[color_space] reads `{file}` in a space that is not \"srgb\" or \"linear\""
                    );
                    issues.push(Issue::new(it, at, "SPACE001", message));
                    continue;
                }
            };
            if seen.insert(path_key(file)) {
                out.spaces.push((file.to_owned(), space))
            } else {
                issues.push(Issue::new(
                    it,
                    at,
                    "SPACE002",
                    format!("[color_space] states `{file}` twice, and only the first is read"),
                ))
            }
        }
        for at in it
            .adjusts
            .iter()
            .flat_map(|a| &a.carries)
            .filter(|&&id| it.key(id) == "outline")
        {
            out.outline(it, *at, true, issues);
        }
        for p in &it.components {
            out.run(it, p.outline, p.shadow, None, issues)
        }
        for p in &it.pieces {
            out.run(it, p.outline, p.shadow, p.opacity, issues)
        }
        for o in &it.options {
            let shown: BTreeSet<_> = o
                .content
                .iter()
                .filter(|c| c.show.is_some_and(|id| !tree.is_empty(id)))
                .filter_map(|c| choices.get(&c.table))
                .collect();
            for c in &o.content {
                let Some(value) = choices.get(&c.table) else {
                    continue;
                };
                out.run(it, c.outline, c.shadow, c.opacity, issues);
                if let Some(at) = c.opacity
                    && out.opacity.contains_key(&at)
                    && !shown.contains(value)
                {
                    issues.push(
                        Issue::new(
                            it,
                            at,
                            "OPACITY004",
                            format!(
                                "{} {} states opacity and shows no piece, so it fades nothing",
                                it.key(o.table),
                                it.key(c.table)
                            ),
                        )
                        .advice(),
                    );
                }
                if let Some(at) = c.still {
                    out.still(
                        it,
                        at,
                        || format!("{} {}", it.key(o.table), it.key(c.table)),
                        issues,
                    )
                }
            }
        }
        for (i, r) in it.rules.iter().enumerate() {
            if let Some(at) = r.still {
                out.still(it, at, || format!("[[rule]] {}", i + 1), issues)
            }
        }
        out
    }

    fn still(
        &mut self,
        it: &Intent<'_>,
        at: Id,
        label: impl FnOnce() -> String,
        issues: &mut Vec<Issue>,
    ) {
        let t = &it.tree;
        if t.shape(at) == Shape::Array
            && let Some(names) = t
                .children(at)
                .map(|id| it.string(id).map(|s| s.into_owned()))
                .collect::<Option<Vec<_>>>()
        {
            self.stills.insert(at, names);
        } else {
            issues.push(Issue::new(
                it,
                at,
                "STILL001",
                format!(
                    "{} holds still {}, which is not a list of shape keys",
                    label(),
                    t.text(at)
                ),
            ));
        }
    }

    fn run(
        &mut self,
        it: &Intent<'_>,
        outline: Option<Id>,
        shadow: Option<Id>,
        density: Option<Id>,
        issues: &mut Vec<Issue>,
    ) {
        if let Some(at) = outline {
            self.outline(it, at, false, issues)
        }
        if let Some(at) = shadow {
            if let Some(value) = it.tree.boolean(at) {
                self.shadows.insert(at, value);
            } else {
                issues.push(Issue::new(
                    it,
                    at,
                    "SHADOW001",
                    format!("shadow = {} is neither true nor false", it.tree.text(at)),
                ))
            }
        }
        if let Some(at) = density {
            match opacity(it, at, issues) {
                Ok(o) => {
                    self.opacity.insert(at, o);
                }
                Err(why) => issues.push(Issue::new(it, at, "OPACITY001", why)),
            }
        }
    }

    fn outline(&mut self, it: &Intent<'_>, at: Id, kept: bool, issues: &mut Vec<Issue>) {
        let tree = &it.tree;
        let scale = tree
            .float(at)
            .or_else(|| tree.integer(at).map(|n| n as f64))
            .map(|v| v as f32);
        let Some(k) = scale.filter(|k| k.is_finite() && *k >= 0.0) else {
            issues.push(Issue::new(
                it,
                at,
                "OUTLINE001",
                format!(
                    "outline = {} is not a scale of the game's outline",
                    tree.text(at)
                ),
            ));
            return;
        };
        if !kept {
            self.outlines.insert(at, k);
        }
        // Outlines can only be disabled or drawn at the original width.
        if kept || (k != 0.0 && k != 1.0) {
            let why = if kept {
                "is kept, and not drawn until an adjustment is"
            } else {
                "is drawn at the game's width, as no build scales it yet"
            };
            issues.push(
                Issue::new(
                    it,
                    at,
                    "OUTLINE002",
                    format!("outline = {} {why}", tree.text(at)),
                )
                .advice(),
            )
        }
    }
}

/// A resolved cut takes precedence over a masked fade on the same piece.
pub fn mask_conflict(piece: &str, cut: bool, masked: impl FnOnce() -> bool) -> Option<String> {
    (cut && masked()).then(|| {
        format!("{piece} is cut and sheer through its mask, so the cut wins and it fades flat")
    })
}
