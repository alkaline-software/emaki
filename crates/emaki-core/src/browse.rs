//! A computer's folder as the file panel shows it (Open a Project,
//! Attach): what is in it, folders and files, each with its size and
//! when it was last changed. This computer's is read from the disk; a
//! remote's over ssh, in one round. The panel is the same on every
//! computer and every system, so this is the one way it reads a folder.

use std::time::{Duration, UNIX_EPOCH};

use crate::remote;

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

/// The most of a folder read: past it, a folder is not where a project
/// is looked for, and the list stays quick.
pub const MOST: usize = 3000;

/// A folder of this computer (`remote` none) or of a remote, its home
/// for an empty path.
pub fn list(remote: Option<&str>, path: &str) -> Result<Listing, String> {
    match remote {
        None => list_here(path),
        Some(id) => list_there(id, path),
    }
}

/// Make a folder named `name` in `path`: its path, as `list` names it.
pub fn make_folder(remote: Option<&str>, path: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || (cfg!(windows) && remote.is_none() && name.contains('\\')) {
        return Err(format!("{name:?} cannot be a folder's name"));
    }
    match remote {
        None => {
            let to = std::path::Path::new(path).join(name);
            std::fs::create_dir(&to).map_err(|e| e.to_string())?;
            Ok(to.to_string_lossy().to_string())
        }
        Some(id) => {
            let d = remote::find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Devices"))?;
            let to = format!("{}/{name}", path.trim_end_matches('/'));
            remote::run(&d, &format!("mkdir -- {}", remote::sh_quote(&to)), Duration::from_secs(15))?;
            Ok(to)
        }
    }
}

/// The parent of a folder as `list` names it; none at the top.
pub fn parent(path: &str) -> Option<String> {
    let p = std::path::Path::new(path);
    p.parent().map(|q| q.to_string_lossy().to_string()).filter(|q| !q.is_empty() && q != path)
}

fn list_here(path: &str) -> Result<Listing, String> {
    let home = crate::paths::home().to_string_lossy().to_string();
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

/// The script that reads a remote's folder: where it is, the home, then
/// a line a thing in it, `kind|seconds|bytes|flags|name`, by one `stat`
/// for all, BSD's on a Mac and GNU's elsewhere, where there are no flags.
fn script(path: &str) -> String {
    let at = if path.is_empty() || path == "~" { "\"$HOME\"".to_string() } else { remote::sh_quote(path) };
    format!(
        "cd {at} || exit 3; pwd; printf '%s\\n' \"$HOME\"; \
         if stat -f %m / >/dev/null 2>&1; then stat -L -f '%HT|%m|%z|%f|%N' -- * .[!.]* ..?* 2>/dev/null; \
         else stat -L -c '%F|%Y|%s|0|%n' -- * .[!.]* ..?* 2>/dev/null; fi; true"
    )
}

/// What `script` printed, read.
fn parse(out: &str) -> Listing {
    let mut lines = out.lines();
    let path = lines.next().unwrap_or("").to_string();
    let home = lines.next().unwrap_or("").to_string();
    let mut entries: Vec<Entry> = lines
        .filter_map(|l| {
            let mut parts = l.splitn(5, '|');
            let (kind, secs, bytes, flags, name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            let dir = kind.to_lowercase().starts_with("directory");
            // Finder's hidden flag, as `marked_hidden` reads it here.
            let hidden = flags.trim().parse::<u32>().is_ok_and(|f| f & 0x8000 != 0);
            (!name.is_empty() && !hidden).then(|| Entry { name: name.to_string(), dir, modified: secs.trim().parse().ok(), size: if dir { None } else { bytes.trim().parse().ok() } })
        })
        .take(MOST)
        .collect();
    sort(&mut entries);
    Listing { path, home, entries }
}

fn list_there(id: &str, path: &str) -> Result<Listing, String> {
    let d = remote::find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Devices"))?;
    let out = remote::run(&d, &script(path), Duration::from_secs(15))?;
    Ok(parse(&out))
}

/// In the files panel's order: the folders first, then the files, each
/// by name as a person reads it (`natural_key`).
fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| (!e.dir, natural_key(&e.name), e.name.clone()));
}

/// A name in pieces that order as a person reads it, the case aside: a
/// run of digits by its number, so "file-2" is before "file-10", and a
/// number before letters, as a Mac's Finder orders them. The files panel
/// and the file panel both sort by it.
pub fn natural_key(name: &str) -> Vec<(bool, u64, String)> {
    let mut out: Vec<(bool, u64, String)> = Vec::new();
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        match out.last_mut() {
            // The other kind begins a run of its own.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remotes_folder_is_read_from_what_stat_prints() {
        let out = "/Users/me/code\n/Users/me\nDirectory|1700000000|96|0|emaki\nRegular File|1700000100|2048|0|notes.md\ndirectory|1700000200|64|0|.git\nregular empty file|5|0|0|a|b\nRegular File|5|402|32768|desktop.ini\n";
        let l = parse(out);
        assert_eq!((l.path.as_str(), l.home.as_str()), ("/Users/me/code", "/Users/me"));
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(names, vec![(".git", true), ("emaki", true), ("a|b", false), ("notes.md", false)]);
        assert_eq!(l.entries[1].modified, Some(1_700_000_000));
        assert_eq!((l.entries[1].size, l.entries[3].size), (None, Some(2048)));
    }

    #[test]
    fn a_number_in_a_name_counts_as_one_and_before_letters() {
        let sorted = |mut names: Vec<&'static str>| {
            names.sort_by_cached_key(|n| natural_key(n));
            names
        };
        assert_eq!(sorted(vec!["zebra", "b2.pdf", "papers", "b10.pdf"]), ["b2.pdf", "b10.pdf", "papers", "zebra"]);
        assert_eq!(sorted(vec!["file-10", "File-2", "file-2b", "10", "a", "9"]), ["9", "10", "a", "File-2", "file-2b", "file-10"]);
    }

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
    }

    #[test]
    fn a_folder_here_is_read_and_made() {
        let dir = std::env::temp_dir().join(format!("emaki-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Beta")).unwrap();
        std::fs::write(dir.join("alpha.txt"), "x").unwrap();
        // What Finder hides is not listed.
        #[cfg(target_os = "macos")]
        {
            std::fs::write(dir.join("desktop.ini"), "x").unwrap();
            assert!(crate::process::command("chflags").arg("hidden").arg(dir.join("desktop.ini")).status().unwrap().success());
        }
        let at = dir.to_string_lossy().to_string();
        let made = make_folder(None, &at, "gamma").unwrap();
        assert!(std::path::Path::new(&made).is_dir());
        assert!(make_folder(None, &at, "a/b").is_err());
        let l = list(None, &at).unwrap();
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(names, vec![("Beta", true), ("gamma", true), ("alpha.txt", false)]);
        assert!(l.entries.iter().all(|e| e.modified.is_some()));
        assert_eq!(l.entries[2].size, Some(1));
        assert_eq!(parent(&made).as_deref(), Some(at.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
