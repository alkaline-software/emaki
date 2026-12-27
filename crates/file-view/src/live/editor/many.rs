//! Several carets in the text as it reads, with the keys and the ways of the
//! code editor's. One is the main one, `Editor::sel`, which the view follows, an
//! input method composes at and the tools go by; the others stand beside it here.
//!
//! What a key does at one caret is asked of each. A move is made at each in
//! turn. A change is asked for and not made (`Editor::asks`): each caret's
//! against the same text, which is read again once however many there are, and
//! then all of them at once, one step of undo (`gpui_base::input::together`).
//!
//! The others are held for one main selection and one text (`Many::beside`): a
//! press, a find or a tool that moves the one or changes the other, and knows
//! nothing of them, lets them go by that alone.

use std::ops::Range;

use gpui::{px, ClipboardItem, Context};
use gpui_base::input::{alike, pieced, pieces, together, CaretEdit, CARETS_MOST};

use super::super::layout::Row;
use super::super::lines::{Doc, Pos, Sel};
use super::{Cache, Editor, EditorEvent, Finder, FindOptions, Grain, Piece, Seek, Stop};

/// A caret, or a selection with one at its end: where it stands, the column it
/// keeps to under ↑ and ↓, and whether it is drawn at the start of the row under
/// a wrap.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Caret {
    pub sel: Sel,
    pub x: Option<f32>,
    pub lower: bool,
}

/// What one caret asks for, gathered while it is.
#[derive(Default)]
struct Asked {
    changes: Vec<(Range<usize>, String)>,
    /// What is selected after, in the text as these changes alone leave it, and
    /// whether the caret is at its start.
    select: Option<(Range<usize>, bool)>,
}

/// The carets beside the main one.
#[derive(Default)]
pub(super) struct Many {
    /// The last one put is the last.
    carets: Vec<Caret>,
    /// The same as ranges, in the text's order.
    ranges: Vec<(Pos, Pos)>,
    /// The main selection and the count of the text's changes they stand beside.
    beside: Option<(Sel, u64)>,
    /// A key is being done at each: what a move or a change does for one caret
    /// alone (a piece opened, the view around told) waits till all are done.
    pub among: bool,
    asked: Option<Asked>,
    /// The word carets took by themselves, whose others are words of their own.
    apart: Option<String>,
    /// While an input method composes at the main one, the others as they stood
    /// before.
    pub composing: Option<Vec<Caret>>,
    /// Where a column being dragged began, from the element's top left, and
    /// whether the pointer has gone from there.
    pub column: Option<(f32, f32, bool)>,
    /// What the change just made did, for what stands on the words to be carried
    /// over it: the count of the text's changes after it, and each stretch with
    /// how long it is now.
    pub made: Option<(u64, Vec<(Range<usize>, usize)>)>,
}

/// Carets with none over another: one that meets another goes into it, and the
/// one that was there first, the main one before all, stays. Two that only touch,
/// each with words selected, are two.
fn apart(all: Vec<Caret>) -> Vec<Caret> {
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| (all[i].sel.start(), all[i].sel.end()));
    let mut out: Vec<(usize, Caret)> = Vec::with_capacity(all.len());
    for i in order {
        let next = all[i];
        if let Some((first, last)) = out.last_mut() {
            let ((a, b), (c, d)) = (last.sel.range(), next.sel.range());
            if c < b || c == b && (a == b || c == d) {
                let kept = if i < *first { next } else { *last };
                let (from, to) = (a.min(c), b.max(d));
                let back = kept.sel.head < kept.sel.anchor;
                let sel = if back { Sel { anchor: to, head: from } } else { Sel { anchor: from, head: to } };
                *last = Caret { sel, ..if sel == kept.sel { kept } else { Caret::default() } };
                *first = i.min(*first);
                continue;
            }
        }
        out.push((i, next));
    }
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, caret)| caret).collect()
}

/// The places bytes of the text are at.
fn places(doc: &Doc) -> impl Fn(usize) -> Pos + '_ {
    let mut at = 0;
    let starts: Vec<usize> = doc
        .lines()
        .iter()
        .map(|line| {
            let start = at;
            at += line.len() + 1;
            start
        })
        .collect();
    move |byte| {
        let line = starts.partition_point(|s| *s <= byte).saturating_sub(1);
        doc.clamp(Pos::new(line, byte - starts.get(line).copied().unwrap_or(0)))
    }
}

/// What stands on some words carried over the changes a key made at several
/// carets: moved with its words, and gone where one touched it.
pub(super) fn carried_over<T: Clone>(on: &[(Range<usize>, T)], made: &[(Range<usize>, usize)]) -> Vec<(Range<usize>, T)> {
    let mut gone = vec![0isize; made.len() + 1];
    for (n, (range, len)) in made.iter().enumerate() {
        gone[n + 1] = gone[n] + *len as isize - range.len() as isize;
    }
    on.iter()
        .filter_map(|(r, what)| {
            let n = made.partition_point(|(m, _)| m.end < r.start);
            let free = made.get(n).is_none_or(|(m, _)| m.start > r.end);
            free.then(|| (r.start.saturating_add_signed(gone[n])..r.end.saturating_add_signed(gone[n]), what.clone()))
        })
        .collect()
}

impl Editor {
    // -- where they are ----------------------------------------------------------

    /// The carets beside the main one, the last put last.
    pub(super) fn others(&self) -> &[Caret] {
        if self.many.beside == Some((self.sel, self.doc.revision)) { &self.many.carets } else { &[] }
    }

    /// The same as ranges, in the text's order: what a layout reads.
    pub(super) fn other_ranges(&self) -> &[(Pos, Pos)] {
        if self.others().is_empty() { &[] } else { &self.many.ranges }
    }

    pub(super) fn is_many(&self) -> bool {
        !self.many.among && !self.others().is_empty()
    }

    /// Whether a caret, or what one has selected, is within a piece and not the
    /// whole of it: its lines are then as they are written. Shut, a piece is taken
    /// whole by what reaches into it, and a word found in a formula took the
    /// formula.
    fn within(&self, piece: &Piece, (a, b): (Pos, Pos)) -> bool {
        let (from, to) = (Pos::new(piece.first, 0), Pos::new(piece.last, self.doc.line(piece.last).len()));
        piece.stop.is_none() && from <= a && b <= to && (a == b || (a, b) != (from, to))
    }

    /// The same of the carets beside the main one.
    pub(super) fn others_in(&self, piece: &Piece) -> bool {
        let ranges = self.other_ranges();
        let n = ranges.partition_point(|(_, b)| b.line < piece.first);
        ranges[n..].iter().take_while(|(a, _)| a.line <= piece.last).any(|r| self.within(piece, *r))
    }

    /// The main caret, and the others after it.
    fn all_carets(&self) -> Vec<Caret> {
        let main = Caret { sel: self.sel, x: self.preferred_x, lower: self.lower.is_some() && self.lower == Some(self.sel.head) };
        std::iter::once(main).chain(self.others().iter().copied()).collect()
    }

    /// The carets put where these are, the first the main one.
    fn stand(&mut self, all: Vec<Caret>) {
        let mut all = apart(all).into_iter();
        let Some(main) = all.next() else { return };
        self.sel = main.sel;
        self.preferred_x = main.x;
        self.lower = (main.lower && main.sel.is_caret()).then_some(main.sel.head);
        self.beside(all.collect());
        if let Some(first) = self.pieces.iter().find(|p| self.is_many() && self.within(p, self.sel.range())).map(|p| p.first) {
            self.open_piece = Some(first);
        }
    }

    /// These beside the main caret as it stands now.
    pub(super) fn beside(&mut self, carets: Vec<Caret>) {
        self.many.ranges = carets.iter().map(|c| c.sel.range()).collect();
        self.many.ranges.sort();
        self.many.carets = carets;
        self.many.beside = Some((self.sel, self.doc.revision));
    }

    /// Back to the main one. Whether there were others.
    pub(super) fn one_caret(&mut self) -> bool {
        let were = self.is_many();
        self.many = Many { apart: self.many.apart.take(), ..Default::default() };
        were
    }

    /// Every selection in bytes of the text with whether its caret is at its
    /// start, the main one first.
    pub fn selections_bytes(&self) -> Vec<(Range<usize>, bool)> {
        self.all_carets().iter().map(|c| (self.bytes_of(c.sel), c.sel.head < c.sel.anchor)).collect()
    }

    /// The same put, the main one first. The view stays where it is.
    pub fn set_selections_bytes(&mut self, all: Vec<(Range<usize>, bool)>, cx: &mut Context<Self>) {
        let all = {
            let place = places(&self.doc);
            all.into_iter().map(|(r, back)| caret_on(&place, r, back)).collect()
        };
        self.stand(all);
        cx.notify();
    }

    fn bytes_of(&self, sel: Sel) -> Range<usize> {
        let at = |p: Pos| self.analysis.line_starts.get(p.line).map_or_else(|| self.doc.offset_of(p), |start| start + p.col);
        let (a, b) = sel.range();
        at(a)..at(b)
    }

    // -- a key at each -----------------------------------------------------------

    /// A move made at every caret.
    pub(super) fn at_each(&mut self, does: impl Fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) {
        if !self.is_many() {
            return does(self, cx);
        }
        let all = self.all_carets();
        self.many.among = true;
        let moved = all
            .into_iter()
            .map(|caret| {
                self.take_part(caret);
                does(self, cx);
                Caret { sel: self.sel, x: self.preferred_x, lower: self.lower == Some(self.sel.head) }
            })
            .collect();
        self.many.among = false;
        self.moved(moved, cx);
    }

    fn take_part(&mut self, caret: Caret) {
        self.sel = caret.sel;
        self.preferred_x = caret.x;
        self.lower = caret.lower.then_some(caret.sel.head);
    }

    fn moved(&mut self, all: Vec<Caret>, cx: &mut Context<Self>) {
        self.stand(all);
        if let Some(first) = self.shut_piece_at(self.sel.head.line).filter(|p| p.stop.is_none() && self.sel.is_caret()).map(|p| p.first) {
            self.open_piece = Some(first);
        }
        self.after_move(cx);
    }

    /// A change made at every caret, `does` told which it is in the text's order.
    /// `goes_on`: letters typed or erased one at a time, which make one step.
    pub(super) fn change_each(&mut self, goes_on: bool, does: impl Fn(&mut Self, usize, &mut Context<Self>), cx: &mut Context<Self>) {
        if !self.is_many() {
            return does(self, 0, cx);
        }
        if self.locked() {
            return;
        }
        let before = self.all_carets();
        let mut order: Vec<usize> = (0..before.len()).collect();
        order.sort_by_key(|&i| before[i].sel.start());
        let mut asked = vec![(0..0, None); before.len()];
        let mut back = vec![false; before.len()];
        self.many.among = true;
        for (nth, &i) in order.iter().enumerate() {
            self.take_part(before[i]);
            self.many.asked = Some(Asked::default());
            does(self, nth, cx);
            let Asked { mut changes, select } = self.many.asked.take().unwrap_or_default();
            changes.retain(|(range, with)| !(range.is_empty() && with.is_empty()));
            if changes.is_empty() {
                // A key that only moved the caret: to where it is now.
                asked[i] = (self.bytes_of(self.sel), None);
                back[i] = self.sel.head < self.sel.anchor;
                continue;
            }
            changes.sort_by_key(|(range, _)| (range.start, range.end));
            let end = || {
                let grew: isize = changes.iter().map(|(range, with)| with.len() as isize - range.len() as isize).sum();
                let last = changes.last().map_or(0, |(range, _)| range.end).saturating_add_signed(grew);
                (last..last, false)
            };
            let (select, reversed) = select.unwrap_or_else(end);
            back[i] = reversed;
            asked[i] = (self.bytes_of(before[i].sel), Some(CaretEdit { changes, select }));
        }
        self.many.among = false;
        self.take_part(before[0]);
        let made = together(asked);
        if made.edits.is_empty() {
            let all = {
                let place = places(&self.doc);
                made.carets.into_iter().zip(back).map(|(r, back)| caret_on(&place, r, back)).collect()
            };
            return self.moved(all, cx);
        }
        let changes = {
            let place = places(&self.doc);
            made.edits.iter().map(|(range, with)| (place(range.start), place(range.end), with.clone())).collect()
        };
        let spans = made.edits.iter().map(|(range, with)| (range.clone(), with.len())).collect();
        let others = before[1..].iter().map(|c| c.sel).collect();
        self.doc.replace_each(changes, (self.sel, others), goes_on);
        let all = {
            let place = places(&self.doc);
            made.carets.into_iter().zip(back).map(|(r, back)| caret_on(&place, r, back)).collect()
        };
        self.stand(all);
        self.many.made = Some((self.doc.revision, spans));
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        self.doc.end_with_others(self.others().iter().map(|c| c.sel).collect());
    }

    /// Whether a change is asked for one caret of several and not made: these
    /// bytes, and what is selected after, where it is not the end of what is put
    /// in.
    pub(super) fn asks(&mut self, changes: Vec<(Range<usize>, String)>, select: Option<(Range<usize>, bool)>) -> bool {
        let Some(asked) = self.many.asked.as_mut() else { return false };
        asked.changes.extend(changes);
        if select.is_some() {
            asked.select = select;
        }
        true
    }

    /// What is asked to be selected after.
    pub(super) fn asked_selected(&self) -> Option<Range<usize>> {
        self.many.asked.as_ref()?.select.as_ref().map(|(range, _)| range.clone())
    }

    /// The same of places.
    pub(super) fn asks_at(&mut self, changes: &[(Pos, Pos, String)], select: Option<(Range<usize>, bool)>) -> bool {
        if self.many.asked.is_none() {
            return false;
        }
        let changes = changes.iter().map(|(a, b, with)| (self.bytes_of(Sel { anchor: *a, head: *b }), with.clone())).collect();
        self.asks(changes, select)
    }

    /// Numbers a change put right moved what stands after them on their lines: the
    /// carets beside the main one, too.
    pub(super) fn others_moved(&mut self, others: Vec<Caret>, changes: &[(Pos, Pos, String)]) {
        if others.is_empty() {
            return;
        }
        let moved = |mut p: Pos| {
            for (from, to, text) in changes.iter().filter(|(from, ..)| from.line == p.line) {
                if p.col >= to.col {
                    p.col = p.col + text.len() - (to.col - from.col);
                }
            }
            p
        };
        self.beside(others.into_iter().map(|c| Caret { sel: Sel { anchor: moved(c.sel.anchor), head: moved(c.sel.head) }, ..c }).collect());
    }

    /// A step taken back or made again has the carets it had.
    pub(super) fn others_went(&mut self, others: Vec<Sel>) {
        if others.is_empty() {
            return;
        }
        let main = self.all_carets().remove(0);
        let others = others.into_iter().map(|s| Caret { sel: Sel { anchor: self.doc.clamp(s.anchor), head: self.doc.clamp(s.head) }, ..Default::default() });
        let all = std::iter::once(main).chain(others).collect();
        self.stand(all);
    }

    // -- what is typed -----------------------------------------------------------

    /// Words typed, or settled on by an input method, at every caret.
    pub(super) fn type_at_each(&mut self, range_utf16: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        self.drop_composed();
        // The accents a letter held offers, and a syllable written over the one
        // before it: in place of the same before each caret.
        if let Some(range) = range_utf16 {
            let (a, b) = (self.doc.pos_of_utf16(range.start), self.doc.pos_of_utf16(range.end));
            if (a, b) != self.sel.range() {
                let was = self.doc.slice(a, b);
                let same = |sel: &Sel| sel.is_caret() && self.doc.line(sel.head.line)[..sel.head.col].ends_with(&was);
                if b != self.sel.head || was.is_empty() || was.contains('\n') || !self.all_carets().iter().all(|c| same(&c.sel)) {
                    self.one_caret();
                    self.sel = Sel { anchor: a, head: b };
                    return self.insert(text, cx);
                }
                return self.change_each(
                    false,
                    |e, _, _| {
                        let at = e.sel.head;
                        e.asks_at(&[(Pos::new(at.line, at.col - was.len()), at, text.to_string())], None);
                    },
                    cx,
                );
            }
        }
        self.change_each(
            true,
            |e, _, cx| {
                if !e.surround(text, cx) {
                    e.insert(text, cx);
                }
            },
            cx,
        );
    }

    /// What an input method was composing taken out, and every caret where it was
    /// before.
    fn drop_composed(&mut self) {
        let Some(others) = self.many.composing.take() else { return };
        if self.marked.take().is_some() {
            if let Some((_, _, before)) = self.doc.unmake() {
                self.sel = before;
                self.reanalyze();
                self.text_changed();
            }
        }
        self.beside(others);
    }

    /// Before letters are composed at the main caret: the others as they stood
    /// before any were.
    pub(super) fn others_wait(&mut self) -> Vec<Caret> {
        self.many.composing.take().unwrap_or_else(|| self.others().to_vec())
    }

    /// Letters composed from `a` to `b` are now `text`: the others stay by their
    /// words, and have what is settled on.
    pub(super) fn others_stand_by(&mut self, others: Vec<Caret>, (a, b): (Pos, Pos), text: &str) {
        if others.is_empty() {
            return;
        }
        let lines = text.matches('\n').count();
        let last = text.rsplit('\n').next().unwrap_or("").len();
        let by = |p: Pos| {
            if p < b || p <= a {
                p
            } else if p.line == b.line {
                Pos::new(a.line + lines, p.col - b.col + last + if lines == 0 { a.col } else { 0 })
            } else {
                Pos::new(p.line + lines + a.line - b.line, p.col)
            }
        };
        if self.marked.is_some() {
            self.many.composing = Some(others.clone());
        }
        self.beside(others.into_iter().map(|c| Caret { sel: Sel { anchor: by(c.sel.anchor), head: by(c.sel.head) }, ..Default::default() }).collect());
    }

    /// Let go of as they stand, the letters composed are at every caret.
    pub(super) fn settle_composed(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((a, b)) = self.marked.filter(|_| self.many.composing.is_some()) else { return false };
        let text = self.doc.slice(a, b);
        self.type_at_each(None, &text, cx);
        true
    }

    // -- the clipboard -----------------------------------------------------------

    /// A line for each that has words selected, and which is whose.
    pub(super) fn copy_each(&self, cx: &mut Context<Self>) -> bool {
        let mut ranges: Vec<(Pos, Pos)> = self.all_carets().iter().map(|c| c.sel.range()).filter(|(a, b)| a != b).collect();
        ranges.sort();
        if ranges.is_empty() {
            return false;
        }
        let texts: Vec<String> = ranges.into_iter().map(|(a, b)| self.doc.slice(a, b)).collect();
        let (text, said) = pieced(&texts);
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(text, said));
        true
    }

    /// The clipboard at every caret: a piece to each, or a line, where they are as
    /// many, and else the whole of it.
    pub(super) fn paste_each(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) {
        let Some(text) = item.text().filter(|t| !t.is_empty()) else { return };
        let n = self.others().len() + 1;
        let plain = |t: &str| t.replace("\r\n", "\n").replace('\r', "\n");
        let given = pieces(&text, item.metadata()).filter(|given| given.len() == n).map(|given| given.iter().map(|t| plain(t)).collect::<Vec<_>>());
        let text = plain(&text);
        let given = given.or_else(|| {
            let lines: Vec<String> = text.split_terminator('\n').map(str::to_string).collect();
            (lines.len() == n).then_some(lines)
        });
        self.change_each(
            false,
            |e, nth, cx| {
                let words = given.as_ref().map_or(&text, |given| &given[nth]);
                if !e.link_to(words, cx) {
                    let words = e.set_among(words);
                    e.insert(&words, cx);
                }
            },
            cx,
        );
    }

    // -- one more ----------------------------------------------------------------

    /// One more caret, the view brought to it.
    fn put_caret(&mut self, caret: Caret, cx: &mut Context<Self>) {
        let mut all = self.all_carets();
        all.push(caret);
        self.stand(all);
        let (a, b) = caret.sel.range();
        self.seek = Seek::At(a, b);
        self.told(cx);
    }

    pub(super) fn told(&mut self, cx: &mut Context<Self>) {
        (self.fresh, self.placed) = (false, None);
        cx.emit(EditorEvent::Moved);
        self.kick_blink(cx);
        cx.notify();
    }

    /// ⌥ and a press: a caret there, or the one there gone, but for the last.
    pub(super) fn toggle_caret(&mut self, p: Pos, cx: &mut Context<Self>) {
        let mut all = self.all_carets();
        let there = |c: &Caret| {
            let (a, b) = c.sel.range();
            a <= p && p <= b
        };
        if !all.iter().any(there) {
            let caret = Caret { sel: Sel::caret(p), ..Default::default() };
            self.put_caret(caret, cx);
            // It is under the pointer.
            self.seek = Seek::Rest;
        } else if all.len() > 1 {
            all.retain(|c| !there(c));
            self.stand(all);
            self.told(cx);
        }
    }

    /// ⌥⌘↑ and ⌥⌘↓: a caret on the row over each, or under it.
    pub(super) fn caret_beside(&mut self, down: bool, cx: &mut Context<Self>) {
        let all = self.all_carets();
        self.many.among = true;
        let mut more = Vec::new();
        for caret in &all {
            self.take_part(Caret { sel: Sel::caret(caret.sel.head), ..*caret });
            self.vertical(down, false, cx);
            // Past the last row it goes to the row's end, which is no row more.
            let row = |p: Pos| self.caret_at(p).map_or(0., |at| at.y);
            if (row(self.sel.head) - row(caret.sel.head)).abs() > 0.5 {
                more.push(Caret { sel: self.sel, x: self.preferred_x, lower: self.lower == Some(self.sel.head) });
            }
        }
        self.many.among = false;
        let main = all[0];
        self.stand(all.into_iter().chain(more.iter().copied()).collect());
        // Its column is kept, for the next row.
        self.preferred_x = main.x;
        if let Some(last) = more.last() {
            self.seek = Seek::At(last.sel.head, last.sel.head);
        }
        self.told(cx);
    }

    /// Each caret with nothing selected takes the word it is in. Whether any did.
    fn take_words(&mut self) -> bool {
        let mut took = None;
        let mut all = self.all_carets();
        for caret in all.iter_mut().filter(|c| c.sel.is_caret()) {
            let p = caret.sel.head;
            let word = self.doc.word_at(p);
            let words = &self.doc.line(p.line)[word.clone()];
            if !words.trim().is_empty() {
                took = Some(words.to_string());
                *caret = Caret { sel: Sel { anchor: Pos::new(p.line, word.start), head: Pos::new(p.line, word.end) }, ..Default::default() };
            }
        }
        if took.is_none() {
            return false;
        }
        self.stand(all);
        self.many.apart = took;
        true
    }

    /// Every place these words are in what the text reads as, in bytes; or, where
    /// what is selected has marks in it, in the text as it is written.
    fn alike_in(&self, words: &str, here: &Range<usize>) -> Vec<Range<usize>> {
        let apart = self.many.apart.as_deref() == Some(words);
        let text = self.doc.text();
        let (reading, _) = self.reading();
        let options = FindOptions { case_insensitive: false, whole_word: false, regex: false };
        let read: std::collections::HashSet<usize> = Finder::new(words, options).find(&reading).into_iter().map(|f| f.source.start).collect();
        let shown = read.contains(&here.start);
        // Whether a word ends there is told in the text as it is written, where a
        // table's cells are apart.
        let found: Vec<Range<usize>> = alike(&text, words, apart).filter(|r| !shown || read.contains(&r.start)).collect();
        let stopped = |r: &Range<usize>| self.stop_at(self.analysis.line_starts.partition_point(|s| *s <= r.start).saturating_sub(1)).is_some();
        if self.pieces.iter().any(|p| p.stop.is_some()) { found.into_iter().filter(|r| !stopped(r)).collect() } else { found }
    }

    /// ⌘D: the word the caret is in, and pressed again the next place it is, with
    /// a caret there too; `skip`, in place of the last one.
    pub(super) fn select_next(&mut self, skip: bool, cx: &mut Context<Self>) {
        // ⌘G goes on with the same words.
        self.seek_selected();
        if self.take_words() {
            self.told(cx);
            return;
        }
        let all = self.all_carets();
        let Some(last) = all.last().map(|c| c.sel) else { return };
        let words = self.doc.slice(last.start(), last.end());
        if words.is_empty() {
            return;
        }
        let here = self.bytes_of(last);
        let mut taken: Vec<Range<usize>> = all.iter().map(|c| self.bytes_of(c.sel)).collect();
        taken.sort_by_key(|r| r.start);
        let free = |r: &&Range<usize>| taken.get(taken.partition_point(|t| t.end <= r.start)).is_none_or(|t| t.start >= r.end);
        let found = self.alike_in(&words, &here);
        let Some(next) = found.iter().filter(free).find(|r| r.start >= here.end).or_else(|| found.iter().find(free)) else { return };
        let sel = Sel { anchor: self.doc.pos_of(next.start), head: self.doc.pos_of(next.end) };
        if skip || all.len() >= CARETS_MOST {
            let mut all = all;
            all.pop();
            if all.is_empty() {
                self.sel = sel;
                self.preferred_x = None;
                self.seek = Seek::Caret;
                return self.told(cx);
            }
            self.stand(all);
        }
        self.put_caret(Caret { sel, ..Default::default() }, cx);
    }

    /// ⇧⌘L: a caret at every place the words selected are, or the word the caret
    /// is in. The view stays where it is.
    pub(super) fn select_alike(&mut self, cx: &mut Context<Self>) {
        self.seek_selected();
        self.take_words();
        let Some(last) = self.all_carets().last().map(|c| c.sel).filter(|s| !s.is_caret()) else { return };
        let here = self.bytes_of(last);
        let main = self.bytes_of(self.sel).start;
        let found = self.alike_in(&self.doc.slice(last.start(), last.end()), &here);
        let at = found.partition_point(|r| r.end <= main);
        self.take_places(found, at, cx);
    }

    /// Every match of the find selected, a caret at each, the main one at the one
    /// the find stands on. False where there is none.
    pub fn take_found(&mut self, cx: &mut Context<Self>) -> bool {
        let found: Vec<Range<usize>> = self.find.iter().map(|(a, b)| self.bytes_of(Sel { anchor: *a, head: *b })).collect();
        let any = !found.is_empty();
        self.take_places(found, self.find_at, cx);
        any
    }

    fn take_places(&mut self, found: Vec<Range<usize>>, main: usize, cx: &mut Context<Self>) {
        let main = main.min(found.len().saturating_sub(1));
        let first = main.saturating_sub(CARETS_MOST - 1);
        let mut all: Vec<Caret> = {
            let place = places(&self.doc);
            found.into_iter().skip(first).take(CARETS_MOST).map(|r| caret_on(&place, r, false)).collect()
        };
        if all.is_empty() {
            return;
        }
        // The rest in the text's order after it.
        let main = all.remove(main - first);
        all.insert(0, main);
        self.stand(all);
        self.seek = Seek::Chosen;
        self.told(cx);
    }

    // -- a column ----------------------------------------------------------------

    /// ⌥⇧ and a drag: on every row between the press and the pointer, what lies
    /// between them across, or a caret where they are one over the other. What is
    /// drawn over its lines, a rule and a cell that holds only one of the two have
    /// none.
    pub(super) fn column_to(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some((from_x, from_y, gone)) = self.many.column else { return };
        if !gone && (x - from_x).hypot(y - from_y) < 4. {
            return;
        }
        self.many.column = Some((from_x, from_y, true));
        let (top, foot) = (from_y.min(y).max(0.), from_y.max(y).max(0.));
        let mut rows: Vec<Caret> = Vec::new();
        {
            let cache: std::cell::Ref<Cache> = self.cache.borrow();
            if cache.entries.is_empty() || cache.tops.len() < cache.entries.len() {
                return;
            }
            for line in self.line_at(top, &cache)..=self.line_at(foot, &cache) {
                let entry = &cache.entries[line];
                if entry.height <= 0. || self.shut_piece_at(line).is_some() || self.stop_at(line).is_some() {
                    continue;
                }
                let at = cache.tops[line];
                let (first, tall, count) = match &*entry.row {
                    Row::Text(r) => (at + r.top_pad, r.flow.line_h, (r.flow.height / r.flow.line_h).round().max(1.) as usize),
                    Row::Table(_) => (at, entry.height, 1),
                    _ => continue,
                };
                for row in 0..count {
                    let (over, under) = (first + row as f32 * tall, first + (row + 1) as f32 * tall);
                    // The room over a heading is its first row's.
                    if under <= top || (if row == 0 { at } else { over }) > foot {
                        continue;
                    }
                    let place = |x: f32| self.pos_at(x, over + tall / 2., &cache).map(|p| self.past_marker(p));
                    let (Some(a), Some(b)) = (place(from_x), place(x)) else { continue };
                    if a.line != line || b.line != line || self.cell_of(a) != self.cell_of(b) {
                        continue;
                    }
                    rows.push(Caret { sel: Sel { anchor: a, head: b }, ..Default::default() });
                }
            }
        }
        // The row the drag began in has the main one.
        if y < from_y {
            rows.reverse();
        }
        if rows.is_empty() {
            return;
        }
        rows.truncate(CARETS_MOST);
        self.pressed_link = None;
        self.stand(rows);
        self.told(cx);
    }

    /// Where a press with ⌥ held puts a caret: the place in the words, or in the
    /// source of what is drawn over its lines. None where no caret stands.
    pub(super) fn caret_place_at(&self, x: f32, y: f32, at: gpui::Point<gpui::Pixels>) -> Option<Pos> {
        let p = self.pos_at(x, y, &self.cache.borrow())?;
        if self.stop_at(p.line).is_some() {
            return None;
        }
        match self.shut_piece_at(p.line) {
            Some(piece) => Some(self.drawn_place(piece, at).unwrap_or(Pos::new(piece.first, 0))),
            None => Some(self.past_marker(p)),
        }
    }

    /// Out of what no caret of several rests on, a picture, a file in a frame, a
    /// card: on past it or back over it, or where it was.
    pub(super) fn past_whole(&self, p: Pos, from: Pos) -> Pos {
        let on = p >= from;
        let whole = |l: usize| self.stop_at(l).is_some_and(|(_, stop)| stop == Stop::Whole);
        let mut line = p.line;
        while whole(line) {
            let next = if on { Some(line + 1).filter(|l| *l < self.doc.line_count()) } else { line.checked_sub(1) };
            let Some(next) = next else { return from };
            line = next;
        }
        if line == p.line { p } else if on { Pos::new(line, self.floor(line)) } else { Pos::new(line, self.doc.line(line).len()) }
    }

    /// A press that a drag makes a column of.
    pub(super) fn begin_column(&mut self, x: f32, y: f32, p: Pos) {
        self.many.column = Some((x, y, false));
        self.drag = Some((Grain::Char, p, p));
    }

    /// The bars of the carets beside the main one, from the element's top left.
    pub(super) fn other_bars(&self) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let seen = self.view.map(|(view, _)| (f32::from(view.top() - self.origin.y) - 100., f32::from(view.bottom() - self.origin.y) + 100.));
        // Told by its line whether one is out of sight, before its place in it is
        // looked for.
        let near = |c: &&Caret| {
            let cache = self.cache.borrow();
            let line = c.sel.head.line;
            seen.is_none_or(|(top, foot)| cache.tops.get(line).is_some_and(|y| *y < foot) && cache.tops.get(line + 1).is_none_or(|y| *y > top))
        };
        self.others()
            .iter()
            .filter(|c| c.sel.is_caret())
            .filter(near)
            .filter_map(|c| Some((c.sel.head, self.caret_at_as(c.sel.head, c.lower)?)))
            .filter(|(p, at)| seen.is_none_or(|(top, foot)| at.y + at.h > top && at.y < foot) && self.table_shows(p.line, at.x))
            .map(|(_, at)| gpui::Bounds::new(gpui::point(px(at.x), px(at.bar_y)), gpui::size(px(super::CARET_W), px(at.bar_h))))
            .collect()
    }
}

fn caret_on(place: &impl Fn(usize) -> Pos, r: Range<usize>, back: bool) -> Caret {
    let (a, b) = (place(r.start), place(r.end));
    Caret { sel: if back { Sel { anchor: b, head: a } } else { Sel { anchor: a, head: b } }, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn at(line: usize, a: usize, b: usize) -> Caret {
        Caret { sel: Sel { anchor: Pos::new(line, a), head: Pos::new(line, b) }, ..Default::default() }
    }

    #[test]
    fn carets_that_meet_are_one_and_the_main_one_stays() {
        // The main one stands after another it meets, and keeps its way.
        assert_eq!(apart(vec![at(0, 9, 4), at(1, 0, 0), at(0, 2, 6)]), vec![at(0, 9, 2), at(1, 0, 0)]);
        // A caret at a selection's edge is in it; two selections that touch are two.
        assert_eq!(apart(vec![at(0, 0, 3), at(0, 3, 3)]), vec![at(0, 0, 3)]);
        assert_eq!(apart(vec![at(0, 0, 3), at(0, 3, 6)]).len(), 2);
        assert_eq!(apart(vec![at(0, 5, 5), at(0, 5, 5)]).len(), 1);
    }

    #[test]
    fn a_byte_is_found_where_it_stands() {
        let doc = Doc::from_text("ab\n\n世界");
        let place = places(&doc);
        assert_eq!([0, 2, 3, 4, 7, 10].map(&place), [Pos::new(0, 0), Pos::new(0, 2), Pos::new(1, 0), Pos::new(2, 0), Pos::new(2, 3), Pos::new(2, 6)]);
        assert_eq!(place(99), Pos::new(2, 6));
    }

    #[test]
    fn a_mark_is_carried_between_two_changes() {
        // "one two three" with an x put after each word.
        let made = [(3..3, 1), (7..7, 1), (13..13, 1)];
        assert_eq!(carried_over(&[(4..6, 'a'), (8..11, 'b'), (0..3, 'c'), (8..13, 'd')], &made), vec![(5..7, 'a'), (10..13, 'b')]);
    }
}
