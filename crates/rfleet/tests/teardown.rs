mod common;

use std::fs;
use std::path::Path;

use common::{commit_file, git, Fixture};
use rfleet::{
    Error, Force, Mirror, Mode, Remote, RemoveWorkspace, RepoKind, Reset, Resume, Status, Workspace,
};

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
    ws.remove_repo(&state, Force::No, Remote::Delete).unwrap();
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
    ws.remove_repo(&state, Force::No, Remote::Delete).unwrap();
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
    ws.remove_repo(&state, Force::No, Remote::Delete).unwrap();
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
        ws.remove_repo(&state, Force::No, Remote::Delete),
        Err(Error::Unmerged {
            status: Status::LocalDirty,
            ..
        })
    ));
    assert!(wt(&ws).join("dirty.txt").exists(), "nothing changed");

    ws.remove_repo(&state, Force::Yes, Remote::Delete).unwrap();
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
        ws.reset_repo(&state, Force::No, Remote::Delete),
        Err(Error::Unmerged { .. })
    ));
    assert!(!wt(&ws).is_symlink());

    assert_eq!(
        ws.reset_repo(&state, Force::Yes, Remote::Delete).unwrap(),
        Reset::BranchKept
    );
    assert!(wt(&ws).is_symlink());
    assert_eq!(ws.repos()[0].kind, RepoKind::Symlink);
    assert!(ws.repos()[0].kept_branch);
    assert!(local_has_branch(&fx, "api", "feat") && remote_has_branch(&fx, "api", "feat"));

    // The workspace that kept the branch resumes it, commits intact.
    ws.edit("api", None, Resume::No).unwrap();
    assert!(wt(&ws).join("f.txt").exists());
    assert!(!ws.repos()[0].kept_branch);

    // Once merged, reset cleans the branch up like any other.
    squash_merge_upstream(&fx, "api", "feat");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(
        ws.reset_repo(&state, Force::No, Remote::Delete).unwrap(),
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
        ws.reset_repo(&state, Force::No, Remote::Delete).unwrap(),
        Reset::BranchDeleted
    );
    assert!(!local_has_branch(&fx, "api", "feat"));

    ws.edit("api", None, Resume::No).unwrap();
    let main = git(&fx.mirror_dir().join("api"), &["rev-parse", "origin/main"]);
    assert_eq!(git(&wt(&ws), &["rev-parse", "HEAD"]), main);
}

#[test]
fn removing_a_kept_branch_symlink_leaves_branch_and_new_workspace_refuses_it() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    commit_file(&wt(&ws), "f.txt", "1", "work");
    let state = ws.repo_state("api").unwrap();
    ws.reset_repo(&state, Force::Yes, Remote::Delete).unwrap();

    let states = ws.repo_states().unwrap();
    assert!(states[0].kept_branch && states[0].status == Status::Clean);
    let mirror = ws.mirror().clone();
    ws.remove(&states, Force::No, Remote::Delete).unwrap();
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
    ws.edit("web", None, Resume::No).unwrap();
    commit_file(&ws.dir().join("web"), "f.txt", "1", "work");

    let states = ws.repo_states().unwrap();
    let report = ws.reset(&states, Force::Yes, Remote::Delete).unwrap();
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
    ws.edit("web", None, Resume::No).unwrap();
    commit_file(&ws.dir().join("web"), "f.txt", "1", "work");

    let states = ws.repo_states().unwrap();
    let report = ws.reset(&states, Force::No, Remote::Delete).unwrap();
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
    let err = ws.remove(&states, Force::No, Remote::Delete).unwrap_err();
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
        ws.remove(&states, Force::Yes, Remote::Delete).unwrap(),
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
        ws.remove(&states, Force::No, Remote::Delete).unwrap(),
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

    ws.edit("web", None, Resume::No).unwrap();
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("feat"));
}

#[test]
fn edit_and_add_repo_default_to_the_display_name_as_a_branch() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let reset = |ws: &mut Workspace| {
        ws.reset_repo(&ws.repo_state("web").unwrap(), Force::No, Remote::Delete)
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
        ws.edit("web", None, Resume::No).unwrap();
        assert_eq!(
            worktree_name(&ws, "web").as_deref(),
            Some(branch),
            "{display}"
        );
        reset(&mut ws);
    }

    ws.set_display_name(Some("Login Fix")).unwrap();
    ws.edit("web", Some("fix/web"), Resume::No).unwrap();
    assert_eq!(
        worktree_name(&ws, "web").as_deref(),
        Some("fix/web"),
        "explicit wins"
    );
    reset(&mut ws);

    // add-repo --edit (and apply-template --edit, which goes through it) agrees.
    ws.remove_repo(&ws.repo_state("web").unwrap(), Force::No, Remote::Delete)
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

    ws.edit("web", Some("fix/web-login"), Resume::No).unwrap();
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
    ws.reset_repo(&state, Force::Yes, Remote::Delete).unwrap();
    assert_eq!(worktree_name(&ws, "web").as_deref(), Some("fix/web-login"));
    ws.edit("web", None, Resume::No).unwrap();
    assert!(web.join("f.txt").exists());

    // Once merged, teardown deletes the custom branch locally and on origin.
    squash_merge_upstream(&fx, "web", "fix/web-login");
    let state = ws.repo_state("web").unwrap();
    ws.remove_repo(&state, Force::No, Remote::Delete).unwrap();
    assert!(!local_has_branch(&fx, "web", "fix/web-login"));
    assert!(!remote_has_branch(&fx, "web", "fix/web-login"));
}

#[test]
fn edit_refuses_invalid_or_default_worktree_names() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    for bad in ["main", "-x", "a..b", "has space"] {
        assert!(
            matches!(
                ws.edit("web", Some(bad), Resume::No),
                Err(Error::Invalid { .. })
            ),
            "{bad}"
        );
        assert!(ws.dir().join("web").is_symlink(), "symlink put back");
    }
}

#[test]
fn add_repo_edit_with_worktree_name() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    ws.remove_repo(&ws.repo_state("web").unwrap(), Force::No, Remote::Delete)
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
    ws.reset_repo(&ws.repo_state("api").unwrap(), Force::Yes, Remote::Delete)
        .unwrap();

    let err = ws.edit("api", Some("other"), Resume::No).unwrap_err();
    assert!(
        matches!(err, Error::KeptBranch { ref branch, .. } if branch == "feat"),
        "{err}"
    );
    assert!(wt(&ws).is_symlink(), "nothing changed");
    assert!(ws.repos()[0].kept_branch);

    ws.edit("api", Some("feat"), Resume::No).unwrap(); // naming the kept branch resumes it
    assert!(wt(&ws).join("f.txt").exists());
}

/// Commit on `api`'s branch and push it: an open PR, as far as rfleet can tell.
fn push_work(ws: &Workspace) {
    commit_file(&wt(ws), "f.txt", "1", "work");
    git(&wt(ws), &["push", "-q", "origin", "feat"]);
}

#[test]
fn keep_remote_resets_a_pushed_unmerged_branch() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    let state = ws.repo_state("api").unwrap();
    assert_eq!(state.status, Status::UnmergedChangeOnRemote);
    assert!(matches!(
        ws.reset_repo(&state, Force::No, Remote::Delete),
        Err(Error::Unmerged { .. })
    ));

    assert_eq!(
        ws.reset_repo(&state, Force::No, Remote::Keep).unwrap(),
        Reset::RemoteBranchKept
    );
    assert!(wt(&ws).is_symlink());
    assert!(!local_has_branch(&fx, "api", "feat"));
    assert!(remote_has_branch(&fx, "api", "feat"));
    assert!(!ws.repo_state("api").unwrap().kept_branch, "not remembered");
}

#[test]
fn keep_remote_still_refuses_work_that_would_be_lost() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    fs::write(wt(&ws).join("scratch.txt"), "x").unwrap();
    let state = ws.repo_state("api").unwrap();
    assert!(matches!(
        ws.reset_repo(&state, Force::No, Remote::Keep),
        Err(Error::Unmerged { .. })
    ));
    fs::remove_file(wt(&ws).join("scratch.txt")).unwrap();

    commit_file(&wt(&ws), "f.txt", "1", "local only");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(state.status, Status::LocalOnlyCommittedChanges);
    assert!(matches!(
        ws.reset_repo(&state, Force::No, Remote::Keep),
        Err(Error::Unmerged { .. })
    ));
    assert!(matches!(
        ws.remove_repo(&state, Force::No, Remote::Keep),
        Err(Error::Unmerged { .. })
    ));
    assert!(!wt(&ws).is_symlink(), "nothing changed");
}

#[test]
fn keep_remote_never_deletes_on_origin() {
    // Forced over local-only work: today's kept-branch path, origin untouched.
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    commit_file(&wt(&ws), "g.txt", "2", "not pushed");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(
        ws.reset_repo(&state, Force::Yes, Remote::Keep).unwrap(),
        Reset::BranchKept
    );
    assert!(remote_has_branch(&fx, "api", "feat"));

    // Merged: the local branch goes, origin's stays.
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    squash_merge_upstream(&fx, "api", "feat");
    let state = ws.repo_state("api").unwrap();
    assert_eq!(state.status, Status::CleanWorktree);
    assert_eq!(
        ws.reset_repo(&state, Force::No, Remote::Keep).unwrap(),
        Reset::RemoteBranchKept
    );
    assert!(!local_has_branch(&fx, "api", "feat"));
    assert!(remote_has_branch(&fx, "api", "feat"));
}

#[test]
fn keep_remote_on_rm_repo_reset_and_rm() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    let state = ws.repo_state("api").unwrap();
    assert!(state.status.removable_with(Remote::Keep));
    ws.remove_repo(&state, Force::No, Remote::Keep).unwrap();
    assert!(!local_has_branch(&fx, "api", "feat"));
    assert!(remote_has_branch(&fx, "api", "feat"));

    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    let report = ws
        .reset(&ws.repo_states().unwrap(), Force::No, Remote::Keep)
        .unwrap();
    assert_eq!(report.remote_kept, vec!["api".to_string()]);
    assert!(report.skipped.is_empty());
    assert!(remote_has_branch(&fx, "api", "feat"));

    let fx = Fixture::new();
    let ws = setup(&fx);
    push_work(&ws);
    let states = ws.repo_states().unwrap();
    assert_eq!(
        ws.remove(&states, Force::No, Remote::Keep).unwrap(),
        RemoveWorkspace::Removed
    );
    assert!(!local_has_branch(&fx, "api", "feat"));
    assert!(remote_has_branch(&fx, "api", "feat"));
}

#[test]
fn edit_resumes_a_branch_kept_on_origin_only_when_asked() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    push_work(&ws);
    let state = ws.repo_state("api").unwrap();
    ws.reset_repo(&state, Force::No, Remote::Keep).unwrap();

    assert!(matches!(
        ws.edit("api", Some("feat"), Resume::No),
        Err(Error::BranchExists { .. })
    ));
    assert!(wt(&ws).is_symlink(), "symlink put back");

    ws.edit("api", None, Resume::Yes).unwrap();
    assert_eq!(git(&wt(&ws), &["branch", "--show-current"]), "feat");
    assert!(wt(&ws).join("f.txt").exists(), "started from origin/feat");

    // A local branch of that name is still refused, resume or not.
    git(&fx.mirror_dir().join("web"), &["branch", "dup"]);
    assert!(matches!(
        ws.edit("web", Some("dup"), Resume::Yes),
        Err(Error::BranchExists { .. })
    ));

    // Nothing on origin: starts from the default branch, like a plain edit.
    ws.edit("web", Some("fresh"), Resume::Yes).unwrap();
    assert_eq!(
        git(&ws.dir().join("web"), &["branch", "--show-current"]),
        "fresh"
    );
}

/// A stand-in for `gh`: prints `pr` for `gh pr list …`, `auto` for `gh repo view …`, or fails.
fn fake_gh(fx: &Fixture, name: &str, pr: &str, auto: &str, fail: bool) -> std::path::PathBuf {
    let path = fx.root().join(name);
    let body = if fail {
        "#!/bin/sh\necho 'gh: not logged in' >&2\nexit 4\n".to_string()
    } else {
        format!("#!/bin/sh\ncase \"$1\" in pr) echo '{pr}' ;; repo) echo '{auto}' ;; esac\n")
    };
    fs::write(&path, body).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn remote_branch_note_per_case() {
    use rfleet::Level;
    let fx = Fixture::new();
    let ws = setup(&fx);
    push_work(&ws);
    let m = ws.mirror();

    let gh = fake_gh(&fx, "gh-auto", "42", "true", false);
    let note = m.remote_branch_note("api", "feat", &gh).unwrap();
    assert_eq!((note.level, note.pr), (Level::Info, Some(42)));
    assert_eq!(
        note.message,
        "the branch feat will get auto-deleted after PR #42 is merged"
    );

    let gh = fake_gh(&fx, "gh-manual", "42", "false", false);
    let note = m.remote_branch_note("api", "feat", &gh).unwrap();
    assert_eq!((note.level, note.pr), (Level::Warning, Some(42)));
    assert!(note.message.starts_with("make sure the PR #42 is merged"));

    let gh = fake_gh(&fx, "gh-none", "", "true", false);
    let note = m.remote_branch_note("api", "feat", &gh).unwrap();
    assert_eq!((note.level, note.pr), (Level::Warning, None));
    assert!(note.message.contains("no open PR"));

    let gh = fake_gh(&fx, "gh-fail", "", "", true);
    let note = m.remote_branch_note("api", "feat", &gh).unwrap();
    assert_eq!(
        note.message,
        "couldn't check for a PR on feat (gh: not logged in); make sure it gets merged and the branch deleted"
    );

    let missing = fx.root().join("no-such-gh");
    let note = m.remote_branch_note("api", "feat", &missing).unwrap();
    assert!(note
        .message
        .starts_with("couldn't check for a PR on feat ("));

    // Not on origin (e.g. GitHub already deleted it): nothing to say.
    let gh = fake_gh(&fx, "gh-auto2", "42", "true", false);
    assert_eq!(m.remote_branch_note("api", "gone", &gh), None);
}
