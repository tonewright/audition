use serde::Serialize;
use stave_doc::Span;

/// File names are relative to the mod. Byte ranges are zero-based, half-open.
/// Lines and Unicode scalar columns start at one.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Location {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

pub(crate) struct Source<'a> {
    pub file: &'static str,
    pub text: &'a str,
    lines: Vec<usize>,
}
impl<'a> Source<'a> {
    pub fn new(file: &'static str, text: &'a str) -> Self {
        let lines = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { file, text, lines }
    }
    pub fn at(&self, span: Span) -> Location {
        let start = span.from as usize;
        let line = self.lines.partition_point(|&n| n <= start);
        let column = self.text[self.lines[line - 1]..start].chars().count() + 1;
        Location {
            file: self.file.into(),
            start,
            end: span.to as usize,
            line,
            column,
        }
    }
    pub fn beginning(&self) -> Location {
        self.at(Span::default())
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub category: Category,
    pub library_relative: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Location>,
    pub location: Location,
    pub code: String,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<Counts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentRef>,
}

impl Finding {
    /// Suggested next step for interactive readers. Schema 1 keeps the original
    /// diagnostic and any spelling suggestion separate from presentation.
    pub fn help(&self) -> Option<&'static str> {
        Some(match self.code.as_str() {
            "FILE001" => "Restore the file or correct the path at each listed reference.",
            "FILE002" => "Replace the empty file with the exported asset.",
            "BONE001" => "Compare the spelling with the target's bone selectors and aliases.",
            "BONE003" => "Check the component's bone list against the target, then re-export.",
            "PHYS001" => "Reduce the number of simultaneous spring slots on this mesh.",
            "BUFFER004" => "Re-export complete indices and verify the declared index format.",
            "SHAPE001" => "Match the driven shape name to a shape in the export.",
            "PIECE003" => "Keep visibility in either the piece condition or the option.",
            "FIGURE001" => "Review which figures this condition should include.",
            "SWITCH001" | "SWITCH002" | "SWITCH003" => {
                "Check which outputs should change between these positions."
            }
            "BUFFER005" => "Check that the position file and the export came from the same build.",
            "PIECE001" | "WEAR001" | "ON001" => {
                "Check the exported names and which pieces can draw."
            }
            "BIND001" => "Assign a different shortcut to one of these controls.",
            "TEXTURE001" => "Check the material input against the target's texture table.",
            "ROWS001" => "Use one value or make the conditions mutually exclusive.",
            "REF001" => "Remove the declaration if no piece or other material needs it.",
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Counts {
    pub actual: u64,
    pub limit: u64,
    pub constraint: Constraint,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Constraint {
    Minimum,
    Maximum,
    Exact,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Skipped {
    pub check: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<SkipCause>,
}

/// Export identity. Component numbers are local to a mesh.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct ComponentRef {
    pub mesh: String,
    pub number: u32,
}

/// Machine-readable reasons for checks that need additional evidence.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SkipCause {
    MissingPaletteMinimum,
    ImplicitPalette,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Failed,
    Incomplete,
    Passed,
}

/// A warning can affect compatibility or be optional maintenance advice.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Compatibility,
    Advice,
}

/// Immutable result. A pass refers only to the documented rules in this version.
#[derive(Debug, Serialize)]
pub struct Report {
    schema: u32,
    version: &'static str,
    status: Status,
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
    fingerprint: Option<String>,
    findings: Vec<Finding>,
    skipped: Vec<Skipped>,
}
impl Report {
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }
    pub fn fingerprint(&self) -> Option<&str> {
        self.fingerprint.as_deref()
    }
    pub fn runtime(&self) -> Option<&str> {
        self.runtime.as_deref()
    }
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }
}

#[derive(Default)]
pub(crate) struct Output {
    pub fingerprint: Option<String>,
    pub target: Option<String>,
    pub runtime: Option<String>,
    findings: Vec<Finding>,
    explained: std::collections::BTreeSet<(usize, usize)>,
    skipped: std::collections::BTreeSet<Skipped>,
}
impl Output {
    pub fn skip(&mut self, check: &str, reason: impl Into<String>) {
        self.skipped.insert(Skipped {
            check: check.into(),
            reason: reason.into(),
            component: None,
            cause: None,
        });
    }
    pub fn skip_palette(&mut self, component: ComponentRef, cause: SkipCause) {
        let ComponentRef { mesh, number } = &component;
        let reason = match cause {
            SkipCause::ImplicitPalette => {
                format!("Mesh {mesh:?}, component {number} uses an implicit mapping.")
            }
            SkipCause::MissingPaletteMinimum => {
                format!("No minimum list size for mesh {mesh:?}, component {number}.")
            }
        };
        self.skipped.insert(Skipped {
            check: "palette".into(),
            component: Some(component),
            cause: Some(cause),
            reason,
        });
    }
    pub fn add(
        &mut self,
        location: Location,
        code: &str,
        severity: Severity,
        message: impl Into<String>,
    ) -> &mut Finding {
        self.findings.push(Finding {
            category: Category::Compatibility,
            related: Vec::new(),
            library_relative: false,
            path: None,
            location,
            code: code.into(),
            severity,
            message: message.into(),
            suggestion: None,
            counts: None,
            component: None,
        });
        self.findings.last_mut().unwrap()
    }
    pub fn advise(&mut self, location: Location, code: &str, message: impl Into<String>) {
        self.add(location, code, Severity::Warning, message)
            .category = Category::Advice;
    }
    // Prefer a concrete binding error when the schema rejected the same field.
    pub fn explained(&mut self, span: Span) {
        self.explained
            .insert((span.from as usize, span.to as usize));
    }
    pub fn finish(mut self) -> Report {
        if !self.explained.is_empty() {
            self.findings.retain(|f| {
                f.code != "DESC002" || !self.explained.contains(&(f.location.start, f.location.end))
            });
        }
        self.findings.sort_unstable();
        self.findings.dedup();
        let status = if self.findings.iter().any(|f| f.severity == Severity::Error) {
            Status::Failed
        } else if !self.skipped.is_empty() {
            Status::Incomplete
        } else {
            Status::Passed
        };
        Report {
            schema: 1,
            version: env!("CARGO_PKG_VERSION"),
            status,
            target: self.target,
            runtime: self.runtime,
            fingerprint: self.fingerprint,
            findings: self.findings,
            skipped: self.skipped.into_iter().collect(),
        }
    }
}
