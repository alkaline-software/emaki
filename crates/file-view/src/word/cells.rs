//! Cells selected as a block: a selection from one cell of a table to
//! another is every cell between the two, whole, as Word has it and as the
//! table's own tools take it. The engine's selection is a run of words from
//! one place to another, so what is done to a block is done here cell by
//! cell, in one step of undo.

use wordcraft_doc::edit::Fragment;
use wordcraft_doc::{Block, Path as At, StoryRef, Table};
use wordcraft_engine::{ColumnBlock, Selection};
use wordcraft_geom::Rect;
use wordcraft_layout::Placed;

use super::*;

/// The cells of a block: rows and cells of one table, first and last.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cells {
    story: StoryRef,
    table: At,
    rows: (usize, usize),
    cells: (usize, usize),
}

impl Cells {
    /// The block a selection is, when it goes from one cell to another.
    pub(super) fn of(sel: &Selection) -> Option<Cells> {
        let (a, b) = (&sel.anchor, &sel.focus);
        let ((table, r0, c0), (other, r1, c1)) = (a.path.cell()?, b.path.cell()?);
        (a.story == b.story && table == other && (r0, c0) != (r1, c1)).then(|| Cells { story: a.story, table, rows: (r0.min(r1), r0.max(r1)), cells: (c0.min(c1), c0.max(c1)) })
    }

    fn holds(&self, story: StoryRef, table: &At, row: usize, cell: usize) -> bool {
        self.story == story && self.table == *table && (self.rows.0..=self.rows.1).contains(&row) && (self.cells.0..=self.cells.1).contains(&cell)
    }

    /// Where the cells stand on the pages.
    pub(super) fn rects(&self, layout: &DocLayout) -> Vec<(usize, Rect)> {
        let on = |(page, p): (usize, &wordcraft_layout::Page)| {
            p.items.iter().chain(&p.header).chain(&p.footer).filter_map(|it| match it {
                Placed::Cell { rect, covered: false, table, row, cell, story } if self.holds(*story, table, *row, *cell) => Some((page, *rect)),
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
            for (c, cell) in row.cells.iter().enumerate().take(self.cells.1 + 1).skip(self.cells.0) {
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
        let from = table.grid_col(self.rows.0, self.cells.0);
        let mut wide = 0;
        for row in table.rows.get(self.rows.0..=self.rows.1)? {
            let mut row = row.clone();
            row.cells = row.cells.iter().take(self.cells.1 + 1).skip(self.cells.0).cloned().collect();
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
        Cells::of(&self.session.sel)
    }

    /// What is selected, as it is lit on the pages.
    pub(super) fn lit_rects(&self, layout: &DocLayout) -> Vec<(usize, Rect)> {
        if let Some(cells) = self.cells() {
            return cells.rects(layout);
        }
        let (a, b) = self.session.sel.ordered();
        if a == b { Vec::new() } else { layout.selection_rects(&self.session.doc, &a, &b, self.session.page_hint) }
    }

    /// The engine told of the block, so what it does to words it does to
    /// the cells' and to none beside them.
    pub(super) fn tell_cells(&mut self) {
        if let Some(cells) = self.cells() {
            self.session.column = Some(ColumnBlock { sel: self.session.sel.clone(), anchor_x: 0., focus_x: 0., segments: cells.lines(&self.session.doc) });
        }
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

#[cfg(test)]
mod tests {
    use super::{At, Block, Cells, Pos, Selection, StoryRef};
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

    /// From A1 to B2 is four cells, from wherever in them, and C1 is none of them.
    #[test]
    fn a_drag_over_cells_takes_the_block_between() {
        let mut s = grid();
        s.sel = Selection { anchor: at(&s, 0, 0, 1), focus: at(&s, 1, 1, 1) };
        let cells = Cells::of(&s.sel).unwrap();
        let words: Vec<String> = cells.lines(&s.doc).iter().map(|(a, _)| s.doc.para_at(a).unwrap().text.clone()).collect();
        assert_eq!(words, ["A1", "B1", "A2", "B2"]);
        assert_eq!(cells.rects(&s.layout()).len(), 4);
        let (fragment, words) = cells.copied(&s.doc).unwrap();
        assert_eq!(words, "A1\tB1\nA2\tB2");
        let Block::Table(t) = &fragment.blocks[0] else { panic!("a table is copied as one") };
        assert_eq!((t.rows.len(), t.rows[0].cells.len(), t.grid.len()), (2, 2, 2));
        // Within one cell it is the words that are selected.
        s.sel = Selection { anchor: at(&s, 0, 0, 0), focus: at(&s, 0, 0, 2) };
        assert_eq!(Cells::of(&s.sel), None);
    }
}
