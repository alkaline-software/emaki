//! Studio: several carets at once, past what upstream has (a caret put with the
//! pointer, over or under, a column dragged, what is typed at each): the next
//! place the same words are and every one, and a change of an application's own
//! made for each caret, all of them one step of undo.

use std::ops::Range;

use gpui::{Context, Window};
use sum_tree::Bias;

use super::{
    InputBaseState, InputModeKind, RopeExt as _, cursor::CursorSelection, pairs::Typed, search::has_whole_word_boundaries,
    state::{ColumnarPoint, LINE_TAKEN}, undo_manager::EditIntent,
};

/// How many carets there are at most, as VS Code has it: where a word is in a
/// text more often than that, these are the first of them.
pub const CARETS_MOST: usize = 10_000;

/// What the clipboard says of itself where each caret gave it a piece: how long
/// each is, one line break between them.
const PIECES: &str = "studio-carets:";

/// What one caret asks for: these bytes become these words, in the text's order
/// and none over another, and then this is selected, in the text as it would be
/// with these changes and no others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaretEdit {
    pub changes: Vec<(Range<usize>, String)>,
    pub select: Range<usize>,
}

impl CaretEdit {
    /// One change.
    pub fn one(range: Range<usize>, with: String, select: Range<usize>) -> Self {
        CaretEdit { changes: vec![(range, with)], select }
    }
}

/// The changes of several carets made fit to be made as one, and where each
/// caret stands after them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Together {
    /// In the text's order, in the text as it was, none over another.
    pub edits: Vec<(Range<usize>, String)>,
    /// One for each that asked, in the order they asked in.
    pub carets: Vec<Range<usize>>,
}

/// Several carets' changes as one. Each is where the caret stands and what it
/// asks for, if anything. Two that ask for the same get it once, two that erase
/// over each other erase it all, and of any other two the later in the text goes
/// without.
pub fn together(asked: Vec<(Range<usize>, Option<CaretEdit>)>) -> Together {
    // Every change, with whose it is and which of theirs.
    let mut order: Vec<(usize, usize, &Range<usize>, &String)> = asked
        .iter()
        .enumerate()
        .flat_map(|(i, (_, edit))| edit.iter().flat_map(move |edit| edit.changes.iter().enumerate().map(move |(n, (range, with))| (i, n, range, with))))
        .collect();
    order.sort_by_key(|(_, _, range, _)| (range.start, range.end));
    let mut edits: Vec<(Range<usize>, String)> = Vec::with_capacity(order.len());
    // The change each one's own went into.
    let mut own: Vec<Vec<Option<usize>>> = asked.iter().map(|(_, edit)| vec![None; edit.as_ref().map_or(0, |edit| edit.changes.len())]).collect();
    for (i, n, range, with) in order {
        match edits.last_mut() {
            Some((last, put)) if last == range && put == with => {}
            Some((last, put)) if range.start < last.end => {
                if !(put.is_empty() && with.is_empty()) {
                    continue;
                }
                last.end = last.end.max(range.end);
            }
            _ => edits.push((range.clone(), with.clone())),
        }
        own[i][n] = Some(edits.len() - 1);
    }
    // How far what stands after the first n changes has gone.
    let mut gone = vec![0isize; edits.len() + 1];
    for (n, (range, with)) in edits.iter().enumerate() {
        gone[n + 1] = gone[n] + with.len() as isize - range.len() as isize;
    }
    let at = |n: usize| edits[n].0.start.saturating_add_signed(gone[n]);
    let carried = |place: usize| {
        let n = edits.partition_point(|(range, _)| range.start < place);
        match n.checked_sub(1).map(|n| (n, &edits[n])) {
            Some((n, (range, with))) if place < range.end => at(n) + with.len(),
            _ => place.saturating_add_signed(gone[n]),
        }
    };
    let carets = asked
        .iter()
        .zip(&own)
        .map(|((stands, edit), own)| {
            let Some(edit) = edit.as_ref().filter(|_| own.iter().any(Option::is_some)) else { return carried(stands.start)..carried(stands.end) };
            let place = |p: usize| {
                let mut by = 0isize;
                for ((range, with), n) in edit.changes.iter().zip(own) {
                    let from = range.start.saturating_add_signed(by);
                    if p < from {
                        break;
                    }
                    if p <= from + with.len() {
                        // Erased along with another's, it is where that begins.
                        return n.map_or(carried(range.start), |n| at(n) + (p - from).min(edits[n].1.len()));
                    }
                    by += with.len() as isize - range.len() as isize;
                }
                carried(p.saturating_add_signed(-by))
            };
            place(edit.select.start)..place(edit.select.end)
        })
        .collect();
    Together { edits, carets }
}

/// Every place the words are in a text, by their letters as they are written;
/// `apart`, where they stand as words of their own.
pub fn alike<'a>(text: &'a str, words: &'a str, apart: bool) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(words).filter(|_| !words.is_empty()).map(|(at, found)| at..at + found.len()).filter(move |range| !apart || has_whole_word_boundaries(text, range))
}

/// The next place the words are after a byte of the text, round its end, that
/// none of `taken` (in the text's order) is over.
pub fn next_alike(text: &str, words: &str, apart: bool, after: usize, taken: &[Range<usize>]) -> Option<Range<usize>> {
    let free = |range: &Range<usize>| {
        let n = taken.partition_point(|t| t.end <= range.start);
        taken.get(n).is_none_or(|t| t.start >= range.end)
    };
    let mut first = None;
    for range in alike(text, words, apart).filter(free) {
        if range.start >= after {
            return Some(range);
        }
        first.get_or_insert(range);
    }
    first
}

/// The clipboard's words as each caret gave them, where it says so and they are
/// still these.
pub fn pieces(text: &str, said: Option<&String>) -> Option<Vec<String>> {
    let lens: Vec<usize> = said?.strip_prefix(PIECES)?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    let (mut out, mut at) = (Vec::with_capacity(lens.len()), 0);
    for (n, len) in lens.into_iter().enumerate() {
        if n > 0 {
            at += text.get(at..)?.starts_with('\n').then_some(1)?;
        }
        out.push(text.get(at..at.checked_add(len)?)?.to_string());
        at += len;
    }
    (at == text.len()).then_some(out)
}

/// Each caret's words for the clipboard, a line for each, and what is said of
/// them (`pieces`).
pub fn pieced(texts: &[String]) -> (String, String) {
    let lens: Vec<String> = texts.iter().map(|t| t.len().to_string()).collect();
    (texts.join("\n"), format!("{PIECES}{}", lens.join(",")))
}

/// How many cells a character takes: two for one of Chinese, Japanese or Korean
/// and for a picture, none for a mark put on the one before it.
fn cells(c: char) -> usize {
    match c as u32 {
        0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF01..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1FAFF | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

fn cells_from(at: usize, c: char, tab: usize) -> usize {
    if c == '\t' { tab - at % tab } else { cells(c) }
}

/// The cell a byte of a row stands at.
fn cell_of(row: &str, byte: usize, tab: usize) -> usize {
    row.char_indices().take_while(|(i, _)| *i < byte).fold(0, |at, (_, c)| at + cells_from(at, c, tab))
}

/// The byte of a row nearest a cell of it, the row's end past its last.
fn byte_at(row: &str, cell: usize, tab: usize) -> usize {
    let mut at = 0;
    for (i, c) in row.char_indices() {
        let wide = cells_from(at, c, tab);
        if at + wide.div_ceil(2) > cell {
            return i;
        }
        at += wide;
    }
    row.len()
}

impl<M: InputModeKind> InputBaseState<M> {
    /// How many carets there are.
    pub fn caret_count(&self) -> usize {
        self.selections.len()
    }

    /// The carets in the text's order, but the one the view follows first.
    fn carets_in_order(&mut self) -> Vec<CursorSelection> {
        let mut carets: Vec<CursorSelection> = self.selections.iter().copied().collect();
        carets[1..].sort_by_key(|sel| sel.start);
        carets
    }

    /// A caret put at a place, or the one there taken away, but for the last.
    pub fn toggle_caret_at(&mut self, offset: usize, cx: &mut Context<Self>) {
        let there = |sel: &CursorSelection| sel.contains(offset) || sel.cursor_offset() == offset || sel.start == offset;
        if self.selections.len() > 1 && self.selections.iter().any(there) {
            self.undo_manager.break_transaction_coalescing();
            let left = self.selections.iter().copied().filter(|sel| !there(sel)).collect();
            self.selections.replace_all(left);
            cx.notify();
        } else {
            self.add_cursor_at(offset, cx);
        }
    }

    /// A caret put on the row over each, or under it.
    pub fn add_caret_beside(&mut self, down: bool, cx: &mut Context<Self>) {
        self.add_cursor_vertical(if down { 1 } else { -1 }, cx);
    }

    /// Each caret with nothing selected takes the word it is in or next to.
    /// Whether any did.
    fn carets_take_words(&mut self, cx: &mut Context<Self>) -> bool {
        let mut took = None;
        let mut carets = self.carets_in_order();
        for sel in carets.iter_mut().filter(|sel| sel.is_empty()) {
            let row = self.text.offset_to_point(sel.start).row;
            let from = self.text.line_start_offset(row);
            let line = self.text.slice(from..self.text.line_words_end(row)).to_string();
            let word = crate::words::around(&line, (sel.start - from).min(line.len()));
            if !word.is_empty() {
                took = Some(line[word.clone()].to_string());
                (sel.start, sel.end, sel.reversed, sel.column_anchor) = (from + word.start, from + word.end, false, None);
            }
        }
        if took.is_none() {
            return false;
        }
        self.undo_manager.break_transaction_coalescing();
        self.selections.replace_all(carets);
        self.selections.merge_overlapping();
        self.words_apart = took;
        self.pause_blink_cursor(cx);
        cx.notify();
        true
    }

    /// The words the last caret put has selected, and whether they were taken as
    /// a word, whose others are words of their own.
    fn sought(&self) -> Option<(CursorSelection, String, bool)> {
        let last = *self.selections.iter().max_by_key(|sel| sel.id)?;
        let words = self.text.slice(last).to_string();
        let apart = self.words_apart.as_ref() == Some(&words);
        (!words.is_empty()).then_some((last, words, apart))
    }

    /// The word a caret is in, and asked again the next place it is, with a
    /// caret there too; `skip`, in place of the last one. False where there is
    /// no other.
    pub fn select_next_alike(&mut self, skip: bool, cx: &mut Context<Self>) -> bool {
        if self.masked || self.carets_take_words(cx) {
            return !self.masked;
        }
        let Some((last, words, apart)) = self.sought() else { return false };
        let mut taken: Vec<Range<usize>> = self.selections.iter().map(|sel| (*sel).into()).collect();
        taken.sort_by_key(|range| range.start);
        let Some(next) = next_alike(&self.text.to_string(), &words, apart, last.end, &taken) else { return false };
        self.undo_manager.break_transaction_coalescing();
        self.selected_unit = None;
        M::clear_inline_completion(self, cx);
        let more = self.is_multi_line() && self.selections.len() < CARETS_MOST;
        if skip || !more {
            let left: Vec<CursorSelection> = self.selections.iter().copied().filter(|sel| sel.id != last.id).collect();
            let alone = left.is_empty();
            self.selections.replace_all(left);
            if alone {
                self.selections.remove_all_but_active();
                self.set_selection(next.start, next.end);
                self.active_selection_mut().reversed = false;
                self.scroll_to(next.end, None, cx);
                self.pause_blink_cursor(cx);
                cx.notify();
                return true;
            }
        }
        let id = self.selections.generate_id();
        self.selections.add(CursorSelection::new(id, next.start, next.end));
        self.scroll_to(next.end, None, cx);
        self.pause_blink_cursor(cx);
        cx.notify();
        true
    }

    /// A caret at every place the words selected are, or the word a caret is in.
    /// The view stays where it is. How many there are.
    pub fn select_every_alike(&mut self, cx: &mut Context<Self>) -> usize {
        if self.masked || !self.is_multi_line() {
            return 0;
        }
        self.carets_take_words(cx);
        let Some((_, words, apart)) = self.sought() else { return 0 };
        let ranges: Vec<Range<usize>> = alike(&self.text.to_string(), &words, apart).collect();
        let here = self.active_selection().start;
        let main = ranges.partition_point(|range| range.end <= here);
        self.take_ranges(ranges, main, cx)
    }

    /// A caret at every match of the find, each match selected. How many there are.
    pub fn select_search_matches(&mut self, cx: &mut Context<Self>) -> usize {
        self.search_session.matcher.update(&self.text);
        let matcher = &self.search_session.matcher;
        let (ranges, main) = (matcher.matched_ranges().to_vec(), matcher.current_match_index());
        self.take_ranges(ranges, main, cx)
    }

    /// These selected, a caret at each, `main` the one the view follows.
    fn take_ranges(&mut self, ranges: Vec<Range<usize>>, main: usize, cx: &mut Context<Self>) -> usize {
        let main = main.min(ranges.len().saturating_sub(1));
        // No more than there may be, and that one among them.
        let first = main.saturating_sub(CARETS_MOST - 1);
        let mut carets: Vec<CursorSelection> = ranges
            .into_iter()
            .skip(first)
            .take(CARETS_MOST)
            .map(|range| CursorSelection::new(self.selections.generate_id(), range.start, range.end))
            .collect();
        if carets.is_empty() {
            return 0;
        }
        carets.swap(0, main - first);
        self.undo_manager.break_transaction_coalescing();
        self.selected_unit = None;
        M::clear_inline_completion(self, cx);
        self.selections.replace_all(carets);
        self.pause_blink_cursor(cx);
        cx.notify();
        self.selections.len()
    }

    /// A change of the application's made for each caret, all one step of undo:
    /// one for each of `selections`, in its order, none for a caret that asks for
    /// nothing.
    pub fn edit_carets(&mut self, edits: Vec<Option<CaretEdit>>, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_carets_as(edits, EditIntent::Atomic, window, cx);
    }

    /// One change that leaves these selected, in the new text, the first the one
    /// the view follows: what an application did to the text at several carets by
    /// a way of its own. One step of undo, which has the carets back.
    pub fn change_to(&mut self, range: Range<usize>, with: &str, selections: Vec<(Range<usize>, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_editable() {
            return;
        }
        let before = self.carets_in_order();
        self.undo_manager.begin_transaction();
        self.undo_manager.record_selections(before.clone(), before.clone());
        self.replace_text_in_ranges(&[(range, with.to_string())], window, cx);
        self.set_selections(selections, cx);
        self.undo_manager.record_selections(before, self.selections.iter().copied().collect());
        self.undo_manager.commit_transaction();
    }

    pub(super) fn edit_carets_as(&mut self, edits: Vec<Option<CaretEdit>>, intent: EditIntent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_editable() {
            return;
        }
        let before = self.carets_in_order();
        let asked = before.iter().map(|sel| (*sel).into()).zip(edits.into_iter().chain(std::iter::repeat(None))).collect();
        let Together { mut edits, carets } = together(asked);
        let after: Vec<CursorSelection> = before
            .iter()
            .zip(carets)
            .map(|(sel, stands)| CursorSelection { start: stands.start, end: stands.end, reversed: sel.reversed && !stands.is_empty(), column_anchor: None, ..*sel })
            .collect();
        if !edits.is_empty() {
            self.undo_manager.begin_transaction_with(intent);
            self.undo_manager.record_selections(before.clone(), before.clone());
            self.undo_manager.set_pending_intent(intent);
            // From the last to the first, as they are made: two put in at one
            // place stay in their order.
            edits.reverse();
            self.replace_text_in_ranges(&edits, window, cx);
        }
        self.selections.replace_all(after);
        self.selections.merge_overlapping();
        if !edits.is_empty() {
            self.undo_manager.record_selections(before, self.selections.iter().copied().collect());
            self.undo_manager.commit_transaction();
        }
        self.pause_blink_cursor(cx);
        cx.notify();
    }

    // -- what is typed ---------------------------------------------------------

    /// `type_pair` for several carets: where typing the character does the same
    /// at every one, as VS Code has it. Whether it was that, all done.
    pub(super) fn type_pairs(&mut self, new_text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pairs) = self.auto_pairs.clone() else { return false };
        let mut chars = new_text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { return false };
        self.auto_closed_check();
        let carets = self.carets_in_order();
        let mut does: Option<Typed> = None;
        for sel in &carets {
            let words = (!sel.is_empty()).then(|| self.text.slice(*sel).to_string());
            let (before, after) = self.line_around(sel.cursor_offset());
            let this = pairs.typed(ch, &before, &after, words.as_deref(), self.auto_closed_at(sel.cursor_offset()));
            if this == Typed::Plain || does.as_ref().is_some_and(|first| *first != this) {
                return false;
            }
            does = Some(this);
        }
        let own = ch.len_utf8();
        let (close, intent) = match does {
            None | Some(Typed::Plain) => return false,
            Some(Typed::StepOver) => {
                let past = carets.into_iter().map(|mut sel| {
                    sel.place_at(sel.cursor_offset() + own, None);
                    sel
                });
                self.selections.replace_all(past.collect());
                self.auto_closed_check();
                M::clear_inline_completion(self, cx);
                cx.notify();
                return true;
            }
            Some(Typed::Close(close)) => (close, EditIntent::Typing),
            Some(Typed::Surround(close)) => (close, EditIntent::Atomic),
        };
        let edits = carets
            .iter()
            .map(|sel| Some(CaretEdit::one((*sel).into(), format!("{ch}{}{close}", self.text.slice(*sel)), sel.start + own..sel.end + own)))
            .collect();
        self.edit_carets_as(edits, intent, window, cx);
        if intent == EditIntent::Typing {
            for at in self.selections.iter().map(|sel| sel.start).collect::<Vec<_>>() {
                self.mode.track_auto_closed_pair(at - own..at, at..at + close.len_utf8());
            }
        }
        self.undo_manager.record_auto_closed_pairs_after(self.mode.auto_closed_pairs().clone());
        M::clear_inline_completion(self, cx);
        true
    }

    /// ↩ at several carets of a code editor whose application says how a new
    /// line begins: each asked for its own. False where there is no such rule.
    pub(super) fn enter_at_carets(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.next_line_indent.is_none() || self.selections.is_single() {
            return false;
        }
        self.selections.merge_overlapping();
        let (br, text) = (self.line_break(), self.text.to_string());
        let carets = self.carets_in_order();
        // A walk of the tree for each is not to be had at a thousand: the line's
        // own words tell it there.
        let by_tree = carets.len() <= 100;
        let edits = carets
            .iter()
            .map(|sel| {
                let next = sel.is_empty().then(|| self.asked_indent_at(sel.start, &text, by_tree)).flatten();
                let (indent, close) = match next {
                    Some(next) => (next.indent, next.close.map(|close| format!("{br}{close}")).unwrap_or_default()),
                    None => (self.indent_of_next_line_at(sel.cursor_offset()), String::new()),
                };
                let at = sel.start + br.len() + indent.len();
                Some(CaretEdit::one((*sel).into(), format!("{br}{indent}{close}"), at..at))
            })
            .collect();
        self.edit_carets(edits, window, cx);
        true
    }

    /// The accents a letter held offers, and an input method that writes a
    /// syllable over the one before it (Korean's on a Mac), put words in place of
    /// what stands right before the caret: before every caret, where the same
    /// stands there. Whether it did.
    pub(super) fn rewrite_at_carets(&mut self, range: &Range<usize>, new_text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.selections.is_single() || range.is_empty() || !self.active_selection().is_empty() || range.end != self.cursor() {
            return false;
        }
        let was = self.text.slice(range.clone()).to_string();
        let carets = self.carets_in_order();
        if !carets.iter().all(|sel| sel.is_empty() && self.text_before_matches(sel.start, &was)) {
            return false;
        }
        let edits = carets
            .iter()
            .map(|sel| {
                let from = sel.start - was.len();
                Some(CaretEdit::one(from..sel.start, new_text.to_string(), from + new_text.len()..from + new_text.len()))
            })
            .collect();
        self.edit_carets_as(edits, EditIntent::Typing, window, cx);
        true
    }

    /// Other carets than the one an input method composes at, once what it put
    /// in place of `range` is `len` long: each stays by its words. One the change
    /// went over goes.
    pub(super) fn carry_other_carets(&mut self, range: &Range<usize>, len: usize) {
        if self.selections.is_single() {
            return;
        }
        let by = len as isize - range.len() as isize;
        let main = self.active_selection().id;
        let carried = self
            .selections
            .iter()
            .copied()
            .filter(|sel| sel.id == main || sel.end <= range.start || sel.start >= range.end)
            .map(|mut sel| {
                if sel.id != main && sel.start >= range.end {
                    sel.start = sel.start.saturating_add_signed(by);
                    sel.end = sel.end.saturating_add_signed(by);
                }
                sel.column_anchor = None;
                sel
            })
            .collect();
        self.selections.replace_all(carried);
    }

    /// What an input method settled on at the main caret, at the others too: it
    /// takes the place of what was composed there, and of what each of the
    /// others has selected. In the step of undo the composing opened.
    pub(super) fn settle_at_carets(&mut self, composed: &Range<usize>, new_text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_selection(composed.start, composed.end);
        self.active_selection_mut().reversed = false;
        let mut edits: Vec<(Range<usize>, String)> = self.selections.iter().map(|sel| ((*sel).into(), new_text.to_string())).collect();
        edits.sort_by_key(|(range, _)| range.start);
        self.undo_manager.set_pending_intent(EditIntent::Atomic);
        self.replace_text_in_ranges(&edits, window, cx);
    }

    // -- the clipboard ---------------------------------------------------------

    /// The lines Copy and Cut take where several carets have nothing selected,
    /// each once.
    pub(super) fn lines_to_take(&self) -> Option<Vec<usize>> {
        if !M::CODE_EDITOR || self.selections.is_single() || self.masked || self.text.len() == 0 || self.selections.iter().any(|sel| !sel.is_empty()) {
            return None;
        }
        let mut rows: Vec<usize> = self.selections.iter().map(|sel| self.text.offset_to_point(sel.start).row).collect();
        rows.sort_unstable();
        rows.dedup();
        Some(rows)
    }

    pub(super) fn put_lines(&self, rows: &[usize], cx: &mut Context<Self>) {
        let lines: String = rows.iter().map(|&row| format!("{}{}", self.text.slice(self.text.line_start_offset(row)..self.text.line_words_end(row)), self.line_break())).collect();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string_with_metadata(lines, LINE_TAKEN.into()));
    }

    /// Those lines taken out, the carets where they then are.
    pub(super) fn cut_lines(&mut self, rows: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let len = self.text.len();
        let edits = self
            .carets_in_order()
            .iter()
            .map(|sel| {
                let row = self.text.offset_to_point(sel.start).row;
                let (start, end) = (self.text.line_start_offset(row), self.text.line_end_offset(row));
                // The last line goes with the break before it, and those of the
                // lines cut right over it.
                let start = if end == len { self.previous_boundary(start) } else { start };
                debug_assert!(rows.contains(&row));
                Some(CaretEdit::one(start..(end + 1).min(len), String::new(), start..start))
            })
            .collect();
        self.edit_carets(edits, window, cx);
    }

    /// What was copied of several carets, or whole lines, pasted at several: a
    /// piece to each where they are as many, whole lines over each caret's.
    /// Whether it was that.
    pub(super) fn paste_at_carets(&mut self, text: &str, said: Option<&String>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.selections.is_single() {
            return false;
        }
        let carets = self.carets_in_order();
        // In the text's order, where the first is the one the view follows.
        let mut order: Vec<usize> = (0..carets.len()).collect();
        order.sort_by_key(|&i| carets[i].start);
        let mut edits: Vec<Option<CaretEdit>> = vec![None; carets.len()];
        if M::CODE_EDITOR && said.is_some_and(|m| m == LINE_TAKEN) && carets.iter().all(|sel| sel.is_empty()) {
            let text = self.with_line_breaks(text);
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            let each = lines.len() == carets.len();
            for (n, &i) in order.iter().enumerate() {
                let at = carets[i].start;
                let from = self.text.line_start_offset(self.text.offset_to_point(at).row);
                let with = if each { lines[n].to_string() } else { text.clone() };
                let to = at + with.len();
                edits[i] = Some(CaretEdit::one(from..from, with, to..to));
            }
        } else if let Some(given) = pieces(text, said).filter(|given| given.len() == carets.len()) {
            for (with, &i) in given.into_iter().zip(&order) {
                let with = self.with_line_breaks(&with);
                let to = carets[i].start + with.len();
                edits[i] = Some(CaretEdit::one(carets[i].into(), with, to..to));
            }
        } else {
            return false;
        }
        self.edit_carets(edits, window, cx);
        true
    }

    // -- a column --------------------------------------------------------------

    /// A place in a column being dragged: its display row, and the cell of it the
    /// pointer is at. By cells and not by bytes, so the column is straight over
    /// Chinese and over tabs.
    pub(super) fn column_place(&self, row: usize, point: &ColumnarPoint) -> usize {
        let (from, words) = self.display_row_words(row);
        cell_of(&words, point.offset.saturating_sub(from), self.mode.tab_size().tab_size.max(1)) + point.columns_past_line_end
    }

    pub(super) fn column_offset(&self, row: usize, cell: usize) -> usize {
        let (from, words) = self.display_row_words(row);
        self.text.clip_offset(from + byte_at(&words, cell, self.mode.tab_size().tab_size.max(1)), Bias::Left)
    }

    fn display_row_words(&self, row: usize) -> (usize, String) {
        let from = self.display_map.display_row_column_to_offset(row, 0);
        let to = self.display_map.display_row_column_to_offset(row, self.text.len());
        (from, self.text.slice(from..to.max(from)).to_string())
    }
}

#[cfg(test)]
#[path = "carets_tests.rs"]
mod tests;
