//! A mirror clone's status against `origin/{default}`. Pure, so the rules are table-tested.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorStatus {
    UpToDate,
    BehindOrigin,
    /// Has commits `origin/{default}` doesn't have (even if it is also behind).
    AheadOfOrigin,
    /// Uncommitted or untracked changes.
    LocalDirty,
    /// `git fetch` failed, so the status is unknown.
    FetchFailed,
}

impl MirrorStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MirrorStatus::UpToDate => "up-to-date",
            MirrorStatus::BehindOrigin => "behind-origin",
            MirrorStatus::AheadOfOrigin => "ahead-of-origin",
            MirrorStatus::LocalDirty => "local-dirty",
            MirrorStatus::FetchFailed => "fetch-failed",
        }
    }
}

impl fmt::Display for MirrorStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// First match wins: dirty, ahead, behind, up to date.
pub(crate) fn classify_mirror(dirty: bool, ahead: u32, behind: u32) -> MirrorStatus {
    if dirty {
        MirrorStatus::LocalDirty
    } else if ahead > 0 {
        MirrorStatus::AheadOfOrigin
    } else if behind > 0 {
        MirrorStatus::BehindOrigin
    } else {
        MirrorStatus::UpToDate
    }
}

/// `owner/name` for a GitHub https or ssh URL; any other URL unchanged.
pub fn origin_short(url: &str) -> &str {
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|p| url.strip_prefix(p));
    match path {
        Some(p) => {
            let p = p.trim_end_matches('/');
            p.strip_suffix(".git").unwrap_or(p)
        }
        None => url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MirrorStatus::*;

    #[test]
    fn classify_first_match_wins() {
        for (dirty, ahead, behind, want) in [
            (false, 0, 0, UpToDate),
            (false, 0, 2, BehindOrigin),
            (false, 1, 0, AheadOfOrigin),
            (false, 1, 3, AheadOfOrigin),
            (true, 1, 3, LocalDirty),
            (true, 0, 0, LocalDirty),
        ] {
            assert_eq!(classify_mirror(dirty, ahead, behind), want);
        }
    }

    #[test]
    fn origin_short_shortens_github_only() {
        for (url, want) in [
            ("https://github.com/acme/api.git", "acme/api"),
            ("https://github.com/acme/api", "acme/api"),
            ("git@github.com:acme/api.git", "acme/api"),
            ("ssh://git@github.com/acme/api.git", "acme/api"),
            ("file:///tmp/api.git", "file:///tmp/api.git"),
            ("git@gitlab.com:acme/api.git", "git@gitlab.com:acme/api.git"),
        ] {
            assert_eq!(origin_short(url), want);
        }
    }
}
