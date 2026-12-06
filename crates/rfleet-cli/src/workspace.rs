use std::process::ExitCode;

use std::path::Path;

use rfleet::{
    Added, Force, Mirror, Mode, Note, Remote, RemoveWorkspace, RepoKind, RepoState, Reset, Resume,
    Workspace,
};

use serde_json::json;

use crate::cli::{WorkspaceArgs, WorkspaceCmd};
use crate::{emit, mirror, print_table, usage_error};

pub fn run(
    WorkspaceArgs { workspace, cmd }: WorkspaceArgs,
    json: bool,
) -> anyhow::Result<ExitCode> {
    if let WorkspaceCmd::Init { name, ws_template } = &cmd {
        if workspace.is_some() {
            usage_error(
                json,
                "--workspace can't be used with `rfleet workspace init`",
            );
        }
        let init = match ws_template {
            Some(template) => mirror()?.init_workspace_from(name, template)?,
            None => mirror()?.init_workspace(name)?,
        };
        let verb = if init.created() {
            "created"
        } else {
            "already exists:"
        };
        let created = init.created();
        let ws = init.into_inner();
        eprintln!("{verb} workspace {name}");
        if json {
            emit(json!({ "name": name, "dir": ws.dir(), "created": created }));
        } else {
            println!("{}", ws.dir().display());
        }
        return Ok(ExitCode::SUCCESS);
    }

    let mut ws = crate::workspace(workspace)?;
    match cmd {
        WorkspaceCmd::Init { .. } => unreachable!("handled above"),
        WorkspaceCmd::AddRepo {
            repo,
            edit,
            worktree_name,
        } => {
            let added = ws.add_repo(&repo, mode(edit), worktree_name.as_deref())?;
            let result = report(&ws, &repo, added);
            let linked = ws
                .repos()
                .iter()
                .any(|r| r.name == repo && r.kind == RepoKind::Symlink);
            if edit && added == Added::AlreadyPresent && linked {
                eprintln!("{repo}: is a symlink; use `rfleet workspace edit {repo}` to make it a worktree");
            }
            if json {
                emit(result);
            }
        }
        WorkspaceCmd::Edit {
            repo,
            worktree_name,
            resume_remote_branch,
        } => {
            let resume = if resume_remote_branch {
                Resume::Yes
            } else {
                Resume::No
            };
            let added = ws.edit(&repo, worktree_name.as_deref(), resume)?;
            let result = report(&ws, &repo, added);
            if json {
                emit(result);
            }
        }
        WorkspaceCmd::ApplyTemplate { template, edit } => {
            let t = ws.mirror().template(&template)?;
            let results: Vec<_> = ws
                .apply_template(&t, mode(edit))?
                .into_iter()
                .map(|(repo, added)| report(&ws, &repo, added))
                .collect();
            if json {
                emit(results.into());
            }
        }
        WorkspaceCmd::Git {
            include_links,
            args,
        } => {
            let r = ws.git(&args, include_links, json, |repo| {
                if !json {
                    eprintln!("== {repo} ==");
                }
            })?;
            if !r.skipped_links.is_empty() {
                eprintln!(
                    "skipped symlinked repos (use --include-links): {}",
                    r.skipped_links.join(", ")
                );
            }
            if json {
                emit(crate::git_runs_json(&r.runs));
            }
            if !r.failed.is_empty() {
                eprintln!("git failed in: {}", r.failed.join(", "));
                return Ok(ExitCode::FAILURE);
            }
        }
        WorkspaceCmd::StatusRepo { repo } => {
            let status = ws.repo_state(&repo)?.status;
            if json {
                emit(json!({ "repo": repo, "status": status.as_str() }));
            } else {
                println!("{status}");
            }
        }
        WorkspaceCmd::Ls { long } => {
            let mut rows: Vec<Vec<String>> = vec![];
            if long {
                for s in ws.repo_states()? {
                    rows.push(vec![
                        s.name,
                        s.kind.as_str().into(),
                        s.status.as_str().into(),
                    ]);
                }
            } else {
                for r in ws.repos() {
                    rows.push(vec![r.name.clone(), r.kind.as_str().into()]);
                }
            }
            if json {
                let keys = ["name", "type", "status"];
                let objects = rows.iter().map(|row| {
                    keys.iter()
                        .zip(row)
                        .map(|(k, v)| (k.to_string(), json!(v)))
                        .collect()
                });
                emit(objects.map(serde_json::Value::Object).collect());
            } else {
                print_table(&rows);
            }
        }
        WorkspaceCmd::RmRepo {
            repo,
            force,
            dry_run,
            skip_remote_delete,
        } => {
            let remote = remote_of(skip_remote_delete);
            let state = ws.repo_state(&repo)?;
            let removable = state.status.removable_with(remote);
            if dry_run {
                if json {
                    emit(
                        json!({ "repo": repo, "status": state.status.as_str(), "removable": removable }),
                    );
                } else {
                    println!("{}", state.status);
                }
                return Ok(exit(removable));
            }
            if force && !removable {
                warn_losses(&state);
            }
            ws.remove_repo(&state, force_of(force), remote)
                .map_err(|e| blocked(e, [&state]))?;
            note_kept(&state);
            eprintln!("removed {repo}");
            let notes = remote_notes(ws.mirror(), remote, [&state]);
            if json {
                let mut v = json!({ "repo": repo, "removed": true });
                if state.kept_branch {
                    v["kept_branch"] = state.branch.as_str().into();
                }
                add_notes(&mut v, &notes);
                emit(v);
            }
        }
        WorkspaceCmd::ResetRepo {
            repo,
            force,
            skip_remote_delete,
        } => {
            let remote = remote_of(skip_remote_delete);
            let state = ws.repo_state(&repo)?;
            if force && !state.status.resettable_with(remote) {
                warn_losses(&state);
            }
            let reset = ws
                .reset_repo(&state, force_of(force), remote)
                .map_err(|e| blocked(e, [&state]))?;
            if reset != Reset::Unchanged {
                eprintln!("{repo}: {}", reset_msg(&state.branch, reset));
            }
            let notes = reset_notes(ws.mirror(), &state, reset);
            if json {
                let mut v = reset_json(&state, reset);
                add_notes(&mut v, &notes);
                emit(v);
            }
        }
        WorkspaceCmd::Reset {
            force,
            skip_remote_delete,
        } => {
            let remote = remote_of(skip_remote_delete);
            let states = ws.repo_states()?;
            if force {
                states
                    .iter()
                    .filter(|s| s.kind == RepoKind::Worktree && !s.status.resettable_with(remote))
                    .for_each(warn_losses);
            }
            let report = ws.reset(&states, force_of(force), remote)?;
            let mut done = vec![];
            for state in states.iter().filter(|s| report.reset.contains(&s.name)) {
                let reset = if report.kept.contains(&state.name) {
                    Reset::BranchKept
                } else if report.remote_kept.contains(&state.name) {
                    Reset::RemoteBranchKept
                } else {
                    Reset::BranchDeleted
                };
                eprintln!("{}: {}", state.name, reset_msg(&state.branch, reset));
                let notes = reset_notes(ws.mirror(), state, reset);
                let mut v = reset_json(state, reset);
                add_notes(&mut v, &notes);
                done.push(v);
            }
            for (name, status) in &report.skipped {
                eprintln!("{name}: left as worktree ({status}); pass --force to reset");
            }
            if json {
                let skipped = states
                    .iter()
                    .filter(|s| report.skipped.iter().any(|(n, _)| *n == s.name))
                    .map(blocked_json);
                emit(json!({ "reset": done, "skipped": skipped.collect::<Vec<_>>() }));
            }
            return Ok(exit(report.skipped.is_empty()));
        }
        WorkspaceCmd::Rm {
            force,
            skip_remote_delete,
        } => {
            let remote = remote_of(skip_remote_delete);
            let states = ws.repo_states()?;
            if force {
                states
                    .iter()
                    .filter(|s| !s.status.removable_with(remote))
                    .for_each(warn_losses);
            }
            let kept: Vec<_> = states.iter().filter(|s| s.kept_branch).collect();
            let unremovable = states.iter().filter(|s| !s.status.removable_with(remote));
            let mirror = ws.mirror().clone();
            let removed = ws
                .remove(&states, force_of(force), remote)
                .map_err(|e| blocked(e, unremovable))?;
            let notes = remote_notes(&mirror, remote, &states);
            let mut v = json!({ "removed": true });
            match removed {
                RemoveWorkspace::Removed => eprintln!("removed workspace"),
                RemoveWorkspace::LeftoverFiles(dir) => {
                    eprintln!(
                        "removed all repos; kept {} because it holds other files",
                        dir.display()
                    );
                    v["leftover_dir"] = json!(dir);
                }
            }
            v["kept_branches"] = kept.iter().map(|s| s.name.as_str()).collect();
            kept.into_iter().for_each(note_kept);
            add_notes(&mut v, &notes);
            if json {
                emit(v);
            }
        }
        WorkspaceCmd::SetDisplayName { name, .. } => {
            let name = name.as_deref().map(str::trim);
            if name == Some("") {
                usage_error(json, "display name can't be empty");
            }
            ws.set_display_name(name)?;
            print_display_name(&ws, json);
        }
        WorkspaceCmd::GetDisplayName => print_display_name(&ws, json),
    }
    Ok(ExitCode::SUCCESS)
}

fn print_display_name(ws: &Workspace, json: bool) {
    if json {
        emit(json!({ "workspace-display-name": ws.display_name() }));
    } else {
        println!("{}", ws.display_name());
    }
}

/// A refusal over unfinished work, with the repos that caused it, so a JSON error can list
/// them. Displays exactly as the library error.
#[derive(Debug)]
pub(crate) struct Blocked {
    source: rfleet::Error,
    pub repos: Vec<RepoState>,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.source.fmt(f)
    }
}

impl std::error::Error for Blocked {}

/// Wrap guard refusals as [`Blocked`]; pass any other error through.
fn blocked<'a>(e: rfleet::Error, repos: impl IntoIterator<Item = &'a RepoState>) -> anyhow::Error {
    match e {
        rfleet::Error::Unmerged { .. } | rfleet::Error::Unremovable(_) => Blocked {
            source: e,
            repos: repos.into_iter().cloned().collect(),
        }
        .into(),
        e => e.into(),
    }
}

pub(crate) fn blocked_json(s: &RepoState) -> serde_json::Value {
    json!({
        "name": s.name,
        "status": s.status.as_str(),
        "uncommitted": s.losses.uncommitted,
        "unmerged": s.losses.unmerged_commits,
    })
}

fn reset_json(state: &RepoState, reset: Reset) -> serde_json::Value {
    let result = match reset {
        Reset::BranchDeleted => "branch-deleted",
        Reset::BranchKept => "branch-kept",
        Reset::RemoteBranchKept => "remote-branch-kept",
        Reset::Unchanged => "unchanged",
    };
    json!({ "repo": state.name, "result": result, "branch": state.branch })
}

fn reset_msg(branch: &str, reset: Reset) -> String {
    match reset {
        Reset::BranchKept => format!("back to symlink (branch {branch} kept)"),
        Reset::RemoteBranchKept => format!("back to symlink (branch {branch} kept on origin)"),
        _ => format!("back to symlink (merged branch {branch} deleted)"),
    }
}

/// After removing a symlink whose branch a forced reset kept.
fn note_kept(state: &RepoState) {
    if state.kept_branch {
        eprintln!(
            "{}: branch {} kept (unmerged work)",
            state.name, state.branch
        );
    }
}

fn exit(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn remote_of(skip_remote_delete: bool) -> Remote {
    if skip_remote_delete {
        Remote::Keep
    } else {
        Remote::Delete
    }
}

/// `gh` from PATH; the PR check degrades to a warning when it's missing.
const GH: &str = "gh";

/// Print and return the note for each worktree (or root) branch that teardown left on origin.
fn remote_notes<'a>(
    mirror: &Mirror,
    remote: Remote,
    states: impl IntoIterator<Item = &'a RepoState>,
) -> Vec<(String, Note)> {
    if remote == Remote::Delete {
        return vec![];
    }
    states
        .into_iter()
        .filter(|s| s.kind != RepoKind::Symlink)
        .filter_map(|s| {
            let note = mirror.remote_branch_note(&s.name, &s.branch, Path::new(GH))?;
            eprintln!("{}: {}", note.level.as_str(), note.message);
            Some((s.name.clone(), note))
        })
        .collect()
}

/// [`remote_notes`] for one reset: only a branch dropped locally and kept on origin gets one.
fn reset_notes(mirror: &Mirror, state: &RepoState, reset: Reset) -> Vec<(String, Note)> {
    if reset == Reset::RemoteBranchKept {
        remote_notes(mirror, Remote::Keep, [state])
    } else {
        vec![]
    }
}

/// Add `"notes"` to a JSON result, only when there are any, so the shape is unchanged without
/// `--skip-remote-delete`.
fn add_notes(v: &mut serde_json::Value, notes: &[(String, Note)]) {
    if notes.is_empty() {
        return;
    }
    v["notes"] = notes
        .iter()
        .map(|(repo, n)| {
            json!({ "repo": repo, "level": n.level.as_str(), "message": n.message, "pr": n.pr })
        })
        .collect();
}

fn force_of(force: bool) -> Force {
    if force {
        Force::Yes
    } else {
        Force::No
    }
}

fn warn_losses(state: &RepoState) {
    eprintln!(
        "warning: {} is {}; this will lose:",
        state.name, state.status
    );
    for line in &state.losses.uncommitted {
        eprintln!("  uncommitted: {line}");
    }
    for line in &state.losses.unmerged_commits {
        eprintln!("  unmerged commit: {line}");
    }
}

fn mode(edit: bool) -> Mode {
    if edit {
        Mode::Edit
    } else {
        Mode::Link
    }
}

/// Print what adding `repo` did to stderr; return it as JSON.
fn report(ws: &Workspace, repo: &str, added: Added) -> serde_json::Value {
    match added {
        Added::Linked => {
            eprintln!("{repo}: linked (read-only)");
            json!({ "repo": repo, "result": "linked" })
        }
        Added::Worktree => {
            let branch = ws.worktree_name(repo).unwrap_or(ws.name());
            eprintln!("{repo}: worktree on branch {branch}");
            json!({ "repo": repo, "result": "worktree", "branch": branch })
        }
        Added::AlreadyPresent => {
            eprintln!("{repo}: already in workspace, unchanged");
            json!({ "repo": repo, "result": "already-present" })
        }
    }
}
