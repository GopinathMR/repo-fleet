use std::process::ExitCode;

use rfleet::{Added, Force, Mirror, Mode, RemoveWorkspace, RepoKind, RepoState, Workspace};

use crate::cli::WorkspaceCmd;
use crate::cwd;

pub fn run(cmd: WorkspaceCmd) -> anyhow::Result<ExitCode> {
    if let WorkspaceCmd::Init { name } = &cmd {
        let init = Mirror::discover(cwd()?)?.init_workspace(name)?;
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

    let mut ws = Workspace::discover(cwd()?)?;
    match cmd {
        WorkspaceCmd::Init { .. } => unreachable!("handled above"),
        WorkspaceCmd::AddRepo { repo, edit } => {
            let added = ws.add_repo(&repo, mode(edit))?;
            report(&repo, added);
        }
        WorkspaceCmd::Edit { repo } => {
            let added = ws.edit(&repo)?;
            report(&repo, added);
        }
        WorkspaceCmd::ApplyTemplate { template, edit } => {
            let t = ws.mirror().template(&template)?;
            for (repo, added) in ws.apply_template(&t, mode(edit))? {
                report(&repo, added);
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
        WorkspaceCmd::StatusRepo { repo } => println!("{}", ws.repo_state(&repo)?.status),
        WorkspaceCmd::Ls { long } => {
            let mut rows: Vec<Vec<String>> = vec![];
            if long {
                for s in ws.repo_states()? {
                    rows.push(vec![s.name, s.kind.as_str().into(), s.status.to_string()]);
                }
            } else {
                for r in ws.repos() {
                    rows.push(vec![r.name.clone(), r.kind.as_str().into()]);
                }
            }
            print_table(&rows);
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
            eprintln!("removed {repo}");
        }
        WorkspaceCmd::ResetRepo { repo, force } => {
            let state = ws.repo_state(&repo)?;
            if force && !state.status.resettable() {
                warn_losses(&state);
            }
            ws.reset_repo(&state, force_of(force))?;
            eprintln!("{repo}: back to symlink (branch kept)");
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
            for name in &report.reset {
                eprintln!("{name}: back to symlink (branch kept)");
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
            match ws.remove(&states, force_of(force))? {
                RemoveWorkspace::Removed => eprintln!("removed workspace"),
                RemoveWorkspace::LeftoverFiles(dir) => eprintln!(
                    "removed all repos; kept {} because it holds other files",
                    dir.display()
                ),
            }
        }
    }
    Ok(ExitCode::SUCCESS)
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

/// Left-aligned columns padded to the widest cell.
fn print_table(rows: &[Vec<String>]) {
    let cols = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..cols)
        .map(|c| rows.iter().map(|r| r[c].len()).max().unwrap_or(0))
        .collect();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!("{cell:<w$}"))
            .collect();
        println!("{}", cells.join("  ").trim_end());
    }
}

fn mode(edit: bool) -> Mode {
    if edit {
        Mode::Edit
    } else {
        Mode::Link
    }
}

fn report(repo: &str, added: Added) {
    match added {
        Added::Linked => eprintln!("{repo}: linked (read-only)"),
        Added::Worktree => eprintln!("{repo}: worktree"),
        Added::AlreadyPresent => eprintln!("{repo}: already in workspace, unchanged"),
    }
}
