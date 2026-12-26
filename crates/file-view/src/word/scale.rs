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
    widest: f32,
    room: f32,
    beside: f32,
}

impl Scale {
    /// The pages in a room so wide and tall, `beside` more of the window at its left.
    pub(super) fn new(fit: Fit, free: f32, pages: &[Page], (room, tall): (f32, f32), beside: f32) -> Self {
        let most = size::wide(room);
        let mut own = Scales::new(fit, free, pages.iter().map(|p| (p.w, p.h)), (most, (tall - 2. * PAD).max(120.)), FULL);
        if fit == Fit::Width {
            own.usual = own.usual.min(ENDS.1 * FULL);
        }
        let widest = pages.iter().map(|p| own.of((p.w, p.h)) * p.w).fold(1., f32::max).min(most);
        Scale { usual: own.usual, own, widest, room, beside }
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

    /// Where a page begins in the room. All have one middle, that of the
    /// widest, and one wider than the room begins at its edge and is scrolled.
    pub(super) fn left(&self, page: &Page) -> f32 {
        let middle = size::left(self.room, self.beside, self.widest) + self.widest / 2.;
        (middle - self.size(page).0 / 2.).max(size::SIDE)
    }

    /// How far the pages' middle is from the window's.
    pub(super) fn aside(&self) -> f32 {
        size::aside(self.room, self.beside, self.widest)
    }

    /// Each page's top in the scrolled column.
    pub(super) fn tops(&self, pages: &[Page]) -> Vec<f32> {
        let mut y = PAD;
        pages
            .iter()
            .map(|p| {
                let top = y;
                y += self.size(p).1 + GAP;
                top
            })
            .collect()
    }

    /// How wide and tall all of the pages are, with the room round them.
    pub(super) fn whole(&self, pages: &[Page]) -> (f32, f32) {
        let (wide, tall) = pages.iter().map(|p| self.size(p)).fold((1., 0.), |a: (f32, f32), s| (a.0.max(s.0), a.1 + s.1 + GAP));
        (wide + 2. * size::SIDE, (tall - GAP).max(0.) + 2. * PAD)
    }

    /// Whether every page stands as large at another.
    pub(super) fn sizes_as(&self, other: &Scale) -> bool {
        self.own == other.own
    }

    /// Where a place of the column of pages is once they are at another
    /// scale: the same point of the same page. The room between two pages has
    /// one size at any zoom, so on a document's last pages a sum that scaled
    /// the whole column was off by screens.
    pub(super) fn held(&self, now: &Scale, pages: &[Page], (x, y): (f32, f32)) -> (f32, f32) {
        let (mut top, mut to) = (PAD, PAD);
        for (i, p) in pages.iter().enumerate() {
            let (was, is) = (self.of(p), now.of(p));
            let tall = p.h * was;
            if y < top + tall + GAP || i + 1 == pages.len() {
                let down = (y - top).clamp(0., tall);
                return (now.left(p) + (x - self.left(p)) / was * is, to + down / was * is + (y - top - down));
            }
            (top, to) = (top + tall + GAP, to + p.h * is + GAP);
        }
        (x, y)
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
        Scale::new(fit, f32::from(matches!(fit, Fit::At(_))), pages, (room, 700.), beside)
    }

    #[test]
    fn at_a_fit_every_page_is_whole_in_the_room_and_the_others_keep_their_size() {
        let mixed = pages(&[PORTRAIT, PORTRAIT, LANDSCAPE, ENVELOPE, PORTRAIT]);
        let plain = pages(&[PORTRAIT; 5]);
        for room in [320., 480., 610., 992., 1200., 3000.] {
            for beside in [0., 220.] {
                for fit in [Fit::Page, Fit::Width, Fit::Whole] {
                    let s = at(fit, &mixed, room, beside);
                    for p in &mixed {
                        assert!(s.left(p) >= size::SIDE - 0.01 && s.left(p) + s.size(p).0 <= room - size::SIDE + 0.1, "{fit:?} {room} {beside}: {} {:?}", s.left(p), s.size(p));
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
        assert_eq!((s.left(&mixed[1]), s.whole(&mixed).0), (size::SIDE, LANDSCAPE.0 * FULL + 2. * size::SIDE));
        // Let go of the width by a hand, a wide page goes there from where it was.
        let of = |free| Scale::new(Fit::At(1.), free, &mixed, (610., 700.), 0.).of(&mixed[1]);
        assert!(of(0.) < of(0.5) && of(0.5) < of(1.) && of(1.) == FULL);
    }

    #[test]
    fn pages_of_two_widths_have_one_middle() {
        let mixed = pages(&[PORTRAIT, LANDSCAPE, ENVELOPE]);
        for (fit, room, beside) in [(Fit::Page, 1200., 240.), (Fit::Page, 610., 0.), (Fit::Whole, 1400., 300.), (Fit::At(0.5), 900., 240.)] {
            let s = at(fit, &mixed, room, beside);
            let middle = |p: &Page| s.left(p) + s.size(p).0 / 2.;
            assert!(mixed.iter().all(|p| (middle(p) - middle(&mixed[0])).abs() < 0.1 && (middle(p) - (room - beside) / 2. - s.aside()).abs() < 0.1), "{fit:?}");
        }
    }

    #[test]
    fn a_zoom_holds_a_far_page_where_it_is() {
        let mut all = pages(&[PORTRAIT; 40]);
        all[7] = pages(&[LANDSCAPE]).remove(0);
        let (was, now) = (at(Fit::Page, &all, 610., 0.), at(Fit::At(1.5), &all, 610., 0.));
        for ix in [7, 30] {
            let (a, b) = ((was.tops(&all)[ix], was.of(&all[ix])), (now.tops(&all)[ix], now.of(&all[ix])));
            let (x, y) = was.held(&now, &all, (was.left(&all[ix]) + 100. * a.1, a.0 + 200. * a.1));
            assert!((y - (b.0 + 200. * b.1)).abs() < 0.1 && (x - (now.left(&all[ix]) + 100. * b.1)).abs() < 0.1, "{x} {y}");
        }
        // Between two pages, as far from the one over it.
        let gap = was.tops(&all)[31] - 4.;
        assert!((was.held(&now, &all, (0., gap)).1 - (now.tops(&all)[31] - 4.)).abs() < 0.1);
        assert!((was.whole(&all).1 - (was.tops(&all)[39] + was.size(&all[39]).1 + PAD)).abs() < 0.1);
    }
}
