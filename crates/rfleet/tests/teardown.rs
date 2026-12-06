mod common;

use std::fs;
use std::path::Path;

use common::{commit_file, git, Fixture};
use rfleet::{Error, Force, Mirror, Mode, RemoveWorkspace, RepoKind, Reset, Status, Workspace};

/// Workspace `feat` with `api` as a worktree and `web` as a symlink.
fn setup(fx: &Fixture) -> Workspace {
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    m.add_repo(&fx.remote("api")).unwrap();
    m.add_repo(&fx.remote("web")).unwrap();
    let mut ws = m.init_workspace("feat").unwrap().into_inner();
    ws.add_repo("api", Mode::Edit, None).unwrap();
    ws.add_repo("web", Mode::Link, None).unwrap();
    ws
}

fn status(ws: &Workspace, repo: &str) -> Status {
    ws.repo_state(repo).unwrap().status
}

/// Squash-merge `origin/{branch}` into `origin/main` the way GitHub does.
fn squash_merge_upstream(fx: &Fixture, repo: &str, branch: &str) {
    let seed = fx.seed(repo);
    git(&seed, &["fetch", "-q", "origin"]);
    git(
        &seed,
        &["merge", "-q", "--squash", &format!("origin/{branch}")],
    );
    git(&seed, &["commit", "-qm", &format!("{branch} (#1)")]);
    git(&seed, &["push", "-q", "origin", "main"]);
}

fn remote_has_branch(fx: &Fixture, repo: &str, branch: &str) -> bool {
    let bare = fx.root().join("remotes").join(format!("{repo}.git"));
    !git(&bare, &["branch", "--list", branch]).is_empty()
}

fn local_has_branch(fx: &Fixture, repo: &str, branch: &str) -> bool {
    !git(&fx.mirror_dir().join(repo), &["branch", "--list", branch]).is_empty()
}

fn wt(ws: &Workspace) -> std::path::PathBuf {
    ws.dir().join("api")
}

#[test]
fn status_follows_the_rules() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    assert_eq!(status(&ws, "web"), Status::Clean);
    assert_eq!(status(&ws, "api"), Status::CleanWorktree, "no commits yet");

    fs::write(wt(&ws).join("scratch.txt"), "x").unwrap();
    assert_eq!(status(&ws, "api"), Status::LocalDirty, "untracked counts");
    fs::remove_file(wt(&ws).join("scratch.txt")).unwrap();

    commit_file(&wt(&ws), "f.txt", "1", "work");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(state.status, Status::LocalOnlyCommittedChanges);
    assert_eq!(state.losses.unmerged_commits.len(), 1);

    git(&wt(&ws), &["push", "-q", "origin", "feat"]);
    assert_eq!(status(&ws, "api"), Status::UnmergedChangeOnRemote);
}

#[test]
fn squash_merged_branch_is_clean_even_after_main_moves_on() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    commit_file(&wt(&ws), "README.md", "a\nb\nc\nd\n", "one");
    commit_file(&wt(&ws), "README.md", "a\nb\nc\nd\ne\n", "two");
    git(&wt(&ws), &["push", "-q", "origin", "feat"]);

    squash_merge_upstream(&fx, "api", "feat");
    assert_eq!(status(&ws, "api"), Status::CleanWorktree);

    // GitHub auto-deletes the branch, and main later edits the same lines.
    git(
        &fx.seed("api"),
        &["push", "-q", "origin", "--delete", "feat"],
    );
    commit_file(
        &fx.seed("api"),
        "README.md",
        "a\nb\nc\nd\nE\n",
        "later edit",
    );
    git(&fx.seed("api"), &["push", "-q", "origin", "main"]);
    assert_eq!(status(&ws, "api"), Status::CleanWorktree);

    commit_file(&wt(&ws), "late.txt", "z", "after merge");
    assert_ne!(status(&ws, "api"), Status::CleanWorktree);
}

#[test]
fn remove_symlink_leaves_mirror_untouched() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let state = ws.repo_state("web").unwrap();
    ws.remove_repo(&state, Force::No).unwrap();
    assert!(!ws.dir().join("web").exists());
    assert!(fx.mirror_dir().join("web/README.md").exists());
    assert!(ws.repos().iter().all(|r| r.name != "web"));
}

#[test]
fn remove_merged_worktree_deletes_branch_everywhere() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    git(&wt(&ws), &["push", "-q", "origin", "feat"]);
    squash_merge_upstream(&fx, "api", "feat");

    let state = ws.repo_state("api").unwrap();
    ws.remove_repo(&state, Force::No).unwrap();
    assert!(!wt(&ws).exists());
    assert!(!local_has_branch(&fx, "api", "feat"));
    assert!(!remote_has_branch(&fx, "api", "feat"));
    assert!(Workspace::discover(ws.dir())
        .unwrap()
        .repos()
        .iter()
        .all(|r| r.name != "api"));
}

#[test]
fn remove_succeeds_when_remote_branch_already_gone() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let state = ws.repo_state("api").unwrap(); // clean, never pushed
    ws.remove_repo(&state, Force::No).unwrap();
    assert!(!wt(&ws).exists());
}

#[test]
fn unmerged_work_blocks_removal_unless_forced() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    fs::write(wt(&ws).join("dirty.txt"), "x").unwrap();

    let state = ws.repo_state("api").unwrap();
    assert_eq!(state.status, Status::LocalDirty);
    assert_eq!(state.losses.uncommitted, ["?? dirty.txt"]);
    assert_eq!(state.losses.unmerged_commits.len(), 1);
    assert!(matches!(
        ws.remove_repo(&state, Force::No),
        Err(Error::Unmerged {
            status: Status::LocalDirty,
            ..
        })
    ));
    assert!(wt(&ws).join("dirty.txt").exists(), "nothing changed");

    ws.remove_repo(&state, Force::Yes).unwrap();
    assert!(!wt(&ws).exists());
    assert!(!local_has_branch(&fx, "api", "feat"));
}

#[test]
fn forced_reset_keeps_branch_and_edit_resumes_it() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    git(&wt(&ws), &["push", "-q", "origin", "feat"]);

    let state = ws.repo_state("api").unwrap();
    assert!(matches!(
        ws.reset_repo(&state, Force::No),
        Err(Error::Unmerged { .. })
    ));
    assert!(!wt(&ws).is_symlink());

    assert_eq!(
        ws.reset_repo(&state, Force::Yes).unwrap(),
        Reset::BranchKept
    );
    assert!(wt(&ws).is_symlink());
    assert_eq!(ws.repos()[0].kind, RepoKind::Symlink);
    assert!(ws.repos()[0].kept_branch);
    assert!(local_has_branch(&fx, "api", "feat") && remote_has_branch(&fx, "api", "feat"));

    // The workspace that kept the branch resumes it, commits intact.
    ws.edit("api", None).unwrap();
    assert!(wt(&ws).join("f.txt").exists());
    assert!(!ws.repos()[0].kept_branch);

    // Once merged, reset cleans the branch up like any other.
    squash_merge_upstream(&fx, "api", "feat");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(
        ws.reset_repo(&state, Force::No).unwrap(),
        Reset::BranchDeleted
    );
    assert!(!local_has_branch(&fx, "api", "feat") && !remote_has_branch(&fx, "api", "feat"));
}

#[test]
fn merged_reset_deletes_branch_and_name_is_reusable() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let state = ws.repo_state("api").unwrap(); // nothing committed: merged
    assert_eq!(
        ws.reset_repo(&state, Force::No).unwrap(),
        Reset::BranchDeleted
    );
    assert!(!local_has_branch(&fx, "api", "feat"));

    ws.edit("api", None).unwrap();
    let main = git(&fx.mirror_dir().join("api"), &["rev-parse", "origin/main"]);
    assert_eq!(git(&wt(&ws), &["rev-parse", "HEAD"]), main);
}

#[test]
fn removing_a_kept_branch_symlink_leaves_branch_and_new_workspace_refuses_it() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    let state = ws.repo_state("api").unwrap();
    ws.reset_repo(&state, Force::Yes).unwrap();

    let states = ws.repo_states().unwrap();
    assert!(states[0].kept_branch && states[0].status == Status::Clean);
    let mirror = ws.mirror().clone();
    ws.remove(&states, Force::No).unwrap();
    assert!(local_has_branch(&fx, "api", "feat"), "kept branch survives");

    let mut again = mirror.init_workspace("feat").unwrap().into_inner();
    assert!(matches!(
        again.add_repo("api", Mode::Edit, None),
        Err(Error::BranchExists {
            where_: "locally",
            ..
        })
    ));
}

#[test]
fn reset_all_reports_kept_branches() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    ws.edit("web", None).unwrap();
    commit_file(&ws.dir().join("web"), "f.txt", "1", "work");

    let states = ws.repo_states().unwrap();
    let report = ws.reset(&states, Force::Yes).unwrap();
    assert_eq!(
        (report.reset, report.kept),
        (vec!["api".into(), "web".into()], vec!["web".into()])
    );
    assert!(!local_has_branch(&fx, "api", "feat") && local_has_branch(&fx, "web", "feat"));
}

#[test]
fn reset_all_skips_unclean_worktrees() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    ws.edit("web", None).unwrap();
    commit_file(&ws.dir().join("web"), "f.txt", "1", "work");

    let states = ws.repo_states().unwrap();
    let report = ws.reset(&states, Force::No).unwrap();
    assert_eq!(report.reset, ["api"]);
    assert_eq!(
        report.skipped,
        [("web".to_string(), Status::LocalOnlyCommittedChanges)]
    );
    assert!(wt(&ws).is_symlink() && !ws.dir().join("web").is_symlink());
}

#[test]
fn remove_workspace_guards_then_deletes() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    let dir = ws.dir().to_path_buf();
    commit_file(&wt(&ws), "f.txt", "1", "work");

    let states = ws.repo_states().unwrap();
    let err = ws.remove(&states, Force::No).unwrap_err();
    assert!(
        matches!(&err, Error::Unremovable(b) if b == &[("api".to_string(), Status::LocalOnlyCommittedChanges)])
    );
    assert!(
        dir.join("web").is_symlink() && dir.join("api/f.txt").exists(),
        "nothing removed"
    );

    let ws = Workspace::discover(&dir).unwrap();
    let states = ws.repo_states().unwrap();
    assert_eq!(
        ws.remove(&states, Force::Yes).unwrap(),
        RemoveWorkspace::Removed
    );
    assert!(!dir.exists());
    assert!(fx.mirror_dir().join("web/README.md").exists());
}

#[test]
fn remove_workspace_keeps_dir_with_user_files() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    let dir = ws.dir().to_path_buf();
    fs::write(dir.join("notes.md"), "mine").unwrap();

    let states = ws.repo_states().unwrap();
    assert_eq!(
        ws.remove(&states, Force::No).unwrap(),
        RemoveWorkspace::LeftoverFiles(dir.clone())
    );
    assert!(dir.join("notes.md").exists());
    assert!(!dir.join(".rfleet").exists() && !Path::new(&dir.join("api")).exists());
}

fn worktree_name(ws: &Workspace, repo: &str) -> Option<String> {
    let ws = Workspace::discover(ws.dir()).unwrap(); // as saved in workspace.toml
    let entry = ws.repos().iter().find(|r| r.name == repo).unwrap();
    entry.worktree_name.clone()
}

#[test]
fn worktree_name_defaults_to_workspace_and_is_saved() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    assert_eq!(worktree_name(&ws, "api").as_deref(), Some("feat"));
    assert_eq!(worktree_name(&ws, "web"), None, "symlinks have none");

    ws.edit("web", None).unwrap();
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("feat"));
}

#[test]
fn edit_and_add_repo_default_to_the_display_name_as_a_branch() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let reset = |ws: &mut Workspace| {
        ws.reset_repo(&ws.repo_state("web").unwrap(), Force::No)
            .unwrap()
    };

    // Converted to a branch name; unusable slugs fall back to the workspace name.
    for (display, branch) in [
        ("Login Fix!", "login-fix"),
        ("Sol → rfleet", "sol-rfleet"),
        ("→", "feat"),
        ("MAIN", "feat"),
    ] {
        ws.set_display_name(Some(display)).unwrap();
        ws.edit("web", None).unwrap();
        assert_eq!(
            worktree_name(&ws, "web").as_deref(),
            Some(branch),
            "{display}"
        );
        reset(&mut ws);
    }

    ws.set_display_name(Some("Login Fix")).unwrap();
    ws.edit("web", Some("fix/web")).unwrap();
    assert_eq!(
        worktree_name(&ws, "web").as_deref(),
        Some("fix/web"),
        "explicit wins"
    );
    reset(&mut ws);

    // add-repo --edit (and apply-template --edit, which goes through it) agrees.
    ws.remove_repo(&ws.repo_state("web").unwrap(), Force::No)
        .unwrap();
    ws.add_repo("web", Mode::Edit, None).unwrap();
    let web = ws.dir().join("web");
    assert_eq!(git(&web, &["branch", "--show-current"]), "login-fix");
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("login-fix"));
}

#[test]
fn edit_with_worktree_name_uses_that_branch_through_teardown() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);

    ws.edit("web", Some("fix/web-login")).unwrap();
    let web = ws.dir().join("web");
    assert_eq!(git(&web, &["branch", "--show-current"]), "fix/web-login");
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("fix/web-login"));

    // Status checks look at origin/{worktree_name}, not origin/{workspace}.
    commit_file(&web, "f.txt", "1", "work");
    git(&web, &["push", "-q", "origin", "fix/web-login"]);
    let state = ws.repo_state("web").unwrap();
    assert_eq!(state.status, Status::UnmergedChangeOnRemote);
    assert_eq!(state.branch, "fix/web-login");

    // A forced reset keeps the custom branch and its name; plain edit resumes it.
    ws.reset_repo(&state, Force::Yes).unwrap();
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("fix/web-login"));
    ws.edit("web", None).unwrap();
    assert!(web.join("f.txt").exists());

    // Once merged, teardown deletes the custom branch locally and on origin.
    squash_merge_upstream(&fx, "web", "fix/web-login");
    let state = ws.repo_state("web").unwrap();
    ws.remove_repo(&state, Force::No).unwrap();
    assert!(!local_has_branch(&fx, "web", "fix/web-login"));
    assert!(!remote_has_branch(&fx, "web", "fix/web-login"));
}

#[test]
fn edit_refuses_invalid_or_default_worktree_names() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    for bad in ["main", "-x", "a..b", "has space"] {
        assert!(
            matches!(ws.edit("web", Some(bad)), Err(Error::Invalid { .. })),
            "{bad}"
        );
        assert!(ws.dir().join("web").is_symlink(), "symlink put back");
    }
}

#[test]
fn add_repo_edit_with_worktree_name() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    ws.remove_repo(&ws.repo_state("web").unwrap(), Force::No)
        .unwrap();

    ws.add_repo("web", Mode::Edit, Some("fix/web")).unwrap();
    let web = ws.dir().join("web");
    assert_eq!(git(&web, &["branch", "--show-current"]), "fix/web");
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("fix/web"));
}

#[test]
fn edit_refuses_a_new_name_over_a_kept_branch() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    ws.reset_repo(&ws.repo_state("api").unwrap(), Force::Yes)
        .unwrap();

    let err = ws.edit("api", Some("other")).unwrap_err();
    assert!(
        matches!(err, Error::KeptBranch { ref branch, .. } if branch == "feat"),
        "{err}"
    );
    assert!(wt(&ws).is_symlink(), "nothing changed");
    assert!(ws.repos()[0].kept_branch);

    ws.edit("api", Some("feat")).unwrap(); // naming the kept branch resumes it
    assert!(wt(&ws).join("f.txt").exists());
}
