use std::process::{Command, Output};

fn rfleet(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rfleet"))
        .args(args)
        .output()
        .expect("run rfleet")
}

#[test]
fn version_prints_crate_version() {
    let out = rfleet(&["--version"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn completion_zsh_prints_script_with_every_workspace_subcommand() {
    let out = rfleet(&["completion", "zsh"]);
    assert!(out.status.success());
    let script = String::from_utf8_lossy(&out.stdout);
    assert!(script.starts_with("#compdef rfleet"));
    for sub in [
        "init",
        "add-repo",
        "edit",
        "apply-template",
        "status-repo",
        "ls",
        "rm-repo",
        "reset-repo",
        "reset",
        "rm",
        "git",
        "print",
        "mirror-path",
        "workspace-base-path",
        "workspace-name",
        "workspace-path",
        "set-display-name",
        "get-display-name",
        "get-ws-template",
    ] {
        assert!(script.contains(&format!("'{sub}:")), "missing {sub}");
    }
    assert!(script.contains("--ws-template=[Create it from this mirror repo"));
    assert!(script.contains("--clear[Remove the display name"));
    assert_eq!(
        script
            .matches("--skip-remote-delete[Delete the branch locally")
            .count(),
        4,
        "reset-repo, reset, rm-repo, rm"
    );
    assert!(script.contains("--resume-remote-branch[Start from origin"));
    // --workspace on print workspace-name and workspace-path
    assert_eq!(
        script.matches("'--workspace=[Print this workspace").count(),
        2
    );
}

#[test]
fn unknown_subcommand_prints_usage_and_fails() {
    let out = rfleet(&["frobnicate"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Usage"));
}

#[test]
fn unknown_flag_fails() {
    let out = rfleet(&["template", "ls", "--nope"]);
    assert!(!out.status.success());
}
