//! A headless Claude Code child the app drives.
//!
//! ```text
//! claude -p --input-format stream-json --output-format stream-json \
//!        --permission-prompt-tool stdio [--resume <id> | --session-id <id>]
//! ```
//!
//! One child per driven session, kept alive between turns and closed after
//! `idle_min` of silence; the next message starts it again with `--resume` on
//! the same id, so the transcript is one file throughout. The driver only
//! writes *into* a session. Everything shown still comes from the transcript.
//!
//! What Claude Code does on that wire (checked against 2.1.272):
//!
//! - `system/init` is emitted at the start of every turn: `model`,
//!   `permissionMode`, `slash_commands`, `skills`, `agents`, `tools`.
//! - stdin stays open across turns. Each user frame is one turn ending in a
//!   `result` frame.
//! - `control_request` from us: `initialize` (answers with the command
//!   catalog, the `models` on offer with each one's effort levels, and
//!   `current_permission_mode`), `set_permission_mode`, `set_model`,
//!   `interrupt`.
//! - `control_request` from the child: `can_use_tool` with `tool_name`,
//!   `input`, `tool_use_id`. Only with `--permission-prompt-tool stdio`;
//!   silence is a deny because there is no terminal to fall back to.
//! - A mode change writes no `permission-mode` row; the next user row carries
//!   `permissionMode` instead.
//! - Never `--bare`: it reads auth only from `ANTHROPIC_API_KEY`, never the
//!   keychain, which breaks subscription users.
//!
//! None of this is a public API. `TESTED_CLAUDE_VERSION` is the release the
//! wire was last checked against; a newer Claude Code is noted on stderr at
//! start, not refused, and `frames_from_the_recorded_wire` below keeps the
//! parser honest against frames recorded from that release.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::json::*;
use crate::model::AgentId;
use crate::options::{humanize, Catalog, Choice, ModelChoice, Options};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// What an agent asks that the window has no card of its own for: the
/// agent's terminal, which has it too, is where it is answered. The
/// input's `message` says what was asked, where the agent said.
pub const TERMINAL_ASK: &str = "terminal";

/// Leave to call a tool of an MCP server's: `server`, `tool`, and
/// `arguments` as words.
pub const MCP_TOOL_ASK: &str = "mcp_tool";

/// A page an MCP server asks the person to open (a sign-in): `server`,
/// `url`, `message`.
pub const OPEN_URL_ASK: &str = "open_url";
/// How long a permission card may sit unanswered before the child is told no.
pub const PERMISSION_TIMEOUT: Duration = Duration::from_secs(600);

/// The Claude Code release this wire was last checked against.
pub const TESTED_CLAUDE_VERSION: &str = "2.1.283";

/// What a session with no model asked for is said to run, in the window's
/// language where it draws it.
pub const DEFAULT_MODEL: &str = "Default model";

/// What to call a model that is not on the list Claude Code hands out
/// (`Options::model`), from its name alone. Claude Code reports the full id in
/// `system/init` (`claude-opus-5-5`, `claude-haiku-4-5-20251001`,
/// `claude-3-5-sonnet-20241022`) and takes the family alias on the wire
/// (`opus`, `opus[1m]`); both read as "Opus 5.5", "Haiku 4.5", "Sonnet
/// 3.5", "Opus" and "Opus 1M". The version is the run of one- or two-digit
/// numbers next to the family name; a date stamp is longer and dropped.
pub fn model_label(model: &str) -> String {
    let m = model.trim();
    if m.is_empty() || m == "default" {
        return DEFAULT_MODEL.into();
    }
    let (m, long_context) = match m.strip_suffix("[1m]") {
        Some(base) => (base, true),
        None => (m, false),
    };
    // A Codex model its list does not name, written as the list writes
    // the ones it does: "GPT-5.6-Terra".
    if let Some(rest) = m.strip_prefix("gpt-") {
        let parts: Vec<String> = rest
            .split('-')
            .map(|p| {
                let mut c = p.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            })
            .collect();
        return format!("GPT-{}", parts.join("-"));
    }
    let body = m.strip_prefix("claude-").unwrap_or(m);
    let mut family = String::new();
    let mut version: Vec<&str> = Vec::new();
    for part in body.split('-') {
        let numeric = !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
        if numeric {
            if part.len() <= 2 {
                version.push(part);
            }
        } else if family.is_empty() {
            let mut c = part.chars();
            family = match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            };
        }
    }
    if family.is_empty() {
        family = m.to_string();
    }
    let mut out = family;
    if !version.is_empty() {
        out.push(' ');
        out.push_str(&version.join("."));
    }
    if long_context {
        out.push_str(" 1M");
    }
    out
}

/// Claude Code's words for a permission mode. The wire names its modes
/// and says nothing more of them (`claude --help` lists the names,
/// `initialize` the one in force), so a name known here gets the title
/// Claude Code's own terminal gives it and a line on what it does. A name
/// this build has not met is made readable and offered all the same: the
/// list is the agent's, these are only the words for it.
pub fn mode_words(key: &str) -> (String, &'static str) {
    let (label, detail) = match key {
        "default" | "manual" => ("Manual", "Asks before each tool that needs permission."),
        "acceptEdits" => ("Accept edits", "File edits go through; commands still ask."),
        "plan" => ("Plan", "Reads and plans; writes nothing until the plan is approved."),
        "auto" => ("Auto", "Claude Code decides what is safe to run, and asks about the rest."),
        "bypassPermissions" => ("Bypass permissions", "Nothing asks; nothing is held."),
        "dontAsk" => ("Don't ask", "Anything not already allowed is denied without asking."),
        // Codex's modes have other names, so a line in a conversation of
        // its can be worded without asking whose it is.
        "read-only" | "workspace" | crate::codex::ASK | "danger-full-access" => return crate::codex::mode_words(key),
        _ => return (humanize(key), ""),
    };
    (label.into(), detail)
}

/// The same for an effort level, which the wire also only names.
pub fn effort_words(key: &str) -> (String, &'static str) {
    let detail = match key {
        "low" => "Quick answers, little deliberation.",
        "medium" => "Balanced reasoning for everyday work.",
        "high" => "Deeper reasoning on harder problems.",
        "xhigh" => "Very deep reasoning; slower.",
        "max" => "Deepest reasoning; may overthink. For the hardest tasks.",
        _ => "",
    };
    (if key == "xhigh" { "Extra high".into() } else { humanize(key) }, detail)
}

/// The color Claude Code's terminal names a mode in, at the foot of its
/// prompt: each mode has a theme color (`inactive` for manual,
/// `planMode`, `autoAccept` for accept edits, `warning` for auto, `error`
/// for bypass and don't ask; read out of the 2.1.289 binary with the
/// light and dark themes' values). None for a mode not met, which the
/// window colors by its place on the list.
pub fn mode_color(key: &str) -> Option<[u32; 2]> {
    Some(match key {
        "default" | "manual" => [0x666666, 0x999999],
        "plan" => [0x006666, 0x48968C],
        "acceptEdits" => [0x8700FF, 0xAF87FF],
        "auto" => [0x966C1E, 0xFFC107],
        "bypassPermissions" | "dontAsk" => [0xAB2B3F, 0xFF6B80],
        _ => return None,
    })
}

fn mode_choice(key: &str) -> Choice {
    // `--help` calls the default mode "manual"; the wire and the
    // transcript call it "default", and take either.
    let key = if key == "manual" { "default" } else { key };
    let (label, detail) = mode_words(key);
    Choice { key: key.into(), label, detail: detail.into(), color: mode_color(key), spectrum: Vec::new() }
}

/// The color Claude Code's `/effort` slider names a level in: its table
/// of levels gives each a theme color (`warning` for low, `success` for
/// medium, `permission` for high, `autoAccept` shimmering for xhigh;
/// read out of the 2.1.289 binary with the light and dark themes'
/// values). Max has none of its own: it is drawn as a moving rainbow
/// (`effort_spectrum`).
pub fn effort_color(key: &str) -> Option<[u32; 2]> {
    Some(match key {
        "low" => [0x966C1E, 0xFFC107],
        "medium" => [0x2C7A39, 0x4EBA65],
        "high" => [0x5769F7, 0xB1B9F9],
        "xhigh" => [0x8700FF, 0xAF87FF],
        _ => return None,
    })
}

/// Claude Code's light theme and its dark one, side by side: every named
/// color the two give different or equal shades of, light then dark,
/// read out of the 2.1.290 binary (the `light` and `dark` tables; the
/// daltonized and ANSI themes are left out).
const THEME_PAIRS: &[[u32; 2]] = &[
    [0xD77757, 0xD77757], // claude
    [0xF59575, 0xEB9F7F], // claudeShimmer
    [0x5769F7, 0x93A5FF], // claudeBlue_FOR_SYSTEM_SPINNER
    [0x7587FF, 0xB1C3FF], // claudeBlueShimmer_FOR_SYSTEM_SPINNER
    [0x5769F7, 0xB1B9F9], // permission
    [0x899BFF, 0xCFD7FF], // permissionShimmer
    [0x006666, 0x48968C], // planMode
    [0x4782C8, 0x4782C8], // ide
    [0x8A8A8A, 0x888888], // promptBorder
    [0xB7B7B7, 0xA6A6A6], // promptBorderShimmer
    [0x666666, 0x999999], // inactive
    [0x8E8E8E, 0xC1C1C1], // inactiveShimmer
    [0xAFAFAF, 0x505050], // subtle
    [0x0000FF, 0xB1B9F9], // remember
    [0x009999, 0x00CCCC], // background
    [0x2C7A39, 0x4EBA65], // success
    [0xAB2B3F, 0xFF6B80], // error
    [0x966C1E, 0xFFC107], // warning
    [0x8700FF, 0xAF87FF], // merged
    [0xC89E50, 0xFFDF39], // warningShimmer
    [0x69DB7C, 0x225C2B], // diffAdded
    [0xFFA8B4, 0x7A2936], // diffRemoved
    [0xC7E1CB, 0x47584A], // diffAddedDimmed
    [0xFDD2D8, 0x69484D], // diffRemovedDimmed
    [0x2F9D44, 0x38A660], // diffAddedWord
    [0xD1454B, 0xB3596B], // diffRemovedWord
    [0xDC2626, 0xDC2626], // red_FOR_SUBAGENTS_ONLY
    [0x6A9BCC, 0x6A9BCC], // blue_FOR_SUBAGENTS_ONLY
    [0x16A34A, 0x16A34A], // green_FOR_SUBAGENTS_ONLY
    [0xCA8A04, 0xCA8A04], // yellow_FOR_SUBAGENTS_ONLY
    [0x827DBD, 0x827DBD], // purple_FOR_SUBAGENTS_ONLY
    [0xD97757, 0xD97757], // orange_FOR_SUBAGENTS_ONLY
    [0xC46686, 0xC46686], // pink_FOR_SUBAGENTS_ONLY
    [0x0891B2, 0x0891B2], // cyan_FOR_SUBAGENTS_ONLY
    [0xFBBC04, 0xFBBC04], // chromeYellow
    [0x272F6F, 0x505370], // rate_limit_empty
    [0xFF6A00, 0xFF7814], // fastMode
    [0xFF9632, 0xFFA546], // fastModeShimmer
    [0x2563EB, 0x7AB4E8], // briefLabelYou
    [0xEB5F57, 0xEB5F57], // rainbow_red
    [0xF58B57, 0xF58B57], // rainbow_orange
    [0xFAC35F, 0xFAC35F], // rainbow_yellow
    [0x91C882, 0x91C882], // rainbow_green
    [0x82AADC, 0x82AADC], // rainbow_blue
    [0x9B82C8, 0x9B82C8], // rainbow_indigo
    [0xC882B4, 0xC882B4], // rainbow_violet
    [0xFA9B93, 0xFA9B93], // rainbow_red_shimmer
    [0xFFB989, 0xFFB989], // rainbow_orange_shimmer
    [0xFFE19B, 0xFFE19B], // rainbow_yellow_shimmer
    [0xB9E6B4, 0xB9E6B4], // rainbow_green_shimmer
    [0xB4CDF0, 0xB4CDF0], // rainbow_blue_shimmer
    [0xC3B4E6, 0xC3B4E6], // rainbow_indigo_shimmer
    [0xE6B4D2, 0xE6B4D2], // rainbow_violet_shimmer
];

/// A color read off a terminal's screen, as Claude Code's two themes
/// have it: light, then dark. The screen is in whichever theme that
/// Claude Code is set to, which need not be the window's appearance, so
/// a color found on either side of a pair is answered with the pair and
/// the window takes its own side. Where a shade is on more than one
/// pair, the first listed wins.
pub fn theme_pair(color: u32) -> Option<[u32; 2]> {
    THEME_PAIRS.iter().find(|p| p[1] == color).or_else(|| THEME_PAIRS.iter().find(|p| p[0] == color)).copied()
}

/// The rainbow Claude Code draws "max" in, as its theme lists it.
pub fn effort_spectrum(key: &str) -> Vec<u32> {
    if key == "max" { vec![0xEB5F57, 0xF58B57, 0xFAC35F, 0x91C882, 0x82AADC, 0x9B82C8, 0xC882B4] } else { Vec::new() }
}

fn effort_choice(key: &str) -> Choice {
    let (label, detail) = effort_words(key);
    Choice { key: key.into(), label, detail: detail.into(), color: effort_color(key), spectrum: effort_spectrum(key) }
}

/// The values `claude --help` lists for `option`, in its order:
/// `(choices: "acceptEdits", "auto", …)` for `--permission-mode`,
/// `(low, medium, high, xhigh, max)` for `--effort`. The description runs
/// over several lines, up to the next option. Empty when the option is
/// not there or its brackets hold a sentence instead of a list.
pub fn help_values(help: &str, option: &str) -> Vec<String> {
    let mut text = String::new();
    let mut inside = false;
    for line in help.lines() {
        let t = line.trim_start();
        if inside {
            if t.starts_with('-') {
                break;
            }
            text.push(' ');
            text.push_str(t);
        } else if t.starts_with(option) && t[option.len()..].starts_with([' ', '=', ',']) {
            inside = true;
            text.push_str(t);
        }
    }
    let Some(open) = text.rfind('(') else { return Vec::new() };
    let Some(close) = text[open..].find(')') else { return Vec::new() };
    let list = text[open + 1..open + close].trim();
    let list = list.strip_prefix("choices:").unwrap_or(list);
    let values: Vec<String> = list.split(',').map(|v| v.trim().trim_matches(['"', '\'']).to_string()).collect();
    let word = |v: &String| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if values.iter().all(word) { values } else { Vec::new() }
}

/// `claude --help`, read once: the only place Claude Code lists its
/// permission modes.
fn claude_help() -> &'static str {
    static HELP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HELP.get_or_init(|| {
        let Some(binary) = claude_binary() else { return String::new() };
        let mut cmd = crate::process::command(binary);
        cmd.arg("--help").env_clear();
        for (k, v) in child_env() {
            cmd.env(k, v);
        }
        cmd.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
    })
}

/// What Claude Code offers a session, from its own answers: the models,
/// each with the effort levels it takes, are the `models` of an
/// `initialize` reply (`value`, `displayName`, `description`,
/// `resolvedModel`, `supportedEffortLevels`; checked against 2.1.289,
/// twelve models here), and the modes and the effort levels at large are
/// what `--help` lists for `--permission-mode` and `--effort`. No request
/// lists the modes: `set_permission_mode` only takes one or refuses it.
pub fn options_from(reply: &Value, help: &str) -> Options {
    // Said of the models that have it; an older one says it of none.
    let auto = |m: &Value| m.get("supportsAutoMode").and_then(Value::as_bool) == Some(true);
    let says_auto = arr_of(reply, "models").iter().any(auto);
    let mut options = Options {
        modes: help_values(help, "--permission-mode").iter().map(|k| mode_choice(k)).collect(),
        efforts: help_values(help, "--effort").iter().map(|k| effort_choice(k)).collect(),
        ..Default::default()
    };
    for m in arr_of(reply, "models") {
        let key = str_of(m, "value");
        if key.is_empty() {
            continue;
        }
        let label = str_of(m, "displayName");
        options.models.push(ModelChoice {
            key: key.into(),
            label: if label.is_empty() { model_label(key) } else { label.into() },
            detail: str_of(m, "description").into(),
            resolved: str_of(m, "resolvedModel").into(),
            efforts: arr_of(m, "supportedEffortLevels").iter().filter_map(Value::as_str).map(effort_choice).collect(),
            no_auto: says_auto && !auto(m),
            ..Default::default()
        });
    }
    if options.models.iter().any(|m| m.key == "default") {
        options.default_model = "default".into();
    }
    options
}

/// The first release that begins a session in auto by itself. One older on
/// another computer is not asked for it: a release with no such mode ends at
/// once on the word.
const AUTO_SINCE: &str = "2.1.228";

/// Whether a Claude Code of this version has the automatic mode.
pub fn has_auto(version: &str) -> bool {
    version_cmp(version, AUTO_SINCE) != std::cmp::Ordering::Less
}

/// What Claude Code's own settings say of the mode a session begins in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnMode {
    /// `permissions.defaultMode`, by its name on the wire; empty for none.
    pub mode: String,
    /// `disableAutoMode`: there is no automatic mode.
    pub no_auto: bool,
}

/// The settings' word on the mode, `files` in the order they win in, each
/// with whether it is the folder's: a folder's may not name a mode that asks
/// less than its reader would (auto, bypass), and is passed over there.
pub fn own_mode_from(files: &[(bool, Value)]) -> OwnMode {
    let permissions = |v: &Value, key: &str| v.get("permissions").map(|p| str_of(p, key).to_string()).unwrap_or_default();
    let named = files.iter().find_map(|(folders, v)| {
        let mode = permissions(v, "defaultMode");
        (!mode.is_empty() && !(*folders && matches!(mode.as_str(), "auto" | "bypassPermissions"))).then_some(mode)
    });
    OwnMode {
        mode: named.map(|m| if m == "manual" { "default".into() } else { m }).unwrap_or_default(),
        no_auto: files.iter().any(|(_, v)| permissions(v, "disableAutoMode") == "disable" || str_of(v, "disableAutoMode") == "disable"),
    }
}

/// The same read from this computer's files, for a session in `cwd`: the
/// organization's, the folder's two, the person's.
pub fn own_mode(cwd: &str) -> OwnMode {
    let managed = if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode/managed-settings.json"
    } else if cfg!(windows) {
        r"C:\Program Files\ClaudeCode\managed-settings.json"
    } else {
        "/etc/claude-code/managed-settings.json"
    };
    let mut files = vec![(false, PathBuf::from(managed))];
    if !cwd.is_empty() {
        let folder = Path::new(cwd).join(".claude");
        files.extend([(true, folder.join("settings.local.json")), (true, folder.join("settings.json"))]);
    }
    files.push((false, crate::paths::claude_home().join("settings.json")));
    let read: Vec<(bool, Value)> = files.into_iter().filter_map(|(folders, path)| Some((folders, crate::paths::read_json(&path)?))).collect();
    own_mode_from(&read)
}

/// The permission mode a terminal session's screen shows. Claude Code
/// names the mode at the foot of its prompt ("manual mode on" for the
/// default, "plan mode on (shift+tab to cycle)", "accept edits on"; read
/// off 2.1.288), and that footer is the only place a terminal session
/// says which mode ⇧Tab landed on before its next prompt row. The footer
/// uses the mode's title, so each of `modes` is looked for by its own
/// label, the longest that fits. `text` is what the terminal is showing;
/// only its last lines are read, so a conversation that mentions a mode
/// higher up is not taken for the footer. None when the footer is not
/// there, under a dialog, say.
pub fn mode_on_screen(text: &str, modes: &[Choice]) -> Option<String> {
    let plain = |s: &str| s.to_lowercase().replace(['\'', '’'], "");
    text.lines().rev().filter(|l| !l.trim().is_empty()).take(3).find_map(|line| {
        let line = plain(line);
        modes
            .iter()
            .map(|m| (plain(&m.label), m))
            .filter(|(words, _)| !words.is_empty() && (line.contains(&format!("{words} mode on")) || line.contains(&format!("{words} on"))))
            .max_by_key(|(words, _)| words.len())
            .map(|(_, m)| m.key.clone())
    })
}

/// What a terminal session says it is doing while a turn runs: Claude
/// Code's line over its prompt, "✳ Embellishing… (13s · ↓ 1.0k tokens)",
/// a mark that turns, a word in the agent's color and the turn's
/// figures in gray.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Working {
    /// The word, with its ellipsis: "Embellishing…".
    pub verb: String,
    /// The color the terminal draws the mark in, `0xRRGGBB`, when the
    /// screen was read with its colors. The word itself shimmers a
    /// shade lighter and back, so the mark's is the steady one.
    pub color: Option<u32>,
    /// What follows the word, as written, each stretch with its color.
    pub detail: Vec<(String, Option<u32>)>,
}

/// The marks Claude Code's spinner turns through (2.1.289).
const SPINNER_MARKS: &[char] = &['·', '✢', '✳', '✶', '✻', '✽', '*'];

/// The working line on a terminal session's screen, read off 2.1.289 in
/// Kaku: the last line that is one of the spinner's marks, a space, and
/// words ending in "…", with or without a bracket of figures after it.
/// A finished turn's line ("✻ Brewed for 11s") has no ellipsis, a tool
/// call's line begins with another mark, and only the foot of the
/// screen is read, so nothing the conversation quotes is taken for it.
/// `text` may carry the terminal's color sequences (`cli get-text
/// --escapes`) or be plain.
pub fn working_on_screen(text: &str) -> Option<Working> {
    text.lines().rev().filter(|l| !strip_sgr(l).trim().is_empty()).take(14).find_map(|line| {
        let spans = sgr_spans(line.trim_end_matches('\r'));
        let plain: String = spans.iter().map(|(t, _)| t.as_str()).collect();
        let mut chars = plain.chars();
        let mark = chars.next()?;
        if !SPINNER_MARKS.contains(&mark) || chars.next() != Some(' ') {
            return None;
        }
        let rest = chars.as_str();
        let end = rest.find('…')? + '…'.len_utf8();
        let verb = &rest[..end];
        if verb.contains(['(', ')']) || !verb.chars().next()?.is_alphabetic() {
            return None;
        }
        // The stretches after the word, by the byte they start at.
        let from = mark.len_utf8() + 1 + end;
        // The bracket's grays pulse a shade as the word does; one gray.
        let gray = |c: Option<u32>| c.is_some_and(|v| (v >> 16) & 0xff == (v >> 8) & 0xff && (v >> 8) & 0xff == v & 0xff);
        let mut detail: Vec<(String, Option<u32>)> = Vec::new();
        let mut at = 0;
        for (t, c) in &spans {
            let start = at;
            at += t.len();
            if at <= from {
                continue;
            }
            let t = &t[from.saturating_sub(start).min(t.len())..];
            let blank = t.trim().is_empty();
            match detail.last_mut() {
                Some((last, lc)) if *lc == *c || blank || (gray(*lc) && gray(*c)) => last.push_str(t),
                _ if blank => {}
                _ => detail.push((t.to_string(), *c)),
            }
        }
        if let Some((first, _)) = detail.first_mut() {
            *first = first.trim_start().to_string();
        }
        if let Some((last, _)) = detail.last_mut() {
            *last = last.trim_end().to_string();
        }
        detail.retain(|(t, _)| !t.is_empty());
        Some(Working { verb: verb.to_string(), color: spans.first().and_then(|(_, c)| *c), detail })
    })
}

/// A dialog Claude Code holds a terminal session on: a question of its
/// own (`AskUserQuestion`), the review before the answers go, or an
/// approval. None of it is in the transcript until it is answered
/// (2.1.289 writes the assistant row with the call only then), so the
/// screen is the one place it can be read while it waits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dialog {
    /// The questions as tabs, when there are several: the header of each
    /// and whether it has an answer. The last, "Submit", is the review.
    pub tabs: Vec<(String, bool)>,
    /// The tab showing, when the screen was read with its colors: the
    /// terminal sets it on a ground of its own. The review is the last.
    pub current: Option<usize>,
    /// What is asked, as the lines over the choices. In the review an
    /// answer's line begins with "→ ".
    pub body: Vec<String>,
    pub options: Vec<DialogOption>,
    /// The choices are ticked, several at once, and Tab moves on.
    pub multi: bool,
    /// A question whose choices each come with a picture in text: the
    /// lines of the one the pointer is on. The terminal lays such a
    /// question out in two columns, and there a digit moves the pointer
    /// to a choice and Return takes it.
    pub preview: Option<Vec<String>>,
    /// A digit only moves the pointer to a choice, and Return takes it.
    pub confirm: bool,
    /// Leave is asked for something: the last line of `body` is what is
    /// asked, and the lines before it are what for (the command, the
    /// change). Set where the CLI's words do not say so by themselves
    /// (`asks_leave`).
    pub approval: bool,
}

impl Dialog {
    /// Whether it asks for the go-ahead on a plan of Claude Code's:
    /// "Claude has written up a plan and is ready to execute. Would you
    /// like to proceed?" (2.1.296), or the last of that alone under the
    /// plan (2.1.357), told by its choice.
    pub fn asks_plan(&self) -> bool {
        self.body.iter().any(|l| l.contains("written up a plan")) || self.body.last().is_some_and(|l| l.ends_with("Would you like to proceed?")) && self.options.iter().any(DialogOption::takes_words)
    }

    /// Whether it asks the person's leave, whose choices are a yes and a
    /// no: Claude Code's "Do you want to…", and what another CLI's reader
    /// says is one.
    pub fn asks_leave(&self) -> bool {
        self.approval || self.body.last().is_some_and(|l| l.starts_with("Do you want"))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogOption {
    /// The digit that picks it.
    pub n: u32,
    pub label: String,
    /// The lines under it: what the choice means, or the rest of a long
    /// label.
    pub detail: String,
    /// Ticked or not, on a question that takes several.
    pub checked: Option<bool>,
    /// The terminal's pointer is on it.
    pub cursor: bool,
}

impl DialogOption {
    /// A choice that is a field for words of the person's own: "Type
    /// something" under a question, "Tell Claude what to change" under a
    /// plan.
    pub fn takes_words(&self) -> bool {
        self.label.starts_with("Type something") || self.label.starts_with("Tell Claude what to change")
    }
}

/// The dialog on a terminal session's screen, read off 2.1.289: under a
/// rule, the tabs when there are several questions ("← ☐ Fruit ☒ Colors
/// ✔ Submit →"), the question, the numbered choices each with its lines
/// of description under it, and at the foot "Enter to select · … · Esc
/// to cancel"; an approval has its command over "Do you want to
/// proceed?" and "Esc to cancel · Tab to amend"; the question a cold
/// resume asks (2.1.312, "Resume this conversation?") ends "Enter to
/// confirm · Esc to resume". A digit picks a choice
/// (on a question that takes several it ticks it, and Tab moves on), so
/// the number is what a click in the window sends. None when the foot
/// of the screen is the prompt, not a dialog.
pub fn dialog_on_screen(text: &str) -> Option<Dialog> {
    // A picker's own rule (the rewind's, 2.1.341) is a bar of "▔" over it.
    let is_rule = |l: &str| is_rule(l) || is_bar(l);
    // The colors are read for one thing, the tab that is showing.
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let lines: Vec<&str> = plain.iter().map(|l| l.trim_end()).collect();
    let mut end = lines.iter().rposition(|l| !l.trim().is_empty())? + 1;
    // A session with a name has a rule under the dialog that carries
    // it, the last thing on the screen. It is the screen's frame and no
    // part of the dialog: taken for the dialog's own last rule, only
    // "Chat about this" was read and the question was not seen at all.
    // The prompt ends in a rule too, with its line straight under
    // another; that one is left, and is no dialog.
    if is_rule(lines[end - 1]) {
        let mut above = lines[..end - 1].iter().rev().filter(|l| !l.trim().is_empty());
        let prompt = above.next().is_some_and(|l| l.trim_start().starts_with('❯')) && above.next().is_some_and(|l| is_rule(l));
        if !prompt {
            end = lines[..end - 1].iter().rposition(|l| !l.trim().is_empty())? + 1;
        }
    }
    let option = |l: &str| -> Option<(u32, Option<bool>, String)> {
        let t = l.trim_start().trim_start_matches('❯').trim_start();
        let dot = t.find('.')?;
        let n: u32 = t[..dot].parse().ok()?;
        let rest = t[dot + 1..].strip_prefix(' ')?.trim();
        let (checked, label) = match rest {
            r if r.starts_with("[ ]") => (Some(false), r[3..].trim()),
            r if r.starts_with('[') && r.chars().nth(2) == Some(']') => (Some(true), r[r.char_indices().nth(3).map(|(i, _)| i).unwrap_or(r.len())..].trim()),
            r => (None, r),
        };
        (!label.is_empty()).then(|| (n, checked, label.to_string()))
    };
    // The prompt's own foot is a rule, the input, a rule: no dialog.
    let rules: Vec<usize> = (0..end).rev().filter(|i| is_rule(lines[*i])).take(2).collect();
    let last = *rules.first()?;
    // The rule over "Chat about this" is inside the dialog: when only
    // one choice follows the last rule, the dialog began at the one
    // before it. Between two rules after "❯" (or "!") is the prompt, and
    // a list there is the person's own, being typed or on its way: read
    // as choices, a message with one was never sent, its Return held back
    // for the question to be answered.
    let after = lines[last + 1..end].iter().filter(|l| option(l).is_some()).count();
    let prompt = |rule: usize| is_input(&lines, rule);
    let start = match rules.get(1) {
        Some(prev) if after <= 1 && !prompt(*prev) && lines[prev + 1..last].iter().any(|l| option(l).is_some()) => *prev,
        _ => last,
    };
    let mut d = Dialog::default();
    // Choices with previews stand at the left of a box that holds the
    // preview of the one the pointer is on (2.1.294): "┌──┐" on the
    // first choice's line, the box's rows beside the others, and a line
    // about notes under it. The column the box begins in is where a
    // line stops being about the choices.
    let cut = |l: &str, col: usize| -> (String, String) { (l.chars().take(col).collect(), l.chars().skip(col).collect()) };
    let boxed = lines[start + 1..end].iter().enumerate().find_map(|(at, l)| {
        let col = l.chars().position(|c| c == '┌')?;
        let top = cut(l, col).1;
        (col > 0 && top.trim_end().ends_with('┐') && top.trim_end().chars().skip(1).take_while(|c| *c == '─').count() + 2 == top.trim_end().chars().count()).then_some((at, col))
    });
    let (mut in_box, mut past_box) = (false, false);
    for (at, l) in lines[start + 1..end].iter().enumerate() {
        let left;
        let l: &str = match boxed {
            // Under the box a line is whole again, but for the one
            // about notes, which stands in the box's column.
            Some((_, col)) if past_box => {
                if !l.trim().is_empty() && cut(l, col).0.trim().is_empty() {
                    continue;
                }
                l
            }
            Some((top, col)) if at >= top => {
                let (a, right) = cut(l, col);
                let right = right.trim_end();
                if at == top {
                    in_box = true;
                    d.preview = Some(Vec::new());
                } else if right.starts_with('└') {
                    (in_box, past_box) = (false, true);
                } else if in_box {
                    let row = right.strip_prefix('│').unwrap_or(right);
                    let row = row.strip_suffix('│').unwrap_or(row);
                    d.preview.get_or_insert_with(Vec::new).push(row.strip_prefix(' ').unwrap_or(row).trim_end().to_string());
                }
                left = a;
                left.trim_end()
            }
            _ => l,
        };
        let t = l.trim();
        if t.is_empty() || is_rule(l) || t.chars().all(|c| c == '╌') || t.contains("Esc to ") || t.contains("esc to ") || t.starts_with("shift+tab to approve") {
            continue;
        }
        // The tabs, two ways: "← ☐ Fruit ☒ Colors ✔ Submit →" (2.1.289),
        // and "Ask  Fruit ✔  Color  Submit" (2.1.345), "Ask" a word of
        // the row's own, a tick after a tab answered. The one showing is
        // on a ground of its own (reversed, in the later).
        let parts: Vec<&str> = t.split("  ").map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        let boxed = t.contains('☐') || t.contains('☒');
        let ticked = parts.len() >= 2 && parts.last().map(|p| p.trim_end_matches('✔').trim()) == Some("Submit");
        if d.options.is_empty() && d.body.is_empty() && (boxed || ticked) {
            for part in &parts {
                let name = part.trim_start_matches(['☐', '☒', '✔', '←', '→']).trim_end_matches('✔').trim();
                let tab = if boxed { part.starts_with(['☐', '☒', '✔']) } else { name != "Ask" };
                if !name.is_empty() && tab {
                    d.tabs.push((name.to_string(), part.starts_with('☒') || (!boxed && part.ends_with('✔'))));
                }
            }
            let lit = lit_text(styled[start + 1 + at]);
            d.current = d.tabs.iter().position(|(name, _)| !lit.is_empty() && lit.trim() == name.as_str()).or_else(|| d.tabs.iter().position(|(name, _)| !lit.is_empty() && lit.contains(name.as_str())));
            continue;
        }
        // The review (2.1.345) says each answer as "Fruit:  Apple" under
        // no heading of its own: read as the earlier review was, its
        // question and then its answer behind an arrow.
        if d.options.is_empty() && !d.tabs.is_empty() && d.current == Some(d.tabs.len() - 1) {
            if let Some((q, a)) = t.split_once(':').filter(|(q, a)| !a.trim().is_empty() && d.tabs.iter().any(|(n, _)| n == q.trim())) {
                if d.body.is_empty() {
                    d.body.push("Review your answers".into());
                }
                d.body.push(q.trim().to_string());
                d.body.push(format!("→ {}", a.trim()));
                continue;
            }
        }
        if let Some((n, checked, label)) = option(l) {
            d.multi |= checked.is_some();
            d.options.push(DialogOption { n, label, detail: String::new(), checked, cursor: l.trim_start().starts_with('❯') });
            continue;
        }
        // An answer under review keeps its arrow, which is how the
        // review tells it from its question.
        let answer = t.starts_with('→');
        let t = t.trim_start_matches(['│', '●', '→']).trim();
        let t = if answer && d.options.is_empty() { format!("→ {t}") } else { t.to_string() };
        let t = t.as_str();
        match d.options.last_mut() {
            // "Submit" under a question that takes several is the same
            // as moving on with Tab.
            Some(_) if t == "Submit" => {}
            // Beside a preview a choice has no description: what stands
            // under it is the rest of its label, and "Chat about this"
            // is the dialog's own, with no digit to send.
            Some(_) if d.preview.is_some() && (t.is_empty() || t == "Chat about this") => {}
            Some(o) if d.preview.is_some() => {
                o.label.push(' ');
                o.label.push_str(t);
            }
            Some(o) => {
                if !o.detail.is_empty() {
                    o.detail.push(' ');
                }
                o.detail.push_str(t);
            }
            None if !t.is_empty() => d.body.push(t.to_string()),
            None => {}
        }
    }
    // Leave has no words under a choice but the rest of its own, broken
    // over the screen's rows.
    if d.asks_leave() {
        for o in d.options.iter_mut().filter(|o| !o.detail.is_empty()) {
            o.label = format!("{} {}", o.label, std::mem::take(&mut o.detail));
        }
    }
    (!d.options.is_empty() && !d.body.is_empty()).then_some(d)
}

/// What Claude Code's rewind shows on a terminal session's screen
/// (`/rewind`, or Escape twice; 2.1.341), under a bar of "▔" headed
/// "Rewind".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindScreen {
    /// The messages since the last compaction, oldest first, each as its
    /// line in the list (cut short with "…"), and the one the pointer is
    /// on; none when it is on "(current)", the list's end.
    List { entries: Vec<String>, at: Option<usize> },
    /// How to rewind to one, after it was chosen: the message as the
    /// screen quotes it. The choices are a dialog (`dialog_on_screen`).
    Confirm { message: String },
}

/// The rewind on the screen, if it is there. In the list each message
/// has a line under it saying what it changed in the code ("No code
/// changes"), and the list scrolls, so the messages are told by where
/// they stand from the line the pointer is on, or from "(current)".
pub fn rewind_on_screen(text: &str) -> Option<RewindScreen> {
    let lines: Vec<String> = text.lines().map(|l| strip_sgr(l).trim().to_string()).collect();
    let head = lines.iter().rposition(|l| l == "Rewind")?;
    let rest: Vec<&str> = lines[head + 1..].iter().map(String::as_str).filter(|l| !l.is_empty()).collect();
    let (intro, rest) = rest.split_first()?;
    if intro.starts_with("Restore to the point before") {
        let quoted: Vec<&str> = rest.iter().take_while(|l| l.starts_with('│')).map(|l| l.trim_start_matches('│').trim()).collect();
        // Its last line says how long ago it was sent: "(20s ago)".
        let words = match quoted.split_last() {
            Some((last, before)) if last.starts_with('(') && last.ends_with(" ago)") => before,
            _ => &quoted[..],
        };
        let message = words.join(" ");
        return (!message.is_empty()).then_some(RewindScreen::Confirm { message });
    }
    if !intro.starts_with("Restore the code") {
        return None;
    }
    let items: Vec<(&str, bool)> = rest.iter().take_while(|l| !l.contains("to navigate")).map(|l| (l.trim_start_matches('❯').trim(), l.starts_with('❯'))).collect();
    let current = items.iter().position(|(t, _)| *t == "(current)");
    let anchor = items.iter().position(|(t, on)| *on && *t != "(current)").or(current)?;
    let entries: Vec<(&str, bool)> = items.iter().enumerate().filter(|(i, _)| Some(*i) != current && i % 2 == anchor % 2).map(|(_, it)| *it).collect();
    let at = entries.iter().position(|(_, on)| *on);
    Some(RewindScreen::List { entries: entries.into_iter().map(|(t, _)| t.to_string()).collect(), at })
}

/// Whether a dialog is the rewind's question (`RewindScreen::Confirm`):
/// headed "Rewind", then the line naming the point it goes back to.
pub fn is_rewind_dialog(d: &Dialog) -> bool {
    d.body.first().is_some_and(|l| l == "Rewind") && d.body.get(1).is_some_and(|l| l.starts_with("Restore to the point"))
}

/// The mark a picture has in a message Claude Code quotes and in its
/// input ("[Image #3]"). The number is another each time the message is
/// put back, and the transcript's prompt has none.
static IMAGE_MARK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\[Image #\d+\]").unwrap());
/// A long paste's mark in its input, and how many line breaks it holds.
static FOLD_MARK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\[Pasted text #\d+(?: \+(\d+) lines?)?\]").unwrap());
/// How a file that is no picture is named in a message sent from the
/// window, a line each at its end (`Workbench::terminal_words`): the
/// transcript's prompt has them as attachments.
const FILE_LINE: &str = "Attached file: ";

/// Whether a line of the rewind (an entry of its list, or the message
/// its confirmation quotes) is this prompt: the same words, spaces, the
/// marks of pictures and the files named at the end aside, or their start
/// where the line is cut short.
pub fn rewind_names(line: &str, prompt: &str) -> bool {
    let squash = |s: &str| IMAGE_MARK.replace_all(s, " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let (line, prompt) = (squash(line), squash(prompt));
    let files = |rest: &str| {
        let rest = rest.trim();
        rest.is_empty() || rest.starts_with(FILE_LINE) || FILE_LINE.starts_with(rest)
    };
    match line.strip_suffix('…').map(str::trim_end) {
        Some(start) => !start.is_empty() && !prompt.is_empty() && (prompt.starts_with(start) || start.strip_prefix(prompt.as_str()).is_some_and(files)),
        None => !line.is_empty() && !prompt.is_empty() && line.strip_prefix(prompt.as_str()).is_some_and(|rest| rest.is_empty() || rest.trim().starts_with(FILE_LINE)),
    }
}

/// Whether what stands in Claude Code's input is this prompt, put back
/// there: the same words, spaces, the marks of pictures and the files
/// named at the end aside. A long one comes back as the mark of a paste
/// ("[Pasted text #2 +12 lines]"), under a number nothing was noted for;
/// what is written beside the mark has to be the prompt's, and the mark
/// about as many lines as the prompt has.
pub fn put_back(input: &str, prompt: &str) -> bool {
    let bare = |s: &str| IMAGE_MARK.replace_all(s, "").chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let file_line = bare(FILE_LINE);
    let want = bare(prompt);
    let had = bare(input);
    if want.is_empty() || had.is_empty() {
        return false;
    }
    if had.strip_prefix(want.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(&file_line)) {
        return true;
    }
    let folded: usize = FOLD_MARK.captures_iter(input).map(|c| c.get(1).and_then(|n| n.as_str().parse().ok()).unwrap_or(0)).sum();
    let beside: Vec<String> = FOLD_MARK.split(input).map(bare).collect();
    let [first, .., last] = &beside[..] else { return false };
    let last = last.split(&file_line).next().unwrap_or("");
    // The words before the first mark, between the marks and after the
    // last, each in its place.
    let Some(mut rest) = want.strip_prefix(first.as_str()).and_then(|r| r.strip_suffix(last)) else { return false };
    for words in &beside[1..beside.len() - 1] {
        let Some(at) = rest.find(words.as_str()) else { return false };
        rest = &rest[at + words.len()..];
    }
    let lines = prompt.trim().matches('\n').count();
    // A break at the paste's own ends is not in the prompt.
    let near = 2;
    folded <= lines + near && (!first.is_empty() || !last.is_empty() || beside.len() > 2 || lines <= folded + near)
}

/// The file a plan's dialog names as the plan, as the screen has it
/// (2.1.296): the dialog's last line, "ctrl+g to edit in VS Code ·
/// ~/.claude/plans/<name>.md", which the reader takes as the end of the
/// last choice's lines. A path too long for the screen's width runs on
/// into the next line, and the join put a space there.
pub fn plan_file_on_dialog(d: &Dialog) -> Option<String> {
    let path = d.options.last()?.detail.rsplit("· ").next()?.trim();
    (path.ends_with(".md") && path.contains('/')).then(|| path.to_string())
}

/// The escape sequence `s` begins with: how many bytes it takes, and its
/// parameters when it is one that sets how text is drawn (`ESC [ … m`).
/// The others are skipped whole: any other CSI, an OSC up to its
/// terminator (`ESC ] 8 ;; url ESC \\`, the link a terminal makes of a
/// path), and the short ones (`ESC ( B`, the character set, which the
/// terminal writes before bold or dim text).
fn escape_at(s: &str) -> (usize, Option<&str>) {
    let b = s.as_bytes();
    match b.get(1) {
        Some(b'[') => match s[2..].find(|c: char| ('\x40'..='\x7e').contains(&c)) {
            Some(end) => (2 + end + 1, s[2 + end..].starts_with('m').then(|| &s[2..2 + end])),
            None => (s.len(), None),
        },
        Some(b']') => {
            let st = s.find("\x1b\\").map(|i| i + 2);
            let bel = s.find('\x07').map(|i| i + 1);
            (st.into_iter().chain(bel).min().unwrap_or(s.len()), None)
        }
        Some(b'(') | Some(b')') => (3.min(s.len()), None),
        Some(_) => (2, None),
        None => (1, None),
    }
}

/// A line of terminal output as stretches of text, each with the
/// foreground color set for it: true color only (`38:2::r:g:b` as
/// WezTerm writes it, or `38;2;r;g;b`), which is what Claude Code uses.
pub(crate) fn sgr_spans(line: &str) -> Vec<(String, Option<u32>)> {
    let mut out: Vec<(String, Option<u32>)> = Vec::new();
    let mut color = None;
    let mut rest = line;
    while let Some(i) = rest.find('\x1b') {
        if i > 0 {
            out.push((rest[..i].to_string(), color));
        }
        // The terminal writes `ESC ( B` before a bold mark, which it
        // does once the turn has been quiet for a while; read as text,
        // that hid the line.
        let (len, sgr) = escape_at(&rest[i..]);
        if let Some(params) = sgr {
            let nums: Vec<&str> = params.split([';', ':']).collect();
            let n = |s: &str| s.parse::<u32>().ok().filter(|v| *v < 256);
            match nums.first().copied() {
                Some("38") if nums.get(1) == Some(&"2") && nums.len() >= 5 => {
                    let rgb: Vec<u32> = nums[nums.len() - 3..].iter().filter_map(|s| n(s)).collect();
                    color = (rgb.len() == 3).then(|| rgb[0] << 16 | rgb[1] << 8 | rgb[2]);
                }
                Some("38") | Some("39") | Some("0") | Some("") => color = None,
                _ => {}
            }
        }
        rest = rest.get(i + len..).unwrap_or("");
    }
    if !rest.is_empty() {
        out.push((rest.to_string(), color));
    }
    out
}

/// The prompt Claude Code suggests once a turn is over: words in its
/// input that are not typed yet, which → takes. On the screen they are
/// the prompt's line between its two rules, after "❯", written dim
/// (`ESC [ 0;2 m`, read off 2.1.289 in Kaku: "❯\u{a0}" then the dim
/// words), where typed words are not; so this needs the screen with its
/// colors, and a line with anything not dim on it is the person's own
/// typing and no suggestion.
pub fn suggestion_on_screen(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = lines.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let above = (0..below).rev().find(|i| is_rule(&plain[*i]))?;
    if below - above < 2 || !plain[above + 1].trim_start().starts_with('❯') {
        return None;
    }
    let mut words = String::new();
    for (ix, line) in lines[above + 1..below].iter().enumerate() {
        let (dim, lit) = dim_text(line);
        let lit = if ix == 0 { lit.trim_start().trim_start_matches('❯').to_string() } else { lit };
        if !lit.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}').is_empty() {
            return None;
        }
        let dim = dim.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}');
        if !dim.is_empty() {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str(dim);
        }
    }
    // A session nothing has been said in shows a hint the same way
    // ("Try \"write a test for <filepath>\""): Claude Code's, not a
    // prompt it suggests.
    (!words.is_empty() && !words.starts_with("Try \"")).then_some(words)
}

/// Whether a line of the screen is one of the rules Claude Code draws
/// round its prompt and over a dialog. The one over the prompt carries
/// the session's name once it has one ("──── My session ─"), so a rule
/// is a line that begins and ends as one and is mostly one, not a line
/// of nothing else: read that way, a renamed session had no prompt, and
/// a message typed for it waited for one that was already there.
/// The bar a picker is drawn under, a row of "▔".
fn is_bar(line: &str) -> bool {
    let l = line.trim();
    !l.is_empty() && l.chars().all(|c| c == '▔') && l.chars().count() >= 10
}

pub(crate) fn is_rule(line: &str) -> bool {
    let l = line.trim();
    l.starts_with("───") && l.ends_with('─') && l.chars().filter(|c| *c == '─').count() >= 10
}

/// Whether what stands under this rule is Claude Code's input: "❯" (or "!" in
/// its shell mode) begins it, but where more is typed than the box shows, and
/// then the rule over it says how much is above ("─── ↑ 32 more ───", 2.1.358)
/// and the mark is gone up with that.
fn is_input<S: AsRef<str>>(lines: &[S], rule: usize) -> bool {
    lines.get(rule + 1).is_some_and(|l| l.as_ref().trim_start().starts_with(['❯', '!'])) || is_scrolled(lines[rule].as_ref())
}

/// The input's upper rule while some of what is typed is above it.
fn is_scrolled(rule: &str) -> bool {
    let words = rule.trim().trim_matches('─').trim();
    words.strip_prefix("↑ ").and_then(|w| w.split_once(" more")).is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Whether Claude Code's prompt is on the screen and empty: the line
/// between its two rules, after "❯" (or "!" in its shell mode), with
/// nothing typed on it (a suggestion or a hint, written dim, is not
/// typing). `text` is the screen with its colors. This is when keys sent
/// there are words for the prompt, not answers to a dialog or a screen
/// still being drawn.
pub fn prompt_on_screen(text: &str) -> Option<bool> {
    prompt_words(text).map(|typed| typed.is_empty())
}

/// What is typed in Claude Code's prompt, when the prompt is on the
/// screen. A long paste is folded by Claude Code a moment after it
/// arrives ("[Pasted text #5 +15 lines]"), so these words change once
/// more after they first do, and a message is sent only once they have
/// stopped (`Hub::type_message_now`).
pub fn prompt_words(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = lines.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let above = (0..below).rev().find(|i| is_rule(&plain[*i]))?;
    if below - above < 2 || !is_input(&plain, above) {
        return None;
    }
    let typed: String = lines[above + 1..below].iter().enumerate().map(|(ix, l)| {
        let lit = dim_text(l).1;
        if ix == 0 { lit.trim_start().trim_start_matches(['❯', '!']).to_string() } else { lit }
    }).collect();
    Some(typed.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}').to_string())
}

/// What is typed in Claude Code's prompt as it was typed, line breaks
/// and all, and whether the prompt is in its shell mode ("!"). The input
/// box wraps a long line at a word, and the screen keeps no mark of where
/// it did: a row ends where a line was broken when the next row's first
/// word would have fit on it, and was wrapped when it would not. None where
/// some of it is above the box (`is_scrolled`): half of it is not it.
pub fn prompt_text(text: &str) -> Option<(String, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = lines.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let above = (0..below).rev().find(|i| is_rule(&plain[*i]))?;
    let first = plain.get(above + 1)?.trim_start();
    if below - above < 2 || !first.starts_with(['❯', '!']) {
        return None;
    }
    let shell = first.starts_with('!');
    // The rows' room: the box's width less the mark and the space after it.
    let room = plain[above].trim_end().chars().count().saturating_sub(PROMPT_INSET);
    let rows: Vec<String> = lines[above + 1..below]
        .iter()
        .map(|l| {
            let lit = dim_text(l).1;
            let lit: String = lit.chars().skip(2).collect();
            lit.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{a0}').to_string()
        })
        .collect();
    let mut out = String::new();
    for (ix, row) in rows.iter().enumerate() {
        if ix > 0 {
            let prev = rows[ix - 1].chars().count();
            let word = row.split(' ').next().unwrap_or("").chars().count();
            let last = rows[ix - 1].rsplit(' ').next().unwrap_or("").chars().count();
            if prev >= room && last + word > room {
                // A word longer than a row, cut at its edge.
            } else if !row.is_empty() && !rows[ix - 1].is_empty() && prev + 1 + word > room {
                out.push(' ');
            } else {
                out.push('\n');
            }
        }
        out.push_str(row);
    }
    Some((out.trim_end().to_string(), shell))
}

/// How many columns of the input box's width a row of what is typed does
/// not get (`prompt_text`): the mark and its space, and two at the right
/// (2.1.341, a box of 96 holds rows of 92).
const PROMPT_INSET: usize = 4;

/// What keeps a message from Claude Code's prompt while the terminal
/// has registered and stands still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// A list or a panel of its own is open where the prompt is, under
    /// this name ("Background", "Monitor details"; empty when it names
    /// none). Esc closes it.
    Covered(String),
    /// A question is up, which the cards answer. The message goes once
    /// it has its answer.
    Asked,
    /// Something else: nothing here knows what it is.
    Other,
}

/// What stands where the prompt should be on this screen.
pub fn held_on_screen(text: &str) -> Held {
    if dialog_on_screen(text).is_some() {
        return Held::Asked;
    }
    // Its foot says what Esc does, as a panel's does, but Esc here is
    // "No, exit": it is answered in the terminal, never closed.
    if trust_on_screen(text) {
        return Held::Other;
    }
    match cover_on_screen(text) {
        Some(name) => Held::Covered(name),
        None => Held::Other,
    }
}

/// Claude Code asking, as it starts in a folder it has not been told to
/// trust, whether to trust it (2.1.317: "Quick safety check", the two
/// choices unnumbered, "No, exit" first and under the cursor). It has not
/// registered yet, and registers once it is answered.
pub fn trust_on_screen(text: &str) -> bool {
    text.lines().map(strip_sgr).any(|l| l.trim().trim_start_matches('❯').trim() == "Yes, I trust this folder")
}

/// The name of a list or panel Claude Code has open over its prompt, read
/// off 2.1.316: under the rule that heads it, its name, and at its foot
/// a line of keys saying what Esc does ("↑/↓ to select · Enter to view ·
/// x to stop · Esc to close", "← to go back · Esc/Enter/Space to close",
/// on `/config` "… · ↑ to tabs · Esc to clear", on `/status` "Esc to
/// cancel" alone).
/// None on any other screen. Only a screen that says what Esc does is
/// one Esc may be pressed on.
pub fn cover_on_screen(text: &str) -> Option<String> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    if prompt_on_screen(text).is_some() || trust_on_screen(text) {
        return None;
    }
    let foot = plain.iter().rposition(|l| !l.trim().is_empty())?;
    let says_esc = |l: &str| {
        let l = l.trim();
        l.starts_with("Esc to ") || l.starts_with("Esc/") || l.contains(" · Esc to ") || l.contains(" · Esc/")
    };
    let at = (foot.saturating_sub(2)..=foot).rev().find(|i| says_esc(&plain[*i]))?;
    let head = (0..at).rev().find(|i| is_rule(&plain[*i]));
    let name = head.and_then(|h| plain[h + 1..at].iter().map(|l| l.trim()).find(|l| !l.is_empty()));
    Some(name.unwrap_or("").chars().take(60).collect())
}

/// A line Claude Code puts up beside its prompt for a moment, a word on
/// the account, and not part of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenNote {
    pub text: String,
    /// The color it is drawn in, `0xRRGGBB`, when the screen was read
    /// with its colors.
    pub color: Option<u32>,
    /// The keys that open its words in the CLI, where the CLI shows only
    /// that there is something to read (Codex's "⚠ 1 warning · f2 to
    /// view").
    pub view: Option<String>,
}

/// Whether a line set to the right says what the session is set to:
/// its effort, model or mode, which end in the command that changes them
/// ("● high · /effort", "Max effort · … · /effort to change") or name its
/// key. The composer's pills show all three.
fn says_a_setting(words: &str) -> bool {
    let last = words.rsplit(" · ").next().unwrap_or(words).trim();
    let command = last.split_whitespace().next().unwrap_or("");
    matches!(command, "/effort" | "/model" | "/mode") || words.contains("shift+tab")
}

/// The lines over the prompt that are Claude Code's own and not the
/// conversation's, read off 2.1.316: what it says of the account stands
/// straight over the prompt's rule, set to the right ("You've used 90%
/// of your Fable limit · resets Nov 3 at 12am (Australia/Melbourne)"). A
/// tip hangs under the working line ("⎿  Tip: Use /btw to ask a quick
/// side question…") and is left out: it teaches the terminal. None of it
/// is in any transcript.
pub fn notes_on_screen(text: &str) -> Vec<ScreenNote> {
    let lines: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = lines.iter().map(|l| strip_sgr(l)).collect();
    let Some(below) = (0..plain.len()).rev().find(|i| is_rule(&plain[*i])) else { return Vec::new() };
    let Some(above) = (0..below).rev().find(|i| is_rule(&plain[*i])) else { return Vec::new() };
    if below - above < 2 || !is_input(&plain, above) {
        return Vec::new();
    }
    let right = plain[above].trim_end().chars().count();
    let mut notes = Vec::new();
    for ix in (above.saturating_sub(4)..above).rev() {
        let line = plain[ix].trim_end();
        let words = line.trim_start();
        if words.is_empty() {
            break;
        }
        let indent = line.chars().count() - words.chars().count();
        let color = sgr_spans(lines[ix].trim_end_matches('\r')).into_iter().find(|(t, _)| !t.trim().is_empty()).and_then(|(_, c)| c);
        if words.trim_start_matches(['⎿', '└', 'L']).trim_start().starts_with("Tip:") {
            continue;
        }
        if indent >= 6 && line.chars().count() + 3 >= right {
            // How to have back what was taken out of the input, which here
            // is only ever what Emaki took out of it to type a message.
            if !says_a_setting(words) && !words.starts_with("ctrl+y to paste") {
                notes.push(ScreenNote { text: words.to_string(), color, view: None });
            }
        } else if !words.starts_with(SPINNER_MARKS) {
            break;
        }
    }
    notes.reverse();
    notes
}

/// A warning Claude Code puts under its prompt, over its status line:
/// "⚠ Usage limit reached · wrapping up · limit resets 11:40pm ·
/// clau.de/wrap-up · /upgrade to keep using Claude Code" (2.1.322), the
/// first stretch in its color and the rest gray, wrapped over as many
/// lines as it needs. It stays there while it holds, in the footer, where
/// nothing else of the window reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenWarning {
    /// What it says, in its color: "Usage limit reached · wrapping up".
    pub title: String,
    /// The color of that, `0xRRGGBB`, when the screen was read with its
    /// colors.
    pub color: Option<u32>,
    /// The rest, as written: "limit resets 11:40pm · clau.de/wrap-up · …".
    pub detail: String,
}

/// The warning under the prompt (`ScreenWarning`): the first line under
/// its lower rule that begins with "⚠", and each line it wrapped onto, a
/// line whose first word would not have fit on the one before. The
/// status line under it (ours, `scripts/statusline.sh`, "Context …") and
/// the mode's line are not it. None when there is none.
pub fn warning_on_screen(text: &str) -> Option<ScreenWarning> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let plain: Vec<String> = lines.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let right = plain[below].trim_end().chars().count();
    let first = (below + 1..plain.len()).find(|i| plain[*i].trim_start().starts_with('⚠'))?;
    let mut spans = sgr_spans(lines[first]);
    let mut end = plain[first].trim_end().chars().count();
    for ix in first + 1..plain.len() {
        let words = plain[ix].trim();
        let next = words.split_whitespace().next().unwrap_or("").chars().count();
        if words.is_empty() || words.starts_with('⚠') || words.starts_with("Context") || end + 1 + next + 3 <= right {
            break;
        }
        spans.push((" ".to_string(), None));
        spans.extend(sgr_spans(lines[ix]));
        end = plain[ix].trim_end().chars().count();
    }
    // The mark and the space after it go; the first stretch in a color
    // of its own is the title, up to the first "·" written in another.
    let whole: String = spans.iter().map(|(t, _)| t.as_str()).collect();
    let whole = whole.trim().trim_start_matches('⚠').trim_start();
    let color = spans.iter().find(|(t, _)| !t.trim().is_empty() && t.trim() != "⚠").and_then(|(_, c)| *c);
    let mut title = String::new();
    let mut started = false;
    for (t, c) in &spans {
        let t = if started { t.as_str() } else { t.trim_start().trim_start_matches('⚠').trim_start() };
        if t.is_empty() {
            continue;
        }
        if started && *c != color {
            break;
        }
        started = true;
        title.push_str(t);
    }
    let title = title.trim().trim_end_matches('·').trim().to_string();
    let title = if color.is_none() || title.is_empty() { whole.split(" · ").next().unwrap_or(whole).trim().to_string() } else { title };
    let detail = whole.strip_prefix(title.as_str()).unwrap_or("").trim().trim_start_matches('·').trim().split_whitespace().collect::<Vec<_>>().join(" ");
    Some(ScreenWarning { title, color, detail })
}

/// What a command run in the shell (`!cmd`) has printed so far, as the
/// screen shows it while it runs: the transcript has its output only once
/// it ends, and a command that prints a code and waits (a sign-in) waited
/// unseen. Claude Code writes the command after its "!" mark, then the
/// output under it from a "⎿", each further line at the same indent.
/// Its "Running…" and the hint how to send it to the background are not
/// output. `None` when the command is not on the screen (scrolled off, or
/// not begun); empty when it has printed nothing yet.
pub fn shell_output_on_screen(text: &str, command: &str) -> Option<String> {
    let lines: Vec<String> = text.lines().map(strip_sgr).collect();
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let want = squash(command);
    let head: String = want.chars().take(24).collect();
    if head.is_empty() {
        return None;
    }
    let at = (0..lines.len()).rev().find(|&i| {
        let l = lines[i].trim_start();
        l.strip_prefix('!').is_some_and(|rest| {
            let rest = squash(rest);
            !rest.is_empty() && (head.starts_with(&rest) || rest.starts_with(&head))
        })
    })?;
    // The command may run on over a few rows before its output begins.
    let Some(first) = (at + 1..lines.len().min(at + 8)).find(|&i| lines[i].trim_start().starts_with('⎿')) else { return Some(String::new()) };
    let lead = lines[first].chars().position(|c| c == '⎿').unwrap_or(0);
    let after: String = lines[first].chars().skip(lead + 1).collect();
    let col = lead + 1 + after.chars().take_while(|c| *c == ' ').count();
    let mut out: Vec<String> = vec![after.trim_start().to_string()];
    let mut i = first + 1;
    while i < lines.len() {
        let l = &lines[i];
        let indent = l.chars().take_while(|c| *c == ' ').count();
        if l.trim().is_empty() {
            // A blank row is the output's when what follows it still is.
            let next = (i + 1..lines.len()).find(|&j| !lines[j].trim().is_empty());
            match next {
                Some(j) if lines[j].chars().take_while(|c| *c == ' ').count() >= col => out.push(String::new()),
                _ => break,
            }
        } else if indent >= col {
            out.push(l.chars().skip(col).collect());
        } else {
            break;
        }
        i += 1;
    }
    let out: Vec<String> = out
        .into_iter()
        .map(|l| l.trim_end().to_string())
        .filter(|l| {
            let t = l.trim();
            !(t == "Running…" || t == "Running..." || (t.starts_with('(') && t.contains("ctrl+")))
        })
        .collect();
    Some(out.join("\n").trim_matches('\n').to_string())
}

/// Whether Claude Code's prompt is in its shell mode: "!" where "❯" is,
/// and what is typed there runs as a command, not a message.
pub fn shell_on_screen(text: &str) -> bool {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let Some(below) = (0..plain.len()).rev().find(|i| is_rule(&plain[*i])) else { return false };
    let Some(above) = (0..below).rev().find(|i| is_rule(&plain[*i])) else { return false };
    below - above >= 2 && plain[above + 1].trim_start().starts_with('!')
}

/// A line's text in two: what was written dim, and what was not.
fn dim_text(line: &str) -> (String, String) {
    let (mut dim, mut lit) = (String::new(), String::new());
    let mut on = false;
    let mut rest = line.trim_end_matches('\r');
    loop {
        let i = rest.find('\x1b').unwrap_or(rest.len());
        if on { dim.push_str(&rest[..i]) } else { lit.push_str(&rest[..i]) }
        if i == rest.len() {
            break;
        }
        let (len, sgr) = escape_at(&rest[i..]);
        for p in sgr.unwrap_or("-").split(';') {
            match p {
                "38" | "48" => break,
                "2" => on = true,
                "22" | "0" | "" => on = false,
                _ => {}
            }
        }
        rest = rest.get(i + len..).unwrap_or("");
    }
    (dim, lit)
}

/// The text of a line that the terminal set on a ground of its own (a
/// background color, or reversed), which is how a dialog marks the tab
/// that is showing.
fn lit_text(line: &str) -> String {
    let mut out = String::new();
    let mut lit = false;
    let mut rest = line;
    while let Some(i) = rest.find('\x1b') {
        if lit {
            out.push_str(&rest[..i]);
        }
        let (len, sgr) = escape_at(&rest[i..]);
        {
            for p in sgr.unwrap_or("-").split(';') {
                // A color written with semicolons carries its numbers
                // as parameters of their own: nothing after it is read.
                if p == "38" {
                    break;
                }
                if p == "48" {
                    lit = true;
                    break;
                }
                match p.split(':').next().unwrap_or("") {
                    "48" | "7" => lit = true,
                    "49" | "27" | "0" | "" => lit = false,
                    n if n.len() == 2 && (n.starts_with('4') && n != "48" && n != "49") => lit = true,
                    _ => {}
                }
            }
        }
        rest = rest.get(i + len..).unwrap_or("");
    }
    if lit {
        out.push_str(rest);
    }
    out
}

/// Lines of a screen as the text they were before it wrapped them: a line is ended where the next one's first word had room on it, and else goes on.
pub fn unwrapped(lines: &[String]) -> String {
    let wide = |s: &str| s.chars().count();
    let room = lines.iter().map(|l| wide(l)).max().unwrap_or(0);
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            let word = l.split_whitespace().next().unwrap_or("");
            out.push(if wide(&lines[i - 1]) + 1 + wide(word) <= room { '\n' } else { ' ' });
        }
        out.push_str(l);
    }
    out
}

pub(crate) fn strip_sgr(line: &str) -> String {
    sgr_spans(line).into_iter().map(|(t, _)| t).collect()
}

pub const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Starting,
    Idle,
    Running,
    Exited,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
    /// Claude Code's own, as opposed to the person's skills and plugins.
    #[serde(default)]
    pub builtin: bool,
}

/// The commands that act by themselves when typed alone: Claude Code's
/// `local` and `local-jsx` commands (`/compact`, `/model`, `/clear`), read
/// out of the 2.1.288 binary, where each command declares its type. The
/// other type, `prompt`, is a skill: text handed to the model, which a
/// person as often names inside a sentence. The catalog on the wire
/// marks `builtin` and nothing finer, and bundled skills are built in too
/// (`/code-review`, `/loop`), so the type is kept here by name.
const LOCAL_COMMANDS: &[&str] = &[
    "add-dir", "advisor", "agents", "artifacts", "auto-mode-setup", "autocompact", "background", "branch", "brief", "btw", "bug", "cd", "chrome",
    "clear", "color", "compact", "config", "context", "copy", "desktop", "diff", "effort", "exit", "export", "extra-usage", "fast", "feedback",
    "focus", "fork", "goal", "help", "hooks", "ide", "import", "install-github-app", "install-slack-app", "keybindings", "list-agents", "login",
    "logout", "loops", "mcp", "memory", "mobile", "model", "output-style", "permissions", "plan", "plugin", "privacy-settings", "recap",
    "release-notes", "reload-plugins", "reload-skills", "remote-control", "rename", "resume", "rewind", "skill-doctor", "skills", "status",
    "stickers", "tasks", "terminal-setup", "theme", "tui", "ultrareview", "upgrade", "usage", "usage-credits", "version", "voice", "workflows",
];

/// Whether `/name` typed alone does something by itself, rather than being
/// a skill's prompt. A name not on the list is taken for a skill: putting
/// a command in the message is harmless where running one unasked is not.
pub fn acts_alone(name: &str) -> bool {
    LOCAL_COMMANDS.contains(&name)
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_' || c == ':'
}

/// Every `/name` in `text` that stands as a word of its own, as byte
/// ranges with the slash: at the start or after a space or an opening
/// bracket or quote, and not the first part of a path (`/usr/bin`,
/// `/etc.conf`). A colon or dash that ends the name is punctuation.
pub fn slash_tokens(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let opens = prev.map(|p| p.is_whitespace() || "([{\"'".contains(p)).unwrap_or(true);
        prev = Some(c);
        if c != '/' || !opens {
            continue;
        }
        let mut end = i + 1;
        while let Some(&(j, n)) = it.peek() {
            if !name_char(n) {
                break;
            }
            end = j + n.len_utf8();
            prev = Some(n);
            it.next();
        }
        let after = text[end..].chars().next();
        let mut after2 = text[end..].chars().skip(1);
        let path = after == Some('/') || (after == Some('.') && after2.next().is_some_and(|c| c.is_alphanumeric()));
        let name = text[i + 1..end].trim_end_matches([':', '-']);
        if !path && name.chars().next().is_some_and(|c| c.is_alphanumeric()) {
            out.push((i, i + 1 + name.len()));
        }
    }
    out
}

/// The slash token the caret is in or just after, while one is being
/// typed: where it starts, where its name ends, and what of the name lies
/// before the caret.
pub fn slash_token_at(text: &str, caret: usize) -> Option<(usize, usize, String)> {
    let caret = caret.min(text.len());
    if !text.is_char_boundary(caret) {
        return None;
    }
    let back = text[..caret].chars().rev().take_while(|c| name_char(*c)).map(char::len_utf8).sum::<usize>();
    let name_start = caret - back;
    let start = name_start.checked_sub(1).filter(|s| text.as_bytes()[*s] == b'/')?;
    if text[..start].chars().next_back().is_some_and(|p| !p.is_whitespace() && !"([{\"'".contains(p)) {
        return None;
    }
    let end = caret + text[caret..].chars().take_while(|c| name_char(*c)).map(char::len_utf8).sum::<usize>();
    Some((start, end, text[name_start..caret].to_string()))
}

/// `text` as markdown with each command `known` names set as inline code,
/// which is how the conversation colors it. Code is left alone: fenced
/// blocks, and anything already between backticks on its line.
pub fn mark_commands(text: &str, known: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced || line.starts_with("    ") || line.starts_with('\t') {
            out.push_str(line);
            continue;
        }
        let mut at = 0;
        for (a, b) in slash_tokens(line) {
            let in_code = line[..a].matches('`').count() % 2 == 1;
            if in_code || !known(&line[a + 1..b]) {
                continue;
            }
            out.push_str(&line[at..a]);
            out.push('`');
            out.push_str(&line[a..b]);
            out.push('`');
            at = b;
        }
        out.push_str(&line[at..]);
    }
    out
}

/// What the child said it can do, from `initialize` and `system/init`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Caps {
    /// `claude --version`, for the record and for the newer-than-tested note.
    pub version: String,
    pub model: String,
    pub mode: String,
    /// The effort level, from a child that knows it.
    #[serde(default)]
    pub effort: String,
    pub commands: Vec<CommandInfo>,
    /// The modes, models and effort levels on offer (`options_from`).
    #[serde(default)]
    pub options: Options,
    pub slash_commands: Vec<String>,
    pub terminal_commands: Vec<String>,
    pub skills: Vec<String>,
    pub agents: Vec<String>,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TurnResult {
    pub subtype: String,
    pub is_error: bool,
    pub duration_ms: u64,
    pub cost_usd: f64,
    pub queued: usize,
    /// `modelUsage` from the frame: per model, tokens and `contextWindow`.
    pub model_usage: Value,
}

/// A `can_use_tool` request waiting on the person.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub request_id: String,
    pub tool_name: String,
    pub tool_use_id: String,
    pub input: Map<String, Value>,
    pub description: String,
    pub asked_at: f64,
}

impl PermissionRequest {
    /// Whether this is the agent asking a question rather than for leave
    /// to run a tool: `AskUserQuestion` comes down the same wire, and the
    /// answer goes back in the input (`Driver::answer_question`).
    pub fn is_question(&self) -> bool {
        self.tool_name == "AskUserQuestion"
    }

    /// Whether this waits on the agent's terminal, which has it too, and
    /// is answered there: neither ↩ nor "Allow all" answers it.
    pub fn in_terminal(&self) -> bool {
        self.tool_name == TERMINAL_ASK
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Init(Caps),
    Turn { text: String, queued: usize },
    Result(TurnResult),
    Mode(String),
    /// The `rate_limit_info` of a `rate_limit_event` frame: the account's
    /// five-hour and seven-day windows.
    RateLimit(Value),
    /// Codex's limits, every bucket its app server reports
    /// (`account/rateLimits/read`), and whether the plan's ordinary
    /// usage is allowed now, when it said.
    Buckets { buckets: Vec<crate::model::UsageBucket>, ordinary: Option<bool> },
    Permission(PermissionRequest),
    PermissionSettled(String),
    Exit { code: Option<i32>, error: String },
}

#[derive(Debug, Clone)]
pub struct DriverError(pub String);

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for DriverError {}

/// What the Claude Code executable is called. The native installer ships
/// `claude.exe` on Windows; npm's global install leaves a `claude.cmd` shim,
/// which `Command` runs through `cmd.exe` on its own.
fn binary_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["claude.exe", "claude.cmd", "claude"]
    } else {
        &["claude"]
    }
}

/// The Claude Code binary, or None. `EMAKI_CLAUDE` wins, for tests; then
/// `PATH`, then where the installers put it when `PATH` does not say.
pub fn claude_binary() -> Option<PathBuf> {
    if let Ok(o) = std::env::var("EMAKI_CLAUDE") {
        if !o.is_empty() {
            return Some(PathBuf::from(o));
        }
    }
    let configured = crate::config::Config::load().driver.claude_path;
    if !configured.is_empty() {
        let p = crate::paths::expand_tilde(&configured);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = crate::paths::home();
    dirs.push(home.join(".local").join("bin"));
    dirs.push(home.join(".claude").join("local"));
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    } else {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    for dir in dirs {
        for name in binary_names() {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// `claude --version` as a dotted number, asked once per process. Empty when
/// there is no binary or it did not answer.
pub fn claude_version() -> String {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            claude_binary()
                .and_then(|b| crate::process::command(b).arg("--version").output().ok())
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string())
                .unwrap_or_default()
        })
        .clone()
}

/// Dotted version numbers compared part by part; anything unparsable is 0.
pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<u64> { s.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x.cmp(&y);
        }
    }
    std::cmp::Ordering::Equal
}

/// What a driven session says started it. Claude Code stamps every row
/// of a transcript with its entry point, and a `-p` child's is `sdk-cli`
/// unless the environment names another (`CLAUDE_CODE_ENTRYPOINT`, which
/// is how the IDE extension and the desktop app name themselves; only
/// `cli` is rewritten to `sdk-cli` for a headless run). The terminal's
/// resume list leaves out every session whose first rows say `sdk-cli`,
/// `sdk-ts` or `sdk-py` (2.1.289: the picker reads `entrypoint` from the
/// head of the file), so a session begun in the window could be resumed
/// by its id and never found there. Named as what it is, it is listed
/// like any other. Checked with `claude -p` and the picker on a pty: the
/// rows read `emaki` and the session was offered. A session whose first
/// rows already say `sdk-cli` stays out of the list: nothing here writes
/// to a transcript.
pub const ENTRYPOINT: &str = "emaki";

/// The `PATH` the person's login shell has, asked of the shell itself.
///
/// An app started from the Dock is handed the system's `PATH` and none
/// of what the person's shell adds to it. Emaki finds `claude` and `git`
/// without it, but what Claude Code runs does not: a hook that calls
/// `node`, an MCP server started by `npx`, anything installed by
/// Homebrew or a version manager is "command not found". So the shell
/// named by `SHELL` is run once, as a login and interactive shell (a
/// `PATH` is as often set in the file read by one as by the other), and
/// asked. `None` on Windows, where the system's `PATH` is everyone's,
/// and when the shell does not answer within a few seconds.
pub fn login_shell_path() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty())?;
    let mut child = crate::process::command(shell)
        .args(["-l", "-i", "-c", "printf '\\n__EMAKI_PATH__%s__EMAKI_END__\\n' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut text);
        text
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let text = reader.join().ok()?;
    let path = text.split("__EMAKI_PATH__").nth(1)?.split("__EMAKI_END__").next()?.trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// The `PATH` Windows hands a program started now: the system's, then
/// the person's, as the registry has them, with `%VARIABLE%`s filled in.
/// The app's own is the one it was started with, and an installer that
/// adds a folder (Claude Code's adds `~\.local\bin`) changes only the
/// registry's. `None` elsewhere, or when neither can be read.
pub fn windows_path_now() -> Option<String> {
    #[cfg(windows)]
    {
        use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
        let read = |key: windows_registry::Result<windows_registry::Key>| key.and_then(|k| k.get_hstring("Path")).ok().map(|h| expand_vars(&h.to_string_lossy()));
        let machine = read(LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"));
        let user = read(CURRENT_USER.open("Environment"));
        let joined: Vec<String> = [machine, user].into_iter().flatten().filter(|p| !p.is_empty()).collect();
        (!joined.is_empty()).then(|| joined.join(";"))
    }
    #[cfg(not(windows))]
    None
}

/// `%NAME%` replaced by the variable's value, as Windows expands a
/// `REG_EXPAND_SZ`; one not set is left as it is.
#[cfg_attr(not(windows), allow(dead_code))]
fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match std::env::var(&after[..end]) {
                Ok(v) => {
                    out.push_str(&v);
                    rest = &after[end + 1..];
                }
                Err(_) => {
                    out.push_str(&rest[start..start + end + 2]);
                    rest = &after[end + 1..];
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The variables that steer one launch of the window and no later one.
const ONE_LAUNCH: &[&str] = &["EMAKI_PAGE", "EMAKI_OPEN", "EMAKI_GO", "EMAKI_SHOT", "EMAKI_SHOT_AFTER", "EMAKI_FIND", "EMAKI_SETTINGS", "EMAKI_TYPE", "EMAKI_QUESTION", "EMAKI_KEYS", "EMAKI_TERM_KEYS", "EMAKI_LIVE", "EMAKI_BEHIND"];

/// The environment for a Claude Code child that must be its own session. The
/// app may itself be a grandchild of a session (started from a hook) and
/// would otherwise hand the child its parent's id, inbox and token.
pub fn child_env() -> Vec<(String, String)> {
    std::env::vars()
        .filter(|(k, _)| !(k.starts_with("CLAUDE") && k != "CLAUDE_CONFIG_DIR"))
        .filter(|(k, _)| k != "EMAKI_DISABLE")
        // What a launch was told for one look (`docs/probing.md`) is that
        // launch's alone. Handed on, it reached the session's shell, and
        // a relaunch from there opened on the same page for ever.
        .filter(|(k, _)| !ONE_LAUNCH.contains(&k.as_str()))
        // snapd's word to the snap that it is one (`SNAP`, `SNAP_NAME`…)
        // is the app's: a shell or an agent started from it is not in a
        // snap, and a tool that reads them takes it to be.
        .filter(|(k, _)| !(crate::update::in_snap() && k.starts_with("SNAP")))
        .collect()
}

pub fn image_block(path: &Path, media_type: &str) -> Option<Value> {
    if !IMAGE_TYPES.contains(&media_type) {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    Some(json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": base64_encode(&data)}}))
}

/// The inverse of `base64_encode`, for image blocks read back out of a
/// transcript. Whitespace is skipped; anything else invalid yields `None`.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for &c in text.as_bytes() {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

struct Queued {
    text: String,
    frame: Value,
}

struct Inner {
    session_id: String,
    state: State,
    caps: Caps,
    mode: String,
    model: String,
    idle_since: Instant,
    turn_started: Option<Instant>,
    turns: u64,
    queue: VecDeque<Queued>,
    waiting: HashMap<String, Sender<Value>>,
    pending_permissions: HashMap<String, PermissionRequest>,
    stderr_tail: VecDeque<String>,
    error: String,
    exit_code: Option<i32>,
    exited: bool,
}

impl Inner {
    fn new(session_id: &str, mode: &str, model: &str, version: String) -> Self {
        Inner {
            session_id: session_id.into(),
            state: State::Starting,
            caps: Caps { version, mode: mode.into(), model: model.into(), ..Default::default() },
            mode: mode.into(),
            model: model.into(),
            idle_since: Instant::now(),
            turn_started: None,
            turns: 0,
            queue: VecDeque::new(),
            waiting: HashMap::new(),
            pending_permissions: HashMap::new(),
            stderr_tail: VecDeque::new(),
            error: String::new(),
            exit_code: None,
            exited: false,
        }
    }
}

pub struct Driver {
    pub session_id: String,
    pub cwd: String,
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<std::process::ChildStdin>>,
    inner: Arc<Mutex<Inner>>,
    events: Sender<Event>,
}

fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn short_id() -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}{:x}", n, std::process::id())
}

impl Driver {
    /// Start a child on `session_id`. `resume` appends to an existing
    /// transcript; otherwise a fresh session with that id is created.
    pub fn start(
        session_id: &str,
        cwd: &str,
        resume: bool,
        mode: &str,
        model: &str,
        events: Sender<Event>,
    ) -> Result<Arc<Driver>, DriverError> {
        let remote = crate::remote::is_remote(cwd);
        if !remote && !cwd.is_empty() && !Path::new(cwd).is_dir() {
            return Err(DriverError(format!("the session's directory is gone: {cwd}")));
        }
        let mut args: Vec<String> = ["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--permission-prompt-tool", "stdio"].iter().map(|a| a.to_string()).collect();
        if resume {
            args.extend(["--resume".into(), session_id.into()]);
        } else {
            args.extend(["--session-id".into(), session_id.into()]);
        }
        if !mode.is_empty() {
            args.extend(["--permission-mode".into(), if mode == "default" { "manual".into() } else { mode.to_string() }]);
        }
        if !model.is_empty() && model != "default" {
            args.extend(["--model".into(), model.to_string()]);
        }
        // On a remote the child is ssh's, and Claude Code runs there in
        // the session's folder (`remote::agent_command`).
        let (mut cmd, version) = if remote {
            let cmd = crate::remote::agent_command(cwd, "claude", &args, &[("CLAUDE_CODE_ENTRYPOINT", ENTRYPOINT)], false).map_err(DriverError)?;
            let version = crate::remote::split(cwd).and_then(|(d, _)| crate::remote::probed(d)).map(|p| p.claude_version).unwrap_or_default();
            (cmd, version)
        } else {
            let binary = claude_binary().ok_or_else(|| DriverError("claude is not on PATH".into()))?;
            let mut cmd = crate::process::command(binary);
            cmd.args(&args);
            if !cwd.is_empty() {
                cmd.current_dir(cwd);
            }
            cmd.env_clear();
            for (k, v) in child_env() {
                cmd.env(k, v);
            }
            cmd.env("CLAUDE_CODE_ENTRYPOINT", ENTRYPOINT);
            (cmd, claude_version())
        };
        if !version.is_empty() && version_cmp(&version, TESTED_CLAUDE_VERSION) == std::cmp::Ordering::Greater {
            eprintln!("emaki: Claude Code {version} is newer than {TESTED_CLAUDE_VERSION}, the release this driver was checked against; if turns stop arriving, that is the first suspect");
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| DriverError(format!("could not start claude: {e}")))?;
        crate::brief::note(&child);
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let driver = Arc::new(Driver {
            session_id: session_id.into(),
            cwd: cwd.into(),
            child: Mutex::new(Some(child)),
            stdin: Mutex::new(stdin),
            inner: Arc::new(Mutex::new(Inner::new(session_id, mode, model, version))),
            events,
        });

        if let Some(out) = stdout {
            let d = Arc::clone(&driver);
            thread::Builder::new()
                .name(format!("emaki-driver-{}", session_id.chars().take(8).collect::<String>()))
                .spawn(move || d.read_loop(out))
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

        match driver.request("initialize", Map::new(), Duration::from_secs(15)) {
            Ok(reply) => driver.absorb_initialize(&reply),
            Err(e) => {
                driver.stop();
                return Err(DriverError(format!("claude did not answer: {e}")));
            }
        }
        {
            let mut g = crate::held(&driver.inner);
            if g.state == State::Starting {
                g.state = State::Idle;
                g.idle_since = Instant::now();
            }
        }
        Ok(driver)
    }

    pub fn state(&self) -> State {
        crate::held(&self.inner).state
    }

    pub fn alive(&self) -> bool {
        !crate::held(&self.inner).exited
    }

    pub fn caps(&self) -> Caps {
        crate::held(&self.inner).caps.clone()
    }

    pub fn mode(&self) -> String {
        crate::held(&self.inner).mode.clone()
    }

    pub fn model(&self) -> String {
        crate::held(&self.inner).model.clone()
    }

    pub fn error(&self) -> String {
        crate::held(&self.inner).error.clone()
    }

    pub fn idle_for(&self) -> Duration {
        let g = crate::held(&self.inner);
        if g.state != State::Idle {
            return Duration::ZERO;
        }
        g.idle_since.elapsed()
    }

    pub fn turn_elapsed(&self) -> Option<Duration> {
        crate::held(&self.inner).turn_started.map(|t| t.elapsed())
    }

    pub fn queued(&self) -> Vec<String> {
        crate::held(&self.inner).queue.iter().map(|q| q.text.clone()).collect()
    }

    pub fn drop_queued(&self, index: usize) -> bool {
        let mut g = crate::held(&self.inner);
        g.queue.remove(index).is_some()
    }

    pub fn pending_permissions(&self) -> Vec<PermissionRequest> {
        let g = crate::held(&self.inner);
        let mut v: Vec<PermissionRequest> = g.pending_permissions.values().cloned().collect();
        v.sort_by(|a, b| a.asked_at.partial_cmp(&b.asked_at).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// Close stdin and let the child finish; kill it if it will not.
    pub fn stop(&self) {
        {
            let mut s = crate::held(&self.stdin);
            *s = None;
        }
        let mut child = crate::held(&self.child);
        if let Some(mut c) = child.take() {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match c.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                    _ => {
                        let _ = c.kill();
                        let _ = c.wait();
                        break;
                    }
                }
            }
            let code = c.try_wait().ok().flatten().and_then(|s| s.code());
            self.mark_exited(code);
        }
    }

    // -- sending ---------------------------------------------------------

    /// Queue or write one user turn. Returns whether it was queued.
    pub fn send(&self, text: &str, images: Vec<Value>) -> Result<bool, DriverError> {
        let text = text.trim_end();
        if text.is_empty() && images.is_empty() {
            return Err(DriverError("empty message".into()));
        }
        if !self.alive() {
            let e = self.error();
            return Err(DriverError(if e.is_empty() { "claude has exited".into() } else { e }));
        }
        let mut content = Vec::new();
        if !text.is_empty() {
            content.push(json!({"type": "text", "text": text}));
        }
        content.extend(images);
        let frame = json!({
            "type": "user",
            "message": {"role": "user", "content": content},
            "parent_tool_use_id": null,
            "session_id": self.session_id,
        });
        {
            let mut g = crate::held(&self.inner);
            if g.state == State::Running {
                g.queue.push_back(Queued { text: text.into(), frame });
                return Ok(true);
            }
            g.state = State::Running;
            g.turn_started = Some(Instant::now());
            g.turns += 1;
        }
        self.write(&frame)?;
        Ok(false)
    }

    pub fn request(&self, subtype: &str, mut fields: Map<String, Value>, timeout: Duration) -> Result<Value, DriverError> {
        if !self.alive() {
            return Err(DriverError(self.error_or("claude has exited")));
        }
        let rid = short_id();
        let (tx, rx) = mpsc::channel();
        crate::held(&self.inner).waiting.insert(rid.clone(), tx);
        fields.insert("subtype".into(), Value::String(subtype.into()));
        self.write(&json!({"type": "control_request", "request_id": rid, "request": fields}))?;
        match rx.recv_timeout(timeout) {
            Ok(reply) => {
                if str_of(&reply, "subtype") == "error" {
                    let e = str_of(&reply, "error");
                    return Err(DriverError(if e.is_empty() { format!("{subtype} failed") } else { e.into() }));
                }
                Ok(reply.get("response").cloned().unwrap_or(Value::Object(Map::new())))
            }
            Err(_) => {
                crate::held(&self.inner).waiting.remove(&rid);
                Err(DriverError(format!("{subtype}: no answer in {}s", timeout.as_secs())))
            }
        }
    }

    pub fn interrupt(&self) -> Result<(), DriverError> {
        self.request("interrupt", Map::new(), REQUEST_TIMEOUT).map(|_| ())
    }

    pub fn set_mode(&self, mode: &str) -> Result<String, DriverError> {
        let mut f = Map::new();
        f.insert("mode".into(), Value::String(mode.into()));
        let reply = self.request("set_permission_mode", f, REQUEST_TIMEOUT)?;
        let now = str_of(&reply, "mode");
        let now = if now.is_empty() { mode.to_string() } else { now.to_string() };
        let mut g = crate::held(&self.inner);
        g.caps.mode = now.clone();
        g.mode = now.clone();
        Ok(now)
    }

    pub fn set_model(&self, model: &str) -> Result<(), DriverError> {
        let mut f = Map::new();
        f.insert("model".into(), if model.is_empty() || model == "default" { Value::Null } else { Value::String(model.into()) });
        self.request("set_model", f, REQUEST_TIMEOUT)?;
        let mut g = crate::held(&self.inner);
        g.model = model.into();
        g.caps.model = if model == "default" { String::new() } else { model.into() };
        Ok(())
    }

    /// Set the effort level. There is no control request for it (2.1.284
    /// answers "Unsupported control request subtype: set_effort"), but
    /// `/effort <level>` as a user turn is run as the local command it is,
    /// and the transcript records it, which is where the pill reads it back.
    pub fn set_effort(&self, effort: &str) -> Result<bool, DriverError> {
        // The level goes out as the argument of a command: one word.
        if effort.is_empty() || !effort.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(DriverError(format!("not an effort level: {effort}")));
        }
        self.send(&format!("/effort {effort}"), Vec::new())
    }

    /// Answer a `can_use_tool` card. Unknown ids are ignored.
    pub fn answer_permission(&self, request_id: &str, allow: bool, message: &str) {
        let req = crate::held(&self.inner).pending_permissions.remove(request_id);
        let Some(req) = req else { return };
        let decision = if allow {
            json!({"behavior": "allow", "updatedInput": req.input})
        } else {
            json!({"behavior": "deny", "message": if message.is_empty() { "emaki: denied" } else { message }})
        };
        let _ = self.write(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": decision}}));
        let _ = self.events.send(Event::PermissionSettled(request_id.into()));
    }

    /// Answer an `AskUserQuestion` card: the call is allowed with its input
    /// completed by `answers`, question text to the label chosen (or the
    /// words typed), which is how Claude Code's own dialog answers it. An
    /// empty map is "the user did not answer". Unknown ids are ignored.
    pub fn answer_question(&self, request_id: &str, answers: Map<String, Value>) {
        let req = crate::held(&self.inner).pending_permissions.remove(request_id);
        let Some(req) = req else { return };
        let decision = question_decision(&req.input, answers);
        let _ = self.write(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": decision}}));
        let _ = self.events.send(Event::PermissionSettled(request_id.into()));
    }

    // -- the wire ----------------------------------------------------------

    fn error_or(&self, fallback: &str) -> String {
        let e = self.error();
        if e.is_empty() { fallback.into() } else { e }
    }

    fn write(&self, frame: &Value) -> Result<(), DriverError> {
        let mut line = serde_json::to_string(frame).map_err(|e| DriverError(e.to_string()))?;
        line.push('\n');
        let mut guard = crate::held(&self.stdin);
        let Some(stdin) = guard.as_mut() else {
            return Err(DriverError(self.error_or("claude has exited")));
        };
        if let Err(e) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            let msg = format!("claude closed its input: {e}");
            {
                let mut g = crate::held(&self.inner);
                if g.error.is_empty() {
                    g.error = msg.clone();
                }
            }
            drop(guard);
            self.mark_exited(None);
            return Err(DriverError(msg));
        }
        Ok(())
    }

    fn read_loop(self: Arc<Self>, out: std::process::ChildStdout) {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(frame) = serde_json::from_str::<Value>(line) else { continue };
            if frame.is_object() {
                self.on_frame(frame);
            }
        }
        let code = {
            let mut child = crate::held(&self.child);
            child.as_mut().and_then(|c| c.try_wait().ok().flatten()).and_then(|s| s.code())
        };
        self.mark_exited(code);
    }

    fn on_frame(self: &Arc<Self>, frame: Value) {
        match str_of(&frame, "type") {
            "control_response" => {
                let reply = frame.get("response").cloned().unwrap_or(Value::Null);
                let rid = str_of(&reply, "request_id").to_string();
                let waiter = crate::held(&self.inner).waiting.remove(&rid);
                if let Some(tx) = waiter {
                    let _ = tx.send(reply);
                }
            }
            "control_request" => {
                let request = frame.get("request").cloned().unwrap_or(Value::Null);
                let rid = str_of(&frame, "request_id").to_string();
                if str_of(&request, "subtype") == "can_use_tool" {
                    let req = PermissionRequest {
                        request_id: rid.clone(),
                        tool_name: str_of(&request, "tool_name").into(),
                        tool_use_id: str_of(&request, "tool_use_id").into(),
                        input: request.get("input").and_then(Value::as_object).cloned().unwrap_or_default(),
                        description: str_of(&request, "description").into(),
                        asked_at: now_secs(),
                    };
                    crate::held(&self.inner).pending_permissions.insert(rid.clone(), req.clone());
                    let _ = self.events.send(Event::Permission(req));
                    let d = Arc::clone(self);
                    thread::spawn(move || {
                        thread::sleep(PERMISSION_TIMEOUT);
                        if crate::held(&d.inner).pending_permissions.contains_key(&rid) {
                            d.answer_permission(&rid, false, "emaki: nobody answered");
                        }
                    });
                } else {
                    let _ = self.write(&json!({"type": "control_response", "response": {"subtype": "error", "request_id": rid, "error": format!("emaki does not handle {}", str_of(&request, "subtype"))}}));
                }
            }
            "system" => match str_of(&frame, "subtype") {
                "init" => {
                    self.absorb_init(&frame);
                    let caps = self.caps();
                    let _ = self.events.send(Event::Init(caps));
                }
                "status" if !str_of(&frame, "permissionMode").is_empty() => {
                    let mode = str_of(&frame, "permissionMode").to_string();
                    {
                        let mut g = crate::held(&self.inner);
                        g.caps.mode = mode.clone();
                        g.mode = mode.clone();
                    }
                    let _ = self.events.send(Event::Mode(mode));
                }
                _ => {}
            },
            "result" => self.end_turn(&frame),
            "rate_limit_event" => {
                if let Some(info) = frame.get("rate_limit_info") {
                    let _ = self.events.send(Event::RateLimit(info.clone()));
                }
            }
            _ => {}
        }
    }

    fn absorb_initialize(&self, reply: &Value) {
        let mut commands = Vec::new();
        for item in arr_of(reply, "commands") {
            let name = str_of(item, "name");
            if name.is_empty() {
                continue;
            }
            let hint = str_of(item, "argumentHint");
            let hint = if hint.is_empty() { str_of(item, "argument_hint") } else { hint };
            commands.push(CommandInfo { name: name.into(), description: str_of(item, "description").into(), argument_hint: hint.into(), builtin: item.get("builtin").and_then(Value::as_bool).unwrap_or(false) });
        }
        let mut g = crate::held(&self.inner);
        if !commands.is_empty() {
            if g.caps.slash_commands.is_empty() {
                g.caps.slash_commands = commands.iter().map(|c| c.name.clone()).collect();
            }
            g.caps.commands = commands;
        }
        if !str_of(reply, "model").is_empty() {
            g.caps.model = str_of(reply, "model").into();
        }
        g.caps.options = options_from(reply, claude_help());
        let mode = str_of(reply, "current_permission_mode");
        // Asked for none, a mode other than a headless child's own is one
        // its settings name. Here they are read themselves (`own_mode`);
        // another computer's are heard of this way alone.
        if g.mode.is_empty() && mode != "default" && crate::remote::is_remote(&self.cwd) {
            g.caps.options.default_mode = mode.into();
        }
        if !mode.is_empty() && g.mode.is_empty() {
            g.caps.mode = mode.into();
            g.mode = mode.into();
        }
    }

    fn absorb_init(&self, frame: &Value) {
        let mut g = crate::held(&self.inner);
        if !str_of(frame, "model").is_empty() {
            g.caps.model = str_of(frame, "model").into();
        }
        if !str_of(frame, "permissionMode").is_empty() {
            g.caps.mode = str_of(frame, "permissionMode").into();
            g.mode = g.caps.mode.clone();
        }
        let strings = |v: &Value, k: &str| -> Option<Vec<String>> {
            v.get(k).and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect())
        };
        if let Some(v) = strings(frame, "slash_commands") {
            g.caps.slash_commands = v;
        }
        if let Some(v) = strings(frame, "terminal_slash_commands") {
            g.caps.terminal_commands = v;
        }
        if let Some(v) = strings(frame, "skills") {
            g.caps.skills = v;
        }
        if let Some(v) = strings(frame, "agents") {
            g.caps.agents = v;
        }
        if let Some(v) = strings(frame, "tools") {
            g.caps.tools = v;
        }
    }

    fn end_turn(&self, result: &Value) {
        let next;
        let queued_len;
        let tr = TurnResult {
            subtype: str_of(result, "subtype").into(),
            is_error: bool_of(result, "is_error"),
            duration_ms: u64_of(result, "duration_ms"),
            cost_usd: result.get("total_cost_usd").and_then(Value::as_f64).unwrap_or(0.0),
            queued: 0,
            model_usage: result.get("modelUsage").cloned().unwrap_or(Value::Null),
        };
        {
            let mut g = crate::held(&self.inner);
            next = g.queue.pop_front();
            if next.is_some() {
                g.state = State::Running;
                g.turn_started = Some(Instant::now());
                g.turns += 1;
            } else {
                g.state = State::Idle;
                g.idle_since = Instant::now();
                g.turn_started = None;
            }
            queued_len = g.queue.len();
        }
        let _ = self.events.send(Event::Result(TurnResult { queued: queued_len, ..tr }));
        if let Some(q) = next {
            let _ = self.write(&q.frame);
            let _ = self.events.send(Event::Turn { text: q.text, queued: queued_len });
        }
    }

    fn mark_exited(&self, code: Option<i32>) {
        let waiting;
        let error;
        {
            let mut g = crate::held(&self.inner);
            if g.exited {
                return;
            }
            g.exited = true;
            g.state = State::Exited;
            g.exit_code = code;
            if g.error.is_empty() && code.unwrap_or(0) != 0 {
                if let Some(last) = g.stderr_tail.back() {
                    g.error = last.clone();
                }
            }
            error = g.error.clone();
            waiting = std::mem::take(&mut g.waiting);
            g.pending_permissions.clear();
            let _ = &g.session_id;
        }
        for (_, tx) in waiting {
            let _ = tx.send(json!({"subtype": "error", "error": if error.is_empty() { "claude exited" } else { &error }}));
        }
        let _ = self.events.send(Event::Exit { code, error });
    }
}

/// What a session in `cwd` would know: its commands (built-ins, bundled
/// skills, the person's own skills and command files, plugins) and the
/// modes, models and effort levels on offer. Read from a headless child's
/// `initialize` reply, which costs no model call and leaves no transcript
/// (checked against 2.1.288: nothing is written until a message is sent),
/// about half a second. The child is stopped at once.
pub fn catalog(cwd: &str) -> Result<Catalog, DriverError> {
    let (tx, _rx) = mpsc::channel();
    let id = throwaway_session_id();
    let d = Driver::start(&id, cwd, false, "", "", tx)?;
    let caps = d.caps();
    d.stop();
    Ok(Catalog { commands: caps.commands, options: caps.options })
}

/// A fresh v4-shaped session id for a child that will never write a row.
fn throwaway_session_id() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut h = sha1_smol::Sha1::new();
    h.update(nanos.to_string().as_bytes());
    h.update(std::process::id().to_string().as_bytes());
    h.update(b"catalog");
    let x = h.digest().to_string();
    format!("{}-{}-4{}-a{}-{}", &x[..8], &x[8..12], &x[13..16], &x[17..20], &x[20..32])
}

/// The `can_use_tool` reply that answers a question: allow, with the
/// input the call was made with and the answers beside its questions.
pub fn question_decision(input: &Map<String, Value>, answers: Map<String, Value>) -> Value {
    let mut input = input.clone();
    input.insert("answers".into(), Value::Object(answers));
    json!({"behavior": "allow", "updatedInput": input})
}

/// A child of ours behind a session, whichever agent's: what the hub and
/// the window ask of one. Claude Code's is `Driver`, on its stream-json
/// wire; Codex's is `codex::CodexDriver`, on its app server's.
pub trait Drive: Send + Sync {
    fn agent(&self) -> AgentId;
    /// The session's id. An agent that names its own sessions has it only
    /// once started.
    fn session_id(&self) -> String;
    fn cwd(&self) -> String;
    fn state(&self) -> State;
    fn alive(&self) -> bool;
    fn caps(&self) -> Caps;
    fn mode(&self) -> String;
    fn model(&self) -> String;
    /// The effort level, where the child knows it; Claude Code's says it
    /// only in the transcript.
    fn effort(&self) -> String {
        String::new()
    }
    fn error(&self) -> String;
    fn idle_for(&self) -> Duration;
    fn turn_elapsed(&self) -> Option<Duration>;
    fn queued(&self) -> Vec<String>;
    fn drop_queued(&self, index: usize) -> bool;
    fn pending_permissions(&self) -> Vec<PermissionRequest>;
    /// The command for the agent's own terminal on this session, joined
    /// to this child so that the two are one session with one writer.
    /// None where the agent has no such thing.
    fn attach(&self) -> Option<Vec<String>> {
        None
    }
    fn stop(&self);
    /// Send a message; true when it waits behind a running turn.
    fn send(&self, text: &str, images: Vec<Value>) -> Result<bool, DriverError>;
    fn interrupt(&self) -> Result<(), DriverError>;
    /// Change the mode; the answer is the mode the agent now holds.
    fn set_mode(&self, mode: &str) -> Result<String, DriverError>;
    fn set_model(&self, model: &str) -> Result<(), DriverError>;
    /// Change the effort; true when that waits behind a running turn.
    fn set_effort(&self, effort: &str) -> Result<bool, DriverError>;
    fn answer_permission(&self, request_id: &str, allow: bool, message: &str);
    fn answer_question(&self, request_id: &str, answers: Map<String, Value>);
}

impl Drive for Driver {
    fn agent(&self) -> AgentId {
        AgentId::ClaudeCode
    }
    fn session_id(&self) -> String {
        self.session_id.clone()
    }
    fn cwd(&self) -> String {
        self.cwd.clone()
    }
    fn state(&self) -> State {
        Driver::state(self)
    }
    fn alive(&self) -> bool {
        Driver::alive(self)
    }
    fn caps(&self) -> Caps {
        Driver::caps(self)
    }
    fn mode(&self) -> String {
        Driver::mode(self)
    }
    fn model(&self) -> String {
        Driver::model(self)
    }
    fn error(&self) -> String {
        Driver::error(self)
    }
    fn idle_for(&self) -> Duration {
        Driver::idle_for(self)
    }
    fn turn_elapsed(&self) -> Option<Duration> {
        Driver::turn_elapsed(self)
    }
    fn queued(&self) -> Vec<String> {
        Driver::queued(self)
    }
    fn drop_queued(&self, index: usize) -> bool {
        Driver::drop_queued(self, index)
    }
    fn pending_permissions(&self) -> Vec<PermissionRequest> {
        Driver::pending_permissions(self)
    }
    fn stop(&self) {
        Driver::stop(self)
    }
    fn send(&self, text: &str, images: Vec<Value>) -> Result<bool, DriverError> {
        Driver::send(self, text, images)
    }
    fn interrupt(&self) -> Result<(), DriverError> {
        Driver::interrupt(self)
    }
    fn set_mode(&self, mode: &str) -> Result<String, DriverError> {
        Driver::set_mode(self, mode)
    }
    fn set_model(&self, model: &str) -> Result<(), DriverError> {
        Driver::set_model(self, model)
    }
    fn set_effort(&self, effort: &str) -> Result<bool, DriverError> {
        Driver::set_effort(self, effort)
    }
    fn answer_permission(&self, request_id: &str, allow: bool, message: &str) {
        Driver::answer_permission(self, request_id, allow, message)
    }
    fn answer_question(&self, request_id: &str, answers: Map<String, Value>) {
        Driver::answer_question(self, request_id, answers)
    }
}

/// Start Claude Code's headless child on a session, where the setting
/// chooses it over its CLI: resumed by its id, or new. Every other agent
/// runs as its CLI and nothing else (`cli`), and is refused here.
pub fn start(agent: AgentId, session_id: &str, cwd: &str, resume: bool, mode: &str, model: &str, events: Sender<Event>) -> Result<Arc<dyn Drive>, DriverError> {
    match agent {
        AgentId::ClaudeCode => Driver::start(session_id, cwd, resume, mode, model, events).map(|d| d as Arc<dyn Drive>),
        AgentId::Codex | AgentId::Antigravity | AgentId::Pi(_) => Err(DriverError(format!("{} runs as its own CLI on a terminal of ours, never as a child beside it", agent.display_name()))),
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            if let Some(mut child) = c.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_commands_output_is_read_while_it_runs() {
        let cmd = "gh auth refresh -h github.com -s workflow";
        let screen = "  Once the scope is added, I'll push the branch.\n\n✻ Cogitated for 2m 15s\n\n!  gh auth refresh -h github.com -s workflow\n  ⎿  ! One-time code (ECCB-B3D7) copied to clipboard\n     Open this URL to continue in your web browser: https://github.com/login/device\n\n────────────────────────\n! \n────────────────────────\n";
        assert_eq!(shell_output_on_screen(screen, cmd).as_deref(), Some("! One-time code (ECCB-B3D7) copied to clipboard\nOpen this URL to continue in your web browser: https://github.com/login/device"));
        // Begun and silent so far: nothing printed, and not "Running…".
        let begun = "!  gh auth refresh -h github.com -s workflow\n  ⎿  Running…\n\n──────\n";
        assert_eq!(shell_output_on_screen(begun, cmd).as_deref(), Some(""));
        // A blank row inside the output is kept; the next item ends it.
        let gap = "! ls\n  ⎿  a\n\n     b\n\n  Then the agent says.\n";
        assert_eq!(shell_output_on_screen(gap, "ls").as_deref(), Some("a\n\nb"));
        // Scrolled off the screen, or another command: not read.
        assert_eq!(shell_output_on_screen("  ⎿  a\n", "ls"), None);
        assert_eq!(shell_output_on_screen("! pwd\n  ⎿  /tmp\n", "ls"), None);
    }

    #[test]
    fn a_registry_path_has_its_variables_filled_in() {
        let path = std::env::var("PATH").unwrap();
        assert_eq!(expand_vars("%PATH%\\bin;C:\\Tools"), format!("{path}\\bin;C:\\Tools"));
        assert_eq!(expand_vars("%EMAKI_NOT_SET_ANYWHERE%\\x"), "%EMAKI_NOT_SET_ANYWHERE%\\x");
        assert_eq!(expand_vars("100%"), "100%");
    }

    /// A driver with no child behind it: frames go in through `on_frame`,
    /// events come out of the channel, writes fail as "exited".
    fn detached() -> (Arc<Driver>, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let d = Arc::new(Driver {
            session_id: "sid-1".into(),
            cwd: String::new(),
            child: Mutex::new(None),
            stdin: Mutex::new(None),
            inner: Arc::new(Mutex::new(Inner::new("sid-1", "", "", String::new()))),
            events: tx,
        });
        (d, rx)
    }

    /// Frames as Claude Code 2.1.283 writes them (`--verbose`, stream-json).
    /// If a release changes a key we read, this is the test that goes red.
    #[test]
    fn slash_commands_in_a_sentence() {
        let text = "please use my /ph-image skill, then /compact. See /usr/bin and a/b, (/model) /x.rs /review: ok";
        let names: Vec<&str> = slash_tokens(text).into_iter().map(|(a, b)| &text[a..b]).collect();
        assert_eq!(names, vec!["/ph-image", "/compact", "/model", "/review"]);
        assert!(acts_alone("compact") && acts_alone("model") && !acts_alone("ph-image") && !acts_alone("code-review"));
        assert_eq!(slash_token_at("use /ph-im now", 10), Some((4, 10, "ph-im".into())));
        assert_eq!(slash_token_at("use /ph-im now", 7), Some((4, 10, "ph".into())));
        assert_eq!(slash_token_at("/mod", 4), Some((0, 4, "mod".into())));
        assert_eq!(slash_token_at("a/mod", 5), None);
        assert_eq!(slash_token_at("use /ph-im now", 11), None);
        let known = |n: &str| n == "ph-image" || n == "compact";
        assert_eq!(mark_commands("use /ph-image and `/compact` or /nope\n```\n/compact\n```\n/compact", known), "use `/ph-image` and `/compact` or /nope\n```\n/compact\n```\n`/compact`");
    }

    #[test]
    fn frames_from_the_recorded_wire() {
        let (d, rx) = detached();
        d.on_frame(json!({
            "type": "system", "subtype": "init", "cwd": "/tmp/p", "session_id": "sid-1",
            "tools": ["Bash", "Read", "Edit"], "mcp_servers": [], "model": "claude-fable-5-1",
            "permissionMode": "acceptEdits", "slash_commands": ["compact", "review"],
            "skills": ["ph-app"], "agents": ["Explore"], "apiKeySource": "none",
            "output_style": "default", "uuid": "u-1"
        }));
        match rx.recv().unwrap() {
            Event::Init(caps) => {
                assert_eq!(caps.model, "claude-fable-5-1");
                assert_eq!(caps.mode, "acceptEdits");
                assert_eq!(caps.slash_commands, vec!["compact", "review"]);
                assert_eq!(caps.tools, vec!["Bash", "Read", "Edit"]);
            }
            other => panic!("expected Init, got {other:?}"),
        }

        d.on_frame(json!({
            "type": "control_request", "request_id": "req-7",
            "request": {"subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "toolu_1",
                        "input": {"command": "ls"}, "description": "List files"}
        }));
        match rx.recv().unwrap() {
            Event::Permission(p) => {
                assert_eq!(p.request_id, "req-7");
                assert_eq!(p.tool_name, "Bash");
                assert_eq!(p.input.get("command").and_then(Value::as_str), Some("ls"));
            }
            other => panic!("expected Permission, got {other:?}"),
        }
        assert!(crate::held(&d.inner).pending_permissions.contains_key("req-7"));

        // A question comes down the same wire and is answered in its input.
        d.on_frame(json!({
            "type": "control_request", "request_id": "req-8",
            "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "tool_use_id": "toolu_2",
                        "input": {"questions": [{"question": "Tea or coffee?", "header": "Drink", "options": [{"label": "Tea", "description": ""}, {"label": "Coffee", "description": ""}], "multiSelect": false}]}}
        }));
        match rx.recv().unwrap() {
            Event::Permission(p) => {
                assert!(p.is_question());
                let mut answers = Map::new();
                answers.insert("Tea or coffee?".into(), Value::String("Tea".into()));
                let decision = question_decision(&p.input, answers.clone());
                assert_eq!(decision["behavior"], "allow");
                assert_eq!(decision["updatedInput"]["answers"]["Tea or coffee?"], "Tea");
                assert_eq!(decision["updatedInput"]["questions"][0]["question"], "Tea or coffee?");
                d.answer_question("req-8", answers);
            }
            other => panic!("expected Permission, got {other:?}"),
        }
        assert!(matches!(rx.recv().unwrap(), Event::PermissionSettled(id) if id == "req-8"));
        assert!(!crate::held(&d.inner).pending_permissions.contains_key("req-8"));

        d.on_frame(json!({"type": "system", "subtype": "status", "permissionMode": "plan"}));
        assert!(matches!(rx.recv().unwrap(), Event::Mode(m) if m == "plan"));

        d.on_frame(json!({
            "type": "result", "subtype": "success", "is_error": false, "duration_ms": 1234,
            "duration_api_ms": 1000, "num_turns": 1, "result": "done", "session_id": "sid-1",
            "total_cost_usd": 0.0123, "usage": {"input_tokens": 1, "output_tokens": 2}, "uuid": "u-2"
        }));
        let result = loop {
            match rx.recv().unwrap() {
                Event::Result(r) => break r,
                _ => continue,
            }
        };
        assert_eq!(result.subtype, "success");
        assert!(!result.is_error);
        assert_eq!(result.duration_ms, 1234);
        assert!((result.cost_usd - 0.0123).abs() < 1e-9);
    }

    #[test]
    fn versions_compare_by_part() {
        use std::cmp::Ordering::*;
        assert_eq!(version_cmp("2.1.283", "2.1.283"), Equal);
        assert_eq!(version_cmp("2.1.290", "2.1.283"), Greater);
        assert_eq!(version_cmp("2.2", "2.1.283"), Greater);
        assert_eq!(version_cmp("1.9.9", "2.1.283"), Less);
        assert_eq!(version_cmp("", "2.1.283"), Less);
    }
}

#[cfg(test)]
mod unwrapped_tests {
    #[test]
    fn a_questions_paragraphs_stand_apart() {
        let lines = ["Switch model?", "Your next response will be slower and use more tokens", "This conversation is cached for the current model. Switching to Haiku 5.5 means the full", "history gets re-read."].map(String::from);
        assert_eq!(super::unwrapped(&lines), "Switch model?\nYour next response will be slower and use more tokens\nThis conversation is cached for the current model. Switching to Haiku 5.5 means the full history gets re-read.");
        assert_eq!(super::unwrapped(&["Which one?".to_string()]), "Which one?");
    }
}
