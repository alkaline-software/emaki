//! A link asked for in a sheet of the product's: what the sheet is filled from,
//! and its answer written where it was asked for.

use std::ops::Range;

use gpui::Context;

use super::super::dialect::Dialect;
use super::super::lines::Sel;
use super::super::markdown::{wiki_of, SpanKind};
use super::Editor;

/// A link asked for: the stretch of the text it takes the place of (a link that
/// is there, the words selected, or the caret alone), and the words and the
/// address its sheet begins with. `Editor::put_link` writes the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkAsk {
    pub range: Range<usize>,
    /// What the text held there. Where that is another by the time of the
    /// answer, the link goes in at the caret.
    pub was: String,
    pub words: String,
    pub href: String,
    /// A link was there already.
    pub editing: bool,
}

/// A link as its language writes it: the words alone with no address, the
/// address alone with no words, and nothing with neither.
fn written(words: &str, href: &str, dialect: Option<Dialect>) -> String {
    let (words, href) = (words.trim(), href.trim());
    match (words.is_empty(), href.is_empty(), dialect) {
        (_, true, _) => words.to_string(),
        (true, false, _) => href.to_string(),
        (_, _, Some(Dialect::Typst)) => format!("#link(\"{href}\")[{words}]"),
        (_, _, Some(Dialect::Latex)) => format!("\\href{{{}}}{{{words}}}", href.replace('%', "\\%").replace('#', "\\#")),
        _ => {
            // A bracket that would end the words early is escaped, and an
            // address with a space or an odd bracket goes in `<` and `>`.
            let words = words.replace('[', "\\[").replace(']', "\\]");
            let odd = href.matches('(').count() != href.matches(')').count();
            match odd || href.contains(char::is_whitespace) || href.contains('<') {
                true => format!("[{words}](<{}>)", href.replace('<', "%3C").replace('>', "%3E")),
                false => format!("[{words}]({href})"),
            }
        }
    }
}

impl Editor {
    /// What the sheet is filled from, at the selection. None over several
    /// lines, in code or a table's cell, on a picture or a card, and where nothing is written. A
    /// link by name (`[[note]]`) has no sheet: it stays as it is.
    pub fn link_ask(&self) -> Option<LinkAsk> {
        let (a, b) = self.sel.range();
        if self.locked() || a.line != b.line || self.picked().is_some() || self.in_cell() || self.code_line(a.line).is_some() {
            return None;
        }
        let (from, to) = (self.doc.offset_of(a), self.doc.offset_of(b));
        let text = self.doc.text();
        let on = self.analysis.spans.iter().filter(|s| s.range.start <= from && to <= s.range.end).find_map(|s| match &s.kind {
            SpanKind::Link(url) => Some((s, url)),
            _ => None,
        });
        if let Some((span, url)) = on {
            if wiki_of(url).is_some() {
                return None;
            }
            let words = text.get(span.open.end..span.close.start).unwrap_or_default().replace("\\[", "[").replace("\\]", "]");
            return Some(LinkAsk { range: span.range.clone(), was: text.get(span.range.clone())?.to_string(), words, href: url.clone(), editing: true });
        }
        let was = text.get(from..to)?.to_string();
        Some(LinkAsk { range: from..to, words: was.clone(), was, href: String::new(), editing: false })
    }

    /// The link the selection is in, by where its address stands in the text: none of
    /// it where the link has no address written out, as one by name.
    pub(super) fn link_address(&self) -> Option<Option<std::ops::Range<usize>>> {
        let (a, b) = self.sel.range();
        let (from, to) = (self.doc.offset_of(a), self.doc.offset_of(b));
        let text = self.doc.text();
        self.analysis.spans.iter().filter(|s| s.range.start <= from && to <= s.range.end).find_map(|s| match &s.kind {
            SpanKind::Link(url) => Some(text.get(s.range.clone()).filter(|_| !url.is_empty()).and_then(|own| own.rfind(url.as_str())).map(|at| s.range.start + at..s.range.start + at + url.len())),
            _ => None,
        })
    }

    /// Its answer, one step of undo, the caret after it.
    pub fn put_link(&mut self, ask: &LinkAsk, words: &str, href: &str, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let with = written(words, href, self.dialect);
        let still = self.doc.text().get(ask.range.clone()) == Some(ask.was.as_str());
        let (a, b) = if still { (self.doc.pos_of(ask.range.start), self.doc.pos_of(ask.range.end)) } else { self.sel.range() };
        if with == self.doc.slice(a, b) {
            return;
        }
        self.doc.end_step();
        let end = self.doc.replace(a, b, &with, self.sel);
        self.sel = Sel::caret(end);
        self.after_edit(cx);
        self.doc.end_step();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_sheets_answer_is_a_link_or_what_there_is_of_one() {
        assert_eq!(written(" the [plan] ", "a b.md", None), "[the \\[plan\\]](<a b.md>)");
        assert_eq!(written("w", "http://x.y/(z)", None), "[w](http://x.y/(z))");
        assert_eq!(written("w", "http://x.y/(z", None), "[w](<http://x.y/(z>)");
        assert_eq!((written("w", " ", None), written("", "http://x", None), written("", "", None)), ("w".into(), "http://x".into(), String::new()));
        assert_eq!(written("w", "http://x", Some(Dialect::Typst)), "#link(\"http://x\")[w]");
    }
}
