//! Thin wrapper over the `git` executable. The only module that spawns processes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{Error, Result};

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

/// Run `git {args}` in each `(name, dir)`, streaming git's output and stdin. `before` is
/// called with each name first. Keeps going after a failure. Returns `(ok, failed)` names.
pub(crate) fn each<F: FnMut(&str)>(
    dirs: impl IntoIterator<Item = (String, PathBuf)>,
    args: &[String],
    mut before: F,
) -> Result<(Vec<String>, Vec<String>)> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (mut ok, mut failed) = (vec![], vec![]);
    for (name, dir) in dirs {
        before(&name);
        let status = command(&dir, &args).stdin(Stdio::inherit()).status()?;
        if status.success() {
            ok.push(name);
        } else {
            failed.push(name);
        }
    }
    Ok((ok, failed))
}
