//! The three TOML files rfleet owns, plus load/save helpers.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

pub(crate) const DIR: &str = ".rfleet";
pub(crate) const MANIFEST: &str = "manifest.toml";
pub(crate) const WORKSPACE: &str = "workspace.toml";
pub(crate) const TEMPLATES: &str = "templates";
pub(crate) const DEFAULT_WORKSPACE_BASE_DIR: &str = "../dev-sandbox/workspaces";

pub(crate) fn manifest_path(mirror_dir: &Path) -> PathBuf {
    mirror_dir.join(DIR).join(MANIFEST)
}

pub(crate) fn workspace_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir.join(DIR).join(WORKSPACE)
}

/// Expand `~`, `$VAR` and `${VAR}` in a path read from `origin` (a file or env var name).
/// The config structs keep the raw text, so saves write back what the user wrote.
pub(crate) fn expand(raw: &Path, origin: &str) -> Result<PathBuf> {
    let Some(s) = raw.to_str() else {
        return Ok(raw.into()); // non-UTF-8: nothing we could expand
    };
    shellexpand::full(s)
        .map(|p| PathBuf::from(p.as_ref()))
        .map_err(|e| Error::UnsetVar {
            var: e.var_name,
            origin: origin.into(),
        })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub manifest: ManifestHeader,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repo: Vec<MirrorRepo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ManifestHeader {
    /// Relative to the mirror dir (or absolute). Defaults to a sibling of the mirror, so the
    /// mirror holds only `.rfleet/` and the clones.
    pub workspace_base_dir: PathBuf,
}

impl Default for Manifest {
    fn default() -> Self {
        Manifest {
            manifest: ManifestHeader {
                workspace_base_dir: DEFAULT_WORKSPACE_BASE_DIR.into(),
            },
            repo: Vec::new(),
        }
    }
}

/// One `[[repo]]` entry of the mirror manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorRepo {
    pub name: String,
    pub default_branch: String,
    pub remote_url: String,
    /// New workspaces are created as a worktree of this repo. At most one repo has it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub workspace_template_repo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TemplateFile {
    pub template: NameHeader,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repo: Vec<NamedRepo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NameHeader {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NamedRepo {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WorkspaceFile {
    pub workspace: WorkspaceHeader,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repo: Vec<WorkspaceRepo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WorkspaceHeader {
    pub name: String,
    /// Absolute path of the mirror dir.
    pub manifest_dir: PathBuf,
    /// Label for humans; never renames the folder or branches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// One `[[repo]]` entry of `workspace.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRepo {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: RepoKind,
    /// Branch of this repo's worktree. Absent (older files) → the workspace name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_name: Option<String>,
    /// A forced reset kept this repo's `worktree_name` branch; `edit` may reuse it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub kept_branch: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoKind {
    /// Read-only symlink to the mirror clone.
    Symlink,
    /// Git worktree on a branch named after the workspace.
    Worktree,
    /// The workspace directory itself: a worktree of the mirror's workspace template repo.
    Root,
}

impl RepoKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RepoKind::Symlink => "symlink",
            RepoKind::Worktree => "worktree",
            RepoKind::Root => "root",
        }
    }
}

pub(crate) fn load<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path)?;
    toml::from_str(&text).map_err(|e| Error::Config {
        path: path.into(),
        msg: e.to_string(),
    })
}

/// Write via a temp file + rename so a crash never leaves a truncated file.
pub(crate) fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = toml::to_string(value).map_err(|e| Error::Config {
        path: path.into(),
        msg: e.to_string(),
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Save only if the file doesn't exist. Returns whether it was created.
pub(crate) fn create_new<T: Serialize>(path: &Path, value: &T) -> Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    save(path, value)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_and_vars_and_rejects_unset() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let ex = |s: &str| expand(Path::new(s), "f.toml");
        assert_eq!(ex("~").unwrap(), home);
        assert_eq!(ex("~/m").unwrap(), home.join("m"));
        assert_eq!(ex("$HOME/m").unwrap(), home.join("m"));
        assert_eq!(ex("${HOME}/m").unwrap(), home.join("m"));
        assert_eq!(ex("/abs/m").unwrap(), PathBuf::from("/abs/m"));
        assert_eq!(ex("rel/m").unwrap(), PathBuf::from("rel/m"));
        let err = ex("$RFLEET_SURELY_UNSET_VAR/m").unwrap_err();
        assert_eq!(
            err.to_string(),
            "$RFLEET_SURELY_UNSET_VAR is not set (in f.toml)"
        );
    }

    #[test]
    fn manifest_round_trips_with_repo_tables() {
        let mut m = Manifest::default();
        m.repo.push(MirrorRepo {
            name: "api".into(),
            default_branch: "main".into(),
            remote_url: "https://github.com/o/api.git".into(),
            workspace_template_repo: false,
        });
        let text = toml::to_string(&m).unwrap();
        assert!(
            !text.contains("workspace_template_repo"),
            "false is omitted"
        );
        assert!(text.contains("[manifest]"));
        assert!(text.contains("workspace_base_dir = \"../dev-sandbox/workspaces\""));
        assert!(text.contains("[[repo]]"));
        let back: Manifest = toml::from_str(&text).unwrap();
        assert_eq!(back.repo, m.repo);
    }

    #[test]
    fn create_new_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x/manifest.toml");
        assert!(create_new(&path, &Manifest::default()).unwrap());
        fs::write(
            &path,
            "# hand edit\n[manifest]\nworkspace_base_dir = \"w\"\n",
        )
        .unwrap();
        assert!(!create_new(&path, &Manifest::default()).unwrap());
        assert!(fs::read_to_string(&path)
            .unwrap()
            .starts_with("# hand edit"));
    }
}
