//! Read the author's record once. Partial inventories cannot prove absence.
use stave_doc::{FaultKind, Span};
use stave_records::{Error, Export, File, Kind};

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
    let file = File::read(Kind::Export, text).map_err(|why| {
        let (at, message) = match why {
            Error::Syntax(f) => (f.span, syntax(f.kind).to_owned()),
            Error::Version(_) => (
                Span::default(),
                format!(
                    "Missing or unsupported export version. Re-export with a tool that writes {}.",
                    Kind::Export.header().trim()
                ),
            ),
            _ => (
                Span::default(),
                "Cannot read the export. Regenerate it from the source mesh.".into(),
            ),
        };
        vec![Problem {
            at,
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
