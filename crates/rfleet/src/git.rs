//! Thin wrapper over the `git` executable. The only module that spawns processes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{Error, GitReport, GitRun, Result};

/// `git -C {dir} {args}`, logged at debug level under the `rfleet::git` target.
pub(crate) fn command(dir: &Path, args: &[&str]) -> Command {
    log::debug!(target: "rfleet::git", "git -C {} {}", dir.display(), args.join(" "));
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args).stdin(Stdio::null());
    cmd
}

/// Run git and return stdout with trailing whitespace trimmed. Non-zero exit → [`Error::Git`].
pub(crate) fn run(dir: &Path, args: &[&str]) -> Result<String> {
    output(command(dir, args), args)
}

pub(crate) fn output(mut cmd: Command, args: &[&str]) -> Result<String> {
    let out = cmd.output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        Err(Error::Git {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }
}

/// Run git for its exit status only (`merge-base --is-ancestor`, `rev-parse --verify`, ...).
pub(crate) fn ok(dir: &Path, args: &[&str]) -> bool {
    command(dir, args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Paths go to git as arguments; refuse non-UTF-8 ones instead of mangling them.
pub(crate) fn path_arg(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| Error::Invalid {
        kind: "path",
        value: path.display().to_string(),
        reason: "must be valid UTF-8",
    })
}

/// Run `git {args}` in each `(name, dir)`. `before` is called with each name first. Keeps
/// going after a failure. Streaming passes git's stdin and output through; `capture` instead
/// closes stdin (a prompt fails, never hangs) and keeps each repo's output in its [`GitRun`].
pub(crate) fn each<F: FnMut(&str)>(
    dirs: impl IntoIterator<Item = (String, PathBuf)>,
    args: &[String],
    capture: bool,
    mut before: F,
) -> Result<GitReport> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut report = GitReport::default();
    for (repo, dir) in dirs {
        before(&repo);
        let mut cmd = command(&dir, &args);
        let run = if capture {
            let out = cmd.output()?;
            GitRun {
                exit_code: out.status.code(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                repo,
            }
        } else {
            let status = cmd.stdin(Stdio::inherit()).status()?;
            GitRun {
                exit_code: status.code(),
                stdout: String::new(),
                stderr: String::new(),
                repo,
            }
        };
        if run.exit_code == Some(0) {
            report.ok.push(run.repo.clone());
        } else {
            report.failed.push(run.repo.clone());
        }
        report.runs.push(run);
    }
    Ok(report)
}

/// Run another program (`gh`) in `dir` and return its trimmed stdout. A spawn failure or
/// non-zero exit → `Err` with one line saying why, for a warning; never an [`Error`].
pub(crate) fn tool(
    program: &Path,
    dir: &Path,
    args: &[&str],
) -> std::result::Result<String, String> {
    log::debug!(target: "rfleet::git", "{} {} (in {})", program.display(), args.join(" "), dir.display());
    let out = Command::new(program)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr.lines().map(str::trim).find(|l| !l.is_empty());
        Err(line.map_or_else(
            || format!("{} exited with {}", program.display(), out.status),
            str::to_string,
        ))
    }
}
