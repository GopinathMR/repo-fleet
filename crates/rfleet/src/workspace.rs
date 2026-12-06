use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::config::{
    self, workspace_path, RepoKind, WorkspaceFile, WorkspaceHeader, WorkspaceRepo,
};
use crate::discover::{self, Found};
use crate::error::check_name;
use crate::mirror::{normalize, Init, Mirror};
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

/// Whether [`Workspace::edit`] may start from a branch that exists only on origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resume {
    No,
    Yes,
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
    /// One per repo git ran in, in order.
    pub runs: Vec<GitRun>,
}

/// One repo's git run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRun {
    pub repo: String,
    /// `None` when git was killed by a signal.
    pub exit_code: Option<i32>,
    /// Empty unless output was captured.
    pub stdout: String,
    pub stderr: String,
}

impl Mirror {
    /// Create `{workspace_base_dir}/{name}/.rfleet/workspace.toml` unless it exists. With a
    /// [workspace template repo](Mirror::workspace_template), the directory is first created
    /// as a worktree of it on branch `{name}`.
    pub fn init_workspace(self, name: &str) -> Result<Init<Workspace>> {
        let template = self.workspace_template().cloned();
        self.init_with(name, template)
    }

    /// [`Mirror::init_workspace`] with `template` in place of the mirror's template repo,
    /// for this workspace only; the manifest is untouched. `template` must be in the
    /// manifest and cloned, checked before anything else.
    pub fn init_workspace_from(self, name: &str, template: &str) -> Result<Init<Workspace>> {
        let template = self.cloned_repo(template)?.clone();
        self.init_with(name, Some(template))
    }

    fn init_with(self, name: &str, template: Option<MirrorRepo>) -> Result<Init<Workspace>> {
        check_name("workspace", name)?;
        let dir = self.workspace_base_dir().join(name);
        let mut file = WorkspaceFile {
            workspace: WorkspaceHeader {
                name: name.into(),
                manifest_dir: self.dir().to_path_buf(),
                display_name: None,
            },
            repo: Vec::new(),
        };
        let template = match template {
            Some(t) if !workspace_path(&dir).is_file() => t,
            _ => {
                let created = config::create_new(&workspace_path(&dir), &file)?;
                return Ok(Init::new(created, Workspace::load(dir, self)?));
            }
        };
        if dir.read_dir().is_ok_and(|mut d| d.next().is_some()) {
            return Err(Error::NotEmpty(dir));
        }
        file.repo.push(WorkspaceRepo {
            name: template.name.clone(),
            kind: RepoKind::Root,
            worktree_name: Some(name.into()),
            kept_branch: false,
        });
        let ws = Workspace {
            dir,
            mirror: self,
            file,
        };
        ws.add_worktree(&template, name, false, Resume::No)?;
        let src = ws.mirror.repo_dir(&template.name);
        let done = config::create_new(&workspace_path(&ws.dir), &ws.file)
            .and_then(|_| exclude(&src, "/.rfleet/"));
        if let Err(e) = done {
            let path = git::path_arg(&ws.dir)?;
            let _ = git::run(&src, &["worktree", "remove", "--force", path]);
            return Err(e);
        }
        Ok(Init::Created(ws))
    }

    /// Every workspace under `workspace_base_dir`, sorted by name. A missing base dir is
    /// empty; a subdir without `.rfleet/workspace.toml` is skipped; an unreadable one fails.
    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        let entries = match fs::read_dir(self.workspace_base_dir()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut found = vec![];
        for entry in entries {
            let dir = entry?.path();
            if workspace_path(&dir).is_file() {
                found.push(Workspace::load(dir, self.clone())?);
            }
        }
        found.sort_by(|a, b| a.name().cmp(b.name()));
        Ok(found)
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
        let start = normalize(&std::path::absolute(start)?);
        let Some(Found::Workspace(dir)) = discover::walk(&start) else {
            return Err(Error::NotInWorkspace(start));
        };
        let path = workspace_path(&dir);
        let file: WorkspaceFile = config::load(&path)?;
        let mirror = Mirror::open_from(&file.workspace.manifest_dir, &path)?;
        Ok(Workspace { dir, mirror, file })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Also the default worktree branch (see [`WorkspaceRepo::worktree_name`]).
    pub fn name(&self) -> &str {
        &self.file.workspace.name
    }

    /// `display_name` from `workspace.toml`, or the workspace name when unset.
    pub fn display_name(&self) -> &str {
        self.file
            .workspace
            .display_name
            .as_deref()
            .unwrap_or(self.name())
    }

    /// `Some` sets the display name (caller trims and rejects empty); `None` clears it.
    pub fn set_display_name(&mut self, name: Option<&str>) -> Result<()> {
        self.file.workspace.display_name = name.map(Into::into);
        self.save()
    }

    pub fn mirror(&self) -> &Mirror {
        &self.mirror
    }

    pub fn repos(&self) -> &[WorkspaceRepo] {
        &self.file.repo
    }

    /// Where a repo lives: `{workspace}/{name}`, or the workspace dir itself for the root.
    pub fn repo_path(&self, name: &str) -> PathBuf {
        match self.root() {
            Some(root) if root == name => self.dir.clone(),
            _ => self.dir.join(name),
        }
    }

    /// The root repo's name, when the workspace dir is a worktree of the template repo.
    pub fn root(&self) -> Option<&str> {
        self.file
            .repo
            .iter()
            .find(|r| r.kind == RepoKind::Root)
            .map(|r| r.name.as_str())
    }

    /// Keep a member repo out of the root worktree's `git status`.
    fn exclude_from_root(&self, name: &str) -> Result<()> {
        match self.root() {
            Some(root) => exclude(&self.mirror.repo_dir(root), &format!("/{name}")),
            None => Ok(()),
        }
    }

    /// The repo `path` falls in when it is `{dir}/{repo}/…` and `repo` is listed with
    /// `type = "symlink"`. `path` is absolute; `..` is resolved lexically, and nothing touches
    /// the filesystem. Worktree and root repos, `.rfleet/`, unlisted folders and paths outside
    /// the workspace → `None`.
    pub fn symlink_repo_for(&self, path: &Path) -> Option<&str> {
        let path = normalize(path);
        let first = path.strip_prefix(&self.dir).ok()?.components().next()?;
        self.file
            .repo
            .iter()
            .find(|r| r.kind == RepoKind::Symlink && first.as_os_str() == r.name.as_str())
            .map(|r| r.name.as_str())
    }

    pub(crate) fn entry(&self, name: &str) -> Result<&WorkspaceRepo> {
        self.file
            .repo
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| Error::NotInThisWorkspace(name.into()))
    }

    /// The branch of repo `name`'s worktree: its `worktree_name`, else the workspace name.
    pub fn worktree_name(&self, name: &str) -> Result<&str> {
        let entry = self.entry(name)?;
        Ok(entry.worktree_name.as_deref().unwrap_or(self.name()))
    }

    pub(crate) fn set_entry(&mut self, entry: WorkspaceRepo) -> Result<()> {
        match self.file.repo.iter_mut().find(|r| r.name == entry.name) {
            Some(r) => *r = entry,
            None => self.file.repo.push(entry),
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

    /// The branch a new worktree gets without `--worktree-name`: the display name as a
    /// branch slug (`Sol → rfleet` → `sol-rfleet`) when one is set and the slug is usable,
    /// else the workspace name.
    pub fn default_branch(&self, repo: &MirrorRepo) -> String {
        let slug = self
            .file
            .workspace
            .display_name
            .as_deref()
            .map(branch_slug)
            .unwrap_or_default();
        if !slug.is_empty() && self.check_branch(repo, &slug).is_ok() {
            slug
        } else {
            self.name().into()
        }
    }

    /// Add a mirror repo. [`Mode::Edit`] makes a worktree on branch `worktree_name`, default
    /// [`Workspace::default_branch`] (ignored for [`Mode::Link`]). Already present →
    /// unchanged, [`Added::AlreadyPresent`].
    pub fn add_repo(
        &mut self,
        name: &str,
        mode: Mode,
        worktree_name: Option<&str>,
    ) -> Result<Added> {
        if let Ok(entry) = self.entry(name) {
            if entry.kind == RepoKind::Root {
                return Err(Error::RootRepo(name.into()));
            }
            return Ok(Added::AlreadyPresent);
        }
        let repo = self.mirror.repo(name)?.clone();
        if !self.mirror.repo_dir(name).is_dir() {
            return Err(Error::UnknownRepo(name.into()));
        }
        fs::create_dir_all(&self.dir)?;
        self.exclude_from_root(name)?;
        match mode {
            Mode::Link => {
                self.link(name)?;
                self.set_entry(entry(name, RepoKind::Symlink, None))?;
                Ok(Added::Linked)
            }
            Mode::Edit => {
                let branch = worktree_name.map_or_else(|| self.default_branch(&repo), Into::into);
                self.add_worktree(&repo, &branch, false, Resume::No)?;
                self.set_entry(entry(name, RepoKind::Worktree, Some(branch)))?;
                Ok(Added::Worktree)
            }
        }
    }

    /// Replace a repo's symlink with a worktree on branch `worktree_name`, default the
    /// branch a forced reset kept, else [`Workspace::default_branch`]. The kept branch is resumed only
    /// under its own name. [`Resume::Yes`] starts from `origin/{branch}` when that exists (a
    /// branch kept on origin by `--skip-remote-delete`). Already a worktree →
    /// [`Added::AlreadyPresent`].
    pub fn edit(
        &mut self,
        name: &str,
        worktree_name: Option<&str>,
        resume: Resume,
    ) -> Result<Added> {
        let entry = self.entry(name)?;
        match entry.kind {
            RepoKind::Worktree => return Ok(Added::AlreadyPresent),
            RepoKind::Root => return Err(Error::RootRepo(name.into())),
            RepoKind::Symlink => {}
        }
        let repo = self.mirror.repo(name)?.clone();
        let stored = match entry.worktree_name.clone() {
            Some(n) => n,
            None => self.default_branch(&repo),
        };
        let branch = worktree_name.map_or(stored.clone(), str::to_string);
        if entry.kept_branch && branch != stored {
            // Switching names would silently orphan the kept work.
            return Err(Error::KeptBranch {
                repo: name.into(),
                branch: stored,
            });
        }
        let kept = entry.kept_branch;
        let path = self.repo_path(name);
        if path.is_symlink() {
            fs::remove_file(&path)?;
        }
        if let Err(e) = self.add_worktree(&repo, &branch, kept, resume) {
            let _ = self.link(name); // put the read-only view back
            return Err(e);
        }
        self.set_entry(self::entry(name, RepoKind::Worktree, Some(branch)))?;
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
            .map(|r| Ok((r.clone(), self.add_repo(r, mode, None)?)))
            .collect()
    }

    /// Run `git {args}` in each worktree repo (and symlinked ones with `include_links`),
    /// streaming git's output, or keeping it per repo with `capture`. `before` is called with
    /// each repo name first. Keeps going after failures.
    pub fn git<F: FnMut(&str)>(
        &self,
        args: &[String],
        include_links: bool,
        capture: bool,
        before: F,
    ) -> Result<GitReport> {
        let mut skipped_links = vec![];
        let mut dirs = vec![];
        for repo in &self.file.repo {
            if repo.kind == RepoKind::Symlink && !include_links {
                skipped_links.push(repo.name.clone());
            } else {
                dirs.push((repo.name.clone(), self.repo_path(&repo.name)));
            }
        }
        let report = git::each(dirs, args, capture, before)?;
        Ok(GitReport {
            skipped_links,
            ..report
        })
    }

    pub(crate) fn link(&self, name: &str) -> Result<()> {
        symlink(self.mirror.repo_dir(name), self.repo_path(name))?;
        Ok(())
    }

    /// Create the worktree on `branch`. A branch that already exists (locally or on origin)
    /// is refused unless `kept` says this workspace's forced reset left it. [`Resume::Yes`]
    /// also accepts one that exists only on origin, and starts from it.
    fn add_worktree(
        &self,
        repo: &MirrorRepo,
        branch: &str,
        kept: bool,
        resume: Resume,
    ) -> Result<()> {
        self.check_branch(repo, branch)?;
        let src = self.mirror.repo_dir(&repo.name);
        let path = self.repo_path(&repo.name);
        let path = git::path_arg(&path)?;
        // --prune: a branch GitHub deleted after merge must not look like it still exists.
        git::run(&src, &["fetch", "--prune", "origin"])?;
        let (local, remote) = branch_exists(&src, branch);
        let base = match (local, remote, kept) {
            (true, _, true) => return git::run(&src, &["worktree", "add", path, branch]).map(drop),
            (false, true, true) => format!("origin/{branch}"),
            (false, true, false) if resume == Resume::Yes => format!("origin/{branch}"),
            (false, false, _) => format!("origin/{}", repo.default_branch),
            (true, true, false) => return Err(exists(repo, branch, "locally and on origin")),
            (true, false, false) => return Err(exists(repo, branch, "locally")),
            (false, true, false) => return Err(exists(repo, branch, "on origin")),
        };
        // --no-track: the branch pushes to origin/{branch}, not to the default branch.
        git::run(
            &src,
            &["worktree", "add", "--no-track", "-b", branch, path, &base],
        )?;
        Ok(())
    }

    /// Refuse a worktree branch that is the repo's default branch (so teardown can never
    /// delete `main`) or not a valid git branch name.
    pub(crate) fn check_branch(&self, repo: &MirrorRepo, branch: &str) -> Result<()> {
        let invalid = |reason| Error::Invalid {
            kind: "worktree name",
            value: branch.into(),
            reason,
        };
        if branch == repo.default_branch {
            return Err(invalid(
                "matches the repo's default branch; worktrees need their own branch",
            ));
        }
        let src = self.mirror.repo_dir(&repo.name);
        if branch.starts_with('-') || !git::ok(&src, &["check-ref-format", "--branch", branch]) {
            return Err(invalid("not a valid git branch name"));
        }
        Ok(())
    }
}

/// Lowercase ASCII letters and digits; every other run of characters becomes one `-`,
/// trimmed at both ends. `Sol → rfleet` → `sol-rfleet`, `→` → empty.
fn branch_slug(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub(crate) fn entry(name: &str, kind: RepoKind, worktree_name: Option<String>) -> WorkspaceRepo {
    WorkspaceRepo {
        name: name.into(),
        kind,
        worktree_name,
        kept_branch: false,
    }
}

/// Whether `refs/heads/{branch}` and `refs/remotes/origin/{branch}` exist in `src`.
pub(crate) fn branch_exists(src: &Path, branch: &str) -> (bool, bool) {
    let has = |r: String| git::ok(src, &["rev-parse", "--verify", "--quiet", &r]);
    (
        has(format!("refs/heads/{branch}")),
        has(format!("refs/remotes/origin/{branch}")),
    )
}

fn exists(repo: &MirrorRepo, branch: &str, where_: &'static str) -> Error {
    Error::BranchExists {
        repo: repo.name.clone(),
        branch: branch.into(),
        where_,
    }
}

/// Append `pattern` to the repo's shared `info/exclude` unless it is already there. Git
/// reads this file from the common dir, so it covers every worktree of the repo.
fn exclude(src: &Path, pattern: &str) -> Result<()> {
    let common = git::run(src, &["rev-parse", "--git-common-dir"])?;
    let path = src.join(common).join("info/exclude");
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text.lines().any(|l| l == pattern) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let sep = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    fs::write(&path, format!("{text}{sep}{pattern}\n"))?;
    Ok(())
}
