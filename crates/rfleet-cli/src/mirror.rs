use std::process::ExitCode;

use rfleet::{AddRepo, Mirror, MirrorStatus};
use serde_json::json;

use crate::cli::{MirrorArgs, MirrorCmd};
use crate::{cwd, emit, mirror, print_table, usage_error};

pub fn run(MirrorArgs { repo, cmd }: MirrorArgs, json: bool) -> anyhow::Result<ExitCode> {
    if repo.is_some() && !matches!(cmd, MirrorCmd::Git { .. }) {
        usage_error(json, "--repo only applies to `rfleet mirror git`");
    }
    match cmd {
        MirrorCmd::Init {
            destination_dir,
            scan_dir,
        } => {
            let dir = destination_dir.map_or_else(cwd, Ok)?;
            let init = Mirror::init(&dir)?;
            let verb = if init.created() {
                "created"
            } else {
                "already exists:"
            };
            let mut mirror = init.into_inner();
            eprintln!(
                "{verb} {}",
                mirror.dir().join(".rfleet/manifest.toml").display()
            );
            if let Some(scan) = scan_dir {
                let report = mirror.scan(scan)?;
                for name in &report.added {
                    eprintln!("added {name}");
                }
                for dir in &report.skipped {
                    eprintln!("skipped {} (no origin remote)", dir.display());
                }
            }
        }
        MirrorCmd::AddRepo { repo } => {
            let mut mirror = mirror()?;
            let verb = match mirror.add_repo(&repo)? {
                AddRepo::Cloned => "cloned",
                AddRepo::Refreshed => "refreshed",
            };
            eprintln!("{verb} {repo}");
        }
        MirrorCmd::Ls { long } => {
            let mirror = mirror()?;
            if !long {
                if json {
                    emit(
                        mirror
                            .repos()
                            .iter()
                            .map(|r| json!({ "name": r.name }))
                            .collect(),
                    );
                } else {
                    for r in mirror.repos() {
                        println!("{}", r.name);
                    }
                }
                return Ok(ExitCode::SUCCESS);
            }
            let states = mirror.repo_states();
            if json {
                let list = states.iter().map(|s| {
                    let mut v =
                        json!({ "name": s.name, "origin": s.origin, "status": s.status.as_str() });
                    if let Some(e) = &s.error {
                        v["error"] = e.as_str().into();
                    }
                    v
                });
                emit(list.collect());
            } else {
                let rows: Vec<Vec<String>> = states
                    .iter()
                    .map(|s| vec![s.name.clone(), s.origin.clone(), s.status.to_string()])
                    .collect();
                print_table(&rows);
            }
            for s in &states {
                if let Some(e) = &s.error {
                    eprintln!("{}: {e}", s.name);
                }
            }
            if states.iter().any(|s| s.status == MirrorStatus::FetchFailed) {
                return Ok(ExitCode::FAILURE);
            }
        }
        MirrorCmd::Workspaces => {
            let list = mirror()?.workspaces()?;
            if json {
                emit(
                    list.iter()
                        .map(|w| json!({ "name": w.name(), "dir": w.dir() }))
                        .collect(),
                );
            } else {
                let rows: Vec<Vec<String>> = list
                    .iter()
                    .map(|w| vec![w.name().into(), w.dir().display().to_string()])
                    .collect();
                print_table(&rows);
            }
        }
        MirrorCmd::SetWsTemplate { repo } => {
            mirror()?.set_workspace_template(&repo)?;
            eprintln!("{repo}: new workspaces will be worktrees of this repo");
        }
        MirrorCmd::Git { args } => {
            let mirror = mirror()?;
            let report = mirror.git(repo.as_deref(), &args, |repo| eprintln!("== {repo} =="))?;
            if !report.failed.is_empty() {
                eprintln!("git failed in: {}", report.failed.join(", "));
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
