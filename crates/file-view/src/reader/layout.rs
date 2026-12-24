//! Where the pages stand under one another at a zoom, and what of them a
//! view shows: counting alone, with nothing of the window in it.
//!
//! After Darkline's (<https://github.com/anomalyco/darkline>),
//! `crates/view-core/src/layout.rs`, Copyright (c) 2026 Anomaly, MIT OR
//! Apache-2.0. Heights are in `f64`: a thousand pages at 1600% are past
//! where an `f32` has a whole point left.

use std::ops::Range;

use crate::size::{self, Fit};

/// Between two pages, and over the first.
pub(crate) const GAP: f64 = 12.;
pub(crate) const LEAST: f32 = 0.1;
pub(crate) const MOST: f32 = 16.;

/// What ⌘+ and ⌘- go by, and the percent's menu offers some of.
const STEPS: [f32; 17] = [0.1, 0.17, 0.25, 0.33, 0.5, 0.67, 0.8, 1., 1.25, 1.5, 2., 3., 4., 6., 8., 12., 16.];

/// The next step from a zoom, or the one before.
pub(crate) fn step(zoom: f32, closer: bool) -> f32 {
    if closer { STEPS.into_iter().find(|s| *s > zoom * 1.01).unwrap_or(MOST) } else { STEPS.into_iter().rev().find(|s| *s < zoom * 0.99).unwrap_or(LEAST) }
}

/// A size turned by quarters.
pub(crate) fn turned((w, h): (f32, f32), turn: u8) -> (f32, f32) {
    if turn % 2 == 1 { (h, w) } else { (w, h) }
}

/// A box of a page `size` large, where it is once the page is turned.
pub(crate) fn turn_box([x0, y0, x1, y1]: [f32; 4], (w, h): (f32, f32), turn: u8) -> [f32; 4] {
    match turn % 4 {
        0 => [x0, y0, x1, y1],
        1 => [h - y1, x0, h - y0, x1],
        2 => [w - x1, h - y1, w - x0, h - y0],
        _ => [y0, w - x1, y1, w - x0],
    }
}

/// A point of a turned page, on the page as it is.
pub(crate) fn turn_back((x, y): (f32, f32), (w, h): (f32, f32), turn: u8) -> (f32, f32) {
    match turn % 4 {
        0 => (x, y),
        1 => (y, h - x),
        2 => (w - x, h - y),
        _ => (w - y, x),
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    /// A page's unit is this many points.
    pub(crate) zoom: f32,
    /// Each page's left, top, width and height.
    pages: Vec<[f64; 4]>,
    /// Each page's row: where it begins and ends. Never less down the list.
    rows: Vec<(f64, f64)>,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// How wide the widest row of pages is.
    pub(crate) row: f64,
}

/// The size a fit fills the room with: the widest page and the tallest. Two
/// by two the pages meet in the middle, so each side of it has the room of
/// the widest page: by the widest pair, a page wider than its half of that
/// went past the view's edge, where nothing scrolled to it.
fn largest(sizes: &[(f32, f32)], turn: u8, two: bool) -> (f32, f32) {
    let (w, h) = sizes.iter().map(|s| turned(*s, turn)).fold((1f32, 1f32), |a, s| (a.0.max(s.0), a.1.max(s.1)));
    (if two { w * 2. } else { w }, h)
}

impl Layout {
    /// The pages of `sizes` in a room that has `beside` more of the window
    /// at its left, one under another or two by two, at a screen of `scale`
    /// pixels a point.
    pub(crate) fn new(sizes: &[(f32, f32)], how: Fit, turn: u8, two: bool, room: (f32, f32), beside: f32, scale: f32) -> Self {
        let (rw, rh) = (room.0 as f64, room.1 as f64);
        let side = size::SIDE as f64;
        let (most_w, most_h) = largest(sizes, turn, two);
        let between = if two { GAP } else { 0. };
        let wide = ((size::wide(room.0) as f64 - between) / most_w as f64) as f32;
        let zoom = match how {
            // The width most pages have: one turned page among many does
            // not make the rest small, and is whole in the room itself.
            Fit::Page => {
                let mut widths: Vec<f32> = sizes.iter().map(|s| turned(*s, turn).0).collect();
                widths.sort_by(f32::total_cmp);
                (size::PAGE / widths.get(widths.len() / 2).copied().unwrap_or(1.).max(1.)).min(wide)
            }
            Fit::Width => wide,
            Fit::Whole => wide.min(((rh - 2. * GAP).max(80.) / most_h as f64) as f32),
            Fit::At(z) => z,
        }
        .clamp(LEAST, MOST);
        // What is drawn is drawn at a 256th of a size; on the same steps a
        // pixel drawn is a pixel shown.
        let zoom = match how {
            Fit::At(_) => super::tiles::steps(zoom * scale),
            // Never past the room by a step's rounding.
            _ => ((zoom * scale * 256.) as u32).max(1),
        } as f32
            / 256.
            / scale;
        let snap = |v: f64| (v * scale as f64).round() / scale as f64;
        let z = zoom as f64;
        let n = if two { 2 } else { 1 };
        let row_w = most_w as f64 * z + between;
        let width = rw.max(row_w + 2. * side);
        // The rows' middle: the window's, for as long as they are clear of
        // what is beside them (`size.rs`).
        let middle = if row_w + 2. * side < rw { size::left(room.0, beside, row_w as f32) as f64 + row_w / 2. } else { width / 2. };
        let mut out = Layout { zoom, width, row: row_w, ..Default::default() };
        let mut y = GAP;
        for row in sizes.chunks(n) {
            let sizes: Vec<(f64, f64)> = row.iter().map(|s| turned(*s, turn)).map(|(w, h)| (w as f64 * z, h as f64 * z)).collect();
            let tall = sizes.iter().map(|s| s.1).fold(0., f64::max);
            for (ix, (w, h)) in sizes.iter().enumerate() {
                // Two pages meet in the middle.
                let left = match (two, ix) {
                    (false, _) => middle - w / 2.,
                    (true, 0) => middle - GAP / 2. - w,
                    (true, _) => middle + GAP / 2.,
                };
                out.pages.push([snap(left), snap(y + (tall - h) / 2.), *w, *h]);
                out.rows.push((y, y + tall));
            }
            y += tall + GAP;
        }
        // A few pages with room to spare stand in the middle of it.
        if y < rh {
            let down = snap((rh - y) / 2.);
            for (page, row) in out.pages.iter_mut().zip(&mut out.rows) {
                page[1] += down;
                *row = (row.0 + down, row.1 + down);
            }
        }
        out.height = y.max(rh);
        out
    }

    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    /// Where a page stands: left, top, width, height.
    pub(crate) fn page(&self, ix: usize) -> [f64; 4] {
        self.pages[ix.min(self.len() - 1)]
    }

    /// The pages that show between two heights.
    pub(crate) fn between(&self, from: f64, to: f64) -> Range<usize> {
        let first = self.rows.partition_point(|r| r.1 <= from);
        first..self.rows.partition_point(|r| r.0 < to).max(first)
    }

    /// The page at a point, or the nearest one to it.
    pub(crate) fn nearest(&self, x: f64, y: f64) -> usize {
        let ix = self.rows.partition_point(|r| r.1 + GAP / 2. <= y).min(self.len().saturating_sub(1));
        match self.pages.get(ix + 1) {
            Some(next) if self.rows[ix + 1].0 == self.rows[ix].0 && x > next[0] - GAP / 2. => ix + 1,
            _ => ix,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_stand_under_one_another_and_fill_the_room() {
        let sizes = vec![(600., 800.); 1000];
        let l = Layout::new(&sizes, Fit::Width, 0, false, (632., 700.), 0., 2.);
        assert!((l.zoom - 1.).abs() < 0.01);
        assert_eq!(l.between(0., 700.), 0..1);
        assert_eq!(l.between(l.page(500)[1], l.page(500)[1] + 10.), 500..501);
        assert_eq!(l.nearest(0., 1e12), 999);
        // Two by two, pages of two widths are whole in the room, turned too.
        let mixed = [(600., 800.), (800., 600.), (200., 100.), (600., 800.)];
        for turn in 0..4 {
            let two = Layout::new(&mixed, Fit::Width, turn, true, (1000., 700.), 0., 2.);
            assert!((0..4).map(|ix| two.page(ix)).all(|[left, _, w, _]| left >= size::SIDE as f64 - 1. && left + w <= two.width - size::SIDE as f64 + 1.) && two.width <= 1000.5);
        }
        // A whole page in the room, and at 1600% no page loses its place.
        let page = Layout::new(&sizes, Fit::Whole, 0, false, (900., 700.), 0., 2.);
        assert!(page.page(0)[3] <= 700. - 2. * GAP + 1.);
        let near = Layout::new(&sizes, Fit::At(16.), 0, false, (900., 700.), 0., 2.);
        let (a, b) = (near.page(998), near.page(999));
        assert!((b[1] - a[1] - a[3] - GAP).abs() < 0.51, "{a:?} {b:?}");
    }

    #[test]
    fn a_page_by_itself_is_one_width_in_every_file_and_stays_under_the_tools() {
        let of = |sizes: &[(f32, f32)], room: f32, beside: f32| Layout::new(sizes, Fit::Page, 0, false, (room, 800.), beside, 2.);
        for sizes in [[(612., 792.); 3], [(363., 272.); 3], [(2384., 3370.); 3]] {
            let l = of(&sizes, 2000., 0.);
            assert!((l.page(0)[2] - size::PAGE as f64).abs() < 6., "{:?}", l.page(0));
            // The panel comes out and the page is where it was.
            let with = of(&sizes, 1800., 200.);
            assert!((with.page(0)[0] + 200. - l.page(0)[0]).abs() < 1.);
            // Less room than that, and it has what there is.
            assert!((of(&sizes, 700., 0.).page(0)[2] - 668.).abs() < 6.);
        }
        // One wide page among many leaves the rest as they are, and is
        // whole in the room itself.
        let mixed = [(612., 792.), (612., 792.), (792., 612.), (612., 792.)];
        assert!((of(&mixed, 2000., 0.).page(0)[2] - 960.).abs() < 6.);
        assert!(of(&mixed, 1000., 0.).page(2)[2] <= 969.);
    }

    #[test]
    fn two_pages_meet_in_the_middle_and_turn() {
        let sizes = vec![(600., 800.); 5];
        let l = Layout::new(&sizes, Fit::At(0.5), 1, true, (1000., 700.), 0., 1.);
        assert_eq!((l.page(0)[2], l.page(0)[3]), (400., 300.));
        assert_eq!(l.page(0)[1], l.page(1)[1]);
        assert_eq!(l.page(1)[0] - l.page(0)[0] - l.page(0)[2], GAP);
        assert_eq!(l.between(0., 10.), 0..0);
        assert_eq!(l.nearest(900., 100.), 1);
        assert_eq!(l.nearest(100., 100.), 0);
    }

    #[test]
    fn a_point_turned_comes_back() {
        let size = (600., 800.);
        for turn in 0..4 {
            let b = turn_box([10., 20., 30., 60.], size, turn);
            assert!(b[0] < b[2] && b[1] < b[3]);
            let (x, y) = turn_back(((b[0] + b[2]) / 2., (b[1] + b[3]) / 2.), size, turn);
            assert_eq!((x, y), (20., 40.));
        }
    }

    #[test]
    fn a_step_of_the_zoom_goes_to_the_ends() {
        let (mut z, mut n) = (1.07, 0);
        while z < MOST {
            (z, n) = (step(z, true), n + 1);
        }
        assert!(n < 12);
        assert_eq!(step(1.07, false), 1.);
        assert_eq!(step(0.1, false), LEAST);
    }
}
