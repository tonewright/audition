// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::plan::Finding;
use stave_schema::Fault;

/// Only types and wording that depend on the embedding runtime.
pub trait Host {
    type Version: Copy;
    type Refused: std::fmt::Display;
    type Shader: std::fmt::Display;
    const OBSERVED: &'static str;
    fn version(stated: Self::Version) -> String;
    fn unswitched(variable: &str) -> String;
}

pub struct Report<H: Host> {
    pub line: usize,
    pub found: Found<H>,
}

impl<H: Host> Report<H> {
    /// Coverage gaps are separate from findings and warnings.
    pub fn unchecked(&self) -> bool {
        matches!(self.found, Found::UncheckedExport { .. })
    }
    pub fn export_warning(&self) -> bool {
        matches!(self.found, Found::ExportWarning { .. })
    }
}

pub enum Found<H: Host> {
    ExportWarning {
        code: &'static str,
        what: String,
    },
    /// This report's line belongs to the export, not the description.
    Export {
        code: &'static str,
        what: String,
    },
    /// Bounds or file evidence is unavailable at an export declaration.
    UncheckedExport {
        check: &'static str,
        what: String,
    },
    Version {
        stated: H::Version,
    },
    Record {
        file: &'static str,
        why: String,
    },
    Unreadable {
        why: String,
    },
    Fault(Fault),
    Lint(Finding),
    Missing {
        path: String,
    },
    Empty {
        path: String,
    },
    Refused {
        path: String,
        why: H::Refused,
    },
    Size {
        path: String,
        bytes: u64,
        vertices: u32,
        stride: u32,
    },
    Rig {
        why: String,
    },
    Unswitched {
        name: String,
    },
    Unresolved {
        what: String,
    },
    Levels {
        what: String,
    },
    Object {
        name: String,
    },
    ObjectMoved {
        stated: String,
        named: String,
        armed: bool,
    },
    Kept {
        at: String,
        ours: String,
        theirs: String,
    },
    Toml {
        what: String,
    },
    Doubt {
        what: String,
    },
    Unworded {
        word: String,
        object: String,
        /// Additional one-based input lines for this game word.
        related: Vec<usize>,
    },
    Unheld {
        key: String,
        object: String,
    },
    Unmoved {
        key: String,
    },
    Unpulled {
        slider: String,
        why: String,
    },
    KeptOff {
        key: String,
        why: KeptOff,
    },
    Unknown {
        word: String,
        nearest: Option<texture_words::TextureWord>,
    },
    Foreign {
        word: String,
    },
    Unmade {
        render: String,
        replaces: String,
        why: Vec<H::Shader>,
    },
    Alone {
        material: String,
        file: String,
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptOff {
    Lacking { object: String },
    Regionless { starts: Vec<String> },
    Tongue,
}

impl std::fmt::Display for KeptOff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lacking { object } => write!(f, "but no face of this mod and no face of {object} has a key by that name: the expression is not worn"),
            Self::Regionless { starts } => {
                let starts: Vec<String> = starts.iter().map(|start| format!("`{start}`")).collect();
                write!(f, "which is of no part of the face, as it starts with none of {}: the expression is not worn", starts.join(", "))
            }
            Self::Tongue => f.write_str("which is no key of the tongue: it is left out, and an expression or a step of such keys alone is not worn"),
        }
    }
}

impl<H: Host> std::fmt::Display for Found<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Export { code, what } => write!(f, "{code}: {what}"),
            Self::ExportWarning { code, what } => write!(f, "Warning {code}: {what}"),
            Self::UncheckedExport { what, .. } => write!(f, "Unchecked: {what}"),
            Self::Version { stated } => write!(f, "{}", H::version(*stated)),
            Self::Record { why, .. } | Self::Unreadable { why } => write!(f, "{why}"),
            Self::Fault(Fault::UnknownHeader { name, .. }) => {
                write!(f, "[{name}] is not a block this format has")
            }
            Self::Fault(Fault::UnknownKey { header, key, .. }) if header.is_empty() => {
                write!(f, "`{key}` is not a top-level key")
            }
            Self::Fault(Fault::UnknownKey { header, key, .. }) => {
                write!(f, "`{key}` is not a key of [{header}]")
            }
            Self::Lint(finding) => write!(f, "{finding}"),
            Self::Empty { path } => write!(f, "{path} is empty"),
            Self::Missing { path } => write!(f, "{path} does not exist"),
            Self::Refused { path, why } => write!(f, "{path} is not read: {why}"),
            Self::Unresolved { what } | Self::Doubt { what } => write!(f, "{what}"),
            Self::Levels { what } => write!(f, "{}: {what}", H::OBSERVED),
            Self::Object { name } => write!(
                f,
                "`{name}` is not an object of the game's list: the mod is filed as one not known"
            ),
            Self::ObjectMoved {
                stated,
                named,
                armed: true,
            } => write!(
                f,
                "`{stated}` is stated, but the meshes draw the weapon `{named}`, which every reader takes: the next import states it"
            ),
            Self::ObjectMoved {
                stated,
                named,
                armed: false,
            } => write!(
                f,
                "`{stated}` is stated, but the meshes dress `{named}`: the object stays as stated until somebody changes it"
            ),
            Self::Kept { at, ours, theirs } => write!(
                f,
                "{at}: this description's {ours} was kept over the update's {theirs}"
            ),
            Self::Toml { what } => write!(f, "{what}"),
            Self::Unworded {
                word,
                object,
                related,
            } => {
                write!(
                    f,
                    "Overtone's tables name no one texture as {object}'s {word} on this part: the material binds it only where the game's files, read with keys, name one"
                )?;
                match related.as_slice() {
                    [] => Ok(()),
                    [line] => write!(f, " (also used on line {line})"),
                    lines => write!(f, " (also used on {} other lines)", lines.len()),
                }
            }
            Self::Unheld { key, object } => write!(
                f,
                "`{key}` is held still, but no mesh of this mod and no face of {object} has a key by that name: it holds nothing"
            ),
            Self::Unmoved { key } => write!(
                f,
                "`{key}` is moved by a switch or a slider, but no mesh of this mod has a shape key by that name: it moves nothing"
            ),
            Self::Unpulled { slider, why } => {
                write!(f, "the slider `{slider}` pulls nothing: {why}")
            }
            Self::KeptOff { key, why } => write!(f, "an expression names `{key}`, {why}"),
            Self::Unknown {
                word,
                nearest: Some(nearest),
            } => write!(
                f,
                "`{word}` is not a texture word this version knows, so its texture waits: perhaps `{}`",
                nearest.key()
            ),
            Self::Unknown {
                word,
                nearest: None,
            } => write!(
                f,
                "`{word}` is no key or texture word this version knows: it is kept, and its texture waits for a version that knows it"
            ),
            Self::Foreign { word } => write!(
                f,
                "`{word}` is a texture of another game, and this one draws nothing by it"
            ),
            Self::Rig { why } => write!(f, "{why}; this mesh is not drawn"),
            Self::Unswitched { name } => f.write_str(&H::unswitched(name)),
            Self::Unmade {
                render,
                replaces,
                why,
            } => {
                let why: Vec<String> = why.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "[render.{render}] is not made, so {replaces} is worn as it is: {}",
                    why.join("; ")
                )
            }
            Self::Alone {
                material,
                file,
                error,
            } => write!(
                f,
                "the material {material}'s {file} holds no vertex shader that compiles, so the part's own draws it: {error}"
            ),
            Self::Size {
                path,
                bytes,
                vertices,
                stride,
            } => write!(
                f,
                "{path} is {bytes} bytes; {vertices} vertices at stride {stride} is {}",
                u64::from(*vertices) * u64::from(*stride)
            ),
        }
    }
}

impl<H: Host> std::fmt::Display for Report<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.found)
    }
}
