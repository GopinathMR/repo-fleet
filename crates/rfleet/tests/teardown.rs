mod common;

use std::fs;
use std::path::Path;

use common::{commit_file, git, Fixture};
use rfleet::{Error, Force, Mirror, Mode, RemoveWorkspace, RepoKind, Status, Workspace};

/// Workspace `feat` with `api` as a worktree and `web` as a symlink.
fn setup(fx: &Fixture) -> Workspace {
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    m.add_repo(&fx.remote("api")).unwrap();
    m.add_repo(&fx.remote("web")).unwrap();
    let mut ws = m.init_workspace("feat").unwrap().into_inner();
    ws.add_repo("api", Mode::Edit).unwrap();
    ws.add_repo("web", Mode::Link).unwrap();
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
fn reset_repo_goes_back_to_symlink_and_keeps_branch() {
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

    ws.reset_repo(&state, Force::Yes).unwrap();
    assert!(wt(&ws).is_symlink());
    assert_eq!(ws.repos()[0].kind, RepoKind::Symlink);
    assert!(local_has_branch(&fx, "api", "feat") && remote_has_branch(&fx, "api", "feat"));

    // Editing again picks the branch back up.
    ws.edit("api").unwrap();
    assert!(wt(&ws).join("f.txt").exists());
}

#[test]
fn reset_all_skips_unclean_worktrees() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    ws.edit("web").unwrap();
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
