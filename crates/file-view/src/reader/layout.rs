//! Where the pages stand under one another at a zoom, and what of them a
//! view shows: counting alone, with nothing of the window in it.
//!
//! After Darkline's (<https://github.com/anomalyco/darkline>),
//! `crates/view-core/src/layout.rs`, Copyright (c) 2026 Anomaly, MIT OR
//! Apache-2.0. Heights are in `f64`: a thousand pages at 1600% are past
//! where an `f32` has a whole point left.

use std::ops::Range;

use crate::size::{self, Fit, Scales};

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
    /// How many points a unit of a page of the common size is: the percent,
    /// and what the zoom's steps go by. A page's own is `zoom`.
    pub(crate) usual: f32,
    zooms: Vec<f32>,
    /// Each page's left, top, width and height.
    pages: Vec<[f64; 4]>,
    /// Each page's row: where it begins and ends. Never less down the list.
    rows: Vec<(f64, f64)>,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// How wide the widest row of pages is.
    pub(crate) row: f64,
}

impl Layout {
    /// The pages with nothing on its way.
    #[cfg(test)]
    pub(crate) fn new(sizes: &[(f32, f32)], how: Fit, turn: u8, two: bool, room: (f32, f32), beside: f32, scale: f32) -> Self {
        Self::on_the_way(sizes, (how, how.by_hand().into()), turn, two, room, beside, scale)
    }

    /// How large each page is. Two by two the pages meet in the middle, so
    /// each side of it is a room of its own: by the widest pair, a page wider
    /// than its half of that went past the view's edge, where nothing
    /// scrolled to it.
    fn scales(sizes: &[(f32, f32)], (how, free): (Fit, f32), turn: u8, two: bool, room: (f32, f32)) -> Scales {
        let wide = size::wide(room.0);
        let own = (if two { (wide - GAP as f32) / 2. } else { wide }, (room.1 - 2. * GAP as f32).max(80.));
        Scales::new(how, free, sizes.iter().map(|s| turned(*s, turn)), own, 1.)
    }

    /// What is drawn is drawn at a 256th of a size; on the same steps a pixel
    /// drawn is a pixel shown. At a fit never past the room by a step's rounding.
    fn stepped(zoom: f32, by_hand: bool, scale: f32) -> f32 {
        let zoom = zoom.clamp(LEAST, MOST) * scale;
        (if by_hand { super::tiles::steps(zoom) } else { ((zoom * 256.) as u32).max(1) }) as f32 / 256. / scale
    }

    /// The size a fit gives a page of the common size, for the notches a zoom holds at.
    pub(crate) fn usual_at(sizes: &[(f32, f32)], how: Fit, turn: u8, two: bool, room: (f32, f32), scale: f32) -> f32 {
        Self::stepped(Self::scales(sizes, (how, 0.), turn, two, room).usual, how.by_hand(), scale)
    }

    /// The pages of `sizes` in a room that has `beside` more of the window
    /// at its left, one under another or two by two, at a screen of `scale`
    /// pixels a point. With the size goes how far the wide pages are let go of
    /// the room (`size::Loose`).
    pub(crate) fn on_the_way(sizes: &[(f32, f32)], (how, free): (Fit, f32), turn: u8, two: bool, room: (f32, f32), beside: f32, scale: f32) -> Self {
        let (rw, rh) = (room.0 as f64, room.1 as f64);
        let side = size::SIDE as f64;
        let between = if two { GAP } else { 0. };
        let own = Self::scales(sizes, (how, free), turn, two, room);
        let zooms: Vec<f32> = sizes.iter().map(|s| own.of(turned(*s, turn))).map(|z| Self::stepped(z, how.by_hand() && z == own.usual, scale)).collect();
        let usual = Self::stepped(own.usual, how.by_hand(), scale);
        let snap = |v: f64| (v * scale as f64).round() / scale as f64;
        let n = if two { 2 } else { 1 };
        let widest = sizes.iter().zip(&zooms).map(|(s, z)| turned(*s, turn).0 as f64 * *z as f64).fold(1., f64::max);
        let row_w = widest * n as f64 + between;
        let width = rw.max(row_w + 2. * side);
        // The rows' middle: the window's, for as long as they are clear of
        // what is beside them (`size.rs`).
        let middle = if row_w + 2. * side < rw { size::left(room.0, beside, row_w as f32) as f64 + row_w / 2. } else { width / 2. };
        let mut out = Layout { usual, width, row: row_w, ..Default::default() };
        let mut y = GAP;
        for (row, zooms) in sizes.chunks(n).zip(zooms.chunks(n)) {
            let sizes: Vec<(f64, f64)> = row.iter().zip(zooms).map(|(s, z)| (turned(*s, turn), *z as f64)).map(|((w, h), z)| (w as f64 * z, h as f64 * z)).collect();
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
        out.zooms = zooms;
        out
    }

    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    /// How many points a unit of this page is. Whatever turns a point of the
    /// view into a place on a page, or back, asks this.
    pub(crate) fn zoom(&self, page: usize) -> f32 {
        self.zooms.get(page).copied().unwrap_or(self.usual)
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
        assert!((l.zoom(0) - 1.).abs() < 0.01);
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
    }

    /// One wide page among many is whole in the room itself, and the rest are as large as in a file without it.
    #[test]
    fn a_page_wider_than_the_room_has_a_size_of_its_own() {
        let mixed = [(612., 792.), (612., 792.), (792., 612.), (612., 792.), (300., 400.), (612., 792.), (2000., 2600.)];
        let plain = [(612., 792.); 7];
        for (room, two) in [(480., false), (640., false), (1000., false), (2000., false), (1000., true), (2400., true)] {
            for how in [Fit::Page, Fit::Width, Fit::Whole] {
                for turn in 0..4 {
                    let of = |sizes: &[(f32, f32)]| Layout::new(sizes, how, turn, two, (room, 800.), 0., 2.);
                    let (l, without) = (of(&mixed), of(&plain));
                    assert!(l.zoom(0) == without.zoom(0) && l.zoom(0) == l.usual && l.zoom(4) == l.usual, "{how:?} {room} {turn}");
                    assert!((0..7).map(|ix| l.page(ix)).all(|[left, _, w, _]| left >= size::SIDE as f64 - 1. && left + w <= (room - size::SIDE + 1.) as f64), "{how:?} {room} {turn}");
                    assert!(l.width <= room as f64 + 0.5 && (how != Fit::Whole || l.page(6)[3] <= 800. - 2. * GAP + 1.));
                    assert_eq!(Layout::usual_at(&mixed, how, turn, two, (room, 800.), 2.), l.usual);
                }
            }
        }
        // By hand they have one, and the widest is gone to sideways.
        let l = Layout::new(&mixed, Fit::At(1.), 0, false, (640., 800.), 0., 2.);
        assert!((0..7).all(|ix| l.zoom(ix) == 1.) && l.width == 2000. + 2. * size::SIDE as f64);
        let way = |free| Layout::on_the_way(&mixed, (Fit::At(1.), free), 0, false, (640., 800.), 0., 2.).zoom(6);
        assert!(way(0.) < way(0.5) && way(0.5) < way(1.));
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
