use crate::{
    Severity::{Error, Warning},
    report::{Output, Source},
};
use stave_controls::{Author, Given, Issue};
use stave_intent::Intent;
use stave_schema::Expected;

fn expectation(expected: &Expected) -> String {
    match expected {
        Expected::Key(_) => "Unknown key.".into(),
        Expected::KeyPattern(_) => "Invalid key spelling.".into(),
        Expected::Required(key) => format!("Missing required key {key:?}."),
        Expected::Type(kind) => format!("Expected type {kind}."),
        Expected::Constant(value) => format!("Expected {value}."),
        Expected::Among(values) => format!("Choose one of {values}."),
        Expected::Pattern(pattern) => format!("Expected a value matching {pattern}."),
        Expected::Bound(kind, v) => format!("The {kind} is {v}."),
        Expected::Alternative(_, _) => "Value does not match an accepted form.".into(),
    }
}

pub(crate) fn check(it: &Intent<'_>, src: &Source<'_>, export: Option<&str>, out: &mut Output) {
    if it
        .id
        .and_then(|id| it.string(id))
        .is_none_or(|s| s.trim().is_empty())
    {
        out.add(
            it.id
                .map_or_else(|| src.beginning(), |id| src.at(it.tree.span(id))),
            "ID001",
            Warning,
            "No usable mod id. Have the launcher assign one before activation.",
        );
    }
    for item in Author::read(it, &Given::default(), export).findings() {
        let at = src.at(item.span);
        let text = &src.text[at.start..at.end];
        let (code, severity, message) = match &item.issue {
            Issue::Syntax(kind) => (
                "DESC001",
                Error,
                format!("Invalid description syntax ({kind:?})."),
            ),
            Issue::Schema(expected) => ("DESC002", Error, expectation(expected)),
            Issue::Unread => (
                "DESC003",
                Error,
                format!("Unrecognized or malformed field {text:?}."),
            ),
            Issue::Ahead => {
                out.skip("texture", format!("Unknown texture word {text:?}."));
                continue;
            }
            Issue::Control(wrong) | Issue::Condition(wrong) => (
                "CTRL001",
                if wrong.is_read() { Warning } else { Error },
                wrong.to_string(),
            ),
            Issue::Drape(why) => ("DESC004", Error, why.clone()),
            Issue::UnusedCondition => ("CTRL002", Warning, format!("Unused condition {text:?}.")),
            Issue::UnusedMaterial => ("REF001", Warning, format!("Unused material {text:?}.")),
            Issue::CircularMaterial => (
                "REF002",
                Error,
                format!("Circular material reference {text:?}."),
            ),
            Issue::MissingMaterial => ("REF003", Error, format!("Unknown material {text:?}.")),
            Issue::MissingMesh => ("REF004", Error, format!("Unknown mesh {text:?}.")),
            Issue::UncheckedMesh
            | Issue::UncheckedMaterial
            | Issue::UncheckedFigure
            | Issue::UncheckedValues => {
                out.skip(
                    "references",
                    format!(
                        "Insufficient context for {text:?} at line {} ({:?}).",
                        at.line, item.issue
                    ),
                );
                continue;
            }
        };
        out.add(at, code, severity, message).suggestion = item.suggestion.clone();
    }
}
