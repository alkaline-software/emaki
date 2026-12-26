//! What is drawn on a table by hand: a table and its lines with the pen, a line taken away with the
//! eraser, and a border gone over with the painter. Each stays in the hand till Escape or a second
//! press on its tool. And what a border is drawn with: its style, its width and its color.

use wordcraft_doc::props::{Border, BorderStyle, Borders, HeightRule, Rgb, VMerge};
use wordcraft_doc::table::{MAX_COLS, MAX_ROWS};
use wordcraft_doc::{Cell as TableCell, Row as TableRow, Table};
use wordcraft_engine::cmd::table_draw::{stroke, Stroke, ERASER_REACH};
use wordcraft_engine::{p, CmdError, CmdResult, CommandSpec, Session};

use super::*;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face as Look};
use crate::ribbon::{call, Tool};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pen {
    Table,
    Eraser,
    Painter,
}

/// A stroke begun with one: its page, from where and to where.
#[derive(Clone, Copy)]
pub(super) struct Drawing {
    page: usize,
    from: (f32, f32),
    to: (f32, f32),
}

/// The styles a table's border may have, in Word's order.
pub(super) const STYLES: [(&str, &str); 12] = [
    ("single", phrase("Single")),
    ("dotted", phrase("Dotted")),
    ("dashSmallGap", phrase("Dashed, Small Gap")),
    ("dashed", phrase("Dashed")),
    ("dotDash", phrase("Dot Dash")),
    ("dotDotDash", phrase("Dot Dot Dash")),
    ("double", phrase("Double")),
    ("triple", phrase("Triple")),
    ("thinThickSmallGap", phrase("Thin, Thick")),
    ("thickThinSmallGap", phrase("Thick, Thin")),
    ("thinThickThinSmallGap", phrase("Thin, Thick, Thin")),
    ("wave", phrase("Wave")),
];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("table.borders", "Borders", "Table Design › Borders", borders).params(r#"{"kind": "all|outside|inside|none|top|bottom|left|right", "width"?: pt, "color"?: "RRGGBB", "style"?: string}"#).when(in_table),
        CommandSpec::new("table.split", "Split Cells", "Table Layout › Merge", split).params(r#"{"columns"?: n, "rows"?: n}"#).when(in_table),
        CommandSpec::new("table.style", "Table Styles", "Table Design › Table Styles", looks::set_style).params(r#"{"style": string}"#).when(in_table),
        CommandSpec::new("table.paintBorder", "Border Painter", "Table Design › Borders", paint).params(r#"{"page": n, "x": pt, "y": pt, "width"?: pt, "color"?: "RRGGBB", "style"?: string}"#),
    ]
}

fn in_table(s: &Session) -> Option<&'static str> {
    if s.sel.focus.path.cell().is_some() { None } else { Some("the cursor isn't in a table") }
}

/// A border as a command asks for it.
pub(super) fn asked(with: &Value) -> Border {
    if with["kind"] == "none" {
        return Border { style: BorderStyle::None, width: 0., color: None, space: 0. };
    }
    let style = with["style"].as_str().map_or(BorderStyle::Single, BorderStyle::from_ooxml);
    Border { style, width: with["width"].as_f64().unwrap_or(0.5).clamp(0.25, 6.) as f32, color: with["color"].as_str().and_then(Rgb::parse), space: 0. }
}

/// The lines of the table the caret is in: the engine's own knows one style.
fn borders(s: &mut Session, v: &Value) -> CmdResult {
    let (table, ..) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let (line, none) = (Some(asked(v)), Some(asked(&json!({"kind": "none"}))));
    let t = s.doc.table_mut(s.sel.focus.story, &table)?;
    let mut now = t.props.borders.unwrap_or_default();
    match p::str(v, "kind").unwrap_or("all") {
        "all" | "none" => now = Borders { top: line, bottom: line, left: line, right: line, between: line, inside_v: line },
        // What is cleared does not fall back to the style's.
        "outside" => now = Borders { top: line, bottom: line, left: line, right: line, between: none, inside_v: none },
        "inside" => now = Borders { top: none, bottom: none, left: none, right: none, between: line, inside_v: line },
        "top" => now.top = line,
        "bottom" => now.bottom = line,
        "left" => now.left = line,
        "right" => now.right = line,
        _ => return Err(CmdError::Params("unknown `kind`".into())),
    }
    t.props.borders = Some(now);
    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
        cell.props.borders = None;
        for block in &mut cell.blocks {
            if let wordcraft_doc::Block::Para(p) = Arc::make_mut(block) {
                p.touch();
            }
        }
    }
    s.touch();
    Ok(json!({}))
}

/// The caret's cell in so many columns and rows. Its words stay in the first.
fn split(s: &mut Session, v: &Value) -> CmdResult {
    let (columns, rows) = (p::u64(v, "columns").unwrap_or(if v.get("rows").is_some() { 1 } else { 2 }).clamp(1, 63) as usize, p::u64(v, "rows").unwrap_or(1).clamp(1, 200) as usize);
    if columns * rows < 2 {
        return Err(CmdError::Params("one cell is what it is".into()));
    }
    let (table, r, c) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &table)?;
    if columns > 1 {
        let before = t.rows.get(r).map_or(0, |row| row.cells.len());
        t.split_cell(r, c, columns);
        if t.rows.get(r).map_or(0, |row| row.cells.len()) < before + columns - 1 {
            return Err(CmdError::Failed(format!("a table can't have more than {MAX_COLS} columns")));
        }
    }
    if rows > 1 {
        split_rows(t, r, c..c + columns, rows)?;
    }
    s.touch();
    let mut at = table.0.clone();
    at.extend([r as u32, c as u32, 0]);
    s.sel = wordcraft_engine::Selection::caret(s.doc.clamp(&Pos { story, path: wordcraft_doc::Path(at), off: 0 }));
    Ok(json!({}))
}

/// Cells of one row in `n` rows, the others of it going over them all.
fn split_rows(t: &mut Table, r: usize, cells: std::ops::Range<usize>, n: usize) -> Result<(), CmdError> {
    if t.rows.len() + n > MAX_ROWS {
        return Err(CmdError::Failed("the table has too many rows".into()));
    }
    let row = t.rows.get_mut(r).ok_or_else(|| CmdError::Failed("the row isn't there".into()))?;
    if row.cells.get(cells.clone()).is_none_or(|all| all.iter().any(|c| c.props.vmerge != VMerge::None)) {
        return Err(CmdError::Failed("a cell over several rows is parted as they are".into()));
    }
    let tall = row.props.height.map(|h| h / n as f32);
    row.props.height = tall;
    let mut under = Vec::new();
    for _ in 1..n {
        let mut new = TableRow { props: row.props.clone(), cells: Vec::new(), controls: Default::default() };
        new.props.header = false;
        if new.props.height_rule == HeightRule::Exact && tall.is_none() {
            new.props.height_rule = HeightRule::AtLeast;
        }
        for (ix, cell) in row.cells.iter().enumerate() {
            let mut made = TableCell::empty();
            made.props = cell.props.clone();
            if !cells.contains(&ix) {
                made.props.vmerge = VMerge::Continue;
            }
            new.cells.push(made);
        }
        under.push(new);
    }
    for (ix, cell) in row.cells.iter_mut().enumerate() {
        if !cells.contains(&ix) && cell.props.vmerge == VMerge::None {
            cell.props.vmerge = VMerge::Restart;
        }
    }
    t.rows.splice(r + 1..r + 1, under);
    Ok(())
}

/// The edge of a cell nearest a point of a page: which cell's, and which side.
fn nearest(layout: &DocLayout, page: usize, x: f32, y: f32) -> Option<(wordcraft_doc::StoryRef, wordcraft_doc::Path, usize, usize, &'static str)> {
    let mut best: Option<(f32, _)> = None;
    for item in &layout.pages.get(page)?.items {
        let wordcraft_layout::Placed::Cell { rect: r, covered: false, table, row, cell, story } = item else { continue };
        let (inside_x, inside_y) = (x >= r.x - ERASER_REACH && x <= r.x + r.w + ERASER_REACH, y >= r.y - ERASER_REACH && y <= r.y + r.h + ERASER_REACH);
        for (far, side) in [((y - r.y).abs(), "top"), ((y - r.y - r.h).abs(), "bottom"), ((x - r.x).abs(), "left"), ((x - r.x - r.w).abs(), "right")] {
            let on = far <= ERASER_REACH && if matches!(side, "top" | "bottom") { inside_x } else { inside_y };
            if on && best.as_ref().is_none_or(|(d, _)| far < *d) {
                best = Some((far, (*story, table.clone(), *row, *cell, side)));
            }
        }
    }
    best.map(|b| b.1)
}

/// One border, the one nearest a point, drawn with the pen's line, on both the cells it is between.
fn paint(s: &mut Session, v: &Value) -> CmdResult {
    let (page, x, y) = (p::u64(v, "page").unwrap_or(0) as usize, p::req_f32(v, "x")?, p::req_f32(v, "y")?);
    let layout = s.layout();
    let (story, table, row, cell, side) = nearest(&layout, page, x, y).ok_or_else(|| CmdError::Failed("there's no border there".into()))?;
    let mut line = asked(v);
    if line.style == BorderStyle::None {
        line.style = BorderStyle::Single;
    }
    let t = s.doc.table_mut(story, &table)?;
    let (from, to) = cells::over(t, row, cell);
    let mut set = |r: usize, c: usize, side: &str| {
        let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) else { return };
        let mut now = cell.props.borders.unwrap_or_default();
        *(match side { "top" => &mut now.top, "bottom" => &mut now.bottom, "left" => &mut now.left, _ => &mut now.right }) = Some(line);
        cell.props.borders = Some(now);
        for block in &mut cell.blocks {
            if let wordcraft_doc::Block::Para(p) = Arc::make_mut(block) {
                p.touch();
            }
        }
    };
    set(row, cell, side);
    match side {
        "left" if cell > 0 => set(row, cell - 1, "right"),
        "right" => set(row, cell + 1, "left"),
        _ => {}
    }
    let other = match side { "top" => row.checked_sub(1), "bottom" => Some(row + 1), _ => None };
    if let Some(r) = other.filter(|r| *r < t.rows.len()) {
        let beside: Vec<usize> = (0..t.rows[r].cells.len()).filter(|c| { let (a, b) = cells::over(t, r, *c); a >= from && b <= to }).collect();
        for c in beside {
            let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) else { continue };
            let mut now = cell.props.borders.unwrap_or_default();
            *(if side == "top" { &mut now.bottom } else { &mut now.top }) = Some(line);
            cell.props.borders = Some(now);
        }
    }
    s.touch();
    Ok(json!({}))
}

impl WordPane {
    pub(super) fn take_pen(&mut self, pen: Pen, cx: &mut Context<Self>) {
        crate::ink::hand::put_down(self, cx);
        self.hold_pen(if self.pen == Some(pen) { None } else { Some(pen) }, cx);
    }

    pub(super) fn hold_pen(&mut self, pen: Option<Pen>, cx: &mut Context<Self>) {
        self.pen = pen;
        self.drawing = None;
        if self.pen.is_some() && self.as_sheet() {
            self.view_as("view.printLayout", cx);
        }
        cx.notify();
    }

    pub(super) fn pen_tools(&self) -> [Tool<Self>; 2] {
        [
            call("word-table-pen", "icons/pencil.svg", phrase("Draw Table"), |this: &mut Self, _, cx| this.take_pen(Pen::Table, cx)).lit(self.pen == Some(Pen::Table)),
            call("word-table-eraser", "icons/eraser.svg", phrase("Eraser"), |this: &mut Self, _, cx| this.take_pen(Pen::Eraser, cx)).lit(self.pen == Some(Pen::Eraser)),
        ]
    }

    /// Under the borders there are: with what the next is drawn, and the painter.
    pub(super) fn border_rows(&self) -> Vec<Entry> {
        vec![
            Entry::Rule,
            Entry::choice("border-style", "icons/line-dashes.svg", t("Border Styles")),
            Entry::Choice { id: "border-painter".into(), icon: "icons/brush.svg", label: t("Border Painter").into(), picture: false, chosen: self.pen == Some(Pen::Painter) },
        ]
    }

    pub(super) fn drop_border_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.table_line().style.ooxml();
        let cells = STYLES.iter().map(|(key, words)| PickCell { key: (*key).into(), words: t(words).into(), face: Look::Draw(crate::office_ui::stroke(key)) }).collect();
        self.drop("word-borders", Card::Cells(Cells { cells, across: 2, size: (112., 26.), named: false, chosen: Some(now.into()), more: Vec::new() }), window, cx);
    }

    /// The line the table's borders are, which the next one drawn is too.
    pub(super) fn table_line(&self) -> Border {
        let cell = self.session.sel.focus.path.cell().and_then(|(_, r, c)| self.table_here()?.rows.get(r)?.cells.get(c)?.props.borders);
        let of = cell.or_else(|| self.table_here()?.props.borders);
        let shown = |b: Borders| [b.top, b.between, b.inside_v, b.bottom, b.left, b.right].into_iter().flatten().find(|l| l.width > 0. && l.style != BorderStyle::None);
        of.and_then(shown).unwrap_or(Border { style: BorderStyle::Single, width: 0.5, color: None, space: 0. })
    }

    /// A press with a pen in the hand. Whether there is one.
    pub(super) fn pen_press(&mut self, page: usize, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let Some(pen) = self.pen else { return false };
        self.session.page_hint = page;
        self.drawing = Some(Drawing { page, from: (x, y), to: (x, y) });
        if pen != Pen::Table {
            self.pen_goes(pen, page, x, y, false, cx);
        }
        cx.notify();
        true
    }

    fn pen_goes(&mut self, pen: Pen, page: usize, x: f32, y: f32, joins: bool, cx: &mut Context<Self>) {
        let line = self.table_line();
        if joins && self.drew {
            self.session.join_next_undo();
        }
        let done = match pen {
            Pen::Eraser => self.run_to("table.eraser", json!({"page": page, "x": x, "y": y}), Some(View::Stays), cx),
            _ => self.run_to("table.paintBorder", json!({"page": page, "x": x, "y": y, "width": line.width, "color": line.color.map(|c| c.hex()), "style": line.style.ooxml()}), Some(View::Stays), cx),
        };
        self.drew = done || (joins && self.drew);
    }

    /// The pointer on its way with one. Whether it is held down.
    pub(super) fn pen_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let (Some(pen), Some(mut drawing)) = (self.pen, self.drawing) else { return false };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drawing = None;
            return false;
        }
        if let Some((page, x, y)) = self.page_at(e.position).filter(|at| at.0 == drawing.page) {
            let moved = (x - drawing.to.0).hypot(y - drawing.to.1);
            if pen == Pen::Table || moved > 2. {
                drawing.to = (x, y);
                self.drawing = Some(drawing);
                if pen != Pen::Table {
                    self.pen_goes(pen, page, x, y, true, cx);
                }
            }
        }
        cx.notify();
        true
    }

    /// Let go of: what was drawn is made.
    pub(super) fn pen_lift(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.drawing.take() else { return false };
        if self.pen == Some(Pen::Table) {
            self.run_to("table.draw", json!({"page": d.page, "x0": d.from.0, "y0": d.from.1, "x1": d.to.0, "y1": d.to.1}), Some(View::Stays), cx);
        }
        cx.notify();
        true
    }

    /// What the stroke would make, for the page it is on.
    pub(super) fn pen_shows(&self, layout: &DocLayout) -> Option<(usize, wordcraft_geom::Rect)> {
        let d = self.drawing.filter(|_| self.pen == Some(Pen::Table))?;
        let r = match stroke(layout, d.page, d.from.0, d.from.1, d.to.0, d.to.1)? {
            Stroke::Rect(r) => r,
            Stroke::Vertical { x, y0, y1 } => wordcraft_geom::Rect::new(x, y0, 0., y1 - y0),
            Stroke::Horizontal { y, x0, x1 } => wordcraft_geom::Rect::new(x0, y, x1 - x0, 0.),
        };
        Some((d.page, r))
    }

    pub(super) fn pen_cursor(&self) -> Option<Cursor> {
        self.pen.map(|pen| match pen { Pen::Table => Cursor::Draw, Pen::Eraser => Cursor::Pick, Pen::Painter => Cursor::PaintCell })
    }

    pub(super) fn pen_down(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.pen.take().is_some();
        self.drawing = None;
        if had {
            cx.notify();
        }
        had
    }
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use serde_json::json;
    use wordcraft_doc::props::{BorderStyle, VMerge};

    fn table(s: &wordcraft_engine::Session) -> wordcraft_doc::Table {
        let doc = wordcraft_docx::read(&wordcraft_docx::write(&s.doc).unwrap()).unwrap();
        doc.body.iter().find_map(|b| b.as_table().cloned()).expect("a table")
    }

    fn with_table() -> wordcraft_engine::Session {
        let mut s = own::session(wordcraft_doc::Document::new());
        s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
        s.run("text.insert", &json!({"text": "words"})).unwrap();
        s
    }

    /// A cell in two columns and three rows, in the file, its words in the first, and one undo has it whole.
    #[test]
    fn a_cell_is_split_into_columns_and_rows() {
        let mut s = with_table();
        let was = s.doc.clone();
        s.run("table.split", &json!({"columns": 2, "rows": 3})).unwrap();
        let t = table(&s);
        assert_eq!(t.rows.iter().map(|r| r.cells.len()).collect::<Vec<_>>(), [3, 3, 3, 2]);
        assert_eq!(t.rows.iter().take(3).map(|r| r.cells[2].props.vmerge).collect::<Vec<_>>(), [VMerge::Restart, VMerge::Continue, VMerge::Continue]);
        assert!(t.rows[0].cells[0].blocks[0].as_para().is_some_and(|p| p.text == "words"));
        assert!(t.rows[1].cells[1].props.vmerge == VMerge::None);
        crate::office_faces::leave("split cells", "docx", &wordcraft_docx::write(&s.doc).unwrap());
        s.undo();
        assert_eq!(s.doc, was);
    }

    /// Every style a border is offered in is the file's.
    #[test]
    fn a_border_is_of_the_style_it_is_given() {
        for (key, _) in super::STYLES {
            let mut s = with_table();
            s.run("table.borders", &json!({"kind": "all", "width": 1.5, "color": "AA2200", "style": key})).unwrap();
            assert!(table(&s).props.borders.unwrap().between.is_some_and(|b| b.style.ooxml() == key && b.width == 1.5), "{key}");
        }
    }

    /// Drawn with the pen and rubbed out, as a hand does it.
    #[test]
    fn a_table_is_drawn_by_hand() {
        let mut s = own::session(wordcraft_doc::Document::from_text("one\ntwo"));
        s.run("table.draw", &json!({"page": 0, "x0": 80, "y0": 80, "x1": 320, "y1": 180})).unwrap();
        s.run("table.draw", &json!({"page": 0, "x0": 200, "y0": 85, "x1": 201, "y1": 175})).unwrap();
        s.run("table.draw", &json!({"page": 0, "x0": 84, "y0": 130, "x1": 316, "y1": 131})).unwrap();
        let t = table(&s);
        assert_eq!(t.rows.iter().map(|r| r.cells.len()).collect::<Vec<_>>(), [2, 2]);
        crate::office_faces::leave("table by hand", "docx", &wordcraft_docx::write(&s.doc).unwrap());
        let cell = s.layout().pages[0].items.iter().find_map(|i| if let wordcraft_layout::Placed::Cell { rect, row: 0, cell: 0, .. } = i { Some(*rect) } else { None }).unwrap();
        // One border painted is that one, on both its sides.
        s.run("table.paintBorder", &json!({"page": 0, "x": cell.x + cell.w, "y": cell.y + 10., "width": 3, "color": "0000FF", "style": "double"})).unwrap();
        let t = table(&s);
        let double = |r: usize, c: usize, right: bool| t.rows[r].cells[c].props.borders.and_then(|b| if right { b.right } else { b.left }).is_some_and(|b| b.style == BorderStyle::Double);
        assert!(double(0, 0, true) && double(0, 1, false) && !double(1, 0, true));
        s.run("table.eraser", &json!({"page": 0, "x": cell.x + cell.w, "y": cell.y + 10.})).unwrap();
        assert_eq!(table(&s).rows[0].cells.len(), 1);
    }
}
