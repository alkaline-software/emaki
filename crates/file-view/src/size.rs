//! How large a file is shown, one rule for every kind of file, and where a
//! page stands across the window.
//!
//! A file opens at `Fit::Page`: its page as wide as a page reads well
//! (`PAGE`), the same for a text, a Word document, a slide and a PDF, and
//! in a window with less room as wide as there is. The window drawn wider
//! or narrower takes it along. A size chosen by hand is `Fit::At`, and
//! nothing but another choice changes it. No size is kept with a file:
//! opened again, it is at `Page` again.
//!
//! A page stands in the middle of the window, under the tabs and the tools,
//! and the panel beside it coming out leaves it where it is for as long as
//! the two have room side by side. Where they do not, the page gives way by
//! as much as it has to, and the tools over it go with it (`aside`).

use std::time::{Duration, Instant};

use gpui::{Pixels, Point};

use crate::i18n::t;

/// The widest a page is by itself, in the window's points.
pub const PAGE: f32 = 960.;
/// A page's margin at each side of its words, where the page has no edge
/// drawn: a text's column is as wide as the words of a page would be.
const GUTTER: f32 = 32.;
/// The words of a text, at their widest.
pub const WORDS: f32 = PAGE - 2. * GUTTER;
/// The least room at each side of a page.
pub const SIDE: f32 = 16.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fit {
    /// As wide as a page is by itself, or as the room.
    #[default]
    Page,
    /// As wide as the room, however wide.
    Width,
    /// Whole in the room.
    Whole,
    /// So many times its own size.
    At(f32),
}

impl Fit {
    /// Chosen by hand, and nothing to do with the room.
    pub fn by_hand(self) -> bool {
        matches!(self, Fit::At(_))
    }

    /// The three that go with the window, by name; a size of its own by its
    /// percent. `whole` is what the file calls itself whole.
    pub fn words(self, percent: f32, whole: &'static str) -> String {
        match self {
            Fit::Page => t("Fit Page").into(),
            Fit::Width => t("Fit Width").into(),
            Fit::Whole => t(whole).into(),
            Fit::At(_) => said(percent),
        }
    }
}

/// A size as the strip and the menus say it.
pub fn said(percent: f32) -> String {
    format!("{}%", (percent * 100.).round())
}

/// How wide a page by itself is in this much room.
pub fn page(room: f32) -> f32 {
    wide(room).min(PAGE)
}

/// And one as wide as the room.
pub fn wide(room: f32) -> f32 {
    (room - 2. * SIDE).max(80.)
}

/// How large each page of a file with pages is drawn, in one place for every
/// kind: whatever turns a point of the window into a place on a page, or back,
/// asks for the page's own (`of`).
///
/// At a fit every page is whole in the room: one with no room at the size the
/// rest have is drawn just small enough, and the rest are as large as in a
/// file without it. At a size chosen by hand every page has that size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scales {
    /// How many points of the window a unit of a page of the common size is.
    pub(crate) usual: f32,
    /// The widest and the tallest a page stands at a fit.
    most: (f32, f32),
    /// How far the pages are let go of that (`Loose`).
    free: f32,
}

impl Scales {
    /// The pages of `sizes`, each with `room` for itself, `full` points a unit at 100%.
    pub(crate) fn new(fit: Fit, free: f32, sizes: impl Iterator<Item = (f32, f32)>, room: (f32, f32), full: f32) -> Self {
        let (mut w, mut h): (Vec<f32>, Vec<f32>) = sizes.unzip();
        // The size most pages have.
        let common = |v: &mut Vec<f32>| if v.is_empty() { 1. } else { let half = v.len() / 2; v.select_nth_unstable_by(half, f32::total_cmp).1.max(1.) };
        let (w, h) = (common(&mut w), common(&mut h));
        let usual = match fit {
            Fit::Page => room.0.min(PAGE) / w,
            Fit::Width => room.0 / w,
            Fit::Whole => (room.0 / w).min(room.1 / h),
            Fit::At(z) => z * full,
        };
        Scales { usual, most: (room.0, if fit == Fit::Whole { room.1 } else { f32::INFINITY }), free }
    }

    /// How many points of the window a unit of a page this large is.
    pub(crate) fn of(&self, (w, h): (f32, f32)) -> f32 {
        if self.free >= 1. {
            return self.usual;
        }
        let whole = self.usual.min(self.most.0 / w.max(1.)).min(self.most.1 / h.max(1.));
        whole + (self.usual - whole) * self.free
    }
}

/// How long the wide pages take from the room to the size the others have, or back, under a gesture: they are there before any is drawn again.
const LOOSE: Duration = Duration::from_millis(160);

/// How far the pages are let go of the room: 0 at a fit, 1 at a size chosen
/// by hand. A gesture takes them from one to the other over a moment, about
/// the pointer, and a press at once with the rest.
#[derive(Default)]
pub(crate) struct Loose {
    pub(crate) free: f32,
    /// From where, since when, and about which place of the window.
    way: Option<(f32, Instant, Point<Pixels>)>,
}

impl Loose {
    /// The size turned from one to another, `about` a place where a gesture turns it.
    pub(crate) fn turn(&mut self, was: Fit, to: Fit, about: Option<Point<Pixels>>) {
        let goal = f32::from(to.by_hand());
        self.way = about.and_then(|at| {
            let running = self.way.filter(|_| was.by_hand() == to.by_hand()).map(|(from, since, _)| (from, since, at));
            running.or_else(|| (self.free != goal).then(|| (self.free, Instant::now(), at)))
        });
        if self.way.is_none() {
            self.free = goal;
        }
    }

    /// A frame further on the way to a size: the place it goes about and whether it goes on, none where nothing is on its way.
    pub(crate) fn step(&mut self, fit: Fit) -> Option<(Point<Pixels>, bool)> {
        let (from, since, about) = self.way?;
        let (t, on) = crate::widgets::run(since, LOOSE);
        let goal = f32::from(fit.by_hand());
        self.free = if on { from + (goal - from) * t } else { goal };
        if !on {
            self.way = None;
        }
        Some((about, on))
    }
}

/// Where a page begins in its room, of which `beside` more of the window is
/// taken at the left: in the middle of the window, or as near it as leaves
/// it clear of what is beside it. One wider than the room begins at its
/// edge and is scrolled.
pub fn left(room: f32, beside: f32, page: f32) -> f32 {
    ((room - beside - page) / 2.).max(SIDE)
}

/// How far the middle of what shows of a page is from the window's.
pub fn aside(room: f32, beside: f32, page: f32) -> f32 {
    if page + 2. * SIDE >= room {
        return beside / 2.;
    }
    left(room, beside, page) + page / 2. - (room - beside) / 2.
}

/// The steps the zoom's keys and buttons take, those of a PDF apart.
const STEPS: [f32; 14] = [0.25, 0.5, 0.67, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 2., 3., 4., 6., 8.];

/// The next step from a size, or the one before, no farther than `ends`.
pub fn step(now: f32, closer: bool, ends: (f32, f32)) -> f32 {
    let to = if closer { STEPS.into_iter().find(|z| *z > now + 0.01) } else { STEPS.into_iter().rev().find(|z| *z < now - 0.01) };
    to.unwrap_or(if closer { ends.1 } else { ends.0 }).clamp(ends.0, ends.1)
}

/// What a zoom by hand holds at (`magnet.rs`), each with its size: the page
/// by itself, 100%, whole, and the room's width. Two all but alike are one,
/// or a gesture that has left the first would stop again at once.
pub fn notches(page: f32, whole: Option<f32>, wide: f32) -> Vec<(Fit, f32)> {
    let mut out = vec![(Fit::Page, page)];
    for (size, z) in [(Fit::At(1.), Some(1.)), (Fit::Whole, whole), (Fit::Width, Some(wide))] {
        let Some(z) = z else { continue };
        let apart = if size == Fit::At(1.) { 0.002 } else { 0.05 };
        if out.iter().all(|(_, n)| (z / n).ln().abs() > apart) {
            out.push((size, z));
        }
    }
    out
}

/// The size a gesture has come to, among those it holds at.
pub(crate) fn turned(to: crate::magnet::To, notches: &[(Fit, f32)]) -> Fit {
    match to {
        crate::magnet::To::Notch(ix) => notches[ix].0,
        crate::magnet::To::Size(z) => Fit::At(z),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_stops_growing_and_gives_way_with_the_window() {
        assert_eq!((page(3000.), page(992.), page(700.)), (PAGE, PAGE, 668.));
        assert_eq!(wide(3000.), 2968.);
    }

    #[test]
    fn a_page_stands_still_as_the_panel_comes_while_there_is_room() {
        let window = 2000.;
        let at = |beside: f32| beside + left(window - beside, beside, PAGE);
        assert_eq!(at(0.), 520.);
        assert!((0..=420).step_by(20).all(|b| at(b as f32) == 520. && aside(window - b as f32, b as f32, PAGE) == 0.));
        // With less, it is pushed by the panel and keeps clear of it.
        let narrow = 1200.;
        let room = narrow - 200.;
        let w = page(room);
        assert_eq!(left(room, 200., w), SIDE);
        let middle = 200. + SIDE + w / 2.;
        assert!((aside(room, 200., w) - (middle - narrow / 2.)).abs() < 0.01);
    }

    #[test]
    fn the_middle_never_jumps_as_a_page_outgrows_its_room() {
        for beside in [0., 150., 400.] {
            let room = 1000.;
            let edge = room - 2. * SIDE;
            assert!((aside(room, beside, edge - 0.01) - aside(room, beside, edge)).abs() < 0.02, "{beside}");
        }
    }

    #[test]
    fn a_zoom_holds_once_at_what_is_one_size() {
        let of = |n: Vec<(Fit, f32)>| n.into_iter().map(|n| n.0).collect::<Vec<_>>();
        assert_eq!(of(notches(1.2, None, 2.)), [Fit::Page, Fit::At(1.), Fit::Width]);
        assert_eq!(of(notches(1.2, None, 1.2)), [Fit::Page, Fit::At(1.)]);
        assert_eq!(of(notches(1., Some(0.7), 1.02)), [Fit::Page, Fit::Whole]);
    }

    #[test]
    fn the_steps_end_where_the_file_does() {
        assert_eq!((step(1., true, (0.25, 4.)), step(1.18, false, (0.25, 4.))), (1.1, 1.1));
        assert_eq!((step(4., true, (0.25, 4.)), step(0.25, false, (0.25, 4.))), (4., 0.25));
    }
}
