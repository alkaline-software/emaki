//! The borders of a workbook's cells, as Excel draws them: a line on the
//! grid's own between two cells and shared by both, double lines that close
//! round each cell, and dashes that go on from one cell to the next.

use std::collections::{BTreeMap, HashSet};

use gridcraft_model::{BorderLine, BorderStyle, Color};

/// One line's part of the window: left, top, wide, tall.
pub type Bar = [f32; 4];

/// The borders in view, each by the line of the grid it is on: the lines
/// across by the row under them and their column, the lines down by the
/// column after them and their row. In order, so that where lines of two
/// colors cross the same one is over the other at every opening.
#[derive(Default)]
pub struct Edges {
    across: BTreeMap<(u32, u32), BorderLine>,
    down: BTreeMap<(u32, u32), BorderLine>,
    /// The cells filled with a light color, by row and column.
    light: HashSet<(u32, u32)>,
}

/// Where the grid's lines are in the window, how large it is shown, and what
/// of it is in view.
pub struct Grid<'a> {
    pub x: &'a dyn Fn(u32) -> f32,
    pub y: &'a dyn Fn(u32) -> f32,
    pub zoom: f32,
    pub view: Bar,
}

/// The lengths drawn and left out in turn, in a thin line's widths. None for
/// a line that is whole.
pub(super) fn beat(style: BorderStyle) -> Option<&'static [f32]> {
    Some(match style {
        BorderStyle::Dashed => &[3., 1.],
        BorderStyle::Dotted => &[2., 2.],
        BorderStyle::Hair => &[1., 1.],
        BorderStyle::MediumDashed => &[9., 3.],
        BorderStyle::DashDot | BorderStyle::MediumDashDot => &[9., 3., 3., 3.],
        BorderStyle::DashDotDot | BorderStyle::MediumDashDotDot => &[9., 3., 3., 3., 3., 3.],
        BorderStyle::SlantDashDot => &[11., 1., 5., 1.],
        _ => return None,
    })
}

impl Edges {
    pub fn is_empty(&self) -> bool {
        self.across.is_empty() && self.down.is_empty()
    }

    /// A cell's four borders, top, right, bottom and left, for a cell or for
    /// cells merged from (`r`, `c`) to (`r1`, `c1`).
    pub fn cell(&mut self, (r, c): (u32, u32), (r1, c1): (u32, u32), [top, right, bottom, left]: &[BorderLine; 4]) {
        // Between two cells there is one line, the heavier of what they ask for.
        let put = |map: &mut BTreeMap<(u32, u32), BorderLine>, at, line: &BorderLine| {
            let heavy = |l: &BorderLine| (l.style.width() as u32, beat(l.style).is_none());
            if !line.is_none() && map.get(&at).is_none_or(|was| heavy(line) >= heavy(was)) {
                map.insert(at, *line);
            }
        };
        for col in c..=c1 {
            put(&mut self.across, (r, col), top);
            put(&mut self.across, (r1 + 1, col), bottom);
        }
        for row in r..=r1 {
            put(&mut self.down, (c, row), left);
            put(&mut self.down, (c1 + 1, row), right);
        }
    }

    /// A cell is filled with a light color: black lines at it stay black on a dark page.
    pub fn lit(&mut self, r: u32, c: u32) {
        self.light.insert((r, c));
    }

    /// Whether there is any line about a cell, or about cells made one.
    pub fn about(&self, (r, c): (u32, u32), (r1, c1): (u32, u32)) -> bool {
        (c..=c1).any(|c| self.across.contains_key(&(r, c)) || self.across.contains_key(&(r1 + 1, c))) || (r..=r1).any(|r| self.down.contains_key(&(c, r)) || self.down.contains_key(&(c1 + 1, r)))
    }

    /// The line over a cell and the one before it, taken out to be drawn at a slant (`slant.rs`).
    pub fn take_across(&mut self, line: u32, col: u32) -> Option<BorderLine> {
        self.across.remove(&(line, col))
    }

    pub fn take_down(&mut self, line: u32, row: u32) -> Option<BorderLine> {
        self.down.remove(&(line, row))
    }

    /// Nothing is drawn between two cells that words run on across.
    pub fn clear(&mut self, row: u32, line: u32) {
        self.down.remove(&(line, row));
    }

    /// The bars to fill, each with its line's color and whether it is on a light cell, the heavier over the lighter.
    pub fn bars(&self, grid: &Grid) -> Vec<(Color, bool, Bar)> {
        let mut out: Vec<(Color, bool, Bar)> = Vec::new();
        let lit = |r: Option<u32>, c: Option<u32>| r.zip(c).is_some_and(|at| self.light.contains(&at));
        for (&(line, col), l) in &self.across {
            let ends = [(grid.x)(col), (grid.x)(col + 1)];
            // What meets the line at an end: before it, over it and under it.
            let meets = |end: u32, before: Option<u32>| [before.and_then(|c| self.across.get(&(line, c))), line.checked_sub(1).and_then(|r| self.down.get(&(end, r))), self.down.get(&(end, line))];
            let ends = [(ends[0], meets(col, col.checked_sub(1))), (ends[1], meets(col + 1, Some(col + 1)))];
            draw(l, (grid.y)(line), ends, (grid.x)(0), true, lit(Some(line), Some(col)) || lit(line.checked_sub(1), Some(col)), grid, &mut out);
        }
        for (&(line, row), l) in &self.down {
            let ends = [(grid.y)(row), (grid.y)(row + 1)];
            let meets = |end: u32, before: Option<u32>| [before.and_then(|r| self.down.get(&(line, r))), line.checked_sub(1).and_then(|c| self.across.get(&(end, c))), self.across.get(&(end, line))];
            let ends = [(ends[0], meets(row, row.checked_sub(1))), (ends[1], meets(row + 1, Some(row + 1)))];
            draw(l, (grid.x)(line), ends, (grid.y)(0), false, lit(Some(row), Some(line)) || lit(Some(row), line.checked_sub(1)), grid, &mut out);
        }
        out.sort_by(|a, b| a.2[2].min(a.2[3]).total_cmp(&b.2[2].min(b.2[3])));
        out
    }
}

/// A line's width in the window, and a double line's strand.
pub(super) fn wide(style: BorderStyle, zoom: f32) -> (f32, f32) {
    let of = |n: f32| (n * zoom.max(0.75)).round().max(1.);
    let one = of(1.);
    match style {
        BorderStyle::Double => (of(3.).max(one * 2. + 1.), one),
        s => (of(s.width()), one),
    }
}

/// Where a line that wide begins: the grid's own line is the last before
/// the cell, and a wider one is about it.
fn from(at: f32, wide: f32) -> f32 {
    at - 1. - (wide / 2.).floor()
}

type End<'a> = (f32, [Option<&'a BorderLine>; 3]);

#[allow(clippy::too_many_arguments)]
fn draw(l: &BorderLine, at: f32, ends: [End; 2], zero: f32, across: bool, lit: bool, grid: &Grid, out: &mut Vec<(Color, bool, Bar)>) {
    let (w, one) = wide(l.style, grid.zoom);
    let top = from(at, w);
    let mut bar = |a: f32, z: f32, off: f32, thick: f32| {
        if z > a {
            out.push((l.color, lit, if across { [a, off, z - a, thick] } else { [off, a, thick, z - a] }));
        }
    };
    if l.style == BorderStyle::Double {
        // Each of the two lines belongs to the cell on its side, and turns
        // with it where another double line meets it.
        for (side, off) in [(1, top), (2, top + w - one)] {
            let end = |(x, meets): &End, last: bool| {
                let double = |l: Option<&BorderLine>| l.is_some_and(|l| l.style == BorderStyle::Double);
                let (near, far) = (from(*x, w), from(*x, w) + w - one);
                let (inner, outer) = if last { (near + one, far + one) } else { (far, near) };
                if double(meets[side]) {
                    inner
                } else if meets[0].is_none() && double(meets[3 - side]) {
                    outer
                } else if last {
                    from(*x, one) + one
                } else {
                    from(*x, one)
                }
            };
            bar(end(&ends[0], false), end(&ends[1], true), off, one);
        }
        return;
    }
    // Out to the far side of the lines it meets, so a corner is whole.
    let reach = |(x, meets): &End, last: bool| {
        let own = (from(*x, one), from(*x, one) + one);
        let (a, z) = meets[1..].iter().flatten().fold(own, |(a, z), l| {
            let w = wide(l.style, grid.zoom).0;
            (a.min(from(*x, w)), z.max(from(*x, w) + w))
        });
        if last { z } else { a }
    };
    let (a, z) = (reach(&ends[0], false), reach(&ends[1], true));
    let Some(beat) = beat(l.style) else { return bar(a, z, top, w) };
    // Counted from the sheet's corner, so a line's dashes go on through its
    // cells and stay where they are as it is scrolled.
    let view = if across { (grid.view[0], grid.view[0] + grid.view[2]) } else { (grid.view[1], grid.view[1] + grid.view[3]) };
    let period = beat.iter().sum::<f32>() * one;
    // Slanting dashes are strips, each a little before the one over it.
    let strips = if l.style == BorderStyle::SlantDashDot { 4 } else { 1 };
    for strip in 0..strips {
        let back = strip as f32 * w / strips as f32 * 2.;
        let (a1, z1) = (a.max(view.0), z.min(view.1));
        let mut at = zero - back + ((a1 - zero + back) / period).floor() * period;
        while at < z1 {
            for pair in beat.chunks(2) {
                bar(at.max(a1), (at + pair[0] * one).min(z1), top + strip as f32 * w / strips as f32, w / strips as f32);
                at += (pair[0] + pair[1]) * one;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(style: BorderStyle) -> BorderLine {
        BorderLine { style, color: Color::Auto }
    }

    fn bars(edges: &Edges) -> Vec<Bar> {
        let (x, y) = (|c: u32| c as f32 * 50., |r: u32| r as f32 * 20.);
        let mut out: Vec<Bar> = edges.bars(&Grid { x: &x, y: &y, zoom: 1., view: [0., 0., 1000., 1000.] }).into_iter().map(|b| b.2).collect();
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out
    }

    #[test]
    fn a_line_between_two_cells_is_drawn_once() {
        let mut e = Edges::default();
        let (thick, thin, none) = (line(BorderStyle::Thick), line(BorderStyle::Thin), line(BorderStyle::None));
        e.cell((1, 1), (1, 1), &[none, thick, none, none]);
        e.cell((1, 2), (1, 2), &[none, none, none, thin]);
        // On the grid's line, which is the one before the cell, and out to each side of it.
        assert_eq!(bars(&e), [[98., 19., 3., 21.]]);
        e.clear(1, 2);
        assert!(e.is_empty());
    }

    #[test]
    fn where_two_colors_cross_the_same_one_is_over() {
        let (gray, black) = (BorderLine { style: BorderStyle::Thin, color: Color::Rgb(0xc0c0c0) }, line(BorderStyle::Thin));
        let of = || {
            let mut e = Edges::default();
            for c in 0..30 {
                e.cell((1, c), (1, c), &[gray, gray, black, gray]);
            }
            let (x, y) = (|c: u32| c as f32 * 50., |r: u32| r as f32 * 20.);
            e.bars(&Grid { x: &x, y: &y, zoom: 1., view: [0., 0., 2000., 1000.] }).into_iter().map(|b| b.2).collect::<Vec<_>>()
        };
        let first = of();
        assert!((0..8).all(|_| of() == first));
    }

    #[test]
    fn a_double_line_closes_round_each_cell() {
        let mut e = Edges::default();
        let d = line(BorderStyle::Double);
        e.cell((1, 1), (1, 1), &[d; 4]);
        let one = bars(&e);
        // A frame outside, whole at its corners, and one inside.
        assert!(one.contains(&[48., 18., 53., 1.]) && one.contains(&[50., 20., 49., 1.]), "{one:?}");
        assert!(one.contains(&[48., 18., 1., 23.]) && one.contains(&[50., 20., 1., 19.]), "{one:?}");
        // With a cell beside it, the line outside goes on over both.
        e.cell((1, 2), (1, 2), &[d; 4]);
        let two = bars(&e);
        assert!(two.contains(&[48., 18., 52., 1.]) && two.contains(&[99., 18., 52., 1.]), "{two:?}");
        assert!(two.contains(&[50., 20., 49., 1.]) && two.contains(&[100., 20., 49., 1.]), "{two:?}");
    }

    #[test]
    fn dashes_go_on_from_one_cell_to_the_next() {
        let mut e = Edges::default();
        let (dash, none) = (line(BorderStyle::MediumDashed), line(BorderStyle::None));
        for c in 0..4 {
            e.cell((1, c), (1, c), &[dash, none, none, none]);
        }
        let mut drawn = [false; 200];
        for [x, _, w, _] in bars(&e) {
            for k in x as usize..(x + w) as usize {
                drawn[k] = true;
            }
        }
        for (k, on) in drawn.iter().enumerate().take(198) {
            assert_eq!(*on, k % 12 < 9, "at {k}");
        }
    }
}
