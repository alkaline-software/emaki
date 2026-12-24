//! What git says about a folder's files, as VS Code's explorer shows it.
//!
//! One `git status` for the repository the folder is in, read into a
//! state per path. A file wears its own state; a folder wears the most
//! pressing state of anything under it. Git names an untracked or ignored
//! folder once and not what it holds, so those are kept as folders and a
//! path under one takes its state.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A path's state, in VS Code's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Conflict,
    Untracked,
    Added,
    Renamed,
    Copied,
    Deleted,
    StagedDeleted,
    TypeChanged,
    Modified,
    StagedModified,
    Ignored,
}

impl State {
    /// The letter VS Code sets at a file's right. An ignored file has
    /// none: it is only dimmed.
    pub fn letter(self) -> Option<&'static str> {
        Some(match self {
            State::Conflict => "!",
            State::Untracked => "U",
            State::Added => "A",
            State::Renamed => "R",
            State::Copied => "C",
            State::Deleted | State::StagedDeleted => "D",
            State::TypeChanged => "T",
            State::Modified | State::StagedModified => "M",
            State::Ignored => return None,
        })
    }

    /// Which of two states a folder holding both wears; the lower wins.
    /// A conflict first, then what is new or gone, then what is changed,
    /// as the explorer has it: a folder with a new file and a changed
    /// one is the new file's color.
    fn rank(self) -> u8 {
        match self {
            State::Conflict => 0,
            State::Untracked => 1,
            State::Added => 2,
            State::Renamed | State::Copied => 3,
            State::Deleted => 4,
            State::StagedDeleted => 5,
            State::TypeChanged | State::Modified => 6,
            State::StagedModified => 7,
            State::Ignored => 8,
        }
    }
}

/// What a row of the tree wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub state: State,
    /// A folder is marked for what is under it, with a dot and no letter.
    pub folder: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Paths git named one by one.
    files: HashMap<PathBuf, State>,
    /// Folders git named whole, untracked or ignored.
    whole: HashMap<PathBuf, State>,
    /// Every folder with a change somewhere under it.
    holding: HashMap<PathBuf, State>,
    /// Where a file renamed or copied came from, by its path now.
    from: HashMap<PathBuf, PathBuf>,
    /// Something in the repository is not committed, here or outside
    /// the folder asked about: what a change of branch has to ask of.
    pub dirty: bool,
}

/// The git to run: the first on `PATH` that answers `--version`, then
/// where the installers put one when `PATH` does not say. An app opened
/// from the Finder or the Dock has the system's `PATH` and not the
/// shell's, so a git from Homebrew is on no path it knows; and the Mac's
/// own `/usr/bin/git` is a stand-in that only works with Xcode or its
/// command line tools installed and their license agreed to, and
/// otherwise fails every call, so being there is not enough. That one is
/// not even asked without the tools: asking puts up the system's offer
/// to install them. One found is kept for the process. With none it is
/// plain `git`, which fails as it did (`trouble` says why), and the
/// search is made again `SEARCH_AGAIN` later: a license agreed to in a
/// terminal is seen without a relaunch.
pub fn binary() -> PathBuf {
    static FOUND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    static TRIED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if let Some(found) = FOUND.get() {
        return found.clone();
    }
    let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    if tried.is_some_and(|at| at.elapsed() < SEARCH_AGAIN) {
        return PathBuf::from("git");
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(var) {
                let root = PathBuf::from(root);
                dirs.push(if var == "LOCALAPPDATA" { root.join("Programs").join("Git").join("cmd") } else { root.join("Git").join("cmd") });
            }
        }
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let answers = |p: &Path| crate::process::command(p).arg("--version").output().is_ok_and(|o| o.status.success());
    let found = dirs.into_iter().map(|dir| dir.join(name)).find(|p| p.is_file() && (p.as_path() != Path::new(MAC_GIT) || mac_tools()) && answers(p));
    match found {
        Some(found) => FOUND.get_or_init(|| found).clone(),
        None => {
            *tried = Some(std::time::Instant::now());
            PathBuf::from("git")
        }
    }
}

/// How long a search that found no git stands before another is made.
const SEARCH_AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// The Mac's stand-in for git.
const MAC_GIT: &str = "/usr/bin/git";

/// Whether the Mac's stand-in has something to stand in for: Xcode or
/// its command line tools. True off the Mac, where there is none.
fn mac_tools() -> bool {
    !cfg!(target_os = "macos") || crate::process::command("/usr/bin/xcode-select").arg("-p").output().is_ok_and(|o| o.status.success())
}

/// Why git says nothing of a checkout (`trouble`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// Git's or the system's own words; ours, and short, for the one
    /// trouble that comes with a command, which says the rest.
    pub words: String,
    /// The command that puts it right, when the trouble is one known for
    /// certain and has one.
    pub fix: Option<&'static str>,
}

/// What the strip says on a machine without git.
pub const NO_GIT: &str = "Git is not installed.";

impl Trouble {
    /// Xcode's license not agreed to. Apple's message is three lines
    /// long and spells the command out; the command is offered beside
    /// these words, so they only say what is wrong and where to run it.
    pub fn license() -> Trouble {
        Trouble { words: "The Xcode license has not been accepted. In Terminal, run:".to_string(), fix: Some(XCODE_LICENSE) }
    }
}

/// What Apple's stand-in says to run when Xcode's license has not been
/// agreed to, as its own message has it.
pub const XCODE_LICENSE: &str = "sudo xcodebuild -license";

/// Whether what a git on a Mac said is the Xcode license's refusal, and
/// nothing else: Apple's message names the command, and no other
/// failure does.
pub fn xcode_license(mac: bool, words: &str) -> bool {
    mac && words.contains("xcodebuild -license")
}

/// Why git says nothing of `dir` though it is a checkout by its own
/// files (a `.git` in it or above it), in git's or the system's own
/// words; `None` when it is no checkout, or git answers for it. No git
/// that runs: none installed, or the Mac's with Xcode's license not
/// agreed to. Or a git that runs and refuses the folder: one owned by
/// someone else ("dubious ownership"), a damaged repository. Only the
/// license comes with a command to run.
pub fn trouble(dir: &Path) -> Option<Trouble> {
    if !dir.ancestors().any(|a| a.join(".git").exists()) {
        return None;
    }
    let said = |err: &[u8]| {
        let words = String::from_utf8_lossy(err).split_whitespace().collect::<Vec<_>>().join(" ");
        let words = words.strip_prefix("fatal: ").unwrap_or(&words).to_string();
        let words = if words.is_empty() { "Git did not run.".to_string() } else { words };
        if xcode_license(cfg!(target_os = "macos"), &words) {
            return Trouble::license();
        }
        Trouble { words, fix: None }
    };
    let none = || Trouble { words: NO_GIT.to_string(), fix: None };
    let bin = binary();
    if bin.is_absolute() || crate::remote_files::is_copy(dir) {
        let out = at(dir).args(["rev-parse", "--git-dir"]).env("GIT_OPTIONAL_LOCKS", "0").output().ok()?;
        return (!out.status.success()).then(|| said(&out.stderr));
    }
    if !mac_tools() {
        return Some(none());
    }
    match crate::process::command(&bin).arg("--version").output() {
        Err(_) => Some(none()),
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(said(&out.stderr)),
    }
}

/// A call of that git.
pub fn command() -> Command {
    crate::process::command(binary())
}

/// A git command in `dir`: this computer's git there, or, for the copy
/// of a remote computer's folder (`remote_files`), git on that computer
/// in the folder itself, over ssh. The repository there is the only one:
/// the copy has none, so whatever git says or does is of the remote's,
/// and the copy follows what it does to the files. A path of the copy
/// given as an argument is the path there.
pub fn at(dir: &Path) -> Git {
    Git { dir: dir.to_path_buf(), args: Vec::new(), envs: Vec::new(), stdin: None, stdout: None, stderr: None }
}

/// A git command being put together (`at`), as a `Command` is.
pub struct Git {
    dir: PathBuf,
    args: Vec<std::ffi::OsString>,
    envs: Vec<(String, String)>,
    stdin: Option<std::process::Stdio>,
    stdout: Option<std::process::Stdio>,
    stderr: Option<std::process::Stdio>,
}

impl Git {
    pub fn arg(mut self, a: impl AsRef<std::ffi::OsStr>) -> Self {
        self.args.push(a.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
        self
    }

    pub fn env(mut self, k: &str, v: &str) -> Self {
        self.envs.push((k.to_string(), v.to_string()));
        self
    }

    pub fn stdin(mut self, s: std::process::Stdio) -> Self {
        self.stdin = Some(s);
        self
    }

    pub fn stdout(mut self, s: std::process::Stdio) -> Self {
        self.stdout = Some(s);
        self
    }

    pub fn stderr(mut self, s: std::process::Stdio) -> Self {
        self.stderr = Some(s);
        self
    }

    fn command(self) -> std::io::Result<Command> {
        let mut cmd = match crate::remote_files::place_of(&self.dir) {
            Some((id, there)) => {
                let args: Vec<String> = self
                    .args
                    .iter()
                    .map(|a| match crate::remote_files::place_of(Path::new(a)) {
                        Some((other, path)) if other == id => path,
                        _ => a.to_string_lossy().to_string(),
                    })
                    .collect();
                let envs: Vec<(&str, &str)> = self.envs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                crate::remote::agent_command(&crate::remote::folder(&id, &there), "git", &args, &envs, false).map_err(std::io::Error::other)?
            }
            None => {
                let mut cmd = command();
                cmd.arg("-C").arg(&self.dir).args(&self.args);
                for (k, v) in &self.envs {
                    cmd.env(k, v);
                }
                cmd
            }
        };
        if let Some(s) = self.stdin {
            cmd.stdin(s);
        } else {
            cmd.stdin(std::process::Stdio::null());
        }
        if let Some(s) = self.stdout {
            cmd.stdout(s);
        }
        if let Some(s) = self.stderr {
            cmd.stderr(s);
        }
        Ok(cmd)
    }

    pub fn output(self) -> std::io::Result<std::process::Output> {
        self.command()?.output()
    }

    pub fn spawn(self) -> std::io::Result<std::process::Child> {
        self.command()?.spawn()
    }
}

fn git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = at(dir).args(args).env("GIT_OPTIONAL_LOCKS", "0").output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// A whole path as git is given it. Windows' long form of one (`\\?\C:\…`, as `canonicalize` has it) is one `hash-object` cannot open, and what a file held was then not kept, without a word. Not a path from the folder: given on its input, `hash-object` reads one from the repository's top.
fn said(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").filter(|p| p.as_bytes().get(1) == Some(&b':')).unwrap_or(&path).to_string()
}

/// What `discard` did with a file's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discarded {
    /// The file is as the last commit has it again.
    Restored,
    /// The last commit has no such file: it is no longer staged, and is
    /// still on disk for the caller to put in the trash.
    New,
}

/// Take back what has changed in one file since the last commit, staged
/// or not. A file the commit has is put back as it was there (`git
/// restore`), after what it held is written into git's object store
/// (`hash-object -w`), where it stays until git next prunes: nothing
/// shows it, and it can still be had back by hand. A file the commit
/// does not have is only unstaged, and left for the caller to trash.
/// A rename (`from`, the path it was renamed from) is taken back whole,
/// as GitHub Desktop takes back its one row: the old file is put back as
/// the commit has it, and the new one is a file the commit does not
/// have. A copy's source was not changed: it is not named.
pub fn discard(dir: &Path, path: &Path, from: Option<&Path>) -> Result<Discarded, String> {
    let rel = path.strip_prefix(dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let file = said(path);
    let run = |args: &[&str]| -> Result<(), String> {
        let out = at(dir).args(args).env("GIT_LITERAL_PATHSPECS", "1").output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    };
    if let Some(old) = from {
        run(&["restore", "--source=HEAD", "--staged", "--worktree", "--", &said(old)])?;
    }
    if git(dir, &["cat-file", "-e", &format!("HEAD:./{rel}")]).is_none() {
        run(&["rm", "--cached", "-q", "--ignore-unmatch", "--", &file])?;
        return Ok(Discarded::New);
    }
    if path.is_file() {
        let _ = run(&["hash-object", "-w", "--", &file]);
    }
    run(&["restore", "--source=HEAD", "--staged", "--worktree", "--", &file])?;
    Ok(Discarded::Restored)
}

/// `discard` for many files at once, each with where it was renamed from:
/// what was done with each, in their order. Git is asked once for all of them,
/// where one at a time was four programs a file, minutes for a few thousand.
/// Where any of it is refused, each is done by itself after all, so the one
/// refused is the one said to be: taking a change back twice is taking it back.
pub fn discard_all(dir: &Path, files: &[(PathBuf, Option<PathBuf>)]) -> Vec<Result<Discarded, String>> {
    let each = || files.iter().map(|(path, from)| discard(dir, path, from.as_deref())).collect();
    if files.len() < 2 {
        return each();
    }
    // What the last commit has under the folder, by its path from there.
    let had: std::collections::HashSet<Vec<u8>> = match git(dir, &["ls-tree", "-r", "-z", "--name-only", "HEAD"]) {
        Some(out) => out.split(|b| *b == 0).map(<[u8]>::to_vec).collect(),
        None => return each(),
    };
    let is_new = |path: &Path| !had.contains(path.strip_prefix(dir).unwrap_or(path).to_string_lossy().replace('\\', "/").as_bytes());
    let old: Vec<String> = files.iter().filter_map(|(_, from)| from.as_deref().map(said)).collect();
    let new: Vec<String> = files.iter().filter(|(p, _)| is_new(p)).map(|(p, _)| said(p)).collect();
    let back: Vec<&PathBuf> = files.iter().map(|(p, _)| p).filter(|p| !is_new(p)).collect();
    // What each held goes into git's store first, as `discard` puts it there.
    let held: Vec<String> = back.iter().filter(|p| p.is_file()).map(|p| said(p)).filter(|p| !p.contains('\n')).collect();
    let back: Vec<String> = back.into_iter().map(|p| said(p)).collect();
    let restore = ["restore", "--source=HEAD", "--staged", "--worktree"];
    let mut done = old.is_empty() || act_on(dir, &restore, &old).is_ok();
    done = done && (new.is_empty() || act_on(dir, &["rm", "--cached", "-q", "--ignore-unmatch"], &new).is_ok());
    if done && !back.is_empty() {
        let kept = held.is_empty() || fed(at(dir).args(["hash-object", "-w", "--stdin-paths"]), dir, &held, b'\n').is_ok_and(|o| o.status.success());
        done = kept && act_on(dir, &restore, &back).is_ok();
    }
    if !done {
        return each();
    }
    files.iter().map(|(p, _)| Ok(if is_new(p) { Discarded::New } else { Discarded::Restored })).collect()
}

/// Whether `dir` is in a repository as far as the window goes: inside
/// one, and not a folder that repository ignores. A build folder under
/// a checkout is on that checkout's disk and none of its business, so
/// it has no branch, no marks and no changes.
pub fn inside(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--git-dir"]).is_some() && git(dir, &["check-ignore", "-q", "."]).is_none()
}

/// Git's own folder for `dir` where it is not in it: the one of the repository `dir` is part way down, or of the repository a worktree is of. What is written there says something of `dir` too.
pub fn folder_beside(dir: &Path) -> Vec<PathBuf> {
    let Some(git) = dir.ancestors().map(|a| a.join(".git")).find(|g| g.exists()) else { return Vec::new() };
    let named = |from: &Path, file: &Path, before: &str| {
        let said = std::fs::read_to_string(file).ok()?;
        from.join(said.strip_prefix(before)?.trim()).canonicalize().ok()
    };
    let own = if git.is_dir() { Some(git.clone()) } else { named(git.parent().unwrap_or(dir), &git, "gitdir:") };
    let common = own.as_ref().and_then(|own| named(own, &own.join("commondir"), ""));
    let mut out: Vec<PathBuf> = own.into_iter().chain(common).filter(|g| !g.starts_with(dir)).collect();
    // The one within the other is told of with it.
    let all = out.clone();
    out.retain(|g| !all.iter().any(|o| g != o && g.starts_with(o)));
    out
}

/// The repositories a folder that is in none holds, one level down, as
/// VS Code finds them (its `git.repositoryScanMaxDepth`, 1): a folder of
/// checkouts side by side. Each is a folder with a `.git` of its own (a
/// folder, or the file a worktree or a submodule has) that git answers
/// for. By name, as the tree lists them. None for a folder in one.
pub fn repos_under(dir: &Path) -> Vec<PathBuf> {
    if inside(dir) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| p.join(".git").exists() && inside(p))
        .collect();
    found.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    found
}

/// `status` of a folder, or of a folder of checkouts every checkout's
/// together (`repos_under`), each by its own paths.
pub fn status_all(dir: &Path) -> Option<Status> {
    if let Some(st) = status(dir) {
        return Some(st);
    }
    let repos = repos_under(dir);
    let mut all = None::<Status>;
    for repo in &repos {
        if let Some(st) = status(repo) {
            all.get_or_insert_with(Status::default).merge(st);
        }
    }
    all
}

/// The state of what is under `dir` in the repository it is in, or
/// `None` when it is in none (`inside`). A folder part way down a
/// repository is asked about by itself, as VS Code shows one: the
/// changes counted are the ones under it. Paths are spelled as `dir`
/// is: the repository's top is `dir` less its own place in the
/// repository, not git's resolved path, which differs behind a symlink.
pub fn status(dir: &Path) -> Option<Status> {
    if !inside(dir) {
        return None;
    }
    let prefix = String::from_utf8_lossy(&git(dir, &["rev-parse", "--show-prefix"])?).trim_end_matches(['\r', '\n']).to_string();
    let mut top = dir;
    for _ in Path::new(&prefix).components() {
        top = top.parent()?;
    }
    // Every untracked file by itself, as VS Code asks for them, so the
    // count of changes is the count of files; an ignored folder stays
    // one entry, or `target/` would be listed file by file. Renames are
    // asked for whatever the person's `status.renames` says, as GitHub
    // Desktop asks.
    let out = git(dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored=matching", "--find-renames", "--", "."])?;
    let mut list = entries(&String::from_utf8_lossy(&out));
    pair_moves(dir, top, &out, &mut list);
    let mut status = build(top, list);
    status.dirty = status.changed_count() > 0 || (!prefix.is_empty() && dirty(dir));
    Some(status)
}

/// One entry of `git status --porcelain=v1 -z`: its two letters, its
/// path from the repository's top (a folder's ends in `/`), and for a
/// rename or a copy the path it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    x: u8,
    y: u8,
    path: String,
    from: Option<String>,
}

fn entries(porcelain: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut parts = porcelain.split('\0');
    while let Some(entry) = parts.next() {
        if entry.len() < 4 || !entry.is_char_boundary(2) || !entry.is_char_boundary(3) {
            continue;
        }
        let (xy, path) = (entry[..2].as_bytes(), &entry[3..]);
        let (x, y) = (xy[0], xy[1]);
        // A rename or a copy, staged or in the work tree, is followed by
        // the path it came from.
        let moved = matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C');
        let from = if moved { parts.next().map(str::to_string) } else { None };
        out.push(Entry { x, y, path: path.to_string(), from });
    }
    out
}

/// `git status --porcelain=v1 -z` as states, under the repository's top.
pub fn parse(top: &Path, porcelain: &str) -> Status {
    build(top, entries(porcelain))
}

fn build(top: &Path, list: Vec<Entry>) -> Status {
    let mut st = Status::default();
    for Entry { x, y, path, from } in list {
        let state = match (x, y) {
            (b'?', b'?') => State::Untracked,
            (b'!', b'!') => State::Ignored,
            (b'D', b'D') | (b'A', b'A') | (b'U', _) | (_, b'U') => State::Conflict,
            // A rename edited after is still the rename, as GitHub
            // Desktop lists it: one row, from the old path to the new.
            (b'R', _) | (_, b'R') => State::Renamed,
            (b'C', _) | (_, b'C') => State::Copied,
            (_, b'M') => State::Modified,
            (_, b'D') => State::Deleted,
            (_, b'T') => State::TypeChanged,
            (_, b'A') => State::Added,
            (b'M', _) => State::StagedModified,
            (b'T', _) => State::TypeChanged,
            (b'A', _) => State::Added,
            (b'D', _) => State::StagedDeleted,
            _ => continue,
        };
        let abs = top.join(path.trim_end_matches('/'));
        if let Some(from) = from.filter(|_| matches!(state, State::Renamed | State::Copied)) {
            st.from.insert(abs.clone(), top.join(from));
        }
        if path.ends_with('/') {
            st.whole.insert(abs.clone(), state);
        } else {
            st.files.insert(abs.clone(), state);
        }
        if state == State::Ignored {
            continue;
        }
        let mut up = abs.parent();
        while let Some(dir) = up {
            if !dir.starts_with(top) {
                break;
            }
            let held = st.holding.entry(dir.to_path_buf()).or_insert(state);
            if state.rank() < held.rank() {
                *held = state;
            }
            up = dir.parent();
        }
    }
    st
}

/// The most new files a search for moves sets against the files gone.
const MOVES_MOST: usize = 1000;
/// How long a search for moves is kept for a status that reads the same.
const MOVES_KEPT: std::time::Duration = std::time::Duration::from_secs(30);

/// A file moved in the work tree and not through git (`mv`, a rename in
/// a file manager or an editor) is to git a file gone and a new one it
/// does not track. GitHub Desktop shows the two as one rename, and so
/// does this: the files gone and the new ones are set against each
/// other as git sets a rename (`--find-renames`, half the lines the
/// same), in a spare copy of the index with the new files in it as
/// intent-to-add (`add -N`), where git's status pairs them in the work
/// tree's column. The person's index is never written, and no file's
/// bytes go into git. A pair found takes the two entries' place as one
/// rename in the work tree.
fn pair_moves(dir: &Path, top: &Path, porcelain: &[u8], list: &mut Vec<Entry>) {
    let gone: Vec<String> = list.iter().filter(|e| e.x == b' ' && e.y == b'D').map(|e| e.path.clone()).collect();
    let new: Vec<String> = list.iter().filter(|e| e.x == b'?' && !e.path.ends_with('/')).map(|e| e.path.clone()).collect();
    if gone.is_empty() || new.is_empty() || new.len() > MOVES_MOST {
        return;
    }
    // Kept for a status that reads the same, with the new files' sizes
    // and times where they are on this computer's disk: the clock reads
    // git every few seconds.
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    porcelain.hash(&mut h);
    for p in &new {
        if let Ok(m) = std::fs::metadata(top.join(p)) {
            (m.len(), m.modified().ok()).hash(&mut h);
        }
    }
    let key = h.finish();
    type Kept = HashMap<PathBuf, (u64, std::time::Instant, Vec<(String, String)>)>;
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(dir).filter(|(k, at, _)| *k == key && at.elapsed() < MOVES_KEPT).map(|(_, _, pairs)| pairs.clone());
    let pairs = match kept {
        Some(pairs) => pairs,
        None => {
            let found = SpareIndex::new(dir, &new.iter().map(|p| top.join(p)).collect::<Vec<_>>())
                .and_then(|spare| spare.git().args(["status", "--porcelain=v1", "-z", "--untracked-files=no", "--find-renames", "--", "."]).output().ok())
                .filter(|o| o.status.success())
                .map(|o| entries(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default();
            let pairs: Vec<(String, String)> = found.into_iter().filter(|e| e.y == b'R' && new.contains(&e.path)).filter_map(|e| e.from.filter(|f| gone.contains(f)).map(|f| (e.path, f))).collect();
            KEPT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dir.to_path_buf(), (key, std::time::Instant::now(), pairs.clone()));
            pairs
        }
    };
    for (new, old) in pairs {
        list.retain(|e| !(e.path == old && e.x == b' ' && e.y == b'D'));
        if let Some(e) = list.iter_mut().find(|e| e.path == new && e.x == b'?') {
            *e = Entry { x: b' ', y: b'R', path: new, from: Some(old) };
        }
    }
}

/// A copy of a repository's index for one question, beside it in the
/// git folder, with files git does not track in it as intent-to-add, so
/// that a status or a diff of the copy sets them against what git has.
/// Git writes its index by a rename, so the copy is of one version or
/// the next, and only the copy is written: the person's index and its
/// lock are never touched, as the clock's reading of git must not hold
/// the lock an agent's `git add` needs. Gone when dropped.
struct SpareIndex {
    dir: PathBuf,
    path: String,
}

impl SpareIndex {
    fn new(dir: &Path, add: &[PathBuf]) -> Option<SpareIndex> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let name = format!("emaki-index-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let said = git(dir, &["rev-parse", "--path-format=absolute", "--git-path", "index", "--git-path", &name])?;
        let said = String::from_utf8_lossy(&said);
        let mut lines = said.lines();
        let (index, path) = (lines.next()?.to_string(), lines.next()?.to_string());
        let copied = match crate::remote_files::place_of(dir) {
            Some((id, there)) => crate::remote::agent_command(&crate::remote::folder(&id, &there), "cp", &[index, path.clone()], &[], false).ok().and_then(|mut c| c.output().ok()).is_some_and(|o| o.status.success()),
            None => std::fs::copy(&index, &path).is_ok(),
        };
        // Dropped from here on, so a copy made is taken away.
        let spare = SpareIndex { dir: dir.to_path_buf(), path };
        if !copied {
            return None;
        }
        if !add.is_empty() {
            let out = spare.git().args(["add", "-N", "--"]).args(add).output().ok()?;
            if !out.status.success() {
                return None;
            }
        }
        Some(spare)
    }

    /// Git in the folder, on the copy. A path is a path, whatever is in
    /// its name.
    fn git(&self) -> Git {
        at(&self.dir).env("GIT_INDEX_FILE", &self.path).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_LITERAL_PATHSPECS", "1")
    }
}

impl Drop for SpareIndex {
    fn drop(&mut self) {
        let lock = format!("{}.lock", self.path);
        match crate::remote_files::place_of(&self.dir) {
            Some((id, there)) => {
                if let Ok(mut c) = crate::remote::agent_command(&crate::remote::folder(&id, &there), "rm", &["-f".to_string(), self.path.clone(), lock], &[], false) {
                    let _ = c.output();
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.path);
                let _ = std::fs::remove_file(&lock);
            }
        }
    }
}

impl Status {
    /// Whether `dir` is a folder git ignores whole, or is in one.
    pub fn passes_over(&self, dir: &Path) -> bool {
        dir.ancestors().any(|a| self.whole.get(a) == Some(&State::Ignored))
    }

    /// What the row for `path` wears, if anything.
    pub fn mark(&self, path: &Path, dir: bool) -> Option<Mark> {
        if !dir {
            if let Some(&state) = self.files.get(path) {
                return Some(Mark { state, folder: false });
            }
        }
        // Inside, or itself, a folder git named whole.
        let mut at = if dir { Some(path) } else { path.parent() };
        while let Some(p) = at {
            if let Some(&state) = self.whole.get(p) {
                return Some(Mark { state, folder: dir });
            }
            at = p.parent();
        }
        if dir {
            return self.holding.get(path).map(|&state| Mark { state, folder: true });
        }
        None
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.whole.is_empty()
    }

    /// Every file with a change, by path: what a commit would be asked
    /// about. Nothing ignored. A rename or a copy is one entry, at its
    /// new path (`from` names the old). Git asked for every untracked
    /// file names a folder whole only when it is a repository of its
    /// own, which a commit takes in as a submodule: it is listed too.
    pub fn changed(&self) -> Vec<(PathBuf, State)> {
        let whole = self.whole.iter().filter(|(_, s)| **s == State::Untracked);
        let mut out: Vec<(PathBuf, State)> = self.files.iter().filter(|(_, s)| **s != State::Ignored).chain(whole).map(|(p, s)| (p.clone(), *s)).collect();
        out.sort();
        out
    }

    /// How the path `changed` lists changed; None of any other.
    pub fn state(&self, path: &Path) -> Option<State> {
        let named = self.files.get(path).filter(|s| **s != State::Ignored);
        named.or_else(|| self.whole.get(path).filter(|s| **s == State::Untracked)).copied()
    }

    pub fn changed_count(&self) -> usize {
        self.files.values().filter(|s| **s != State::Ignored).count() + self.whole.values().filter(|s| **s == State::Untracked).count()
    }

    /// Where the file at `path` was renamed or copied from: the path the
    /// last commit has it at.
    pub fn from(&self, path: &Path) -> Option<&Path> {
        self.from.get(path).map(PathBuf::as_path)
    }

    /// Another repository's states with these, for a folder that holds
    /// several: their paths are apart, and a folder over both takes the
    /// more pressing.
    pub fn merge(&mut self, other: Status) {
        self.files.extend(other.files);
        self.whole.extend(other.whole);
        self.from.extend(other.from);
        for (dir, state) in other.holding {
            let held = self.holding.entry(dir).or_insert(state);
            if state.rank() < held.rank() {
                *held = state;
            }
        }
        self.dirty |= other.dirty;
    }
}

/// A repository's branches, as a picker lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    /// The branch checked out; none with the head detached.
    pub current: Option<String>,
    /// The commit checked out, short; empty before the first commit.
    pub head: String,
    /// The branch the remote calls its head, else `main` or `master`.
    pub default: Option<String>,
    /// Local branches: the default first, the rest by name.
    pub local: Vec<String>,
    /// Branches a remote has and this repository does not, by the name
    /// a switch would give them.
    pub remote: Vec<String>,
    /// When each branch's last commit was made, in seconds since 1970.
    pub when: std::collections::HashMap<String, i64>,
    /// When each local branch was made here, in seconds: the first line
    /// of its reflog, which is all git keeps of that. A branch only a
    /// remote has, and one whose reflog has been pruned to nothing, has
    /// none.
    pub made: std::collections::HashMap<String, i64>,
    /// How many sets of changes were left behind on the branch checked
    /// out (`Carry::Leave`) and are still waiting to be put back.
    pub stashed: usize,
    /// The remote a branch is published to and fetched from: `origin`,
    /// else the only one there is. None in a repository with no remote.
    pub origin: Option<String>,
    /// Local branches no remote has: made here and not yet published.
    /// Empty with no remote, where there is nowhere to publish to.
    pub unpublished: Vec<String>,
    /// How far the branch checked out and the remote's copy of it are
    /// apart, as last fetched: commits here the remote lacks (to push),
    /// and commits there that are not here (to pull). Both none where
    /// the remote has no such branch.
    pub ahead: usize,
    pub behind: usize,
    /// The repository's page on the web (`repo_url`), where its remote
    /// is on a host; read here so no button asks git on every draw.
    pub web: Option<String>,
    /// Where a push goes, the same way: the remote's push address, which
    /// is its address unless it was given one of its own.
    pub push_web: Option<String>,
}

/// A name in pieces that order as a person reads it: a run of digits
/// is its number, anything else its letters.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut was_digit = None;
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        if was_digit != Some(digit) {
            out.push((0, String::new()));
            was_digit = Some(digit);
        }
        let last = out.last_mut().unwrap();
        match c.to_digit(10).filter(|_| digit) {
            Some(d) => last.0 = last.0.saturating_mul(10).saturating_add(d as u64),
            None => last.1.push(c),
        }
    }
    out
}

impl Branches {
    /// What a button naming the place says: the branch, else the commit.
    pub fn label(&self) -> String {
        self.current.clone().unwrap_or_else(|| self.head.clone())
    }

    /// Every branch by the time of its last commit, the newest first,
    /// after the default branch, which is first in any order; each with
    /// whether only a remote has it. Branches at one commit have one
    /// time (a branch just made from the default one, and the branch
    /// last merged into it): the one made later is first then (`made`).
    /// Where that does not say, the later name is, a number in a name
    /// read as a number, so "v0.2.10" is above "v0.2.9" and that above
    /// "v0.2.1".
    pub fn by_recency(&self) -> Vec<(String, bool)> {
        let mut all: Vec<(String, bool)> = self.local.iter().map(|n| (n.clone(), false)).chain(self.remote.iter().map(|n| (n.clone(), true))).collect();
        all.sort_by_key(|(n, _)| (Some(n) != self.default.as_ref(), std::cmp::Reverse(self.when.get(n).copied().unwrap_or(0)), std::cmp::Reverse(self.made.get(n).copied().unwrap_or(0)), std::cmp::Reverse(natural(n))));
        all
    }

    pub fn has(&self, name: &str) -> bool {
        self.local.iter().chain(&self.remote).any(|b| b == name)
    }
}

fn line(dir: &Path, args: &[&str]) -> Option<String> {
    let out = String::from_utf8_lossy(&git(dir, args)?).trim().to_string();
    (!out.is_empty()).then_some(out)
}

/// The time on a reflog's first line: "<old> <new> <who> <seconds>
/// <zone>", then a tab and what was done.
fn first_logged(log: &Path) -> Option<i64> {
    use std::io::BufRead;
    let mut first = String::new();
    std::io::BufReader::new(std::fs::File::open(log).ok()?).read_line(&mut first).ok()?;
    first.split('\t').next()?.split_whitespace().rev().nth(1)?.parse().ok()
}

/// The branches of the repository `dir` is in, or `None` when it is in
/// none (`inside`).
pub fn branches(dir: &Path) -> Option<Branches> {
    if !inside(dir) {
        return None;
    }
    let refs = String::from_utf8_lossy(&git(dir, &["for-each-ref", "--format=%(refname)%09%(committerdate:unix)", "refs/heads", "refs/remotes"])?).to_string();
    let mut b = Branches { current: line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]), head: line(dir, &["rev-parse", "--short", "HEAD"]).unwrap_or_default(), ..Default::default() };
    for row in refs.lines() {
        let (name, at) = row.split_once('\t').unwrap_or((row, ""));
        let at = at.trim().parse::<i64>().unwrap_or(0);
        if let Some(local) = name.strip_prefix("refs/heads/") {
            b.local.push(local.to_string());
            // The local branch's own time, whatever a remote's copy says.
            b.when.insert(local.to_string(), at);
        } else if let Some((_, branch)) = name.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')) {
            if branch != "HEAD" {
                b.remote.push(branch.to_string());
                if !refs.contains(&format!("refs/heads/{branch}\t")) {
                    let seen = b.when.entry(branch.to_string()).or_insert(at);
                    *seen = (*seen).max(at);
                }
            }
        }
    }
    // Before the first commit the branch checked out has no ref yet.
    if let Some(cur) = &b.current {
        if !b.local.contains(cur) {
            b.local.push(cur.clone());
        }
    }
    if let Some(logs) = line(dir, &["rev-parse", "--git-common-dir"]).map(|d| dir.join(d).join("logs").join("refs").join("heads")) {
        for name in &b.local {
            if let Some(at) = first_logged(&logs.join(name)) {
                b.made.insert(name.clone(), at);
            }
        }
    }
    b.origin = remote(dir);
    b.web = b.origin.as_ref().and_then(|r| line(dir, &["remote", "get-url", r])).and_then(|url| web_of(&url));
    b.push_web = b.origin.as_ref().and_then(|r| line(dir, &["remote", "get-url", "--push", r])).and_then(|url| web_of(&url));
    if b.origin.is_some() {
        b.unpublished = b.local.iter().filter(|l| !b.remote.contains(l)).cloned().collect();
    }
    b.remote.retain(|r| !b.local.contains(r));
    b.remote.sort();
    b.remote.dedup();
    b.default = line(dir, &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"])
        .and_then(|h| h.split_once('/').map(|(_, name)| name.to_string()))
        .or_else(|| ["main", "master"].iter().find(|n| b.local.iter().any(|l| l == *n)).map(|n| n.to_string()));
    let default = b.default.clone();
    b.local.sort_by_key(|name| (Some(name) != default.as_ref(), name.clone()));
    b.stashed = b.current.as_ref().map_or(0, |cur| left_on(dir, cur).len());
    (b.ahead, b.behind) = b.current.as_ref().and_then(|cur| ahead_behind(dir, cur)).unwrap_or_default();
    Some(b)
}

/// Run a git command that changes the checkout; its own words when it
/// refuses.
fn act(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = at(dir).args(args).output().map_err(|e| format!("git did not run: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(why_of(&String::from_utf8_lossy(&out.stderr)))
}

/// Git's reason, from what it said on stderr: "error: …" is the reason;
/// the lines after it list files and advice.
fn why_of(said: &str) -> String {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let why = lines.iter().find(|l| l.starts_with("error:") || l.starts_with("fatal:")).or(lines.first()).copied().unwrap_or("git refused");
    why.trim_start_matches("error:").trim_start_matches("fatal:").trim().to_string()
}

/// Why a pull did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullStop {
    /// Files changed here, or not yet in git, that the pull would write
    /// over, as git names them, from the repository's top.
    InTheWay(Vec<String>),
    /// Git's own words for anything else.
    Said(String),
}

/// Pull: bring the branch `name` up to the remote's as last fetched, by
/// a fast-forward and nothing else (`fast_forward`). Where the branch is
/// the one checked out and files changed here are in the way, it still
/// goes through when every one of them already is what the pull brings:
/// the same files copied here from another computer before they were
/// committed there. Nothing changed here can be lost then, and no file
/// on disk is written: those files are staged as the pull has them and
/// the branch then moves. Any other file in the way stops it, named.
pub fn pull(dir: &Path, name: &str) -> Result<(), PullStop> {
    let r = remote(dir).ok_or_else(|| PullStop::Said("this repository has no remote".into()))?;
    if line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).as_deref() != Some(name) {
        return fast_forward(dir, name).map_err(PullStop::Said);
    }
    let root = top(dir).unwrap_or_else(|| dir.to_path_buf());
    let target = format!("refs/remotes/{r}/{name}");
    // In English whatever language git is set to: the files in the way
    // are read from what it says.
    let out = at(&root).env("LC_ALL", "C").args(["merge", "--ff-only", "--quiet", &target]).output().map_err(|e| PullStop::Said(format!("git did not run: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    let files = in_the_way(&said);
    if files.is_empty() {
        return Err(PullStop::Said(why_of(&said)));
    }
    if !all_brought(&root, &target, &files) {
        return Err(PullStop::InTheWay(files));
    }
    let staged = |what: &str| -> Result<(), String> {
        let mut args = vec!["reset", "-q", what, "--"];
        args.extend(files.iter().map(String::as_str));
        act(&root, &args)
    };
    staged(&target).map_err(PullStop::Said)?;
    act(&root, &["merge", "--ff-only", "--quiet", &target]).map_err(|why| {
        // As they were staged before, near enough: their words are on
        // disk whatever the index says.
        let _ = staged("HEAD");
        PullStop::Said(why)
    })
}

/// Pull past changes in the way, as GitHub Desktop's "Stash Changes and
/// Continue" does: every change here, new files too, goes into the
/// stash of changes left on the branch checked out, under GitHub
/// Desktop's name for it, and the branch is pulled. They are put back
/// from there (`restore`). Should the pull still not go, they are put
/// back at once and nothing has changed.
pub fn stash_pull(dir: &Path, name: &str) -> Result<(), PullStop> {
    let root = top(dir).unwrap_or_else(|| dir.to_path_buf());
    if line(&root, &["symbolic-ref", "--short", "-q", "HEAD"]).as_deref() != Some(name) {
        return pull(&root, name);
    }
    act(&root, &["stash", "push", "--include-untracked", "-m", &left_name(name)]).map_err(PullStop::Said)?;
    pull(&root, name).inspect_err(|_| {
        let _ = act(&root, &["stash", "pop"]);
    })
}

/// How a repository's branch stands against its remote's, as the
/// remote says now (`behind_remote`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteNow {
    /// The folder is in no repository.
    NotRepo,
    /// Nothing to pull from: no remote, no branch checked out, or a
    /// branch the remote does not have.
    NoUpstream,
    /// The remote could not be asked (offline, a sign-in it wants).
    Unknown,
    /// The remote's branch has commits this one does not.
    Behind,
    /// Nothing new there: the same commit, or one this branch has.
    Current,
}

/// Whether the remote's copy of the branch checked out has commits this
/// one lacks, asked of the remote now with `ls-remote`: one small
/// question that writes nothing here (no fetch, no lock), so it can be
/// asked unasked while an agent runs git in the folder. The commit the
/// remote names is looked for here: not here, there is something to
/// pull; here and in this branch's history, there is not; here and not
/// in it (fetched and not pulled), there is.
pub fn behind_remote(dir: &Path) -> RemoteNow {
    if !inside(dir) {
        return RemoteNow::NotRepo;
    }
    let (Some(branch), Some(r)) = (line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]), remote(dir)) else { return RemoteNow::NoUpstream };
    let said = match net_said(dir, &["ls-remote", "--quiet", &r, &format!("refs/heads/{branch}")], true) {
        Ok(said) => said,
        Err(_) => return RemoteNow::Unknown,
    };
    let Some(theirs) = said.lines().filter_map(|l| l.split_once('\t')).find(|(_, name)| *name == format!("refs/heads/{branch}")).map(|(sha, _)| sha.trim().to_string()) else { return RemoteNow::NoUpstream };
    let ours = line(dir, &["rev-parse", &format!("refs/heads/{branch}")]).unwrap_or_default();
    if theirs == ours {
        return RemoteNow::Current;
    }
    if git(dir, &["cat-file", "-e", &format!("{theirs}^{{commit}}")]).is_none() {
        return RemoteNow::Behind;
    }
    if git(dir, &["merge-base", "--is-ancestor", &theirs, &ours]).is_some() { RemoteNow::Current } else { RemoteNow::Behind }
}

/// Pull now: fetch, then bring the branch checked out up to the
/// remote's (`pull`), by a fast-forward only. Never a stash, a switch or
/// a merge; changes here that are in the way stop it, named.
pub fn pull_now(dir: &Path) -> Result<(), PullStop> {
    let branch = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).ok_or_else(|| PullStop::Said("no branch is checked out".into()))?;
    fetch(dir).map_err(PullStop::Said)?;
    pull(dir, &branch)
}

/// The files git lists as in the way of a merge: the lines it indents
/// under "would be overwritten by merge:", changed and untracked alike.
fn in_the_way(said: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut listing = false;
    for l in said.lines() {
        if l.contains("would be overwritten by") {
            listing = true;
        } else if listing && (l.starts_with('\t') || l.starts_with("  ")) && !l.trim().is_empty() {
            out.push(l.trim().to_string());
        } else {
            listing = false;
        }
    }
    out
}

/// Whether each of `files` is on disk as `target` has it, and staged, if
/// at all, as the branch or `target` has it: what a pull would bring is
/// already here, and nothing else is.
fn all_brought(root: &Path, target: &str, files: &[String]) -> bool {
    let tree = |what: &str| -> std::collections::HashMap<String, String> {
        let mut args = vec!["ls-tree", "-z", what, "--"];
        args.extend(files.iter().map(String::as_str));
        let out = git(root, &args).unwrap_or_default();
        String::from_utf8_lossy(&out).split('\0').filter_map(|e| { let (meta, path) = e.split_once('\t')?; Some((path.to_string(), meta.split_whitespace().nth(2)?.to_string())) }).collect()
    };
    let (theirs, ours) = (tree(target), tree("HEAD"));
    let mut args = vec!["ls-files", "-s", "-z", "--"];
    args.extend(files.iter().map(String::as_str));
    let index: std::collections::HashMap<String, String> = String::from_utf8_lossy(&git(root, &args).unwrap_or_default()).split('\0').filter_map(|e| { let (meta, path) = e.split_once('\t')?; Some((path.to_string(), meta.split_whitespace().nth(1)?.to_string())) }).collect();
    let mut args = vec!["hash-object", "--"];
    args.extend(files.iter().map(String::as_str));
    let Some(here) = git(root, &args) else { return false };
    let here: Vec<String> = String::from_utf8_lossy(&here).lines().map(str::to_string).collect();
    here.len() == files.len()
        && files.iter().zip(&here).all(|(f, h)| {
            theirs.get(f) == Some(h) && index.get(f).is_none_or(|i| Some(i) == ours.get(f) || Some(i) == theirs.get(f))
        })
}

/// The remote this repository publishes to: `origin` when there is one,
/// else the first git lists.
pub fn remote(dir: &Path) -> Option<String> {
    let all = String::from_utf8_lossy(&git(dir, &["remote"])?).lines().map(str::to_string).collect::<Vec<_>>();
    all.iter().find(|r| *r == "origin").or(all.first()).cloned()
}

/// How long a call that goes to a remote may take before it is given
/// up: a host that does not answer would otherwise hold the list of
/// branches for as long as the system's own timeout.
const NET_WAIT: std::time::Duration = std::time::Duration::from_secs(40);

/// Run a git command that talks to a remote; its own words when it
/// fails. Git may not ask for a name or a password here, in a terminal
/// or in a window of a helper's: there is nobody at one, and the call
/// would wait for ever. A failure to sign in comes back as one
/// (`why_net`), and the window says how to sign in.
fn net(dir: &Path, args: &[&str]) -> Result<(), String> {
    net_said(dir, args, false).map(|_| ())
}

/// `net`, and what git printed when `out` asks for it.
fn net_said(dir: &Path, args: &[&str], out: bool) -> Result<String, String> {
    let mut child = at(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=15")
        .stdin(std::process::Stdio::null())
        .stdout(if out { std::process::Stdio::piped() } else { std::process::Stdio::null() })
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git did not run: {e}"))?;
    let mut err = child.stderr.take().ok_or("git did not run")?;
    let printed = child.stdout.take().map(|mut o| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut o, &mut text);
            text
        })
    });
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut err, &mut text);
        text
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if started.elapsed() < NET_WAIT => std::thread::sleep(std::time::Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the remote did not answer in time".to_string());
            }
        }
    };
    if status.success() {
        return Ok(printed.and_then(|p| p.join().ok()).unwrap_or_default());
    }
    let said = reader.join().unwrap_or_default();
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // The last "fatal:" is git's own verdict; a "remote:" line before it
    // is the host's reason, which says more ("Permission to x denied").
    let host = lines.iter().find(|l| l.starts_with("remote:")).map(|l| l.trim_start_matches("remote:").trim());
    let why = lines.iter().rev().find(|l| l.starts_with("fatal:") || l.starts_with("error:") || l.starts_with("ssh:")).or(lines.last()).copied().unwrap_or("git refused");
    let why = why.trim_start_matches("fatal:").trim_start_matches("error:").trim();
    Err(match host {
        Some(h) if !h.is_empty() && !why.contains(h) => format!("{why} ({h})"),
        _ => why.to_string(),
    })
}

/// Why a call to a remote failed, as far as its words say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetTrouble {
    /// The host could not be reached: no network, no such host, no
    /// answer.
    Offline,
    /// The host was reached and did not take who was asking: not signed
    /// in, a sign-in that has run out, or an account with no right to
    /// the repository.
    SignIn,
    /// Something else, in git's own words.
    Other,
}

/// What kind of failure git's words name.
pub fn why_net(words: &str) -> NetTrouble {
    let w = words.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| w.contains(n));
    if has(&["could not resolve host", "could not resolve hostname", "unable to access", "network is unreachable", "connection timed out", "operation timed out", "failed to connect", "connection refused", "did not answer in time", "no route to host", "couldn't connect"]) && !has(&["403", "401"]) {
        NetTrouble::Offline
    } else if has(&["authentication failed", "could not read username", "could not read password", "terminal prompts disabled", "permission denied", "invalid credentials", "403", "401", "repository not found", "logon failed", "host key verification failed", "invalid username or", "access denied", "permission to "]) {
        NetTrouble::SignIn
    } else {
        NetTrouble::Other
    }
}

/// The branches a fetch asks the remote about: the one checked out and
/// the default one, each where the remote is known to have it. Asked
/// for one it has not, git fails the whole fetch.
pub fn fetch_names(dir: &Path) -> Vec<String> {
    let Some(r) = remote(dir) else { return Vec::new() };
    let mut names: Vec<String> = Vec::new();
    for name in [line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]), remote_default(dir, &r)].into_iter().flatten() {
        if !names.contains(&name) && has_ref(dir, &format!("refs/remotes/{r}/{name}")) {
            names.push(name);
        }
    }
    names
}

/// The remote's default branch: what its HEAD names, else main or
/// master where the remote is known to have it.
fn remote_default(dir: &Path, r: &str) -> Option<String> {
    line(dir, &["symbolic-ref", "--short", "-q", &format!("refs/remotes/{r}/HEAD")]).and_then(|h| h.split_once('/').map(|(_, n)| n.to_string())).or_else(|| ["main", "master"].iter().map(|n| n.to_string()).find(|n| has_ref(dir, &format!("refs/remotes/{r}/{n}"))))
}

fn has_ref(dir: &Path, name: &str) -> bool {
    git(dir, &["show-ref", "--verify", "--quiet", name]).is_some()
}

/// Ask the remote how the branch checked out and the default branch
/// stand now (`fetch_names`), and nothing else: a repository may have a
/// hundred branches, and the rest are fetched when they are switched to
/// (`fetch_branch`). Where the remote is known to have neither (nothing
/// was ever fetched), it is asked for everything, once. Nothing to do,
/// and no failure, in a repository with no remote.
///
/// Then, as GitHub Desktop does, the local default branch is brought up
/// to the remote's when it is not the one checked out and has no
/// commits of its own: nothing checked out moves, and the list shows it
/// as new as the remote's.
pub fn fetch(dir: &Path) -> Result<(), String> {
    let Some(r) = remote(dir) else { return Ok(()) };
    let names = fetch_names(dir);
    if names.is_empty() {
        net(dir, &["fetch", "--prune", "--quiet", &r])?;
    } else {
        let specs: Vec<String> = names.iter().map(|n| format!("+refs/heads/{n}:refs/remotes/{r}/{n}")).collect();
        let mut args = vec!["fetch", "--quiet", r.as_str()];
        args.extend(specs.iter().map(String::as_str));
        net(dir, &args)?;
    }
    let current = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if let Some(default) = remote_default(dir, &r).filter(|d| current.as_ref() != Some(d)) {
        if ahead_behind(dir, &default).is_some_and(|(ahead, behind)| ahead == 0 && behind > 0) {
            // Refused only when a worktree has it checked out: left as it is.
            let _ = fast_forward(dir, &default);
        }
    }
    Ok(())
}

/// Ask the remote for one branch as it has it now: what a switch to a
/// branch only the remote has does first.
pub fn fetch_branch(dir: &Path, name: &str) -> Result<(), String> {
    let r = remote(dir).ok_or("this repository has no remote")?;
    net(dir, &["fetch", "--quiet", &r, &format!("+refs/heads/{name}:refs/remotes/{r}/{name}")])
}

/// Whether the remote takes who is asking: the smallest question there
/// is, which moves nothing.
pub fn reach(dir: &Path) -> Result<(), String> {
    let r = remote(dir).ok_or("this repository has no remote")?;
    net(dir, &["ls-remote", "--quiet", "--heads", &r, "HEAD"])
}

/// How far the local branch `name` and the remote's copy of it are
/// apart, as last fetched: commits here the remote lacks, and commits
/// there that are not here. None when either does not exist.
pub fn ahead_behind(dir: &Path, name: &str) -> Option<(usize, usize)> {
    let r = remote(dir)?;
    let out = line(dir, &["rev-list", "--left-right", "--count", &format!("refs/heads/{name}...refs/remotes/{r}/{name}")])?;
    let mut n = out.split_whitespace().filter_map(|x| x.parse::<usize>().ok());
    Some((n.next()?, n.next()?))
}

/// Bring the local branch `name` up to the remote's copy as last
/// fetched, when that only adds commits. Git refuses when the branch
/// has commits of its own the remote lacks: that takes a merge, which
/// is not made here. The branch need not be the one checked out.
pub fn fast_forward(dir: &Path, name: &str) -> Result<(), String> {
    let r = remote(dir).ok_or("this repository has no remote")?;
    if line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).as_deref() == Some(name) {
        act(dir, &["merge", "--ff-only", "--quiet", &format!("refs/remotes/{r}/{name}")])
    } else {
        act(dir, &["fetch", "--quiet", ".", &format!("refs/remotes/{r}/{name}:refs/heads/{name}")])
    }
}

/// Send the branch `name` to the remote, and have it follow its copy
/// there from now on: what publishes a branch made here, and what
/// pushes one already there.
pub fn publish(dir: &Path, name: &str) -> Result<(), String> {
    let r = remote(dir).ok_or("this repository has no remote to publish to")?;
    net(dir, &["push", "--quiet", "--set-upstream", &r, &format!("refs/heads/{name}:refs/heads/{name}")])
}

/// Delete the branch `name` here. The branch checked out is left first
/// for the default one by a plain switch, which git refuses when a
/// change here would be written over: nothing is deleted then. Git is
/// not asked whether the branch is merged (`-D`), as GitHub Desktop
/// does not ask it either: the person was asked. The remote's copy,
/// when there is one, is left alone.
pub fn delete_branch(dir: &Path, name: &str) -> Result<(), String> {
    if line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).as_deref() == Some(name) {
        let default = branches(dir).and_then(|b| b.default).filter(|d| d != name).ok_or("there is no other branch to switch to first")?;
        switch(dir, &default)?;
    }
    act(dir, &["branch", "-D", name])
}

/// Delete the remote's copy of the branch `name`, and with it what is
/// known of it here (`refs/remotes/<r>/<name>`, which git lets go with
/// the push). A local copy is left alone.
pub fn delete_remote_branch(dir: &Path, name: &str) -> Result<(), String> {
    let r = remote(dir).ok_or("this repository has no remote")?;
    net(dir, &["push", "--quiet", &r, &format!(":refs/heads/{name}")])
}

/// Commit what is changed in `paths`, or with none named everything
/// changed under `dir`, with `summary` as the message's first line and
/// `description` after a blank one. New files are added and files gone
/// are taken out, as the list of changes shows them. With paths named,
/// only those are committed, whatever else is staged (`--only`); git
/// refuses that in the middle of a merge, in its own words. No editor
/// is opened, and a hook that refuses is reported as it speaks.
pub fn commit(dir: &Path, summary: &str, description: &str, paths: Option<&[PathBuf]>) -> Result<(), String> {
    let summary = summary.trim();
    if summary.is_empty() {
        return Err("a commit needs a summary".to_string());
    }
    let named: Vec<String> = paths.unwrap_or_default().iter().map(|p| p.to_string_lossy().to_string()).collect();
    // A file with a conflict is resolved by what it holds, and adding it
    // tells git it is: one that still has git's markers in it would be
    // committed with them, so nothing is, as GitHub Desktop has it.
    let open: Vec<String> = unmerged(dir).into_iter().filter(|f| named.is_empty() || named.iter().any(|n| Path::new(n).ends_with(f))).filter(|f| top(dir).is_some_and(|t| has_markers(&t.join(f)))).collect();
    if !open.is_empty() {
        return Err(format!("{} still has conflict markers", name_some(&open)));
    }
    if named.is_empty() {
        act_literal(dir, &["add", "-A", "--", "."])?;
    } else {
        act_on(dir, &["add", "-A"], &named)?;
    }
    let mut args = vec!["commit", "--quiet", "-m", summary];
    let description = description.trim();
    if !description.is_empty() {
        args.extend(["-m", description]);
    }
    if named.is_empty() {
        return act_literal(dir, &args);
    }
    args.push("--only");
    act_on(dir, &args, &named)
}

/// `act_literal` on `paths`, which are given to git after its arguments, or
/// where they are many written to it (`--pathspec-from-file`): the system
/// holds a command's arguments to a length, 32,000 letters on Windows and a
/// million on a Mac, and a commit of some of a few thousand files was past it
/// and never ran.
fn act_on(dir: &Path, args: &[&str], paths: &[String]) -> Result<(), String> {
    if paths.iter().map(|p| p.len() + 9).sum::<usize>() < PATHS_AS_ARGS {
        let mut args = args.to_vec();
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
        return act_literal(dir, &args);
    }
    let mut args = args.to_vec();
    args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    let out = fed(at(dir).args(&args).env("GIT_LITERAL_PATHSPECS", "1"), dir, paths, b'\0')?;
    if out.status.success() {
        return Ok(());
    }
    Err(why_of(&String::from_utf8_lossy(&out.stderr)))
}

/// The most letters of paths given to git as arguments.
const PATHS_AS_ARGS: usize = 16_000;

/// Run a git that reads `paths` from its input, each ended by `end`. A path
/// of a remote computer's folder is said as that computer has it.
fn fed(git: Git, dir: &Path, paths: &[String], end: u8) -> Result<std::process::Output, String> {
    use std::io::Write as _;
    let place = crate::remote_files::place_of(dir);
    let mut said = Vec::new();
    for path in paths {
        match (&place, crate::remote_files::place_of(Path::new(path))) {
            (Some((id, _)), Some((other, there))) if other == *id => said.extend_from_slice(there.as_bytes()),
            _ => said.extend_from_slice(path.as_bytes()),
        }
        said.push(end);
    }
    let failed = |e: std::io::Error| format!("git did not run: {e}");
    let mut child = git.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(failed)?;
    let mut input = child.stdin.take();
    // Written beside the reading, or two full pipes wait on each other.
    let writer = std::thread::spawn(move || {
        if let Some(mut input) = input.take() {
            let _ = input.write_all(&said);
        }
    });
    let out = child.wait_with_output().map_err(failed);
    let _ = writer.join();
    out
}

/// `act`, with every path named taken as it is spelled: a file called
/// `a[1].txt` or `*.md` is that file, not a pattern.
fn act_literal(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = at(dir).args(args).env("GIT_LITERAL_PATHSPECS", "1").output().map_err(|e| format!("git did not run: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(why_of(&String::from_utf8_lossy(&out.stderr)))
}

/// Whether a file still has a conflict's markers in it: a line that
/// opens one and a line that closes it.
pub fn has_markers(file: &Path) -> bool {
    let Ok(bytes) = std::fs::read(file) else { return false };
    let text = String::from_utf8_lossy(&bytes);
    let mut opened = false;
    for line in text.lines() {
        if line.starts_with("<<<<<<< ") || line == "<<<<<<<" {
            opened = true;
        } else if opened && (line.starts_with(">>>>>>> ") || line == ">>>>>>>") {
            return true;
        }
    }
    false
}

/// How many conflicts a file still has: the markers that open one.
pub fn conflicts_in(file: &Path) -> usize {
    let Ok(bytes) = std::fs::read(file) else { return 0 };
    String::from_utf8_lossy(&bytes).lines().filter(|l| l.starts_with("<<<<<<< ") || *l == "<<<<<<<").count()
}

/// A commit as the history lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    /// The first characters of `sha`, as git shortens it.
    pub short: String,
    pub author: String,
    /// When it was committed, in seconds since 1970.
    pub when: i64,
    pub summary: String,
    /// The rest of its message.
    pub body: String,
    pub tags: Vec<String>,
    /// The remote's copy of the branch does not have it: it is still to
    /// push, and can be undone without rewriting what others have.
    pub local: bool,
}

/// The last `most` commits of what is checked out, the newest first.
/// Empty before the first commit.
pub fn log(dir: &Path, most: usize) -> Vec<Commit> {
    let Some(out) = git(dir, &["log", "-n", &most.to_string(), "--format=%H%x1f%h%x1f%an%x1f%ct%x1f%s%x1f%b%x1f%D%x1e"]) else { return Vec::new() };
    // Without a copy on a remote to set them against, nothing is called
    // local: there is nowhere to push to, or the branch is not published.
    let unpushed: Option<Vec<String>> = remote(dir).zip(line(dir, &["symbolic-ref", "--short", "-q", "HEAD"])).and_then(|(r, cur)| git(dir, &["rev-list", &format!("refs/remotes/{r}/{cur}..HEAD")])).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect());
    String::from_utf8_lossy(&out)
        .split('\u{1e}')
        .filter_map(|row| {
            let mut f = row.trim_start_matches(['\n', '\r']).split('\u{1f}');
            let sha = f.next().filter(|s| !s.is_empty())?.to_string();
            let (short, author, when, summary, body, refs) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next().unwrap_or(""));
            Some(Commit {
                local: unpushed.as_ref().is_some_and(|u| u.contains(&sha)),
                sha,
                short: short.to_string(),
                author: author.to_string(),
                when: when.parse().unwrap_or(0),
                summary: summary.to_string(),
                body: body.trim().to_string(),
                tags: refs.split(',').filter_map(|r| r.trim().strip_prefix("tag: ")).map(str::to_string).collect(),
            })
        })
        .collect()
}

/// A file a commit changed, by its path from the repository's top: how,
/// and for a rename or a copy the path it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFile {
    pub path: String,
    pub state: State,
    pub from: Option<String>,
}

/// The files a commit changed, against its first parent (so a merge
/// shows what it brought in). A rename is one file, from its old path
/// to its new, and so is a copy, as GitHub Desktop's history lists them.
pub fn commit_files(dir: &Path, sha: &str) -> Vec<CommitFile> {
    let Some(out) = git(dir, &["diff-tree", "-r", "--root", "--no-commit-id", "--name-status", "-z", "-M", "-C", "-m", "--first-parent", sha]) else { return Vec::new() };
    let out = String::from_utf8_lossy(&out);
    let mut parts = out.split('\0').filter(|p| !p.is_empty());
    let mut files = Vec::new();
    while let Some(how) = parts.next() {
        let Some(path) = parts.next() else { break };
        let (state, from) = match how.chars().next() {
            Some('A') => (State::Added, None),
            Some('D') => (State::Deleted, None),
            // A rename or a copy names the old path and then the new one.
            Some(c @ ('R' | 'C')) => {
                let Some(new) = parts.next() else { break };
                files.push(CommitFile { path: new.to_string(), state: if c == 'R' { State::Renamed } else { State::Copied }, from: Some(path.to_string()) });
                continue;
            }
            Some('T') => (State::TypeChanged, None),
            _ => (State::Modified, None),
        };
        files.push(CommitFile { path: path.to_string(), state, from });
    }
    files
}

/// One file's lines as a commit changed them, or a picture's two sides.
pub fn commit_diff(dir: &Path, sha: &str, path: &str) -> Diff {
    commit_diff_in(dir, sha, path, None, Lines::default())
}

/// `commit_diff` for a file renamed or copied from `from`, with `how`
/// many lines: every line of the file around the changes (`whole_view`),
/// as a comparison expanded shows it, and all of a long one.
pub fn commit_diff_in(dir: &Path, sha: &str, path: &str, from: Option<&str>, how: Lines) -> Diff {
    if is_picture(Path::new(path)) {
        // Before is the first parent's, none for a first commit.
        let (before, after) = (blob(dir, &format!("{sha}^:{}", from.unwrap_or(path))), blob(dir, &format!("{sha}:{path}")));
        return Diff { binary: true, pictures: Some(Pictures { before, after }), ..Default::default() };
    }
    let context: &[&str] = if how.whole { &[WHOLE_CONTEXT] } else { &[] };
    // Both paths of a rename, so git sets one against the other.
    let mut paths = vec![format!(":(top,literal){path}")];
    paths.extend(from.map(|f| format!(":(top,literal){f}")));
    let out = at(dir).args(["show", "--no-color", "--no-ext-diff", "--first-parent", "--format=", "-M", "-C", "--find-copies-harder"]).args(context).args([sha, "--"]).args(&paths).env("GIT_OPTIONAL_LOCKS", "0").output().ok().filter(|o| o.status.success());
    let d = out.map(|o| parse_diff_upto(&String::from_utf8_lossy(&o.stdout), how.most())).unwrap_or_default();
    if how.whole { whole_view(d) } else { d }
}

/// The context that takes in every line of a file: git counts it in
/// lines, and no file it shows here is longer.
const WHOLE_CONTEXT: &str = "-U100000000";

/// A comparison with every line of the file: the head git writes over
/// the one stretch left, which says nothing then, taken out.
fn whole_view(mut d: Diff) -> Diff {
    let heads: Vec<usize> = d.rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Hunk(_))).map(|(ix, _)| ix).collect();
    if heads.is_empty() {
        return d;
    }
    let before = |ix: usize| heads.iter().filter(|h| **h < ix).count();
    d.words = std::mem::take(&mut d.words).into_iter().map(|(ix, w)| (ix - before(ix), w)).collect();
    d.rows.retain(|r| !matches!(r, Row::Hunk(_)));
    d
}

/// A new commit that takes back what `sha` changed. Git refuses when
/// that does not fit what is here now, or with changes of the person's
/// in its way; a revert left half done is given up, so either the
/// commit is made or nothing has moved.
pub fn revert(dir: &Path, sha: &str) -> Result<(), String> {
    act(dir, &["revert", "--no-edit", sha]).inspect_err(|_| {
        let _ = act(dir, &["revert", "--abort"]);
    })
}

/// Take the last commit back, keeping everything it changed as changes
/// not yet committed, staged: what was committed can be committed
/// again, differently. Only a commit the remote does not have: one that
/// was pushed is others' too, and taking it back here would rewrite
/// what they have. Its message comes back for the fields it was typed in.
pub fn undo_last(dir: &Path) -> Result<(String, String), String> {
    let last = log(dir, 1).into_iter().next().ok_or("there is no commit to take back")?;
    if !last.local {
        return Err("the last commit is on the remote already; revert it instead".to_string());
    }
    if line(dir, &["rev-parse", "--verify", "-q", "HEAD~1"]).is_none() {
        return Err("the first commit cannot be taken back".to_string());
    }
    act(dir, &["reset", "--soft", "HEAD~1"])?;
    Ok((last.summary, last.body))
}

/// The top folder of the repository `dir` is in.
pub fn top(dir: &Path) -> Option<PathBuf> {
    let top = line(dir, &["rev-parse", "--show-toplevel"])?;
    // Git there names its folder there: the copy's is the one here.
    Some(match crate::remote_files::place_of(dir) {
        Some((id, _)) => crate::remote_files::local_of(&crate::remote::folder(&id, &top))?,
        None => PathBuf::from(top),
    })
}

/// A file as a commit has it, on the host's pages: `/blob/<sha>/<path>`
/// where a commit's page is at `/commit/<sha>`.
pub fn file_url(dir: &Path, sha: &str, path: &str) -> Option<String> {
    commit_url(dir, sha).map(|url| format!("{}/{path}", url.replacen("/commit/", "/blob/", 1)))
}

/// A commit's page on the host, where the remote is one of the hosts
/// that have such pages at `/commit/<sha>` (GitHub, GitLab, Gitea).
pub fn commit_url(dir: &Path, sha: &str) -> Option<String> {
    repo_url(dir).map(|url| format!("{url}/commit/{sha}"))
}

/// The repository's own page on its host: the remote's address as a
/// web one. None for a remote that is a folder, or with no remote.
pub fn repo_url(dir: &Path) -> Option<String> {
    web_of(&remote(dir).and_then(|r| line(dir, &["remote", "get-url", &r]))?)
}

/// A remote's address as the page it is at on the web: `https://`,
/// the host, the path with its `.git` taken off, whether it was given
/// over https, ssh or in git's own `git@host:path` form.
pub fn web_of(url: &str) -> Option<String> {
    let (host, _) = host_of(url);
    if host.is_empty() {
        return None;
    }
    // After the host: a port with a scheme (`ssh://git@host:22/path`),
    // else the colon of `git@host:path`.
    let rest = url.split_once(&host)?.1;
    let rest = if url.contains("://") { rest.trim_start_matches(|c: char| c == ':' || c.is_ascii_digit()) } else { rest.trim_start_matches(':') };
    let path = rest.trim_start_matches('/').trim_end_matches('/').trim_end_matches(".git");
    (!path.is_empty()).then(|| format!("https://{host}/{path}"))
}

/// What the host is called on a button that opens a page there.
pub fn host_name(host: &str) -> &'static str {
    match host {
        "github.com" => "GitHub",
        "gitlab.com" => "GitLab",
        "bitbucket.org" => "Bitbucket",
        "codeberg.org" => "Codeberg",
        _ => "the Web",
    }
}

/// Where the remote is, and how the machine would sign in to it: what
/// the window goes by to say how.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Account {
    /// The remote's address as git has it.
    pub url: String,
    /// Its host: "github.com".
    pub host: String,
    /// Reached over ssh, with a key, and not over https, with a token.
    pub ssh: bool,
    /// The helpers git asks for a name and a password, as configured.
    pub helpers: Vec<String>,
    /// GitHub's own command line tool, when it is installed.
    pub gh: Option<PathBuf>,
    /// Whether that tool says someone is signed in to the host.
    pub gh_signed: bool,
}

impl Account {
    pub fn github(&self) -> bool {
        self.host == "github.com" || self.host.is_empty()
    }
}

/// The host of a remote's address: `https://host/x`, `ssh://git@host/x`
/// and `git@host:x` all name one. A folder names none, `C:/x` on Windows
/// too: one letter before the colon is a drive, as git has it.
pub fn host_of(url: &str) -> (String, bool) {
    if let Some(rest) = url.split_once("://").map(|(_, r)| r) {
        let host = rest.split('/').next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or(host).split(':').next().unwrap_or("");
        return (host.to_string(), url.starts_with("ssh://"));
    }
    let drive = |before: &str| before.len() == 1 && before.chars().all(|c| c.is_ascii_alphabetic());
    match url.split_once(':') {
        Some((before, _)) if !before.contains(['/', '\\']) && !before.is_empty() && !drive(before) => (before.rsplit('@').next().unwrap_or(before).to_string(), true),
        _ => (String::new(), false),
    }
}

/// How this machine would sign in to the repository's remote. It asks
/// the tools and opens no credential.
pub fn account(dir: &Path) -> Account {
    let url = remote(dir).and_then(|r| line(dir, &["remote", "get-url", &r])).unwrap_or_default();
    let (host, ssh) = host_of(&url);
    let helpers = git(dir, &["config", "--get-all", "credential.helper"]).map(|o| String::from_utf8_lossy(&o).lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default();
    let gh = gh_binary();
    let gh_signed = gh.as_ref().is_some_and(|g| {
        let mut c = crate::process::command(g);
        c.args(["auth", "status"]);
        if !host.is_empty() {
            c.args(["--hostname", &host]);
        }
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
    });
    Account { url, host, ssh, helpers, gh, gh_signed }
}

/// GitHub's command line tool, on `PATH` or where Homebrew puts it.
fn gh_binary() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["gh.exe"] } else { &["gh"] };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if !cfg!(windows) {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs.into_iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// Check `name` out. A branch only a remote has becomes a local one
/// that follows it, as `git switch` does it. Git refuses when what is
/// changed here would be written over, and nothing is forced.
pub fn switch(dir: &Path, name: &str) -> Result<(), String> {
    act(dir, &["switch", name])
}

/// Make the branch `name` from what is checked out, and check it out.
pub fn create(dir: &Path, name: &str) -> Result<(), String> {
    act(dir, &["switch", "-c", name])
}

/// What becomes of the changes not yet committed when the branch is
/// changed, as GitHub Desktop asks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carry {
    /// They stay with the branch being left, in a stash named for it,
    /// and are put back from there (`restore`).
    Leave,
    /// They come along to the branch gone to.
    Bring,
}

/// The name GitHub Desktop gives the stash of the changes left on a
/// branch, so that app and this one see the same ones.
const LEFT_MARK: &str = "!!GitHub_Desktop";

fn left_name(branch: &str) -> String {
    format!("{LEFT_MARK}<{branch}>")
}

/// The stashes holding changes left on `branch`, newest first, by the
/// name git takes for each (`stash@{0}`).
fn left_on(dir: &Path, branch: &str) -> Vec<String> {
    let Some(out) = git(dir, &["stash", "list", "--format=%gd%x1f%gs"]) else { return Vec::new() };
    let name = left_name(branch);
    String::from_utf8_lossy(&out).lines().filter_map(|l| l.split_once('\u{1f}')).filter(|(_, said)| said.ends_with(&name)).map(|(at, _)| at.to_string()).collect()
}

/// Whether anything here is not committed: changed, staged, or new and
/// not ignored.
pub fn dirty(dir: &Path) -> bool {
    git(dir, &["status", "--porcelain", "--untracked-files=normal"]).is_some_and(|out| !out.iter().all(u8::is_ascii_whitespace))
}

/// The files with a conflict git is still waiting to have resolved.
pub fn unmerged(dir: &Path) -> Vec<String> {
    git(dir, &["diff", "--name-only", "--diff-filter=U"]).map(|out| String::from_utf8_lossy(&out).lines().map(str::to_string).collect()).unwrap_or_default()
}

/// A few of `files` by name, for a sentence: "a, b and 3 more".
pub fn name_some(files: &[String]) -> String {
    let shown: Vec<&str> = files.iter().take(4).map(String::as_str).collect();
    match files.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// The commit `name` would check out: the local branch, else a remote's.
fn tip(dir: &Path, name: &str) -> Option<String> {
    line(dir, &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}^{{commit}}")]).or_else(|| {
        let refs = git(dir, &["for-each-ref", "--format=%(refname)", "refs/remotes"])?;
        let found = String::from_utf8_lossy(&refs).lines().find(|r| r.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')).is_some_and(|(_, b)| b == name))?.to_string();
        line(dir, &["rev-parse", "--verify", "-q", &format!("{found}^{{commit}}")])
    })
}

/// The files whose changes here would not go onto the branch `name`:
/// asked of git without touching a file (`stash create` makes a commit
/// of the changes and leaves them where they are, `merge-tree` merges
/// in memory). Empty when they all fit, which is what `Carry::Bring`
/// needs. A new file counts when the branch has a file of its name.
pub fn misfits(dir: &Path, name: &str) -> Vec<String> {
    let Some(theirs) = tip(dir, name) else { return Vec::new() };
    let mut bad = Vec::new();
    if let Some(mine) = line(dir, &["stash", "create"]) {
        let out = at(dir).args(["merge-tree", "--write-tree", "--name-only", "--no-messages", "--merge-base=HEAD", &theirs, &mine]).output();
        match out {
            // Exit 1 is "merged, with conflicts": the tree's id, then the files.
            Ok(o) if o.status.code() == Some(1) => bad.extend(String::from_utf8_lossy(&o.stdout).lines().skip(1).filter(|l| !l.is_empty()).map(str::to_string)),
            Ok(o) if o.status.success() => {}
            // A git too old to merge in memory: every changed file the
            // two branches differ in counts, which is what git itself
            // refuses a plain switch over.
            _ => {
                let differ = git(dir, &["diff", "--name-only", "HEAD", &theirs]).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
                let changed = git(dir, &["diff", "--name-only", "HEAD"]).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
                bad.extend(changed.into_iter().filter(|c| differ.contains(c)));
            }
        }
    }
    let fresh = git(dir, &["ls-files", "--others", "--exclude-standard"]).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    if !fresh.is_empty() {
        let there: std::collections::HashSet<String> = git(dir, &["ls-tree", "-r", "--name-only", &theirs]).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect()).unwrap_or_default();
        bad.extend(fresh.into_iter().filter(|f| there.contains(f)));
    }
    bad.sort();
    bad.dedup();
    bad
}

/// Check `name` out (or make it, with `create`) with changes not yet
/// committed, which go where `carry` says. All or nothing: either the
/// branch is changed and every change is where it was asked to go, or
/// nothing has moved and the reason comes back. No path leaves a
/// conflict behind, and none throws a change away.
pub fn switch_with(dir: &Path, name: &str, create: bool, carry: Carry) -> Result<(), String> {
    switch_how(dir, name, create, None, carry)
}

/// Make the branch `name` from the branch `base`, which need not be the
/// one checked out, and check it out, with the changes not yet
/// committed going where `carry` says: all or nothing, as `switch_with`
/// is. Brought along, they have to fit on `base`.
pub fn create_from(dir: &Path, name: &str, base: &str, carry: Carry) -> Result<(), String> {
    let here = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    switch_how(dir, name, true, Some(base).filter(|b| here.as_deref() != Some(*b)), carry)
}

fn switch_how(dir: &Path, name: &str, create: bool, base: Option<&str>, carry: Carry) -> Result<(), String> {
    let open = unmerged(dir);
    if !open.is_empty() {
        return Err(format!("{} to resolve first: {}", if open.len() == 1 { "a file has a conflict".to_string() } else { format!("{} files have conflicts", open.len()) }, name_some(&open)));
    }
    let go = |dir: &Path| match (create, base) {
        (true, Some(base)) => act(dir, &["switch", "-c", name, base]),
        (true, None) => self::create(dir, name),
        _ => switch(dir, name),
    };
    if !dirty(dir) {
        return go(dir);
    }
    // Where to come back to if the changes cannot be put down.
    let from = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    match carry {
        Carry::Leave => {
            let from = from.ok_or("no branch is checked out to leave the changes on")?;
            act(dir, &["stash", "push", "--include-untracked", "-m", &left_name(&from)])?;
            // Not switched after all: the changes go back where they were.
            go(dir).inspect_err(|_| {
                let _ = act(dir, &["stash", "pop"]);
            })
        }
        Carry::Bring => {
            // A branch made from here starts with what is here, so the
            // changes always fit; made from another branch, they have to
            // fit on that one.
            if let Some(onto) = if create { base } else { Some(name) } {
                let bad = misfits(dir, onto);
                if !bad.is_empty() {
                    return Err(format!("your changes do not fit on {onto}: {} would conflict", name_some(&bad)));
                }
            }
            // Git takes changes along by itself when none of them is to
            // a file the two branches differ in.
            if go(dir).is_ok() {
                return Ok(());
            }
            let back = from.clone().or_else(|| line(dir, &["rev-parse", "HEAD"])).ok_or("nothing is checked out")?;
            act(dir, &["stash", "push", "--include-untracked", "-m", &format!("Emaki: changes brought to {name}")])?;
            go(dir).inspect_err(|_| {
                let _ = act(dir, &["stash", "pop"]);
            })?;
            if act(dir, &["stash", "pop"]).is_ok() {
                return Ok(());
            }
            // They did not go on after all (the check above should have
            // said so). Git kept the stash, so the half-applied files are
            // cleared, the branch left is checked out again, and the
            // changes are put back on it.
            let fresh = git(dir, &["ls-tree", "-r", "--name-only", "stash@{0}^3"]).map(|o| String::from_utf8_lossy(&o).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
            act(dir, &["reset", "--hard", "-q"])?;
            for f in fresh {
                let _ = std::fs::remove_file(dir.join(f));
            }
            if create {
                act(dir, &["switch", "-q", if from.is_some() { &back } else { "--detach" }])?;
                let _ = act(dir, &["branch", "-D", name]);
            } else if from.is_some() {
                act(dir, &["switch", "-q", &back])?;
            } else {
                act(dir, &["switch", "-q", "--detach", &back])?;
            }
            act(dir, &["stash", "pop"])?;
            Err(format!("your changes do not fit on {name}, so nothing was switched"))
        }
    }
}

/// Put back the changes last left on the branch checked out. Git
/// refuses, and keeps them, when they would write over a change here.
pub fn restore(dir: &Path) -> Result<(), String> {
    let cur = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).ok_or("no branch is checked out")?;
    let at = left_on(dir, &cur).into_iter().next().ok_or("nothing was left on this branch")?;
    act(dir, &["stash", "pop", &at])
}

/// Whether git would take `name` as a branch's name.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && command().args(["check-ref-format", "--branch", name]).output().is_ok_and(|o| o.status.success())
}

/// The most lines of a comparison that are kept, and the most of a file
/// with no earlier version that is read; then the same when all of a
/// long one is asked for, past which a comparison is too long to set out.
const DIFF_LINES: usize = 5000;
const DIFF_BYTES: usize = 400_000;
const DIFF_ALL_LINES: usize = 200_000;
const DIFF_ALL_BYTES: usize = 40_000_000;

/// How much of a comparison is read: `whole`, every line of the file
/// around the changes; `all`, past the length a comparison is cut at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lines {
    pub whole: bool,
    pub all: bool,
}

impl Lines {
    fn most(self) -> usize {
        if self.all { DIFF_ALL_LINES } else { DIFF_LINES }
    }

    fn bytes(self) -> usize {
        if self.all { DIFF_ALL_BYTES } else { DIFF_BYTES }
    }
}

/// A submodule's change: the commit it was at and the one it is at
/// (either none where it was added or taken out), and whether its own
/// files have changes it has not committed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Submodule {
    pub from: Option<String>,
    pub to: Option<String>,
    pub dirty: bool,
}

/// A line of a comparison, set side by side: what was on the left, what
/// is on the right, each with its number in its own file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Where a stretch begins: git's "@@ -68,20 +68,24 @@" and the
    /// words after it.
    Hunk(String),
    Same { old: u32, new: u32, text: String },
    /// A line taken out, put in, or one of each side by side.
    Changed { left: Option<(u32, String)>, right: Option<(u32, String)> },
}

/// One file's changes against the last commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    pub rows: Vec<Row>,
    pub added: usize,
    pub removed: usize,
    /// Not text: there are no lines to set side by side.
    pub binary: bool,
    /// Longer than is kept; the rows are its beginning.
    pub cut: bool,
    /// A picture's bytes before and after, in place of lines: none for
    /// a file of another kind.
    pub pictures: Option<Pictures>,
    /// For a row with a line on both sides, by its place in `rows`: the
    /// bytes of the left line taken out and of the right one put in.
    pub words: std::collections::BTreeMap<usize, [Vec<Range<usize>>; 2]>,
    /// The file's mode before and after, as git writes them (`100644`,
    /// `100755`, `120000` for a symbolic link), where it changed.
    pub modes: Option<[String; 2]>,
    /// Every line changed is the same but for how it ends: the endings
    /// before and after, `LF` or `CRLF`.
    pub endings: Option<[&'static str; 2]>,
    /// Every line changed is the same but for its spaces and tabs.
    pub whitespace: bool,
    /// A submodule's commit, in place of lines.
    pub submodule: Option<Submodule>,
    /// Of a file with a conflict, how many it still has.
    pub conflicts: Option<usize>,
}

/// A picture as the last commit had it and as it is now, or as a commit
/// found it and left it. A side is `None` where the file was not there:
/// added, or deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pictures {
    pub before: Option<std::sync::Arc<[u8]>>,
    pub after: Option<std::sync::Arc<[u8]>>,
}

/// The kinds of picture compared as pictures: what the window can draw.
pub const PICTURE_KINDS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tif", "tiff", "ico", "pbm", "pgm", "ppm"];

/// Whether `path` is a picture the window can draw, by its extension.
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURE_KINDS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The most of one side of a picture that is read.
const PICTURE_BYTES: usize = 40_000_000;

/// A file as git has it at `spec` (`HEAD:./a.png`, `<sha>:a.png`), when
/// it has it and it is not too large to show.
fn blob(dir: &Path, spec: &str) -> Option<std::sync::Arc<[u8]>> {
    let out = at(dir).args(["show", spec]).env("GIT_OPTIONAL_LOCKS", "0").output().ok().filter(|o| o.status.success())?;
    (out.stdout.len() <= PICTURE_BYTES).then(|| out.stdout.into())
}

/// What `path` holds now against what the last commit has. A file git
/// does not track yet is all new lines.
pub fn diff(dir: &Path, path: &Path, state: State) -> Diff {
    diff_in(dir, path, state, None, Lines::default())
}

/// `diff` of a file renamed or copied from `from`, set against the old
/// file as the last commit has it, and with `how` many lines: every line
/// of the file around the changes, as a comparison expanded shows it,
/// and all of a long one.
pub fn diff_in(dir: &Path, path: &Path, state: State, from: Option<&Path>, how: Lines) -> Diff {
    let from = from.filter(|_| matches!(state, State::Renamed | State::Copied));
    if is_picture(path) {
        // The last commit's copy, else the one staged before the first
        // commit; and the file as it is, unless it has gone. A picture
        // renamed was at its old path.
        let was = from.unwrap_or(path);
        let rel = was.strip_prefix(dir).unwrap_or(was).to_string_lossy().replace('\\', "/");
        let before = if state == State::Untracked { None } else { blob(dir, &format!("HEAD:./{rel}")).or_else(|| blob(dir, &format!(":./{rel}"))) };
        let after = std::fs::read(path).ok().filter(|b| b.len() <= PICTURE_BYTES).map(Into::into);
        return Diff { binary: true, pictures: Some(Pictures { before, after }), ..Default::default() };
    }
    // A folder git names whole is a repository of its own, which a
    // commit takes in as a submodule at the commit it is at.
    if state == State::Untracked && path.is_dir() {
        return Diff { submodule: Some(Submodule { from: None, to: line(path, &["rev-parse", "HEAD"]), dirty: false }), ..Default::default() };
    }
    if state == State::Untracked {
        return whole_file(path, how);
    }
    let context: &[&str] = if how.whole { &[WHOLE_CONTEXT] } else { &[] };
    let mut d = match from {
        Some(from) => moved_diff(dir, path, from, context, how),
        None => {
            let run = |base: &[&str]| at(dir).args(["diff", "--no-color", "--no-ext-diff"]).args(context).args(base).arg("--").arg(path).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_LITERAL_PATHSPECS", "1").output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string());
            // Before the first commit there is no HEAD to compare with,
            // and what is staged is all there is.
            match run(&["HEAD"]).or_else(|| run(&["--cached"])) {
                Some(text) => parse_diff_upto(&text, how.most()),
                None => Diff::default(),
            }
        }
    };
    if state == State::Conflict {
        d.conflicts = Some(conflicts_in(path));
    }
    if how.whole { whole_view(d) } else { d }
}

/// A rename's or a copy's lines: the old path as the last commit has it
/// against the new one as it is, both named to git so it sets one
/// against the other, and only the lines that changed show. A rename
/// git has staged is in the index; one made in the work tree is not,
/// and git is asked again on a spare copy of the index with the new file
/// in it as intent-to-add, as the status found it.
fn moved_diff(dir: &Path, path: &Path, from: &Path, context: &[&str], how: Lines) -> Diff {
    let ask = |g: Git| g.args(["diff", "--no-color", "--no-ext-diff", "-M", "-C", "--find-copies-harder"]).args(context).args(["HEAD", "--"]).arg(from).arg(path).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string());
    let paired = |text: &String| text.lines().any(|l| l.starts_with("rename from ") || l.starts_with("copy from "));
    let text = ask(at(dir).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_LITERAL_PATHSPECS", "1")).filter(paired).or_else(|| SpareIndex::new(dir, &[path.to_path_buf()]).and_then(|spare| ask(spare.git())));
    text.map(|t| parse_diff_upto(&moved_only(&t), how.most())).unwrap_or_default()
}

/// Of a comparison of a rename's or a copy's two paths, the part that is
/// the rename or the copy: a copy's source is still there, and its own
/// changes are a row of their own.
fn moved_only(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with("diff --git ") || parts.is_empty() {
            parts.push(String::new());
        }
        if let Some(last) = parts.last_mut() {
            last.push_str(line);
        }
    }
    let moved: Vec<&String> = parts.iter().filter(|p| p.lines().any(|l| l.starts_with("rename from ") || l.starts_with("copy from "))).collect();
    if moved.is_empty() { text.to_string() } else { moved.into_iter().map(String::as_str).collect() }
}

fn whole_file(path: &Path, how: Lines) -> Diff {
    let Ok(bytes) = std::fs::read(path) else { return Diff::default() };
    let cut = bytes.len() > how.bytes();
    let head = &bytes[..bytes.len().min(how.bytes())];
    if head.contains(&0) {
        return Diff { binary: true, ..Default::default() };
    }
    let text = String::from_utf8_lossy(head);
    let mut d = Diff { cut, ..Default::default() };
    for (ix, line) in text.lines().enumerate() {
        if ix >= how.most() {
            d.cut = true;
            break;
        }
        d.rows.push(Row::Changed { left: None, right: Some((ix as u32 + 1, clean(line))) });
        d.added += 1;
    }
    d
}

/// A line as it is drawn: a tab is four spaces, and no carriage return.
fn clean(line: &str) -> String {
    line.trim_end_matches('\r').replace('\t', "    ")
}

/// `git diff` for one file as rows. Lines taken out and the lines put
/// in after them sit side by side, the first with the first.
pub fn parse_diff(text: &str) -> Diff {
    parse_diff_upto(text, DIFF_LINES)
}

/// `parse_diff`, keeping at most `most` rows. A file whose kind changed
/// (a file made a symbolic link) is two comparisons in one, each with
/// its own head, read one after the other.
pub fn parse_diff_upto(text: &str, most: usize) -> Diff {
    let mut d = Diff::default();
    let (mut old, mut new) = (0u32, 0u32);
    let mut inside = false;
    // The removed lines of the run being read, and where its rows began.
    let mut pending: Vec<usize> = Vec::new();
    // Whether each side of each row ended in a carriage return, which
    // the row's words no longer show.
    let mut cr: Vec<[Option<bool>; 2]> = Vec::new();
    let (mut old_mode, mut new_mode, mut gitlink) = (None::<String>, None::<String>, false);
    // Lines end at "\n" alone, so a "\r" before it is still there to see.
    for line in text.split_terminator('\n') {
        if d.rows.len() >= most {
            d.cut = true;
            break;
        }
        if line.starts_with("diff --git ") {
            inside = false;
            pending.clear();
            continue;
        }
        if let Some(rest) = line.strip_prefix("@@ ") {
            let nums = rest.split(" @@").next().unwrap_or("");
            let start = |sign: char| nums.split(' ').find_map(|p| p.strip_prefix(sign)).and_then(|p| p.split(',').next()).and_then(|n| n.parse::<u32>().ok()).unwrap_or(1);
            (old, new) = (start('-'), start('+'));
            inside = true;
            pending.clear();
            d.rows.push(Row::Hunk(line.trim_end_matches('\r').to_string()));
            cr.push([None, None]);
            continue;
        }
        if !inside {
            let line = line.trim_end_matches('\r');
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                d.binary = true;
            } else if let Some(m) = line.strip_prefix("old mode ").or_else(|| line.strip_prefix("deleted file mode ")) {
                old_mode = Some(m.to_string());
            } else if let Some(m) = line.strip_prefix("new mode ").or_else(|| line.strip_prefix("new file mode ")) {
                new_mode = Some(m.to_string());
            } else if line.starts_with("index ") && line.ends_with(" 160000") {
                gitlink = true;
            }
            continue;
        }
        let ends_cr = line.ends_with('\r');
        let (mark, body) = match line.chars().next() {
            Some(c) => line.split_at(c.len_utf8()),
            None => ("", ""),
        };
        match mark {
            "-" => {
                pending.push(d.rows.len());
                d.rows.push(Row::Changed { left: Some((old, clean(body))), right: None });
                cr.push([Some(ends_cr), None]);
                old += 1;
                d.removed += 1;
            }
            "+" => {
                let put = (new, clean(body));
                // Beside the first removed line still alone, else a row of its own.
                match (!pending.is_empty()).then(|| pending.remove(0)) {
                    Some(at) => {
                        if let Row::Changed { right, .. } = &mut d.rows[at] {
                            *right = Some(put);
                        }
                        cr[at][1] = Some(ends_cr);
                    }
                    None => {
                        d.rows.push(Row::Changed { left: None, right: Some(put) });
                        cr.push([None, Some(ends_cr)]);
                    }
                }
                new += 1;
                d.added += 1;
            }
            // "\ No newline at end of file" is about the line before it.
            "\\" => {}
            _ => {
                pending.clear();
                d.rows.push(Row::Same { old, new, text: clean(body) });
                cr.push([None, None]);
                old += 1;
                new += 1;
            }
        }
    }
    if let (Some(a), Some(b)) = (&old_mode, &new_mode) {
        if a != b {
            d.modes = Some([a.clone(), b.clone()]);
        }
    }
    let changed: Vec<(usize, Option<&str>, Option<&str>)> = d.rows.iter().enumerate().filter_map(|(ix, r)| match r {
        Row::Changed { left, right } => Some((ix, left.as_ref().map(|(_, t)| t.as_str()), right.as_ref().map(|(_, t)| t.as_str()))),
        _ => None,
    }).collect();
    // A submodule's lines are only the commit it is at: "Subproject
    // commit <sha>", with "-dirty" after it when its own files changed.
    let commit_of = |t: &str| t.strip_prefix("Subproject commit ").map(str::to_string);
    if !changed.is_empty() && (gitlink || new_mode.as_deref() == Some("160000") || old_mode.as_deref() == Some("160000")) && changed.iter().all(|(_, l, r)| l.is_none_or(|t| t.starts_with("Subproject commit ")) && r.is_none_or(|t| t.starts_with("Subproject commit "))) {
        let from = changed.iter().find_map(|(_, l, _)| l.and_then(commit_of)).map(|s| s.trim_end_matches("-dirty").to_string());
        let to = changed.iter().find_map(|(_, _, r)| r.and_then(commit_of));
        let dirty = to.as_ref().is_some_and(|t| t.ends_with("-dirty"));
        d.submodule = Some(Submodule { from, to: to.map(|t| t.trim_end_matches("-dirty").to_string()), dirty });
    } else if !changed.is_empty() {
        // Every line the same but for how it ends, the same way each.
        let ends: Vec<(Option<bool>, Option<bool>)> = changed.iter().map(|(ix, _, _)| (cr[*ix][0], cr[*ix][1])).collect();
        let same_words = changed.iter().all(|(_, l, r)| l.is_some() && l == r);
        if same_words && ends.windows(2).all(|w| w[0] == w[1]) {
            if let (Some(a), Some(b)) = ends[0] {
                let name = |crlf: bool| if crlf { "CRLF" } else { "LF" };
                if a != b {
                    d.endings = Some([name(a), name(b)]);
                }
            }
        }
        // Or the same but for spaces and tabs, a line put in or taken
        // out by itself being only spaces.
        let bare = |t: Option<&str>| t.unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect::<String>();
        d.whitespace = d.endings.is_none() && changed.iter().all(|(_, l, r)| bare(*l) == bare(*r));
    }
    // As GitHub Desktop marks them: only in a run of changed lines with as
    // many taken out as put in, every row of it a pair.
    let mut ix = 0;
    while ix < d.rows.len() {
        let run = d.rows[ix..].iter().take_while(|r| matches!(r, Row::Changed { .. })).count();
        if run == 0 {
            ix += 1;
            continue;
        }
        if d.rows[ix..ix + run].iter().all(|r| matches!(r, Row::Changed { left: Some(_), right: Some(_) })) {
            for at in ix..ix + run {
                if let Row::Changed { left: Some((_, a)), right: Some((_, b)) } = &d.rows[at] {
                    if let Some(marks) = word_changes(a, b) {
                        d.words.insert(at, marks);
                    }
                }
            }
        }
        ix += run;
    }
    d
}

/// What of a line was taken out and what of the line beside it put in,
/// as GitHub Desktop marks them (`relativeChanges`): what stands between
/// the start the two have in common and the end they have in common, one
/// span a side, empty where nothing was. None for lines too long to
/// compare.
pub fn word_changes(old: &str, new: &str) -> Option<[Vec<Range<usize>>; 2]> {
    if old.len().max(new.len()) > 4096 {
        return None;
    }
    let prefix: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
    let (a, b) = (&old[prefix..], &new[prefix..]);
    let suffix: usize = a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let span = |line: &str| Some(prefix..line.len() - suffix).filter(|r| !r.is_empty()).into_iter().collect::<Vec<_>>();
    let marks = [span(old), span(new)];
    (!(marks[0].is_empty() && marks[1].is_empty())).then_some(marks)
}

/// How a run of lines in a file differs from what git has of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineChange {
    /// Lines git does not have.
    Added,
    /// Lines that stand where others stood.
    Modified,
    /// Lines git has that are gone from here: the mark is a place, the
    /// top of `line`, and takes no lines up.
    Deleted,
}

/// One run of changed lines: where it starts (from 0), how many lines
/// it is (none for `Deleted`), and how it changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineMark {
    pub line: usize,
    pub lines: usize,
    pub kind: LineChange,
}

/// What git has of a file to compare it with: the copy in the index,
/// which is the last commit's until something is staged. VS Code's
/// editor marks a file against the same thing. `None` for a file git
/// does not track, or one in no repository: nothing to compare with,
/// and no marks.
pub fn base_text(file: &Path) -> Option<String> {
    let (dir, name) = (file.parent()?, file.file_name()?.to_str()?);
    let out = git(dir, &["show", &format!(":./{name}")])?;
    String::from_utf8(out).ok()
}

/// One place a file differs from git's copy: the lines git has there
/// and the lines that stand there now (either may be none), by line
/// from 0. Lines are counted as `str::split_inclusive('\n')` cuts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// Where `now` differs from `base`, line by line (Myers', by `similar`).
pub fn line_hunks(base: &str, now: &str) -> Vec<Hunk> {
    use similar::DiffOp;
    similar::TextDiff::from_lines(base, now)
        .ops()
        .iter()
        .filter_map(|op| match *op {
            DiffOp::Equal { .. } => None,
            DiffOp::Insert { old_index, new_index, new_len } => Some(Hunk { old: old_index..old_index, new: new_index..new_index + new_len }),
            DiffOp::Delete { old_index, old_len, new_index } => Some(Hunk { old: old_index..old_index + old_len, new: new_index..new_index }),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => Some(Hunk { old: old_index..old_index + old_len, new: new_index..new_index + new_len }),
        })
        .collect()
}

/// The marks an editor's margin shows for those places, each with the
/// place it belongs to: added, modified, and where lines were taken
/// from.
pub fn hunk_marks(hunks: &[Hunk]) -> Vec<(usize, LineMark)> {
    let mut marks = Vec::new();
    for (ix, h) in hunks.iter().enumerate() {
        let (old_len, new_len) = (h.old.len(), h.new.len());
        // Lines in the place of others, and not as many: as many as
        // there were are changed, and what is over is new, or what is
        // short was taken out. One run marked "changed" whole called
        // three lines changed where one was and two were put in under
        // it.
        let both = old_len.min(new_len);
        if both > 0 {
            marks.push((ix, LineMark { line: h.new.start, lines: both, kind: LineChange::Modified }));
        }
        if new_len > both {
            marks.push((ix, LineMark { line: h.new.start + both, lines: new_len - both, kind: LineChange::Added }));
        } else if old_len > both {
            marks.push((ix, LineMark { line: h.new.start + both, lines: 0, kind: LineChange::Deleted }));
        }
    }
    marks
}

/// The lines of `now` that differ from `base`, as an editor marks them
/// in its margin.
pub fn line_marks(base: &str, now: &str) -> Vec<LineMark> {
    hunk_marks(&line_hunks(base, now)).into_iter().map(|(_, mark)| mark).collect()
}

/// The lines `range` of a text, whole, with their line breaks, and
/// where they are in it by byte.
pub fn lines_of(text: &str, range: &Range<usize>) -> (Range<usize>, String) {
    let mut at = 0;
    let (mut from, mut to) = (text.len(), text.len());
    for (ix, line) in text.split_inclusive('\n').enumerate() {
        if ix == range.start {
            from = at;
        }
        if ix == range.end {
            to = at;
            break;
        }
        at += line.len();
    }
    let from = from.min(to);
    (from..to, text[from..to].to_string())
}
