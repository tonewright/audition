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

pub(crate) fn check(
    it: &Intent<'_>,
    src: &Source<'_>,
    export: Option<&str>,
    target: Option<&crate::Target>,
    files: &dyn crate::Files,
    out: &mut Output,
) {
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
    let given = target
        .and_then(|t| {
            Some(
                Given::default().figured(
                    t.figures.clone()?,
                    t.forms
                        .iter()
                        .map(|f| stave_condition::figure::FormNames {
                            id: f.id,
                            names: f.names.clone(),
                            ..Default::default()
                        })
                        .collect(),
                ),
            )
        })
        .or_else(|| {
            files
                .figures()
                .map(|f| Given::default().figured(f.names, f.forms))
        })
        .unwrap_or_default();
    let view = Author::read(it, &given, export);
    let controls = view.controls();
    for rule in &it.rules {
        let Some(at) = rule.when else { continue };
        let Some(text) = it.string(at) else { continue };
        let Ok((guard, doubts)) =
            stave_condition::read_doubted(&text, &controls.words, &controls.named)
        else {
            continue;
        };
        if doubts.negated || !doubts.unknown.is_empty() {
            continue;
        }
        let available = controls
            .switches
            .iter()
            .map(|s| (s.variable.as_str(), s.when.as_ref(), s.values()));
        if let Some((index, value)) = crate::native::choice_owner(&guard, available) {
            let owner = &controls.switches[index];
            let choice = owner
                .choices
                .iter()
                .find(|c| c.value == value)
                .map(|c| c.spelled.clone())
                .unwrap_or_else(|| value.to_string());
            out.advise(
                src.at(it.tree.span(at)),
                "RULE001",
                format!(
                    "This rule can be written as {choice}.wear in [option.{}].",
                    owner.key
                ),
            );
        }
    }
    let switches = controls.switches.iter().map(|s| crate::native::Shortcut {
        table: s.table,
        keys: s
            .binding
            .forward
            .iter()
            .chain(&s.binding.back)
            .copied()
            .collect(),
        when: s.when.as_ref(),
        writes: vec![s.variable.as_str()],
    });
    let sliders = controls.sliders.iter().filter_map(|s| {
        Some(crate::native::Shortcut {
            table: s.table?,
            keys: s.key.into_iter().chain(s.back).collect(),
            when: None,
            writes: vec![],
        })
    });
    let looks = controls.looks.iter().map(|l| {
        (
            l.table,
            &l.binding.forward[..],
            &l.binding.back[..],
            l.when.as_ref(),
        )
    });
    let conflicts = crate::native::shortcut_conflicts(it, switches.chain(sliders), looks, |name| {
        controls.switch_called(name).map(|s| s.variable.as_str())
    });
    for (id, other) in conflicts {
        out.add(
            src.at(it.tree.span(id)),
            "BIND001",
            Warning,
            format!("Shortcut already taken by [{}].", it.tree.dotted(other)),
        );
    }
    for item in view.findings().iter().chain(view.audit().iter()) {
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
            Issue::UnusedMaterial => ("REF001", Warning, format!("Unused material {text}.")),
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
        let negated = matches!(
            item.issue,
            Issue::Control(stave_controls::Wrong::NegatedFigure)
                | Issue::Condition(stave_controls::Wrong::NegatedFigure)
        );
        let f = out.add(
            at,
            if negated { "FIGURE001" } else { code },
            severity,
            message,
        );
        if matches!(item.issue, Issue::UnusedCondition | Issue::UnusedMaterial) || negated {
            f.category = crate::Category::Advice;
        }
        f.suggestion = item.suggestion.clone();
    }
}
