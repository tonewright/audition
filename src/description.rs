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
) -> std::collections::BTreeMap<stave_doc::Id, i32> {
    if let Some(span) = crate::native::missing_id(it) {
        out.add(
            src.at(span),
            crate::native::ID_CODE,
            Warning,
            crate::native::ID_MESSAGE,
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
    for &at in &it.named {
        let name = it.key(at);
        if controls.named.contains_key(name)
            && view
                .uses(stave_controls::Symbol::Condition(name))
                .iter()
                .all(|r| r.usage == stave_controls::Usage::Key)
        {
            out.advise(
                src.at(it.tree.key_span(at)),
                "CTRL002",
                format!("Unused condition {name:?}."),
            );
        }
    }
    for item in view.findings() {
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
            // The optional Stave audit is replaced by the shared decoded checks.
            Issue::UnusedCondition
            | Issue::UnusedMaterial
            | Issue::CircularMaterial
            | Issue::MissingMaterial
            | Issue::MissingMesh
            | Issue::UncheckedMesh
            | Issue::UncheckedMaterial => continue,
            Issue::UncheckedFigure | Issue::UncheckedValues => {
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
        if negated {
            f.category = crate::Category::Advice;
        }
        f.suggestion = item.suggestion.clone();
    }
    let mut active = std::collections::BTreeMap::new();
    for o in &it.options {
        if let Some(s) = controls.switch_called(it.key(o.table)) {
            active.extend(
                o.content
                    .iter()
                    .filter_map(|c| Some((c.table, s.choice(it.key(c.table))?.value))),
            );
        }
    }
    let mut issues = Vec::new();
    crate::native::resources::check(it, &mut issues);
    // Registers often repeat long conditions. All rows here share one control namespace.
    let guards = std::cell::RefCell::new(std::collections::HashMap::new());
    crate::native::shader::check(
        it,
        |key| {
            controls
                .switch_called(key)
                .filter(|s| s.key == key)
                .map(|s| s.variable.clone())
        },
        |at| {
            let text = it.string(at)?;
            guards
                .borrow_mut()
                .entry(text)
                .or_insert_with_key(|text| {
                    let (guard, doubts) =
                        stave_condition::read_doubted(text, &controls.words, &controls.named)
                            .ok()?;
                    doubts.unknown.is_empty().then_some(guard)
                })
                .clone()
        },
        &mut issues,
    );
    crate::native::card::read(
        it,
        |named| match named {
            stave_intent::Named::Option(at) => controls.switch_called(it.key(at)).map(|_| ()),
            _ => Some(()),
        },
        &mut issues,
    );
    crate::native::appearance::Appearance::read(
        it,
        &active,
        |file| {
            let path = std::path::Path::new(file);
            if cfg!(windows) {
                std::path::PathBuf::from(file.to_lowercase())
            } else {
                path.to_owned()
            }
        },
        &mut issues,
    );
    crate::catalog::emit(issues, it, src, out);
    for layer in &it.layers {
        if let Some(at) = layer.opacity
            && let Err(why) = crate::native::appearance::layer(&it.tree, at)
        {
            out.add(src.at(it.tree.span(at)), "OPACITY001", Error, why);
        }
    }
    active
}
