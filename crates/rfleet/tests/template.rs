mod common;

use std::fs;

use common::Fixture;
use rfleet::{Error, Mirror};

fn mirror_with_api(fx: &Fixture) -> Mirror {
    let url = fx.remote("api");
    let mut mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    mirror.add_repo(&url).unwrap();
    mirror
}

#[test]
fn init_creates_template_once() {
    let fx = Fixture::new();
    let mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    assert!(mirror.init_template("backend").unwrap().created());

    let path = fx.mirror_dir().join(".rfleet/templates/backend.toml");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("[template]") && text.contains("name = \"backend\""));

    assert!(!mirror.init_template("backend").unwrap().created());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn add_repo_once_then_ls_and_describe() {
    let fx = Fixture::new();
    let mirror = mirror_with_api(&fx);
    mirror.init_template("b").unwrap();
    let mut a = mirror.init_template("a").unwrap().into_inner();

    mirror.add_template_repo(&mut a, "api").unwrap();
    mirror.add_template_repo(&mut a, "api").unwrap();

    assert_eq!(mirror.templates().unwrap(), ["a", "b"]);
    assert_eq!(mirror.template("a").unwrap().repos, ["api"]);
    let text = fs::read_to_string(fx.mirror_dir().join(".rfleet/templates/a.toml")).unwrap();
    assert_eq!(text.matches("[[repo]]").count(), 1);
}

#[test]
fn rejects_unknown_template_and_repo() {
    let fx = Fixture::new();
    let mirror = mirror_with_api(&fx);
    assert!(matches!(
        mirror.template("nope"),
        Err(Error::UnknownTemplate(_))
    ));

    let mut t = mirror.init_template("t").unwrap().into_inner();
    let before = fs::read_to_string(fx.mirror_dir().join(".rfleet/templates/t.toml")).unwrap();
    assert!(matches!(
        mirror.add_template_repo(&mut t, "ghost"),
        Err(Error::UnknownRepo(_))
    ));
    let after = fs::read_to_string(fx.mirror_dir().join(".rfleet/templates/t.toml")).unwrap();
    assert_eq!(before, after);
    assert!(t.repos.is_empty());
}

#[test]
fn rejects_path_like_template_names() {
    let fx = Fixture::new();
    let mirror = Mirror::init(fx.mirror_dir()).unwrap().into_inner();
    assert!(matches!(
        mirror.init_template("../escape"),
        Err(Error::Invalid { .. })
    ));
}
