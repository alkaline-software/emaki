//! The harnesses built on Pi: Pi itself, and each one the person has
//! added, which is Pi under another name, with extensions of its own, or a
//! fork of it. Their sessions are one format and their CLIs one screen, so
//! one adapter (`adapters::pi`) and one set of readers (`cli`) do for all
//! of them; what tells one from the next is here.
//!
//! An entry is the command that starts it and the folder its sessions are
//! in, with the name and the color the window gives it. Pi's own is made
//! here; the others are in `config.json` (`Config::harnesses`), or each a
//! folder of its own (`workshop`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, RwLock};

use serde::{Deserialize, Serialize};

use crate::{agents, paths};

/// One of them, by its id: `pi`, or `pi-<name>` for one the person added.
/// The id names its folder in the archive and stands in what is saved, so
/// it never changes, whatever the entry is called later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Harness(&'static str);

/// How many there may be, Pi among them.
pub const MOST: usize = 10;

/// Whether another may be added.
pub fn room() -> bool {
    added().len() + 1 < MOST
}

/// What an added one's id begins with.
pub const ADDED: &str = "pi-";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// The command that starts it, with what it always takes:
    /// `step`, or `pi --extension ~/my-harness`.
    pub command: String,
    /// The folder its sessions are in, as Pi lays them out; empty for the
    /// one it would have (`sessions_dir`).
    pub sessions: String,
    /// The key of its color, one of `look::ACCENTS`.
    pub accent: String,
    /// What it does, in a line, for one built here.
    #[serde(skip)]
    pub about: String,
    /// The folder of one built here (`workshop`), which says the rest of
    /// this; none for one added by its command.
    #[serde(skip)]
    pub dir: Option<PathBuf>,
    /// And what that folder has so far, as last looked at (`look`).
    #[serde(skip)]
    pub parts: crate::workshop::Parts,
}

impl Harness {
    pub const PI: Harness = Harness("pi");

    pub fn id(self) -> &'static str {
        self.0
    }

    /// The harness of an id, added or not: a session of one taken off the
    /// list is still its own.
    pub fn of(id: &str) -> Option<Harness> {
        if id == Harness::PI.0 {
            return Some(Harness::PI);
        }
        let name = id.strip_prefix(ADDED)?;
        (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| Harness(kept(id)))
    }

    /// Its entry; one taken off the list has its id for a name and nothing
    /// to start.
    pub fn entry(self) -> Entry {
        if self == Harness::PI {
            return Entry { id: "pi".into(), name: "Pi".into(), command: "pi".into(), ..Default::default() };
        }
        added().into_iter().find(|e| e.id == self.0).unwrap_or_else(|| Entry { id: self.0.into(), name: self.0[ADDED.len()..].into(), ..Default::default() })
    }

    /// What `f` reads of its entry where it is kept, for what a row asks at
    /// every frame: `entry` copies the list to find one.
    pub fn read<R>(self, f: impl Fn(&Entry) -> R) -> R {
        for list in [&ADDED_NOW, &BUILT_NOW] {
            let list = list.read().unwrap_or_else(|e| e.into_inner());
            if let Some(e) = list.iter().flatten().find(|e| e.id == self.0) {
                return f(e);
            }
        }
        f(&self.entry())
    }

    pub fn name(self) -> &'static str {
        if self == Harness::PI { "Pi" } else { self.read(|e| kept(&e.name)) }
    }

    /// The program and what it always takes. The program is looked for
    /// where every agent's is, unless it is a path.
    pub fn argv(self) -> Option<Vec<String>> {
        let mut words = words_of(&self.entry().command).into_iter();
        let program = words.next()?;
        let found = if program.contains('/') || program.contains('\\') {
            Some(paths::expand_tilde(&program)).filter(|p| p.is_file())
        } else {
            agents::find_named(&program, &agents::search_dirs())
        }?;
        let mut argv = vec![found.to_string_lossy().into_owned()];
        argv.extend(words.map(|w| if w.starts_with("~/") { paths::expand_tilde(&w).to_string_lossy().into_owned() } else { w }));
        if let Some(dir) = &self.entry().dir {
            argv.extend(crate::workshop::args(dir));
        }
        // Pi started as another harness keeps that one's sessions apart
        // from its own.
        if self != Harness::PI && self.is_pi() {
            argv.extend(["--session-dir".into(), self.sessions_dir().to_string_lossy().into_owned()]);
        }
        Some(argv)
    }

    /// Whether what it starts is Pi itself, with something added.
    pub fn is_pi(self) -> bool {
        self.program() == "pi"
    }

    /// The program's name, which is its process's.
    pub fn program(self) -> String {
        program_of(&self.entry().command)
    }

    /// Where its sessions are: the folder its entry names; for Pi what Pi
    /// itself reads, and for a fork the same place under the fork's name.
    pub fn sessions_dir(self) -> PathBuf {
        if self == Harness::PI { paths::pi_sessions() } else { sessions_for(&self.entry()) }
    }
}

/// `Harness::sessions_dir` for an added one as its entry stands, kept or
/// still being written.
pub fn sessions_for(e: &Entry) -> PathBuf {
    if !e.sessions.trim().is_empty() {
        return paths::expand_tilde(e.sessions.trim());
    }
    let program = program_of(&e.command);
    if matches!(program.as_str(), "" | "pi") {
        return paths::root().join("harnesses").join(&e.id).join("sessions");
    }
    paths::home().join(format!(".{program}")).join("agent").join("sessions")
}

fn program_of(command: &str) -> String {
    let first = words_of(command).into_iter().next().unwrap_or_default();
    let name = first.rsplit(['/', '\\']).next().unwrap_or("");
    name.strip_suffix(".exe").or_else(|| name.strip_suffix(".cmd")).unwrap_or(name).to_string()
}

/// Pi, then those the person added, in their order.
pub fn all() -> Vec<Harness> {
    std::iter::once(Harness::PI).chain(added().iter().filter_map(|e| Harness::of(&e.id))).collect()
}

/// The person's, in their order: those added by a command, then those built
/// here.
pub fn added() -> Vec<Entry> {
    let mut list = listed();
    let built = {
        let built = BUILT_NOW.read().unwrap_or_else(|e| e.into_inner()).clone();
        built.unwrap_or_else(|| {
            look();
            BUILT_NOW.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
        })
    };
    // Added by its command first, one is that and not the folder's.
    list.extend(built.into_iter().filter(|b| !list.iter().any(|e| e.id == b.id)).collect::<Vec<_>>());
    list
}

/// Those added by a command, as last told (`set`), or as `config.json` has
/// them.
pub fn listed() -> Vec<Entry> {
    if let Some(list) = ADDED_NOW.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return list.clone();
    }
    let list = crate::config::Config::load().harnesses;
    set(list.clone());
    list
}

/// The list changed.
pub fn set(list: Vec<Entry>) {
    *ADDED_NOW.write().unwrap_or_else(|e| e.into_inner()) = Some(list);
}

/// The folders of those built here looked at again, and whether what they
/// say or have changed: one made, changed or taken away by anything at
/// all. The skill that leads to their guide is looked for with them. What
/// the window draws of either is what this found.
pub fn look() -> bool {
    let now = Some(crate::workshop::all());
    let mut kept = BUILT_NOW.write().unwrap_or_else(|e| e.into_inner());
    let changed = *kept != now;
    *kept = now;
    crate::workshop::look_for_skill() | changed
}

/// An id for a new one called `name`, unlike any there is.
pub fn new_id(name: &str, list: &[Entry]) -> String {
    let mut slug: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-');
    let base = format!("{ADDED}{}", if slug.is_empty() { "agent" } else { slug });
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| list.iter().all(|e| e.id != *id)).unwrap_or(base)
}

static ADDED_NOW: RwLock<Option<Vec<Entry>>> = RwLock::new(None);
static BUILT_NOW: RwLock<Option<Vec<Entry>>> = RwLock::new(None);

/// A word kept for good, once: the few ids and names there are.
fn kept(word: &str) -> &'static str {
    static KEPT: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(Default::default);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = kept.get(word) {
        return w;
    }
    let w: &'static str = Box::leak(word.to_string().into_boxed_str());
    kept.insert(word.to_string(), w);
    w
}

/// A command's words, a quoted one whole.
pub fn words_of(command: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut begun) = (Vec::new(), String::new(), None, false);
    for c in command.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => (quote, begun) = (Some(c), true),
            (None, c) if c.is_whitespace() => {
                if begun || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            (None, c) => word.push(c),
        }
    }
    if begun || !word.is_empty() {
        out.push(word);
    }
    out
}
