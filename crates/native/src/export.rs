//! Read the author's record once. Partial inventories cannot prove absence.
use stave_doc::{FaultKind, Shape, Span, Tree};
use stave_records::{Component, Error, Export, File, Kind};

#[derive(Clone, Debug)]
pub struct Problem {
    pub at: Span,
    pub code: &'static str,
    pub message: String,
}

pub fn syntax(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::KeyTwice => "Duplicate key. Keep one definition in this table.",
        FaultKind::TableTwice => "Duplicate table. Combine its entries under one header.",
        FaultKind::NotATable => "This key is both a value and a table. Give them different names.",
        FaultKind::BadValue => "Invalid TOML value. Check quotes, brackets and separators.",
        FaultKind::BadKey => "Invalid TOML key. Quote names containing spaces or punctuation.",
        FaultKind::Stray => "Expected a table header, key assignment or comment.",
    }
}

pub fn read(text: &str) -> Result<(File<'_>, Export), Vec<Problem>> {
    let file = File::read_located(Kind::Export, text).map_err(|failure| {
        let message = match failure.reason {
            Error::Syntax(f) => syntax(f.kind).to_owned(),
            Error::Version(_) => {
                let reason = if failure.missing.is_some() {
                    "Missing"
                } else {
                    "Unsupported"
                };
                format!(
                    "{reason} export version. Re-export with a tool that writes {}.",
                    Kind::Export.header().trim()
                )
            }
            _ => "Cannot read the export. Regenerate it from the source mesh.".into(),
        };
        vec![Problem {
            at: failure.span.unwrap_or_default(),
            code: "EXPORT001",
            message,
        }]
    })?;
    let export = file.export().expect("checked export kind");
    if export.unread.is_empty() {
        return Ok((file, export));
    }
    let tree = file.tree();
    Err(export
        .unread
        .into_iter()
        .map(|id| Problem {
            at: tree.key_span(id),
            code: "EXPORT002",
            message: format!("Unrecognized or malformed export entry {:?}.", tree.key(id)),
        })
        .collect())
}

/// Evidence from a component's bone list, independent of target requirements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Implicit,
    Invalid(Span),
    Explicit { at: Span, slots: u64 },
}

/// Inspect an exported component using the tree it came from. An empty list
/// is explicit. Only decimal slots below the reserved u16::MAX are usable.
pub fn palette(tree: &Tree<'_>, part: &Component) -> Palette {
    let Some(list) = tree.get(part.table, "bones") else {
        return Palette::Implicit;
    };
    let at = tree.span(list);
    if tree.shape(list) != Shape::Array {
        return Palette::Invalid(at);
    }
    let mut slots = 0;
    for id in tree.children(list) {
        let raw = tree.span(id).of(tree.source());
        if !matches!(raw.parse::<u16>(), Ok(n) if n != u16::MAX) {
            return Palette::Invalid(at);
        }
        slots += 1;
    }
    Palette::Explicit { at, slots }
}
