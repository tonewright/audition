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
        Expected::Bound("multipleOf", v) => format!("Use a multiple of {v}."),
        Expected::Bound(kind, v) => format!("The {kind} is {v}."),
        Expected::Alternative(_, _) => "Value does not match an accepted form.".into(),
    }
}

struct SwitchShows {
    variable: String,
    order: Vec<i32>,
    names: std::collections::BTreeMap<i32, Vec<String>>,
}

#[derive(Default)]
pub(crate) struct Visibility<'a> {
    switches: Vec<SwitchShows>,
    guards: Vec<(&'a str, crate::native::selection::Condition)>,
}
impl Visibility<'_> {
    pub fn index(&self) -> crate::native::selection::Visibility<'_> {
        crate::native::selection::Visibility::new(
            self.switches
                .iter()
                .map(|s| crate::native::selection::Shows {
                    variable: &s.variable,
                    order: &s.order,
                    names: &s.names,
                }),
            self.guards.iter().cloned(),
        )
    }
}

pub(crate) struct Checked<'a> {
    pub active: std::collections::BTreeMap<stave_doc::Id, i32>,
    pub bindings: crate::native::shader::References,
    pub visibility: Visibility<'a>,
}

pub(crate) fn check<'a>(
    it: &'a Intent<'_>,
    src: &Source<'_>,
    export: Option<&stave_doc::Tree<'_>>,
    target: Option<&crate::Target>,
    files: &dyn crate::Files,
    out: &mut Output,
) -> Checked<'a> {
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
    // The catalog owns export diagnostics. Controls only need its option identities.
    let given = match export {
        Some(tree) => given.exported(tree),
        None => given,
    };
    let view = Author::read(it, &given, None);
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
                crate::native::export::syntax(*kind).into(),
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
                let needed = if matches!(item.issue, Issue::UncheckedFigure) {
                    "the target's figure list"
                } else {
                    "the exported option values"
                };
                out.skip(
                    "references",
                    format!("Checking {text:?} at line {} requires {needed}.", at.line),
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
    let mut issues = Vec::new();
    // Registers often repeat long conditions. All rows here share one control namespace.
    let mut guards = std::collections::HashMap::new();
    let mut condition = |at| {
        let text = it.string(at)?;
        guards
            .entry(text)
            .or_insert_with_key(|text| {
                let (guard, doubts) =
                    stave_condition::read_doubted(text, &controls.words, &controls.named).ok()?;
                doubts.unknown.is_empty().then_some(guard)
            })
            .clone()
    };
    let bindings = crate::native::shader::check(
        it,
        target
            .and_then(|t| t.parameter_rows)
            .unwrap_or(crate::native::shader::NATIVE_PARAMETER_ROWS),
        |key| {
            controls
                .switch_called(key)
                .filter(|s| s.key == key)
                .map(|s| s.variable.clone())
        },
        &mut condition,
        &mut issues,
    );
    for &id in &bindings.mixed_case {
        out.explained(it.tree.key_span(id));
    }
    // Piece guards are only needed for placement or part-qualified shader inputs.
    let resolve_runs = export.is_some()
        && (crate::catalog::needs_placement(it) || !bindings.parts.is_empty())
        && it.pieces.iter().any(|piece| piece.when.is_some());
    let mut active = std::collections::BTreeMap::new();
    let mut visibility = Visibility::default();
    for o in &it.options {
        if let Some(s) = controls.switch_called(it.key(o.table)) {
            let mut names = std::collections::BTreeMap::<i32, Vec<String>>::new();
            for choice in &o.content {
                let Some(value) = s.choice(it.key(choice.table)).map(|choice| choice.value) else {
                    continue;
                };
                active.insert(choice.table, value);
                if resolve_runs && let Some(show) = choice.show {
                    names
                        .entry(value)
                        .or_default()
                        .extend(it.strings(show).map(|name| name.into_owned()));
                }
            }
            if !names.is_empty() {
                visibility.switches.push(SwitchShows {
                    variable: s.variable.clone(),
                    order: s.values().collect(),
                    names,
                });
            }
        }
    }
    if resolve_runs {
        visibility.guards.extend(
            it.pieces
                .iter()
                .filter_map(|piece| Some((it.key(piece.table), condition(piece.when?)?))),
        );
    }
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
    Checked {
        active,
        bindings,
        visibility,
    }
}
