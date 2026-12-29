//! Spelling and grammar, one check for every file that is written in:
//! markdown, Quarto, LaTeX, Typst and plain text in both their editors, a
//! Word document, a workbook's cells and a deck's slides and notes.
//!
//! The check is `file_core::check` (Harper for English, the system's
//! checker for the other languages). What is checked is a `Block`, a
//! paragraph or a cell, with whatever in it is code blanked out: a run in a
//! face whose letters are all one width where text has faces, and what
//! stands between code's marks where it has none. What a block was found to
//! hold is kept by its words (`Proof`), so a document costs what its new
//! paragraphs cost, and the same words in another tab cost nothing.
//!
//! A pane that draws its own words keeps a `Marks` for what of it is in
//! view and draws a wavy line under each (`line`): red for a spelling, blue
//! for the grammar. Nothing happens on hover, and the right click has the
//! corrections. A text file's two editors are `spelling.rs`'s.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::*;
use gpui_component::ActiveTheme as _;
use file_core::check::{self, Issue, Kind, AUTO};
use file_core::tongue;

use crate::i18n::{phrase, t};
use crate::menu::{Entry, MenuDo};
use crate::Settings;

/// How long the typing pauses before a text is checked, and how much longer
/// before the word at the caret is marked.
pub const CHECK_AFTER: Duration = Duration::from_millis(300);
pub const CHECK_WORD_AFTER: Duration = Duration::from_millis(1200);
/// How many blocks' answers are kept, a mark counting as one more, before the ones from longest ago go.
const KEPT: usize = 20_000;
/// How much English is read at a time: what was read is kept though the file is closed, or its text is another, before the rest is.
const AT_ONCE: usize = 16 * 1024;

type Found = Arc<Vec<Issue>>;

/// What the settings ask, the words the person has settled, and what every
/// block read was found to hold.
pub struct Proof {
    language: Option<&'static str>,
    learned: HashSet<String>,
    ignored: HashSet<String>,
    /// The marks let be where they stand alone, each by its place, its words and those round it.
    once: HashSet<u64>,
    known: Known,
    /// Counts what changes an answer, for what is made from them.
    rev: u64,
}

impl Global for Proof {}

/// What blocks were found to hold: the newest, and those before them, which go as the newest are as many as are kept.
#[derive(Default)]
struct Known {
    now: HashMap<u64, Found>,
    before: HashMap<u64, Found>,
    weight: usize,
}

impl Known {
    fn get(&self, key: u64) -> Option<&Found> {
        self.now.get(&key).or_else(|| self.before.get(&key))
    }

    /// Makes room for what is about to be read. Once a reading, so that a long text's own answers are all there at its end.
    fn turn(&mut self) {
        if self.weight > KEPT {
            self.before = std::mem::take(&mut self.now);
            self.weight = 0;
        }
    }

    fn put(&mut self, found: Vec<(u64, Found)>) {
        self.weight += found.iter().map(|(_, f)| 1 + f.len()).sum::<usize>();
        self.now.extend(found);
    }
}

/// The language of the settings, or none where nothing is checked.
fn asked(cfg: &Settings) -> Option<&'static str> {
    Some(check::choice(cfg.writing.as_ref()?))
}

/// The settings as they are now: at the start and at every change.
pub fn follow(cfg: &Settings, cx: &mut App) {
    let language = asked(cfg);
    if !cx.has_global::<Proof>() {
        cx.set_global(Proof { language, learned: check::learned(), ignored: check::ignored(), once: HashSet::new(), known: Known::default(), rev: 1 });
    } else if cx.global::<Proof>().language != language {
        let p = cx.global_mut::<Proof>();
        p.language = language;
        p.rev += 1;
    }
}

/// What the system is set to, asked once: an app is told of another only as it
/// starts.
pub(crate) fn here() -> &'static tongue::Here {
    static HERE: std::sync::OnceLock<tongue::Here> = std::sync::OnceLock::new();
    HERE.get_or_init(|| {
        let region = crate::sys::locale();
        let region = region.split(['_', '-', '@']).skip(1).find(|p| p.len() == 2).unwrap_or("").to_string();
        // For a probe, `en-AU,fr`: a Mac in another of its languages.
        let languages = crate::env("LANGUAGES").map_or_else(crate::sys::languages, |all| all.to_string_lossy().split(',').map(str::to_string).collect());
        tongue::Here { languages, region }
    })
}

/// Whether a language is to be told from the words.
pub fn is_auto(language: &str) -> bool {
    language == AUTO.0
}

/// The language some words are checked in where `own` is the one asked for: told
/// from them where that is Automatic. None for one there is no check of.
pub fn settled(own: &'static str, words: &str) -> Option<&'static str> {
    if is_auto(own) { tongue::tell_one(words, here(), crate::sys::tongue_of) } else { Some(own) }
}

/// The language of each run of a paragraph, by what it says it is in: what says
/// nothing is told from the whole paragraph, once.
pub(crate) struct Runs<'a> {
    words: &'a str,
    own: &'static str,
    told: Option<Option<&'static str>>,
}

impl<'a> Runs<'a> {
    pub(crate) fn new(words: &'a str, own: &'static str) -> Self {
        Runs { words, own, told: None }
    }

    pub(crate) fn of(&mut self, tag: Option<&str>) -> Option<&'static str> {
        let of = spoken(tag, self.own)?;
        if !is_auto(of) {
            return Some(of);
        }
        *self.told.get_or_insert_with(|| settled(of, self.words))
    }
}

/// A language's name by its tag, in the window's own.
pub(crate) fn name_of(tag: &str) -> SharedString {
    let named = check::choices().find(|(key, _)| *key == tag).or_else(|| TAGS.iter().copied().find(|(key, _)| key.eq_ignore_ascii_case(tag))).map(|(_, name)| t(name).into());
    named.or_else(|| crate::sys::tongue_name(tag).map(Into::into)).unwrap_or_else(|| tag.to_string().into())
}

/// The language writing is checked in, `check::AUTO` among them; none where it is
/// not checked.
pub fn language(cx: &App) -> Option<&'static str> {
    cx.try_global::<Proof>().and_then(|p| p.language)
}

/// The language a table's cells are marked in; none until the person asks for
/// the marks (`Kept::tables_checked`), whatever texts have. A check asked for
/// (F7) reads a table all the same.
pub fn language_of_tables() -> Option<&'static str> {
    let of = crate::kept().tables_checked?;
    // Marks asked for before there was Automatic were in a language nobody chose.
    Some(check::choice_before(&of))
}

/// The language to check in where the person asks for a check: the settings' own, and the text's where nothing is checked as it is written.
pub fn language_asked(cx: &App) -> &'static str {
    language(cx).unwrap_or(AUTO.0)
}

/// What an answer goes by: another count, and what was made is made again.
pub fn rev(cx: &App) -> u64 {
    cx.try_global::<Proof>().map_or(0, |p| p.rev)
}

/// What of the issues found in a text is to be marked: not code, nor what
/// the person has taught or ignored.
pub fn keep(text: &str, found: Vec<Issue>, cx: &App) -> Vec<Issue> {
    cx.try_global::<Proof>().map(|p| check::keep(text, found, &p.learned, &p.ignored)).unwrap_or_default()
}

/// Never marks a word again. What went wrong, when it could not be kept.
pub fn learn(word: &str, cx: &mut App) -> std::io::Result<()> {
    let kept = check::learn(word);
    let p = cx.global_mut::<Proof>();
    p.learned.insert(word.to_lowercase());
    p.rev += 1;
    // Every text in every window has its marks anew at its next draw.
    cx.refresh_windows();
    kept
}

/// Leaves marked words alone. A spelling until the app is quit, as the
/// system's own Ignore Spelling does; Learn Spelling is the one that keeps
/// it. A grammar mark has no other way out, so it is kept: those words are
/// not marked by that rule again.
pub fn ignore(kind: Kind, rule: &str, words: &str, cx: &mut App) -> std::io::Result<()> {
    let kept = if kind == Kind::Grammar { check::ignore(rule, words) } else { Ok(()) };
    let p = cx.global_mut::<Proof>();
    match kind {
        Kind::Spelling => p.learned.insert(words.to_lowercase()),
        Kind::Grammar => p.ignored.insert(check::ignore_key(rule, words)),
    };
    p.rev += 1;
    cx.refresh_windows();
    kept
}

/// A place a mark can be let be in, by what stays the same as its document is written in. A paragraph of a long text is known by its words alone: its number is another as soon as one is written before it.
pub trait Stays {
    fn stays(&self) -> u64;
}

pub fn stays_of(what: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    what.hash(&mut h);
    h.finish()
}

/// A line of a field.
impl Stays for usize {
    fn stays(&self) -> u64 {
        0
    }
}

/// One mark by its place, its words, and a few letters to each side of them: what is written elsewhere in its paragraph leaves it the one it was.
fn once_of(place: u64, text: &str, i: &Issue) -> u64 {
    const BESIDE: usize = 24;
    let before: String = text.get(..i.range.start).unwrap_or_default().chars().rev().take(BESIDE).collect();
    let after: String = text.get(i.range.end..).unwrap_or_default().chars().take(BESIDE).collect();
    stays_of((place, before, text.get(i.range.clone()), after, &i.rule))
}

/// This one mark is let be, till the app is quit; the same words elsewhere are still marked.
pub fn ignore_once(place: u64, text: &str, issue: &Issue, cx: &mut App) {
    let p = cx.global_mut::<Proof>();
    p.once.insert(once_of(place, text, issue));
    p.rev += 1;
}

/// Whether a mark was let be where it stands.
pub fn is_let_be(place: u64, text: &str, issue: &Issue, cx: &App) -> bool {
    cx.try_global::<Proof>().is_some_and(|p| !p.once.is_empty() && p.once.contains(&once_of(place, text, issue)))
}

/// The marks of a block as they stand now, less those that are settled; none where it has not been read.
pub fn marked_in(place: u64, b: &Block, cx: &App) -> Option<Vec<Marked>> {
    let found = known(b.key(), cx)?;
    let mut kept: Vec<Issue> = keep(&b.mask, found.to_vec(), cx).into_iter().filter(|i| shows(i) && !is_let_be(place, &b.text, i, cx)).collect();
    kept.sort_by_key(|i| i.range.start);
    Some(kept.into_iter().filter_map(|i| Some(Marked { words: b.text.get(i.range.clone())?.to_string(), issue: i, language: b.language })).collect())
}

/// A paragraph or a cell to be checked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    pub text: String,
    /// The text with all that is not prose blanked, byte for byte.
    mask: String,
    pub language: &'static str,
    /// Whether it has sentences, and whether it begins with one's start: a
    /// document's paragraph may go on from a formula, and a list's item or a
    /// cell begins as it likes.
    pub sentences: bool,
    pub head: bool,
}

impl Block {
    /// Words of a document of Office's, all of them prose so far.
    pub fn of(text: impl Into<String>, language: &'static str) -> Self {
        let text = text.into();
        Block { mask: text.clone(), text, language, sentences: true, head: false }
    }

    pub fn masked(text: String, mask: String, language: &'static str, sentences: bool) -> Self {
        Block { text, mask, language, sentences, head: true }
    }

    /// What stands there is no prose.
    pub fn blank(&mut self, range: Range<usize>) {
        blank(&mut self.mask, range);
    }

    /// The text with what is no prose blanked.
    pub fn mask(&self) -> &str {
        &self.mask
    }

    pub fn is_blank(&self) -> bool {
        !self.mask.chars().any(char::is_alphabetic)
    }

    pub fn key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }

    #[cfg(test)]
    pub fn read_now(&self) -> Vec<Issue> {
        self.read(Vec::new())
    }

    /// What is wrong with it, by Harper where it is English, and `more`,
    /// what the system's checker found in the mask.
    fn read(&self, more: Vec<Issue>) -> Vec<Issue> {
        let mut found = if check::is_english(self.language) { check::english(&self.mask, self.language == "en-GB") } else { more };
        if self.sentences {
            // Read as written: a sentence after code does not start where
            // the code was blanked.
            let first = self.text.len() - self.text.trim_start().len();
            found.extend(check::capitals(&self.text).into_iter().filter(|i| self.head || i.range.start != first));
        }
        // A rule that read across something blanked read words that are not
        // there: "and `x` and" is no repeated word.
        let same = |r: &Range<usize>| self.text.as_bytes().get(r.clone()) == self.mask.as_bytes().get(r.clone());
        found.retain(|i| same(&i.range));
        found
    }
}

/// `range` of a text made spaces, byte for byte, its lines left as they are.
pub fn blank(text: &mut String, range: Range<usize>) {
    let Some(was) = text.get(range.clone()) else { return };
    let with: String = was.chars().flat_map(|c| std::iter::repeat_n(if c == '\n' { '\n' } else { ' ' }, c.len_utf8())).collect();
    text.replace_range(range, &with);
}

/// The languages a document's own words can be said to be in, each by one short
/// name wherever it is named: in the foot, in the tools' lists and in the
/// settings. A country is its letters.
pub const TAGS: [(&str, &str); 14] = [
    ("en-US", phrase("English (US)")),
    ("en-GB", phrase("English (UK)")),
    ("en-AU", phrase("English (AU)")),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("fr-FR", phrase("French")),
    ("de-DE", phrase("German")),
    ("es-ES", phrase("Spanish")),
    ("it-IT", "Italiano"),
    ("pt-BR", "Português (BR)"),
    ("nl-NL", "Nederlands"),
    ("ru-RU", "Русский"),
];

/// The language a run says it is in, as the check has it: the settings' own
/// where it says nothing, or is of East Asia, whose Latin words are the
/// writer's other language, which `own` may leave to be told (`AUTO`). None for
/// one there is no check of.
pub fn spoken(tag: Option<&str>, own: &'static str) -> Option<&'static str> {
    let Some(tag) = tag.map(str::trim).filter(|t| !t.is_empty()) else { return Some(own) };
    let base = |t: &str| t.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    let of = base(tag);
    if matches!(of.as_str(), "zh" | "ja" | "ko") || of == base(own) {
        return Some(own);
    }
    if of == "en" {
        let us = ["en", "en-us", "en-ca", "en-ph"].iter().any(|t| tag.eq_ignore_ascii_case(t));
        return Some(if us { "en-US" } else { "en-GB" });
    }
    check::LANGUAGES.iter().map(|(key, _)| *key).find(|key| base(key) == of)
}

/// What is known of a block; none where it has not been read.
pub fn known(key: u64, cx: &App) -> Option<Found> {
    cx.try_global::<Proof>().and_then(|p| p.known.get(key).cloned())
}

/// Reads blocks and keeps what they hold: English off the main thread,
/// another language by the system's checker, all its blocks in one asking.
/// Let go of, it stops at the few it is at.
pub async fn read(blocks: Vec<Block>, cx: &mut AsyncApp) {
    let (english, other): (Vec<Block>, Vec<Block>) = blocks.into_iter().partition(|b| check::is_english(b.language));
    cx.update(|cx| {
        if cx.has_global::<Proof>() {
            cx.global_mut::<Proof>().known.turn();
        }
    });
    let mut english = english.into_iter().peekable();
    while english.peek().is_some() {
        let (mut some, mut long) = (Vec::new(), 0);
        while let Some(b) = english.next_if(|_| long < AT_ONCE) {
            long += b.mask.len();
            some.push(b);
        }
        let found = cx.background_spawn(async move { some.into_iter().map(|b| (b.key(), Arc::new(b.read(Vec::new())))).collect() }).await;
        cx.update(|cx| keep_known(found, cx));
    }
    let mut found: Vec<(u64, Found)> = Vec::new();
    let mut by_language: HashMap<&'static str, Vec<Block>> = HashMap::new();
    for b in other {
        by_language.entry(b.language).or_default().push(b);
    }
    for (language, blocks) in by_language {
        let (mut joined, mut starts) = (String::new(), Vec::new());
        for b in &blocks {
            starts.push(joined.len());
            joined.push_str(&b.mask);
            joined.push_str("\n\n");
        }
        let all = crate::sys::spelling(&joined, language).await;
        for (b, from) in blocks.iter().zip(starts) {
            let own = all.iter().filter(|i| i.range.start >= from && i.range.end <= from + b.mask.len()).map(|i| Issue { range: i.range.start - from..i.range.end - from, ..i.clone() }).collect();
            found.push((b.key(), Arc::new(b.read(own))));
        }
    }
    cx.update(|cx| {
        keep_known(found, cx);
        if cx.has_global::<Proof>() {
            cx.global_mut::<Proof>().rev += 1;
        }
    });
}

fn keep_known(found: Vec<(u64, Found)>, cx: &mut App) {
    if cx.has_global::<Proof>() {
        cx.global_mut::<Proof>().known.put(found);
    }
}

// -- a pane that draws its own words -----------------------------------------------

struct Held {
    text: String,
    language: &'static str,
    issues: Vec<Issue>,
}

/// The marks of what a pane has in view, each block by its place there.
pub struct Marks<K> {
    held: HashMap<K, Held>,
    /// The blocks being read, as one count of them all.
    asked: Option<u64>,
    /// When a block's words last changed where they stood.
    typed: Option<Instant>,
}

impl<K> Default for Marks<K> {
    fn default() -> Self {
        Marks { held: HashMap::new(), asked: None, typed: None }
    }
}

impl<K: Eq + Hash + Clone + Stays + 'static> Marks<K> {
    /// The blocks in view now. What is known of each is marked, one that
    /// changed keeps the marks that went with its words, and what is not
    /// known is read once the typing has paused, and the pane drawn again.
    /// Call it when the text, the view or `rev` is another.
    pub fn look<T: 'static>(&mut self, blocks: Vec<(K, Block)>, own: fn(&mut T) -> &mut Self, cx: &mut Context<T>) {
        let mut was = std::mem::take(&mut self.held);
        let mut fresh: HashMap<u64, Block> = HashMap::new();
        let mut typed = false;
        for (at, b) in blocks {
            let old = was.remove(&at);
            typed |= old.as_ref().is_some_and(|o| o.text != b.text);
            let key = b.key();
            let issues = match known(key, cx) {
                Some(found) => {
                    let place = at.stays();
                    let mut kept = keep(&b.mask, found.to_vec(), cx);
                    kept.retain(|i| !is_let_be(place, &b.text, i, cx));
                    kept
                }
                None => old.map(|o| check::carry(&o.text, &b.text, &o.issues)).unwrap_or_default(),
            };
            self.held.insert(at, Held { text: b.text.clone(), language: b.language, issues });
            if known(key, cx).is_none() && !b.is_blank() {
                fresh.insert(key, b);
            }
        }
        if typed {
            self.typed = Some(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CHECK_AFTER + CHECK_WORD_AFTER + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        if fresh.is_empty() {
            self.asked = None;
            return;
        }
        let want = fresh.keys().fold(0u64, |all, key| all ^ key);
        if self.asked == Some(want) {
            return;
        }
        self.asked = Some(want);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_AFTER).await;
            if !this.update(cx, |this, _| own(this).asked == Some(want)).unwrap_or(false) {
                return;
            }
            read(fresh.into_values().collect(), cx).await;
            let _ = this.update(cx, |this, cx| {
                let marks = own(this);
                if marks.asked == Some(want) {
                    marks.asked = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What to draw in a block, the caret at `caret` of it if anywhere: a
    /// word being typed is not marked as it is typed, and a grammar mark
    /// with nothing to offer would be one with no way out.
    pub fn drawn(&self, at: &K, caret: Option<usize>) -> impl Iterator<Item = &Issue> {
        let quiet = caret.filter(|_| self.typed.is_some_and(|t| t.elapsed() < CHECK_AFTER + CHECK_WORD_AFTER));
        self.held.get(at).into_iter().flat_map(|h| &h.issues).filter(move |i| shows(i) && (i.kind == Kind::Grammar || quiet != Some(i.range.end)))
    }

    /// The words a block was read as.
    pub fn text(&self, at: &K) -> Option<&str> {
        self.held.get(at).map(|h| h.text.as_str())
    }

    /// Every mark of a block.
    pub fn all(&self, at: &K) -> Vec<Marked> {
        let of = |h: &Held| h.issues.iter().filter(|i| shows(i)).filter_map(|i| Some(Marked { words: h.text.get(i.range.clone())?.to_string(), issue: i.clone(), language: h.language })).collect();
        self.held.get(at).map(of).unwrap_or_default()
    }

    /// The mark a place of a block is in, for its menu.
    pub fn at(&self, at: &K, byte: usize) -> Option<Marked> {
        let h = self.held.get(at)?;
        let issue = h.issues.iter().find(|i| shows(i) && i.range.start <= byte && byte <= i.range.end)?;
        Some(Marked { words: h.text.get(issue.range.clone())?.to_string(), issue: issue.clone(), language: h.language })
    }

    /// The mark at a byte of the first block whose place is as asked.
    pub fn at_any(&self, byte: usize, is: impl Fn(&K) -> bool) -> Option<(K, Marked)> {
        self.held.keys().filter(|k| is(k)).find_map(|k| Some((k.clone(), self.at(k, byte)?)))
    }

    pub fn is_empty(&self) -> bool {
        self.held.values().all(|h| h.issues.is_empty())
    }
}

pub fn shows(i: &Issue) -> bool {
    i.kind == Kind::Spelling || !i.fixes.is_empty()
}

/// A mark that was right clicked, and the words it is under.
#[derive(Clone, Debug)]
pub struct Marked {
    pub issue: Issue,
    pub words: String,
    pub language: &'static str,
}

/// One of its menu's choices.
pub enum Chosen {
    Fix(String),
    Done(std::io::Result<()>),
}

impl Marked {
    /// What could stand there instead. A word the system's checker marked is
    /// asked about now, as its menu opens.
    pub fn fixes(&self) -> Vec<String> {
        let ask = self.issue.kind == Kind::Spelling && self.issue.fixes.is_empty() && self.issue.rule.is_empty();
        let mut fixes = if ask { crate::sys::spelling_fixes(&self.words, self.language) } else { self.issue.fixes.clone() };
        fixes.truncate(5);
        fixes
    }

    /// Its menu: the corrections, Learn Spelling for a spelling, and Ignore.
    pub fn items(&self) -> Vec<(&'static str, MenuDo)> {
        let fixes = self.fixes();
        let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
        if fixes.is_empty() {
            items.push(("", MenuDo::Note(t("No spelling found").to_string())));
        }
        items.extend(fixes.into_iter().map(|with| ("", MenuDo::Fix(self.issue.range.clone(), with))));
        items.push(("", MenuDo::Rule));
        if self.issue.kind == Kind::Spelling {
            items.push((phrase("Learn Spelling"), MenuDo::Learn(self.words.clone())));
        }
        items.push((phrase("Ignore"), MenuDo::Ignore(self.issue.kind, self.issue.rule.clone(), self.words.clone())));
        items
    }

    /// The same as the rows of a pane's own menu, `chosen`'s to answer.
    pub fn entries(&self) -> Vec<Entry> {
        let fixes = self.fixes();
        let mut rows: Vec<Entry> = if fixes.is_empty() { vec![Entry::Note(t("No spelling found").into())] } else { Vec::new() };
        rows.extend(fixes.into_iter().map(|with| Entry::choice(format!("proof-fix:{with}"), "icons/check.svg", said(&with))));
        rows.push(Entry::Rule);
        if self.issue.kind == Kind::Spelling {
            rows.push(Entry::choice("proof-learn", "icons/plus.svg", t("Learn Spelling")));
        }
        rows.push(Entry::choice("proof-ignore", "icons/eye-off.svg", t("Ignore")));
        rows
    }

    /// A row of its menu chosen; none where the row is another's.
    pub fn chosen(&self, id: &str, cx: &mut App) -> Option<Chosen> {
        match id.strip_prefix("proof-")? {
            "learn" => Some(Chosen::Done(learn(&self.words, cx))),
            "ignore" => Some(Chosen::Done(ignore(self.issue.kind, &self.issue.rule, &self.words, cx))),
            fix => fix.strip_prefix("fix:").map(|with| Chosen::Fix(with.to_string())),
        }
    }
}

/// A correction as its row says it.
pub fn said(with: &str) -> String {
    if with.trim().is_empty() { t("Delete").to_string() } else { with.trim().to_string() }
}

/// What went wrong keeping a word, as it is said.
pub fn unkept(e: std::io::Error) -> String {
    crate::i18n::tf("That could not be kept: {e}", &[("e", &e)])
}

pub fn ink(kind: Kind, cx: &App) -> Hsla {
    if kind == Kind::Spelling { cx.theme().danger } else { cx.theme().info }
}

/// The wavy line of a mark, as the editors draw theirs: from `from`, so
/// wide, its height three times its thickness.
pub fn line(from: Point<Pixels>, wide: Pixels, ink: Hsla, window: &mut Window) {
    window.paint_underline(from, wide, &UnderlineStyle { thickness: px(1.), color: Some(ink), wavy: true });
}

/// The same line from one point to another, for words that may be turned.
pub fn wave(a: Point<Pixels>, b: Point<Pixels>, ink: Hsla, window: &mut Window) {
    if (a.y - b.y).abs() < px(0.5) && b.x > a.x {
        return line(a, b.x - a.x, ink, window);
    }
    let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
    let long = dx.hypot(dy).max(0.01);
    let (ux, uy) = (dx / long, dy / long);
    let mut p = PathBuilder::stroke(px(1.));
    for n in 0..=long as usize {
        let (s, h) = (n as f32, 1.5 + (n as f32 * std::f32::consts::PI / 3.).sin());
        let at = point(a.x + px(ux * s - uy * h), a.y + px(uy * s + ux * h));
        if n == 0 { p.move_to(at) } else { p.line_to(at) }
    }
    if let Ok(p) = p.build() {
        window.paint_path(p, ink);
    }
}

/// The marks of a field that is written in, as a cell's and a slide's notes
/// are: the lines of its text are its blocks.
#[derive(Default)]
pub struct Fielded {
    pub marks: Marks<usize>,
    of: Option<(String, u64, u64)>,
    set: Vec<Issue>,
    /// How the words themselves look where they have several looks, under the marks, and whether that is new.
    looks: Vec<gpui_component::input::TextDecoration>,
    fresh: bool,
}

impl Fielded {
    /// Where a line of the text begins, and the line.
    fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
        text.split('\n').scan(0, |at, line| {
            let from = *at;
            *at += line.len() + 1;
            Some((from, line))
        })
    }

    /// The looks the field's words have of their own, for the next `sync`.
    pub fn dress(&mut self, looks: Vec<gpui_component::input::TextDecoration>) {
        self.fresh |= looks != self.looks;
        self.looks = looks;
    }

    /// The field's text looked at and its marks put under it. `block` makes a
    /// line its block, or nothing where it is not checked, and `how` is
    /// another count when it would make others. Run at every draw.
    pub fn sync<T: 'static>(&mut self, field: &Entity<gpui_component::input::TextareaState>, how: u64, block: impl Fn(usize, &str) -> Option<Block>, own: fn(&mut T) -> &mut Marks<usize>, cx: &mut Context<T>) {
        let (text, caret) = {
            let s = field.read(cx);
            (s.value().to_string(), s.cursor())
        };
        let of = (text, rev(cx), how);
        if self.of.as_ref() != Some(&of) {
            let blocks = Self::lines(&of.0).filter_map(|(at, line)| Some((at, block(at, line)?))).collect();
            self.marks.look(blocks, own, cx);
            self.of = Some(of);
        }
        let text = self.of.as_ref().map(|o| o.0.as_str()).unwrap_or_default();
        let mut set: Vec<Issue> = Vec::new();
        for (at, line) in Self::lines(text) {
            let here = (at..=at + line.len()).contains(&caret).then(|| caret - at);
            set.extend(self.marks.drawn(&at, here).map(|i| Issue { range: i.range.start + at..i.range.end + at, ..i.clone() }));
        }
        if set == self.set && !std::mem::take(&mut self.fresh) {
            return;
        }
        let marks = self.looks.iter().cloned().chain(set.iter().map(|i| decoration(i, cx))).collect();
        self.set = set;
        field.update(cx, |s, cx| s.set_marks(marks, cx));
    }

    /// The marks that show, for what paints the words itself.
    pub fn shown(&self) -> &[Issue] {
        &self.set
    }

    /// The mark under a point of the window, its range the field's.
    pub fn at(&self, field: &Entity<gpui_component::input::TextareaState>, p: Point<Pixels>, cx: &App) -> Option<Marked> {
        self.at_byte(field, field.read(cx).offset_at(p), cx)
    }

    /// The same at a place of its text, for words that are painted by something else.
    pub fn at_byte(&self, field: &Entity<gpui_component::input::TextareaState>, byte: usize, cx: &App) -> Option<Marked> {
        let text = self.of.as_ref().map(|o| o.0.as_str()).filter(|t| *t == field.read(cx).value().as_ref())?;
        let (from, _) = Self::lines(text).take_while(|(at, _)| *at <= byte).last()?;
        let mut marked = self.marks.at(&from, byte - from)?;
        marked.issue.range = marked.issue.range.start + from..marked.issue.range.end + from;
        Some(marked)
    }
}

/// The menu every field has (`shell/fields.rs`), for a field that hears its
/// own right clicks and finds no mark there.
pub fn field_menu(field: &Entity<gpui_component::input::TextareaState>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let (can, focus) = (field.read(cx).context_menu_capabilities(), field.read(cx).focus_handle(cx));
    if let Some(menu) = cx.try_global::<gpui_component::input::FieldMenu>().map(|m| m.0.clone()) {
        menu(can, focus, at, window, cx);
    }
}

/// A mark as the toolkit's fields and editors take it.
pub fn decoration(i: &Issue, cx: &App) -> gpui_component::input::TextDecoration {
    gpui_component::input::TextDecoration::new(i.range.clone(), HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(ink(i.kind, cx)), wavy: true }), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    fn marked(b: &Block) -> Vec<&str> {
        check::keep(&b.mask, b.read(Vec::new()), &HashSet::new(), &HashSet::new()).iter().filter(|i| shows(i)).map(|i| &b.text[i.range.clone()]).collect()
    }

    #[test]
    fn what_is_known_has_a_bound_and_a_long_texts_answers_are_all_there() {
        let mark = Issue { range: 0..1, kind: Kind::Spelling, message: String::new(), fixes: Vec::new(), rule: String::new() };
        let of = |marks: usize| Arc::new(vec![mark.clone(); marks]);
        let mut k = Known::default();
        for text in 0..20u64 {
            k.turn();
            // Read a few at a time, and heavier than what is kept.
            for some in 0..30 {
                k.put(vec![(text * 100 + some, of(KEPT / 20))]);
            }
            assert!((0..30).all(|some| k.get(text * 100 + some).is_some()));
            assert!(k.now.len() + k.before.len() <= 60);
        }
        assert!(k.get(0).is_none());
    }

    #[test]
    fn what_is_blanked_is_not_marked_and_the_rest_is() {
        let mut b = Block::of("We loaded skipy and then fitted a modle.", "en-US");
        assert_eq!(marked(&b), ["skipy", "modle"]);
        b.blank(10..15);
        assert_eq!(marked(&b), ["modle"]);
        // Two words with code between them are not one after another.
        let mut b = Block::of("Use the xyz the table shows.", "en-US");
        b.blank(8..11);
        assert!(marked(&b).is_empty());
        // The bytes stay, whatever the letters.
        let mut mask = "一x二".to_string();
        blank(&mut mask, 0..3);
        assert_eq!(mask, "   x二");
    }

    #[test]
    fn a_paragraph_may_go_on_from_a_formula() {
        assert!(marked(&Block::of("where x is the price of a good.", "en-US")).is_empty());
        assert_eq!(marked(&Block::of("It works. the rest follows.", "en-US")), ["the"]);
    }

    #[test]
    fn a_run_is_read_in_its_own_language() {
        assert_eq!(spoken(None, "en-US"), Some("en-US"));
        assert_eq!(spoken(Some("en-GB"), "en-US"), Some("en-US"));
        assert_eq!(spoken(Some("en-AU"), "fr"), Some("en-GB"));
        assert_eq!(spoken(Some("fr-FR"), "en-US"), Some("fr"));
        assert_eq!(spoken(Some("zh-CN"), "en-US"), Some("en-US"));
        assert_eq!(spoken(Some("pl-PL"), "en-US"), None);
        // Told from the words, one that says what it is in is let say it.
        assert_eq!((spoken(Some("en-GB"), "auto"), spoken(None, "auto"), spoken(Some("zh-CN"), "auto")), (Some("en-GB"), Some("auto"), Some("auto")));
        let french = "Il était tard et la pluie ne cessait pas, alors nous sommes restés dans la maison.";
        let mut runs = Runs::new(french, "auto");
        assert_eq!((runs.of(None), runs.of(Some("de-DE"))), (Some("fr"), Some("de")));
    }

    /// The system's own telling, in what a person has: a text in two languages, one
    /// of a language there is no check of, and a Chinese one with English in it.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_tells_a_language() {
        let here = tongue::Here { languages: vec!["en-US".into()], region: "US".into() };
        let of = |all: &[&str]| {
            let (told, each) = tongue::tell(all, &here, crate::sys::tongue_of);
            (told.tag, each)
        };
        let french = "Il était tard et la pluie ne cessait pas, alors nous sommes restés dans la maison.";
        let english = "The guide said that the harbour would be closed until the morning came.";
        assert_eq!(of(&["Le voyage", french, english]), ("fr".into(), vec![Some("fr"), Some("fr"), Some("en-GB")]));
        assert_eq!(of(&["Era tardi e la pioggia non smetteva, così siamo rimasti in casa a leggere il giornale."]), ("it".into(), vec![None]));
        assert_eq!(of(&["昨天晚上下了很大的雨，我们没有出门。这个 model 的 output 不对。"]), ("zh-Hans".into(), vec![Some("en-US")]));
    }
}
