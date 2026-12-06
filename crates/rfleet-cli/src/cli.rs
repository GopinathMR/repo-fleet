use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};

/// Mirror git repos once, then build lightweight multi-repo workspaces from them.
#[derive(Parser)]
#[command(name = "rfleet", version)]
pub struct Cli {
    /// Print each git command to stderr before running it
    // require_equals stops `--verbose template` from eating `template` as the value.
    #[arg(long, global = true, num_args = 0..=1, require_equals = true,
          default_missing_value = "true", default_value_t = false, action = ArgAction::Set)]
    pub verbose: bool,

    /// Print the result as JSON on stdout, and errors as JSON on stderr
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Manage the mirror: the directory holding one clone of every repo
    Mirror(MirrorArgs),
    /// Manage templates: named sets of repos to add to a workspace together
    #[command(subcommand)]
    Template(TemplateCmd),
    /// Manage workspaces: per-task directories of symlinked or worktree repos
    Workspace(WorkspaceArgs),
    /// Print one rfleet path or name, for scripts
    #[command(subcommand)]
    Print(PrintCmd),
    /// Generate shell completion scripts
    #[command(subcommand)]
    Completion(CompletionCmd),
    /// Hooks for coding agents, used by the rfleet Claude Code plugin
    #[command(subcommand)]
    Hook(HookCmd),
}

#[derive(Args)]
pub struct MirrorArgs {
    /// Run `mirror git` in this repo only, not every repo
    #[arg(long, value_name = "REPO")]
    pub repo: Option<String>,
    #[command(subcommand)]
    pub cmd: MirrorCmd,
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
    /// List repos in the mirror
    Ls {
        /// Also show each repo's origin and its status against it
        #[arg(short = 'l')]
        long: bool,
    },
    /// Run a git command in each mirror repo
    Git {
        /// The git command and its arguments
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        args: Vec<String>,
    },
    /// List every workspace in the mirror's workspace base dir
    Workspaces,
    /// Use a repo as the root worktree of new workspaces
    SetWsTemplate {
        /// Repo name in the mirror
        repo: String,
    },
    /// Print the workspace template repo, if one is set
    GetWsTemplate,
}

#[derive(Subcommand)]
pub enum TemplateCmd {
    /// Create a template (no-op if it exists)
    Init {
        /// Template name
        name: String,
    },
    /// Add a mirror repo to a template
    AddRepo {
        /// Template name
        template: String,
        /// Repo name in the mirror
        repo: String,
    },
    /// List templates
    Ls,
    /// List the repos in a template
    Describe {
        /// Template name
        name: String,
    },
}

#[derive(Args)]
pub struct WorkspaceArgs {
    /// Act on this workspace in the mirror's workspace base dir instead of the current one
    #[arg(long, value_name = "NAME")]
    pub workspace: Option<String>,
    #[command(subcommand)]
    pub cmd: WorkspaceCmd,
}

#[derive(Subcommand)]
pub enum WorkspaceCmd {
    /// Create a workspace under the mirror's workspace base dir
    Init {
        /// Workspace name; also the branch name for its worktrees
        name: String,
        /// Create it from this mirror repo instead of the mirror's workspace template repo
        #[arg(long, value_name = "REPO")]
        ws_template: Option<String>,
    },
    /// Add a mirror repo to this workspace as a read-only symlink
    AddRepo {
        /// Repo name in the mirror
        repo: String,
        /// Create a worktree instead of a symlink
        #[arg(long)]
        edit: bool,
        /// Branch for the worktree instead of the display name (needs --edit)
        #[arg(long, value_name = "NAME", requires = "edit")]
        worktree_name: Option<String>,
    },
    /// Replace a repo's symlink with a worktree on a branch named after the workspace's display name
    Edit {
        /// Repo name in this workspace
        repo: String,
        /// Branch for the worktree instead of the display name
        #[arg(long, value_name = "NAME")]
        worktree_name: Option<String>,
        /// Start from origin/<branch> if it exists (a branch kept by --skip-remote-delete)
        #[arg(long)]
        resume_remote_branch: bool,
    },
    /// Add every repo in a template
    ApplyTemplate {
        /// Template name
        template: String,
        /// Create worktrees instead of symlinks
        #[arg(long)]
        edit: bool,
    },
    /// Print a repo's status
    StatusRepo {
        /// Repo name in this workspace
        repo: String,
    },
    /// List repos and their type
    Ls {
        /// Also show each repo's status
        #[arg(short = 'l')]
        long: bool,
    },
    /// Remove a repo from this workspace
    RmRepo {
        /// Repo name in this workspace
        repo: String,
        /// Remove even if it has unmerged work
        #[arg(long, conflicts_with = "dry_run")]
        force: bool,
        /// Only print the status; change nothing
        #[arg(long)]
        dry_run: bool,
        /// Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin
        #[arg(long)]
        skip_remote_delete: bool,
    },
    /// Turn a worktree repo back into a symlink (deletes its branch once merged)
    ResetRepo {
        /// Repo name in this workspace
        repo: String,
        /// Reset even if it has uncommitted or unmerged work (discards it)
        #[arg(long)]
        force: bool,
        /// Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin
        #[arg(long)]
        skip_remote_delete: bool,
    },
    /// Turn every worktree repo back into a symlink
    Reset {
        /// Also reset worktrees with uncommitted or unmerged work (discards it)
        #[arg(long)]
        force: bool,
        /// Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin
        #[arg(long)]
        skip_remote_delete: bool,
    },
    /// Delete this workspace
    Rm {
        /// Remove even if some repos have uncommitted or unmerged work (discards it)
        #[arg(long)]
        force: bool,
        /// Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin
        #[arg(long)]
        skip_remote_delete: bool,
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
    /// Set the workspace's display name (doesn't rename the folder or branches)
    SetDisplayName {
        /// Display name, any text
        #[arg(required_unless_present = "clear")]
        name: Option<String>,
        /// Remove the display name, so the workspace name is used again
        #[arg(long, conflicts_with = "name")]
        clear: bool,
    },
    /// Print the workspace's display name (the workspace name if none is set)
    GetDisplayName,
}

#[derive(Subcommand)]
pub enum PrintCmd {
    /// Print the absolute mirror directory path
    MirrorPath,
    /// Print the absolute directory that holds all workspaces
    WorkspaceBasePath,
    /// Print the resolved active workspace name
    WorkspaceName {
        /// Print this workspace's name instead of the current one's; fails if it doesn't exist
        #[arg(long, value_name = "NAME")]
        workspace: Option<String>,
    },
    /// Print the absolute workspace directory path
    WorkspacePath {
        /// Print this workspace's path instead of the current one's
        #[arg(long, value_name = "NAME")]
        workspace: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum CompletionCmd {
    /// Print the zsh completion script
    Zsh,
}

#[derive(Subcommand)]
pub enum HookCmd {
    /// Claude Code PreToolUse hook: deny file edits in symlinked repos (event JSON on stdin)
    PreToolUse,
    /// Claude Code SessionStart hook: tell the agent it is in an rfleet workspace (event JSON on stdin)
    SessionStart,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    /// docs/cli-reference.md must have a heading for every leaf command and repeat every
    /// help string verbatim (the same strings `completion zsh` emits).
    #[test]
    fn cli_reference_doc_matches_help() {
        let doc = include_str!("../../../docs/cli-reference.md");
        let mut missing = vec![];
        fn walk(cmd: &clap::Command, path: &str, doc: &str, missing: &mut Vec<String>) {
            for arg in cmd.get_arguments() {
                if let Some(help) = arg.get_help() {
                    let help = help.to_string();
                    if !doc.contains(&help) {
                        missing.push(format!("{path} {}: {help}", arg.get_id()));
                    }
                }
            }
            for sub in cmd.get_subcommands().filter(|s| s.get_name() != "help") {
                let path = format!("{path} {}", sub.get_name());
                if let Some(about) = sub.get_about() {
                    if !doc.contains(&about.to_string()) {
                        missing.push(format!("{path}: {about}"));
                    }
                }
                if sub.get_subcommands().next().is_none() && !doc.contains(&format!("### `{path}`"))
                {
                    missing.push(format!("heading ### `{path}`"));
                }
                walk(sub, &path, doc, missing);
            }
        }
        walk(&Cli::command(), "rfleet", doc, &mut missing);
        assert!(
            missing.is_empty(),
            "docs/cli-reference.md is missing:\n{}",
            missing.join("\n")
        );
    }

    /// The Claude Code plugin ships its own copy of the reference (plugins are installed by
    /// copying the plugin dir, so it can't link to docs/).
    #[test]
    fn plugin_reference_matches_docs() {
        let docs = include_str!("../../../docs/cli-reference.md");
        let plugin =
            include_str!("../../../plugins/rfleet/skills/rfleet/references/cli-reference.md");
        assert!(
            docs == plugin,
            "plugin reference is stale; run: cp docs/cli-reference.md plugins/rfleet/skills/rfleet/references/cli-reference.md"
        );
    }

    #[test]
    fn plugin_version_matches_crate() {
        let manifest = include_str!("../../../plugins/rfleet/.claude-plugin/plugin.json");
        let want = format!("\"version\": \"{}\"", env!("CARGO_PKG_VERSION"));
        assert!(
            manifest.contains(&want),
            "plugins/rfleet/.claude-plugin/plugin.json must have {want}"
        );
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
        let Command::Workspace(WorkspaceArgs {
            workspace: None,
            cmd:
                WorkspaceCmd::Git {
                    args,
                    include_links,
                },
        }) = cli.command
        else {
            panic!("expected workspace git");
        };
        assert!(!include_links);
        assert_eq!(args, ["log", "--oneline", "-3"]);
    }

    #[test]
    fn mirror_git_keeps_hyphenated_args_and_needs_one() {
        let cli = Cli::try_parse_from(["rfleet", "mirror", "git", "log", "-3"]).unwrap();
        let Command::Mirror(MirrorArgs {
            repo: None,
            cmd: MirrorCmd::Git { args },
        }) = cli.command
        else {
            panic!("expected mirror git");
        };
        assert_eq!(args, ["log", "-3"]);
        let cli = Cli::try_parse_from(["rfleet", "mirror", "--repo=api", "git", "pull"]).unwrap();
        let Command::Mirror(MirrorArgs { repo, .. }) = cli.command else {
            panic!("expected mirror");
        };
        assert_eq!(repo.as_deref(), Some("api"));
        assert!(Cli::try_parse_from(["rfleet", "mirror", "git"]).is_err());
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
