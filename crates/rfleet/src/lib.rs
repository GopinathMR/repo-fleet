//! Mirror git repos once, then build lightweight multi-repo workspaces from them.
//!
//! Resolve a handle once ([`Mirror::discover`], [`Workspace::discover`], ...) and call
//! operations on it. Operations never walk directories or reload config again.
//!
//! ```no_run
//! use rfleet::{Mode, Workspace};
//!
//! let mut ws = Workspace::discover(std::env::current_dir()?)?;
//! ws.add_repo("api", Mode::Edit, None)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The library never prints. Enable the `rfleet::git` log target at debug level to see
//! every git command it runs.

mod config;
mod discover;
mod error;
mod git;
mod mirror;
mod mirror_status;
mod pr;
mod status;
mod teardown;
mod template;
mod workspace;

pub use config::{MirrorRepo, RepoKind, WorkspaceRepo};
pub use error::{Error, Result};
pub use mirror::{AddRepo, Init, Mirror, MirrorRepoState, ScanReport};
pub use mirror_status::{origin_short, MirrorStatus};
pub use pr::{Level, Note};
pub use status::Status;
pub use teardown::{Force, Losses, Remote, RemoveWorkspace, RepoState, Reset, ResetReport};
pub use template::Template;
pub use workspace::{Added, GitReport, GitRun, Mode, Resume, Workspace};
