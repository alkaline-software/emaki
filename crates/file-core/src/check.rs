//! Writing in the composer: what is misspelled or ungrammatical, and the
//! capital a sentence starts with.
//!
//! English is Harper's (`harper-core`), which runs here and sends nothing
//! anywhere. The other languages have their spelling checked by the
//! system, which is the window's to ask (`sys::spelling`); this file says
//! which words of a message are prose at all, so both leave code, paths
//! and commands alone.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use harper_core::linting::{LintGroup, LintKind, Suggestion};
use harper_core::parsers::PlainEnglish;
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};

/// The languages on offer: the key kept in the settings, and its name.
pub const LANGUAGES: &[(&str, &str)] = &[("en-US", "English (US)"), ("en-GB", "English (UK)"), ("es", "Spanish"), ("fr", "French"), ("de", "German")];

/// The language told from the text itself (`tongue.rs`): the first of a product's
/// choices, and what one that chose none has.
pub const AUTO: (&str, &str) = ("auto", "Automatic");

/// What a product offers to check writing in, `AUTO` first.
pub fn choices() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once(AUTO).chain(LANGUAGES.iter().copied())
}

/// The key of a choice as it is stored; one that is no longer known is `AUTO`.
pub fn choice(stored: &str) -> &'static str {
    choices().map(|(key, _)| key).find(|key| *key == stored).unwrap_or(AUTO.0)
}

/// The same from settings written before there was `AUTO`: American English stood
/// in them with nobody having chosen it, and any other was chosen.
pub fn choice_before(stored: &str) -> &'static str {
    if stored == "en-US" { AUTO.0 } else { choice(stored) }
}

pub fn is_english(language: &str) -> bool {
    language.starts_with("en")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Spelling,
    Grammar,
}

/// One thing marked: where (bytes of the text), what it is, what is
/// wrong in a sentence, and what could stand there instead.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub range: Range<usize>,
    pub kind: Kind,
    pub message: String,
    pub fixes: Vec<String>,
    /// Harper's name for the rule that marked it; empty for the
    /// system's spelling.
    pub rule: String,
}

/// A character of Chinese, Japanese or Korean, or of their punctuation:
/// written with no space between it and a Latin word beside it
/// ("model的事情"), so it ends that word as a space does.
pub(crate) fn is_block(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x303F | 0x3040..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Whether words are a sentence of such a script, with Latin words in it
/// or none, and not a Latin sentence with a name in it ("I met 张伟
/// yesterday"): as many of its characters as there are Latin words.
fn in_block_script(words: &str) -> bool {
    let block = words.chars().filter(|c| is_block(*c) && c.is_alphabetic()).count();
    let latin = words.split(|c: char| is_block(c) || !(c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '_'))).filter(|w| !w.is_empty()).count();
    block > 0 && block >= latin
}

/// The sentence the byte at `at` is in: from the end of the one before to
/// its own, or to the line's.
fn sentence_at(text: &str, at: usize) -> &str {
    let ends = |c: char| matches!(c, '\n' | '.' | '!' | '?' | '。' | '！' | '？');
    let start = text[..at].rfind(ends).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let end = text[at..].find(ends).map_or(text.len(), |i| at + i);
    &text[start..end]
}

/// `text` with every character of such a script a space: the Latin words
/// of it, each a word by itself and each where it was. A checker of Latin
/// words reads the two run together as one word it does not know. `wide`
/// gives how many spaces stand for a character, so the checker's count of
/// the text stays the text's.
pub fn latin_of(text: &str, wide: impl Fn(char) -> usize) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_block(c) { out.extend(std::iter::repeat_n(' ', wide(c))) } else { out.push(c) }
    }
    out
}

struct English {
    dictionary: Arc<FstDictionary>,
    /// Each made the first time its spelling is asked for.
    american: Option<LintGroup>,
    british: Option<LintGroup>,
}

/// Harper's rules that are left off: the ones that guess. A mark says
/// "this is wrong", so a rule earns one only when what it marks is wrong
/// however the sentence is read. These are not: they guess which part of
/// speech a word is ("the effect triggers" read as a verb wanted), find
/// a word missing that the sentence does without, or prefer one accepted
/// way of writing over another (a comma, a dash, a title's capitals).
/// With them, `settled` drops what only joins or splits words.
const GUESSES: &[&str] = &[
    "NounVerbConfusion", "VerbToAdjective", "NeedToNoun", "ForNoun", "NominalWants", "ComplainAsNoun", "ThieveNoun", "LayoutVerb", "ShutdownVerb", "ThreatenVerb", "PartsOfSpeech",
    "MissingDeterminer", "DefiniteArticle", "MassNouns", "MissingPreposition", "MissingTo", "SomeWithoutArticle",
    "OxfordComma", "NoOxfordComma", "CommaFixes", "Dashes", "Spaces", "EllipsisLength", "UseEllipsisCharacter", "NoFrenchSpaces", "QuoteSpacing", "UnclosedQuotes", "UseTitleCase", "NumericRangeEnDash", "CurrencyPlacement",
    "Hedging", "FillerWords", "DiscourseMarkers", "BoringWords", "LongSentences", "SpelledNumbers", "AvoidContractions", "AvoidCurses",
];

fn curated(dictionary: &Arc<FstDictionary>, dialect: Dialect) -> LintGroup {
    let mut group = LintGroup::new_curated(dictionary.clone(), dialect);
    for rule in GUESSES {
        group.config.set_rule_enabled(rule, false);
    }
    group
}

fn english_checker() -> &'static Mutex<English> {
    static CHECKER: OnceLock<Mutex<English>> = OnceLock::new();
    CHECKER.get_or_init(|| {
        let dictionary = FstDictionary::curated();
        Mutex::new(English { dictionary, american: None, british: None })
    })
}

/// How many words of a text only American English writes so, and how many only
/// British: color and center, colour and centre. What both have (organize, which
/// many in Britain write too) says nothing, and nor does a name.
pub fn sides_of_english(text: &str) -> (u32, u32) {
    use harper_core::spell::Dictionary as _;
    use harper_core::DialectFlags;
    static WORDS: OnceLock<Arc<FstDictionary>> = OnceLock::new();
    let words = WORDS.get_or_init(FstDictionary::curated);
    let (mut american, mut british) = (0, 0);
    let mut letters: Vec<char> = Vec::with_capacity(32);
    for word in text.split(|c: char| !c.is_alphabetic()) {
        if word.len() < 4 || word.len() > 30 || !word.bytes().all(|b| b.is_ascii_lowercase()) {
            continue;
        }
        letters.clear();
        letters.extend(word.chars());
        let Some(of) = words.get_word_metadata(&letters).map(|m| m.dialects) else { continue };
        match (of.contains(DialectFlags::AMERICAN), of.contains(DialectFlags::BRITISH)) {
            (true, false) => american += 1,
            (false, true) => british += 1,
            _ => {}
        }
    }
    (american, british)
}

/// Whether a correction only joins or splits the words it replaces:
/// "file system" to "filesystem", "setup" to "set up". Both are written,
/// so it is a preference and no mistake; a word that is wrong joined
/// ("alot") is a misspelling, and marked as one.
fn only_joins(was: &str, fix: &str) -> bool {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace() && *c != '-').flat_map(char::to_lowercase).collect::<String>();
    was != fix && bare(was) == bare(fix)
}

/// What Harper marks in an English message. Advice on style is left out:
/// a prompt is not an essay. Building the checker takes a moment the
/// first time, so call this off the main thread.
pub fn english(text: &str, british: bool) -> Vec<Issue> {
    // Harper reads the model it knows a noun's phrase by once for every thread
    // it is asked on, and keeps it: 5 MB, and a tenth of a second of work. The
    // window's background work goes from thread to thread, so one asks for all.
    type Ask = (String, bool, std::sync::mpsc::Sender<Vec<Issue>>);
    static ASK: OnceLock<Option<std::sync::mpsc::Sender<Ask>>> = OnceLock::new();
    let ask = ASK.get_or_init(|| {
        let (ask, asked) = std::sync::mpsc::channel::<Ask>();
        let thread = std::thread::Builder::new().name("english".into()).spawn(move || {
            for (text, british, tell) in asked {
                let _ = tell.send(marked(&text, british));
            }
        });
        thread.is_ok().then_some(ask)
    });
    let (tell, told) = std::sync::mpsc::channel();
    match ask.as_ref().map(|ask| ask.send((text.to_string(), british, tell))) {
        Some(Ok(())) => told.recv().unwrap_or_default(),
        _ => marked(text, british),
    }
}

/// How long a text is read in one piece, about, and at the most.
const PIECE: usize = 1024;
const PIECE_MOST: usize = 4096;

/// A long text in pieces to be read one by one, each with whether it ends a
/// sentence. Harper looks for an address from every word to the end of what it
/// is given, so 770 KB with no empty line in it, a log or a list, took a core
/// for minutes. A piece ends with a line, a sentence's last where one is near;
/// which line is by what it says and not by how far it is from the top, so a
/// word written changes the piece it is in and the ones after are as they were.
pub fn pieces(text: &str) -> Vec<(Range<usize>, bool)> {
    use std::hash::{Hash, Hasher};
    let ends = |s: &str| s.trim_end().trim_end_matches(['"', '\'', ')', ']', '”', '’', '»']).ends_with(['.', '!', '?', '。', '！', '？']);
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    let (mut from, mut at) = (0, 0);
    for line in text.split_inclusive('\n') {
        // One line that is longer than a piece is parted at its sentences, or its words.
        while line.len() > 2 * PIECE_MOST && at + line.len() - from > 2 * PIECE_MOST {
            let to = (from + PIECE_MOST..text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
            let had = &text[from..to];
            let cut = had.rmatch_indices([' ', '\t']).map(|(i, _)| i + 1);
            let (cut, whole) = cut.clone().take_while(|i| *i > PIECE).find(|i| ends(&had[..*i])).map(|i| (i, true)).or(cut.clone().next().map(|i| (i, false))).unwrap_or((had.len(), false));
            out.push((from..from + cut, whole));
            from += cut;
            if at + line.len() - from <= 2 * PIECE_MOST {
                break;
            }
        }
        at += line.len();
        let whole = ends(line);
        if at - from >= if whole { PIECE } else { PIECE_MOST } {
            let mut h = std::hash::DefaultHasher::new();
            line.hash(&mut h);
            if h.finish() % 4 == 0 || at - from >= 2 * PIECE_MOST {
                out.push((from..at, whole));
                from = at;
            }
        }
    }
    if from < text.len() || out.is_empty() {
        out.push((from..text.len(), true));
    }
    out
}

/// `english`, on the thread it is asked on.
fn marked(text: &str, british: bool) -> Vec<Issue> {
    if text.len() <= 2 * PIECE_MOST {
        return marked_piece(text, british);
    }
    let mut out = Vec::new();
    let mut goes_on = false;
    for (r, whole) in pieces(text) {
        let piece = &text[r.clone()];
        let first = piece.len() - piece.trim_start().len();
        let last = piece.trim_end().len();
        // What a rule says of a sentence that was parted is not of the sentence.
        out.extend(marked_piece(piece, british).into_iter().filter(|i| i.kind == Kind::Spelling || !(goes_on && i.range.start <= first || !whole && i.range.end >= last)).map(|i| Issue { range: i.range.start + r.start..i.range.end + r.start, ..i }));
        goes_on = !whole;
    }
    out
}

fn marked_piece(text: &str, british: bool) -> Vec<Issue> {
    let mut checker = crate::held(english_checker());
    // Harper is another's, and this runs in a task of gpui's, where a
    // panic aborts the app: a text it panics on is marked nowhere.
    let Ok(by_rule) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let English { dictionary, american, british: of_britain } = &mut *checker;
        let document = Document::new(&latin_of(text, |_| 1), &PlainEnglish, &*dictionary);
        let (group, dialect) = if british { (of_britain, Dialect::British) } else { (american, Dialect::American) };
        group.get_or_insert_with(|| curated(dictionary, dialect)).organized_lints(&document)
    })) else {
        return Vec::new();
    };
    drop(checker);
    // Harper counts characters; the window counts bytes.
    let mut at: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    at.push(text.len());
    let mut issues = Vec::new();
    for (rule, lint) in by_rule.into_iter().flat_map(|(rule, lints)| lints.into_iter().map(move |lint| (rule.clone(), lint))) {
        let kind = match lint.lint_kind {
            LintKind::Spelling | LintKind::Typo => Kind::Spelling,
            LintKind::Enhancement | LintKind::Formatting | LintKind::Readability | LintKind::Style | LintKind::Regionalism => continue,
            _ => Kind::Grammar,
        };
        let (Some(&start), Some(&end)) = (at.get(lint.span.start), at.get(lint.span.end)) else { continue };
        if start >= end {
            continue;
        }
        let was = &text[start..end];
        // Grammar is of a whole sentence: what is left of a Chinese one
        // once its characters are out is no sentence, and two words with
        // some of them between ("agent的agent") are not one after another.
        if kind == Kind::Grammar && (was.contains(is_block) || in_block_script(sentence_at(text, start))) {
            continue;
        }
        let mut fixes: Vec<String> = Vec::new();
        for suggestion in &lint.suggestions {
            let fix = match suggestion {
                Suggestion::ReplaceWith(chars) => chars.iter().collect(),
                Suggestion::InsertAfter(chars) => format!("{was}{}", chars.iter().collect::<String>()),
                Suggestion::Remove => String::new(),
            };
            if fix != was && !fixes.contains(&fix) {
                fixes.push(fix);
            }
        }
        // The window offers corrections and explains nothing, so a mark
        // with nothing to offer would be a mark with no way out.
        if kind == Kind::Grammar && (fixes.is_empty() || fixes.iter().all(|fix| only_joins(was, fix))) {
            continue;
        }
        issues.push(Issue { range: start..end, kind, message: lint.message, fixes, rule });
    }
    issues
}

/// The parts of a message that are not prose: code between backticks,
/// fenced blocks, and every word that is a path, a command, a link, a
/// name out of code or a number. Sorted, not overlapping.
pub fn not_prose(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    // A file's front matter: `---` on its first line to the next `---`,
    // keys and settings in YAML, as markdown and Quarto files have it.
    let mut line_at = 0;
    if text.starts_with("---\n") || text.starts_with("---\r\n") {
        let mut end = None;
        let mut at = 0;
        for (n, line) in text.split_inclusive('\n').enumerate() {
            if n > 0 && matches!(line.trim_end(), "---" | "...") {
                end = Some(at + line.len());
                break;
            }
            at += line.len();
        }
        if let Some(end) = end {
            out.push(0..end);
            line_at = end;
        }
    }
    let text_after = line_at;
    // Fenced blocks, then spans on one line.
    let mut fence: Option<usize> = None;
    for line in text[text_after..].split_inclusive('\n') {
        let is_fence = line.trim_start().starts_with("```");
        match (fence, is_fence) {
            (None, true) => fence = Some(line_at),
            (Some(start), true) => {
                out.push(start..line_at + line.len());
                fence = None;
            }
            (None, false) => {
                let mut open: Option<usize> = None;
                for (i, c) in line.char_indices() {
                    if c == '`' {
                        match open.take() {
                            Some(start) => out.push(line_at + start..line_at + i + 1),
                            None => open = Some(i),
                        }
                    }
                }
            }
            (Some(_), false) => {}
        }
        line_at += line.len();
    }
    if let Some(start) = fence {
        out.push(start..text.len());
    }
    // Words that are not words.
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap_or(' ');
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let end = i + rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = &text[i..end];
        // A path may have such characters in its names, and is one whole.
        // Anything else is the words between them, each by itself.
        if token.contains(is_block) && !token.contains(['/', '\\']) {
            let mut at = i;
            for part in token.split(is_block) {
                if !is_word(part) {
                    out.push(at..at + part.len());
                }
                at += part.len();
                at += text[at..end].chars().next().map_or(0, char::len_utf8);
            }
        } else if !is_word(token) {
            out.push(i..end);
        }
        i = end;
    }
    out.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in out {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// Whether a run of non-space characters is a word of a sentence, with
/// whatever punctuation stands round it.
fn is_word(token: &str) -> bool {
    let core = token.trim_matches(|c: char| !c.is_alphanumeric());
    if core.is_empty() {
        return true;
    }
    // A path, a command, a mention, a variable, a flag.
    let lead = &token[..token.find(char::is_alphanumeric).unwrap_or(0)];
    if lead.contains(['/', '@', '#', '$', '~', '<', '\\']) || lead.ends_with('-') {
        return false;
    }
    if core.contains(['/', '\\', '_', '@', '=', ':', '<', '>', '(', '[', '{', '|', '&', '*', '+', '#']) || core.contains("..") {
        return false;
    }
    if core.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    // "main.rs", "foo.bar()": a dot inside, with no space after it.
    if core.contains('.') {
        return false;
    }
    // "HashMap", "camelCase", "API": a capital after the first letter.
    let mut letters = core.chars();
    letters.next();
    !letters.any(|c| c.is_uppercase())
}

/// The issues that are about prose, less the words the person has
/// taught, one to a place.
pub fn keep(text: &str, mut issues: Vec<Issue>, learned: &HashSet<String>, ignored: &HashSet<String>) -> Vec<Issue> {
    let skip = not_prose(text);
    issues.retain(|issue| {
        if skip.iter().any(|r| issue.range.start < r.end && r.start < issue.range.end) {
            return false;
        }
        let words = &text[issue.range.clone()];
        match issue.kind {
            Kind::Spelling => !learned.contains(&words.to_lowercase()),
            Kind::Grammar => !ignored.contains(&ignore_key(&issue.rule, words)),
        }
    });
    // Grammar first where two start together: it knows more of the
    // sentence than the dictionary does.
    issues.sort_by_key(|issue| (issue.range.start, issue.kind == Kind::Spelling, issue.range.end));
    let mut out: Vec<Issue> = Vec::new();
    for issue in issues {
        match out.last_mut() {
            Some(last) if issue.range.start < last.range.end => {
                if issue.range == last.range {
                    for fix in issue.fixes {
                        if !last.fixes.contains(&fix) {
                            last.fixes.push(fix);
                        }
                    }
                }
            }
            _ => out.push(issue),
        }
    }
    out
}

/// The issues carried over a change of the text, until it is checked
/// again: those before the change stay, those after it move with the
/// text, and those it touched go.
pub fn carry(old: &str, new: &str, issues: &[Issue]) -> Vec<Issue> {
    let (start, old_end, new_end) = changed(old, new);
    issues
        .iter()
        .filter_map(|issue| {
            if issue.range.end < start {
                Some(issue.clone())
            } else if issue.range.start > old_end {
                let mut moved = issue.clone();
                moved.range = issue.range.start + new_end - old_end..issue.range.end + new_end - old_end;
                Some(moved)
            } else {
                None
            }
        })
        .collect()
}

/// Where two texts differ: the start, and the end in each.
fn changed(old: &str, new: &str) -> (usize, usize, usize) {
    let mut start = crate::doc_edit::alike(old.as_bytes(), new.as_bytes());
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let mut tail = crate::doc_edit::alike_back(&old.as_bytes()[start..], &new.as_bytes()[start..]);
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    (start, old.len() - tail, new.len() - tail)
}

/// What one keystroke did to the text, as far as a capital cares.
#[derive(Debug, PartialEq)]
pub enum Typed {
    /// One character went in, ending at this byte.
    In(char, usize),
    /// One character came out, at this byte.
    Out(usize),
    Other,
}

pub fn typed(old: &str, new: &str, caret: usize) -> Typed {
    let (start, old_end, new_end) = changed(old, new);
    let (gone, came) = (&old[start..old_end], &new[start..new_end]);
    // A letter typed beside its twin ("l" into "hello") differs further
    // on than where it went; the caret says where that was. A caret past
    // the change is not a keystroke's: a correction from the menu that
    // adds a letter inside a word leaves it at the word's end.
    let twins = |text: &str, c: char| text.get(caret..).is_some_and(|rest| rest.len() >= start.saturating_sub(caret) && caret <= start && text[caret..start].chars().all(|x| x == c));
    let (mut c_in, mut c_out) = (came.chars(), gone.chars());
    match (c_out.next(), c_in.next()) {
        (None, Some(c)) if c_in.next().is_none() && caret >= c.len_utf8() && new.get(caret..new_end).is_some_and(|rest| rest.chars().all(|x| x == c)) && new[..caret].ends_with(c) => Typed::In(c, caret),
        (Some(c), None) if c_out.next().is_none() && twins(new, c) => Typed::Out(caret),
        _ => Typed::Other,
    }
}

/// The capital a keystroke calls for: the character just typed at
/// `caret` is the first letter of a sentence, or, in English, ends a
/// lone "i". The answer is the bytes to replace and with what.
pub fn capital(text: &str, caret: usize, english: bool) -> Option<(Range<usize>, String)> {
    let before = text.get(..caret)?;
    let c = before.chars().next_back()?;
    let at = caret - c.len_utf8();
    if in_code(&text[..at]) {
        return None;
    }
    if c.is_lowercase() {
        let upper: String = c.to_uppercase().collect();
        // A letter with no capital of its own, or one that is two.
        if upper.chars().count() != 1 || upper.starts_with(c) {
            return None;
        }
        return (starts_sentence(&text[..at]) && !after_block_script(&text[..at])).then_some((at..caret, upper));
    }
    if english && matches!(c, ' ' | '\n' | '\'' | '’' | ',' | '!' | '?') {
        let head = &text[..at];
        let lone = head.ends_with('i') && head[..head.len() - 1].chars().next_back().is_none_or(|p| p.is_whitespace() || matches!(p, '(' | '"' | '“'));
        return lone.then(|| (at - 1..at, "I".to_string()));
    }
    None
}

/// Whether the last line with words before here is of such a script: a
/// Latin word at the head of the next is as likely a Chinese sentence's
/// first as an English one's, and has no capital there.
fn after_block_script(before: &str) -> bool {
    before.lines().rev().find(|l| l.chars().any(char::is_alphanumeric)).is_some_and(in_block_script)
}

/// The rule a sentence left small is marked under.
pub const CAPITAL_RULE: &str = "SentenceCapital";

/// Every sentence of `text` that starts with a small letter, as a
/// grammar mark that offers the capital. The capital is given at the
/// keystroke (`capital`) and a capital deleted and typed small again
/// stays small, which is the person's to choose; but a word is also
/// retyped small after a slip, and then nothing said so. The mark
/// says so, and its Ignore is the choice. The same places `capital`
/// knows: the start of the message or of a line, or after a full stop,
/// "!" or "?" and a space; not after an abbreviation or an ellipsis,
/// and not in code. A sentence of Chinese that starts with a Latin word
/// ("model的事情") is none of English and has no capital to want, nor has
/// one after a line of Chinese. Harper's own rule for this passes over a short
/// sentence, which is what a prompt often starts with.
pub fn capitals(text: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut prev: Option<char> = None;
    for (at, c) in text.char_indices() {
        let starts_word = !prev.is_some_and(|p| p.is_alphanumeric() || matches!(p, '\'' | '’' | '_' | '-'));
        prev = Some(c);
        if !starts_word || !c.is_lowercase() {
            continue;
        }
        let upper: String = c.to_uppercase().collect();
        if upper.chars().count() != 1 || upper.starts_with(c) || !starts_sentence(&text[..at]) || in_code(&text[..at]) {
            continue;
        }
        if in_block_script(sentence_at(text, at)) || after_block_script(&text[..at]) {
            continue;
        }
        let rest = &text[at + c.len_utf8()..];
        let end = at + c.len_utf8() + rest.find(|x: char| is_block(x) || !(x.is_alphanumeric() || matches!(x, '\'' | '’'))).unwrap_or(rest.len());
        let word = &text[at..end];
        issues.push(Issue { range: at..end, kind: Kind::Grammar, message: "This sentence does not start with a capital letter".to_string(), fixes: vec![format!("{upper}{}", &word[c.len_utf8()..])], rule: CAPITAL_RULE.to_string() });
    }
    issues
}

/// Whether the place after `before` is inside code: a fenced block left
/// open, or a backtick left open on this line.
fn in_code(before: &str) -> bool {
    if before.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1 {
        return true;
    }
    before.rsplit('\n').next().unwrap_or("").matches('`').count() % 2 == 1
}

/// Whether a letter typed after `before` starts a sentence: the start of
/// the message or of a line, or after a full stop, "!" or "?" and a
/// space. Not after an abbreviation or an ellipsis, whose sentence goes
/// on.
fn starts_sentence(before: &str) -> bool {
    let head = before.trim_end_matches([' ', '\t']);
    if head.is_empty() || head.ends_with('\n') || only_marks(before.rsplit('\n').next().unwrap_or("")) {
        return true;
    }
    if head.len() == before.len() {
        return false;
    }
    let closed = head.trim_end_matches(['"', '”', '\'', '’', ')']);
    let Some(mark) = closed.chars().next_back() else { return false };
    if !matches!(mark, '.' | '!' | '?') {
        return false;
    }
    if mark != '.' {
        return true;
    }
    let word = closed.rsplit(char::is_whitespace).next().unwrap_or("");
    if word.ends_with("..") {
        return false;
    }
    let stem = word.trim_end_matches('.').to_lowercase();
    // "e.g.", "i.e.", "a.m.": letters with stops between them.
    if stem.contains('.') && stem.split('.').all(|part| part.chars().count() <= 1) {
        return false;
    }
    !matches!(stem.as_str(), "etc" | "vs" | "cf" | "eg" | "ie" | "mr" | "mrs" | "ms" | "dr" | "st" | "no" | "approx" | "fig")
}

/// Whether a line so far is only the marks that start a line of words:
/// a quote's, a list item's with its space ("- ", "1. ", "- [ ] "), so
/// what is typed next is the item's first word, a sentence's start.
fn only_marks(line: &str) -> bool {
    let mut rest = line.trim_start_matches([' ', '\t']);
    let mut any = false;
    while let Some(r) = rest.strip_prefix('>') {
        rest = r.trim_start_matches([' ', '\t']);
        any = true;
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mark = if rest.starts_with(['-', '*', '+']) {
        1
    } else if (1..=9).contains(&digits) && rest[digits..].starts_with(['.', ')']) {
        digits + 1
    } else {
        0
    };
    if mark > 0 {
        let after = &rest[mark..];
        let spaced = after.trim_start_matches([' ', '\t']);
        if spaced.len() == after.len() {
            return false;
        }
        rest = spaced;
        any = true;
        if let Some(r) = rest.strip_prefix("[ ]").or_else(|| rest.strip_prefix("[x]")).or_else(|| rest.strip_prefix("[X]")) {
            let spaced = r.trim_start_matches([' ', '\t']);
            if spaced.len() == r.len() {
                return false;
            }
            rest = spaced;
        }
    }
    any && rest.is_empty()
}

/// How a grammar mark the person has ignored is kept: the rule and the
/// words it marked, so the same words are still marked for another
/// reason.
pub fn ignore_key(rule: &str, words: &str) -> String {
    format!("{rule}\t{}", words.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn ignored_file() -> PathBuf {
    crate::paths::root().join("ignored.txt")
}

pub fn ignored() -> HashSet<String> {
    std::fs::read_to_string(ignored_file()).unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
}

/// Never mark these words for this rule again.
pub fn ignore(rule: &str, words: &str) -> std::io::Result<()> {
    let mut all = ignored();
    if !all.insert(ignore_key(rule, words)) {
        return Ok(());
    }
    let mut list: Vec<String> = all.into_iter().collect();
    list.sort();
    let file = ignored_file();
    let tmp = file.with_extension("txt.tmp");
    std::fs::write(&tmp, list.join("\n") + "\n")?;
    std::fs::rename(tmp, file)
}

/// Where the words the person has taught are kept, one to a line.
pub fn learned_file() -> PathBuf {
    crate::paths::root().join("words.txt")
}

pub fn learned() -> HashSet<String> {
    std::fs::read_to_string(learned_file()).unwrap_or_default().lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect()
}

/// Adds a word to those never marked as misspelled.
pub fn learn(word: &str) -> std::io::Result<()> {
    let mut words = learned();
    if !words.insert(word.trim().to_lowercase()) {
        return Ok(());
    }
    let mut list: Vec<String> = words.into_iter().collect();
    list.sort();
    let file = learned_file();
    let tmp = file.with_extension("txt.tmp");
    std::fs::write(&tmp, list.join("\n") + "\n")?;
    std::fs::rename(tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_read_in_pieces_that_stay_as_it_is_written_in() {
        let line = |n: usize| if n % 3 == 0 { format!("The {n} boats came in past the wall.\n") } else { format!("Lamp {n} was lit and went\n") };
        let long: String = (0..3000).map(line).collect();
        let of = pieces(&long);
        let whole = |t: &str, of: &[(Range<usize>, bool)]| of.first().unwrap().0.start == 0 && of.last().unwrap().0.end == t.len() && of.windows(2).all(|w| w[0].0.end == w[1].0.start);
        assert!(whole(&long, &of) && of.len() > 20 && of.iter().all(|(r, _)| r.len() <= 2 * PIECE_MOST + 80));
        // A word written near the top changes the pieces there and no others.
        let other = long.replacen("The 9 boats", "The 9 small boats", 1);
        let words = |t: &str| pieces(t).into_iter().map(|(r, _)| t[r].to_string()).collect::<Vec<_>>();
        let (a, b) = (words(&long), words(&other));
        assert!(b.iter().filter(|w| !a.contains(w)).count() <= 2);
        // One line with no end, words and none.
        for t in ["word ".repeat(20_000), "x".repeat(50_000), "字".repeat(20_000)] {
            let of = pieces(&t);
            assert!(whole(&t, &of) && of.len() > 5 && of.iter().all(|(r, _)| r.len() <= 2 * PIECE_MOST + 8));
        }
        assert_eq!((pieces(""), pieces("One.")), (vec![(0..0, true)], vec![(0..4, true)]));
        // A mistake is found where it stands, though a sentence is parted.
        let text = format!("{}This sentense is wrong. {}", "The boats came in past the wall and ".repeat(300), "and the lamp was lit ".repeat(300));
        assert!(english(&text, false).iter().any(|i| &text[i.range.clone()] == "sentense"));
    }
}
