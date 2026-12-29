//! Words with their looks, to the clipboard and from it: what is copied here is
//! put beside its words as HTML, and what another app copied is written as the
//! markdown a person would have written (`file_core::pasted`), where the caret is
//! in words that can have it. Everywhere else it is its words.
//!
//! What was copied here comes back as it was written, by a mark on the clipboard,
//! and never through HTML.

use std::ops::Range;
use std::rc::Rc;

use file_core::pasted::{self, Block};
use gpui::{ClipboardEntry, ClipboardItem, ClipboardString, Context};

use super::super::lines::{Doc, Pos, Sel};
use super::super::markdown::{Analysis, LineKind, SpanKind};
use super::{blocks, Editor};

/// What a copy made here says of itself.
const MINE: &str = "studio-markdown";

/// Markdown made HTML, by who knows whose text it is: the text, and whether it is
/// words of one line.
pub type Looks = Rc<dyn Fn(String, bool) -> Box<dyn FnOnce() -> String + Send>>;

/// What takes the place of a stretch of a text, and where in it the caret goes.
#[derive(Debug, PartialEq)]
pub(super) struct Placed {
    pub from: Pos,
    pub to: Pos,
    pub text: String,
    pub caret: usize,
}

/// Whether blocks go on in the line they come into: words, or one heading or item
/// in the middle of others.
fn flows(all: &[Block]) -> Option<String> {
    match all {
        [Block::Para(words) | Block::Heading(_, words) | Block::Item(_, _, words)] => Some(pasted::inline(words)),
        _ => None,
    }
}

/// `text` with every line after the first set in by `by`, an empty one without
/// the spaces at its end.
fn carried(text: &str, by: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
            out.push_str(if line.is_empty() { by.trim_end() } else { by });
        }
        out.push_str(line);
    }
    out
}

/// Blocks put in from `a` to `b`: into the line where they are words, on lines of
/// their own with an empty one round them where they are more, and into the list
/// or the quote the caret is in.
pub(super) fn placed(doc: &Doc, an: &Analysis, a: Pos, b: Pos, all: &[Block]) -> Placed {
    let line = doc.line(a.line);
    let (before, after) = (&line[..a.col], &doc.line(b.line)[b.col..]);
    let info = an.lines.get(a.line);
    let marker = info.and_then(|i| i.list.as_ref()).map(|l| l.marker.clone()).filter(|m| m.end <= a.col);
    // More of an item stands under its words, a task's under its box.
    let cont = match &marker {
        Some(m) => format!("{}{}", &line[..m.start], " ".repeat(line[m.clone()].find(' ').map_or(m.len(), |at| at + 1))),
        None => blocks::prefix(doc, an, a.line),
    };
    // What stands on the line before its own words: a quote's marks, an item's.
    let lead = marker.as_ref().map_or_else(|| if before.trim_matches([' ', '>']).is_empty() { before.len() } else { cont.len().min(before.len()) }, |m| m.end);
    let bare = before[lead..].trim().is_empty() && after.trim().is_empty();
    let into = |text: String| Placed { caret: text.len(), from: a, to: b, text };
    if let Some(words) = flows(all).filter(|_| !bare || matches!(all, [Block::Para(_)]) || marker.is_some()) {
        // Alone on its line, words may begin with what would be a mark there.
        let words = match all {
            [Block::Para(_)] if bare && marker.is_none() && b == a => pasted::markdown(all),
            _ => words,
        };
        return into(carried(&words, &cont));
    }
    let end = Pos::new(b.line, doc.line(b.line).len());
    // A list into a list: its items go beside the one they come into.
    if let (Some(marker), Block::Item(least, _, words)) = (&marker, &all[0]) {
        let base = &line[..marker.start];
        let items = |all: &[Block]| {
            let own: Vec<Block> = all.iter().map(|b| shallower(b, *least)).collect();
            carried(&pasted::markdown(&own), base)
        };
        if bare {
            let text = items(all);
            return Placed { from: Pos::new(a.line, marker.start), to: end, caret: text.len(), text };
        }
        let text = format!("{}\n{base}{}", carried(&pasted::inline(words), &cont), items(&all[1..]));
        return into(text);
    }
    // Words first go on in the line they come into.
    let (first, rest) = match &all[0] {
        Block::Para(words) if !bare || marker.is_some() => (Some(pasted::inline(words)), &all[1..]),
        _ => (None, all),
    };
    let blank = |l: usize| doc.line(l).trim_matches([' ', '>', '\t']).is_empty();
    let body = pasted::markdown(rest);
    let mut text = first.unwrap_or_default();
    if !bare || marker.is_some() {
        text.push_str("\n\n");
    } else if a.line > 0 && !blank(a.line - 1) && !(an.lines[a.line - 1].list.is_some() && matches!(all[0], Block::Item(..))) {
        text.push('\n');
    }
    text.push_str(&body);
    let mut text = carried(&text, &cont);
    let caret = match rest.last() {
        // What was after the caret goes on after words, and under anything else.
        Some(Block::Para(_)) | None => text.len(),
        Some(Block::Heading(..) | Block::Item(..)) if after.trim().is_empty() => text.len(),
        _ => {
            let own = after.trim().is_empty() && b.line + 1 < doc.line_count() && blank(b.line + 1);
            if own {
                text.len() + 1
            } else {
                text.push_str(&format!("\n{}\n{cont}", cont.trim_end()));
                text.len()
            }
        }
    };
    let written = text.len();
    if after.trim().is_empty() && b.line + 1 < doc.line_count() && !blank(b.line + 1) && caret <= written && !matches!(rest.last(), Some(Block::Table(..) | Block::Code { .. } | Block::Rule | Block::Quote(_) | Block::Under(..))) {
        text.push_str(&format!("\n{}", cont.trim_end()));
    }
    Placed { from: a, to: b, text, caret }
}

/// An item as deep as it is past `least`.
fn shallower(block: &Block, least: usize) -> Block {
    match block {
        Block::Item(depth, mark, words) => Block::Item(depth.saturating_sub(least), mark.clone(), words.clone()),
        Block::Under(depth, inner) => Block::Under(depth.saturating_sub(least), inner.clone()),
        other => other.clone(),
    }
}

/// A stretch of markdown whole enough to be read by itself: the marks round words
/// that it begins or ends in the middle of, the mark a line begins with where all
/// its words are in, the fence of a block of code it begins or ends in, and no
/// more set in than its first line is. None in the middle of code and of a table's
/// row, which are words. With it, whether it is words of one line.
pub(super) fn whole(doc: &Doc, an: &Analysis, a: Pos, b: Pos) -> Option<(String, bool)> {
    if a == b {
        return None;
    }
    let kind = |l: usize| an.lines.get(l).map(|i| &i.kind);
    let (mut a, mut b) = (a, b);
    let several = a.line != b.line;
    // A last line only reached has nothing of it chosen.
    if b.col == 0 && b.line > a.line {
        b = Pos::new(b.line - 1, doc.line(b.line - 1).len());
    }
    let (first, last) = (an.code_block_at(a.line), an.code_block_at(b.line));
    if first.is_some_and(|c| a.line > c.first && b.line < c.last || a.line == b.line) || matches!(kind(a.line), Some(LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Source)) {
        return None;
    }
    let row = |l: usize| matches!(kind(l), Some(LineKind::TableFirst(_) | LineKind::TableRow(_)));
    let text = doc.text();
    let (mut before, mut after) = (String::new(), String::new());
    if several {
        // Of a table its rows whole, with the head that makes it one.
        if row(a.line) {
            a.col = 0;
            if let Some(t) = an.table_at(a.line).filter(|t| t.first < a.line) {
                before = format!("{}\n{}\n", doc.line(t.first), doc.line(t.first + 1));
                a.line = a.line.max(t.first + 2);
            }
        }
        if row(b.line) {
            b.col = doc.line(b.line).len();
        }
        if a.line > b.line {
            return None;
        }
    } else if row(a.line) && doc.line(a.line)[a.col..b.col].contains('|') {
        return None;
    }
    // The line's own mark, where every word of it is in.
    let begins = |l: usize| an.lines.get(l).map_or(0, |i| i.marks.iter().map(|m| m.end).chain(i.list.iter().map(|m| m.marker.end)).chain([i.lead.end]).max().unwrap_or(0));
    let full = a.col <= begins(a.line) && !row(a.line);
    if full && (a.line != b.line || b.col >= doc.line(b.line).trim_end().len()) {
        a.col = 0;
    }
    let (from, to) = (doc.offset_of(a), doc.offset_of(b));
    let mut cut: Vec<_> = an.spans.iter().filter(|s| matches!(s.kind, SpanKind::Strong | SpanKind::Em | SpanKind::Strike | SpanKind::Underline | SpanKind::Highlight | SpanKind::Sub | SpanKind::Sup | SpanKind::Code | SpanKind::Link(_))).filter(|s| s.range.start < to && from < s.range.end).collect();
    cut.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
    let (mut start, mut end) = (from, to);
    for s in &cut {
        // One begun or ended in its marks has them whole.
        if s.range.start < from {
            before.push_str(text.get(s.open.clone())?);
            start = start.max(s.open.end);
        }
    }
    for s in cut.iter().rev() {
        if s.range.end > to {
            after.push_str(text.get(s.close.clone())?);
            end = end.min(s.close.start);
        }
    }
    if let Some(c) = first.filter(|c| a.line > c.first && a.line < c.last) {
        before = format!("{}\n", doc.line(c.first));
    }
    if let Some(c) = last.filter(|c| b.line >= c.first && b.line < c.last) {
        after = format!("\n{}", doc.line(c.last));
    }
    let body = text.get(start.min(end)..end)?;
    let set_in = doc.line(a.line).len() - doc.line(a.line).trim_start_matches(' ').len();
    let body = match a.col == 0 && set_in > 0 {
        true => body.split('\n').map(|l| &l[(l.len() - l.trim_start_matches(' ').len()).min(set_in)..]).collect::<Vec<_>>().join("\n"),
        false => body.to_string(),
    };
    (!body.trim().is_empty()).then(|| (format!("{before}{body}{after}"), !several && (a.col > 0 || !full)))
}

impl Editor {
    /// The words here go to the clipboard with their looks, and come from it so
    /// (none: as words alone, both ways).
    pub fn set_looks(&mut self, looks: Option<Looks>) {
        self.looks = looks;
    }

    /// Words for the clipboard, marked as this editor's own.
    pub(super) fn owned(text: String) -> ClipboardString {
        ClipboardString { metadata: Some(MINE.to_string()), ..ClipboardString::new(text) }
    }

    /// What was just copied written beside itself with its looks. A long one is
    /// written off the window's thread.
    pub(super) fn copy_looks(&self, words: &str, cx: &mut Context<Self>) {
        let Some(looks) = self.looks.clone().filter(|_| !self.plain && self.dialect.is_none()) else { return };
        let (a, b) = self.sel.range();
        let Some((text, alone)) = whole(&self.doc, &self.analysis, a, b) else { return };
        let short = text.len() < 40_000;
        let html = looks(text, alone);
        crate::looks::put_soon(words.to_string(), short, move || crate::looks::Rich { html: html(), rtf: String::new() }, cx);
    }

    /// Whether the caret is where words can have looks.
    fn has_room_for_looks(&self, a: Pos, b: Pos) -> bool {
        let spans = |p: Pos| {
            let at = self.doc.offset_of(p);
            self.analysis.spans.iter().any(|s| match s.kind {
                SpanKind::Code | SpanKind::Math | SpanKind::Footnote | SpanKind::Image(_) | SpanKind::Quiet | SpanKind::Source => s.range.start < at && at < s.range.end,
                SpanKind::Link(_) => s.close.start < at && at < s.close.end,
                _ => false,
            })
        };
        let line = |l: usize| match self.analysis.lines.get(l).map(|i| &i.kind) {
            Some(LineKind::Code | LineKind::FenceOpen(_) | LineKind::FrontMatter | LineKind::Html | LineKind::Source | LineKind::TableFirst(_) | LineKind::TableRow(_)) => false,
            // Over the header and under a fence there is room.
            _ => true,
        };
        let apart = |l: usize| {
            // A formula on lines of its own: the marks over the line are odd.
            let marks = (0..=l).filter(|l| self.doc.line(*l).trim().starts_with("$$")).count();
            marks % 2 == 1 && !self.doc.line(l).trim().is_empty() || marks % 2 == 1 && (l + 1..self.doc.line_count()).any(|l| self.doc.line(l).trim().ends_with("$$"))
        };
        [a, b].into_iter().all(|p| line(p.line) && !spans(p)) && !apart(a.line) && self.cell_of(a).is_none()
    }

    /// Another app's words put in with their looks. False where they are to go in
    /// as words.
    pub(super) fn paste_looks(&mut self, item: &ClipboardItem, words: &str, cx: &mut Context<Self>) -> bool {
        let own = item.entries().iter().any(|e| matches!(e, ClipboardEntry::String(s) if s.metadata.as_deref() == Some(MINE)));
        let (a, b) = self.sel.range();
        if own || self.looks.is_none() || self.plain || self.dialect.is_some() || !self.has_room_for_looks(a, b) {
            return false;
        }
        let Some(html) = crate::looks::taken(item.text().as_deref()).and_then(|r| r.into_html()) else { return false };
        let Some(all) = pasted::formatted(&html, words) else { return false };
        // A table alone never parts the words it comes among.
        if a == b && matches!(all[..], [Block::Table(..)]) && self.analysis.lines.get(a.line).is_some_and(|i| i.list.is_none()) {
            self.put_block(&pasted::markdown(&all), cx);
            return true;
        }
        self.under_whole(cx);
        let (a, b) = self.sel.range();
        let Placed { from, to, text, caret } = placed(&self.doc, &self.analysis, a, b, &all);
        let text = self.set_apart(from, text);
        self.put_at(from..to, &text, caret, cx);
        true
    }

    /// Words put in the place of others as one step of undo, the caret so far in.
    fn put_at(&mut self, at: Range<Pos>, text: &str, caret: usize, cx: &mut Context<Self>) {
        self.doc.end_step();
        let start = self.doc.offset_of(at.start);
        self.doc.replace(at.start, at.end, text, self.sel);
        self.sel = Sel::caret(self.doc.pos_of(start + caret));
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        self.doc.end_step();
    }

    /// ⇧⌘V: the clipboard's words as they are, which make no link and no table.
    pub fn paste_plain(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.is_many() {
            return self.paste_each(&item, cx);
        }
        let Some(text) = item.text().filter(|t| !t.is_empty()) else { return };
        let text = self.set_among(&text.replace("\r\n", "\n").replace('\r', "\n"));
        self.doc.end_step();
        self.insert(&text, cx);
        self.doc.end_step();
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::markdown::analyze_with;
    use super::*;

    /// A text with its caret at `|`, or what is between two of them chosen, after
    /// a page's HTML is pasted in it: where the caret is then is `|`.
    fn after(text: &str, html: &str) -> String {
        let from = text.find('|').unwrap();
        let mut text = text.replacen('|', "", 1);
        let to = text.find('|').unwrap_or(from);
        text = text.replacen('|', "", 1);
        let (mut doc, an) = (Doc::from_text(&text), analyze_with(&text, true));
        let p = placed(&doc, &an, doc.pos_of(from), doc.pos_of(to), &pasted::read(html));
        let at = doc.offset_of(p.from) + p.caret;
        doc.replace(p.from, p.to, &p.text, Sel::default());
        let mut out = doc.text();
        out.insert(at.min(out.len()), '|');
        out
    }

    const LIST: &str = "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>";
    const PAGE: &str = "<h2>Head</h2><p>One <b>two</b></p>";

    #[test]
    fn words_go_on_in_their_line() {
        assert_eq!(after("It is | here", "<b>so</b>"), "It is **so**| here");
        assert_eq!(after("It |was| here", "<i>is</i>"), "It *is*| here");
        assert_eq!(after("- |", "a <b>b</b>"), "- a **b**|");
        assert_eq!(after("> q|", " <b>b</b><br>c"), "> q**b**\n> c|");
        assert_eq!(after("one |two", "<h2>Head</h2>"), "one Head|two");
        assert_eq!(after("|", "<h2>Head</h2>"), "## Head|");
    }

    #[test]
    fn blocks_stand_on_lines_of_their_own() {
        assert_eq!(after("|", PAGE), "## Head\n\nOne **two**|");
        assert_eq!(after("up\n|\ndown", PAGE), "up\n\n## Head\n\nOne **two**|\n\ndown");
        assert_eq!(after("up\n\n|\n\ndown", PAGE), "up\n\n## Head\n\nOne **two**|\n\ndown");
        assert_eq!(after("some words| go on", PAGE), "some words\n\n## Head\n\nOne **two**| go on");
        assert_eq!(after("some |words", "<p>One</p><p><b>two</b></p>"), "some One\n\n**two**|words");
        assert_eq!(after("> |", PAGE), "> ## Head\n>\n> One **two**|");
        assert_eq!(after("end|", "<pre>one\ntwo</pre>"), "end\n\n```\none\ntwo\n```\n\n|");
    }

    #[test]
    fn a_list_goes_into_a_list() {
        assert_eq!(after("|", LIST), "- a\n    - b\n- c|");
        assert_eq!(after("- x\n- |", LIST), "- x\n- a\n    - b\n- c|");
        assert_eq!(after("- x|\n- y", LIST), "- xa\n    - b\n- c|\n- y");
        assert_eq!(after("- x\n    - |", LIST), "- x\n    - a\n        - b\n    - c|");
        assert_eq!(after("words\n|", LIST), "words\n\n- a\n    - b\n- c|");
        assert_eq!(after("- x\n|", LIST), "- x\n- a\n    - b\n- c|");
        assert_eq!(after("- x |y", "<p>One</p><p><b>two</b></p>"), "- x One\n\n  **two**|y");
        assert_eq!(after("- [ ] x|", "<p>One</p><p><b>two</b></p>"), "- [ ] xOne\n\n  **two**|");
    }

    fn copied(text: &str) -> Option<(String, bool)> {
        let from = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let to = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let (doc, an) = (Doc::from_text(&text), analyze_with(&text, true));
        whole(&doc, &an, doc.pos_of(from), doc.pos_of(to))
    }

    #[test]
    fn what_is_chosen_is_made_whole() {
        let some = |s: &str, alone: bool| Some((s.to_string(), alone));
        assert_eq!(copied("a **bo|ld wo|rds** b"), some("**ld wo**", true));
        assert_eq!(copied("a |b **bo|ld**"), some("b **bo**", true));
        assert_eq!(copied("# |Head|\n"), some("# Head", false));
        assert_eq!(copied("# He|ad|\n"), some("ad", true));
        assert_eq!(copied("- a\n    - |b\n    - c|"), some("- b\n- c", false));
        assert_eq!(copied("x\n```r\none\nt|wo\n```\nwor|ds"), some("```r\nwo\n```\nwor", false));
        // Code and a row's cells are words.
        assert_eq!(copied("```r\no|ne\ntw|o\n```"), None);
        assert_eq!(copied("```r\no|n|e\n```"), None);
        // Rows of a table keep their head.
        let text = "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n";
        let (doc, an) = (Doc::from_text(text), analyze_with(text, true));
        assert_eq!(whole(&doc, &an, Pos::new(2, 2), Pos::new(3, 4)), some(text.trim_end(), false));
        assert_eq!(whole(&doc, &an, Pos::new(3, 0), Pos::new(4, 0)), some("| a | b |\n| --- | --- |\n| 3 | 4 |", false));
        assert_eq!(whole(&doc, &an, Pos::new(2, 0), Pos::new(2, 9)), None);
    }
}
