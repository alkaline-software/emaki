//! What the files tree does to the disk, kept so it can be taken back
//! and done again: making, renaming, moving, copying in, removing.
//!
//! Every one of them is a list of moves, a path before and a path after,
//! where one of the two may be in the holding folder: a file removed is
//! moved there and not thrown away, and a file made or copied in has a
//! place there to go back to. Taking a thing back is its moves the other
//! way round, last first; doing it again is the moves as they were. So
//! nothing here deletes anything. What is in the holding folder and can
//! no longer be reached by either key is handed back to the caller, who
//! puts it in the system's trash.

use std::path::{Path, PathBuf};

/// What was done, for the words that say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Made,
    Renamed,
    Moved,
    Copied,
    Removed,
}

/// One thing done: its kind and its moves, each from where a path was
/// before to where it was after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Op {
    pub kind: Kind,
    pub moves: Vec<(PathBuf, PathBuf)>,
}

/// The things done and the things taken back, newest last, and the
/// folder what is out of the tree is held in.
#[derive(Debug)]
pub struct Journal {
    hold: PathBuf,
    done: Vec<Op>,
    undone: Vec<Op>,
    next: u64,
}

/// How many things done are kept to take back.
const MOST: usize = 100;

/// Whether `where_now` can answer here, and so whether a file is worth
/// holding open to follow. Windows cannot, and there a folder is not let
/// be renamed while a file in it is open: held, the file's folder could
/// not be renamed by the agent or the person at all.
pub const CAN_FOLLOW: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// Where an open file is now, as the system knows it: a file renamed or
/// moved, or a folder over it renamed, by another program (the agent, the
/// Finder) is still the file the handle has open. macOS asks the handle
/// (`F_GETPATH`), Linux its entry in `/proc/self/fd`. None on Windows,
/// where a file moved by another program is found again only when opened
/// again, and for a file no longer anywhere.
pub fn where_now(file: &std::fs::File) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::io::AsRawFd;
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
            return None;
        }
        let end = buf.iter().position(|b| *b == 0)?;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..end])))
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
        // A file removed is named "<path> (deleted)" there.
        (!path.to_string_lossy().ends_with(" (deleted)")).then_some(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = file;
        None
    }
}

/// The folder or file that moved, when `old` is now `new`: the two less
/// the names they end in together. A file renamed is itself; a folder
/// over it renamed or moved is that folder, so what else is under it can
/// follow too.
pub fn what_moved(old: &Path, new: &Path) -> (PathBuf, PathBuf) {
    let (mut from, mut to) = (old.to_path_buf(), new.to_path_buf());
    while from.file_name().is_some() && from.file_name() == to.file_name() && from.parent().is_some() && to.parent().is_some() {
        from.pop();
        to.pop();
    }
    (from, to)
}

/// Move a file or a folder to a path nothing is at. Its folder is made
/// when it is not there. Across two volumes it is not moved: a rename is
/// all this does, so nothing is ever half copied.
pub fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(from).is_err() {
        return Err(format!("{} is no longer there", name(from)));
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} is already there", name(to)));
    }
    // In a remote computer's copy, the move is made there too: a move,
    // the trash, or the thing sent (`remote_files::moved`).
    crate::remote_files::moved(from, to, || {
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::rename(from, to).map_err(|e| e.to_string())
    })
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string_lossy().to_string())
}

impl Journal {
    pub fn new(hold: PathBuf) -> Self {
        Journal { hold, done: Vec::new(), undone: Vec::new(), next: 0 }
    }

    /// A free place in the holding folder for something of this name.
    /// Nothing is made there until something is moved to it.
    pub fn slot(&mut self, of: &Path) -> PathBuf {
        loop {
            self.next += 1;
            let at = self.hold.join(format!("{}-{}", std::process::id(), self.next));
            if !at.exists() {
                return at.join(of.file_name().unwrap_or_default());
            }
        }
    }

    fn held(&self, path: &Path) -> bool {
        path.starts_with(&self.hold)
    }

    /// What of an op is in the holding folder now.
    fn holds(&self, op: &Op) -> Vec<PathBuf> {
        op.moves.iter().flat_map(|(a, b)| [a, b]).filter(|p| self.held(p) && std::fs::symlink_metadata(p).is_ok()).cloned().collect()
    }

    /// A thing has been done. What was taken back before it cannot be
    /// done again, and the oldest thing done falls off a full list: what
    /// either holds is returned, for the trash.
    pub fn record(&mut self, op: Op) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::mem::take(&mut self.undone).iter().flat_map(|old| self.holds(old)).collect();
        self.done.push(op);
        while self.done.len() > MOST {
            let old = self.done.remove(0);
            out.extend(self.holds(&old));
        }
        out
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Run moves one way. One that fails puts back those already run,
    /// so a thing is taken back whole or not at all.
    fn run(moves: &[(PathBuf, PathBuf)]) -> Result<(), String> {
        for (ix, (from, to)) in moves.iter().enumerate() {
            if let Err(why) = move_path(from, to) {
                for (from, to) in moves[..ix].iter().rev() {
                    let _ = move_path(to, from);
                }
                return Err(why);
            }
        }
        Ok(())
    }

    /// Take the last thing done back. None with nothing to take back.
    /// One that cannot be (a file since changed places, a name since
    /// taken) is left as it is, forgotten, and the reason said, with
    /// what it holds returned for the trash.
    pub fn undo(&mut self) -> Option<Result<Op, (String, Vec<PathBuf>)>> {
        let op = self.done.pop()?;
        let back: Vec<(PathBuf, PathBuf)> = op.moves.iter().rev().map(|(before, after)| (after.clone(), before.clone())).collect();
        Some(match Self::run(&back) {
            Ok(()) => {
                self.undone.push(op.clone());
                Ok(op)
            }
            Err(why) => Err((why, self.holds(&op))),
        })
    }

    /// Do the last thing taken back again.
    pub fn redo(&mut self) -> Option<Result<Op, (String, Vec<PathBuf>)>> {
        let op = self.undone.pop()?;
        Some(match Self::run(&op.moves) {
            Ok(()) => {
                self.done.push(op.clone());
                Ok(op)
            }
            Err(why) => Err((why, self.holds(&op))),
        })
    }

    /// Everything in a holding folder, with nothing kept of what it was:
    /// what a launch finds left by the one before, and what a quit
    /// leaves. For the trash. The folders they stood in are removed.
    pub fn leftovers(hold: &Path) -> Vec<PathBuf> {
        let Ok(slots) = std::fs::read_dir(hold) else { return Vec::new() };
        // Beside a slot stands what the Trash has of it (the file browser's
        // `held`), which is no thing of its own.
        slots.flatten().filter(|slot| slot.path().extension().is_none()).flat_map(|slot| std::fs::read_dir(slot.path()).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>()).collect()
    }

    /// Forget everything, as at a quit: what is held is returned.
    pub fn close(&mut self) -> Vec<PathBuf> {
        self.done.clear();
        self.undone.clear();
        Self::leftovers(&self.hold)
    }

    /// The holding folder's empty places removed, once what they held
    /// has gone to the trash.
    pub fn tidy(hold: &Path) {
        let Ok(slots) = std::fs::read_dir(hold) else { return };
        for slot in slots.flatten() {
            let _ = std::fs::remove_dir(slot.path());
        }
    }
}
