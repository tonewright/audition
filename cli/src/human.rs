//! Human output is ordered by what the author needs to fix first.
use audition::{Category, Finding, Location, Report, Severity, Status};
use std::io::{self, Write};

fn place(at: &Location) -> String {
    format!("{}:{}:{}", at.file, at.line, at.column)
}

// One diagnostic per block, even when a value contains a newline or terminal control.
fn plain(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.chars().any(char::is_control) {
        return s.into();
    }
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .into()
}

fn priority(f: &Finding) -> usize {
    match (f.severity, f.category) {
        (Severity::Error, _) => 0,
        (_, Category::Compatibility) => 1,
        (_, Category::Advice) => 2,
    }
}

fn describe(out: &mut impl Write, label: &str, f: &Finding) -> io::Result<()> {
    writeln!(out, "{label} {}  {}", f.code, place(&f.location))?;
    writeln!(out, "  {}", plain(&f.message))?;
    if let Some(s) = &f.suggestion {
        writeln!(out, "  Suggested spelling {s:?}")?;
    } else if let Some(help) = f.help() {
        writeln!(out, "  Help  {help}")?;
    }
    for also in &f.related {
        writeln!(out, "  Related  {}", place(also))?;
    }
    writeln!(out)
}

pub fn write(out: &mut impl Write, report: &Report, strict: bool) -> io::Result<()> {
    if let Some(target) = report.target() {
        writeln!(out, "Target  {}", plain(target))?
    }
    if let Some(runtime) = report.runtime() {
        writeln!(out, "Runtime  {}", plain(runtime))?
    }
    if report.target().is_some() || report.runtime().is_some() {
        writeln!(out)?;
    }
    let mut findings: Vec<_> = report.findings().iter().collect();
    findings.sort_by_key(|f| (priority(f), &f.location));
    let mut counts = [0usize; 3];
    for f in findings {
        let rank = priority(f);
        counts[rank] += 1;
        describe(out, ["Error", "Warning", "Advice"][rank], f)?;
    }
    if !report.skipped().is_empty() {
        writeln!(out, "Unchecked")?;
        for group in report.skipped().chunk_by(|a, b| a.check == b.check) {
            let item = &group[0];
            let label = item.check.replace('_', " ");
            writeln!(out, "  {label}  {}", plain(&item.reason))?;
            if group.len() > 1 {
                writeln!(
                    out,
                    "    {} more in this group. Use --json for all reasons.",
                    group.len() - 1
                )?;
            }
        }
        writeln!(out)?;
    }
    let [errors, warnings, advice] = counts;
    let summary = match report.status() {
        Status::Failed => "Failed",
        _ if strict && warnings + advice > 0 => "Failed under --strict",
        Status::Incomplete => "Incomplete",
        Status::Passed => "Passed",
    };
    let tips = if advice == 1 {
        "advisory"
    } else {
        "advisories"
    };
    let noun = |n| if n == 1 { "" } else { "s" };
    writeln!(
        out,
        "{summary}  |  {errors} error{}  |  {warnings} warning{}  |  {advice} {tips}  |  {} skipped",
        noun(errors),
        noun(warnings),
        report.skipped().len()
    )
}
