//! A scroller pulled past its end by a finger, as a list of the system's is:
//! what goes on past the end draws the scroller after it, less the further it
//! goes; let go, it springs back; a fling that reaches the end goes past it by
//! its speed and comes back. gpui holds a scroller's offset to its ends at each
//! frame, so the scroller itself is moved, by `of`, where it is laid out. One a
//! router (`scroll.rs`), which tells it each step of a gesture.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use gpui::{px, Pixels, Point, ScrollEvent, ScrollHandle, ScrollSource, TouchPhase};

/// Which scroller: its width, its height and its left, which a pull does not
/// change.
type Key = (Pixels, Pixels, Pixels);

#[derive(Default)]
pub struct Stretches {
    now: RefCell<Option<Stretch>>,
    /// The finger of the gesture under way has lifted: what comes after is its
    /// fling.
    flung: Cell<bool>,
    /// The last event moved nothing, its scroller being at its end that way.
    spent: Cell<bool>,
}

struct Stretch {
    key: Key,
    /// How far the finger has gone past the end: down at the top above 0, up
    /// at the foot below.
    pull: f32,
    span: f32,
    back: Option<Back>,
}

#[derive(Clone, Copy)]
enum Back {
    /// Let go at `from` points out: it comes back as a spring does.
    Spring { since: Instant, from: f32 },
    /// A fling struck the end: out to `reach` and back.
    Bounce { since: Instant, reach: f32 },
}

/// How long a spring takes, in seconds, to come most of the way.
const SPRING: f32 = 0.11;

fn key_of(h: &ScrollHandle) -> Key {
    let b = h.bounds();
    (b.size.width, b.size.height, b.origin.x)
}

/// How far a scroller shows past its end for a finger `pull` past it: UIKit's
/// curve, less and less the further it goes, never more than the scroller's
/// height.
fn rubber(pull: f32, span: f32) -> f32 {
    let d = span.max(1.);
    (1. - 1. / (pull.abs() * 0.55 / d + 1.)) * d * pull.signum()
}

/// The finger's pull that `rubber` shows as `shown`.
fn unrubber(shown: f32, span: f32) -> f32 {
    let d = span.max(1.);
    let x = (shown.abs() / d).min(0.99);
    (x / (1. - x)) * d / 0.55 * shown.signum()
}

/// How many of its times (`SPRING`, `by` as long) a spring has come.
fn waits(since: Instant, by: f32) -> f32 {
    since.elapsed().as_secs_f32().max(0.) / SPRING / by
}

impl Stretch {
    /// How far it shows now.
    fn shown(&self) -> f32 {
        match self.back {
            None => rubber(self.pull, self.span),
            Some(Back::Spring { since, from }) => {
                let t = waits(since, 1.);
                from * (1. + t) * (-t).exp()
            }
            Some(Back::Bounce { since, reach }) => {
                let t = waits(since, 0.9);
                reach * t * (1. - t).exp()
            }
        }
    }

    fn over(&self) -> bool {
        let since = match self.back {
            Some(Back::Spring { since, .. } | Back::Bounce { since, .. }) => since,
            None => return false,
        };
        self.shown().abs() < 0.3 && since.elapsed().as_secs_f32() > SPRING * 2.
    }
}

impl Stretches {
    /// How far the scroller of `handle` is drawn past its end now: down at its
    /// top above 0, up at its foot below.
    pub fn of(&self, handle: &ScrollHandle) -> Pixels {
        let mut now = self.now.borrow_mut();
        let Some(st) = now.as_ref().filter(|st| st.key == key_of(handle)) else { return px(0.) };
        if st.over() {
            *now = None;
            return px(0.);
        }
        px(st.shown())
    }

    /// One is coming back: the window draws another frame while it is.
    pub fn moving(&self) -> bool {
        self.now.borrow().as_ref().is_some_and(|s| s.back.is_some())
    }

    /// Whether the last event asked its scroller to move and could not, the
    /// scroller standing at its end that way. A finger's fling goes on by
    /// gpui's own count for as long as its speed lasts, whether anything still
    /// moves or not, and a touch in that time is read as one that stops the
    /// fling, never a tap: a window ends a fling that is spent.
    pub fn spent(&self) -> bool {
        self.spent.get()
    }

    /// An event of a gesture, before it moves anything.
    pub fn hear(&self, e: &ScrollEvent) {
        self.spent.set(false);
        if e.source != ScrollSource::Touch {
            return;
        }
        match e.touch_phase {
            TouchPhase::Started => self.flung.set(false),
            TouchPhase::Ended | TouchPhase::Cancelled if !self.flung.replace(true) => self.let_go(),
            _ => {}
        }
    }

    /// The finger lifted: a stretch it held springs back.
    fn let_go(&self) {
        if let Some(st) = self.now.borrow_mut().as_mut().filter(|st| st.back.is_none()) {
            st.back = Some(Back::Spring { since: Instant::now(), from: rubber(st.pull, st.span) });
            st.pull = 0.;
        }
    }

    /// A gesture's step on a scroller that stands `was` down: what of `dy` its
    /// end does not take goes into the stretch, and what a stretch gives back
    /// first comes out of it. What is left moves the scroller. `begins` as the
    /// gesture begins.
    pub fn pull(&self, h: &ScrollHandle, was: Pixels, dy: Pixels, begins: bool) -> Pixels {
        if super::ON { px(self.pulled(key_of(h), f32::from(h.bounds().size.height), f32::from(h.max_offset().y), was.into(), dy.into(), begins)) } else { dy }
    }

    fn pulled(&self, key: Key, span: f32, most: f32, was: f32, mut dy: f32, begins: bool) -> f32 {
        let mut now = self.now.borrow_mut();
        // A new gesture takes hold of a stretch coming back where it is.
        if let Some(st) = now.as_mut().filter(|st| st.key == key && st.back.is_some() && begins) {
            st.pull = unrubber(st.shown(), span);
            st.back = None;
        }
        let y = was + dy;
        let past = if y > 0. { y } else if y < -most { y + most } else { 0. };
        // The fling's own steps: one that reaches past the end bounces there, by
        // how fast it came.
        if self.flung.get() {
            if past != 0. && now.as_ref().is_none_or(|st| st.back.is_none()) {
                let reach = (dy.abs() * 5.).clamp(10., (span * 0.12).max(10.)) * past.signum();
                *now = Some(Stretch { key, pull: 0., span, back: Some(Back::Bounce { since: Instant::now(), reach }) });
            }
            return dy;
        }
        if let Some(st) = now.as_mut().filter(|st| st.key == key && st.back.is_none()) {
            // A pull past an end gives way first to a step back toward it.
            let after = st.pull + dy;
            if st.pull != 0. && after.signum() != st.pull.signum() {
                *now = None;
                dy = after;
            } else {
                st.pull = after;
                dy = 0.;
            }
            return dy;
        }
        if past != 0. {
            *now = Some(Stretch { key, pull: past, span, back: None });
            return dy - past;
        }
        dy
    }

    /// The scroller has moved for an event that asked `delta` of it, from `was`
    /// to `is`. A finger that draws it past its end has not spent its gesture.
    pub fn moved(&self, delta: Point<Pixels>, was: Point<Pixels>, is: Point<Pixels>) {
        let held = !self.flung.get() && self.now.borrow().as_ref().is_some_and(|s| s.back.is_none());
        self.spent.set(!held && delta != Point::default() && was == is);
    }

    /// Nothing scrolls, and what was under way is over.
    pub fn stop(&self) {
        self.spent.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Key = (px(300.), px(600.), px(0.));

    fn pulled(s: &Stretches, was: f32, dy: f32, begins: bool) -> f32 {
        s.pulled(KEY, 600., 1000., was, dy, begins)
    }

    fn shown(s: &Stretches) -> f32 {
        s.now.borrow().as_ref().map_or(0., Stretch::shown)
    }

    #[test]
    fn a_pull_past_the_end_is_held_and_given_back() {
        let s = Stretches::default();
        // Twenty points with ten left to the top: ten scroll, ten stretch.
        assert_eq!(pulled(&s, -10., 20., true), 10.);
        assert_eq!(pulled(&s, 0., 90., false), 0.);
        let far = shown(&s);
        assert!(far > 30. && far < 100., "{far}");
        // Back toward the end it is the stretch that goes first.
        assert_eq!(pulled(&s, 0., -40., false), 0.);
        assert!(shown(&s) < far);
        assert_eq!(pulled(&s, 0., -70., false), -10.);
        assert_eq!(shown(&s), 0.);
    }

    #[test]
    fn let_go_it_springs_back_and_a_fling_bounces() {
        let s = Stretches::default();
        pulled(&s, -1000., -50., true);
        assert!(shown(&s) < 0. && !s.moving());
        s.let_go();
        assert!(s.moving());
        let s = Stretches::default();
        s.flung.set(true);
        assert_eq!(pulled(&s, -990., -30., false), -30.);
        assert!(s.moving());
    }

    #[test]
    fn a_gesture_at_the_end_is_spent_once_nothing_is_held() {
        let s = Stretches::default();
        let (up, at) = (Point::new(px(0.), px(-9.)), Point::new(px(0.), px(-1000.)));
        s.moved(up, at, at);
        assert!(s.spent());
        pulled(&s, -1000., -9., true);
        s.moved(up, at, at);
        assert!(!s.spent());
    }
}
