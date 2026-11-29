//! Mirror git repos once, then build lightweight multi-repo workspaces from them.
//!
//! Resolve a handle once ([`Mirror::discover`], [`Mirror::open`], ...) and call
//! operations on it. Operations never walk directories or reload config again.
//!
//! The library never prints. Enable the `rfleet::git` log target at debug level to see
//! every git command it runs.

#[allow(dead_code)] // workspace/template types land in later slices
mod config;
mod discover;
mod error;
#[allow(dead_code)] // ok/path_arg are used by the workspace slice
mod git;
mod mirror;
mod template;

pub use config::{MirrorRepo, RepoKind, WorkspaceRepo};
pub use error::{Error, Result};
pub use mirror::{AddRepo, Init, Mirror, ScanReport};
pub use template::Template;
