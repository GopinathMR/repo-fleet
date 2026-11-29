use std::fs;
use std::path::PathBuf;

use crate::config::{self, NameHeader, NamedRepo, TemplateFile, DIR, TEMPLATES};
use crate::error::check_name;
use crate::mirror::{Init, Mirror};
use crate::{Error, Result};

/// A named set of mirror repos, stored at `{mirror}/.rfleet/templates/{name}.toml`.
#[derive(Debug, Clone)]
pub struct Template {
    pub name: String,
    pub repos: Vec<String>,
    path: PathBuf,
}

impl Mirror {
    fn templates_dir(&self) -> PathBuf {
        self.dir().join(DIR).join(TEMPLATES)
    }

    fn template_path(&self, name: &str) -> PathBuf {
        self.templates_dir().join(format!("{name}.toml"))
    }

    /// Create a template unless it exists.
    pub fn init_template(&self, name: &str) -> Result<Init<Template>> {
        check_name("template", name)?;
        let file = TemplateFile {
            template: NameHeader { name: name.into() },
            repo: Vec::new(),
        };
        let created = config::create_new(&self.template_path(name), &file)?;
        Ok(Init::new(created, self.template(name)?))
    }

    pub fn template(&self, name: &str) -> Result<Template> {
        check_name("template", name)?;
        let path = self.template_path(name);
        if !path.is_file() {
            return Err(Error::UnknownTemplate(name.into()));
        }
        let file: TemplateFile = config::load(&path)?;
        Ok(Template {
            name: file.template.name,
            repos: file.repo.into_iter().map(|r| r.name).collect(),
            path,
        })
    }

    /// Template names, sorted.
    pub fn templates(&self) -> Result<Vec<String>> {
        let dir = self.templates_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut names: Vec<String> = fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        names.sort();
        Ok(names)
    }

    /// Add a mirror repo to `template` and save it. Adding a repo twice is a no-op.
    pub fn add_template_repo(&self, template: &mut Template, repo: &str) -> Result<()> {
        self.repo(repo)?;
        if template.repos.iter().any(|r| r == repo) {
            return Ok(());
        }
        template.repos.push(repo.into());
        let file = TemplateFile {
            template: NameHeader {
                name: template.name.clone(),
            },
            repo: template
                .repos
                .iter()
                .map(|name| NamedRepo { name: name.clone() })
                .collect(),
        };
        config::save(&template.path, &file)
    }
}
