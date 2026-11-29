//! Drives the real `rfleet` binary through a full mirror → workspace → teardown flow.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// Run rfleet in `cwd`, with `$PWD` set the way a shell would (logical path).
fn rfleet(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(args)
        .current_dir(cwd)
        .env("PWD", cwd)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim_end().to_string()
}

#[test]
fn full_flow() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let bare = root.join("api.git");
    let seed = root.join("seed");
    fs::create_dir_all(&seed).unwrap();
    git(
        root,
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    git(&seed, &["init", "-q", "-b", "main"]);
    fs::write(seed.join("README.md"), "hi\n").unwrap();
    git(&seed, &["add", "."]);
    git(&seed, &["commit", "-qm", "init"]);
    git(&seed, &["push", "-q", bare.to_str().unwrap(), "main"]);
    let url = format!("file://{}", bare.display());
    let mirror = root.join("mirror");

    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    let add = rfleet(&mirror, &["--verbose", "mirror", "add-repo", &url]);
    assert!(add.status.success());
    assert!(
        String::from_utf8_lossy(&add.stderr).contains("+ git -C"),
        "verbose echoes git"
    );

    let ls = rfleet(&mirror, &["--verbose", "mirror", "ls"]);
    assert_eq!(stdout(&ls), "api");
    assert!(ls.stderr.is_empty(), "plain mirror ls runs no git");
    let ls = rfleet(&mirror, &["mirror", "ls", "-l"]);
    assert_eq!(stdout(&ls), format!("api  {url}  up-to-date"));

    let init = rfleet(&mirror, &["workspace", "init", "feat"]);
    let ws = Path::new(&stdout(&init)).to_path_buf();
    assert_eq!(ws, mirror.join("sandbox/workspaces/feat"));

    assert!(rfleet(&ws, &["workspace", "add-repo", "api"])
        .status
        .success());
    // From inside the symlinked repo, $PWD keeps us in the workspace.
    let ls = rfleet(&ws.join("api"), &["workspace", "ls"]);
    assert!(
        ls.status.success(),
        "{}",
        String::from_utf8_lossy(&ls.stderr)
    );
    assert_eq!(stdout(&ls), "api  symlink");

    assert!(rfleet(&ws, &["workspace", "edit", "api"]).status.success());
    fs::write(ws.join("api/new.txt"), "x").unwrap();
    assert_eq!(
        stdout(&rfleet(&ws, &["workspace", "status-repo", "api"])),
        "local-dirty"
    );
    assert_eq!(
        stdout(&rfleet(&ws, &["workspace", "ls", "-l"])),
        "api  worktree  local-dirty"
    );

    let dry = rfleet(&ws, &["workspace", "rm-repo", "api", "--dry-run"]);
    assert_eq!(
        (dry.status.code(), stdout(&dry)),
        (Some(1), "local-dirty".into())
    );
    assert!(ws.join("api/new.txt").exists());

    let refuse = rfleet(&ws, &["workspace", "rm"]);
    assert_eq!(refuse.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refuse.stderr).contains("api (local-dirty)"));

    let forced = rfleet(&ws, &["workspace", "rm", "--force"]);
    assert!(forced.status.success());
    assert!(String::from_utf8_lossy(&forced.stderr).contains("uncommitted: ?? new.txt"));
    assert!(!ws.exists());

    let outside = rfleet(root, &["workspace", "ls"]);
    assert_eq!(outside.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&outside.stderr).contains("no .rfleet/workspace.toml"));
}
