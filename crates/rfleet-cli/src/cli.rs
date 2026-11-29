use std::path::PathBuf;

use clap::{ArgAction, Parser, Subcommand};

/// Mirror git repos once, then build lightweight multi-repo workspaces from them.
#[derive(Parser)]
#[command(name = "rfleet", version)]
pub struct Cli {
    /// Print each git command to stderr before running it
    // require_equals stops `--verbose template` from eating `template` as the value.
    #[arg(long, global = true, num_args = 0..=1, require_equals = true,
          default_missing_value = "true", default_value_t = false, action = ArgAction::Set)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Manage the mirror: the directory holding one clone of every repo
    #[command(subcommand)]
    Mirror(MirrorCmd),
    /// Manage templates: named sets of repos to add to a workspace together
    #[command(subcommand)]
    Template(TemplateCmd),
    /// Manage workspaces: per-task directories of symlinked or worktree repos
    #[command(subcommand)]
    Workspace(WorkspaceCmd),
    /// Generate shell completion scripts
    #[command(subcommand)]
    Completion(CompletionCmd),
}

#[derive(Subcommand)]
pub enum MirrorCmd {
    /// Create .rfleet/manifest.toml (no-op if it exists)
    Init {
        /// Mirror directory [default: current directory]
        destination_dir: Option<PathBuf>,
        /// Add every git repo or worktree found directly under this directory
        #[arg(long)]
        scan_dir: Option<PathBuf>,
    },
    /// Clone a repo into the mirror, or refresh it if already cloned
    AddRepo {
        /// owner/name on GitHub, or a git URL
        repo: String,
    },
}

#[derive(Subcommand)]
pub enum TemplateCmd {
    /// Create a template (no-op if it exists)
    Init { name: String },
    /// Add a mirror repo to a template
    AddRepo { template: String, repo: String },
    /// List templates
    Ls,
    /// List the repos in a template
    Describe { name: String },
}

#[derive(Subcommand)]
pub enum WorkspaceCmd {
    /// Create a workspace under the mirror's workspace base dir
    Init { name: String },
    /// Add a mirror repo to this workspace as a read-only symlink
    AddRepo {
        repo: String,
        /// Create a worktree instead of a symlink
        #[arg(long)]
        edit: bool,
    },
    /// Replace a repo's symlink with a worktree on a branch named after the workspace
    Edit { repo: String },
    /// Add every repo in a template
    ApplyTemplate {
        template: String,
        /// Create worktrees instead of symlinks
        #[arg(long)]
        edit: bool,
    },
    /// Print a repo's status
    StatusRepo { repo: String },
    /// List repos and their type
    Ls {
        /// Also show each repo's status
        #[arg(short = 'l')]
        long: bool,
    },
    /// Remove a repo from this workspace
    RmRepo {
        repo: String,
        /// Remove even if it has unmerged work
        #[arg(long, conflicts_with = "dry_run")]
        force: bool,
        /// Only print the status; change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Turn a worktree repo back into a symlink (keeps its branch)
    ResetRepo {
        repo: String,
        #[arg(long)]
        force: bool,
    },
    /// Turn every worktree repo back into a symlink
    Reset {
        #[arg(long)]
        force: bool,
    },
    /// Delete this workspace
    Rm {
        #[arg(long)]
        force: bool,
    },
    /// Run a git command in each worktree repo
    Git {
        /// Also run in symlinked repos (these point at the shared mirror clone)
        #[arg(long)]
        include_links: bool,
        /// The git command and its arguments
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum CompletionCmd {
    /// Print the zsh completion script
    Zsh,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn verbose_accepts_bare_and_explicit_forms() {
        for args in [
            &["rfleet", "--verbose", "template", "ls"][..],
            &["rfleet", "--verbose=true", "template", "ls"],
        ] {
            assert!(Cli::try_parse_from(args).unwrap().verbose);
        }
        assert!(
            !Cli::try_parse_from(["rfleet", "template", "ls"])
                .unwrap()
                .verbose
        );
    }

    #[test]
    fn workspace_git_keeps_hyphenated_args() {
        let cli =
            Cli::try_parse_from(["rfleet", "workspace", "git", "log", "--oneline", "-3"]).unwrap();
        let Command::Workspace(WorkspaceCmd::Git {
            args,
            include_links,
        }) = cli.command
        else {
            panic!("expected workspace git");
        };
        assert!(!include_links);
        assert_eq!(args, ["log", "--oneline", "-3"]);
    }

    #[test]
    fn rm_repo_rejects_force_with_dry_run() {
        let r = Cli::try_parse_from([
            "rfleet",
            "workspace",
            "rm-repo",
            "a",
            "--force",
            "--dry-run",
        ]);
        assert!(r.is_err());
    }
}
