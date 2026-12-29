//! What is typed in the composers and not sent, kept on the disk by session
//! (`docs/composer.md`, Drafts): a file each in `state/composers`, so two
//! Emakis of one home write only what was typed in their own windows. A new
//! session with nothing sent has no other trace than its draft, which holds
//! the session's record too and brings its tab back.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use emaki_core::paths;
use emaki_core::transcript::SessionRef;
use gpui::{App, Context, Global};
use serde::{Deserialize, Serialize};

use super::{key_of, now_secs, Attachment, Workbench, NEW_TITLE};
use crate::i18n::t;

/// The typing has paused: the words are written down.
const PAUSE: Duration = Duration::from_millis(900);
/// Typing with no pause this long is written down all the same.
const AT_MOST: Duration = Duration::from_secs(12);
/// A draft whose session is in no list any more, or whose tab was closed with
/// nothing sent, is kept this long.
const KEEP_SECS: f64 = 30. * 86400.;

/// A new session with nothing sent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct New {
    pub record: SessionRef,
    /// The mode picked for it, where one was.
    pub mode: Option<String>,
    /// Its tab was closed: ⌘⇧T has it, and a launch opens none for it.
    pub closed: bool,
    /// It is a panel's beside another app, and no tab of the window's own.
    pub beside: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Draft {
    pub session: String,
    pub words: String,
    pub files: Vec<Attachment>,
    /// When it was last changed.
    pub at: f64,
    pub new: Option<New>,
}

impl Draft {
    fn says_as(&self, other: &Draft) -> bool {
        self.words == other.words && self.files == other.files && self.new == other.new
    }
}

/// The drafts as they were when the window closed, for the one opened next:
/// the app runs on with no window.
struct LeftOpen(HashMap<String, Draft>);

impl Global for LeftOpen {}

/// What of the composers is on the disk, and when they are looked at next.
#[derive(Default)]
pub(super) struct Drafts {
    kept: HashMap<String, Draft>,
    /// The new sessions whose tabs were closed over their words.
    pub closed: HashMap<String, New>,
    /// The composer as last looked at: whose, which reading of its words, and
    /// what is attached.
    seen: (Option<String>, u64, Vec<PathBuf>),
    typed: Option<Instant>,
    due: bool,
    settled: bool,
}

/// What a launch finds.
#[derive(Default)]
pub(super) struct Found {
    pub words: HashMap<String, (String, Vec<Attachment>)>,
    /// The new sessions whose tabs come back, and the mode each had.
    pub begun: Vec<New>,
    /// The closed ones, the last closed at the end.
    pub closed_tabs: Vec<String>,
    pub drafts: Drafts,
}

fn folder() -> PathBuf {
    paths::state_dir().join("composers")
}

fn file(key: &str) -> PathBuf {
    let name: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    folder().join(format!("{name}.json"))
}

fn read_all() -> HashMap<String, Draft> {
    let Ok(files) = std::fs::read_dir(folder()) else { return HashMap::new() };
    files
        .filter_map(Result::ok)
        .filter(|f| f.path().extension().is_some_and(|x| x == "json"))
        .map(|f| paths::read_as::<Draft>(&f.path()))
        .filter(|d| !d.session.is_empty())
        .map(|d| (d.session.clone(), d))
        .collect()
}

/// What of `kept` a window beside `beside` (none for the app's own) begins
/// with. The closed that are past their days go.
fn sort_out(kept: HashMap<String, Draft>, beside: Option<&std::path::Path>, now: f64) -> Found {
    let mut found = Found::default();
    let mut closed: Vec<(f64, String)> = Vec::new();
    for (key, d) in &kept {
        if let Some(new) = &d.new {
            let ours = match beside {
                Some(folder) => new.beside && std::path::Path::new(&new.record.cwd) == folder,
                None => !new.beside,
            };
            if !ours {
                continue;
            }
            if new.closed {
                closed.push((d.at, key.clone()));
                if now - d.at > KEEP_SECS {
                    continue;
                }
                found.drafts.closed.insert(key.clone(), new.clone());
            } else {
                found.begun.push(new.clone());
            }
        }
        found.words.insert(key.clone(), (d.words.clone(), d.files.clone()));
    }
    closed.retain(|(_, key)| found.drafts.closed.contains_key(key));
    closed.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.closed_tabs = closed.into_iter().map(|(_, key)| key).collect();
    // The last begun is the last of the list, as they are pushed.
    found.begun.sort_by(|a, b| a.record.started.cmp(&b.record.started));
    for new in &mut found.begun {
        // The name is ours, in the language there is now.
        new.record.title = t(NEW_TITLE).into();
    }
    // Another window's are not ours to write or to take away.
    found.drafts.kept = kept.into_iter().filter(|(key, d)| found.words.contains_key(key) || d.new.as_ref().is_some_and(|n| n.closed && now - d.at > KEEP_SECS)).collect();
    found
}

/// What the disk has for this window.
pub(super) fn read() -> Found {
    sort_out(read_all(), crate::beside::folder().as_deref(), now_secs())
}

/// The drafts there are, as the window opens.
fn find(cx: &App) -> Found {
    match cx.try_global::<LeftOpen>() {
        Some(left) => sort_out(left.0.clone(), crate::beside::folder().as_deref(), now_secs()),
        None => read(),
    }
}

impl Workbench {
    /// Looked at with every draw: the composer has other words or files than
    /// it had, so they are to be written down once the typing pauses. A
    /// composer emptied, as by a message sent, is written down at once.
    pub(super) fn drafts_note(&mut self, cx: &mut Context<Self>) {
        let version = self.composer.read(cx).version();
        let seen = &self.composers.seen;
        if seen.0 == self.draft_of && seen.1 == version && seen.2.iter().eq(self.attachments.iter().map(|a| &a.path)) {
            return;
        }
        self.composers.seen = (self.draft_of.clone(), version, self.attachments.iter().map(|a| a.path.clone()).collect());
        let had = self.draft_of.as_ref().is_some_and(|key| self.composers.kept.contains_key(key));
        if had && self.attachments.is_empty() && self.composer.read(cx).value().trim().is_empty() {
            self.drafts_write(cx);
        } else {
            self.drafts_soon(cx);
        }
    }

    /// The drafts are written down a pause from now.
    pub(super) fn drafts_soon(&mut self, cx: &mut Context<Self>) {
        self.composers.typed = Some(Instant::now());
        if std::mem::replace(&mut self.composers.due, true) {
            return;
        }
        let since = Instant::now();
        cx.spawn(async move |this, cx| {
            let mut wait = PAUSE;
            loop {
                cx.background_executor().timer(wait).await;
                let left = this.update(cx, |this, cx| {
                    let rested = this.composers.typed.map_or(PAUSE, |at| at.elapsed());
                    if rested >= PAUSE || since.elapsed() >= AT_MOST {
                        this.composers.due = false;
                        this.drafts_write(cx);
                        return None;
                    }
                    Some(PAUSE - rested)
                });
                match left {
                    Ok(Some(left)) => wait = left,
                    _ => return,
                }
            }
        })
        .detach();
    }

    /// Whether anything is written in this session's composer.
    pub(super) fn has_draft(&self, key: &str, cx: &App) -> bool {
        if self.draft_of.as_deref() == Some(key) {
            return !self.attachments.is_empty() || !self.composer.read(cx).value().trim().is_empty();
        }
        self.drafts.contains_key(key)
    }

    /// Every composer's draft as it stands, the one showing among them.
    fn drafts_now(&self, cx: &App) -> HashMap<String, Draft> {
        let showing = self.draft_of.as_ref().map(|key| (key, self.composer.read(cx).value().to_string(), &self.attachments));
        let away = self.drafts.iter().filter(|(key, _)| Some(*key) != self.draft_of.as_ref()).map(|(key, (words, files))| (key, words.clone(), files));
        away.chain(showing)
            .filter(|(_, words, files)| !words.trim().is_empty() || !files.is_empty())
            .map(|(key, words, files)| {
                let begun = self.begun.iter().find(|d| key_of(d) == *key && self.is_draft(&d.session_id));
                let new = match begun {
                    Some(d) => Some(New { record: d.clone(), mode: self.modes_picked.of(d.agent, &d.session_id).map(str::to_string), closed: false, beside: crate::beside::on() }),
                    None => self.composers.closed.get(key).cloned(),
                };
                (key.clone(), Draft { session: key.clone(), words, files: files.clone(), at: 0., new })
            })
            .collect()
    }

    /// What of the drafts changed is written, and those sent or taken out are
    /// taken away, off the window's thread (`later`).
    pub(super) fn drafts_write(&mut self, cx: &mut Context<Self>) {
        let mut now = self.drafts_now(cx);
        let tabs = |of: &HashMap<String, Draft>| -> HashSet<String> { of.values().filter(|d| d.new.as_ref().is_some_and(|n| !n.closed)).map(|d| d.session.clone()).collect() };
        let had = tabs(&self.composers.kept);
        for (key, draft) in now.iter_mut() {
            match self.composers.kept.get(key) {
                Some(was) if was.says_as(draft) => draft.at = was.at,
                _ => {
                    draft.at = now_secs();
                    if let Ok(v) = serde_json::to_value(&*draft) {
                        crate::later::write(file(key), v);
                    }
                }
            }
        }
        for gone in self.composers.kept.keys().filter(|key| !now.contains_key(*key)) {
            crate::later::remove(file(gone));
        }
        self.composers.kept = now;
        // The tab of a new session is kept while it holds words.
        if tabs(&self.composers.kept) != had {
            self.save_ui(true);
        }
    }

    /// Whether the tab of a new session has a draft on the disk to come back
    /// with.
    pub(super) fn draft_kept(&self, key: &str) -> bool {
        self.composers.kept.get(key).is_some_and(|d| d.new.is_some())
    }

    /// A new session's tab closes: where something is written in it, it can be
    /// had back with it.
    pub(super) fn draft_closed(&mut self, new: &SessionRef, cx: &mut Context<Self>) -> bool {
        let key = key_of(new);
        if !self.has_draft(&key, cx) {
            self.drafts.remove(&key);
            return false;
        }
        let mode = self.modes_picked.of(new.agent, &new.session_id).map(str::to_string);
        self.composers.closed.insert(key, New { record: new.clone(), mode, closed: true, beside: crate::beside::on() });
        self.drafts_soon(cx);
        true
    }

    /// Its tab is opened again: the session is a new one as it was.
    pub(super) fn draft_reopened(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(new) = self.composers.closed.remove(key) else { return false };
        self.draft_begin(new);
        self.drafts_soon(cx);
        true
    }

    fn draft_begin(&mut self, new: New) {
        let r = new.record;
        if let Some(mode) = &new.mode {
            self.modes_picked.pick(r.agent, &r.session_id, mode);
        }
        // Before the first index there is no list to stand in; it puts those
        // begun in it as it comes.
        if self.indexed && !self.refs.iter().any(|x| x.session_id == r.session_id) {
            self.refs.insert(0, r.clone());
        }
        self.begun.push(r);
    }

    /// The window opens: the words typed in the one before it, or before the
    /// last quit, are in their composers.
    pub(crate) fn drafts_open(&mut self, cx: &mut Context<Self>) {
        self.drafts_take(find(cx));
        cx.notify();
    }

    /// What the disk has is taken up: as the window opens, and as a panel beside
    /// another app goes to another folder. The tabs of new sessions stand
    /// where they stood, one a crash left out of the tabs at their end.
    pub(super) fn drafts_take(&mut self, found: Found) {
        self.drafts = found.words;
        self.composers = Drafts { seen: std::mem::take(&mut self.composers.seen), typed: self.composers.typed, due: self.composers.due, settled: self.composers.settled, ..found.drafts };
        self.closed_tabs = found.closed_tabs;
        for new in found.begun {
            let key = key_of(&new.record);
            if !self.tabs.contains(&key) {
                self.tabs.push(key);
            }
            self.draft_begin(new);
        }
    }

    /// The first index is in: a draft of a session no list has any more goes
    /// once it is past its days. It is not taken at once, since a session can
    /// be out of the lists for a while (its disk away, its agent's folder
    /// moved).
    pub(super) fn drafts_settle(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.composers.settled, true) {
            return;
        }
        let there: HashSet<String> = self.refs.iter().chain(&self.trashed).chain(self.chains.values().flatten()).map(key_of).collect();
        let now = now_secs();
        let kept = &self.composers.kept;
        let gone: Vec<String> = self.drafts.keys().filter(|key| !there.contains(*key) && kept.get(*key).is_some_and(|d| d.new.is_none() && now - d.at > KEEP_SECS)).cloned().collect();
        for key in gone {
            self.drafts.remove(&key);
        }
        // The closed past their days, which were not taken up, go too.
        self.drafts_soon(cx);
    }

    /// The sessions of an agent taken off the window, or one deleted for good,
    /// leave no draft.
    pub(crate) fn drafts_drop(&mut self, of: impl Fn(&str) -> bool, cx: &mut Context<Self>) {
        self.drafts.retain(|key, _| !of(key));
        self.composers.closed.retain(|key, _| !of(key));
        if self.draft_of.as_deref().is_some_and(&of) {
            self.draft_of = None;
        }
        self.drafts_soon(cx);
    }

    /// Every composer's words as they stand, on the disk and where the next
    /// window finds them. Called as the window or the app goes.
    pub(crate) fn keep_composers(&mut self, cx: &mut Context<Self>) {
        self.drafts_write(cx);
        cx.set_global(LeftOpen(self.composers.kept.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str, at: f64, new: Option<(bool, bool)>) -> (String, Draft) {
        let record = SessionRef { session_id: id.into(), cwd: "/tmp/p".into(), started: format!("{at}"), ..Default::default() };
        let key = key_of(&record);
        let new = new.map(|(closed, beside)| New { record, mode: Some("plan".into()), closed, beside });
        (key.clone(), Draft { session: key, words: format!("words of {id}"), files: vec![], at, new })
    }

    /// The tabs of new sessions come back in the order they were begun, a
    /// closed one waits for ⌘⇧T until its days are over, and a panel's are the
    /// panel's.
    #[test]
    fn a_launch_takes_up_what_was_typed() {
        let now = 100. * 86400.;
        let kept: HashMap<_, _> = [
            draft("said", now - 5., None),
            draft("b", now - 10., Some((false, false))),
            draft("a", now - 20., Some((false, false))),
            draft("shut", now - 30., Some((true, false))),
            draft("older", now - 40., Some((true, false))),
            draft("over", now - 31. * 86400., Some((true, false))),
            draft("panel", now - 5., Some((false, true))),
        ]
        .into_iter()
        .collect();
        let found = sort_out(kept.clone(), None, now);
        let key = |id: &str| format!("claude-code:{id}");
        assert_eq!(found.begun.iter().map(|n| n.record.session_id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(found.closed_tabs, [key("older"), key("shut")]);
        assert_eq!(found.words[&key("said")].0, "words of said");
        assert!(!found.words.contains_key(&key("over")) && !found.words.contains_key(&key("panel")));
        // The one past its days is known, so the next writing takes its file;
        // the panel's is not ours to touch.
        assert!(found.drafts.kept.contains_key(&key("over")) && !found.drafts.kept.contains_key(&key("panel")));
        let beside = sort_out(kept, Some(std::path::Path::new("/tmp/p")), now);
        assert_eq!(beside.begun.len(), 1);
        assert!(beside.closed_tabs.is_empty());
    }

    /// A draft is read back as it was written, its files and its session's
    /// record with it, whatever its key holds.
    #[test]
    fn a_draft_is_read_as_it_was_written() {
        let (_, mut d) = draft("x/y", 3., Some((true, false)));
        d.files.push(Attachment { path: "/tmp/a b.pdf".into(), name: "a b.pdf".into(), mime: "application/pdf".into(), image: false, size: None });
        let back: Draft = serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap();
        assert!(back == d);
        assert_eq!(file(&d.session).file_name().unwrap(), "claude-code_x_y.json");
    }
}
