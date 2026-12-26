//! A table's borders taken by hand: the one between two columns, the table's
//! end and a row's foot.
//!
//! WordCraft's own drag (`table.resizeDrag`) reads a cell merged down as a
//! row of its height, goes past what a column's words need, which the layout
//! then takes back out of every other column, and writes a drag that changed
//! nothing. Here a border goes as far as it can stand, stays where it was let
//! go, and is one step of undo.

use wordcraft_doc::props::HeightRule;
use wordcraft_doc::{Document, Path as At, StoryRef, Table};
use wordcraft_engine::Session;
use wordcraft_geom::Rect;
use wordcraft_layout::{DocLayout, Placed};

/// What the step is called, by which its undoing is known: the caret had no part in it, and the view stays.
pub(super) const MOVE: &str = "Resize Table by Dragging";
/// The narrowest column and the lowest row a hand leaves.
const LEAST: f32 = 6.;
/// The largest Word has, 22 inches.
const MOST: f32 = 1584.;
/// Nothing smaller has moved.
const MOVED: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edge {
    /// The one after so many columns, one or more.
    Column(usize),
    /// The foot of a row.
    Row(usize),
}

struct Row {
    row: usize,
    top: f32,
    foot: f32,
    /// The lines its cells begin and end at.
    ends: Vec<usize>,
}

/// A border of a table, with the table as it is drawn on its page.
pub(super) struct Border {
    pub(super) edge: Edge,
    pub(super) story: StoryRef,
    pub(super) table: At,
    /// Where each line between two columns is, from the first column's side.
    lines: Vec<f32>,
    rows: Vec<Row>,
    /// -1 in a table that begins at its right.
    way: f32,
}

/// The cells of a table on a page: the row, the cell, and its box. One merged
/// down has one as tall as its rows, and one more in each row under its first.
fn boxes<'a>(layout: &'a DocLayout, page: usize, of: StoryRef, at: &'a At) -> impl Iterator<Item = (usize, usize, &'a Rect)> {
    layout.pages.get(page).into_iter().flat_map(|p| p.items.iter().chain(&p.header).chain(&p.footer)).filter_map(move |it| match it {
        Placed::Cell { rect, table, row, cell, story, .. } if *story == of && table == at => Some((*row, *cell, rect)),
        _ => None,
    })
}

/// A table as it is drawn on a page: its lines and its rows.
fn drawn(t: &Table, layout: &DocLayout, page: usize, story: StoryRef, at: &At) -> Option<(Vec<f32>, Vec<Row>)> {
    let n = t.cols();
    let way = way(t);
    let mut lines: Vec<Option<f32>> = vec![None; n + 1];
    let mut rows: Vec<Row> = Vec::new();
    for (row, cell, r) in boxes(layout, page, story, at) {
        let from = t.grid_col(row, cell).min(n);
        let to = (from + t.rows.get(row)?.cells.get(cell)?.span()).min(n);
        let (a, b) = if way > 0. { (r.x, r.right()) } else { (-r.right(), -r.x) };
        lines[from].get_or_insert(a);
        lines[to].get_or_insert(b);
        match rows.iter_mut().find(|o| o.row == row) {
            // Beside a cell merged down, a row is as tall as the lowest of its cells.
            Some(o) => {
                (o.top, o.foot) = (o.top.min(r.y), o.foot.min(r.bottom()));
                o.ends.extend([from, to]);
            }
            None => rows.push(Row { row, top: r.y, foot: r.bottom(), ends: vec![from, to] }),
        }
    }
    rows.sort_by_key(|r| r.row);
    // One of merged cells alone ends where the next begins.
    for i in 1..rows.len() {
        if rows[i].row == rows[i - 1].row + 1 && rows[i].top > rows[i - 1].top {
            rows[i - 1].foot = rows[i - 1].foot.min(rows[i].top);
        }
    }
    // A line no cell here ends at is where the grid has it between its neighbors.
    let wide = |i: usize| t.grid.get(i).copied().filter(|w| t.grid.len() == n && w.is_finite() && *w > 0.).unwrap_or(1.);
    let (mut last, mut out) = ((0, lines[0]?), Vec::with_capacity(n + 1));
    for i in 0..=n {
        let x = lines[i].or_else(|| {
            let next = (i + 1..=n).find_map(|j| Some((j, lines[j]?)))?;
            let part = (last.0..i).map(wide).sum::<f32>() / (last.0..next.0).map(wide).sum::<f32>();
            Some(last.1 + (next.1 - last.1) * part)
        })?;
        if lines[i].is_some() {
            last = (i, x);
        }
        out.push(x);
    }
    Some((out, rows))
}

fn way(t: &Table) -> f32 {
    if t.props.bidi_visual { -1. } else { 1. }
}

impl Border {
    /// The border within `near` of a point of a page: the nearest, and of a table in another the one within.
    pub(super) fn under(layout: &DocLayout, doc: &Document, page: usize, story: StoryRef, (x, y): (f32, f32), near: f32) -> Option<Border> {
        let mut tables: Vec<&At> = Vec::new();
        for it in layout.pages.get(page).into_iter().flat_map(|p| p.items.iter().chain(&p.header).chain(&p.footer)) {
            match it {
                Placed::Cell { table, story: of, .. } if *of == story && !tables.contains(&table) => tables.push(table),
                _ => {}
            }
        }
        let mut best: Option<(f32, Border)> = None;
        for table in tables {
            let Some(t) = doc.table(story, table) else { continue };
            let Some((lines, rows)) = drawn(t, layout, page, story, table) else { continue };
            let way = way(t);
            let at = x * way;
            let here = rows.iter().find(|r| y >= r.top && y <= r.foot);
            let columns = here.into_iter().flat_map(|r| (1..lines.len()).filter(|i| r.ends.contains(i))).map(|i| ((at - lines[i]).abs(), Edge::Column(i)));
            let within = at >= lines[0] && lines.last().is_some_and(|end| at <= *end);
            // A cell merged down has no row's foot in it.
            let crosses = |r: &Row| boxes(layout, page, story, table).any(|(_, _, b)| x >= b.x && x <= b.right() && (b.bottom() - r.foot).abs() < 0.5);
            let feet = rows.iter().filter(|r| within && (y - r.foot).abs() <= near && crosses(r)).map(|r| ((y - r.foot).abs(), Edge::Row(r.row)));
            let Some((far, edge)) = columns.chain(feet).filter(|b| b.0 <= near).min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            if best.as_ref().is_none_or(|(was, b)| far < was - 0.01 || (far <= was + 0.01 && table.0.len() > b.table.0.len())) {
                best = Some((far, Border { edge, story, table: table.clone(), lines, rows, way }));
            }
        }
        best.map(|b| b.1)
    }

    /// Where it is on its page, across or down.
    pub(super) fn place(&self) -> Option<f32> {
        match self.edge {
            Edge::Column(line) => self.lines.get(line).map(|x| x * self.way),
            Edge::Row(row) => self.rows.iter().find(|r| r.row == row).map(|r| r.foot),
        }
    }

    /// How far it goes for the column before it to be as wide as the widest of its words asks, as far as the page's own margin. A table in another's cell has that cell for its room and grows no wider.
    pub(super) fn fitted(&self, doc: &Document, body: Rect) -> Option<f32> {
        let Edge::Column(line) = self.edge else { return None };
        let (least, most) = *wordcraft_layout::measure_table_content(doc, doc.table(self.story, &self.table)?).cols.get(line - 1)?;
        let now = self.lines[line] - self.lines[line - 1];
        let end = if self.way > 0. { body.right() } else { -body.x };
        let more = if self.table.0.len() > 1 { 0. } else { (end - self.lines.last()?).max(0.) };
        Some((most.min((now + more).max(least)) - now) * self.way)
    }

    fn widths(&self) -> Vec<f32> {
        self.lines.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// Whether the column after it makes up for what it moves by. The table's end has none, and with ⇧ the ones after it go along.
    fn trades(&self, line: usize, along: bool) -> bool {
        !along && line + 1 < self.lines.len()
    }

    /// How far it can go each way and stand there: a column is as wide as its longest word, the columns under a cell over several as wide as that, and a table in another's cell no wider than the cell. Asked once, as it is taken.
    pub(super) fn room(&self, layout: &DocLayout, doc: &Document, page: usize, along: bool) -> (f32, f32) {
        let Some(t) = doc.table(self.story, &self.table) else { return (0., 0.) };
        let Edge::Column(line) = self.edge else {
            let tall = self.rows.iter().find(|r| Edge::Row(r.row) == self.edge).map_or(0., |r| r.foot - r.top);
            return ((LEAST - tall).min(0.), (MOST - tall).max(0.));
        };
        let (wide, trades) = (self.widths(), self.trades(line, along));
        let mut needs: Vec<(usize, usize, f32)> = (0..wide.len()).map(|i| (i, i + 1, LEAST)).collect();
        if !t.props.fixed {
            let content = wordcraft_layout::measure_table_content(doc, t);
            needs.extend(content.cols.iter().enumerate().map(|(i, c)| (i, i + 1, c.0)));
            needs.extend(content.spans.iter().map(|(g, n, least, _)| (*g, (g + n).min(wide.len()), *least)));
        }
        let (mut back, mut on) = (LEAST - MOST, if trades { MOST } else { MOST - wide[line - 1] });
        for (from, to, least) in needs {
            let (left, right) = ((from..to).contains(&(line - 1)), trades && (from..to).contains(&line));
            // One already narrower than that is made no narrower.
            let spare = (wide.get(from..to).unwrap_or_default().iter().sum::<f32>() - least).max(0.);
            if left && !right {
                back = back.max(-spare);
            } else if right && !left {
                on = on.min(spare);
            }
        }
        if let Some(cell) = self.within(layout, page).filter(|_| !trades) {
            let side = self.lines[0] - if self.way > 0. { cell.x } else { -cell.right() };
            let end = if self.way > 0. { cell.right() } else { -cell.x };
            on = on.min((end - side.max(0.) - self.lines[self.lines.len() - 1]).max(0.));
        }
        if self.way > 0. { (back, on) } else { (-on, -back) }
    }

    /// The cell a table in another is in.
    fn within(&self, layout: &DocLayout, page: usize) -> Option<Rect> {
        let n = self.table.0.len().checked_sub(3).filter(|n| *n > 0)?;
        let outer = At(self.table.0[..n].iter().copied().collect());
        let (row, cell) = (self.table.0[n] as usize, self.table.0[n + 1] as usize);
        let found = boxes(layout, page, self.story, &outer).find(|b| (b.0, b.1) == (row, cell)).map(|b| *b.2);
        found
    }
}

/// How a table stands on every page, by its cells.
fn stands(layout: &DocLayout, b: &Border) -> Vec<(usize, Rect)> {
    (0..layout.pages.len()).flat_map(|page| boxes(layout, page, b.story, &b.table).map(move |c| (page, *c.2))).collect()
}

/// How tall a row stands, on all the pages it goes over. A heading row is on each.
fn row_stands(s: &mut Session, b: &Border, page: usize, row: usize) -> f32 {
    let layout = s.layout();
    let Some(t) = s.doc.table(b.story, &b.table) else { return 0. };
    let on = |page: usize| drawn(t, &layout, page, b.story, &b.table).and_then(|(_, rows)| rows.iter().find(|r| r.row == row).map(|r| r.foot - r.top)).unwrap_or(0.);
    if t.rows.get(row).is_some_and(|r| r.props.header) { on(page) } else { (0..layout.pages.len()).map(on).sum() }
}

/// The words of a table laid out anew.
fn changed(s: &mut Session, b: &Border) {
    for path in s.doc.para_paths(b.story).into_iter().filter(|p| p.0.starts_with(&b.table.0)) {
        if let Ok(p) = s.doc.para_mut(b.story, &path) {
            p.touch();
        }
    }
    s.touch();
}

/// A border moved by so much, along the page or down it. False where the table stands as it did, and then nothing was changed.
pub(super) fn moved(s: &mut Session, b: &Border, page: usize, by: f32, along: bool) -> bool {
    if s.doc.settings.protection.as_deref().is_some_and(|p| p != "trackedChanges") || by.abs() < MOVED {
        return false;
    }
    let was = stands(&s.layout(), b);
    let before = s.edit_snapshot();
    s.checkpoint(MOVE);
    let _ = match b.edge {
        Edge::Column(line) => across(s, b, page, line, by * b.way, along),
        Edge::Row(row) => down(s, b, page, row, by),
    };
    let now = stands(&s.layout(), b);
    let same = |a: &(usize, Rect), b: &(usize, Rect)| a.0 == b.0 && [a.1.x - b.1.x, a.1.y - b.1.y, a.1.w - b.1.w, a.1.h - b.1.h].iter().all(|d| d.abs() < MOVED);
    if was.len() == now.len() && was.iter().zip(&now).all(|(a, b)| same(a, b)) {
        s.restore(before);
        return false;
    }
    true
}

fn across(s: &mut Session, b: &Border, page: usize, line: usize, by: f32, along: bool) -> Option<()> {
    let mut wide = b.widths();
    wide[line - 1] += by;
    let trades = b.trades(line, along);
    if trades {
        wide[line] -= by;
    }
    let t = s.doc.table_mut(b.story, &b.table).ok()?;
    for row in &mut t.rows {
        let mut at = 0;
        for cell in &mut row.cells {
            let to = (at + cell.span()).min(wide.len());
            cell.props.width = Some(wide.get(at..to).unwrap_or_default().iter().sum::<f32>()).filter(|w| *w > 0.);
            cell.props.width_pct = None;
            at = to;
        }
    }
    let whole = wide.iter().sum();
    t.grid = wide;
    t.props.width = t.props.width.map(|_| whole);
    if !trades {
        t.props.width_pct = None;
    }
    changed(s, b);
    // A table that asks for a part of the page's width keeps asking, unless that puts the border elsewhere.
    if s.doc.table(b.story, &b.table)?.props.width_pct.is_some() {
        let layout = s.layout();
        let (lines, _) = drawn(s.doc.table(b.story, &b.table)?, &layout, page, b.story, &b.table)?;
        if (lines[line] - b.lines[line] - by).abs() > 0.5 {
            s.doc.table_mut(b.story, &b.table).ok()?.props.width_pct = None;
            changed(s, b);
        }
    }
    Some(())
}

fn down(s: &mut Session, b: &Border, page: usize, row: usize, by: f32) -> Option<()> {
    let want = (row_stands(s, b, page, row) + by).clamp(LEAST, MOST);
    let set = |s: &mut Session, tall: f32| {
        let row = s.doc.table_mut(b.story, &b.table).ok()?.rows.get_mut(row)?;
        row.props.height = Some(tall);
        if row.props.height_rule != HeightRule::Exact {
            row.props.height_rule = HeightRule::AtLeast;
        }
        changed(s, b);
        Some(())
    };
    set(s, want)?;
    // A row's height leaves out its borders and some of its cells' margins, which are known once it is laid out.
    let got = row_stands(s, b, page, row);
    if (got - want).abs() > MOVED {
        set(s, (want - (got - want)).max(1.))?;
        // Its words hold it taller.
        if row_stands(s, b, page, row) > got - MOVED && got > want {
            set(s, want)?;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wordcraft_doc::{Block, Paragraph};

    const NEAR: f32 = 3.;

    fn session(t: Table) -> Session {
        let mut doc = Document::from_text("After");
        doc.insert_block(StoryRef::Body, &At::top(0), Block::Table(t)).unwrap();
        let mut s = Session::new(doc);
        s.dirty = false;
        s
    }

    fn words(text: &str) -> std::sync::Arc<Block> {
        wordcraft_doc::para_block(Paragraph::with_text(text, Default::default()))
    }

    /// A cell's box where it is whole.
    fn cell(s: &mut Session, at: &At, page: usize, (row, cell): (usize, usize)) -> Rect {
        let layout = s.layout();
        let found = boxes(&layout, page, StoryRef::Body, at).find(|b| (b.0, b.1) == (row, cell)).map(|b| *b.2);
        found.unwrap()
    }

    /// The border at a point taken and carried, as far as it goes. How far that was, and whether it is there.
    fn carry(s: &mut Session, page: usize, at: (f32, f32), by: f32, along: bool) -> (Edge, f32, bool) {
        let layout = s.layout();
        let b = Border::under(&layout, &s.doc, page, StoryRef::Body, at, NEAR).unwrap();
        let (back, on) = b.room(&layout, &s.doc, page, along);
        let by = by.clamp(back, on);
        let to = b.place().unwrap() + by;
        let done = moved(s, &b, page, by, along);
        let layout = s.layout();
        let (lines, rows) = drawn(s.doc.table(b.story, &b.table).unwrap(), &layout, page, b.story, &b.table).unwrap();
        let there = Border { lines, rows, ..b };
        assert!((there.place().unwrap() - to).abs() < 0.3, "{:?}: at {:?}, let go of at {to}", there.edge, there.place());
        (there.edge, by, done)
    }

    fn sides(s: &mut Session, at: &At, page: usize) -> Vec<f32> {
        let layout = s.layout();
        drawn(s.doc.table(StoryRef::Body, at).unwrap(), &layout, page, StoryRef::Body, at).unwrap().0
    }

    /// The table of twelve months, on a landscape page: a table in a cell over all its columns held every one of them at its width.
    #[test]
    fn a_border_stays_where_it_is_let_go() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/annual-report.docx");
        let mut s = Session::new(super::super::read(&path).unwrap());
        s.dirty = false;
        let page = 6;
        let at = s.layout().pages[page].items.iter().find_map(|i| if let Placed::Cell { table, .. } = i { Some(table.clone()) } else { None }).unwrap();
        let before = s.doc.table(StoryRef::Body, &at).cloned();
        let lines = sides(&mut s, &at, page);
        let c = cell(&mut s, &at, page, (2, 0));
        assert_eq!(carry(&mut s, page, (c.right() + 1., c.y + 5.), 12., false), (Edge::Column(1), 12., true));
        let now = sides(&mut s, &at, page);
        assert!(lines.iter().zip(&now).enumerate().all(|(i, (a, b))| (b - a - if i == 1 { 12. } else { 0. }).abs() < 0.3), "{lines:?} {now:?}");
        // One step back.
        s.run("edit.undo", &json!({})).unwrap();
        assert!(s.doc.table(StoryRef::Body, &at).cloned() == before && sides(&mut s, &at, page) == lines);
        // Past the longest word it stops, and no other goes for it.
        let (_, by, _) = carry(&mut s, page, (c.right(), c.y + 5.), 400., false);
        assert!(by > 5. && by < 40., "{by}");
        let now = sides(&mut s, &at, page);
        assert!(lines.iter().zip(&now).enumerate().all(|(i, (a, b))| i == 1 || (a - b).abs() < 0.3), "{lines:?} {now:?}");
        // In the file as it is here, in each kind.
        for ext in ["docx", "odt", "rtf"] {
            let bytes = wordcraft_engine::io::save_bytes(&format!("a.{ext}"), &s.doc).unwrap();
            let again = wordcraft_engine::io::open_bytes(&format!("a.{ext}"), &bytes).unwrap();
            let kept = again.body.iter().filter_map(|b| b.as_table()).find(|t| t.cols() == 14).map(|t| t.grid.clone()).unwrap();
            assert!(kept.iter().zip(now.windows(2)).all(|(k, w)| (k - (w[1] - w[0])).abs() < 0.2), "{ext}: {kept:?}");
        }
    }

    #[test]
    fn what_changes_nothing_marks_nothing() {
        let mut t = Table::new(2, 2, 400.);
        t.rows[0].cells[0].blocks = vec![words("Unbreakable")];
        let mut s = session(t);
        let at = At::top(0);
        let c = cell(&mut s, &at, 0, (0, 0));
        // A row no lower than its words, and a hand that comes back.
        for (from, by) in [((c.x + 20., c.bottom()), -8.), ((c.right(), c.y + 4.), 0.02)] {
            let layout = s.layout();
            let b = Border::under(&layout, &s.doc, 0, StoryRef::Body, from, NEAR).unwrap();
            assert!(!moved(&mut s, &b, 0, by, false));
            assert!(!s.dirty && s.doc.table(StoryRef::Body, &at).unwrap().rows[0].props.height.is_none());
            assert!(s.run("edit.undo", &json!({})).is_err() || !s.dirty);
        }
        // Nor in a document that is not to be written in.
        s.doc.settings.protection = Some("readOnly".into());
        let layout = s.layout();
        let b = Border::under(&layout, &s.doc, 0, StoryRef::Body, (c.right(), c.y + 4.), NEAR).unwrap();
        assert!(!moved(&mut s, &b, 0, 30., false));
    }

    #[test]
    fn a_table_with_cells_merged_is_taken_by_the_border_under_the_hand() {
        use wordcraft_doc::props::VMerge;
        // The first column's first two rows are one cell, and so are the last row's first two.
        let mut t = Table::new(3, 3, 420.);
        t.rows[0].cells[0].props.vmerge = VMerge::Restart;
        t.rows[1].cells[0].props.vmerge = VMerge::Continue;
        t.rows[2].cells.remove(1);
        t.rows[2].cells[0].props.span = 2;
        let mut s = session(t);
        let at = At::top(0);
        let (first, second) = (cell(&mut s, &at, 0, (0, 1)), cell(&mut s, &at, 0, (1, 1)));
        // A row's foot beside the merged cell is that row's, and is not in the cell.
        assert_eq!(carry(&mut s, 0, (first.x + 20., first.bottom()), 30., false).0, Edge::Row(0));
        let (now, under) = (cell(&mut s, &at, 0, (0, 1)), cell(&mut s, &at, 0, (1, 1)));
        assert!((now.h - first.h - 30.).abs() < 0.1 && (under.h - second.h).abs() < 0.1, "{first:?} {now:?} {under:?}");
        let layout = s.layout();
        assert!(Border::under(&layout, &s.doc, 0, StoryRef::Body, (now.x - 40., now.bottom()), NEAR).is_none());
        // The merged cell's own foot is its last row's.
        assert_eq!(carry(&mut s, 0, (now.x - 40., under.bottom()), 10., false).0, Edge::Row(1));
        assert!((cell(&mut s, &at, 0, (0, 1)).h - now.h).abs() < 0.1);
        // No column's border is in the last row's wide cell.
        let last = cell(&mut s, &at, 0, (2, 0));
        let layout = s.layout();
        assert!(Border::under(&layout, &s.doc, 0, StoryRef::Body, (now.x, last.y + last.h / 2.), 2.).is_none());
        assert_eq!(carry(&mut s, 0, (now.x, now.y + 6.), 25., false), (Edge::Column(1), 25., true));
        assert_eq!(carry(&mut s, 0, (now.right(), now.y + 6.), -30., true), (Edge::Column(2), -30., true));
        // Saved and opened again, it is drawn so.
        let shape = |s: &mut Session| {
            let layout = s.layout();
            let (lines, rows) = drawn(s.doc.table(StoryRef::Body, &at).unwrap(), &layout, 0, StoryRef::Body, &at).unwrap();
            let rows: Vec<f32> = rows.iter().take(2).map(|r| r.foot - r.top).collect();
            (lines.windows(2).map(|w| w[1] - w[0]).chain(rows)).collect::<Vec<_>>()
        };
        let here = shape(&mut s);
        for ext in ["docx", "odt", "rtf"] {
            let bytes = wordcraft_engine::io::save_bytes(&format!("a.{ext}"), &s.doc).unwrap();
            let there = shape(&mut Session::new(wordcraft_engine::io::open_bytes(&format!("a.{ext}"), &bytes).unwrap()));
            assert!(here.len() == there.len() && here.iter().zip(&there).all(|(a, b)| (a - b).abs() < 0.6), "{ext}: {here:?} {there:?}");
        }
    }

    #[test]
    fn a_table_in_a_cell_and_one_from_the_right() {
        let mut outer = Table::new(1, 2, 400.);
        let mut inner = Table::new(2, 2, 160.);
        inner.rows[0].cells[0].blocks = vec![words("In")];
        outer.rows[0].cells[0].blocks = vec![std::sync::Arc::new(Block::Table(inner)), words("")];
        let mut s = session(outer);
        let at = At(vec![0, 0, 0, 0]);
        let c = cell(&mut s, &at, 0, (0, 0));
        assert_eq!(carry(&mut s, 0, (c.right(), c.y + 4.), 20., false), (Edge::Column(1), 20., true));
        // Its end goes as far as the cell it is in, which stays as it is.
        let (end, cell_of) = (cell(&mut s, &at, 0, (0, 1)), cell(&mut s, &At::top(0), 0, (0, 0)));
        let (_, by, _) = carry(&mut s, 0, (end.right(), end.y + 4.), 300., false);
        assert!(by < 60. && (cell(&mut s, &At::top(0), 0, (0, 0)).w - cell_of.w).abs() < 0.3, "{by}");
        // The outer one's border gives way as far as the table within lets it.
        carry(&mut s, 0, (cell_of.right(), cell_of.bottom() - 4.), -300., false);

        let mut t = Table::new(1, 3, 300.);
        t.props.bidi_visual = true;
        let mut s = session(t);
        let at = At::top(0);
        let first = cell(&mut s, &at, 0, (0, 0));
        assert_eq!(carry(&mut s, 0, (first.x, first.y + 4.), -20., false), (Edge::Column(1), -20., true));
        assert!((cell(&mut s, &at, 0, (0, 0)).w - first.w - 20.).abs() < 0.3);
    }
}
