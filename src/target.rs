use crate::{
    Constraint, Counts,
    Severity::Error,
    report::{Output, Source},
};
use serde::{Deserialize, Serialize};
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;
use stave_records::Export;
use std::collections::{BTreeMap, BTreeSet};

const MAX_FORM_ID: u32 = 0x00ff_ffff;

/// A host's explicit facts for one game, object and runtime build.
/// None means unknown. Selectors are the complete accepted spellings (including aliases).
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Target {
    pub schema: u32,
    pub game: String,
    pub object: String,
    pub runtime: String,
    pub figures: Option<Vec<String>>,
    #[serde(default)]
    pub forms: Vec<Form>,
    pub selectors: Option<BTreeSet<String>>,
    pub parameter_rows: Option<usize>,
    pub spring_limit: Option<u32>,
    #[serde(default)]
    pub meshes: BTreeMap<String, MeshFacts>,
    pub resolved: Option<Resolved>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub id: u32,
    pub names: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MeshFacts {
    /// Keys are canonical decimal component numbers. Only for explicit lists.
    pub minimum_bones: BTreeMap<String, u32>,
}

/// Peak simultaneous slots per mesh after expansion for this exact input pair.
/// The producer must refresh this when external assets or runtime settings change.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Resolved {
    pub fingerprint: String,
    pub spring_slots: BTreeMap<String, u32>,
}

impl Target {
    /// Start with the native defaults and no optional host evidence.
    /// [`crate::Checker::with_target`] validates the complete profile.
    ///
    /// ```
    /// let mut target = audition::Target::new("sample", "Dancer", "1.0");
    /// target.parameter_rows = Some(128);
    /// let checker = audition::Checker::new().with_target(target).unwrap();
    /// ```
    pub fn new(
        game: impl Into<String>,
        object: impl Into<String>,
        runtime: impl Into<String>,
    ) -> Self {
        Self {
            schema: 1,
            game: game.into(),
            object: object.into(),
            runtime: runtime.into(),
            figures: None,
            forms: Vec::new(),
            selectors: None,
            parameter_rows: None,
            spring_limit: None,
            meshes: BTreeMap::new(),
            resolved: None,
        }
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        let target: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        target.validate()?;
        Ok(target)
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.parameter_rows == Some(0) {
            return Err("Supply a positive shader parameter row count".into());
        }
        if self.schema != 1 {
            return Err("Expected target schema 1".into());
        }
        if [&self.game, &self.object, &self.runtime]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err("Supply game, object and runtime build".into());
        }
        if self
            .selectors
            .as_ref()
            .is_some_and(|s| s.iter().any(|v| v.trim().is_empty()))
        {
            return Err("Empty bone selector".into());
        }
        let mut ids = BTreeSet::new();
        let unique = |names: &[String]| {
            let mut seen = BTreeSet::new();
            names
                .iter()
                .all(|n| !n.trim().is_empty() && seen.insert(n.to_ascii_lowercase()))
        };
        if self.figures.is_none() && !self.forms.is_empty()
            || self.figures.as_ref().is_some_and(|names| !unique(names))
            || self.forms.iter().any(|f| {
                f.id > MAX_FORM_ID || f.names.is_empty() || !unique(&f.names) || !ids.insert(f.id)
            })
        {
            return Err("Supply unique names in each list and unique 24-bit form IDs.".into());
        }
        for (mesh, facts) in &self.meshes {
            if mesh.trim().is_empty()
                || facts
                    .minimum_bones
                    .keys()
                    .any(|key| key.parse::<u32>().map_or(true, |n| n.to_string() != *key))
            {
                return Err("Expected mesh name and canonical component numbers".into());
            }
        }
        if let Some(resolved) = &self.resolved
            && (self.spring_limit.is_none()
                || resolved.fingerprint.parse::<blake3::Hash>().is_err())
        {
            return Err("Resolved facts require a spring limit and a BLAKE3 fingerprint".into());
        }
        Ok(())
    }

    pub(crate) fn matches(&self, it: &Intent<'_>, src: &Source<'_>, out: &mut Output) -> bool {
        for (key, id, value) in [
            ("game", it.game, &self.game),
            ("object", it.object, &self.object),
        ] {
            if let Some(at) = id {
                if it.string(at).as_deref() != Some(value) {
                    out.add(
                        src.at(it.tree.span(at)),
                        "TARGET001",
                        Error,
                        format!("The supplied target requires {key} = {value:?}."),
                    );
                    return false;
                }
            } else {
                out.skip(
                    "target",
                    format!("Missing {key} in description. Cannot verify the supplied target."),
                );
                return false;
            }
        }
        true
    }
}

pub(crate) fn selectors(
    it: &Intent<'_>,
    src: &Source<'_>,
    target: Option<&Target>,
    out: &mut Output,
) {
    if it.bones.is_empty() {
        return;
    }
    let Some(known) = target.and_then(|t| t.selectors.as_ref()) else {
        out.skip(
            "bone_names",
            "Supply the target's complete accepted bone selectors.",
        );
        return;
    };
    let mut corrections = BTreeMap::new();
    for &table in &it.bones {
        if let Some(list) = it.tree.get(table, "bones") {
            for id in it.tree.children(list) {
                if let Some(name) = it.string(id)
                    && !known.contains(name.as_ref())
                {
                    let finding = out.add(
                        src.at(it.tree.span(id)),
                        "BONE001",
                        Error,
                        format!(
                            "Unknown bone selector {name:?} in group {:?}.",
                            it.key(table)
                        ),
                    );
                    finding.suggestion = corrections
                        .entry(name.into_owned())
                        .or_insert_with_key(|name| {
                            stave_schema::correction(name, known.iter().map(String::as_str))
                                .map(str::to_owned)
                        })
                        .clone();
                }
            }
        }
    }
}

pub(crate) fn springs(
    export: &Export,
    tree: &Tree<'_>,
    src: &Source<'_>,
    target: Option<&Target>,
    out: &mut Output,
) {
    let Some((limit, resolved)) = target.and_then(|t| t.spring_limit.zip(t.resolved.as_ref()))
    else {
        out.skip(
            "spring_capacity",
            "Supply resolved per-mesh slot counts and a runtime limit.",
        );
        return;
    };
    if out.fingerprint.as_deref() != Some(&resolved.fingerprint) {
        out.skip(
            "spring_capacity",
            "Resolved counts are stale for these description and export bytes.",
        );
        return;
    }
    let names: BTreeSet<_> = export.meshes.iter().map(|m| tree.key(m.table)).collect();
    if names.is_empty()
        || names
            .iter()
            .copied()
            .ne(resolved.spring_slots.keys().map(String::as_str))
    {
        out.skip(
            "spring_capacity",
            "Resolved counts must cover exactly the exported meshes.",
        );
        return;
    }
    for mesh in &export.meshes {
        let name = tree.key(mesh.table);
        let count = resolved.spring_slots[name];
        if count > limit {
            let message = format!(
                "Mesh {name:?} requires {count} simultaneous spring slots. The runtime allows {limit}."
            );
            out.add(src.at(tree.key_span(mesh.table)), "PHYS001", Error, message)
                .counts = Some(Counts {
                actual: count.into(),
                limit: limit.into(),
                constraint: Constraint::Maximum,
            });
        }
    }
}

pub(crate) fn palettes(
    export: &Export,
    tree: &Tree<'_>,
    src: &Source<'_>,
    target: Option<&Target>,
    out: &mut Output,
) {
    for mesh in &export.meshes {
        let name = tree.key(mesh.table);
        let facts = target.and_then(|t| t.meshes.get(name));
        let mut seen = BTreeSet::new();
        for part in &mesh.components {
            let component = || crate::ComponentRef {
                mesh: name.to_owned(),
                number: part.number,
            };
            let at = part.table;
            if !seen.insert(part.number) {
                out.add(
                    src.at(tree.key_span(at)),
                    "EXPORT003",
                    Error,
                    format!(
                        "Duplicate component number {} in mesh {name:?}.",
                        part.number
                    ),
                )
                .component = Some(component());
            }
            let required = facts.and_then(|f| f.minimum_bones.get(&part.number.to_string()));
            let Some(list) = tree.get(at, "bones") else {
                if required.is_some() {
                    out.skip_palette(
                        component(),
                        crate::SkipCause::ImplicitPalette,
                        format!(
                            "Mesh {name:?}, component {} uses an implicit mapping.",
                            part.number
                        ),
                    )
                }
                continue;
            };
            // The export reserves u16::MAX for an unreadable bone list.
            let valid = |id: Id| {
                tree.source()
                    .get(tree.span(id).from as usize..tree.span(id).to as usize)
                    .and_then(|s| s.parse::<u16>().ok())
                    .is_some_and(|n| n != u16::MAX)
            };
            if tree.shape(list) != Shape::Array || !tree.children(list).all(valid) {
                out.add(
                    src.at(tree.span(list)),
                    "BONE002",
                    Error,
                    "Expected a list of decimal bone slots from 0 to 65534.",
                )
                .component = Some(component());
                continue;
            }
            let Some(&min) = required else {
                out.skip_palette(
                    component(),
                    crate::SkipCause::MissingPaletteMinimum,
                    format!(
                        "No minimum list size for mesh {name:?}, component {}.",
                        part.number
                    ),
                );
                continue;
            };
            let count = tree.children(list).count() as u64;
            if count < u64::from(min) {
                let message = format!(
                    "Mesh {name:?}, component {} lists {count} bone slots. The target needs at least {min}.",
                    part.number
                );
                let finding = out.add(src.at(tree.span(list)), "BONE003", Error, message);
                finding.component = Some(component());
                finding.counts = Some(Counts {
                    actual: count,
                    limit: min.into(),
                    constraint: Constraint::Minimum,
                });
            }
        }
    }
}
