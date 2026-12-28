//! One process of an agent's, kept running and asked one question after another, each with nothing of the one before it.
//!
//! Claude Code runs as `claude -p` with its stream-json wire: a user message is a question, a `result` its end. A conversation kept in one process grows with every question, so each is followed by `/clear`, which Claude Code answers itself (`conversation_reset`, then a `result` with no tokens) in a quarter of a second and without a call. Codex runs as `codex app-server`: each question is a thread of its own, held in memory alone and started isolated, with none of the person's instructions, MCP servers or tools. Antigravity runs as `agy acp`, the wire editors speak to it on, in a home of its own (`antigravity.rs`): each question is a session of its own, and the next one's is begun as the last one's is closed. All say whether the person is signed in before anything is asked, for nothing.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::agent::{fast_model, Agent, House, Model, Offer, FAST_CLAUDE};
use crate::antigravity;

/// A question: whose model answers, what it is told it does, and the words themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub agent: Agent,
    /// The model by the agent's own key; none is its fast one.
    pub model: Option<String>,
    pub system: String,
    pub words: String,
    /// Whether the model may think before it answers.
    pub think: bool,
}

/// What a question cost, in tokens: all that went in, what of it was read from the provider's cache, and what came out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub words: String,
    pub used: Used,
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The agent's program is not on this machine.
    Missing,
    SignedOut,
    /// The program is of a release that cannot be asked this way.
    Old,
    /// The agent's own words: a limit reached, a model it does not have.
    Refused(String),
    /// It took longer than it was given.
    Slow,
    /// Asked no more (`Stop`).
    Stopped,
    /// The program ended, or did not start.
    Ended,
}

/// How long a program has to start and say who it is.
const HELLO: Duration = Duration::from_secs(20);
/// How long one has to put a question behind it.
const SETTLE: Duration = Duration::from_secs(4);

pub(crate) enum Said {
    Line(Value),
    /// The question of that number is asked no more.
    Stop(u64),
}

#[derive(Default)]
struct Stopping {
    now: AtomicBool,
    wake: Mutex<Option<(Sender<Said>, u64)>>,
}

/// A hand on a question under way, from any thread.
#[derive(Clone, Default)]
pub struct Stop(Arc<Stopping>);

impl Stop {
    pub fn now(&self) {
        self.0.now.store(true, Ordering::SeqCst);
        if let Some((to, id)) = held(&self.0.wake).take() {
            let _ = to.send(Said::Stop(id));
        }
    }

    pub fn is_on(&self) -> bool {
        self.0.now.load(Ordering::SeqCst)
    }
}

pub(crate) fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn count(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// The words a program says it is not signed in with, where it says so as an answer.
fn signed_out(said: &str) -> bool {
    let said = said.to_lowercase();
    ["please run /login", "not logged in", "invalid api key", "authentication_error", "401 unauthorized", "authentication required", "unauthenticated"].iter().any(|w| said.contains(w))
}

pub(crate) struct Talk {
    pub agent: Agent,
    child: Child,
    to: Option<ChildStdin>,
    said: Receiver<Said>,
    wake: Sender<Said>,
    next: u64,
    pub offer: Offer,
    /// The last question has not ended yet.
    busy: bool,
    /// Codex's thread and turn of the last question; Antigravity's session, and the number its question was asked under.
    thread: String,
    turn: String,
    /// Where Antigravity's sessions are.
    folder: PathBuf,
}

impl Talk {
    /// The program started and heard. `ask` says the model and the system prompt, which are Claude Code's for as long as it runs; Antigravity's is its system prompt.
    pub fn start(house: &House, ask: &Ask) -> Result<Talk, Failure> {
        let program = (house.program)(ask.agent).ok_or(Failure::Missing)?;
        let _ = std::fs::create_dir_all(&house.folder);
        let mut cmd = file_core::process::command(&program);
        let mut args = args_of(ask);
        if ask.agent == Agent::Antigravity {
            let (home, name) = antigravity::home(&house.folder, &ask.system).map_err(|_| Failure::Ended)?;
            args.extend(["--gemini-dir".into(), home, "--agent".into(), name]);
        }
        cmd.args(args).current_dir(&house.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        cmd.env_clear().envs((house.env)());
        // A program that is a script finds what it is run by where its own folder is, and an app opened from the Finder has the system's `PATH` alone.
        if let Some(folder) = program.parent() {
            let path = cmd.get_envs().find(|(k, _)| *k == "PATH").and_then(|(_, v)| v).unwrap_or_default().to_os_string();
            if let Ok(all) = std::env::join_paths(std::env::split_paths(&path).chain([folder.to_path_buf()])) {
                cmd.env("PATH", all);
            }
        }
        if ask.agent == Agent::Claude && !ask.think {
            cmd.env("MAX_THINKING_TOKENS", "0");
        }
        let mut child = cmd.spawn().map_err(|_| Failure::Ended)?;
        let (wake, said) = channel();
        let (to, out) = (child.stdin.take(), child.stdout.take());
        let mut talk = Talk { agent: ask.agent, child, to, said, wake: wake.clone(), next: 0, offer: Offer::default(), busy: false, thread: String::new(), turn: String::new(), folder: PathBuf::new() };
        let out = out.ok_or(Failure::Ended)?;
        // The reader holds the only sender but the talk's own, and says the end with a null.
        std::thread::Builder::new()
            .name("copilot-read".into())
            .spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if wake.send(Said::Line(v)).is_err() {
                            return;
                        }
                    }
                }
                let _ = wake.send(Said::Line(Value::Null));
            })
            .map_err(|_| Failure::Ended)?;
        talk.hello(house)?;
        Ok(talk)
    }

    fn write(&mut self, v: &Value) -> Result<(), Failure> {
        let to = self.to.as_mut().ok_or(Failure::Ended)?;
        let mut line = v.to_string();
        if self.agent == Agent::Antigravity {
            line.insert_str(1, "\"jsonrpc\":\"2.0\",");
        }
        line.push('\n');
        to.write_all(line.as_bytes()).and_then(|_| to.flush()).map_err(|_| Failure::Ended)
    }

    /// The next line, or that the question is asked no more.
    fn hear(&mut self, until: Instant) -> Result<Value, Failure> {
        loop {
            match self.said.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Said::Line(Value::Null)) => return Err(Failure::Ended),
                Ok(Said::Line(v)) => return Ok(v),
                Ok(Said::Stop(id)) if id == self.next => return Err(Failure::Stopped),
                Ok(Said::Stop(_)) => {}
                Err(RecvTimeoutError::Timeout) => return Err(Failure::Slow),
                Err(RecvTimeoutError::Disconnected) => return Err(Failure::Ended),
            }
        }
    }

    /// Ask Codex or Antigravity something and wait for its answer.
    fn request(&mut self, method: &str, params: Value, until: Instant) -> Result<Value, Failure> {
        self.next += 1;
        let id = self.next;
        self.write(&json!({"id": id, "method": method, "params": params}))?;
        loop {
            let v = self.hear(until)?;
            if v.get("method").is_none() && count(&v, "id") == id {
                return match v.get("error") {
                    Some(e) => Err(Failure::Refused(text(e, "message").to_string())),
                    None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                };
            }
            self.turned_down(&v)?;
        }
    }

    /// What a program asks for itself, a tool or leave for one, is refused: nothing here has any.
    fn turned_down(&mut self, v: &Value) -> Result<(), Failure> {
        match self.agent {
            Agent::Codex | Agent::Antigravity if v.get("method").is_some() && v.get("id").is_some() => self.write(&json!({"id": v["id"], "error": {"code": -32601, "message": "not here"}})),
            Agent::Claude if text(v, "type") == "control_request" => self.write(&json!({"type": "control_response", "response": {"subtype": "error", "request_id": v["request_id"], "error": "not here"}})),
            _ => Ok(()),
        }
    }

    fn hello(&mut self, house: &House) -> Result<(), Failure> {
        let until = Instant::now() + HELLO;
        match self.agent {
            Agent::Claude => {
                self.write(&json!({"type": "control_request", "request_id": "hello", "request": {"subtype": "initialize"}}))?;
                let reply = loop {
                    let v = self.hear(until)?;
                    if text(&v, "type") == "control_response" && v["response"]["request_id"] == "hello" {
                        break v["response"]["response"].clone();
                    }
                };
                let account = &reply["account"];
                // Signed in through a cloud's own keys, Claude Code has no token of its maker's.
                let theirs = matches!(text(account, "apiProvider"), "" | "firstParty");
                let keyed = !matches!(text(account, "apiKeySource"), "" | "none");
                self.offer.signed_in = !theirs || keyed || text(account, "tokenSource") != "none";
                self.offer.models = models_of(&reply["models"], ["value", "displayName", "description", "resolvedModel"]);
            }
            Agent::Codex => {
                self.request("initialize", json!({"clientInfo": {"name": house.name, "title": house.name, "version": house.version}, "capabilities": {"experimentalApi": true, "requestAttestation": false}}), until)?;
                self.write(&json!({"method": "initialized", "params": {}}))?;
                let said = self.request("account/read", json!({}), until)?;
                self.offer.signed_in = !said["account"].is_null() || said["requiresOpenaiAuth"] == false;
            }
            Agent::Antigravity => {
                self.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": house.name, "version": house.version}}), until).map_err(|e| match e {
                    // One of before it had this wire, or a home it is told, ends at its command line.
                    Failure::Ended => Failure::Old,
                    e => e,
                })?;
                match self.sit(house.folder.clone(), until) {
                    Err(Failure::Refused(words)) if signed_out(&words) => {}
                    other => {
                        other?;
                        self.offer.signed_in = true;
                    }
                }
            }
        }
        Ok(())
    }

    /// A session of Antigravity's begun, for the next question. Its reply has the models, each with its levels of thinking apart.
    fn sit(&mut self, folder: PathBuf, until: Instant) -> Result<(), Failure> {
        let said = self.request("session/new", json!({"cwd": folder, "mcpServers": []}), until)?;
        self.thread = text(&said, "sessionId").to_string();
        self.folder = folder;
        self.offer.models = models_of(&setting(&said, "model")["options"], ["value", "name", "description", ""]);
        Ok(())
    }

    /// The models of its list, which Codex is asked for apart.
    pub fn learn(&mut self) -> Result<(), Failure> {
        if self.agent == Agent::Codex && self.offer.models.is_empty() {
            let said = self.request("model/list", json!({}), Instant::now() + HELLO)?;
            self.offer.models = models_of(&said["data"], ["id", "displayName", "description", "model"]);
        }
        Ok(())
    }

    /// The answer to a question, `heard` told the words so far as they come; false of it ends the question there, with what was said.
    pub fn ask(&mut self, ask: &Ask, stop: &Stop, wait: Duration, heard: &mut dyn FnMut(&str) -> bool) -> Result<Answer, Failure> {
        if !self.offer.signed_in {
            return Err(Failure::SignedOut);
        }
        let until = Instant::now().checked_add(wait).unwrap_or_else(|| Instant::now() + Duration::from_secs(86_400));
        let said = match self.agent {
            Agent::Claude => self.ask_claude(ask, stop, until, heard),
            Agent::Codex => self.ask_codex(ask, stop, until, heard),
            Agent::Antigravity => self.ask_antigravity(ask, stop, until, heard),
        };
        held(&stop.0.wake).take();
        if self.busy && said != Err(Failure::Ended) {
            // Asked no more: the program stops where it is.
            let _ = match self.agent {
                Agent::Claude => self.write(&json!({"type": "control_request", "request_id": "stop", "request": {"subtype": "interrupt"}})),
                Agent::Codex => self.write(&json!({"id": "stop", "method": "turn/interrupt", "params": {"threadId": self.thread, "turnId": self.turn}})),
                Agent::Antigravity => self.write(&json!({"method": "session/cancel", "params": {"sessionId": self.thread}})),
            };
        }
        match said {
            Err(Failure::Refused(words)) if signed_out(&words) => Err(Failure::SignedOut),
            other => other,
        }
    }

    /// The question's number, from which a `Stop` wakes the wait for it.
    fn begin(&mut self, stop: &Stop) -> Result<(), Failure> {
        self.next += 1;
        *held(&stop.0.wake) = Some((self.wake.clone(), self.next));
        if stop.is_on() { Err(Failure::Stopped) } else { Ok(()) }
    }

    fn ask_claude(&mut self, ask: &Ask, stop: &Stop, until: Instant, heard: &mut dyn FnMut(&str) -> bool) -> Result<Answer, Failure> {
        self.begin(stop)?;
        self.write(&json!({"type": "user", "message": {"role": "user", "content": ask.words}}))?;
        self.busy = true;
        let mut words = String::new();
        loop {
            let v = self.hear(until)?;
            match text(&v, "type") {
                "stream_event" if v["event"]["type"] == "content_block_delta" => {
                    let more = text(&v["event"]["delta"], "text");
                    words.push_str(more);
                    if !more.is_empty() && !heard(&words) {
                        return Ok(Answer { words, used: Used::default() });
                    }
                }
                "result" => {
                    self.busy = false;
                    let said = text(&v, "result");
                    if v["is_error"] == true {
                        return Err(Failure::Refused(said.to_string()));
                    }
                    let u = &v["usage"];
                    let cached = count(u, "cache_read_input_tokens");
                    let used = Used { input: count(u, "input_tokens") + count(u, "cache_creation_input_tokens") + cached, cached, output: count(u, "output_tokens") };
                    return Ok(Answer { words: said.to_string(), used });
                }
                _ => self.turned_down(&v)?,
            }
        }
    }

    fn ask_codex(&mut self, ask: &Ask, stop: &Stop, until: Instant, heard: &mut dyn FnMut(&str) -> bool) -> Result<Answer, Failure> {
        let model = match &ask.model {
            Some(m) => Some(m.clone()),
            None => {
                self.learn()?;
                fast_model(Agent::Codex, self.offer.models.iter().map(|m| (m.key.as_str(), m.resolved.as_str(), m.detail.as_str())))
            }
        };
        let mut thread = json!({"ephemeral": true, "isolatedDynamicTools": true, "dynamicTools": [], "environments": [], "baseInstructions": ask.system, "developerInstructions": "Answer from the words given alone."});
        if let Some(model) = &model {
            thread["model"] = json!(model);
        }
        let begun = self.request("thread/start", thread, until).map_err(|e| match e {
            // One of before it could be asked with nothing of the person's in it.
            Failure::Refused(words) if words.contains("unknown field") || words.contains("isolat") || words.contains("experimental") => Failure::Old,
            e => e,
        })?;
        // A release that does not know the word for it leaves it out unsaid, and the thread has the person's own instructions in it.
        if begun["instructionSources"].as_array().is_some_and(|s| !s.is_empty()) {
            return Err(Failure::Old);
        }
        self.thread = text(&begun["thread"], "id").to_string();
        self.turn.clear();
        self.begin(stop)?;
        let id = self.next;
        self.write(&json!({"id": id, "method": "turn/start", "params": {"threadId": self.thread, "input": [{"type": "text", "text": ask.words}], "effort": "low", "summary": "none"}}))?;
        self.busy = true;
        let (mut words, mut whole, mut used) = (String::new(), None, Used::default());
        loop {
            let v = self.hear(until)?;
            let p = &v["params"];
            if v.get("method").is_none() && count(&v, "id") == id {
                if let Some(e) = v.get("error") {
                    self.busy = false;
                    return Err(Failure::Refused(text(e, "message").to_string()));
                }
                self.turn = text(&v["result"]["turn"], "id").to_string();
                continue;
            }
            if text(p, "threadId") != self.thread {
                self.turned_down(&v)?;
                continue;
            }
            match text(&v, "method") {
                "turn/started" => self.turn = text(&p["turn"], "id").to_string(),
                "item/agentMessage/delta" => {
                    words.push_str(text(p, "delta"));
                    if !heard(&words) {
                        return Ok(Answer { words, used });
                    }
                }
                "item/completed" if p["item"]["type"] == "agentMessage" => whole = Some(text(&p["item"], "text").to_string()),
                "thread/tokenUsage/updated" => {
                    let u = &p["tokenUsage"]["last"];
                    used = Used { input: count(u, "inputTokens"), cached: count(u, "cachedInputTokens"), output: count(u, "outputTokens") };
                }
                "turn/completed" => {
                    self.busy = false;
                    return match text(&p["turn"], "status") {
                        "completed" => Ok(Answer { words: whole.unwrap_or(words), used }),
                        _ => Err(Failure::Refused(text(&p["turn"]["error"], "message").to_string())),
                    };
                }
                _ => self.turned_down(&v)?,
            }
        }
    }

    fn ask_antigravity(&mut self, ask: &Ask, stop: &Stop, until: Instant, heard: &mut dyn FnMut(&str) -> bool) -> Result<Answer, Failure> {
        let model = ask.model.clone().or_else(|| fast_model(Agent::Antigravity, self.offer.models.iter().map(|m| (m.key.as_str(), m.resolved.as_str(), m.detail.as_str()))));
        if let Some(model) = model {
            let set = |to: &Talk, what: &str, value: &str| json!({"sessionId": to.thread, "configId": what, "value": value});
            let said = self.request("session/set_config_option", set(self, "model", &model), until)?;
            let levels = &setting(&said, "thought_level")["options"];
            let least = ["none", "minimal", "low"].into_iter().find(|l| levels.as_array().is_some_and(|all| all.iter().any(|o| o["value"] == *l)));
            if let Some(least) = least.filter(|_| !ask.think) {
                self.request("session/set_config_option", set(self, "thought_level", least), until)?;
            }
        }
        self.begin(stop)?;
        let id = self.next;
        self.write(&json!({"id": id, "method": "session/prompt", "params": {"sessionId": self.thread, "prompt": [{"type": "text", "text": ask.words}]}}))?;
        self.busy = true;
        self.turn = id.to_string();
        let mut words = String::new();
        loop {
            let v = self.hear(until)?;
            if v.get("method").is_none() && count(&v, "id") == id {
                self.busy = false;
                if let Some(e) = v.get("error") {
                    return Err(Failure::Refused(text(e, "message").to_string()));
                }
                let u = &v["result"]["usage"];
                let (output, cached) = (count(u, "outputTokens"), count(u, "cachedReadTokens"));
                return match text(&v["result"], "stopReason") {
                    "refusal" | "cancelled" => Err(Failure::Refused(String::new())),
                    _ => Ok(Answer { words, used: Used { input: count(u, "totalTokens").saturating_sub(output), cached, output } }),
                };
            }
            let p = &v["params"];
            if text(&v, "method") == "session/update" && text(p, "sessionId") == self.thread {
                let more = &p["update"];
                if more["sessionUpdate"] == "agent_message_chunk" {
                    words.push_str(text(&more["content"], "text"));
                    if !heard(&words) {
                        return Ok(Answer { words, used: Used::default() });
                    }
                }
                continue;
            }
            self.turned_down(&v)?;
        }
    }

    /// The last question put behind it, whether it was answered or left: true when the next one finds nothing of it.
    pub fn settle(&mut self) -> bool {
        let until = Instant::now() + SETTLE;
        self.next += 1;
        self.settled(until).is_ok_and(|clean| clean)
    }

    fn settled(&mut self, until: Instant) -> Result<bool, Failure> {
        match self.agent {
            Agent::Claude => {
                while self.busy {
                    self.busy = text(&self.hear(until)?, "type") != "result";
                }
                self.write(&json!({"type": "user", "message": {"role": "user", "content": "/clear"}}))?;
                let mut clean = false;
                loop {
                    let v = self.hear(until)?;
                    match text(&v, "type") {
                        "conversation_reset" => clean = true,
                        "result" => return Ok(clean),
                        _ => {}
                    }
                }
            }
            Agent::Codex => {
                while self.busy {
                    let v = self.hear(until)?;
                    self.busy = !(text(&v, "method") == "turn/completed" && text(&v["params"], "threadId") == self.thread);
                }
                if !self.thread.is_empty() {
                    let thread = std::mem::take(&mut self.thread);
                    self.request("thread/unsubscribe", json!({"threadId": thread}), until)?;
                }
                Ok(true)
            }
            Agent::Antigravity => {
                while self.busy {
                    let v = self.hear(until)?;
                    self.busy = v.get("method").is_some() || count(&v, "id").to_string() != self.turn;
                }
                let session = std::mem::take(&mut self.thread);
                self.request("session/close", json!({"sessionId": session}), until)?;
                self.sit(self.folder.clone(), until)?;
                Ok(!self.thread.is_empty() && self.thread != session)
            }
        }
    }

    /// Whether the program still runs.
    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Talk {
    /// Its wire shut, which ends it by itself, and ended where it stands: it has nothing to keep. A product that is killed shuts the wire the same way.
    fn drop(&mut self) {
        self.to = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The command line: one completion after another, with no tool, no settings of the person's, no MCP server and no session kept.
fn args_of(ask: &Ask) -> Vec<String> {
    let words: &[&str] = match ask.agent {
        Agent::Codex => &["app-server"],
        // Its home and its instructions, a file there, are said as it starts.
        Agent::Antigravity => &["acp"],
        Agent::Claude => &["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages", "--setting-sources", "", "--strict-mcp-config", "--tools", "", "--no-session-persistence"],
    };
    let mut args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    if ask.agent == Agent::Claude {
        args.extend(["--model".into(), ask.model.clone().unwrap_or_else(|| FAST_CLAUDE.into()), "--system-prompt".into(), ask.system.clone()]);
        if !ask.think {
            args.extend(["--effort".into(), "low".into()]);
        }
    }
    args
}

/// A setting of an Antigravity session by its name, with the choices there are.
fn setting(said: &Value, name: &str) -> Value {
    said["configOptions"].as_array().and_then(|all| all.iter().find(|o| o["id"] == name)).cloned().unwrap_or_default()
}

fn models_of(list: &Value, keys: [&str; 4]) -> Vec<Model> {
    let of = |m: &Value, k: &str| text(m, k).to_string();
    list.as_array()
        .into_iter()
        .flatten()
        .map(|m| Model { key: of(m, keys[0]), label: of(m, keys[1]), detail: of(m, keys[2]), resolved: of(m, keys[3]) })
        .filter(|m| !m.key.is_empty())
        .map(|m| if m.label.is_empty() { Model { label: m.key.clone(), ..m } } else { m })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(agent: Agent) -> Ask {
        Ask { agent, model: Some("m".into()), system: "Say what it does.".into(), words: "ls".into(), think: false }
    }

    /// Nothing of the person's is in the child: a child with their tools could act, and one with their settings would run their hooks at every pause in typing.
    #[test]
    fn a_child_has_no_tools_no_settings_and_keeps_nothing() {
        let args = args_of(&ask(Agent::Claude));
        let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].as_str());
        assert_eq!(after("--tools"), Some(""));
        assert_eq!(after("--setting-sources"), Some(""));
        assert_eq!(after("--model"), Some("m"));
        assert_eq!(after("--system-prompt"), Some("Say what it does."));
        for flag in ["-p", "--strict-mcp-config", "--no-session-persistence"] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        // Signed in by a subscription, `--bare` never reads the sign-in.
        assert!(!args.iter().any(|a| a == "--bare"));
        assert_eq!(args_of(&ask(Agent::Codex)), ["app-server"]);
        assert_eq!(args_of(&ask(Agent::Antigravity)), ["acp"]);
    }

    #[test]
    fn a_program_that_is_not_signed_in_says_so_in_these_words() {
        assert!(signed_out("Not logged in · Please run /login"));
        assert!(signed_out("Authentication required"));
        assert!(!signed_out("You've hit your limit · resets 5pm"));
    }
}
