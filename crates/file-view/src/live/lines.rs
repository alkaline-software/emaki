//! A text as the editor holds it: lines, a place in them, a selection,
//! and the edits made to it, each one step of undo. From the note editor's
//! `lines.rs`.
//!
//! The text is lines, not one string, since everything the editor does
//! is by the line: lay one out, draw one, find the one under the
//! pointer. A place is a line and a byte offset in it (`Pos`); the
//! offset is always on a character's boundary, and the caret steps by
//! grapheme, so a flag or a composed character is one step.

use std::ops::Range;
use std::time::{Duration, Instant};

use file_core::merge;
use gpui_base::words;
use unicode_segmentation::UnicodeSegmentation as _;

/// A place in the text: a line, and a byte offset in that line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// What is selected: from the anchor, where it began, to the head,
/// where the caret is. Equal, it is a caret.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sel {
    pub anchor: Pos,
    pub head: Pos,
}

impl Sel {
    pub const fn caret(at: Pos) -> Self {
        Self { anchor: at, head: at }
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }

    /// The selection in order: its start and its end.
    pub fn range(&self) -> (Pos, Pos) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    pub fn start(&self) -> Pos {
        self.range().0
    }

    pub fn end(&self) -> Pos {
        self.range().1
    }
}

/// One piece of a step: what was taken out at `from`, and what was put in.
#[derive(Clone, Debug)]
pub struct Part {
    pub from: Pos,
    pub removed: String,
    pub inserted: String,
}

/// One step of undo: one piece for typing, several for a change made in
/// many places at once (a list renumbered), applied from the last place
/// to the first so each place stays where it was.
#[derive(Clone, Debug)]
pub struct Edit {
    pub parts: Vec<Part>,
    pub sel_before: Sel,
    pub sel_after: Sel,
    /// The carets beside the main one, before it and after it (`editor/many.rs`).
    others_before: Vec<Sel>,
    others_after: Vec<Sel>,
    at: Instant,
    /// Made by someone else, on another device or by another program: no step
    /// of this hand's, and what lies under it was made on another text.
    foreign: bool,
}

/// Stretches of a text, by its bytes, and what goes in the place of each.
type Changes = Vec<(Range<usize>, String)>;

/// Typing within this long of the last keystroke joins the same step.
const COALESCE: Duration = Duration::from_millis(900);

#[derive(Clone, Debug)]
pub struct Doc {
    lines: Vec<String>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Counts up at every change, so a cache keyed on it knows the text moved.
    pub revision: u64,
}

impl Default for Doc {
    fn default() -> Self {
        Self::from_text("")
    }
}

impl Doc {
    /// The text as lines. Windows' line ends are read as plain ones; the
    /// text is given back with plain ones.
    pub fn from_text(text: &str) -> Self {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        Self { lines: text.split('\n').map(str::to_string).collect(), undo: Vec::new(), redo: Vec::new(), revision: 0 }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    #[allow(dead_code)] // the text as lines, for a walk over all of them
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map(String::as_str).unwrap_or("")
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn end(&self) -> Pos {
        let last = self.lines.len() - 1;
        Pos::new(last, self.lines[last].len())
    }

    /// The text from `a` to `b`, in order.
    pub fn slice(&self, a: Pos, b: Pos) -> String {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if a.line == b.line {
            return self.line(a.line)[a.col..b.col].to_string();
        }
        let mut out = self.line(a.line)[a.col..].to_string();
        for i in a.line + 1..b.line {
            out.push('\n');
            out.push_str(self.line(i));
        }
        out.push('\n');
        out.push_str(&self.line(b.line)[..b.col]);
        out
    }

    /// A place held to the text and to a character's boundary.
    pub fn clamp(&self, p: Pos) -> Pos {
        let line = p.line.min(self.lines.len() - 1);
        let text = &self.lines[line];
        let mut col = p.col.min(text.len());
        while col > 0 && !text.is_char_boundary(col) {
            col -= 1;
        }
        Pos::new(line, col)
    }

    // -- places ---------------------------------------------------------------

    /// The byte offset of a place in the whole text, lines joined by one byte.
    pub fn offset_of(&self, p: Pos) -> usize {
        self.lines[..p.line].iter().map(|l| l.len() + 1).sum::<usize>() + p.col
    }

    /// The place at a byte offset in the whole text.
    pub fn pos_of(&self, offset: usize) -> Pos {
        let mut left = offset;
        for (i, l) in self.lines.iter().enumerate() {
            if left <= l.len() {
                return self.clamp(Pos::new(i, left));
            }
            left -= l.len() + 1;
        }
        self.end()
    }

    /// The places at many offsets, one after another down the text: each is looked
    /// for from the last one's line. From the text's start each time, a letter found
    /// two hundred thousand times in a long one kept its window waiting.
    pub fn places(&self) -> impl FnMut(usize) -> Pos + '_ {
        let (mut line, mut start) = (0, 0);
        move |offset| {
            if offset < start {
                (line, start) = (0, 0);
            }
            while offset > start + self.lines[line].len() {
                if line + 1 == self.lines.len() {
                    return self.end();
                }
                start += self.lines[line].len() + 1;
                line += 1;
            }
            self.clamp(Pos::new(line, offset - start))
        }
    }

    /// The offset of a place in UTF-16 units, as an input method counts.
    pub fn utf16_of(&self, p: Pos) -> usize {
        let p = self.clamp(p);
        self.lines[..p.line].iter().map(|l| l.encode_utf16().count() + 1).sum::<usize>() + self.lines[p.line][..p.col].encode_utf16().count()
    }

    /// The place at an offset in UTF-16 units.
    pub fn pos_of_utf16(&self, offset: usize) -> Pos {
        let mut left = offset;
        for (i, l) in self.lines.iter().enumerate() {
            let units = l.encode_utf16().count();
            if left <= units {
                let mut col = 0;
                let mut seen = 0;
                for (at, ch) in l.char_indices() {
                    if seen >= left {
                        col = at;
                        break;
                    }
                    seen += ch.len_utf16();
                    col = at + ch.len_utf8();
                }
                return Pos::new(i, col);
            }
            left -= units + 1;
        }
        self.end()
    }

    pub fn utf16_len(&self) -> usize {
        self.utf16_of(self.end())
    }

    /// One grapheme on from `p`, over a line's end to the next line.
    pub fn next_grapheme(&self, p: Pos) -> Pos {
        let text = self.line(p.line);
        if p.col >= text.len() {
            return if p.line + 1 < self.lines.len() { Pos::new(p.line + 1, 0) } else { p };
        }
        let step = text[p.col..].graphemes(true).next().map_or(1, str::len);
        Pos::new(p.line, p.col + step)
    }

    /// One grapheme back from `p`, over a line's start to the line before.
    pub fn prev_grapheme(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return if p.line > 0 { Pos::new(p.line - 1, self.line(p.line - 1).len()) } else { p };
        }
        let text = self.line(p.line);
        let step = text[..p.col].graphemes(true).next_back().map_or(1, str::len);
        Pos::new(p.line, p.col - step)
    }

    /// The start of the word before `p`, as ⌥← finds it: back over what is
    /// no word, then over the word. What a word is, here and everywhere
    /// else, is `gpui_base::words`.
    pub fn word_left(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return self.prev_grapheme(p);
        }
        let text = self.line(p.line);
        let (mut at, mut col) = (p.col, words::left(text, p.col));
        while col == at && at > 0 {
            at = self.prev_grapheme(Pos::new(p.line, at)).col;
            col = words::left(text, at);
        }
        Pos::new(p.line, col)
    }

    /// The end of the word after `p`, as ⌥→ finds it.
    pub fn word_right(&self, p: Pos) -> Pos {
        let text = self.line(p.line);
        if p.col >= text.len() {
            return self.next_grapheme(p);
        }
        let (mut at, mut col) = (p.col, words::right(text, p.col));
        while col == at && at < text.len() {
            at = self.next_grapheme(Pos::new(p.line, at)).col;
            col = words::right(text, at);
        }
        Pos::new(p.line, col)
    }

    /// The word under `p`, for a double click.
    pub fn word_at(&self, p: Pos) -> Range<usize> {
        let text = self.line(p.line);
        words::around(text, p.col.min(text.len()))
    }

    // -- edits ----------------------------------------------------------------

    /// `text` put in place of what is between `from` and `to`, as one
    /// step of undo, or joined to the step before when it is typing that
    /// goes on where the last typing stopped. Returns where the new text ends.
    pub fn replace(&mut self, from: Pos, to: Pos, text: &str, sel_before: Sel) -> Pos {
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        let removed = self.slice(from, to);
        if removed.is_empty() && text.is_empty() {
            return from;
        }
        let end = self.splice(from, to, text);
        self.redo.clear();
        self.revision += 1;
        let sel_after = Sel::caret(end);
        let now = Instant::now();
        if let Some(last) = self.undo.last_mut().filter(|e| e.parts.len() == 1 && !e.foreign) {
            let part = &mut last.parts[0];
            let typing = removed.is_empty() && !text.contains('\n') && text.chars().count() == 1 && part.removed.is_empty() && !part.inserted.is_empty();
            let last_end = end_of(part.from, &part.inserted);
            // A word begun after a space is a step of its own, or a paragraph
            // typed at one go went at one press.
            let word = part.inserted.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace);
            if typing && !word && last_end == from && now.duration_since(last.at) < COALESCE {
                part.inserted.push_str(text);
                last.sel_after = sel_after;
                last.others_after.clear();
                last.at = now;
                return end;
            }
            let erasing = text.is_empty() && !removed.contains('\n') && removed.chars().count() == 1 && part.inserted.is_empty() && !part.removed.is_empty();
            if erasing && (to == part.from || from == part.from) && now.duration_since(last.at) < COALESCE {
                // ⌦ takes what is after the caret, ⌫ what is before it.
                if from == part.from {
                    part.removed.push_str(&removed);
                } else {
                    part.removed.insert_str(0, &removed);
                }
                part.from = from;
                last.sel_after = sel_after;
                last.others_after.clear();
                last.at = now;
                return end;
            }
        }
        self.undo.push(Edit { parts: vec![Part { from, removed, inserted: text.to_string() }], sel_before, sel_after, others_before: Vec::new(), others_after: Vec::new(), at: now, foreign: false });
        end
    }

    /// Several changes as one step: each `(from, to, text)` in the text as
    /// it is now, applied from the last to the first. The selection after
    /// is the caller's.
    pub fn replace_many(&mut self, mut changes: Vec<(Pos, Pos, String)>, sel_before: Sel, sel_after: Sel) {
        if changes.is_empty() {
            return;
        }
        changes.sort_by(|a, b| b.0.cmp(&a.0));
        let mut parts = Vec::with_capacity(changes.len());
        for (from, to, text) in changes {
            let (from, to) = if from <= to { (from, to) } else { (to, from) };
            let removed = self.slice(from, to);
            self.splice(from, to, &text);
            parts.push(Part { from, removed, inserted: text });
        }
        self.redo.clear();
        self.revision += 1;
        self.undo.push(Edit { parts, sel_before, sel_after, others_before: Vec::new(), others_after: Vec::new(), at: Instant::now() - COALESCE, foreign: false });
    }

    /// A change at each of several carets, `(from, to, text)` in the text as it is
    /// now, as one step: with `goes_on` one letter typed or erased at each, which
    /// joins the step before where that did the same at the same places. The
    /// carets before it are the main one and the others; those after it are the
    /// caller's to say (`end_with`, `end_with_others`).
    pub fn replace_each(&mut self, mut changes: Vec<(Pos, Pos, String)>, (sel_before, others_before): (Sel, Vec<Sel>), goes_on: bool) {
        if changes.is_empty() {
            return;
        }
        changes.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
        let mut parts = Vec::with_capacity(changes.len());
        for (from, to, text) in changes {
            let removed = self.slice(from, to);
            self.splice(from, to, &text);
            parts.push(Part { from, removed, inserted: text });
        }
        self.redo.clear();
        self.revision += 1;
        let now = Instant::now();
        let parts = match self.undo.last_mut().filter(|last| goes_on && !last.foreign && now.duration_since(last.at) < COALESCE).map(|last| (went_on(&mut last.parts, &parts), last)) {
            Some((true, last)) => {
                last.at = now;
                return;
            }
            _ => parts,
        };
        let at = if goes_on { now } else { now - COALESCE };
        self.undo.push(Edit { parts, sel_before, sel_after: sel_before, others_before, others_after: Vec::new(), at, foreign: false });
    }

    /// More changes to the step just made, in the text as it is now, so
    /// one ⌘Z takes back both (a list numbered again after a line in it).
    pub fn replace_with_last(&mut self, changes: Vec<(Pos, Pos, String)>, sel_after: Sel) {
        let Some(mut last) = self.undo.pop() else { return };
        self.replace_many(changes, last.sel_before, sel_after);
        if let Some(more) = self.undo.pop() {
            last.parts.extend(more.parts);
            last.sel_after = sel_after;
            last.at = more.at;
        }
        self.undo.push(last);
    }

    /// The text spliced, with no step of undo made: the undo and redo
    /// use it to go back and forth.
    fn splice(&mut self, from: Pos, to: Pos, text: &str) -> Pos {
        let head = self.lines[from.line][..from.col].to_string();
        let tail = self.lines[to.line][to.col..].to_string();
        let mut new_lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let end_col = new_lines.last().map_or(0, String::len) + if new_lines.len() == 1 { head.len() } else { 0 };
        let end_line = from.line + new_lines.len() - 1;
        new_lines[0].insert_str(0, &head);
        new_lines.last_mut().unwrap().push_str(&tail);
        self.lines.splice(from.line..=to.line, new_lines);
        Pos::new(end_line, end_col)
    }

    pub fn can_undo(&self) -> bool {
        self.undo.iter().any(|e| !e.foreign)
    }

    pub fn can_redo(&self) -> bool {
        self.redo.iter().any(|e| !e.foreign)
    }

    /// The parts were applied from the last place to the first, so they are
    /// taken back from the first to the last.
    fn unapply(&mut self, e: &Edit) {
        for p in e.parts.iter().rev() {
            let to = end_of(p.from, &p.inserted);
            self.splice(p.from, to, &p.removed);
        }
    }

    fn apply(&mut self, e: &Edit) {
        for p in &e.parts {
            let to = end_of(p.from, &p.removed);
            self.splice(p.from, to, &p.inserted);
        }
    }

    /// The text made into another, as a step on neither list yet.
    fn turned_into(&mut self, text: &str, foreign: bool) -> (Edit, Changes) {
        let changes = merge::edits(&self.text(), text);
        let mut place = self.places();
        let mut parts: Vec<Part> = changes
            .iter()
            .map(|(r, with)| {
                let (from, to) = (place(r.start), place(r.end));
                Part { from, removed: self.slice(from, to), inserted: with.clone() }
            })
            .collect();
        parts.reverse();
        drop(place);
        let e = Edit { parts, sel_before: Sel::default(), sel_after: Sel::default(), others_before: Vec::new(), others_after: Vec::new(), at: Instant::now() - COALESCE, foreign };
        self.apply(&e);
        (e, changes)
    }

    /// Another text for this one, which someone else wrote. It is no step of
    /// undo: what was typed here is taken back from under it (`undo`). What
    /// changed, by the bytes of the text as it was.
    pub fn take_foreign(&mut self, text: &str) -> Changes {
        let was = self.text();
        // Several in a row are one, on either list.
        for list in [true, false] {
            let steps = if list { &mut self.undo } else { &mut self.redo };
            let last = steps.pop_if(|e| e.foreign);
            if steps.is_empty() {
                continue;
            }
            if let Some(last) = last {
                self.unapply(&last);
            }
            let (e, _) = self.turned_into(text, true);
            if list { &mut self.undo } else { &mut self.redo }.push(e.clone());
            // Both lists begin from the text as it was.
            self.unapply(&e);
            self.turned_into(&was, true);
        }
        let (_, changes) = self.turned_into(text, true);
        self.revision += 1;
        changes
    }

    /// The last step of a list taken back, or done again, from under what
    /// someone else wrote since: the text without it, with theirs still in.
    fn from_under(&mut self, back: bool) -> Option<Sel> {
        let steps = if back { &mut self.undo } else { &mut self.redo };
        let own = steps.iter().rposition(|e| !e.foreign)?;
        let theirs = steps.split_off(own + 1);
        let mine = steps.pop()?;
        let now = self.text();
        theirs.iter().rev().for_each(|e| self.unapply(e));
        let with = self.text();
        if back { self.unapply(&mine) } else { self.apply(&mine) };
        let without = self.text();
        let next = merge::without(&with, &without, &now);
        let sel = if back { mine.sel_before } else { mine.sel_after };
        let sel = (self.offset_of(sel.anchor), self.offset_of(sel.head));
        let (under, changes) = self.turned_into(&next, true);
        let sel = Sel { anchor: self.pos_of(merge::carried(sel.0, &changes)), head: self.pos_of(merge::carried(sel.1, &changes)) };
        // The step itself, as it is on the text with theirs in it.
        let (mut own, _) = self.turned_into(&now, false);
        let end = own.parts.first().map_or(sel, |p| Sel::caret(end_of(p.from, &p.inserted)));
        self.unapply(&own);
        if !back {
            (own, _) = self.turned_back(&now, &next);
        }
        (own.sel_before, own.sel_after) = if back { (sel, end) } else { (end, sel) };
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if !from.is_empty() && !under.parts.is_empty() {
            from.push(under);
        }
        // One of theirs that undid it already leaves nothing to do again.
        if !own.parts.is_empty() {
            to.push(own);
        }
        self.revision += 1;
        Some(sel)
    }

    /// The step from `was` to `now`, the text being `now` before and after.
    fn turned_back(&mut self, was: &str, now: &str) -> (Edit, Changes) {
        self.turned_into(was, false);
        self.turned_into(now, false)
    }

    /// Take the last step back. The selection to show after it.
    pub fn undo(&mut self) -> Option<Sel> {
        if self.undo.last()?.foreign {
            return self.from_under(true);
        }
        let e = self.undo.pop()?;
        self.unapply(&e);
        self.revision += 1;
        let sel = e.sel_before;
        self.redo.push(e);
        Some(sel)
    }

    pub fn redo(&mut self) -> Option<Sel> {
        if self.redo.last()?.foreign {
            return self.from_under(false);
        }
        let e = self.redo.pop()?;
        self.apply(&e);
        self.revision += 1;
        let sel = e.sel_after;
        self.undo.push(e);
        Some(sel)
    }

    /// The last step unmade and forgotten, where it was one change: what it
    /// was made on, from where to where, and the selection before it.
    pub fn unmake(&mut self) -> Option<(Pos, Pos, Sel)> {
        let e = self.undo.pop_if(|e| e.parts.len() == 1 && !e.foreign)?;
        let p = &e.parts[0];
        self.splice(p.from, end_of(p.from, &p.inserted), &p.removed);
        self.revision += 1;
        Some((p.from, end_of(p.from, &p.removed), e.sel_before))
    }

    /// The selection the last step leaves, for one known only once it is made.
    pub fn end_with(&mut self, sel: Sel) {
        if let Some(last) = self.undo.last_mut() {
            last.sel_after = sel;
        }
    }

    /// The carets beside it that the last step leaves.
    pub fn end_with_others(&mut self, others: Vec<Sel>) {
        if let Some(last) = self.undo.last_mut() {
            last.others_after = others;
        }
    }

    /// The carets beside the main one that a step just taken back (`undone`), or
    /// just made again, had.
    pub fn others_there(&self, undone: bool) -> Vec<Sel> {
        let step = if undone { self.redo.last().map(|e| &e.others_before) } else { self.undo.last().map(|e| &e.others_after) };
        step.cloned().unwrap_or_default()
    }

    /// A step that is not typing: the next keystroke begins a new one.
    pub fn end_step(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.at = Instant::now() - COALESCE;
        }
    }
}

/// Whether these changes go on where the ones before them ended, each a letter
/// typed after the last one there, or one erased beside it, and if so they are
/// joined to them. Both are from the text's last place to its first, each made in
/// the text those before it in the list left.
fn went_on(last: &mut [Part], now: &[Part]) -> bool {
    if last.len() != now.len() || last.iter().chain(now).any(|p| p.inserted.contains('\n') || p.removed.contains('\n')) {
        return false;
    }
    // Where each of the ones before ended, once those over it on its line had
    // grown it or shrunk it.
    let mut ends = vec![Pos::default(); last.len()];
    let (mut line, mut by) = (usize::MAX, 0isize);
    for (n, part) in last.iter().enumerate().rev() {
        if part.from.line != line {
            (line, by) = (part.from.line, 0);
        }
        ends[n] = Pos::new(line, (part.from.col + part.inserted.len()).saturating_add_signed(by));
        by += part.inserted.len() as isize - part.removed.len() as isize;
    }
    let one = |s: &str| s.chars().count() == 1;
    let types = |(was, p, end): (&Part, &Part, &Pos)| was.removed.is_empty() && p.removed.is_empty() && one(&p.inserted) && !was.inserted.is_empty() && p.from == *end && (!was.inserted.ends_with(char::is_whitespace) || p.inserted.starts_with(char::is_whitespace));
    let erases = |(was, p, end): (&Part, &Part, &Pos)| was.inserted.is_empty() && p.inserted.is_empty() && one(&p.removed) && !was.removed.is_empty() && p.from.line == end.line && (p.from.col + p.removed.len() == end.col || p.from.col == end.col);
    let each = || last.iter().zip(now).zip(&ends).map(|((was, p), end)| (was, p, end));
    if !each().all(types) && !each().all(erases) {
        return false;
    }
    for ((was, p), end) in last.iter_mut().zip(now).zip(&ends) {
        if !p.inserted.is_empty() {
            was.inserted.push_str(&p.inserted);
        } else if p.from == *end {
            was.removed.push_str(&p.removed);
        } else {
            was.removed.insert_str(0, &p.removed);
            was.from.col -= p.removed.len();
        }
    }
    true
}

/// Where `text` put in at `from` ends.
fn end_of(from: Pos, text: &str) -> Pos {
    match text.rsplit_once('\n') {
        Some((head, last)) => Pos::new(from.line + head.matches('\n').count() + 1, last.len()),
        None => Pos::new(from.line, from.col + text.len()),
    }
}

/// Whether a line opens as a list's item does.
pub(crate) fn begins_item(line: &str) -> bool {
    list_line(line).is_some()
}

/// Whether a line opens as a list's item or a quote's line does.
pub(crate) fn begins_block(line: &str) -> bool {
    let quote = quote_line(line);
    quote.is_some() || list_line(line).is_some() || line.trim_start().starts_with("+ ")
}

/// A line's list item, if it is one: its indentation, its marker as
/// written ("- ", "1. ", "- [ ] "), and what kind it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListLine {
    pub indent: String,
    pub marker: String,
    pub kind: ListKind,
    /// The text after the marker.
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Ordered(u64),
    Task(bool),
}

/// The list item a line is, read as markdown reads it: up to three spaces
/// or tabs, a bullet or a number with a dot or a bracket, a space, and
/// for a task a box.
pub fn list_line(text: &str) -> Option<ListLine> {
    let indent_len = text.len() - text.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = text.split_at(indent_len);
    let (marker_end, kind) = if let Some(after) = rest.strip_prefix(['-', '*', '+']) {
        if !after.starts_with(' ') && !after.is_empty() {
            return None;
        }
        let task = after.get(1..4).and_then(|b| match b {
            "[ ]" => Some(false),
            "[x]" | "[X]" => Some(true),
            _ => None,
        });
        match task {
            Some(done) if after.len() == 4 || after.as_bytes().get(4) == Some(&b' ') => (1 + 4 + usize::from(after.len() > 4), ListKind::Task(done)),
            _ => (1 + usize::from(!after.is_empty()), ListKind::Bullet),
        }
    } else {
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let after = &rest[digits..];
        if !(after.starts_with('.') || after.starts_with(')')) {
            return None;
        }
        let after = &after[1..];
        if !after.starts_with(' ') && !after.is_empty() {
            return None;
        }
        (digits + 1 + usize::from(!after.is_empty()), ListKind::Ordered(rest[..digits].parse().unwrap_or(1)))
    };
    Some(ListLine { indent: indent.to_string(), marker: rest[..marker_end].to_string(), kind, body: rest[marker_end..].to_string() })
}

/// The marker the next line of a list takes: the same bullet, the next
/// number, an empty box.
pub fn next_marker(item: &ListLine) -> String {
    match item.kind {
        ListKind::Bullet => item.marker.clone(),
        ListKind::Task(_) => {
            let bullet = item.marker.chars().next().unwrap_or('-');
            format!("{bullet} [ ] ")
        }
        ListKind::Ordered(n) => {
            let sep = if item.marker.contains(')') { ')' } else { '.' };
            format!("{}{sep} ", n + 1)
        }
    }
}

/// The depth of a quote line: its leading `>` marks, with the spaces
/// between, and where its own text begins.
pub fn quote_line(text: &str) -> Option<(usize, usize)> {
    let mut depth = 0;
    let mut at = 0;
    let bytes = text.as_bytes();
    loop {
        while at < bytes.len() && bytes[at] == b' ' && at < 3 + depth * 2 {
            at += 1;
        }
        if at < bytes.len() && bytes[at] == b'>' {
            depth += 1;
            at += 1;
            if at < bytes.len() && bytes[at] == b' ' {
                at += 1;
            }
        } else {
            break;
        }
    }
    (depth > 0).then_some((depth, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another device's words are not this hand's to take back: ⌘Z goes to
    /// what was typed here under them, and ⌘⇧Z has it again.
    #[test]
    fn undo_takes_back_ones_own_words_and_leaves_the_others() {
        let mut doc = Doc::from_text("one\ntwo\nthree");
        let type_in = |doc: &mut Doc, at: Pos, text: &str| {
            doc.end_step();
            doc.replace(at, at, text, Sel::caret(at));
        };
        type_in(&mut doc, Pos::new(0, 3), " mine");
        type_in(&mut doc, Pos::new(1, 3), " again");
        doc.take_foreign("zero\none mine\ntwo again\nthree theirs");
        doc.take_foreign("zero\none mine, theirs\ntwo again\nthree theirs");
        let sel = doc.undo().unwrap();
        assert_eq!(doc.text(), "zero\none mine, theirs\ntwo\nthree theirs");
        assert_eq!(sel.head, Pos::new(2, 3));
        // Theirs come again between two steps back.
        doc.take_foreign("zero\none mine, theirs\ntwo\nthree theirs!");
        doc.undo().unwrap();
        assert_eq!(doc.text(), "zero\none, theirs\ntwo\nthree theirs!");
        assert!(doc.undo().is_none() && !doc.can_undo());
        assert_eq!(doc.text(), "zero\none, theirs\ntwo\nthree theirs!");
        doc.redo().unwrap();
        assert_eq!(doc.text(), "zero\none mine, theirs\ntwo\nthree theirs!");
        doc.redo().unwrap();
        assert_eq!(doc.text(), "zero\none mine, theirs\ntwo again\nthree theirs!");
        assert!(doc.redo().is_none());
        doc.undo().unwrap();
        doc.undo().unwrap();
        assert_eq!(doc.text(), "zero\none, theirs\ntwo\nthree theirs!");
        // A text of theirs with nothing typed here leaves nothing to take back.
        let mut doc = Doc::from_text("a");
        doc.take_foreign("a\nb");
        assert!(!doc.can_undo() && doc.undo().is_none());
    }

    /// Whatever is typed, taken back, done again and taken in, in any order,
    /// the text and the steps stay in step.
    #[test]
    fn steps_hold_through_any_order_of_ones_own_and_the_others() {
        let mut seed = 7u64;
        let mut roll = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n.max(1)
        };
        for _ in 0..300 {
            let mut doc = Doc::from_text("one two\nthree four\n\nfive");
            for n in 0..30 {
                let line = roll(doc.line_count());
                let words = doc.line(line).split(' ').next().map_or(0, str::len);
                let at = Pos::new(line, if roll(2) == 0 { words } else { doc.line(line).len() });
                match roll(5) {
                    0 | 1 => {
                        doc.end_step();
                        doc.replace(at, at, &format!(" m{n}"), Sel::caret(at));
                    }
                    2 => {
                        let mut lines: Vec<String> = doc.lines().to_vec();
                        lines[line] = format!("t{n} {}", lines[line]);
                        doc.take_foreign(&lines.join("\n"));
                        assert_eq!(doc.text(), lines.join("\n"));
                    }
                    3 => {
                        let theirs = |doc: &Doc| doc.text().split_whitespace().filter(|w| w.starts_with('t') && w[1..].parse::<usize>().is_ok()).count();
                        let had = theirs(&doc);
                        let sel = doc.undo();
                        assert_eq!(theirs(&doc), had, "{}", doc.text());
                        if let Some(sel) = sel {
                            assert!(sel.head.line < doc.line_count() && sel.head.col <= doc.line(sel.head.line).len());
                        }
                    }
                    _ => {
                        let _ = doc.redo();
                    }
                }
            }
            while doc.undo().is_some() {}
            assert!(!doc.text().split_whitespace().any(|w| w.starts_with('m') && w[1..].parse::<usize>().is_ok()), "{}", doc.text());
        }
    }

    #[test]
    fn edits_splice_lines_and_come_back_in_order() {
        let mut d = Doc::from_text("one\ntwo\nthree");
        let sel = Sel::caret(Pos::new(1, 1));
        let end = d.replace(Pos::new(1, 1), Pos::new(1, 1), "X\nY", sel);
        assert_eq!(d.text(), "one\ntX\nYwo\nthree");
        assert_eq!(end, Pos::new(2, 1));
        let end = d.replace(Pos::new(0, 1), Pos::new(2, 1), "", sel);
        assert_eq!(d.text(), "owo\nthree");
        assert_eq!(end, Pos::new(0, 1));
        assert_eq!(d.undo(), Some(sel));
        assert_eq!(d.text(), "one\ntX\nYwo\nthree");
        assert!(d.undo().is_some());
        assert_eq!(d.text(), "one\ntwo\nthree");
        assert!(d.undo().is_none());
        assert!(d.redo().is_some());
        assert_eq!(d.text(), "one\ntX\nYwo\nthree");
    }

    /// The same put in, or a letter erased, before each place.
    fn at_each(d: &mut Doc, at: &[(usize, usize)], put: &str, back: usize) {
        let changes = at.iter().map(|&(l, c)| (Pos::new(l, c - back), Pos::new(l, c), put.to_string())).collect();
        let place = |&(l, c): &(usize, usize)| Sel::caret(Pos::new(l, c));
        d.replace_each(changes, (place(&at[0]), at[1..].iter().map(place).collect()), true);
    }

    #[test]
    fn letters_at_several_carets_are_one_step() {
        let mut d = Doc::from_text("a b\nc");
        // Two on one line: the second has gone by what the first put in.
        at_each(&mut d, &[(0, 1), (0, 3), (1, 1)], "x", 0);
        at_each(&mut d, &[(0, 2), (0, 5), (1, 2)], "y", 0);
        d.end_with_others(vec![Sel::caret(Pos::new(0, 7))]);
        assert_eq!(d.text(), "axy bxy\ncxy");
        assert_eq!(d.undo(), Some(Sel::caret(Pos::new(0, 1))));
        assert_eq!(d.text(), "a b\nc");
        assert_eq!(d.others_there(true), [Pos::new(0, 3), Pos::new(1, 1)].map(Sel::caret));
        assert!(!d.can_undo() && d.redo().is_some());
        assert_eq!((d.text(), d.others_there(false).len()), ("axy bxy\ncxy".into(), 1));
        // Erased again is a step of its own, one for both letters.
        at_each(&mut d, &[(0, 3), (0, 7), (1, 3)], "", 1);
        at_each(&mut d, &[(0, 2), (0, 5), (1, 2)], "", 1);
        assert_eq!(d.text(), "a b\nc");
        d.undo();
        assert_eq!(d.text(), "axy bxy\ncxy");
        // Letters put in elsewhere, or at fewer places, are another step.
        at_each(&mut d, &[(0, 0), (1, 0)], "z", 0);
        at_each(&mut d, &[(0, 2), (1, 2)], "z", 0);
        d.undo();
        assert_eq!(d.text(), "zaxy bxy\nzcxy");
    }

    #[test]
    fn a_change_that_follows_another_is_taken_back_with_it() {
        let mut d = Doc::from_text("1. a\n2. b");
        let was = Sel::caret(Pos::new(0, 4));
        let end = d.replace(Pos::new(0, 4), Pos::new(0, 4), "\n2. ", was);
        d.replace_with_last(vec![(Pos::new(2, 0), Pos::new(2, 1), "3".into())], Sel::caret(end));
        assert_eq!(d.text(), "1. a\n2. \n3. b");
        assert_eq!(d.undo(), Some(was));
        assert_eq!(d.text(), "1. a\n2. b");
        assert!(!d.can_undo());
        assert_eq!(d.redo(), Some(Sel::caret(end)));
        assert_eq!(d.text(), "1. a\n2. \n3. b");
    }

    #[test]
    fn a_step_unmade_leaves_nothing_to_take_back() {
        let mut d = Doc::from_text("a word");
        let sel = Sel { anchor: Pos::new(0, 2), head: Pos::new(0, 6) };
        d.replace(Pos::new(0, 2), Pos::new(0, 6), "ni", sel);
        assert_eq!(d.unmake(), Some((Pos::new(0, 2), Pos::new(0, 6), sel)));
        assert_eq!((d.text().as_str(), d.can_undo()), ("a word", false));
        // Nothing for nothing is no step.
        d.replace(Pos::new(0, 1), Pos::new(0, 1), "", sel);
        assert!(!d.can_undo());
    }

    #[test]
    fn typing_is_one_step_and_a_pause_begins_another() {
        let mut d = Doc::from_text("");
        let mut at = Pos::default();
        for c in ["a", "b", "c"] {
            at = d.replace(at, at, c, Sel::caret(at));
        }
        d.end_step();
        d.replace(at, at, "d", Sel::caret(at));
        assert_eq!(d.text(), "abcd");
        d.undo();
        assert_eq!(d.text(), "abc");
        d.undo();
        assert_eq!(d.text(), "");
        // Erasing joins too.
        let mut d = Doc::from_text("abc");
        let mut at = Pos::new(0, 3);
        for _ in 0..2 {
            let from = d.prev_grapheme(at);
            at = d.replace(from, at, "", Sel::caret(at));
        }
        assert_eq!(d.text(), "a");
        d.undo();
        assert_eq!(d.text(), "abc");
    }

    #[test]
    fn many_changes_are_one_step() {
        let mut d = Doc::from_text("1. a\n3. b\n7. c");
        let sel = Sel::caret(Pos::new(0, 0));
        d.replace_many(vec![(Pos::new(1, 0), Pos::new(1, 1), "2".into()), (Pos::new(2, 0), Pos::new(2, 1), "3".into())], sel, sel);
        assert_eq!(d.text(), "1. a\n2. b\n3. c");
        assert_eq!(d.undo(), Some(sel));
        assert_eq!(d.text(), "1. a\n3. b\n7. c");
        assert!(d.redo().is_some());
        assert_eq!(d.text(), "1. a\n2. b\n3. c");
    }

    #[test]
    fn places_step_by_grapheme_and_count_in_utf16() {
        let d = Doc::from_text("héllo 🇫🇷x\nnext");
        let p = d.next_grapheme(Pos::new(0, 7));
        assert_eq!(p, Pos::new(0, 15), "the flag is one step");
        assert_eq!(d.prev_grapheme(p), Pos::new(0, 7));
        assert_eq!(d.next_grapheme(Pos::new(0, 16)), Pos::new(1, 0));
        assert_eq!(d.prev_grapheme(Pos::new(1, 0)), Pos::new(0, 16));
        assert_eq!(d.utf16_of(Pos::new(0, 15)), 10);
        assert_eq!(d.pos_of_utf16(10), Pos::new(0, 15));
        assert_eq!(d.pos_of_utf16(12), Pos::new(1, 0));
        assert_eq!(d.utf16_len(), 16);
        assert_eq!(d.offset_of(Pos::new(1, 2)), 19);
        assert_eq!(d.pos_of(19), Pos::new(1, 2));
    }

    #[test]
    fn many_places_are_those_found_one_by_one() {
        let d = Doc::from_text("first\n\nthe sécond line\nlast");
        let mut at = d.places();
        for offset in (0..40).chain([3, 9, 0, 27]) {
            assert_eq!(at(offset), d.pos_of(offset), "{offset}");
        }
    }

    #[test]
    fn words_are_found_as_the_keys_find_them() {
        let d = Doc::from_text("  some words_here, more");
        assert_eq!(d.word_left(Pos::new(0, 6)), Pos::new(0, 2));
        assert_eq!(d.word_left(Pos::new(0, 23)), Pos::new(0, 19));
        assert_eq!(d.word_right(Pos::new(0, 0)), Pos::new(0, 6));
        assert_eq!(d.word_right(Pos::new(0, 6)), Pos::new(0, 17));
        assert_eq!(d.word_at(Pos::new(0, 9)), 7..17);
    }

    #[test]
    fn words_of_chinese_and_japanese_are_found_with_no_space_between_them() {
        // Every stop of ⌥← from the end and of ⌥→ from the start, as the
        // pieces between them.
        let stops = |text: &str| {
            let d = Doc::from_text(text);
            let (mut left, mut p) = (Vec::new(), Pos::new(0, text.len()));
            while p.col > 0 {
                let q = d.word_left(p);
                left.insert(0, text[q.col..p.col].to_string());
                p = q;
            }
            let (mut right, mut p) = (Vec::new(), Pos::new(0, 0));
            while p.col < text.len() {
                let q = d.word_right(p);
                right.push(text[p.col..q.col].to_string());
                p = q;
            }
            (left.join("|"), right.join("|"))
        };
        // Words the Mac's tokenizer and ICU's dictionary both find.
        let same = |s: &str| (s.to_string(), s.to_string());
        assert_eq!(stops("比较严重的问题"), same("比较|严重|的|问题"));
        assert_eq!(stops("日本語の文章"), if cfg!(target_os = "macos") { same("日本|語|の|文章") } else { same("日本語|の|文章") });
        // 上用 is one word to some versions of macOS.
        assert_eq!(stops("在Folio用foo_bar中文"), same("在|Folio|用|foo_bar|中文"));
        assert_eq!(stops("中文，问题 test"), ("中文，|问题 |test".into(), "中文|，问题| test".into()));
        assert_eq!(stops("don't 문장을"), ("don't |문장을".into(), "don't| 문장을".into()));
        assert_eq!(stops("foo.bar 3.14"), ("foo.|bar |3.14".into(), "foo|.bar| 3.14".into()));

        // From inside a word, its own ends.
        let d = Doc::from_text("比较严重的问题");
        assert_eq!(d.word_left(Pos::new(0, 9)), Pos::new(0, 6));
        assert_eq!(d.word_right(Pos::new(0, 9)), Pos::new(0, 12));
        assert_eq!(d.word_at(Pos::new(0, 9)), 6..12);
        assert_eq!(d.word_at(Pos::new(0, 6)), 6..12);
        assert_eq!(d.word_at(Pos::new(0, 21)), 15..21);
    }

    #[test]
    fn list_lines_are_read_and_continued() {
        let l = list_line("  - [ ] a task").unwrap();
        assert_eq!((l.indent.as_str(), l.marker.as_str(), l.kind, l.body.as_str()), ("  ", "- [ ] ", ListKind::Task(false), "a task"));
        assert_eq!(next_marker(&l), "- [ ] ");
        let l = list_line("3) three").unwrap();
        assert_eq!((l.marker.as_str(), l.kind), ("3) ", ListKind::Ordered(3)));
        assert_eq!(next_marker(&l), "4) ");
        assert_eq!(list_line("* ").unwrap().kind, ListKind::Bullet);
        assert_eq!(list_line("-").unwrap().marker, "-");
        assert!(list_line("-not a list").is_none());
        assert!(list_line("1.5 not a list").is_none());
        assert_eq!(quote_line("> > deep"), Some((2, 4)));
        assert_eq!(quote_line(">plain"), Some((1, 1)));
        assert_eq!(quote_line("plain"), None);
    }
}
