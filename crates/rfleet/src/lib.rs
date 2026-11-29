//! Mirror git repos once, then build lightweight multi-repo workspaces from them.
//!
//! Resolve a handle once ([`Mirror::discover`], [`Workspace::discover`], ...) and call
//! operations on it. Operations never walk directories or reload config again.
//!
//! The library never prints. Enable the `rfleet::git` log target at debug level to see
//! every git command it runs.

#[allow(dead_code)] // used from the mirror slice on
mod error;
#[allow(dead_code)]
mod git;

pub use error::{Error, Result};
