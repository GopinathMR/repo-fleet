//! `rfleet hook pre-tool-use`: the Claude Code plugin's guard against editing the shared mirror
//! through a symlinked repo.

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use rfleet::Workspace;
use serde_json::{json, Value};

/// Prints a deny decision, or nothing to allow. Always exits 0: a guardrail that errors must
/// not get in the agent's way.
pub fn pre_tool_use() -> ExitCode {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_ok() {
        if let Some(decision) = decide(&input) {
            println!("{decision}");
        }
    }
    ExitCode::SUCCESS
}

/// The deny JSON for an Edit/Write/NotebookEdit event aimed at a symlinked repo, else `None`.
fn decide(input: &str) -> Option<Value> {
    let event: Value = serde_json::from_str(input).ok()?;
    let tool = &event["tool_input"];
    let file = tool["file_path"]
        .as_str()
        .or(tool["notebook_path"].as_str())?;
    // A relative path is relative to the session's cwd; join() keeps an absolute one as is.
    let path = Path::new(event["cwd"].as_str().unwrap_or("/")).join(file);
    // No .rfleet/workspace.toml above the file → not a managed repo → allow.
    let ws = Workspace::discover(&path).ok()?;
    let repo = ws.symlink_repo_for(&path)?;
    let reason = format!(
        "{repo} is a read-only symlink to the shared mirror clone; editing it would change every \
         workspace, on no branch. Run `rfleet workspace edit {repo} --worktree-name <name>` \
         first (see the rfleet skill for choosing <name>), then retry the edit."
    );
    Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::decide;

    #[test]
    fn malformed_or_pathless_events_are_allowed() {
        for input in ["", "not json", "{}", r#"{"tool_input":{"command":"ls"}}"#] {
            assert!(decide(input).is_none(), "{input}");
        }
    }

    #[test]
    fn paths_outside_any_workspace_are_allowed() {
        let input = r#"{"cwd":"/","tool_input":{"file_path":"/no/such/dir/x.rs"}}"#;
        assert!(decide(input).is_none());
    }
}
