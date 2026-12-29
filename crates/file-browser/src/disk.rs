//! A folder of this computer read as the panel shows it, and what the
//! panel does to the disk, kept so it can be taken back and done again:
//! making, renaming, moving, copying in, removing.
//!
//! Every one of them is a list of moves, a path before and a path after,
//! where one of the two may be in the holding folder: a file removed is
//! moved there and not thrown away, and a file copied in has a place there
//! to go back to. Taking a thing back is its moves the other way round,
//! last first; doing it again is the moves as they were. So nothing here
//! deletes anything. What is in the holding folder and can no longer be
//! reached by either key is handed back to the caller, who puts it in the
//! system's trash.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::words::tf;

/// The person's home.
pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// When it was last changed, in seconds since 1970; none unknown.
    pub modified: Option<i64>,
    /// How many bytes a file holds; none for a folder, or unknown.
    pub size: Option<u64>,
}

/// A folder read: where it is (as the computer names it, `~` gone), the
/// computer's home, and what it holds, by name.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub path: String,
    pub home: String,
    pub entries: Vec<Entry>,
}

/// The most of a folder read, so one of a program's own with a million files
/// in it does not hold the panel up. What a person keeps is under it: at
/// 3,000 a folder of photographs or papers lost some with no word of it.
pub const MOST: usize = 50_000;

/// Make a folder named `name` in `path`: its path, as `list` names it.
pub fn make_folder(path: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || (cfg!(windows) && name.contains('\\')) {
        return Err(tf("{name} cannot be a folder's name", &[("name", &name)]));
    }
    let to = Path::new(path).join(name);
    std::fs::create_dir(&to).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { tf("{name} is already there", &[("name", &name)]) } else { e.to_string() })?;
    Ok(to.to_string_lossy().to_string())
}

/// A name for a new folder: `name`, or `name 2` and on where that is `taken`.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") }).find(|n| !taken(n)).unwrap_or_else(|| name.to_string())
}

/// The parent of a folder as `list` names it; none at the top.
pub fn parent(path: &str) -> Option<String> {
    let p = Path::new(path);
    p.parent().map(|q| q.to_string_lossy().to_string()).filter(|q| !q.is_empty() && q != path)
}

/// A folder of this computer read, its home for an empty path.
pub fn list(path: &str) -> Result<Listing, String> {
    let home = home().to_string_lossy().to_string();
    let at = if path.is_empty() || path == "~" { home.clone() } else { path.to_string() };
    let read = std::fs::read_dir(&at).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    for e in read.flatten().filter(|e| !marked_hidden(e)).take(MOST) {
        let name = e.file_name().to_string_lossy().to_string();
        // A link is what it points at; one pointing at nothing is a file.
        let meta = std::fs::metadata(e.path()).or_else(|_| e.metadata());
        let (dir, modified, size) = match &meta {
            Ok(m) => (m.is_dir(), m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64), (!m.is_dir()).then(|| m.len())),
            Err(_) => (false, None, None),
        };
        entries.push(Entry { name, dir, modified, size });
    }
    sort(&mut entries);
    Ok(Listing { path: at, home, entries })
}

/// What no list of a folder's files shows, the opening panel's or the
/// files panel's, whatever ⌘⇧. says: `.git`, and what a system writes in
/// folders for itself. A Mac's: Finder's notes and localized names, a
/// folder's custom icon, a non-Mac disk's `._` twins, a drive's index,
/// change log, trash, versions, icon and Time Machine mark, the home's
/// Trash and text encoding. Windows' (any case): a folder's look, the
/// thumbnail caches, the recycle bin, a drive's restore points, the
/// memory files, the user's settings. Linux's: a disk check's finds, a
/// drive's trash, KDE's folder look.
pub fn left_out(name: &str) -> bool {
    const NAMES: &[&str] = &[
        ".git",
        ".DS_Store",
        ".localized",
        "Icon\r",
        ".Spotlight-V100",
        ".fseventsd",
        ".Trashes",
        ".TemporaryItems",
        ".DocumentRevisions-V100",
        ".VolumeIcon.icns",
        ".apdisk",
        ".com.apple.timemachine.donotpresent",
        ".Trash",
        ".CFUserTextEncoding",
        "lost+found",
        ".directory",
    ];
    const WINDOWS: &[&str] = &["desktop.ini", "thumbs.db", "ehthumbs.db", "$recycle.bin", "system volume information", "pagefile.sys", "hiberfil.sys", "swapfile.sys"];
    if NAMES.contains(&name) || name.starts_with("._") {
        return true;
    }
    let low = name.to_ascii_lowercase();
    WINDOWS.contains(&low.as_str()) || low.starts_with("ntuser.dat") || name.strip_prefix(".Trash-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The system marks it hidden: Finder's flag (`chflags hidden`, which what
/// was copied from Windows with its hidden mark carries), Windows' hidden
/// attribute. A folder's list never has it, as Finder and Explorer leave
/// it out.
fn marked_hidden(e: &std::fs::DirEntry) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const UF_HIDDEN: u32 = 0x8000;
        e.metadata().is_ok_and(|m| m.st_flags() & UF_HIDDEN != 0)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        e.metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = e;
        false
    }
}

/// In the panel's order: the folders first, then the files, each
/// by name as a person reads it (`natural_key`).
pub fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| (!e.dir, natural_key(&e.name), e.name.clone()));
}

/// What a folder's things are put in order by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    #[default]
    Name,
    Size,
    Date,
}

/// The order of what a folder holds: by what, and whether it runs the other way
/// from the one it begins with, which is a person's first question of each: a
/// name from A, the largest size, the newest date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    pub by: By,
    pub turned: bool,
}

impl Order {
    /// Asked for once more it turns round; another begins its own way.
    pub fn asked(self, by: By) -> Self {
        Order { by, turned: self.by == by && !self.turned }
    }

    /// Whether what is less stands first.
    pub fn climbs(self) -> bool {
        (self.by == By::Name) != self.turned
    }
}

/// The things of a folder in this order. By name the folders stand first, since
/// a name is looked for by someone going through folders; by size or date they
/// stand among the files, as the Finder has them, since the newest thing is
/// looked for whatever it is. What the Finder does not show at all, a name that begins with a dot, stands
/// after the rest. Where a folder is what is asked for (`folders`) those that
/// can be chosen stand first and the files last. Two that are alike by their
/// size or their date stand by name. `title` is what a thing is called.
pub fn arrange(entries: &mut [Entry], order: Order, folders: bool, title: impl Fn(&Entry) -> String) {
    entries.sort_by_cached_key(|e| {
        let name = title(e);
        (natural_key(&name), name)
    });
    match (order.by, order.turned) {
        (By::Name, false) => {}
        (By::Name, true) => entries.reverse(),
        // A folder has no size, and stands as the least.
        (By::Size, false) => entries.sort_by_key(|e| std::cmp::Reverse(e.size)),
        (By::Size, true) => entries.sort_by_key(|e| e.size),
        (By::Date, false) => entries.sort_by_key(|e| std::cmp::Reverse(e.modified)),
        (By::Date, true) => entries.sort_by_key(|e| e.modified),
    }
    let dot = |e: &Entry| title(e).starts_with('.');
    let first = folders || order.by == By::Name;
    entries.sort_by_cached_key(|e| (first && !e.dir, dot(e)));
}

/// A name in pieces that order as a person reads it, the case aside: a
/// run of digits by its number, so "file-2" is before "file-10", and a
/// number before letters, as a Mac's Finder orders them.
pub fn natural_key(name: &str) -> Vec<(bool, u64, String)> {
    let mut out: Vec<(bool, u64, String)> = Vec::new();
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        match out.last_mut() {
            // A piece of letters is true: digits after it begin another.
            Some(last) if last.0 == digit => {}
            Some(last) => {
                if digit {
                    last.1 = last.1.saturating_mul(10).saturating_add(c.to_digit(10).unwrap_or(0) as u64);
                } else {
                    last.2.extend(c.to_lowercase());
                }
                continue;
            }
            None => {}
        }
        out.push(if digit { (false, c.to_digit(10).unwrap_or(0) as u64, String::new()) } else { (true, 0, c.to_lowercase().collect()) });
    }
    out
}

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
const DONE_MOST: usize = 100;

/// Move a file or a folder to a path nothing is at. Its folder is made
/// when it is not there. Across two volumes it is not moved: a rename is
/// all this does, so nothing is ever half copied.
pub fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(from).is_err() {
        return Err(tf("{name} is no longer there", &[("name", &name(from))]));
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(tf("{name} is already there", &[("name", &name(to))]));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::rename(from, to).map_err(|e| e.to_string())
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
        while self.done.len() > DONE_MOST {
            let old = self.done.remove(0);
            out.extend(self.holds(&old));
        }
        out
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
        slots.flatten().flat_map(|slot| std::fs::read_dir(slot.path()).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>()).collect()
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

/// A name in `dir` for a copy of `from` that takes no other's place:
/// its own name when that is free, else "name copy.ext", then "name
/// copy 2.ext", as the Finder names them.
pub fn copy_name(from: &Path, dir: &Path) -> PathBuf {
    let name = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "copy".into());
    if !dir.join(&name).exists() {
        return dir.join(name);
    }
    // A folder's name is not cut at a dot; a file's last dot starts its kind.
    let (stem, ext) = match name.rfind('.').filter(|at| *at > 0 && !from.is_dir()) {
        Some(at) => (name[..at].to_string(), name[at..].to_string()),
        None => (name.clone(), String::new()),
    };
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {n}{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(name))
}

/// Copy a file, or a folder with all it holds, into `dir` under a name
/// that is free there (`copy_name`), and say where it went. A folder is
/// not copied into itself, and nothing already there is written over.
pub fn copy_into(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    fn tree(from: &Path, to: &Path) -> std::io::Result<()> {
        let kind = std::fs::symlink_metadata(from)?.file_type();
        if kind.is_dir() {
            std::fs::create_dir(to)?;
            for entry in std::fs::read_dir(from)? {
                let entry = entry?;
                tree(&entry.path(), &to.join(entry.file_name()))?;
            }
            Ok(())
        } else if kind.is_symlink() {
            // A link is copied as what it points at, when that is a file.
            std::fs::copy(from, to).map(|_| ()).or(Ok(()))
        } else {
            std::fs::copy(from, to).map(|_| ())
        }
    }
    if !from.exists() {
        return Err("it is no longer there".to_string());
    }
    if from.is_dir() && dir.starts_with(from) {
        return Err("a folder cannot be copied into itself".to_string());
    }
    let to = copy_name(from, dir);
    if to.exists() {
        return Err("there is no free name for it".to_string());
    }
    tree(from, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// The paths that are under none of the others: a folder chosen takes
/// what is in it along.
pub fn tops_of(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| !paths.iter().any(|other| other != *p && p.starts_with(other))).cloned().collect()
}

pub fn path_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_system_writes_for_itself_is_left_out() {
        for n in [".git", ".DS_Store", ".localized", "Icon\r", "._photo.jpg", ".Spotlight-V100", ".Trash", "Desktop.ini", "Thumbs.db", "$RECYCLE.BIN", "System Volume Information", "NTUSER.DAT", "ntuser.dat.LOG1", ".Trash-1000", "lost+found"] {
            assert!(left_out(n), "{n:?}");
        }
        for n in ["Icon", "Icons", ".gitignore", ".github", ".config", ".Trash-", ".Trash-me", "desktop.ini.md", "Thumbs", "GitHub", "notes.md"] {
            assert!(!left_out(n), "{n:?}");
        }
    }

    #[test]
    fn names_order_as_a_person_reads_them() {
        let mut names = vec!["file-10.txt", "File-2.txt", "file-1.txt", "2024", "alpha", "file-02b"];
        names.sort_by_cached_key(|n| (natural_key(n), n.to_string()));
        assert_eq!(names, vec!["2024", "alpha", "file-1.txt", "File-2.txt", "file-02b", "file-10.txt"]);
        // A number in a name says nothing of the letters before it.
        let mut names = vec!["zebra", "b2.pdf", "papers", "b10.pdf"];
        names.sort_by_cached_key(|n| natural_key(n));
        assert_eq!(names, vec!["b2.pdf", "b10.pdf", "papers", "zebra"]);
    }

    #[test]
    fn a_folder_is_put_in_the_order_asked_for() {
        let e = |name: &str, dir: bool, modified: i64, size: u64| Entry { name: name.into(), dir, modified: Some(modified), size: (!dir).then_some(size) };
        let mut all = vec![e(".zshrc", false, 99, 5), e("papers", true, 20, 0), e("b10.pdf", false, 10, 300), e("b2.pdf", false, 30, 100), e("Archive", true, 5, 0), e(".config", true, 98, 0), e("a.txt", false, 30, 300)];
        let mut names = |order: Order, folders: bool| {
            arrange(&mut all, order, folders, |e| e.name.clone());
            all.iter().map(|e| e.name.clone()).collect::<Vec<_>>().join(" ")
        };
        let first = Order::default();
        assert_eq!(names(first, false), "Archive papers .config a.txt b2.pdf b10.pdf .zshrc");
        assert_eq!(names(first.asked(By::Name), false), "papers Archive .config b10.pdf b2.pdf a.txt .zshrc");
        // The newest on top, and turned round the oldest.
        let date = first.asked(By::Date);
        assert_eq!(names(date, false), "a.txt b2.pdf papers b10.pdf Archive .zshrc .config");
        assert_eq!(names(date.asked(By::Date), false), "Archive b10.pdf papers a.txt b2.pdf .config .zshrc");
        assert_eq!(date.asked(By::Date).asked(By::Date), date);
        // The largest on top, a folder as the least.
        let size = date.asked(By::Size);
        assert_eq!(names(size, false), "a.txt b10.pdf b2.pdf Archive papers .zshrc .config");
        assert!((first.climbs(), date.climbs(), date.asked(By::Date).climbs()) == (true, false, true));
        // Where a folder is asked for they stand first.
        assert_eq!(names(date, true), "papers Archive .config a.txt b2.pdf b10.pdf .zshrc");
    }

    #[test]
    fn a_folder_here_is_read_and_made() {
        let dir = std::env::temp_dir().join(format!("file-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Beta")).unwrap();
        std::fs::write(dir.join("alpha.txt"), "x").unwrap();
        // What Finder hides is not listed.
        #[cfg(target_os = "macos")]
        {
            std::fs::write(dir.join("desktop.ini"), "x").unwrap();
            assert!(std::process::Command::new("chflags").arg("hidden").arg(dir.join("desktop.ini")).status().unwrap().success());
        }
        let at = dir.to_string_lossy().to_string();
        let made = make_folder(&at, "gamma").unwrap();
        assert!(std::path::Path::new(&made).is_dir());
        assert!(make_folder(&at, "a/b").is_err());
        assert!(make_folder(&at, "gamma").is_err(), "one there already is not made again");
        // A new one is never offered another's name, nor a file's.
        std::fs::write(dir.join("gamma 2"), "x").unwrap();
        assert_eq!(free_name("gamma", |n| dir.join(n).exists()), "gamma 3");
        assert_eq!(free_name("delta", |n| dir.join(n).exists()), "delta");
        std::fs::remove_file(dir.join("gamma 2")).unwrap();
        let l = list(&at).unwrap();
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(names, vec![("Beta", true), ("gamma", true), ("alpha.txt", false)]);
        assert!(l.entries.iter().all(|e| e.modified.is_some()));
        assert_eq!(l.entries[2].size, Some(1));
        assert_eq!(parent(&made).as_deref(), Some(at.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
