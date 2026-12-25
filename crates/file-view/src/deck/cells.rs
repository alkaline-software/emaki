//! Cells of a table chosen together: dragged over, drawn filled, and joined,
//! colored, dressed, emptied, copied and taken out as one. The engine keeps
//! which they are (`Selection::cells`) and joins and colors them; the rest
//! of what is done to several is done here, a cell at a time.
//!
//! A joined cell covers others, whose words are nowhere on the slide. The
//! keys and the pointer go past those, and rows and columns come and go
//! round one without breaking it.

use deckcraft_model::table::Cell as TableCell;
use deckcraft_model::Table;

use super::*;

/// A table's cells from one corner to the other.
pub(super) type Block = (ShapeId, At, At);

/// A joined cell: its corners, and the cell as it stands.
type Joined = (At, At, TableCell);

fn table_of(st: &DocState, id: ShapeId) -> Option<&Table> {
    match &st.shape(id)?.kind {
        ShapeKind::Table(t) => Some(t),
        _ => None,
    }
}

fn covered(t: &Table, (r, c): At) -> bool {
    t.cell(r, c).is_none_or(|c| c.is_covered())
}

/// Every joined cell of a table.
fn joined(t: &Table) -> Vec<Joined> {
    let mut out = Vec::new();
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate().filter(|(_, k)| !k.is_covered()) {
            let (down, right) = (cell.row_span.max(1) as usize, cell.grid_span.max(1) as usize);
            if down * right > 1 {
                let to = ((r + down).min(t.n_rows()).max(1) - 1, (c + right).min(t.n_cols()).max(1) - 1);
                out.push(((r, c), to, cell.clone()));
            }
        }
    }
    out
}

/// A block from two of its corners, wide enough that no joined cell is half
/// in it.
fn whole(t: &Table, a: At, b: At) -> (At, At) {
    let last = (t.n_rows().saturating_sub(1), t.n_cols().saturating_sub(1));
    let (mut from, mut to) = ((a.0.min(b.0).min(last.0), a.1.min(b.1).min(last.1)), (a.0.max(b.0).min(last.0), a.1.max(b.1).min(last.1)));
    let joined = joined(t);
    loop {
        let was = (from, to);
        for (x, y, _) in &joined {
            if x.0 <= to.0 && y.0 >= from.0 && x.1 <= to.1 && y.1 >= from.1 {
                from = (from.0.min(x.0), from.1.min(x.1));
                to = (to.0.max(y.0), to.1.max(y.1));
            }
        }
        if was == (from, to) {
            return was;
        }
    }
}

/// The cells of a block that are on the slide, a row after another.
pub(super) fn within(t: &Table, from: At, to: At) -> Vec<At> {
    (from.0..=to.0).flat_map(|r| (from.1..=to.1).map(move |c| (r, c))).filter(|at| !covered(t, *at)).collect()
}

/// Something done with the words of each cell of a block selected, and the
/// block chosen again. Whether any of it was done.
pub(super) fn each(s: &mut Session, (id, from, to): Block, f: &mut dyn FnMut(&mut Session) -> bool) -> bool {
    let Some(cells) = s.active().and_then(|st| Some(within(table_of(st, id)?, from, to))) else { return false };
    let mut done = false;
    for (r, c) in cells {
        if s.execute("text.edit", &json!({"id": id.0, "cell": [r, c]})).is_ok() && s.execute("text.selectAll", &json!({})).is_ok() {
            done |= f(s);
        }
    }
    let _ = s.execute("table.selectCells", &json!({"id": id.0, "from": [from.0, from.1], "to": [to.0, to.1]}));
    done
}

/// Rows or columns put in or taken out.
#[derive(Clone, Copy)]
struct Lines {
    rows: bool,
    at: usize,
    n: usize,
    gone: bool,
}

impl Lines {
    fn of(&self, at: At) -> usize {
        if self.rows { at.0 } else { at.1 }
    }

    /// A joined cell's first and last line after it: none when all of it is
    /// gone.
    fn after(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        if !self.gone {
            // One put in between two that are joined is joined with them.
            let on = |k: usize| if k >= self.at { k + self.n } else { k };
            return Some((on(from), if to >= self.at && from < self.at { to + self.n } else { on(to) }));
        }
        let end = self.at + self.n;
        let left = |k: usize| k.min(self.at) + k.saturating_sub(end);
        let (a, b) = (left(from), left(to + 1));
        (b > a).then(|| (a, b - 1))
    }

    /// Done to a table by the engine a line at a time, and every joined cell
    /// joined again where it now is, with its words.
    fn run(&self, s: &mut Session, id: ShapeId) -> bool {
        let Some(was) = s.active().and_then(|st| table_of(st, id)).map(joined) else { return false };
        let cmd = match (self.rows, self.gone) {
            (true, false) => "table.insertRowAbove",
            (false, false) => "table.insertColumnLeft",
            (true, true) => "table.deleteRow",
            (false, true) => "table.deleteColumn",
        };
        let line = if self.rows { "row" } else { "col" };
        for _ in 0..self.n {
            if s.execute(cmd, &json!({"id": id.0, line: self.at})).is_err() {
                return false;
            }
        }
        let Ok(st) = s.doc_mut() else { return true };
        let sel = st.selection.clone();
        let Some(ShapeKind::Table(t)) = deckcraft_engine::shapes_mut(Arc::make_mut(&mut st.doc), &sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) else { return true };
        for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
            (cell.h_merge, cell.v_merge, cell.grid_span, cell.row_span) = (false, false, 1, 1);
        }
        for (from, to, cell) in was {
            let Some((a, b)) = self.after(self.of(from), self.of(to)) else { continue };
            let ((r0, c0), (r1, c1)) = if self.rows { ((a, from.1), (b, to.1)) } else { ((from.0, a), (to.0, b)) };
            for r in r0..=r1 {
                for c in c0..=c1 {
                    if let Some(k) = t.cell_mut(r, c) {
                        if (r, c) == (r0, c0) {
                            *k = TableCell { grid_span: (c1 - c0 + 1) as u32, row_span: (r1 - r0 + 1) as u32, ..cell.clone() };
                        } else {
                            (k.h_merge, k.v_merge) = (c > c0, r > r0);
                        }
                    }
                }
            }
        }
        true
    }
}

impl DeckPane {
    fn table(&self, id: ShapeId) -> Option<&Table> {
        table_of(self.state()?, id)
    }

    /// The cells chosen together, while no words are being written.
    pub(super) fn cells_chosen(&self) -> Option<Block> {
        chosen(self.state()?)
    }

    /// The cells from one to another chosen. One alone is written in.
    fn choose_cells(&mut self, id: ShapeId, from: At, to: At, cx: &mut Context<Self>) {
        self.pending.clear();
        self.run("table.selectCells", json!({"id": id.0, "from": [from.0, from.1], "to": [to.0, to.1]}), cx);
    }

    /// The pointer dragged from a cell: over another it chooses all between
    /// them, and back in the first its words again. Whether cells are
    /// chosen.
    pub(super) fn drag_cells(&mut self, p: deckcraft_engine::geom::Point, cx: &mut Context<Self>) -> bool {
        let Some((id, from, at)) = self.cells_from else { return false };
        let Some(to) = self.state().and_then(|st| {
            let shape = st.shape(id)?;
            let q = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape).affine().inverse() * p;
            Some(place::cell_at(st, table_of(st, id)?, q))
        }) else {
            return false;
        };
        let now = self.cells_chosen();
        if to == from {
            if now.is_some() {
                self.run("text.edit", json!({"id": id.0, "cell": [from.0, from.1], "at": [at.0, at.1]}), cx);
            }
            return false;
        }
        let want = self.table(id).map(|t| whole(t, from, to));
        if now.map(|(_, a, b)| (a, b)) != want {
            self.choose_cells(id, from, to, cx);
        }
        true
    }

    /// ⇧ and a press in another cell than the one written in: all between.
    pub(super) fn reach_cell(&mut self, id: ShapeId, to: At, cx: &mut Context<Self>) -> bool {
        let from = self.writing().filter(|t| t.shape == id).and_then(|t| t.cell).or_else(|| self.cells_chosen().filter(|b| b.0 == id).map(|b| b.1));
        match from {
            Some(from) if from != to => {
                self.choose_cells(id, from, to, cx);
                true
            }
            _ => false,
        }
    }

    /// The caret put in a cell, with its words selected where `all` says so.
    fn into_cell(&mut self, id: ShapeId, at: At, all: bool, cx: &mut Context<Self>) {
        self.pending.clear();
        self.run("text.edit", json!({"id": id.0, "cell": [at.0, at.1]}), cx);
        if all {
            self.run("text.selectAll", json!({}), cx);
        }
    }

    /// A key while cells are chosen together, and Tab in any cell. Whether it
    /// was one of theirs.
    pub(super) fn cells_key(&mut self, key: &str, cmd: bool, shift: bool, cx: &mut Context<Self>) -> bool {
        if key == "tab" && !cmd {
            let here = self.writing().and_then(|t| Some((t.shape, t.cell?))).or_else(|| self.cells_chosen().map(|b| (b.0, b.1)));
            return here.is_some_and(|(id, at)| self.next_cell(id, at, shift, cx));
        }
        if !cmd && matches!(key, "left" | "right" | "up" | "down") && self.arrow_from_cell(key, shift, cx) {
            return true;
        }
        let Some((id, from, to)) = self.cells_chosen().filter(|_| !cmd) else { return false };
        match key {
            "backspace" | "delete" => {
                self.empty_cells(cx);
            }
            "left" | "up" | "enter" | "home" | "f2" => self.into_cell(id, from, key == "enter" || key == "f2", cx),
            "right" | "down" | "end" => {
                let last = self.table(id).and_then(|t| within(t, from, to).pop()).unwrap_or(from);
                self.into_cell(id, last, false, cx);
            }
            _ => return false,
        }
        true
    }

    /// An arrow at the edge of a cell's words: into the cell beside it, or, with ⇧, both cells chosen. Whether it left the cell.
    fn arrow_from_cell(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let (down, right) = match key {
            "up" => (-1, 0),
            "down" => (1, 0),
            "left" => (0, -1),
            _ => (0, 1),
        };
        // A block chosen grows and shrinks at the end it was last carried to.
        if let Some((id, a, b)) = self.state().and_then(|st| st.selection.cells).filter(|_| self.cells_chosen().is_some()) {
            if let (true, Some(to)) = (shift, self.table(id).and_then(|t| past(t, b, down, right))) {
                self.choose_cells(id, a, to, cx);
            }
            return shift;
        }
        let Some((t, at)) = self.writing().cloned().and_then(|t| Some((t.clone(), t.cell?))) else { return false };
        if t.is_range() && !shift {
            return false;
        }
        let Some(((layout, by), body)) = self.state().and_then(|st| Some((place::words(st, &t)?, place::body(st, &t)?))) else { return false };
        let caret = place::pos(t.caret);
        let x = self.column.as_ref().filter(|(was, _)| *was == t).map(|(_, x)| *x).or_else(|| layout.caret(caret).map(|c| c.0)).unwrap_or(0.);
        let edge = match key {
            "left" => t.caret == (0, 0),
            "right" => t.caret == edit::end(body),
            _ => {
                let to = layout.vertical(caret, key == "down", x);
                let y = |p| layout.caret(p).map_or(0., |c: (f64, f64, f64)| c.1);
                (y(to) - y(caret)).abs() < 0.5
            }
        };
        if !edge {
            return false;
        }
        let Some(table) = self.table(t.shape) else { return false };
        let to = if down != 0 || shift {
            past(table, at, down, right)
        } else {
            // Along a row and on to the next one, as Tab goes.
            let all = within(table, (0, 0), (table.n_rows().saturating_sub(1), table.n_cols().saturating_sub(1)));
            all.iter().position(|c| *c == at).and_then(|n| all.get(n.checked_add_signed(right)?).copied())
        };
        let Some(to) = to else { return false };
        if shift {
            self.choose_cells(t.shape, at, to, cx);
            return true;
        }
        let spot = by * deckcraft_engine::geom::Point::new(x, 0.);
        self.into_cell(t.shape, to, false, cx);
        // Under where it was, on the line it comes to first.
        let next = TextSel { cell: Some(to), ..t };
        let place = self.state().and_then(|st| {
            let (layout, by) = place::words(st, &next)?;
            let line = if key == "down" { layout.lines.first() } else { layout.lines.last() }?;
            let x = (by.inverse() * spot).x;
            Some(match key {
                "right" => (0, 0),
                "left" => edit::end(place::body(st, &next)?),
                _ => {
                    let at = layout.hit(deckcraft_engine::geom::Point::new(x, (line.top + line.bottom) / 2.));
                    (at.para, at.ch)
                }
            })
        });
        if let Some(at) = place {
            self.run("text.select", json!({"anchor": [at.0, at.1], "caret": [at.0, at.1]}), cx);
        }
        true
    }

    /// ⌘A in a table: a cell's words are chosen first, and with them chosen, or none there, every cell. Whether it was the cells' to do.
    pub(super) fn choose_all_cells(&mut self, cx: &mut Context<Self>) -> bool {
        let id = match self.writing() {
            Some(t) if t.cell.is_some() => {
                let whole = self.state().and_then(|st| place::body(st, t)).is_some_and(|b| t.ordered() == ((0, 0), edit::end(b)));
                if !whole {
                    return false;
                }
                t.shape
            }
            _ => match self.cells_chosen() {
                Some((id, ..)) => id,
                None => return false,
            },
        };
        let Some(last) = self.table(id).map(|t| (t.n_rows().saturating_sub(1), t.n_cols().saturating_sub(1))) else { return false };
        if last != (0, 0) {
            self.choose_cells(id, (0, 0), last, cx);
        }
        true
    }

    /// Words with a tab between two and a line a row, as a sheet and a table copy them, put into cells from the one written in on, with more rows and columns where there are too few. Whether there was a cell to begin at.
    pub(super) fn paste_cells(&mut self, words: &str, cx: &mut Context<Self>) -> bool {
        let Some((id, at)) = self.cells_chosen().map(|b| (b.0, b.1)).or_else(|| self.writing().and_then(|t| Some((t.shape, t.cell?)))) else { return false };
        let rows: Vec<Vec<&str>> = words.trim_end_matches('\n').split('\n').map(|r| r.split('\t').collect()).collect();
        let wide = rows.iter().map(|r| r.len()).max().unwrap_or(1);
        let Some((n_rows, n_cols)) = self.table(id).map(|t| (t.n_rows(), t.n_cols())) else { return false };
        let last = (at.0 + rows.len() - 1, at.1 + wide - 1);
        let done = self.as_one("Paste", |s| {
            for (rows, at, want) in [(true, n_rows, last.0 + 1), (false, n_cols, last.1 + 1)] {
                if want > at && !(Lines { rows, at, n: want - at, gone: false }).run(s, id) {
                    return false;
                }
            }
            for (r, row) in rows.iter().enumerate() {
                for (c, words) in row.iter().enumerate() {
                    let to = (at.0 + r, at.1 + c);
                    if s.active().and_then(|st| table_of(st, id)).is_none_or(|t| covered(t, to)) {
                        continue;
                    }
                    let _ = s.execute("text.edit", &json!({"id": id.0, "cell": [to.0, to.1]}));
                    let _ = s.execute("text.selectAll", &json!({}));
                    if !(place::type_over(s, words) || s.execute("text.insert", &json!({"text": words})).is_ok()) {
                        return false;
                    }
                }
            }
            true
        }, cx);
        if done {
            self.choose_cells(id, at, last, cx);
        }
        true
    }

    fn empty_cells(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(block) = self.cells_chosen() else { return false };
        self.as_one("Delete", |s| each(s, block, &mut |s| !s.active().is_some_and(|d| d.selection.text.as_ref().is_some_and(|t| t.is_range())) || s.execute("text.delete", &json!({})).is_ok()), cx)
    }

    /// The next cell on the slide, or the one before: past those a joined
    /// one covers, and past the last a new row.
    fn next_cell(&mut self, id: ShapeId, (r, c): At, back: bool, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.table(id) else { return false };
        let all = within(t, (0, 0), (t.n_rows().saturating_sub(1), t.n_cols().saturating_sub(1)));
        let to = if back { all.iter().rev().find(|x| **x < (r, c)).or(all.first()) } else { all.iter().find(|x| **x > (r, c)) }.copied();
        let rows = t.n_rows();
        match to {
            Some(at) => self.into_cell(id, at, true, cx),
            None => {
                self.as_one("Insert Row", |s| Lines { rows: true, at: rows, n: 1, gone: false }.run(s, id), cx);
                self.into_cell(id, (rows, 0), false, cx);
            }
        }
        true
    }

    /// The words of the cells chosen, a tab between two and a line a row, as
    /// a sheet and a table elsewhere take them.
    pub(super) fn copy_cells(&mut self, cut: bool, cx: &mut Context<Self>) {
        let Some((id, from, to)) = self.cells_chosen() else { return };
        let Some(t) = self.table(id) else { return };
        let row = |r: usize| (from.1..=to.1).map(|c| t.cell(r, c).filter(|k| !k.is_covered()).map(|k| k.text.text().replace(['\n', '\u{b}', '\t'], " ")).unwrap_or_default()).collect::<Vec<_>>().join("\t");
        let words = (from.0..=to.0).map(row).collect::<Vec<_>>().join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(words));
        if cut {
            self.empty_cells(cx);
        }
    }

    /// A command of a table's on the cells chosen, or on the one written in.
    /// None where it is the engine's to do as it stands.
    pub(super) fn on_cells(&mut self, cmd: &str, cx: &mut Context<Self>) -> Option<bool> {
        let block = self.cells_chosen();
        let (id, from, to) = block.or_else(|| {
            let (id, at) = self.writing().and_then(|t| Some((t.shape, t.cell?)))?;
            // Joined, it is as many rows and columns as it covers.
            let (a, b) = whole(self.table(id)?, at, at);
            Some((id, a, b))
        })?;
        let (rows, cols) = self.table(id).map(|t| (t.n_rows(), t.n_cols()))?;
        let many = block.is_some();
        let count = |a: usize, b: usize| if many { b - a + 1 } else { 1 };
        let lines = match cmd {
            "table.merge" if many => {
                let done = self.run(cmd, json!({"id": id.0, "from": [from.0, from.1], "to": [to.0, to.1]}), cx);
                if done {
                    self.into_cell(id, from, false, cx);
                }
                return Some(done);
            }
            "table.insertRowAbove" => Lines { rows: true, at: from.0, n: count(from.0, to.0), gone: false },
            "table.insertRowBelow" => Lines { rows: true, at: to.0 + 1, n: count(from.0, to.0), gone: false },
            "table.insertColumnLeft" => Lines { rows: false, at: from.1, n: count(from.1, to.1), gone: false },
            "table.insertColumnRight" => Lines { rows: false, at: to.1 + 1, n: count(from.1, to.1), gone: false },
            "table.deleteRow" => Lines { rows: true, at: from.0, n: to.0 - from.0 + 1, gone: true },
            "table.deleteColumn" => Lines { rows: false, at: from.1, n: to.1 - from.1 + 1, gone: true },
            _ => return None,
        };
        // Every row taken out is the table taken out.
        if lines.gone && lines.n == if lines.rows { rows } else { cols } {
            self.leave_words(cx);
            return Some(self.run("edit.delete", json!({"ids": [id.0]}), cx));
        }
        let done = self.as_one("Table", |s| lines.run(s, id), cx);
        if done {
            let at = match lines {
                Lines { rows: true, at, .. } => (at.min(rows + lines.n - 1), from.1),
                Lines { at, .. } => (from.0, at.min(cols + lines.n - 1)),
            };
            let at = if lines.gone { (at.0.min(rows.saturating_sub(if lines.rows { lines.n } else { 0 } + 1)), at.1.min(cols.saturating_sub(if lines.rows { 0 } else { lines.n } + 1))) } else { at };
            let at = self.table(id).map_or(at, |t| if covered(t, at) { whole(t, at, at).0 } else { at });
            self.into_cell(id, at, false, cx);
        }
        Some(done)
    }
}

/// The cell one on from another, past all that a joined one covers. None at the table's edge.
fn past(t: &Table, at: At, down: isize, right: isize) -> Option<At> {
    let (from, to) = whole(t, at, at);
    let r = if down > 0 { to.0 } else { from.0 }.checked_add_signed(down).filter(|r| *r < t.n_rows())?;
    let c = if right > 0 { to.1 } else { from.1 }.checked_add_signed(right).filter(|c| *c < t.n_cols())?;
    Some(whole(t, (r, c), (r, c)).0)
}

/// The cells chosen together in a deck, whole.
pub(super) fn chosen(st: &DocState) -> Option<Block> {
    let sel = &st.selection;
    let (id, a, b) = sel.cells.filter(|(id, ..)| sel.text.is_none() && sel.shapes == [*id])?;
    let (from, to) = whole(table_of(st, id)?, a, b);
    Some((id, from, to))
}

#[cfg(test)]
mod tests {
    use super::{chosen, each, json, past, table_of, whole, within, At, Lines, Session, ShapeId, Table};

    fn table(rows: usize, cols: usize) -> (Session, ShapeId) {
        let mut s = Session::with_new();
        let id = s.execute("insert.table", &json!({"rows": rows, "cols": cols})).unwrap()["id"].as_u64().unwrap() as u32;
        for r in 0..rows {
            for c in 0..cols {
                s.execute("text.set", &json!({"id": id, "cell": [r, c], "text": format!("{r}{c}")})).unwrap();
            }
        }
        (s, ShapeId(id))
    }

    fn join(s: &mut Session, id: ShapeId, from: At, to: At) {
        s.execute("table.merge", &json!({"id": id.0, "from": [from.0, from.1], "to": [to.0, to.1]})).unwrap();
    }

    fn at(s: &Session, id: ShapeId) -> &Table {
        table_of(s.doc().unwrap(), id).unwrap()
    }

    #[test]
    fn a_block_takes_in_the_whole_of_a_joined_cell() {
        let (mut s, id) = table(4, 4);
        join(&mut s, id, (1, 1), (2, 2));
        assert_eq!(whole(at(&s, id), (0, 0), (1, 1)), ((0, 0), (2, 2)));
        assert_eq!(whole(at(&s, id), (3, 3), (2, 3)), ((2, 3), (3, 3)));
        assert_eq!(within(at(&s, id), (1, 1), (2, 3)), [(1, 1), (1, 3), (2, 3)]);
    }

    #[test]
    fn an_arrow_goes_past_the_whole_of_a_joined_cell() {
        let (mut s, id) = table(4, 4);
        join(&mut s, id, (1, 1), (2, 2));
        let t = at(&s, id);
        assert_eq!((past(t, (0, 2), 1, 0), past(t, (1, 1), 1, 0), past(t, (1, 1), 0, 1), past(t, (2, 3), 0, -1)), (Some((1, 1)), Some((3, 1)), Some((1, 3)), Some((1, 1))));
        assert_eq!((past(t, (0, 0), -1, 0), past(t, (3, 3), 0, 1)), (None, None));
    }

    #[test]
    fn what_is_done_to_a_block_is_done_to_its_cells_alone() {
        let (mut s, id) = table(3, 3);
        assert!(each(&mut s, (id, (0, 0), (1, 1)), &mut |s| s.execute("format.bold", &json!({"on": true})).is_ok()));
        let bold = |r, c| at(&s, id).cell(r, c).unwrap().text.paragraphs[0].runs[0].props.bold == Some(true);
        assert!(bold(0, 0) && bold(1, 1) && !bold(2, 0) && !bold(0, 2));
        assert_eq!(chosen(s.doc().unwrap()), Some((id, (0, 0), (1, 1))));
    }

    #[test]
    fn rows_come_and_go_round_a_joined_cell() {
        let (mut s, id) = table(4, 2);
        join(&mut s, id, (1, 0), (2, 0));
        let span = |s: &Session, r| at(s, id).cell(r, 0).map(|c| (c.row_span, c.v_merge)).unwrap();
        // One put in its middle is joined with it.
        assert!(Lines { rows: true, at: 2, n: 1, gone: false }.run(&mut s, id));
        assert_eq!((span(&s, 1), span(&s, 2), span(&s, 3), span(&s, 4)), ((3, false), (1, true), (1, true), (1, false)));
        // Its first row gone, it stands a row lower down with its words.
        assert!(Lines { rows: true, at: 1, n: 1, gone: true }.run(&mut s, id));
        assert_eq!((span(&s, 1), span(&s, 2), span(&s, 3)), ((2, false), (1, true), (1, false)));
        assert_eq!(at(&s, id).cell(1, 0).unwrap().text.text(), "10\n20");
        // One before it moves it.
        assert!(Lines { rows: true, at: 0, n: 2, gone: false }.run(&mut s, id));
        assert_eq!(span(&s, 3), (2, false));
        // All of it gone, nothing is left covered.
        assert!(Lines { rows: true, at: 3, n: 2, gone: true }.run(&mut s, id));
        assert!(at(&s, id).rows.iter().flat_map(|r| &r.cells).all(|c| !c.is_covered() && c.row_span == 1));
    }
}
