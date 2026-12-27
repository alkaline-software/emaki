//! A piece that is one thing to the caret, as a block is in Craft: a picture, a
//! file in a frame, a card. The view around draws it and says so
//! (`Stop::Whole`); its line is never shown as it is written.
//!
//! A press on it selects its line whole, and so does a caret that comes to rest
//! there, by a key, an undo or an edit that made the line one. ⌫ and ⌦ then take
//! it out, ⌘C copies it, ↩ opens a line under it, and what is typed or pasted
//! goes on a line of its own under it, since one letter would take a picture
//! out of the text. In a file just opened, whose caret stands at its first line,
//! nothing is ringed, and the first ⌫ takes it.

use std::ops::Range;

use gpui::{Context, Pixels, Point, Window};

use super::super::lines::{Pos, Sel};
use super::{Editor, Stop};

impl Editor {
    /// Whether a line is one thing.
    pub(super) fn whole_line(&self, line: usize) -> bool {
        self.pieces.iter().any(|p| p.stop == Some(Stop::Whole) && p.first == line) && line < self.doc.line_count() && !self.doc.line(line).trim().is_empty()
    }

    /// The whole of a line, as a selection.
    fn whole_sel(&self, line: usize) -> Sel {
        Sel { anchor: Pos::new(line, 0), head: self.foot_of(line) }
    }

    fn foot_of(&self, line: usize) -> Pos {
        Pos::new(line, self.doc.line(line).len())
    }

    /// The line of the one that is selected, when it is and nothing else.
    pub fn picked(&self) -> Option<usize> {
        let (a, b) = self.sel.range();
        (a.line == b.line && a.col == 0 && b.col > 0 && b.col == self.doc.line(a.line).len() && self.whole_line(a.line)).then_some(a.line)
    }

    /// The one on a line selected, the keyboard to the editor, or where it is
    /// with `keep`: a press in a frame, which has keys of its own.
    pub fn pick(&mut self, line: usize, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.whole_line(line) {
            return;
        }
        self.sel = self.whole_sel(line);
        self.fresh = false;
        self.preferred_x = None;
        if !keep {
            self.keep_quiet();
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// A stretch of the text selected and in the upper part of the view, with
    /// the keyboard here: one of these there as the one thing it is.
    pub fn show_place(&mut self, at: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.find_on = false;
        self.sel = Sel { anchor: self.doc.pos_of(at.start), head: self.doc.pos_of(at.end) };
        self.fresh = false;
        // Of a stretch inside one its whole line is taken.
        let (a, b) = self.sel.range();
        if a.line == b.line && self.whole_line(a.line) {
            self.sel = self.whole_sel(a.line);
        }
        self.preferred_x = None;
        self.placed = Some(std::time::Instant::now());
        self.seek = super::Seek::Place;
        window.focus(&self.focus, cx);
        cx.emit(super::EditorEvent::Moved);
        cx.notify();
    }

    /// The caret to a place, with the keyboard.
    pub(crate) fn caret_to(&mut self, at: Pos, window: &mut Window, cx: &mut Context<Self>) {
        self.sel = Sel::caret(self.doc.clamp(at));
        window.focus(&self.focus, cx);
        self.after_move(cx);
    }

    /// A caret come to rest on one selects it.
    pub(super) fn hold_whole(&mut self) {
        if self.sel.is_caret() && !self.is_many() && self.whole_line(self.sel.head.line) {
            self.sel = self.whole_sel(self.sel.head.line);
        }
    }

    /// Before words go in: with one selected a line under it is opened, and
    /// they go there. Whether it was.
    pub(super) fn under_whole(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(line) = self.picked().filter(|_| !self.many.among) else { return false };
        let end = self.foot_of(line);
        self.doc.end_step();
        self.doc.replace(end, end, "\n", self.sel);
        self.sel = Sel::caret(Pos::new(line + 1, 0));
        self.marked = None;
        // A change of its own, so the letter after it is one letter typed, and
        // has its capital.
        self.after_edit(cx);
        true
    }

    /// ↩ with one selected: a line under it, the caret on it.
    pub(super) fn whole_enter(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.under_whole(cx) {
            return false;
        }
        self.doc.end_step();
        true
    }

    /// ← and → with one selected: the end of the line over it, the start of the
    /// one under.
    pub(super) fn leave_whole(&self, back: bool) -> Option<Pos> {
        let line = self.picked()?;
        Some(match back {
            true => line.checked_sub(1).map_or(Pos::default(), |l| self.foot_of(l)),
            false if line + 1 < self.doc.line_count() => Pos::new(line + 1, 0),
            false => self.foot_of(line),
        })
    }

    /// ⌫ and, `on`, ⌦: one selected is taken out; from the line beside one it
    /// is selected, and that line goes where it is empty. Whether it was one of
    /// these.
    pub(super) fn whole_erase(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        // Of several carets, one beside it stays where it is.
        if self.many.among {
            let at = self.sel.head;
            let beside = if on { Some(at.line + 1).filter(|_| at.col == self.doc.line(at.line).len()) } else { at.line.checked_sub(1).filter(|_| at.col == 0) };
            return self.sel.is_caret() && beside.is_some_and(|l| self.whole_line(l));
        }
        if let Some(line) = self.picked() {
            // One nobody took yet is not ringed, and is taken first.
            if self.fresh {
                self.after_move(cx);
            } else {
                self.take_out(line, cx);
            }
            return true;
        }
        let at = self.sel.head;
        let edge = if on { at.col == self.doc.line(at.line).len() } else { at.col == 0 };
        if !self.sel.is_caret() || !edge {
            return false;
        }
        let beside = if on { Some(at.line + 1) } else { at.line.checked_sub(1) };
        let Some(line) = beside.filter(|l| self.whole_line(*l)) else { return false };
        if self.doc.line(at.line).is_empty() {
            let (from, to) = if on { (at, Pos::new(line, 0)) } else { (self.foot_of(line), at) };
            self.doc.replace(from, to, "", self.sel);
            // Up by the line that went, where that was over it.
            let line = if on { at.line } else { line };
            self.sel = self.whole_sel(line);
            self.after_edit(cx);
        } else {
            self.sel = self.whole_sel(line);
            self.after_move(cx);
        }
        true
    }

    /// The one on a line taken out of the text, one step of undo; of two empty
    /// lines round it one stays. The caret goes to the end of the line over it.
    pub fn take_out(&mut self, line: usize, cx: &mut Context<Self>) {
        if self.locked() || line >= self.doc.line_count() {
            return;
        }
        let n = self.doc.line_count();
        let blank = |l: usize| self.doc.line(l).trim().is_empty();
        let last = if line > 0 && line + 1 < n && blank(line - 1) && blank(line + 1) { line + 1 } else { line };
        let (from, to) = match line.checked_sub(1) {
            _ if last + 1 < n => (Pos::new(line, 0), Pos::new(last + 1, 0)),
            Some(over) => (self.foot_of(over), self.foot_of(last)),
            None => (Pos::default(), self.foot_of(last)),
        };
        self.doc.end_step();
        self.doc.replace(from, to, "", self.sel);
        let caret = line.checked_sub(1).map_or(Pos::default(), |l| self.foot_of(l));
        self.sel = Sel::caret(self.doc.clamp(caret));
        self.after_edit(cx);
        self.doc.end_step();
    }

    /// A line written anew where it stands, the room before it and after it kept,
    /// one step of undo. The one on it stays selected.
    pub fn write_line(&mut self, line: usize, with: &str, cx: &mut Context<Self>) {
        if self.locked() || line >= self.doc.line_count() {
            return;
        }
        let text = self.doc.line(line);
        let (lead, end) = (text.len() - text.trim_start().len(), text.trim_end().len());
        if text.get(lead..end) == Some(with) {
            return;
        }
        let whole = self.picked() == Some(line);
        let start = self.doc.offset_of(Pos::new(line, 0));
        self.apply_edits(vec![(start + lead..start + end, with.to_string())], cx);
        if whole {
            self.sel = self.whole_sel(line);
        }
    }

    /// The line a line goes on from the one before it (a piece's first), for a
    /// view that holds one by its place.
    pub fn line_text(&self, line: usize) -> Option<&str> {
        (line < self.doc.line_count()).then(|| self.doc.line(line))
    }

    /// Where a press beside one puts the caret, level with it and off it: the
    /// nearest line that is none, over it from its upper half and under it from
    /// its lower.
    pub(super) fn beside_whole(&self, line: usize, y: f32) -> Pos {
        let over = {
            let cache = self.cache.borrow();
            let (top, tall) = (cache.tops.get(line).copied().unwrap_or(0.), cache.entries.get(line).map_or(0., |e| e.height));
            y < top + tall / 2.
        };
        let before = (0..line).rev().find(|l| !self.whole_line(*l)).map(|l| self.foot_of(l));
        let after = (line + 1..self.doc.line_count()).find(|l| !self.whole_line(*l)).map(|l| Pos::new(l, 0));
        let (first, then) = if over { (before, after) } else { (after, before) };
        first.or(then).unwrap_or_default()
    }

    /// Where a file held over the text would come in, from the element's top:
    /// under the line the pointer is on, or in an empty one's place. None over a
    /// table, whose cell takes it as words.
    pub fn lands_at(&self, at: Point<Pixels>) -> Option<Pixels> {
        let place = self.offset_at(at).map(|b| self.doc.pos_of(b))?;
        if self.cell_of(place).is_some() {
            return None;
        }
        let cache = self.cache.borrow();
        let last = self.analysis.code_block_at(place.line).map_or(place.line, |b| b.last);
        let (top, tall) = (*cache.tops.get(last)?, cache.entries.get(last)?.height);
        let blank = self.doc.line(last).trim().is_empty();
        Some(self.origin.y + gpui::px(if blank { top + tall / 2. } else { top + tall }))
    }

    /// The caret put where a file let go at a point goes in.
    pub fn land(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.offset_at(at).map(|b| self.doc.pos_of(b)) else { return };
        window.focus(&self.focus, cx);
        self.sel = Sel::caret(if self.whole_line(place.line) { self.foot_of(place.line) } else { place });
        self.after_move(cx);
    }

    /// The lines of the things there are, for the view around that draws them.
    pub fn whole_lines(&self) -> Vec<usize> {
        self.pieces.iter().filter(|p| p.stop == Some(Stop::Whole)).map(|p| p.first).collect()
    }

    /// Where a line begins in the text, and its bytes.
    pub fn line_bytes(&self, line: usize) -> Range<usize> {
        let from = self.doc.offset_of(Pos::new(line, 0));
        from..from + self.doc.line(line).len()
    }
}
