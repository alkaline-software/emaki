//! Pi, and every harness built on it (`harness`): a session a file,
//! `<sessions>/--<folder>--/<time>_<id>.jsonl`, or with no folder between
//! where its folder of sessions was named to it. One JSON object a line:
//!
//! ```text
//! session                 the first: id, cwd, the format's version
//! message                 one of the conversation's, by its `message.role`:
//!                         system, user, assistant, toolResult, bashExecution
//! model_change            provider and modelId
//! thinking_level_change   thinkingLevel
//! compaction              what stands for everything before it
//! custom_message          an extension's words to the model, `display` or not
//! session_info            the session's name
//! custom, usage, label, context_edit, branch_summary
//! ```
//!
//! Every line after the first has an `id` and its `parentId`, and the
//! session is a tree: going back (`/tree`) and saying something else adds
//! another branch to the same file. The conversation is the branch that
//! ends at the last line, as Pi itself reads it.
//!
//! The format is Pi's published one (`docs/session-format.md` of its
//! repository), version 3; a fork may add lines of its own, which are
//! passed over.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::{turn_state_from_session, Adapter, Stamp};
use crate::build::{elapsed_ms, fallback_title, media_type_for, one_line, push_interrupted, tool_subject};
use crate::harness::Harness;
use crate::json::*;
use crate::model::*;
use crate::paths;
use crate::pi::model_key;
use crate::transcript::{mtime_secs, read_all, SessionRef};

pub struct PiAdapter {
    harness: Harness,
    root: PathBuf,
}

impl PiAdapter {
    pub fn new(harness: Harness) -> Self {
        Self { harness, root: harness.sessions_dir() }
    }

    fn agent(&self) -> AgentId {
        AgentId::Pi(self.harness)
    }

    /// The session a file is, and whether its program was asked after to
    /// say so (`runs`): only where the file leaves a turn open.
    fn built(&self, path: &Path, rows: &[Value], cwd_hint: &str) -> (Session, Option<bool>) {
        let mut s = build_pi(rows, self.harness, cwd_hint);
        if s.id.is_empty() {
            // Cut short before its first line: the file's name has the id.
            s.id = path.file_stem().map(|n| n.to_string_lossy().to_string()).and_then(|n| n.split_once('_').map(|(_, id)| id.to_string())).unwrap_or_default();
        }
        s.transcript_path = path.to_string_lossy().to_string();
        // A turn left open by a program that was killed is never closed:
        // with none of them running, nothing is.
        let running = (s.turn_open == Some(true)).then(|| runs(self.harness));
        if running == Some(false) {
            s.turn_open = Some(false);
            for call in s.rounds.last_mut().into_iter().flat_map(|r| r.items.iter_mut()).filter_map(Item::as_tool_mut) {
                if call.status == CallStatus::Pending {
                    call.status = CallStatus::NoResult;
                }
            }
        }
        (s, running)
    }

    fn files(&self) -> Vec<PathBuf> {
        let in_dir = |dir: &Path| -> Vec<PathBuf> { fs::read_dir(dir).map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).collect()).unwrap_or_default() };
        let is_session = |p: &PathBuf| p.extension().is_some_and(|e| e == "jsonl");
        let (mut out, mut dirs) = (Vec::new(), Vec::new());
        for p in in_dir(&self.root) {
            if is_session(&p) {
                out.push(p);
            } else if p.is_dir() {
                dirs.push(p);
            }
        }
        out.extend(dirs.iter().flat_map(|d| in_dir(d)).filter(is_session));
        out.sort();
        out
    }
}

impl Adapter for PiAdapter {
    fn id(&self) -> AgentId {
        self.agent()
    }

    fn data_roots(&self) -> Vec<PathBuf> {
        vec![self.root.clone()]
    }

    fn owns(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "jsonl") && (path.starts_with(&self.root) || path.starts_with(paths::archive_dir().join(self.agent().archive_subdir())))
    }

    fn list(&self, min_size: u64) -> Vec<SessionRef> {
        self.files().into_iter().filter(|p| fs::metadata(p).is_ok_and(|m| m.len() >= min_size)).map(|p| self.peek(&p)).filter(|r| !r.session_id.is_empty() && !r.blank).collect()
    }

    /// Kept by path until the file changes, as `transcript::peek` is: the
    /// scan lists every session every few seconds, and a ref says what only
    /// the whole file does. One whose file leaves a turn open is kept until
    /// its program starts or stops as well, and only such a one asks, since
    /// the asking starts a process.
    fn peek(&self, path: &Path) -> SessionRef {
        type Key = (Stamp, AgentId, Option<bool>);
        static PEEKS: LazyLock<Mutex<HashMap<PathBuf, (Key, SessionRef)>>> = LazyLock::new(Default::default);
        let mut r = SessionRef { agent: self.agent(), path: path.to_path_buf(), ..Default::default() };
        let (Some(stamp), Ok(st)) = (super::stamp(path), fs::metadata(path)) else { return r };
        let kept = PEEKS.lock().unwrap_or_else(|e| e.into_inner()).get(path).filter(|((at, agent, _), _)| *at == stamp && *agent == self.agent()).cloned();
        if let Some((_, hit)) = kept.filter(|((.., running), _)| running.is_none_or(|was| was == runs(self.harness))) {
            return hit;
        }
        let rows = read_all(path);
        let (s, running) = self.built(path, &rows, "");
        r.session_id = s.id.clone();
        r.size = st.len();
        r.mtime = mtime_secs(&st);
        r.active = crate::transcript::active_secs(&s.updated, r.mtime);
        r.project_dir = if s.cwd.is_empty() { path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { paths::project_slug(&s.cwd) };
        r.cwd = s.cwd.clone();
        r.title = s.title.clone();
        r.named = name_of(&rows);
        r.started = s.started.clone();
        r.updated = s.updated.clone();
        r.blank = s.rounds.is_empty();
        r.state = turn_state_from_session(&s);
        PEEKS.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), ((stamp, self.agent(), running), r.clone()));
        r
    }

    fn load_path(&self, path: &Path, cwd_hint: &str) -> Session {
        self.built(path, &read_all(path), cwd_hint).0
    }
    fn catalog(&self, cwd: &str) -> crate::options::Catalog {
        crate::pi::catalog(self.harness, cwd).unwrap_or_default()
    }

    fn present(&self) -> bool {
        self.harness.argv().is_some()
    }
}

/// Whether the harness's program runs anywhere here.
fn runs(harness: Harness) -> bool {
    static SEEN: LazyLock<Mutex<HashMap<String, (Instant, bool)>>> = LazyLock::new(Default::default);
    let name = harness.program();
    if name.is_empty() {
        return false;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, running)) = seen.get(&name) {
        if at.elapsed() < Duration::from_secs(3) {
            return *running;
        }
    }
    let running = any(&name);
    seen.insert(name, (Instant::now(), running));
    running
}

#[cfg(unix)]
fn any(name: &str) -> bool {
    crate::process::command("pgrep").args(["-x", name]).output().map(|o| o.status.success()).unwrap_or(true)
}

/// No `pgrep`: the transcript's word is taken.
#[cfg(not(unix))]
fn any(_name: &str) -> bool {
    true
}

/// The lines of the conversation as it stands: the branch that ends at the
/// last line. A file from before lines had a parent (version 1) is all of
/// one branch.
fn branch(rows: &[Value]) -> Vec<&Value> {
    let by_id: HashMap<&str, usize> = rows.iter().enumerate().filter(|(_, r)| !str_of(r, "id").is_empty() && str_of(r, "type") != "session").map(|(i, r)| (str_of(r, "id"), i)).collect();
    let Some(last) = rows.iter().rposition(|r| by_id.contains_key(str_of(r, "id"))) else { return rows.iter().collect() };
    let (mut out, mut seen, mut at) = (Vec::new(), HashSet::new(), Some(last));
    while let Some(i) = at.filter(|i| seen.insert(*i)) {
        out.push(&rows[i]);
        at = by_id.get(str_of(&rows[i], "parentId")).copied();
    }
    out.reverse();
    out
}

/// The words of a message's content, its pictures left out.
fn words(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks.iter().filter(|b| block_type(b) == "text").map(|b| str_of(b, "text")).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// The pictures a message begins with, given by path, and the words after
/// them. Pi takes a picture pasted or dropped in its input as the path of
/// its file, and its model opens the file: a path that stands first and
/// ends as a picture's does is one the person attached.
fn lead_pictures(text: &str) -> (Vec<String>, String) {
    let mut paths = Vec::new();
    let mut rest = text.trim();
    while rest.starts_with(['/', '\\']) || rest.get(1..3).is_some_and(|d| matches!(d, ":\\" | ":/")) {
        let line = rest.split('\n').next().unwrap_or("");
        let low = line.to_ascii_lowercase();
        // The first end that a space or the line's end follows, so a name
        // with a space in it is whole.
        let end = [".png", ".jpg", ".jpeg", ".gif", ".webp"]
            .iter()
            .flat_map(|ext| low.match_indices(ext).map(move |(i, _)| i + ext.len()))
            .filter(|&e| line[e..].is_empty() || line[e..].starts_with(char::is_whitespace))
            .min();
        let Some(end) = end else { break };
        paths.push(line[..end].to_string());
        rest = rest[end..].trim_start();
    }
    (paths, rest.to_string())
}

fn pictures(content: Option<&Value>) -> Vec<usize> {
    content.and_then(Value::as_array).map(|blocks| blocks.iter().enumerate().filter(|(_, b)| block_type(b) == "image").map(|(i, _)| i).collect()).unwrap_or_default()
}

fn usage_of(m: &Value) -> Usage {
    let Some(u) = m.get("usage") else { return Usage::default() };
    Usage { input_tokens: u64_of(u, "input"), output_tokens: u64_of(u, "output"), cache_read: u64_of(u, "cacheRead"), cache_write: u64_of(u, "cacheWrite") }
}

/// A path as the model gave it, whole.
fn whole(path: &str, cwd: &str) -> String {
    if path.is_empty() || cwd.is_empty() || path.starts_with(['/', '~']) || path.get(1..2) == Some(":") {
        return path.to_string();
    }
    format!("{}/{}", cwd.trim_end_matches('/'), path.trim_start_matches("./"))
}

/// A call as the call the window already draws. One an extension added is
/// itself, with what it was given; those of Pi's own examples that people
/// build on (a question, a subagent) are Claude Code's like ones.
pub fn tool_call(name: &str, args: &Map<String, Value>, ts: &str, id: &str, cwd: &str) -> ToolCall {
    let arg = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let mut input = Map::new();
    let mut put = |k: &str, v: Value| {
        if !v.is_null() && v.as_str() != Some("") {
            input.insert(k.into(), v);
        }
    };
    let shown = match name {
        "bash" => {
            put("command", arg("command").into());
            if let Some(secs) = args.get("timeout").and_then(Value::as_f64) {
                put("timeout", ((secs * 1000.) as u64).into());
            }
            "Bash"
        }
        "read" => {
            put("file_path", whole(arg("path"), cwd).into());
            for k in ["offset", "limit"] {
                put(k, args.get(k).cloned().unwrap_or(Value::Null));
            }
            "Read"
        }
        "write" => {
            put("file_path", whole(arg("path"), cwd).into());
            put("content", arg("content").into());
            "Write"
        }
        "edit" => {
            put("file_path", whole(arg("path"), cwd).into());
            // One change as its two fields before several had a list.
            let edits: Vec<(String, String)> = match args.get("edits").and_then(Value::as_array) {
                Some(list) => list.iter().map(|e| (str_of(e, "oldText").to_string(), str_of(e, "newText").to_string())).collect(),
                None => vec![(arg("oldText").to_string(), arg("newText").to_string())],
            };
            if let [(old, new)] = edits.as_slice() {
                put("old_string", old.as_str().into());
                put("new_string", new.as_str().into());
                "Edit"
            } else {
                put("edits", edits.iter().map(|(old, new)| serde_json::json!({"old_string": old, "new_string": new})).collect::<Vec<_>>().into());
                "MultiEdit"
            }
        }
        "grep" | "find" => {
            put("pattern", arg("pattern").into());
            put("path", whole(arg("path"), cwd).into());
            if name == "grep" { "Grep" } else { "Glob" }
        }
        "question" if args.contains_key("options") => {
            put("questions", serde_json::json!([{"question": arg("question"), "header": "", "options": choices(args.get("options")), "multiSelect": false}]));
            "AskUserQuestion"
        }
        "questionnaire" if args.contains_key("questions") => {
            let list: Vec<Value> = args.get("questions").and_then(Value::as_array).into_iter().flatten().map(|q| serde_json::json!({"question": str_of(q, "prompt"), "header": str_of(q, "label"), "options": choices(q.get("options")), "multiSelect": false})).collect();
            put("questions", list.into());
            "AskUserQuestion"
        }
        "subagent" if args.contains_key("task") => {
            put("description", one_line(arg("task"), 80).into());
            put("subagent_type", arg("agent").into());
            put("prompt", arg("task").into());
            "Agent"
        }
        _ => {
            input = args.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
            name
        }
    };
    let kind = if shown == "ls" { ToolKind::Search } else { tool_kind(shown) };
    let subject = match kind {
        ToolKind::Other | ToolKind::Mcp => one_line(["path", "query", "url", "action", "command", "prompt"].iter().map(|k| arg(k)).find(|v| !v.is_empty()).or_else(|| args.values().find_map(Value::as_str)).unwrap_or(""), 110),
        _ if shown == "ls" => arg("path").to_string(),
        _ => tool_subject(shown, &input, cwd),
    };
    let mut call = ToolCall { ts: ts.into(), id: id.into(), name: shown.into(), tool_kind: kind, subject, status: CallStatus::Pending, ..Default::default() };
    if matches!(shown, "Write" | "Edit" | "MultiEdit") {
        let of = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        call.file_path = of("file_path");
        call.old_string = of("old_string");
        call.new_string = of(if shown == "Write" { "content" } else { "new_string" });
    }
    call.input = input;
    call
}

fn choices(options: Option<&Value>) -> Vec<Value> {
    options.and_then(Value::as_array).into_iter().flatten().map(|o| serde_json::json!({"label": str_of(o, "label"), "description": str_of(o, "description")})).collect()
}

/// The hunks of a unified diff, in the shape of Claude Code's
/// `structuredPatch`: Pi keeps the diff of every edit with its result.
pub fn hunks_of(patch: &str) -> Vec<Value> {
    let range = |s: &str| -> Option<(u64, u64)> {
        let (from, count) = s.get(1..)?.split_once(',').unwrap_or((s.get(1..)?, "1"));
        Some((from.parse().ok()?, count.parse().ok()?))
    };
    let mut out: Vec<(u64, u64, u64, u64, Vec<String>)> = Vec::new();
    for line in patch.lines() {
        if let Some(head) = line.strip_prefix("@@ ") {
            let mut parts = head.split(' ');
            let (Some((a, b)), Some((c, d))) = (parts.next().and_then(range), parts.next().and_then(range)) else { continue };
            out.push((a, b, c, d, Vec::new()));
        } else if let Some(hunk) = out.last_mut() {
            if line.starts_with([' ', '+', '-']) || line.is_empty() {
                hunk.4.push(if line.is_empty() { " ".into() } else { line.to_string() });
            }
        }
    }
    out.into_iter().map(|(a, b, c, d, lines)| serde_json::json!({"oldStart": a, "oldLines": b, "newStart": c, "newLines": d, "lines": lines})).collect()
}

/// A setting changed, said where it was: one changed again straight after
/// itself is one change, the last (`Round::superseded`).
fn say_setting(round: &mut Round, ts: &str, text: String, variant: NoticeVariant) {
    if matches!(round.items.last(), Some(Item::Notice { variant: v, .. }) if *v == variant) {
        round.superseded.extend(round.items.pop());
    }
    round.items.push(Item::Notice { ts: ts.into(), text, variant });
}

/// The name the person gave it, whichever branch they were on.
fn name_of(rows: &[Value]) -> String {
    rows.iter().rev().find(|r| str_of(r, "type") == "session_info").map(|r| str_of(r, "name").trim().to_string()).unwrap_or_default()
}

/// Where the harness would keep a session's file of that name: in its
/// folder for `cwd`, named as Pi names it, or with the rest where no
/// folder is kept apart.
pub fn file_for(harness: Harness, cwd: &str, name: &str) -> Option<PathBuf> {
    if cwd.is_empty() {
        return None;
    }
    let root = harness.sessions_dir();
    let apart = harness == Harness::PI && root.starts_with(paths::pi_agent_dir()) || harness != Harness::PI && !harness.is_pi();
    if !apart {
        return Some(root.join(name));
    }
    let folder: String = cwd.trim_start_matches(['/', '\\']).chars().map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    Some(root.join(format!("--{folder}--")).join(name))
}

/// The model of a session's lines.
pub fn build_pi(rows: &[Value], harness: Harness, cwd_hint: &str) -> Session {
    let mut s = Session { agent: AgentId::Pi(harness), cwd: cwd_hint.to_string(), ..Default::default() };
    if let Some(head) = rows.iter().find(|r| str_of(r, "type") == "session") {
        s.id = str_of(head, "id").to_string();
        s.started = str_of(head, "timestamp").to_string();
        if !str_of(head, "cwd").is_empty() {
            s.cwd = str_of(head, "cwd").to_string();
        }
    }
    let cwd = s.cwd.clone();
    s.project = Path::new(&cwd).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    s.updated = s.started.clone();
    let mut calls: HashMap<String, (usize, usize)> = HashMap::new();
    let open = |s: &mut Session, row: &Value, ts: &str, prompt: String, source: Source| {
        let index = s.rounds.len();
        s.rounds.push(Round { index, uuid: str_of(row, "id").into(), ts: ts.into(), end_ts: ts.into(), prompt, source, ..Default::default() });
    };
    for row in branch(rows) {
        let ts = str_of(row, "timestamp").to_string();
        let uuid = str_of(row, "id").to_string();
        match str_of(row, "type") {
            "message" => {}
            "model_change" => {
                let model = model_key(str_of(row, "provider"), str_of(row, "modelId"));
                if s.models.last() != Some(&model) {
                    s.models.retain(|m| *m != model);
                    s.models.push(model.clone());
                    if let Some(round) = s.rounds.last_mut() {
                        // A name of ours for the families it knows; any other
                        // model (a local one, `qwen3-coder:30b`) goes by its id.
                        let id = str_of(row, "modelId");
                        let known = id.starts_with("gpt-") || id.starts_with("claude-");
                        say_setting(round, &ts, if known { crate::driver::model_label(id) } else { id.into() }, NoticeVariant::Model);
                    }
                }
                continue;
            }
            "thinking_level_change" => {
                let level = str_of(row, "thinkingLevel").to_string();
                if level != s.effort {
                    s.effort = level.clone();
                    if let Some(round) = s.rounds.last_mut() {
                        say_setting(round, &ts, crate::options::humanize(&level), NoticeVariant::Effort);
                    }
                }
                continue;
            }
            "compaction" => {
                if let Some(round) = s.rounds.last_mut() {
                    round.items.push(Item::Notice { ts: ts.clone(), text: COMPACTED.into(), variant: NoticeVariant::Compact });
                }
                // What is in use now is not said until the next request.
                s.context_tokens = 0;
                continue;
            }
            // An extension's words to the model, in a card of their own.
            "custom_message" if bool_of(row, "display") => {
                extension_said(&mut s, row, &ts, &uuid);
                continue;
            }
            _ => continue,
        }
        let Some(m) = row.get("message") else { continue };
        s.updated = ts.clone();
        match str_of(m, "role") {
            "user" => {
                let (paths, said) = lead_pictures(&words(m.get("content")));
                open(&mut s, row, &ts, said, Source::User);
                let round = s.rounds.last_mut().expect("a round");
                if round.prompt.starts_with('/') && !round.prompt.contains(char::is_whitespace) {
                    round.source = Source::Command;
                }
                let shown = pictures(m.get("content"));
                round.images = (shown.len() + paths.len()) as u32;
                let by_path = paths.into_iter().map(|path| {
                    let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    Attachment { kind: "image".into(), media_type: media_type_for(&name).into(), size: fs::metadata(&path).map(|m| m.len()).unwrap_or(0), name, path, ..Default::default() }
                });
                round.attachments = by_path
                    .chain(shown.into_iter()
                    .map(|index| {
                        let media = m.get("content").and_then(|c| c.get(index)).map(|b| str_of(b, "mimeType")).unwrap_or("").to_string();
                        Attachment { kind: "image".into(), uuid: uuid.clone(), index, media_type: media, ..Default::default() }
                    }))
                    .collect();
                s.turn_open = Some(true);
            }
            "assistant" => {
                if s.rounds.is_empty() {
                    open(&mut s, row, &ts, String::new(), Source::System);
                }
                let ri = s.rounds.len() - 1;
                let round = &mut s.rounds[ri];
                round.end_ts = ts.clone();
                for (n, block) in arr_of(m, "content").iter().enumerate() {
                    let part = format!("{uuid}-{n}");
                    match block_type(block) {
                        "text" if !str_of(block, "text").trim().is_empty() => round.items.push(Item::Text { uuid: part, ts: ts.clone(), md: str_of(block, "text").trim().to_string() }),
                        "thinking" if !str_of(block, "thinking").trim().is_empty() => round.items.push(Item::Thinking { uuid: part, ts: ts.clone(), md: str_of(block, "thinking").trim().to_string(), seconds: 0.0 }),
                        "toolCall" => {
                            let none = Map::new();
                            let id = str_of(block, "id");
                            let mut call = tool_call(str_of(block, "name"), obj_of(block, "arguments").unwrap_or(&none), &ts, id, &cwd);
                            call.uuid = uuid.clone();
                            calls.insert(id.to_string(), (ri, round.items.len()));
                            round.items.push(Item::Tool(call));
                        }
                        _ => {}
                    }
                }
                let usage = usage_of(m);
                let model = model_key(str_of(m, "provider"), str_of(m, "model"));
                round.usage.add(&usage);
                round.add_model_usage(&model, usage.total());
                s.usage.add(&usage);
                s.add_model_usage(&model, usage.total());
                let held = usage.input_tokens + usage.cache_read + usage.cache_write;
                if held > 0 {
                    s.context_tokens = held;
                }
                let round = &mut s.rounds[ri];
                let said = str_of(m, "errorMessage");
                match str_of(m, "stopReason") {
                    // More to come: its calls run, or the program waits on it.
                    "toolUse" | "pending" | "deferred" => s.turn_open = Some(true),
                    "aborted" => {
                        push_interrupted(&mut round.items, if said.is_empty() { "Operation aborted" } else { said }, &ts);
                        s.turn_open = Some(false);
                    }
                    "error" => {
                        round.items.push(Item::Notice { ts: ts.clone(), text: if said.is_empty() { "Error".into() } else { said.to_string() }, variant: NoticeVariant::Error });
                        s.turn_open = Some(false);
                    }
                    _ => s.turn_open = Some(false),
                }
            }
            "toolResult" => {
                s.turn_open = Some(true);
                let Some(&(r, i)) = calls.get(str_of(m, "toolCallId")) else { continue };
                let Some(round) = s.rounds.get_mut(r) else { continue };
                round.end_ts = ts.clone();
                let Some(Item::Tool(c)) = round.items.get_mut(i) else { continue };
                let said = words(m.get("content"));
                c.duration_ms = u64_of(m, "durationMs").max(if m.get("durationMs").is_none() { elapsed_ms(&c.ts, &ts) } else { 0 });
                c.result_uuid = uuid.clone();
                let shown = pictures(m.get("content"));
                c.result_images = shown.len() as u32;
                c.result_index = shown.first().copied().unwrap_or(0);
                c.status = match bool_of(m, "isError") {
                    true if matches!(said.trim(), "Command aborted" | "Operation aborted") || said.trim_end().ends_with("\nCommand aborted") => CallStatus::Interrupted,
                    true => CallStatus::Error,
                    false => CallStatus::Ok,
                };
                if c.tool_kind == ToolKind::Bash {
                    c.stdout = said.trim_end().to_string();
                }
                if let Some(d) = m.get("details") {
                    if c.tool_kind == ToolKind::Edit {
                        c.patch = hunks_of(str_of(d, "patch"));
                    }
                    if c.tool_kind == ToolKind::Ask {
                        c.answers = answers_of(&c.input, d);
                    }
                }
                c.result_text = said.trim_end().to_string();
            }
            // `!` in its input: a command the person ran.
            "bashExecution" => {
                let command = str_of(m, "command").to_string();
                open(&mut s, row, &ts, command.clone(), Source::Shell);
                let mut input = Map::new();
                input.insert("command".into(), command.clone().into());
                let code = m.get("exitCode").and_then(Value::as_i64);
                let status = if bool_of(m, "cancelled") { CallStatus::Interrupted } else if code.is_some_and(|c| c != 0) { CallStatus::Error } else { CallStatus::Ok };
                let out = str_of(m, "output").trim_end().to_string();
                let call = ToolCall { uuid: uuid.clone(), ts: ts.clone(), id: format!("shell-{uuid}"), name: "Bash".into(), tool_kind: ToolKind::Bash, subject: one_line(&command, 110), input, status, stdout: out.clone(), result_text: out, ..Default::default() };
                s.rounds.last_mut().expect("a round").items.push(Item::Tool(call));
                s.turn_open = Some(false);
            }
            "custom" if bool_of(m, "display") => extension_said(&mut s, m, &ts, &uuid),
            _ => {}
        }
    }
    for round in &mut s.rounds {
        round.duration_ms = elapsed_ms(&round.ts, &round.end_ts);
    }
    let named = name_of(rows);
    s.title = if named.is_empty() { fallback_title(&s.rounds, 120) } else { named };
    s
}

/// What an extension put in the conversation (`customType` says which).
fn extension_said(s: &mut Session, said: &Value, ts: &str, uuid: &str) {
    let text = words(said.get("content"));
    let Some(round) = s.rounds.last_mut().filter(|_| !text.trim().is_empty()) else { return };
    let subject = one_line(text.lines().find(|l| !l.trim().is_empty()).unwrap_or(""), 110);
    round.items.push(Item::Tool(ToolCall { uuid: uuid.into(), ts: ts.into(), id: format!("custom-{uuid}"), name: str_of(said, "customType").into(), tool_kind: ToolKind::Other, subject, status: CallStatus::Ok, result_text: text, ..Default::default() }));
}

/// What was answered, from the details Pi's own question examples keep.
fn answers_of(input: &Map<String, Value>, details: &Value) -> Vec<(String, String)> {
    let asked = questions_of(input);
    let one = str_of(details, "answer");
    if !one.is_empty() {
        return asked.first().map(|q| (q.question.clone(), one.to_string())).into_iter().collect();
    }
    arr_of(details, "answers").iter().zip(&asked).map(|(a, q)| (q.question.clone(), str_of(a, "label").to_string())).filter(|(_, a)| !a.is_empty()).collect()
}
