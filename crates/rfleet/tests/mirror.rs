mod common;

use std::fs;

use common::{commit_file, git, Fixture};
use rfleet::{AddRepo, Error, Mirror, MirrorStatus};

#[test]
fn init_creates_manifest_once() {
    let fx = Fixture::new();
    let init = Mirror::init(fx.mirror_dir()).unwrap();
    assert!(init.created());
    let manifest = fx.mirror_dir().join(".rfleet/manifest.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(
        text.contains("[manifest]")
            && text.contains("workspace_base_dir = \"../dev-sandbox/workspaces\"")
    );

    let mirror = init.into_inner();
    assert_eq!(
        mirror.workspace_base_dir(),
        fx.root().join("dev-sandbox/workspaces")
    );

    assert!(!Mirror::init(fx.mirror_dir()).unwrap().created());
    assert_eq!(fs::read_to_string(&manifest).unwrap(), text);
}

#[test]
fn add_repo_clones_default_branch_and_records_it() {
    let fx = Fixture::new();
    let url = fx.remote("api");
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();

    assert_eq!(mirror.add_repo(&url).unwrap(), AddRepo::Cloned);
    let clone = fx.mirror_dir().join("api");
    assert_eq!(git(&clone, &["branch", "--show-current"]), "main");

    let reopened = Mirror::open(fx.mirror_dir()).unwrap();
    let repo = reopened.repo("api").unwrap();
    assert_eq!(
        (repo.default_branch.as_str(), repo.remote_url.as_str()),
        ("main", url.as_str())
    );
}

#[test]
fn add_repo_again_refreshes_without_duplicate_entry() {
    let fx = Fixture::new();
    let url = fx.remote("api");
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&url).unwrap();

    commit_file(&fx.seed("api"), "new.txt", "x", "upstream change");
    git(&fx.seed("api"), &["push", "-q", "origin", "main"]);

    assert_eq!(mirror.add_repo(&url).unwrap(), AddRepo::Refreshed);
    assert!(fx.mirror_dir().join("api/new.txt").exists());
    assert_eq!(Mirror::open(fx.mirror_dir()).unwrap().repos().len(), 1);
}

#[test]
fn failed_clone_leaves_no_entry_or_directory() {
    let fx = Fixture::new();
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    let missing = format!("file://{}/remotes/nope.git", fx.root().display());

    assert!(matches!(mirror.add_repo(&missing), Err(Error::Git { .. })));
    assert!(!fx.mirror_dir().join("nope").exists());
    assert!(Mirror::open(fx.mirror_dir()).unwrap().repos().is_empty());
}

#[test]
fn scan_adds_repos_and_worktrees_once_and_skips_originless() {
    let fx = Fixture::new();
    let api = fx.remote("api");
    let web = fx.remote("web");
    let scan = fx.root().join("existing");
    fs::create_dir_all(&scan).unwrap();
    git(&scan, &["clone", "-q", &api, "api"]);
    git(&scan, &["clone", "-q", &web, "web"]);
    // Two worktrees of web: must add web once.
    git(
        &scan.join("web"),
        &["worktree", "add", "-q", "../web-wt1", "-b", "wt1"],
    );
    git(
        &scan.join("web"),
        &["worktree", "add", "-q", "../web-wt2", "-b", "wt2"],
    );
    let lonely = scan.join("lonely");
    fs::create_dir_all(&lonely).unwrap();
    git(&lonely, &["init", "-q"]);

    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    let report = mirror.scan(&scan).unwrap();

    assert_eq!(report.added, ["api", "web"]);
    assert_eq!(report.skipped, [lonely]);
    let names: Vec<_> = mirror.repos().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["api", "web"]);
}

#[test]
fn discover_from_subdirectory_and_fails_outside() {
    let fx = Fixture::new();
    Mirror::init(fx.mirror_dir()).unwrap();
    let deep = fx.mirror_dir().join("a/b/c");
    fs::create_dir_all(&deep).unwrap();
    assert_eq!(
        Mirror::discover(&deep, None).unwrap().dir(),
        fx.mirror_dir()
    );

    let outside = fx.root().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    assert!(matches!(
        Mirror::discover(&outside, None),
        Err(Error::NotInMirror(_))
    ));
}

#[test]
fn discover_falls_back_only_when_the_walk_finds_nothing() {
    let fx = Fixture::new();
    Mirror::init(fx.mirror_dir()).unwrap();
    let other = fx.root().join("other");
    Mirror::init(&other).unwrap();
    let outside = fx.root().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();

    let found = Mirror::discover(&outside, Some(&fx.mirror_dir())).unwrap();
    assert_eq!(found.dir(), fx.mirror_dir());
    // Inside a mirror the walk wins over the fallback.
    let found = Mirror::discover(&other, Some(&fx.mirror_dir())).unwrap();
    assert_eq!(found.dir(), other);

    let bad = Mirror::discover(&outside, Some(&outside));
    assert!(matches!(bad, Err(Error::BadMirrorDir(d)) if d == outside));
}

fn statuses(mirror: &Mirror) -> Vec<(String, MirrorStatus)> {
    mirror
        .repo_states()
        .into_iter()
        .map(|s| (s.name, s.status))
        .collect()
}

#[test]
fn repo_states_track_origin() {
    let fx = Fixture::new();
    let (api, web) = (fx.remote("api"), fx.remote("web"));
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&api).unwrap();
    mirror.add_repo(&web).unwrap();
    let state = &mirror.repo_states()[0];
    assert_eq!(
        (state.origin.as_str(), state.error.as_ref()),
        (api.as_str(), None)
    );
    use MirrorStatus::*;
    let up = |s| ("api".to_string(), s);
    assert_eq!(statuses(&mirror), [up(UpToDate), ("web".into(), UpToDate)]);

    commit_file(&fx.seed("api"), "new.txt", "x", "upstream");
    git(&fx.seed("api"), &["push", "-q", "origin", "main"]);
    assert_eq!(statuses(&mirror)[0], up(BehindOrigin));

    // Ahead wins over behind.
    commit_file(&fx.mirror_dir().join("api"), "local.txt", "x", "local");
    assert_eq!(statuses(&mirror)[0], up(AheadOfOrigin));

    fs::write(fx.mirror_dir().join("api/untracked"), "x").unwrap();
    assert_eq!(statuses(&mirror)[0], up(LocalDirty));
}

#[test]
fn repo_states_keep_going_after_fetch_failure() {
    let fx = Fixture::new();
    let (api, web) = (fx.remote("api"), fx.remote("web"));
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&api).unwrap();
    mirror.add_repo(&web).unwrap();
    git(
        &fx.mirror_dir().join("api"),
        &["remote", "set-url", "origin", "/nonexistent/api.git"],
    );

    let states = mirror.repo_states();
    assert_eq!(states[0].status, MirrorStatus::FetchFailed);
    assert!(states[0].error.as_deref().unwrap().contains("fetch"));
    assert_eq!(states[1].status, MirrorStatus::UpToDate);
}

#[test]
fn git_runs_in_every_clone_and_keeps_going() {
    let fx = Fixture::new();
    let (api, web) = (fx.remote("api"), fx.remote("web"));
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&api).unwrap();
    mirror.add_repo(&web).unwrap();
    commit_file(&fx.seed("web"), "new.txt", "x", "upstream");
    git(&fx.seed("web"), &["push", "-q", "origin", "main"]);

    let mut seen = vec![];
    let args = ["pull", "-q", "origin", "main"].map(String::from);
    let report = mirror
        .git(None, &args, false, |r| seen.push(r.to_string()))
        .unwrap();
    assert_eq!(seen, ["api", "web"]);
    assert_eq!((report.ok.len(), report.failed.len()), (2, 0));
    assert!(fx.mirror_dir().join("web/new.txt").exists());

    // A branch that exists only in web: api fails, web still runs.
    git(&fx.mirror_dir().join("web"), &["branch", "only-web"]);
    let args = ["rev-parse", "--verify", "-q", "only-web"].map(String::from);
    let report = mirror.git(None, &args, false, |_| {}).unwrap();
    assert_eq!(
        (report.ok, report.failed),
        (vec!["web".into()], vec!["api".into()])
    );
}

#[test]
fn git_with_repo_runs_only_in_that_clone() {
    let fx = Fixture::new();
    let (api, web) = (fx.remote("api"), fx.remote("web"));
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&api).unwrap();
    mirror.add_repo(&web).unwrap();

    let mut seen = vec![];
    let args = ["status", "-s"].map(String::from);
    let report = mirror
        .git(Some("web"), &args, false, |r| seen.push(r.to_string()))
        .unwrap();
    assert_eq!(seen, ["web"]);
    assert_eq!(report.ok, ["web"]);

    assert!(matches!(
        mirror.git(Some("ghost"), &args, false, |_| {}),
        Err(rfleet::Error::UnknownRepo(_))
    ));
}

#[test]
fn git_capture_keeps_each_repos_output() {
    let fx = Fixture::new();
    let (api, web) = (fx.remote("api"), fx.remote("web"));
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&api).unwrap();
    mirror.add_repo(&web).unwrap();
    git(&fx.mirror_dir().join("web"), &["branch", "only-web"]);

    let args = ["show-ref", "--verify", "refs/heads/only-web"].map(String::from);
    let report = mirror.git(None, &args, true, |_| {}).unwrap();
    let [api, web] = &report.runs[..] else {
        panic!("{:?}", report.runs)
    };
    assert_eq!((api.repo.as_str(), web.repo.as_str()), ("api", "web"));
    assert_ne!(api.exit_code, Some(0));
    assert!(api.stdout.is_empty() && api.stderr.contains("not a valid ref"));
    assert_eq!(web.exit_code, Some(0));
    assert!(web.stdout.ends_with(" refs/heads/only-web\n") && web.stderr.is_empty());
    assert_eq!(report.failed, ["api"]);
}
