mod cli;
mod hook;
mod mirror;
mod print;
mod template;
mod workspace;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{Cli, Command, CompletionCmd, HookCmd};

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        // Help and version go to stdout as usual; real parse errors honor --json.
        Err(e) if e.use_stderr() && std::env::args().any(|a| a == "--json") => {
            let msg = e.render().to_string();
            let first = msg.lines().next().unwrap_or_default();
            json_error(first.strip_prefix("error: ").unwrap_or(first));
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    if cli.verbose {
        env_logger::Builder::new()
            .filter_module("rfleet::git", log::LevelFilter::Debug)
            .format(|buf, record| writeln!(buf, "+ {}", record.args()))
            .init();
    }
    let json = cli.json;
    match run(cli.command, json) {
        Ok(code) => code,
        Err(e) if json => {
            let mut v = serde_json::json!({ "error": format!("{e:#}") });
            if let Some(b) = e.downcast_ref::<workspace::Blocked>() {
                v["repos"] = b.repos.iter().map(workspace::blocked_json).collect();
            }
            eprintln!("{v}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("rfleet: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Print a command's result: one line of JSON on stdout.
pub(crate) fn emit(v: serde_json::Value) {
    println!("{v}");
}

fn json_error(msg: &str) {
    eprintln!("{}", serde_json::json!({ "error": msg }));
}

/// `mirror git` / `workspace git` runs: `[{"repo", "exit_code", "stdout", "stderr"}]`.
pub(crate) fn git_runs_json(runs: &[rfleet::GitRun]) -> serde_json::Value {
    let runs = runs.iter().map(|r| {
        serde_json::json!({
            "repo": r.repo,
            "exit_code": r.exit_code,
            "stdout": r.stdout,
            "stderr": r.stderr,
        })
    });
    runs.collect()
}

/// A usage error found after parsing (exit 2), in clap's format or as JSON.
pub(crate) fn usage_error(json: bool, msg: &str) -> ! {
    if json {
        json_error(msg);
        std::process::exit(2);
    }
    Cli::command()
        .error(clap::error::ErrorKind::ArgumentConflict, msg)
        .exit()
}

fn run(command: Command, json: bool) -> anyhow::Result<ExitCode> {
    match &command {
        Command::Completion(_) if json => {
            anyhow::bail!("--json is not supported by rfleet completion")
        }
        Command::Hook(_) if json => anyhow::bail!("--json is not supported by rfleet hook"),
        _ => {}
    }
    match command {
        Command::Mirror(args) => mirror::run(args, json),
        Command::Template(cmd) => template::run(cmd, json),
        Command::Workspace(cmd) => workspace::run(cmd, json),
        Command::Print(cmd) => print::run(cmd, json),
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

/// The workspace named `name`, else the one containing the cwd.
pub(crate) fn workspace(name: Option<String>) -> anyhow::Result<rfleet::Workspace> {
    Ok(match name {
        Some(name) => mirror()?.workspace(&name)?,
        None => rfleet::Workspace::discover(cwd()?)?,
    })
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
