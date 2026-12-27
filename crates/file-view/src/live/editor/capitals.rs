//! A sentence's first letter and, in English, a lone "i" given their capitals
//! at the keystroke (`file_core::check::capital`), each a step of undo of its
//! own after the letter's. One deleted and typed small again stays small: it is
//! the person's choice.

use std::ops::Range;

use file_core::check::{self, Typed};
use gpui::Context;

use super::super::lines::Sel;
use super::Editor;

/// What is remembered from one keystroke to the next: where a character was
/// just deleted, and a letter typed small there on purpose.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Capitals {
    skip: Option<usize>,
    refused: Option<usize>,
}

impl Capitals {
    /// The capital a change calls for, as the bytes to replace and with what.
    /// Only one character typed counts, so a paste is left as it is. `prose`
    /// says whether a byte is in words that take one.
    pub(crate) fn after(&mut self, old: &str, new: &str, caret: usize, english: bool, prose: impl Fn(usize) -> bool) -> Option<(Range<usize>, String)> {
        match check::typed(old, new, caret) {
            Typed::In(c, end) => {
                let at = end - c.len_utf8();
                if self.skip.take() == Some(at) {
                    self.refused = Some(at);
                    return None;
                }
                let refused = self.refused;
                check::capital(new, end, english).filter(|(range, _)| refused != Some(range.start) && prose(range.start))
            }
            Typed::Out(at) => {
                self.skip = Some(at);
                None
            }
            Typed::Other => {
                *self = Self::default();
                None
            }
        }
    }
}

impl Editor {
    /// Whether sentences are given their capitals as they are typed, and
    /// whether in English; none where they are left as they are.
    pub fn set_capitals(&mut self, english: Option<bool>) {
        self.capitals = english;
    }

    /// Whether the words at a byte take one: not code, HTML or a header.
    fn takes_capital(&self, at: usize) -> bool {
        let line = self.doc.pos_of(at).line;
        !self.analysis.lines.get(line).is_some_and(|l| l.is_code())
    }

    /// After a change by the person's hand, from `old`.
    pub(super) fn give_capital(&mut self, old: &str, cx: &mut Context<Self>) {
        let Some(english) = self.capitals else { return };
        if self.marked.is_some() || !self.sel.is_caret() || self.is_many() || self.dialect.is_some() {
            return;
        }
        let caret = self.doc.offset_of(self.sel.head);
        let mut typed = self.typed;
        let fix = typed.after(old, &self.decor_for, caret, english, |at| self.takes_capital(at));
        self.typed = typed;
        let Some((range, with)) = fix else { return };
        let after = caret + with.len() - range.len();
        self.apply_edits(vec![(range, with)], cx);
        self.sel = Sel::caret(self.doc.pos_of(after));
        self.typed = Capitals::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// What is typed at a text's end, letter by letter (`<` takes one back), as
    /// it comes out.
    fn typed(start: &str, keys: &str, prose: bool) -> String {
        let (mut text, mut kept) = (start.to_string(), Capitals::default());
        for key in keys.chars() {
            let old = text.clone();
            if key == '<' {
                text.pop();
            } else {
                text.push(key);
            }
            if let Some((range, with)) = kept.after(&old, &text, text.len(), true, |_| prose) {
                text.replace_range(range, &with);
                kept = Capitals::default();
            }
        }
        text
    }

    #[test]
    fn a_sentence_has_its_capital_as_it_is_typed() {
        assert_eq!(typed("", "now i am. see", true), "Now I am. See");
        assert_eq!(typed("![[a.png]]\n", "so", true), "![[a.png]]\nSo");
        assert_eq!(typed("- ", "one", true), "- One");
        assert_eq!(typed("", "x = 1. y", false), "x = 1. y");
        // One taken back and typed small again is the person's.
        assert_eq!(typed("", "n<no", true), "no");
    }
}
