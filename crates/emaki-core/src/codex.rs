//! Codex driven from the window.
//!
//! ```text
//! codex app-server --listen unix://<socket>     JSON-RPC, a message a WebSocket frame
//! codex resume <id> --remote unix://<socket>    Codex's terminal, joined to that server
//! codex app-server                              the same wire a line a message, on stdin and stdout
//! ```
//!
//! This is Codex's own wire for a program that is not its terminal: its
//! editor extension and its desktop app speak it. One child a driven
//! session, kept between turns and let go when idle, as Claude Code's
//! headless child is (`driver::Driver`); both are a `driver::Drive`, and
//! the window does not ask which it has. The child writes the same
//! rollout file the terminal's Codex does, and everything shown is still
//! read from that file.
//!
//! The child listens on a socket of its own so that Codex's terminal can
//! join it (`Drive::attach`): the terminal is then a second client of the
//! one server, not a second Codex, and the rollout keeps its one writer.
//! Both see every turn, whoever began it, and either can answer what
//! Codex asks. Where there is no Unix socket (Windows), or the socket
//! does not come up, the child speaks on its stdin and stdout and there
//! is no terminal.
//!
//! What goes over the wire (checked against Codex 0.162):
//!
//! - `initialize`, then `initialized`. `model/list`, `permissionProfile/list`
//!   and `collaborationMode/list` say what a session can be set to;
//!   `skills/list` the skills a folder has.
//! - `thread/start` makes a session and names it: the id is Codex's, not
//!   ours. `thread/resume` takes one up by its id.
//! - `turn/start` with the message. A turn ends in `turn/completed`, whose
//!   `status` is `completed`, `interrupted` or `failed`.
//! - `thread/settings/update` sets the model, the effort, the permission
//!   profile with its approval policy, and the collaboration mode, for the
//!   turns that follow. The collaboration mode carries a model and an
//!   effort of its own, which win over the plain ones, so every update
//!   sends it whole.
//! - Codex asks by a request of its own: leave to run a command
//!   (`item/commandExecution/requestApproval`), to change files
//!   (`item/fileChange/requestApproval`), for wider permissions
//!   (`item/permissions/requestApproval`), a question
//!   (`item/tool/requestUserInput`), and what an MCP server asks
//!   (`mcpServer/elicitation/request`: leave to call a tool, a page to
//!   open, a form). Each is answered by its id. What has no card waits
//!   for Codex's terminal, which is sent it too.
//!   `serverRequest/resolved` says one is settled, whoever settled it.
//! - `turn/interrupt` stops a turn.
//!
//! A mode here is one key for two things Codex keeps apart: the permission
//! profile (`read-only`, `workspace`, `danger-full-access`, or one the
//! person's config adds) and the plan collaboration mode (`plan`). Leaving
//! plan goes back to the profile the session had.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::model::{UsageBucket, UsageWindow};
use serde_json::{json, Map, Value};

use crate::agents;
use crate::driver::{child_env, effort_color, Caps, CommandInfo, Drive, DriverError, Event, PermissionRequest, State, TurnResult, REQUEST_TIMEOUT};
use crate::json::*;
use crate::model::AgentId;
use crate::options::{humanize, Catalog, Choice, ModelChoice, Options};

/// The Codex release this wire was last checked against.
pub const TESTED_CODEX_VERSION: &str = "0.180.0";

/// The mode that is Codex's plan collaboration mode, not a permission
/// profile.
pub const PLAN: &str = "plan";

/// The mode in which what the sandbox stops is asked of the person, where
/// Codex would otherwise look at it itself and ask only of what seems
/// unsafe (0.180, "Ask for approval" beside "Approve for me").
pub const ASK: &str = "ask";

/// What the window sends when the person says go on a plan, the words
/// Codex's own terminal sends.
pub const IMPLEMENT: &str = "Implement the plan.";

/// Where the Codex program is: by name in the folders every agent is
/// looked for in.
pub fn codex_binary() -> Option<PathBuf> {
    let agent = agents::by_id("codex")?;
    agents::find_in(agent, &agents::search_dirs())
}

/// Whether the Codex installed takes this flag, by its own `--help`. An older one given a flag it does not know ends at once. Asked once of a program, again when it is another.
pub fn takes(flag: &str) -> bool {
    help_says(|said| said.split(|c: char| c.is_whitespace() || c == ',').any(|w| w == flag))
}

/// Codex's warning at its start of a setting the window gave it on its command line (0.180, "-c/--config is deprecated for …"): of nothing the person did.
pub fn own_warning(text: &str) -> bool {
    text.starts_with("-c/--config is deprecated for")
}

/// Whether the Codex installed runs its sessions in one process for all its windows (0.180), so that one resumed joins a turn running there, and one held by another process says so and takes nothing. As last found (`learn_release`): this is asked at every draw.
pub fn joins_turns() -> bool {
    JOINS.load(std::sync::atomic::Ordering::Relaxed)
}

static JOINS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ask the program what it takes, off the window's thread.
pub fn learn_release() {
    JOINS.store(takes("--no-daemon"), std::sync::atomic::Ordering::Relaxed);
}

/// Whether Codex still takes its settings on the command line (`-c key=value`). From 0.180 it does, and warns the person of it at every start.
pub fn takes_config() -> bool {
    help_says(|said| !said.contains("Deprecated. Override"))
}

fn help_says(what: impl Fn(&str) -> bool) -> bool {
    static HELP: Mutex<Option<(PathBuf, Option<std::time::SystemTime>, String)>> = Mutex::new(None);
    let Some(bin) = codex_binary() else { return false };
    let made = std::fs::metadata(&bin).and_then(|m| m.modified()).ok();
    let mut help = crate::held(&HELP);
    if help.as_ref().is_none_or(|(b, m, _)| *b != bin || *m != made) {
        let said = crate::process::command(&bin).arg("--help").stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        *help = Some((bin, made, said));
    }
    help.as_ref().is_some_and(|(_, _, said)| what(said))
}

/// The flags that begin a session in a mode. None is told where the person's own config names one (`options::begins_in`), and Codex goes by it; plan is a command of its own (`cli::first_steps`).
pub fn mode_flags(mode: &str) -> Vec<String> {
    let flags: &[&str] = match mode {
        "" | PLAN => &[],
        // Said outright, whatever the person's config has.
        "workspace" if takes("--approve-for-me") => &["--approve-for-me"],
        "workspace" => &["--sandbox", "workspace-write", "--ask-for-approval", "on-request"],
        // Its own list keeps who is asked as the person's default for
        // every session, so a new one is told on its command line, which
        // warns of that (`own_warning`).
        ASK => &["-c", "approvals_reviewer=\"user\"", "--sandbox", "workspace-write", "--ask-for-approval", "on-request"],
        "read-only" => &["--sandbox", "read-only", "--ask-for-approval", "on-request"],
        "danger-full-access" => &["--sandbox", "danger-full-access", "--ask-for-approval", "never"],
        named => return vec!["-c".into(), format!("default_permissions=\"{named}\"")],
    };
    flags.iter().map(|f| f.to_string()).collect()
}

/// Codex's words for a permission profile it ships, and a line on each.
/// One the person's config adds is named by its key.
pub fn mode_words(key: &str) -> (String, &'static str) {
    match key {
        "read-only" => ("Read Only".into(), "Reads files and answers; changes nothing"),
        "workspace" => ("Approve for Me".into(), "Reads and edits in this folder and runs commands in its sandbox; asks you only for what looks unsafe"),
        ASK => ("Ask for Approval".into(), "Reads and edits in this folder; asks you before the network or an edit outside it"),
        "danger-full-access" => ("Full Access".into(), "Edits anywhere and runs any command with the network, without asking"),
        PLAN => ("Plan".into(), "Looks into the work and writes a plan; changes nothing until you say go"),
        _ => (humanize(key), ""),
    }
}

/// The approval policy a permission profile goes with, as Codex's own
/// presets pair them: full access never asks, the rest ask when the
/// sandbox stops something.
fn approval_for(profile: &str) -> &'static str {
    if profile == "danger-full-access" {
        "never"
    } else {
        "on-request"
    }
}

/// The profile a sandbox is, for a session that names no profile.
fn profile_of_sandbox(kind: &str) -> &'static str {
    match kind {
        "readOnly" | "read-only" => "read-only",
        "dangerFullAccess" | "danger-full-access" => "danger-full-access",
        _ => "workspace",
    }
}

/// The mode the person's own config names for a session, as `config/read` gives it; empty where it sets nothing of it.
fn own_mode(config: &Value, asks: bool) -> String {
    if ["default_permissions", "sandbox_mode", "approval_policy", "approvals_reviewer"].iter().all(|k| config.get(*k).is_none_or(Value::is_null)) {
        return String::new();
    }
    let named = str_of(config, "default_permissions").trim_start_matches(':');
    let mode = if named.is_empty() { profile_of_sandbox(str_of(config, "sandbox_mode")) } else { named };
    let asked = str_of(config, "approvals_reviewer") == "user" && matches!(str_of(config, "approval_policy"), "" | "on-request");
    if asks && asked && mode == "workspace" { ASK.into() } else { mode.into() }
}

/// What a session can be set to, from the three lists Codex hands out.
pub fn options_from(models: &Value, profiles: &Value, collab: &Value, asks: bool) -> Options {
    let mut out = Options::default();
    for p in arr_of(profiles, "data") {
        if p.get("allowed").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let key = str_of(p, "id").trim_start_matches(':').to_string();
        if key.is_empty() {
            continue;
        }
        let (label, line) = mode_words(&key);
        let detail = match str_of(p, "description") {
            "" => line.to_string(),
            said => said.to_string(),
        };
        out.modes.push(Choice { key, label, detail, ..Default::default() });
    }
    // Codex's list has the sandboxes alone, not who looks at what one stops.
    if asks {
        if let Some(at) = out.modes.iter().position(|m| m.key == "workspace") {
            let (label, line) = mode_words(ASK);
            out.modes.insert(at + 1, Choice { key: ASK.into(), label, detail: line.into(), ..Default::default() });
        }
    } else if let Some(w) = out.modes.iter_mut().find(|m| m.key == "workspace") {
        // One before that looks at nothing for the person.
        w.label = "Default".into();
    }
    for m in arr_of(collab, "data") {
        if str_of(m, "mode") == PLAN {
            let (label, line) = mode_words(PLAN);
            let label = match str_of(m, "name") {
                "" => label,
                name => name.to_string(),
            };
            out.modes.push(Choice { key: PLAN.into(), label, detail: line.into(), ..Default::default() });
        }
    }
    for m in arr_of(models, "data") {
        if m.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let efforts: Vec<Choice> = arr_of(m, "supportedReasoningEfforts")
            .iter()
            .map(|e| {
                let key = str_of(e, "reasoningEffort").to_string();
                Choice { label: crate::driver::effort_words(&key).0, detail: str_of(e, "description").into(), color: effort_color(&key), key, ..Default::default() }
            })
            .collect();
        let key = str_of(m, "id").to_string();
        if key.is_empty() {
            continue;
        }
        out.models.push(ModelChoice { label: str_of(m, "displayName").into(), detail: str_of(m, "description").into(), resolved: str_of(m, "model").into(), efforts, key, ..Default::default() });
    }
    out
}

/// The slash commands a Codex session takes from the window: the few the
/// driver runs itself, then the folder's skills.
fn commands_from(skills: &Value) -> Vec<CommandInfo> {
    let mut out = vec![CommandInfo { name: "compact".into(), description: "Summarize the conversation so far to free its context".into(), argument_hint: String::new(), builtin: true }];
    for group in arr_of(skills, "data") {
        for s in arr_of(group, "skills") {
            if s.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let name = str_of(s, "name").to_string();
            if name.is_empty() || out.iter().any(|c| c.name == name) {
                continue;
            }
            let description = match str_of(s, "shortDescription") {
                "" => str_of(s, "description"),
                short => short,
            };
            out.push(CommandInfo { name, description: description.into(), argument_hint: String::new(), builtin: false });
        }
    }
    out
}

/// A request Codex is waiting on, and what answering it takes.
/// How the child is spoken to.
enum Wire {
    Stdin(ChildStdin),
    #[cfg(unix)]
    Socket(std::os::unix::net::UnixStream),
}

/// A WebSocket client, as little of one as the app server's socket asks:
/// the upgrade, text frames out (masked, as a client's must be), messages
/// in, and a pong for a ping.
#[cfg(unix)]
mod ws {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicU32, Ordering};

    pub enum Message {
        Text(String),
        Ping(Vec<u8>),
    }

    pub fn upgrade(stream: &mut UnixStream) -> std::io::Result<()> {
        // The key is only echoed back hashed; nothing here depends on it.
        stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ZW1ha2ktY29kZXgtd2lyZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut b)?;
            head.push(b[0]);
            if head.len() > 8192 {
                break;
            }
        }
        if head.starts_with(b"HTTP/1.1 101") {
            Ok(())
        } else {
            Err(std::io::Error::other(String::from_utf8_lossy(&head).lines().next().unwrap_or("no answer").to_string()))
        }
    }

    fn frame(stream: &mut UnixStream, op: u8, payload: &[u8]) -> std::io::Result<()> {
        static SEED: AtomicU32 = AtomicU32::new(0x9e37_79b9);
        let key = SEED.fetch_add(0x6d2b_79f5, Ordering::Relaxed).to_be_bytes();
        let mut out = Vec::with_capacity(payload.len() + 14);
        out.push(0x80 | op);
        match payload.len() {
            n if n < 126 => out.push(0x80 | n as u8),
            n if n <= 0xffff => {
                out.push(0x80 | 126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        out.extend_from_slice(&key);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
        stream.write_all(&out)?;
        stream.flush()
    }

    pub fn text(stream: &mut UnixStream, text: &str) -> std::io::Result<()> {
        frame(stream, 1, text.as_bytes())
    }

    pub fn pong(stream: &mut UnixStream, payload: &[u8]) -> std::io::Result<()> {
        frame(stream, 10, payload)
    }

    /// The next whole message, or none when the server has closed.
    pub fn read(stream: &mut UnixStream) -> Option<Message> {
        let mut whole: Vec<u8> = Vec::new();
        loop {
            let mut h = [0u8; 2];
            stream.read_exact(&mut h).ok()?;
            let (fin, op, masked) = (h[0] & 0x80 != 0, h[0] & 0x0f, h[1] & 0x80 != 0);
            let len = match h[1] & 0x7f {
                126 => {
                    let mut b = [0u8; 2];
                    stream.read_exact(&mut b).ok()?;
                    u16::from_be_bytes(b) as u64
                }
                127 => {
                    let mut b = [0u8; 8];
                    stream.read_exact(&mut b).ok()?;
                    u64::from_be_bytes(b)
                }
                n => n as u64,
            };
            let mut key = [0u8; 4];
            if masked {
                stream.read_exact(&mut key).ok()?;
            }
            let mut payload = vec![0u8; usize::try_from(len).ok()?];
            stream.read_exact(&mut payload).ok()?;
            if masked {
                payload.iter_mut().enumerate().for_each(|(i, b)| *b ^= key[i % 4]);
            }
            match op {
                8 => return None,
                9 => return Some(Message::Ping(payload)),
                10 => {}
                _ => {
                    whole.extend_from_slice(&payload);
                    if fin {
                        return Some(Message::Text(String::from_utf8_lossy(&whole).into_owned()));
                    }
                }
            }
        }
    }
}

struct Pending {
    /// The id the answer goes back under, as Codex sent it.
    rpc_id: Value,
    kind: Ask,
    req: PermissionRequest,
    /// A question's ids by its words, since the card answers by the words.
    question_ids: Vec<(String, String)>,
    /// What was asked for, when the answer is to grant it.
    permissions: Value,
    /// An MCP server's form, a field a question.
    fields: Vec<Field>,
    /// Asked by a method of the old wire, which takes the old decisions.
    legacy: bool,
}

impl Pending {
    fn new(rpc_id: Value, kind: Ask, req: PermissionRequest) -> Self {
        Self { rpc_id, kind, req, question_ids: Vec::new(), permissions: Value::Null, fields: Vec::new(), legacy: false }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Command,
    Files,
    Permissions,
    Question,
    /// Not Codex's: the go-ahead on a plan, which its terminal asks itself.
    Plan,
    /// An MCP server's tool, called once the person allows it.
    McpTool,
    /// An MCP server's page to open (a sign-in).
    McpUrl,
    /// An MCP server's form, put as a question.
    McpForm,
    /// What the window cannot draw: Codex's terminal, joined to the same
    /// server, has it too, and it is answered there. Passed by, it is
    /// declined (an MCP server's), or said to be beyond us.
    Terminal { elicitation: bool },
}

/// One field of an MCP server's form, as the question it is put as.
#[derive(Clone, Debug, PartialEq)]
struct Field {
    key: String,
    question: String,
    kind: FieldKind,
    /// What the server takes when nothing is said for it.
    default: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
enum FieldKind {
    Text,
    Number { integer: bool },
    Yes,
    /// Choices, each its label and the value sent for it.
    Pick { choices: Vec<(String, Value)>, multi: bool },
}

/// The words a yes-or-no field's two choices are put as. Not shown in
/// the window's language: they are the card's choices as the form's own
/// words are.
const YES: &str = "Yes";
const NO: &str = "No";

/// An MCP server's form as questions the question card can take: a choice
/// for each field with choices, and at most one field to be typed, since
/// words typed in the composer answer one question. A form with more, or
/// with a field of a kind it does not know, is not one (None), and goes
/// to Codex's terminal.
fn form_fields(schema: &Value) -> Option<Vec<Field>> {
    let props = schema.get("properties")?.as_object()?;
    let mut fields = Vec::new();
    for (key, p) in props {
        let title = str_of(p, "title");
        let description = str_of(p, "description");
        let question = match (title.is_empty(), description.is_empty()) {
            (false, false) => format!("{title}: {description}"),
            (false, true) => title.to_string(),
            (true, false) => description.to_string(),
            (true, true) => key.clone(),
        };
        let labels = |options: &[Value]| -> Vec<(String, Value)> {
            options.iter().filter_map(|o| Some((o.as_str()?.to_string(), o.clone()))).collect()
        };
        let titled = |options: &[Value]| -> Vec<(String, Value)> {
            options.iter().filter_map(|o| {
                let value = o.get("const")?.clone();
                let label = o.get("title").and_then(Value::as_str).map(str::to_string).or_else(|| value.as_str().map(str::to_string))?;
                Some((label, value))
            }).collect()
        };
        let kind = match str_of(p, "type") {
            "boolean" => FieldKind::Yes,
            "number" => FieldKind::Number { integer: false },
            // A few whole numbers are choices.
            "integer" => match (p.get("minimum").and_then(Value::as_i64), p.get("maximum").and_then(Value::as_i64)) {
                (Some(lo), Some(hi)) if lo <= hi && hi - lo < 10 => FieldKind::Pick { choices: (lo..=hi).map(|n| (n.to_string(), json!(n))).collect(), multi: false },
                _ => FieldKind::Number { integer: true },
            },
            "array" => {
                let items = p.get("items").unwrap_or(&Value::Null);
                let choices = if let Some(e) = items.get("enum").and_then(Value::as_array) { labels(e) } else { titled(items.get("anyOf").or_else(|| items.get("oneOf")).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])) };
                if choices.is_empty() {
                    return None;
                }
                FieldKind::Pick { choices, multi: true }
            }
            "string" | "" => {
                if let Some(e) = p.get("enum").and_then(Value::as_array) {
                    // The legacy titled enum: its labels beside it.
                    let names: Vec<&str> = p.get("enumNames").and_then(Value::as_array).map(|n| n.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                    let mut choices = labels(e);
                    if names.len() == choices.len() {
                        for (c, n) in choices.iter_mut().zip(names) {
                            c.0 = n.to_string();
                        }
                    }
                    FieldKind::Pick { choices, multi: false }
                } else if let Some(o) = p.get("oneOf").and_then(Value::as_array) {
                    FieldKind::Pick { choices: titled(o), multi: false }
                } else {
                    FieldKind::Text
                }
            }
            _ => return None,
        };
        fields.push(Field { key: key.clone(), question, kind, default: p.get("default").filter(|d| !d.is_null()).cloned() });
    }
    let typed = fields.iter().filter(|f| matches!(f.kind, FieldKind::Text | FieldKind::Number { .. })).count();
    (!fields.is_empty() && typed <= 1).then_some(fields)
}

/// The form's answer as the server's schema takes it, from the card's
/// answers by question: a choice's value, a number as a number, yes or
/// no as true or false. None when a field cannot be read so.
fn form_content(fields: &[Field], answers: &Map<String, Value>) -> Option<Value> {
    let mut out = Map::new();
    for f in fields {
        let said: Vec<String> = match answers.get(&f.question) {
            Some(Value::String(s)) => s.split(", ").map(str::to_string).collect(),
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            _ => Vec::new(),
        };
        let first = said.first().map(|s| s.trim()).unwrap_or("");
        if first.is_empty() {
            if let Some(d) = &f.default {
                out.insert(f.key.clone(), d.clone());
            }
            continue;
        }
        let value = match &f.kind {
            FieldKind::Text => json!(said.join(", ")),
            FieldKind::Number { integer: true } => json!(first.parse::<i64>().ok()?),
            FieldKind::Number { integer: false } => json!(first.parse::<f64>().ok()?),
            FieldKind::Yes => json!(first == YES),
            FieldKind::Pick { choices, multi } => {
                let picked: Vec<Value> = said.iter().filter_map(|l| choices.iter().find(|(label, _)| label == l.trim()).map(|(_, v)| v.clone())).collect();
                match (multi, picked.first()) {
                    (true, _) => Value::Array(picked),
                    (false, Some(v)) => v.clone(),
                    // Words typed for a field with choices: as they are.
                    (false, None) => json!(first),
                }
            }
        };
        out.insert(f.key.clone(), value);
    }
    Some(Value::Object(out))
}

struct Inner {
    state: State,
    caps: Caps,
    /// The permission profile, and whether the plan mode is on over it.
    profile: String,
    plan: bool,
    model: String,
    effort: String,
    turn_id: String,
    /// The plan the turn under way has written, when it has.
    plan_text: String,
    idle_since: Instant,
    turn_started: Option<Instant>,
    queue: VecDeque<(String, Value)>,
    waiting: HashMap<u64, Sender<Result<Value, String>>>,
    next_id: u64,
    pending: HashMap<String, Pending>,
    /// Items as they began, by id: a request for leave names its item and
    /// says little else.
    items: HashMap<String, Value>,
    skills: Vec<(String, String)>,
    stderr_tail: VecDeque<String>,
    error: String,
    exit_code: Option<i32>,
    exited: bool,
}

impl Inner {
    fn mode(&self) -> String {
        if self.plan {
            PLAN.into()
        } else {
            self.profile.clone()
        }
    }
}

pub struct CodexDriver {
    session_id: Mutex<String>,
    cwd: String,
    child: Mutex<Option<Child>>,
    wire: Mutex<Option<Wire>>,
    /// The socket the child listens on, when it does: where Codex's
    /// terminal joins it.
    socket: Option<PathBuf>,
    /// The name that socket was asked for under.
    asked: Option<PathBuf>,
    inner: Arc<Mutex<Inner>>,
    events: Sender<Event>,
}

fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Codex wraps a failure from its service as JSON inside a string; the
/// sentence in it is what a person reads.
fn error_words(message: &str) -> String {
    let inner = serde_json::from_str::<Value>(message).ok().and_then(|v| v.get("error").map(|e| str_of(e, "message").to_string())).filter(|m| !m.is_empty());
    inner.unwrap_or_else(|| message.trim().to_string())
}

/// A command as a person would type it: Codex runs each through a login
/// shell (`/bin/zsh -lc '<command>'`), and the shell is not the news.
pub fn plain_command(command: &str) -> String {
    let c = command.trim();
    for shell in ["/bin/zsh -lc ", "/bin/bash -lc ", "zsh -lc ", "bash -lc ", "/bin/sh -c ", "sh -c "] {
        if let Some(rest) = c.strip_prefix(shell) {
            let rest = rest.trim();
            let quoted = (rest.starts_with('\'') && rest.ends_with('\'')) || (rest.starts_with('"') && rest.ends_with('"'));
            if quoted && rest.len() >= 2 {
                let body = &rest[1..rest.len() - 1];
                return if rest.starts_with('\'') { body.replace("'\\''", "'") } else { body.replace("\\\"", "\"") };
            }
            return rest.to_string();
        }
    }
    c.to_string()
}

impl CodexDriver {
    /// Start a child and take up `session_id` on it, or with `resume`
    /// false make a new session, whose id is Codex's to give: ask
    /// `session_id()` afterwards. `mode` and `model` empty leave the
    /// person's own config to say.
    pub fn start(session_id: &str, cwd: &str, resume: bool, mode: &str, model: &str, events: Sender<Event>) -> Result<Arc<CodexDriver>, DriverError> {
        let remote = crate::remote::is_remote(cwd);
        if !remote && !cwd.is_empty() && !Path::new(cwd).is_dir() {
            return Err(DriverError(format!("the session's directory is gone: {cwd}")));
        }
        // The folder as Codex is told it: on a remote, its path there.
        let path = crate::remote::path_of(cwd);
        // On a socket, so that Codex's terminal can join; on its stdin
        // and stdout where that cannot be had, and on a remote, whose
        // socket would be there.
        let driver = match Self::spawn(cwd, events.clone(), cfg!(unix) && !remote) {
            Ok(d) => d,
            Err(_) if cfg!(unix) => Self::spawn(cwd, events, false)?,
            Err(e) => return Err(e),
        };
        let ready = (|| -> Result<(), DriverError> {
            driver.handshake()?;
            driver.learn(path);
            let mut params = Map::new();
            if !path.is_empty() {
                params.insert("cwd".into(), json!(path));
            }
            if !model.is_empty() && model != "default" {
                params.insert("model".into(), json!(model));
            }
            let profile = if mode == PLAN { "" } else { mode };
            if !profile.is_empty() {
                params.insert("permissions".into(), json!(format!(":{profile}")));
                params.insert("approvalPolicy".into(), json!(approval_for(profile)));
            }
            let reply = if resume {
                params.insert("threadId".into(), json!(session_id));
                params.insert("excludeTurns".into(), json!(true));
                driver.request("thread/resume", Value::Object(params), REQUEST_TIMEOUT)?
            } else {
                driver.request("thread/start", Value::Object(params), REQUEST_TIMEOUT)?
            };
            let id = reply.get("thread").map(|t| str_of(t, "id").to_string()).unwrap_or_default();
            if id.is_empty() {
                return Err(DriverError("codex named no session".into()));
            }
            *crate::held(&driver.session_id) = id;
            driver.absorb_settings(&reply);
            if mode == PLAN && !crate::held(&driver.inner).plan {
                driver.set_mode(PLAN)?;
            }
            Ok(())
        })();
        if let Err(e) = ready {
            let tail = crate::held(&driver.inner).stderr_tail.back().cloned().unwrap_or_default();
            driver.stop();
            return Err(DriverError(if tail.is_empty() { e.0 } else { format!("{} ({tail})", e.0) }));
        }
        {
            let mut g = crate::held(&driver.inner);
            g.state = State::Idle;
            g.idle_since = Instant::now();
        }
        driver.read_limits();
        Ok(driver)
    }

    /// Every limit the account has, asked of the app server
    /// (`account/rateLimits/read`): the plan's shared bucket and each
    /// model's own, with whether ordinary usage is allowed now. The
    /// rollout's rows carry one bucket at a time, whichever the last
    /// response named, so a model's own could go unseen there. Asked
    /// when the child is up, after each turn, and when Codex says they
    /// changed. On a thread of its own: an answer comes through the
    /// read loop, which would wait on itself.
    fn read_limits(self: &Arc<Self>) {
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            let Ok(reply) = me.request("account/rateLimits/read", json!({"excludeResetCreditDetails": true}), REQUEST_TIMEOUT) else { return };
            let now = now_secs();
            let mut buckets: Vec<UsageBucket> = Vec::new();
            let mut take = |v: &Value| {
                if let Some(b) = bucket_of(v, now) {
                    if !buckets.iter().any(|k| k.id == b.id) {
                        buckets.push(b);
                    }
                }
            };
            if let Some(by_id) = reply.get("rateLimitsByLimitId").and_then(Value::as_object) {
                by_id.values().for_each(&mut take);
            }
            if let Some(one) = reply.get("rateLimits") {
                take(one);
            }
            let ordinary = reply.get("ordinaryUsageAllowed").and_then(Value::as_bool);
            if !buckets.is_empty() || ordinary.is_some() {
                me.emit(Event::Buckets { buckets, ordinary });
            }
        });
    }

    /// The child and its two readers, with nothing said to it yet.
    /// `listen` has it on a socket of its own, and fails where the socket
    /// does not come up.
    fn spawn(cwd: &str, events: Sender<Event>, listen: bool) -> Result<Arc<CodexDriver>, DriverError> {
        let mut args: Vec<String> = vec!["app-server".into()];
        // EMAKI_CODEX_CONFIG=<key=value>;<key=value> hands the server
        // config of a probe's own (an MCP server to ask with), with the
        // person's config.toml left as it is.
        for kv in std::env::var("EMAKI_CODEX_CONFIG").unwrap_or_default().split(';').filter(|kv| !kv.is_empty()) {
            args.extend(["-c".into(), kv.to_string()]);
        }
        let asked = listen.then(socket_path);
        if let Some(path) = &asked {
            let _ = std::fs::remove_file(path);
            args.extend(["--listen".into(), format!("unix://{}", path.display())]);
        }
        let mut cmd = if crate::remote::is_remote(cwd) {
            crate::remote::agent_command(cwd, "codex", &args, &[], false).map_err(DriverError)?
        } else {
            let binary = codex_binary().ok_or_else(|| DriverError("codex is not installed".into()))?;
            let mut cmd = crate::process::command(binary);
            cmd.args(&args);
            if !cwd.is_empty() {
                cmd.current_dir(cwd);
            }
            cmd.env_clear();
            for (k, v) in child_env() {
                cmd.env(k, v);
            }
            cmd
        };
        if listen {
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        } else {
            cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(|e| DriverError(format!("could not start codex: {e}")))?;
        crate::brief::note(&child);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut socket = None;
        #[cfg(unix)]
        let mut reader = None;
        let wire = match &asked {
            None => child.stdin.take().map(Wire::Stdin),
            #[cfg(unix)]
            Some(path) => match join_socket(path, &mut child) {
                Ok((stream, at)) => {
                    reader = stream.try_clone().ok();
                    socket = Some(at);
                    Some(Wire::Socket(stream))
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(path);
                    return Err(e);
                }
            },
            #[cfg(not(unix))]
            Some(_) => None,
        };
        let inner = Inner {
            state: State::Starting,
            caps: Caps::default(),
            profile: String::new(),
            plan: false,
            model: String::new(),
            effort: String::new(),
            turn_id: String::new(),
            plan_text: String::new(),
            idle_since: Instant::now(),
            turn_started: None,
            queue: VecDeque::new(),
            waiting: HashMap::new(),
            next_id: 0,
            pending: HashMap::new(),
            items: HashMap::new(),
            skills: Vec::new(),
            stderr_tail: VecDeque::new(),
            error: String::new(),
            exit_code: None,
            exited: false,
        };
        let driver = Arc::new(CodexDriver { session_id: Mutex::new(String::new()), cwd: cwd.into(), child: Mutex::new(Some(child)), wire: Mutex::new(wire), socket, asked, inner: Arc::new(Mutex::new(inner)), events });
        if let Some(out) = stdout {
            let d = Arc::clone(&driver);
            let mut lines = BufReader::new(out).lines();
            thread::Builder::new().name("emaki-codex".into()).spawn(move || d.read_loop(move || lines.next().and_then(Result::ok))).ok();
        }
        #[cfg(unix)]
        if let Some(mut stream) = reader {
            let d = Arc::clone(&driver);
            let pinged = Arc::clone(&driver);
            thread::Builder::new()
                .name("emaki-codex".into())
                .spawn(move || {
                    d.read_loop(move || loop {
                        match ws::read(&mut stream)? {
                            ws::Message::Text(t) => return Some(t),
                            ws::Message::Ping(p) => {
                                if let Some(Wire::Socket(w)) = crate::held(&pinged.wire).as_mut() {
                                    let _ = ws::pong(w, &p);
                                }
                            }
                        }
                    })
                })
                .ok();
        }
        if let Some(err) = stderr {
            let d = Arc::clone(&driver);
            thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let line = line.trim_end().to_string();
                    if line.is_empty() {
                        continue;
                    }
                    let mut g = crate::held(&d.inner);
                    g.stderr_tail.push_back(line.chars().take(400).collect());
                    if g.stderr_tail.len() > 40 {
                        g.stderr_tail.pop_front();
                    }
                }
            });
        }
        Ok(driver)
    }

    fn handshake(&self) -> Result<(), DriverError> {
        let hello = json!({"clientInfo": {"name": "emaki", "title": "Emaki", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true, "requestAttestation": false}});
        let reply = self.request("initialize", hello, Duration::from_secs(15)).map_err(|e| DriverError(format!("codex did not answer: {e}")))?;
        // "emaki/0.162.0 (Mac OS ...)": the release is after the slash.
        let version = str_of(&reply, "userAgent").split('/').nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("").to_string();
        crate::held(&self.inner).caps.version = version;
        self.notify("initialized", json!({}));
        Ok(())
    }

    /// Ask what a session here can be set to and which skills the folder
    /// has. A list that does not come leaves that part empty.
    fn learn(&self, cwd: &str) {
        let ask = |method: &str, params: Value| self.request(method, params, Duration::from_secs(10)).unwrap_or(Value::Null);
        let models = ask("model/list", json!({}));
        let profiles = ask("permissionProfile/list", json!({}));
        let collab = ask("collaborationMode/list", json!({}));
        let skills = if cwd.is_empty() { Value::Null } else { ask("skills/list", json!({"cwds": [cwd]})) };
        let asks = takes("--approve-for-me");
        // The model a session starts on where none is picked is the one
        // the person's own settings name, and is put first.
        let config = ask("config/read", json!({"includeLayers": false}));
        let mut g = crate::held(&self.inner);
        g.caps.options = options_from(&models, &profiles, &collab, asks);
        g.caps.options.default_mode = own_mode(config.get("config").unwrap_or(&Value::Null), asks);
        let theirs = config.get("config").map(|c| str_of(c, "model")).unwrap_or("");
        let list = &mut g.caps.options.models;
        if let Some(at) = list.iter().position(|m| m.key == theirs || m.resolved == theirs) {
            list[..=at].rotate_right(1);
        }
        g.caps.commands = commands_from(&skills);
        g.caps.slash_commands = g.caps.commands.iter().map(|c| c.name.clone()).collect();
        g.skills = arr_of(&skills, "data").iter().flat_map(|group| arr_of(group, "skills").iter().map(|s| (str_of(s, "name").to_string(), str_of(s, "path").to_string())).collect::<Vec<_>>()).collect();
        g.caps.skills = g.skills.iter().map(|(n, _)| n.clone()).collect();
    }

    /// What a reply or a notice says the session is set to.
    fn absorb_settings(&self, v: &Value) {
        let mut g = crate::held(&self.inner);
        let model = str_of(v, "model");
        if !model.is_empty() {
            g.model = model.into();
        }
        let effort = match str_of(v, "reasoningEffort") {
            "" => str_of(v, "effort"),
            e => e,
        };
        if !effort.is_empty() {
            g.effort = effort.into();
        }
        let named = v.get("activePermissionProfile").map(|p| str_of(p, "id").trim_start_matches(':').to_string()).unwrap_or_default();
        let sandbox = v.get("sandbox").or_else(|| v.get("sandboxPolicy")).map(|s| str_of(s, "type")).unwrap_or("");
        if !named.is_empty() {
            g.profile = named;
        } else if !sandbox.is_empty() {
            g.profile = profile_of_sandbox(sandbox).into();
        }
        if let Some(c) = v.get("collaborationMode").filter(|c| c.is_object()) {
            g.plan = str_of(c, "mode") == PLAN;
        }
        g.caps.model = g.model.clone();
        g.caps.effort = g.effort.clone();
        g.caps.mode = g.mode();
    }

    fn write(&self, frame: &Value) -> Result<(), DriverError> {
        let mut guard = crate::held(&self.wire);
        let wire = guard.as_mut().ok_or_else(|| DriverError("codex is not running".into()))?;
        let mut line = serde_json::to_string(frame).map_err(|e| DriverError(e.to_string()))?;
        match wire {
            Wire::Stdin(stdin) => {
                line.push('\n');
                stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush())
            }
            #[cfg(unix)]
            Wire::Socket(stream) => ws::text(stream, &line),
        }
        .map_err(|e| DriverError(format!("codex is not listening: {e}")))
    }

    fn notify(&self, method: &str, params: Value) {
        let _ = self.write(&json!({"method": method, "params": params}));
    }

    /// Ask Codex something and wait for its answer.
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, DriverError> {
        let (tx, rx) = mpsc::channel();
        let id = {
            let mut g = crate::held(&self.inner);
            if g.exited {
                return Err(DriverError("codex is not running".into()));
            }
            g.next_id += 1;
            let id = g.next_id;
            g.waiting.insert(id, tx);
            id
        };
        if let Err(e) = self.write(&json!({"id": id, "method": method, "params": params})) {
            crate::held(&self.inner).waiting.remove(&id);
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(DriverError(error_words(&e))),
            Err(_) => {
                crate::held(&self.inner).waiting.remove(&id);
                Err(DriverError(format!("codex did not answer {method}")))
            }
        }
    }

    /// The name the socket was asked for under is taken away with it.
    fn forget_socket(&self) {
        if let Some(asked) = &self.asked {
            let _ = std::fs::remove_file(asked);
        }
    }

    fn emit(&self, ev: Event) {
        let _ = self.events.send(ev);
    }

    /// Take what Codex says, a message at a time from `next`, until it
    /// has no more.
    fn read_loop(self: Arc<Self>, mut next: impl FnMut() -> Option<String>) {
        while let Some(line) = next() {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            let method = str_of(&msg, "method").to_string();
            let has_id = msg.get("id").is_some_and(|i| !i.is_null());
            if method.is_empty() {
                // An answer to something we asked.
                let Some(id) = msg.get("id").and_then(Value::as_u64) else { continue };
                let Some(tx) = crate::held(&self.inner).waiting.remove(&id) else { continue };
                let _ = tx.send(match msg.get("error") {
                    Some(e) => Err(str_of(e, "message").to_string()),
                    None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                });
            } else if has_id {
                self.on_request(&method, msg.get("id").cloned().unwrap_or(Value::Null), msg.get("params").unwrap_or(&Value::Null));
            } else {
                self.on_notice(&method, msg.get("params").unwrap_or(&Value::Null));
            }
        }
        // The child is gone: whoever waits on it is told, once. One that
        // closed its socket and stayed is ended here.
        let code = crate::held(&self.child).as_mut().and_then(|c| {
            if self.socket.is_some() {
                end_child(c);
            }
            c.wait().ok()
        }).and_then(|s| s.code());
        self.forget_socket();
        let error = {
            let mut g = crate::held(&self.inner);
            let was_stopped = g.exited;
            g.exited = true;
            g.state = State::Exited;
            g.exit_code = code;
            g.waiting.clear();
            g.pending.clear();
            if !was_stopped && g.error.is_empty() && code != Some(0) {
                g.error = g.stderr_tail.back().cloned().unwrap_or_default();
            }
            g.error.clone()
        };
        self.emit(Event::Exit { code, error });
    }

    /// Whether a notice is about this session. Codex says which thread
    /// each is for; one child holds one, but its own helpers (a review, a
    /// sub-agent) are threads too.
    fn ours(&self, params: &Value) -> bool {
        let thread = str_of(params, "threadId");
        thread.is_empty() || thread == crate::held(&self.session_id).as_str()
    }

    fn on_notice(self: &Arc<Self>, method: &str, params: &Value) {
        if !self.ours(params) {
            return;
        }
        match method {
            "turn/started" => {
                // A go-ahead still waiting was answered where the turn
                // began: in Codex's terminal.
                let answered: Vec<String> = {
                    let mut g = crate::held(&self.inner);
                    g.state = State::Running;
                    g.turn_id = params.get("turn").map(|t| str_of(t, "id").to_string()).unwrap_or_default();
                    g.turn_started = Some(Instant::now());
                    g.plan_text.clear();
                    g.error.clear();
                    let ids: Vec<String> = g.pending.iter().filter(|(_, p)| p.kind == Ask::Plan).map(|(k, _)| k.clone()).collect();
                    ids.iter().for_each(|k| {
                        g.pending.remove(k);
                    });
                    ids
                };
                for id in answered {
                    self.emit(Event::PermissionSettled(id));
                }
                // Said for a turn begun in Codex's terminal too, which
                // nothing here sent.
                let queued = crate::held(&self.inner).queue.len();
                self.emit(Event::Turn { text: String::new(), queued });
            }
            "item/started" => {
                if let Some(item) = params.get("item") {
                    let id = str_of(item, "id").to_string();
                    if !id.is_empty() {
                        crate::held(&self.inner).items.insert(id, item.clone());
                    }
                }
            }
            "item/completed" => {
                if let Some(item) = params.get("item") {
                    let mut g = crate::held(&self.inner);
                    g.items.remove(str_of(item, "id"));
                    if str_of(item, "type") == "plan" {
                        g.plan_text = str_of(item, "text").to_string();
                    }
                }
            }
            "thread/settings/updated" => {
                if let Some(s) = params.get("threadSettings") {
                    let before = self.mode();
                    self.absorb_settings(s);
                    let now = self.mode();
                    if now != before {
                        self.emit(Event::Mode(now));
                    }
                    self.emit(Event::Init(self.caps()));
                }
            }
            "serverRequest/resolved" => {
                let id = request_key(params.get("requestId").unwrap_or(&Value::Null));
                if crate::held(&self.inner).pending.remove(&id).is_some() {
                    self.emit(Event::PermissionSettled(id));
                }
            }
            "error" => {
                let words = params.get("error").map(|e| error_words(str_of(e, "message"))).unwrap_or_default();
                if !words.is_empty() && params.get("willRetry").and_then(Value::as_bool) != Some(true) {
                    crate::held(&self.inner).error = words;
                }
            }
            "turn/completed" => self.turn_over(params),
            "account/rateLimits/updated" => self.read_limits(),
            _ => {}
        }
    }

    /// A turn ended: say how, ask for the go-ahead when it left a plan,
    /// and start what was queued behind it.
    fn turn_over(self: &Arc<Self>, params: &Value) {
        let turn = params.get("turn").cloned().unwrap_or(Value::Null);
        let status = str_of(&turn, "status").to_string();
        let (result, plan, next) = {
            let mut g = crate::held(&self.inner);
            g.turn_id.clear();
            g.turn_started = None;
            g.items.clear();
            g.idle_since = Instant::now();
            let failed = status == "failed";
            let said = turn.get("error").map(|e| error_words(str_of(e, "message"))).filter(|m| !m.is_empty()).unwrap_or_else(|| g.error.clone());
            let plan = std::mem::take(&mut g.plan_text);
            let plan = (g.plan && status == "completed" && !plan.trim().is_empty()).then_some(plan);
            // A plan waits for its answer before anything queued goes.
            let next = if plan.is_some() || status != "completed" { None } else { g.queue.pop_front() };
            g.state = if next.is_some() { State::Running } else { State::Idle };
            let result = TurnResult {
                subtype: if failed && !said.is_empty() { said } else { status.clone() },
                is_error: failed,
                duration_ms: turn.get("durationMs").and_then(Value::as_u64).unwrap_or(0),
                queued: g.queue.len() + usize::from(next.is_some()),
                ..Default::default()
            };
            (result, plan, next)
        };
        self.emit(Event::Result(result));
        self.read_limits();
        if let Some(plan) = plan {
            let id = format!("plan-{}", str_of(&turn, "id"));
            let mut input = Map::new();
            input.insert("plan".into(), json!(plan));
            let req = PermissionRequest { request_id: id.clone(), tool_name: "ExitPlanMode".into(), tool_use_id: id.clone(), input, description: "Implement this plan?".into(), asked_at: now_secs() };
            crate::held(&self.inner).pending.insert(id, Pending::new(Value::Null, Ask::Plan, req.clone()));
            self.emit(Event::Permission(req));
        }
        if let Some((text, input)) = next {
            let queued = crate::held(&self.inner).queue.len();
            self.emit(Event::Turn { text, queued });
            if let Err(e) = self.start_turn(input) {
                let mut g = crate::held(&self.inner);
                g.state = State::Idle;
                g.error = e.0;
            }
        }
    }

    /// Codex asks something of the person. What the window's cards know
    /// how to draw is a tool call asking leave, so each is put as one:
    /// a command as Claude Code's `Bash`, a question as its
    /// `AskUserQuestion`.
    fn on_request(&self, method: &str, rpc_id: Value, params: &Value) {
        let key = request_key(&rpc_id);
        let item = crate::held(&self.inner).items.get(str_of(params, "itemId")).cloned().unwrap_or(Value::Null);
        let mut input = Map::new();
        let mut question_ids = Vec::new();
        let mut permissions = Value::Null;
        let reason = str_of(params, "reason").to_string();
        let (kind, tool) = match method {
            "item/commandExecution/requestApproval" | "execCommandApproval" => {
                let command = match str_of(params, "command") {
                    "" => str_of(&item, "command"),
                    c => c,
                };
                input.insert("command".into(), json!(plain_command(command)));
                // Leave to reach a host, or to type into a command that
                // is running: said with what it is for.
                let host = params.get("networkApprovalContext").map(|c| str_of(c, "host")).unwrap_or("");
                if !host.is_empty() {
                    input.insert("host".into(), json!(host));
                }
                if str_of(params, "kind") == "writeStdin" {
                    input.insert("stdin".into(), json!(true));
                }
                if !reason.is_empty() {
                    input.insert("description".into(), json!(reason));
                }
                let cwd = str_of(params, "cwd");
                if !cwd.is_empty() && cwd != self.cwd {
                    input.insert("cwd".into(), json!(cwd));
                }
                (Ask::Command, "Bash")
            }
            "item/fileChange/requestApproval" | "applyPatchApproval" => {
                // The request names its item; the item has the changes.
                let changes = item.get("changes").cloned().unwrap_or(Value::Null);
                let paths: Vec<String> = changes.as_array().map(|a| a.iter().map(|c| str_of(c, "path").to_string()).filter(|p| !p.is_empty()).collect()).unwrap_or_default();
                let diff: Vec<String> = changes.as_array().map(|a| a.iter().map(|c| str_of(c, "diff").to_string()).filter(|d| !d.is_empty()).collect()).unwrap_or_default();
                if let Some(first) = paths.first() {
                    input.insert("file_path".into(), json!(first));
                }
                if paths.len() > 1 {
                    input.insert("files".into(), json!(paths));
                }
                if !diff.is_empty() {
                    input.insert("diff".into(), json!(diff.join("\n")));
                }
                if !reason.is_empty() {
                    input.insert("description".into(), json!(reason));
                }
                let root = str_of(params, "grantRoot");
                if !root.is_empty() {
                    input.insert("grant_root".into(), json!(root));
                }
                (Ask::Files, "apply_patch")
            }
            "item/permissions/requestApproval" => {
                permissions = params.get("permissions").cloned().unwrap_or(Value::Null);
                input.insert("permissions".into(), permissions.clone());
                if !reason.is_empty() {
                    input.insert("description".into(), json!(reason));
                }
                (Ask::Permissions, "request_permissions")
            }
            // A secret is typed where it is not kept: in Codex's terminal,
            // never in the composer, whose words stay on the screen.
            "item/tool/requestUserInput" if arr_of(params, "questions").iter().any(|q| q.get("isSecret").and_then(Value::as_bool) == Some(true)) => {
                input.insert("message".into(), json!(arr_of(params, "questions").iter().map(|q| str_of(q, "question")).collect::<Vec<_>>().join("\n")));
                (Ask::Terminal { elicitation: false }, crate::driver::TERMINAL_ASK)
            }
            "item/tool/requestUserInput" => {
                let questions: Vec<Value> = arr_of(params, "questions")
                    .iter()
                    .map(|q| {
                        question_ids.push((str_of(q, "question").to_string(), str_of(q, "id").to_string()));
                        let options: Vec<Value> = arr_of(q, "options").iter().map(|o| json!({"label": str_of(o, "label"), "description": str_of(o, "description")})).collect();
                        json!({"question": str_of(q, "question"), "header": str_of(q, "header"), "options": options, "multiSelect": false})
                    })
                    .collect();
                input.insert("questions".into(), json!(questions));
                (Ask::Question, "AskUserQuestion")
            }
            // An MCP server asks, by Codex: leave to call one of its
            // tools (a form with nothing to fill, which Codex marks), a
            // page to open, or a form.
            "mcpServer/elicitation/request" => {
                let server = str_of(params, "serverName");
                let message = str_of(params, "message");
                let meta = params.get("_meta").unwrap_or(&Value::Null);
                input.insert("server".into(), json!(server));
                if !message.is_empty() {
                    input.insert("message".into(), json!(message));
                }
                let mode = str_of(params, "mode");
                if mode == "form" && str_of(meta, "codex_approval_kind") == "mcp_tool_call" {
                    let call = crate::held(&self.inner).items.values().find(|i| str_of(i, "type") == "mcpToolCall" && str_of(i, "server") == server).cloned().unwrap_or(Value::Null);
                    let tool = match str_of(meta, "tool_title") {
                        "" => str_of(&call, "tool").to_string(),
                        t => t.to_string(),
                    };
                    input.insert("tool".into(), json!(tool));
                    // What it is called with, as Codex names each value.
                    let shown: Vec<String> = arr_of(meta, "tool_params_display").iter().map(|p| format!("{}: {}", match str_of(p, "display_name") { "" => str_of(p, "name"), n => n }, p.get("value").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default())).collect();
                    if !shown.is_empty() {
                        input.insert("arguments".into(), json!(shown.join("\n")));
                    } else if let Some(args) = meta.get("tool_params").or_else(|| call.get("arguments")).filter(|a| !a.is_null()) {
                        input.insert("arguments".into(), json!(serde_json::to_string_pretty(args).unwrap_or_default()));
                    }
                    let about = str_of(meta, "tool_description");
                    if !about.is_empty() {
                        input.insert("description".into(), json!(about));
                    }
                    (Ask::McpTool, crate::driver::MCP_TOOL_ASK)
                } else if mode == "url" {
                    input.insert("url".into(), json!(str_of(params, "url")));
                    (Ask::McpUrl, crate::driver::OPEN_URL_ASK)
                } else if let Some(found) = (mode == "form").then(|| params.get("requestedSchema").and_then(form_fields)).flatten() {
                    let questions: Vec<Value> = found
                        .iter()
                        .map(|f| {
                            let (options, multi): (Vec<Value>, bool) = match &f.kind {
                                FieldKind::Yes => (vec![json!({"label": YES, "description": ""}), json!({"label": NO, "description": ""})], false),
                                FieldKind::Pick { choices, multi } => (choices.iter().map(|(l, _)| json!({"label": l, "description": ""})).collect(), *multi),
                                _ => (Vec::new(), false),
                            };
                            json!({"question": f.question, "header": server, "options": options, "multiSelect": multi})
                        })
                        .collect();
                    input.insert("questions".into(), json!(questions));
                    let req = PermissionRequest { request_id: key.clone(), tool_name: "AskUserQuestion".into(), tool_use_id: String::new(), input, description: message.to_string(), asked_at: now_secs() };
                    let mut pending = Pending::new(rpc_id, Ask::McpForm, req.clone());
                    pending.fields = found;
                    crate::held(&self.inner).pending.insert(key, pending);
                    self.emit(Event::Permission(req));
                    return;
                } else {
                    (Ask::Terminal { elicitation: true }, crate::driver::TERMINAL_ASK)
                }
            }
            // Asked of a host that has what we do not (tools of its own,
            // its sign-in, an attestation): said so, and Codex goes on
            // without. Nothing of these waits on the person.
            "item/tool/call" | "account/chatgptAuthTokens/refresh" | "attestation/generate" => {
                let _ = self.write(&json!({"id": rpc_id, "error": {"code": -32601, "message": format!("Emaki does not answer {method}")}}));
                return;
            }
            // Anything else is a newer Codex asking something new. Its
            // terminal, joined to this server, asks it too: the card
            // sends the person there.
            _ => {
                let message = str_of(params, "message");
                if !message.is_empty() {
                    input.insert("message".into(), json!(message));
                }
                (Ask::Terminal { elicitation: false }, crate::driver::TERMINAL_ASK)
            }
        };
        let description = if kind == Ask::Question { String::new() } else { reason };
        let req = PermissionRequest { request_id: key.clone(), tool_name: tool.into(), tool_use_id: str_of(params, "itemId").into(), input, description, asked_at: now_secs() };
        let mut pending = Pending::new(rpc_id, kind, req.clone());
        pending.question_ids = question_ids;
        pending.permissions = permissions;
        pending.legacy = matches!(method, "execCommandApproval" | "applyPatchApproval");
        crate::held(&self.inner).pending.insert(key, pending);
        self.emit(Event::Permission(req));
    }

    fn start_turn(&self, input: Value) -> Result<(), DriverError> {
        let thread = crate::held(&self.session_id).clone();
        {
            let mut g = crate::held(&self.inner);
            g.state = State::Running;
            g.turn_started = Some(Instant::now());
            g.error.clear();
        }
        self.request("turn/start", json!({"threadId": thread, "input": input}), REQUEST_TIMEOUT).map(|_| ())
    }

    /// The message as Codex takes one: a skill named at its start as the
    /// skill, the words, then each picture.
    fn input_of(&self, text: &str, images: Vec<Value>) -> Value {
        let mut input: Vec<Value> = Vec::new();
        let words = text.trim();
        if let Some(rest) = words.strip_prefix('/') {
            let name = rest.split_whitespace().next().unwrap_or("");
            let path = crate::held(&self.inner).skills.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone());
            if let Some(path) = path {
                input.push(json!({"type": "skill", "name": name, "path": path}));
            }
        }
        if !words.is_empty() {
            input.push(json!({"type": "text", "text": words, "text_elements": []}));
        }
        for img in images {
            // A picture arrives as Claude Code takes one, base64 in a
            // block, or as the path of its file.
            // A file here is not there for Codex on a remote: it goes as
            // its bytes.
            let remote = crate::remote::is_remote(&self.cwd);
            if let Some(block) = img.get("path").and_then(Value::as_str).filter(|_| remote).and_then(|p| crate::driver::image_block(Path::new(p), crate::build::media_type_for(p))) {
                let src = &block["source"];
                input.push(json!({"type": "image", "url": format!("data:{};base64,{}", str_of(src, "media_type"), str_of(src, "data"))}));
            } else if let Some(path) = img.get("path").and_then(Value::as_str) {
                input.push(json!({"type": "localImage", "path": path}));
            } else if let Some(src) = img.get("source") {
                let (media, data) = (str_of(src, "media_type"), str_of(src, "data"));
                if !data.is_empty() {
                    input.push(json!({"type": "image", "url": format!("data:{media};base64,{data}")}));
                }
            }
        }
        Value::Array(input)
    }

    /// Everything the session is set to, sent whole: the collaboration
    /// mode carries a model and an effort that win over the plain ones.
    fn push_settings(&self, profile: Option<&str>) -> Result<(), DriverError> {
        let thread = crate::held(&self.session_id).clone();
        let (plan, model, effort) = {
            let g = crate::held(&self.inner);
            (g.plan, g.model.clone(), g.effort.clone())
        };
        let effort_v = if effort.is_empty() { Value::Null } else { json!(effort) };
        let mut params = Map::new();
        params.insert("threadId".into(), json!(thread));
        if !model.is_empty() {
            params.insert("model".into(), json!(model));
            params.insert("collaborationMode".into(), json!({"mode": if plan { PLAN } else { "default" }, "settings": {"model": model, "reasoning_effort": effort_v, "developer_instructions": null}}));
        }
        if !effort.is_empty() {
            params.insert("effort".into(), json!(effort));
        }
        if let Some(profile) = profile {
            params.insert("permissions".into(), json!(format!(":{profile}")));
            params.insert("approvalPolicy".into(), json!(approval_for(profile)));
        }
        self.request("thread/settings/update", Value::Object(params), REQUEST_TIMEOUT).map(|_| ())
    }

    fn answer(&self, rpc_id: &Value, result: Value) {
        let _ = self.write(&json!({"id": rpc_id, "result": result}));
    }
}

/// A request's id as the key the window keeps it under. Codex numbers
/// them, and may one day name them.
/// Where a child started now listens: a name of its own under the run
/// folder. Codex puts the socket somewhere short and leaves a link here
/// when this is too long for one.
fn socket_path() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = crate::paths::run_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("codex-{}-{}.sock", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

/// Join the socket a child was asked to listen on, once it is there: the
/// stream, upgraded, and where the socket is.
#[cfg(unix)]
fn join_socket(asked: &Path, child: &mut Child) -> Result<(std::os::unix::net::UnixStream, PathBuf), DriverError> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(DriverError(format!("codex ended as it started ({status})")));
        }
        if asked.symlink_metadata().is_ok() {
            let at = std::fs::read_link(asked).unwrap_or_else(|_| asked.to_path_buf());
            if let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&at) {
                ws::upgrade(&mut stream).map_err(|e| DriverError(format!("codex's socket did not answer: {e}")))?;
                return Ok((stream, at));
            }
        }
        if Instant::now() > deadline {
            return Err(DriverError("codex's socket did not come up".into()));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Ask a child to end, as a terminal's close would.
fn end_child(child: &mut Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    #[cfg(not(unix))]
    let _ = child.kill();
}

/// A limit as the app server reports it (camel case, v2): its id,
/// which model it is for, and its windows, the shorter first.
fn bucket_of(v: &Value, at: f64) -> Option<UsageBucket> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let windows: Vec<UsageWindow> = ["primary", "secondary"]
        .iter()
        .filter_map(|k| v.get(*k).filter(|w| !w.is_null()))
        .filter_map(|w| {
            let used = w.get("usedPercent").and_then(Value::as_f64)?;
            // 0.162 writes `windowDurationMins`; the protocol's source says `windowMinutes`.
            let minutes = ["windowDurationMins", "windowMinutes"].iter().find_map(|k| w.get(*k).and_then(Value::as_u64)).unwrap_or(0);
            Some(UsageWindow { minutes, used: used / 100.0, resets_at: w.get("resetsAt").and_then(Value::as_f64).unwrap_or(0.0) })
        })
        .collect();
    if windows.is_empty() {
        return None;
    }
    let id = Some(text("limitId")).filter(|i| !i.is_empty()).unwrap_or_else(|| crate::model::SHARED_LIMIT.to_string());
    Some(UsageBucket { id, name: text("limitName"), alias_of: text("normalModelSlug"), windows, at })
}

fn request_key(id: &Value) -> String {
    match id {
        Value::String(s) => format!("codex-{s}"),
        other => format!("codex-{other}"),
    }
}

impl Drive for CodexDriver {
    fn agent(&self) -> AgentId {
        AgentId::Codex
    }

    fn session_id(&self) -> String {
        crate::held(&self.session_id).clone()
    }

    fn cwd(&self) -> String {
        self.cwd.clone()
    }

    fn state(&self) -> State {
        crate::held(&self.inner).state
    }

    fn alive(&self) -> bool {
        !crate::held(&self.inner).exited
    }

    fn caps(&self) -> Caps {
        crate::held(&self.inner).caps.clone()
    }

    fn mode(&self) -> String {
        crate::held(&self.inner).mode()
    }

    fn model(&self) -> String {
        crate::held(&self.inner).model.clone()
    }

    fn effort(&self) -> String {
        crate::held(&self.inner).effort.clone()
    }

    fn error(&self) -> String {
        crate::held(&self.inner).error.clone()
    }

    fn idle_for(&self) -> Duration {
        let g = crate::held(&self.inner);
        // One waiting on the person is not idle, however long they take.
        if g.state == State::Idle && g.pending.is_empty() {
            g.idle_since.elapsed()
        } else {
            Duration::ZERO
        }
    }

    fn turn_elapsed(&self) -> Option<Duration> {
        crate::held(&self.inner).turn_started.map(|t| t.elapsed())
    }

    fn queued(&self) -> Vec<String> {
        crate::held(&self.inner).queue.iter().map(|(text, _)| text.clone()).collect()
    }

    fn drop_queued(&self, index: usize) -> bool {
        crate::held(&self.inner).queue.remove(index).is_some()
    }

    fn pending_permissions(&self) -> Vec<PermissionRequest> {
        let mut out: Vec<PermissionRequest> = crate::held(&self.inner).pending.values().map(|p| p.req.clone()).collect();
        out.sort_by(|a, b| a.asked_at.partial_cmp(&b.asked_at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    fn attach(&self) -> Option<Vec<String>> {
        let socket = self.socket.as_ref()?;
        let id = crate::held(&self.session_id).clone();
        if id.is_empty() || !self.alive() {
            return None;
        }
        Some(vec![codex_binary()?.to_string_lossy().into_owned(), "resume".into(), id, "--remote".into(), format!("unix://{}", socket.display())])
    }

    fn stop(&self) {
        {
            let mut g = crate::held(&self.inner);
            if g.exited {
                return;
            }
            g.exited = true;
            g.state = State::Exited;
        }
        // Closing its stdin is how the app server is told to go; it
        // finishes writing the rollout first. One on a socket goes on
        // listening with nobody joined, so it is asked to end.
        crate::held(&self.wire).take();
        self.forget_socket();
        if let Some(mut child) = crate::held(&self.child).take() {
            if self.socket.is_some() {
                end_child(&mut child);
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
    }

    fn send(&self, text: &str, images: Vec<Value>) -> Result<bool, DriverError> {
        if !self.alive() {
            return Err(DriverError("codex is not running".into()));
        }
        // The one command the driver runs itself.
        if text.trim() == "/compact" && images.is_empty() {
            let thread = self.session_id();
            if self.state() == State::Running {
                return Err(DriverError("wait for the turn to end before compacting".into()));
            }
            crate::held(&self.inner).state = State::Running;
            return self.request("thread/compact/start", json!({"threadId": thread}), REQUEST_TIMEOUT).map(|_| false).inspect_err(|_| crate::held(&self.inner).state = State::Idle);
        }
        let input = self.input_of(text, images);
        {
            let mut g = crate::held(&self.inner);
            if g.state == State::Running || g.pending.values().any(|p| p.kind == Ask::Plan) {
                // A new message while a plan waits is the answer "not
                // this plan": the question goes, the message is sent.
                let plans: Vec<String> = g.pending.iter().filter(|(_, p)| p.kind == Ask::Plan).map(|(k, _)| k.clone()).collect();
                if g.state != State::Running && !plans.is_empty() {
                    for k in &plans {
                        g.pending.remove(k);
                    }
                    drop(g);
                    for k in plans {
                        self.emit(Event::PermissionSettled(k));
                    }
                } else {
                    g.queue.push_back((text.to_string(), input));
                    return Ok(true);
                }
            }
        }
        self.start_turn(input).inspect_err(|_| crate::held(&self.inner).state = State::Idle)?;
        Ok(false)
    }

    fn interrupt(&self) -> Result<(), DriverError> {
        let (thread, turn) = (self.session_id(), crate::held(&self.inner).turn_id.clone());
        if turn.is_empty() {
            return Ok(());
        }
        // What waited behind the turn goes with it: the window, which
        // asked for it first (`Drive::queued`), hands it back to the
        // composer, as Claude Code's own terminal does on Escape.
        crate::held(&self.inner).queue.clear();
        self.request("turn/interrupt", json!({"threadId": thread, "turnId": turn}), REQUEST_TIMEOUT).map(|_| ())
    }

    fn set_mode(&self, mode: &str) -> Result<String, DriverError> {
        let before = {
            let g = crate::held(&self.inner);
            (g.plan, g.profile.clone())
        };
        let profile = {
            let mut g = crate::held(&self.inner);
            if mode == PLAN {
                g.plan = true;
                None
            } else {
                g.plan = false;
                g.profile = mode.to_string();
                Some(mode.to_string())
            }
        };
        if let Err(e) = self.push_settings(profile.as_deref()) {
            let mut g = crate::held(&self.inner);
            (g.plan, g.profile) = before;
            return Err(e);
        }
        let now = self.mode();
        crate::held(&self.inner).caps.mode = now.clone();
        Ok(now)
    }

    fn set_model(&self, model: &str) -> Result<(), DriverError> {
        let before = {
            let mut g = crate::held(&self.inner);
            let before = (g.model.clone(), g.effort.clone());
            g.model = model.to_string();
            // A level the new model does not take becomes the nearest
            // thing to it: the model's own list's last when the old one
            // was beyond it, else left for Codex to choose.
            let efforts: Vec<String> = g.caps.options.efforts_for(model).iter().map(|e| e.key.clone()).collect();
            if !efforts.is_empty() && !efforts.contains(&g.effort) {
                g.effort = if efforts.iter().any(|e| e == "medium") { "medium".into() } else { efforts[0].clone() };
            }
            before
        };
        if let Err(e) = self.push_settings(None) {
            let mut g = crate::held(&self.inner);
            (g.model, g.effort) = before;
            return Err(e);
        }
        let mut g = crate::held(&self.inner);
        g.caps.model = g.model.clone();
        g.caps.effort = g.effort.clone();
        Ok(())
    }

    fn set_effort(&self, effort: &str) -> Result<bool, DriverError> {
        let before = std::mem::replace(&mut crate::held(&self.inner).effort, effort.to_string());
        if let Err(e) = self.push_settings(None) {
            crate::held(&self.inner).effort = before;
            return Err(e);
        }
        crate::held(&self.inner).caps.effort = effort.to_string();
        Ok(false)
    }

    fn answer_permission(&self, request_id: &str, allow: bool, _message: &str) {
        let Some(p) = crate::held(&self.inner).pending.remove(request_id) else { return };
        match p.kind {
            // The old wire's words for the same two answers.
            Ask::Command | Ask::Files if p.legacy => self.answer(&p.rpc_id, json!({"decision": if allow { json!("approved") } else { json!({"denied": {"rejection": "declined in Emaki"}}) }})),
            Ask::Command | Ask::Files => self.answer(&p.rpc_id, json!({"decision": if allow { "accept" } else { "decline" }})),
            Ask::McpTool | Ask::McpUrl => self.answer(&p.rpc_id, json!({"action": if allow { "accept" } else { "decline" }, "content": null, "_meta": null})),
            // A form's answer goes through `answer_question`.
            Ask::McpForm => self.answer(&p.rpc_id, json!({"action": "decline", "content": null, "_meta": null})),
            // Answered in the terminal, which settles it for us too
            // (`serverRequest/resolved`); passed by here, declined.
            Ask::Terminal { elicitation: true } => self.answer(&p.rpc_id, json!({"action": "decline", "content": null, "_meta": null})),
            Ask::Terminal { elicitation: false } => {
                let _ = self.write(&json!({"id": p.rpc_id, "error": {"code": -32601, "message": "declined in Emaki"}}));
            }
            Ask::Permissions => self.answer(&p.rpc_id, json!({"permissions": if allow { p.permissions.clone() } else { json!({}) }, "scope": "turn"})),
            // No answer but the declined one: a question's answer goes
            // through `answer_question`.
            Ask::Question => self.answer(&p.rpc_id, json!({"answers": {}})),
            Ask::Plan => {
                if allow {
                    // Out of plan, back on the profile the session had,
                    // and told to go, as Codex's terminal does it.
                    let profile = crate::held(&self.inner).profile.clone();
                    let left = if profile.is_empty() { self.set_mode("workspace") } else { self.set_mode(&profile) };
                    match left {
                        Ok(now) => {
                            self.emit(Event::Mode(now));
                            let input = self.input_of(IMPLEMENT, Vec::new());
                            self.emit(Event::Turn { text: IMPLEMENT.into(), queued: 0 });
                            if let Err(e) = self.start_turn(input) {
                                let mut g = crate::held(&self.inner);
                                g.state = State::Idle;
                                g.error = e.0;
                            }
                        }
                        Err(e) => crate::held(&self.inner).error = e.0,
                    }
                }
            }
        }
        self.emit(Event::PermissionSettled(request_id.to_string()));
    }

    fn answer_question(&self, request_id: &str, answers: Map<String, Value>) {
        let Some(p) = crate::held(&self.inner).pending.remove(request_id) else { return };
        if p.kind == Ask::McpForm {
            let reply = match form_content(&p.fields, &answers) {
                Some(content) => json!({"action": "accept", "content": content, "_meta": null}),
                None => json!({"action": "decline", "content": null, "_meta": null}),
            };
            self.answer(&p.rpc_id, reply);
            self.emit(Event::PermissionSettled(request_id.to_string()));
            return;
        }
        let mut out = Map::new();
        for (question, id) in &p.question_ids {
            let said: Vec<String> = match answers.get(question) {
                Some(Value::String(s)) => vec![s.clone()],
                Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                _ => Vec::new(),
            };
            if !said.is_empty() {
                out.insert(id.clone(), json!({"answers": said}));
            }
        }
        self.answer(&p.rpc_id, json!({"answers": out}));
        self.emit(Event::PermissionSettled(request_id.to_string()));
    }
}

impl Drop for CodexDriver {
    fn drop(&mut self) {
        Drive::stop(self);
    }
}

/// What a Codex session in `cwd` can be set to and which commands it
/// takes, asked of a child started for the question and let go after.
/// No model is called and no session is made.
pub fn catalog(cwd: &str) -> Result<Catalog, DriverError> {
    let (tx, _rx) = mpsc::channel();
    let dir = if crate::remote::is_remote(cwd) || Path::new(cwd).is_dir() { cwd } else { "" };
    let driver = CodexDriver::spawn(dir, tx, false)?;
    let got = driver.handshake().map(|_| {
        driver.learn(crate::remote::path_of(dir));
        let caps = driver.caps();
        Catalog { commands: caps.commands, options: caps.options }
    });
    Drive::stop(&*driver);
    got
}

/// Ask Codex to do one thing to a saved session (`thread/archive`,
/// `thread/unarchive`, `thread/delete`), of a child started for it and
/// let go after: Codex moves its own files and keeps its own records of
/// them. No model is called.
pub fn thread_call(method: &str, thread_id: &str) -> Result<(), DriverError> {
    let (tx, _rx) = mpsc::channel();
    let driver = CodexDriver::spawn("", tx, false)?;
    let got = driver.handshake().and_then(|_| driver.request(method, json!({"threadId": thread_id}), REQUEST_TIMEOUT)).map(|_| ());
    Drive::stop(&*driver);
    got
}

#[cfg(test)]
mod tests {
    // The form an MCP server sent through Codex 0.162.1, as it came.
    fn probe_form() -> Value {
        json!({"type": "object", "properties": {
            "color": {"type": "string", "title": "Favorite color", "enum": ["red", "green", "blue"], "enumNames": ["Red", "Green", "Blue"]},
            "count": {"type": "integer", "title": "How many", "minimum": 1, "maximum": 5, "default": 2},
            "name": {"type": "string", "title": "Your name", "description": "What to call you", "minLength": 1},
            "proceed": {"type": "boolean", "title": "Proceed?", "default": true}
        }, "required": ["name", "color"]})
    }

    #[test]
    fn an_mcp_form_is_answered_as_its_schema_takes_it() {
        let fields = super::form_fields(&probe_form()).expect("one field to type, the rest choices");
        let q = |key: &str| fields.iter().find(|f| f.key == key).unwrap().question.clone();
        assert_eq!(q("name"), "Your name: What to call you");
        let mut answers = Map::new();
        answers.insert(q("color"), json!("Green"));
        answers.insert(q("name"), json!("Ada"));
        answers.insert(q("proceed"), json!("No"));
        // The count is not answered: it takes its default.
        assert_eq!(super::form_content(&fields, &answers).unwrap(), json!({"color": "green", "name": "Ada", "proceed": false, "count": 2}));
        answers.insert(q("count"), json!("4"));
        assert_eq!(super::form_content(&fields, &answers).unwrap()["count"], json!(4));
        // Two fields to type are more than the composer answers.
        let two = json!({"type": "object", "properties": {"a": {"type": "string"}, "b": {"type": "number"}}});
        assert!(super::form_fields(&two).is_none());
        assert!(super::form_fields(&json!({"type": "object", "properties": {}})).is_none());
    }

    use super::*;

    #[test]
    fn the_lists_codex_hands_out_become_the_choices() {
        let models = json!({"data": [
            {"id": "gpt-x", "model": "gpt-x", "displayName": "GPT-X", "description": "Fast.", "hidden": false, "isDefault": true,
             "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": "Quick"}, {"reasoningEffort": "high", "description": "Deep"}], "defaultReasoningEffort": "low"},
            {"id": "gpt-hidden", "model": "gpt-hidden", "displayName": "Hidden", "description": "", "hidden": true, "supportedReasoningEfforts": []}
        ]});
        let profiles = json!({"data": [{"id": ":read-only", "description": null, "allowed": true}, {"id": ":workspace", "description": null, "allowed": true}, {"id": ":danger-full-access", "description": null, "allowed": false}, {"id": "mine", "description": "My own", "allowed": true}]});
        let collab = json!({"data": [{"name": "Plan", "mode": "plan"}, {"name": "Default", "mode": "default"}]});
        let o = options_from(&models, &profiles, &collab, false);
        let new = options_from(&models, &profiles, &collab, true);
        assert_eq!(new.mode("workspace").unwrap().label, "Approve for Me");
        assert_eq!(crate::driver::mode_words(ASK).0, new.mode(ASK).unwrap().label);
        let asks: Vec<String> = new.modes.into_iter().map(|m| m.key).collect();
        let own = |config: Value| own_mode(&config, true);
        assert_eq!(own(json!({"approvals_reviewer": null, "sandbox_mode": null})), "");
        assert_eq!(own(json!({"approval_policy": "untrusted"})), "workspace");
        assert_eq!(own(json!({"approvals_reviewer": "user"})), ASK);
        assert_eq!(own(json!({"sandbox_mode": "read-only", "approvals_reviewer": "user"})), "read-only");
        assert_eq!(own(json!({"default_permissions": ":danger-full-access"})), "danger-full-access");
        assert_eq!(asks, ["read-only", "workspace", "ask", "mine", "plan"]);
        let keys: Vec<&str> = o.modes.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["read-only", "workspace", "mine", "plan"]);
        assert_eq!(o.mode("workspace").unwrap().label, "Default");
        assert_eq!(o.mode("mine").unwrap().detail, "My own");
        assert_eq!(o.models.len(), 1);
        assert_eq!(o.models[0].label, "GPT-X");
        assert_eq!(o.efforts_for("gpt-x").iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["low", "high"]);
    }

    #[test]
    fn a_command_is_shown_without_the_shell_it_ran_in() {
        assert_eq!(plain_command("/bin/zsh -lc 'echo hello > a.txt'"), "echo hello > a.txt");
        assert_eq!(plain_command("/bin/zsh -lc \"pwd && rg --files -g 'A.md'\""), "pwd && rg --files -g 'A.md'");
        assert_eq!(plain_command("/bin/zsh -lc 'echo '\\''hi'\\'''"), "echo 'hi'");
        assert_eq!(plain_command("ls -la"), "ls -la");
    }

    #[test]
    fn a_model_the_list_does_not_name_reads_as_the_list_writes_them() {
        assert_eq!(crate::driver::model_label("gpt-5.5"), "GPT-5.5");
        assert_eq!(crate::driver::model_label("gpt-5.6-terra"), "GPT-5.6-Terra");
    }

    #[test]
    fn a_failure_is_said_in_its_own_sentence() {
        let wrapped = r#"{"type":"error","status":400,"error":{"type":"invalid_request_error","message":"The 'gpt-5' model is not supported."}}"#;
        assert_eq!(error_words(wrapped), "The 'gpt-5' model is not supported.");
        assert_eq!(error_words("plain words"), "plain words");
    }

    /// A limit as 0.162's app server answers `account/rateLimits/read`:
    /// camel case, the window's length under `windowDurationMins`.
    #[test]
    fn a_bucket_is_read_off_the_app_servers_answer() {
        let v: Value = serde_json::from_str(r#"{"limitId":"codex_bengalfox","limitName":"gpt-5.2-codex-sonic","normalModelSlug":null,"primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1795912912},"secondary":{"usedPercent":6,"windowDurationMins":10080,"resetsAt":1796000000}}"#).unwrap();
        let b = bucket_of(&v, 1.0).unwrap();
        assert_eq!((b.id.as_str(), b.name.as_str(), b.windows.len()), ("codex_bengalfox", "gpt-5.2-codex-sonic", 2));
        assert_eq!((b.windows[0].minutes, b.windows[0].used, b.windows[1].minutes), (300, 0.12, 10080));
        let shared: Value = serde_json::from_str(r#"{"limitId":"codex","limitName":null,"primary":{"usedPercent":0,"windowDurationMins":43200,"resetsAt":1},"secondary":null}"#).unwrap();
        assert_eq!(bucket_of(&shared, 1.0).unwrap().id, crate::model::SHARED_LIMIT);
        assert!(bucket_of(&serde_json::json!({"limitId":"x"}), 1.0).is_none());
    }
}
