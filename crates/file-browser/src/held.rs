//! What is deleted is in the system's trash from that moment, where anyone
//! who deletes a file looks for it, and held out of its folder too, so ⌘Z
//! puts it back exactly (`Journal`, whose slots these are).
//!
//! The one in the Trash is a copy, which takes no room: on Apple's disks a
//! copy shares what it was made of. Taken back, that copy leaves the Trash
//! again. Once no key can bring the thing back, the held one goes. Where no
//! copy can be made, the held one goes to the Trash itself then.
//!
//! All of it is done on a thread of its own, one thing after another, so
//! what comes back finds its copy already there, and no window waits.
//! `NSFileManager`'s call and never the Finder, which is asked through a
//! script, sounds for each file and needs the person's leave.
//!
//! Off a Mac nothing is copied, and what is let go of is handed back to the
//! caller for the system's trash.

use std::path::{Path, PathBuf};

/// Beside a slot: the copy on its way to the Trash, and the note of where in
/// the Trash it is.
const COPY: &str = "copy";
const NOTE: &str = "trashed";

/// Just removed, and held at these slots: in the Trash too.
pub fn removed(slots: Vec<PathBuf>) {
    #[cfg(target_os = "macos")]
    work::ask(slots, work::Then::ToTrash);
    #[cfg(not(target_os = "macos"))]
    drop(slots);
}

/// Back where they were, from these slots: out of the Trash.
pub fn came_back(slots: Vec<PathBuf>) {
    #[cfg(target_os = "macos")]
    work::ask(slots, work::Then::FromTrash);
    #[cfg(not(target_os = "macos"))]
    drop(slots);
}

/// No key can bring these back. What the caller has to put in the system's
/// trash itself is returned: all of them off a Mac.
#[must_use]
pub fn let_go(slots: Vec<PathBuf>) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        work::ask(slots, work::Then::LetGo);
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    slots
}

/// Everything in a holding folder that a launch finds left by the one before.
/// A copy on its way to the Trash is no thing of its own.
pub fn leftovers(hold: &Path) -> Vec<PathBuf> {
    let Ok(slots) = std::fs::read_dir(hold) else { return Vec::new() };
    slots.flatten().filter(|slot| slot.path().extension().is_none()).flat_map(|slot| std::fs::read_dir(slot.path()).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>()).collect()
}

/// The holding folder's empty places removed, and what a copy cut off left.
/// Before anything is asked of the thread, as a launch begins.
pub fn tidy(hold: &Path) {
    let Ok(slots) = std::fs::read_dir(hold) else { return };
    for slot in slots.flatten() {
        let at = slot.path();
        match at.extension().and_then(|e| e.to_str()) {
            Some(COPY) => drop(std::fs::remove_dir_all(&at)),
            Some(NOTE) if !at.with_extension("").exists() => drop(std::fs::remove_file(&at)),
            Some(_) => {}
            None => {
                if std::fs::remove_dir(&at).is_ok() {
                    let _ = std::fs::remove_file(at.with_extension(NOTE));
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod work {
    use super::{COPY, NOTE};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;

    #[derive(Clone, Copy)]
    pub(super) enum Then {
        ToTrash,
        FromTrash,
        LetGo,
    }

    pub(super) fn ask(slots: Vec<PathBuf>, then: Then) {
        static WORK: OnceLock<Sender<(Vec<PathBuf>, Then)>> = OnceLock::new();
        if slots.is_empty() {
            return;
        }
        let work = WORK.get_or_init(|| {
            let (tx, rx) = channel::<(Vec<PathBuf>, Then)>();
            let _ = std::thread::Builder::new().name("held".into()).spawn(move || {
                for (slots, then) in rx {
                    for slot in &slots {
                        match then {
                            Then::ToTrash => to_trash(slot),
                            Then::FromTrash => from_trash(slot),
                            Then::LetGo => {
                                if let Err(e) = let_go(slot) {
                                    eprintln!("{} stays held: {e}", slot.display());
                                }
                            }
                        }
                    }
                }
            });
            tx
        });
        let _ = work.send((slots, then));
    }

    /// What the system calls a file itself, which no other has while it is
    /// there: a file that took its name in the Trash since is not it.
    fn mark_of(path: &Path) -> Option<String> {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::symlink_metadata(path).ok().map(|m| format!("{}:{}", m.dev(), m.ino()))
    }

    fn twin(from: &Path, to: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt as _;
        extern "C" {
            fn clonefile(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
        }
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).ok();
        // SAFETY: both are paths ended by a zero, kept through the call.
        c(from).zip(c(to)).is_some_and(|(from, to)| unsafe { clonefile(from.as_ptr(), to.as_ptr(), 0) } == 0)
    }

    fn trashed(path: &Path) -> Result<Option<PathBuf>, String> {
        use objc2_foundation::{NSFileManager, NSString, NSURL};
        objc2::rc::autoreleasepool(|_| {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            let mut at = None;
            NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, Some(&mut at)).map_err(|e| e.localizedDescription().to_string())?;
            Ok(at.and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string())))
        })
    }

    fn gone(path: &Path) -> std::io::Result<()> {
        if path.is_dir() && !path.is_symlink() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
    }

    pub(super) fn to_trash(slot: &Path) {
        let (Some(dir), Some(name)) = (slot.parent(), slot.file_name()) else { return };
        if std::fs::symlink_metadata(slot).is_err() || dir.with_extension(NOTE).exists() {
            return;
        }
        let aside = dir.with_extension(COPY);
        let copy = aside.join(name);
        if std::fs::create_dir_all(&aside).is_ok() && twin(slot, &copy) {
            if let Ok(at) = trashed(&copy) {
                let said = at.and_then(|at| mark_of(&at).map(|mark| format!("{mark}\n{}", at.display()))).unwrap_or_default();
                let _ = std::fs::write(dir.with_extension(NOTE), said);
            }
        }
        let _ = std::fs::remove_dir_all(&aside);
    }

    pub(super) fn from_trash(slot: &Path) {
        let Some(note) = slot.parent().map(|d| d.with_extension(NOTE)) else { return };
        let Ok(said) = std::fs::read_to_string(&note) else { return };
        if let Some((mark, at)) = said.split_once('\n') {
            if mark_of(Path::new(at)).as_deref() == Some(mark) {
                let _ = gone(Path::new(at));
            }
        }
        let _ = std::fs::remove_file(note);
    }

    pub(super) fn let_go(slot: &Path) -> Result<(), String> {
        let Some(dir) = slot.parent() else { return Ok(()) };
        let note = dir.with_extension(NOTE);
        if std::fs::symlink_metadata(slot).is_ok() {
            if note.exists() {
                gone(slot).map_err(|e| e.to_string())?;
            } else {
                trashed(slot)?;
            }
        }
        let _ = std::fs::remove_dir(dir);
        let _ = std::fs::remove_file(note);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold() -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let at = std::env::temp_dir().join(format!("held-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    /// What a crash left: a copy cut off is thrown away and never taken for a
    /// thing of its own, a note whose thing is gone goes, and what is held is
    /// handed back.
    #[test]
    fn a_copy_on_its_way_to_the_trash_is_no_thing_of_its_own() {
        let hold = hold();
        for at in ["1-1", "1-1.copy", "1-3"] {
            std::fs::create_dir_all(hold.join(at)).unwrap();
        }
        std::fs::write(hold.join("1-1/a.txt"), "a").unwrap();
        std::fs::write(hold.join("1-1.copy/a.txt"), "a").unwrap();
        std::fs::write(hold.join("1-1.trashed"), "").unwrap();
        std::fs::write(hold.join("1-2.trashed"), "").unwrap();
        assert_eq!(leftovers(&hold), vec![hold.join("1-1/a.txt")]);
        tidy(&hold);
        let mut left: Vec<String> = std::fs::read_dir(&hold).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["1-1", "1-1.trashed"]);
        // In the Trash already, the held one goes and leaves nothing.
        #[cfg(target_os = "macos")]
        {
            work::let_go(&hold.join("1-1/a.txt")).unwrap();
            assert_eq!(std::fs::read_dir(&hold).unwrap().count(), 0);
        }
        let _ = std::fs::remove_dir_all(hold);
    }

    /// Into the Trash as it is removed and out of it as it comes back, and a
    /// file that has since taken its place there is left alone.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "puts a file in the Trash and takes it out again"]
    fn a_thing_removed_is_in_the_trash_until_it_comes_back() {
        let hold = hold();
        let slot = hold.join("1-1/held test file.txt");
        std::fs::create_dir_all(slot.parent().unwrap()).unwrap();
        std::fs::write(&slot, "a").unwrap();
        let there = || std::fs::read_to_string(hold.join("1-1.trashed")).ok().and_then(|n| n.split_once('\n').map(|(_, at)| PathBuf::from(at)));
        work::to_trash(&slot);
        let at = there().unwrap();
        assert!(at.is_file() && slot.is_file() && !hold.join("1-1.copy").exists());
        work::from_trash(&slot);
        assert!(!at.exists() && slot.is_file() && there().is_none());
        work::to_trash(&slot);
        let at = there().unwrap();
        std::fs::remove_file(&at).unwrap();
        std::fs::write(&at, "another").unwrap();
        work::from_trash(&slot);
        let kept = std::fs::read_to_string(&at);
        let _ = std::fs::remove_file(&at);
        assert_eq!(kept.unwrap(), "another");
        let _ = std::fs::remove_dir_all(hold);
    }
}
