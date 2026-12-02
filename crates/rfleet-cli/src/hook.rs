//! `rfleet hook …`: the Claude Code plugin's hooks. `pre-tool-use` guards against editing the
//! shared mirror through a symlinked repo; `session-start` tells the agent it is in a workspace.

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use rfleet::Workspace;
use serde_json::{json, Value};

/// Feed the event on stdin to `hook` and print its JSON, if any. Always exits 0: a hook that
/// errors must not get in the agent's way.
pub fn run(hook: fn(&str) -> Option<Value>) -> ExitCode {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_ok() {
        if let Some(out) = hook(&input) {
            println!("{out}");
        }
    }
    ExitCode::SUCCESS
}

/// The deny JSON for an Edit/Write/NotebookEdit event aimed at a symlinked repo, else `None`.
pub fn pre_tool_use(input: &str) -> Option<Value> {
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

/// Context for a session that starts inside an rfleet workspace, so the rfleet skill is used
/// before the first edit instead of after the PreToolUse hook blocks one. Outside → `None`.
pub fn session_start(input: &str) -> Option<Value> {
    let event: Value = serde_json::from_str(input).ok()?;
    let ws = Workspace::discover(event["cwd"].as_str()?).ok()?;
    let repos: Vec<String> = ws
        .repos()
        .iter()
        .map(|r| format!("{} ({})", r.name, r.kind.as_str()))
        .collect();
    let context = format!(
        "This session is in rfleet workspace `{name}` at {dir}. Repos managed here: {repos}. \
         Before creating or changing any file in one of these repos, load the `rfleet` skill and \
         follow it: a symlink repo is the read-only shared mirror clone and must first become a \
         worktree with `rfleet workspace edit <repo> --worktree-name <name>`. After opening or \
         merging a PR for one of them, follow the skill's merge cleanup. Folders and repos not in \
         this list are not managed by rfleet; edit them as usual.",
        name = ws.name(),
        dir = ws.dir().display(),
        repos = if repos.is_empty() {
            "none yet".into()
        } else {
            repos.join(", ")
        },
    );
    Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": context,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::pre_tool_use as decide;
    use super::session_start;

    #[test]
    fn session_start_is_silent_outside_a_workspace() {
        for input in ["", "{}", r#"{"cwd":"/no/such/dir"}"#] {
            assert!(session_start(input).is_none(), "{input}");
        }
    }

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
