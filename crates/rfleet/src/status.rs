use std::fmt;

use crate::teardown::Remote;

/// A workspace repo's status. See [`crate::Workspace::repo_state`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A symlink: read-only, nothing to lose.
    Clean,
    /// A worktree with nothing uncommitted and its branch merged into the default branch.
    CleanWorktree,
    /// Uncommitted or untracked changes.
    LocalDirty,
    /// Commits that exist only locally.
    LocalOnlyCommittedChanges,
    /// Commits pushed to `origin/{branch}` but not merged into the default branch.
    UnmergedChangeOnRemote,
}

impl Status {
    /// Can be removed without `--force`.
    pub fn removable(self) -> bool {
        matches!(self, Status::Clean | Status::CleanWorktree)
    }

    /// A worktree that can go back to a symlink without `--force`.
    pub fn resettable(self) -> bool {
        self == Status::CleanWorktree
    }

    /// [`Self::removable`], where [`Remote::Keep`] also admits work that is all on origin.
    pub fn removable_with(self, remote: Remote) -> bool {
        self.removable() || self.all_on_origin(remote)
    }

    /// [`Self::resettable`], where [`Remote::Keep`] also admits work that is all on origin.
    pub fn resettable_with(self, remote: Remote) -> bool {
        self.resettable() || self.all_on_origin(remote)
    }

    fn all_on_origin(self, remote: Remote) -> bool {
        remote == Remote::Keep && self == Status::UnmergedChangeOnRemote
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Clean => "clean",
            Status::CleanWorktree => "clean-worktree",
            Status::LocalDirty => "local-dirty",
            Status::LocalOnlyCommittedChanges => "local-only-committed-changes",
            Status::UnmergedChangeOnRemote => "unmerged-change-on-remote",
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What git says about a repo; [`classify`] turns it into a [`Status`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RepoFacts {
    pub is_symlink: bool,
    pub dirty: bool,
    /// Tip is an ancestor of, or squash-merged into, `origin/{default}`.
    pub merged: bool,
    /// Tip is contained in `origin/{branch}`.
    pub on_remote: bool,
}

/// The status rules, first match wins.
pub(crate) fn classify(f: &RepoFacts) -> Status {
    if f.is_symlink {
        Status::Clean
    } else if f.dirty {
        Status::LocalDirty
    } else if f.merged {
        Status::CleanWorktree
    } else if f.on_remote {
        Status::UnmergedChangeOnRemote
    } else {
        Status::LocalOnlyCommittedChanges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(is_symlink: bool, dirty: bool, merged: bool, on_remote: bool) -> RepoFacts {
        RepoFacts {
            is_symlink,
            dirty,
            merged,
            on_remote,
        }
    }

    #[test]
    fn rules_apply_in_order() {
        use Status::*;
        let cases = [
            (facts(true, true, false, false), Clean),
            (facts(false, true, true, true), LocalDirty),
            (facts(false, false, true, false), CleanWorktree),
            (facts(false, false, true, true), CleanWorktree),
            (facts(false, false, false, true), UnmergedChangeOnRemote),
            (facts(false, false, false, false), LocalOnlyCommittedChanges),
        ];
        for (f, want) in cases {
            assert_eq!(classify(&f), want, "{f:?}");
        }
    }

    #[test]
    fn guards() {
        assert!(Status::Clean.removable() && Status::CleanWorktree.removable());
        assert!(!Status::LocalDirty.removable());
        assert!(Status::CleanWorktree.resettable() && !Status::Clean.resettable());
        assert_eq!(
            Status::UnmergedChangeOnRemote.to_string(),
            "unmerged-change-on-remote"
        );
    }
}
