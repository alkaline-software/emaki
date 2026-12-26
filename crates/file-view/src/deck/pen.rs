//! A table's lines drawn by hand: a pen that cuts a cell in two or draws a side of it, an eraser that takes a side away and makes one cell of two, and the pen's width, line and color, which the borders of the menu take too.

use deckcraft_engine::geom::{Point as At2, Rect};
use deckcraft_model::style::{ColorRef, Dash, Line};
use deckcraft_model::Table;

use super::*;
use crate::menu::Entry;
use crate::ribbon::row_on;

/// How near a line a pen goes along it, and the least a line is long.
const ALONG: f64 = 5.;
const LEAST: f64 = 8.;
const WIDTHS: [f64; 9] = [0.25, 0.5, 0.75, 1., 1.5, 2.25, 3., 4.5, 6.];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Hand {
    Pen,
    Eraser,
}

/// The pen as it is set, what is in the hand, and the line being drawn.
pub(super) struct Pen {
    pub(super) hand: Option<Hand>,
    pub(super) line: Line,
    pub(super) way: Option<(At2, At2)>,
}

impl Default for Pen {
    fn default() -> Self {
        Self { hand: None, line: Line::solid(ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.), way: None }
    }
}

/// A cell that is not covered, with the rows and the columns it takes.
type Taken = (usize, usize, usize, usize);

fn owner(t: &Table, r: usize, c: usize) -> Taken {
    for (y, row) in t.rows.iter().enumerate().take(r + 1) {
        for (x, k) in row.cells.iter().enumerate().take(c + 1).filter(|(_, k)| !k.is_covered()) {
            let (down, over) = (k.row_span.max(1) as usize, k.grid_span.max(1) as usize);
            if y + down > r && x + over > c {
                return (y, x, y + down - 1, x + over - 1);
            }
        }
    }
    (r, c, r, c)
}

/// Every cell, once.
fn owners(t: &Table) -> Vec<Taken> {
    let mut out: Vec<Taken> = Vec::new();
    for r in 0..t.n_rows() {
        for c in 0..t.n_cols() {
            let o = owner(t, r, c);
            if !out.contains(&o) {
                out.push(o);
            }
        }
    }
    out
}

fn joined(t: &mut Table, (r, c, last, right): Taken) {
    if (r, c) != (last, right) {
        t.merge(r, c, last, right);
    }
}

/// Where each row or column begins, and the end of the last.
fn starts(list: &[f64]) -> Vec<f64> {
    let mut at = vec![0.];
    list.iter().for_each(|v| at.push(at[at.len() - 1] + v.max(0.)));
    at
}

/// A side of the cells along a line drawn in the pen's, on both sides of it.
fn side(t: &mut Table, across: bool, k: usize, from: f64, to: f64, starts_of: &[f64], line: &Line) {
    let n = if across { t.n_cols() } else { t.n_rows() };
    let deep = if across { t.n_rows() } else { t.n_cols() };
    for i in 0..n {
        let (a, b) = (starts_of[i], starts_of[i + 1]);
        if (to.min(b) - from.max(a)) < (b - a) * 0.5 {
            continue;
        }
        let place = |k: usize| if across { owner(t, k, i) } else { owner(t, i, k) };
        let near = k.checked_sub(1).map(place);
        let far = (k < deep).then(|| place(k));
        // Inside one cell there is no side to draw.
        if near == far {
            continue;
        }
        for (cell, which) in [(near, if across { 3 } else { 1 }), (far, if across { 2 } else { 0 })] {
            if let Some(cell) = cell.and_then(|(r, c, ..)| t.cell_mut(r, c)) {
                cell.borders[which] = Some(line.clone());
            }
        }
    }
}

/// A line drawn from one point of the table to another: along a side it is that side's; through cells it cuts them in two; from corner to corner of one it is its slanting line. `heights` are the rows' as they are drawn. Whether anything came of it.
pub(super) fn drawn(t: &mut Table, heights: &[f64], a: At2, b: At2, line: &Line) -> bool {
    let (dx, dy) = ((b.x - a.x).abs(), (b.y - a.y).abs());
    let (rows, cols) = (starts(heights), starts(&t.cols));
    if dx.max(dy) < LEAST {
        return false;
    }
    // From corner to corner.
    let mid = a.midpoint(b);
    let under = |list: &[f64], at: f64| list.windows(2).position(|w| at < w[1]).unwrap_or(list.len().saturating_sub(2));
    let one = owner(t, under(&rows, mid.y), under(&cols, mid.x));
    let room = Rect::new(cols[one.1], rows[one.0], cols[one.3 + 1], rows[one.2 + 1]);
    if dx > room.width() * 0.6 && dx < room.width() * 1.4 && dy > room.height() * 0.6 && dy < room.height() * 1.4 {
        if let Some(cell) = t.cell_mut(one.0, one.1) {
            let down = (b.x > a.x) == (b.y > a.y);
            *(if down { &mut cell.diag_down } else { &mut cell.diag_up }) = Some(line.clone());
            return true;
        }
    }
    let across = dx >= dy;
    let (at, from, to) = if across { (mid.y, a.x.min(b.x), a.x.max(b.x)) } else { (mid.x, a.y.min(b.y), a.y.max(b.y)) };
    let (cuts, other) = if across { (&rows, &cols) } else { (&cols, &rows) };
    if at < -ALONG || at > cuts[cuts.len() - 1] + ALONG {
        return false;
    }
    if let Some(k) = cuts.iter().position(|v| (v - at).abs() <= ALONG) {
        // A joined cell it goes through is cut there; the rest is a side.
        cut(t, across, k, from, to, other);
        side(t, across, k, from, to, other, line);
        return true;
    }
    // Another row or column, and what the line does not go through is whole over both.
    let k = under(cuts, at);
    let (first, whole) = ((at - cuts[k]).max(1.), cuts[k + 1] - cuts[k]);
    let was = owners(t);
    was.iter().filter(|o| (o.0, o.1) != (o.2, o.3)).for_each(|o| {
        t.split(o.0, o.1);
    });
    if across {
        let mut new = t.rows[k].clone();
        new.cells.iter_mut().for_each(emptied);
        (t.rows[k].height, new.height) = (first, whole - first);
        t.rows.insert(k + 1, new);
    } else {
        (t.cols[k], _) = (first, ());
        t.cols.insert(k + 1, whole - first);
        for row in &mut t.rows {
            let mut new = row.cells.get(k).cloned().unwrap_or_default();
            emptied(&mut new);
            row.cells.insert((k + 1).min(row.cells.len()), new);
        }
    }
    let on = |v: usize| if v > k { v + 1 } else { v };
    for (r, c, last, right) in was {
        // One the new line's row is in is that much longer.
        let o = if across { (on(r), c, if last >= k { last + 1 } else { last }, right) } else { (r, on(c), last, if right >= k { right + 1 } else { right }) };
        joined(t, o);
    }
    cut(t, across, k + 1, from, to, other);
    side(t, across, k + 1, from, to, other, line);
    true
}

/// A cell beside another, cut from it: its looks and none of its words.
fn emptied(cell: &mut deckcraft_model::table::Cell) {
    cell.text.paragraphs.truncate(1);
    if let Some(p) = cell.text.paragraphs.first_mut() {
        p.runs.truncate(1);
        p.runs.iter_mut().for_each(|r| r.text.clear());
    }
}

/// The joined cells a line between two rows or columns goes through, each made two there.
fn cut(t: &mut Table, across: bool, k: usize, from: f64, to: f64, other: &[f64]) {
    if k == 0 {
        return;
    }
    for o in owners(t) {
        let (first, last, x0, x1) = if across { (o.0, o.2, other[o.1], other[o.3 + 1]) } else { (o.1, o.3, other[o.0], other[o.2 + 1]) };
        if first >= k || last < k || to.min(x1) - from.max(x0) < (x1 - x0) * 0.5 {
            continue;
        }
        let look = t.cell(o.0, o.1).cloned();
        t.split(o.0, o.1);
        let (near, far) = if across { ((o.0, o.1, k - 1, o.3), (k, o.1, o.2, o.3)) } else { ((o.0, o.1, o.2, k - 1), (o.0, k, o.2, o.3)) };
        if let (Some(mut look), Some(cell)) = (look, t.cell_mut(far.0, far.1)) {
            emptied(&mut look);
            (look.grid_span, look.row_span) = (1, 1);
            *cell = look;
        }
        joined(t, near);
        joined(t, far);
    }
}

/// A side taken away, by the point it is pressed at: the two cells it parts are one, where they are as long as each other there. Past the table's edge, the line alone goes.
pub(super) fn erased(t: &mut Table, heights: &[f64], a: At2, b: At2) -> bool {
    let (rows, cols) = (starts(heights), starts(&t.cols));
    let mid = a.midpoint(b);
    let near = |list: &[f64], at: f64| list.iter().enumerate().map(|(i, v)| ((v - at).abs(), i)).min_by(|x, y| x.0.total_cmp(&y.0));
    let (Some(row), Some(col)) = (near(&rows, mid.y), near(&cols, mid.x)) else { return false };
    let across = if (b - a).hypot() > LEAST { (b.x - a.x).abs() >= (b.y - a.y).abs() } else { row.0 <= col.0 };
    let (far, k) = if across { row } else { col };
    if far > ALONG * 1.6 {
        return false;
    }
    let under = |list: &[f64], at: f64| list.windows(2).position(|w| at < w[1]).unwrap_or(list.len().saturating_sub(2));
    let i = if across { under(&cols, mid.x) } else { under(&rows, mid.y) };
    let deep = if across { t.n_rows() } else { t.n_cols() };
    if k == 0 || k == deep {
        let (o, which) = match (across, k) {
            (true, 0) => (owner(t, 0, i), 2),
            (true, _) => (owner(t, k - 1, i), 3),
            (false, 0) => (owner(t, i, 0), 0),
            (false, _) => (owner(t, i, k - 1), 1),
        };
        if let Some(cell) = t.cell_mut(o.0, o.1) {
            cell.borders[which] = Some(Line::none());
        }
        return true;
    }
    let (x, y) = if across { (owner(t, k - 1, i), owner(t, k, i)) } else { (owner(t, i, k - 1), owner(t, i, k)) };
    let level = if across { (x.1, x.3) == (y.1, y.3) } else { (x.0, x.2) == (y.0, y.2) };
    if x == y || !level {
        return false;
    }
    t.split(x.0, x.1);
    t.split(y.0, y.1);
    t.merge(x.0, x.1, y.2, y.3)
}

impl DeckPane {
    /// What the pen's menu has.
    pub(super) fn pen_rows(&self) -> Vec<Entry> {
        let hand = |key: &str, icon: &'static str, words: &'static str, is: Hand| row_on("pen.hand", json!({ "hand": key }), icon, t(words), self.pen.hand == Some(is));
        vec![
            hand("pen", "icons/pencil.svg", phrase("Draw Table"), Hand::Pen),
            hand("eraser", "icons/eraser.svg", phrase("Eraser"), Hand::Eraser),
            Entry::Rule,
            Entry::choice("go:pen-dash", "icons/line-dashes.svg", t("Pen Style")),
            Entry::choice("go:pen-width", "icons/line-width.svg", t("Pen Weight")),
            Entry::choice("go:pen-color", "icons/palette.svg", t("Pen Color")),
        ]
    }

    pub(super) fn pen_act(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match id {
            "go:pen-dash" => {
                let now = match &self.pen.line.dash {
                    Some(Dash::Preset { name }) => name.clone(),
                    _ => "solid".into(),
                };
                let dash = |key: &str, icon: &'static str, words: &'static str| row_on("pen.line", json!({ "dash": key }), icon, t(words), now == key);
                let rows = vec![dash("solid", "icons/minus.svg", phrase("Solid")), dash("sysDot", "icons/line-dots.svg", phrase("Round Dot")), dash("dash", "icons/line-dashes.svg", phrase("Dash")), dash("dashDot", "icons/line-dash-dot.svg", phrase("Dash Dot"))];
                self.drop_rows("deck-pen-dash", what, rows, cx);
            }
            "go:pen-width" => {
                let now = self.pen.line.width.unwrap_or(1.);
                let rows = WIDTHS.map(|w| row_on("pen.line", json!({ "width": w }), "icons/line-width.svg", tf("{n} pt", &[("n", &w)]), now == w)).into();
                self.drop_rows("deck-pen-width", what, rows, cx);
            }
            "go:pen-color" => {
                self.stand_in("deck-pen-color", what);
                self.drop_colors("deck-pen-color", window, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn pen_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        match cmd {
            "pen.hand" => {
                let hand = if with["hand"] == json!("eraser") { Hand::Eraser } else { Hand::Pen };
                self.pen.hand = (self.pen.hand != Some(hand)).then_some(hand);
            }
            "pen.line" => {
                if let Some(w) = with["width"].as_f64() {
                    self.pen.line.width = Some(w);
                }
                if let Some(name) = with["dash"].as_str() {
                    self.pen.line.dash = (name != "solid").then(|| Dash::Preset { name: name.into() });
                }
                self.pen.hand = Some(Hand::Pen);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn pen_color(&mut self, key: &str, cx: &mut Context<Self>) {
        let color = if key.starts_with(['{', '"']) { serde_json::from_str(key).unwrap_or(Value::Null) } else { json!(key) };
        if let Some(color) = strip::color_of(&color) {
            self.pen.line.fill = Some(Fill::solid(color));
            self.pen.hand = Some(Hand::Pen);
        }
        cx.notify();
    }

    /// The table under a point of the slide, with the way onto it.
    fn table_under(&self, p: At2) -> Option<(ShapeId, deckcraft_model::Xfrm)> {
        let st = self.state()?;
        let near = |id: ShapeId| {
            let shape = st.shape(id)?;
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
            let q = x.affine().inverse() * p;
            let ShapeKind::Table(t) = &shape.kind else { return None };
            let tall: f64 = deckcraft_engine::cmd::table_drawn_heights(&st.doc, &st.selection, t).iter().sum();
            Rect::new(0., 0., x.w, tall).inflate(ALONG * 2., ALONG * 2.).contains(q).then_some((id, x))
        };
        st.current_slide()?.shapes.iter().rev().find_map(|s| near(s.id))
    }

    pub(super) fn pen_on_table(&self, p: At2) -> bool {
        self.table_under(p).is_some()
    }

    pub(super) fn pen_down(&mut self, p: At2, cx: &mut Context<Self>) {
        self.pen.way = Some((p, p));
        cx.notify();
    }

    pub(super) fn pen_to(&mut self, p: At2, cx: &mut Context<Self>) {
        if let Some(way) = self.pen.way.as_mut() {
            way.1 = p;
        }
        cx.notify();
    }

    pub(super) fn pen_up(&mut self, cx: &mut Context<Self>) {
        let (Some((a, b)), Some(hand)) = (self.pen.way.take(), self.pen.hand) else { return };
        let Some((id, x)) = self.table_under(a).or(self.table_under(a.midpoint(b))) else {
            // On the bare slide a pen draws the first cell of a table.
            let r = Rect::from_points(a, b);
            if hand == Hand::Pen && r.width() > 20. && r.height() > 14. {
                let line = self.pen.line.clone();
                self.as_one("Draw Table", |s| {
                    if s.execute("insert.table", &json!({"rows": 1, "cols": 1, "rect": [r.x0, r.y0, r.width(), r.height()]})).is_err() {
                        return false;
                    }
                    s.edit(|deck, sel| {
                        let id = sel.shapes.first().copied();
                        if let Some(ShapeKind::Table(t)) = id.and_then(|id| deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id))).map(|s| &mut s.kind) {
                            (t.style, t.first_row, t.band_row) = ("none".into(), false, false);
                            t.rows[0].height = r.height();
                            t.rows[0].cells[0].borders = [0; 4].map(|_| Some(line.clone()));
                        }
                        Ok(())
                    })
                    .is_ok()
                }, cx);
            }
            return cx.notify();
        };
        let back = x.affine().inverse();
        let (a, b) = (back * a, back * b);
        let Some(heights) = self.state().and_then(|st| match &st.shape(id)?.kind {
            ShapeKind::Table(t) => Some(deckcraft_engine::cmd::table_drawn_heights(&st.doc, &st.selection, t)),
            _ => None,
        }) else { return };
        let line = self.pen.line.clone();
        let mut came = false;
        self.as_one(if hand == Hand::Pen { "Draw Table" } else { "Eraser" }, |s| {
            s.edit(|deck, sel| {
                if let Some(ShapeKind::Table(t)) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
                    came = if hand == Hand::Pen { drawn(t, &heights, a, b, &line) } else { erased(t, &heights, a, b) };
                }
                if came {
                    (sel.shapes, sel.text, sel.cells) = (vec![id], None, None);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    fn ink() -> Line {
        Pen::default().line
    }

    fn sound(t: &Table) {
        for row in &t.rows {
            assert_eq!(row.cells.len(), t.n_cols());
        }
        // Each place is one cell's.
        let mut left = t.n_rows() * t.n_cols();
        for (r, c, last, right) in owners(t) {
            for y in r..=last {
                for x in c..=right {
                    assert_eq!(t.cell(y, x).unwrap().is_covered(), (y, x) != (r, c), "{y} {x}");
                    left -= 1;
                }
            }
        }
        assert_eq!(left, 0);
    }

    fn tall(t: &Table) -> Vec<f64> {
        t.rows.iter().map(|r| r.height).collect()
    }

    #[test]
    fn a_line_through_a_cell_cuts_it_and_leaves_the_others_whole() {
        let mut t = Table::new(2, 2, 200., 40.);
        t.cell_mut(0, 0).unwrap().text = deckcraft_model::TextBody::from_text("here");
        let h = tall(&t);
        // Across the first cell alone.
        assert!(drawn(&mut t, &h, At2::new(5., 20.), At2::new(95., 21.), &ink()));
        sound(&t);
        assert_eq!((t.n_rows(), t.n_cols(), t.height()), (3, 2, 80.));
        assert_eq!((t.cell(0, 1).unwrap().row_span, t.cell(0, 0).unwrap().row_span), (2, 1));
        assert!(t.cell(0, 0).unwrap().borders[3].is_some() && t.cell(1, 0).unwrap().borders[2].is_some());
        assert!(t.cell(0, 0).unwrap().text.text().contains("here") && t.cell(1, 0).unwrap().text.is_empty());
        // Down through all of them.
        let h = tall(&t);
        assert!(drawn(&mut t, &h, At2::new(150., 2.), At2::new(150., 78.), &ink()));
        sound(&t);
        assert_eq!((t.n_rows(), t.n_cols(), t.width()), (3, 3, 200.));
        // Along a line that is there, only the line is drawn; a joined cell it goes through is cut.
        let h = tall(&t);
        assert!(drawn(&mut t, &h, At2::new(102., 20.), At2::new(148., 20.), &ink()));
        sound(&t);
        assert_eq!((t.n_rows(), t.cell(0, 1).unwrap().row_span), (3, 1));
        // From corner to corner.
        assert!(drawn(&mut t, &h, At2::new(2., 42.), At2::new(97., 78.), &ink()));
        assert!(t.cell(2, 0).unwrap().diag_down.is_some());
        assert!(!drawn(&mut t, &h, At2::new(2., 42.), At2::new(4., 43.), &ink()));
    }

    #[test]
    fn an_eraser_makes_one_cell_of_two() {
        let mut t = Table::new(2, 2, 200., 40.);
        let h = tall(&t);
        assert!(erased(&mut t, &h, At2::new(100., 20.), At2::new(100., 20.)));
        sound(&t);
        assert_eq!(t.cell(0, 0).unwrap().grid_span, 2);
        // The side between that and one half as long parts no two that could be one.
        assert!(!erased(&mut t, &h, At2::new(50., 40.), At2::new(50., 40.)));
        assert!(erased(&mut t, &h, At2::new(0., 60.), At2::new(0., 60.)));
        assert!(t.cell(1, 0).unwrap().borders[0].as_ref().unwrap().fill.as_ref().unwrap().is_none());
        assert!(!erased(&mut t, &h, At2::new(50., 60.), At2::new(50., 60.)));
    }
}
