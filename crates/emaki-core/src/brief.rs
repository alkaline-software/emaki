//! Programs started to be asked one thing and let go: an agent for what it offers in a folder, or for what is left of a plan. Each ends by itself once answered. One that has not answered as the app quits is ended with the rest (`end_all`), or it would stay behind with nobody to hear it.

use std::cell::RefCell;
use std::process::Child;
use std::sync::Mutex;

/// Those running, and whether the app is at its end: one started then is ended at once.
static RUNNING: Mutex<(Vec<u32>, bool)> = Mutex::new((Vec::new(), false));

thread_local! {
    /// What this thread started, while it asks.
    static MINE: RefCell<Option<Vec<u32>>> = const { RefCell::new(None) };
}

struct Asking(Option<Vec<u32>>);

impl Drop for Asking {
    fn drop(&mut self) {
        let mine = MINE.with(|m| m.replace(self.0.take())).unwrap_or_default();
        crate::held(&RUNNING).0.retain(|pid| !mine.contains(pid));
    }
}

/// What is started in `ask`, on this thread, is one of them until it returns.
pub fn during<R>(ask: impl FnOnce() -> R) -> R {
    let _asking = Asking(MINE.with(|m| m.replace(Some(Vec::new()))));
    ask()
}

/// A program just started, where it is one of them.
pub(crate) fn note(child: &Child) {
    let pid = child.id();
    if !MINE.with(|m| m.borrow_mut().as_mut().map(|mine| mine.push(pid)).is_some()) {
        return;
    }
    let mut running = crate::held(&RUNNING);
    if running.1 {
        end(pid);
    } else {
        running.0.push(pid);
    }
}

/// The app quits: whichever still runs is ended.
pub fn end_all() {
    let mut running = crate::held(&RUNNING);
    running.1 = true;
    running.0.drain(..).for_each(end);
}

/// Only one that is still a child of ours: a number let go is soon another program's.
#[cfg(unix)]
fn end(pid: u32) {
    let pid = pid as i32;
    if crate::peer::is_child(pid) {
        // SAFETY: a signal to a child of this process.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

/// Its way in shuts as the app ends, and each ends at that.
#[cfg(not(unix))]
fn end(_: u32) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// What was answered is let be, and what still runs at the end goes, as does one started after.
    #[test]
    fn what_has_not_answered_goes_with_the_app() {
        let start = || crate::process::command("/bin/sleep").arg("30").spawn().unwrap();
        let mut free = start();
        note(&free);
        assert!(crate::held(&RUNNING).0.is_empty());
        let asks = std::thread::spawn(move || {
            during(|| {
                let mut child = start();
                note(&child);
                child.wait().unwrap()
            })
        });
        while crate::held(&RUNNING).0.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        end_all();
        assert!(!asks.join().unwrap().success());
        let late = during(|| {
            let mut child = start();
            note(&child);
            child.wait().unwrap()
        });
        assert!(!late.success() && crate::held(&RUNNING).0.is_empty());
        assert!(free.try_wait().unwrap().is_none());
        free.kill().unwrap();
        free.wait().unwrap();
    }
}
