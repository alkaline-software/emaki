//! What a debug build says of two things drawn in one place.
//! (Studio addition.)
//!
//! What reaches a round box's corner is drawn past its curve, unless the box
//! clips to it (`scene_mask.rs`, on an Apple system); and a scroll bar lies over whatever a list lets run under
//! it. Neither is seen while the list is short or the bar is out of sight.
//! Said on the standard error, once each, as they first happen.

use crate::{Bounds, Corners, ElementId, Pixels, Point, px};
use std::{collections::HashSet, fmt::Write as _};

/// How far past a curve is seen.
const PAST: f32 = 0.9;

/// How much of a letter a bar may touch: the air at a letter's side.
const TOUCH: f32 = 1.5;

struct Round {
    bounds: Bounds<Pixels>,
    radii: Corners<Pixels>,
    /// It clips to its curves, and lets nothing past them.
    clips: bool,
    past: Option<(f32, &'static str, Bounds<Pixels>)>,
}

#[derive(Default)]
pub(crate) struct Clash {
    within: Vec<Round>,
    said: HashSet<String>,
}

fn place(ids: &[ElementId]) -> String {
    let mut place = String::new();
    for id in ids {
        let _ = write!(place, "/{id}");
    }
    place
}

/// The place with its numbers out, which all the rows of a list have alike.
fn kind(place: &str) -> String {
    place.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// The corners of a box, each with its name, which way it points and how round
/// it is.
fn corners(b: &Bounds<Pixels>, r: &Corners<Pixels>) -> [(&'static str, Point<Pixels>, f32, f32, Pixels); 4] {
    [
        ("top left", b.origin, -1., -1., r.top_left),
        ("top right", b.top_right(), 1., -1., r.top_right),
        ("bottom right", b.bottom_right(), 1., 1., r.bottom_right),
        ("bottom left", b.bottom_left(), -1., 1., r.bottom_left),
    ]
}

/// How far a corner so round stands past the curve of the one it is in.
fn beyond(at: Point<Pixels>, r: f32, near: Point<Pixels>, own: f32, (sx, sy): (f32, f32)) -> f32 {
    // Both curves' middles, and how far the one is beyond the other.
    let dx = sx * f32::from(near.x - at.x) + r - own;
    let dy = sy * f32::from(near.y - at.y) + r - own;
    if dx <= 0. || dy <= 0. { 0. } else { dx.hypot(dy) + own - r }
}

/// How far what is drawn (`seen` of a `whole` so round) stands past the curves
/// of a round box it is in, and at which.
fn past(round: &Bounds<Pixels>, radii: &Corners<Pixels>, seen: &Bounds<Pixels>, cut: &Corners<Pixels>, whole: &Bounds<Pixels>, own: &Corners<Pixels>) -> Option<(f32, &'static str)> {
    // What hangs over the box is a badge, a grip or a shadow, and means to.
    let over = px(1.);
    if seen.left() < round.left() - over || seen.right() > round.right() + over || seen.top() < round.top() - over || seen.bottom() > round.bottom() + over {
        return None;
    }
    let mut most: Option<(f32, &'static str)> = None;
    let of = corners(round, radii).into_iter().zip(corners(seen, cut)).zip(corners(whole, own));
    for (((name, at, sx, sy, r), (_, near, _, _, cut)), (_, far, _, _, own)) in of {
        if r < px(3.) {
            continue;
        }
        // What the clip left is inside both: its own curve and the clip.
        let by = beyond(at, r.into(), near, cut.into(), (sx, sy)).min(beyond(at, r.into(), far, own.into(), (sx, sy)));
        if by > PAST && most.is_none_or(|(m, _)| by > m) {
            most = Some((by, name));
        }
    }
    most
}

impl Clash {
    pub fn enter(&mut self, bounds: Bounds<Pixels>, radii: Corners<Pixels>, clips: bool) {
        self.within.push(Round { bounds, radii, clips, past: None });
    }

    pub fn leave(&mut self, ids: &[ElementId]) {
        let Some(round) = self.within.pop() else { return };
        let Some((by, corner, what)) = round.past else { return };
        if !self.said.insert(format!("round{}", kind(&place(ids)))) {
            return;
        }
        let (b, w) = (round.bounds, what);
        eprintln!(
            "gpui: clash: something square stands {by:.1} past the {corner} corner of a round box, in {}: box {:?},{:?} {:?}x{:?} round {:?}; what stands past it {:?},{:?} {:?}x{:?}",
            place(ids), b.left(), b.top(), b.size.width, b.size.height, round.radii.top_right, w.left(), w.top(), w.size.width, w.size.height
        );
    }

    /// Something with a color of its own is drawn.
    pub fn drawn(&mut self, bounds: Bounds<Pixels>, radii: Corners<Pixels>, seen: Bounds<Pixels>, ring: bool) {
        if ring {
            // What a box lays over its corners last covers what reached them.
            for round in &mut self.within {
                if bounds.left() <= round.bounds.left() && bounds.right() >= round.bounds.right() && bounds.top() <= round.bounds.top() && bounds.bottom() >= round.bounds.bottom() {
                    round.past = None;
                }
            }
            return;
        }
        if seen.is_empty() {
            return;
        }
        let radii = radii.clamp_radii_for_quad_size(bounds.size);
        // Where the clip cut it, it is square.
        let cut = |a: Pixels, b: Pixels| (a - b).abs() > px(0.6);
        let (l, r) = (cut(bounds.left(), seen.left()), cut(bounds.right(), seen.right()));
        let (t, b) = (cut(bounds.top(), seen.top()), cut(bounds.bottom(), seen.bottom()));
        let keep = |cut: bool, r: Pixels| if cut { px(0.) } else { r };
        let own = Corners {
            top_left: keep(l || t, radii.top_left),
            top_right: keep(r || t, radii.top_right),
            bottom_right: keep(r || b, radii.bottom_right),
            bottom_left: keep(l || b, radii.bottom_left),
        };
        // One clip cuts what is drawn, the innermost it stands past, and leaves
        // it as round as itself for the boxes further out.
        let (mut bounds, mut radii, mut own, mut free) = (bounds, radii, own, true);
        for round in self.within.iter_mut().rev().take(4) {
            let over = past(&round.bounds, &round.radii, &seen, &own, &bounds, &radii);
            if round.clips && free && over.is_some() {
                (bounds, radii, own, free) = (round.bounds, round.radii, round.radii, false);
                continue;
            }
            if let Some((by, corner)) = over
                && round.past.is_none_or(|(m, ..)| by > m)
            {
                round.past = Some((by, corner, seen));
            }
        }
    }

    /// A scroll bar's column, the room it scrolls, and the letters and
    /// pictures drawn before it, each with its clip.
    pub fn bar(&mut self, ids: &[ElementId], column: Bounds<Pixels>, room: Bounds<Pixels>, drawn: impl Iterator<Item = (Bounds<Pixels>, Bounds<Pixels>)>) {
        let key = format!("bar{}", kind(&place(ids)));
        if self.said.contains(&key) {
            return;
        }
        let tall = column.size.height > column.size.width;
        let mut under: Vec<Bounds<Pixels>> = Vec::new();
        for (bounds, mask) in drawn {
            // Only what is in the room it scrolls: a wider clip is of a page
            // behind it.
            if mask.left() < room.left() - px(1.) || mask.right() > room.right() + px(1.) || mask.top() < room.top() - px(1.) || mask.bottom() > room.bottom() + px(1.) {
                continue;
            }
            let both = bounds.intersect(&mask).intersect(&column);
            let across = if tall { both.size.width } else { both.size.height };
            if !both.is_empty() && across > px(TOUCH) {
                under.push(bounds);
            }
        }
        if let Some(b) = under.first() {
            self.said.insert(key);
            eprintln!(
                "gpui: clash: a scroll bar lies over {} letters or pictures, in {}: bar {:?},{:?} {:?}x{:?}; the first {:?},{:?} {:?}x{:?}",
                under.len(), place(ids), column.left(), column.top(), column.size.width, column.size.height, b.left(), b.top(), b.size.width, b.size.height
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{point, size};

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn a_square_in_a_round_corner_is_told() {
        let (card, r) = (b(0., 0., 200., 100.), Corners::all(px(18.)));
        let square = Corners::all(px(0.));
        let told = |seen: &Bounds<Pixels>, own: &Corners<Pixels>| past(&card, &r, seen, own, seen, own);
        assert_eq!(told(&b(1., 1., 198., 30.), &square).unwrap().1, "top left");
        assert!(told(&b(1., 1., 198., 30.), &Corners::all(px(17.))).is_none(), "as round as the card, less its border");
        assert!(told(&b(1., 40., 198., 20.), &square).is_none(), "clear of the corners");
        assert!(told(&b(8., 8., 60., 20.), &Corners::all(px(10.))).is_none(), "round by its inset");
        assert!(told(&b(188., 1., 8., 98.), &Corners::all(px(4.))).is_some(), "a bar the whole height of it");
        assert!(told(&b(188., 14., 8., 72.), &Corners::all(px(4.))).is_none());
        assert!(told(&b(190., -4., 14., 14.), &Corners::all(px(7.))).is_none(), "a badge hangs over");
    }

    #[test]
    fn what_covers_the_corners_answers_for_them() {
        let mut clash = Clash::default();
        let square = Corners::all(px(0.));
        clash.enter(b(0., 0., 200., 100.), Corners::all(px(18.)), false);
        clash.drawn(b(0., 0., 200., 300.), square, b(0., 0., 200., 100.), false);
        assert!(clash.within[0].past.is_some());
        clash.drawn(b(-18., -18., 236., 136.), Corners::all(px(36.)), b(0., 0., 200., 100.), true);
        assert!(clash.within[0].past.is_none());
        // The box's own edge, drawn again inside its border.
        clash.drawn(b(0., 0., 200., 100.), Corners::all(px(18.)), b(1., 1., 198., 98.), false);
        assert!(clash.within[0].past.is_none());
        // A strip cut from a rounder box is as round as the box it is of.
        clash.drawn(b(0., 0., 60., 100.), Corners::all(px(18.)), b(0., 0., 4., 100.), false);
        assert!(clash.within[0].past.is_none());
    }

    #[test]
    fn a_box_that_clips_answers_for_its_own_corners_and_not_for_the_next_ones() {
        let square = Corners::all(px(0.));
        let mut clash = Clash::default();
        clash.enter(b(0., 0., 200., 100.), Corners::all(px(18.)), true);
        clash.drawn(b(0., 0., 200., 300.), square, b(0., 0., 200., 100.), false);
        assert!(clash.within[0].past.is_none());
        // One less round in its corner: what is cut to that stands past this.
        clash.enter(b(0., 0., 100., 100.), Corners::all(px(6.)), true);
        clash.drawn(b(0., 0., 100., 300.), square, b(0., 0., 100., 100.), false);
        assert!(clash.within[1].past.is_none() && clash.within[0].past.is_some());
    }
}
