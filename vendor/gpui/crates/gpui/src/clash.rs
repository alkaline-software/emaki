//! What a debug build says of two things drawn in one place.
//! (Studio addition.)
//!
//! A plate that lights under the pointer inside another that is lit reads as
//! two layers of hover, and shows only while the pointer rests there.
//!
//! What reaches a round box's corner is drawn past its curve, unless the box
//! clips to it (`scene_mask.rs`, on an Apple system); and a scroll bar lies over whatever a list lets run under
//! it. Neither is seen while the list is short or the bar is out of sight.
//! Nor is a list that has no bar at all, which is told once it holds more than
//! it shows; one that has none on purpose says so (`scrolls_bare`).
//! Said on the standard error, once each, as they first happen.

use crate::{Bounds, Corners, ElementId, Hsla, Pixels, Point, px};
use std::{collections::{HashMap, HashSet}, fmt::Write as _};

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

/// How much of what lights a plate of it covers, at the least; and how much of
/// the outer one the inner may take and still be a thing on it.
const MOST: f32 = 0.6;

/// The grounds and edges drawn over most of something, each with its color.
type Look = Vec<(Hsla, Hsla)>;

/// Something under the pointer that lights, as this frame has it.
struct Light {
    place: String,
    bounds: Bounds<Pixels>,
    /// How far it has come, from 0 to 1.
    amount: f32,
    /// Whether its ground came with the pointer, where that is known (gpui's
    /// own `hover` style). Else it is seen by what it drew before.
    plate: Option<bool>,
}

/// How much more than it shows a box holds before it is asked for a bar, and
/// how large the box is: a hairline's worth is a rounding, and what is shorter
/// than a thumb is folded away.
const MORE: f32 = 2.;
const SEEN: f32 = 24.;

/// How long it goes without: what opens is short of its room as it does.
const WAIT: std::time::Duration = std::time::Duration::from_millis(400);

/// Something this frame drew that holds more than it shows.
struct Scroller {
    place: String,
    /// Where in the sources.
    at: String,
    bounds: Bounds<Pixels>,
    more: Point<Pixels>,
}

#[derive(Default)]
pub(crate) struct Clash {
    /// What scrolls in this frame, and each bar in it: whether it stands up,
    /// and the box it is of.
    scrollers: Vec<Scroller>,
    bars: Vec<(bool, Bounds<Pixels>)>,
    /// Since when each has had no bar.
    bare: HashMap<String, std::time::Instant>,
    within: Vec<Round>,
    said: HashSet<String>,
    /// What this frame drew with a ground or an edge.
    grounds: Vec<(Bounds<Pixels>, Hsla, Hsla)>,
    lights: Vec<Light>,
    /// How each light under the pointer looked when it was first seen there,
    /// and how far it had come: a frame is some way into a hover already.
    first: HashMap<String, (f32, Look)>,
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

fn area(b: &Bounds<Pixels>) -> f32 {
    f32::from(b.size.width) * f32::from(b.size.height)
}

/// Whether one box is in another, or as large.
fn inside(b: &Bounds<Pixels>, of: &Bounds<Pixels>) -> bool {
    let over = px(1.);
    b.left() >= of.left() - over && b.right() <= of.right() + over && b.top() >= of.top() - over && b.bottom() <= of.bottom() + over
}

impl Clash {
    /// Something is drawn in these colors.
    pub fn ground(&mut self, bounds: Bounds<Pixels>, ground: Hsla, edge: Hsla) {
        self.grounds.push((bounds, ground, edge));
    }

    /// Something that lights is under the pointer.
    pub fn light(&mut self, ids: &[ElementId], bounds: Bounds<Pixels>, amount: f32, plate: Option<bool>) {
        self.lights.push(Light { place: place(ids), bounds, amount, plate });
    }

    /// Something that scrolls is drawn, with so much more in it than it shows.
    pub fn scroller(&mut self, ids: &[ElementId], bounds: Bounds<Pixels>, seen: Bounds<Pixels>, more: Point<Pixels>, at: Option<&'static std::panic::Location<'static>>) {
        let more = Point::new(if seen.size.width > px(SEEN) { more.x } else { px(0.) }, if seen.size.height > px(SEEN) { more.y } else { px(0.) });
        if !seen.is_empty() && (more.x > px(MORE) || more.y > px(MORE)) {
            let at = at.map(|at| format!(" ({}:{})", at.file(), at.line())).unwrap_or_default();
            self.scrollers.push(Scroller { place: place(ids), at, bounds, more });
        }
    }

    /// A bar is drawn, seen or faded, of what is in this box.
    pub fn barred(&mut self, tall: bool, of: Bounds<Pixels>) {
        self.bars.push((tall, of));
    }

    /// What scrolls and has had no bar since it opened is told.
    fn unbarred(&mut self, now: std::time::Instant) {
        let (scrollers, bars) = (std::mem::take(&mut self.scrollers), std::mem::take(&mut self.bars));
        let near = |a: Pixels, b: Pixels| (a - b).abs() < px(3.);
        let mut left = HashMap::new();
        for s in &scrollers {
            let b = &s.bounds;
            for (tall, more) in [(true, s.more.y), (false, s.more.x)] {
                let has = |(up, of): &(bool, Bounds<Pixels>)| *up == tall && near(of.left(), b.left()) && near(of.right(), b.right()) && near(of.top(), b.top()) && near(of.bottom(), b.bottom());
                if more <= px(MORE) || bars.iter().any(has) {
                    continue;
                }
                let key = format!("bare{tall}{}{}", kind(&s.place), s.at);
                let since = *self.bare.get(&key).unwrap_or(&now);
                if now.saturating_duration_since(since) >= WAIT && self.said.insert(key.clone()) {
                    eprintln!(
                        "gpui: clash: this scrolls {} and shows no bar, in {}{}: {:?},{:?} {:?}x{:?}, {more:?} more",
                        if tall { "down" } else { "sideways" }, s.place, s.at, b.left(), b.top(), b.size.width, b.size.height
                    );
                }
                left.insert(key, since);
            }
        }
        self.bare = left;
    }

    /// The frame is drawn: a plate that came with the pointer, inside something
    /// else that did, is told.
    pub fn settle(&mut self) {
        self.unbarred(std::time::Instant::now());
        let grounds = std::mem::take(&mut self.grounds);
        let lights = std::mem::take(&mut self.lights);
        self.first.retain(|place, _| lights.iter().any(|l| l.place == *place));
        // What each has now: whether its ground is new, and whether anything of
        // it is another color than before.
        let mut lit: Vec<(&Light, bool, bool)> = Vec::new();
        for light in &lights {
            if let Some(plate) = light.plate {
                lit.push((light, plate, plate));
                continue;
            }
            let look: Look = grounds.iter().filter(|(b, ..)| inside(b, &light.bounds) && area(b) >= MOST * area(&light.bounds)).map(|(_, g, e)| (*g, *e)).collect();
            if light.amount <= 0.99 {
                self.first.entry(light.place.clone()).or_insert((light.amount, look));
            } else if let Some((at, first)) = self.first.get(&light.place).filter(|(at, _)| *at < 0.8) {
                // A wash that came with the pointer was there as far as the
                // light had come. What has a ground of its own at rest had it
                // whole, and only deepens it.
                let whole = |look: &Look| look.iter().map(|(g, _)| g.a).fold(0., f32::max);
                let now = whole(&look);
                lit.push((light, now > 0.03 && whole(first) < now * (at + 0.1), *first != look));
            }
        }
        for (inner, plate, _) in &lit {
            let on = lit.iter().find(|(outer, _, changed)| *changed && inside(&inner.bounds, &outer.bounds) && area(&inner.bounds) < MOST * area(&outer.bounds));
            if let (true, Some((outer, ..))) = (*plate, on)
                && self.said.insert(format!("lit{}", kind(&inner.place)))
            {
                let (i, o) = (inner.bounds, outer.bounds);
                eprintln!(
                    "gpui: clash: a plate lit under the pointer stands on another that is, in {}: {:?},{:?} {:?}x{:?} on {:?},{:?} {:?}x{:?}",
                    inner.place, i.left(), i.top(), i.size.width, i.size.height, o.left(), o.top(), o.size.width, o.size.height
                );
            }
        }
    }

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

    #[test]
    fn what_scrolls_with_no_bar_is_told() {
        let (list, now) = (b(0., 0., 200., 300.), std::time::Instant::now());
        let told = |more: Point<Pixels>, seen: Bounds<Pixels>, bar: Option<(bool, Bounds<Pixels>)>, after: std::time::Duration| {
            let mut clash = Clash::default();
            for at in [now, now + after] {
                clash.scroller(&["list".into()], list, seen, more, None);
                clash.bars.extend(bar);
                clash.unbarred(at);
            }
            clash.said.len()
        };
        let down = point(px(0.), px(80.));
        assert_eq!(told(down, list, None, WAIT), 1);
        assert_eq!(told(down, list, None, WAIT / 2), 0, "it may be opening");
        assert_eq!(told(down, list, Some((true, list)), WAIT), 0);
        assert_eq!(told(down, list, Some((false, list)), WAIT), 1, "a bar the other way");
        assert_eq!(told(down, list, Some((true, b(300., 0., 200., 300.))), WAIT), 1, "another list's bar");
        assert_eq!(told(point(px(80.), px(80.)), list, Some((true, list)), WAIT), 1);
        assert_eq!(told(point(px(0.), px(0.5)), list, None, WAIT), 0, "a rounding");
        assert_eq!(told(down, b(0., 0., 200., 4.), None, WAIT), 0, "folded away");
    }

    #[test]
    fn a_plate_lit_on_a_lit_plate_is_told() {
        let (row, button) = (b(0., 0., 200., 30.), b(170., 4., 22., 22.));
        let (none, wash, own) = (Hsla::default(), crate::black().opacity(0.1), crate::red());
        // A row whose ground lights, and a button on it, before and after the
        // pointer has rested there.
        let told = |before: Option<Hsla>, after: Option<Hsla>, given: Option<bool>| {
            let mut clash = Clash::default();
            // The first frame is some way into the hover.
            let part = |c: Hsla| if before.is_none() { c.opacity(0.4) } else { c };
            for (amount, on_row, on_button) in [(0.4, wash.opacity(0.4), before.or(after.map(part))), (1., wash, after)] {
                clash.ground(row, on_row, none);
                if let Some(ground) = on_button {
                    clash.ground(button, ground, none);
                }
                clash.light(&["row".into()], row, amount, None);
                clash.light(&["row".into(), "button".into()], button, amount, given);
                clash.settle();
            }
            clash.said.len()
        };
        assert_eq!(told(None, Some(wash), None), 1);
        assert_eq!(told(None, None, None), 0, "an icon that changes its ink alone");
        assert_eq!(told(Some(own), Some(own.opacity(0.8)), None), 0, "a color of its own, deepened");
        assert_eq!(told(None, Some(wash), Some(true)), 1, "gpui's own hover");
        assert_eq!(told(None, None, Some(false)), 0);
    }

    #[test]
    fn a_plate_on_a_ground_that_stays_is_no_clash() {
        let (band, button) = (b(0., 0., 200., 30.), b(170., 4., 22., 22.));
        let (gray, wash) = (crate::black().opacity(0.05), crate::black().opacity(0.1));
        let mut clash = Clash::default();
        for (amount, on_button) in [(0., Hsla::default()), (0.5, wash.opacity(0.5)), (1., wash)] {
            clash.ground(band, gray, gray);
            clash.ground(button, on_button, on_button);
            clash.light(&["band".into()], band, amount, None);
            clash.light(&["band".into(), "button".into()], button, amount, None);
            clash.settle();
        }
        assert!(clash.said.is_empty());
        assert!(clash.grounds.is_empty() && clash.lights.is_empty());
        clash.settle();
        assert!(clash.first.is_empty(), "nothing is kept of what the pointer has left");
    }
}
