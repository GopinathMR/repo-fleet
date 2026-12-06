use std::path::PathBuf;

use crate::Status;

/// Every failure the library can report.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "no .rfleet/manifest.toml found in {} or any parent, and $RFLEET_MIRROR_DIR is not set",
        .0.display()
    )]
    NotInMirror(PathBuf),
    #[error("$RFLEET_MIRROR_DIR is {}, which has no .rfleet/manifest.toml", .0.display())]
    BadMirrorDir(PathBuf),
    #[error("no .rfleet/manifest.toml in {}", .0.display())]
    NoManifest(PathBuf),
    #[error(
        "no .rfleet/workspace.toml found in {} or any parent; pass --workspace <name> to pick one",
        .0.display()
    )]
    NotInWorkspace(PathBuf),
    #[error("repo {0} is not in the mirror manifest")]
    UnknownRepo(String),
    #[error("template {0} not found")]
    UnknownTemplate(String),
    #[error("workspace {0} not found")]
    UnknownWorkspace(String),
    #[error("repo {0} is not in this workspace")]
    NotInThisWorkspace(String),
    #[error("{name} is {status}; pass --force to discard its changes")]
    Unmerged { name: String, status: Status },
    #[error("repos with unmerged work: {}; pass --force to discard", fmt_blocked(.0))]
    Unremovable(Vec<(String, Status)>),
    #[error(
        "branch {branch} already exists {where_} in {repo}; delete it or pick another name with --worktree-name"
    )]
    BranchExists {
        repo: String,
        branch: String,
        /// "locally", "on origin", or "locally and on origin".
        where_: &'static str,
    },
    #[error(
        "{repo} has kept branch {branch} with unmerged work; run edit without --worktree-name to resume it, or delete the branch first"
    )]
    KeptBranch { repo: String, branch: String },
    #[error("{0} is this workspace's root; use `rfleet workspace rm`")]
    RootRepo(String),
    #[error("{} is not empty", .0.display())]
    NotEmpty(PathBuf),
    #[error("invalid {kind} {value:?}: {reason}")]
    Invalid {
        kind: &'static str,
        value: String,
        reason: &'static str,
    },
    #[error("`git {args}` failed: {stderr}")]
    Git { args: String, stderr: String },
    #[error("{}: {msg}", path.display())]
    Config { path: PathBuf, msg: String },
    #[error("${var} is not set (in {origin})")]
    UnsetVar { var: String, origin: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn fmt_blocked(repos: &[(String, Status)]) -> String {
    repos
        .iter()
        .map(|(name, status)| format!("{name} ({status})"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reject names that would escape their directory (`..`, `a/b`) or be empty.
pub(crate) fn check_name(kind: &'static str, value: &str) -> Result<()> {
    let bad = value.is_empty() || value == "." || value == ".." || value.contains(['/', '\\']);
    if bad {
        return Err(Error::Invalid {
            kind,
            value: value.into(),
            reason: "must be a plain name with no path separators",
        });
    }
    Ok(())
}
