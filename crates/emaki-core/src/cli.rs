//! Every agent's session is its own CLI, on a terminal of ours with no
//! window (`pty::Pty`): the process the person would run in a terminal,
//! started once and kept for as long as the session is open. The rendered
//! layout reads the conversation from the agent's transcript and types
//! into that CLI as the person would; the CLI layout draws the same
//! terminal whole. Changing layouts changes what is drawn and nothing
//! else. There is no second process on a session, and nothing in the way
//! of the CLI (no editor protocol, no app server of its own).
//!
//! What differs from one agent to the next is here and nowhere else: how
//! its CLI is started and resumed, and how its screen is read (where its
//! input is and what is typed there, whether a turn runs, what it asks,
//! which mode it is in), the commands that change its model and effort,
//! and where a new session's id is found once its CLI has named it.
//! Claude Code's readers are `driver`'s, which came first; each other
//! agent's are written here against its own screens. A new agent is an
//! arm in each function (`docs/new-agent.md`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use unicode_width::UnicodeWidthStr;

use crate::driver::{self, is_rule, sgr_spans, strip_sgr, Dialog, DialogOption, Held, Working};
use crate::model::AgentId;
use crate::options::Choice;

/// The command that runs the agent's CLI on a session: resumed, or begun
/// in `mode` with `model` and `effort` (each empty for the CLI's own).
/// The program is found as the agents page finds it.
pub fn argv(agent: AgentId, session_id: &str, resume: bool, mode: &str, model: &str, effort: &str) -> Vec<String> {
    match agent {
        AgentId::ClaudeCode => crate::pty::claude_argv(session_id, resume, mode, model, effort),
        AgentId::Antigravity => {
            let bin = crate::antigravity::agy_binary().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "agy".into());
            let mut argv = vec![bin];
            // A new conversation is named by the CLI at its first message
            // (`found_session`); it takes no id of ours.
            if resume {
                argv.extend(["--conversation".into(), session_id.into()]);
            }
            // With no `--mode` the CLI starts in the mode it is set up
            // for: auto, from 1.6, on an account that has it, which its
            // foot says a second after it is up. `--mode` lists no
            // `default`, so that one is begun in plan, which is certain,
            // and gone to from there by its key (`first_steps`).
            match mode {
                "" | "auto" => {}
                "default" => argv.extend(["--mode".into(), "plan".into()]),
                _ => argv.extend(["--mode".into(), mode.into()]),
            }
            if !model.is_empty() && model != "default" {
                argv.extend(["--model".into(), model.into()]);
            }
            if !effort.is_empty() && effort != "default" {
                argv.extend(["--effort".into(), effort.into()]);
            }
            argv
        }
        AgentId::Codex => {
            let bin = crate::codex::codex_binary().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "codex".into());
            let mut argv = vec![bin];
            // From 0.180 Codex runs its sessions in one background process
            // for all its windows. A new one is kept in the process of its
            // own terminal, which is how the session it names is told from
            // another begun at the same moment (`found_session`). One
            // resumed is taken up as Codex does it: that process holds a
            // session for a while after its last window, and the session
            // is refused to any other meanwhile.
            if resume {
                argv.extend(["resume".into(), session_id.into()]);
            } else {
                if crate::codex::takes("--no-daemon") {
                    argv.push("--no-daemon".into());
                }
                argv.extend(crate::codex::mode_flags(mode));
            }
            if !model.is_empty() && model != "default" {
                argv.extend(["--model".into(), model.into()]);
            }
            if !effort.is_empty() && effort != "default" && crate::codex::takes_config() {
                argv.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
            }
            argv
        }
        AgentId::Pi(h) => {
            let mut argv = h.argv().unwrap_or_else(|| vec![h.program()]);
            // It takes our id for a new session, and either opens the one
            // of an id it has.
            argv.extend([if resume { "--session" } else { "--session-id" }.into(), session_id.into()]);
            if !model.is_empty() && model != "default" {
                argv.extend(["--model".into(), model.into()]);
            }
            if !effort.is_empty() && effort != "default" {
                argv.extend(["--thinking".into(), effort.into()]);
            }
            argv
        }
    }
}

/// Where the agent's CLI is, as the agents page finds it.
pub fn binary(agent: AgentId) -> Option<PathBuf> {
    match agent {
        AgentId::ClaudeCode => driver::claude_binary(),
        AgentId::Codex => crate::codex::codex_binary(),
        AgentId::Antigravity => crate::antigravity::agy_binary(),
        AgentId::Pi(h) => h.argv().map(|a| PathBuf::from(&a[0])),
    }
}

/// Whether the agent's CLI names a new session itself, so the window
/// begins it under an id of its own and follows it to the CLI's once
/// that is known (`found_session`). Claude Code and Pi take
/// ours (`--session-id`).
pub fn names_its_sessions(agent: AgentId) -> bool {
    !matches!(agent, AgentId::ClaudeCode | AgentId::Pi(_))
}

/// Something done in the CLI before a new session's first message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum First {
    Command(&'static str),
    /// Its ⇧Tab, until its screen names this mode.
    Mode(String),
    Lists(ListPick),
}

/// What of a new session's mode, model and effort its CLI takes no flag
/// for (`argv`): Codex's own lists and its `/plan`. Plan comes last, since
/// it has an effort of its own.
pub fn first_steps(agent: AgentId, mode: &str, model: &str, effort: &str) -> Vec<First> {
    if agent == AgentId::Antigravity && mode == "default" {
        return vec![First::Mode(mode.into())];
    }
    if agent != AgentId::Codex {
        return Vec::new();
    }
    let mut out = Vec::new();
    if !effort.is_empty() && effort != "default" && !crate::codex::takes_config() {
        out.extend(model_lists(agent, if model == "default" { "" } else { model }, effort).map(First::Lists));
    }
    if mode == crate::codex::PLAN {
        out.push(First::Command("/plan"));
    }
    out
}

/// The id the agent's CLI (process `pid`, started at `since` in `cwd`)
/// gave the session it began, once it has: `known` are the ids there
/// were before it started. The Antigravity CLI holds a lock of each
/// conversation it has open (`presence/<id>.lock`), made at the
/// conversation's first message; the one made since it started, and held
/// by its process where that can be asked, is its own.
pub fn found_session(agent: AgentId, pid: i32, cwd: &str, since: SystemTime, known: &HashSet<String>) -> Option<String> {
    match agent {
        AgentId::ClaudeCode | AgentId::Pi(_) => None,
        AgentId::Antigravity => {
            let dir = crate::paths::antigravity_home().join("presence");
            let fresh: Vec<String> = std::fs::read_dir(&dir)
                .ok()?
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().strip_suffix(".lock")?.to_string();
                    let made = e.metadata().ok()?.modified().ok()?;
                    (!known.contains(&name) && made >= since).then_some(name)
                })
                .collect();
            let paths = fresh.into_iter().map(|id| (dir.join(format!("{id}.lock")), id)).collect();
            its_own(pid, paths)
        }
        AgentId::Codex => {
            // The rollout file the CLI writes, made since it started, in
            // today's folder of its sessions, and open in its process.
            let root = crate::paths::codex_home().join("sessions");
            let mut fresh: Vec<(PathBuf, String)> = Vec::new();
            let now = chrono_day_dirs(&root);
            for day in now {
                for e in std::fs::read_dir(&day).into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    let Some(stem) = name.strip_suffix(".jsonl") else { continue };
                    let id = stem.get(stem.len().saturating_sub(36)..).unwrap_or("").to_string();
                    let made = e.metadata().ok().and_then(|m| m.modified().ok());
                    if id.len() == 36 && !known.contains(&id) && made.is_some_and(|m| m >= since) {
                        fresh.push((e.path(), id));
                    }
                }
            }
            let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
            let here = real(cwd);
            fresh.retain(|(p, _)| rollout_folder(p).is_none_or(|f| real(&f) == here));
            its_own(pid, fresh)
        }
    }
}

/// The ids of the sessions the agent has now, for `found_session` to
/// tell a new one from.
pub fn known_sessions(agent: AgentId) -> HashSet<String> {
    match agent {
        AgentId::ClaudeCode | AgentId::Pi(_) => HashSet::new(),
        AgentId::Antigravity => std::fs::read_dir(crate::paths::antigravity_home().join("presence"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".lock").map(str::to_string))
            .collect(),
        AgentId::Codex => {
            let root = crate::paths::codex_home().join("sessions");
            chrono_day_dirs(&root)
                .into_iter()
                .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let stem = name.strip_suffix(".jsonl")?;
                    stem.get(stem.len().saturating_sub(36)..).map(str::to_string)
                })
                .collect()
        }
    }
}

/// Codex's folders of sessions (`YYYY/MM/DD`) for the days either side of
/// today's in UTC: Codex names the folder by the local date, which is a
/// day ahead or behind UTC's for part of every day in most zones.
fn chrono_day_dirs(root: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for back in [-1i64, 0, 1] {
        let secs = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) - back * 86_400;
        let (y, m, d) = civil(secs.div_euclid(86_400));
        out.push(root.join(format!("{y:04}")).join(format!("{m:02}")).join(format!("{d:02}")));
    }
    out
}

/// A day counted from 1970-01-01 as its year, month and day.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Which of the new sessions' files the process has open. Another CLI, in a
/// terminal of the person's or another tab, may have begun one at the same
/// moment, so one alone is not taken for its own either. Where what a
/// process has open cannot be asked (`lsof`), one alone is.
fn its_own(pid: i32, fresh: Vec<(PathBuf, String)>) -> Option<String> {
    if fresh.is_empty() {
        return None;
    }
    match open_files(pid) {
        Some(open) => fresh.into_iter().find(|(p, _)| open.contains(p.to_string_lossy().as_ref())).map(|(_, id)| id),
        None if fresh.len() == 1 => fresh.into_iter().next().map(|(_, id)| id),
        None => None,
    }
}

/// What process `pid` has open, where that can be asked. Asked of the
/// system itself: this is on the window's own way too, which waits on no
/// program.
fn open_files(pid: i32) -> Option<HashSet<String>> {
    let open = files_open(pid);
    (!open.is_empty()).then_some(open)
}

#[cfg(target_os = "macos")]
fn files_open(pid: i32) -> HashSet<String> {
    /// `vnode_fdinfowithpath` of the system's `sys/proc_info.h`.
    #[repr(C)]
    struct Opened {
        file: [u64; 3],
        at: libc::vnode_info_path,
    }
    const VNODE: u32 = 1;
    const WITH_PATH: i32 = 2;
    let each = std::mem::size_of::<libc::proc_fdinfo>();
    // SAFETY: asked with no room, it says how much it would fill; then no
    // more than the room there is.
    let room = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) }.max(0) as usize / each;
    let mut fds: Vec<libc::proc_fdinfo> = Vec::with_capacity(room + 16);
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), (fds.capacity() * each) as i32) }.max(0) as usize / each;
    unsafe { fds.set_len(got.min(fds.capacity())) };
    let size = std::mem::size_of::<Opened>() as i32;
    fds.iter()
        .filter(|fd| fd.proc_fdtype == VNODE)
        .filter_map(|fd| {
            // SAFETY: plain numbers and letters, for which zeros will do.
            let mut one: Opened = unsafe { std::mem::zeroed() };
            let got = unsafe { libc::proc_pidfdinfo(pid, fd.proc_fd, WITH_PATH, (&raw mut one).cast(), size) };
            let path = one.at.vip_path.as_flattened();
            let bytes: Vec<u8> = path.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
            (got == size && !bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn files_open(pid: i32) -> HashSet<String> {
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten();
    fds.filter_map(|e| std::fs::read_link(e.path()).ok()).map(|p| p.to_string_lossy().into_owned()).collect()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn files_open(_pid: i32) -> HashSet<String> {
    HashSet::new()
}

/// The folder a rollout says it was begun in, from its first row.
fn rollout_folder(path: &std::path::Path) -> Option<String> {
    use std::io::BufRead;
    let mut line = String::new();
    std::io::BufReader::new(std::fs::File::open(path).ok()?).read_line(&mut line).ok()?;
    let row: serde_json::Value = serde_json::from_str(&line).ok()?;
    row.get("payload")?.get("cwd")?.as_str().map(str::to_string)
}

/// The command that sets the session's model, typed at the prompt; None
/// where the CLI has none that takes a name.
pub fn model_command(agent: AgentId, model: &str) -> Option<String> {
    match agent {
        AgentId::ClaudeCode | AgentId::Antigravity | AgentId::Pi(_) => Some(format!("/model {model}")),
        AgentId::Codex => None,
    }
}

/// The command that sets the session's effort, typed at the prompt.
pub fn effort_command(agent: AgentId, effort: &str) -> Option<String> {
    match agent {
        AgentId::ClaudeCode | AgentId::Antigravity => Some(format!("/effort {effort}")),
        AgentId::Pi(_) => Some(format!("/thinking {effort}")),
        AgentId::Codex => None,
    }
}

/// What is chosen, list after list, once the command that opens them is
/// typed: each step the choices that would do, the best first, by the words
/// the CLI's own list has for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPick {
    pub command: &'static str,
    pub steps: Vec<Vec<String>>,
}

/// How a mode is set in a CLI that has its own list for it and no command
/// that takes a name (Codex's `/permissions`).
pub fn mode_lists(agent: AgentId, mode: &str) -> Option<ListPick> {
    if agent != AgentId::Codex {
        return None;
    }
    let words: &[&str] = match mode {
        "read-only" => &["Read Only"],
        "workspace" => &["Approve for me", "Default", "Auto"],
        crate::codex::ASK => &["Ask for approval"],
        "danger-full-access" => &["Full Access"],
        named => return Some(ListPick { command: "/permissions", steps: vec![vec![named.to_string()]] }),
    };
    Some(ListPick { command: "/permissions", steps: vec![words.iter().map(|w| w.to_string()).collect()] })
}

/// The same for a model and an effort, both in Codex's `/model`: the
/// model (the one it is on, for none), then its level (the model's own,
/// for none: one the model does not take is in none of its lists).
pub fn model_lists(agent: AgentId, model: &str, effort: &str) -> Option<ListPick> {
    let model = if model.is_empty() { "(current)" } else { model };
    let level = if effort.is_empty() { vec!["(default)".into()] } else { vec![effort.to_string(), MORE.into(), "(default)".into()] };
    (agent == AgentId::Codex).then(|| ListPick { command: "/model", steps: vec![vec![model.to_string()], level] })
}

/// The size of the context's window, where the CLI's own account of it is on the screen (the Antigravity CLI's `/context`: "18.8k/512.0k tokens (3.7%)").
pub fn window_on_screen(agent: AgentId, text: &str) -> Option<u64> {
    if agent != AgentId::Antigravity || !text.contains("Context Usage") {
        return None;
    }
    text.lines().map(strip_sgr).find_map(|l| {
        let (_, of) = l.split_once(" tokens (")?.0.rsplit_once('/')?;
        let unit = match of.chars().last()?.to_ascii_lowercase() {
            'k' => 1e3,
            'm' => 1e6,
            _ => 1.0,
        };
        let n: f64 = of.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()?;
        Some((n * unit).round() as u64).filter(|n| *n > 0)
    })
}

/// How many times the screen says a command was refused because the CLI was still starting (Codex 0.180: "Model selection is disabled until startup completes.").
pub fn refused_as_it_starts(agent: AgentId, text: &str) -> usize {
    if agent == AgentId::Codex { text.matches("until startup completes").count() + text.matches("Session is still starting").count() } else { 0 }
}

/// The row of a list that opens another with more of the same.
pub const MORE: &str = "More reasoning";

/// Which choice of a list is the one wanted: the first of `want` the list
/// has, its words compared by letters and digits alone ("GPT-6-Luna" is
/// "GPT-6 Luna (current)"). "(default)" is the one the list marks so.
pub fn listed(d: &Dialog, want: &[String]) -> Option<usize> {
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let label = |s: &str| bare(s.split(" (").next().unwrap_or(s));
    let said = |w: &str| Some(bare(w)).filter(|w| w != "xhigh").unwrap_or_else(|| "extrahigh".into());
    want.iter().find_map(|w| {
        if w.starts_with('(') {
            return d.options.iter().position(|o| o.label.contains(w.as_str()));
        }
        d.options.iter().position(|o| label(&o.label) == said(w))
    })
}

/// What is typed in the agent's input, when its input is on the screen
/// (`text` with its colors): None while something else stands there.
pub fn prompt_words(agent: AgentId, text: &str) -> Option<String> {
    // A question on the screen is never the input, whatever stands near
    // it: words typed there and Return would answer it. Codex's update
    // question at its start ("› 1. Update now") was once read as its
    // input, and a message sent from the window chose to update.
    if agent != AgentId::ClaudeCode && dialog_on_screen(agent, text).is_some() {
        return None;
    }
    match agent {
        AgentId::ClaudeCode => driver::prompt_words(text),
        AgentId::Antigravity => agy_input(text).map(|(_, typed)| typed),
        AgentId::Codex => codex_input(text),
        AgentId::Pi(_) => pi_input(text).map(|rows| rows.join(" ").trim().to_string()),
    }
}

/// How many pictures the screen says a message has been given: the marks
/// Claude Code and Codex put in the input ("[Image #1]", those of the
/// messages above among them), and the line the Antigravity CLI puts over
/// it ("▸ 📎 2 media attached"). Pi keeps a picture's path as words.
pub fn pictures_on_screen(agent: AgentId, text: &str) -> usize {
    match agent {
        AgentId::ClaudeCode | AgentId::Codex => text.matches("[Image #").count(),
        AgentId::Antigravity => text.lines().map(strip_sgr).filter_map(|l| l.split_once("📎 ").and_then(|(_, r)| r.split_whitespace().next()?.parse().ok())).next_back().unwrap_or(0),
        AgentId::Pi(_) => 0,
    }
}

/// Whether the agent has come up as far as its input is worth typing in.
/// Codex 0.180 draws its input the moment it starts, with "? for
/// shortcuts" alone under it, and may then ask over it whether to trust
/// the folder; its foot names the model once it is past that.
pub fn up_on_screen(agent: AgentId, text: &str) -> bool {
    match agent {
        AgentId::Codex => codex_footer(text).is_some(),
        // Its input comes a moment before its foot, and that a moment
        // before the mode it starts in: with none named yet it reads as in
        // its default, and a key pressed to leave that one left auto.
        AgentId::Antigravity => agy_footer(text).is_some_and(|(mode, _, _)| !mode.is_empty()),
        AgentId::ClaudeCode | AgentId::Pi(_) => true,
    }
}

/// Whether the agent's input is on the screen and empty.
pub fn prompt_on_screen(agent: AgentId, text: &str) -> Option<bool> {
    prompt_words(agent, text).map(|t| t.is_empty())
}

/// What is typed in the agent's input as it was typed, line breaks and
/// all, and whether the input is in a shell mode.
pub fn prompt_text(agent: AgentId, text: &str) -> Option<(String, bool)> {
    match agent {
        AgentId::ClaudeCode => driver::prompt_text(text),
        AgentId::Antigravity => agy_input_lines(text).map(|rows| (rows.join("\n"), shell_on_screen(agent, text))),
        AgentId::Codex => codex_input(text).map(|t| (t, shell_on_screen(agent, text))),
        AgentId::Pi(_) => pi_input(text).map(|rows| (rows.join("\n").trim_end().to_string(), false)),
    }
}

/// The line that says a turn is running, when one is.
pub fn working_on_screen(agent: AgentId, text: &str) -> Option<Working> {
    match agent {
        AgentId::ClaudeCode => driver::working_on_screen(text),
        AgentId::Antigravity => spinner_line(text),
        AgentId::Codex => codex_working(text),
        AgentId::Pi(_) => pi_working(text),
    }
}

/// Whether the agent's own transcript says of every turn that it is over,
/// finished or stopped. Codex's does (`task_complete`, `turn_aborted`),
/// written as it happens, so a turn its transcript has open is running,
/// whatever its screen reads as.
pub fn writes_turn_ends(agent: AgentId) -> bool {
    matches!(agent, AgentId::Codex)
}

/// Whether the agent's screen says its last turn was stopped, where its
/// transcript does not: the Antigravity CLI writes no row for one stopped
/// before its first step, and says "⎿  Interrupted · What should
/// Antigravity CLI do instead?" as the last line over its input.
pub fn stopped_on_screen(agent: AgentId, text: &str) -> bool {
    if agent != AgentId::Antigravity || agy_input_lines(text).is_none() {
        return false;
    }
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let mut rules = (0..plain.len()).rev().filter(|i| is_rule(&plain[*i]));
    let Some(above) = rules.nth(1) else { return false };
    plain[..above].iter().rev().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim_start().strip_prefix('⎿').is_some_and(|r| r.trim_start().starts_with("Interrupted ·")))
}

/// A question the agent waits on, its choices numbered: by the agent, for
/// a digit to pick, or by their order where it has no numbers (Pi's). What
/// picks one is `choice_keys`.
pub fn dialog_on_screen(agent: AgentId, text: &str) -> Option<Dialog> {
    match agent {
        AgentId::ClaudeCode => driver::dialog_on_screen(text),
        AgentId::Antigravity => agy_trust(text).or_else(|| numbered_dialog(text, '>')),
        AgentId::Codex => match codex_box(text) {
            Some(asked) => numbered_dialog(&asked, '›'),
            // Over its foot stands its input, or a question with the keys that
            // take a choice under it. With no such keys a list there is a
            // reply's, or the person's own on its way out.
            None if codex_footer(text).is_some() && !text.lines().any(|l| { let l = strip_sgr(l).trim().to_lowercase(); l.starts_with("enter ") || l.starts_with("press enter ") }) => None,
            None => numbered_dialog(text, '›'),
        },
        AgentId::Pi(_) => pi_dialog(text),
    }
}

/// The keys that take choice `n` of the question on the screen: its digit,
/// or for Pi, whose lists take none, and a question of Codex's that a digit
/// only points in (`Dialog::confirm`), the arrows from the choice the
/// pointer is on and Return.
pub fn choice_keys(agent: AgentId, d: &Dialog, n: u32) -> String {
    match agent {
        AgentId::ClaudeCode | AgentId::Codex | AgentId::Antigravity if !d.confirm => n.to_string(),
        _ => {
            let place = |found: Option<usize>| found.unwrap_or(0) as i64;
            let by = place(d.options.iter().position(|o| o.n == n)) - place(d.options.iter().position(|o| o.cursor));
            format!("{}\r", if by < 0 { "\x1b[A" } else { "\x1b[B" }.repeat(by.unsigned_abs() as usize))
        }
    }
}

/// The question the agent's CLI asks as it starts in a folder it has not
/// been told to trust.
pub fn trust_on_screen(agent: AgentId, text: &str) -> bool {
    match agent {
        AgentId::ClaudeCode => driver::trust_on_screen(text),
        AgentId::Antigravity => text.lines().map(strip_sgr).any(|l| l.trim().trim_start_matches('>').trim() == "Yes, I trust this folder"),
        // Codex and Pi ask it as any question, which its card answers.
        AgentId::Codex | AgentId::Pi(_) => false,
    }
}

/// What stands where the input should be.
pub fn held_on_screen(agent: AgentId, text: &str) -> Held {
    match agent {
        AgentId::ClaudeCode => driver::held_on_screen(text),
        AgentId::Pi(_) if dialog_on_screen(agent, text).is_some() => Held::Asked,
        AgentId::Pi(_) => if pi_panel(text) { Held::Covered(String::new()) } else { Held::Other },
        _ => {
            if dialog_on_screen(agent, text).is_some() {
                return Held::Asked;
            }
            // Codex 0.180 on a session open somewhere else: Esc there
            // leaves the session for its list of them all.
            if text.lines().any(|l| strip_sgr(l).contains("This conversation is open in another app")) {
                return Held::Other;
            }
            // A list or picker over the input says what Esc does at its
            // foot ("esc to cancel", "esc Go Back").
            let foot: Vec<String> = text.lines().map(strip_sgr).filter(|l| !l.trim().is_empty()).rev().take(3).collect();
            if prompt_on_screen(agent, text).is_none() && foot.iter().any(|l| l.to_lowercase().contains("esc ")) {
                Held::Covered(String::new())
            } else {
                Held::Other
            }
        }
    }
}

/// Whether the agent's input goes into its shell mode only at the key "!"
/// pressed by itself: pasted with its command, the mark is a word of a
/// message, and the model is asked to run it.
pub fn shell_by_key(agent: AgentId) -> bool {
    match agent {
        AgentId::Antigravity => true,
        AgentId::ClaudeCode | AgentId::Codex | AgentId::Pi(_) => false,
    }
}

/// Whether a command run in the agent's shell is in its transcript. The
/// Antigravity CLI's is on its screen alone (`shell_said`).
pub fn writes_shell(agent: AgentId) -> bool {
    match agent {
        AgentId::Antigravity => false,
        AgentId::ClaudeCode | AgentId::Codex | AgentId::Pi(_) => true,
    }
}

/// What a command the person ran in the agent's shell (`!cmd`) has
/// printed so far, as the screen shows it, and whether it runs still.
/// `None` when the command is not on the screen. Pi writes nothing of a
/// session until it has a message, so a command that comes first is on
/// its screen alone, ended or not.
pub fn shell_output_on_screen(agent: AgentId, text: &str, command: &str) -> Option<(String, bool)> {
    match agent {
        AgentId::ClaudeCode => driver::shell_output_on_screen(text, command).map(|out| (out, true)),
        AgentId::Pi(_) => pi_shell(text, command),
        AgentId::Codex => codex_shell(text, command),
        AgentId::Antigravity => agy_shell(text, command),
    }
}

/// Whether the agent's input is in its shell mode, where what is typed
/// runs as a command.
pub fn shell_on_screen(agent: AgentId, text: &str) -> bool {
    match agent {
        AgentId::ClaudeCode => driver::shell_on_screen(text),
        AgentId::Codex => text.lines().map(strip_sgr).rfind(|l| !l.trim().is_empty()).is_some_and(|l| l.split("  ").any(|p| p.trim().starts_with(CODEX_SHELL))),
        AgentId::Antigravity => text.lines().map(strip_sgr).rfind(|l| !l.trim().is_empty()).is_some_and(|l| l.contains("activated bash mode")),
        // Pi's mark is a letter of its input like any other.
        AgentId::Pi(_) => false,
    }
}

/// The mode the agent's CLI says it is in, by the key of one of `modes`.
pub fn mode_on_screen(agent: AgentId, text: &str, modes: &[Choice]) -> Option<String> {
    match agent {
        AgentId::ClaudeCode => driver::mode_on_screen(text, modes),
        AgentId::Antigravity => {
            let (mode, _, _) = agy_footer(text)?;
            let key = if mode.is_empty() { "default".to_string() } else { mode };
            modes.iter().find(|m| m.key == key).map(|m| m.key.clone()).or(Some(key))
        }
        // Codex names its plan mode alone; at its input with no word of it,
        // it is in whichever other it was in, and the key is empty.
        AgentId::Codex => {
            codex_input(text)?;
            let foot = text.lines().map(strip_sgr).rfind(|l| !l.trim().is_empty())?;
            Some(if foot.contains("Plan mode") { crate::codex::PLAN.into() } else { String::new() })
        }
        // Pi has no modes: it asks leave for nothing.
        AgentId::Pi(_) => None,
    }
}

/// The model's name and the effort the agent's CLI shows it is on, where
/// its screen says (the Antigravity CLI's foot does).
pub fn model_on_screen(agent: AgentId, text: &str) -> Option<(String, String)> {
    match agent {
        AgentId::Antigravity => agy_footer(text).map(|(_, model, effort)| (model, effort)),
        AgentId::Codex => codex_footer(text),
        AgentId::Pi(_) => pi_footer(text),
        AgentId::ClaudeCode => None,
    }
}

/// What the agent's CLI puts up for the person to read that is not part
/// of the conversation, which the rendered layout keeps behind the bell
/// under the composer, in its own color: Claude Code's line beside its
/// prompt, the Antigravity CLI's box over its input ("┃ Auto is now the
/// default agent mode"), Codex's warnings, in its panel's words or as its
/// foot's "⚠ 1 warning" with the key that opens the panel.
pub fn notes_on_screen(agent: AgentId, text: &str) -> Vec<driver::ScreenNote> {
    match agent {
        AgentId::ClaudeCode => driver::notes_on_screen(text),
        AgentId::Codex => codex_note(text).into_iter().collect(),
        AgentId::Antigravity => agy_note(text).into_iter().collect(),
        AgentId::Pi(_) => pi_note(text).into_iter().collect(),
    }
}

/// A warning the agent's CLI holds under its prompt while it stands in
/// the way of the turn, which the rendered layout says in the tray:
/// Claude Code's usage limit reached. The others' warnings are notes.
pub fn warning_on_screen(agent: AgentId, text: &str) -> Option<driver::ScreenWarning> {
    match agent {
        AgentId::ClaudeCode => driver::warning_on_screen(text),
        _ => None,
    }
}

/// The messages the agent's CLI holds to send when the turn running is
/// over, as it lists them over its input.
pub fn queued_on_screen(agent: AgentId, text: &str) -> Vec<String> {
    match agent {
        AgentId::Antigravity => text
            .lines()
            .map(strip_sgr)
            .filter_map(|l| l.trim_start().strip_prefix("▸ ").and_then(|r| r.strip_suffix("(alt+m to send immediately)")).map(|r| r.trim().to_string()))
            .collect(),
        AgentId::Pi(_) => pi_queued(text),
        _ => Vec::new(),
    }
}

// -- the Antigravity CLI's screen (1.6.3) ----------------------------------
//
// Its input is a box of two rules as wide as the screen with "> " and what
// is typed between them, its hint drawn in gray; under it the foot, keys
// at the left ("? for shortcuts", "esc to cancel" while a turn runs) and
// at the right "<mode> · <model> · <effort>", the mode left out for the
// default. Each message in the conversation stands under a shorter rule,
// so the box is the last two rules of one length. A turn running has a
// braille spinner over the input ("⡿  Generating...", "Running
// command... 6s"); a message sent while it runs waits over the input
// ("▸ say hi (alt+m to send immediately)"). Leave for a command is a
// question under a rule: "Requesting permission for:", the command, "Run
// this command?", numbered choices the pointer ">" is on, a digit picks
// one, and a no ends the turn.

/// The gray the Antigravity CLI draws its hints in.
const AGY_HINT: u32 = 0x666666;

/// The input box's rows (the first without its "> "), and its words.
fn agy_input(text: &str) -> Option<(Vec<String>, String)> {
    let rows = agy_input_lines(text)?;
    let typed = rows.join(" ").trim().to_string();
    Some((rows, typed))
}

fn agy_input_lines(text: &str) -> Option<Vec<String>> {
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let above = (0..below).rev().find(|i| is_rule(&plain[*i]))?;
    let width = |i: usize| plain[i].trim().chars().count();
    // "!" stands where ">" does while the input is in its shell mode.
    let mark = plain[above + 1].trim_start().chars().next();
    if below - above < 2 || width(above) != width(below) || !matches!(mark, Some('>' | '!')) {
        return None;
    }
    let rows: Vec<String> = styled[above + 1..below]
        .iter()
        .enumerate()
        .map(|(ix, l)| {
            let lit: String = sgr_spans(l).into_iter().filter(|(_, c)| *c != Some(AGY_HINT)).map(|(t, _)| t).collect();
            let lit = if ix == 0 { lit.trim_start().strip_prefix(['>', '!']).unwrap_or_default().to_string() } else { lit };
            let lit = lit.strip_prefix(' ').unwrap_or(&lit).to_string();
            let lit = if ix > 0 { lit.strip_prefix(' ').unwrap_or(&lit).to_string() } else { lit };
            lit.trim_end().to_string()
        })
        .collect();
    // A panel of its own ("/usage") stands under the empty input and has
    // the keys: its foot says what Esc does, where the input's says none.
    let closes = |l: &String| {
        let l = l.to_lowercase();
        l.split(" · ").any(|k| matches!(k.trim(), "esc close" | "esc cancel" | "esc back" | "esc go back"))
    };
    if rows.iter().all(|r| r.trim().is_empty()) && plain[below + 1..].iter().any(closes) {
        return None;
    }
    Some(rows)
}

/// The box the Antigravity CLI puts over its input, each row behind a
/// bar in its color: a title in bold, what it says, and "esc to dismiss"
/// in its gray, which is left out.
fn agy_note(text: &str) -> Option<driver::ScreenNote> {
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let below = (0..plain.len()).rev().find(|i| is_rule(&plain[*i]))?;
    let above = (0..below).rev().find(|i| is_rule(&plain[*i]))?;
    let top = (0..above).rev().take_while(|i| plain[*i].trim_start().starts_with('┃')).last()?;
    let mut color = None;
    let mut lines = Vec::new();
    for l in &styled[top..above] {
        let spans = sgr_spans(l);
        color = color.or_else(|| spans.iter().find(|(t, _)| t.contains('┃')).and_then(|(_, c)| *c));
        let words: String = spans.into_iter().filter(|(t, c)| !t.contains('┃') && *c != Some(AGY_HINT)).map(|(t, _)| t).collect();
        let words = words.trim();
        if !words.is_empty() {
            lines.push(words.to_string());
        }
    }
    let mut said = String::new();
    for l in lines {
        if !said.is_empty() {
            said.push_str(if said.ends_with(['.', '!', '?', ':']) { " " } else { ". " });
        }
        said.push_str(&l);
    }
    (!said.is_empty()).then(|| driver::ScreenNote { text: said, color, view: None })
}

/// The last block of the Antigravity CLI's that is this command: "! " and
/// the command after a mark, a ring while it runs and a disc once it has
/// ended, and what it printed under "⎿" once it has. A long output is cut
/// at its head ("<output +21 lines>").
fn agy_shell(text: &str, command: &str) -> Option<(String, bool)> {
    let lines: Vec<String> = text.lines().map(strip_sgr).collect();
    let want = despaced(command);
    // Held behind a turn, it has not begun.
    if lines.iter().any(|l| l.trim_start().strip_prefix("▸ ").is_some_and(|r| despaced(r) == want)) {
        return None;
    }
    let at = lines.iter().rposition(|l| l.starts_with(['○', '●']) && l[3..].trim_start().strip_prefix("! ").map(despaced).is_some_and(|said| !said.is_empty() && want.starts_with(&said)))?;
    let mut said = despaced(lines[at][3..].trim_start().trim_start_matches("! "));
    let mut i = at + 1;
    // A command longer than a row goes on at the screen's edge.
    while i < lines.len() && said.len() < want.len() && want[said.len()..].starts_with(&despaced(&lines[i])) && !lines[i].trim().is_empty() {
        said.push_str(&despaced(&lines[i]));
        i += 1;
    }
    let runs = lines[at].starts_with('○') && spinner_line(text).is_some();
    let Some(first) = lines.get(i).and_then(|l| l.strip_prefix("  ⎿  ")) else { return Some((String::new(), runs)) };
    let mut out = vec![first.to_string()];
    out.extend(lines[i + 1..].iter().map_while(|l| if l.trim().is_empty() { Some(String::new()) } else { l.strip_prefix("     ").map(str::to_string) }));
    if let Some(last) = out.iter_mut().rfind(|l| !l.trim().is_empty()) {
        *last = last.trim_end().trim_end_matches("(ctrl+o to expand)").trim_end().to_string();
    }
    if let Some(n) = out[0].trim().strip_prefix("<output +").and_then(|r| r.strip_suffix(" lines>")) {
        out[0] = format!("… +{n}");
    }
    Some((out.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n").trim_end().to_string(), runs))
}

/// Words less their spaces, to be told by where a screen has broken them
/// over its rows.
fn despaced(s: &str) -> String {
    s.split_whitespace().collect()
}

/// The Antigravity CLI's foot: its mode (empty for the default), the
/// model's name and the effort.
fn agy_footer(text: &str) -> Option<(String, String, String)> {
    let last = text.lines().map(strip_sgr).rfind(|l| !l.trim().is_empty())?;
    let right = last.trim_end().rsplit("  ").next()?.trim().to_string();
    // From 1.6 what waits on the person elsewhere follows ("⚑ 1 needs you ·
    // alt+[ agents").
    let mut parts: Vec<&str> = right.split(" · ").map(str::trim).take_while(|p| !p.starts_with(['⚑', '●']) && !p.starts_with("alt+")).collect();
    let mode = if matches!(parts.first(), Some(&("auto" | "plan" | "accept-edits"))) { parts.remove(0) } else { "" };
    match parts.as_slice() {
        [model, effort] => Some((mode.into(), model.to_string(), effort.to_string())),
        [other, model, effort] if mode.is_empty() => Some((other.to_string(), model.to_string(), effort.to_string())),
        _ => None,
    }
}

/// A spinner of braille dots, two spaces and what is going on, ending in
/// "..." and the time it has taken: the working line of the CLIs that
/// draw one so.
fn spinner_line(text: &str) -> Option<Working> {
    text.lines().rev().filter(|l| !strip_sgr(l).trim().is_empty()).take(14).find_map(|line| {
        let spans = sgr_spans(line);
        let plain: String = spans.iter().map(|(t, _)| t.as_str()).collect();
        let t = plain.trim_start();
        let mark = t.chars().next()?;
        if !('\u{2801}'..='\u{28ff}').contains(&mark) {
            return None;
        }
        let rest = t[mark.len_utf8()..].trim_start();
        let end = rest.find("...")? + 3;
        let verb = rest[..end].trim();
        // The Antigravity CLI coming up is no turn.
        if verb.is_empty() || !verb.chars().next()?.is_alphabetic() || verb == "Signing in..." {
            return None;
        }
        let detail = rest[end..].trim();
        Some(Working { verb: verb.replace("...", "…"), color: spans.iter().find(|(t, _)| t.contains(mark)).and_then(|(_, c)| *c), detail: if detail.is_empty() { Vec::new() } else { vec![(detail.to_string(), None)] } })
    })
}

/// The Antigravity CLI's question about a folder new to it (1.6.3), its two answers in a list with no numbers: taken by the arrows and Return.
fn agy_trust(text: &str) -> Option<Dialog> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let bare = |l: &str| l.trim().trim_start_matches('>').trim().to_string();
    let first = plain.iter().position(|l| bare(l) == "Yes, I trust this folder")?;
    let asked = plain[..first].iter().rposition(|l| l.trim().ends_with('?'))?;
    let options: Vec<DialogOption> = plain[first..].iter().take_while(|l| !l.trim().is_empty()).zip(1..).map(|(l, n)| DialogOption { n, label: bare(l), detail: String::new(), checked: None, cursor: l.trim_start().starts_with('>') }).collect();
    let body = plain[asked..first].iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    (options.len() >= 2).then(|| Dialog { body, options, confirm: true, ..Default::default() })
}

/// A question of Codex's drawn in a box over the conversation, its input left standing under it ("Enable full access?", 0.180): the box alone, as a screen of its own. What it does not cover of the conversation stands on its left and right on the same rows. The row the pointer is on is lit from edge to edge of the box, and its title is bold.
fn codex_box(text: &str) -> Option<String> {
    if !text.contains("\x1b[7m›") {
        return None;
    }
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let mut rules = (0..plain.len()).rev().filter(|i| is_rule(&plain[*i]));
    let (close, open) = (rules.next()?, rules.next()?);
    plain[open + 1..close].iter().find(|l| !l.trim().is_empty()).filter(|l| l.starts_with(['›', '!']))?;
    // The row lit, by its text up to the light and the text in it.
    let (at, before, lit) = (0..open).rev().find_map(|i| {
        let from = styled[i].find("\x1b[7m›")?;
        let mut end = from;
        while let Some(e) = styled[i][end..].find("\x1b[0m") {
            end += e + 4;
            if !styled[i][end..].starts_with("\x1b[1m\x1b[7m") && !styled[i][end..].starts_with("\x1b[7m") {
                break;
            }
        }
        let end = if end == from { styled[i].len() } else { end };
        Some((i, strip_sgr(&styled[i][..from]), strip_sgr(&styled[i][from..end])))
    })?;
    let (left, wide) = (before.width(), lit.width());
    let cut = |l: &str| -> String {
        let inside = |i: usize| (left..left + wide).contains(&l[..i].width());
        l.char_indices().filter(|(i, _)| inside(*i)).map(|(_, c)| c).collect::<String>().trim_end().to_string()
    };
    let foot = (at..open).find(|i| {
        let l = cut(&plain[*i]);
        l.trim_start().starts_with("enter ") && l.contains(" · esc ")
    })?;
    let title = (0..at).rev().find(|i| {
        let l = cut(&plain[*i]);
        !l.trim().is_empty() && styled[*i].contains(&format!("\x1b[1m{}", l.trim()))
    })?;
    Some((title..=foot).map(|i| cut(&plain[i])).collect::<Vec<_>>().join("\n"))
}

/// A question with numbered choices under the last rule on the screen:
/// the lines over the first choice are what is asked, a choice's own
/// lines under it are its detail, and the foot of keys is left out.
/// `pointer` is the mark the CLI puts on the choice it is on.
fn numbered_dialog(text: &str, pointer: char) -> Option<Dialog> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let end = plain.iter().rposition(|l| !l.trim().is_empty())? + 1;
    let start = (0..end).rev().find(|i| is_rule(&plain[*i])).map(|i| i + 1).unwrap_or(0);
    let option = |l: &str| -> Option<(u32, bool, String)> {
        let t = l.trim_start();
        let cursor = t.starts_with(pointer);
        let t = t.trim_start_matches(pointer).trim_start();
        let dot = t.find(". ")?;
        let n: u32 = t[..dot].parse().ok()?;
        let label = t[dot + 2..].trim();
        (!label.is_empty()).then(|| (n, cursor, label.to_string()))
    };
    // What is asked is the run of lines just over the first choice, to a
    // blank line or the rule: on a screen with no rule over its question
    // (Codex's) the conversation above is no part of it.
    // The choices are the ones the pointer is among: a numbered list in a
    // reply still on the screen is none of them.
    let pointed = (start..end).rev().find(|i| option(&plain[*i]).is_some_and(|o| o.1));
    let from = pointed.map_or(start, |p| (start..p).rev().find(|i| plain[*i].trim().is_empty()).map_or(start, |i| i + 1));
    let first = (from..end).find(|i| option(&plain[*i]).is_some())?;
    // Blank lines just over the choices are passed over first.
    let over = (start..first).rev().find(|i| !matches!(plain[*i].trim(), "" | "↑")).map(|i| i + 1).unwrap_or(start);
    let start = (start..over).rev().find(|i| plain[*i].trim().is_empty()).map(|i| i + 1).unwrap_or(start).max(over.saturating_sub(10));
    let mut d = Dialog::default();
    // The list's first rows are over what it shows.
    let scrolled = first > 0 && plain[first - 1].trim() == "↑";
    for l in &plain[start..end] {
        let t = l.trim();
        // The choices end at a blank line: what stands under it is the
        // screen's foot, no part of the question.
        if t.is_empty() && !d.options.is_empty() {
            d.confirm = plain[start..end].iter().any(|l| l.trim_start().to_lowercase().starts_with("enter continue"));
            break;
        }
        let lower = t.to_lowercase();
        d.confirm |= lower.starts_with("enter continue");
        // Codex's marks over and under a list longer than it shows.
        if t == "↑" || t == "↓" {
            continue;
        }
        if t.is_empty() || lower.starts_with("esc to") || lower.contains("navigate") || lower.contains("enter continue") || lower.contains("enter confirm") || lower.contains(" · ") && d.options.len() >= 2 && option(l).is_none() {
            continue;
        }
        // Several questions at once, one at a time: "Question 1/2 (2
        // unanswered)" over Codex's, "Question 1/2: Fruit" over the
        // Antigravity CLI's, whose words after the colon are what is
        // asked. Each is a tab, and ← and → go between them.
        if d.options.is_empty() && d.body.is_empty() {
            if let Some((at, of, rest)) = question_of(t) {
                d.tabs = (1..=of).map(|k| (format!("Question {k}"), false)).collect();
                d.current = Some(at - 1);
                if !rest.is_empty() {
                    d.body.push(rest);
                }
                continue;
            }
        }
        if let Some((n, cursor, label)) = option(l) {
            // A choice and what it means side by side, in two columns
            // (Codex's "Apple              Select Apple.").
            let (label, detail) = match label.split_once("  ") {
                Some((a, b)) if !b.trim().is_empty() => (a.trim().to_string(), b.trim().to_string()),
                _ => (label, String::new()),
            };
            d.options.push(DialogOption { n, label, detail, checked: None, cursor });
            continue;
        }
        match d.options.last_mut() {
            Some(o) => {
                if !o.label.is_empty() && l.starts_with("     ") && o.detail.is_empty() {
                    o.label.push(' ');
                    o.label.push_str(t);
                } else {
                    if !o.detail.is_empty() {
                        o.detail.push(' ');
                    }
                    o.detail.push_str(t);
                }
            }
            None => d.body.push(t.to_string()),
        }
    }
    // Leave is asked: what for stands over the question, or under it, and
    // is said with it. Without it the card asked "Accept this file edit?"
    // and not of which file, or what was changed in it.
    let yes_no = d.options.first().is_some_and(|o| o.label.starts_with("Yes")) && d.options.iter().any(|o| o.label.starts_with("No"));
    if yes_no && d.tabs.is_empty() {
        if let Some((asked, what)) = leave_asked(&plain, first, pointer) {
            d.body = what;
            d.body.push(asked);
            d.approval = true;
        }
        for o in &mut d.options {
            // The key that takes it, which the card's own choices are.
            if let Some(at) = o.label.rfind(" (").filter(|at| o.label.ends_with(')') && matches!(&o.label[at + 2..o.label.len() - 1], "y" | "n" | "p" | "a" | "d" | "esc")) {
                o.label.truncate(at);
            }
        }
    }
    // One choice alone is a list of Codex's with only that in it.
    let enough = d.options.len() >= 2 || d.options.len() == 1 && plain[start..end].iter().any(|l| l.contains("esc back"));
    (enough && !d.body.is_empty() && (d.options.first().is_some_and(|o| o.n == 1) || scrolled)).then_some(d)
}

/// What a CLI asks leave for, and the question: the choices begin at line `first`. Codex puts the question first ("Would you like to run the following command?"), then why and the command; the Antigravity CLI a file and its change, or a command, under its rule, and then the question.
fn leave_asked(plain: &[String], first: usize, pointer: char) -> Option<(String, Vec<String>)> {
    let kept = |from: usize, to: usize| -> Vec<String> {
        let aside = |t: &str| t.is_empty() || t.starts_with("shift+tab ") || t == "Requesting permission for:" || t == "Environment: local";
        let lines: Vec<&str> = plain[from..to].iter().map(|l| l.trim_end()).filter(|l| !aside(l.trim())).collect();
        let indent = lines.iter().map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        lines.iter().map(|l| l[indent..].to_string()).collect()
    };
    if pointer == '›' {
        let at = (first.saturating_sub(60)..first).rev().find(|i| plain[*i].trim_start().starts_with("Would you like to "))?;
        // A question long enough to wrap ends at its mark.
        let end = (at..first).find(|i| plain[*i].trim_end().ends_with('?'))?;
        let asked = plain[at..=end].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        return Some((asked, kept(end + 1, first)));
    }
    let rule = (0..first).rev().find(|i| is_rule(&plain[*i]))?;
    let asked = (rule + 1..first).rev().find(|i| !plain[*i].trim().is_empty())?;
    let what = kept(rule + 1, asked);
    (!what.is_empty()).then(|| (plain[asked].trim().to_string(), what))
}

/// "Question 1/2 (2 unanswered)" or "Question 1/2: Fruit": which of how
/// many, and what follows a colon.
fn question_of(t: &str) -> Option<(usize, usize, String)> {
    let rest = t.strip_prefix("Question ")?;
    let (at, rest) = rest.split_once('/')?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let (of, rest) = rest.split_at(digits);
    let (at, of): (usize, usize) = (at.parse().ok()?, of.parse().ok()?);
    let words = rest.trim().strip_prefix(':').map(|w| w.trim().to_string()).unwrap_or_default();
    (at >= 1 && at <= of && of >= 2).then_some((at, of, words))
}

// -- Pi's screen (1.11.0) --------------------------------------------------
//
// Its input is what stands between the last two rules, with no mark before
// it and a block for a cursor; a turn running is said in the rule over it
// ("── ⠼ Working ───"), and a message sent meanwhile waits over that
// ("Steering: also say bye", "Follow-up: …", and how to take them back).
// Under it the slash list while one is open, then the foot: the folder,
// and the figures with the model and its level at the right ("gpt-6-luna •
// low", the provider before it in brackets where there are several). A
// question or a panel takes the input's place between the same rules, and
// its last line, written dim, is its keys. Pi asks nothing itself but
// whether to trust a folder; its extensions ask, with a list that has a
// pointer and no numbers.

/// A rule of Pi's, whole or with words set in it.
fn pi_rule(plain: &str) -> bool {
    // It may stand a column or two in, after a character counted otherwise.
    let l = plain.trim();
    l.starts_with("──") && l.ends_with('─') && l.chars().filter(|c| *c == '─').count() >= 10
}

/// The rows between the last two rules, with their colors, and the rule
/// over them.
fn pi_box(text: &str) -> Option<(Vec<&str>, String)> {
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let below = plain.iter().rposition(|l| pi_rule(l))?;
    let above = plain[..below].iter().rposition(|l| pi_rule(l))?;
    Some((styled[above + 1..below].to_vec(), plain[above].clone()))
}

/// The line of keys a question or a panel ends in, by its place in the
/// box: written dim, as nothing typed is.
fn pi_keys(rows: &[&str]) -> Option<usize> {
    let at = rows.iter().rposition(|l| !strip_sgr(l).trim().is_empty())?;
    let plain = strip_sgr(rows[at]).to_lowercase();
    (undim(rows[at]).trim().is_empty() && plain.contains("cancel") && (plain.contains("escape") || plain.contains("esc"))).then_some(at)
}

/// Whether something other than the input stands between the rules.
fn pi_panel(text: &str) -> bool {
    let Some((rows, _)) = pi_box(text) else { return false };
    // The session tree has no line of keys but its place in the list.
    pi_keys(&rows).is_some() || rows.iter().rev().map(|l| strip_sgr(l)).find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim().strip_prefix('(').and_then(|r| r.strip_suffix(')')).is_some_and(|r| r.split_once('/').is_some_and(|(a, b)| a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok())))
}

/// What Pi says went wrong with a command, as the last thing over its input ("Error: Compaction failed: Nothing to compact (session too small)"). It is in no transcript, and nothing in the rendered layout answered the command.
fn pi_note(text: &str) -> Option<driver::ScreenNote> {
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let below = plain.iter().rposition(|l| pi_rule(l))?;
    let above = plain[..below].iter().rposition(|l| pi_rule(l))?;
    let last = plain[..above].iter().rposition(|l| !l.trim().is_empty())?;
    let first = plain[..last].iter().rposition(|l| l.trim().is_empty()).map_or(0, |i| i + 1);
    let said = plain[first..=last].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
    let words = said.strip_prefix("Error: ")?;
    Some(driver::ScreenNote { text: words.to_string(), color: sgr_spans(styled[first]).iter().find_map(|(t, c)| c.filter(|_| !t.trim().is_empty())), view: None })
}

fn pi_input(text: &str) -> Option<Vec<String>> {
    let (rows, _) = pi_box(text)?;
    (!pi_panel(text)).then(|| rows.iter().map(|l| strip_sgr(l).trim_end().to_string()).collect())
}

fn pi_working(text: &str) -> Option<Working> {
    let (_, over) = pi_box(text)?;
    let words = over.trim_start_matches('─').trim_start();
    let mark = words.chars().next().filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))?;
    let verb = words[mark.len_utf8()..].trim().trim_end_matches('─').trim();
    (!verb.is_empty()).then(|| Working { verb: format!("{}…", verb.trim_end_matches(['.', '…'])), color: None, detail: Vec::new() })
}

/// A list an extension or Pi itself asks to choose from: what is asked, a
/// blank line, the choices with "→" on one, and the keys.
fn pi_dialog(text: &str) -> Option<Dialog> {
    let (rows, _) = pi_box(text)?;
    let keys = pi_keys(&rows)?;
    // A picker of Pi's own (`/model`) says it another way, and is a panel.
    if !strip_sgr(rows[keys]).contains("enter select") {
        return None;
    }
    let plain: Vec<String> = rows[..keys].iter().map(|l| strip_sgr(l).trim_end().to_string()).collect();
    let last = plain.iter().rposition(|l| !l.is_empty())?;
    let first = plain[..last].iter().rposition(|l| l.is_empty()).map_or(0, |i| i + 1);
    let mut d = Dialog { body: plain[..first].iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(), ..Default::default() };
    for l in &plain[first..=last] {
        let label = l.trim_start();
        let cursor = label.starts_with('→');
        let label = label.trim_start_matches('→').trim();
        // "(3/12)": where a long list is scrolled to.
        if label.is_empty() || label.starts_with('(') && label.ends_with(')') && label.contains('/') && label[1..].starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        d.options.push(DialogOption { n: d.options.len() as u32 + 1, label: label.to_string(), cursor, ..Default::default() });
    }
    (!d.body.is_empty() && d.options.len() >= 2 && d.options.iter().any(|o| o.cursor)).then_some(d)
}

/// The last block of Pi's that is this command: between two rules, "$ "
/// and the command, what it printed, and "Running..." while it runs.
fn pi_shell(text: &str, command: &str) -> Option<(String, bool)> {
    let lines: Vec<String> = text.lines().map(strip_sgr).collect();
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let want = squash(command);
    let at = (1..lines.len()).rev().find(|&i| {
        pi_rule(&lines[i - 1]) && lines[i].trim_start().strip_prefix("$ ").map(squash).is_some_and(|said| !said.is_empty() && want.starts_with(&said))
    })?;
    let end = (at + 1..lines.len()).find(|&i| pi_rule(&lines[i]))?;
    let mut rows = &lines[at + 1..end];
    let runs = rows.last().is_some_and(|l| l.contains("Running... ("));
    if runs {
        rows = &rows[..rows.len() - 1];
    }
    // A command longer than a row goes on under itself, up to the blank
    // row over the output.
    if squash(lines[at].trim_start().trim_start_matches("$ ")) != want {
        rows = rows.iter().position(|l| l.trim().is_empty()).map_or(&[], |i| &rows[i..]);
    }
    let out: Vec<&str> = rows.iter().map(|l| l.strip_prefix(' ').unwrap_or(l).trim_end()).collect();
    Some((out.join("\n").trim_matches('\n').to_string(), runs))
}

/// The model at the right of Pi's foot, as `/model` takes it where the
/// provider is said, and its level; a level of none is "off".
fn pi_footer(text: &str) -> Option<(String, String)> {
    let last = text.lines().map(strip_sgr).rfind(|l| !l.trim().is_empty())?;
    let right = last.trim_end().rsplit("  ").next()?.trim();
    let (provider, rest) = match right.strip_prefix('(').and_then(|r| r.split_once(") ")) {
        Some((p, rest)) => (p, rest),
        None => ("", right),
    };
    let (model, level) = rest.split_once(" • ").unwrap_or((rest, ""));
    let level = level.trim().strip_prefix("thinking ").unwrap_or(level.trim());
    // Cut short by a narrow screen, it names no model and no level.
    let whole = model.starts_with(|c: char| c.is_ascii_alphanumeric()) && model.chars().all(|c| c.is_ascii_graphic()) && (level.is_empty() || crate::pi::LEVELS.contains(&level));
    whole.then(|| (crate::pi::model_key(provider, model), level.to_string()))
}

fn pi_queued(text: &str) -> Vec<String> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    // The line that says how to take them back ends the list.
    let Some(end) = plain.iter().rposition(|l| l.trim_start().starts_with('↳') && l.contains("queued")) else { return Vec::new() };
    let one = |l: &String| ["Steering: ", "Follow-up: "].iter().find_map(|p| l.trim_start().strip_prefix(p)).map(|w| w.trim().to_string());
    let mut out: Vec<String> = plain[..end].iter().rev().map_while(one).collect();
    out.reverse();
    out
}

// -- Codex's screen (0.162) -----------------------------------------------
//
// Its input is "› " and what is typed, with no rules, over its foot: a
// line naming the model and its effort and the folder ("GPT-6-Luna low ·
// /path", a spinner after it while a turn runs) and one of keys ("? for
// shortcuts"). The hint in the input is drawn dim. A turn running says so
// over the input ("• Working (3s • esc to interrupt)"). What it asks
// (leave for a command, the folder's trust, an update at its start) is a
// question with numbered choices, the pointer "›" on one, a digit picks.

/// Codex's turn, running: its line over the input, or, where that is not
/// drawn, its foot's keys.
///
/// The bracket is read for itself, whatever follows it: while a command
/// runs, 0.180 goes on after it ("· 1 background terminal running · /ps to
/// view · /stop to close"), cut with "…" where the screen is narrow. And
/// while a reply is written there is no such line at all: the foot alone
/// says "esc to interrupt", where its "? for shortcuts" was. Read as at
/// rest at either moment, a message just sent was taken for one stopped
/// at once and put back in the composer, with Codex at work on it.
fn codex_working(text: &str) -> Option<Working> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let line = plain.iter().rev().filter(|l| !l.trim().is_empty()).take(12).find_map(|l| {
        let t = l.trim_start().strip_prefix('•')?.trim_start();
        let open = t.find(" (")?;
        let (time, rest) = t[open + 2..].split_once(" • ")?;
        (rest.starts_with("esc") && time.starts_with(|c: char| c.is_ascii_digit())).then(|| Working { verb: format!("{}…", t[..open].trim()), color: None, detail: vec![(time.trim().to_string(), None)] })
    });
    // The foot's row of keys, under the line that names the folder: the
    // conversation's own words may say the same.
    line.or_else(|| {
        let last = plain.iter().rposition(|l| !l.trim().is_empty())?;
        let foot = codex_keys(&plain)?;
        (foot == last && plain[last].split('·').any(|part| part.trim().starts_with("esc to interrupt"))).then(|| Working { verb: "Working…".into(), color: None, detail: Vec::new() })
    })
}

/// The ink of Codex's "1 warning" in its foot.
const CODEX_WARNING: u32 = 0xC4A767;

/// Codex's warning: its panel's words while the panel is open ("Warnings
/// · 1 of 1 · Startup", the words, "k keep & next · esc dismiss &
/// close"), else its foot's "⚠ 1 warning · f2 to view", with F2.
fn codex_note(text: &str) -> Option<driver::ScreenNote> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    if let Some(head) = plain.iter().rposition(|l| l.trim_start().starts_with("Warnings · ")) {
        let end = (head + 1..plain.len()).find(|i| plain[*i].contains("esc dismiss") || plain[*i].contains("keep & next")).unwrap_or(plain.len());
        let words = plain[head + 1..end].iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            return Some(driver::ScreenNote { text: words, color: Some(CODEX_WARNING), view: None });
        }
    }
    let foot = plain.iter().rev().take(4).find(|l| l.contains('⚠') && l.contains("to view"))?;
    let after = foot[foot.find('⚠')? + '⚠'.len_utf8()..].trim();
    let said = after.split(" · ").next()?.trim().to_string();
    Some(driver::ScreenNote { text: said, color: Some(CODEX_WARNING), view: Some("\x1bOQ".into()) })
}

/// The row of keys under Codex's model line, or where it would be: with
/// words typed, 0.177 leaves it blank, and the model line under the
/// input's rule is the last there is.
fn codex_keys(plain: &[String]) -> Option<usize> {
    let last = plain.iter().rposition(|l| !l.trim().is_empty())?;
    let names = |l: &String| codex_names_folder(l);
    // A row of its own ("tab to queue message") or the model line; a long
    // folder puts that on two.
    let bare = (last.saturating_sub(2)..=last).rev().find(|&i| names(&plain[i])).filter(|&i| i > 0 && is_rule(&plain[i - 1]));
    plain.iter().rposition(|l| l.contains("? for shortcuts") || l.contains("esc to interrupt")).filter(|&k| bare.is_none_or(|b| k > b)).or(bare.map(|_| last + 1))
}

/// Whether a line of Codex's foot is the one with the model and the folder ("GPT-6-Luna low · /path").
fn codex_names_folder(l: &str) -> bool {
    // The folder from the root, from home, or from a drive.
    l.split(" · ").skip(1).any(|part| part.starts_with(['/', '~']) || part.get(1..3) == Some(":\\"))
}

/// Codex's foot: the model's name and its effort.
fn codex_footer(text: &str) -> Option<(String, String)> {
    let plain: Vec<String> = text.lines().map(strip_sgr).collect();
    let keys = codex_keys(&plain)?;
    // The line that names the folder; a long one wraps, and what comes
    // after it on the next line ("Main [default]") is no model.
    let line = plain[..keys].iter().rev().take(4).find(|l| codex_names_folder(l))?;
    let first = line.trim().split(" · ").next()?.trim();
    let (model, effort) = first.rsplit_once(' ')?;
    Some((model.to_string(), effort.to_string()))
}

/// What Codex's foot says in place of its keys while the input is in its
/// shell mode.
const CODEX_SHELL: &str = "Shell mode";

/// The last block of Codex's that is this command: "• Running" or "• You
/// ran" and the command, its further rows behind "│", then what it
/// printed under "└".
fn codex_shell(text: &str, command: &str) -> Option<(String, bool)> {
    let lines: Vec<String> = text.lines().map(strip_sgr).collect();
    let want = despaced(command);
    let head = |l: &String| [("• Running ", true), ("• You ran ", false)].iter().find_map(|(h, runs)| l.strip_prefix(h).map(|r| (despaced(r), *runs)));
    let at = lines.iter().rposition(|l| head(l).is_some_and(|(said, _)| !said.is_empty() && want.starts_with(&said)))?;
    let runs = head(&lines[at])?.1;
    let mut i = at + 1;
    while lines.get(i).is_some_and(|l| l.starts_with("  │ ")) {
        i += 1;
    }
    let Some(first) = lines.get(i).and_then(|l| l.strip_prefix("  └ ")) else { return Some((String::new(), runs)) };
    let mut out = vec![first.to_string()];
    out.extend(lines[i + 1..].iter().map_while(|l| if l.trim().is_empty() { Some(String::new()) } else { l.strip_prefix("    ").map(str::to_string) }));
    let out = out.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n").trim_end().to_string();
    Some((if out == "(no output)" { String::new() } else { out }, runs))
}

fn codex_input(text: &str) -> Option<String> {
    let styled: Vec<&str> = text.lines().collect();
    let plain: Vec<String> = styled.iter().map(|l| strip_sgr(l)).collect();
    let shell = shell_on_screen(AgentId::Codex, text);
    let keys = if shell { plain.iter().rposition(|l| l.contains(CODEX_SHELL)) } else { codex_keys(&plain) }?;
    let mark = if shell { '!' } else { '›' };
    // The line naming the model stands between the input and the keys.
    let foot = (0..keys).rev().find(|i| codex_names_folder(&plain[*i])).unwrap_or(keys);
    let at = (0..foot).rev().find(|i| plain[*i].trim_start().starts_with(mark))?;
    let mut typed = String::new();
    for (ix, l) in styled[at..foot].iter().enumerate() {
        let lit = undim(l);
        let lit = if ix == 0 { lit.trim_start().strip_prefix(mark).unwrap_or_default().to_string() } else { lit };
        // A rule closes the input over its foot (0.177).
        if plain[at + ix].trim().is_empty() || is_rule(&plain[at + ix]) {
            continue;
        }
        if !typed.is_empty() {
            typed.push(' ');
        }
        typed.push_str(lit.trim());
    }
    Some(typed.trim().to_string())
}

/// A line's text less what was written dim.
fn undim(line: &str) -> String {
    let mut out = String::new();
    let mut dim = false;
    let mut rest = line;
    while let Some(i) = rest.find('\x1b') {
        if !dim {
            out.push_str(&rest[..i]);
        }
        let tail = &rest[i..];
        let end = tail.find('m').map(|e| e + 1).unwrap_or(tail.len());
        let params = tail.get(2..end.saturating_sub(1)).unwrap_or("");
        let mut params = params.split(';');
        while let Some(p) = params.next() {
            match p {
                "2" => dim = true,
                "22" | "0" | "" => dim = false,
                // A color's own numbers, the 2 of "38;2;r;g;b" among them.
                "38" | "48" => {
                    let more = if params.next() == Some("2") { 3 } else { 1 };
                    params.by_ref().take(more).for_each(drop);
                }
                _ => {}
            }
        }
        rest = &tail[end..];
    }
    if !dim {
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_file_held_open_is_told_from_one_that_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let here = std::fs::canonicalize(dir.path()).unwrap();
        let (held, not) = (here.join("一.lock"), here.join("b.lock"));
        let _open = std::fs::File::create(&held).unwrap();
        std::fs::write(&not, "").unwrap();
        let both = || vec![(not.clone(), "b".to_string()), (held.clone(), "a".to_string())];
        assert_eq!(super::its_own(std::process::id() as i32, both()).as_deref(), Some("a"));
        assert_eq!(super::its_own(std::process::id() as i32, vec![(not.clone(), "b".into())]), None);
    }

    use super::*;

    const RULE96: &str = "────────────────────────────────────────────────────────────────────────────────────────────────";
    const RULE60: &str = "────────────────────────────────────────────────────────────";

    fn gray(s: &str) -> String {
        format!("\x1b[0m\x1b[38;2;102;102;102m{s}\x1b[0m")
    }

    fn agy_screen(input: &str, foot: &str) -> String {
        [RULE60.to_string(), "> Reply with the word PONG.".into(), "  PONG".into(), gray(RULE96), input.to_string(), gray(RULE96), foot.to_string()].join("\n")
    }

    #[test]
    fn the_antigravity_clis_input_is_the_box_under_the_conversation() {
        let empty = agy_screen(&format!("\x1b[0m\x1b[38;2;59;142;234m>\x1b[0m {}", gray("Auto mode: edits & safe commands auto-approved (shift+tab to cycle)")), "? for shortcuts      auto · Gemini 4 Neon · low");
        assert_eq!(prompt_on_screen(AgentId::Antigravity, &empty), Some(true));
        let typed = agy_screen("\x1b[0m\x1b[38;2;59;142;234m>\x1b[0m hello there", "      auto · Gemini 4 Neon · low");
        assert_eq!(prompt_words(AgentId::Antigravity, &typed).as_deref(), Some("hello there"));
        // The rule over a message in the conversation is shorter: a
        // question under the last rule is no input.
        let asked = [RULE60, "> Run the shell command: mkdir x", RULE96, "Requesting permission for:", "   mkdir x", "Run this command?", "> 1. Yes, run command", "  2. Yes, and always allow in this conversation for commands that start with 'mkdir'", "  4. No, cancel", "  ↑/↓ Navigate · tab Amend · ctrl+g edit/expand command", "esc to cancel                         Gemini 4 Neon · low"].join("\n");
        assert_eq!(prompt_words(AgentId::Antigravity, &asked), None);
        let d = dialog_on_screen(AgentId::Antigravity, &asked).expect("the question");
        assert_eq!(d.body, vec!["mkdir x", "Run this command?"]);
        assert_eq!(d.options.iter().map(|o| o.n).collect::<Vec<_>>(), vec![1, 2, 4]);
        assert!(d.options[0].cursor && d.options[2].label == "No, cancel");
        assert_eq!(held_on_screen(AgentId::Antigravity, &asked), Held::Asked);
    }

    /// Pi's screen: what stands between the rules, and its foot.
    fn pi_screen(over: &str, rows: &[&str], foot: &str) -> String {
        let mut out = vec![" done".to_string(), over.to_string()];
        out.extend(rows.iter().map(|r| r.to_string()));
        out.extend([RULE96.to_string(), "\x1b[0m\x1b[2m/tmp/proj (main)\x1b[0m".into(), format!("\x1b[0m\x1b[2m$0.000 (sub) 0.5%/272k (auto)                  {foot}\x1b[0m")]);
        out.join("\n")
    }

    const PI: AgentId = AgentId::Pi(crate::harness::Harness::PI);
    const PI_KEYS: &str = " \x1b[0m\x1b[2m↑↓ navigate\x1b[0m  \x1b[0m\x1b[2menter select\x1b[0m  \x1b[0m\x1b[2mescape/ctrl+c cancel\x1b[0m";

    /// Codex 0.177 and the Antigravity CLI 1.5.30, captured.
    #[test]
    fn a_command_run_in_the_others_shells_is_read_off_their_screens() {
        let codex = |block: &[&str]| [block, &["", RULE96, "› ", RULE96, "  GPT-6-Luna default · /tmp/proj", "  ← for agents · ? for shortcuts"]].concat().join("\n");
        let said = |block: &[&str], cmd: &str| shell_output_on_screen(AgentId::Codex, &codex(block), cmd);
        assert_eq!(said(&["• Running echo one; sleep 4", "  └ one", "", "• Working (1s • esc to interrupt)"], "echo one; sleep 4"), Some(("one".into(), true)));
        assert_eq!(said(&["• You ran echo aa", "  │ bb", "  └ aa", "", "    bb", "", "  Worked for 4s • 5:01 PM"], "echo aa bb"), Some(("aa\n\nbb".into(), false)));
        assert_eq!(said(&["• You ran false", "  └ (no output)"], "false"), Some((String::new(), false)));
        assert_eq!(said(&["• You ran false"], "true"), None);
        let typed = [RULE96, "\x1b[0m\x1b[1m\x1b[38;2;241;76;76m!\x1b[0m echo one", RULE96, "  GPT-6-Luna default · /tmp/proj", "                  Shell mode · ⚠ 1 warning · f2 to view"].join("\n");
        assert_eq!(prompt_text(AgentId::Codex, &typed), Some(("echo one".into(), true)));
        assert!(!shell_on_screen(AgentId::Codex, &codex(&[])));

        let agy = |block: &[&str]| [block, &[RULE96, "> ", RULE96, "? for shortcuts            auto · Gemini 4 Neon · high"]].concat().join("\n");
        let said = |block: &[&str], cmd: &str| shell_output_on_screen(AgentId::Antigravity, &agy(block), cmd);
        assert_eq!(said(&["● ! true", "○ ! echo aa", "bb; seq 3", "⣷  Generating..."], "echo aa bb; seq 3"), Some((String::new(), true)));
        assert_eq!(said(&["● ! echo aa", "bb; seq 3", "  ⎿  <output +21 lines>", "     2", "     3 (ctrl+o to expand)"], "echo aa bb; seq 3"), Some(("… +21\n2\n3".into(), false)));
        assert_eq!(said(&["● ! true"], "true"), Some((String::new(), false)));
        assert_eq!(said(&["○ ! sleep 20"], "sleep 20"), Some((String::new(), false)), "stopped");
        assert_eq!(said(&["● ! ls", "  ⎿  a", "⡿  Running command... 1s", "▸ ls"], "ls"), None, "held behind a turn");
        let typed = [RULE96, "! echo one", RULE96, " activated bash mode · esc to cancel      auto · Gemini 4 Neon · high"].join("\n");
        assert_eq!(prompt_text(AgentId::Antigravity, &typed), Some(("echo one".into(), true)));
    }

    #[test]
    fn a_command_run_in_pis_shell_is_read_off_its_screen() {
        let block = |rows: &[&str]| pi_screen(RULE96, &[&[RULE96], rows, &[RULE96, "", RULE96, " "]].concat(), "gpt-6-luna • low");
        let said = |rows: &[&str], cmd: &str| shell_output_on_screen(PI, &block(rows), cmd);
        assert_eq!(said(&[" $ ls -l", "", " one", "", " two", "", " ⠼ Running... (escape to cancel)"], "ls -l"), Some(("one\n\ntwo".into(), true)));
        assert_eq!(said(&[" $ ls -l", "", " one"], "ls -l"), Some(("one".into(), false)));
        assert_eq!(said(&[" $ true"], "true"), Some((String::new(), false)));
        assert_eq!(said(&[" $ echo a long", " command", "", " out"], "echo a long command"), Some(("out".into(), false)));
        assert_eq!(said(&[" $ true"], "false"), None);
    }

    #[test]
    fn pis_input_is_between_its_last_two_rules() {
        let empty = pi_screen(RULE96, &["\x1b[0m\x1b[7m \x1b[0m"], "gpt-6-luna • low");
        assert_eq!(prompt_on_screen(PI, &empty), Some(true));
        assert_eq!(model_on_screen(PI, &empty), Some(("gpt-6-luna".into(), "low".into())));
        assert!(working_on_screen(PI, &empty).is_none() && held_on_screen(PI, &empty) == Held::Other);
        // A word of the person's own is no line of keys, whatever it says.
        let typed = pi_screen(RULE96, &["one", "enter to cancel, escape\x1b[0m\x1b[7m \x1b[0m"], "(openai-codex) gpt-6-luna • thinking off");
        assert_eq!(prompt_text(PI, &typed), Some(("one\nenter to cancel, escape".into(), false)));
        assert_eq!(model_on_screen(PI, &typed), Some(("openai-codex/gpt-6-luna".into(), "off".into())));
        // The slash list stands under the second rule.
        let listed = typed.replace("\x1b[0m\x1b[2m/tmp/proj", "→ model   Select model\n\x1b[0m\x1b[2m/tmp/proj");
        assert_eq!(prompt_words(PI, &listed).as_deref(), Some("one enter to cancel, escape"));
    }

    #[test]
    fn a_turn_of_pis_is_said_in_the_rule_over_its_input() {
        let over = " \x1b[0m\x1b[2mSteering: also say bye\x1b[0m\n \x1b[0m\x1b[2mFollow-up: and then this\x1b[0m\n \x1b[0m\x1b[2m↳ Option+Up to edit all queued messages\x1b[0m\n── ⠼ Working ───────────────────────────────────────";
        let busy = pi_screen(over, &["\x1b[0m\x1b[7m \x1b[0m"], "gpt-6-luna • low");
        assert_eq!(working_on_screen(PI, &busy).map(|w| w.verb), Some("Working…".into()));
        assert_eq!(prompt_on_screen(PI, &busy), Some(true));
        assert_eq!(queued_on_screen(PI, &busy), ["also say bye", "and then this"]);
    }

    #[test]
    fn a_question_of_pis_is_taken_by_its_arrows() {
        let asked = pi_screen(RULE96, &["", " \x1b[0m\x1b[1mAllow dangerous command?\x1b[0m", "", "   rm -rf x", "", "   Yes", " → No, keep it", "", PI_KEYS, ""], "gpt-6-luna • low");
        assert_eq!(prompt_words(PI, &asked), None);
        let d = dialog_on_screen(PI, &asked).expect("the question");
        assert_eq!(d.body, ["Allow dangerous command?", "rm -rf x"]);
        assert_eq!(d.options.iter().map(|o| (o.n, o.label.as_str(), o.cursor)).collect::<Vec<_>>(), [(1, "Yes", false), (2, "No, keep it", true)]);
        assert_eq!((choice_keys(PI, &d, 1), choice_keys(PI, &d, 2)), ("\x1b[A\r".into(), "\r".into()));
        assert_eq!(choice_keys(AgentId::Codex, &d, 2), "2");
        assert_eq!(held_on_screen(PI, &asked), Held::Asked);
        // A question before there is a foot names no model.
        assert_eq!(model_on_screen(PI, &format!("{RULE96}\n Trust project folder?\n{RULE96}")), None);
        // A picker of its own, and the session tree, are panels.
        for foot in ["  \x1b[0m\x1b[2mEnter to select · Ctrl+S to set as default · Escape/Ctrl+C to cancel\x1b[0m", "  (8/8)"] {
            let panel = pi_screen(RULE96, &["    low     Light", "  → medium  Moderate", foot], "gpt-6-luna • low");
            assert_eq!(held_on_screen(PI, &panel), Held::Covered(String::new()));
            assert!(prompt_words(PI, &panel).is_none() && dialog_on_screen(PI, &panel).is_none());
        }
    }

    #[test]
    fn the_antigravity_cli_says_a_turn_was_stopped() {
        let stopped = agy_screen("> ", "? for shortcuts").replacen(RULE96, &format!("  ⎿  Interrupted · What should Antigravity CLI do instead?\n\n{RULE96}"), 1);
        assert!(stopped_on_screen(AgentId::Antigravity, &stopped), "{stopped}");
        assert!(!stopped_on_screen(AgentId::Antigravity, &agy_screen("> ", "? for shortcuts")));
        // One stopped before, with a turn after it.
        let since = stopped.replacen("instead?\n", "instead?\n> go on\n⡿  Generating...\n", 1);
        assert!(!stopped_on_screen(AgentId::Antigravity, &since));
    }

    #[test]
    fn the_antigravity_clis_foot_says_its_mode_model_and_effort() {
        let modes: Vec<Choice> = ["default", "auto", "plan", "accept-edits"].iter().map(|k| Choice { key: k.to_string(), ..Default::default() }).collect();
        let auto = agy_screen("> ", "? for shortcuts                                                       auto · Gemini 4 Neon · low");
        assert_eq!(mode_on_screen(AgentId::Antigravity, &auto, &modes).as_deref(), Some("auto"));
        assert_eq!(model_on_screen(AgentId::Antigravity, &auto), Some(("Gemini 4 Neon".into(), "low".into())));
        let default = agy_screen("> ", "esc to cancel                                                               Gemini 4 Neon · high");
        assert_eq!(mode_on_screen(AgentId::Antigravity, &default, &modes).as_deref(), Some("default"));
    }

    #[test]
    fn a_braille_spinner_is_a_turn_running_and_a_message_it_holds_is_queued() {
        let running = [RULE60, "> Run the shell command: sleep 6 && echo done", "● Running (sleep 6 && echo done) (ctrl+o to expand)", "⢿  Running command... 1s", "▸ say hi (alt+m to send immediately)", RULE96, ">", RULE96, "  Press up to edit queued messages                                   auto · Gemini 4 Neon · high"].join("\n");
        let w = working_on_screen(AgentId::Antigravity, &running).expect("working");
        assert_eq!(w.verb, "Running command…");
        assert_eq!(queued_on_screen(AgentId::Antigravity, &running), vec!["say hi"]);
        let idle = agy_screen("> ", "? for shortcuts      auto · Gemini 4 Neon · high");
        assert!(working_on_screen(AgentId::Antigravity, &idle).is_none());
    }

    #[test]
    fn the_antigravity_cli_asks_to_trust_a_folder() {
        let s = "Do you trust the contents of this project?\n> Yes, I trust this folder\n  No, exit\n  ↑/↓ Navigate · enter Confirm";
        assert!(trust_on_screen(AgentId::Antigravity, s));
        assert_eq!(held_on_screen(AgentId::Antigravity, s), Held::Asked);
    }

    #[test]
    fn codexs_box_over_the_conversation_is_a_question() {
        let s = "\x1b[0m\x1b[2m\x1b[48;2;68;68;68m› \x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;238;238;238mReply with exactly this list and nothing else:\x1b[0m\x1b[48;2;68;68;68m                                                \x1b[0m\n\x1b[0m\x1b[48;2;68;68;68m                                                                                                \x1b[0m\n\x1b[0m\x1b[48;2;68;68;68m  \x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;59;142;234m1. \x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;238;238;238malpha\x1b[0m\x1b[48;2;68;68;68m                                                                                      \x1b[0m\n\x1b[0m\x1b[48;2;68;68;68m  \x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;59;142;234m2. \x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;238;238;238mbeta\x1b[0m\x1b[48;2;68;68;68m                                                                                       \x1b[0m\n\x1b[0m\x1b[48;2;68;68;68m\x1b[38;2;238;238;238m                                                                                                \x1b[0m\n\n\x1b[0m\x1b[2m• \x1b[0m\x1b[38;2;59;142;234m1.\x1b[0m alpha\n  \x1b[0m\x1b[38;2;59;142;234m2.\x1b[0m beta\n              \x1b[0m\x1b[1mEnable full access?\x1b[0m\n\x1b[0m\x1b[2m  Worked for\x1b[0m  When Codex runs with full access, it can edit any file on your\n              computer and run commands with network, without your approval.\n              \x1b[0m\x1b[38;2;205;49;49mExercise caution when enabling full access. This significantly\x1b[0m\n              \x1b[0m\x1b[38;2;205;49;49mincreases the risk of data loss, leaks, or unexpected behavior.\x1b[0m\n\n\n            \x1b[0m\x1b[1m\x1b[7m› 1. Yes, continue anyway  \x1b[0m\x1b[7mApply full access for this session\x1b[0m\x1b[1m\x1b[7m           \x1b[0m\n              2. Cancel                \x1b[0m\x1b[2mGo back without enabling full access\x1b[0m\n\n              \x1b[0m\x1b[1menter\x1b[0m\x1b[2m select · \x1b[0m\x1b[1mesc\x1b[0m\x1b[2m back\x1b[0m\n\n\n\n\n\n\n\n\n\n\x1b[0m\x1b[38;2;128;128;128m────────────────────────────────────────────────────────────────────────────────────────────────\x1b[0m\n\x1b[0m\x1b[1m›\x1b[0m \x1b[0m\x1b[2mAsk Codex to do anything\x1b[0m\n\x1b[0m\x1b[38;2;128;128;128m────────────────────────────────────────────────────────────────────────────────────────────────\x1b[0m\n  \x1b[0m\x1b[38;2;246;226;183mGPT-6 Luna low\x1b[0m · \x1b[0m\x1b[38;2;171;223;167m/tmp/cdx1\x1b[0m · \x1b[0m\x1b[38;2;180;190;254mReturn alpha\x1b[0m\n  \x1b[0m\x1b[38;2;180;190;254mbeta list\x1b[0m";
        let d = dialog_on_screen(AgentId::Codex, s).expect("the question");
        assert_eq!(d.body[0], "Enable full access?");
        assert_eq!(d.body[1], "When Codex runs with full access, it can edit any file on your");
        assert_eq!(d.body.len(), 5);
        assert_eq!(d.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Yes, continue anyway", "Cancel"]);
        assert_eq!(d.options[0].detail, "Apply full access for this session");
        // The input under it is not there to be typed in.
        assert_eq!(prompt_on_screen(AgentId::Codex, s), None);
        // Wide words beside it, and words on its right.
        let beside = s.replace("  Worked for\x1b[0m  When", "确认框左边字\x1b[0m  When").replace("without your approval.", "without your approval.              more words");
        assert_eq!(dialog_on_screen(AgentId::Codex, &beside), Some(d));
    }

    #[test]
    fn the_antigravity_clis_trust_question_has_choices() {
        let s = "Accessing workspace:\n\n/tmp/agy\n\nDo you trust the contents of this project?\n\nAntigravity CLI requires permission to read, edit, and execute files here.\n\n> Yes, I trust this folder\n  No, exit\n\n  ↑/↓ Navigate · enter Confirm\n          auto · Gemini Neon · high";
        let d = dialog_on_screen(AgentId::Antigravity, s).expect("the question");
        assert_eq!(d.body, ["Do you trust the contents of this project?", "Antigravity CLI requires permission to read, edit, and execute files here."]);
        assert_eq!(d.options.iter().map(|o| (o.label.as_str(), o.cursor)).collect::<Vec<_>>(), [("Yes, I trust this folder", true), ("No, exit", false)]);
        assert_eq!(held_on_screen(AgentId::Antigravity, s), Held::Asked);
        let context = "└ Context Usage\n◉ ◉ □ □     Gemini Carbon (High)\n□ □ □ □     18.8k/512.0k tokens (3.7%)\n□ □     Auto-compact at 512.0k tokens (server default)";
        assert_eq!(window_on_screen(AgentId::Antigravity, context), Some(512_000));
        assert_eq!((choice_keys(AgentId::Antigravity, &d, 1), choice_keys(AgentId::Antigravity, &d, 2)), ("\r".into(), "\x1b[B\r".into()));
    }

    #[test]
    fn a_numbered_reply_is_no_part_of_codexs_list() {
        let s = "• 1. alpha\n  2. beta\n\n  Update Model Permissions\n\n  1. Ask for approval          Read and edit workspace files\n› 2. Approve for me (current)  Only ask for actions detected as unsafe\n\n  enter select · esc back";
        let d = dialog_on_screen(AgentId::Codex, s).expect("the list");
        assert_eq!(d.body, ["Update Model Permissions"]);
        assert_eq!(d.options.len(), 2);
    }

    #[test]
    fn codexs_question_at_its_start_is_a_numbered_dialog() {
        let s = "  Update available · 0.162.1 → 0.175.0\n  Release notes: https://github.com/openai/codex/releases/latest\n› 1. Update now (runs `sh -c 'curl -fsSL https://chatgpt.com/codex/install.sh |\n     CODEX_NON_INTERACTIVE=1 sh'`)\n  2. Skip\n  3. Skip until next version\n  enter continue · esc skip";
        let d = dialog_on_screen(AgentId::Codex, s).expect("the question");
        assert_eq!(d.options.len(), 3);
        assert!(d.options[0].cursor && d.options[0].label.starts_with("Update now"));
        assert_eq!(d.body[0], "Update available · 0.162.1 → 0.175.0");
    }

    #[test]
    fn codexs_input_its_foot_and_a_turn_running() {
        let idle = "› Reply with the word PONG.\n• PONG\n  Worked for <1s • 12:27 AM\n› \x1b[2mAsk Codex to do anything\x1b[0m\n  GPT-6-Luna low · /tmp/cdx1 · Reply with PONG\n  ← for agents · ? for shortcuts";
        assert_eq!(prompt_on_screen(AgentId::Codex, idle), Some(true));
        assert_eq!(model_on_screen(AgentId::Codex, idle), Some(("GPT-6-Luna".into(), "low".into())));
        assert!(working_on_screen(AgentId::Codex, idle).is_none());
        let wrapped = "› \x1b[2mAsk Codex to do anything\x1b[0m\n  GPT-6-Luna low · /tmp/cdx1 · Reply with PONG ·\n  Main [default]\n  ← for agents · ? for shortcuts";
        assert_eq!(model_on_screen(AgentId::Codex, wrapped), Some(("GPT-6-Luna".into(), "low".into())));
        assert_eq!(prompt_on_screen(AgentId::Codex, wrapped), Some(true));
        let typed = "• ok\n› Reply with the word PONG.\n  GPT-6-Luna low · /tmp/cdx1\n  ← for agents · ? for shortcuts";
        assert_eq!(prompt_words(AgentId::Codex, typed).as_deref(), Some("Reply with the word PONG."));
        let running = "› Reply with the word PONG.\n• Working (0s • esc to interrupt)\n› \x1b[2mAsk Codex to do anything\x1b[0m\n  GPT-6-Luna low · /tmp/cdx1 · ⠏\n  ← for agents · ? for shortcuts";
        // 0.177: a rule on either side, and no keys while words stand in it.
        for foot in ["", "\n  tab to queue message"] {
            let typed = format!("• Working (3s • esc to interrupt)\n{RULE96}\n› \x1b[38;2;1;2;3mhello\x1b[0m\n{RULE96}\n  GPT-6-Luna low · /tmp/cdx1{foot}");
            assert_eq!(prompt_words(AgentId::Codex, &typed).as_deref(), Some("hello"));
            assert_eq!(model_on_screen(AgentId::Codex, &typed), Some(("GPT-6-Luna".into(), "low".into())));
        }
        let w = working_on_screen(AgentId::Codex, running).expect("working");
        assert_eq!(w.verb, "Working…");
    }

    /// Codex 0.180, captured from it: a command running, the same line cut
    /// by a narrow screen, a reply being written, and the turn over.
    #[test]
    fn codex_is_at_work_while_a_command_runs_and_while_it_writes() {
        let screen = |over: &str, keys: &str| format!("› Run the shell command sleep 5.\n\n{over}\n{RULE96}\n› \x1b[2mAsk Codex to do anything\x1b[0m\n{RULE96}\n  GPT-6 Luna default · /tmp/cdx1 · Run sleep command\n  ← for agents · {keys}          ⚠ 1 warning · f2 to view");
        let running = screen("    ▸ Running sleep 5\n• Working (2s • esc to interrupt) · 1 background terminal running · /ps to view · /stop to close", "? for shortcuts");
        let w = working_on_screen(AgentId::Codex, &running).expect("a command running");
        assert_eq!((w.verb.as_str(), w.detail[0].0.as_str()), ("Working…", "2s"));
        let cut = screen("• Working (1m 03s • esc to interrupt) · 1 background terminal r…", "? for shortcuts");
        assert!(working_on_screen(AgentId::Codex, &cut).is_some());
        let writing = screen("• I’ll start the requested", "esc to interrupt");
        assert!(working_on_screen(AgentId::Codex, &writing).is_some());
        for at_work in [&running, &cut, &writing] {
            assert_eq!(prompt_on_screen(AgentId::Codex, at_work), Some(true));
        }
        // The words in a reply are no foot, and a turn over has neither.
        let over = screen("• Press esc to interrupt it (3 times • see the docs).\n\n  Worked for 7s • 5:34 PM", "? for shortcuts");
        assert!(working_on_screen(AgentId::Codex, &over).is_none());
    }

    #[test]
    fn a_command_of_pis_that_failed_is_a_note() {
        let screen = |over: &str| format!(" Blue, red.\n\n{over}\n\n{RULE96}\n\n{RULE96}\n/tmp/pi (master)\n$0.001 (sub) 1.2%/272k (auto)            gpt-6-luna • low");
        let n = notes_on_screen(AgentId::Pi(crate::harness::Harness::PI), &screen(" \x1b[38;2;204;102;102mError: Compaction failed: Nothing to compact (session\n too small)\x1b[0m"));
        assert_eq!(n[0].text, "Compaction failed: Nothing to compact (session too small)");
        assert_eq!(n[0].color, Some(0xCC6666));
        assert!(notes_on_screen(AgentId::Pi(crate::harness::Harness::PI), &screen(" Thinking level: low")).is_empty());
    }

    /// Codex 0.180's own lists, captured from it: the models with some
    /// over the first shown, the one choice behind "More reasoning…", and
    /// the folder's trust, which a digit does not answer.
    #[test]
    fn codexs_lists_are_walked_by_the_words_picked() {
        let models = "  Select Model and Effort\n\n↑\n  2. GPT-6.2 Astra         Previous generation model.\n  8. GPT-6 Luna (current)  Fast and affordable model.\n› 9. GPT-5.6 Luna          Legacy fast model.\n\n  enter select · esc back";
        let d = dialog_on_screen(AgentId::Codex, models).expect("the models");
        assert_eq!(d.body, vec!["Select Model and Effort".to_string()]);
        let pick = |steps: Option<ListPick>, at: usize| listed(&d, &steps.unwrap().steps[at]);
        assert_eq!(pick(model_lists(AgentId::Codex, "GPT-6-Luna", "low"), 0), Some(1));
        assert_eq!(pick(model_lists(AgentId::Codex, "", "low"), 0), Some(1));
        assert_eq!(pick(model_lists(AgentId::Codex, "gpt-6.3-astra", "low"), 0), None);
        let levels = "  Select Reasoning Level for GPT-6 Luna\n\n  1. Low               Fast\n› 2. Medium (default)  Balances\n  4. Extra high        Extra\n  5. More reasoning…   Max consumes usage limits faster\n\n  enter default · s session · esc back";
        let d = dialog_on_screen(AgentId::Codex, levels).expect("the levels");
        let at = |effort: &str| listed(&d, &model_lists(AgentId::Codex, "", effort).unwrap().steps[1]);
        assert_eq!(at(""), Some(1));
        assert_eq!((at("low"), at("xhigh"), at("Xhigh"), at("Extra high"), at("max")), (Some(0), Some(2), Some(2), Some(2), Some(3)));
        let one = "  Advanced Reasoning\n  ⚠ Consumes usage limits faster\n\n› 1. Max  For difficult problems\n\n  enter default · s session · esc back";
        assert_eq!(dialog_on_screen(AgentId::Codex, one).expect("the one level").options.len(), 1);
        let trust = "  Trust this folder? Codex can read, edit, and run files here.\n\n› 1. Trust and continue\n  2. Back to Agent Command Center\n\n  enter continue · esc back · ⌃c quit";
        let d = dialog_on_screen(AgentId::Codex, trust).expect("the trust");
        assert!(d.confirm);
        assert_eq!((choice_keys(AgentId::Codex, &d, 1).as_str(), choice_keys(AgentId::Codex, &d, 2).as_str()), ("\r", "\x1b[B\r"));
    }

    /// Codex 0.180 draws its input before it is up, and may ask over it
    /// whether to trust the folder: the foot has the model once it is past.
    #[test]
    fn codexs_input_is_typed_in_once_its_foot_names_the_model() {
        let early = format!("  >_ OpenAI Codex (v0.180.0)\n\n{RULE96}\n› \x1b[2mAsk Codex to do anything\x1b[0m\n{RULE96}\n  ? for shortcuts");
        assert_eq!(prompt_on_screen(AgentId::Codex, &early), Some(true));
        assert!(!up_on_screen(AgentId::Codex, &early));
        let up = early.replace("  ? for", "  GPT-6.1 Sol high · /tmp/cdx1\n  ← for agents · ? for");
        assert!(up_on_screen(AgentId::Codex, &up));
        assert_eq!(mode_on_screen(AgentId::Codex, &up, &[]).as_deref(), Some(""));
        assert_eq!(mode_on_screen(AgentId::Codex, &format!("{up}      Plan mode (⇧tab to cycle)"), &[]).as_deref(), Some("plan"));
        let locked = "› Say hi.\n• Hi!\n  🔒  This conversation is open in another app        r to retry\n   r retry   f fork   ←/esc command center   ⌃c/q exit";
        assert_eq!(held_on_screen(AgentId::Codex, locked), Held::Other);
    }

    #[test]
    fn a_list_typed_in_the_input_is_no_question() {
        let foot = "  GPT-6-Luna low · /tmp/cdx1\n  ← for agents · ? for shortcuts";
        let (lead, bare) = ("› Two things:\n  1. count the tokens\n  2. a button", "› 1. count the tokens\n  2. a button");
        for typed in [lead, bare] {
            for screen in [format!("• Done, as you asked.\n\n{typed}\n{foot}"), format!("• Done, as you asked.\n\n{RULE96}\n{typed}\n{RULE96}\n{foot}")] {
                assert_eq!(dialog_on_screen(AgentId::Codex, &screen), None, "{screen}");
                assert_eq!(held_on_screen(AgentId::Codex, &screen), Held::Other);
                assert_eq!(prompt_on_screen(AgentId::Codex, &screen), Some(false), "{screen}");
            }
        }
        // Nor is one in a reply over an empty input.
        assert_eq!(dialog_on_screen(AgentId::Codex, &format!("• Here:\n  1. alpha\n  2. beta\n\n› \x1b[2mAsk Codex to do anything\x1b[0m\n{foot}")), None);
        for typed in ["> Two things:\n  1. count the tokens\n  2. a button", "> 1. count the tokens\n  2. a button"] {
            let screen = format!("  Done.\n\n{RULE96}\n{typed}\n{RULE96}\n  ? for shortcuts");
            assert_eq!(dialog_on_screen(AgentId::Antigravity, &screen), None, "{screen}");
        }
    }

    #[test]
    fn a_panel_under_the_antigravity_clis_input_has_the_keys() {
        let under = format!("{RULE96}\n> \n{RULE96}\n└ Models & Quota\n\n  Account: a@b.c\n  (1–26 of 34 lines)\n\n  ↑/↓ Scroll · pgup/pgdown Page · esc Close\n                         auto · Gemini Neon · low");
        assert_eq!(prompt_words(AgentId::Antigravity, &under), None);
        assert_eq!(held_on_screen(AgentId::Antigravity, &under), Held::Covered(String::new()));
        // The list of commands under one being typed leaves it the input.
        let typed = under.replace("> \n", "> /us\n");
        assert_eq!(prompt_words(AgentId::Antigravity, &typed).as_deref(), Some("/us"));
    }

    /// Leave asked by Codex 0.180 and the Antigravity CLI 1.6.3, captured from them: what for is said with the question.
    #[test]
    fn leave_says_what_it_is_for() {
        let codex = "• I’ll run the exact command.\n    ▸ Running touch ../out2.txt\n\n  Would you like to run the following command?\n\n  Environment: local\n  Reason: May I create ../out2.txt?\n\n  $ touch ../out2.txt\n\n› 1. Yes, proceed (y)\n  2. Yes, and don't ask again for commands that start with `touch ../out2.txt` (p)\n  3. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel";
        let d = dialog_on_screen(AgentId::Codex, codex).expect("Codex's");
        assert!(d.asks_leave());
        assert_eq!(d.body, ["Reason: May I create ../out2.txt?", "$ touch ../out2.txt", "Would you like to run the following command?"]);
        assert_eq!(d.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Yes, proceed", "Yes, and don't ask again for commands that start with `touch ../out2.txt`", "No, and tell Codex what to do differently"]);
        let foot = "esc to cancel                                   Gemini Neon · low · ⚑ 1 needs you · alt+[ agents";
        let edit = format!("Pending edit\n{RULE96}\n/tmp/agy/calc.py  +1 -1\n\n  1  -      return a - b\n  1  +      return a + b\n\n  shift+tab to auto-approve file edits\n\nAccept this file edit?\n> 1. Yes, accept this change\n  2. No, reject this change\n\n  ↑/↓ Navigate · f full diff\n{foot}");
        let d = dialog_on_screen(AgentId::Antigravity, &edit).expect("an edit");
        assert!(d.asks_leave());
        assert_eq!(d.body, ["/tmp/agy/calc.py  +1 -1", "  1  -      return a - b", "  1  +      return a + b", "Accept this file edit?"]);
        assert_eq!(model_on_screen(AgentId::Antigravity, &edit), Some(("Gemini Neon".into(), "low".into())));
        // One that asks with nothing over it is a question.
        let plan = "  Implement this plan?\n\n› 1. Yes, implement this plan\n  2. No, stay in Plan mode\n\n  Press enter to confirm or esc to go back";
        assert!(!dialog_on_screen(AgentId::Codex, plan).expect("a plan's").asks_leave());
    }

    #[test]
    fn several_questions_one_at_a_time_are_tabs() {
        // Codex 0.175 in Plan mode: each choice and what it means in two
        // columns, the keys under them with no blank line between.
        let codex = "  \x1b[2mQuestion 1/2 (2 unanswered)\x1b[0m\n  Choose a fruit.\n  \x1b[1m\x1b[7m› 1. Apple              \x1b[0m\x1b[7mSelect Apple.\x1b[0m\n    2. Pear               \x1b[2mSelect Pear.\x1b[0m\n    3. None of the above  \x1b[2mOptionally, add details in notes (tab)\x1b[0m\n  tab to add notes | enter to submit answer | ←/→ to navigate questions | esc to interrupt";
        let d = dialog_on_screen(AgentId::Codex, codex).expect("Codex's question");
        assert_eq!(d.tabs, vec![("Question 1".to_string(), false), ("Question 2".to_string(), false)]);
        assert_eq!(d.current, Some(0));
        assert_eq!(d.body, vec!["Choose a fruit.".to_string()]);
        assert_eq!((d.options[0].label.as_str(), d.options[0].detail.as_str(), d.options[0].cursor), ("Apple", "Select Apple.", true));
        assert_eq!(d.options.len(), 3);
        // The Antigravity CLI 1.5.28: what is asked after the colon.
        let rule = "─".repeat(60);
        let agy = format!("{rule}\n\x1b[1mQuestion 2/2: Color\x1b[0m\n\x1b[38;2;59;142;234m> 1. Red\x1b[0m\n  2. Blue\n  3. Write-in...\n  ↑/↓ Navigate · ← Back · enter Submit All · esc Cancel\nesc to cancel                     auto · Gemini 4 Neon · low");
        let d = dialog_on_screen(AgentId::Antigravity, &agy).expect("the Antigravity CLI's question");
        assert_eq!((d.tabs.len(), d.current), (2, Some(1)));
        assert_eq!(d.body, vec!["Color".to_string()]);
        assert_eq!(d.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), vec!["Red", "Blue", "Write-in..."]);
    }

    #[test]
    fn a_question_on_the_screen_is_never_the_input() {
        // Codex's question at its start, drawn over its foot.
        let s = "  Update available · 0.162.1 → 0.175.0\n  Release notes: https://github.com/openai/codex/releases/latest\n\n› 1. Update now (runs `sh -c 'curl -fsSL https://chatgpt.com/codex/install.sh | sh'`)\n  2. Skip\n  3. Skip until next version\n  enter continue · esc skip\n  GPT-6-Luna low · /tmp/cdx1\n  ← for agents · ? for shortcuts";
        assert_eq!(prompt_words(AgentId::Codex, s), None);
        assert_eq!(held_on_screen(AgentId::Codex, s), Held::Asked);
        let d = dialog_on_screen(AgentId::Codex, &s.replace("enter continue · esc skip\n", "enter continue · esc skip\n\n")).expect("the question");
        assert_eq!(d.options[2].detail, "");
    }

    #[test]
    fn codexs_warning_is_a_note_from_its_panel_or_its_foot() {
        let foot = "› \x1b[2mAsk Codex to do anything\x1b[0m\n  GPT-6-Luna default · /tmp/cdx2\n  ← for agents · ? for shortcuts                                       ⚠ 1 warning · f2 to view";
        let n = notes_on_screen(AgentId::Codex, foot).pop().expect("the foot's warning");
        assert_eq!((n.text.as_str(), n.view.as_deref()), ("1 warning", Some("\x1bOQ")));
        let panel = "  Warnings · 1 of 1 · Startup\n\n  Combined user instructions use 35077 bytes, above the 32768-byte `project_doc_max_bytes`\n  setting. The total includes global and thread instructions. The limit applies only to\n  project files.\n\n  k keep & next · esc dismiss & close · ^o copy";
        let n = notes_on_screen(AgentId::Codex, panel).pop().expect("the panel's warning");
        assert_eq!(n.text, "Combined user instructions use 35077 bytes, above the 32768-byte `project_doc_max_bytes` setting. The total includes global and thread instructions. The limit applies only to project files.");
        assert_eq!(n.view, None);
        assert_eq!(warning_on_screen(AgentId::Codex, panel), None);
        assert_eq!(held_on_screen(AgentId::Codex, panel), Held::Covered(String::new()));
    }

    #[test]
    fn the_antigravity_clis_box_over_its_input_is_a_note() {
        let bar = "\x1b[38;2;229;229;16m┃\x1b[0m ";
        let rule = format!("\x1b[38;2;102;102;102m{}\x1b[0m", "─".repeat(60));
        let s = format!(" {bar}\x1b[1mAuto is now the default agent mode\x1b[0m\n {bar}Press Shift+Tab to switch agent modes, or change Agent Mode in /config.\n {bar}\x1b[38;2;102;102;102mesc to dismiss\x1b[0m\n{rule}\n\x1b[38;2;59;142;234m>\x1b[0m \x1b[38;2;102;102;102mAuto mode: edits & safe commands auto-approved\x1b[0m\n{rule}\n\x1b[38;2;102;102;102m? for shortcuts\x1b[0m        auto · Gemini 4 Neon · high");
        let n = notes_on_screen(AgentId::Antigravity, &s).pop().expect("the box");
        assert_eq!(n.text, "Auto is now the default agent mode. Press Shift+Tab to switch agent modes, or change Agent Mode in /config.");
        assert_eq!(n.color, Some(0xE5E510));
        assert_eq!(prompt_words(AgentId::Antigravity, &s).as_deref(), Some(""));
        let none = s.lines().skip(3).collect::<Vec<_>>().join("\n");
        assert!(notes_on_screen(AgentId::Antigravity, &none).is_empty());
    }

    #[test]
    fn a_day_is_its_date() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_798), (2026, 12, 11));
    }
}
