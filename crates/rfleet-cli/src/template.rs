use std::process::ExitCode;

use serde_json::json;

use crate::cli::TemplateCmd;
use crate::{emit, mirror};

pub fn run(cmd: TemplateCmd, json: bool) -> anyhow::Result<ExitCode> {
    let mirror = mirror()?;
    match cmd {
        TemplateCmd::Init { name } => {
            let created = mirror.init_template(&name)?.created();
            let verb = if created {
                "created"
            } else {
                "already exists:"
            };
            eprintln!("{verb} template {name}");
            if json {
                emit(json!({ "name": name, "created": created }));
            }
        }
        TemplateCmd::AddRepo { template, repo } => {
            let mut t = mirror.template(&template)?;
            mirror.add_template_repo(&mut t, &repo)?;
            eprintln!("{template}: added {repo}");
            if json {
                emit(json!({ "template": template, "repo": repo }));
            }
        }
        TemplateCmd::Ls => {
            let names = mirror.templates()?;
            if json {
                emit(names.iter().map(|n| json!({ "name": n })).collect());
            } else {
                names.iter().for_each(|n| println!("{n}"));
            }
        }
        TemplateCmd::Describe { name } => {
            let repos = mirror.template(&name)?.repos;
            if json {
                emit(json!({ "name": name, "repos": repos }));
            } else {
                repos.iter().for_each(|r| println!("{r}"));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
