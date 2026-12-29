#![forbid(unsafe_code)]
mod human;
use audition::{Checker, Status, Target};
use clap::{Parser, Subcommand};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "audition",
    version,
    about = "Read-only checks for native Overtone mod folders"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check one mod. Exit 0 passed, 1 policy failure, 2 operational error, 3 incomplete.
    Check {
        /// Directory containing overtone.mod.toml
        root: PathBuf,
        /// Optional TOML file of game and runtime facts
        #[arg(long)]
        target: Option<PathBuf>,
        /// JSON snapshot of the resolved plan and runtime evidence for this mod
        #[arg(long)]
        facts: Option<PathBuf>,
        /// Allow shared assets under this trusted directory, which must contain the mod
        #[arg(long)]
        library_root: Option<PathBuf>,
        /// Write a versioned report to standard output
        #[arg(long)]
        json: bool,
        /// Fail on warnings too
        #[arg(long)]
        strict: bool,
    },
}

fn run() -> Result<u8, String> {
    let Command::Check {
        root,
        target,
        facts,
        library_root,
        json,
        strict,
    } = Cli::parse().command;
    let mut checker = Checker::new();
    if let Some(file) = target {
        let text = std::fs::read_to_string(&file)
            .map_err(|e| format!("Cannot read {} ({e})", file.display()))?;
        checker = checker.with_target(Target::from_toml(&text)?)?;
    }
    if let Some(file) = facts {
        let bytes =
            std::fs::read(&file).map_err(|e| format!("Cannot read {} ({e})", file.display()))?;
        checker = checker.with_facts(
            serde_json::from_slice(&bytes)
                .map_err(|e| format!("Invalid facts in {} ({e})", file.display()))?,
        )?;
    }
    let report = match library_root {
        Some(lib) => checker.check_in(&root, lib),
        None => checker.check(&root),
    }
    .map_err(|e| format!("Cannot check {} ({e})", root.display()))?;
    let mut out = io::stdout().lock();
    if json {
        serde_json::to_writer_pretty(&mut out, &report).map_err(|e| e.to_string())?;
        writeln!(out).map_err(|e| e.to_string())?;
    } else {
        human::write(&mut out, &report, strict).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(if strict && !report.findings().is_empty() {
        1
    } else {
        match report.status() {
            Status::Failed => 1,
            Status::Incomplete => 3,
            Status::Passed => 0,
        }
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("audition: {e}");
            ExitCode::from(2)
        }
    }
}
