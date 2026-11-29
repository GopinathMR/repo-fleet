//! The one upward directory walk shared by `Mirror::discover` and `Workspace::discover`.

use std::path::{Path, PathBuf};

use crate::config::{manifest_path, workspace_path};

pub(crate) enum Found {
    Mirror(PathBuf),
    Workspace(PathBuf),
}

/// Nearest ancestor of `start` (inclusive) holding `.rfleet/workspace.toml` or
/// `.rfleet/manifest.toml`. A workspace nested inside the mirror tree wins because it's nearer.
pub(crate) fn walk(start: &Path) -> Option<Found> {
    start.ancestors().find_map(|dir| {
        if workspace_path(dir).is_file() {
            Some(Found::Workspace(dir.to_path_buf()))
        } else if manifest_path(dir).is_file() {
            Some(Found::Mirror(dir.to_path_buf()))
        } else {
            None
        }
    })
}
