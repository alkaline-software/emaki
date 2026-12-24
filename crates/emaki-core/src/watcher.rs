//! File watching over every agent's data roots. Events are coalesced per path
//! and delivered on a channel; the app decides what to do with them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

pub struct Watcher {
    _inner: RecommendedWatcher,
    pub events: Receiver<PathBuf>,
}

impl Watcher {
    /// Watch `roots` (those that exist) and emit changed `.jsonl` paths, each
    /// at most once per `debounce`.
    pub fn start(roots: &[PathBuf], debounce: Duration) -> notify::Result<Watcher> {
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<notify::Event>>();
        let mut inner = notify::recommended_watcher(move |ev| {
            let _ = raw_tx.send(ev);
        })?;
        for root in roots {
            if root.is_dir() {
                let _ = inner.watch(root, RecursiveMode::Recursive);
            }
        }
        let (tx, rx): (Sender<PathBuf>, Receiver<PathBuf>) = mpsc::channel();
        thread::Builder::new()
            .name("emaki-watcher".into())
            .spawn(move || {
                let mut last: HashMap<PathBuf, Instant> = HashMap::new();
                // Changed again too soon after it was told: told once that
                // is over, or the last write of a burst was never heard of.
                let mut owed: HashMap<PathBuf, Instant> = HashMap::new();
                loop {
                    let ev = match owed.values().min() {
                        None => raw_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                        Some(due) => raw_rx.recv_timeout(due.saturating_duration_since(Instant::now())),
                    };
                    let now = Instant::now();
                    let mut paths = match ev {
                        Ok(Ok(ev)) => ev.paths,
                        Ok(Err(_)) | Err(RecvTimeoutError::Timeout) => Vec::new(),
                        Err(RecvTimeoutError::Disconnected) => return,
                    };
                    paths.retain(|p| interesting(p));
                    paths.retain(|p| match last.get(p).map(|t| *t + debounce).filter(|due| *due > now) {
                        Some(due) => {
                            owed.insert(p.clone(), due);
                            false
                        }
                        None => true,
                    });
                    paths.extend(owed.iter().filter(|(_, due)| **due <= now).map(|(p, _)| p.clone()));
                    for path in paths {
                        owed.remove(&path);
                        last.insert(path.clone(), now);
                        if tx.send(path).is_err() {
                            return;
                        }
                    }
                    if last.len() > 4096 {
                        if let Some(cutoff) = now.checked_sub(Duration::from_secs(60)) {
                            last.retain(|_, t| *t > cutoff);
                        }
                    }
                }
            })
            .ok();
        Ok(Watcher { _inner: inner, events: rx })
    }
}

fn interesting(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()), Some("jsonl") | Some("json") | Some("txt"))
}

/// A folder with all that is in it, followed where the system says what is written there: a Mac's own disk. On another machine's disk nothing is said, and on the other systems each folder inside takes a watch of its own, of which a person has only so many: whoever shows the folder looks for itself there.
pub struct Follow {
    root: PathBuf,
    /// The root as the system spells it, past every link.
    real: PathBuf,
    seen: std::sync::Arc<std::sync::Mutex<HashSet<PathBuf>>>,
    _inner: RecommendedWatcher,
}

/// More folders than this written in between two looks are told as the root alone.
const FOLDERS_MOST: usize = 1024;

impl Follow {
    /// `root`, and `beside`, folders elsewhere that say something of it (a worktree's git folder).
    pub fn start(root: &Path, beside: &[PathBuf]) -> Option<Follow> {
        if !own_disk(root) || crate::remote_files::place_of(root).is_some() {
            return None;
        }
        let real = root.canonicalize().ok()?;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(HashSet::new()));
        let (told, top) = (std::sync::Arc::clone(&seen), real.clone());
        let mut inner = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            let mut told = told.lock().unwrap_or_else(|e| e.into_inner());
            match ev {
                Ok(ev) if ev.kind.is_access() => {}
                Ok(ev) if !ev.need_rescan() => told.extend(ev.paths.iter().filter(|p| says_something(p)).filter_map(|p| p.parent()).map(Path::to_path_buf)),
                _ => {
                    told.insert(top.clone());
                }
            }
            if told.len() > FOLDERS_MOST {
                told.clear();
                told.insert(top.clone());
            }
        })
        .ok()?;
        inner.watch(&real, RecursiveMode::Recursive).ok()?;
        for dir in beside {
            let _ = inner.watch(dir, RecursiveMode::Recursive);
        }
        Some(Follow { root: root.to_path_buf(), real, seen, _inner: inner })
    }

    /// The folders something was written in since this was last asked, spelled as the root was.
    pub fn take(&self) -> Vec<PathBuf> {
        let seen = std::mem::take(&mut *self.seen.lock().unwrap_or_else(|e| e.into_inner()));
        seen.into_iter().map(|p| p.strip_prefix(&self.real).map(|rest| self.root.join(rest)).unwrap_or(p)).collect()
    }
}

/// Whether what was written there is worth a look. In git's own folder its objects are not, written before what names them, nor its locks and the copies of its index a question here makes, which go as soon as they come.
fn says_something(path: &Path) -> bool {
    let mut parts = path.components().map(|c| c.as_os_str());
    if !parts.any(|c| c == ".git") {
        return true;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    parts.next().is_none_or(|c| c != "objects") && !name.ends_with(".lock") && !name.starts_with("emaki-index-")
}

#[cfg(target_os = "macos")]
fn own_disk(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    unsafe { libc::statfs(path.as_ptr(), &mut st) == 0 && st.f_flags & libc::MNT_LOCAL as u32 != 0 }
}

#[cfg(not(target_os = "macos"))]
fn own_disk(_path: &Path) -> bool {
    false
}

/// Files written while they are held open. The Mac's file events say nothing of a write until the file is closed, and Codex holds its session's open for as long as it runs: each such file is watched by itself. The other systems tell of every write, and there this is empty.
pub struct Held {
    #[cfg(target_os = "macos")]
    queue: std::os::fd::OwnedFd,
    #[cfg(target_os = "macos")]
    files: std::sync::Mutex<HashMap<PathBuf, std::fs::File>>,
}

#[cfg(target_os = "macos")]
impl Held {
    pub fn new() -> Option<Held> {
        use std::os::fd::FromRawFd;
        let queue = unsafe { libc::kqueue() };
        (queue >= 0).then(|| Held { queue: unsafe { std::os::fd::OwnedFd::from_raw_fd(queue) }, files: Default::default() })
    }

    /// Watch these and no others.
    pub fn keep(&self, want: &HashSet<PathBuf>) {
        use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
        let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        // A file closed is taken off the queue with it.
        files.retain(|p, _| want.contains(p));
        for p in want {
            if files.contains_key(p) {
                continue;
            }
            let Ok(f) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_EVTONLY).open(p) else { continue };
            let add = libc::kevent { ident: f.as_raw_fd() as usize, filter: libc::EVFILT_VNODE, flags: libc::EV_ADD | libc::EV_CLEAR, fflags: libc::NOTE_WRITE | libc::NOTE_EXTEND, data: 0, udata: std::ptr::null_mut() };
            if unsafe { libc::kevent(self.queue.as_raw_fd(), &add, 1, std::ptr::null_mut(), 0, std::ptr::null()) } >= 0 {
                files.insert(p.clone(), f);
            }
        }
    }

    /// Wait for any to be written, and say which were.
    pub fn wait(&self) -> Vec<PathBuf> {
        use std::os::fd::AsRawFd;
        let mut told: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
        let n = unsafe { libc::kevent(self.queue.as_raw_fd(), std::ptr::null(), 0, told.as_mut_ptr(), told.len() as i32, std::ptr::null()) };
        let files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        let told = &told[..n.max(0) as usize];
        files.iter().filter(|(_, f)| told.iter().any(|t| t.ident == f.as_raw_fd() as usize)).map(|(p, _)| p.clone()).collect()
    }
}

#[cfg(not(target_os = "macos"))]
impl Held {
    pub fn new() -> Option<Held> {
        None
    }

    pub fn keep(&self, _want: &HashSet<PathBuf>) {}

    pub fn wait(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("emaki-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn what_git_writes_for_itself_is_passed_over() {
        for (path, says) in [("/a/.git/objects/ab/cd", false), ("/a/.git/index.lock", false), ("/a/.git/emaki-index-1-2", false), ("/a/.git/index", true), ("/a/.git/refs/heads/main", true), ("/a/.git/HEAD", true), ("/a/yarn.lock", true), ("/a/objects/b", true)] {
            assert_eq!(says_something(Path::new(path)), says, "{path}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_followed_says_where_something_was_written() {
        let dir = folder("follow");
        std::fs::create_dir_all(dir.join("in/deep")).unwrap();
        let link = dir.with_extension("link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        thread::sleep(Duration::from_millis(300));
        let f = Follow::start(&link, &[]).unwrap();
        thread::sleep(Duration::from_millis(300));
        f.take();
        assert!(f.take().is_empty(), "nothing was written");
        std::fs::write(dir.join("in/deep/a.rs"), "1").unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let mut got = Vec::new();
        while got.is_empty() && Instant::now() < end {
            thread::sleep(Duration::from_millis(50));
            got = f.take();
        }
        assert!(got.contains(&link.join("in/deep")), "{got:?}");
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_write_of_a_burst_is_told() {
        let dir = folder("burst");
        let path = dir.join("a.jsonl");
        let w = Watcher::start(std::slice::from_ref(&dir), Duration::from_millis(250)).unwrap();
        thread::sleep(Duration::from_millis(200));
        let write = |t: &str| std::fs::write(&path, t).unwrap();
        write("1");
        assert!(w.events.recv_timeout(Duration::from_secs(5)).is_ok());
        thread::sleep(Duration::from_millis(60));
        write("12");
        assert!(w.events.recv_timeout(Duration::from_secs(5)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_held_open_tells_of_each_write() {
        let dir = folder("held");
        let path = dir.join("a.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let held = std::sync::Arc::new(Held::new().unwrap());
        held.keep(&[path.clone()].into());
        let (tx, rx) = mpsc::channel();
        let h = std::sync::Arc::clone(&held);
        thread::spawn(move || while tx.send(h.wait()).is_ok() {});
        for _ in 0..3 {
            writeln!(f, "a row").unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(vec![path.clone()]));
        }
        held.keep(&Default::default());
        writeln!(f, "a row").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
