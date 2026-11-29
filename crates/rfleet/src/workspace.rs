use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::config::{
    self, workspace_path, RepoKind, WorkspaceFile, WorkspaceHeader, WorkspaceRepo,
};
use crate::discover::{self, Found};
use crate::error::check_name;
use crate::mirror::{Init, Mirror};
use crate::template::Template;
use crate::{git, Error, MirrorRepo, Result};

/// A workspace: `{workspace_base_dir}/{name}` with `.rfleet/workspace.toml`.
///
/// Owns its [`Mirror`], so every operation has the mirror dir, the manifest and its own
/// dir at hand without any further discovery.
#[derive(Debug)]
pub struct Workspace {
    dir: PathBuf,
    mirror: Mirror,
    file: WorkspaceFile,
}

/// How to add a repo to a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Read-only symlink to the mirror clone.
    Link,
    /// Git worktree on a branch named after the workspace.
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    Linked,
    Worktree,
    AlreadyPresent,
}

#[derive(Debug, Default)]
pub struct GitReport {
    pub ok: Vec<String>,
    pub failed: Vec<String>,
    pub skipped_links: Vec<String>,
}

impl Mirror {
    /// Create `{workspace_base_dir}/{name}/.rfleet/workspace.toml` unless it exists.
    pub fn init_workspace(self, name: &str) -> Result<Init<Workspace>> {
        check_name("workspace", name)?;
        let dir = self.workspace_base_dir().join(name);
        let file = WorkspaceFile {
            workspace: WorkspaceHeader {
                name: name.into(),
                manifest_dir: self.dir().to_path_buf(),
            },
            repo: Vec::new(),
        };
        let created = config::create_new(&workspace_path(&dir), &file)?;
        Ok(Init::new(created, Workspace::load(dir, self)?))
    }

    /// Open an existing workspace by name.
    pub fn workspace(self, name: &str) -> Result<Workspace> {
        check_name("workspace", name)?;
        let dir = self.workspace_base_dir().join(name);
        if !workspace_path(&dir).is_file() {
            return Err(Error::UnknownWorkspace(name.into()));
        }
        Workspace::load(dir, self)
    }
}

impl Workspace {
    fn load(dir: PathBuf, mirror: Mirror) -> Result<Workspace> {
        let file = config::load(&workspace_path(&dir))?;
        Ok(Workspace { dir, mirror, file })
    }

    /// Find the workspace containing `start` (or `start` itself).
    pub fn discover(start: impl AsRef<Path>) -> Result<Workspace> {
        let start = std::path::absolute(start)?;
        let Some(Found::Workspace(dir)) = discover::walk(&start) else {
            return Err(Error::NotInWorkspace(start));
        };
        let file: WorkspaceFile = config::load(&workspace_path(&dir))?;
        let mirror = Mirror::open(&file.workspace.manifest_dir)?;
        Ok(Workspace { dir, mirror, file })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Also the branch name used for every worktree in this workspace.
    pub fn name(&self) -> &str {
        &self.file.workspace.name
    }

    pub fn mirror(&self) -> &Mirror {
        &self.mirror
    }

    pub fn repos(&self) -> &[WorkspaceRepo] {
        &self.file.repo
    }

    pub fn repo_path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub(crate) fn entry(&self, name: &str) -> Result<&WorkspaceRepo> {
        self.file
            .repo
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| Error::NotInThisWorkspace(name.into()))
    }

    pub(crate) fn set_kind(&mut self, name: &str, kind: RepoKind) -> Result<()> {
        match self.file.repo.iter_mut().find(|r| r.name == name) {
            Some(r) => r.kind = kind,
            None => self.file.repo.push(WorkspaceRepo {
                name: name.into(),
                kind,
            }),
        }
        self.save()
    }

    pub(crate) fn drop_entry(&mut self, name: &str) -> Result<()> {
        self.file.repo.retain(|r| r.name != name);
        self.save()
    }

    pub(crate) fn save(&self) -> Result<()> {
        config::save(&workspace_path(&self.dir), &self.file)
    }

    /// Add a mirror repo. Already present → unchanged, [`Added::AlreadyPresent`].
    pub fn add_repo(&mut self, name: &str, mode: Mode) -> Result<Added> {
        if self.entry(name).is_ok() {
            return Ok(Added::AlreadyPresent);
        }
        let repo = self.mirror.repo(name)?.clone();
        if !self.mirror.repo_dir(name).is_dir() {
            return Err(Error::UnknownRepo(name.into()));
        }
        fs::create_dir_all(&self.dir)?;
        match mode {
            Mode::Link => {
                self.link(name)?;
                self.set_kind(name, RepoKind::Symlink)?;
                Ok(Added::Linked)
            }
            Mode::Edit => {
                self.add_worktree(&repo)?;
                self.set_kind(name, RepoKind::Worktree)?;
                Ok(Added::Worktree)
            }
        }
    }

    /// Replace a repo's symlink with a worktree on branch `{workspace name}`, reusing that
    /// branch if it already exists. Already a worktree → [`Added::AlreadyPresent`].
    pub fn edit(&mut self, name: &str) -> Result<Added> {
        if self.entry(name)?.kind == RepoKind::Worktree {
            return Ok(Added::AlreadyPresent);
        }
        let repo = self.mirror.repo(name)?.clone();
        let path = self.repo_path(name);
        if path.is_symlink() {
            fs::remove_file(&path)?;
        }
        if let Err(e) = self.add_worktree(&repo) {
            let _ = self.link(name); // put the read-only view back
            return Err(e);
        }
        self.set_kind(name, RepoKind::Worktree)?;
        Ok(Added::Worktree)
    }

    /// Add every repo in `template`. Repos already present are left as they are.
    pub fn apply_template(
        &mut self,
        template: &Template,
        mode: Mode,
    ) -> Result<Vec<(String, Added)>> {
        template
            .repos
            .iter()
            .map(|r| Ok((r.clone(), self.add_repo(r, mode)?)))
            .collect()
    }

    /// Run `git {args}` in each worktree repo (and symlinked ones with `include_links`),
    /// streaming git's output. `before` is called with each repo name first. Keeps going
    /// after failures.
    pub fn git<F: FnMut(&str)>(
        &self,
        args: &[String],
        include_links: bool,
        mut before: F,
    ) -> Result<GitReport> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut report = GitReport::default();
        for repo in &self.file.repo {
            if repo.kind == RepoKind::Symlink && !include_links {
                report.skipped_links.push(repo.name.clone());
                continue;
            }
            before(&repo.name);
            let status = git::command(&self.repo_path(&repo.name), &args)
                .stdin(std::process::Stdio::inherit())
                .status()?;
            if status.success() {
                report.ok.push(repo.name.clone());
            } else {
                report.failed.push(repo.name.clone());
            }
        }
        Ok(report)
    }

    pub(crate) fn link(&self, name: &str) -> Result<()> {
        symlink(self.mirror.repo_dir(name), self.repo_path(name))?;
        Ok(())
    }

    fn add_worktree(&self, repo: &MirrorRepo) -> Result<()> {
        let branch = self.branch_for(repo)?;
        let src = self.mirror.repo_dir(&repo.name);
        let path = self.repo_path(&repo.name);
        let path = git::path_arg(&path)?;
        git::run(&src, &["fetch", "origin"])?;
        if git::ok(
            &src,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        ) {
            git::run(&src, &["worktree", "add", path, branch])?;
        } else {
            let base = format!("origin/{}", repo.default_branch);
            // --no-track: the branch pushes to origin/{branch}, not to the default branch.
            git::run(
                &src,
                &["worktree", "add", "--no-track", "-b", branch, path, &base],
            )?;
        }
        Ok(())
    }

    /// The worktree branch for `repo`: the workspace name. Refuses the repo's default
    /// branch so teardown can never delete `main`.
    pub(crate) fn branch_for(&self, repo: &MirrorRepo) -> Result<&str> {
        if self.name() == repo.default_branch {
            return Err(Error::Invalid {
                kind: "workspace name",
                value: self.name().into(),
                reason: "matches the repo's default branch; worktrees need their own branch",
            });
        }
        Ok(self.name())
    }
}
