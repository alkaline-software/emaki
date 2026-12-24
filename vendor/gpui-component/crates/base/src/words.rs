//! What a word is, for every place one is found: a field's ⌥ keys, a
//! double click, the composer, the file editors, the words a page shows.
//! (Studio addition.)
//!
//! A word is a run of letters, digits and `_`, with an apostrophe between
//! two letters (`don't`) and a point between two digits (`3.14`). Chinese,
//! Japanese, Thai, Lao, Khmer and Burmese put no space between words, so a
//! run with any of them in it is cut again where its words end: by the
//! Mac's own tokenizer on a Mac, so ⌥← stops where it does in every other
//! app there, and by ICU's dictionary, in the process, elsewhere.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

/// Whether `c` is a letter of a script written with no space between
/// words. Korean has spaces and is not one.
pub fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{0E00}'..='\u{0EFF}'     // Thai, Lao
        | '\u{1000}'..='\u{109F}'   // Burmese
        | '\u{1780}'..='\u{17FF}'   // Khmer
        | '\u{3005}'..='\u{3007}'   // 々 〆 〇
        | '\u{3040}'..='\u{30FF}'   // kana
        | '\u{31F0}'..='\u{31FF}'
        | '\u{3400}'..='\u{4DBF}'   // Han
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FF66}'..='\u{FF9F}'   // half-width kana
        | '\u{20000}'..='\u{323AF}')
        && c != '\u{30FB}' // ・ stands between words
}

/// The word of a line at byte `at`, the one after it where two meet, and
/// the one before it where none follows. Empty where `at` touches none.
pub fn around(line: &str, at: usize) -> Range<usize> {
    let run = letters(line, at);
    let word = word_in(&line[run.clone()], at - run.start);
    run.start + word.start..run.start + word.end
}

/// Where the word of a line that byte `at` is in, or just after, begins;
/// `at` itself after no word.
pub fn left(line: &str, at: usize) -> usize {
    let run = letters(line, at);
    run.start + start_before(&line[run.clone()], at - run.start)
}

/// Where the word of a line that byte `at` is in, or just before, ends;
/// `at` itself before no word.
pub fn right(line: &str, at: usize) -> usize {
    let run = letters(line, at);
    run.start + end_after(&line[run.clone()], at - run.start)
}

/// The run of letters around byte `at` of a line, whatever the script.
/// Read by grapheme, so a mark over a letter is of the letter.
fn letters(line: &str, at: usize) -> Range<usize> {
    let signs: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
    let first = |i: usize| signs.get(i).and_then(|(_, s)| s.chars().next());
    let letter = |i: usize| {
        let Some(c) = first(i) else { return false };
        let between = |is: fn(char) -> bool| i > 0 && first(i - 1).is_some_and(is) && first(i + 1).is_some_and(is);
        c.is_alphanumeric()
            || c == '_'
            || matches!(c, '\'' | '\u{2019}') && between(|c| c.is_alphabetic() && !unspaced(c))
            || c == '.' && between(|c| c.is_ascii_digit())
    };
    let n = signs.iter().take_while(|(start, s)| start + s.len() <= at).count();
    let (mut lo, mut hi) = (n, n);
    while lo > 0 && letter(lo - 1) {
        lo -= 1;
    }
    while letter(hi) {
        hi += 1;
    }
    if lo == hi {
        return at..at;
    }
    let start = |i: usize| signs.get(i).map_or(line.len(), |(start, _)| *start);
    // Between a letter and its mark, the letter.
    start(lo).min(at)..start(hi).max(at)
}

/// The word of `run` that the letter at byte `at` is in; the last word
/// for the run's end.
pub fn word_in(run: &str, at: usize) -> Range<usize> {
    let mut start = 0;
    for end in ends(run) {
        if at < end || end == run.len() {
            return start..end;
        }
        start = end;
    }
    start..run.len()
}

/// Where the word before byte `at` of `run` begins.
pub fn start_before(run: &str, at: usize) -> usize {
    ends(run).into_iter().take_while(|end| *end < at).last().unwrap_or(0)
}

/// Where the word after byte `at` of `run` ends.
pub fn end_after(run: &str, at: usize) -> usize {
    ends(run).into_iter().find(|end| *end > at).unwrap_or(run.len())
}

/// The run of unspaced letters around byte `at` of `text`.
pub fn unspaced_run(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].char_indices().rev().take_while(|(_, c)| unspaced(*c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].char_indices().find(|(_, c)| !unspaced(*c)).map_or(text.len(), |(i, _)| at + i);
    start..end
}

/// Where each word of `run` ends, the run's own end last. A tokenizer's
/// other breaks, between two letters of a spaced script, are left to the
/// rule that found the run.
fn ends(run: &str) -> Vec<usize> {
    let mut ends = if run.chars().any(unspaced) { breaks(run) } else { Vec::new() };
    ends.retain(|&at| {
        at < run.len()
            && run.get(..at).and_then(|s| s.chars().next_back()).zip(run.get(at..).and_then(|s| s.chars().next())).is_some_and(|(a, b)| unspaced(a) || unspaced(b))
    });
    ends.push(run.len());
    ends
}

#[cfg(target_os = "macos")]
fn breaks(run: &str) -> Vec<usize> {
    use core_foundation_sys::base::{CFIndex, CFRange, CFRelease, kCFAllocatorDefault};
    use core_foundation_sys::string::{CFStringCreateWithBytes, kCFStringEncodingUTF8};
    use core_foundation_sys::string_tokenizer::{
        CFStringTokenizerAdvanceToNextToken, CFStringTokenizerCreate, CFStringTokenizerGetCurrentTokenRange, kCFStringTokenizerTokenNone, kCFStringTokenizerUnitWordBoundary,
    };

    // The tokenizer counts in UTF-16.
    let mut bytes = Vec::with_capacity(run.len() + 1);
    for (i, c) in run.char_indices() {
        bytes.extend(std::iter::repeat_n(i, c.len_utf16()));
    }
    bytes.push(run.len());
    let mut out = Vec::new();
    // SAFETY: the bytes outlive the call that copies them, the two made
    // here are released here, and each is checked before it is used.
    unsafe {
        let text = CFStringCreateWithBytes(kCFAllocatorDefault, run.as_ptr(), run.len() as CFIndex, kCFStringEncodingUTF8, 0);
        if text.is_null() {
            return out;
        }
        let all = CFRange { location: 0, length: bytes.len() as CFIndex - 1 };
        let words = CFStringTokenizerCreate(kCFAllocatorDefault, text, all, kCFStringTokenizerUnitWordBoundary, std::ptr::null());
        if !words.is_null() {
            while CFStringTokenizerAdvanceToNextToken(words) != kCFStringTokenizerTokenNone {
                let word = CFStringTokenizerGetCurrentTokenRange(words);
                if let Some(end) = usize::try_from(word.location + word.length).ok().and_then(|i| bytes.get(i)) {
                    out.push(*end);
                }
            }
            CFRelease(words as *const _);
        }
        CFRelease(text as *const _);
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn breaks(run: &str) -> Vec<usize> {
    use icu_segmenter::{WordSegmenter, options::WordBreakInvariantOptions};
    WordSegmenter::new_auto(WordBreakInvariantOptions::default()).segment_str(run).collect()
}
