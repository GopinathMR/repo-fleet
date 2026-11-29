use std::process::ExitCode;

use rfleet::{AddRepo, Mirror};

use crate::cli::MirrorCmd;
use crate::cwd;

pub fn run(cmd: MirrorCmd) -> anyhow::Result<ExitCode> {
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
            let mut mirror = Mirror::discover(cwd()?)?;
            let verb = match mirror.add_repo(&repo)? {
                AddRepo::Cloned => "cloned",
                AddRepo::Refreshed => "refreshed",
            };
            eprintln!("{verb} {repo}");
        }
    }
    Ok(ExitCode::SUCCESS)
}
