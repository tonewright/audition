use super::{Found, Host, Report};
use crate::runtime::Evidence;
use stave_doc::Id;
use stave_intent::Intent;

/// Bind a check to the caller's current input records. Each fact is consumed
/// as it becomes available, so file and compiler handles stay with the host.
pub struct Check<'i, 's, H: Host> {
    intent: &'i Intent<'s>,
    lines: stave_doc::Lines,
    reports: Vec<Report<H>>,
}
impl<'i, 's, H: Host> Check<'i, 's, H> {
    /// Start preflight on a supported description. Identity does not require an export.
    pub fn new(intent: &'i Intent<'s>) -> Self {
        let mut check = Self::passed_over(intent);
        let id = super::identity(intent, |offset| check.lines.at(offset) as usize + 1);
        check.reports.extend(id);
        check
    }

    /// Only diagnostics about source statements the reader ignored.
    pub fn passed_over(intent: &'i Intent<'s>) -> Self {
        let lines = stave_doc::Lines::of(intent.tree.source());
        let reports = super::passed(intent, |offset| lines.at(offset) as usize + 1);
        Self {
            intent,
            lines,
            reports,
        }
    }
    fn add(&mut self, offset: usize, found: Found<H>) {
        self.reports.push(Report {
            line: self.lines.at(offset) as usize + 1,
            found,
        });
    }
    pub fn unresolved(&mut self, offset: usize, what: String) {
        self.add(offset, Found::Unresolved { what });
    }
    pub fn doubt(&mut self, offset: usize, what: String) {
        self.add(offset, Found::Doubt { what });
    }
    pub fn controls(
        &mut self,
        unbound: Option<&str>,
        named: impl Fn(Id, &str) -> Option<i32>,
        role: impl Fn(&str) -> bool,
    ) {
        if let Some(name) = unbound {
            self.add(
                super::tested(self.intent.tree.source(), name).unwrap_or_default(),
                Found::Unswitched { name: name.into() },
            );
        }
        let line = |offset| self.lines.at(offset) as usize + 1;
        self.reports
            .extend(super::doubted(self.intent, named, line));
        self.reports.extend(super::foreign(self.intent, role, line));
    }
    pub fn outfit(
        &mut self,
        members: impl IntoIterator<Item = String>,
        present: impl Fn(&str) -> bool,
    ) {
        let offset = self
            .intent
            .outfit
            .map_or(0, |at| self.intent.tree.span(at).from as usize);
        for path in members {
            if !present(&path) {
                self.add(offset, Found::Missing { path })
            }
        }
    }
    pub fn sheets<'a>(
        &mut self,
        drawn: impl Iterator<Item = &'a str>,
        is_role: impl Fn(&str) -> bool,
        file: impl Fn(&str) -> Option<String>,
        resolve: impl Fn(&str) -> Result<(), H::Refused>,
    ) {
        let tree = &self.intent.tree;
        let drawn: std::collections::BTreeSet<_> = drawn.collect();
        let mut problems = Vec::new();
        crate::resources::sheets(
            self.intent,
            |name| drawn.contains(name),
            |_, id| {
                if is_role(tree.key(id))
                    && let Some(path) = tree.string(id).and_then(|s| file(&s))
                    && let Err(why) = resolve(&path)
                {
                    self.add(tree.span(id).from as usize, Found::Refused { path, why });
                }
            },
            &mut problems,
        );
        for issue in problems {
            self.unresolved(issue.span.from as usize, issue.message);
        }
    }
    pub fn runtime(
        &mut self,
        export: &str,
        facts: Evidence,
        include_plan: bool,
        locations: impl FnOnce(&mut Evidence),
    ) {
        self.reports.extend(super::runtime(
            self.intent,
            export,
            facts,
            include_plan,
            locations,
            |offset| self.lines.at(offset) as usize + 1,
        ))
    }
    pub fn conflict(&mut self, offset: usize, at: String, ours: String, theirs: String) {
        self.add(offset, Found::Kept { at, ours, theirs })
    }
    pub fn object(
        &mut self,
        stated: Option<String>,
        known: impl Fn(&str) -> bool,
        named: Option<&str>,
        weapon: impl Fn(&str) -> bool,
        armed: impl Fn(&str, &str) -> bool,
    ) {
        if let Some(found) = super::object(stated, known, named, weapon, armed) {
            self.add(
                self.intent
                    .object
                    .map_or(0, |at| self.intent.tree.key_span(at).from as usize),
                found,
            )
        }
    }
    pub fn extend(&mut self, reports: impl IntoIterator<Item = Report<H>>) {
        self.reports.extend(reports);
    }
    pub fn finish(self) -> Vec<Report<H>> {
        super::finish(self.reports)
    }
}

/// A program absent from the mesh needs no validation.
pub fn rig<H: Host, T>(program: Option<Result<T, String>>) -> Option<Found<H>> {
    Some(Found::Rig {
        why: program?.err()?,
    })
}
/// Compile-time stage compatibility comes from the actual compiler.
pub fn render<H: Host, T>(
    name: &str,
    replaces: impl FnOnce() -> String,
    answer: Result<T, Vec<H::Shader>>,
) -> Option<Found<H>> {
    let why = answer.err()?;
    Some(Found::Unmade {
        render: name.into(),
        replaces: replaces(),
        why,
    })
}
