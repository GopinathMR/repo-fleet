//! Test fixtures: local bare repos act as `origin`, so no network is needed.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

/// Run git with a fixed identity and no signing, so tests don't depend on user config.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=rfleet-test",
            "-c",
            "user.email=test@rfleet",
            "-c",
            "commit.gpgsign=false",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

pub fn commit_file(repo: &Path, file: &str, content: &str, msg: &str) {
    fs::write(repo.join(file), content).unwrap();
    git(repo, &["add", file]);
    git(repo, &["commit", "-qm", msg]);
}

pub struct Fixture {
    pub tmp: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Fixture {
            tmp: tempfile::tempdir().unwrap(),
        }
    }

    pub fn root(&self) -> &Path {
        self.tmp.path()
    }

    pub fn mirror_dir(&self) -> PathBuf {
        self.root().join("mirror")
    }

    /// Bare repo `remotes/{name}.git` with one commit on `main`; returns its file:// URL.
    /// A working clone stays at `seed/{name}` for pushing upstream changes later.
    pub fn remote(&self, name: &str) -> String {
        let bare = self.root().join("remotes").join(format!("{name}.git"));
        let seed = self.seed(name);
        fs::create_dir_all(&bare).unwrap();
        fs::create_dir_all(&seed).unwrap();
        git(&bare, &["init", "-q", "--bare", "-b", "main"]);
        git(&seed, &["init", "-q", "-b", "main"]);
        commit_file(&seed, "README.md", "a\nb\nc\n", "init");
        git(&seed, &["remote", "add", "origin", bare.to_str().unwrap()]);
        git(&seed, &["push", "-q", "origin", "main"]);
        format!("file://{}", bare.display())
    }

    pub fn seed(&self, name: &str) -> PathBuf {
        self.root().join("seed").join(name)
    }
}
