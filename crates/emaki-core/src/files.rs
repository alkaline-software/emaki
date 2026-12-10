//! The files of a folder, for "@" in the composer: what Claude Code's own
//! prompt offers when "@" is typed, a path under the working directory.
//! The list is git's when the folder is in a repository (tracked files and
//! untracked ones git does not ignore), else a walk, nearest first, that
//! names hidden folders without going into them and leaves out the usual
//! build output. Folders are listed too, with a trailing slash, as the
//! terminal lists them; one listed but not gone into is read when a path
//! typed names it (`unread_folder`, `folder`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The most paths a folder's list holds; a larger tree is cut here.
pub const MAX_FILES: usize = 30_000;
/// Folders a walk outside git never goes into.
const SKIPPED: &[&str] = &["node_modules", "target", "dist", "build", "__pycache__", "venv"];

/// A file's name as Finder orders it by name: letters without regard
/// to case, a run of digits by its number, so "shot 2" comes before
/// "shot 10". Names equal that way fall back on the name as written.
pub fn name_order(name: &str) -> (Vec<(u64, String)>, String) {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut was_digit = None;
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        if was_digit != Some(digit) {
            out.push((0, String::new()));
            was_digit = Some(digit);
        }
        let Some(last) = out.last_mut() else { continue };
        match c.to_digit(10).filter(|_| digit) {
            Some(d) => last.0 = last.0.saturating_mul(10).saturating_add(d as u64),
            None => last.1.extend(c.to_lowercase()),
        }
    }
    (out, name.to_string())
}

/// One path of the list: as written, relative to the folder, with "/"
/// between parts and after a folder's name.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
    lower: String,
    /// Where the last part begins in `path`, and in `lower`: a letter's
    /// small form can be longer or shorter than it (İ, K for Kelvin), so
    /// the one place does not stand for both.
    name_at: usize,
    lower_name_at: usize,
}

impl Entry {
    fn new(path: String) -> Self {
        let body = path.trim_end_matches('/');
        let name_at = body.rfind('/').map(|i| i + 1).unwrap_or(0);
        let (parent, name) = path.split_at(name_at);
        let parent = parent.to_lowercase();
        Entry { lower: format!("{parent}{}", name.to_lowercase()), lower_name_at: parent.len(), path, name_at }
    }

    pub fn is_dir(&self) -> bool {
        self.path.ends_with('/')
    }

    /// The last part, a folder's with its slash.
    pub fn name(&self) -> &str {
        &self.path[self.name_at..]
    }

    /// The folder it is in, empty at the top.
    pub fn parent(&self) -> &str {
        self.path[..self.name_at].trim_end_matches('/')
    }
}

/// Every file and folder under `cwd`, folders first by depth then by name.
/// A remote computer's folder is asked of there: git's list, else a
/// walk there that leaves out what a walk here does.
pub fn list(cwd: &str) -> Vec<Entry> {
    let mut files = match crate::remote_files::local_of(cwd) {
        Some(copy) => git_files(&copy.to_string_lossy()).unwrap_or_else(|| walk_there(cwd)),
        None => git_files(cwd).unwrap_or_else(|| walk(Path::new(cwd))),
    };
    files.truncate(MAX_FILES);
    let mut dirs = BTreeSet::new();
    for f in &files {
        let mut at = 0;
        while let Some(i) = f[at..].find('/') {
            at += i + 1;
            dirs.insert(f[..at].to_string());
        }
    }
    let mut all: Vec<String> = dirs.into_iter().chain(files).collect();
    all.sort_by_key(|p| (p.trim_end_matches('/').matches('/').count(), !p.ends_with('/'), p.to_lowercase()));
    all.dedup();
    all.into_iter().map(Entry::new).collect()
}

fn git_files(cwd: &str) -> Option<Vec<String>> {
    let out = crate::git::at(Path::new(cwd)).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

fn walk_there(folder: &str) -> Vec<String> {
    let Some((id, path)) = crate::remote::split(folder) else { return Vec::new() };
    let Some(d) = crate::remote::find(id) else { return Vec::new() };
    let skip: String = SKIPPED.iter().map(|n| format!(" -o -name {n}")).collect();
    // A hidden folder is named and not gone into, as a walk here does.
    let script = format!(
        "cd {} || exit 1; find . \\( -name .git{skip} \\) -prune -o \\( -name '.*' ! -name . -type d \\) -prune -exec printf '%s/\\n' {{}} + -o -type d ! -name . -exec printf '%s/\\n' {{}} + -o -type f -print 2>/dev/null | head -n {MAX_FILES}",
        crate::remote::sh_quote(path)
    );
    let Ok(out) = crate::remote::run(&d, &script, std::time::Duration::from_secs(30)) else { return Vec::new() };
    out.lines().filter_map(|l| l.strip_prefix("./")).map(str::to_string).collect()
}

/// The folders macOS asks the person about before an app reads them
/// (Desktop, Documents, Downloads, the media folders, Library and the
/// drives), when they are under the folder walked. Elsewhere, none.
fn guarded(root: &Path) -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let home = dirs::home_dir().unwrap_or_default();
    let mut all: Vec<PathBuf> = ["Desktop", "Documents", "Downloads", "Pictures", "Movies", "Music", "Library"].iter().map(|n| home.join(n)).collect();
    all.push(PathBuf::from("/Volumes"));
    all.retain(|p| p.starts_with(root) && p != root);
    all
}

/// The folder, nearest first, so a tree larger than the cap (a home
/// folder) is cut deep rather than at its top. A hidden folder is named,
/// with its slash, and not gone into, and so is one macOS guards
/// (`guarded`): a walk of the home folder that went into Documents or
/// Photos would have macOS ask the person about each, for a list nobody
/// asked to see. Build output and `.git` are left out. No link is
/// followed.
fn walk(root: &Path) -> Vec<String> {
    let guarded = guarded(root);
    let mut out = Vec::new();
    let mut queue: std::collections::VecDeque<PathBuf> = [root.to_path_buf()].into();
    while let Some(dir) = queue.pop_front() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            let Ok(rel) = entry.path().strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")) else { continue };
            if kind.is_dir() {
                if name == ".git" || SKIPPED.contains(&name.as_str()) {
                    continue;
                }
                out.push(format!("{rel}/"));
                if !name.starts_with('.') && !guarded.contains(&entry.path()) {
                    queue.push_back(entry.path());
                }
            } else {
                out.push(rel);
            }
            if out.len() >= MAX_FILES {
                return out;
            }
        }
    }
    out
}

/// A folder of the list that a path typed after "@" goes into and that
/// was not read (a hidden folder, one macOS guards, or one past the cap),
/// now that the person asks for it: its path, with
/// its slash, to be read by `folder` and added with `with`.
pub fn unread_folder(entries: &[Entry], typed: &str) -> Option<String> {
    let needle = typed.trim_start_matches("./");
    let dir = &needle[..needle.rfind('/')? + 1];
    let listed = entries.iter().any(|e| e.path == dir);
    (listed && !entries.iter().any(|e| e.path.len() > dir.len() && e.path.starts_with(dir))).then(|| dir.to_string())
}

/// What one folder of the list holds, its folders with their slash, as
/// paths from `cwd`. Nothing for a folder that is a link out of `cwd`.
pub fn folder(cwd: &str, dir: &str) -> Vec<String> {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() || dir.split('/').any(|c| c == ".." || c.is_empty()) {
        return Vec::new();
    }
    let named = |name: &str, is_dir: bool| format!("{dir}/{name}{}", if is_dir { "/" } else { "" });
    if let Some((id, path)) = crate::remote::split(cwd) {
        let Some(d) = crate::remote::find(id) else { return Vec::new() };
        let script = format!("cd {} || exit 1; ls -Ap", crate::remote::sh_quote(&format!("{}/{dir}", path.trim_end_matches('/'))));
        let Ok(out) = crate::remote::run(&d, &script, std::time::Duration::from_secs(15)) else { return Vec::new() };
        return out.lines().filter(|l| !l.is_empty()).map(|l| format!("{dir}/{l}")).collect();
    }
    let root = Path::new(cwd);
    let at = root.join(dir);
    let (Ok(top), Ok(real)) = (root.canonicalize(), at.canonicalize()) else { return Vec::new() };
    if !real.starts_with(&top) {
        return Vec::new();
    }
    let Ok(read) = std::fs::read_dir(&at) else { return Vec::new() };
    read.flatten()
        .filter_map(|e| {
            let is_dir = e.file_type().ok()?.is_dir();
            Some(named(&e.file_name().to_string_lossy(), is_dir))
        })
        .take(MAX_FILES)
        .collect()
}

/// The list with more paths in it (`folder`'s), each once, in its order.
pub fn with(entries: &[Entry], more: Vec<String>) -> Vec<Entry> {
    let had: std::collections::HashSet<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    let mut add: Vec<String> = more.into_iter().filter(|p| !had.contains(p.as_str())).collect();
    add.sort_by_key(|p| (!p.ends_with('/'), p.to_lowercase()));
    entries.iter().cloned().chain(add.into_iter().map(Entry::new)).collect()
}

/// The entries that answer what is typed after "@", best first, at most
/// `limit`. With nothing typed, the top of the folder. A query with a
/// slash is matched against the path, and "dir/" lists what is in it;
/// otherwise a name that starts with the words comes before a name that
/// holds them, then a path that holds them, then one whose letters have
/// them in order.
pub fn matches<'a>(entries: &'a [Entry], typed: &str, limit: usize) -> Vec<&'a Entry> {
    let needle = typed.trim_start_matches("./").to_lowercase();
    if needle.is_empty() {
        return entries.iter().filter(|e| e.parent().is_empty() && !e.name().starts_with('.')).take(limit).collect();
    }
    // A hidden name comes after the rest unless the words typed start one.
    let dotted = needle.starts_with('.') || needle.contains("/.");
    let hidden = |e: &Entry| !dotted && (e.path.starts_with('.') || e.path.contains("/."));
    let mut ranked: Vec<(u8, bool, usize, &Entry)> = Vec::new();
    for e in entries {
        let name = &e.lower[e.lower_name_at..];
        let rank = if needle.ends_with('/') {
            // Inside a folder: what it holds directly, then the rest.
            match e.lower.strip_prefix(&needle) {
                Some("") => None,
                Some(rest) if !rest.trim_end_matches('/').contains('/') => Some(0),
                Some(_) => Some(2),
                None => None,
            }
        } else if needle.contains('/') {
            if e.lower.starts_with(&needle) {
                Some(0)
            } else if e.lower.contains(&needle) {
                Some(1)
            } else {
                None
            }
        } else if name.starts_with(&needle) {
            Some(0)
        } else if name.contains(&needle) {
            Some(1)
        } else if e.lower.contains(&needle) {
            Some(2)
        } else if in_order(&e.lower, &needle) {
            Some(3)
        } else {
            None
        };
        if let Some(r) = rank {
            ranked.push((r, hidden(e), e.path.len(), e));
        }
    }
    ranked.sort_by_key(|(r, h, len, _)| (*r, *h, *len));
    ranked.into_iter().take(limit).map(|(_, _, _, e)| e).collect()
}

/// Whether `needle`'s characters all appear in `hay`, in order.
fn in_order(hay: &str, needle: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|n| it.any(|h| h == n))
}

/// The path an "@" names, on disk: as it is when absolute, under the home
/// folder after "~/", else under `cwd`.
pub fn resolve(cwd: &str, path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(rest);
        }
    }
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(cwd).join(p)
    }
}

/// Every "@path" in `text` that stands as a word of its own, as byte
/// ranges with the "@" and the path each names: at the start or after a
/// space or an opening bracket, so an address (`a@b.com`) is not one. A
/// path with spaces is written `@"my file.txt"`, as Claude Code writes it.
pub fn at_tokens(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap();
        let opens = prev.map(|p| p.is_whitespace() || "([{".contains(p)).unwrap_or(true);
        prev = Some(c);
        if c != '@' || !opens {
            i += c.len_utf8();
            continue;
        }
        let rest = &text[i + 1..];
        if let Some(quoted) = rest.strip_prefix('"') {
            if let Some(close) = quoted.find(['"', '\n']).filter(|j| quoted.as_bytes()[*j] == b'"') {
                let end = i + 2 + close + 1;
                out.push((i, end, quoted[..close].to_string()));
                prev = Some('"');
                i = end;
                continue;
            }
        }
        let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if len > 0 {
            out.push((i, i + 1 + len, rest[..len].to_string()));
            prev = rest[..len].chars().next_back();
        }
        i += 1 + len;
    }
    out
}

/// The part of an "@" token that names something on disk under `cwd`:
/// what is left once the sentence's own punctuation is taken off its end
/// ("see @src/main.rs."), or the whole of it. The shorter is asked first:
/// Windows answers for "main.rs." with "main.rs", so the whole would take
/// the sentence's full stop with it. None when neither is there.
pub fn named<'a>(cwd: &str, path: &'a str) -> Option<&'a str> {
    if cwd.is_empty() {
        return None;
    }
    named_by(path, |p| resolve(cwd, p).exists())
}

/// `named`, with `there` saying whether a path is there.
pub fn named_by<'a>(path: &'a str, there: impl Fn(&str) -> bool) -> Option<&'a str> {
    let bare = path.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
    [bare, path].into_iter().find(|p| !p.is_empty() && there(p))
}

/// Whether a path an "@" names is there under `folder`: on disk for a
/// folder here; for a remote computer's (`remote::folder`), in what its
/// list as last read holds (`listed`, its paths as `path_set` makes them
/// from `list`), or in its copy here (`remote_files`). A remote's folder
/// is never looked for on this disk: its path there need not be one here,
/// and where it is, it is another folder.
pub fn is_there(folder: &str, path: &str, listed: Option<&std::collections::HashSet<String>>) -> bool {
    if folder.is_empty() || path.is_empty() {
        return false;
    }
    if crate::remote::split(folder).is_none() {
        return resolve(folder, path).exists();
    }
    let rel = path.trim_start_matches("./").trim_end_matches('/');
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('~') || rel.split('/').any(|c| c == "..") {
        return false;
    }
    listed.is_some_and(|l| l.contains(rel)) || crate::remote_files::local_of(folder).is_some_and(|copy| copy.join(rel).exists())
}

/// A folder's list as the paths `is_there` asks for, a folder's without
/// its slash: made once as the list comes, since a walk of a list of
/// 30,000 was 48 µs an "@", each draw of each prompt that has one.
pub fn path_set(entries: &[Entry]) -> std::collections::HashSet<String> {
    entries.iter().map(|e| e.path.trim_end_matches('/').to_string()).collect()
}

/// The "@" token the caret is in or just after, while one is being typed:
/// where it starts, where it ends, and what of the path lies before the
/// caret. None inside a quoted path, which is not completed.
pub fn at_token_at(text: &str, caret: usize) -> Option<(usize, usize, String)> {
    let caret = caret.min(text.len());
    if !text.is_char_boundary(caret) {
        return None;
    }
    let back = text[..caret].chars().rev().take_while(|c| !c.is_whitespace()).map(char::len_utf8).sum::<usize>();
    let word = caret - back;
    // The "@" is the word's first character, or follows a bracket in it.
    let start = text[word..caret].char_indices().find(|(i, c)| *c == '@' && (*i == 0 || "([{".contains(text[word..word + i].chars().next_back().unwrap_or(' ')))).map(|(i, _)| word + i)?;
    let typed = &text[start + 1..caret];
    if typed.starts_with('"') {
        return None;
    }
    let end = caret + text[caret..].chars().take_while(|c| !c.is_whitespace()).map(char::len_utf8).sum::<usize>();
    Some((start, end, typed.to_string()))
}

/// The path as it is written after "@": between quotes when it has a
/// space in it.
pub fn written(path: &str) -> String {
    if path.contains(' ') {
        format!("@\"{path}\"")
    } else {
        format!("@{path}")
    }
}

/// `text` as markdown with each "@path" that names something under `cwd`
/// set as inline code, which is how the conversation colors it. Code is
/// left alone, as in `driver::mark_commands`.
pub fn mark_mentions(text: &str, cwd: &str) -> String {
    mark_mentions_by(text, |p| !cwd.is_empty() && resolve(cwd, p).exists())
}

/// `mark_mentions`, with `there` saying whether a path is there
/// (`is_there`).
pub fn mark_mentions_by(text: &str, there: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced || line.starts_with("    ") || line.starts_with('\t') {
            out.push_str(line);
            continue;
        }
        let mut at = 0;
        for (a, b, path) in at_tokens(line) {
            if line[..a].matches('`').count() % 2 == 1 {
                continue;
            }
            // A quoted path is the whole token; a bare one may end in the
            // sentence's punctuation.
            let end = if line[a + 1..].starts_with('"') {
                if !there(&path) {
                    continue;
                }
                b
            } else {
                match named_by(&path, &there) {
                    Some(p) => a + 1 + p.len(),
                    None => continue,
                }
            };
            out.push_str(&line[at..a]);
            out.push('`');
            out.push_str(&line[a..end]);
            out.push('`');
            at = end;
        }
        out.push_str(&line[at..]);
    }
    out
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

/// Where one cell of `table`'s rows is in the text it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellAt {
    /// The cell as written, quotes and all.
    At(std::ops::Range<usize>),
    /// The row is shorter than that: where it ends, and how many cells
    /// it has.
    Short { end: usize, cells: usize },
}

/// The place in `text` of the cell `table` gives at `row` and `col`, so
/// that one cell can be written over and the rest of the file left as
/// it is, quoting and line ends included. It goes by `table`'s own
/// rules: a line with nothing on it is no row.
pub fn cell_at(text: &str, sep: char, row: usize, col: usize) -> Option<CellAt> {
    let bytes = text.as_bytes();
    let sep = sep as u8;
    let mut i = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let (mut row_ix, mut col_ix, mut start, mut quoted, mut any, mut filled) = (0usize, 0usize, i, false, false, false);
    loop {
        let byte = bytes.get(i).copied();
        if quoted {
            match byte {
                None => quoted = false,
                Some(b'"') if bytes.get(i + 1) == Some(&b'"') => i += 2,
                Some(b'"') => {
                    quoted = false;
                    i += 1;
                }
                Some(_) => {
                    filled = true;
                    i += 1;
                }
            }
            continue;
        }
        match byte {
            Some(b'"') if !filled => {
                quoted = true;
                any = true;
            }
            Some(b) if b == sep => {
                if row_ix == row && col_ix == col {
                    return Some(CellAt::At(start..i));
                }
                col_ix += 1;
                start = i + 1;
                any = true;
                filled = false;
            }
            Some(b'\r') => {}
            Some(b'\n') | None => {
                if any || filled {
                    if row_ix == row {
                        let end = if byte.is_some() && i > start && bytes[i - 1] == b'\r' { i - 1 } else { i };
                        return Some(if col_ix == col { CellAt::At(start..end) } else { CellAt::Short { end, cells: col_ix + 1 } });
                    }
                    row_ix += 1;
                }
                if byte.is_none() {
                    return None;
                }
                col_ix = 0;
                start = i + 1;
                any = false;
                filled = false;
            }
            Some(_) => filled = true,
        }
        i += 1;
    }
}

/// What a cell holds, from how it is written: the quotes around it
/// taken off and a doubled quote made one.
pub fn cell_value(written: &str) -> String {
    match written.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"').unwrap_or(rest).replace("\"\"", "\""),
        None => written.to_string(),
    }
}

/// How a cell holding `value` is written: in quotes when it must be
/// (the separator, a quote, a line break, a space at either end) or
/// when `quoted` says the cell was in quotes before, as it is otherwise.
pub fn cell_written(value: &str, sep: char, quoted: bool) -> String {
    let must = value.contains(sep) || value.contains(['"', '\n', '\r']) || value.starts_with(' ') || value.ends_with(' ');
    if quoted || must { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_string() }
}

/// A comma- or tab-separated file as rows of cells, for showing: quoted
/// cells may hold the separator, a doubled quote and line breaks. No
/// more than `most` rows are read; the second answer says whether the
/// text went on.
pub fn table(text: &str, sep: char, most: usize) -> (Vec<Vec<String>>, bool) {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut row, mut cell, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut chars = text.strip_prefix('\u{feff}').unwrap_or(text).chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => {
                quoted = true;
                any = true;
            }
            c if c == sep => {
                row.push(std::mem::take(&mut cell));
                any = true;
            }
            '\r' => {}
            '\n' => {
                if any || !cell.is_empty() {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                }
                any = false;
                if rows.len() >= most {
                    return (rows, chars.any(|c| !c.is_whitespace()));
                }
            }
            c => cell.push(c),
        }
    }
    if any || !cell.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    (rows, false)
}

/// The YAML header a markdown file opens with, as a field a line, and
/// the text under it. A field is a key at the left edge and what it
/// holds as it reads: a folded or quoted value as its words, a list as an
/// item a line, anything nested as it is written. `None` when the file
/// does not open with one: no closing line, or a line at the left edge
/// that is no key, which is a rule over a paragraph and not a header.
pub fn front_matter(text: &str) -> Option<(Vec<(String, String)>, &str)> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = body.split_inclusive('\n').next()?;
    if first.trim_end() != "---" || !first.ends_with('\n') {
        return None;
    }
    let mut at = first.len();
    let mut lines: Vec<&str> = Vec::new();
    let rest = loop {
        let line = body[at..].split_inclusive('\n').next()?;
        at += line.len();
        let bare = line.trim_end();
        if bare == "---" || bare == "..." {
            break &body[at..];
        }
        lines.push(line.trim_end_matches(['\n', '\r']));
    };
    let mut fields: Vec<(String, Vec<&str>)> = Vec::new();
    for line in lines {
        let nested = line.starts_with([' ', '\t']) || line.starts_with("- ") || line == "-";
        if line.trim().is_empty() || nested {
            if let Some((_, more)) = fields.last_mut() {
                more.push(line);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(':')?;
        if key.is_empty() || !(value.is_empty() || value.starts_with(' ')) {
            return None;
        }
        fields.push((key.trim().trim_matches(['"', '\'']).to_string(), vec![value.trim()]));
    }
    if fields.is_empty() {
        return None;
    }
    let unquote = |v: &str| -> String {
        let v = v.trim();
        for q in ['"', '\''] {
            if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
                return v[1..v.len() - 1].to_string();
            }
        }
        v.to_string()
    };
    let fields = fields
        .into_iter()
        .map(|(key, lines)| {
            let head = lines[0];
            let mut more: Vec<&str> = lines[1..].to_vec();
            while more.last().is_some_and(|l| l.trim().is_empty()) {
                more.pop();
            }
            let indent = more.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let dedent = |l: &str| l.get(indent..).unwrap_or("").to_string();
            let value = if head.starts_with('>') || head.starts_with('|') {
                // A block: folded into one line of words, or kept as its lines.
                let lines: Vec<String> = more.iter().map(|l| dedent(l)).collect();
                if head.starts_with('>') {
                    lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
                } else {
                    lines.join("\n")
                }
            } else if head.is_empty() {
                // A list of plain things reads as an item a line.
                let plain = more.iter().all(|l| {
                    let l = dedent(l);
                    l.trim().is_empty() || (l.starts_with("- ") && !l[2..].contains(": "))
                });
                more.iter().map(|l| dedent(l)).filter(|l| !plain || !l.trim().is_empty()).map(|l| if plain { unquote(&l[2..]) } else { l }).collect::<Vec<_>>().join("\n")
            } else if more.is_empty() && head.starts_with('[') && head.ends_with(']') {
                head[1..head.len() - 1].split(',').map(|v| unquote(v)).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(", ")
            } else {
                // A plain value may run on over indented lines.
                let mut words = vec![head.to_string()];
                words.extend(more.iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
                unquote(&words.join(" "))
            };
            (key, value)
        })
        .collect();
    Some((fields, rest))
}

/// A header's fields as a markdown table, a field a row, for the view
/// that draws the text under it: one text, so one selection runs through
/// both. A table's first row is its head, and here that is the first
/// field. What a value holds is written so that markdown reads none of
/// it as its own marks.
pub fn front_matter_table(fields: &[(String, String)]) -> String {
    let cell = |text: &str| -> String {
        let mut out = String::new();
        for (ix, line) in text.lines().enumerate() {
            if ix > 0 {
                out.push_str("<br>");
            }
            // An indent is kept by spaces markdown does not fold away.
            let lead = line.len() - line.trim_start_matches(' ').len();
            out.push_str(&"\u{a0}".repeat(lead));
            for c in line[lead..].chars() {
                if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~' | '&' | '#' | '$') {
                    out.push('\\');
                }
                out.push(c);
            }
        }
        out
    };
    let mut out = String::new();
    for (ix, (key, value)) in fields.iter().enumerate() {
        out.push_str(&format!("| {} | {} |\n", cell(key), cell(value)));
        if ix == 0 {
            out.push_str("|---|---|\n");
        }
    }
    out
}

/// A Jupyter notebook as markdown, to read: each markdown cell as it
/// is, each code cell fenced in the notebook's language with `In [n]`
/// over it, and what it printed fenced under it. A picture among the
/// outputs is a line saying so. `None` when the text is no notebook.
pub fn notebook_markdown(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let cells = v.get("cells")?.as_array()?;
    let lang = v.pointer("/metadata/kernelspec/language").or_else(|| v.pointer("/metadata/language_info/name")).and_then(|l| l.as_str()).unwrap_or("python").to_lowercase();
    // A cell's `source` and an output's `text` are a string or its lines.
    let joined = |v: Option<&serde_json::Value>| match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(lines)) => lines.iter().filter_map(|l| l.as_str()).collect(),
        _ => String::new(),
    };
    // A fence longer than any run of backticks in what it holds.
    let fenced = |body: &str, lang: &str| {
        let mut longest = 0;
        let mut run = 0;
        for c in body.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat(longest.max(2) + 1);
        format!("{fence}{lang}\n{}\n{fence}\n\n", body.trim_end_matches('\n'))
    };
    let mut out = String::new();
    for cell in cells {
        let source = joined(cell.get("source"));
        match cell.get("cell_type").and_then(|t| t.as_str()) {
            Some("markdown") => {
                out.push_str(source.trim_end());
                out.push_str("\n\n");
            }
            Some("code") => {
                let n = cell.get("execution_count").and_then(|n| n.as_u64()).map(|n| n.to_string()).unwrap_or_else(|| " ".into());
                out.push_str(&format!("**In [{n}]**\n\n"));
                out.push_str(&fenced(&source, &lang));
                for output in cell.get("outputs").and_then(|o| o.as_array()).into_iter().flatten() {
                    let data = output.get("data");
                    let words = match output.get("output_type").and_then(|t| t.as_str()) {
                        Some("stream") => joined(output.get("text")),
                        Some("error") => format!("{}: {}", output.get("ename").and_then(|e| e.as_str()).unwrap_or("error"), output.get("evalue").and_then(|e| e.as_str()).unwrap_or("")),
                        _ => joined(data.and_then(|d| d.get("text/plain"))),
                    };
                    if data.and_then(|d| d.as_object()).is_some_and(|d| d.keys().any(|k| k.starts_with("image/"))) {
                        out.push_str("*A picture. Open the notebook to see it.*\n\n");
                    } else if !words.trim().is_empty() {
                        out.push_str(&fenced(&words, "text"));
                    }
                }
            }
            _ if !source.trim().is_empty() => out.push_str(&fenced(&source, "text")),
            _ => {}
        }
    }
    Some(out)
}
