//! Workspaces whose directory is a worktree of the mirror's workspace template repo.
mod common;

use std::fs;

use common::{commit_file, git, Fixture};
use rfleet::{
    Error, Force, Mirror, Mode, Remote, RemoveWorkspace, RepoKind, Resume, Status, Workspace,
};

/// Mirror with `ws-root` (the template repo), `api` and `web`.
fn mirror(fx: &Fixture) -> Mirror {
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    for name in ["ws-root", "api", "web"] {
        m.add_repo(&fx.remote(name)).unwrap();
    }
    m.set_workspace_template("ws-root").unwrap();
    m
}

/// Workspace `feat` with the root, `api` as a worktree and `web` as a symlink.
fn setup(fx: &Fixture) -> Workspace {
    let mut ws = mirror(fx).init_workspace("feat").unwrap().into_inner();
    ws.add_repo("api", Mode::Edit, None).unwrap();
    ws.add_repo("web", Mode::Link, None).unwrap();
    ws
}

fn has_branch(dir: &std::path::Path, branch: &str) -> bool {
    !git(dir, &["branch", "--list", branch]).is_empty()
}

#[test]
fn set_workspace_template_moves_the_flag() {
    let fx = Fixture::new();
    let mut m = mirror(&fx);
    let flags = |m: &Mirror| -> Vec<bool> {
        m.repos()
            .iter()
            .map(|r| r.workspace_template_repo)
            .collect()
    };
    assert_eq!(flags(&m), [true, false, false]);
    m.set_workspace_template("api").unwrap();
    assert_eq!(
        flags(&Mirror::open(fx.mirror_dir()).unwrap()),
        [false, true, false]
    );
    let text = fs::read_to_string(fx.mirror_dir().join(".rfleet/manifest.toml")).unwrap();
    assert_eq!(text.matches("workspace_template_repo = true").count(), 1);

    assert!(matches!(
        m.set_workspace_template("nope"),
        Err(Error::UnknownRepo(_))
    ));
    fs::rename(fx.mirror_dir().join("web"), fx.root().join("web-moved")).unwrap();
    assert!(matches!(
        m.set_workspace_template("web"),
        Err(Error::Invalid { .. })
    ));
    assert_eq!(
        fs::read_to_string(fx.mirror_dir().join(".rfleet/manifest.toml")).unwrap(),
        text
    );
}

#[test]
fn init_makes_the_workspace_a_worktree_with_a_quiet_status() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    let dir = ws.dir().to_path_buf();
    assert_eq!(git(&dir, &["branch", "--show-current"]), "feat");
    assert!(dir.join("README.md").exists() && dir.join(".rfleet/workspace.toml").exists());
    assert_eq!(ws.root(), Some("ws-root"));
    assert_eq!(ws.repo_path("ws-root"), dir);

    // .rfleet/, the worktree member and the symlink member don't show as untracked.
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");

    // Discovery from inside lands on the workspace, and the root lists first.
    let found = Workspace::discover(dir.join("api")).unwrap();
    let kinds: Vec<_> = found
        .repos()
        .iter()
        .map(|r| (r.name.as_str(), r.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("ws-root", RepoKind::Root),
            ("api", RepoKind::Worktree),
            ("web", RepoKind::Symlink)
        ]
    );
}

#[test]
fn root_gets_a_status_and_runs_git_first() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    let states = ws.repo_states().unwrap();
    assert_eq!(states[0].status, Status::CleanWorktree);

    fs::write(ws.dir().join("CLAUDE.md"), "x").unwrap();
    assert_eq!(ws.repo_state("ws-root").unwrap().status, Status::LocalDirty);

    let mut seen = vec![];
    let args = ["status", "-s"].map(String::from);
    ws.git(&args, false, false, |r| seen.push(r.to_string()))
        .unwrap();
    assert_eq!(seen, ["ws-root", "api"]);
}

#[test]
fn root_is_refused_by_member_commands() {
    let fx = Fixture::new();
    let mut ws = setup(&fx);
    let root = ws.repo_state("ws-root").unwrap();
    assert!(matches!(
        ws.add_repo("ws-root", Mode::Link, None),
        Err(Error::RootRepo(_))
    ));
    assert!(matches!(
        ws.edit("ws-root", None, Resume::No),
        Err(Error::RootRepo(_))
    ));
    assert!(matches!(
        ws.remove_repo(&root, Force::Yes, Remote::Delete),
        Err(Error::RootRepo(_))
    ));
    let err = ws
        .reset_repo(&root, Force::Yes, Remote::Delete)
        .unwrap_err();
    assert!(err.to_string().contains("rfleet workspace rm"), "{err}");

    let states = ws.repo_states().unwrap();
    let report = ws.reset(&states, Force::No, Remote::Delete).unwrap();
    assert_eq!(report.reset, ["api"], "reset leaves the root alone");
    assert!(ws.dir().join(".git").is_file());
}

#[test]
fn rm_removes_members_then_root_and_its_branch() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    let dir = ws.dir().to_path_buf();
    git(&dir, &["push", "-q", "origin", "feat"]);
    let src = fx.mirror_dir().join("ws-root");
    let states = ws.repo_states().unwrap();

    assert_eq!(
        ws.remove(&states, Force::No, Remote::Delete).unwrap(),
        RemoveWorkspace::Removed
    );
    assert!(!dir.exists());
    assert!(!has_branch(&src, "feat") && !has_branch(&fx.mirror_dir().join("api"), "feat"));
    let bare = fx.root().join("remotes/ws-root.git");
    assert!(!has_branch(&bare, "feat"), "origin branch deleted");
    assert!(git(&src, &["worktree", "list"]).lines().count() == 1);
}

#[test]
fn rm_is_refused_when_the_root_has_unmerged_work() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    commit_file(ws.dir(), "MEMORY.md", "notes", "shared notes");
    let dir = ws.dir().to_path_buf();
    let states = ws.repo_states().unwrap();
    let err = ws.remove(&states, Force::No, Remote::Delete).unwrap_err();
    assert!(
        matches!(&err, Error::Unremovable(b) if b == &[("ws-root".to_string(), Status::LocalOnlyCommittedChanges)]),
        "{err}"
    );
    assert!(dir.join("api").exists() && dir.join("MEMORY.md").exists());
}

#[test]
fn init_refuses_non_empty_dir_or_existing_branch() {
    let fx = Fixture::new();
    let m = mirror(&fx);
    let dir = m.workspace_base_dir().join("feat");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notes.txt"), "x").unwrap();
    assert!(matches!(
        m.clone().init_workspace("feat"),
        Err(Error::NotEmpty(_))
    ));

    git(&fx.mirror_dir().join("ws-root"), &["branch", "other"]);
    let err = m.clone().init_workspace("other").unwrap_err();
    assert!(matches!(err, Error::BranchExists { .. }), "{err}");
    assert!(!m
        .workspace_base_dir()
        .join("other")
        .join(".rfleet")
        .exists());

    // An existing workspace is left as it is.
    let ws = m.clone().init_workspace("ok").unwrap();
    assert!(ws.created());
    assert!(!m.init_workspace("ok").unwrap().created());
}

#[test]
fn without_a_template_repo_init_is_a_plain_dir() {
    let fx = Fixture::new();
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    m.add_repo(&fx.remote("api")).unwrap();
    let ws = m.init_workspace("feat").unwrap().into_inner();
    assert_eq!(ws.root(), None);
    assert!(!ws.dir().join(".git").exists());
}

#[test]
fn init_from_another_repo_roots_on_it_and_leaves_the_manifest() {
    let fx = Fixture::new();
    let m = mirror(&fx);
    let manifest = fx.mirror_dir().join(".rfleet/manifest.toml");
    let before = fs::read_to_string(&manifest).unwrap();

    let ws = m
        .clone()
        .init_workspace_from("feat", "api")
        .unwrap()
        .into_inner();
    assert_eq!(ws.root(), Some("api"));
    assert_eq!(git(ws.dir(), &["branch", "--show-current"]), "feat");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), before);
    assert_eq!(
        Mirror::open(fx.mirror_dir())
            .unwrap()
            .workspace_template()
            .map(|r| r.name.as_str()),
        Some("ws-root")
    );

    // Existing workspace: a no-op, still validated first.
    assert!(!m
        .clone()
        .init_workspace_from("feat", "web")
        .unwrap()
        .created());
    assert!(matches!(
        m.clone().init_workspace_from("feat", "nope"),
        Err(Error::UnknownRepo(_))
    ));
}

#[test]
fn init_from_works_without_a_mirror_template() {
    let fx = Fixture::new();
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    m.add_repo(&fx.remote("api")).unwrap();
    let ws = m.init_workspace_from("feat", "api").unwrap().into_inner();
    assert_eq!(ws.root(), Some("api"));
}

#[test]
fn init_from_an_unknown_or_uncloned_repo_creates_nothing() {
    let fx = Fixture::new();
    let m = mirror(&fx);
    let dir = m.workspace_base_dir().join("feat");
    assert!(matches!(
        m.clone().init_workspace_from("feat", "nope"),
        Err(Error::UnknownRepo(_))
    ));
    fs::remove_dir_all(fx.mirror_dir().join("web")).unwrap(); // in the manifest, clone gone
    assert!(matches!(
        m.clone().init_workspace_from("feat", "web"),
        Err(Error::Invalid { .. })
    ));
    assert!(!dir.exists());
}

#[test]
fn rm_keeping_remote_leaves_the_roots_pushed_branch_on_origin() {
    let fx = Fixture::new();
    let ws = setup(&fx);
    commit_file(ws.dir(), "MEMORY.md", "notes", "shared notes");
    let dir = ws.dir().to_path_buf();
    git(&dir, &["push", "-q", "origin", "feat"]);
    let states = ws.repo_states().unwrap();
    assert_eq!(
        states[0].status,
        Status::UnmergedChangeOnRemote,
        "root's PR is open"
    );

    assert_eq!(
        ws.remove(&states, Force::No, Remote::Keep).unwrap(),
        RemoveWorkspace::Removed
    );
    assert!(!has_branch(&fx.mirror_dir().join("ws-root"), "feat"));
    let bare = fx.root().join("remotes/ws-root.git");
    assert!(has_branch(&bare, "feat"), "origin branch kept");
}
