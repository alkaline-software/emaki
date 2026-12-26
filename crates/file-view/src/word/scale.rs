//! How large each page is drawn, and where it stands in the room.
//!
//! A page's own size is `size::Scales`'s, the same for a PDF: at a fit every
//! page is whole in the width of the room, and at a size chosen by hand all
//! have one. Whatever turns a point of the window into a place of the
//! document, or back, asks for it by the page (`Scale::of`).

use wordcraft_layout::Page;

use super::{ENDS, FULL, GAP, PAD};
use crate::size::{self, Fit, Scales};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scale {
    /// How many points of the window a point of a page as wide as most are is.
    pub(super) usual: f32,
    own: Scales,
    /// The widest page as it is drawn, or the room's width where that is less.
    page: f32,
    /// The widest row of them.
    widest: f32,
    room: f32,
    beside: f32,
    /// How many stand side by side, and what is between two.
    across: usize,
    gap: f32,
}

/// How the pages are laid out in their room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Laid {
    /// One under another.
    #[default]
    Column,
    /// As many side by side as have room, two at least where the size is one that fits.
    Many,
    /// One long sheet, its words as wide as the room at the size it is seen (Web Layout, Draft,
    /// Outline): the layout has it in strips.
    Sheet,
}

impl Scale {
    /// The pages in a room so wide and tall, `beside` more of the window at its left.
    pub(super) fn new(fit: Fit, free: f32, pages: &[Page], (room, tall): (f32, f32), beside: f32, laid: Laid) -> Self {
        let most = size::wide(room);
        let high = (tall - 2. * PAD).max(120.);
        let scales = |fit, wide| Scales::new(fit, free, pages.iter().map(|p| (p.w, p.h)), (wide, high), FULL);
        let widest = |own: &Scales, most: f32| pages.iter().map(|p| own.of((p.w, p.h)) * p.w).fold(1., f32::max).min(most);
        // Side by side each has the room of a page of the size most are, a wide one drawn as wide as that.
        let common = { let mut w: Vec<f32> = pages.iter().map(|p| p.w).collect(); let half = w.len() / 2; if w.is_empty() { 1. } else { *w.select_nth_unstable_by(half, f32::total_cmp).1 } };
        let half = ((most - GAP) / 2.).max(60.);
        let (mut own, mut across) = match (laid, fit) {
            (Laid::Many, _) => {
                let usual = match fit {
                    Fit::Page | Fit::Width => scales(fit, half).usual,
                    _ => scales(fit, most).usual,
                };
                let across = (((most + GAP) / (common * usual + GAP) + 0.001) as usize).max(1);
                let (usual, across) = if across < 2 && fit == Fit::Whole { (scales(fit, half).usual, 2) } else { (usual, across) };
                (Scales::new(Fit::At(usual / FULL), 0., pages.iter().map(|p| (p.w, p.h)), (common * usual, f32::INFINITY), FULL), across)
            }
            (Laid::Sheet, _) => (scales(if fit.by_hand() { fit } else { Fit::At(1.) }, most), 1),
            _ => (scales(fit, most), 1),
        };
        if fit == Fit::Width && laid == Laid::Column {
            own.usual = own.usual.min(ENDS.1 * FULL);
        }
        across = across.min(pages.len().max(1));
        let page = if laid == Laid::Many { common * own.usual } else { widest(&own, most) };
        let row = page * across as f32 + GAP * (across - 1) as f32;
        Scale { usual: own.usual, own, page, widest: row.min(most), room, beside, across, gap: if laid == Laid::Sheet { 0. } else { GAP } }
    }

    /// How wide a sheet's words are, points of a page, for it to fill the room.
    pub(super) fn sheet_width(&self) -> f32 {
        size::wide(self.room) / self.usual.max(0.05)
    }

    /// How many points of the window a point of this page is.
    pub(super) fn of(&self, page: &Page) -> f32 {
        self.own.of((page.w, page.h))
    }

    /// How large a page stands.
    pub(super) fn size(&self, page: &Page) -> (f32, f32) {
        let z = self.of(page);
        (page.w * z, page.h * z)
    }

    /// The pages that stand in one row with this one.
    pub(super) fn row(&self, ix: usize, all: usize) -> std::ops::Range<usize> {
        let first = ix - ix % self.across;
        first..(first + self.across).min(all)
    }

    /// Where a page begins in the room. All have one middle, that of the
    /// widest, and one wider than the room begins at its edge and is scrolled.
    /// Side by side, each stands in the middle of its column.
    pub(super) fn left(&self, pages: &[Page], ix: usize) -> f32 {
        let Some(page) = pages.get(ix) else { return size::SIDE };
        let start = size::left(self.room, self.beside, self.widest);
        let middle = start + (ix % self.across) as f32 * (self.page + GAP) + self.page / 2.;
        (middle - self.size(page).0 / 2.).max(size::SIDE)
    }

    /// How far the pages' middle is from the window's.
    pub(super) fn aside(&self) -> f32 {
        size::aside(self.room, self.beside, self.widest)
    }

    /// Each row's top and how tall it is.
    fn rows<'a>(&'a self, pages: &'a [Page]) -> impl Iterator<Item = (f32, f32)> + 'a {
        let mut y = PAD;
        pages.chunks(self.across).map(move |row| {
            let (top, tall) = (y, row.iter().map(|p| self.size(p).1).fold(0., f32::max));
            y += tall + self.gap;
            (top, tall)
        })
    }

    /// Each page's top in the scrolled column.
    pub(super) fn tops(&self, pages: &[Page]) -> Vec<f32> {
        self.rows(pages).zip(pages.chunks(self.across)).flat_map(|((top, _), row)| std::iter::repeat_n(top, row.len())).collect()
    }

    /// How wide and tall all of the pages are, with the room round them.
    pub(super) fn whole(&self, pages: &[Page]) -> (f32, f32) {
        let own = pages.iter().map(|p| self.size(p).0).fold(1., f32::max);
        let wide = if self.across > 1 { self.widest } else { own };
        let foot = self.rows(pages).last().map_or(PAD, |(top, tall)| top + tall);
        (wide + 2. * size::SIDE, foot + PAD)
    }

    /// Whether every page stands as large at another, and where it did.
    pub(super) fn sizes_as(&self, other: &Scale) -> bool {
        self.own == other.own && self.across == other.across && self.gap == other.gap
    }

    /// Where a place of the column of pages is once they are at another
    /// scale: the same point of the same page. The room between two pages has
    /// one size at any zoom, so on a document's last pages a sum that scaled
    /// the whole column was off by screens.
    pub(super) fn held(&self, now: &Scale, pages: &[Page], (x, y): (f32, f32)) -> (f32, f32) {
        let (tops, to) = (self.tops(pages), now.tops(pages));
        let Some(last) = tops.iter().rposition(|top| *top <= y).or((!pages.is_empty()).then_some(0)) else { return (x, y) };
        // Of a row's pages, the one the place is on or nearest to.
        let away = |ix: &usize| { let l = self.left(pages, *ix); (l - x).max(x - l - self.size(&pages[*ix]).0).max(0.) };
        let ix = self.row(last, pages.len()).min_by(|a, b| away(a).total_cmp(&away(b))).unwrap_or(last);
        let p = &pages[ix];
        let (was, is) = (self.of(p), now.of(p));
        let down = (y - tops[ix]).clamp(0., p.h * was);
        (now.left(pages, ix) + (x - self.left(pages, ix)) / was * is, to[ix] + down / was * is + (y - tops[ix] - down))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTRAIT: (f32, f32) = (595., 842.);
    const LANDSCAPE: (f32, f32) = (842., 595.);
    const ENVELOPE: (f32, f32) = (312., 624.);

    fn pages(sizes: &[(f32, f32)]) -> Vec<Page> {
        sizes.iter().map(|(w, h)| Page { w: *w, h: *h, ..Default::default() }).collect()
    }

    fn at(fit: Fit, pages: &[Page], room: f32, beside: f32) -> Scale {
        Scale::new(fit, f32::from(matches!(fit, Fit::At(_))), pages, (room, 700.), beside, Laid::Column)
    }

    #[test]
    fn at_a_fit_every_page_is_whole_in_the_room_and_the_others_keep_their_size() {
        let mixed = pages(&[PORTRAIT, PORTRAIT, LANDSCAPE, ENVELOPE, PORTRAIT]);
        let plain = pages(&[PORTRAIT; 5]);
        for room in [320., 480., 610., 992., 1200., 3000.] {
            for beside in [0., 220.] {
                for fit in [Fit::Page, Fit::Width, Fit::Whole] {
                    let s = at(fit, &mixed, room, beside);
                    for (ix, p) in mixed.iter().enumerate() {
                        assert!(s.left(&mixed, ix) >= size::SIDE - 0.01 && s.left(&mixed, ix) + s.size(p).0 <= room - size::SIDE + 0.1, "{fit:?} {room} {beside}: {} {:?}", s.left(&mixed, ix), s.size(p));
                    }
                    assert!(s.whole(&mixed).0 <= room + 0.1);
                    assert_eq!(s.of(&mixed[0]), at(fit, &plain, room, beside).of(&plain[0]));
                    assert_eq!(s.of(&mixed[3]), s.usual);
                }
            }
        }
        // With room for it a wide page is as large as the rest, as the PDF reader has it.
        let s = at(Fit::Page, &mixed, 3000., 0.);
        assert_eq!((s.size(&mixed[0]).0, s.of(&mixed[2])), (size::PAGE, s.usual));
        // Begun with its landscape page, a document is the same.
        let turned = pages(&[LANDSCAPE, PORTRAIT, PORTRAIT]);
        let s = at(Fit::Page, &turned, 610., 0.);
        assert!((s.size(&turned[0]).0 - 578.).abs() < 0.1 && (s.size(&turned[1]).0 - 578.).abs() < 0.1);
    }

    #[test]
    fn by_hand_every_page_has_one_size_and_is_scrolled_to() {
        let mixed = pages(&[PORTRAIT, LANDSCAPE, PORTRAIT]);
        let s = at(Fit::At(1.), &mixed, 610., 0.);
        assert!(mixed.iter().all(|p| s.of(p) == FULL));
        assert_eq!((s.left(&mixed, 1), s.whole(&mixed).0), (size::SIDE, LANDSCAPE.0 * FULL + 2. * size::SIDE));
        // Let go of the width by a hand, a wide page goes there from where it was.
        let of = |free| Scale::new(Fit::At(1.), free, &mixed, (610., 700.), 0., Laid::Column).of(&mixed[1]);
        assert!(of(0.) < of(0.5) && of(0.5) < of(1.) && of(1.) == FULL);
    }

    #[test]
    fn pages_of_two_widths_have_one_middle() {
        let mixed = pages(&[PORTRAIT, LANDSCAPE, ENVELOPE]);
        for (fit, room, beside) in [(Fit::Page, 1200., 240.), (Fit::Page, 610., 0.), (Fit::Whole, 1400., 300.), (Fit::At(0.5), 900., 240.)] {
            let s = at(fit, &mixed, room, beside);
            let middle = |ix: usize| s.left(&mixed, ix) + s.size(&mixed[ix]).0 / 2.;
            assert!((0..3).all(|p| (middle(p) - middle(0)).abs() < 0.1 && (middle(p) - (room - beside) / 2. - s.aside()).abs() < 0.1), "{fit:?}");
        }
    }

    #[test]
    fn a_zoom_holds_a_far_page_where_it_is() {
        let mut all = pages(&[PORTRAIT; 40]);
        all[7] = pages(&[LANDSCAPE]).remove(0);
        let (was, now) = (at(Fit::Page, &all, 610., 0.), at(Fit::At(1.5), &all, 610., 0.));
        for ix in [7, 30] {
            let (a, b) = ((was.tops(&all)[ix], was.of(&all[ix])), (now.tops(&all)[ix], now.of(&all[ix])));
            let (x, y) = was.held(&now, &all, (was.left(&all, ix) + 100. * a.1, a.0 + 200. * a.1));
            assert!((y - (b.0 + 200. * b.1)).abs() < 0.1 && (x - (now.left(&all, ix) + 100. * b.1)).abs() < 0.1, "{x} {y}");
        }
        // Between two pages, as far from the one over it.
        let gap = was.tops(&all)[31] - 4.;
        assert!((was.held(&now, &all, (0., gap)).1 - (now.tops(&all)[31] - 4.)).abs() < 0.1);
        assert!((was.whole(&all).1 - (was.tops(&all)[39] + was.size(&all[39]).1 + PAD)).abs() < 0.1);
    }

    #[test]
    fn many_pages_stand_side_by_side_and_hold_their_place() {
        let all = pages(&[PORTRAIT; 7]);
        let many = |fit, room| Scale::new(fit, f32::from(matches!(fit, Fit::At(_))), &all, (room, 900.), 0., Laid::Many);
        // Two fill the room, and whole ones stand as many as there is room for.
        let s = many(Fit::Width, 1300.);
        assert!((s.left(&all, 1) + s.size(&all[1]).0 - (1300. - size::SIDE)).abs() < 0.1 && s.left(&all, 0) == s.left(&all, 2));
        assert!((s.left(&all, 1) - s.left(&all, 0) - s.size(&all[0]).0 - GAP).abs() < 0.1);
        assert_eq!(s.tops(&all)[..4], [PAD, PAD, PAD + s.size(&all[0]).1 + GAP, PAD + s.size(&all[0]).1 + GAP]);
        assert_eq!((s.row(3, 7), s.row(6, 7)), (2..4, 6..7));
        assert_eq!(many(Fit::Whole, 2000.).across, 3);
        assert!(many(Fit::Whole, 700.).across == 2 && many(Fit::At(1.), 700.).across == 1);
        // A zoom holds the page the pointer is on, not the first of its row.
        let to = many(Fit::At(0.5), 1300.);
        let (x, y) = (s.left(&all, 3) + 50. * s.usual, s.tops(&all)[3] + 100. * s.usual);
        let (nx, ny) = s.held(&to, &all, (x, y));
        assert!((nx - to.left(&all, 3) - 50. * to.usual).abs() < 0.1 && (ny - to.tops(&all)[3] - 100. * to.usual).abs() < 0.1);
    }

    #[test]
    fn a_sheet_has_no_gaps_and_fills_the_room() {
        let strips = pages(&[(700., 1300.), (700., 1250.)]);
        let s = Scale::new(Fit::Page, 0., &strips, (1000., 800.), 0., Laid::Sheet);
        assert_eq!((s.usual, s.tops(&strips)[1]), (FULL, PAD + 1300. * FULL));
        assert!((s.sheet_width() * s.usual - size::wide(1000.)).abs() < 0.1);
    }
}
