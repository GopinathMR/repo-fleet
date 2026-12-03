mod cli;
mod hook;
mod mirror;
mod template;
mod workspace;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{Cli, Command, CompletionCmd, HookCmd};

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.verbose {
        env_logger::Builder::new()
            .filter_module("rfleet::git", log::LevelFilter::Debug)
            .format(|buf, record| writeln!(buf, "+ {}", record.args()))
            .init();
    }
    match run(cli.command) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("rfleet: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> anyhow::Result<ExitCode> {
    match command {
        Command::Mirror(args) => mirror::run(args),
        Command::Template(cmd) => template::run(cmd),
        Command::Workspace(cmd) => workspace::run(cmd),
        Command::Hook(HookCmd::PreToolUse) => Ok(hook::run(hook::pre_tool_use)),
        Command::Hook(HookCmd::SessionStart) => Ok(hook::run(hook::session_start)),
        Command::Completion(CompletionCmd::Zsh) => {
            let mut cmd = Cli::command();
            clap_complete::generate(
                clap_complete::Shell::Zsh,
                &mut cmd,
                "rfleet",
                &mut std::io::stdout(),
            );
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// The shell's logical cwd (`$PWD`) when it names the same directory as the physical one.
/// Inside a symlinked repo the physical cwd is the mirror clone; `$PWD` keeps the
/// workspace path, so discovery finds the workspace instead of the mirror.
pub(crate) fn cwd() -> anyhow::Result<PathBuf> {
    let physical = std::env::current_dir()?;
    if let Some(pwd) = std::env::var_os("PWD").map(PathBuf::from) {
        if pwd.is_absolute() && pwd.canonicalize().ok() == physical.canonicalize().ok() {
            return Ok(pwd);
        }
    }
    Ok(physical)
}

/// The mirror for the cwd, falling back to a non-empty `$RFLEET_MIRROR_DIR`.
pub(crate) fn mirror() -> anyhow::Result<rfleet::Mirror> {
    let fallback = std::env::var_os("RFLEET_MIRROR_DIR").filter(|v| !v.is_empty());
    Ok(rfleet::Mirror::discover(
        cwd()?,
        fallback.as_deref().map(Path::new),
    )?)
}

/// Left-aligned columns padded to the widest cell.
pub(crate) fn print_table(rows: &[Vec<String>]) {
    let cols = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..cols)
        .map(|c| rows.iter().map(|r| r[c].len()).max().unwrap_or(0))
        .collect();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!("{cell:<w$}"))
            .collect();
        println!("{}", cells.join("  ").trim_end());
    }
}
