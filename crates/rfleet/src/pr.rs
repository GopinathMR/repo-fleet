//! What to tell the user about a worktree branch that teardown kept on origin
//! (`--skip-remote-delete`): whether a PR is open and whether GitHub will delete the branch.

use std::path::Path;

use crate::{git, Mirror};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warning => "warning",
        }
    }
}

/// One line for the user about a kept remote branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub level: Level,
    pub message: String,
    /// The open PR, when there is one.
    pub pr: Option<u64>,
}

/// What `gh` said about a branch that is on origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PrFacts {
    /// `gh` couldn't answer; the reason, one line.
    Unknown(String),
    NoOpenPr,
    /// Open PR #number; `auto_delete` is the repo's "delete branch on merge" setting
    /// (false when that lookup failed: a needless warning beats a wrong promise).
    Open {
        number: u64,
        auto_delete: bool,
    },
}

/// The note for a branch that is still on origin.
pub(crate) fn note_for(branch: &str, facts: &PrFacts) -> Note {
    let (level, message, pr) = match facts {
        PrFacts::Unknown(why) => (
            Level::Warning,
            format!(
                "couldn't check for a PR on {branch} ({why}); make sure it gets merged and the branch deleted"
            ),
            None,
        ),
        PrFacts::NoOpenPr => (
            Level::Warning,
            format!("branch {branch} kept on origin with no open PR; delete it manually when you're done"),
            None,
        ),
        PrFacts::Open {
            number,
            auto_delete: true,
        } => (
            Level::Info,
            format!("the branch {branch} will get auto-deleted after PR #{number} is merged"),
            Some(*number),
        ),
        PrFacts::Open {
            number,
            auto_delete: false,
        } => (
            Level::Warning,
            format!(
                "make sure the PR #{number} is merged and delete the branch {branch} during merge or later manually"
            ),
            Some(*number),
        ),
    };
    Note { level, message, pr }
}

impl Mirror {
    /// The note for repo `name`'s `branch` after teardown kept it on origin, or `None` when
    /// origin no longer has it. Asks `gh` (the program at `gh`) from the mirror clone, so it
    /// resolves the GitHub repo from that clone's `origin`. On `Mirror`, not `Workspace`,
    /// because `rm` consumes the workspace.
    pub fn remote_branch_note(&self, name: &str, branch: &str, gh: &Path) -> Option<Note> {
        let dir = self.repo_dir(name);
        if !git::ok(
            &dir,
            &["ls-remote", "--exit-code", "--heads", "origin", branch],
        ) {
            return None;
        }
        let facts = match git::tool(
            gh,
            &dir,
            &[
                "pr",
                "list",
                "--head",
                branch,
                "--state",
                "open",
                "--json",
                "number",
                "-q",
                ".[0].number",
            ],
        ) {
            Err(why) => PrFacts::Unknown(why),
            Ok(out) => match out.parse::<u64>() {
                Err(_) => PrFacts::NoOpenPr,
                Ok(number) => PrFacts::Open {
                    number,
                    auto_delete: git::tool(
                        gh,
                        &dir,
                        &[
                            "repo",
                            "view",
                            "--json",
                            "deleteBranchOnMerge",
                            "-q",
                            ".deleteBranchOnMerge",
                        ],
                    )
                    .is_ok_and(|v| v == "true"),
                },
            },
        };
        Some(note_for(branch, &facts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_per_case() {
        let cases = [
            (PrFacts::Open { number: 7, auto_delete: true }, Level::Info, "the branch feat will get auto-deleted after PR #7 is merged", Some(7)),
            (PrFacts::Open { number: 7, auto_delete: false }, Level::Warning, "make sure the PR #7 is merged and delete the branch feat during merge or later manually", Some(7)),
            (PrFacts::NoOpenPr, Level::Warning, "branch feat kept on origin with no open PR; delete it manually when you're done", None),
            (PrFacts::Unknown("gh: not found".into()), Level::Warning, "couldn't check for a PR on feat (gh: not found); make sure it gets merged and the branch deleted", None),
        ];
        for (facts, level, message, pr) in cases {
            assert_eq!(
                note_for("feat", &facts),
                Note {
                    level,
                    message: message.into(),
                    pr
                },
                "{facts:?}"
            );
        }
    }
}
