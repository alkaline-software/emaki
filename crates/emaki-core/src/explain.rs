//! Plain-English explanations of opaque tool calls.
//!
//! A `python3 - <<'EOF'` heredoc or a piped shell chain is not something a
//! person can evaluate at a glance. This turns it into one or two sentences
//! next to the call, ideally while you are still deciding whether to approve
//! it. Three rules keep it cheap and safe:
//!
//! * **Cheap calls never cost anything.** A `Read` explains itself from its
//!   own arguments; only genuinely opaque calls reach a model.
//! * **Answers are cached by content.** Approving `git status` once explains
//!   it forever, across sessions and projects.
//! * **Nothing ever blocks.** The model runs on a thread and its answer is
//!   handed back through a callback whenever it lands.
//!
//! The model is asked through the agent's own program, so it runs on the
//! person's own subscription with no key and no HTTP client of ours. The
//! program is the studio's copilot's to run (`crates/copilot`, its
//! `README.md`): kept for a few minutes between questions, each question
//! with nothing of the one before it, no settings, no MCP servers, no tools
//! and no session kept. It runs with `cwd` under
//! `~/.alkaline/emaki/run/explain`, so the index recognizes and drops what
//! a release that keeps a transcript all the same would write
//! (`paths::is_explainer_cwd`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Map, Value};

use crate::build::tool_subject;
use crate::config::Explain;
use crate::driver;
use crate::model::{Item, Round, Session};
use crate::paths;

pub const SYSTEM_PROMPT: &str = "You explain one action an AI coding agent wants to take. Your reader is \
deciding whether to allow it and may not be a programmer. Reply with one \
short plain sentence, two at most, under 30 words, and nothing else: no \
preamble, no markdown, no code, no quotes. Use everyday words; name a file \
only when the reader needs it. Say what the action does and, when it \
matters, what it changes: files written or deleted, anything sent over the \
network, anything installed, anything hard to undo. If it only reads or \
looks, say so. Describe only what is shown. Do not mention that the text \
is cut off, do not guess at the wider intent, and do not judge whether to \
allow it.";

/// Shapes that are opaque regardless of length: the argument text alone does
/// not tell you what will happen.
pub const OPAQUE_MARKERS: &[&str] = &[
    "<<", "-c '", "-c \"", "-e '", "-e \"", "eval ", "base64", "| sh", "|sh", "| bash", "|bash", "rm -rf", "sudo ", "curl ", "wget ", "chmod ", "> /", "dd ", "mkfs", ":(){", "xargs ",
];

/// If the CLI answers with one of these, it is reporting its own failure
/// rather than explaining anything. Rendering it as an explanation would be
/// worse than rendering nothing.
const ERROR_HINTS: &[&str] = &["please run /login", "not logged in", "invalid api key", "credit balance is too low", "usage limit reached", "authentication_error", "command not found"];

const CANNED: &[(&str, &str)] = &[
    ("Read", "Reads {subject} without changing it."),
    ("NotebookRead", "Reads the notebook {subject} without changing it."),
    ("Glob", "Lists files matching {subject}. Read-only."),
    ("Grep", "Searches file contents for {subject}. Read-only."),
    ("TodoWrite", "Updates the agent's own task list. Touches nothing on disk."),
    ("TaskCreate", "Adds a task to the agent's task list."),
    ("TaskUpdate", "Updates a task in the agent's task list."),
    ("TaskList", "Reads the agent's task list."),
    ("TaskGet", "Reads one task from the agent's task list."),
    ("WebSearch", "Runs a web search for {subject}."),
    ("WebFetch", "Fetches {subject} and reads the page. Sends a request to that site."),
    ("Write", "Writes {subject}, replacing anything already there."),
    ("Edit", "Edits {subject} in place."),
    ("NotebookEdit", "Edits the notebook {subject} in place."),
    ("Agent", "Hands work to a subagent: {subject}."),
    ("Task", "Hands work to a subagent: {subject}."),
    ("Skill", "Loads the {subject} skill's instructions."),
    ("AskUserQuestion", "Asks you a question and waits for your answer."),
    ("ExitPlanMode", "Presents a plan for your approval and leaves plan mode."),
];

/// The cache is bounded: past this many entries the oldest go.
const CACHE_MAX: usize = 4000;
const CACHE_KEEP: usize = 3000;

/// Where the answers live. Insertion order is kept (serde_json preserves it),
/// which makes "oldest first" the trim order.
pub fn cache_file() -> PathBuf {
    paths::cache_dir().join("explanations.json")
}

/// Where explainer children run: a scratch directory inside our own root,
/// so the indexer recognizes the path and drops the child's transcripts,
/// and `prune_transcripts` knows exactly which directory to sweep.
pub fn workdir() -> PathBuf {
    let path = paths::run_dir().join("explain");
    let _ = std::fs::create_dir_all(&path);
    path
}

/// A free one-liner built from the call's own arguments, or "".
pub fn canned(tool_name: &str, input: &Map<String, Value>, cwd: &str) -> String {
    let Some((_, template)) = CANNED.iter().find(|(n, _)| *n == tool_name) else {
        if tool_name.starts_with("mcp__") {
            return format!("Calls the {tool_name} MCP tool.");
        }
        return String::new();
    };
    let subject = tool_subject(tool_name, input, cwd);
    if template.contains("{subject}") && subject.is_empty() {
        return String::new();
    }
    template.replace("{subject}", &if subject.is_empty() { String::new() } else { format!("`{subject}`") })
}

/// Whether this call is opaque enough to be worth a model.
pub fn needs_model(cfg: &Explain, tool_name: &str, input: &Map<String, Value>) -> bool {
    if !cfg.active() {
        return false;
    }
    if cfg.canned_tools.iter().any(|t| t == tool_name) {
        return false;
    }
    let subject = subject_text(tool_name, input);
    if OPAQUE_MARKERS.iter().any(|m| subject.contains(m)) {
        return true;
    }
    subject.chars().count() >= cfg.min_chars
}

fn subject_text(tool_name: &str, input: &Map<String, Value>) -> String {
    if tool_name == "Bash" {
        return input.get("command").and_then(Value::as_str).unwrap_or("").to_string();
    }
    canonical(&Value::Object(input.clone()))
}

/// JSON with object keys sorted, so the same arguments hash the same
/// whatever order the transcript wrote them in.
fn canonical(v: &Value) -> String {
    fn sort(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                let mut out = Map::new();
                for k in keys {
                    out.insert(k.clone(), sort(&m[k]));
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(sort).collect()),
            other => other.clone(),
        }
    }
    serde_json::to_string(&sort(v)).unwrap_or_default()
}

/// The content address of a call: its name and its arguments, nothing else.
pub fn key_for(tool_name: &str, input: &Map<String, Value>) -> String {
    let blob = format!("{tool_name}\0{}", canonical(&Value::Object(input.clone())));
    sha1_smol::Sha1::from(blob.as_bytes()).digest().to_string()
}

/// What the model is told of a call: its tool and its arguments, cut to
/// what is worth reading.
pub fn user_message(tool_name: &str, input: &Map<String, Value>) -> String {
    if tool_name == "Bash" {
        let command = input.get("command").and_then(Value::as_str).unwrap_or("");
        return format!("Tool: Bash\n\nCommand:\n{}", truncate(command, 4000));
    }
    let blob = serde_json::to_string_pretty(&Value::Object(input.clone())).unwrap_or_default();
    format!("Tool: {tool_name}\n\nArguments:\n{}", truncate(&blob, 4000))
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push_str("\n… (truncated)");
    out
}

/// Normalize the model's reply, or "" if it is not an explanation.
pub fn clean(text: &str) -> String {
    let mut out = text.trim().to_string();
    if out.is_empty() {
        return String::new();
    }
    let lowered = out.to_lowercase();
    if ERROR_HINTS.iter().any(|h| lowered.contains(h)) {
        return String::new();
    }
    if out.starts_with("```") {
        out = out.lines().filter(|l| !l.trim().starts_with("```")).collect::<Vec<_>>().join("\n").trim().to_string();
    }
    let chars: Vec<char> = out.chars().collect();
    if chars.len() >= 2 && chars[0] == chars[chars.len() - 1] && (chars[0] == '"' || chars[0] == '\'') {
        out = chars[1..chars.len() - 1].iter().collect::<String>().trim().to_string();
    }
    let joined = out.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(600).collect()
}

/// Delete transcripts left behind by explainer children older than
/// `max_age`. Until each was asked of a process that keeps none, Claude
/// Code wrote a transcript for every explanation; invisible in the window,
/// but they would stay in `~/.claude/projects` forever. Answers how many went.
pub fn prune_transcripts(max_age: Duration) -> usize {
    let Some(folder) = crate::archive::claude_project_dir(&workdir().to_string_lossy()).filter(|f| f.is_dir()) else { return 0 };
    let cutoff = SystemTime::now().checked_sub(max_age).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut removed = 0;
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let old = entry.metadata().and_then(|m| m.modified()).map(|m| m < cutoff).unwrap_or(false);
            if old && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    if std::fs::read_dir(&folder).map(|mut d| d.next().is_none()).unwrap_or(false) {
        let _ = std::fs::remove_dir(&folder);
    }
    removed
}

/// Whose small model does the window's own asking: the explanations and
/// the outline's labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Helper {
    Claude,
    Codex,
}

/// Whether a session of `agent`'s can be explained at all: by its own
/// agent, which the Antigravity CLI is not yet. Cheap, for the button
/// on each call; whether the agent is installed is `helper`'s to say.
pub fn explains(agent: crate::model::AgentId) -> bool {
    match agent {
        crate::model::AgentId::ClaudeCode | crate::model::AgentId::Codex => true,
        crate::model::AgentId::Antigravity | crate::model::AgentId::Pi(_) => false,
    }
}

/// A session's own agent, when it is installed here: Claude Code's
/// Haiku for a Claude Code session, Codex's light model for a Codex
/// one. Never the other's: someone who works in one agent is not
/// billed, or shown a sign-in, by the one they did not choose, and
/// nobody answers when the session's own is not here. The Antigravity
/// CLI is asked nothing yet: its sessions have no helper.
pub fn helper(agent: crate::model::AgentId) -> Option<Helper> {
    match agent {
        crate::model::AgentId::Codex => crate::codex::codex_binary().map(|_| Helper::Codex),
        crate::model::AgentId::ClaudeCode => driver::claude_binary().map(|_| Helper::Claude),
        crate::model::AgentId::Antigravity | crate::model::AgentId::Pi(_) => None,
    }
}

/// The model `agent`'s helper calls run on: the one chosen in Settings
/// while the agent's own list, as it last gave it (`cache/options.json`),
/// still has it, else the agent's fast one (`fast_model`). A model the
/// agent no longer offers, retired or not on the person's plan, is never
/// asked for. None leaves the choice to the agent.
pub fn helper_model(cfg: &Explain, agent: crate::model::AgentId) -> Option<String> {
    let options = crate::options::Options::cached(agent);
    let chosen = cfg.chosen(agent);
    if !chosen.is_empty() && (options.models.is_empty() || options.model(chosen).is_some()) {
        return Some(chosen.to_string());
    }
    fast_model(agent, &options)
}

/// An agent's fast model, by its own list. Claude Code's is `FAST_CLAUDE`
/// while the list has it, else the first the list calls fast.
/// Codex's is the first its list calls fast, since its names change with
/// every release; with no list yet, none, which is Codex's default.
pub fn fast_model(agent: crate::model::AgentId, options: &crate::options::Options) -> Option<String> {
    match studio_agent(agent) {
        Some(theirs) => copilot::fast_model(theirs, options.models.iter().map(|m| (m.key.as_str(), m.resolved.as_str(), m.detail.as_str()))),
        None => light_of(options.models.iter().map(|m| (m.key.as_str(), m.detail.as_str()))),
    }
}

pub use copilot::light_of;

/// An agent as the studio's copilot knows it, for those it can ask.
pub fn studio_agent(agent: crate::model::AgentId) -> Option<copilot::Agent> {
    match agent {
        crate::model::AgentId::ClaudeCode => Some(copilot::Agent::Claude),
        crate::model::AgentId::Codex => Some(copilot::Agent::Codex),
        crate::model::AgentId::Antigravity => Some(copilot::Agent::Antigravity),
        crate::model::AgentId::Pi(_) => None,
    }
}

/// And one of the copilot's as the window knows it.
pub fn window_agent(agent: copilot::Agent) -> crate::model::AgentId {
    match agent {
        copilot::Agent::Claude => crate::model::AgentId::ClaudeCode,
        copilot::Agent::Codex => crate::model::AgentId::Codex,
        copilot::Agent::Antigravity => crate::model::AgentId::Antigravity,
    }
}

/// The program an agent is asked through: where the window has it, or the
/// one a probe names in its place (`STUDIO_CLAUDE`, `STUDIO_CODEX`,
/// `STUDIO_ANTIGRAVITY`; `docs/probing.md`).
fn program_of(agent: copilot::Agent) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(format!("STUDIO_{}", agent.key().to_uppercase())).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    match agent {
        copilot::Agent::Claude => driver::claude_binary(),
        copilot::Agent::Codex => crate::codex::codex_binary(),
        copilot::Agent::Antigravity => crate::antigravity::agy_binary(),
    }
}

/// The agents' processes the window's own asking goes through, one set for
/// the explanations, the outline and what comes next in a file.
pub fn pool() -> &'static Arc<copilot::Pool> {
    static POOL: std::sync::OnceLock<Arc<copilot::Pool>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        copilot::Pool::new(copilot::House {
            name: "emaki",
            version: env!("CARGO_PKG_VERSION"),
            program: Box::new(program_of),
            // Started from inside a session of the Antigravity CLI's, a child
            // would be handed that session's id and token.
            env: Box::new(|| driver::child_env().into_iter().filter(|(k, _)| !k.starts_with("ANTIGRAVITY_")).chain([("EMAKI_DISABLE".to_string(), "1".to_string())]).collect()),
            folder: workdir(),
        })
    })
}

/// The command line that asks a Codex too old for the copilot's wire: a
/// run of its own, of which nothing is kept (`--ephemeral`), with the
/// person's config and rules left out and a sandbox that reads only. The
/// answer is written to `out`.
pub fn codex_argv(system: &str, words: &str, model: Option<&str>, out: &std::path::Path) -> Vec<String> {
    let mut cmd: Vec<String> = ["exec", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "--sandbox", "read-only", "--color", "never", "-c", "model_reasoning_effort=\"low\""].iter().map(|s| s.to_string()).collect();
    if let Some(model) = model {
        cmd.push("--model".into());
        cmd.push(model.into());
    }
    cmd.push("--output-last-message".into());
    cmd.push(out.to_string_lossy().to_string());
    cmd.push(format!("{system}\n\nRun no command and read no file: answer from the words below alone.\n\n{words}"));
    cmd
}

fn run_codex(question: &copilot::Ask, timeout: Duration) -> Option<String> {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let codex = crate::codex::codex_binary()?;
    let out = workdir().join(format!("codex-{}-{}.txt", std::process::id(), SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut cmd = crate::process::command(codex);
    cmd.args(codex_argv(&question.system, &question.words, question.model.as_deref(), &out)).current_dir(workdir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.env_clear();
    cmd.envs(driver::child_env());
    cmd.env("EMAKI_DISABLE", "1");
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + timeout;
    let done = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let said = std::fs::read_to_string(&out).ok();
    let _ = std::fs::remove_file(&out);
    said.filter(|_| done)
}

/// What the small model of a session's own agent (`helper`) says to one
/// question, or nothing when it failed or took longer than `timeout`.
/// `think` lets it think first. Codex gets a minute at the least: its
/// first answer after a start is slow. Blocking.
pub fn ask_helper(cfg: &Explain, agent: crate::model::AgentId, system: &str, words: String, think: bool, timeout: Duration) -> Option<String> {
    let (whose, timeout) = match helper(agent)? {
        Helper::Claude => (copilot::Agent::Claude, timeout),
        Helper::Codex => (copilot::Agent::Codex, timeout.max(Duration::from_secs(60))),
    };
    let question = copilot::Ask { agent: whose, model: helper_model(cfg, agent), system: system.to_string(), words, think };
    match pool().ask(&question, &copilot::Stop::default(), timeout, &mut |_| true) {
        Ok(answer) => Some(answer.words),
        Err(copilot::Failure::Old) if whose == copilot::Agent::Codex => run_codex(&question, timeout),
        Err(_) => None,
    }
}

/// Whether what a child printed is Claude Code refusing to run, not an answer.
pub fn is_refusal(text: &str) -> bool {
    let lowered = text.to_lowercase();
    ERROR_HINTS.iter().any(|h| lowered.contains(h))
}

/// Locate a tool call anywhere in a session, subagents included.
pub fn find_call<'a>(rounds: &'a [Arc<Round>], call_id: &str) -> Option<&'a crate::model::ToolCall> {
    for rnd in rounds {
        for item in &rnd.items {
            if let Item::Tool(call) = item {
                if call.id == call_id {
                    return Some(call);
                }
                if let Some(found) = find_call(&call.subagent, call_id) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Called with a call's id and its explanation once one lands.
pub type OnReady = Arc<dyn Fn(&str, &str) + Send + Sync>;

pub struct Explainer {
    cfg: RwLock<Explain>,
    cache: Mutex<Map<String, Value>>,
    version: std::sync::atomic::AtomicU64,
    inflight: Mutex<HashSet<String>>,
    on_ready: OnReady,
    /// When the child transcripts were last swept.
    pruned: Mutex<Option<Instant>>,
}

impl Explainer {
    pub fn new(cfg: Explain, on_ready: OnReady) -> Arc<Explainer> {
        let cache = paths::read_json(&cache_file())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .map(|m| m.into_iter().filter(|(_, v)| v.is_string()).collect())
            .unwrap_or_default();
        Arc::new(Explainer { cfg: RwLock::new(cfg), cache: Mutex::new(cache), version: Default::default(), inflight: Mutex::new(HashSet::new()), on_ready, pruned: Mutex::new(None) })
    }

    pub fn cfg(&self) -> Explain {
        self.cfg.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A settings change takes effect on the next request.
    pub fn set_cfg(&self, cfg: Explain) {
        *self.cfg.write().unwrap_or_else(|e| e.into_inner()) = cfg;
    }

    pub fn needs_model(&self, tool_name: &str, input: &Map<String, Value>) -> bool {
        needs_model(&self.cfg(), tool_name, input)
    }

    /// Cache-only read. Never spawns anything, never costs anything. Once a
    /// command has been explained it is explained everywhere it appears,
    /// in this session, in older ones and in the markdown.
    pub fn lookup(&self, tool_name: &str, input: &Map<String, Value>) -> String {
        let key = key_for(tool_name, input);
        self.cache.lock().map(|c| c.get(&key).and_then(Value::as_str).unwrap_or("").to_string()).unwrap_or_default()
    }

    /// Whether a model is at work on this call's arguments right now.
    pub fn in_flight(&self, tool_name: &str, input: &Map<String, Value>) -> bool {
        let key = key_for(tool_name, input);
        self.inflight.lock().map(|s| s.contains(&key)).unwrap_or(false)
    }

    /// Ask for an explanation of `call_id`. A cached answer is handed back
    /// at once through `on_ready`; otherwise a thread asks the model, unless
    /// the call is cheap and `force` is off. One request per distinct
    /// arguments is in flight at a time.
    pub fn request(self: &Arc<Self>, agent: crate::model::AgentId, call_id: &str, tool_name: &str, input: &Map<String, Value>, force: bool) {
        if !force && !self.needs_model(tool_name, input) {
            return;
        }
        if !self.cfg().enabled {
            return;
        }
        let key = key_for(tool_name, input);
        {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(text) = cache.get(&key).and_then(Value::as_str) {
                (self.on_ready)(call_id, text);
                return;
            }
        }
        {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if !inflight.insert(key.clone()) {
                return;
            }
        }
        let me = Arc::clone(self);
        let call_id = call_id.to_string();
        let tool_name = tool_name.to_string();
        let input = input.clone();
        thread::Builder::new()
            .name("emaki-explain".into())
            .spawn(move || {
                let text = me.ask_model(agent, &tool_name, &input);
                me.inflight.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                if text.is_empty() {
                    (me.on_ready)(&call_id, "");
                    return;
                }
                me.remember(key, &text);
                (me.on_ready)(&call_id, &text);
                me.prune_occasionally();
            })
            .ok();
    }

    fn remember(&self, key: String, text: &str) {
        let snapshot = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.insert(key, Value::String(text.to_string()));
            self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if cache.len() > CACHE_MAX {
                let drop = cache.len() - CACHE_KEEP;
                *cache = cache.iter().skip(drop).map(|(k, v)| (k.clone(), v.clone())).collect();
            }
            cache.clone()
        };
        let _ = paths::ensure_dirs();
        let _ = paths::write_json(&cache_file(), &Value::Object(snapshot));
    }

    /// Sweep the child transcripts at most once an hour.
    fn prune_occasionally(&self) {
        let mut last = self.pruned.lock().unwrap_or_else(|e| e.into_inner());
        if last.map(|t| t.elapsed() < Duration::from_secs(3600)).unwrap_or(false) {
            return;
        }
        *last = Some(Instant::now());
        prune_transcripts(Duration::from_secs(3600));
    }

    fn ask_model(&self, agent: crate::model::AgentId, tool_name: &str, input: &Map<String, Value>) -> String {
        let cfg = self.cfg();
        ask_helper(&cfg, agent, SYSTEM_PROMPT, user_message(tool_name, input), true, Duration::from_secs(cfg.timeout_s.max(1))).map(|out| clean(&out)).unwrap_or_default()
    }

    /// Fill in every tool call in a session that has a cached explanation.
    /// Cache-only and free, and reaches sessions recorded long before it
    /// was asked for.
    pub fn attach(&self, session: &mut Session) {
        session.rounds.iter_mut().for_each(|round| self.attach_to(round));
    }

    /// The same, of one round, which stays the round it is where none of its
    /// calls has one.
    pub fn attach_to(&self, round: &mut Arc<Round>) {
        fn has(round: &Round, cache: &Map<String, Value>) -> bool {
            round.tool_calls().any(|call| call.explanation.is_empty() && text(call, cache).is_some() || call.subagent.iter().any(|r| has(r, cache)))
        }
        fn text<'a>(call: &crate::model::ToolCall, cache: &'a Map<String, Value>) -> Option<&'a str> {
            cache.get(&key_for(&call.name, &call.input)).and_then(Value::as_str).filter(|text| !text.is_empty())
        }
        fn fill(round: &mut Arc<Round>, cache: &Map<String, Value>) {
            if !has(round, cache) {
                return;
            }
            for call in Arc::make_mut(round).items.iter_mut().filter_map(Item::as_tool_mut) {
                if call.explanation.is_empty() {
                    call.explanation = text(call, cache).unwrap_or_default().to_string();
                }
                call.subagent.iter_mut().for_each(|round| fill(round, cache));
            }
        }
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !cache.is_empty() {
            fill(round, &cache);
        }
    }

    /// Another number each time there is an explanation more: a round
    /// `attach_to` found none for may have one since.
    pub fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Relaxed)
    }
}
