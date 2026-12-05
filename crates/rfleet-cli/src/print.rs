use std::fmt::Display;
use std::process::ExitCode;

use serde_json::json;

use crate::cli::PrintCmd;
use crate::{emit, mirror, workspace};

pub fn run(cmd: PrintCmd, json: bool) -> anyhow::Result<ExitCode> {
    match cmd {
        PrintCmd::MirrorPath => out(json, "mirror-path", mirror()?.dir().display()),
        PrintCmd::WorkspaceBasePath => out(
            json,
            "workspace-base-path",
            mirror()?.workspace_base_dir().display(),
        ),
        PrintCmd::WorkspaceName { workspace: name } => {
            out(json, "workspace-name", workspace(name)?.name())
        }
        PrintCmd::WorkspacePath { workspace: name } => {
            out(json, "workspace-path", workspace(name)?.dir().display())
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The value on its own line, or `{"<key>": value}` with `--json`.
fn out(json: bool, key: &str, value: impl Display) {
    if json {
        emit(json!({ key: value.to_string() }));
    } else {
        println!("{value}");
    }
}
