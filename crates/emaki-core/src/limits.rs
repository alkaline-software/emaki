//! The account's usage windows and the models' context sizes, as the
//! terminal's status line shows them: `Context 37% | 5h: 3% (4h46m) | 7d:
//! 6% (6d7h)`.
//!
//! Claude Code learns both from the API on every request and hands them
//! to a status-line script, but writes neither to the transcript. Emaki
//! sees them two ways. The stream-json wire of its own drivers: a
//! `rate_limit_event` frame after each turn carries the five-hour and
//! seven-day windows (they are per account, so one driver's answer holds
//! for every session), and the `result` frame's `modelUsage` names each
//! model's `contextWindow`. And the terminal's own status line: the
//! status-line command Claude Code runs is handed the same windows on
//! stdin, and Emaki's script (`statusline.rs`, installed from the
//! settings panel) leaves a copy in `~/.alkaline/emaki/state/rate_limits.json`,
//! which `refresh_from_statusline` reads, so a terminal session keeps the
//! row current too. What was learned is kept in `~/.alkaline/emaki/state/limits.json`
//! with the time it was seen, and the newer source wins. A session's
//! status line is drawn again long after its last answer, with the numbers
//! of that answer, so the script hands on only what a new answer brought.
//!
//! And where neither has said anything for a while the account itself is
//! asked, through Claude Code (`account_usage`).
//!
//! The context percentage is two numbers. The tokens in use need no wire:
//! the last assistant row's usage (input, cache read, cache creation) is
//! what the next request carries, and `build` records it as
//! `Session::context_tokens`. The size of the window does: one model id
//! comes in two sizes (`claude-opus-5-5` is 200k or 1M by the session's
//! choice), and the transcript never says which. The status line is
//! handed it, per session, and leaves it in
//! `state/context/<session>.json` (`session_context`); `window_for`
//! takes that, else what was learned for the model, else the assumption,
//! and never a window smaller than what is in it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::*;
use crate::paths;

/// One usage window: how much of it is spent (0 to 1) and when it resets
/// (Unix seconds).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub utilization: f64,
    pub resets_at: f64,
}

impl Window {
    /// The window as it stands at `now`. Past its reset nothing is spent
    /// and no next reset is known: Claude Code leaves a window that has
    /// run out off what it hands over until a request starts the next
    /// one, so what is held is still the old window's.
    pub fn at(self, now: f64) -> Window {
        if self.resets_at > 0.0 && self.resets_at <= now { Window::default() } else { self }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// When the windows were last read off a wire, Unix seconds; 0 = never.
    pub seen_at: f64,
    /// Context window size per model id, as `modelUsage` reported it.
    pub context_windows: BTreeMap<String, u64>,
    /// Codex's limits for the account, each by its id, with when a
    /// rollout last recorded it (`model::UsageBucket`).
    pub codex_limits: Vec<crate::model::UsageBucket>,
    /// Whether Codex's plan allows ordinary usage now, as its app server
    /// last said (`ordinaryUsageAllowed`); none until it has.
    pub codex_ordinary: Option<bool>,
    /// The Antigravity CLI's limits, a bucket a group of models (Gemini's,
    /// and Claude's and GPT's), as `agy usage` last said them.
    pub antigravity_limits: Vec<crate::model::UsageBucket>,
}

/// What the status line was last handed about one session:
/// `{"model", "effort", "window", "used", "seen_at"}`. Claude Code reruns
/// the status line when the model or the effort changes (its own refresh
/// list names `mainLoopModel` and `effortValue`), so this is the
/// terminal's word on both, sooner than the transcript. The permission
/// mode is on that refresh list too and is not in what the script is
/// handed (read from a captured input, 2.1.288), so the mode a terminal
/// session is in stays what its transcript last recorded.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SessionContext {
    pub model: String,
    /// The effort level; empty when the model takes none.
    pub effort: String,
    /// The window's size in tokens.
    pub window: u64,
    pub used: u64,
    pub seen_at: f64,
}

/// Where the status line leaves each session's context, one file a session.
pub fn context_dir() -> std::path::PathBuf {
    paths::state_dir().join("context")
}

/// What the terminal's status line last said of `session`, if it ever
/// ran for it and named a window.
pub fn session_context(session: &str) -> Option<SessionContext> {
    if session.is_empty() {
        return None;
    }
    let v = paths::read_json(&context_dir().join(format!("{session}.json")))?;
    serde_json::from_value::<SessionContext>(v).ok().filter(|c| c.window > 0)
}

/// The account's windows, asked of Claude Code, which asks its server:
/// what the account has spent anywhere, by the plan and whatever is being
/// given on top of it. No model is called, and the child has no tools,
/// none of the person's settings (and so none of their hooks), and keeps
/// no session. Blocks for as long as that takes, most of a second.
pub fn account_usage() -> Result<Value, String> {
    crate::brief::during(ask_account)
}

fn ask_account() -> Result<Value, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let bin = crate::driver::claude_binary().ok_or("no claude")?;
    let mut cmd = crate::process::command(bin);
    cmd.args(["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--setting-sources", "", "--strict-mcp-config", "--tools", "", "--no-session-persistence"]);
    cmd.env_clear().envs(crate::driver::child_env());
    cmd.current_dir(paths::state_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("could not run claude: {e}"))?;
    crate::brief::note(&child);
    let (to, from) = (child.stdin.take(), child.stdout.take());
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in from.into_iter().flat_map(|out| BufReader::new(out).lines()).map_while(Result::ok) {
            let Ok(frame) = serde_json::from_str::<Value>(&line) else { continue };
            if str_of(&frame, "type") == "control_response" {
                let _ = said.send(frame);
                return;
            }
        }
    });
    let mut to = to.ok_or("no way in")?;
    let asked = serde_json::json!({ "type": "control_request", "request_id": "usage", "request": { "subtype": "get_usage", "skip_behaviors": true } });
    let answer = writeln!(to, "{asked}").and_then(|_| to.flush()).map_err(|e| e.to_string()).and_then(|_| heard.recv_timeout(std::time::Duration::from_secs(20)).map_err(|_| "claude did not answer".to_string()));
    drop(to);
    let _ = child.kill();
    let _ = child.wait();
    let reply = answer?.get("response").cloned().unwrap_or_default();
    match str_of(&reply, "subtype") {
        "success" => Ok(reply.get("response").cloned().unwrap_or_default()),
        _ => Err(format!("claude: {}", str_of(&reply, "error"))),
    }
}

/// Drop the context files of sessions the status line has not run for in
/// `max_age` seconds. Returns how many went.
pub fn prune_contexts(now: f64, max_age: f64) -> usize {
    let Ok(dir) = std::fs::read_dir(context_dir()) else { return 0 };
    let mut gone = 0;
    for e in dir.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|t| now - t.as_secs_f64() > max_age);
        if old && std::fs::remove_file(e.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// A model id without the `[1m]` the status line may put after it.
fn bare_model(model: &str) -> &str {
    model.split('[').next().unwrap_or(model)
}

/// The size assumed for a model nothing has reported on yet. A `[1m]`
/// alias says so itself; `claude-fable-5-1` answered 1,000,000 on the wire
/// checked against Claude Code 2.1.284; everything else is the standard
/// 200k until a driver's `result` says otherwise.
pub fn assumed_context_window(model: &str) -> u64 {
    if model.contains("[1m]") || model.contains("fable") {
        1_000_000
    } else {
        200_000
    }
}

impl Limits {
    pub fn file() -> std::path::PathBuf {
        paths::state_dir().join("limits.json")
    }

    pub fn load() -> Limits {
        paths::read_json(&Self::file()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        paths::ensure_dirs()?;
        paths::write_json(&Self::file(), &serde_json::to_value(self)?)
    }

    /// The `rate_limit_info` object of a `rate_limit_event` frame. Returns
    /// whether anything was learned.
    pub fn absorb_rate_limit(&mut self, info: &Value, now: f64) -> bool {
        let Some(windows) = info.get("unifiedWindows").and_then(Value::as_object) else { return false };
        let read = |key: &str| -> Option<Window> {
            let w = windows.get(key)?;
            let utilization = w.get("utilization").and_then(Value::as_f64)?;
            let resets_at = w.get("resetsAt").and_then(Value::as_f64).unwrap_or(0.0);
            Some(Window { utilization, resets_at })
        };
        let (five, seven) = (read("five_hour"), read("seven_day"));
        if five.is_none() && seven.is_none() {
            return false;
        }
        if five.is_some() {
            self.five_hour = five;
        }
        if seven.is_some() {
            self.seven_day = seven;
        }
        self.seen_at = now;
        true
    }

    /// What a Codex session's rollout last recorded of the account's
    /// limits. They are the account's, so the newest of each, from any
    /// session, stands for all; a limit is never taken for another.
    /// Returns whether anything was learned.
    pub fn absorb_codex(&mut self, buckets: &[crate::model::UsageBucket]) -> bool {
        let mut learned = false;
        for b in buckets.iter().filter(|b| !b.windows.is_empty()) {
            match self.codex_limits.iter_mut().find(|k| k.id == b.id) {
                Some(k) if k.at >= b.at => {}
                Some(k) => {
                    *k = b.clone();
                    learned = true;
                }
                None => {
                    self.codex_limits.push(b.clone());
                    learned = true;
                }
            }
        }
        learned
    }

    /// What `agy usage` said of the account's limits: all of them at
    /// once, so the list is taken whole. Returns whether it changed.
    pub fn absorb_antigravity(&mut self, buckets: &[crate::model::UsageBucket]) -> bool {
        let same = self.antigravity_limits.len() == buckets.len() && self.antigravity_limits.iter().zip(buckets).all(|(a, b)| a.id == b.id && a.windows == b.windows);
        if same || buckets.is_empty() {
            return false;
        }
        self.antigravity_limits = buckets.to_vec();
        true
    }

    /// Where the terminal's status line leaves the windows it was handed:
    /// `{"rate_limits": {"five_hour": {"used_percentage", "resets_at"},
    /// "seven_day": {...}}, "seen_at": <unix seconds>}`.
    pub fn statusline_path() -> std::path::PathBuf {
        paths::state_dir().join("rate_limits.json")
    }

    /// One status-line stdin, as the script wrote it. Absorbed only when
    /// it is newer than what is held, so a driver's fresher answer is not
    /// overwritten by a stale file. Returns whether anything was learned.
    pub fn absorb_statusline(&mut self, v: &Value) -> bool {
        let seen = v.get("seen_at").and_then(Value::as_f64).unwrap_or(0.0);
        if seen <= self.seen_at {
            return false;
        }
        let Some(rl) = v.get("rate_limits").and_then(Value::as_object) else { return false };
        let read = |key: &str| -> Option<Window> {
            let w = rl.get(key)?;
            let pct = w.get("used_percentage").and_then(Value::as_f64)?;
            let resets_at = w.get("resets_at").and_then(Value::as_f64).unwrap_or(0.0);
            Some(Window { utilization: pct / 100.0, resets_at })
        };
        let (five, seven) = (read("five_hour"), read("seven_day"));
        if five.is_none() && seven.is_none() {
            return false;
        }
        if five.is_some() {
            self.five_hour = five;
        }
        if seven.is_some() {
            self.seven_day = seven;
        }
        self.seen_at = seen;
        true
    }

    /// The account's windows as `account_usage` was answered: all of them
    /// at once, so one with no word on it has nothing spent. Returns
    /// whether anything was learned.
    pub fn absorb_usage(&mut self, reply: &Value, now: f64) -> bool {
        let Some(rl) = reply.get("rate_limits").and_then(Value::as_object).filter(|_| reply.get("rate_limits_available").and_then(Value::as_bool) != Some(false)) else { return false };
        if !rl.contains_key("five_hour") && !rl.contains_key("seven_day") {
            return false;
        }
        let read = |key: &str| -> Window {
            let of = |w: &Value| {
                let spent = w.get("utilization_precise").and_then(Value::as_f64).or_else(|| w.get("utilization").and_then(Value::as_f64))?;
                let resets_at = chrono::DateTime::parse_from_rfc3339(str_of(w, "resets_at")).map(|t| t.timestamp() as f64).unwrap_or(0.0);
                Some(Window { utilization: spent / 100.0, resets_at })
            };
            rl.get(key).and_then(of).unwrap_or_default()
        };
        (self.five_hour, self.seven_day) = (Some(read("five_hour")), Some(read("seven_day")));
        self.seen_at = now;
        true
    }

    /// Read the status line's file if there is one. Cheap enough to call
    /// every second: a few hundred bytes, and nothing when unchanged.
    pub fn refresh_from_statusline(&mut self) -> bool {
        paths::read_json(&Self::statusline_path()).map(|v| self.absorb_statusline(&v)).unwrap_or(false)
    }

    /// The `modelUsage` object of a `result` frame: each model's context
    /// window. Returns whether anything changed.
    pub fn absorb_model_usage(&mut self, model_usage: &Value) -> bool {
        let Some(models) = model_usage.as_object() else { return false };
        let mut changed = false;
        for (model, v) in models {
            let size = u64_of(v, "contextWindow");
            if size > 0 && self.context_windows.get(model) != Some(&size) {
                self.context_windows.insert(model.clone(), size);
                changed = true;
            }
        }
        changed
    }

    /// The context window for `model`: what a driver or a status line
    /// reported, else the assumption.
    pub fn context_window(&self, model: &str) -> u64 {
        self.context_windows.get(model).copied().unwrap_or_else(|| assumed_context_window(model))
    }

    /// Remember the window a status line named for a session's model, so
    /// a session no status line has run for starts from the size last
    /// seen for that model. Returns whether anything changed.
    pub fn learn_window(&mut self, ctx: &SessionContext) -> bool {
        let model = bare_model(&ctx.model);
        if model.is_empty() || ctx.window == 0 || self.context_windows.get(model) == Some(&ctx.window) {
            return false;
        }
        self.context_windows.insert(model.to_string(), ctx.window);
        true
    }

    /// The window a session's percentage is taken of. The session's own,
    /// as its status line named it, while that is still about the model
    /// the transcript is on; else the model's. `tokens` in use is the
    /// floor: a context larger than the window it is supposed to be in
    /// means the window is the large one, whatever was assumed.
    pub fn window_for(&self, model: &str, tokens: u64, ctx: Option<&SessionContext>) -> u64 {
        let own = ctx.filter(|c| c.window > 0 && (model.is_empty() || c.model.is_empty() || bare_model(&c.model) == bare_model(model)));
        let window = own.map(|c| c.window).unwrap_or_else(|| self.context_window(model));
        if tokens > window { window.max(1_000_000) } else { window }
    }
}

/// What Codex holds of every window for itself and counts as no use of it.
const CODEX_BASE: u64 = 12_000;

/// How much of its window a session's context fills, in whole percent, as its agent's own screen counts it: Codex takes its instructions out of both, and rounds what is left.
pub fn context_share(agent: crate::model::AgentId, tokens: u64, window: u64) -> u64 {
    if agent != crate::model::AgentId::Codex {
        return (tokens * 100 / window.max(1)).min(999);
    }
    let room = window.saturating_sub(CODEX_BASE);
    let left = room.saturating_sub(tokens.saturating_sub(CODEX_BASE));
    100 - (left as f64 * 100.0 / room.max(1) as f64).round() as u64
}

/// `4h46m`, `6d7h`, `12m`: how long until `resets_at`, or empty once past.
pub fn until(resets_at: f64, now: f64) -> String {
    let secs = resets_at - now;
    if secs <= 0.0 {
        return String::new();
    }
    let mins = (secs / 60.0) as u64;
    let hours = mins / 60;
    let days = hours / 24;
    if days >= 1 {
        format!("{days}d{}h", hours % 24)
    } else if hours >= 1 {
        format!("{hours}h{}m", mins % 60)
    } else {
        format!("{mins}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AgentId;

    #[test]
    fn a_contexts_share_is_the_agents_own_figure() {
        // Codex 0.180's /status: "99% left (15.1K used / 258K)".
        assert_eq!(context_share(AgentId::Codex, 15_093, 258_400), 1);
        assert_eq!(context_share(AgentId::Codex, 9_000, 258_400), 0);
        assert_eq!(context_share(AgentId::Codex, 300_000, 258_400), 100);
        assert_eq!(context_share(AgentId::ClaudeCode, 109_000, 1_000_000), 10);
    }
}
