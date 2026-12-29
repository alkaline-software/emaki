//! What the Antigravity CLI says without a session: where it is, its
//! models, modes and effort levels, and the account's limits.
//!
//! ```text
//! agy models          the models the account can use, `<slug>\t<name>` a line
//! agy --help          its modes (`--mode`) and effort levels (`--effort`)
//! agy usage --json    the account's limits, a group of models each
//! ```
//!
//! None of these calls a model or makes a conversation. The sessions
//! themselves are the CLI on a terminal of ours (`cli`); its editor
//! protocol (`agy acp`) is not used: a second process on a conversation
//! kept the CLI from being the session.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::Value;

use crate::agents;
use crate::driver::{child_env, effort_color, DriverError};
use crate::json::*;
use crate::model::{UsageBucket, UsageWindow};
use crate::options::{humanize, Catalog, Choice, ModelChoice, Options};

/// The Antigravity CLI release its screen and lists were last read off.
pub const TESTED_AGY_VERSION: &str = "1.6.3";

/// The ids of the three settings a session has, as `configOptions` names
/// them and as their `category` says.
const MODEL: &str = "model";
const EFFORT: &str = "thought_level";
const MODE: &str = "mode";

/// Where the `agy` program is: by name in the folders every agent is
/// looked for in.
pub fn agy_binary() -> Option<PathBuf> {
    let agent = agents::by_id("antigravity")?;
    agents::find_in(agent, &agents::search_dirs())
}

/// The CLI's words for a mode it ships, as `session/new` gives them, for
/// the list read off `agy --help`, which names the modes and nothing more.
/// A mode not known here is made readable and offered all the same.
pub fn mode_words(key: &str) -> (String, &'static str) {
    match key {
        "default" => ("Default".into(), "Ask before edits and commands, per your permission settings."),
        "accept-edits" => ("Accept edits".into(), "Approve file edits in the workspace without asking."),
        "auto" => ("Auto".into(), "Approve edits and safe commands; ask before irreversible actions."),
        "plan" => ("Plan".into(), "Plan carefully before executing a task."),
        _ => (humanize(key), ""),
    }
}

/// An `agy` command started as every child is: the person's environment
/// less what is a session's or a launch's own.
fn agy_command(args: &[&str], cwd: &str) -> Result<std::process::Command, DriverError> {
    let binary = agy_binary().ok_or_else(|| DriverError("the Antigravity CLI is not installed".into()))?;
    let mut cmd = crate::process::command(binary);
    cmd.args(args);
    if !cwd.is_empty() && Path::new(cwd).is_dir() {
        cmd.current_dir(cwd);
    }
    cmd.env_clear();
    for (k, v) in child_env() {
        cmd.env(k, v);
    }
    Ok(cmd)
}

/// `agy --help`, read once: where the CLI lists its modes (`--mode`) and
/// its effort levels (`--effort`). Go's flag package prints it on stderr.
fn agy_help() -> &'static str {
    static HELP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HELP.get_or_init(|| {
        let Ok(mut cmd) = agy_command(&["--help"], "") else { return String::new() };
        cmd.stdin(Stdio::null());
        cmd.output().ok().map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))).unwrap_or_default()
    })
}

/// The values `agy --help` lists in brackets for `option`, split on
/// commas or bars: `(accept-edits, auto, plan)` for `--mode`,
/// `(none|low|medium|high|xhigh|max)` for `--effort`.
pub fn help_list(help: &str, option: &str) -> Vec<String> {
    for line in help.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix(option) else { continue };
        if !rest.starts_with([' ', '\t', '=']) {
            continue;
        }
        let Some(open) = rest.rfind('(') else { return Vec::new() };
        let Some(close) = rest[open..].find(')') else { return Vec::new() };
        let values: Vec<String> = rest[open + 1..open + close].split([',', '|']).map(|v| v.trim().to_string()).collect();
        let word = |v: &String| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        return if values.iter().all(word) { values } else { Vec::new() };
    }
    Vec::new()
}

/// The modes `--help` lists, with the one it leaves unsaid first: no
/// `--mode` is `default`, the mode a new session starts in.
fn help_modes(help: &str) -> Vec<String> {
    let mut modes = help_list(help, "--mode");
    if !modes.is_empty() && !modes.iter().any(|m| m == "default") {
        modes.insert(0, "default".into());
    }
    modes
}

/// `agy models`: the slug and name of each, a line each, as the session's
/// `availableModels` has them. "Fetching available models..." goes to
/// stderr.
pub fn models_from_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let (slug, name) = l.split_once('\t')?;
            let slug = slug.trim();
            (!slug.is_empty() && !slug.contains(' ')).then(|| (slug.to_string(), name.trim().to_string()))
        })
        .collect()
}

/// A slug as a family and a level, where the slug is a family's name and a
/// level after a dash and its name says the level in brackets:
/// `gemini-4-neon-xhigh` "Gemini 4 Neon (XHigh)" is `gemini-4-neon` at
/// `xhigh`, called "Gemini 4 Neon" and "XHigh". `levels` are the effort
/// levels the CLI knows, so that "Orchestrator (Neon)" is not read as a
/// family at a level called Neon.
fn split_slug(slug: &str, name: &str, levels: &[String]) -> Option<(String, String, String, String)> {
    let (family, level) = slug.rsplit_once('-')?;
    if !levels.iter().any(|l| l == level) {
        return None;
    }
    let open = name.rfind(" (")?;
    let word = name[open + 2..].strip_suffix(')')?;
    word.eq_ignore_ascii_case(level).then(|| (family.to_string(), level.to_string(), name[..open].to_string(), word.to_string()))
}

/// The family and level a slug the transcript names is, as the pills have
/// them: `gemini-4-neon-high` is the model `gemini-4-neon` at `high`. A
/// slug that is a family of itself (an orchestrator) has no level.
pub fn family_of(options: &Options, slug: &str) -> Option<(String, String)> {
    if options.models.iter().any(|m| m.key == slug) {
        return Some((slug.to_string(), String::new()));
    }
    options.models.iter().find_map(|m| {
        let level = slug.strip_prefix(m.key.as_str())?.strip_prefix('-')?;
        m.efforts.iter().any(|e| e.key == level).then(|| (m.key.clone(), level.to_string()))
    })
}

/// The config option a session has for `category` (`model`,
/// `thought_level`, `mode`).
fn config_of<'a>(config: &'a [Value], category: &str) -> Option<&'a Value> {
    config.iter().find(|o| str_of(o, "category") == category).or_else(|| config.iter().find(|o| str_of(o, "id") == category))
}

/// What a session can be set to. `available` are the slugs (`agy models`,
/// or a session's `availableModels`); `config` is a session's
/// `configOptions`, empty when there is no session; `help` is `agy
/// --help`. A model is a family, as the `model` option has them, with the
/// levels its slugs name; the levels run in the order `--effort` lists
/// them. The modes are the `mode` option's, else `--help`'s.
pub fn options_from(available: &[(String, String)], config: &[Value], help: &str) -> Options {
    let mut levels = help_list(help, "--effort");
    let effort_opt = config_of(config, EFFORT);
    for o in effort_opt.map(|e| arr_of(e, "options")).unwrap_or(&[]) {
        let v = str_of(o, "value").to_string();
        if !v.is_empty() && !levels.contains(&v) {
            levels.push(v);
        }
    }
    let rank = |k: &str| levels.iter().position(|l| l == k).unwrap_or(usize::MAX);
    // Each family's levels and its name, from its slugs, in their order.
    let mut families: Vec<(String, String, Vec<Choice>)> = Vec::new();
    for (slug, name) in available {
        let (family, label, effort) = match split_slug(slug, name, &levels) {
            Some((family, level, label, word)) => (family, label, Some(Choice { color: effort_color(&level), key: level, label: word, ..Default::default() })),
            None => (slug.clone(), name.clone(), None),
        };
        let at = match families.iter().position(|(f, _, _)| *f == family) {
            Some(i) => i,
            None => {
                families.push((family, label, Vec::new()));
                families.len() - 1
            }
        };
        if let Some(e) = effort {
            if !families[at].2.iter().any(|c| c.key == e.key) {
                families[at].2.push(e);
            }
        }
    }
    for (_, _, efforts) in &mut families {
        efforts.sort_by_key(|e| rank(&e.key));
    }
    let mut out = Options::default();
    match config_of(config, MODEL) {
        Some(m) => {
            for o in arr_of(m, "options") {
                let key = str_of(o, "value").to_string();
                if key.is_empty() {
                    continue;
                }
                let found = families.iter().find(|(f, _, _)| *f == key);
                let mut efforts = found.map(|(_, _, e)| e.clone()).unwrap_or_default();
                // The family the session is on: its level option is the
                // CLI's own word on what it takes.
                if str_of(m, "currentValue") == key {
                    if let Some(e) = effort_opt {
                        let said: Vec<&str> = arr_of(e, "options").iter().map(|o| str_of(o, "value")).collect();
                        efforts.retain(|c| said.contains(&c.key.as_str()));
                        for o in arr_of(e, "options") {
                            let k = str_of(o, "value");
                            if !k.is_empty() && !efforts.iter().any(|c| c.key == k) {
                                efforts.push(Choice { key: k.into(), label: str_of(o, "name").into(), color: effort_color(k), ..Default::default() });
                            }
                        }
                        efforts.sort_by_key(|e| rank(&e.key));
                    }
                }
                let label = match str_of(o, "name") {
                    "" => found.map(|(_, l, _)| l.clone()).unwrap_or_else(|| key.clone()),
                    n => n.to_string(),
                };
                out.models.push(ModelChoice { key, label, detail: str_of(o, "description").into(), resolved: String::new(), efforts, ..Default::default() });
            }
        }
        None => {
            for (key, label, efforts) in families {
                out.models.push(ModelChoice { key, label, detail: String::new(), resolved: String::new(), efforts, ..Default::default() });
            }
        }
    }
    // The levels at large, for a model the list does not name: those any
    // model takes, in their order.
    for m in &out.models {
        for e in &m.efforts {
            if !out.efforts.iter().any(|c| c.key == e.key) {
                out.efforts.push(e.clone());
            }
        }
    }
    out.efforts.sort_by_key(|e| rank(&e.key));
    match config_of(config, MODE) {
        Some(m) => {
            for o in arr_of(m, "options") {
                let key = str_of(o, "value").to_string();
                if key.is_empty() {
                    continue;
                }
                let (word, line) = mode_words(&key);
                let label = match str_of(o, "name") {
                    "" => word,
                    n => n.to_string(),
                };
                let detail = match str_of(o, "description") {
                    "" => line.to_string(),
                    d => d.to_string(),
                };
                out.modes.push(Choice { key, label, detail, ..Default::default() });
            }
        }
        None => {
            for key in help_modes(help) {
                let (label, detail) = mode_words(&key);
                out.modes.push(Choice { key, label, detail: detail.into(), ..Default::default() });
            }
        }
    }
    out
}

/// The account's limits as `agy usage --json` reports them: a bucket a
/// group of models, named and kept by the group's name, its windows the
/// shorter first. `used` is what is spent of each, `1 -
/// remaining_fraction`; a window with no `reset_time` (one untouched)
/// resets at 0.
pub fn buckets_from(reply: &Value, now: f64) -> Vec<UsageBucket> {
    let data = reply.get("command").and_then(|c| c.get("data")).unwrap_or(&Value::Null);
    arr_of(data, "groups")
        .iter()
        .filter_map(|g| {
            let name = str_of(g, "name").to_string();
            let mut windows: Vec<UsageWindow> = arr_of(g, "buckets")
                .iter()
                .filter_map(|b| {
                    let minutes = window_minutes(str_of(b, "window"))?;
                    let remaining = b.get("remaining_fraction").and_then(Value::as_f64)?;
                    let resets_at = chrono::DateTime::parse_from_rfc3339(str_of(b, "reset_time")).map(|t| t.timestamp() as f64).unwrap_or(0.0);
                    Some(UsageWindow { minutes, used: (1.0 - remaining).clamp(0.0, 1.0), resets_at })
                })
                .collect();
            windows.sort_by_key(|w| w.minutes);
            (!name.is_empty() && !windows.is_empty()).then(|| UsageBucket { id: name.clone(), name, alias_of: String::new(), windows, at: now })
        })
        .collect()
}

/// A window's length in minutes, from the CLI's name for it: `5h`,
/// `weekly`, and the like.
fn window_minutes(window: &str) -> Option<u64> {
    let w = window.trim().to_ascii_lowercase();
    match w.as_str() {
        "hourly" => return Some(60),
        "daily" => return Some(1440),
        "weekly" => return Some(10080),
        "monthly" => return Some(43200),
        _ => {}
    }
    let unit = w.chars().last()?;
    let n: u64 = w[..w.len() - unit.len_utf8()].parse().ok()?;
    match unit {
        'm' => Some(n),
        'h' => Some(n * 60),
        'd' => Some(n * 1440),
        'w' => Some(n * 10080),
        _ => None,
    }
}

/// The account's limits, from `agy usage --json`. No model is called.
pub fn usage() -> Result<Vec<UsageBucket>, String> {
    let mut cmd = agy_command(&["usage", "--json"], "").map_err(|e| e.0)?;
    cmd.stdin(Stdio::null());
    let out = cmd.output().map_err(|e| format!("could not run agy usage: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let reply: Value = serde_json::from_str(text.trim()).map_err(|_| {
        let err = String::from_utf8_lossy(&out.stderr);
        match err.lines().map(str::trim).rfind(|l| !l.is_empty()) {
            Some(l) => l.to_string(),
            None => "agy usage said nothing".to_string(),
        }
    })?;
    if !matches!(str_of(&reply, "status"), "" | "SUCCESS") {
        return Err(format!("agy usage: {}", str_of(&reply, "status")));
    }
    Ok(buckets_from(&reply, now_secs()))
}

/// Which of the models the CLI's own setting names: by the name `agy models` gives it ("Gemini Carbon (High)"), or by one an earlier release wrote ("Gemini 4 Neon (High)"), which is its slug in words.
fn own_model(options: &Options, models: &[(String, String)], setting: &str) -> Option<usize> {
    let bare = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-").to_lowercase();
    let (slug, _) = models.iter().find(|(slug, name)| name == setting || *slug == bare(setting))?;
    let family = family_of(options, slug).map_or_else(|| slug.clone(), |(f, _)| f);
    options.models.iter().position(|m| m.key == family)
}

/// What a session in `cwd` can be set to, with no session made and no
/// model called: the models from `agy models`, and the modes and levels
/// from `agy --help`, which is where the CLI lists them without a session.
/// A session made only to ask (`session/new`, then `session/close`) would
/// leave its empty folder and database behind, and the CLI's own list of
/// conversations would carry it. The slash commands come with a session
/// (`available_commands_update`) and are not here.
pub fn catalog(cwd: &str) -> Result<Catalog, DriverError> {
    if crate::remote::is_remote(cwd) {
        return Err(DriverError("the Antigravity CLI is not driven on another computer yet".into()));
    }
    let mut cmd = agy_command(&["models"], cwd)?;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| DriverError(format!("could not run agy models: {e}")))?;
    crate::brief::note(&child);
    let out = child.wait_with_output().map_err(|e| DriverError(format!("could not run agy models: {e}")))?;
    let models = models_from_lines(&String::from_utf8_lossy(&out.stdout));
    if models.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let said = err.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("Fetching")).unwrap_or("agy models listed none");
        return Err(DriverError(said.to_string()));
    }
    let mut options = options_from(&models, &[], agy_help());
    // What a session starts on where none is picked is put first.
    let settings = std::fs::read_to_string(crate::paths::antigravity_home().join("settings.json")).unwrap_or_default();
    let theirs = serde_json::from_str::<Value>(&settings).ok().map(|v| str_of(&v, "model").to_string()).unwrap_or_default();
    if let Some(at) = own_model(&options, &models, &theirs) {
        options.models[..=at].rotate_right(1);
    }
    Ok(Catalog { commands: Vec::new(), options })
}

fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HELP: &str = "Usage of agy:\n  --effort                        Reasoning effort for the current CLI session (none|low|medium|high|xhigh|max)\n  --mode                          Set the agent execution mode for this session (accept-edits, auto, plan)\n  --model                         Model for the current CLI session\n";

    fn slugs() -> Vec<(String, String)> {
        models_from_lines(
            "gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-xhigh\tGemini 4 Neon (XHigh)\ngemini-4-neon-medium\tGemini 4 Neon (Medium)\ngemini-4-neon-low\tGemini 4 Neon (Low)\n\
             gemini-pro-orchestrator-neon\tOrchestrator (Neon)\ngemini-pro-orchestrator\tOrchestrator (Carbon)\n\
             claude-opus-5-5-low\tClaude Opus 5.5 (Low)\nclaude-opus-5-5-medium\tClaude Opus 5.5 (Medium)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)\n",
        )
    }

    /// `configOptions` as 1.5.28's `session/new` answers, cut to three
    /// families.
    fn config() -> Vec<Value> {
        serde_json::from_str::<Value>(
            r#"[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini 4 Neon"},{"value":"gemini-pro-orchestrator-neon","name":"Orchestrator (Neon)"},{"value":"gemini-pro-orchestrator","name":"Orchestrator (Carbon)"},{"value":"claude-opus-5-5","name":"Claude Opus 5.5"}]},
                {"id":"thought_level","name":"Thinking Level","category":"thought_level","type":"select","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"},{"value":"xhigh","name":"Extra"}]},
                {"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"default","options":[{"value":"default","name":"Default","description":"Ask before edits and commands, per your permission settings."},{"value":"accept-edits","name":"Accept edits","description":"Approve file edits in the workspace without asking."},{"value":"auto","name":"Auto","description":"Approve edits and safe commands; ask before irreversible actions."},{"value":"plan","name":"Plan","description":"Plan carefully before executing a task."}]}]"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
    }

    #[test]
    fn help_lists_its_values_split_on_bars_or_commas() {
        assert_eq!(help_list(HELP, "--effort"), ["none", "low", "medium", "high", "xhigh", "max"]);
        assert_eq!(help_list(HELP, "--mode"), ["accept-edits", "auto", "plan"]);
        assert!(help_list(HELP, "--model").is_empty());
        assert_eq!(help_modes(HELP), ["default", "accept-edits", "auto", "plan"]);
    }

    #[test]
    fn a_family_is_its_slugs_and_their_levels() {
        let o = options_from(&slugs(), &[], HELP);
        let keys: Vec<&str> = o.models.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["gemini-4-neon", "gemini-pro-orchestrator-neon", "gemini-pro-orchestrator", "claude-opus-5-5"]);
        assert_eq!(o.models[0].label, "Gemini 4 Neon");
        // In the order `--effort` lists them, not the list's.
        assert_eq!(o.efforts_for("gemini-4-neon").iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["low", "medium", "high", "xhigh"]);
        assert_eq!(o.efforts_for("gemini-4-neon")[3].label, "XHigh");
        // "Neon" in brackets is not a level.
        assert_eq!(o.models[1].label, "Orchestrator (Neon)");
        assert!(o.models[1].efforts.is_empty());
        assert_eq!(o.efforts_for("claude-opus-5-5").len(), 3);
        assert_eq!(o.modes.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["default", "accept-edits", "auto", "plan"]);
        assert_eq!(o.mode("plan").unwrap().detail, "Plan carefully before executing a task.");
    }

    #[test]
    fn a_sessions_config_options_name_the_choices() {
        let o = options_from(&slugs(), &config(), HELP);
        assert_eq!(o.models.len(), 4);
        assert_eq!(o.models[3].label, "Claude Opus 5.5");
        assert_eq!(o.efforts_for("claude-opus-5-5").iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["low", "medium", "high"]);
        assert!(o.efforts_for("gemini-pro-orchestrator").is_empty());
        assert_eq!(o.mode("accept-edits").unwrap().label, "Accept edits");
        // A slug the transcript names is a family and a level.
        assert_eq!(family_of(&o, "gemini-4-neon-xhigh"), Some(("gemini-4-neon".into(), "xhigh".into())));
        assert_eq!(family_of(&o, "gemini-pro-orchestrator-neon"), Some(("gemini-pro-orchestrator-neon".into(), String::new())));
        assert_eq!(family_of(&o, "gpt-9"), None);
    }

    /// `agy usage --json` from 1.5.28, cut to its groups.
    #[test]
    fn usage_is_a_bucket_a_group() {
        let v: Value = serde_json::from_str(r#"{"conversation_id":"","status":"SUCCESS","response":"…","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.9993,"reset_time":"2026-12-17T08:14:04Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.9975,"reset_time":"2026-12-10T13:14:04Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":1},{"id":"3p-5h","window":"5h","remaining_fraction":1}]}]}}}"#).unwrap();
        let b = buckets_from(&v, 9.0);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].id.as_str(), b[0].name.as_str(), b[0].at), ("Gemini Models", "Gemini Models", 9.0));
        assert_eq!(b[0].windows.iter().map(|w| w.minutes).collect::<Vec<_>>(), [300, 10080]);
        assert!((b[0].windows[0].used - 0.0025).abs() < 1e-9);
        assert_eq!(b[0].windows[0].resets_at, 1796908444.0);
        assert_eq!((b[1].windows[0].used, b[1].windows[0].resets_at), (0.0, 0.0));
        assert!(buckets_from(&json!({"status": "SUCCESS"}), 0.0).is_empty());
    }

    #[test]
    fn the_clis_own_model_is_found_by_either_name() {
        let models: Vec<(String, String)> = [("gemini-4-neon-high", "Gemini Neon (High)"), ("gemini-4-neon-low", "Gemini Neon (Low)"), ("gemini-4-carbon-high", "Gemini Carbon (High)")].map(|(a, b)| (a.into(), b.into())).into();
        let o = options_from(&models, &[], HELP);
        assert_eq!(own_model(&o, &models, "Gemini Carbon (High)"), Some(1));
        assert_eq!(own_model(&o, &models, "Gemini 4 Neon (High)"), Some(0));
        assert_eq!(own_model(&o, &models, ""), None);
    }

    #[test]
    fn a_window_is_named_by_its_length() {
        assert_eq!(window_minutes("5h"), Some(300));
        assert_eq!(window_minutes("weekly"), Some(10080));
        assert_eq!(window_minutes("30d"), Some(43200));
        assert_eq!(window_minutes("soon"), None);
        assert_eq!(window_minutes(""), None);
    }

}
