use std::process::ExitCode;

use crate::cli::TemplateCmd;
use crate::mirror;

pub fn run(cmd: TemplateCmd) -> anyhow::Result<ExitCode> {
    let mirror = mirror()?;
    match cmd {
        TemplateCmd::Init { name } => {
            let verb = if mirror.init_template(&name)?.created() {
                "created"
            } else {
                "already exists:"
            };
            eprintln!("{verb} template {name}");
        }
        TemplateCmd::AddRepo { template, repo } => {
            let mut t = mirror.template(&template)?;
            mirror.add_template_repo(&mut t, &repo)?;
            eprintln!("{template}: added {repo}");
        }
        TemplateCmd::Ls => {
            for name in mirror.templates()? {
                println!("{name}");
            }
        }
        TemplateCmd::Describe { name } => {
            for repo in mirror.template(&name)?.repos {
                println!("{repo}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
