//! Small files of the app's own, written away from the window's thread. A write waits for the disk to have it whole, five milliseconds and more, and most come with a press that sets something moving. Of several to one file while it is written, the last is; what is still to be written is what is read (`now`), and the app's end waits for it (`finish`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use emaki_core::paths;
use serde_json::Value;

/// What each file is to say, with a number that tells one saying from the next, and whether a thread is writing them.
struct Due {
    /// `None` is a file to be taken away.
    files: BTreeMap<PathBuf, (u64, Option<Value>)>,
    said: u64,
    writing: bool,
}

static DUE: Mutex<Due> = Mutex::new(Due { files: BTreeMap::new(), said: 0, writing: false });
static DONE: Condvar = Condvar::new();

fn due() -> MutexGuard<'static, Due> {
    DUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The file is to say this. One that says it already is not written.
pub fn write(file: PathBuf, value: Value) {
    say(file, Some(value));
}

/// The file is to be gone.
pub fn remove(file: PathBuf) {
    say(file, None);
}

fn say(file: PathBuf, value: Option<Value>) {
    let mut d = due();
    d.said += 1;
    let said = d.said;
    d.files.insert(file, (said, value));
    if !std::mem::replace(&mut d.writing, true) {
        drop(d);
        std::thread::spawn(write_all);
    }
}

/// What the file is to say, while it does not yet.
pub fn now(file: &Path) -> Option<Value> {
    due().files.get(file).and_then(|(_, value)| value.clone())
}

/// Waits for what is still to be written, a few seconds at most: wherever the app ends, since a thread at work ends with it.
pub fn finish() {
    let _ = DONE.wait_timeout_while(due(), Duration::from_secs(3), |d| d.writing);
}

fn write_all() {
    let mut d = due();
    while let Some((file, (said, value))) = d.files.iter().next().map(|(file, now)| (file.clone(), now.clone())) {
        drop(d);
        let done = match &value {
            Some(value) => paths::write_json(&file, value).map_err(|e| e.to_string()),
            None => match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            },
        };
        if let Err(e) = done {
            eprintln!("emaki: {}: {e}", file.display());
        }
        d = due();
        if d.files.get(&file).is_some_and(|(now, _)| *now == said) {
            d.files.remove(&file);
        }
    }
    d.writing = false;
    DONE.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What was written last is what is read, whatever the file has yet, and what the file has once waited for. One file's trouble is not another's, and a file that could not be written is at the next saying.
    #[test]
    fn a_file_is_written_away_from_the_window() {
        let dir = std::env::temp_dir().join(format!("emaki-later-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A file where the third's folder should be: the disk takes nothing.
        let (a, b, shut) = (dir.join("a.json"), dir.join("b.json"), dir.join("shut").join("c.json"));
        std::fs::write(dir.join("shut"), "").unwrap();
        let read = |file: &Path| now(file).or_else(|| paths::read_json(file));
        for n in 0..50 {
            write(a.clone(), n.into());
            write(b.clone(), (n * 2).into());
            write(shut.clone(), n.into());
            assert_eq!((read(&a), read(&b)), (Some(n.into()), Some((n * 2).into())));
        }
        finish();
        assert!(now(&a).is_none() && now(&shut).is_none());
        assert_eq!((paths::read_json(&a), paths::read_json(&b)), (Some(49.into()), Some(98.into())));
        std::fs::remove_file(dir.join("shut")).unwrap();
        write(shut.clone(), 49.into());
        finish();
        assert_eq!(paths::read_json(&shut), Some(49.into()));
        // Written and taken away at once, it is gone, and so is one that was there; one that never was is no trouble.
        write(a.clone(), 1.into());
        remove(a.clone());
        remove(b.clone());
        remove(dir.join("never.json"));
        finish();
        assert!(!a.exists() && !b.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
