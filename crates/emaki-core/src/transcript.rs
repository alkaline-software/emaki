//! Reading Claude Code's JSONL transcripts.
//!
//! The transcript is the source of truth. Two access patterns:
//!
//! - `TranscriptTail`: incremental, byte-offset based, for live sessions.
//! - `peek` / `index_claude`: cheap metadata scan across every project.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::build::{turn_state, user_prompt_text, Phase, TurnState};
use crate::json::*;
use crate::model::AgentId;
use crate::paths;

/// A transcript line can legitimately be large, but beyond this is corruption.
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

fn parse_row(raw: &[u8]) -> Option<Value> {
    if raw.iter().all(u8::is_ascii_whitespace) || unshown(raw) {
        return None;
    }
    // The bytes as they are; a row with some that are no letters is read
    // with those replaced.
    serde_json::from_slice::<Value>(raw).or_else(|_| serde_json::from_str(&String::from_utf8_lossy(raw))).ok().filter(Value::is_object)
}

/// A row nothing here reads, known by how it starts, so it is not parsed:
/// Claude Code's own record of each request it sent (`api-request`,
/// `api-request-blob`, `api-request-shape`). They are over half of a long
/// session's bytes, and parsing them was most of its open.
fn unshown(raw: &[u8]) -> bool {
    raw.starts_with(b"{\"type\":\"api-request")
}

/// Parse an entire transcript. Bad lines are skipped, not fatal.
/// A row as it is kept once read: a picture's bytes dropped, the `data`
/// of an image block's `source` at any depth and a file read's `base64`.
/// They are most of a long session's bytes (one of 249 MB held 58 MB of
/// anything else); the model names a picture and does not hold it
/// (`build::attachments_of`), and a picture is read from the file when it
/// is drawn (`image_block_bytes`). A string put in its place, since one
/// cleared keeps its room.
pub fn without_pictures(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("image") {
                if let Some(Value::String(data)) = map.get_mut("source").and_then(|s| s.get_mut("data")) {
                    *data = String::new();
                }
            }
            if let Some(Value::String(bytes)) = map.get_mut("base64") {
                *bytes = String::new();
            }
            for (_, child) in map.iter_mut() {
                without_pictures(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(without_pictures),
        _ => {}
    }
}

pub fn read_all(path: &Path) -> Vec<Value> {
    TranscriptTail::new(path.to_path_buf()).read_whole()
}

/// How much of a file is read and parsed at a time: a transcript of a few
/// hundred megabytes is several times that as rows.
const STEP: u64 = 16 << 20;

/// `f` of each, by several threads at once where there are several, in order.
pub(crate) fn side_by_side<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 6).min(items.len());
    if threads < 2 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let one = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(i) else { return mine };
                mine.push((i, f(item)));
            }
        };
        let others: Vec<_> = (0..threads).map(|_| scope.spawn(one)).collect();
        others.into_iter().flat_map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// The rows of whole lines, their pictures dropped. Many are parsed side by
/// side: a long session's open is mostly this.
fn rows_of(lines: &[&[u8]]) -> Vec<Value> {
    const PART: usize = 1 << 20;
    let mut parts: Vec<&[&[u8]]> = Vec::new();
    let (mut from, mut held) = (0, 0);
    for (i, line) in lines.iter().enumerate() {
        held += line.len();
        if held >= PART || i + 1 == lines.len() {
            parts.push(&lines[from..=i]);
            (from, held) = (i + 1, 0);
        }
    }
    let row = |line: &&[u8]| {
        let mut row = parse_row(line)?;
        without_pictures(&mut row);
        Some(row)
    };
    let mut read = side_by_side(&parts, |part| part.iter().filter_map(row).collect::<Vec<Value>>());
    if read.len() == 1 {
        return read.remove(0);
    }
    read.into_iter().flatten().collect()
}

/// Incremental line reader that remembers where it stopped. Handles a partial
/// final line and a file that was truncated or replaced (`--resume` rewrites).
#[derive(Debug)]
pub struct TranscriptTail {
    pub path: PathBuf,
    pub offset: u64,
    pub inode: Option<u64>,
    /// Set when the last `read_new` restarted from byte zero. Callers that
    /// accumulate rows must drop what they have.
    pub restarted: bool,
    carry: Vec<u8>,
}

impl TranscriptTail {
    pub fn new(path: PathBuf) -> Self {
        Self { path, offset: 0, inode: None, restarted: false, carry: Vec::new() }
    }

    /// From the file's start again.
    pub fn reset(&mut self) {
        self.offset = 0;
        self.carry.clear();
    }

    /// Everything written since the last read.
    pub fn read_new(&mut self) -> Vec<Value> {
        let (mut rows, mut more) = self.read_step();
        let restarted = self.restarted;
        while more {
            let (next, still) = self.read_step();
            rows.extend(next);
            more = still;
        }
        self.restarted |= restarted;
        rows
    }

    /// The same, and the last line where nothing ends it.
    pub fn read_whole(&mut self) -> Vec<Value> {
        let mut rows = self.read_new();
        rows.extend(rows_of(&[&std::mem::take(&mut self.carry)]));
        rows
    }

    /// The next part of what was written since (`STEP`), and whether there is
    /// more after it.
    pub fn read_step(&mut self) -> (Vec<Value>, bool) {
        self.restarted = false;
        let Ok(st) = fs::metadata(&self.path) else {
            return (Vec::new(), false);
        };
        let ino = file_id(&self.path, &st);
        if self.inode.is_some_and(|was| was != ino) || st.len() < self.offset {
            self.reset();
            self.restarted = true;
        }
        self.inode = Some(ino);
        if st.len() <= self.offset {
            return (Vec::new(), false);
        }
        let Ok(mut fh) = fs::File::open(&self.path) else {
            return (Vec::new(), false);
        };
        if fh.seek(SeekFrom::Start(self.offset)).is_err() {
            return (Vec::new(), false);
        }
        let due = (st.len() - self.offset).min(STEP);
        let mut data = std::mem::take(&mut self.carry);
        let carried = data.len();
        data.reserve_exact(due as usize);
        if fh.take(due).read_to_end(&mut data).is_err() {
            data.truncate(carried);
            self.carry = data;
            return (Vec::new(), false);
        }
        let read = (data.len() - carried) as u64;
        self.offset += read;
        let more = read > 0 && self.offset < st.len();
        let mut lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
        let tail = lines.pop().unwrap_or(&[]);
        // A line cut at the step's end goes on in the next.
        if more || tail.len() <= MAX_LINE_BYTES {
            self.carry = tail.to_vec();
        }
        (rows_of(&lines), more)
    }
}

/// What identifies a file across rewrites: the inode on Unix, the NTFS
/// file index on Windows. `--resume` and compaction put a new file where the
/// old one was, and this is how the tail reader and the archive tell that
/// from an append. Zero means "unknown", which reads as "a different file"
/// and costs a full copy, never a missed rewrite.
#[cfg(unix)]
pub fn file_id(_path: &Path, st: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    st.ino()
}
#[cfg(windows)]
pub fn file_id(path: &Path, _st: &fs::Metadata) -> u64 {
    fs::File::open(path)
        .ok()
        .and_then(|f| winapi_util::file::information(&f).ok())
        .map(|i| i.file_index() ^ i.volume_serial_number().rotate_left(48))
        .unwrap_or(0)
}
#[cfg(not(any(unix, windows)))]
pub fn file_id(_path: &Path, _st: &fs::Metadata) -> u64 {
    0
}

pub fn mtime_secs(st: &fs::Metadata) -> f64 {
    st.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// When something last happened in a session, in seconds since the
/// epoch: the newest row's own time (`updated`), else the file's. Not the
/// file's first: Claude Code writes rows with no time to a session nobody
/// touched (its state, as a terminal of it closes), and a night-old
/// session went to the top of the list and read as live.
pub fn active_secs(updated: &str, mtime: f64) -> f64 {
    chrono::DateTime::parse_from_rfc3339(updated).map(|t| t.timestamp_millis() as f64 / 1000.0).unwrap_or(mtime)
}

pub(crate) fn mtime_ns(st: &fs::Metadata) -> u128 {
    st.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

// ---------------------------------------------------------------- subagents

/// Where a session's subagent transcripts live: `<project>/<session>/subagents`.
/// The layout is identical inside the archive, so this resolves for both.
pub fn subagent_dir(transcript_path: &Path) -> PathBuf {
    transcript_path.with_extension("").join("subagents")
}

/// A file's size and time, none where there is no file.
pub(crate) type Stamp = Option<(u64, u128)>;

pub(crate) fn subagent_files(transcript_path: &Path) -> Vec<PathBuf> {
    let folder = subagent_dir(transcript_path);
    let Ok(entries) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().map(|e| e == "jsonl").unwrap_or(false)
                && p.file_name().map(|n| n.to_string_lossy().starts_with("agent-")).unwrap_or(false)
        })
        .collect();
    files.sort();
    files
}

/// The `toolUseId` that spawned the subagent of this file, and what it is
/// called: the kind of agent it is, else its task.
pub(crate) fn subagent_said(file: &Path) -> (String, String) {
    let meta = paths::read_json(&file.with_extension("meta.json")).unwrap_or(Value::Null);
    let name = [str_of(&meta, "agentType"), str_of(&meta, "description")].into_iter().find(|n| !n.is_empty()).unwrap_or("");
    (str_of(&meta, "toolUseId").to_string(), name.to_string())
}

// ---------------------------------------------------------------- discovery

/// What we know about a session without parsing all of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionRef {
    pub agent: AgentId,
    pub session_id: String,
    pub path: PathBuf,
    /// The folder the transcript records. The archive, deleting and
    /// putting back go by it, so it never changes; where the folder is
    /// now is `folder`.
    pub cwd: String,
    /// Where `cwd` is now, when the person confirmed it moved
    /// (`moves::Moves::now`); empty when it has not.
    #[serde(default)]
    pub moved: String,
    pub project_dir: String,
    pub title: String,
    /// The name the person gave it (`custom_title`), where the rows read
    /// say one; empty otherwise. `title` is this when there is one.
    #[serde(default)]
    pub named: String,
    pub started: String,
    pub updated: String,
    pub size: u64,
    /// The file's time: whether it changed. When the session last did
    /// anything is `active`.
    pub mtime: f64,
    /// When something last happened in it (`active_secs`): what the lists
    /// are ordered by and what the grace for a live session counts from.
    #[serde(default)]
    pub active: f64,
    pub git_branch: String,
    pub version: String,
    pub slug: String,
    /// True when the session is archived: its agent does not continue it
    /// until it is unarchived. Claude Code's are kept by Emaki alone
    /// (`kept`); Codex's are in Codex's own `archived_sessions`.
    pub archived: bool,
    /// True when this file is Emaki's copy and its agent has none.
    #[serde(default)]
    pub kept: bool,
    /// True when nothing has been said in it: no prompt, no reply, nothing
    /// queued. `/clear` leaves one behind, named after the session it
    /// cleared. It is archived like any other and listed nowhere.
    pub blank: bool,
    /// The session this one goes on in, when Claude Code moved it into a
    /// background session (`continued-in`, which copies the conversation
    /// under a new id and leaves this one as it was). Empty otherwise.
    #[serde(default)]
    pub continued_in: String,
    pub state: TurnState,
}

impl SessionRef {
    /// The session's folder where it is now: where it moved to, or the
    /// one the transcript records. What opens, lists and continues the
    /// session goes by this.
    pub fn folder(&self) -> &str {
        if self.moved.is_empty() { &self.cwd } else { &self.moved }
    }

    /// The project the session is listed under: its folder's, where the
    /// folder is now.
    /// The remote the session is on, by its folder; none for one here
    /// (`remote`).
    pub fn remote_id(&self) -> Option<&str> {
        crate::remote::split(&self.cwd).map(|(d, _)| d)
    }

    pub fn is_remote(&self) -> bool {
        crate::remote::is_remote(&self.cwd)
    }

    pub fn project(&self) -> String {
        if self.folder().is_empty() {
            self.project_dir.clone()
        } else {
            paths::project_slug(self.folder())
        }
    }
}

pub fn iter_transcripts(projects_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(projects) = fs::read_dir(projects_root) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = projects.filter_map(Result::ok).filter(|e| paths::entry_is(e, true)).map(|e| e.path()).collect();
    dirs.sort();
    for project in dirs {
        let Ok(files) = fs::read_dir(&project) else { continue };
        let mut jsonls: Vec<PathBuf> = files
            .filter_map(Result::ok)
            .filter(|e| Path::new(&e.file_name()).extension().is_some_and(|x| x == "jsonl") && paths::entry_is(e, false))
            .map(|e| e.path())
            .collect();
        jsonls.sort();
        out.extend(jsonls);
    }
    out
}

/// `peek` results by path, keyed on (size, mtime). The app re-indexes every
/// few seconds; without this every rescan re-reads the tail of every
/// transcript on the machine to learn nothing has changed.
static PEEK_CACHE: LazyLock<Mutex<HashMap<PathBuf, (u64, u128, SessionRef)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// How far back to look for a content row when the normal tail slice has none.
pub const WIDE_TAIL_BYTES: u64 = 8 * 1024 * 1024;

const HEAD_LINES: usize = 40;
const TAIL_BYTES: u64 = 262_144;

/// The rows of a transcript that start or end something in the
/// background, by path: how far the file was read, and the rows. A
/// command or an agent started before the tail runs on all the same:
/// read from the tail alone, a long turn after it left the session's dot
/// green while the tray still counted it. The file is read whole once,
/// then from where it was read to as it grows.
static BACKGROUND_ROWS: LazyLock<Mutex<HashMap<PathBuf, (u64, Vec<Arc<Value>>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// What a row that starts or ends a background task holds, one of them
/// at least (`build::shells_of` reads them).
static BACKGROUND_MARK: LazyLock<regex::bytes::Regex> = LazyLock::new(|| regex::bytes::Regex::new(r"backgroundTaskId|timeoutMs|resumedAgentId|isAsync|task-notification|KillShell|KillBash|TaskStop").unwrap());
/// A transcript not written to for longer than this has nothing running
/// behind it that is worth reading the whole file for.
const BACKGROUND_FOR: f64 = 2. * 24. * 3600.;

/// Cheap metadata read: a few lines from the front, a slice from the back.
pub fn peek(path: &Path) -> SessionRef {
    peek_at(path, None)
}

/// `peek`, for one who has asked the disk about the file already.
fn peek_at(path: &Path, st: Option<fs::Metadata>) -> SessionRef {
    let mut r = SessionRef {
        agent: AgentId::ClaudeCode,
        session_id: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        path: path.to_path_buf(),
        project_dir: path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        ..Default::default()
    };
    let Some(st) = st.or_else(|| fs::metadata(path).ok()) else {
        return r;
    };
    let key = (st.len(), mtime_ns(&st));
    if let Ok(cache) = PEEK_CACHE.lock() {
        if let Some((size, mt, hit)) = cache.get(path) {
            if *size == key.0 && *mt == key.1 {
                return hit.clone();
            }
        }
    }
    peek_into(&mut r, &st);
    if let Ok(mut cache) = PEEK_CACHE.lock() {
        cache.insert(path.to_path_buf(), (key.0, key.1, r.clone()));
    }
    r
}

fn tail_rows(fh: &mut fs::File, size: u64, tail_bytes: u64) -> Vec<Value> {
    if size == 0 {
        return Vec::new();
    }
    let start = size.saturating_sub(tail_bytes);
    if fh.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut blob = Vec::new();
    if fh.read_to_end(&mut blob).is_err() {
        return Vec::new();
    }
    let mut pieces: Vec<&[u8]> = blob.split(|b| *b == b'\n').collect();
    if start > 0 && !pieces.is_empty() {
        pieces.remove(0);
    }
    pieces.into_iter().filter_map(parse_row).collect()
}

/// `BACKGROUND_ROWS` of a transcript, read on from where it was last
/// read to its last whole line. A file that got shorter is read again.
fn background_rows(path: &Path, fh: &mut fs::File, size: u64) -> Option<Vec<Arc<Value>>> {
    let (mut from, mut rows) = BACKGROUND_ROWS.lock().ok()?.get(path).cloned().unwrap_or_default();
    if from > size {
        (from, rows) = (0, Vec::new());
    }
    if from < size {
        fh.seek(SeekFrom::Start(from)).ok()?;
        let mut blob = Vec::new();
        fh.take(size - from).read_to_end(&mut blob).ok()?;
        let whole = blob.iter().rposition(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
        rows.extend(blob[..whole].split(|b| *b == b'\n').filter(|line| BACKGROUND_MARK.is_match(line)).filter_map(parse_row).map(Arc::new));
        from += whole as u64;
        BACKGROUND_ROWS.lock().ok()?.insert(path.to_path_buf(), (from, rows.clone()));
    }
    Some(rows)
}

fn peek_into(r: &mut SessionRef, st: &fs::Metadata) {
    r.size = st.len();
    r.mtime = mtime_secs(st);
    r.active = r.mtime;
    let Ok(mut fh) = fs::File::open(&r.path) else {
        return;
    };
    let mut head: Vec<Value> = Vec::new();
    let mut whole = false;
    {
        let mut reader = BufReader::new(&mut fh);
        let mut buf = Vec::new();
        for _ in 0..HEAD_LINES {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => {
                    whole = true;
                    break;
                }
                Err(_) => break,
                Ok(_) => {
                    if let Some(row) = parse_row(&buf) {
                        head.push(row);
                    }
                }
            }
        }
    }
    let ends = head.len();
    let mut all = head;
    all.extend(tail_rows(&mut fh, st.len(), TAIL_BYTES));
    let (head, tail) = all.split_at(ends);
    let mut state_rows: &[Value] = if tail.is_empty() { head } else { tail };
    let wide;
    if turn_state(state_rows, "").phase == Phase::Idle && st.len() > TAIL_BYTES {
        wide = tail_rows(&mut fh, st.len(), st.len().min(WIDE_TAIL_BYTES));
        if !wide.is_empty() {
            state_rows = &wide;
        }
    }

    for row in head.iter().chain(tail.iter()) {
        if r.cwd.is_empty() && !str_of(row, "cwd").is_empty() {
            r.cwd = str_of(row, "cwd").to_string();
        }
        if r.git_branch.is_empty() && !str_of(row, "gitBranch").is_empty() {
            r.git_branch = str_of(row, "gitBranch").to_string();
        }
        if r.version.is_empty() && !str_of(row, "version").is_empty() {
            r.version = str_of(row, "version").to_string();
        }
        if !str_of(row, "sessionId").is_empty() {
            r.session_id = str_of(row, "sessionId").to_string();
        }
        if r.slug.is_empty() && !str_of(row, "slug").is_empty() {
            r.slug = str_of(row, "slug").to_string();
        }
    }
    // A folder named at neither end: the rows between, from the start.
    // Its first rows can all be the agent's own records, and its last a
    // title; with no folder the archive kept the session apart from its
    // project, and kept a second copy once the folder showed.
    if r.cwd.is_empty() && !whole && fh.seek(SeekFrom::Start(0)).is_ok() {
        let mut reader = BufReader::new((&mut fh).take(WIDE_TAIL_BYTES));
        let mut buf = Vec::new();
        while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            if buf.windows(6).any(|w| w == b"\"cwd\":") {
                if let Some(cwd) = parse_row(&buf).map(|row| str_of(&row, "cwd").to_string()).filter(|c| !c.is_empty()) {
                    r.cwd = cwd;
                    break;
                }
            }
            buf.clear();
        }
    }
    if let Some(min) = head.iter().map(|x| str_of(x, "timestamp")).filter(|s| !s.is_empty()).min() {
        r.started = min.to_string();
    }
    if let Some(max) = tail.iter().map(|x| str_of(x, "timestamp")).filter(|s| !s.is_empty()).max() {
        r.updated = max.to_string();
    }
    r.active = active_secs(&r.updated, r.mtime);
    r.title = pick_title(&all);
    r.named = custom_title(&all);
    if r.title.is_empty() {
        r.title = first_prompt_title(head, 72);
    }
    if r.title.is_empty() {
        r.title = if r.slug.is_empty() { "Untitled session".into() } else { r.slug.clone() };
    }
    r.state = turn_state(state_rows, &r.cwd);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.);
    if st.len() > TAIL_BYTES && now - r.mtime < BACKGROUND_FOR {
        if let Some(rows) = background_rows(&r.path, &mut fh, st.len()) {
            r.state.background = crate::build::background_started(&rows.iter().map(|row| &**row).collect::<Vec<_>>());
        }
    }
    r.blank = whole && !head.iter().any(says_something);
    r.continued_in = tail.iter().rev().find(|row| str_of(row, "type") == "continued-in").map(|row| str_of(row, "continuedInSessionId").to_string()).unwrap_or_default();
}

/// Whether a row is part of a conversation: a reply, a message queued, a
/// prompt, or a command that is itself a prompt (a skill). A command that
/// acts by itself (`/clear`, `/resume`) and the rows Claude Code writes
/// around it say nothing.
fn says_something(row: &Value) -> bool {
    match str_of(row, "type") {
        "assistant" | "attachment" | "queue-operation" => true,
        "user" if !crate::build::machine_authored(row) => {
            if crate::build::peer_message(row).is_some() {
                return true;
            }
            let blocks = crate::json::blocks(row);
            if blocks.iter().any(|b| str_of(b, "type") != "text") {
                return true;
            }
            let (prompt, commands, _) = crate::build::strip_wrappers(&crate::build::text_blocks_joined(&blocks));
            !prompt.is_empty()
                || commands.iter().any(|c| !crate::driver::acts_alone(c.split_whitespace().next().unwrap_or("").trim_start_matches('/')))
        }
        _ => false,
    }
}

static SLUG_SHAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)+$").unwrap());

/// The name the person gave a session (`/rename`, or Ctrl+R in the resume
/// list): the newest `custom-title` row, or nothing. Claude Code writes
/// the same words as an `agent-name` row beside it, which must not
/// disqualify them the way an agent's name does an AI title.
pub fn custom_title(rows: &[Value]) -> String {
    rows.iter().rev().filter(|r| str_of(r, "type") == "custom-title").map(|r| str_of(r, "customTitle").trim().to_string()).find(|s| !s.is_empty()).unwrap_or_default()
}

/// Where a name asked of a session stands, by what its transcript says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// The transcript says the name: it is the session's.
    Landed,
    /// The transcript took another name since this one was asked for,
    /// in a terminal or anywhere else. The newer one stands.
    Overruled,
    /// Neither yet.
    Waiting,
}

/// `named` is what the transcript says now (`SessionRef::named`), `from`
/// what it said when `want` was asked for. A transcript that says no
/// name overrules nothing: the index reads a file's two ends, and a
/// name's row can be between them.
pub fn naming(named: &str, from: &str, want: &str) -> Naming {
    if named == want {
        Naming::Landed
    } else if !named.is_empty() && named != from {
        Naming::Overruled
    } else {
        Naming::Waiting
    }
}

/// A session's title from a set of rows: the person's own name for it when
/// they gave one, else the best AI-written one, the newest `ai-title` that is
/// neither a known agent name nor slug-shaped (when a session runs under a
/// named agent, Claude Code writes the agent's name into that field).
pub fn pick_title(rows: &[Value]) -> String {
    let mut titles = Titles::default();
    rows.iter().for_each(|row| titles.row(row));
    titles.pick()
}

/// `pick_title`, of rows that come one by one.
#[derive(Default)]
pub(crate) struct Titles {
    named: String,
    agents: std::collections::HashSet<String>,
    written: Vec<String>,
}

impl Titles {
    pub(crate) fn row(&mut self, row: &Value) {
        let agent = str_of(row, "agentName").trim();
        if !agent.is_empty() && !self.agents.contains(agent) {
            self.agents.insert(agent.to_string());
        }
        match str_of(row, "type") {
            "custom-title" if !str_of(row, "customTitle").trim().is_empty() => self.named = str_of(row, "customTitle").trim().to_string(),
            "ai-title" => {
                let title = str_of(row, "aiTitle").trim();
                // Claude Code writes the same one again and again.
                if !title.is_empty() && self.written.last().map(String::as_str) != Some(title) {
                    self.written.push(title.to_string());
                }
            }
            _ => {}
        }
    }

    pub(crate) fn pick(&self) -> String {
        if !self.named.is_empty() {
            return self.named.clone();
        }
        let plain = self.written.iter().rev().find(|title| !self.agents.contains(*title) && !SLUG_SHAPED.is_match(title));
        plain.or(self.written.first()).cloned().unwrap_or_default()
    }
}

pub fn first_prompt_title(rows: &[Value], limit: usize) -> String {
    // A session that has only had a shell command run in it (`!ls`) is
    // named after the first, as it reads in the conversation.
    let mut ran = String::new();
    for row in rows {
        if str_of(row, "type") != "user" || bool_of(row, "isSidechain") || crate::build::machine_authored(row) {
            continue;
        }
        let text = user_prompt_text(row);
        if text.is_empty() {
            if let (true, Some(crate::build::ShellRow::Ran(command))) = (ran.is_empty(), crate::build::shell_of(&crate::build::text_blocks_joined(&crate::json::blocks(row)))) {
                ran = format!("!{command}");
            }
            continue;
        }
        return crate::build::one_line(&text, limit);
    }
    crate::build::one_line(&ran, limit)
}

/// Every Claude Code transcript under `projects_root`, newest first. Stubs
/// smaller than `min_size` are dropped.
pub fn index_claude(projects_root: &Path, min_size: u64) -> Vec<SessionRef> {
    let own = paths::root().to_string_lossy().to_string();
    // Side by side: at launch each has its two ends read and parsed, and the
    // window lists nothing until they are.
    let read = side_by_side(&iter_transcripts(projects_root), |jsonl| {
        let st = fs::metadata(jsonl).ok().filter(|st| st.len() >= min_size)?;
        Some(peek_at(jsonl, Some(st))).filter(|r| r.cwd.is_empty() || !paths::is_explainer_cwd(&r.cwd, &own))
    });
    read.into_iter().flatten().collect()
}

/// The bytes of an image block a user row carries, for a thumbnail. Rows are
/// found by their `uuid`; the block is the `index`-th entry of the message's
/// content. When that block is a `tool_result` (a Read of a picture), the
/// picture is the first image inside it. This reads the file, so call it
/// off the main thread.
pub fn image_block_bytes(path: &Path, uuid: &str, index: usize) -> Option<(String, Vec<u8>)> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        if !line.contains(uuid) {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(&line) else { continue };
        // Codex's is under the row's payload, the picture a `data:` address.
        if let Some(payload) = row.get("payload").filter(|p| p.get("id").and_then(|v| v.as_str()) == Some(uuid)) {
            let url = payload.get("content")?.as_array()?.get(index)?.get("image_url")?.as_str()?;
            let (kind, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
            return Some((kind.to_string(), crate::driver::base64_decode(data)?));
        }
        // Pi calls a line's `id`.
        if row.get("uuid").or_else(|| row.get("id")).and_then(|v| v.as_str()) != Some(uuid) {
            continue;
        }
        // A message sent mid-turn is an attachment row with the blocks under
        // `attachment.prompt`; see `build::queued_prompt`.
        let content = row.get("message").and_then(|m| m.get("content")).or_else(|| row.get("attachment").and_then(|a| a.get("prompt")))?;
        let block = content.as_array()?.get(index)?;
        let block = if block.get("type").and_then(|v| v.as_str()) == Some("tool_result") {
            block.get("content")?.as_array()?.iter().find(|b| b.get("type").and_then(|v| v.as_str()) == Some("image"))?
        } else {
            block
        };
        // Pi's is its bytes with no more around them.
        if let Some(data) = block.get("data").and_then(|v| v.as_str()) {
            return Some((block.get("mimeType").and_then(|v| v.as_str()).unwrap_or("image/png").to_string(), crate::driver::base64_decode(data)?));
        }
        let src = block.get("source")?;
        let media = src.get("media_type").and_then(|v| v.as_str()).unwrap_or("image/png").to_string();
        let data = src.get("data")?.as_str()?;
        return Some((media, crate::driver::base64_decode(data)?));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_with_broken_letters_is_read_all_the_same() {
        assert_eq!(parse_row(b"{\"a\":\"x\xffy\"}\n").unwrap()["a"], "x\u{fffd}y");
        assert_eq!(parse_row("{\"a\":\"字\"}\n".as_bytes()).unwrap()["a"], "字");
        assert!(parse_row(b"[1]\n").is_none() && parse_row(b"{\"a\":").is_none());
    }
}
