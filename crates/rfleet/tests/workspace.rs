mod common;

use std::fs;

use common::{git, Fixture};
use rfleet::{Added, Error, Mirror, Mode, RepoKind, Resume, Workspace};

/// Mirror with repos `api` and `web`.
fn mirror(fx: &Fixture) -> Mirror {
    let api = fx.remote("api");
    let web = fx.remote("web");
    let mut m = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    m.add_repo(&api).unwrap();
    m.add_repo(&web).unwrap();
    m
}

fn workspace(fx: &Fixture, name: &str) -> Workspace {
    mirror(fx).init_workspace(name).unwrap().into_inner()
}

fn kind(ws: &Workspace, name: &str) -> RepoKind {
    ws.repos().iter().find(|r| r.name == name).unwrap().kind
}

#[test]
fn init_creates_workspace_file_once() {
    let fx = Fixture::new();
    let init = mirror(&fx).init_workspace("feat").unwrap();
    assert!(init.created());
    let ws = init.into_inner();
    assert_eq!(ws.dir(), fx.root().join("dev-sandbox/workspaces/feat"));

    let path = ws.dir().join(".rfleet/workspace.toml");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("name = \"feat\""));
    assert!(text.contains(&format!("manifest_dir = \"{}\"", fx.mirror_dir().display())));

    assert!(!mirror_reopen(&fx).init_workspace("feat").unwrap().created());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

fn mirror_reopen(fx: &Fixture) -> Mirror {
    Mirror::open(fx.mirror_dir()).unwrap()
}

#[test]
fn add_repo_links_to_mirror_and_is_idempotent() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    assert_eq!(ws.add_repo("api", Mode::Link, None).unwrap(), Added::Linked);

    let link = ws.dir().join("api");
    assert_eq!(fs::read_link(&link).unwrap(), fx.mirror_dir().join("api"));
    assert_eq!(kind(&ws, "api"), RepoKind::Symlink);

    assert_eq!(
        ws.add_repo("api", Mode::Link, None).unwrap(),
        Added::AlreadyPresent
    );
    assert_eq!(ws.repos().len(), 1);
}

#[test]
fn add_unknown_repo_fails_and_creates_nothing() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    assert!(matches!(
        ws.add_repo("ghost", Mode::Link, None),
        Err(Error::UnknownRepo(_))
    ));
    assert!(!ws.dir().join("ghost").exists());
    assert!(ws.repos().is_empty());
}

#[test]
fn discover_from_anywhere_inside_including_symlinked_repo() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Link, None).unwrap();
    let deep = ws.dir().join("notes/a/b");
    fs::create_dir_all(&deep).unwrap();

    for start in [deep, ws.dir().join("api")] {
        let found = Workspace::discover(&start).unwrap();
        assert_eq!(found.name(), "feat");
        assert_eq!(found.mirror().dir(), fx.mirror_dir());
    }
    // Mirror commands work from inside a workspace too.
    assert_eq!(
        Mirror::discover(ws.dir(), None).unwrap().dir(),
        fx.mirror_dir()
    );

    assert!(matches!(
        Workspace::discover(fx.mirror_dir()),
        Err(Error::NotInWorkspace(_))
    ));
}

#[test]
fn edit_replaces_symlink_with_worktree_on_workspace_branch() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Link, None).unwrap();

    assert_eq!(ws.edit("api", None, Resume::No).unwrap(), Added::Worktree);
    let path = ws.dir().join("api");
    assert!(!path.is_symlink());
    assert_eq!(git(&path, &["branch", "--show-current"]), "feat");
    assert_eq!(
        kind(&Workspace::discover(ws.dir()).unwrap(), "api"),
        RepoKind::Worktree
    );

    assert_eq!(
        ws.edit("api", None, Resume::No).unwrap(),
        Added::AlreadyPresent
    );
}

#[test]
fn edit_refuses_a_stale_branch_locally_or_on_origin() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Link, None).unwrap();
    let clone = fx.mirror_dir().join("api");

    git(&clone, &["branch", "feat"]);
    let err = ws.edit("api", None, Resume::No).unwrap_err();
    assert!(
        matches!(
            &err,
            Error::BranchExists {
                where_: "locally",
                ..
            }
        ),
        "{err}"
    );
    assert!(err
        .to_string()
        .contains("delete it or pick another name with --worktree-name"));
    assert!(ws.dir().join("api").is_symlink(), "symlink put back");
    assert_eq!(kind(&ws, "api"), RepoKind::Symlink);

    git(&clone, &["push", "-q", "origin", "feat"]);
    git(&clone, &["branch", "-D", "feat"]);
    assert!(matches!(
        ws.edit("api", None, Resume::No),
        Err(Error::BranchExists {
            where_: "on origin",
            ..
        })
    ));
}

#[test]
fn edit_ignores_a_branch_deleted_on_origin() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    let clone = fx.mirror_dir().join("api");
    git(&clone, &["push", "-q", "origin", "main:feat"]);
    git(&clone, &["fetch", "-q", "origin"]);
    let bare = fx.root().join("remotes/api.git");
    git(&bare, &["branch", "-D", "feat"]); // GitHub's auto-delete

    ws.add_repo("api", Mode::Edit, None).unwrap();
    assert_eq!(kind(&ws, "api"), RepoKind::Worktree);
}

#[test]
fn add_repo_edit_creates_worktree_directly() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    assert_eq!(
        ws.add_repo("api", Mode::Edit, None).unwrap(),
        Added::Worktree
    );
    assert_eq!(
        git(&ws.dir().join("api"), &["branch", "--show-current"]),
        "feat"
    );
    assert_eq!(kind(&ws, "api"), RepoKind::Worktree);
}

#[test]
fn workspace_named_like_default_branch_cannot_edit() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "main");
    ws.add_repo("api", Mode::Link, None).unwrap();
    assert!(matches!(
        ws.edit("api", None, Resume::No),
        Err(Error::Invalid { .. })
    ));
    assert!(ws.dir().join("api").is_symlink(), "symlink restored");
    assert_eq!(kind(&ws, "api"), RepoKind::Symlink);
}

#[test]
fn apply_template_adds_each_repo_and_keeps_existing() {
    let fx = Fixture::new();
    let m = mirror(&fx);
    let mut t = m.init_template("full").unwrap().into_inner();
    m.add_template_repo(&mut t, "api").unwrap();
    m.add_template_repo(&mut t, "web").unwrap();

    let mut ws = m.init_workspace("feat").unwrap().into_inner();
    ws.add_repo("api", Mode::Link, None).unwrap();
    let result = ws.apply_template(&t, Mode::Edit).unwrap();
    assert_eq!(
        result,
        [
            ("api".into(), Added::AlreadyPresent),
            ("web".into(), Added::Worktree)
        ]
    );
    assert_eq!(kind(&ws, "api"), RepoKind::Symlink);
    assert_eq!(kind(&ws, "web"), RepoKind::Worktree);
}

#[test]
fn git_runs_in_worktrees_and_optionally_links() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Edit, None).unwrap();
    ws.add_repo("web", Mode::Link, None).unwrap();
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    let mut seen = Vec::new();
    let r = ws
        .git(&args(&["status", "-s"]), false, false, |n| {
            seen.push(n.to_string())
        })
        .unwrap();
    assert_eq!(
        (r.ok, r.skipped_links, seen),
        (
            vec!["api".to_string()],
            vec!["web".to_string()],
            vec!["api".to_string()]
        )
    );

    let r = ws
        .git(&args(&["status", "-s"]), true, false, |_| {})
        .unwrap();
    assert_eq!(r.ok, ["api", "web"]);

    let r = ws
        .git(&args(&["no-such-command"]), true, false, |_| {})
        .unwrap();
    assert_eq!(r.failed, ["api", "web"]);
}

#[test]
fn symlink_repo_for_names_only_listed_symlinks_inside_the_workspace() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Link, None).unwrap();
    ws.add_repo("web", Mode::Edit, None).unwrap();
    let d = ws.dir().to_path_buf();
    let mirror_api = fx.mirror_dir().join("api/src/x.rs");

    for (path, want) in [
        (d.join("api/src/x.rs"), Some("api")),
        (d.join("api"), Some("api")),
        (d.join("web/../api/new.rs"), Some("api")),
        (d.join("web/src/x.rs"), None), // worktree
        (d.join("CLAUDE.md"), None),    // workspace folder itself
        (d.join(".rfleet/workspace.toml"), None),
        (d.join("scratch/notes.md"), None), // not listed
        (d.join("api/../web/x.rs"), None),
        (mirror_api, None), // mirror clone: not managed
        (fx.root().join("elsewhere/x"), None),
    ] {
        assert_eq!(ws.symlink_repo_for(&path), want, "{}", path.display());
    }
}

#[test]
fn discover_resolves_dot_dot() {
    let fx = Fixture::new();
    let ws = workspace(&fx, "feat");
    let found = Workspace::discover(ws.dir().join("x/../.rfleet")).unwrap();
    assert_eq!(found.dir(), ws.dir());
}

#[test]
fn workspaces_lists_only_workspace_dirs_sorted() {
    let fx = Fixture::new();
    assert!(
        mirror(&fx).workspaces().unwrap().is_empty(),
        "missing base dir"
    );

    for name in ["zeta", "alpha"] {
        mirror_reopen(&fx).init_workspace(name).unwrap();
    }
    let base = mirror_reopen(&fx).workspace_base_dir().to_path_buf();
    fs::create_dir_all(base.join("not-a-workspace")).unwrap();

    let list = mirror_reopen(&fx).workspaces().unwrap();
    let got: Vec<_> = list.iter().map(|w| (w.name(), w.dir())).collect();
    assert_eq!(
        got,
        [
            ("alpha", base.join("alpha").as_path()),
            ("zeta", base.join("zeta").as_path())
        ]
    );
}

#[test]
fn display_name_sets_replaces_and_clears() {
    let fx = Fixture::new();
    let mut ws = workspace(&fx, "feat");
    ws.add_repo("api", Mode::Link, None).unwrap();
    let path = ws.dir().join(".rfleet/workspace.toml");
    let before = fs::read_to_string(&path).unwrap();
    assert!(!before.contains("display_name"));
    assert_eq!(ws.display_name(), "feat");

    ws.set_display_name(Some("Sol → rfleet")).unwrap();
    ws.set_display_name(Some("Login fix")).unwrap();
    let ws = Workspace::discover(ws.dir()).unwrap();
    assert_eq!(ws.display_name(), "Login fix");
    assert_eq!(ws.name(), "feat");
    assert_eq!(ws.repos().len(), 1);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("display_name = \"Login fix\""));

    let mut ws = ws;
    ws.set_display_name(None).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert_eq!(
        Workspace::discover(ws.dir()).unwrap().display_name(),
        "feat"
    );
}
