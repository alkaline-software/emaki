//! What Pi, or a harness built on it, says without a session: the models
//! it can use, each one's thinking levels, and its slash commands.
//!
//! Pi has a mode for programs (`--mode rpc`): JSON in, a line a command,
//! and JSON out. It is asked here with `--no-session`, so nothing is kept
//! of it, and ended. No model is called. The sessions themselves are the
//! CLI on a terminal of ours (`cli`), never this.
//!
//! ```text
//! {"type":"get_state"}               the model and level a new session has
//! {"type":"get_available_models"}    each model's provider, id, name and context
//! {"type":"get_commands"}            what extensions, prompts and skills add
//! ```

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::driver::{child_env, effort_color, CommandInfo, DriverError};
use crate::harness::Harness;
use crate::json::*;
use crate::options::{Catalog, Choice, ModelChoice, Options};

/// The Pi release its screen was last read off.
pub const TESTED_PI_VERSION: &str = "1.11.0";

/// The thinking levels, as `/thinking` takes them, the least first.
pub const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// The commands Pi's own screen has, which its list for programs leaves
/// out: each acts there and calls no model but `/compact`.
const BUILTIN: &[(&str, &str, &str)] = &[
    ("settings", "Open settings", ""),
    ("model", "Select a model", "[provider/model]"),
    ("thinking", "Set the thinking level", "[level]"),
    ("scoped-models", "Configure the models used by interactive cycling", ""),
    ("login", "Add provider authentication", "[provider]"),
    ("logout", "Remove provider authentication", ""),
    ("resume", "Resume another session", ""),
    ("name", "Set the session display name", "[name]"),
    ("session", "Show current session information and statistics", ""),
    ("tree", "Navigate the session tree", ""),
    ("fork", "Create a new session from an earlier user message", ""),
    ("clone", "Duplicate the current session at its current position", ""),
    ("compact", "Compact the current context", "[instructions]"),
    ("copy", "Copy the last assistant message", ""),
    ("export", "Export the session as HTML or JSONL", "[path]"),
    ("share", "Upload the session and return a viewer link", ""),
    ("trust", "Save a project trust decision", ""),
    ("reload", "Reload extensions, skills, templates, themes and context files", ""),
    ("hotkeys", "Show active keyboard shortcuts", ""),
    ("changelog", "Show changelog entries", ""),
];

/// How long Pi has to answer: it loads what extensions there are first.
const WAIT: Duration = Duration::from_secs(20);

pub fn catalog(harness: Harness, cwd: &str) -> Result<Catalog, DriverError> {
    if crate::remote::is_remote(cwd) {
        return Err(DriverError(format!("{} is not driven on another computer yet", harness.name())));
    }
    let argv = harness.argv().ok_or_else(|| DriverError(format!("{} is not installed", harness.name())))?;
    let mut cmd = crate::process::command(&argv[0]);
    cmd.args(&argv[1..]).args(["--mode", "rpc", "--no-session"]);
    if !cwd.is_empty() && Path::new(cwd).is_dir() {
        cmd.current_dir(cwd);
    }
    cmd.env_clear().envs(child_env()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| DriverError(format!("could not run {}: {e}", harness.name())))?;
    crate::brief::note(&child);
    let said = ask(&mut child, &["get_state", "get_available_models", "get_commands"]);
    let _ = child.kill();
    let _ = child.wait();
    let [state, models, commands] = said.as_slice() else { return Err(DriverError(format!("{} did not answer", harness.name()))) };
    Ok(Catalog { commands: commands_from(commands), options: options_from(state, models) })
}

/// Each command's answer (`data`), in the order asked; fewer when one
/// never came.
fn ask(child: &mut std::process::Child, what: &[&str]) -> Vec<Value> {
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else { return Vec::new() };
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if str_of(&v, "type") == "response" && tx.send(v).is_err() {
                    return;
                }
            }
        }
    });
    for (n, kind) in what.iter().enumerate() {
        if writeln!(to, "{}", serde_json::json!({"id": n.to_string(), "type": kind})).is_err() {
            return Vec::new();
        }
    }
    let _ = to.flush();
    let until = Instant::now() + WAIT;
    let mut got: Vec<Option<Value>> = vec![None; what.len()];
    while got.iter().any(Option::is_none) {
        let Ok(v) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
        if let Some(slot) = str_of(&v, "id").parse::<usize>().ok().and_then(|n| got.get_mut(n)) {
            *slot = Some(v.get("data").cloned().unwrap_or(Value::Null));
        }
    }
    got.into_iter().map_while(|v| v).collect()
}

/// A model by the name `/model` and `--model` take, and the one a session
/// is said to have run on: two providers can have one model.
pub fn model_key(provider: &str, id: &str) -> String {
    if provider.is_empty() { id.to_string() } else { format!("{provider}/{id}") }
}

/// The levels a model takes: every one for a model that thinks, less what
/// its list rules out, and the two highest only where it names them.
fn levels_of(model: &Value) -> Vec<Choice> {
    if !bool_of(model, "reasoning") {
        return Vec::new();
    }
    let map = model.get("thinkingLevelMap");
    let kept: Vec<&str> = LEVELS
        .into_iter()
        .filter(|l| match map.and_then(|m| m.get(*l)) {
            Some(Value::Null) => false,
            Some(_) => true,
            None => !matches!(*l, "xhigh" | "max"),
        })
        .collect();
    kept.iter().map(|l| Choice { key: l.to_string(), label: crate::driver::effort_words(l).0, color: effort_color(l), ..Default::default() }).collect()
}

/// The pickers' lists, the model a new session starts on first. Pi asks
/// leave for nothing and has no modes.
pub fn options_from(state: &Value, models: &Value) -> Options {
    let list: Vec<&Value> = arr_of(models, "models").iter().filter(|m| matches!(str_of(m, "type"), "" | "chat")).collect();
    let several = list.iter().any(|m| str_of(m, "provider") != str_of(list[0], "provider"));
    let mut models: Vec<ModelChoice> = list
        .iter()
        .map(|m| {
            let (provider, id) = (str_of(m, "provider"), str_of(m, "id"));
            let name = str_of(m, "name");
            ModelChoice {
                key: model_key(provider, id),
                label: if name.is_empty() { id.to_string() } else { name.to_string() },
                // The provider is whose account pays.
                detail: if several { provider.to_string() } else { String::new() },
                resolved: model_key(provider, id),
                efforts: levels_of(m),
                window: u64_of(m, "contextWindow"),
                no_auto: false,
            }
        })
        .collect();
    let now = state.get("model").map(|m| model_key(str_of(m, "provider"), str_of(m, "id"))).unwrap_or_default();
    if let Some(at) = models.iter().position(|m| m.key == now) {
        let first = models.remove(at);
        models.insert(0, first);
    }
    Options { models, ..Default::default() }
}

/// Pi's own commands, then what extensions, prompt templates and skills
/// add to them in this folder.
pub fn commands_from(reply: &Value) -> Vec<CommandInfo> {
    let mut out: Vec<CommandInfo> = BUILTIN.iter().map(|(name, about, hint)| CommandInfo { name: name.to_string(), description: about.to_string(), argument_hint: hint.to_string(), builtin: true }).collect();
    for c in arr_of(reply, "commands") {
        let name = str_of(c, "name");
        if !name.is_empty() && out.iter().all(|k| k.name != name) {
            let ours = c.get("sourceInfo").is_some_and(|s| str_of(s, "source") == "builtin");
            out.push(CommandInfo { name: name.into(), description: str_of(c, "description").into(), argument_hint: String::new(), builtin: ours });
        }
    }
    out
}
