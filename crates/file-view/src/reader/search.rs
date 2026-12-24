//! Words found in a PDF whatever their case, accents, ligatures, quotes and
//! dashes, and over the end of a line, a word cut by a hyphen there put
//! together again. A page is one string for this (`PageText`), which is
//! kept; where a match is on the page is worked out again when it is drawn.
//!
//! The folding is Darkline's (<https://github.com/anomalyco/darkline>),
//! `crates/core/src/search.rs`, Copyright (c) 2026 Anomaly, MIT OR
//! Apache-2.0.

use std::ops::Range;

use unicode_normalization::char::{decompose_compatible, is_combining_mark};

use super::words::{Gap, Words};

/// A page's words as they are searched: as written, and in small letters
/// where that is another string of as many characters.
#[derive(Default, Debug)]
pub(crate) struct PageText {
    plain: Box<str>,
    low: Option<Box<str>>,
}

/// A character as it is searched, its case kept: none, one or more.
fn expand(c: char, mut out: impl FnMut(char)) {
    match c {
        _ if c.is_ascii() => out(c),
        // Seen by nobody: a soft hyphen, joiners, a byte order mark.
        '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' => {}
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' | '\u{02BC}' => out('\''),
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => out('"'),
        '\u{2010}'..='\u{2015}' | '\u{2212}' => out('-'),
        // Hangul stays in its syllables, as it is typed.
        '\u{AC00}'..='\u{D7A3}' => out(c),
        _ => decompose_compatible(c, |d| {
            if !is_combining_mark(d) {
                out(d)
            }
        }),
    }
}

/// A character in its small form, always one for one.
fn low(c: char) -> char {
    if c == 'ς' {
        return 'σ';
    }
    let mut small = c.to_lowercase();
    match (small.next(), small.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Written with no spaces between words, so two lines of it join with none.
fn runs_on(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x312F | 0x3190..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// A page's string a character at a time, each with the letter it is of.
fn walk(words: &Words, mut out: impl FnMut(char, usize)) {
    let mut last: Option<char> = None;
    let mut room = false;
    // The line before was cut in a word.
    let mut cut = false;
    for (n, line) in words.lines.iter().enumerate() {
        let blank = |ix: &usize| words.of(*ix).trim().is_empty();
        let mut end = line.end;
        while end > line.start && blank(&(end - 1)) {
            end -= 1;
        }
        let first = |line: &Range<usize>| line.clone().find(|ix| !blank(ix)).and_then(|ix| words.of(ix).chars().next());
        if last.is_some() && !cut {
            room |= !(last.is_some_and(runs_on) && first(line).is_some_and(runs_on));
        }
        cut = false;
        if end > line.start + 1 && matches!(words.of(end - 1), "-" | "\u{AD}" | "\u{2010}" | "\u{2011}") {
            let soft = words.of(end - 1) == "\u{AD}";
            let letter = words.of(end - 2).chars().last().is_some_and(char::is_alphabetic);
            let goes_on = words.lines.get(n + 1).and_then(&first).is_some_and(char::is_lowercase);
            if soft || letter && goes_on {
                (cut, end) = (true, end - 1);
            }
        }
        for ix in line.start..end {
            room |= ix > line.start && words.letters[ix].gap == Gap::Space && last.is_some();
            for c in words.of(ix).chars() {
                expand(c, |c| {
                    if c.is_whitespace() {
                        room = last.is_some();
                        return;
                    }
                    if std::mem::take(&mut room) {
                        out(' ', ix);
                    }
                    out(c, ix);
                    last = Some(c);
                });
            }
        }
    }
}

impl PageText {
    pub(crate) fn of(words: &Words) -> Self {
        let mut plain = String::with_capacity(words.len() + words.len() / 4);
        walk(words, |c, _| plain.push(c));
        let small: String = plain.chars().map(low).collect();
        PageText { low: (small != plain).then(|| small.into()), plain: plain.into() }
    }
}

/// What is looked for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Query {
    words: String,
    case: bool,
    whole: bool,
}

impl Query {
    /// None where there is nothing to look for.
    pub(crate) fn new(asked: &str, case: bool, whole: bool) -> Option<Query> {
        let mut words = String::new();
        let mut room = false;
        for c in asked.chars() {
            expand(c, |c| {
                if c.is_whitespace() {
                    room = !words.is_empty();
                    return;
                }
                if std::mem::take(&mut room) {
                    words.push(' ');
                }
                words.push(if case { c } else { low(c) });
            });
        }
        (!words.is_empty()).then_some(Query { words, case, whole })
    }

    /// Where the words are on a page, in characters of its string.
    pub(crate) fn find(&self, page: &PageText) -> Vec<Range<u32>> {
        let text: &str = if self.case { &page.plain } else { page.low.as_deref().unwrap_or(&page.plain) };
        let long = self.words.chars().count() as u32;
        let letter = |c: char| c.is_alphanumeric() || c == '_';
        let (mut out, mut at, mut count) = (Vec::new(), 0, 0);
        for (byte, hit) in text.match_indices(&self.words) {
            if self.whole && (text[..byte].chars().next_back().is_some_and(letter) || text[byte + hit.len()..].chars().next().is_some_and(letter)) {
                continue;
            }
            count += text[at..byte].chars().count() as u32;
            at = byte;
            out.push(count..count + long);
        }
        out
    }
}

/// Words looked for in a title, folded the same way.
pub(crate) struct Folded(String);

fn folded(s: &str) -> String {
    Query::new(s, false, false).map(|q| q.words).unwrap_or_default()
}

impl Folded {
    /// None where there is nothing to look for.
    pub(crate) fn new(asked: &str) -> Option<Folded> {
        Some(folded(asked)).filter(|s| !s.is_empty()).map(Folded)
    }

    pub(crate) fn is_in(&self, title: &str) -> bool {
        folded(title).contains(&self.0)
    }
}

/// The letters of a page that matches found in its string are.
pub(crate) fn letters(words: &Words, hits: &[Range<u32>]) -> Vec<Range<usize>> {
    if hits.is_empty() {
        return Vec::new();
    }
    let mut of = Vec::new();
    walk(words, |_, ix| of.push(ix));
    hits.iter().filter_map(|h| Some(*of.get(h.start as usize)?..*of.get((h.end as usize).checked_sub(1)?)? + 1)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::words::tests::page;
    use super::*;

    fn found(lines: &[(f32, f32, &str)], asked: &str, case: bool, whole: bool) -> Vec<String> {
        let words = page(lines);
        let hits = Query::new(asked, case, whole).map(|q| q.find(&PageText::of(&words))).unwrap_or_default();
        letters(&words, &hits).into_iter().map(|r| words.text(r)).collect()
    }

    #[test]
    fn accents_ligatures_quotes_and_dashes_are_folded() {
        let line = [(0., 10., "Café \u{FB01}nds \u{201C}it\u{201D} 1990\u{2013}2000")];
        assert_eq!(found(&line, "cafe", false, false), ["Café"]);
        assert_eq!(found(&line, "finds", false, false), ["\u{FB01}nds"]);
        assert_eq!(found(&line, "\"it\"", false, false), ["\u{201C}it\u{201D}"]);
        assert_eq!(found(&line, "1990-2000", false, false), ["1990\u{2013}2000"]);
    }

    #[test]
    fn a_word_is_found_over_the_end_of_a_line() {
        let lines = [(0., 10., "a hyphen-"), (0., 24., "ated word and"), (0., 38., "another")];
        assert_eq!(found(&lines, "hyphenated word", false, false), ["hyphen-\nated word"]);
        assert_eq!(found(&lines, "and another", false, false), ["and\nanother"]);
        // A hyphen that is the word's own stays where a capital follows.
        assert_eq!(found(&[(0., 10., "Anglo-"), (0., 24., "Saxon")], "anglosaxon", false, false).len(), 0);
        // Chinese has no space to find at a line's end.
        assert_eq!(found(&[(0., 10., "世界"), (0., 24., "地图")], "界地", false, false), ["界\n地"]);
    }

    #[test]
    fn case_and_whole_words_are_asked_for() {
        let line = [(0., 10., "The the other then THE")];
        assert_eq!(found(&line, "the", false, false).len(), 5);
        assert_eq!(found(&line, "the", false, true), ["The", "the", "THE"]);
        assert_eq!(found(&line, "The", true, false), ["The"]);
        assert!(found(&line, "  ", false, false).is_empty());
    }
}
