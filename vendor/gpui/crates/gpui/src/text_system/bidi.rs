//! A line that has words written from right to left, wrapped. (Studio
//! addition.)
//!
//! Upstream shapes a line whole and cuts its glyphs where a row is full, from
//! the left. Words written from right to left stand the other way round, so
//! the first row had the end of the sentence and the last its beginning. Here
//! the rows are chosen in the text's order, each is shaped by itself, and the
//! glyphs of all of them are set one row after another in one line, as every
//! wrapped line is kept. Where each letter stands is kept beside them, since
//! it cannot be told from the glyphs' order. A line with no such word never
//! comes here.

use std::ops::Range;

use smallvec::SmallVec;

use super::line_layout::{LineLayout, ShapedRun, WrapBoundary};
use super::LineWrapper;
use crate::{Pixels, point, px};

/// A letter, or what is drawn as one, of a row: its bytes, and its sides from
/// the row's left.
#[derive(Clone, Debug)]
struct Cell {
    text: Range<usize>,
    left: Pixels,
    right: Pixels,
    back: bool,
}

impl Cell {
    /// Where the caret before it stands, and the one after it.
    fn before(&self) -> Pixels {
        if self.back { self.right } else { self.left }
    }

    fn after(&self) -> Pixels {
        if self.back { self.left } else { self.right }
    }
}

/// A wrapped row: its bytes, and its letters as they stand and as they are
/// written.
#[derive(Clone, Debug)]
struct Row {
    text: Range<usize>,
    seen: Vec<Cell>,
    written: Vec<usize>,
}

/// Where the letters of a wrapped line stand.
#[derive(Debug)]
pub(crate) struct Bidi {
    rows: Vec<Row>,
}

/// Whether a letter is written from right to left.
fn goes_back(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}') && !c.is_numeric()
}

/// Whether a line has any.
pub(crate) fn has_back(text: &str) -> bool {
    // Every such letter has a first byte from 0xD6 on: a line of plain
    // English is told by its bytes.
    text.bytes().any(|b| b >= 0xD6) && text.chars().any(goes_back)
}

impl Row {
    fn new(text: Range<usize>, whole: &str, runs: &[ShapedRun], width: Pixels) -> Row {
        let glyphs: Vec<(usize, Pixels)> = runs.iter().flat_map(|r| &r.glyphs).map(|g| (g.index, g.position.x)).collect();
        let mut starts: Vec<usize> = glyphs.iter().map(|g| g.0).collect();
        starts.sort_unstable();
        starts.dedup();
        let end_of = |start: usize| starts.get(starts.partition_point(|s| *s <= start)).copied().unwrap_or(text.end);
        let mut seen: Vec<Cell> = Vec::with_capacity(glyphs.len());
        for (ix, (start, left)) in glyphs.iter().enumerate() {
            let right = glyphs.get(ix + 1).map_or(width, |g| g.1).max(*left);
            match seen.last_mut().filter(|c| c.text.start == *start) {
                Some(cell) => cell.right = right,
                None => {
                    let c = whole[*start..].chars().next().unwrap_or(' ');
                    let order = seen.last().map(|c| c.text.start).filter(|_| !c.is_alphanumeric()).is_some_and(|was| was > *start)
                        || !c.is_alphanumeric() && glyphs[ix..].iter().map(|g| g.0).find(|i| i != start).is_some_and(|next| next < *start);
                    seen.push(Cell { text: *start..end_of(*start), left: *left, right, back: goes_back(c) || order });
                }
            }
        }
        let mut written: Vec<usize> = (0..seen.len()).collect();
        written.sort_by_key(|ix| seen[*ix].text.start);
        Row { text, seen, written }
    }

    /// Where the caret stands before the letter at `index`, or after the last.
    fn x(&self, index: usize) -> Pixels {
        let at = self.written.partition_point(|ix| self.seen[*ix].text.start < index);
        match self.written.get(at) {
            Some(ix) => self.seen[*ix].before(),
            None => self.written.last().map_or(px(0.), |ix| self.seen[*ix].after()),
        }
    }
}

impl Bidi {
    /// A line that is not wrapped.
    pub(crate) fn whole(text: &str, layout: &LineLayout) -> Self {
        Bidi { rows: vec![Row::new(0..text.len(), text, &layout.runs, layout.width)] }
    }

    pub(crate) fn row_of(&self, index: usize) -> Option<usize> {
        self.rows.iter().position(|row| index <= row.text.end)
    }

    pub(crate) fn row_start(&self, row: usize) -> Option<usize> {
        self.rows.get(row).map(|row| row.text.start)
    }

    /// Where the caret at `index` stands, from its row's left. An index
    /// where a row ends is that row's.
    pub(crate) fn x(&self, row: usize, index: usize) -> Pixels {
        self.rows.get(row).map_or(px(0.), |row| row.x(index))
    }

    /// The letter at a place of a row, or the caret nearest it; an error at
    /// the ends, as `WrappedLineLayout::index_for_position` has it.
    pub(crate) fn index(&self, row: usize, x: Pixels, closest: bool) -> Result<usize, usize> {
        let Some(row) = self.rows.get(row) else { return Err(0) };
        let (Some(first), Some(last)) = (row.seen.first(), row.seen.last()) else { return Err(row.text.start) };
        let side = |cell: &Cell, right: bool| if cell.back == right { cell.text.start } else { cell.text.end };
        if x < first.left {
            return Err(side(first, false));
        }
        if x >= last.right {
            return Err(side(last, true));
        }
        let cell = row.seen.iter().find(|c| x < c.right).unwrap_or(last);
        Ok(if closest { side(cell, x >= (cell.left + cell.right) / 2.) } else { cell.text.start })
    }

    /// The stretches of a row that a range of the text takes, from the row's
    /// left.
    pub(crate) fn spans(&self, row: usize, range: &Range<usize>) -> SmallVec<[Range<Pixels>; 2]> {
        let mut out: SmallVec<[Range<Pixels>; 2]> = SmallVec::new();
        for cell in self.rows.get(row).iter().flat_map(|row| &row.seen).filter(|c| c.text.start < range.end && range.start < c.text.end) {
            match out.last_mut().filter(|span| (span.end - cell.left).abs() < px(0.01)) {
                Some(span) => span.end = cell.right,
                None => out.push(cell.left..cell.right),
            }
        }
        out
    }
}

/// Where the rows of a line begin, in the text's order, by the rule every
/// line is wrapped by (`LineLayout::compute_wrap_boundaries`).
fn row_starts(text: &str, layout: &LineLayout, wrap_width: Pixels, max_lines: Option<usize>) -> Vec<usize> {
    let whole = Row::new(0..text.len(), text, &layout.runs, layout.width);
    let mut starts = vec![0];
    let (mut x, mut row_x, mut inked) = (px(0.), px(0.), false);
    let mut candidate: Option<(usize, Pixels)> = None;
    let (mut prev, mut in_room) = ('\0', false);
    for ix in &whole.written {
        let cell = &whole.seen[*ix];
        let at = cell.text.start;
        let c = text[at..].chars().next().unwrap_or(' ');
        let breaks = LineWrapper::breaks_before(prev, c);
        let before = text[..at].chars().next_back().unwrap_or('\0');
        in_room = LineWrapper::code_room(before, c, breaks && before == prev, in_room);
        if (breaks || in_room) && inked {
            candidate = Some((at, x));
        }
        inked |= c != ' ';
        let next = x + (cell.right - cell.left);
        if next - row_x > wrap_width && at > starts[starts.len() - 1] && !in_room {
            if max_lines.is_some_and(|most| starts.len() >= most.max(1)) {
                break;
            }
            let (start, from) = candidate.take().unwrap_or((at, x));
            starts.push(start);
            row_x = from;
        }
        x = next;
        prev = c;
    }
    starts
}

/// The line wrapped: its rows' glyphs in one line, where each row begins in
/// it, and where its letters stand. `shape` shapes a stretch of the text by
/// itself, set the way the whole line goes. None where a row has nothing
/// drawn, which leaves the line to be wrapped as any other.
pub(crate) fn wrap(text: &str, layout: &LineLayout, wrap_width: Pixels, max_lines: Option<usize>, shape: impl Fn(Range<usize>, bool) -> LineLayout) -> Option<(LineLayout, SmallVec<[WrapBoundary; 1]>, Bidi)> {
    let starts = row_starts(text, layout, wrap_width, max_lines);
    if starts.len() < 2 {
        return None;
    }
    let line_goes_back = text.chars().find(|c| c.is_alphabetic()).is_some_and(goes_back);
    let mut all = LineLayout { font_size: layout.font_size, ascent: layout.ascent, descent: layout.descent, len: text.len(), ..Default::default() };
    let (mut boundaries, mut rows) = (SmallVec::new(), Vec::new());
    for (n, start) in starts.iter().enumerate() {
        let range = *start..starts.get(n + 1).copied().unwrap_or(text.len());
        let mut row = shape(range.clone(), line_goes_back);
        hang(&mut row, &text[range.clone()]);
        if !row.runs.iter().any(|r| !r.glyphs.is_empty()) {
            return None;
        }
        row.runs.retain(|r| !r.glyphs.is_empty());
        for glyph in row.runs.iter_mut().flat_map(|r| &mut r.glyphs) {
            glyph.index += range.start;
        }
        rows.push(Row::new(range, text, &row.runs, row.width));
        if n > 0 {
            boundaries.push(WrapBoundary { run_ix: all.runs.len(), glyph_ix: 0 });
        }
        for glyph in row.runs.iter_mut().flat_map(|r| &mut r.glyphs) {
            glyph.position = point(glyph.position.x + all.width, glyph.position.y);
        }
        all.runs.append(&mut row.runs);
        all.width += row.width;
        all.ascent = all.ascent.max(row.ascent);
        all.descent = all.descent.max(row.descent);
    }
    Some((all, boundaries, Bidi { rows }))
}

/// The space a row ends with stands at its left where the line goes back, and
/// set the words in from the side: it takes no room there.
fn hang(row: &mut LineLayout, text: &str) {
    let words = text.trim_end_matches(' ').len();
    let mut glyphs = row.runs.iter().flat_map(|r| &r.glyphs);
    let mut leads = 0;
    let first = glyphs.by_ref().find(|g| if g.index >= words { leads += 1; false } else { true }).map(|g| g.position.x);
    let Some(room) = first.filter(|_| leads > 0) else { return };
    for glyph in row.runs.iter_mut().flat_map(|r| &mut r.glyphs) {
        glyph.position.x = (glyph.position.x - room).max(px(0.));
    }
    row.width -= room;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, GlyphId, ShapedGlyph};

    /// A stretch shaped as the system does with letters ten wide: words of
    /// Hebrew stand from right to left, and the whole goes back where the
    /// line does.
    fn shape(text: &str) -> LineLayout {
        let letters: Vec<(usize, char)> = text.char_indices().collect();
        let back = letters.iter().any(|(_, c)| goes_back(*c));
        let order: Vec<usize> = if back { letters.iter().rev().map(|l| l.0).collect() } else { letters.iter().map(|l| l.0).collect() };
        let glyphs = order.into_iter().enumerate().map(|(n, index)| ShapedGlyph { id: GlyphId(0), position: point(px(10. * n as f32), px(0.)), index, is_emoji: false }).collect();
        LineLayout { font_size: px(16.), width: px(10. * letters.len() as f32), len: text.len(), runs: vec![ShapedRun { font_id: FontId(0), glyphs }], ..Default::default() }
    }

    #[test]
    fn rows_are_in_the_texts_order() {
        // Three words of three letters, two to a row.
        let text = "אבג דהו זחט";
        let (all, boundaries, bidi) = wrap(text, &shape(text), px(85.), None, |range, back| {
            assert!(back);
            shape(&text[range])
        })
        .unwrap();
        assert_eq!(boundaries.len(), 1);
        let second = text.find('ז').unwrap();
        assert_eq!((bidi.row_start(0), bidi.row_start(1)), (Some(0), Some(second)));
        // The first row's first glyph is the last of its own letters, its
        // space given no room at the side.
        assert_eq!(all.runs[0].glyphs[0].index, second - 1);
        assert_eq!((all.runs[0].glyphs[1].position.x, all.width), (px(0.), px(100.)));
        assert_eq!(all.runs[boundaries[0].run_ix].glyphs[0].index, text.len() - 2);
        // The caret begins at the right of each row and goes left.
        assert_eq!((bidi.x(0, 0), bidi.x(0, 2), bidi.x(1, second), bidi.x(1, text.len())), (px(70.), px(60.), px(30.), px(0.)));
        // And a place gives the letter there, or the caret nearest.
        assert_eq!((bidi.index(0, px(65.), false), bidi.index(0, px(62.), true), bidi.index(0, px(68.), true)), (Ok(0), Ok(2), Ok(0)));
        assert_eq!((bidi.index(1, px(-4.), false), bidi.index(1, px(400.), false)), (Err(text.len()), Err(second)));
        assert_eq!(bidi.spans(0, &(0..4)).to_vec(), vec![px(50.)..px(70.)]);
    }

    #[test]
    fn a_line_with_none_is_let_be() {
        assert!(!has_back("plain words, café, 中文 and emoji 😀"));
        assert!(has_back("one עברית word") && has_back("العربية"));
    }
}
