use std::process::ExitCode;

use rfleet::{Added, Force, Mode, RemoveWorkspace, RepoKind, RepoState, Reset, Workspace};

use serde_json::json;

use crate::cli::{WorkspaceArgs, WorkspaceCmd};
use crate::{cwd, emit, mirror, print_table, usage_error};

pub fn run(
    WorkspaceArgs { workspace, cmd }: WorkspaceArgs,
    json: bool,
) -> anyhow::Result<ExitCode> {
    if let WorkspaceCmd::Init { name } = &cmd {
        if workspace.is_some() {
            usage_error(
                json,
                "--workspace can't be used with `rfleet workspace init`",
            );
        }
        let init = mirror()?.init_workspace(name)?;
        let verb = if init.created() {
            "created"
        } else {
            "already exists:"
        };
        let ws = init.into_inner();
        eprintln!("{verb} workspace {name}");
        println!("{}", ws.dir().display());
        return Ok(ExitCode::SUCCESS);
    }

    let mut ws = match workspace {
        Some(name) => mirror()?.workspace(&name)?,
        None => Workspace::discover(cwd()?)?,
    };
    match cmd {
        WorkspaceCmd::Init { .. } => unreachable!("handled above"),
        WorkspaceCmd::AddRepo {
            repo,
            edit,
            worktree_name,
        } => {
            let added = ws.add_repo(&repo, mode(edit), worktree_name.as_deref())?;
            report(&ws, &repo, added);
            let linked = ws
                .repos()
                .iter()
                .any(|r| r.name == repo && r.kind == RepoKind::Symlink);
            if edit && added == Added::AlreadyPresent && linked {
                eprintln!("{repo}: is a symlink; use `rfleet workspace edit {repo}` to make it a worktree");
            }
        }
        WorkspaceCmd::Edit {
            repo,
            worktree_name,
        } => {
            let added = ws.edit(&repo, worktree_name.as_deref())?;
            report(&ws, &repo, added);
        }
        WorkspaceCmd::ApplyTemplate { template, edit } => {
            let t = ws.mirror().template(&template)?;
            for (repo, added) in ws.apply_template(&t, mode(edit))? {
                report(&ws, &repo, added);
            }
        }
        WorkspaceCmd::Git {
            include_links,
            args,
        } => {
            let r = ws.git(&args, include_links, |repo| eprintln!("== {repo} =="))?;
            if !r.skipped_links.is_empty() {
                eprintln!(
                    "skipped symlinked repos (use --include-links): {}",
                    r.skipped_links.join(", ")
                );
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
        } => {
            let state = ws.repo_state(&repo)?;
            if dry_run {
                println!("{}", state.status);
                return Ok(exit(state.status.removable()));
            }
            if force && !state.status.removable() {
                warn_losses(&state);
            }
            ws.remove_repo(&state, force_of(force))?;
            note_kept(&state);
            eprintln!("removed {repo}");
        }
        WorkspaceCmd::ResetRepo { repo, force } => {
            let state = ws.repo_state(&repo)?;
            if force && !state.status.resettable() {
                warn_losses(&state);
            }
            let reset = ws.reset_repo(&state, force_of(force))?;
            if reset != Reset::Unchanged {
                eprintln!("{repo}: {}", reset_msg(&state.branch, reset));
            }
        }
        WorkspaceCmd::Reset { force } => {
            let states = ws.repo_states()?;
            if force {
                states
                    .iter()
                    .filter(|s| s.kind == RepoKind::Worktree && !s.status.resettable())
                    .for_each(warn_losses);
            }
            let report = ws.reset(&states, force_of(force))?;
            for state in states.iter().filter(|s| report.reset.contains(&s.name)) {
                let reset = if report.kept.contains(&state.name) {
                    Reset::BranchKept
                } else {
                    Reset::BranchDeleted
                };
                eprintln!("{}: {}", state.name, reset_msg(&state.branch, reset));
            }
            for (name, status) in &report.skipped {
                eprintln!("{name}: left as worktree ({status}); pass --force to reset");
            }
            return Ok(exit(report.skipped.is_empty()));
        }
        WorkspaceCmd::Rm { force } => {
            let states = ws.repo_states()?;
            if force {
                states
                    .iter()
                    .filter(|s| !s.status.removable())
                    .for_each(warn_losses);
            }
            let kept: Vec<_> = states.iter().filter(|s| s.kept_branch).collect();
            match ws.remove(&states, force_of(force))? {
                RemoveWorkspace::Removed => eprintln!("removed workspace"),
                RemoveWorkspace::LeftoverFiles(dir) => eprintln!(
                    "removed all repos; kept {} because it holds other files",
                    dir.display()
                ),
            }
            kept.into_iter().for_each(note_kept);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn reset_msg(branch: &str, reset: Reset) -> String {
    match reset {
        Reset::BranchKept => format!("back to symlink (branch {branch} kept)"),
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

fn report(ws: &Workspace, repo: &str, added: Added) {
    match added {
        Added::Linked => eprintln!("{repo}: linked (read-only)"),
        Added::Worktree => {
            let branch = ws.worktree_name(repo).unwrap_or(ws.name());
            eprintln!("{repo}: worktree on branch {branch}")
        }
        Added::AlreadyPresent => eprintln!("{repo}: already in workspace, unchanged"),
    }
}
