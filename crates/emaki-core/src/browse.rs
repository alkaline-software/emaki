//! A computer's folder as the folder picker shows it (Open a Project):
//! what is in it, folders and files, each with when it was last changed.
//! This computer's is read from the disk; a remote's over ssh, in one
//! round. The picker is the same on every computer and every system, so
//! this is the one way it reads a folder.

use std::time::{Duration, UNIX_EPOCH};

use crate::remote;

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// When it was last changed, in seconds since 1970; none unknown.
    pub modified: Option<i64>,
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
            let d = remote::find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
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
    for e in read.flatten().take(MOST) {
        let name = e.file_name().to_string_lossy().to_string();
        // A link is what it points at; one pointing at nothing is a file.
        let meta = std::fs::metadata(e.path()).or_else(|_| e.metadata());
        let (dir, modified) = match &meta {
            Ok(m) => (m.is_dir(), m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64)),
            Err(_) => (false, None),
        };
        entries.push(Entry { name, dir, modified });
    }
    sort(&mut entries);
    Ok(Listing { path: at, home, entries })
}

/// The script that reads a remote's folder: where it is, the home, then
/// a line a thing in it, `kind|seconds|name`, by one `stat` for all,
/// BSD's on a Mac and GNU's elsewhere.
fn script(path: &str) -> String {
    let at = if path.is_empty() || path == "~" { "\"$HOME\"".to_string() } else { remote::sh_quote(path) };
    format!(
        "cd {at} || exit 3; pwd; printf '%s\\n' \"$HOME\"; \
         if stat -f %m / >/dev/null 2>&1; then stat -L -f '%HT|%m|%N' -- * .[!.]* ..?* 2>/dev/null; \
         else stat -L -c '%F|%Y|%n' -- * .[!.]* ..?* 2>/dev/null; fi; true"
    )
}

/// What `script` printed, read.
fn parse(out: &str) -> Listing {
    let mut lines = out.lines();
    let path = lines.next().unwrap_or("").to_string();
    let home = lines.next().unwrap_or("").to_string();
    let mut entries: Vec<Entry> = lines
        .filter_map(|l| {
            let mut parts = l.splitn(3, '|');
            let (kind, secs, name) = (parts.next()?, parts.next()?, parts.next()?);
            (!name.is_empty()).then(|| Entry { name: name.to_string(), dir: kind.to_lowercase().starts_with("directory"), modified: secs.trim().parse().ok() })
        })
        .take(MOST)
        .collect();
    sort(&mut entries);
    Listing { path, home, entries }
}

fn list_there(id: &str, path: &str) -> Result<Listing, String> {
    let d = remote::find(id).ok_or_else(|| format!("{id} is not one of the devices in Settings, Connected Devices"))?;
    let out = remote::run(&d, &script(path), Duration::from_secs(15))?;
    Ok(parse(&out))
}

/// By name as a person reads it, the case aside, as a file browser has
/// them.
fn sort(entries: &mut [Entry]) {
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remotes_folder_is_read_from_what_stat_prints() {
        let out = "/Users/me/code\n/Users/me\nDirectory|1700000000|emaki\nRegular File|1700000100|notes.md\ndirectory|1700000200|.git\nregular empty file|5|a|b\n";
        let l = parse(out);
        assert_eq!((l.path.as_str(), l.home.as_str()), ("/Users/me/code", "/Users/me"));
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(names, vec![(".git", true), ("a|b", false), ("emaki", true), ("notes.md", false)]);
        assert_eq!(l.entries[2].modified, Some(1_700_000_000));
    }

    #[test]
    fn a_folder_here_is_read_and_made() {
        let dir = std::env::temp_dir().join(format!("emaki-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Beta")).unwrap();
        std::fs::write(dir.join("alpha.txt"), "x").unwrap();
        let at = dir.to_string_lossy().to_string();
        let made = make_folder(None, &at, "gamma").unwrap();
        assert!(std::path::Path::new(&made).is_dir());
        assert!(make_folder(None, &at, "a/b").is_err());
        let l = list(None, &at).unwrap();
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(names, vec![("alpha.txt", false), ("Beta", true), ("gamma", true)]);
        assert!(l.entries.iter().all(|e| e.modified.is_some()));
        assert_eq!(parent(&made).as_deref(), Some(at.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
