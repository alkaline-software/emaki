//! A few files watched for a change on the disk by another program: the one
//! showing, and git's index beside it. On a Mac the kernel says so (a
//! kqueue): the thread sleeps until something is written, and nothing runs
//! while nothing changes. A file is often written by putting another in its
//! place, which its own descriptor never hears of again, so the folder it is
//! in is watched too, for what comes and goes in it alone, and every
//! descriptor is opened anew after each change.
//!
//! A folder on another machine tells nobody of a change made there, so
//! whoever asks looks for itself too when its window comes to the front.
//! Elsewhere than on a Mac the thread looks at the files once a second.

use std::path::PathBuf;
use std::time::Duration;

/// What is written at once (a file and its folder, a save in several
/// writes) is told once, this long after its first.
#[cfg(target_os = "macos")]
const TOGETHER: Duration = Duration::from_millis(60);

pub struct Watch {
    #[cfg(target_os = "macos")]
    queue: std::os::fd::RawFd,
    paths: std::sync::Arc<std::sync::Mutex<(Vec<PathBuf>, bool)>>,
}

impl Watch {
    /// Watches nothing yet. `told` is called from the watch's own thread,
    /// and says whether there is still anybody to tell.
    pub fn new(told: impl Fn() -> bool + Send + 'static) -> Option<Watch> {
        let paths = std::sync::Arc::new(std::sync::Mutex::new((Vec::new(), false)));
        #[cfg(target_os = "macos")]
        {
            // SAFETY: a new descriptor, closed by the thread as it ends.
            let queue = unsafe { libc::kqueue() };
            if queue < 0 {
                return None;
            }
            mac::register(queue, mac::ours(libc::EV_ADD | libc::EV_CLEAR, 0));
            let own = paths.clone();
            std::thread::Builder::new().name("file-watch".into()).stack_size(256 << 10).spawn(move || mac::run(queue, &own, &told)).ok()?;
            Some(Watch { queue, paths })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let own = paths.clone();
            std::thread::Builder::new().name("file-watch".into()).spawn(move || looking(&own, &told)).ok()?;
            Some(Watch { paths })
        }
    }

    /// The files watched from now on, in place of those before.
    pub fn on(&self, files: Vec<PathBuf>) {
        {
            let mut held = self.paths.lock().unwrap_or_else(|e| e.into_inner());
            if held.0 == files {
                return;
            }
            held.0 = files;
        }
        self.wake();
    }

    fn wake(&self) {
        #[cfg(target_os = "macos")]
        mac::register(self.queue, mac::ours(0, libc::NOTE_TRIGGER));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.paths.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
        self.wake();
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::fs::File;
    use std::os::fd::{AsRawFd as _, RawFd};
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// The one event that is ours: another list of files, or the end.
    pub fn ours(flags: u16, how: u32) -> libc::kevent {
        libc::kevent { ident: 1, filter: libc::EVFILT_USER, flags, fflags: how, data: 0, udata: std::ptr::null_mut() }
    }

    pub fn register(queue: RawFd, event: libc::kevent) {
        // SAFETY: one event from a live local, and none asked for.
        unsafe { libc::kevent(queue, &event, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
    }

    /// The next event that has come: whether it is of a file, and none
    /// where the wait itself failed.
    fn next(queue: RawFd) -> Option<bool> {
        loop {
            let mut event = ours(0, 0);
            // SAFETY: room for one event in a live local, waited for with no end.
            let n = unsafe { libc::kevent(queue, std::ptr::null(), 0, &mut event, 1, std::ptr::null()) };
            match n {
                1 => return Some(event.filter == libc::EVFILT_VNODE),
                _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {}
                _ => return None,
            }
        }
    }

    fn open(queue: RawFd, path: &Path, of: u32) -> Option<File> {
        // For events alone: a disk may be put away with it open.
        let file = File::options().read(true).custom_flags(libc::O_EVTONLY).open(path).ok()?;
        register(queue, libc::kevent { ident: file.as_raw_fd() as usize, filter: libc::EVFILT_VNODE, flags: libc::EV_ADD | libc::EV_CLEAR, fflags: of, data: 0, udata: std::ptr::null_mut() });
        Some(file)
    }

    fn open_all(queue: RawFd, files: &[PathBuf]) -> Vec<File> {
        let mut folders: Vec<&Path> = files.iter().filter_map(|f| f.parent()).collect();
        folders.sort_unstable();
        folders.dedup();
        let of_file = libc::NOTE_WRITE | libc::NOTE_EXTEND | libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_ATTRIB;
        let own = files.iter().filter_map(|f| open(queue, f, of_file));
        own.chain(folders.into_iter().filter_map(|f| open(queue, f, libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME))).collect()
    }

    pub fn run(queue: RawFd, paths: &Mutex<(Vec<PathBuf>, bool)>, told: &dyn Fn() -> bool) {
        // A descriptor closed takes its event out of the queue with it.
        let mut held: Vec<File> = Vec::new();
        while let Some(of_file) = next(queue) {
            if of_file {
                std::thread::sleep(super::TOGETHER);
            }
            let (files, over) = paths.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if over {
                break;
            }
            drop(std::mem::take(&mut held));
            held = open_all(queue, &files);
            // Opened before it is told, so a change made as it is being
            // looked at is told as well.
            if of_file && !told() {
                break;
            }
        }
        drop(held);
        // SAFETY: the queue is this thread's to end. A `Watch` still there
        // writes to it only its own event, which then goes nowhere.
        unsafe { libc::close(queue) };
    }
}

#[cfg(not(target_os = "macos"))]
fn looking(paths: &std::sync::Mutex<(Vec<PathBuf>, bool)>, told: &dyn Fn() -> bool) {
    let stamp = |p: &PathBuf| std::fs::metadata(p).ok().map(|m| (m.modified().ok(), m.len()));
    let mut was: (Vec<PathBuf>, Vec<Option<(Option<std::time::SystemTime>, u64)>>) = Default::default();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let (files, over) = paths.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if over {
            return;
        }
        let now: Vec<_> = files.iter().map(stamp).collect();
        let changed = was.0 == files && was.1 != now;
        was = (files, now);
        if changed && !told() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_file_written_replaced_and_moved_is_told_and_a_neighbor_is_quiet() {
        let dir = std::env::temp_dir().join(format!("file-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        let beside = dir.join("b.txt");
        std::fs::write(&file, "one").unwrap();
        std::fs::write(&beside, "one").unwrap();
        let (tx, rx) = channel();
        let watch = Watch::new(move || tx.send(()).is_ok()).unwrap();
        watch.on(vec![file.clone()]);
        let soon = Duration::from_secs(4);
        let settle = || {
            std::thread::sleep(Duration::from_millis(if cfg!(target_os = "macos") { 250 } else { 2200 }));
            while rx.try_recv().is_ok() {}
        };
        settle();
        std::fs::write(&file, "two, longer").unwrap();
        assert!(rx.recv_timeout(soon).is_ok(), "written in place");
        settle();
        // As an editor saves: another file put in its place, and then that one written.
        std::fs::write(dir.join("a.tmp"), "three, longer still").unwrap();
        std::fs::rename(dir.join("a.tmp"), &file).unwrap();
        assert!(rx.recv_timeout(soon).is_ok(), "replaced");
        settle();
        std::fs::write(&file, "four").unwrap();
        assert!(rx.recv_timeout(soon).is_ok(), "written after it was replaced");
        settle();
        std::fs::write(&beside, "another file's words").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "a neighbor written in place is nothing of ours");
        std::fs::rename(&file, dir.join("c.txt")).unwrap();
        assert!(rx.recv_timeout(soon).is_ok(), "moved");
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
