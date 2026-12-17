//! Pull All Repos' two calls on real repositories, each with a remote
//! of its own on disk: the check of how a branch stands against the
//! remote (`git::behind_remote`), which writes nothing, and the pull
//! (`git::pull_now`).

use std::path::{Path, PathBuf};
use std::process::Command;

use emaki_core::git::{self, PullStop, RemoteNow};

fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).env("GIT_AUTHOR_NAME", "T").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "T").env("GIT_COMMITTER_EMAIL", "t@t").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    run(dir, &["add", "."]);
    run(dir, &["commit", "-qm", text]);
}

/// A bare remote with `main`, a clone to push from, and the clone the
/// tests look at.
fn setup(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let origin = root.join("origin.git");
    std::fs::create_dir_all(&origin).unwrap();
    run(&origin, &["init", "-q", "--bare", "-b", "main"]);
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    run(&other, &["init", "-q", "-b", "main"]);
    commit(&other, "a.txt", "one");
    run(&other, &["remote", "add", "origin", origin.to_str().unwrap()]);
    run(&other, &["push", "-q", "-u", "origin", "main"]);
    run(root, &["clone", "-q", origin.to_str().unwrap(), "mine"]);
    (origin, other, root.join("mine"))
}

#[test]
fn a_clone_as_it_was_made_is_current() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, mine) = setup(dir.path());
    assert_eq!(git::behind_remote(&mine), RemoteNow::Current);
}

#[test]
fn a_push_from_elsewhere_makes_it_behind_and_the_check_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (_, other, mine) = setup(dir.path());
    commit(&other, "a.txt", "two");
    run(&other, &["push", "-q"]);
    let refs_before = run(&mine, &["for-each-ref"]);
    assert_eq!(git::behind_remote(&mine), RemoteNow::Behind);
    assert_eq!(run(&mine, &["for-each-ref"]), refs_before, "nothing fetched");
    assert!(!mine.join(".git/FETCH_HEAD").exists(), "no fetch was made");
    // Fetched and not pulled is still behind.
    run(&mine, &["fetch", "-q"]);
    assert_eq!(git::behind_remote(&mine), RemoteNow::Behind);
    git::pull_now(&mine).unwrap();
    assert_eq!(std::fs::read_to_string(mine.join("a.txt")).unwrap(), "two");
    assert_eq!(git::behind_remote(&mine), RemoteNow::Current);
}

#[test]
fn commits_of_its_own_are_nothing_to_pull() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, mine) = setup(dir.path());
    commit(&mine, "b.txt", "mine");
    assert_eq!(git::behind_remote(&mine), RemoteNow::Current);
}

#[test]
fn nothing_to_pull_from() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(git::behind_remote(&plain), RemoteNow::NotRepo);
    let lone = dir.path().join("lone");
    std::fs::create_dir_all(&lone).unwrap();
    run(&lone, &["init", "-q", "-b", "main"]);
    commit(&lone, "a", "a");
    assert_eq!(git::behind_remote(&lone), RemoteNow::NoUpstream, "no remote");
    let (_, _, mine) = setup(&dir.path().join("x"));
    run(&mine, &["checkout", "-q", "-b", "only-here"]);
    assert_eq!(git::behind_remote(&mine), RemoteNow::NoUpstream, "a branch the remote does not have");
    let head = run(&mine, &["rev-parse", "HEAD"]);
    run(&mine, &["checkout", "-q", &head]);
    assert_eq!(git::behind_remote(&mine), RemoteNow::NoUpstream, "no branch checked out");
}

#[test]
fn a_remote_that_cannot_be_asked_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, _, mine) = setup(dir.path());
    std::fs::remove_dir_all(&origin).unwrap();
    assert_eq!(git::behind_remote(&mine), RemoteNow::Unknown);
    assert!(matches!(git::pull_now(&mine), Err(PullStop::Said(_))));
}

#[test]
fn changes_in_the_way_stop_the_pull_and_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (_, other, mine) = setup(dir.path());
    commit(&other, "a.txt", "two");
    run(&other, &["push", "-q"]);
    std::fs::write(mine.join("a.txt"), "mine, not committed").unwrap();
    match git::pull_now(&mine) {
        Err(PullStop::InTheWay(files)) => assert_eq!(files, vec!["a.txt".to_string()]),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_to_string(mine.join("a.txt")).unwrap(), "mine, not committed");
    assert_eq!(git::behind_remote(&mine), RemoteNow::Behind);
}
