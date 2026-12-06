use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, manifest_path, workspace_path, Manifest, MirrorRepo, WorkspaceFile};
use crate::discover::{self, Found};
use crate::error::check_name;
use crate::mirror_status::{classify_mirror, origin_short, MirrorStatus};
use crate::{git, Error, GitReport, Result};

/// The mirror: one clone of every repo plus `.rfleet/manifest.toml`.
///
/// Holds the resolved mirror dir, the absolute workspace base dir and the loaded manifest,
/// so operations never re-discover or re-read them.
#[derive(Debug, Clone)]
pub struct Mirror {
    dir: PathBuf,
    workspace_base_dir: PathBuf,
    manifest: Manifest,
}

/// Result of an `init`: the handle, and whether the file was created or already there.
#[derive(Debug)]
pub enum Init<T> {
    Created(T),
    Existing(T),
}

impl<T> Init<T> {
    pub(crate) fn new(created: bool, value: T) -> Self {
        if created {
            Init::Created(value)
        } else {
            Init::Existing(value)
        }
    }

    pub fn created(&self) -> bool {
        matches!(self, Init::Created(_))
    }

    pub fn into_inner(self) -> T {
        match self {
            Init::Created(v) | Init::Existing(v) => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddRepo {
    Cloned,
    Refreshed,
}

/// One row of `mirror ls -l`.
#[derive(Debug, Clone)]
pub struct MirrorRepoState {
    pub name: String,
    /// `owner/name` for GitHub, otherwise the remote URL.
    pub origin: String,
    pub status: MirrorStatus,
    /// git's error when `status` is [`MirrorStatus::FetchFailed`].
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    /// Repo names added or refreshed.
    pub added: Vec<String>,
    /// Directories with `.git` but no `origin` remote.
    pub skipped: Vec<PathBuf>,
}

impl Mirror {
    /// Create `{dir}/.rfleet/manifest.toml` unless it exists, then open the mirror.
    pub fn init(dir: impl AsRef<Path>) -> Result<Init<Mirror>> {
        let dir = std::path::absolute(dir)?;
        let created = config::create_new(&manifest_path(&dir), &Manifest::default())?;
        Ok(Init::new(created, Mirror::open(&dir)?))
    }

    /// Open the mirror whose root is `dir`.
    pub fn open(dir: impl AsRef<Path>) -> Result<Mirror> {
        let dir = std::path::absolute(dir)?;
        let path = manifest_path(&dir);
        if !path.is_file() {
            return Err(Error::NoManifest(dir));
        }
        let manifest: Manifest = config::load(&path)?;
        let base = config::expand(
            &manifest.manifest.workspace_base_dir,
            &path.display().to_string(),
        )?;
        let workspace_base_dir = normalize(&dir.join(base));
        Ok(Mirror {
            dir,
            workspace_base_dir,
            manifest,
        })
    }

    /// Open the mirror at a workspace's `manifest_dir`, expanded; `file` is its workspace.toml.
    pub(crate) fn open_from(manifest_dir: &Path, file: &Path) -> Result<Mirror> {
        Mirror::open(config::expand(manifest_dir, &file.display().to_string())?)
    }

    /// Find the mirror from `start` or any parent. From inside a workspace, follows its
    /// `manifest_dir` back to the mirror. If neither is found, opens `fallback`
    /// (`$RFLEET_MIRROR_DIR`), resolved against the current directory.
    pub fn discover(start: impl AsRef<Path>, fallback: Option<&Path>) -> Result<Mirror> {
        let start = normalize(&std::path::absolute(start)?);
        match discover::walk(&start) {
            Some(Found::Mirror(dir)) => Mirror::open(dir),
            Some(Found::Workspace(dir)) => {
                let path = workspace_path(&dir);
                let file: WorkspaceFile = config::load(&path)?;
                Mirror::open_from(&file.workspace.manifest_dir, &path)
            }
            None => {
                let fallback = fallback.ok_or(Error::NotInMirror(start))?;
                let fallback = config::expand(fallback, "$RFLEET_MIRROR_DIR")?;
                let dir = normalize(&std::path::absolute(fallback)?);
                Mirror::open(&dir).map_err(|e| match e {
                    Error::NoManifest(_) => Error::BadMirrorDir(dir),
                    e => e,
                })
            }
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Absolute directory that holds all workspaces.
    pub fn workspace_base_dir(&self) -> &Path {
        &self.workspace_base_dir
    }

    pub fn repos(&self) -> &[MirrorRepo] {
        &self.manifest.repo
    }

    pub fn repo(&self, name: &str) -> Result<&MirrorRepo> {
        self.manifest
            .repo
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| Error::UnknownRepo(name.into()))
    }

    /// Path of a repo's clone inside the mirror.
    pub fn repo_dir(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Fetch each repo and compare it with `origin/{default}`, in manifest order. A repo
    /// whose fetch (or any later git call) fails is reported as
    /// [`MirrorStatus::FetchFailed`] and the rest still run.
    pub fn repo_states(&self) -> Vec<MirrorRepoState> {
        self.manifest
            .repo
            .iter()
            .map(|r| {
                let (status, error) = match self.mirror_status(r) {
                    Ok(s) => (s, None),
                    Err(e) => (MirrorStatus::FetchFailed, Some(e.to_string())),
                };
                MirrorRepoState {
                    name: r.name.clone(),
                    origin: origin_short(&r.remote_url).to_string(),
                    status,
                    error,
                }
            })
            .collect()
    }

    /// Run `git {args}` in every clone, in manifest order, or only in clone `only`.
    /// See [`crate::Workspace::git`].
    pub fn git<F: FnMut(&str)>(
        &self,
        only: Option<&str>,
        args: &[String],
        capture: bool,
        before: F,
    ) -> Result<GitReport> {
        if let Some(name) = only {
            self.repo(name)?;
        }
        let dirs = self
            .manifest
            .repo
            .iter()
            .filter(|r| only.is_none_or(|n| n == r.name))
            .map(|r| (r.name.clone(), self.repo_dir(&r.name)));
        git::each(dirs, args, capture, before)
    }

    /// Make `name` the workspace template repo: new workspaces become a worktree of it.
    /// Clears the flag on every other repo. The repo must be in the manifest and cloned.
    pub fn set_workspace_template(&mut self, name: &str) -> Result<()> {
        self.cloned_repo(name)?;
        for r in &mut self.manifest.repo {
            r.workspace_template_repo = r.name == name;
        }
        self.save()
    }

    /// The repo `name` when it is in the manifest and cloned.
    pub(crate) fn cloned_repo(&self, name: &str) -> Result<&MirrorRepo> {
        let repo = self.repo(name)?;
        if !self.repo_dir(name).is_dir() {
            return Err(Error::Invalid {
                kind: "repo",
                value: name.into(),
                reason: "is in the manifest but its clone is missing; run `rfleet mirror add-repo`",
            });
        }
        Ok(repo)
    }

    /// The repo new workspaces are created from, if one is set.
    pub fn workspace_template(&self) -> Option<&MirrorRepo> {
        self.manifest
            .repo
            .iter()
            .find(|r| r.workspace_template_repo)
    }

    fn mirror_status(&self, repo: &MirrorRepo) -> Result<MirrorStatus> {
        let dir = self.repo_dir(&repo.name);
        git::run(&dir, &["fetch", "--prune", "origin"])?;
        let dirty = !git::run(&dir, &["status", "--porcelain"])?.is_empty();
        let range = format!("HEAD...origin/{}", repo.default_branch);
        let counts = git::run(&dir, &["rev-list", "--left-right", "--count", &range])?;
        let mut n = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
        let (ahead, behind) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
        Ok(classify_mirror(dirty, ahead, behind))
    }

    /// Clone a repo into the mirror, or refresh it (checkout + pull the default branch) if
    /// it's already there. `spec` is `owner/name` on GitHub or a git URL.
    pub fn add_repo(&mut self, spec: &str) -> Result<AddRepo> {
        let (name, url) = parse_spec(spec)?;
        let path = self.repo_dir(&name);
        let (outcome, remote_url) = if path.exists() {
            let branch = default_branch(&path)?;
            git::run(&path, &["checkout", &branch])?;
            git::run(&path, &["pull", "origin", &branch])?;
            let url = git::run(&path, &["remote", "get-url", "origin"])?;
            (AddRepo::Refreshed, url)
        } else {
            fs::create_dir_all(&self.dir)?;
            if let Err(e) = git::run(&self.dir, &["clone", &url, &name]) {
                // The dir didn't exist before; don't leave a partial clone behind.
                let _ = fs::remove_dir_all(&path);
                return Err(e);
            }
            (AddRepo::Cloned, url)
        };
        let entry = MirrorRepo {
            default_branch: default_branch(&path)?,
            name,
            remote_url,
            workspace_template_repo: false,
        };
        match self.manifest.repo.iter_mut().find(|r| r.name == entry.name) {
            Some(existing) => {
                *existing = MirrorRepo {
                    workspace_template_repo: existing.workspace_template_repo,
                    ..entry
                }
            }
            None => self.manifest.repo.push(entry),
        }
        self.save()?;
        Ok(outcome)
    }

    /// Add every git repo or worktree directly under `dir`, using its `origin` URL.
    /// Worktrees of the same repo are added once.
    pub fn scan(&mut self, dir: impl AsRef<Path>) -> Result<ScanReport> {
        let mut children: Vec<PathBuf> = fs::read_dir(dir.as_ref())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join(".git").exists())
            .collect();
        children.sort();
        let mut seen = HashSet::new();
        let mut report = ScanReport::default();
        for child in children {
            // Works the same for a worktree's `.git` file, so no gitdir parsing.
            let Ok(url) = git::run(&child, &["remote", "get-url", "origin"]) else {
                report.skipped.push(child);
                continue;
            };
            if seen.insert(url.clone()) {
                self.add_repo(&url)?;
                report.added.push(parse_spec(&url)?.0);
            }
        }
        Ok(report)
    }

    fn save(&self) -> Result<()> {
        config::save(&manifest_path(&self.dir), &self.manifest)
    }
}

/// `owner/name` → GitHub SSH URL (`git@github.com:owner/name.git`); anything that looks like a URL or path is used as-is.
pub(crate) fn parse_spec(spec: &str) -> Result<(String, String)> {
    let is_url = spec.contains(':') || spec.starts_with('/') || spec.starts_with('.');
    let (name, url) = if is_url {
        let last = spec
            .trim_end_matches('/')
            .rsplit(['/', ':'])
            .next()
            .unwrap_or("");
        (last.trim_end_matches(".git").to_string(), spec.to_string())
    } else {
        match spec.split_once('/') {
            Some((owner, name)) if !owner.is_empty() && !name.contains('/') => (
                name.to_string(),
                format!("git@github.com:{owner}/{name}.git"),
            ),
            _ => (String::new(), String::new()),
        }
    };
    check_name("repo", &name).map_err(|_| Error::Invalid {
        kind: "repo spec",
        value: spec.into(),
        reason: "expected owner/name or a git URL",
    })?;
    Ok((name, url))
}

/// The branch `origin/HEAD` points at, setting `origin/HEAD` from the remote if missing.
fn default_branch(repo: &Path) -> Result<String> {
    let head = ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"];
    let full = match git::run(repo, &head) {
        Ok(b) => b,
        Err(_) => {
            git::run(repo, &["remote", "set-head", "origin", "--auto"])?;
            git::run(repo, &head)?
        }
    };
    Ok(full.strip_prefix("origin/").unwrap_or(&full).to_string())
}

/// Resolve `.` and `..` without touching the filesystem (the dir may not exist yet).
pub(crate) fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{normalize, parse_spec};
    use std::path::Path;

    #[test]
    fn owner_name_becomes_github_ssh_url() {
        assert_eq!(
            parse_spec("acme/api").unwrap(),
            ("api".into(), "git@github.com:acme/api.git".into())
        );
    }

    #[test]
    fn urls_keep_their_form() {
        for (spec, name) in [
            ("git@github.com:acme/api.git", "api"),
            ("https://github.com/acme/api", "api"),
            ("file:///tmp/remotes/api.git", "api"),
            ("/tmp/remotes/api.git/", "api"),
        ] {
            assert_eq!(parse_spec(spec).unwrap(), (name.into(), spec.into()));
        }
    }

    #[test]
    fn rejects_malformed_specs() {
        for spec in ["api", "a/b/c", "acme/", "/acme/..", ".."] {
            assert!(parse_spec(spec).is_err(), "{spec}");
        }
    }

    #[test]
    fn normalize_resolves_parent_dirs() {
        assert_eq!(
            normalize(Path::new("/a/mirror/../dev-sandbox/./workspaces")),
            Path::new("/a/dev-sandbox/workspaces")
        );
    }
}
