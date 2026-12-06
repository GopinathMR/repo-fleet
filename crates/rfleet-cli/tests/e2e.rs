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

/// Bare `{root}/{name}.git` with one commit on `main`; returns its file:// URL.
fn remote(root: &Path, name: &str) -> String {
    let bare = root.join(format!("{name}.git"));
    let seed = root.join(format!("seed-{name}"));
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
    format!("file://{}", bare.display())
}

/// Run rfleet in `cwd`, with `$PWD` set the way a shell would (logical path).
fn rfleet(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(args)
        .current_dir(cwd)
        .env("PWD", cwd)
        .env_remove("RFLEET_MIRROR_DIR") // a developer's shell (direnv) may set it
        .output()
        .unwrap()
}

/// `rfleet` with `$RFLEET_MIRROR_DIR` set (an empty value counts as unset).
fn rfleet_env(cwd: &Path, mirror_dir: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(args)
        .current_dir(cwd)
        .env("PWD", cwd)
        .env("RFLEET_MIRROR_DIR", mirror_dir)
        .output()
        .unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn mirror_dir_env_from_outside() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    let away = root.join("away");
    fs::create_dir_all(&away).unwrap();
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());

    // Relative to the cwd.
    let ls = rfleet_env(&away, "../mirror", &["mirror", "ls"]);
    assert!(ls.status.success(), "{}", stderr(&ls));
    let init = rfleet_env(&away, mirror.to_str().unwrap(), &["workspace", "init", "w"]);
    assert_eq!(
        stdout(&init),
        root.join("dev-sandbox/workspaces/w").display().to_string()
    );

    for unset in [
        rfleet(&away, &["mirror", "ls"]),
        rfleet_env(&away, "", &["mirror", "ls"]),
    ] {
        assert_eq!(unset.status.code(), Some(1));
        assert!(stderr(&unset).contains("or any parent, and $RFLEET_MIRROR_DIR is not set"));
    }
    let bad = rfleet_env(&away, away.to_str().unwrap(), &["template", "ls"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains(&format!(
        "$RFLEET_MIRROR_DIR is {}, which has no .rfleet/manifest.toml",
        away.display()
    )));
}

#[test]
fn workspace_flag_picks_a_workspace_by_name() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = remote(root, "api");
    let mirror = root.join("mirror");
    let m = mirror.to_str().unwrap();
    let away = root.join("away");
    fs::create_dir_all(&away).unwrap();
    assert!(rfleet(root, &["mirror", "init", m]).status.success());
    assert!(rfleet(&mirror, &["mirror", "add-repo", &url])
        .status
        .success());
    for name in ["one", "two"] {
        assert!(rfleet(&mirror, &["workspace", "init", name])
            .status
            .success());
    }
    let two = root.join("dev-sandbox/workspaces/two");

    let add = rfleet_env(
        &away,
        m,
        &["workspace", "--workspace=one", "add-repo", "api"],
    );
    assert!(add.status.success(), "{}", stderr(&add));
    let edit = rfleet_env(
        &away,
        m,
        &["workspace", "--workspace", "one", "edit", "api"],
    );
    assert!(
        stderr(&edit).contains("api: worktree on branch one"),
        "{}",
        stderr(&edit)
    );
    // The flag wins over the workspace the cwd is in; the mirror comes from that workspace.
    let ls = rfleet(&two, &["workspace", "--workspace=one", "ls"]);
    assert_eq!(stdout(&ls), "api  worktree");
    assert_eq!(stdout(&rfleet(&two, &["workspace", "ls"])), "");

    let none = rfleet(&away, &["workspace", "ls"]);
    assert_eq!(none.status.code(), Some(1));
    assert!(stderr(&none).contains("or any parent; pass --workspace <name> to pick one"));
    let unknown = rfleet_env(&away, m, &["workspace", "--workspace=nope", "ls"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(stderr(&unknown).contains("workspace nope not found"));
    let no_mirror = rfleet(&away, &["workspace", "--workspace=one", "ls"]);
    assert!(stderr(&no_mirror).contains("$RFLEET_MIRROR_DIR is not set"));
    let misuse = rfleet(&mirror, &["workspace", "--workspace=one", "init", "three"]);
    assert_eq!(misuse.status.code(), Some(2));
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim_end().to_string()
}

#[test]
fn full_flow() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = remote(root, "api");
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
    // --repo narrows mirror git to one clone; it means nothing to other subcommands.
    let one = rfleet(&mirror, &["mirror", "--repo=api", "git", "status", "-s"]);
    assert!(one.status.success());
    assert!(String::from_utf8_lossy(&one.stderr).contains("== api =="));
    let ghost = rfleet(&mirror, &["mirror", "--repo", "ghost", "git", "status"]);
    assert_eq!(ghost.status.code(), Some(1));
    let misuse = rfleet(&mirror, &["mirror", "--repo=api", "ls"]);
    assert_eq!(misuse.status.code(), Some(2));

    let ls = rfleet(&mirror, &["mirror", "ls", "-l"]);
    assert_eq!(stdout(&ls), format!("api  {url}  up-to-date"));

    let init = rfleet(&mirror, &["workspace", "init", "feat"]);
    let ws = Path::new(&stdout(&init)).to_path_buf();
    assert_eq!(ws, root.join("dev-sandbox/workspaces/feat"));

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

    // --worktree-name needs --edit; add-repo --edit on a symlink points at `edit`.
    let bad = rfleet(
        &ws,
        &["workspace", "add-repo", "api", "--worktree-name", "x"],
    );
    assert_eq!(bad.status.code(), Some(2));
    let again = rfleet(&ws, &["workspace", "add-repo", "api", "--edit"]);
    assert!(String::from_utf8_lossy(&again.stderr).contains("use `rfleet workspace edit api`"));

    let edit = rfleet(
        &ws,
        &["workspace", "edit", "api", "--worktree-name", "feat-api"],
    );
    assert!(edit.status.success());
    assert!(String::from_utf8_lossy(&edit.stderr).contains("api: worktree on branch feat-api"));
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

#[test]
fn template_repo_flow() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    for name in ["ws-root", "api"] {
        let url = remote(root, name);
        assert!(rfleet(&mirror, &["mirror", "add-repo", &url])
            .status
            .success());
    }
    let unknown = rfleet(&mirror, &["mirror", "set-ws-template", "nope"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(rfleet(&mirror, &["mirror", "set-ws-template", "ws-root"])
        .status
        .success());

    let ws = Path::new(&stdout(&rfleet(&mirror, &["workspace", "init", "feat"]))).to_path_buf();
    assert!(rfleet(&ws, &["workspace", "add-repo", "api"])
        .status
        .success());
    assert_eq!(
        stdout(&rfleet(&ws, &["workspace", "ls"])),
        "ws-root  root\napi      symlink"
    );
    let refused = rfleet(&ws, &["workspace", "rm-repo", "ws-root"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("use `rfleet workspace rm`"));

    assert!(rfleet(&ws, &["workspace", "rm"]).status.success());
    assert!(!ws.exists());
}

/// Run `rfleet hook pre-tool-use` with an Edit event for `file`; returns (exit code, stdout).
fn hook(file: &Path) -> (Option<i32>, String) {
    let event = format!(
        r#"{{"hook_event_name":"PreToolUse","cwd":"/","tool_name":"Edit","tool_input":{{"file_path":{:?}}}}}"#,
        file.to_str().unwrap()
    );
    run_hook("pre-tool-use", &event)
}

/// Run `rfleet hook {name}` with `event` on stdin; returns (exit code, stdout).
fn run_hook(name: &str, event: &str) -> (Option<i32>, String) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(["hook", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code(), stdout(&out))
}

#[test]
fn hook_denies_edits_in_symlinked_repos_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    let (api, web) = (remote(root, "api"), remote(root, "web"));
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    for url in [&api, &web] {
        assert!(rfleet(&mirror, &["mirror", "add-repo", url])
            .status
            .success());
    }
    let ws = Path::new(&stdout(&rfleet(&mirror, &["workspace", "init", "feat"]))).to_path_buf();
    assert!(rfleet(&ws, &["workspace", "add-repo", "api"])
        .status
        .success());
    assert!(rfleet(&ws, &["workspace", "add-repo", "web", "--edit"])
        .status
        .success());

    let (code, out) = hook(&ws.join("api/src/lib.rs"));
    assert_eq!(code, Some(0));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "deny");
    let reason = v["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("rfleet workspace edit api --worktree-name <name>"));

    // Worktree repo, mirror clone path (not managed) and a plain dir: allowed, silently.
    for file in [
        ws.join("web/README.md"),
        mirror.join("api/README.md"),
        root.join("elsewhere/x.rs"),
    ] {
        assert_eq!(hook(&file), (Some(0), String::new()), "{}", file.display());
    }

    // SessionStart inside the workspace names the repos and the skill; outside, silence.
    let start = |cwd: &Path| {
        let event = format!(
            r#"{{"hook_event_name":"SessionStart","cwd":{:?}}}"#,
            cwd.to_str().unwrap()
        );
        run_hook("session-start", &event)
    };
    let (code, out) = start(&ws.join("web"));
    assert_eq!(code, Some(0));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
    let ctx = v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(
        ctx.contains("api (symlink), web (worktree)") && ctx.contains("`rfleet` skill"),
        "{ctx}"
    );
    assert_eq!(start(root), (Some(0), String::new()));

    // After `edit`, the same file is allowed.
    assert!(rfleet(&ws, &["workspace", "edit", "api"]).status.success());
    assert_eq!(hook(&ws.join("api/src/lib.rs")), (Some(0), String::new()));
}

#[test]
fn mirror_workspaces_lists_from_anywhere() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    let m = mirror.to_str().unwrap();
    let away = root.join("away");
    fs::create_dir_all(&away).unwrap();
    assert!(rfleet(root, &["mirror", "init", m]).status.success());

    let empty = rfleet_env(&away, m, &["mirror", "workspaces"]);
    assert!(empty.status.success(), "{}", stderr(&empty));
    assert_eq!(stdout(&empty), "");

    for name in ["two", "one"] {
        assert!(rfleet(&mirror, &["workspace", "init", name])
            .status
            .success());
    }
    // Base dir (../dev-sandbox/workspaces) is outside the mirror.
    let base = root.join("dev-sandbox/workspaces");
    let ls = rfleet_env(&away, m, &["mirror", "workspaces"]);
    assert!(ls.status.success(), "{}", stderr(&ls));
    assert_eq!(
        stdout(&ls),
        format!(
            "one  {}\ntwo  {}",
            base.join("one").display(),
            base.join("two").display()
        )
    );
}

/// stdout as JSON; asserts it is exactly one line ending in a newline.
fn json_out(o: &Output) -> serde_json::Value {
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.ends_with('\n') && out.lines().count() == 1,
        "one JSON line: {out:?}"
    );
    serde_json::from_str(&out).unwrap()
}

fn json_err(o: &Output) -> serde_json::Value {
    assert!(o.stdout.is_empty(), "stdout: {}", stdout(o));
    serde_json::from_str(&stderr(o)).unwrap()
}

#[test]
fn json_for_read_only_commands() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = remote(root, "api");
    let mirror = root.join("mirror");
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    for args in [
        &["mirror", "add-repo", &url][..],
        &["template", "init", "t"],
        &["template", "add-repo", "t", "api"],
        &["workspace", "init", "w"],
    ] {
        assert!(rfleet(&mirror, args).status.success(), "{args:?}");
    }
    let ws = root.join("dev-sandbox/workspaces/w");
    assert!(rfleet(&ws, &["workspace", "add-repo", "api"])
        .status
        .success());

    let cases: Vec<(&Path, &[&str], serde_json::Value)> = vec![
        (
            &mirror,
            &["mirror", "ls", "--json"],
            json!([{"name": "api"}]),
        ),
        (
            &mirror,
            &["--json", "mirror", "workspaces"],
            json!([{"name": "w", "dir": ws, "display_name": "w"}]),
        ),
        (
            &mirror,
            &["template", "ls", "--json"],
            json!([{"name": "t"}]),
        ),
        (
            &mirror,
            &["template", "describe", "t", "--json"],
            json!({"name": "t", "repos": ["api"]}),
        ),
        (
            &ws,
            &["workspace", "ls", "--json"],
            json!([{"name": "api", "type": "symlink"}]),
        ),
        (
            &ws,
            &["workspace", "ls", "-l", "--json"],
            json!([{"name": "api", "type": "symlink", "status": "clean"}]),
        ),
        (
            &ws,
            &["workspace", "status-repo", "api", "--json"],
            json!({"repo": "api", "status": "clean"}),
        ),
    ];
    for (cwd, args, want) in cases {
        let o = rfleet(cwd, args);
        assert!(o.status.success(), "{args:?}: {}", stderr(&o));
        assert_eq!(json_out(&o), want, "{args:?}");
    }

    let ls = rfleet(&mirror, &["mirror", "ls", "-l", "--json"]);
    let ls = json_out(&ls);
    assert_eq!(ls[0]["status"], "up-to-date");
    assert!(ls[0].get("error").is_none());
}

#[test]
fn json_errors_go_to_stderr() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());

    let unknown = rfleet(&mirror, &["workspace", "--workspace=nope", "ls", "--json"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert_eq!(json_err(&unknown)["error"], "workspace nope not found");

    let lost = rfleet(root, &["mirror", "ls", "--json"]);
    assert_eq!(lost.status.code(), Some(1));
    let msg = json_err(&lost)["error"].as_str().unwrap().to_string();
    assert!(msg.contains("$RFLEET_MIRROR_DIR is not set"), "{msg}");

    for args in [
        &["mirror", "ls", "--bogus", "--json"][..],
        &["mirror", "--repo=x", "ls", "--json"],
    ] {
        let o = rfleet(&mirror, args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(json_err(&o)["error"].is_string(), "{args:?}");
    }
    // Without --json, errors stay text.
    let text = rfleet(&mirror, &["workspace", "--workspace=nope", "ls"]);
    assert_eq!(stderr(&text).trim(), "rfleet: workspace nope not found");
}

#[test]
fn json_for_mutating_commands_and_refusals() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let api = remote(root, "api");
    let web = remote(root, "web");
    let mirror = root.join("mirror");
    let ws = root.join("dev-sandbox/workspaces/w");
    let ok = |cwd: &Path, args: &[&str]| {
        let o = rfleet(cwd, args);
        assert!(o.status.success(), "{args:?}: {}", stderr(&o));
        json_out(&o)
    };

    let init = ok(
        root,
        &["mirror", "init", mirror.to_str().unwrap(), "--json"],
    );
    assert_eq!(init["created"], true);
    assert_eq!(init["added"], json!([]));
    assert_eq!(
        ok(&mirror, &["mirror", "add-repo", &api, "--json"]),
        json!({"repo": api, "result": "cloned"})
    );
    ok(&mirror, &["mirror", "add-repo", &web, "--json"]);
    assert_eq!(
        ok(&mirror, &["template", "init", "t", "--json"]),
        json!({"name": "t", "created": true})
    );
    assert_eq!(
        ok(&mirror, &["template", "add-repo", "t", "web", "--json"]),
        json!({"template": "t", "repo": "web"})
    );
    assert_eq!(
        ok(&mirror, &["workspace", "init", "w", "--json"]),
        json!({"name": "w", "dir": ws, "created": true})
    );
    assert_eq!(
        ok(&ws, &["workspace", "add-repo", "api", "--json"]),
        json!({"repo": "api", "result": "linked"})
    );
    assert_eq!(
        ok(&ws, &["workspace", "edit", "api", "--json"]),
        json!({"repo": "api", "result": "worktree", "branch": "w"})
    );
    assert_eq!(
        ok(&ws, &["workspace", "apply-template", "t", "--json"]),
        json!([{"repo": "web", "result": "linked"}])
    );

    // Unfinished work in api: dry run, refusals and a partial reset.
    fs::write(ws.join("api/new.txt"), "x\n").unwrap();
    let blocked = json!({
        "name": "api", "status": "local-dirty", "uncommitted": ["?? new.txt"], "unmerged": []
    });
    let dry = rfleet(&ws, &["workspace", "rm-repo", "api", "--dry-run", "--json"]);
    assert_eq!(dry.status.code(), Some(1));
    assert_eq!(
        json_out(&dry),
        json!({"repo": "api", "status": "local-dirty", "removable": false})
    );
    for args in [
        &["workspace", "rm-repo", "api", "--json"][..],
        &["workspace", "reset-repo", "api", "--json"],
        &["workspace", "rm", "--json"],
    ] {
        let o = rfleet(&ws, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        let err = json_err(&o);
        assert!(
            err["error"].as_str().unwrap().contains("--force"),
            "{args:?}"
        );
        assert_eq!(err["repos"], json!([blocked]), "{args:?}");
    }
    let reset = rfleet(&ws, &["workspace", "reset", "--json"]);
    assert_eq!(reset.status.code(), Some(1));
    assert_eq!(json_out(&reset), json!({"reset": [], "skipped": [blocked]}));

    let rm = ok(&ws, &["workspace", "rm", "--force", "--json"]);
    assert_eq!(rm["removed"], true);
    assert_eq!(rm["kept_branches"], json!([]));
}

#[test]
fn json_git_captures_per_repo_and_rejects_completion() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    for name in ["api", "web"] {
        let url = remote(root, name);
        assert!(rfleet(&mirror, &["mirror", "add-repo", &url])
            .status
            .success());
    }

    let ok = rfleet(
        &mirror,
        &[
            "mirror",
            "git",
            "--json",
            "rev-parse",
            "--abbrev-ref",
            "HEAD",
        ],
    );
    assert!(ok.status.success(), "{}", stderr(&ok));
    assert!(!stderr(&ok).contains("=="), "no banners: {}", stderr(&ok));
    let runs = json_out(&ok);
    assert_eq!(
        runs,
        serde_json::json!([
            {"repo": "api", "exit_code": 0, "stdout": "main\n", "stderr": ""},
            {"repo": "web", "exit_code": 0, "stdout": "main\n", "stderr": ""},
        ])
    );

    let bad = rfleet(&mirror, &["mirror", "git", "--json", "no-such-command"]);
    assert_eq!(bad.status.code(), Some(1));
    let runs = json_out(&bad);
    assert_eq!(runs.as_array().unwrap().len(), 2, "full array on failure");
    assert!(runs[0]["exit_code"] != 0);

    for args in [
        &["completion", "zsh", "--json"][..],
        &["hook", "session-start", "--json"],
    ] {
        let o = rfleet(&mirror, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        let msg = json_err(&o)["error"].as_str().unwrap().to_string();
        assert!(
            msg.starts_with("--json is not supported by rfleet "),
            "{msg}"
        );
    }
}

#[test]
fn print_paths_and_names() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = remote(root, "api");
    let mirror = root.join("mirror");
    let m = mirror.to_str().unwrap();
    let away = root.join("away");
    fs::create_dir_all(&away).unwrap();
    assert!(rfleet(root, &["mirror", "init", m]).status.success());
    assert!(rfleet(&mirror, &["mirror", "add-repo", &url])
        .status
        .success());
    let base = root.join("dev-sandbox/workspaces");
    let ws = base.join("w");
    let base_s = base.display().to_string();
    let ws_s = ws.display().to_string();

    // Base path prints before the base dir exists.
    let early = rfleet(&mirror, &["print", "workspace-base-path"]);
    assert_eq!(stdout(&early), base_s, "{}", stderr(&early));

    assert!(rfleet(&mirror, &["workspace", "init", "w"])
        .status
        .success());
    assert!(rfleet(&ws, &["workspace", "add-repo", "api"])
        .status
        .success());
    let in_link = ws.join("api"); // symlinked repo: $PWD keeps the workspace path

    for cwd in [&mirror, &ws, &in_link] {
        assert_eq!(stdout(&rfleet(cwd, &["print", "mirror-path"])), m);
        assert_eq!(
            stdout(&rfleet(cwd, &["print", "workspace-base-path"])),
            base_s
        );
    }
    assert_eq!(stdout(&rfleet_env(&away, m, &["print", "mirror-path"])), m);
    for cwd in [&ws, &in_link] {
        assert_eq!(stdout(&rfleet(cwd, &["print", "workspace-name"])), "w");
        assert_eq!(stdout(&rfleet(cwd, &["print", "workspace-path"])), ws_s);
    }
    let named = rfleet_env(&away, m, &["print", "workspace-path", "--workspace", "w"]);
    assert_eq!(stdout(&named), ws_s, "{}", stderr(&named));
    let named = rfleet_env(&away, m, &["print", "workspace-name", "--workspace=w"]);
    assert_eq!(stdout(&named), "w");

    let cases: [(&[&str], serde_json::Value); 4] = [
        (
            &["print", "mirror-path", "--json"],
            json!({"mirror-path": m}),
        ),
        (
            &["--json", "print", "workspace-base-path"],
            json!({"workspace-base-path": base_s}),
        ),
        (
            &["print", "workspace-name", "--json"],
            json!({"workspace-name": "w"}),
        ),
        (
            &["print", "workspace-path", "--json"],
            json!({"workspace-path": ws_s}),
        ),
    ];
    for (args, want) in cases {
        let o = rfleet(&ws, args);
        assert!(o.status.success(), "{args:?}: {}", stderr(&o));
        assert_eq!(json_out(&o), want, "{args:?}");
    }

    // Failures: text and JSON, empty stdout, exit 1.
    let fails: [(&[&str], bool, &str); 4] = [
        (
            &["print", "mirror-path"],
            false,
            "$RFLEET_MIRROR_DIR is not set",
        ),
        (
            &["print", "workspace-base-path"],
            false,
            "$RFLEET_MIRROR_DIR is not set",
        ),
        (
            &["print", "workspace-name"],
            false,
            "pass --workspace <name> to pick one",
        ),
        (
            &["print", "workspace-path", "--workspace=nope"],
            true,
            "workspace nope not found",
        ),
    ];
    for (args, env, msg) in fails {
        let run = |extra: &[&str]| {
            let all: Vec<&str> = args.iter().chain(extra).copied().collect();
            if env {
                rfleet_env(&away, m, &all)
            } else {
                rfleet(&away, &all)
            }
        };
        let text = run(&[]);
        assert_eq!(text.status.code(), Some(1), "{args:?}");
        assert!(text.stdout.is_empty(), "{args:?}");
        assert!(stderr(&text).contains(msg), "{args:?}: {}", stderr(&text));
        let j = run(&["--json"]);
        assert_eq!(j.status.code(), Some(1), "{args:?}");
        let e = json_err(&j)["error"].as_str().unwrap().to_string();
        assert!(e.contains(msg), "{args:?}: {e}");
    }
}

#[test]
fn workspace_display_name() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    let m = mirror.to_str().unwrap();
    let away = root.join("away");
    fs::create_dir_all(&away).unwrap();
    assert!(rfleet(root, &["mirror", "init", m]).status.success());
    for name in ["one", "two"] {
        assert!(rfleet(&mirror, &["workspace", "init", name])
            .status
            .success());
    }
    let one = root.join("dev-sandbox/workspaces/one");
    let two = root.join("dev-sandbox/workspaces/two");
    let toml = one.join(".rfleet/workspace.toml");
    let before = fs::read_to_string(&toml).unwrap();
    let get = |cwd: &Path| stdout(&rfleet(cwd, &["workspace", "get-display-name"]));

    // Unset → workspace name, in both modes.
    assert_eq!(get(&one), "one");
    let j = rfleet(&one, &["workspace", "get-display-name", "--json"]);
    assert_eq!(json_out(&j), json!({"workspace-display-name": "one"}));

    // Set trims, prints the result, replaces on re-run.
    let set = rfleet(&one, &["workspace", "set-display-name", "  Sol → rfleet "]);
    assert!(set.status.success(), "{}", stderr(&set));
    assert_eq!(stdout(&set), "Sol → rfleet");
    let set = rfleet(
        &one,
        &["--json", "workspace", "set-display-name", "Login fix"],
    );
    assert_eq!(
        json_out(&set),
        json!({"workspace-display-name": "Login fix"})
    );
    assert_eq!(get(&one), "Login fix");
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("display_name = \"Login fix\""));
    assert!(one.is_dir());

    // --workspace wins over the cwd, and works from outside any workspace.
    let other = rfleet(
        &one,
        &["workspace", "--workspace=two", "set-display-name", "Two"],
    );
    assert!(other.status.success(), "{}", stderr(&other));
    assert_eq!(get(&two), "Two");
    assert_eq!(get(&one), "Login fix");
    let named = rfleet_env(
        &away,
        m,
        &["workspace", "--workspace=one", "get-display-name"],
    );
    assert_eq!(stdout(&named), "Login fix");
    let listed = rfleet(&mirror, &["mirror", "workspaces", "--json"]);
    assert_eq!(
        json_out(&listed),
        json!([
            {"name": "one", "dir": one, "display_name": "Login fix"},
            {"name": "two", "dir": two, "display_name": "Two"},
        ])
    );

    // Bad input is a usage error and leaves the file alone.
    let with_name = fs::read_to_string(&toml).unwrap();
    for args in [
        &["workspace", "set-display-name", "   "][..],
        &["workspace", "set-display-name"],
        &["workspace", "set-display-name", "x", "--clear"],
    ] {
        let bad = rfleet(&one, args);
        assert_eq!(bad.status.code(), Some(2), "{args:?}");
        assert_eq!(fs::read_to_string(&toml).unwrap(), with_name);
    }
    let bad = rfleet(&one, &["--json", "workspace", "set-display-name", ""]);
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(
        json_err(&bad),
        json!({"error": "display name can't be empty"})
    );

    // --clear falls back to the workspace name; clearing again is a no-op.
    for _ in 0..2 {
        let clear = rfleet(&one, &["workspace", "set-display-name", "--clear"]);
        assert!(clear.status.success(), "{}", stderr(&clear));
        assert_eq!(stdout(&clear), "one");
        assert_eq!(fs::read_to_string(&toml).unwrap(), before);
    }

    // No workspace → the usual error.
    let none = rfleet(&away, &["workspace", "get-display-name"]);
    assert_eq!(none.status.code(), Some(1));
    assert!(stderr(&none).contains("pass --workspace <name> to pick one"));
}

#[test]
fn workspace_init_with_ws_template() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mirror = root.join("mirror");
    assert!(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()])
        .status
        .success());
    for name in ["ws-root", "other"] {
        let url = remote(root, name);
        assert!(rfleet(&mirror, &["mirror", "add-repo", &url])
            .status
            .success());
    }

    // No template set: get-ws-template is empty, and init without the flag is plain.
    let get = rfleet(&mirror, &["mirror", "get-ws-template"]);
    assert!(get.status.success());
    assert_eq!(stdout(&get), "");
    assert!(stderr(&get).contains("no workspace template repo set"));
    assert_eq!(
        json_out(&rfleet(&mirror, &["--json", "mirror", "get-ws-template"])),
        serde_json::json!({ "ws-template": null })
    );
    let plain = Path::new(&stdout(&rfleet(&mirror, &["workspace", "init", "plain"]))).to_path_buf();
    assert_eq!(stdout(&rfleet(&plain, &["workspace", "ls"])), "");

    assert!(rfleet(&mirror, &["mirror", "set-ws-template", "ws-root"])
        .status
        .success());
    assert_eq!(
        stdout(&rfleet(&mirror, &["mirror", "get-ws-template"])),
        "ws-root"
    );
    assert_eq!(
        json_out(&rfleet(&mirror, &["--json", "mirror", "get-ws-template"])),
        serde_json::json!({ "ws-template": "ws-root" })
    );

    let ws = rfleet(
        &mirror,
        &["workspace", "init", "--ws-template=other", "feat"],
    );
    assert!(ws.status.success(), "{}", stderr(&ws));
    let ws = Path::new(&stdout(&ws)).to_path_buf();
    assert_eq!(stdout(&rfleet(&ws, &["workspace", "ls"])), "other  root");
    // The override didn't change the mirror's setting.
    assert_eq!(
        stdout(&rfleet(&mirror, &["mirror", "get-ws-template"])),
        "ws-root"
    );

    let unknown = rfleet(
        &mirror,
        &["--json", "workspace", "init", "--ws-template", "nope", "x"],
    );
    assert_eq!(unknown.status.code(), Some(1));
    assert!(json_err(&unknown)["error"]
        .as_str()
        .unwrap()
        .contains("nope"));
    assert!(!ws.parent().unwrap().join("x").exists());
}

/// rfleet with `$HOME` (and optionally `$RFLEET_MIRROR_DIR`) set, other vars passed through.
fn rfleet_home(cwd: &Path, home: &Path, mirror_dir: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rfleet"));
    cmd.args(args)
        .current_dir(cwd)
        .env("PWD", cwd)
        .env("HOME", home)
        .env("RFLEET_EMPTY", "")
        .env_remove("RFLEET_MIRROR_DIR");
    if let Some(m) = mirror_dir {
        cmd.env("RFLEET_MIRROR_DIR", m);
    }
    cmd.output().unwrap()
}

#[test]
fn env_vars_and_tilde_expand_in_mirror_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let mirror = home.join("mirror");
    let m = mirror.to_str().unwrap();
    let away = home.join("away");
    fs::create_dir_all(&away).unwrap();
    let run = |cwd: &Path, args: &[&str]| rfleet_home(cwd, home, None, args);
    assert!(run(home, &["mirror", "init", m]).status.success());

    // workspace_base_dir with $HOME; a rewrite of the manifest keeps the raw text.
    let manifest = mirror.join(".rfleet/manifest.toml");
    fs::write(&manifest, "[manifest]\nworkspace_base_dir = \"$HOME/ws\"\n").unwrap();
    let url = remote(home, "api");
    assert!(run(&mirror, &["mirror", "add-repo", &url]).status.success());
    assert!(fs::read_to_string(&manifest)
        .unwrap()
        .contains("workspace_base_dir = \"$HOME/ws\""));
    let init = run(&mirror, &["workspace", "init", "w"]);
    let ws = home.join("ws/w");
    assert_eq!(stdout(&init), ws.display().to_string(), "{}", stderr(&init));

    // manifest_dir with ~, $HOME, ${HOME}; set-display-name keeps the raw text.
    let ws_toml = ws.join(".rfleet/workspace.toml");
    for raw in ["~/mirror", "$HOME/mirror", "${HOME}/mirror"] {
        fs::write(
            &ws_toml,
            format!("[workspace]\nname = \"w\"\nmanifest_dir = \"{raw}\"\n"),
        )
        .unwrap();
        let p = run(&ws, &["print", "mirror-path"]);
        assert_eq!(stdout(&p), m, "{raw}: {}", stderr(&p));
        assert!(run(&ws, &["workspace", "set-display-name", "x"])
            .status
            .success());
        assert!(fs::read_to_string(&ws_toml)
            .unwrap()
            .contains(&format!("manifest_dir = \"{raw}\"")));
    }

    // Quoted ~ and $HOME in RFLEET_MIRROR_DIR.
    for raw in ["~/mirror", "$HOME/mirror"] {
        let p = rfleet_home(&away, home, Some(raw), &["print", "mirror-path"]);
        assert_eq!(stdout(&p), m, "{raw}: {}", stderr(&p));
    }

    // Unset variables fail and name where they came from; empty ones expand to "".
    let p = rfleet_home(&away, home, Some("$NOPE_RFLEET/m"), &["mirror", "ls"]);
    assert_eq!(p.status.code(), Some(1));
    assert!(stderr(&p).contains("$NOPE_RFLEET is not set (in $RFLEET_MIRROR_DIR)"));
    let p = rfleet_home(
        &away,
        home,
        Some(&format!("{m}$RFLEET_EMPTY")),
        &["mirror", "ls"],
    );
    assert!(p.status.success(), "{}", stderr(&p));

    fs::write(
        &ws_toml,
        "[workspace]\nname = \"w\"\nmanifest_dir = \"$NOPE_RFLEET/m\"\n",
    )
    .unwrap();
    let p = run(&ws, &["workspace", "ls"]);
    assert_eq!(p.status.code(), Some(1));
    assert!(stderr(&p).contains(&format!(
        "$NOPE_RFLEET is not set (in {})",
        ws_toml.display()
    )));

    fs::write(
        &manifest,
        "[manifest]\nworkspace_base_dir = \"$NOPE_RFLEET/ws\"\n",
    )
    .unwrap();
    let p = run(&mirror, &["mirror", "ls"]);
    assert_eq!(p.status.code(), Some(1));
    assert!(stderr(&p).contains(&format!(
        "$NOPE_RFLEET is not set (in {})",
        manifest.display()
    )));
}

/// `rfleet` with a fake `gh` first on PATH.
fn rfleet_gh(cwd: &Path, gh_dir: &Path, args: &[&str]) -> Output {
    let path = format!("{}:{}", gh_dir.display(), std::env::var("PATH").unwrap());
    Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(args)
        .current_dir(cwd)
        .env("PWD", cwd)
        .env("PATH", path)
        .env_remove("RFLEET_MIRROR_DIR")
        .output()
        .unwrap()
}

/// A directory holding a `gh` script with `body`.
fn fake_gh_dir(root: &Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    let gh = dir.join("gh");
    fs::write(&gh, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

#[test]
fn skip_remote_delete_keeps_an_open_pr_branch_and_resumes_it() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let api = remote(root, "api");
    let mirror = root.join("mirror");
    let ws = root.join("dev-sandbox/workspaces/w");
    let ok = |o: Output| {
        assert!(o.status.success(), "{}", stderr(&o));
        o
    };
    ok(rfleet(root, &["mirror", "init", mirror.to_str().unwrap()]));
    ok(rfleet(&mirror, &["mirror", "add-repo", &api]));
    ok(rfleet(&mirror, &["workspace", "init", "w"]));
    ok(rfleet(&ws, &["workspace", "add-repo", "api", "--edit"]));
    fs::write(ws.join("api/f.txt"), "1\n").unwrap();
    git(&ws.join("api"), &["add", "."]);
    git(&ws.join("api"), &["commit", "-qm", "work"]);
    git(&ws.join("api"), &["push", "-q", "origin", "w"]);
    let pr_open = fake_gh_dir(
        root,
        "gh-open",
        "case \"$1\" in pr) echo 42 ;; repo) echo false ;; esac",
    );

    let dry = rfleet(
        &ws,
        &[
            "workspace",
            "rm-repo",
            "api",
            "--dry-run",
            "--skip-remote-delete",
            "--json",
        ],
    );
    assert_eq!(dry.status.code(), Some(0));
    assert_eq!(json_out(&dry)["removable"], true);

    let o = ok(rfleet_gh(
        &ws,
        &pr_open,
        &[
            "workspace",
            "reset-repo",
            "api",
            "--skip-remote-delete",
            "--json",
        ],
    ));
    let msg =
        "make sure the PR #42 is merged and delete the branch w during merge or later manually";
    assert_eq!(
        json_out(&o),
        json!({"repo": "api", "result": "remote-branch-kept", "branch": "w",
               "notes": [{"repo": "api", "level": "warning", "message": msg, "pr": 42}]})
    );
    let err = stderr(&o);
    assert!(
        err.contains("api: back to symlink (branch w kept on origin)"),
        "{err}"
    );
    assert!(err.contains(&format!("warning: {msg}")), "{err}");

    // Plain edit refuses the branch on origin; --resume-remote-branch picks it up.
    let o = rfleet(&ws, &["workspace", "edit", "api"]);
    assert!(!o.status.success());
    assert!(
        stderr(&o).contains("already exists on origin"),
        "{}",
        stderr(&o)
    );
    let o = ok(rfleet(
        &ws,
        &[
            "workspace",
            "edit",
            "api",
            "--resume-remote-branch",
            "--json",
        ],
    ));
    assert_eq!(
        json_out(&o),
        json!({"repo": "api", "result": "worktree", "branch": "w"})
    );
    assert!(ws.join("api/f.txt").exists());

    // gh failing: the reset still happens, with a warning.
    let gh_fails = fake_gh_dir(root, "gh-fail", "echo 'not logged in' >&2; exit 4");
    let o = ok(rfleet_gh(
        &ws,
        &gh_fails,
        &["workspace", "reset", "--skip-remote-delete", "--json"],
    ));
    let out = json_out(&o);
    assert_eq!(out["reset"][0]["result"], "remote-branch-kept");
    assert_eq!(
        out["reset"][0]["notes"][0]["message"],
        "couldn't check for a PR on w (not logged in); make sure it gets merged and the branch deleted"
    );
}
