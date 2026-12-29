//! A table on the canvas: the caret goes from cell to cell, and the
//! table's edges and handles change it. A cell's words are bytes of their
//! row's line, so a keystroke in one is a keystroke in the text like any
//! other, and what cannot be typed in a cell is written so it can: a bar
//! as `\|`, a line break as `<br>`.
//!
//! A change of the table's shape goes through `tables::Sheet` and is one
//! step of undo.
//!
//! From the note editor's `editor/cells.rs`. A press on a handle, and a right click
//! in a cell, say what they were on (`EditorEvent::Menu`); the view
//! around the editor makes the menu and answers with `table_do`.

use std::rc::Rc;
use std::time::Instant;

use gpui::*;

use super::Editor;
use crate::live::layout::{Cache, Grid, Row};
use crate::live::lines::{Pos, Sel};
use crate::live::rows::Breaks;
use crate::live::markdown::{cell_ranges, Align, SpanKind, Table};
use crate::live::tables::{body_start, Sheet};

/// A handle's long side and its short one, and the strips that add a row
/// or a column: their width and how far off the table they stand.
pub(super) const GRIP_LONG: f32 = 24.;
pub(super) const GRIP_SHORT: f32 = 12.;
pub(super) const ADD: f32 = 16.;
pub(super) const ADD_GAP: f32 = 5.;
/// How far from a column's edge a press takes the edge.
const EDGE: f32 = 3.;
/// How far a handle is dragged before it is a move and not a press.
const DRAG_FROM: f32 = 4.;
const LEAST_COLUMN: f32 = 48.;
/// How near a dragged edge comes to the room's before the table spans it.
const SNAP: f32 = 6.;

/// A cell, by its table's first line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAt {
    pub table: usize,
    pub row: usize,
    pub col: usize,
}

/// What a table's menu is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Cell,
    Row,
    Column,
}

/// What the menu needs to know of the table it opens on.
#[derive(Clone, Debug)]
pub struct TableFacts {
    pub rows: usize,
    pub columns: usize,
    pub align: Align,
}

/// Where the pointer is in a table, and since when it has been there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hover {
    pub first: usize,
    pub row: usize,
    pub col: usize,
    pub since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    RowGrip(usize),
    ColumnGrip(usize),
    /// A column's right edge.
    Edge(usize),
    AddRow,
    AddColumn,
}

pub(super) enum TableDrag {
    /// A column's right edge: the widths as the drag began, and the room.
    Width { first: usize, col: usize, x0: f32, cols: Vec<f32>, room: f32 },
    Row { first: usize, row: usize, y0: f32, to: usize, moved: bool, at: Point<Pixels> },
    Column { first: usize, col: usize, x0: f32, to: usize, moved: bool, at: Point<Pixels> },
}

/// A table's box on the page, from the element's top left: what shows
/// of it, which is less than the whole of a table wider than its room.
pub(super) struct TableBox {
    pub left: f32,
    pub top: f32,
    pub bottom: f32,
    pub right: f32,
    /// Where the first column's left edge is: left of `left` by as much
    /// as the table is scrolled.
    pub origin: f32,
    pub grid: Rc<Grid>,
}

impl TableBox {
    /// The column under `x`, a point beside the table the one at that edge.
    pub fn column_at(&self, x: f32) -> usize {
        let x = x.clamp(self.left, (self.right - 1.).max(self.left));
        self.grid.xs.iter().rposition(|at| self.origin + *at <= x).unwrap_or(0)
    }

    /// The middle of what shows of a column, where its handle stands.
    pub fn column_mid(&self, col: usize) -> Option<f32> {
        let (x, w) = (self.origin + self.grid.xs.get(col)?, *self.grid.cols.get(col)?);
        Some((x.max(self.left) + (x + w).min(self.right)) / 2.)
    }

    /// A column's right edge, where it shows.
    pub fn edge(&self, col: usize) -> Option<f32> {
        let x = self.origin + self.grid.xs.get(col)? + self.grid.cols.get(col)?;
        (x >= self.left && x <= self.right + 1.).then_some(x)
    }
}

/// The strip in the room under a table, from its foot: as tall as it is
/// drawn where there is room, else as tall as fits.
fn strip_in(room: f32) -> Option<(f32, f32)> {
    if room >= ADD_GAP + ADD {
        return Some((ADD_GAP, ADD_GAP + ADD));
    }
    (room >= 8.).then_some((1., room - 1.))
}

/// The rows' tops and foots of a table, by row.
fn row_span(t: &Table, row: usize, cache: &Cache) -> Option<(f32, f32)> {
    let line = t.line_of(row);
    Some((*cache.tops.get(line)?, cache.tops[line] + cache.entries.get(line)?.height))
}

pub(super) fn table_box(t: &Table, cache: &Cache) -> Option<TableBox> {
    let Row::Table(r) = &*cache.entries.get(t.first)?.row else { return None };
    let last = cache.entries.get(t.last)?;
    let (left, top) = (r.inset, cache.tops[t.first]);
    Some(TableBox { left, top, bottom: cache.tops[t.last] + last.height, right: left + r.grid.shown(), origin: r.left(), grid: r.grid.clone() })
}

impl Editor {
    pub(super) fn table(&self, first: usize) -> Option<&Table> {
        self.analysis.tables.iter().find(|t| t.first == first)
    }

    /// The cell a place stands in.
    pub fn cell_of(&self, p: Pos) -> Option<CellAt> {
        let t = self.analysis.table_at(p.line)?;
        let row = t.row_of(p.line)?;
        let spots = t.cells.get(row)?;
        let col = spots.iter().position(|s| p.col <= s.end).unwrap_or(spots.len().saturating_sub(1));
        Some(CellAt { table: t.first, row, col })
    }

    /// A cell's words, as places.
    /// A row may be written with
    /// fewer cells than the head has: one not written stands at the end of
    /// its row's last, until something is to go in it (`write_cell`).
    pub fn cell_span(&self, at: CellAt) -> (Pos, Pos) {
        let Some(t) = self.table(at.table) else { return (self.sel.head, self.sel.head) };
        let (line, cells) = (t.line_of(at.row), t.cells.get(at.row));
        match cells.and_then(|c| c.get(at.col)) {
            Some(r) => (Pos::new(line, r.start), Pos::new(line, r.end)),
            None => {
                let end = Pos::new(line, cells.and_then(|c| c.last()).map_or(self.doc.line(line).len(), |r| r.end));
                (end, end)
            }
        }
    }

    /// How many cells a row is written with.
    fn written(&self, table: usize, row: usize) -> usize {
        self.table(table).and_then(|t| t.cells.get(row)).map_or(0, Vec::len)
    }

    /// A cell its row was not written with written, and those before it, so
    /// there is a place in it.
    fn write_cell(&mut self, cell: CellAt, cx: &mut Context<Self>) {
        let (have, line) = (self.written(cell.table, cell.row), self.table(cell.table).map(|t| t.line_of(cell.row)));
        let Some(line) = line.filter(|_| cell.col >= have && !self.locked()) else { return };
        let columns = self.table(cell.table).map_or(0, Table::columns);
        let text = self.doc.line(line);
        let end = text.trim_end().len();
        let slashes = text[..end.saturating_sub(1)].bytes().rev().take_while(|b| *b == b'\\').count();
        let closed = text[..end].ends_with('|') && slashes % 2 == 0;
        let put = format!("{}{}", if closed { "" } else { " |" }, "  |".repeat(columns - have));
        self.doc.end_step();
        self.doc.replace(Pos::new(line, end), Pos::new(line, end), &put, self.sel);
        self.doc.end_step();
        self.after_edit(cx);
    }

    /// The same for the cell under a press, the caret in it. False on any
    /// other place.
    pub(super) fn write_cell_at(&mut self, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        if self.locked() {
            return false;
        }
        let cell = {
            let cache = self.cache.borrow();
            let line = self.line_at(y, &cache);
            let Some(Row::Table(t)) = cache.entries.get(line).map(|e| &*e.row) else { return false };
            let col = t.column_at(t.within(x) - t.left());
            let Some(table) = self.analysis.table_at(line) else { return false };
            let Some(row) = table.row_of(line).filter(|r| col >= self.written(table.first, *r)) else { return false };
            CellAt { table: table.first, row, col }
        };
        self.write_cell(cell, cx);
        self.sel = Sel::caret(self.cell_span(cell).1);
        true
    }

    /// Whether the selection stands in one cell, for typing in.
    pub(super) fn in_cell(&self) -> bool {
        let (a, b) = self.sel.range();
        let cell = self.cell_of(a);
        cell.is_some() && cell == self.cell_of(b)
    }

    /// Words as a cell can hold them, put in from `a` to `b`.
    pub(super) fn cell_words(&self, text: &str, a: Pos, b: Pos) -> String {
        if !self.in_cell() {
            return text.to_string();
        }
        let line = self.doc.line(b.line);
        held_in_cell(line.get(..a.col).filter(|_| a.line == b.line).unwrap_or(""), text, line.get(b.col..).unwrap_or(""))
    }
}

/// Words as a cell can hold them, between what stands before them in the
/// row and what after: a bar with a backslash and a line's end as `<br>`. A
/// backslash there already is the bar's, and one put in before a bar must
/// not take it into the cell.
fn held_in_cell(before: &str, text: &str, after: &str) -> String {
    let slashes = |s: &str| s.bytes().rev().take_while(|b| *b == b'\\').count();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    if slashes(before) % 2 == 1 && chars.peek() == Some(&'|') {
        out.extend(chars.next());
    }
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                out.push_str("\\|");
                chars.next();
            }
            '|' => out.push_str("\\|"),
            '\r' => {}
            '\n' => out.push_str("<br>"),
            _ => out.push(c),
        }
    }
    let open = slashes(&out) + if out.bytes().all(|b| b == b'\\') { slashes(before) } else { 0 };
    if !out.is_empty() && open % 2 == 1 && after.starts_with(['|', '\\']) {
        out.push('\\');
    }
    out
}

impl Editor {
    /// A place in a table's line, in the cell nearest it: nothing stands
    /// between the cells, or on the separator.
    pub(super) fn into_cell(&self, p: Pos) -> Pos {
        let Some(t) = self.analysis.table_at(p.line) else { return p };
        let row = t.row_of(p.line).unwrap_or(0);
        let Some(spots) = t.cells.get(row).filter(|s| !s.is_empty()) else { return p };
        let c = spots.iter().position(|s| p.col <= s.end).unwrap_or(spots.len() - 1);
        Pos::new(t.line_of(row), p.col.clamp(spots[c].start, spots[c].end))
    }

    /// Where a selection from `anchor` may end: inside the cell it began
    /// in, or, begun outside a table, past the whole of one.
    pub(super) fn held_to(&self, anchor: Pos, p: Pos) -> Pos {
        if let Some(cell) = self.cell_of(anchor) {
            let (a, b) = self.cell_span(cell);
            return if p < a { a } else if p > b { b } else { p };
        }
        match self.analysis.table_at(p.line) {
            Some(t) if p >= anchor => Pos::new(t.last, self.doc.line(t.last).len()),
            Some(t) => Pos::new(t.first, 0),
            None => p,
        }
    }

    pub(super) fn settled(&self, p: Pos, select: bool) -> Pos {
        if select { self.held_to(self.sel.anchor, p) } else { self.past_marker(self.into_cell(p)) }
    }

    /// Where the words of a line begin for the caret: past a list's
    /// marker, which is drawn in the margin and never as it is written,
    /// and past the indent a list item or a fence takes (`LineInfo::lead`),
    /// which is not drawn, so a place inside either would show the caret
    /// where it was. 0 on any other line, and with the text read as plain
    /// lines.
    pub(super) fn floor(&self, line: usize) -> usize {
        self.analysis.lines.get(line).map_or(0, |info| info.list.as_ref().map_or(0, |m| m.marker.end).max(info.lead.end).min(self.doc.line(line).len()))
    }

    /// A place moved past the list's marker it stands in.
    pub(super) fn past_marker(&self, p: Pos) -> Pos {
        Pos::new(p.line, p.col.max(self.floor(p.line)))
    }

    pub(super) fn settled_sel(&self) -> Sel {
        if self.sel.is_caret() { Sel::caret(self.into_cell(self.sel.head)) } else { self.sel }
    }

    /// The `<br>`s of a line that are drawn as a line's end, as `Reader::para_ranges` breaks it: one that shows as it is written breaks nothing.
    pub(super) fn breaks_on(&self, line: usize) -> Breaks {
        let (Some(start), Some(spans)) = (self.analysis.line_starts.get(line).copied(), self.analysis.line_spans.get(line)) else { return Breaks::default() };
        let breaks = spans.iter().map(|&ix| &self.analysis.spans[ix]).filter(|s| s.kind == SpanKind::Break).filter_map(|s| Some(s.range.start.checked_sub(start)?..s.range.end - start));
        let mut breaks: Vec<_> = breaks.collect();
        if !breaks.is_empty() {
            let hidden = self.hidden_on(line);
            breaks.retain(|b| hidden.iter().any(|h| h.start <= b.start && b.end <= h.end));
            breaks.sort_by_key(|b| b.start);
        }
        Breaks(breaks)
    }

    /// The line `p` is on as it is drawn: a cell's, or what stands between two breaks of either.
    pub(super) fn row_span(&self, p: Pos) -> (Pos, Pos) {
        let within = match self.cell_of(p) {
            Some(cell) => {
                let (a, b) = self.cell_span(cell);
                a.col..b.col
            }
            None => 0..self.doc.line(p.line).len(),
        };
        let row = self.breaks_on(p.line).row(within, p.col);
        (Pos::new(p.line, row.start), Pos::new(p.line, row.end))
    }

    /// ⌥←: the word before, a drawn line's beginning holding it as a line's own does.
    pub(super) fn word_before(&self, at: Pos) -> Pos {
        if let Some(b) = self.breaks_on(at.line).before(at.col) {
            return Pos::new(at.line, b.start);
        }
        let (from, _) = self.row_span(at);
        let to = self.doc.word_left(at);
        if at > from && from.col > 0 { to.max(from) } else { to }
    }

    /// ⌥→, as `word_before`.
    pub(super) fn word_after(&self, at: Pos) -> Pos {
        if let Some(b) = self.breaks_on(at.line).after(at.col) {
            return Pos::new(at.line, b.end);
        }
        let (_, end) = self.row_span(at);
        let to = self.doc.word_right(at);
        if at < end { to.min(end) } else { to }
    }

    /// ⌥↑ and ⌥↓ from a line of a cell, or one with breaks in it: its end, then those of the next one that way in the cell, in the cell under or over it, and past the table. None where the lines of the text do.
    pub(super) fn drawn_paragraph(&self, at: Pos, down: bool) -> Option<Pos> {
        let edge = |p: Pos| { let (a, b) = self.row_span(p); if down { b } else { Pos::new(a.line, a.col.max(self.floor(a.line))) } };
        let (cell, breaks) = (self.cell_of(at), self.breaks_on(at.line));
        if cell.is_none() && breaks.0.is_empty() {
            return None;
        }
        let here = edge(at);
        if at != here {
            return Some(here);
        }
        let next = if down { breaks.after(at.col).map(|b| b.end) } else { breaks.before(at.col).map(|b| b.start) };
        if let Some(col) = next {
            return Some(edge(Pos::new(at.line, col)));
        }
        let cell = cell?;
        let row = if down { Some(cell.row + 1).filter(|r| self.table(cell.table).is_some_and(|t| *r < t.rows.len())) } else { cell.row.checked_sub(1) };
        let (a, b) = self.cell_span(CellAt { row: row?, ..cell });
        Some(edge(if down { a } else { b }))
    }

    /// The `<br>` a place stands inside or against, as a whole.
    fn break_at(&self, p: Pos) -> Option<(usize, usize)> {
        let start = self.analysis.line_starts[p.line];
        self.analysis.line_spans[p.line].iter().map(|&ix| &self.analysis.spans[ix]).filter(|s| s.kind == SpanKind::Break).map(|s| (s.range.start - start, s.range.end - start)).find(|(a, b)| *a <= p.col && p.col <= *b)
    }

    /// ← by one: a `<br>` is one step, and at a cell's start the end of
    /// the cell before it.
    pub(super) fn step_back(&self, p: Pos) -> Pos {
        if let Some(cell) = self.cell_of(p) {
            if p <= self.cell_span(cell).0 {
                return match (cell.col, cell.row) {
                    (0, 0) => cell.table.checked_sub(1).map_or(p, |l| Pos::new(l, self.doc.line(l).len())),
                    (0, row) => self.cell_span(CellAt { row: row - 1, col: self.written(cell.table, row - 1).max(1) - 1, ..cell }).1,
                    (col, _) => self.cell_span(CellAt { col: col - 1, ..cell }).1,
                };
            }
        }
        // From where a list item's words begin, the end of the line
        // before: the marker is not stepped through.
        if p.col <= self.floor(p.line) && p.col > 0 {
            return if p.line > 0 { Pos::new(p.line - 1, self.doc.line(p.line - 1).len()) } else { p };
        }
        let q = self.doc.prev_grapheme(p);
        match self.break_at(q) {
            Some((a, b)) if a < q.col && q.col < b => Pos::new(q.line, a),
            _ => q,
        }
    }

    /// → by one, as `step_back`.
    pub(super) fn step_on(&self, p: Pos) -> Pos {
        if let Some(cell) = self.cell_of(p) {
            if p >= self.cell_span(cell).1 {
                let Some(t) = self.table(cell.table) else { return p };
                return if cell.col + 1 < self.written(cell.table, cell.row) {
                    self.cell_span(CellAt { col: cell.col + 1, ..cell }).0
                } else if cell.row + 1 < t.rows.len() {
                    self.cell_span(CellAt { row: cell.row + 1, col: 0, ..cell }).0
                } else if t.last + 1 < self.doc.line_count() {
                    Pos::new(t.last + 1, 0)
                } else {
                    p
                };
            }
        }
        let q = self.past_marker(self.doc.next_grapheme(p));
        match self.break_at(q) {
            Some((a, b)) if a < q.col && q.col < b => Pos::new(q.line, b),
            _ => q,
        }
    }

    /// Where ⌫ stops, when it is not one character back: a cell's start
    /// holds it, and a `<br>` goes whole.
    pub(super) fn back_stop(&self, at: Pos) -> Option<Pos> {
        if let Some(cell) = self.cell_of(at) {
            if at <= self.cell_span(cell).0 {
                return Some(at);
            }
        }
        self.break_at(at).filter(|(_, b)| *b == at.col).map(|(a, _)| Pos::new(at.line, a))
    }

    /// Where ⌦ stops, as `back_stop`.
    pub(super) fn forward_stop(&self, at: Pos) -> Option<Pos> {
        if let Some(cell) = self.cell_of(at) {
            if at >= self.cell_span(cell).1 {
                return Some(at);
            }
        }
        self.break_at(at).filter(|(a, _)| *a == at.col).map(|(_, b)| Pos::new(at.line, b))
    }

    /// `to`, held inside the cell `at` stands in.
    pub(super) fn in_this_cell(&self, at: Pos, to: Pos) -> Pos {
        match self.cell_of(at) {
            Some(cell) => {
                let (a, b) = self.cell_span(cell);
                if to < a { a } else if to > b { b } else { to }
            }
            None => to,
        }
    }

    fn go_cell(&mut self, cell: CellAt, cx: &mut Context<Self>) {
        self.write_cell(cell, cx);
        let (_, end) = self.cell_span(cell);
        self.preferred_x = None;
        self.sel = Sel::caret(end);
        self.doc.end_step();
        self.after_move(cx);
    }

    /// ↩: the cell under this one; in the last row, a new row.
    pub(super) fn cell_down(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.cell_of(self.sel.head) else { return };
        let Some(t) = self.table(cell.table) else { return };
        if cell.row + 1 < t.rows.len() {
            self.go_cell(CellAt { row: cell.row + 1, ..cell }, cx);
        } else {
            self.table_do("row-below", cell, cx);
        }
    }

    /// ⇥: the next cell; past the last, a new row.
    pub(super) fn cell_next(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.cell_of(self.sel.head) else { return };
        let Some(t) = self.table(cell.table) else { return };
        if cell.col + 1 < t.columns() {
            self.go_cell(CellAt { col: cell.col + 1, ..cell }, cx);
        } else if cell.row + 1 < t.rows.len() {
            self.go_cell(CellAt { row: cell.row + 1, col: 0, ..cell }, cx);
        } else {
            self.table_do("row-below", CellAt { col: 0, ..cell }, cx);
        }
    }

    /// ⇧⇥: the cell before.
    pub(super) fn cell_prev(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.cell_of(self.sel.head) else { return };
        let Some(t) = self.table(cell.table) else { return };
        let columns = t.columns();
        match (cell.col, cell.row) {
            (0, 0) => {}
            (0, row) => self.go_cell(CellAt { row: row - 1, col: columns - 1, ..cell }, cx),
            (col, _) => self.go_cell(CellAt { col: col - 1, ..cell }, cx),
        }
    }

    pub fn table_facts(&self, at: CellAt) -> Option<TableFacts> {
        let t = self.table(at.table)?;
        Some(TableFacts { rows: t.rows.len(), columns: t.columns(), align: t.aligns.get(at.col).cloned().unwrap_or(Align::None) })
    }

    /// A choice from a table's menu, or a press on its handles, as one
    /// step of undo. The caret stands in the cell the change leaves it
    /// about.
    pub fn table_do(&mut self, what: &str, at: CellAt, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some(t) = self.table(at.table) else { return };
        let (first, last) = (t.first, t.last);
        let lines: Vec<String> = (first..=last).map(|l| self.doc.line(l).to_string()).collect();
        let mut s = Sheet::read(&lines);
        let (mut row, mut col) = (at.row, at.col);
        match what {
            "row-above" => s.insert_row(row),
            "row-below" => {
                s.insert_row(row + 1);
                row += 1;
            }
            "row-end" => {
                row = s.rows();
                s.insert_row(row);
            }
            "row-duplicate" => {
                s.duplicate_row(row);
                row += 1;
            }
            "row-up" if row > 0 => {
                s.move_row(row, row - 1);
                row -= 1;
            }
            "row-down" if row + 1 < s.rows() => {
                s.move_row(row, row + 1);
                row += 1;
            }
            "row-delete" => {
                if !s.delete_row(row) {
                    return self.table_gone(first, last, cx);
                }
                row = row.min(s.rows() - 1);
            }
            "col-left" => s.insert_col(col),
            "col-right" => {
                s.insert_col(col + 1);
                col += 1;
            }
            "col-end" => {
                col = s.columns();
                s.insert_col(col);
            }
            "col-move-left" if col > 0 => {
                s.move_col(col, col - 1);
                col -= 1;
            }
            "col-move-right" if col + 1 < s.columns() => {
                s.move_col(col, col + 1);
                col += 1;
            }
            "col-delete" => {
                if !s.delete_col(col) {
                    return self.table_gone(first, last, cx);
                }
                col = col.min(s.columns() - 1);
            }
            "align-left" => s.align(col, Align::Left),
            "align-center" => s.align(col, Align::Center),
            "align-right" => s.align(col, Align::Right),
            "sort-up" => s.sort(col, false),
            "sort-down" => s.sort(col, true),
            "table-delete" => return self.table_gone(first, last, cx),
            _ => return,
        }
        self.write_sheet(first, last, &s, row, col, cx);
    }

    /// A row dragged to another place, or a column.
    fn table_moved(&mut self, first: usize, from: usize, to: usize, column: bool, cx: &mut Context<Self>) {
        let Some(t) = self.table(first) else { return };
        let last = t.last;
        let lines: Vec<String> = (first..=last).map(|l| self.doc.line(l).to_string()).collect();
        let mut s = Sheet::read(&lines);
        if column {
            s.move_col(from, to);
            self.write_sheet(first, last, &s, 0, to, cx);
        } else {
            s.move_row(from, to);
            self.write_sheet(first, last, &s, to, 0, cx);
        }
    }

    fn write_sheet(&mut self, first: usize, last: usize, s: &Sheet, row: usize, col: usize, cx: &mut Context<Self>) {
        let lines = s.write();
        let line = if row == 0 { 0 } else { row + 1 };
        let spot = lines.get(line).and_then(|l| cell_ranges(l, body_start(l)).get(col).cloned()).unwrap_or(0..0);
        let caret = Pos::new(first + line, spot.end);
        let before = self.sel;
        let after = Sel::caret(caret);
        self.doc.replace_many(vec![(Pos::new(first, 0), Pos::new(last, self.doc.line(last).len()), lines.join("\n"))], before, after);
        self.sel = Sel::caret(self.doc.clamp(caret));
        self.preferred_x = None;
        self.keys_due = true;
        self.after_edit(cx);
        self.doc.end_step();
    }

    /// The whole table out, with the line it stood on.
    fn table_gone(&mut self, first: usize, last: usize, cx: &mut Context<Self>) {
        let to = if last + 1 < self.doc.line_count() { Pos::new(last + 1, 0) } else { Pos::new(last, self.doc.line(last).len()) };
        self.keys_due = true;
        self.replace_range(Pos::new(first, 0), to, "", cx);
        self.doc.end_step();
    }

    /// A table to write in, where the caret is, with the caret in its
    /// first cell.
    pub fn insert_table(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let row = "|  |  |  |";
        let first = self.put_block(&format!("{row}\n| --- | --- | --- |\n{row}\n{row}"), cx);
        // By the cell as it was read: a place counted in the line was another
        // cell's.
        let (at, _) = self.cell_span(CellAt { table: first, row: 0, col: 0 });
        self.sel = Sel::caret(at);
        self.after_move(cx);
    }

    /// A block put on lines of its own at the caret (`blocks::put_block`),
    /// one step of undo, the caret on the line after it. The line it begins on.
    pub fn put_block(&mut self, text: &str, cx: &mut Context<Self>) -> usize {
        let (from, to, put, first) = super::blocks::put_block(&self.doc, &self.analysis, self.sel.end(), text);
        self.doc.end_step();
        self.doc.replace(from, to, &put, self.sel);
        self.sel = Sel::caret(self.doc.clamp(Pos::new(first + text.matches('\n').count() + 1, 0)));
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        self.doc.end_step();
        first
    }

    /// Where the pointer is in a table, kept for its handles; off every
    /// table, none.
    pub(super) fn point_at_table(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let found = {
            let cache = self.cache.borrow();
            let mut found = None;
            if !self.locked() {
                for t in &self.analysis.tables {
                    let Some(b) = table_box(t, &cache) else { continue };
                    let far = ADD + ADD_GAP + 4.;
                    if x < b.left - GRIP_SHORT || x > b.right + far || y < b.top - GRIP_SHORT || y > b.bottom + far {
                        continue;
                    }
                    let row = (0..t.rows.len()).rev().find(|r| row_span(t, *r, &cache).is_some_and(|(top, _)| top <= y)).unwrap_or(0);
                    let col = b.column_at(x);
                    found = Some((t.first, row, col));
                    break;
                }
            }
            found
        };
        let same = |h: &Hover| Some((h.first, h.row, h.col)) == found;
        if !self.hover.as_ref().is_some_and(same) {
            let since = self.hover.filter(|h| found.is_some_and(|f| f.0 == h.first)).map_or_else(Instant::now, |h| h.since);
            self.hover = found.map(|(first, row, col)| Hover { first, row, col, since });
            cx.notify();
        }
    }

    /// Where the strip that adds a row is: under the table as far as the
    /// next words leave it room, since over them it took the presses meant
    /// for them. None where they are right under the table.
    pub(super) fn strip_under(&self, t: &Table, b: &TableBox, cache: &Cache) -> Option<(f32, f32)> {
        let next = (t.last + 1..cache.entries.len()).find(|l| !self.doc.line(*l).trim().is_empty());
        let room = next.and_then(|l| cache.tops.get(l)).map_or(f32::MAX, |top| top - b.bottom);
        strip_in(room).map(|(from, to)| (b.bottom + from, b.bottom + to))
    }

    /// The handle or edge at a point of the page.
    pub(super) fn control_at(&self, x: f32, y: f32) -> Option<Control> {
        let hover = self.hover?;
        let t = self.table(hover.first)?;
        let cache = self.cache.borrow();
        let b = table_box(t, &cache)?;
        if x >= b.right + ADD_GAP && x <= b.right + ADD_GAP + ADD && y >= b.top && y <= b.bottom {
            return Some(Control::AddColumn);
        }
        if x >= b.left && x <= b.right && self.strip_under(t, &b, &cache).is_some_and(|(from, to)| y >= from && y <= to) {
            return Some(Control::AddRow);
        }
        let (top, foot) = row_span(t, hover.row, &cache)?;
        if x >= b.left - GRIP_SHORT && x <= b.left + GRIP_SHORT / 2. && (y - (top + foot) / 2.).abs() <= (GRIP_LONG / 2. + 4.).min((foot - top) / 2. + 2.) {
            return Some(Control::RowGrip(hover.row));
        }
        if y >= b.top - GRIP_SHORT && y <= b.top + GRIP_SHORT / 2. && (x - b.column_mid(hover.col)?).abs() <= GRIP_LONG / 2. + 4. {
            return Some(Control::ColumnGrip(hover.col));
        }
        if y >= b.top && y <= b.bottom {
            for c in 0..b.grid.cols.len() {
                if b.edge(c).is_some_and(|at| (x - at).abs() <= EDGE) {
                    return Some(Control::Edge(c));
                }
            }
        }
        None
    }

    /// A press on a handle or an edge. False when it was on neither.
    pub(super) fn press_control(&mut self, x: f32, y: f32, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(control) = self.control_at(x, y) else { return false };
        let Some(hover) = self.hover else { return false };
        let cell = CellAt { table: hover.first, row: hover.row, col: hover.col };
        match control {
            Control::AddRow => self.table_do("row-end", cell, cx),
            Control::AddColumn => self.table_do("col-end", cell, cx),
            Control::Edge(col) => {
                let Some(grid) = self.table(hover.first).and_then(|t| Some(table_box(t, &self.cache.borrow())?.grid)) else { return true };
                let (cols, room) = (grid.cols.clone(), grid.room);
                self.hold = Some((hover.first, cols.clone()));
                self.table_drag = Some(TableDrag::Width { first: hover.first, col, x0: x, cols, room });
            }
            Control::RowGrip(row) => self.table_drag = Some(TableDrag::Row { first: hover.first, row, y0: y, to: row, moved: false, at }),
            Control::ColumnGrip(col) => self.table_drag = Some(TableDrag::Column { first: hover.first, col, x0: x, to: col, moved: false, at }),
        }
        cx.notify();
        true
    }

    /// A drag under way. True when there was one.
    /// A column's edge moves
    /// that column alone, the table growing or giving way with it as far as
    /// the room; with ⌥ (`trade`) an inner edge trades with the column after
    /// it, the table as wide as it was.
    pub(super) fn drag_control(&mut self, x: f32, y: f32, trade: bool, cx: &mut Context<Self>) -> bool {
        let Some(first) = self.table_drag.as_ref().map(|d| match d {
            TableDrag::Width { first, .. } | TableDrag::Row { first, .. } | TableDrag::Column { first, .. } => *first,
        }) else {
            return false;
        };
        let (row_to, col_to) = {
            let cache = self.cache.borrow();
            let t = self.table(first);
            let row = t.and_then(|t| (0..t.rows.len()).rev().find(|r| row_span(t, *r, &cache).is_some_and(|(top, _)| top <= y)));
            let col = t.and_then(|t| table_box(t, &cache)).map(|b| b.column_at(x));
            (row.unwrap_or(0), col.unwrap_or(0))
        };
        match self.table_drag.as_mut() {
            Some(TableDrag::Width { col, x0, cols, room, .. }) => {
                let mut now = cols.clone();
                let col = *col;
                let d = x - *x0;
                if trade && col + 1 < now.len() {
                    // The edge between two: what one gains the other gives.
                    let total = now[col] + now[col + 1];
                    now[col] = (now[col] + d).clamp(LEAST_COLUMN, (total - LEAST_COLUMN).max(LEAST_COLUMN));
                    now[col + 1] = total - now[col];
                } else {
                    // In a table already wider than its room it only narrows.
                    let others: f32 = now.iter().sum::<f32>() - now[col];
                    let most = (*room - others).max(now[col]).max(LEAST_COLUMN);
                    let w = (now[col] + d).clamp(LEAST_COLUMN, most);
                    now[col] = if most - w <= SNAP { most } else { w };
                }
                self.hold = Some((first, now));
            }
            Some(TableDrag::Row { y0, to, moved, .. }) => {
                *moved |= (y - *y0).abs() > DRAG_FROM;
                *to = row_to;
            }
            Some(TableDrag::Column { x0, to, moved, .. }) => {
                *moved |= (x - *x0).abs() > DRAG_FROM;
                *to = col_to;
            }
            None => return false,
        }
        cx.notify();
        true
    }

    /// The end of a drag. A handle pressed and not moved opens its menu.
    pub(super) fn drop_control(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.table_drag.take() else { return false };
        match drag {
            TableDrag::Width { first, cols, room, .. } => {
                let now = self.hold.take().map(|(_, c)| c).unwrap_or_default();
                if now != cols {
                    if let Some(t) = self.table(first) {
                        let last = t.last;
                        let lines: Vec<String> = (first..=last).map(|l| self.doc.line(l).to_string()).collect();
                        let mut s = Sheet::read(&lines);
                        s.set_widths(&now, room);
                        let cell = self.cell_of(self.sel.head).filter(|c| c.table == first);
                        self.write_sheet(first, last, &s, cell.map_or(0, |c| c.row), cell.map_or(0, |c| c.col), cx);
                    }
                }
            }
            TableDrag::Row { first, row, to, moved, at, .. } => {
                if moved && to != row {
                    self.table_moved(first, row, to, false, cx);
                } else if !moved {
                    self.grip_menu(CellAt { table: first, row, col: 0 }, Scope::Row, at, cx);
                }
            }
            TableDrag::Column { first, col, to, moved, at, .. } => {
                if moved && to != col {
                    self.table_moved(first, col, to, true, cx);
                } else if !moved {
                    self.grip_menu(CellAt { table: first, row: 0, col }, Scope::Column, at, cx);
                }
            }
        }
        cx.notify();
        true
    }

    fn grip_menu(&mut self, cell: CellAt, scope: Scope, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(facts) = self.table_facts(cell) {
            cx.emit(super::EditorEvent::Menu(at, super::MenuAt { table: Some((cell, scope, facts)), ..Default::default() }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{held_in_cell, strip_in};

    #[test]
    fn a_bar_stays_in_its_cell() {
        assert_eq!(held_in_cell("| a", "b|c", " |"), "b\\|c");
        assert_eq!(held_in_cell("| a", "b\nc", " |"), "b<br>c");
        // After a backslash the bar has its own already.
        assert_eq!(held_in_cell("| a\\", "|", " |"), "|");
        assert_eq!(held_in_cell("| a\\\\", "|", " |"), "\\|");
        // A backslash against a bar, the row's or a written one's.
        assert_eq!(held_in_cell("|a", "\\", "|b|"), "\\\\");
        assert_eq!(held_in_cell("| a", "\\", "\\| |"), "\\\\");
        assert_eq!(held_in_cell("| a", "\\", " |"), "\\");
        assert_eq!(held_in_cell("| a\\", "b", "| "), "b");
        assert_eq!(held_in_cell("| a\\", "", "| "), "");
    }

    #[test]
    fn the_strip_under_a_table_keeps_to_its_room() {
        assert_eq!(strip_in(f32::MAX), Some((5., 21.)));
        assert!(strip_in(9.6).is_some_and(|(from, to)| from > 0. && to < 9.6));
        assert_eq!(strip_in(0.), None);
    }
}
