//! Google's Antigravity CLI (`agy`): a conversation a folder,
//! `~/.gemini/antigravity-cli/brain/<id>/`, and in it the transcript the
//! CLI writes as each step is done,
//! `.system_generated/logs/transcript_full.jsonl`. One row a step:
//!
//! ```text
//! USER_INPUT        source USER_EXPLICIT; content wraps the prompt in
//!                   <USER_REQUEST>, with <ADDITIONAL_METADATA> and
//!                   <USER_SETTINGS_CHANGE> beside it
//! PLANNER_RESPONSE  source MODEL; content (what it said), thinking,
//!                   tool_calls [{name, args}], model, tokens
//! GENERIC           source MODEL; a tool's result, in the order the calls
//!                   were made, under "Created At:" and "Completed At:"
//!                   lines; status ERROR with `error` for one that failed
//! ```
//!
//! The CLI's own record is a SQLite database a conversation
//! (`conversations/<id>.db`, protocol buffers in its rows); the transcript
//! says the same in JSON and is what is read. `transcript.jsonl` beside it
//! has each tool's arguments as JSON in strings, and is read only where
//! the full one is missing.
//!
//! What the transcript lacks, the folder and the title, is in
//! `conversation_summaries.db`, a row a conversation, opened read-only.
//! Nothing else in the CLI's folder is opened.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Map, Value};

use super::{turn_state_from_session, Adapter, Stamp};
use crate::build::{attached_by_path, elapsed_ms, is_command, one_line, push_interrupted, tool_subject};
use crate::json::*;
use crate::model::*;
use crate::paths;
use crate::transcript::{mtime_secs, read_all, SessionRef};

/// The transcript's name, and the folders it is in under a conversation's.
pub const TRANSCRIPT: &str = "transcript_full.jsonl";
const SHORT_TRANSCRIPT: &str = "transcript.jsonl";
const LOGS: [&str; 2] = [".system_generated", "logs"];

pub struct AntigravityAdapter {
    home: PathBuf,
}

impl AntigravityAdapter {
    pub fn new() -> Self {
        Self::at(paths::antigravity_home())
    }

    pub fn at(home: PathBuf) -> Self {
        Self { home }
    }

    fn brain(&self) -> PathBuf {
        self.home.join("brain")
    }

    /// A conversation's transcript, the full one where it is there.
    fn transcript_in(dir: &Path) -> Option<PathBuf> {
        let logs = dir.join(LOGS[0]).join(LOGS[1]);
        [TRANSCRIPT, SHORT_TRANSCRIPT].iter().map(|n| logs.join(n)).find(|p| p.is_file())
    }
}

impl Default for AntigravityAdapter {
    fn default() -> Self {
        Self::new()
    }
}

/// The conversation a transcript is of: its folder's name in the CLI's
/// `brain`, or the archived copy's name.
fn conversation_id(path: &Path) -> String {
    if path.ends_with(Path::new(LOGS[0]).join(LOGS[1]).join(path.file_name().unwrap_or_default())) {
        return path.ancestors().nth(3).and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    }
    path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl Adapter for AntigravityAdapter {
    fn id(&self) -> AgentId {
        AgentId::Antigravity
    }

    fn data_roots(&self) -> Vec<PathBuf> {
        vec![self.brain()]
    }

    fn owns(&self, path: &Path) -> bool {
        if path.extension().is_none_or(|e| e != "jsonl") {
            return false;
        }
        let in_archive = path.starts_with(paths::archive_dir().join(AgentId::Antigravity.archive_subdir()));
        let logs = Path::new(LOGS[0]).join(LOGS[1]);
        in_archive || (path.file_name().is_some_and(|n| n == TRANSCRIPT) && path.parent().is_some_and(|p| p.ends_with(&logs)))
    }

    fn list(&self, min_size: u64) -> Vec<SessionRef> {
        let Ok(rd) = fs::read_dir(self.brain()) else { return Vec::new() };
        let mut dirs: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        let summaries = summaries(&self.home);
        dirs.into_iter()
            .filter_map(|d| Self::transcript_in(&d))
            .filter(|p| fs::metadata(p).map(|m| m.len() >= min_size).unwrap_or(false))
            .map(|p| self.peek_with(&p, &summaries))
            // A subagent's conversation is drawn in its parent's.
            .filter(|(r, sub)| !r.session_id.is_empty() && !r.blank && !sub)
            .map(|(r, _)| r)
            .collect()
    }

    fn peek(&self, path: &Path) -> SessionRef {
        self.peek_with(path, &summaries(&self.home)).0
    }

    fn load_path(&self, path: &Path, cwd_hint: &str) -> Session {
        let rows = read_all(path);
        let id = conversation_id(path);
        let summary = summaries(&self.home).remove(&id).unwrap_or_default();
        let cwd = if summary.cwd.is_empty() { cwd_hint.to_string() } else { summary.cwd.clone() };
        let mut s = build_antigravity(&rows, &cwd);
        s.id = id;
        s.transcript_path = path.to_string_lossy().to_string();
        // Each subagent's own rounds in its call, from its conversation's
        // transcript: the CLI's, or the archive's copy beside this one.
        for round in s.rounds.iter_mut().map(Arc::make_mut) {
            for item in &mut round.items {
                let Item::Tool(c) = item else { continue };
                let child = input_str(&c.input, "conversation_id").to_string();
                if child.is_empty() {
                    continue;
                }
                if let Some(p) = self.subagent_transcript(path, &child) {
                    c.subagent = build_antigravity(&read_all(&p), &cwd).rounds;
                }
            }
        }
        if !summary.title.is_empty() {
            s.title = summary.title.clone();
        }
        if !summary.status.is_empty() {
            s.turn_open = Some(summary.status == "CASCADE_RUN_STATUS_RUNNING" && cli_running());
        }
        settle_shells(&mut s);
        s
    }

    fn catalog(&self, cwd: &str) -> crate::options::Catalog {
        crate::antigravity::catalog(cwd).unwrap_or_default()
    }

    fn present(&self) -> bool {
        crate::antigravity::agy_binary().is_some()
    }

    /// The CLI keeps its conversations in its own database, which Emaki
    /// does not write: none is archived or put back from here.
    fn archive(&self, _r: &SessionRef) -> Result<(), String> {
        Err("the Antigravity CLI keeps its conversations itself".into())
    }

    fn unarchive(&self, _r: &SessionRef) -> Result<(), String> {
        Err("the Antigravity CLI keeps its conversations itself".into())
    }
}

impl AntigravityAdapter {
    /// A subagent's transcript: its own conversation's in the CLI's
    /// folder, else the copy the archive keeps beside its parent's
    /// (`archive::archive_ref`).
    fn subagent_transcript(&self, parent: &Path, child: &str) -> Option<PathBuf> {
        Self::transcript_in(&self.brain().join(child)).or_else(|| Some(subagent_copy(parent, child)).filter(|p| p.is_file()))
    }

    /// The ref, and whether it is a subagent's conversation: kept by
    /// path until the transcript, its summary or whether a CLI runs
    /// changes, as Claude Code's peek is kept (`transcript::peek`). Read
    /// at every scan, every transcript was parsed every few seconds.
    fn peek_with(&self, path: &Path, summaries: &HashMap<String, Summary>) -> (SessionRef, bool) {
        type Key = (Stamp, Summary, Option<bool>);
        static PEEKS: LazyLock<Mutex<HashMap<PathBuf, (Key, (SessionRef, bool))>>> = LazyLock::new(Default::default);
        let summary = summaries.get(&conversation_id(path)).cloned().unwrap_or_default();
        let open = (!summary.status.is_empty()).then(|| summary.status == "CASCADE_RUN_STATUS_RUNNING" && cli_running());
        let Some(own) = super::stamp(path) else { return self.peek_read(path, &summary, open) };
        let key = (own, summary, open);
        if let Some((k, hit)) = PEEKS.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            if *k == key {
                return hit.clone();
            }
        }
        let got = self.peek_read(path, &key.1, open);
        PEEKS.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), (key, got.clone()));
        got
    }

    fn peek_read(&self, path: &Path, summary: &Summary, open: Option<bool>) -> (SessionRef, bool) {
        let id = conversation_id(path);
        let mut r = SessionRef { agent: AgentId::Antigravity, path: path.to_path_buf(), session_id: id.clone(), ..Default::default() };
        let Ok(st) = fs::metadata(path) else { return (r, false) };
        r.size = st.len();
        r.mtime = mtime_secs(&st);
        let rows = read_all(path);
        let mut s = build_antigravity(&rows, &summary.cwd);
        s.id = id;
        if open.is_some() {
            s.turn_open = open;
        }
        settle_shells(&mut s);
        r.cwd = summary.cwd.clone();
        r.project_dir = if r.cwd.is_empty() {
            path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        } else {
            paths::project_slug(&r.cwd)
        };
        r.title = if summary.title.is_empty() { s.title.clone() } else { summary.title.clone() };
        r.started = s.started.clone();
        r.updated = s.updated.clone();
        r.active = r.mtime;
        r.blank = s.rounds.is_empty();
        r.state = turn_state_from_session(&s);
        r.state.mode = s.mode.clone();
        (r, !summary.parent.is_empty())
    }
}

/// Where the archive keeps a subagent's transcript, beside the copy of
/// its parent's at `parent`.
pub fn subagent_copy(parent: &Path, child: &str) -> PathBuf {
    parent.with_extension("").join("subagents").join(format!("{child}.jsonl"))
}

/// The subagents a transcript started, by their conversations' ids, and
/// where the CLI keeps each one's transcript.
pub fn subagents_of(path: &Path) -> Vec<(String, PathBuf)> {
    let Ok(text) = fs::read_to_string(path) else { return Vec::new() };
    let brain = path.ancestors().nth(4).map(Path::to_path_buf).unwrap_or_default();
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for m in RE_SUBAGENT_ID.captures_iter(&text) {
        let id = m[1].to_string();
        if !out.iter().any(|(k, _)| *k == id) {
            let logs = brain.join(&id).join(LOGS[0]).join(LOGS[1]);
            out.push((id, logs.join(TRANSCRIPT)));
        }
    }
    out
}

static RE_SUBAGENT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"Created the following subagent:\\n\{\\n\s*\\"conversationId\\":\s*\\"([0-9a-f-]+)"#).unwrap());

/// The CLI holds a turn open while what it started in the background
/// runs, and stops all of it with the turn; it tells the model so only
/// at the next prompt. With no turn running, nothing of it runs.
fn settle_shells(s: &mut Session) {
    if s.turn_open != Some(false) {
        return;
    }
    let at = s.updated.clone();
    for sh in s.shells.iter_mut().filter(|sh| sh.ended.is_empty()) {
        sh.ended = at.clone();
        sh.status = "killed".into();
    }
}

/// What `conversation_summaries.db` says of a conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub title: String,
    pub cwd: String,
    /// `CASCADE_RUN_STATUS_IDLE`, `CASCADE_RUN_STATUS_RUNNING`.
    pub status: String,
    /// The conversation that started this one, for a subagent's.
    pub parent: String,
}

/// Every conversation's summary, read again when the database or its
/// write-ahead log changes: `peek` asks for each conversation listed.
pub fn summaries(home: &Path) -> HashMap<String, Summary> {
    static CACHE: LazyLock<Mutex<HashMap<PathBuf, ((f64, f64), HashMap<String, Summary>)>>> = LazyLock::new(Default::default);
    let db = home.join("conversation_summaries.db");
    let stamp = |p: &Path| fs::metadata(p).map(|m| mtime_secs(&m)).unwrap_or(0.0);
    let key = (stamp(&db), stamp(&home.join("conversation_summaries.db-wal")));
    if key.0 == 0.0 {
        return HashMap::new();
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, m)) = cache.get(&db) {
        if *k == key {
            return m.clone();
        }
    }
    let read = read_summaries(&db).unwrap_or_default();
    cache.insert(db, (key, read.clone()));
    read
}

fn read_summaries(db: &Path) -> rusqlite::Result<HashMap<String, Summary>> {
    use rusqlite::OpenFlags;
    let conn = rusqlite::Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_millis(500))?;
    let mut stmt = conn.prepare("select conversation_id, title, workspace_uris, status, parent_conversation_id from conversation_summaries")?;
    let rows = stmt.query_map([], |row| {
        let uris: String = row.get(2)?;
        Ok((
            row.get::<_, String>(0)?,
            Summary { title: row.get(1)?, cwd: first_folder(&uris), status: row.get(3)?, parent: row.get(4)? },
        ))
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

/// The first folder of a conversation's workspace, a JSON list of
/// `file://` addresses.
pub fn first_folder(uris: &str) -> String {
    let list: Vec<String> = serde_json::from_str(uris).unwrap_or_default();
    list.first().and_then(|u| u.strip_prefix("file://")).map(percent_decode).unwrap_or_default()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether any Antigravity CLI runs here. The summary's status says a
/// conversation is running until a process that ran it says otherwise,
/// and one that was killed never does: with no CLI running, nothing is.
fn cli_running() -> bool {
    static SEEN: LazyLock<Mutex<Option<(Instant, bool)>>> = LazyLock::new(Default::default);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, running)) = *seen {
        if at.elapsed() < Duration::from_secs(3) {
            return running;
        }
    }
    let running = any_agy();
    *seen = Some((Instant::now(), running));
    running
}

#[cfg(unix)]
fn any_agy() -> bool {
    crate::process::command("pgrep").args(["-x", "agy"]).output().map(|o| o.status.success()).unwrap_or(true)
}

/// No `pgrep`: the summary's word is taken.
#[cfg(not(unix))]
fn any_agy() -> bool {
    true
}

static RE_REQUEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<USER_REQUEST>\n?(.*?)\n?</USER_REQUEST>").unwrap());
static RE_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<([A-Z_]+)>.*?</([A-Z_]+)>").unwrap());
static RE_SETTING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"changed setting `([^`]+)` from (.+?) to (.+?)\.(?:\s|$)").unwrap());
static RE_TASK_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"background task with task id: (\S+)\s*\nTask Description: (.*)\n(?:Task logs are available at: (\S+))?").unwrap());
static RE_SUBAGENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"Created the following subagent:\s*\{[^}]*?"conversationId":\s*"([0-9a-f-]+)""#).unwrap());
static RE_MESSAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\[Message\] timestamp=\S+ sender=(\S+) priority=\S+ content=(.*?)(?:\n</SYSTEM_MESSAGE>|$)").unwrap());
static RE_EXIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)Command exited with code (-?\d+)\.\s*(?:Command output:\r?\n(.*))?").unwrap());
static RE_STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(Created|Completed) At: (\S+)$").unwrap());

/// What the person typed: the request, without what the CLI put around it.
pub fn prompt_text(content: &str) -> String {
    if let Some(c) = RE_REQUEST.captures(content) {
        return c[1].trim().to_string();
    }
    RE_BLOCK.replace_all(content, "").trim().to_string()
}

/// The settings the person changed before a prompt, as the CLI tells the
/// model: (setting, from, to).
fn settings_changed(content: &str) -> Vec<(String, String, String)> {
    RE_SETTING.captures_iter(content).map(|c| (c[1].to_string(), c[2].to_string(), c[3].to_string())).collect()
}

/// A tool's result without the CLI's two time lines, and how long it took.
fn result_body(content: &str) -> (String, u64) {
    let mut times = (String::new(), String::new());
    let mut body = Vec::new();
    for (n, line) in content.lines().enumerate() {
        if n < 2 {
            if let Some(c) = RE_STAMP.captures(line) {
                if &c[1] == "Created" {
                    times.0 = c[2].to_string();
                } else {
                    times.1 = c[2].to_string();
                }
                continue;
            }
        }
        body.push(line);
    }
    let ms = if times.0.is_empty() || times.1.is_empty() { 0 } else { elapsed_ms(&times.0, &times.1) };
    (body.join("\n"), ms)
}

/// A command's exit code and what it printed, from the CLI's words for
/// it: "Command exited with code 1." and its output under "Command
/// output:", its line ends a terminal's.
fn command_result(body: &str) -> Option<(i64, String)> {
    let c = RE_EXIT.captures(body)?;
    let code = c[1].parse().unwrap_or(0);
    let out = c.get(2).map(|m| m.as_str()).unwrap_or("").replace("\r\n", "\n");
    Some((code, out.trim_end().to_string()))
}

fn arg<'a>(args: &'a Map<String, Value>, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("")
}

/// The arguments as an object, from either transcript: the short one has
/// each value as JSON in a string.
fn args_of(call: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(args) = call.get("args").and_then(Value::as_object) else { return out };
    for (k, v) in args {
        let v = match v {
            Value::String(s) if s.starts_with('"') || s.starts_with('{') || s.starts_with('[') => serde_json::from_str(s).unwrap_or_else(|_| v.clone()),
            _ => v.clone(),
        };
        out.insert(k.clone(), v);
    }
    out
}

/// A call of the CLI's, as the call the window already draws: a command
/// is `Bash`, a file written `Write`, a replacement `Edit`.
pub fn tool_call(name: &str, args: &Map<String, Value>, ts: &str, id: String, cwd: &str) -> ToolCall {
    let mut input = Map::new();
    let mut put = |k: &str, v: &str| {
        if !v.is_empty() {
            input.insert(k.into(), v.into());
        }
    };
    let (shown, kind) = match name {
        "run_command" => {
            put("command", arg(args, &["CommandLine", "Command"]));
            put("description", arg(args, &["toolSummary", "explanation"]));
            ("Bash", ToolKind::Bash)
        }
        "read_file" | "view_file" | "view_file_outline" | "view_code_item" => {
            put("file_path", arg(args, &["Path", "AbsolutePath", "File", "TargetFile"]));
            ("Read", ToolKind::Read)
        }
        // A plan written for the person to look over before anything is
        // done: Claude Code's plan, waiting on a go-ahead.
        "write_file" if args.get("ArtifactMetadata").is_some_and(|m| bool_of(m, "RequestFeedback")) => {
            put("plan", arg(args, &["Content"]));
            put("file_path", arg(args, &["Path"]));
            ("ExitPlanMode", ToolKind::Plan)
        }
        "write_file" | "write_to_file" => {
            put("file_path", arg(args, &["Path", "TargetFile"]));
            put("content", arg(args, &["Content", "CodeContent"]));
            ("Write", ToolKind::Write)
        }
        // One replacement (`Target`, `Replacement`), or several in one
        // call (`Edits`); an older CLI named them `TargetContent` and
        // `ReplacementContent`, in `ReplacementChunks`.
        "edit_file" | "replace_file_content" | "multi_replace_file_content" | "sed_file" => {
            put("file_path", arg(args, &["Path", "TargetFile", "AbsolutePath"]));
            let chunks: Vec<&Map<String, Value>> = match args.get("Edits").or_else(|| args.get("ReplacementChunks")).and_then(Value::as_array) {
                Some(list) => list.iter().filter_map(Value::as_object).collect(),
                None => vec![args],
            };
            let old = |c: &Map<String, Value>| arg(c, &["Target", "TargetContent"]).to_string();
            let new = |c: &Map<String, Value>| arg(c, &["Replacement", "ReplacementContent"]).to_string();
            let edits: Vec<Value> = chunks.iter().map(|c| serde_json::json!({"old_string": old(c), "new_string": new(c)})).collect();
            if edits.len() == 1 {
                put("old_string", &old(chunks[0]));
                put("new_string", &new(chunks[0]));
                ("Edit", ToolKind::Edit)
            } else {
                input.insert("edits".into(), edits.into());
                ("MultiEdit", ToolKind::Edit)
            }
        }
        "grep_search" | "codebase_search" | "codesearch" => {
            put("pattern", arg(args, &["Query", "Pattern"]));
            let dirs = args.get("TargetDirectories").and_then(Value::as_array).and_then(|d| d.first()).and_then(Value::as_str).unwrap_or("");
            put("path", if dirs.is_empty() { arg(args, &["SearchPath", "SearchDirectory"]) } else { dirs });
            ("Grep", ToolKind::Search)
        }
        "find_by_name" => {
            put("pattern", arg(args, &["Pattern", "Query"]));
            put("path", arg(args, &["SearchDirectory", "SearchPath"]));
            ("Glob", ToolKind::Search)
        }
        "search_web" => {
            put("query", arg(args, &["query", "Query"]));
            ("WebSearch", ToolKind::Web)
        }
        "read_url_content" => {
            put("url", arg(args, &["Url", "url"]));
            ("WebFetch", ToolKind::Web)
        }
        "invoke_subagent" | "browser_subagent" => {
            let prompt = arg(args, &["Prompt", "Task"]);
            put("description", &one_line(arg(args, &["Role", "toolSummary", "TaskName", "Name"]).trim(), 80));
            put("subagent_type", arg(args, &["TypeName"]));
            put("prompt", prompt);
            ("Agent", ToolKind::Task)
        }
        // A question to the person: Claude Code's, its choices words.
        "ask_question" => {
            let questions: Vec<Value> = args
                .get("questions")
                .and_then(Value::as_array)
                .map(|qs| {
                    qs.iter()
                        .map(|q| {
                            let options: Vec<Value> = arr_of(q, "options").iter().filter_map(Value::as_str).map(|o| serde_json::json!({"label": o, "description": ""})).collect();
                            serde_json::json!({"question": str_of(q, "question"), "header": "", "options": options, "multiSelect": bool_of(q, "is_multi_select")})
                        })
                        .collect()
                })
                .unwrap_or_default();
            input.insert("questions".into(), questions.into());
            ("AskUserQuestion", ToolKind::Ask)
        }
        // Its plan's steps, the list kept as it works: Claude Code's to-do
        // list in all but the words for done.
        "update_steps" => {
            let todos: Vec<Value> = args
                .get("steps")
                .and_then(Value::as_array)
                .map(|steps| {
                    steps
                        .iter()
                        .map(|st| {
                            let status = match str_of(st, "status") {
                                "done" | "completed" => "completed",
                                "in_progress" => "in_progress",
                                _ => "pending",
                            };
                            serde_json::json!({"content": str_of(st, "title"), "status": status})
                        })
                        .collect()
                })
                .unwrap_or_default();
            input.insert("todos".into(), todos.into());
            ("TodoWrite", ToolKind::Todo)
        }
        _ => {
            input = args.clone();
            (name, if name.starts_with("browser_") || name.contains("url") { ToolKind::Web } else if name == "list_dir" { ToolKind::Search } else { ToolKind::Other })
        }
    };
    let subject = match shown {
        "Bash" | "Read" | "Write" | "Edit" | "MultiEdit" | "Grep" | "Glob" | "WebSearch" | "WebFetch" | "Agent" | "TodoWrite" | "AskUserQuestion" | "ExitPlanMode" => tool_subject(shown, &input, cwd),
        "manage_task" | "manage_subagents" => one_line(&format!("{} {}", arg(args, &["Action"]), arg(args, &["TaskId", "ConversationId"]).rsplit('/').next().unwrap_or("")).trim().to_string(), 110),
        _ => {
            let said = arg(args, &["toolSummary", "DirectoryPath", "Path", "AbsolutePath", "Query", "Url"]);
            let said = if said.is_empty() { args.values().find_map(Value::as_str).unwrap_or("") } else { said };
            one_line(said, 110)
        }
    };
    let mut call = ToolCall { ts: ts.into(), id, name: shown.into(), tool_kind: kind, subject, status: CallStatus::Pending, ..Default::default() };
    if matches!(shown, "Write" | "Edit" | "MultiEdit") {
        call.file_path = input_str(&input, "file_path").to_string();
        call.old_string = input_str(&input, "old_string").to_string();
        call.new_string = input_str(&input, if shown == "Write" { "content" } else { "new_string" }).to_string();
    }
    // Several replacements in one call: a hunk each, in the shape Claude
    // Code's `structuredPatch` has, so the card draws their diff. Where
    // each is in the file the CLI does not say.
    if shown == "MultiEdit" {
        call.patch = input
            .get("edits")
            .and_then(Value::as_array)
            .map(|edits| {
                edits
                    .iter()
                    .map(|e| {
                        let lines: Vec<String> = str_of(e, "old_string").lines().map(|l| format!("-{l}")).chain(str_of(e, "new_string").lines().map(|l| format!("+{l}"))).collect();
                        let old = lines.iter().filter(|l| l.starts_with('-')).count();
                        serde_json::json!({"oldStart": 0, "oldLines": old, "newStart": 0, "newLines": lines.len() - old, "lines": lines})
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    call.input = input;
    call
}

fn input_str<'a>(m: &'a Map<String, Value>, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The model's notice name for a setting the CLI says the person changed.
fn setting_variant(setting: &str) -> Option<NoticeVariant> {
    let s = setting.to_ascii_lowercase();
    if s.contains("model") {
        Some(NoticeVariant::Model)
    } else if s.contains("mode") {
        Some(NoticeVariant::Mode)
    } else if s.contains("thinking") || s.contains("effort") {
        Some(NoticeVariant::Effort)
    } else {
        None
    }
}

/// The model of a transcript's rows.
pub fn build_antigravity(rows: &[Value], cwd: &str) -> Session {
    let mut s = Session { agent: AgentId::Antigravity, cwd: cwd.to_string(), ..Default::default() };
    s.project = Path::new(cwd).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut waiting: VecDeque<(usize, usize)> = VecDeque::new();
    // Each subagent's conversation, by its id: the call that started it.
    let mut subagents: HashMap<String, (usize, usize)> = HashMap::new();
    // Whether a call of the model's last batch was refused.
    let mut refused = false;
    let mut last_ts = String::new();
    for row in rows {
        let kind = str_of(row, "type");
        let source = str_of(row, "source");
        let ts = str_of(row, "created_at").to_string();
        let step = u64_of(row, "step_index");
        if s.started.is_empty() && !ts.is_empty() {
            s.started = ts.clone();
        }
        if !ts.is_empty() {
            last_ts = ts.clone();
        }
        match kind {
            "USER_INPUT" if source != "MODEL" => {
                // A call the turn before left without a result never ran.
                for (r, i) in waiting.drain(..) {
                    if let Some(Item::Tool(c)) = s.rounds.get_mut(r).map(Arc::make_mut).and_then(|round| round.items.get_mut(i)) {
                        c.status = CallStatus::NoResult;
                    }
                }
                let content = str_of(row, "content");
                let mut prompt = prompt_text(content);
                // Plan mode puts its command before what was typed.
                if let Some(rest) = prompt.strip_prefix("/plan ") {
                    prompt = rest.trim_start().to_string();
                    s.mode = "plan".into();
                } else if s.mode == "plan" {
                    // A change of mode is written no more (1.6.3): a prompt
                    // without the command was sent out of plan mode, in one
                    // the rows do not name.
                    s.mode.clear();
                }
                // A plan the person answers is settled by the answer.
                if let Some(prev) = s.rounds.last_mut().map(Arc::make_mut) {
                    for item in &mut prev.items {
                        if let Item::Tool(c) = item {
                            if c.tool_kind == ToolKind::Plan && c.status == CallStatus::Pending {
                                c.status = CallStatus::Ok;
                            }
                        }
                    }
                }
                let mut notices = Vec::new();
                for (setting, from, to) in settings_changed(content) {
                    let Some(variant) = setting_variant(&setting) else { continue };
                    if variant == NoticeVariant::Mode {
                        s.mode = to.to_ascii_lowercase();
                    }
                    if from != "None" {
                        notices.push(Item::Notice { ts: ts.clone(), text: to, variant });
                    }
                }
                if let Some(prev) = s.rounds.last_mut().map(Arc::make_mut) {
                    prev.items.extend(notices);
                }
                let index = s.rounds.len();
                // A slash command typed is the command's round, as Claude
                // Code's is.
                let source = if is_command(&prompt) { Source::Command } else { Source::User };
                let (prompt, by_path) = attached_by_path(&prompt);
                // What was dropped in the CLI is kept beside the session.
                let mut attachments: Vec<Attachment> = arr_of(row, "media")
                    .iter()
                    .filter(|m| !str_of(m, "uri").is_empty())
                    .enumerate()
                    .map(|(n, m)| {
                        let (path, media) = (str_of(m, "uri"), str_of(m, "mime_type"));
                        let image = media.starts_with("image/");
                        let name = if image { format!("Image #{}", n + 1) } else { Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() };
                        Attachment { kind: if image { "image" } else { "file" }.into(), path: path.into(), name, media_type: media.into(), size: fs::metadata(path).map(|m| m.len()).unwrap_or(0), ..Default::default() }
                    })
                    .collect();
                attachments.extend(by_path);
                let images = attachments.iter().filter(|a| a.kind == "image").count() as u32;
                s.rounds.push(Round { index, uuid: format!("step-{step}"), ts: ts.clone(), end_ts: ts.clone(), prompt, source, images, attachments, ..Default::default() }.into());
            }
            "PLANNER_RESPONSE" => {
                refused = false;
                let ri = s.rounds.len().wrapping_sub(1);
                let Some(round) = s.rounds.last_mut().map(Arc::make_mut) else { continue };
                round.end_ts = ts.clone();
                let thinking = str_of(row, "thinking").trim();
                if !thinking.is_empty() {
                    round.items.push(Item::Thinking { uuid: format!("step-{step}"), ts: ts.clone(), md: thinking.to_string(), seconds: 0.0 });
                }
                let said = str_of(row, "content").trim();
                if !said.is_empty() {
                    round.items.push(Item::Text { uuid: format!("step-{step}"), ts: ts.clone(), md: said.to_string() });
                }
                for (n, call) in arr_of(row, "tool_calls").iter().enumerate() {
                    let c = tool_call(str_of(call, "name"), &args_of(call), &ts, format!("step-{step}-{n}"), cwd);
                    waiting.push_back((ri, round.items.len()));
                    round.items.push(Item::Tool(c));
                }
                let input = u64_of(row, "input_tokens");
                let cached = u64_of(row, "cache_read_tokens");
                let output = u64_of(row, "output_tokens");
                let round = s.rounds.last_mut().map(Arc::make_mut).expect("a round");
                round.usage.input_tokens += input;
                round.usage.cache_read += cached;
                round.usage.output_tokens += output;
                let model = str_of(row, "model").to_string();
                if !model.is_empty() {
                    round.add_model_usage(&model, input + cached + output);
                }
                // The slug it ran on, the last the newest: what the pills
                // read their model and level from.
                if !model.is_empty() && s.models.last() != Some(&model) {
                    s.models.retain(|m| *m != model);
                    s.models.push(model.clone());
                }
                s.usage.input_tokens += input;
                s.usage.cache_read += cached;
                s.usage.output_tokens += output;
                if !model.is_empty() {
                    s.add_model_usage(&model, input + cached + output);
                }
                if input + cached > 0 {
                    s.context_tokens = input + cached;
                }
            }
            "GENERIC" => {
                let Some((r, i)) = waiting.pop_front() else { continue };
                let (body, ms) = result_body(str_of(row, "content"));
                let failed = str_of(row, "status") == "ERROR";
                let Some(round) = s.rounds.get_mut(r).map(Arc::make_mut) else { continue };
                round.end_ts = ts.clone();
                let Some(Item::Tool(c)) = round.items.get_mut(i) else { continue };
                c.duration_ms = ms;
                // Stopped by the person: the call cut short, and the round
                // ends on the stop, as Claude Code's does.
                // A call refused takes the calls made beside it down with
                // it: those never ran, and nobody stopped anything.
                if str_of(row, "status") == "CANCELED" {
                    if refused {
                        c.status = CallStatus::NoResult;
                    } else {
                        c.status = CallStatus::Interrupted;
                        push_interrupted(&mut round.items, "Step was canceled", &ts);
                    }
                    continue;
                }
                if failed && str_of(row, "error").contains("denied permission") {
                    refused = true;
                }
                if failed {
                    c.status = CallStatus::Error;
                    let err = str_of(row, "error");
                    c.result_text = if err.is_empty() { body.trim_start_matches("Encountered error in step execution: ").to_string() } else { err.to_string() };
                    continue;
                }
                c.status = if c.tool_kind == ToolKind::Plan { CallStatus::Pending } else { CallStatus::Ok };
                // A command left running: a background task of the
                // session's, over when the CLI says it finished.
                if let Some(task) = RE_TASK_START.captures(&body) {
                    let command = input_str(&c.input, "command");
                    s.shells.push(Shell {
                        id: task[1].to_string(),
                        command: if command.is_empty() { task[2].trim().to_string() } else { command.to_string() },
                        description: input_str(&c.input, "description").to_string(),
                        output_path: task[3].trim().trim_start_matches("file://").to_string(),
                        started: ts.clone(),
                        ..Default::default()
                    });
                    c.result_text = body;
                    continue;
                }
                if let Some(id) = RE_SUBAGENT.captures(&body).map(|m| m[1].to_string()) {
                    c.input.insert("conversation_id".into(), id.clone().into());
                    c.agent_name = input_str(&c.input, "description").to_string();
                    s.shells.push(Shell { id: id.clone(), agent: true, command: input_str(&c.input, "subagent_type").to_string(), description: input_str(&c.input, "description").to_string(), started: ts.clone(), ..Default::default() });
                    subagents.insert(id, (r, i));
                    c.result_text = String::new();
                    continue;
                }
                // A question's answers, a line each: "A1: Red", or "A1:
                // User Skipped" for one not answered.
                if c.tool_kind == ToolKind::Ask {
                    let asked: Vec<String> = c.input.get("questions").and_then(Value::as_array).map(|qs| qs.iter().map(|q| str_of(q, "question").to_string()).collect()).unwrap_or_default();
                    for line in body.lines() {
                        let Some((n, said)) = line.strip_prefix('A').and_then(|rest| rest.split_once(": ")) else { continue };
                        let Some(question) = n.parse::<usize>().ok().and_then(|n| asked.get(n.wrapping_sub(1))) else { continue };
                        if said.trim() != "User Skipped" {
                            c.answers.push((question.clone(), said.trim().to_string()));
                        }
                    }
                    c.result_text = body;
                    continue;
                }
                match command_result(&body) {
                    Some((code, out)) => {
                        c.stdout = out.clone();
                        if code != 0 {
                            c.status = CallStatus::Error;
                            c.result_text = format!("Exit code {code}\n{out}").trim_end().to_string();
                        } else {
                            c.result_text = out;
                        }
                    }
                    None => c.result_text = body,
                }
            }
            // A compaction: the conversation so far summed up, which the
            // model goes on from. The context in use is the summary's.
            "CHECKPOINT" => {
                let Some(round) = s.rounds.last_mut().map(Arc::make_mut) else { continue };
                round.end_ts = ts.clone();
                if !matches!(round.items.last(), Some(Item::Notice { variant: NoticeVariant::Compact, .. })) {
                    round.items.push(Item::Notice { ts: ts.clone(), text: crate::model::COMPACTED.into(), variant: NoticeVariant::Compact });
                }
                let summary = u64_of(row, "output_tokens");
                if summary > 0 {
                    s.context_tokens = summary;
                }
            }
            // What the CLI tells the agent mid-turn: a background task
            // that finished, a subagent's report. Not the person's words,
            // so no round: it ends the task's row, and a subagent's words
            // are its call's answer.
            "SYSTEM_MESSAGE" => {
                let content = str_of(row, "content");
                // A subagent's conversation begins with its task, sent to
                // it this way: the round's prompt.
                if s.rounds.is_empty() {
                    let task = RE_MESSAGE.captures(content).map(|m| m[2].trim().to_string()).unwrap_or_else(|| prompt_text(content));
                    s.rounds.push(Round { index: 0, uuid: format!("step-{step}"), ts: ts.clone(), end_ts: ts.clone(), prompt: task, source: Source::System, ..Default::default() }.into());
                    continue;
                }
                for m in RE_MESSAGE.captures_iter(content) {
                    let (sender, said) = (m[1].to_string(), m[2].trim().to_string());
                    // The CLI started again: whatever ran in the background
                    // was stopped with it.
                    if sender == "system" && said.contains("have been stopped") {
                        for sh in s.shells.iter_mut().filter(|sh| sh.ended.is_empty()) {
                            sh.ended = ts.clone();
                            sh.status = "killed".into();
                        }
                        continue;
                    }
                    if let Some(&(r, i)) = subagents.get(&sender) {
                        if let Some(Item::Tool(c)) = s.rounds.get_mut(r).map(Arc::make_mut).and_then(|round| round.items.get_mut(i)) {
                            c.result_text = if c.result_text.is_empty() { said.clone() } else { format!("{}\n\n{said}", c.result_text) };
                        }
                    }
                    if let Some(sh) = s.shells.iter_mut().find(|sh| sh.id == sender && sh.ended.is_empty()) {
                        sh.ended = ts.clone();
                        let code = command_result(&said).map(|(code, _)| code);
                        sh.status = if code.is_some_and(|c| c != 0) { "failed".into() } else { "completed".into() };
                        // "Task id … finished with result:", then what it
                        // was: the lines after are the summary.
                        let after = said.split_once("finished with result:").map(|(_, rest)| rest).unwrap_or(&said);
                        sh.summary = one_line(&after.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("Log:") && !l.starts_with("Command output:")).take(2).collect::<Vec<_>>().join(" · "), 160);
                    }
                }
            }
            _ => {}
        }
    }
    s.updated = last_ts;
    if let Some(first) = s.rounds.first() {
        s.title = one_line(&first.prompt, 120);
    }
    for round in s.rounds.iter_mut().map(Arc::make_mut) {
        round.duration_ms = elapsed_ms(&round.ts, &round.end_ts);
    }
    s
}
