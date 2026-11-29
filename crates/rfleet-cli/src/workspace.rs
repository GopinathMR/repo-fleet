use std::process::ExitCode;

use rfleet::{Added, Mirror, Mode, Workspace};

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
        WorkspaceCmd::StatusRepo { .. }
        | WorkspaceCmd::Ls { .. }
        | WorkspaceCmd::RmRepo { .. }
        | WorkspaceCmd::ResetRepo { .. }
        | WorkspaceCmd::Reset { .. }
        | WorkspaceCmd::Rm { .. } => anyhow::bail!("not implemented yet"),
    }
    Ok(ExitCode::SUCCESS)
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
