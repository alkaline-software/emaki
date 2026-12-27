//! What is written here to a remote computer's file, and what is said where it
//! does not come to be there. The computer is a folder of this one, reached by
//! an `ssh` of the test's own that runs what it is given, or says the computer
//! does not answer while a file named `down` lies beside it.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emaki_core::remote_files::{self, Trouble};

fn until(what: &str, secs: u64, is: impl Fn() -> bool) {
    let from = Instant::now();
    while !is() {
        assert!(from.elapsed() < Duration::from_secs(secs), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn an_edit_is_there_or_said() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (bin, home, there, down) = (root.join("bin"), root.join("home"), root.join("there"), root.join("down"));
    for d in [&bin, &home.join("state"), &there] {
        std::fs::create_dir_all(d).unwrap();
    }
    let ssh = bin.join("ssh");
    std::fs::write(&ssh, format!("#!/bin/sh\nif [ -e '{}' ]; then echo 'ssh: connect to host mba port 22: Operation timed out' >&2; exit 255; fi\nfor last in \"$@\"; do :; done\nexec /bin/sh -c \"$last\"\n", down.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display()));
    std::env::set_var("EMAKI_HOME", &home);
    std::fs::write(home.join("state/remotes.json"), r#"[{"id": "mba", "name": "MBA", "ways": [{"host": "mba"}]}]"#).unwrap();
    std::fs::write(there.join("a.md"), "one\n").unwrap();
    std::fs::write(there.join("b.md"), "two\n").unwrap();

    let said: Arc<Mutex<Vec<Trouble>>> = Arc::default();
    let hears = Arc::clone(&said);
    remote_files::on_trouble(move |t| hears.lock().unwrap().push(t));
    let last = || said.lock().unwrap().last().cloned();
    let named = |name: &str| there.join(name).to_string_lossy().to_string();

    let copy = remote_files::open(&format!("ssh://mba{}", there.display())).unwrap();
    remote_files::want(&copy);
    until("the folder is copied", 15, || read(&copy.join("a.md")) == "one\n" && read(&copy.join("b.md")) == "two\n");
    // A write is told of once the watcher here has settled.
    std::thread::sleep(Duration::from_millis(500));

    std::fs::write(copy.join("a.md"), "one, here\n").unwrap();
    until("an edit goes there", 15, || read(&there.join("a.md")) == "one, here\n");
    assert_eq!(last(), None);

    // Not to be written there: said, and the next edit goes all the same.
    std::fs::set_permissions(&there, std::fs::Permissions::from_mode(0o555)).unwrap();
    std::fs::write(copy.join("b.md"), "two, here\n").unwrap();
    until("a refusal is said", 15, || matches!(last(), Some(Trouble::Refused { remote, path, why }) if remote == "mba" && path == named("b.md") && !why.is_empty()));
    std::fs::set_permissions(&there, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(copy.join("a.md"), "one, again\n").unwrap();
    until("the link goes on", 15, || read(&there.join("a.md")) == "one, again\n");

    // Out of reach: kept, said once, and there when the computer answers.
    std::fs::write(&down, "").unwrap();
    std::fs::write(copy.join("a.md"), "one, while away\n").unwrap();
    until("the wait is said", 15, || last() == Some(Trouble::Waits { remote: "mba".into(), path: named("a.md") }));
    std::fs::remove_file(&down).unwrap();
    until("what waited goes", 40, || read(&there.join("a.md")) == "one, while away\n");

    // Changed in both places: what is there stands here too, and it is said.
    std::fs::write(&down, "").unwrap();
    // The last said is the wait before this one, which says the same.
    said.lock().unwrap().clear();
    std::fs::write(copy.join("a.md"), "mine\n").unwrap();
    until("it waits again", 15, || last() == Some(Trouble::Waits { remote: "mba".into(), path: named("a.md") }));
    std::fs::write(there.join("a.md"), "theirs, longer\n").unwrap();
    std::fs::remove_file(&down).unwrap();
    until("the change there is said", 60, || last() == Some(Trouble::Changed { remote: "mba".into(), path: named("a.md") }));
    assert_eq!((read(&copy.join("a.md")), read(&there.join("a.md"))), ("theirs, longer\n".into(), "theirs, longer\n".into()));
}
