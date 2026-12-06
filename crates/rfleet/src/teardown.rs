//! Repo status and the operations it guards: remove, reset, workspace removal.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::WorkspaceRepo;
use crate::config::{RepoKind, DIR};
use crate::status::{classify, RepoFacts, Status};
use crate::workspace::{branch_exists, entry, Workspace};
use crate::{git, Error, Result};

/// A repo's status, resolved once. Pass it to [`Workspace::remove_repo`] or
/// [`Workspace::reset_repo`] so the guard, `--dry-run` and the `--force` warning all use the
/// same answer without fetching again.
#[derive(Debug, Clone)]
pub struct RepoState {
    pub name: String,
    pub kind: RepoKind,
    pub path: PathBuf,
    pub status: Status,
    /// What removing the repo would discard. Empty when `status` is removable.
    pub losses: Losses,
    /// The repo's worktree branch (see [`Workspace::worktree_name`]).
    pub branch: String,
    /// A symlink whose `branch` a forced reset kept. Removing the repo leaves
    /// that branch in place.
    pub kept_branch: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Losses {
    /// `git status --porcelain` lines.
    pub uncommitted: Vec<String>,
    /// `git log --oneline` lines not merged into the default branch.
    pub unmerged_commits: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Force {
    No,
    Yes,
}

/// What teardown does with a worktree branch on origin. `Keep` (`--skip-remote-delete`)
/// deletes the mirror clone's branch only, and lets a branch whose commits are all on origin
/// ([`Status::UnmergedChangeOnRemote`], e.g. an open PR) through the guard without force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    Delete,
    Keep,
}

/// What [`Workspace::reset_repo`] did with the repo's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// Merged: the branch is gone locally and on origin.
    BranchDeleted,
    /// Forced over unmerged work: the branch stays, and `edit` can resume it.
    BranchKept,
    /// [`Remote::Keep`]: the local branch is gone, the one on origin stays. Not remembered;
    /// `edit --resume-remote-branch` picks it up again.
    RemoteBranchKept,
    /// Already a symlink.
    Unchanged,
}

#[derive(Debug, Default)]
pub struct ResetReport {
    /// Every repo turned back into a symlink.
    pub reset: Vec<String>,
    /// The subset of `reset` whose branch was kept (forced over unmerged work).
    pub kept: Vec<String>,
    /// The subset of `reset` whose branch was deleted locally but kept on origin.
    pub remote_kept: Vec<String>,
    pub skipped: Vec<(String, Status)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RemoveWorkspace {
    Removed,
    /// Every repo was removed, but the directory held other files, so it was kept.
    LeftoverFiles(PathBuf),
}

impl Workspace {
    /// Fetch `origin` and classify one repo. Symlinks are [`Status::Clean`] with no git calls.
    pub fn repo_state(&self, name: &str) -> Result<RepoState> {
        let entry = self.entry(name)?;
        let kind = entry.kind;
        let mut state = RepoState {
            name: name.into(),
            kind,
            path: self.repo_path(name),
            status: Status::Clean,
            losses: Losses::default(),
            branch: self.worktree_name(name)?.to_string(),
            kept_branch: entry.kept_branch,
        };
        if kind == RepoKind::Symlink {
            return Ok(state);
        }
        let default = &self.mirror().repo(name)?.default_branch;
        let wt = &state.path;
        let base = format!("origin/{default}");
        let remote = format!("refs/remotes/origin/{}", state.branch);

        git::run(wt, &["fetch", "origin"])?;
        let porcelain = git::run(wt, &["status", "--porcelain"])?;
        let merged = git::ok(wt, &["merge-base", "--is-ancestor", "HEAD", &base])
            || is_squash_merged(wt, &base)?;
        let facts = RepoFacts {
            is_symlink: false,
            dirty: !porcelain.is_empty(),
            merged,
            on_remote: git::ok(wt, &["rev-parse", "--verify", "--quiet", &remote])
                && git::ok(wt, &["merge-base", "--is-ancestor", "HEAD", &remote]),
        };
        state.status = classify(&facts);
        if !state.status.removable() {
            state.losses.uncommitted = porcelain.lines().map(str::to_string).collect();
            if !merged {
                let range = format!("{base}..HEAD");
                let log = git::run(wt, &["log", "--oneline", &range])?;
                state.losses.unmerged_commits = log.lines().map(str::to_string).collect();
            }
        }
        Ok(state)
    }

    /// [`Self::repo_state`] for every repo, in `workspace.toml` order.
    pub fn repo_states(&self) -> Result<Vec<RepoState>> {
        self.repos()
            .iter()
            .map(|r| self.repo_state(&r.name))
            .collect()
    }

    /// Remove a repo. Worktrees also lose their branch, locally and on origin. A symlink
    /// with [`RepoState::kept_branch`] leaves its branch alone.
    /// Without force, a non-removable `state` → [`Error::Unmerged`] and nothing changes.
    pub fn remove_repo(&mut self, state: &RepoState, force: Force, remote: Remote) -> Result<()> {
        if force == Force::No && !state.status.removable_with(remote) {
            return Err(unmerged(state));
        }
        self.entry(&state.name)?;
        match state.kind {
            RepoKind::Symlink => {
                if state.path.is_symlink() {
                    fs::remove_file(&state.path)?;
                }
            }
            RepoKind::Worktree => {
                self.remove_worktree(state)?;
                self.delete_branch(&state.name, remote)?;
            }
            RepoKind::Root => return Err(Error::RootRepo(state.name.clone())),
        }
        self.drop_entry(&state.name)
    }

    /// Turn a worktree back into a symlink. Without force, only [`Status::CleanWorktree`]
    /// passes, and its merged branch is deleted locally and on origin. With force over
    /// unmerged work, the branch is kept so `edit` can resume it. [`Remote::Keep`] also admits
    /// [`Status::UnmergedChangeOnRemote`] and never deletes on origin.
    pub fn reset_repo(&mut self, state: &RepoState, force: Force, remote: Remote) -> Result<Reset> {
        match state.kind {
            RepoKind::Symlink => return Ok(Reset::Unchanged),
            RepoKind::Root => return Err(Error::RootRepo(state.name.clone())),
            RepoKind::Worktree => {}
        }
        // Nothing would be lost: merged, or (keeping origin's copy) all pushed.
        let safe = state.status.resettable_with(remote);
        if force == Force::No && !safe {
            return Err(unmerged(state));
        }
        self.remove_worktree(state)?;
        if safe {
            self.delete_branch(&state.name, remote)?;
        }
        self.link(&state.name)?;
        // Deleted locally: `edit` starts fresh. Kept: remember its name.
        self.set_entry(WorkspaceRepo {
            kept_branch: !safe,
            ..entry(
                &state.name,
                RepoKind::Symlink,
                (!safe).then(|| state.branch.clone()),
            )
        })?;
        Ok(match (safe, remote) {
            (false, _) => Reset::BranchKept,
            (true, Remote::Delete) => Reset::BranchDeleted,
            (true, Remote::Keep) => Reset::RemoteBranchKept,
        })
    }

    /// Reset every worktree in `states` that passes the guard (all of them with force).
    pub fn reset(
        &mut self,
        states: &[RepoState],
        force: Force,
        remote: Remote,
    ) -> Result<ResetReport> {
        let mut report = ResetReport::default();
        for state in states.iter().filter(|s| s.kind == RepoKind::Worktree) {
            if force == Force::Yes || state.status.resettable_with(remote) {
                match self.reset_repo(state, force, remote)? {
                    Reset::BranchKept => report.kept.push(state.name.clone()),
                    Reset::RemoteBranchKept => report.remote_kept.push(state.name.clone()),
                    Reset::BranchDeleted | Reset::Unchanged => {}
                }
                report.reset.push(state.name.clone());
            } else {
                report.skipped.push((state.name.clone(), state.status));
            }
        }
        Ok(report)
    }

    /// Remove every repo, then the workspace. Repos missing from `states` are classified
    /// here. Without force, any non-removable repo → [`Error::Unremovable`] and nothing
    /// changes. Never deletes files rfleet didn't create.
    pub fn remove(
        mut self,
        states: &[RepoState],
        force: Force,
        remote: Remote,
    ) -> Result<RemoveWorkspace> {
        let mut all = states.to_vec();
        for repo in self.repos().to_vec() {
            if !all.iter().any(|s| s.name == repo.name) {
                all.push(self.repo_state(&repo.name)?);
            }
        }
        if force == Force::No {
            let blocked: Vec<_> = all
                .iter()
                .filter(|s| !s.status.removable_with(remote))
                .map(|s| (s.name.clone(), s.status))
                .collect();
            if !blocked.is_empty() {
                return Err(Error::Unremovable(blocked));
            }
        }
        let (root, members): (Vec<_>, Vec<_>) = all.iter().partition(|s| s.kind == RepoKind::Root);
        for state in members {
            self.remove_repo(state, force, remote)?;
        }
        // The root worktree is the workspace dir itself, so it goes last.
        if let Some(root) = root.first() {
            self.remove_worktree(root)?;
            self.delete_branch(&root.name, remote)?;
            if !self.dir().exists() {
                return Ok(RemoveWorkspace::Removed);
            }
        }
        if self.dir().join(DIR).exists() {
            fs::remove_dir_all(self.dir().join(DIR))?;
        }
        Ok(match fs::remove_dir(self.dir()) {
            Ok(()) => RemoveWorkspace::Removed,
            Err(_) => RemoveWorkspace::LeftoverFiles(self.dir().to_path_buf()),
        })
    }

    /// Delete repo `name`'s worktree branch in the mirror clone and, unless `remote` is
    /// [`Remote::Keep`], on origin, whichever exist. Already deleted on origin (e.g. GitHub's
    /// auto-delete after merge) is fine.
    fn delete_branch(&self, name: &str, remote: Remote) -> Result<()> {
        let repo = self.mirror().repo(name)?.clone();
        let branch = self.worktree_name(name)?.to_string();
        self.check_branch(&repo, &branch)?;
        let src = self.mirror().repo_dir(name);
        if branch_exists(&src, &branch).0 {
            git::run(&src, &["branch", "-D", &branch])?;
        }
        if remote == Remote::Delete
            && git::ok(
                &src,
                &["ls-remote", "--exit-code", "--heads", "origin", &branch],
            )
        {
            git::run(&src, &["push", "origin", "--delete", &branch])?;
        }
        Ok(())
    }

    fn remove_worktree(&self, state: &RepoState) -> Result<()> {
        let src = self.mirror().repo_dir(&state.name);
        if state.path.exists() {
            let path = git::path_arg(&state.path)?;
            git::run(&src, &["worktree", "remove", "--force", path])?;
        }
        git::run(&src, &["worktree", "prune"])?;
        Ok(())
    }
}

fn unmerged(state: &RepoState) -> Error {
    Error::Unmerged {
        name: state.name.clone(),
        status: state.status,
    }
}

/// Squash-merge check: build a throwaway commit holding the branch's whole change since
/// the merge-base, then ask `git cherry` whether an equal patch (same patch-id) is already
/// on `base`. The commit is an unreferenced loose object that `git gc` cleans up.
fn is_squash_merged(wt: &Path, base: &str) -> Result<bool> {
    let Ok(merge_base) = git::run(wt, &["merge-base", base, "HEAD"]) else {
        return Ok(false); // no common history
    };
    let args = [
        "commit-tree",
        "HEAD^{tree}",
        "-p",
        &merge_base,
        "-m",
        "rfleet squash check",
    ];
    let mut cmd = git::command(wt, &args);
    // commit-tree needs an identity; don't depend on the user's config for a throwaway.
    for (k, v) in [
        ("GIT_AUTHOR_NAME", "rfleet"),
        ("GIT_AUTHOR_EMAIL", "rfleet@localhost"),
        ("GIT_COMMITTER_NAME", "rfleet"),
        ("GIT_COMMITTER_EMAIL", "rfleet@localhost"),
    ] {
        cmd.env(k, v);
    }
    let tmp = git::output(cmd, &args)?;
    let cherry = git::run(wt, &["cherry", base, &tmp])?;
    Ok(cherry.starts_with('-'))
}
