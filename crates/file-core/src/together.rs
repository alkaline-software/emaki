//! A text several devices write, a person's own or other people's, through a
//! cloud that keeps one file on all of them.
//!
//! When two devices write one file before either has the other's, the cloud
//! keeps one of the two as the file and puts the other aside: on every device
//! the file is the one, and the words of the other are in a version nobody
//! sees (iCloud's unresolved conflicts). Here they are joined into the file
//! again (`settle`), and the version is let go of once they are safely in it.
//!
//! What was taken out can be told from what was never there only against the
//! text both began from. So each text this device wrote is remembered for a
//! while, with the ones it wrote them over (`wrote`): a version set aside that
//! is this device's own is joined against the one of them the file grew from.
//! The device that wrote the version is the one that knows, so every other
//! device leaves it to that one for a moment (`Settled::Wait`), and joins the
//! two with nothing to go by only when it is still there after that: every
//! line of both, and what one took out is there again.
//!
//! Whichever devices do it and in whatever order, they come to one text
//! (`merge`), and one that has nothing to add writes nothing, so they rest.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{coding, held, merge};

/// How long another device has to join a version of its own.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// A version of a file the cloud put aside. No bytes where they are not on
/// this device yet.
pub struct Aside {
    pub id: String,
    pub bytes: Option<Vec<u8>>,
}

/// What the system does for a file kept in a cloud.
pub trait Cloud {
    /// The versions of a file put aside and not yet joined.
    fn aside(&self, file: &Path) -> Vec<Aside>;
    /// Those versions are in the file: let go of, on every device.
    fn joined(&self, file: &Path, ids: &[String]);
    /// `does` with nothing else reading or writing the file. False where it
    /// could not be had, and `does` was not run.
    fn alone(&self, file: &Path, does: &mut dyn FnMut()) -> bool {
        let _ = file;
        does();
        true
    }
    /// A file of the product's own that is no note, put together from both.
    fn own(&self, file: &Path, now: &[u8], aside: &[u8]) -> Option<Vec<u8>> {
        let _ = (file, now, aside);
        None
    }
}

/// What became of a file's versions set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// There are none.
    Nothing,
    /// All are in the file, which was written for it, or had them already.
    Joined { wrote: bool },
    /// Files of a kind that cannot be joined, each beside the one it is of.
    Beside(Vec<PathBuf>),
    /// Another device's: to be asked again after `PATIENCE`.
    Wait,
    /// Not to be done now: a version still on its way, the file in use.
    Later,
}

// -- what was written here ------------------------------------------------------

/// A text the file had.
#[derive(Clone, Serialize, Deserialize)]
struct Was {
    sum: u64,
    ours: bool,
    /// When it was written, in seconds, or was first seen here.
    at: u64,
    /// Let go of where there are many (`Past::push`).
    text: Option<Arc<str>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Past {
    file: PathBuf,
    texts: Vec<Was>,
    /// In seconds.
    last: u64,
    #[serde(skip)]
    kept: u64,
}

struct Pasts {
    dir: Option<PathBuf>,
    of: HashMap<PathBuf, Past>,
}

static PASTS: Mutex<Option<Pasts>> = Mutex::new(None);

/// The most texts of one file held whole of those written here, and the most
/// known at all; and of how many turns, from one that came from elsewhere to
/// the next.
const WHOLE: usize = 48;
const KNOWN: usize = 600;
const TURNS: usize = 24;
/// And the most bytes of them, for a long note: past it fewer are held, never
/// less than the last few.
const MOST: usize = 2 << 20;
const FEW: usize = 4;
/// In seconds: how long a text may take to every device that is in use.
const FRESH: u64 = 10 * 60;
/// After so long a device's own version comes back no more.
const OLD: u64 = 60 * 24 * 3600;

fn sum(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Past {
    fn push(&mut self, text: &str, ours: bool, at: u64) {
        let sum = sum(text);
        if self.texts.last().is_some_and(|w| w.sum == sum) {
            return;
        }
        self.texts.push(Was { sum, ours, at, text: Some(text.into()) });
        self.last = now();
        // Every other one of the older of its own goes, but for its sum; and
        // all from before the last several that came from elsewhere.
        let bytes = |w: &[Was]| w.iter().filter_map(|w| w.text.as_ref()).map(|t| t.len()).sum::<usize>();
        loop {
            let heavy = bytes(&self.texts) > MOST;
            if !heavy && self.texts.iter().filter(|w| w.ours && w.text.is_some()).count() <= WHOLE {
                break;
            }
            let to = self.texts.len().saturating_sub(if heavy { FEW } else { WHOLE / 4 });
            let before = bytes(&self.texts);
            self.texts[..to].iter_mut().filter(|w| w.ours && w.text.is_some()).step_by(2).for_each(|w| w.text = None);
            if bytes(&self.texts) == before {
                break;
            }
        }
        let turns = if bytes(&self.texts) > MOST { 1 } else { TURNS };
        let from = self.texts.iter().enumerate().rev().filter(|(_, w)| !w.ours).nth(turns).map_or(0, |(i, _)| i);
        self.texts.drain(..from.max(self.texts.len().saturating_sub(KNOWN)));
    }

    /// The text `other` grew from too, for `mine`, a text written here. One of
    /// those from the last that came from elsewhere on, so all that `mine` has
    /// another way was done by this hand; and of them the one nearest to
    /// `other` that it can have grown from. What a text has and `other` has not
    /// reads as taken out by the other side, so one with words that may never
    /// have reached it is passed by.
    ///
    /// What the other side took out of a text that has been there a while stays
    /// out. But a text of the last minutes (`FRESH`), or one with `more`
    /// versions than this put aside, may not have been on every device when
    /// the others wrote: what `other` has not of it is not taken for what it
    /// took out, and is there again.
    fn base(&self, mine: &str, other: &str, more: bool) -> Option<Arc<str>> {
        let sum = sum(mine);
        let end = self.texts.iter().rposition(|w| w.sum == sum && w.ours)?;
        let from = self.texts[..end].iter().rposition(|w| !w.ours && w.text.is_some()).unwrap_or(0);
        let before: Vec<(&Arc<str>, u64)> = self.texts[from..end].iter().filter_map(|w| Some((w.text.as_ref()?, w.at))).collect();
        let (first, _) = before.first()?;
        let near = before.iter().enumerate().filter(|(i, (t, _))| *i == 0 || reached(first, t, other)).min_by_key(|(i, (t, _))| (merge::apart(t, other), *i));
        near.map(|(_, (t, at))| if more || now().saturating_sub(*at) < FRESH { merge::alike(t, other).into() } else { Arc::clone(t) })
    }
}

/// Whether all that was written in `text` since `first` is in `other`, as it
/// was written.
fn reached(first: &str, text: &str, other: &str) -> bool {
    let word = |c: char| c.is_alphanumeric();
    merge::edits(first, text).iter().all(|(_, with)| {
        let with = with.trim_matches(|c| !word(c));
        with.is_empty() || {
            let many = |t: &str| t.matches(with).count();
            many(other) >= many(text)
        }
    })
}

/// Where the texts are kept from one run to the next, for a note written
/// offline and joined at a later launch. Each file's are read as it is first
/// asked about, and what is of no more use is put away off the caller's thread.
pub fn keep_in(dir: PathBuf) {
    let at = dir.clone();
    *held(&PASTS) = Some(Pasts { dir: Some(dir), of: HashMap::new() });
    std::thread::spawn(move || {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|w| w.elapsed().ok());
            if age.is_some_and(|a| a.as_secs() > OLD) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    });
}

fn with<T>(does: impl FnOnce(&mut Pasts) -> T) -> T {
    does(held(&PASTS).get_or_insert_with(|| Pasts { dir: None, of: HashMap::new() }))
}

fn kept_at(dir: &Path, file: &Path) -> PathBuf {
    dir.join(format!("{:016x}.json", sum(&file.to_string_lossy())))
}

fn read_kept(at: &Path) -> Option<Past> {
    serde_json::from_slice(&std::fs::read(at).ok()?).ok()
}

impl Pasts {
    /// What is known of a file, read where it was kept.
    fn get(&mut self, file: &Path) -> Option<&mut Past> {
        if !self.of.contains_key(file) {
            let past = self.dir.as_ref().and_then(|dir| read_kept(&kept_at(dir, file))).filter(|p| p.file == file)?;
            self.of.insert(file.to_path_buf(), past);
        }
        self.of.get_mut(file)
    }
}

/// Written one at a time, each the newest there is.
static KEEPING: Mutex<()> = Mutex::new(());

fn keep(file: &Path) {
    let _turn = held(&KEEPING);
    let Some((dir, texts)) = with(|p| {
        let dir = p.dir.clone()?;
        let past = p.of.get_mut(file)?;
        past.kept = now();
        Some((dir, Past { file: past.file.clone(), texts: past.texts.clone(), last: past.last, kept: 0 }))
    }) else {
        return;
    };
    let bytes = serde_json::to_vec(&texts).unwrap_or_default();
    if let Err(e) = crate::paths::write_atomic(&kept_at(&dir, file), &bytes) {
        eprintln!("what was written of a note is not kept: {e}");
    }
}

/// This device wrote `text` where the file had `was`, written `when`. Kept on
/// the disk at most every ten seconds, off the caller's thread, and by `keep_all`.
pub fn wrote(file: &Path, was: &str, when: Option<SystemTime>, text: &str) {
    let due = with(|p| {
        if p.get(file).is_none() {
            p.of.insert(file.to_path_buf(), Past { file: file.to_path_buf(), ..Past::default() });
        }
        let past = p.of.get_mut(file)?;
        past.push(was, false, when.and_then(|w| w.duration_since(UNIX_EPOCH).ok()).map_or_else(now, |d| d.as_secs()));
        past.push(text, true, now());
        let due = now().saturating_sub(past.kept) >= 10;
        if due {
            past.kept = now();
        }
        due.then(|| p.dir.is_some()).filter(|kept| *kept)
    });
    if due.is_some() {
        let file = file.to_path_buf();
        std::thread::spawn(move || keep(&file));
    }
}

/// What is remembered written down, as the app is left or ends.
pub fn keep_all() {
    // One written this very second is looked at again too.
    let due: Vec<PathBuf> = with(|p| p.of.iter().filter(|(_, w)| w.kept <= w.last).map(|(f, _)| f.clone()).collect());
    due.iter().for_each(|f| keep(f));
}

/// Files that have another path from now on, or folders of them.
pub fn moved(moves: &[(PathBuf, PathBuf)]) {
    let Some(dir) = with(|p| {
        for (from, to) in p.of.keys().filter_map(|f| Some((f.clone(), goes(f, moves)?))).collect::<Vec<_>>() {
            if let Some(mut past) = p.of.remove(&from) {
                past.file = to.clone();
                p.of.insert(to, past);
            }
        }
        p.dir.clone()
    }) else {
        return;
    };
    let moves = moves.to_vec();
    std::thread::spawn(move || moved_kept(&dir, &moves));
}

/// Those kept, open or not, are under names made of their paths.
fn moved_kept(dir: &Path, moves: &[(PathBuf, PathBuf)]) {
    let _turn = held(&KEEPING);
    let kept: Vec<(PathBuf, Past)> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Some((e.path(), read_kept(&e.path())?))).collect();
    for (at, mut past) in kept {
        let Some(to) = goes(&past.file, moves) else { continue };
        past.file = to;
        let new = kept_at(dir, &past.file);
        // One written since at the new place is the newer.
        if new.exists() || crate::paths::write_atomic(&new, &serde_json::to_vec(&past).unwrap_or_default()).is_ok() {
            let _ = std::fs::remove_file(at);
        }
    }
}

/// Where a file is after the moves, if they are of it.
fn goes(file: &Path, moves: &[(PathBuf, PathBuf)]) -> Option<PathBuf> {
    let (from, to) = moves.iter().find(|(from, _)| file.starts_with(from))?;
    let rest = file.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) })
}

/// What an open text is to be joined with the file's against, where the file
/// has another device's text and what this one wrote was put aside for it:
/// against that text, `saved`, all that was written since the devices last had
/// one would read as taken out. None where `saved` is what the two began from.
pub fn began(file: &Path, saved: &str, disk: &str, cloud: &dyn Cloud) -> Option<Arc<str>> {
    let of = sum(saved);
    if !with(|p| p.get(file).is_some_and(|past| past.texts.last().is_some_and(|w| w.ours && w.sum == of))) {
        return None;
    }
    let all: Vec<u64> = cloud.aside(file).into_iter().filter_map(|v| coding::read(v.bytes?).map(|(_, text)| sum(&text))).collect();
    with(|p| {
        let past = p.get(file)?;
        past.texts.iter().any(|w| w.ours && all.contains(&w.sum)).then(|| past.base(saved, disk, all.len() > 1)).flatten()
    })
}

// -- what was set aside ---------------------------------------------------------

/// Whether a file's words can be joined with another version's.
fn joins(file: &Path) -> bool {
    matches!(file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(), "md" | "markdown" | "txt" | "qmd" | "rmd")
}

/// The first free name after a file's own, taken by making it.
fn free_beside(file: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1.. {
        let to = file.with_file_name(format!("{stem} {n}{ext}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut f) => {
                if let Err(e) = std::io::Write::write_all(&mut f, bytes).and_then(|_| f.sync_all()) {
                    let _ = std::fs::remove_file(&to);
                    return Err(e);
                }
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// The versions of a file the cloud put aside, joined into it. `waited` once
/// a version of another device's has been left alone for `PATIENCE`. Off the
/// window's thread: it reads, and may wait for the file.
pub fn settle(file: &Path, cloud: &dyn Cloud, waited: bool) -> Settled {
    let mut aside = cloud.aside(file);
    if aside.is_empty() {
        return Settled::Nothing;
    }
    let mut out = Settled::Later;
    let mut ids: Vec<String> = Vec::new();
    let missing = aside.iter().any(|v| v.bytes.is_none());
    aside.retain(|v| v.bytes.is_some());
    // One order on every device.
    aside.sort_by(|a, b| a.bytes.cmp(&b.bytes));
    cloud.alone(file, &mut || {
        let Ok(disk) = std::fs::read(file) else { return };
        let text = if joins(file) { coding::read(disk.clone()) } else { None };
        out = match text {
            Some((coding, text)) => into_text(file, coding, &text, &aside, waited, &mut ids),
            None => into_other(file, &disk, &aside, cloud, &mut ids),
        };
    });
    if !ids.is_empty() {
        cloud.joined(file, &ids);
    }
    if missing && !matches!(out, Settled::Wait) { Settled::Later } else { out }
}

fn into_text(file: &Path, coding: coding::Coding, disk: &str, aside: &[Aside], waited: bool, ids: &mut Vec<String>) -> Settled {
    let (mut text, mut wait, mut beside) = (disk.to_string(), false, Vec::new());
    let mut done = Vec::new();
    for v in aside {
        let bytes = v.bytes.as_deref().unwrap_or_default();
        let Some((_, theirs)) = coding::read(bytes.to_vec()) else {
            // Not words after all: kept as it is.
            if let Ok(to) = free_beside(file, bytes) {
                beside.push(to);
                done.push(v.id.clone());
            }
            continue;
        };
        let joined = if theirs == text {
            text.clone()
        } else if let Some(base) = with(|p| p.get(file).and_then(|w| w.base(&theirs, &text, aside.len() > 1))) {
            merge::merge(&base, &text, &theirs).0
        } else {
            let both = merge::union(&text, &theirs);
            if both != text && !waited {
                wait = true;
                continue;
            }
            both
        };
        text = joined;
        done.push(v.id.clone());
    }
    let wrote = text != disk;
    if wrote {
        let when = std::fs::metadata(file).ok().and_then(|m| m.modified().ok());
        if crate::paths::write_atomic(file, &coding.write(&text).0).is_err() {
            return Settled::Later;
        }
        self::wrote(file, disk, when, &text);
    }
    ids.extend(done);
    match (wait, beside.is_empty()) {
        (true, _) => Settled::Wait,
        (false, false) => Settled::Beside(beside),
        (false, true) => Settled::Joined { wrote },
    }
}

fn into_other(file: &Path, disk: &[u8], aside: &[Aside], cloud: &dyn Cloud, ids: &mut Vec<String>) -> Settled {
    let (mut bytes, mut beside) = (disk.to_vec(), Vec::new());
    let mut done = Vec::new();
    for v in aside {
        let theirs = v.bytes.as_deref().unwrap_or_default();
        if theirs == bytes {
        } else if let Some(both) = cloud.own(file, &bytes, theirs) {
            bytes = both;
        } else {
            match free_beside(file, theirs) {
                Ok(to) => beside.push(to),
                Err(_) => continue,
            }
        }
        done.push(v.id.clone());
    }
    let wrote = bytes != disk;
    if wrote && crate::paths::write_atomic(file, &bytes).is_err() {
        return Settled::Later;
    }
    ids.extend(done);
    if beside.is_empty() { Settled::Joined { wrote } } else { Settled::Beside(beside) }
}

#[cfg(test)]
#[path = "together_tests.rs"]
mod tests;
