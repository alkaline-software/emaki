//! Cells selected as a block: a selection from one cell of a table to
//! another is every cell between the two, whole, as Word has it and as the
//! table's own tools take it. The engine's selection is a run of words from
//! one place to another, so what is done to a block is done here cell by
//! cell, in one step of undo.

use wordcraft_doc::edit::Fragment;
use wordcraft_doc::props::{Border, BorderStyle};
use wordcraft_doc::{Block, Path as At, StoryRef, Table};
use wordcraft_engine::{ColumnBlock, Selection};
use wordcraft_geom::Rect;
use wordcraft_layout::Placed;

use super::*;

/// The cells of a block: rows of one table, first and last, and the columns of its grid from one to before another. A row with cells merged across has fewer than its neighbors, so a cell is told by where it stands.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cells {
    story: StoryRef,
    table: At,
    rows: (usize, usize),
    grid: (usize, usize),
}

/// All of a row.
pub(super) const WHOLE: (usize, usize) = (0, usize::MAX);

/// The columns of the grid a cell of a row stands over.
pub(super) fn over(table: &Table, row: usize, cell: usize) -> (usize, usize) {
    let from = table.grid_col(row, cell);
    (from, from + table.rows.get(row).and_then(|r| r.cells.get(cell)).map_or(1, |c| c.span()))
}

impl Cells {
    pub(super) fn new(story: StoryRef, table: At, rows: (usize, usize), grid: (usize, usize)) -> Cells {
        Cells { story, table, rows, grid }
    }

    /// One cell, by its number in its row.
    fn one(doc: &wordcraft_doc::Document, story: StoryRef, table: At, row: usize, cell: usize) -> Option<Cells> {
        let grid = over(doc.table(story, &table)?, row, cell);
        Some(Cells { story, table, rows: (row, row), grid })
    }

    /// Which of a row's cells are of the block, first and last.
    fn in_row(&self, table: &Table, row: usize) -> Option<(usize, usize)> {
        let cells = table.rows.get(row)?.cells.len();
        let mut on = (0..cells).filter(|c| {
            let (from, to) = over(table, row, *c);
            from < self.grid.1 && to > self.grid.0
        });
        let first = on.next()?;
        Some((first, on.last().unwrap_or(first)))
    }

    /// From the start of the first cell to the end of the last, each of a row whose cells stand within the block's columns: one merged across past them would widen it.
    pub(super) fn ends(&self, doc: &wordcraft_doc::Document) -> Option<(Pos, Pos)> {
        let table = doc.table(self.story, &self.table)?;
        let within = |row: &usize| self.in_row(table, *row).is_some_and(|(a, b)| over(table, *row, a).0 >= self.grid.0 && over(table, *row, b).1 <= self.grid.1);
        let rows = self.rows.0..=self.rows.1.min(table.rows.len().checked_sub(1)?);
        let (first, last) = (rows.clone().find(within).unwrap_or(self.rows.0), rows.rev().find(within).unwrap_or(self.rows.1));
        let spans = Cells { rows: (first, last), ..self.clone() }.spans(doc);
        Some((spans.first()?.0.clone(), spans.last()?.1.clone()))
    }

    /// The block a selection is, when it goes from one cell to another.
    pub(super) fn of(doc: &wordcraft_doc::Document, sel: &Selection) -> Option<Cells> {
        let (a, b) = (&sel.anchor, &sel.focus);
        let ((table, r0, c0), (other, r1, c1)) = (a.path.cell()?, b.path.cell()?);
        if a.story != b.story || table != other || (r0, c0) == (r1, c1) {
            return None;
        }
        let t = doc.table(a.story, &table)?;
        let ((a0, a1), (b0, b1)) = (over(t, r0, c0), over(t, r1, c1));
        Some(Cells { story: a.story, table, rows: (r0.min(r1), r0.max(r1)), grid: (a0.min(b0), a1.max(b1)) })
    }

    /// Where the cells stand on the pages.
    pub(super) fn rects(&self, doc: &wordcraft_doc::Document, layout: &DocLayout) -> Vec<(usize, Rect)> {
        let Some(own) = doc.table(self.story, &self.table) else { return Vec::new() };
        let holds = |row: usize, cell: usize| (self.rows.0..=self.rows.1).contains(&row) && self.in_row(own, row).is_some_and(|(a, b)| (a..=b).contains(&cell));
        let on = |(page, p): (usize, &wordcraft_layout::Page)| {
            p.items.iter().chain(&p.header).chain(&p.footer).filter_map(|it| match it {
                Placed::Cell { rect, covered: false, table, row, cell, story } if *story == self.story && *table == self.table && holds(*row, *cell) => Some((page, *rect)),
                _ => None,
            }).collect::<Vec<_>>()
        };
        layout.pages.iter().enumerate().flat_map(on).collect()
    }

    /// Each cell's words from their start to their end, in the document's order.
    fn spans(&self, doc: &wordcraft_doc::Document) -> Vec<(Pos, Pos)> {
        let Some(table) = doc.table(self.story, &self.table) else { return Vec::new() };
        let mut out = Vec::new();
        for (r, row) in table.rows.iter().enumerate().take(self.rows.1 + 1).skip(self.rows.0) {
            let Some((first, last)) = self.in_row(table, r) else { continue };
            for (c, cell) in row.cells.iter().enumerate().take(last + 1).skip(first) {
                let at = |block: usize| At([&self.table.0[..], &[r as u32, c as u32, block as u32]].concat());
                let first = cell.blocks.iter().position(|b| matches!(**b, Block::Para(_)));
                let last = cell.blocks.iter().rposition(|b| matches!(**b, Block::Para(_)));
                if let (Some(first), Some(last)) = (first, last) {
                    let end = cell.blocks[last].as_para().map_or(0, |p| p.text.len());
                    out.push((Pos { story: self.story, path: at(first), off: 0 }, Pos { story: self.story, path: at(last), off: end }));
                }
            }
        }
        out
    }

    /// Every paragraph of the cells, whole, for what is done to words.
    fn lines(&self, doc: &wordcraft_doc::Document) -> Vec<(Pos, Pos)> {
        let mut out = Vec::new();
        for (a, b) in self.spans(doc) {
            for path in doc.paths_between(&a, &b) {
                let end = doc.para(self.story, &path).map_or(0, |p| p.text.len());
                out.push((Pos { story: self.story, path: path.clone(), off: 0 }, Pos { story: self.story, path, off: end }));
            }
        }
        out
    }

    /// The cells as a table of their own, and its words, a tab between two.
    fn copied(&self, doc: &wordcraft_doc::Document) -> Option<(Fragment, String)> {
        let table = doc.table(self.story, &self.table)?;
        let mut out = Table { rows: Vec::new(), grid: Vec::new(), ..table.clone() };
        let from = over(table, self.rows.0, self.in_row(table, self.rows.0)?.0).0;
        let mut wide = 0;
        for (r, row) in table.rows.iter().enumerate().take(self.rows.1 + 1).skip(self.rows.0) {
            let Some((first, last)) = self.in_row(table, r) else { continue };
            let mut row = row.clone();
            row.cells = row.cells.iter().take(last + 1).skip(first).cloned().collect();
            wide = wide.max(row.cells.iter().map(|c| c.span()).sum());
            out.rows.push(row);
        }
        out.grid = table.grid.iter().skip(from).take(wide).copied().collect();
        let mut words = String::new();
        let mut parts = std::collections::BTreeMap::new();
        let mut row = self.rows.0 as u32;
        for (i, (a, b)) in self.spans(doc).into_iter().enumerate() {
            let at = a.path.0[self.table.0.len()];
            if i > 0 {
                words.push(if at == row { '\t' } else { '\n' });
            }
            row = at;
            let piece = doc.copy_range(&a, &b);
            words.push_str(&piece.plain_text().replace('\n', " "));
            // A text box in a cell keeps its own words.
            parts.extend(piece.parts);
        }
        Some((Fragment { blocks: vec![Block::Table(out)], parts }, words))
    }
}

impl WordPane {
    /// The cells selected as a block.
    pub(super) fn cells(&self) -> Option<Cells> {
        Cells::of(&self.session.doc, &self.session.sel)
    }

    /// What is selected, as it is lit on the pages.
    pub(super) fn lit_rects(&self, layout: &DocLayout) -> Vec<(usize, Rect)> {
        if let Some(cells) = self.cells() {
            return cells.rects(&self.session.doc, layout);
        }
        let (a, b) = self.session.sel.ordered();
        if a == b { Vec::new() } else { layout.selection_rects(&self.session.doc, &a, &b, self.session.page_hint) }
    }

    /// The same on the pages in view alone, a table's row taken whole lit cell by cell as Word has it. All of a long document chosen was measured again at each frame.
    pub(super) fn lit_in(&self, layout: &DocLayout, (first, last): (usize, usize)) -> Vec<(usize, Rect)> {
        let (a, b) = self.session.sel.ordered();
        if a == b || self.cells().is_some() {
            return self.lit_rects(layout);
        }
        let doc = &self.session.doc;
        let (mut from, mut to) = (a.clone(), b.clone());
        if let Some((top, foot)) = find::body_in(layout, (first, last)).filter(|_| a.story == StoryRef::Body) {
            (from, to) = (from.max(top), to.min(foot));
        }
        let (first, last) = (first.saturating_sub(1), (last + 1).min(layout.pages.len().saturating_sub(1)));
        let mut whole = Vec::new();
        let mut seen: HashMap<(At, usize), bool> = HashMap::new();
        for page in first..=last {
            let Some(p) = layout.pages.get(page) else { continue };
            for it in p.items.iter().chain(&p.header).chain(&p.footer) {
                let Placed::Cell { rect, covered: false, table, row, story, .. } = it else { continue };
                if *story == a.story && *seen.entry((table.clone(), *row)).or_insert_with(|| row_taken(doc, &a, &b, table, *row)) {
                    whole.push((page, *rect));
                }
            }
        }
        let words = if from < to { layout.selection_rects(doc, &from, &to, self.session.page_hint) } else { Vec::new() };
        let within = |page: usize, r: &Rect| whole.iter().any(|(p, c)| *p == page && r.x >= c.x - 0.5 && r.x < c.x + c.w && r.y + r.h / 2. > c.y && r.y + r.h / 2. < c.y + c.h);
        let mut lit: Vec<(usize, Rect)> = words.into_iter().filter(|(page, r)| !within(*page, r)).collect();
        // A table within a cell that is lit is lit with it.
        let outer: Vec<(usize, Rect)> = whole.iter().filter(|(p, r)| !whole.iter().any(|(q, o)| p == q && o != r && r.x >= o.x && r.y >= o.y && r.x + r.w <= o.x + o.w && r.y + r.h <= o.y + o.h)).copied().collect();
        lit.extend(outer);
        lit
    }

    /// A drag that goes from inside a table to outside it, or the other way, takes the table's rows whole. The place it ends at, with where it began put right.
    pub(super) fn over_rows(&mut self, to: Pos) -> Pos {
        let from = self.hand.began(&self.session.sel.anchor);
        let (a, b) = rows_whole(&self.session.doc, from, to);
        self.session.sel.anchor = a;
        b
    }

    /// The engine told of the block, so what it does to words it does to
    /// the cells' and to none beside them.
    pub(super) fn tell_cells(&mut self) {
        if let Some(cells) = self.cells() {
            self.session.column = Some(ColumnBlock { sel: self.session.sel.clone(), anchor_x: 0., focus_x: 0., segments: cells.lines(&self.session.doc) });
        }
    }

    /// The words of the cells chosen gone and the caret in the first, for what is put in their place in the same step of undo. Run as words from one place to another, what was typed over three cells took the end of one and the start of the last.
    pub(super) fn clear_cells(&mut self) {
        let Some(cells) = self.cells() else { return };
        let was = self.session.rev();
        self.each_cell(&cells, "text.delete", &json!({}), false);
        if self.session.rev() != was {
            self.session.join_next_undo();
        }
    }

    /// Cells pasted in a table go over the ones there, from the first chosen or the caret's, with rows and columns made for those past its end. Whether they did.
    pub(super) fn paste_cells(&mut self, piece: &Fragment) -> bool {
        over_cells(&mut self.session, piece)
    }

    /// A command run on each cell of a block in turn, one step of undo for
    /// all of them. None when the command is not one of those, or no block
    /// is selected.
    pub(super) fn run_in_cells(&mut self, id: &str, params: &Value) -> Option<bool> {
        let cells = self.cells()?;
        match id {
            "edit.copy" | "edit.cut" => {
                let (fragment, words) = cells.copied(&self.session.doc)?;
                (self.session.clipboard, self.session.clipboard_text) = (Some(fragment), words);
                if id == "edit.cut" { self.each_cell(&cells, "text.delete", &json!({}), false) } else { Some(true) }
            }
            "text.delete" | "text.backspace" | "text.deleteWordBack" | "text.deleteWordForward" => self.each_cell(&cells, "text.delete", &json!({}), false),
            _ if id.starts_with("para.") => self.each_cell(&cells, id, params, true),
            // The engine has these for a table whole.
            "table.borders" => Some(line_cells(&mut self.session, &cells, params)),
            _ => None,
        }
    }

    fn each_cell(&mut self, cells: &Cells, id: &str, params: &Value, keeps: bool) -> Option<bool> {
        let was = self.session.sel.clone();
        let spans = cells.spans(&self.session.doc);
        let first = spans.first()?.0.clone();
        let (mut done, mut joins) = (false, false);
        // From the last, so the places before it stay where they are.
        for (a, b) in spans.into_iter().rev() {
            if !keeps && a == b {
                continue;
            }
            self.session.column = None;
            self.session.sel = Selection { anchor: a, focus: b };
            if joins {
                self.session.join_next_undo();
            }
            let ok = self.session.run(id, params).is_ok();
            (done, joins) = (done || ok, joins || ok);
        }
        self.session.sel = if keeps { was } else { Selection::caret(self.session.doc.clamp(&first)) };
        Some(done || !keeps)
    }
}

/// Whether a choice takes a row from its first cell's start to its last one's end, and is not of cells of that table alone.
fn row_taken(doc: &wordcraft_doc::Document, a: &Pos, b: &Pos, table: &At, row: usize) -> bool {
    let within = |p: &Pos| p.path.0.starts_with(&table.0);
    if within(a) && within(b) {
        return false;
    }
    let ends = Cells::new(a.story, table.clone(), (row, row), WHOLE).ends(doc);
    ends.is_some_and(|(from, to)| *a <= from && *b >= to)
}

/// The outermost table a place is in that another place is not in, and the row there.
fn row_apart(of: &Pos, other: &Pos) -> Option<(At, usize)> {
    let p = &of.path.0;
    (1..p.len()).step_by(3).find(|n| !other.path.0.starts_with(&p[..*n])).filter(|n| p.len() > n + 2).map(|n| (At(p[..n].to_vec()), p[n] as usize))
}

/// Two ends of a choice, each at the edge of its table's row where the other is outside that table.
fn rows_whole(doc: &wordcraft_doc::Document, from: Pos, to: Pos) -> (Pos, Pos) {
    let on = to >= from;
    let edge = |of: &Pos, other: &Pos, start: bool| {
        let (table, row) = row_apart(of, other)?;
        let (a, b) = Cells::new(of.story, table, (row, row), WHOLE).ends(doc)?;
        Some(if start { a } else { b })
    };
    if from.story != to.story {
        return (from, to);
    }
    let (a, b) = (edge(&from, &to, on), edge(&to, &from, !on));
    (a.unwrap_or(from), b.unwrap_or(to))
}

/// What is pasted as cells: one table, with nothing beside it but an empty line.
pub(super) fn one_table(piece: &Fragment) -> Option<&Table> {
    let mut tables = piece.blocks.iter().filter(|b| b.as_para().is_none_or(|p| !p.text.trim().is_empty()));
    match (tables.next(), tables.next()) {
        (Some(Block::Table(t)), None) => Some(t),
        _ => None,
    }
}

/// Lines on some cells of a table, as Word puts them on what is chosen: all round each, round the block, between its cells, or at one side of it. A line between two cells is the edge of both, so the cell beside the block has it too.
fn line_cells(s: &mut Session, cells: &Cells, with: &Value) -> bool {
    let kind = with["kind"].as_str().unwrap_or("all");
    let color = with["color"].as_str().and_then(wordcraft_doc::props::Rgb::parse);
    let line = if kind == "none" { Border { style: BorderStyle::None, width: 0., color: None, space: 0. } } else { Border { style: BorderStyle::Single, width: with["width"].as_f64().unwrap_or(0.5).clamp(0.25, 6.) as f32, color, space: 0. } };
    let within = |outer: bool, side: &str| match kind {
        "all" | "none" => true,
        "outside" => outer,
        "inside" => !outer,
        kind => outer && kind == side,
    };
    s.close_typing();
    s.checkpoint("Borders");
    let Ok(t) = s.doc.table_mut(cells.story, &cells.table) else { return false };
    let ((top, foot), (left, right)) = (cells.rows, cells.grid);
    for r in top.saturating_sub(1)..=(foot + 1).min(t.rows.len().saturating_sub(1)) {
        for c in 0..t.rows[r].cells.len() {
            let (from, to) = over(t, r, c);
            let (down, across) = ((top..=foot).contains(&r), from < right && to > left);
            // Its four edges, and whether each is the block's own edge or between two of its cells.
            let edges = match (down, across) {
                (true, true) => [within(r == top, "top"), within(r == foot, "bottom"), within(from <= left, "left"), within(to >= right, "right")],
                (false, true) => [r > foot && within(true, "bottom"), r < top && within(true, "top"), false, false],
                (true, false) => [false, false, from == right && within(true, "right"), to == left && within(true, "left")],
                _ => continue,
            };
            if !edges.contains(&true) {
                continue;
            }
            let cell = &mut t.rows[r].cells[c];
            let mut now = cell.props.borders.unwrap_or_default();
            for (edge, on) in [&mut now.top, &mut now.bottom, &mut now.left, &mut now.right].into_iter().zip(edges) {
                if on {
                    *edge = Some(line);
                }
            }
            cell.props.borders = Some(now);
            for block in &mut cell.blocks {
                if let Block::Para(p) = Arc::make_mut(block) {
                    p.touch();
                }
            }
        }
    }
    s.touch();
    true
}

fn over_cells(s: &mut Session, piece: &Fragment) -> bool {
    let Some(from) = one_table(piece) else { return false };
    let sel = s.sel.clone();
    let Some((table, row, cell)) = sel.ordered().0.path.cell() else { return false };
    let (row, cell) = Cells::of(&s.doc, &sel).and_then(|c| Some((c.rows.0, c.in_row(s.doc.table(c.story, &c.table)?, c.rows.0)?.0))).unwrap_or((row, cell));
    let story = sel.focus.story;
    let wide = from.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    s.close_typing();
    s.checkpoint("Paste");
    let Ok(t) = s.doc.table_mut(story, &table) else { return false };
    while t.rows.len() < row + from.rows.len() {
        let (n, last) = (t.rows.len(), t.rows.len() - 1);
        t.insert_row(n, last);
        if t.rows.len() == n {
            break;
        }
    }
    // Its columns share the width the table had.
    let had: f32 = t.grid.iter().sum();
    let short = (cell + wide).saturating_sub(t.rows[row].cells.len());
    (0..short).for_each(|_| t.insert_col(t.cols()));
    if short > 0 {
        let by = had / t.grid.iter().sum::<f32>().max(1.);
        t.grid.iter_mut().for_each(|w| *w *= by);
        t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| c.props.width = c.props.width.map(|w| w * by));
    }
    s.touch();
    let kept = s.clipboard.take();
    let mut last = None;
    for (r, of) in from.rows.iter().enumerate().rev() {
        for (c, one) in of.cells.iter().enumerate().rev() {
            let Some(at) = Cells::one(&s.doc, story, table.clone(), row + r, cell + c) else { continue };
            let Some((a, b)) = at.ends(&s.doc) else { continue };
            s.sel = Selection { anchor: a, focus: b };
            s.clipboard = Some(Fragment { blocks: one.blocks.iter().map(|b| (**b).clone()).collect(), parts: piece.parts.clone() });
            s.join_next_undo();
            let _ = s.run("edit.paste", &json!({}));
            last.get_or_insert(at);
        }
    }
    s.clipboard = kept;
    if let Some((_, end)) = last.and_then(|at| at.ends(&s.doc)) {
        s.sel = Selection::caret(end);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{over_cells, rows_whole, At, Block, Cells, Pos, Selection, StoryRef};
    use serde_json::json;
    use wordcraft_engine::Session;

    fn grid() -> Session {
        let mut s = Session::new(wordcraft_doc::Document::new());
        s.run("insert.table", &json!({"rows": 3, "cols": 3})).unwrap();
        for word in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"] {
            s.run("text.insert", &json!({ "text": word })).unwrap();
            if word != "C3" {
                s.run("text.tab", &json!({})).unwrap();
            }
        }
        s
    }

    fn at(s: &Session, row: u32, cell: u32, off: usize) -> Pos {
        let table = s.doc.para_paths(StoryRef::Body).into_iter().find_map(|p| p.cell()).unwrap().0;
        Pos { story: StoryRef::Body, path: At([&table.0[..], &[row, cell, 0]].concat()), off }
    }

    /// Lines on two cells of nine are theirs, with the edges they share with the cells round them, and are in the file.
    #[test]
    fn lines_go_on_the_cells_chosen() {
        let mut s = grid();
        let table = s.sel.focus.path.cell().unwrap().0;
        let block = Cells::new(StoryRef::Body, table.clone(), (1, 1), (0, 2));
        let sides = |s: &Session, r: usize, c: usize| {
            let doc = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
            let b = doc.table(StoryRef::Body, &table).unwrap().rows[r].cells[c].props.borders.unwrap_or_default();
            [b.top, b.bottom, b.left, b.right].map(|l| l.map(|l| l.width))
        };
        assert!(super::line_cells(&mut s, &block, &json!({"kind": "outside", "width": 2.0, "color": "AA2200"})));
        let on = Some(2.0);
        assert_eq!((sides(&s, 1, 0), sides(&s, 1, 1)), ([on, on, on, None], [on, on, None, on]));
        assert_eq!((sides(&s, 0, 0), sides(&s, 2, 1), sides(&s, 1, 2), sides(&s, 0, 2)), ([None, on, None, None], [on, None, None, None], [None, None, on, None], [None; 4]));
        s.undo();
        assert_eq!(sides(&s, 1, 0), [None; 4]);
        super::line_cells(&mut s, &block, &json!({"kind": "inside"}));
        assert_eq!((sides(&s, 1, 0), sides(&s, 1, 1), sides(&s, 0, 0)), ([None, None, None, Some(0.5)], [None, None, Some(0.5), None], [None; 4]));
    }

    /// From the line over a table to a cell of its second row, both rows are taken whole, and their cells lit.
    #[test]
    fn a_drag_into_a_table_takes_its_rows_whole() {
        let mut s = grid();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "After"})).unwrap();
        let below = s.sel.focus.clone();
        assert!(below.path.cell().is_none());
        let (a, b) = rows_whole(&s.doc, below.clone(), at(&s, 1, 1, 1));
        assert_eq!((&a, &b), (&below, &at(&s, 1, 0, 0)));
        let table = at(&s, 0, 0, 0).path.cell().unwrap().0;
        let taken = |row| super::row_taken(&s.doc, &b, &a, &table, row);
        assert_eq!([taken(0), taken(1), taken(2)], [false, true, true]);
        // From one cell to another it is the cells' own block.
        assert_eq!(rows_whole(&s.doc, at(&s, 0, 0, 1), at(&s, 1, 1, 1)), (at(&s, 0, 0, 1), at(&s, 1, 1, 1)));
    }

    /// Four cells pasted at C3 go over it, and the table grows by a row and a column; one undo takes them back.
    #[test]
    fn cells_pasted_in_a_table_go_over_its_cells() {
        let mut s = grid();
        let text = |s: &Session, row: u32, cell: u32| s.doc.para_at(&at(s, row, cell, 0)).map(|p| p.text.clone()).unwrap_or_default();
        s.sel = Selection { anchor: at(&s, 0, 0, 1), focus: at(&s, 1, 1, 1) };
        let (four, _) = Cells::of(&s.doc, &s.sel).unwrap().copied(&s.doc).unwrap();
        s.sel = Selection::caret(at(&s, 1, 1, 1));
        assert!(over_cells(&mut s, &four));
        assert_eq!([text(&s, 1, 1), text(&s, 1, 2), text(&s, 2, 1), text(&s, 2, 2), text(&s, 1, 0)], ["A1", "B1", "A2", "B2", "A2"]);
        s.undo();
        assert_eq!(text(&s, 1, 1), "B2");
        s.sel = Selection::caret(at(&s, 2, 2, 0));
        assert!(over_cells(&mut s, &four));
        let table = s.table();
        assert_eq!((table.rows.len(), table.rows[3].cells.len(), text(&s, 3, 3)), (4, 4, "B2".into()));
        // Outside a table they are one of their own.
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        while s.sel.focus.path.cell().is_some() {
            s.run("caret.docEnd", &json!({})).unwrap();
        }
        assert!(!over_cells(&mut s, &four));
    }

    trait HasTable {
        fn table(&self) -> &wordcraft_doc::Table;
    }
    impl HasTable for Session {
        fn table(&self) -> &wordcraft_doc::Table {
            self.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t) } else { None }).unwrap()
        }
    }

    /// From A1 to B2 is four cells, from wherever in them, and C1 is none of them.
    #[test]
    fn a_drag_over_cells_takes_the_block_between() {
        let mut s = grid();
        s.sel = Selection { anchor: at(&s, 0, 0, 1), focus: at(&s, 1, 1, 1) };
        let cells = Cells::of(&s.doc, &s.sel).unwrap();
        let words: Vec<String> = cells.lines(&s.doc).iter().map(|(a, _)| s.doc.para_at(a).unwrap().text.clone()).collect();
        assert_eq!(words, ["A1", "B1", "A2", "B2"]);
        assert_eq!({ let layout = s.layout(); cells.rects(&s.doc, &layout) }.len(), 4);
        let (fragment, words) = cells.copied(&s.doc).unwrap();
        assert_eq!(words, "A1\tB1\nA2\tB2");
        let Block::Table(t) = &fragment.blocks[0] else { panic!("a table is copied as one") };
        assert_eq!((t.rows.len(), t.rows[0].cells.len(), t.grid.len()), (2, 2, 2));
        // A row whose first two are merged: the second column is taken as far as the rows that have it, and the third by its place.
        let table = s.sel.anchor.path.cell().unwrap().0;
        s.doc.table_mut(StoryRef::Body, &table).unwrap().rows[2].cells.remove(1);
        s.doc.table_mut(StoryRef::Body, &table).unwrap().rows[2].cells[0].props.span = 2;
        let words = |s: &Session, grid| {
            let (anchor, focus) = Cells::new(StoryRef::Body, table.clone(), (0, 2), grid).ends(&s.doc).unwrap();
            let cells = Cells::of(&s.doc, &Selection { anchor, focus }).unwrap();
            cells.lines(&s.doc).iter().map(|(a, _)| s.doc.para_at(a).unwrap().text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(words(&s, (1, 2)), ["B1", "B2"]);
        assert_eq!(words(&s, (2, 3)), ["C1", "C2", "C3"]);
        // Within one cell it is the words that are selected.
        s.sel = Selection { anchor: at(&s, 0, 0, 0), focus: at(&s, 0, 0, 2) };
        assert_eq!(Cells::of(&s.doc, &s.sel), None);
    }
}
