//! Tables: cell fills from the table style (or overrides), borders, and cell text.

use deckcraft_color::Rgba;
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{ColorRef, Fill};
use deckcraft_model::table::{Cell, Table};
use deckcraft_model::text::{Anchor, TextBody, TextDir};
use deckcraft_model::Shape;
use deckcraft_pptx::tables::Edge;
use deckcraft_text::Fields;
use kurbo::{Affine, BezPath, Rect, Shape as _};
use crate::canvas::RenderContext;
use vello_cpu::peniko;

use crate::bevel::Ground;
use crate::color;

/// What a table's style says of a cell.
pub struct CellLook {
    pub fill: Option<Rgba>,
    pub text: Option<Rgba>,
    pub bold: bool,
    /// Left, right, top, bottom.
    pub sides: [Option<(Rgba, f64, bool)>; 4],
}

/// The parts of a style a cell is in, the last the uppermost, and where it is in each: whether it is the part's first or last row and column.
fn parts_of(t: &Table, r: usize, c: usize) -> Vec<(usize, [bool; 4])> {
    let (rows, cols) = (t.rows.len(), t.cols.len());
    let (head, total) = (t.first_row && r == 0, t.last_row && r + 1 == rows && rows > 1);
    let (first, last) = (t.first_col && c == 0, t.last_col && c + 1 == cols && cols > 1);
    // Whether it is at the part's left, right, top and bottom.
    let mut out = vec![(0, [c == 0, c + 1 == cols, r == 0, r + 1 == rows])];
    let (top, foot) = (t.first_row as usize, rows.saturating_sub(t.last_row as usize));
    let lead = t.first_col as usize;
    if t.band_col && !head && !total && !first && !last {
        out.push((3 + (c - lead.min(c)) % 2, [true, true, r == top, r + 1 == foot]));
    }
    if t.band_row && !head && !total {
        out.push((1 + (r - top.min(r)) % 2, [c == 0, c + 1 == cols, true, true]));
    }
    if last && !head && !total {
        out.push((5, [true, true, r == top, r + 1 == foot]));
    }
    if first && !head && !total {
        out.push((6, [true, true, r == top, r + 1 == foot]));
    }
    if total {
        out.push((7, [c == 0, c + 1 == cols, true, true]));
    }
    if head {
        out.push((8, [c == 0, c + 1 == cols, true, true]));
    }
    out
}

/// How a cell looks by its table's style, PowerPoint's own or the file's. (Studio addition: upstream knew five families by rules of its own.)
pub fn look(ctx: &Ctx, t: &Table, r: usize, c: usize) -> CellLook {
    let style = deckcraft_pptx::tables::look(&t.style);
    let mut out = CellLook { fill: None, text: None, bold: false, sides: [None; 4] };
    for (i, at) in parts_of(t, r, c) {
        let Some(p) = style.parts.get(i) else { continue };
        if let Some(f) = &p.fill {
            out.fill = Some(ctx.color(f, None));
        }
        if let Some(ink) = &p.ink {
            out.text = Some(ctx.color(ink, None));
        }
        if let Some(b) = p.bold {
            out.bold = b;
        }
        for (side, to) in out.sides.iter_mut().enumerate() {
            // Within a part a cell has the part's inner lines.
            let edge = match at.get(side) {
                Some(true) => p.sides.get(side),
                _ => p.sides.get(if side < 2 { 5 } else { 4 }),
            };
            match edge.and_then(|e| e.as_ref()) {
                Some(Edge::Line { color, width, double }) => *to = Some((ctx.color(color, None), *width, *double)),
                Some(Edge::None) => *to = None,
                None => {}
            }
        }
    }
    out
}

/// Whether a cell's words are bold by its table's style, for one who measures them. (Studio addition.)
pub fn bold(t: &Table, r: usize, c: usize) -> bool {
    let style = deckcraft_pptx::tables::look(&t.style);
    parts_of(t, r, c).into_iter().filter_map(|(i, _)| style.parts.get(i)?.bold).next_back().unwrap_or(false)
}

/// Running edges 0, s0, s0+s1, … of a list of sizes (negative sizes count as 0).
fn edges(sizes: &[f64]) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(sizes.iter().scan(0.0, |a, s| {
            *a += s.max(0.0);
            Some(*a)
        }))
        .collect()
}

/// A cell's text as drawn: its margins, anchor and direction, plus the table style's text colour and bold.
pub(crate) fn cell_body(rctx: &Ctx, t: &Table, r: usize, c: usize, cell: &Cell) -> TextBody {
    let lk = look(rctx, t, r, c);
    let mut body = cell.text.clone();
    let [ml, mr, mt, mb] = cell.margins.unwrap_or([7.2, 7.2, 3.6, 3.6]);
    body.body.inset_l = Some(ml);
    body.body.inset_r = Some(mr);
    body.body.inset_t = Some(mt);
    body.body.inset_b = Some(mb);
    body.body.anchor = Some(cell.anchor.unwrap_or(Anchor::Top));
    if cell.vertical.is_some() {
        body.body.vert = cell.vertical;
    }
    for p in &mut body.paragraphs {
        for run in &mut p.runs {
            if run.props.fill.is_none()
                && let Some(tc) = lk.text
            {
                run.props.fill = Some(Fill::solid(ColorRef::rgb(tc)));
            }
            if lk.bold && run.props.bold.is_none() {
                run.props.bold = Some(true);
            }
        }
    }
    body
}

/// Heights the rows are drawn at. A stored row height (`a:tr/@h`) is a minimum: the row grows so the
/// text of each of its cells fits, as in PowerPoint. Files from pandoc or python-pptx store 0.
/// Vertical text keeps the stored height. A cell over several rows makes the last of them grow, once
/// the others are as tall as their own cells need. (Studio change: upstream left such a cell out, and
/// its text ran over the rows under it.)
pub fn row_heights(rctx: &Ctx, t: &Table, fields: &dyn Fields) -> Vec<f64> {
    let xs = edges(&t.cols);
    let mut out = Vec::with_capacity(t.rows.len());
    let need = |ri: usize, ci: usize, cell: &deckcraft_model::table::Cell, h: f64| -> Option<f64> {
        if cell.is_covered() || !matches!(cell.vertical, None | Some(TextDir::Horizontal)) {
            return None;
        }
        let c1 = ci.saturating_add(cell.grid_span.max(1) as usize).min(t.cols.len());
        let (x0, x1) = (xs.get(ci)?, xs.get(c1)?);
        let body = cell_body(rctx, t, ri, ci, cell);
        let tmp = Shape { text: Some(body.clone()), ..Default::default() };
        let need = deckcraft_text::fit_height(rctx, &tmp, &body, Rect::new(*x0, 0.0, *x1, h.max(1.0)), fields);
        need.is_finite().then_some(need.min(20_000.0))
    };
    for (ri, row) in t.rows.iter().enumerate() {
        let mut h = row.height.max(0.0);
        for (ci, cell) in row.cells.iter().enumerate().take(t.cols.len()).filter(|(_, c)| c.row_span <= 1) {
            h = h.max(need(ri, ci, cell, h).unwrap_or(0.0));
        }
        out.push(h);
    }
    for (ri, row) in t.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate().take(t.cols.len()).filter(|(_, c)| c.row_span > 1) {
            let last = ri.saturating_add(cell.row_span as usize).min(out.len());
            let have: f64 = out.get(ri..last).map_or(0.0, |rows| rows.iter().sum());
            if let (Some(need), Some(h)) = (need(ri, ci, cell, have), last.checked_sub(1).and_then(|r| out.get_mut(r))) {
                *h += (need - have).max(0.0);
            }
        }
    }
    out
}

/// Cell rectangles in table-local space, honouring merges: (row, col, rect) for visible cells.
/// `heights` are the drawn row heights ([`row_heights`]).
pub fn cell_rects(t: &Table, heights: &[f64]) -> Vec<(usize, usize, Rect)> {
    let mut out = vec![];
    let xs = edges(&t.cols);
    let ys = edges(heights);
    for (ri, row) in t.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate().take(t.cols.len()) {
            if cell.is_covered() {
                continue;
            }
            let c1 = (ci + cell.grid_span.max(1) as usize).min(t.cols.len());
            let r1 = (ri + cell.row_span.max(1) as usize).min(t.rows.len());
            let (Some(x0), Some(x1), Some(y0), Some(y1)) = (xs.get(ci), xs.get(c1), ys.get(ri), ys.get(r1)) else { continue };
            out.push((ri, ci, Rect::new(*x0, *y0, *x1, *y1)));
        }
    }
    out
}

/// The cells with their lines and bevels, and none of their words, which a reflection has not. (Studio change: upstream drew the whole at once.)
pub fn draw_cells(ctx: &mut RenderContext, rctx: &Ctx, t: &Table, m: Affine, fields: &dyn deckcraft_text::Fields) {
    let rects = cell_rects(t, &row_heights(rctx, t, fields));
    for (r, c, rect) in &rects {
        let Some(cell) = t.cell(*r, *c).filter(|c| c.bevel.is_none()) else { continue };
        let lk = look(rctx, t, *r, *c);
        ctx.set_transform(m);
        match &cell.fill {
            Some(f) => {
                crate::paint::fill_path(ctx, rctx, f, None, &rect.to_path(0.1), *rect, m, deckcraft_geom::preset::FillMode::Norm, 1.0, rctx.pres)
            }
            None => {
                if let Some(fc) = lk.fill {
                    ctx.set_paint(color(fc, 1.0));
                    ctx.fill_rect(rect);
                }
            }
        }
    }
    // Borders. A line is one line, whichever of the two cells beside it says so: a cell's own over the style's, and the one under or after over the one before.
    // A line of dashes is drawn so, and a cell's slanting lines are too. (Studio addition.)
    let mut lines: Vec<([f64; 4], bool, Option<(Rgba, f64, bool)>)> = vec![];
    let mut dashed: Vec<([f64; 4], Vec<f64>)> = vec![];
    for (r, c, rect) in &rects {
        let Some(cell) = t.cell(*r, *c) else { continue };
        let lk = look(rctx, t, *r, *c);
        let edges = [
            [rect.x0, rect.y0, rect.x0, rect.y1],
            [rect.x1, rect.y0, rect.x1, rect.y1],
            [rect.x0, rect.y0, rect.x1, rect.y0],
            [rect.x0, rect.y1, rect.x1, rect.y1],
        ];
        for (i, e) in edges.into_iter().enumerate() {
            let own = cell.borders.get(i).and_then(|b| b.as_ref());
            let line = match own {
                Some(l) => match &l.fill {
                    Some(Fill::Solid { color: cc }) => Some((rctx.color(cc, None), l.width.unwrap_or(1.0), false)),
                    _ => None,
                },
                None => lk.sides.get(i).copied().flatten(),
            };
            if let Some(l) = own {
                dashed.retain(|(at, _)| at.iter().zip(&e).any(|(a, b)| (a - b).abs() >= 0.01));
                let pattern: Vec<f64> = l.dash.as_ref().map(|d| d.pattern()).unwrap_or_default().iter().map(|v| v * l.width.unwrap_or(1.0).max(0.75)).collect();
                if !pattern.is_empty() && pattern.iter().all(|v| *v > 0.0) {
                    dashed.push((e, pattern));
                }
            }
            if own.is_none() && line.is_none() {
                continue;
            }
            match lines.iter_mut().find(|(at, _, _)| at.iter().zip(&e).all(|(a, b)| (a - b).abs() < 0.01)) {
                // The heavier of two styles' lines is the one seen, and the later of two alike.
                Some((_, was, old)) if own.is_some() || !*was && old.is_none_or(|o| line.is_some_and(|l| l.1 >= o.1)) => {
                    (*was, *old) = (own.is_some(), line);
                }
                Some(_) => {}
                None => lines.push((e, own.is_some(), line)),
            }
        }
    }
    for (e, _, line) in &lines {
        let Some((col, wd, double)) = *line else { continue };
        let upright = (e[0] - e[2]).abs() < 0.01;
        ctx.set_transform(m);
        ctx.set_paint(color(col, 1.0));
        // A double line is two of a third each, its middle left as it was.
        let offs: &[f64] = if double { &[-1.0 / 3.0, 1.0 / 3.0] } else { &[0.0] };
        for off in offs {
            let (dx, dy) = if upright { (off * wd, 0.0) } else { (0.0, off * wd) };
            let mut p = BezPath::new();
            p.move_to((e[0] + dx, e[1] + dy));
            p.line_to((e[2] + dx, e[3] + dy));
            let mut stroke = kurbo::Stroke::new(if double { wd / 3.0 } else { wd }.max(0.25)).with_caps(kurbo::Cap::Square);
            if let Some((_, pattern)) = dashed.iter().find(|(at, _)| at == e) {
                stroke = stroke.with_caps(kurbo::Cap::Butt).with_dashes(0.0, pattern.clone());
            }
            ctx.set_stroke(stroke);
            ctx.stroke_path(&p);
        }
    }
    for (r, c, rect) in &rects {
        let Some(cell) = t.cell(*r, *c) else { continue };
        for (line, a, b) in [(&cell.diag_down, (rect.x0, rect.y0), (rect.x1, rect.y1)), (&cell.diag_up, (rect.x0, rect.y1), (rect.x1, rect.y0))] {
            if let Some(l) = line.as_ref().filter(|l| l.fill.as_ref().is_some_and(|f| !f.is_none())) {
                let mut p = BezPath::new();
                p.move_to(a);
                p.line_to(b);
                crate::stroke(ctx, rctx, l, None, &p, m, l.width.unwrap_or(1.0), 1.0);
            }
        }
    }
    // A cell with a bevel is over the lines round it. (Studio addition.)
    for (r, c, rect) in &rects {
        let Some(cell) = t.cell(*r, *c) else { continue };
        let Some((name, wide)) = &cell.bevel else { continue };
        let ground = match &cell.fill {
            Some(Fill::Solid { color: c }) => Ground::Plain(Some(rctx.color(c, None))),
            Some(Fill::None) => Ground::Plain(None),
            None => Ground::Plain(look(rctx, t, *r, *c).fill),
            Some(f) => {
                let own = |ctx: &mut RenderContext| crate::paint::fill_path(ctx, rctx, f, None, &rect.to_path(0.1), *rect, m, deckcraft_geom::preset::FillMode::Norm, 1.0, rctx.pres);
                crate::bevel::draw(ctx, name, *wide, *rect, m, Ground::Other(&own));
                continue;
            }
        };
        crate::bevel::draw(ctx, name, *wide, *rect, m, ground);
    }
}

/// How wide the line under the last row is, the widest of its cells'.
pub fn foot(rctx: &Ctx, t: &Table) -> f64 {
    let r = t.rows.len().saturating_sub(1);
    let of = |c: usize| {
        let cell = t.cell(r, c).filter(|k| k.bevel.is_none())?;
        match &cell.borders[3] {
            Some(l) => matches!(l.fill, Some(Fill::Solid { .. })).then(|| l.width.unwrap_or(1.0)),
            None => look(rctx, t, r, c).sides[3].map(|s| s.1),
        }
    };
    (0..t.cols.len()).filter_map(of).fold(0.0, f64::max)
}

pub fn draw_words(ctx: &mut RenderContext, rctx: &Ctx, t: &Table, m: Affine, fields: &dyn deckcraft_text::Fields) {
    let rects = cell_rects(t, &row_heights(rctx, t, fields));
    for (r, c, rect) in &rects {
        let Some(cell) = t.cell(*r, *c) else { continue };
        if cell.text.is_empty() {
            continue;
        }
        let body = cell_body(rctx, t, *r, *c, cell);
        let tmp = Shape { text: Some(body.clone()), ..Default::default() };
        crate::draw_text(ctx, rctx, &tmp, &body, *rect, m, fields, None);
        let _ = peniko::Fill::NonZero;
    }
}
