//! The agents built here: each a folder in `agents/`, with an `agent.json`
//! that says what it is called, beside what Pi is started with, its
//! instructions, skills, prompts and extensions. Whatever writes such a
//! folder has made an agent: the window's own page, or any coding agent in
//! any session that has read the guide (`guide`), so nothing has to be told
//! to a running Emaki. `harness` lists them after Pi with those added by a
//! command.
//!
//! The guide is the build's (`guides/pi-agent.md`), written out where any
//! agent can read it, and the skill that points at it is put among an
//! agent's own only when the person turns it on.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::harness::{Entry, ADDED, MOST};
use crate::paths;

/// `agent.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub name: String,
    pub description: String,
    /// The key of its color, one of `look::ACCENTS`.
    pub accent: String,
    /// What Pi calls the model; empty for Pi's own choice.
    pub model: String,
    /// More of Pi's flags.
    pub args: Vec<String>,
    /// What the file has that is not ours, kept as it is written back.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

/// Where they are.
pub fn dir() -> PathBuf {
    paths::root().join("agents")
}

fn card_file(dir: &Path) -> PathBuf {
    dir.join("agent.json")
}

pub fn card(dir: &Path) -> Option<Card> {
    paths::read_json(&card_file(dir)).and_then(|v| serde_json::from_value(v).ok())
}

pub fn write_card(dir: &Path, card: &Card) -> std::io::Result<()> {
    let mut text = serde_json::to_string_pretty(card)?;
    text.push('\n');
    paths::write_atomic(&card_file(dir), text.as_bytes())
}

/// Every one there is, the first made first. A folder still without its
/// `agent.json`, or with one that cannot be read, is none yet.
pub fn all() -> Vec<Entry> {
    let Ok(found) = std::fs::read_dir(dir()) else { return Vec::new() };
    let mut list: Vec<(std::time::SystemTime, Entry)> = found
        .flatten()
        .filter_map(|e| {
            let folder = e.file_name().into_string().ok()?;
            if !is_id(&folder) {
                return None;
            }
            let dir = e.path();
            let card = card(&dir)?;
            let made = e.metadata().and_then(|m| m.created().or_else(|_| m.modified())).unwrap_or(std::time::UNIX_EPOCH);
            let name = if card.name.trim().is_empty() { folder.clone() } else { card.name.trim().to_string() };
            let entry = Entry { id: format!("{ADDED}{folder}"), name, command: "pi".into(), sessions: String::new(), accent: card.accent, about: card.description.trim().to_string(), parts: parts(&dir), dir: Some(dir) };
            Some((made, entry))
        })
        .collect();
    list.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
    list.into_iter().map(|(_, e)| e).collect()
}

fn is_id(folder: &str) -> bool {
    !folder.is_empty() && !folder.starts_with('-') && folder.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// What one has, for its page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parts {
    pub instructions: bool,
    pub skills: usize,
    pub prompts: usize,
    /// Its tools: the extensions but the one that runs the check.
    pub tools: usize,
    /// Whether something is checked before it may finish.
    pub check: bool,
}

/// What runs the check, the same in every agent (`guides/check.ts`), and
/// the script it runs, which is written for each.
const CHECK: &str = include_str!("../guides/check.ts");
const CHECK_SCRIPT: &str = include_str!("../guides/check.sh");
/// What the script says while nobody has written it.
const UNWRITTEN: &str = "NOTHING IS CHECKED YET";

pub fn parts(dir: &Path) -> Parts {
    let count = |folder: &str, is: fn(&Path) -> bool| std::fs::read_dir(dir.join(folder)).map(|d| d.flatten().filter(|e| is(&e.path())).count()).unwrap_or(0);
    let ends = |p: &Path, kinds: &[&str]| p.extension().and_then(|x| x.to_str()).is_some_and(|x| kinds.contains(&x));
    Parts {
        instructions: std::fs::read_to_string(dir.join("SYSTEM.md")).is_ok_and(|s| !s.trim().is_empty()),
        skills: count("skills", |p| p.join("SKILL.md").is_file()),
        prompts: count("prompts", |p| p.extension().is_some_and(|x| x == "md")),
        tools: std::fs::read_dir(dir.join("extensions")).map(|d| d.flatten().filter(|e| e.file_name() != "check.ts" && (ends(&e.path(), &["ts", "js", "mjs"]) || e.path().join("index.ts").is_file() || e.path().join("index.js").is_file())).count()).unwrap_or(0),
        check: has_check(dir) && std::fs::read_to_string(dir.join("checks").join("check.sh")).is_ok_and(|s| !s.contains(UNWRITTEN)),
    }
}

fn has_check(dir: &Path) -> bool {
    dir.join("extensions").join("check.ts").is_file()
}

/// What Pi is started with to be the agent of `dir`. Pi does not start on
/// an `--extension` folder that has nothing it can load, so one with
/// instructions alone is not named as one.
pub fn args(dir: &Path) -> Vec<String> {
    let mut args = Vec::new();
    let parts = parts(dir);
    let themes = std::fs::read_dir(dir.join("themes")).is_ok_and(|mut d| d.next().is_some());
    if parts.skills + parts.prompts + parts.tools > 0 || has_check(dir) || themes || dir.join("package.json").is_file() {
        args.extend(["--extension".to_string(), dir.to_string_lossy().into_owned()]);
    }
    if parts.instructions {
        args.extend(["--append-system-prompt".to_string(), dir.join("SYSTEM.md").to_string_lossy().into_owned()]);
    }
    let card = card(dir).unwrap_or_default();
    if !card.model.trim().is_empty() {
        args.extend(["--model".to_string(), card.model.trim().to_string()]);
    }
    args.extend(card.args);
    args
}

/// What the person says of one to be built.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub name: String,
    pub goal: String,
    /// How it is told that it is done.
    pub done: String,
    pub accent: String,
}

/// The folder of one to be built, with what is known of it so far: enough
/// to start, and for whoever builds it to go on from.
pub fn begin(id: &str, wanted: &Wanted) -> std::io::Result<PathBuf> {
    let folder = id.strip_prefix(ADDED).unwrap_or(id);
    let dir = dir().join(folder);
    if dir.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, dir.to_string_lossy().into_owned()));
    }
    write_guide()?;
    std::fs::create_dir_all(&dir)?;
    let (name, goal, done) = (wanted.name.trim(), wanted.goal.trim(), wanted.done.trim());
    let mut system = format!("You are {name}.\n");
    if !goal.is_empty() {
        system.push_str(&format!("\n## What you do\n\n{goal}\n"));
    }
    if !done.is_empty() {
        system.push_str(&format!("\n## Finished means\n\n{done}\n"));
    }
    std::fs::write(dir.join("SYSTEM.md"), system)?;
    std::fs::write(dir.join("AGENTS.md"), note(name))?;
    // Every one has the same last step, so it is Emaki's to put there and
    // not a builder's to remember.
    for (file, text) in [("extensions/check.ts", CHECK), ("checks/check.sh", CHECK_SCRIPT)] {
        paths::write_atomic(&dir.join(file), text.as_bytes())?;
    }
    // Last: the folder is an agent from here on.
    write_card(&dir, &Card { name: name.into(), description: goal.lines().next().unwrap_or("").trim().into(), accent: wanted.accent.clone(), ..Default::default() })?;
    Ok(dir)
}

/// The `AGENTS.md` of a folder, which every coding agent reads as it opens
/// there: what the folder is and where the guide to it is.
fn note(name: &str) -> String {
    format!(
        "# {name}\n\nThis folder is a Pi agent that Emaki runs: `agent.json` says what it is called, `SYSTEM.md` is its instructions, and its skills, prompts and extensions are in the folders of those names.\n\nTo build it or change it, read `{}` first and follow it. If you are {name} yourself, at work for the person, this note is not about your task.\n",
        shown(&guide_file())
    )
}

/// A path as it is written for a person and a shell: from `~`.
fn shown(path: &Path) -> String {
    match path.strip_prefix(paths::home()) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// The guide to building one, where any agent can read it.
pub fn guide_file() -> PathBuf {
    paths::root().join("guides").join("build-a-pi-agent.md")
}

/// What the guide is named as, in words to an agent.
pub fn guide_name() -> String {
    shown(&guide_file())
}

/// The guide, with this computer's places in it.
pub fn guide() -> String {
    include_str!("../guides/pi-agent.md").replace("{agents}", &shown(&dir())).replace("{most}", &(MOST - 1).to_string()).replace("{check}", CHECK.trim_end())
}

/// The guide of this build written out, at every launch: an update's
/// replaces the last one's.
pub fn write_guide() -> std::io::Result<()> {
    let (file, text) = (guide_file(), guide());
    if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    paths::write_atomic(&file, text.as_bytes())
}

const SKILL: &str = "emaki-pi-agent";

/// Where each agent looks for the person's skills: Claude Code's own
/// folder, the one Codex and Pi share, and the Antigravity CLI's.
fn skill_places() -> Vec<PathBuf> {
    skill_places_in(&paths::claude_home(), &paths::home())
}

fn skill_places_in(claude: &Path, home: &Path) -> Vec<PathBuf> {
    vec![claude.join("skills"), home.join(".agents").join("skills"), home.join(".gemini").join("config").join("skills")]
}

/// Whether any session of any agent finds the guide by itself.
pub fn skill_on() -> bool {
    SKILL_ON.load(Ordering::Relaxed)
}

/// As last looked for: the switch is drawn at every frame.
static SKILL_ON: AtomicBool = AtomicBool::new(false);

/// Looks for it again; whether that changed what `skill_on` says.
pub(crate) fn look_for_skill() -> bool {
    let on = skill_places().iter().any(|p| p.join(SKILL).join("SKILL.md").is_file());
    SKILL_ON.swap(on, Ordering::Relaxed) != on
}

/// The skill put where every agent looks, or taken away: a few lines that
/// say when the guide is wanted and where it is. The only thing of Emaki's
/// that enters a session, so it is there only by the person's own switch.
pub fn set_skill(on: bool) -> std::io::Result<()> {
    let done = set_skill_in(&skill_places(), on);
    look_for_skill();
    done
}

fn set_skill_in(places: &[PathBuf], on: bool) -> std::io::Result<()> {
    if on {
        write_guide()?;
    }
    for place in places {
        let dir = place.join(SKILL);
        if on {
            paths::write_atomic(&dir.join("SKILL.md"), skill().as_bytes())?;
        } else if dir.join("SKILL.md").is_file() {
            std::fs::remove_file(dir.join("SKILL.md"))?;
            // Ours alone: one with more in it is left.
            let _ = std::fs::remove_dir(&dir);
        }
    }
    Ok(())
}

fn skill() -> String {
    format!(
        "---\nname: {SKILL}\ndescription: Build or change a custom Pi agent that runs in Emaki. Use when the person wants an agent of their own, such as \"build a Pi agent in Emaki that ...\" or \"change my Emaki agent\". Not for subagents or for using an agent that exists.\n---\n\n# Build a Pi agent in Emaki\n\nRead `{}` and follow it. It says what to ask, what to write, where to put it and how to test it. If the file is not there, Emaki is not installed on this computer: say so and stop.\n",
        guide_name()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_goes_where_each_agent_looks_and_goes_away_whole() {
        let home = tempfile::tempdir().unwrap();
        let places = skill_places_in(&home.path().join(".claude"), home.path());
        for place in &places {
            let dir = place.join(SKILL);
            paths::write_atomic(&dir.join("SKILL.md"), skill().as_bytes()).unwrap();
        }
        // One the person put something of theirs in keeps it.
        std::fs::write(places[1].join(SKILL).join("mine.md"), "x").unwrap();
        set_skill_in(&places, false).unwrap();
        assert!(!places[0].join(SKILL).exists() && !places[2].join(SKILL).exists());
        assert!(places[0].is_dir(), "the folder of the person's skills stays");
        assert!(places[1].join(SKILL).join("mine.md").is_file() && !places[1].join(SKILL).join("SKILL.md").exists());
    }

    #[test]
    fn a_folder_is_named_as_an_id_is() {
        assert!(is_id("paper-reviewer") && is_id("a1"));
        assert!(!is_id("") && !is_id(".git") && !is_id("My Agent") && !is_id("-x") && !is_id("论文"));
    }
}
