//! What is read in a text's words that the parser does not know: a highlight,
//! and the width a picture asks for.

use std::ops::Range;

use super::html;

/// The ranges of a run of text that are `==highlighted==`, marks and
/// all, as the editor reads them: the parser does not know them.
pub fn highlights(s: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = s[from..].find("==").map(|i| i + from) {
        let after = open + 2;
        let Some(close) = s[after..].find("==").map(|i| i + after) else { break };
        if close > after && !s[after..close].starts_with(' ') && !s[after..close].ends_with(' ') {
            out.push(open..close + 2);
        }
        from = close + 2;
    }
    out
}

/// The width a picture's words ask for, as Obsidian writes it: `alt|300`,
/// or `300` alone.
pub fn asked_width(words: &str) -> Option<u32> {
    let last = words.rsplit('|').next()?.trim();
    (!last.is_empty() && last.bytes().all(|b| b.is_ascii_digit())).then(|| last.parse().ok()).flatten().filter(|w| *w > 0)
}

/// The width a picture's words ask for, a share of the words' width
/// among them: `alt|300`, or `alt|100%` for one written from HTML's
/// `width="100%"`.
pub fn asked(words: &str) -> Option<html::Width> {
    let last = words.rsplit('|').next()?.trim();
    match last.strip_suffix('%') {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok().filter(|n| *n > 0).map(|n: u32| html::Width::Share(n.min(100))),
        _ => asked_width(words).map(html::Width::Px),
    }
}
