//! The sizes a zoom holds at. A pinch or ⌘ and the wheel goes through every
//! size there is, and the two a person wants, 100% and the width of the
//! room, were a hair's breadth among them. Here each is a notch: a zoom
//! that comes near one is drawn onto it, one that would go past it stops on
//! it, and it takes a little more of the same gesture to leave. It leaves
//! from the notch itself, so nothing is skipped and nothing jumps, and a
//! hand on a trackpad feels a tap as it lands.
//!
//! What is counted is the gesture's own way, in the logarithm of the size:
//! a notch is as wide at 50% as at 400%. A new gesture begun on a notch
//! leaves it at once, since whoever begins one there means to.

use std::time::{Duration, Instant};

use gpui::{px, ScrollWheelEvent};

/// How near a zoom comes to a notch before it is drawn onto it: 3%.
const DRAWN: f32 = 0.03;
/// How much more of the gesture it takes to leave.
const HOLD: f32 = 0.10;
/// The most one event goes: a mouse's wheel turned hard passes no notch
/// without stopping on it, and is not at the other end in one turn.
const MOST: f32 = 0.18;
/// An event this long after the last begins another gesture.
const REST: Duration = Duration::from_millis(260);
/// How far the wheel is turned for a size e times as large.
const WHEEL: f32 = 220.;

/// How far a wheel's event goes, as `Magnet::turn` counts.
pub(crate) fn by_wheel(e: &ScrollWheelEvent) -> f32 {
    f32::from(e.delta.pixel_delta(px(20.)).y) / WHEEL
}

/// How far a pinch's event goes.
pub(crate) fn by_pinch(delta: f32) -> f32 {
    (1. + delta).max(0.2).ln()
}

/// Where an event of a gesture took the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum To {
    /// To a size of no name.
    Size(f32),
    /// Onto a notch, by its place among those given.
    Notch(usize),
}

#[derive(Default)]
pub(crate) struct Magnet {
    /// The size the gesture has come to, finer than what is drawn.
    at: f32,
    /// The notch it is on, and how far it has been turned there.
    held: Option<(f32, f32)>,
    last: Option<Instant>,
}

impl Magnet {
    /// One event of a gesture that turns a zoom standing at `now` by `by`,
    /// among `notches`, between `least` and `most`.
    pub(crate) fn turn(&mut self, now: f32, by: f32, notches: &[f32], (least, most): (f32, f32)) -> To {
        let (to, landed) = self.turn_at(now, by, notches, (least, most), Instant::now());
        if landed {
            crate::sys::tap();
        }
        to
    }

    /// The same at a time given, and whether it has just come onto a notch.
    fn turn_at(&mut self, now: f32, by: f32, notches: &[f32], (least, most): (f32, f32), time: Instant) -> (To, bool) {
        let by = by.clamp(-MOST, MOST);
        let fresh = self.last.is_none_or(|at| time.saturating_duration_since(at) > REST);
        // Something else set another size since.
        let moved = self.at <= 0. || (now / self.at).ln().abs() > 0.02;
        if fresh || moved {
            (self.at, self.held) = (now, None);
        }
        self.last = Some(time);
        let near = |a: f32, b: f32| (a / b).ln().abs() < 0.001;
        let which = |size: f32| notches.iter().position(|n| near(*n, size));
        let mut by = by;
        if let Some((notch, spent)) = self.held {
            let Some(ix) = which(notch) else {
                // The room changed under the gesture.
                self.held = None;
                return (To::Size(self.at), false);
            };
            let spent = spent + by;
            if spent.abs() <= HOLD {
                self.held = Some((notch, spent));
                return (To::Notch(ix), false);
            }
            self.held = None;
            self.at = notch;
            by = spent - HOLD.copysign(spent);
        }
        if by == 0. {
            return (which(self.at).map_or(To::Size(self.at), To::Notch), false);
        }
        let to = self.at * by.exp();
        // The first notch on the way, or one it has come near. The one it
        // is leaving is behind it.
        let ahead = notches.iter().enumerate().filter(|(_, n)| **n >= least && **n <= most).filter_map(|(ix, n)| {
            let far = (n / self.at).ln() * by.signum();
            (far > 0.001 && far <= by.abs() + DRAWN).then_some((ix, far))
        });
        if let Some((ix, _)) = ahead.min_by(|a, b| a.1.total_cmp(&b.1)) {
            self.at = notches[ix];
            self.held = Some((self.at, 0.));
            return (To::Notch(ix), true);
        }
        self.at = to.clamp(least, most);
        (To::Size(self.at), false)
    }
}

#[cfg(test)]
mod tests {
    use super::{Magnet, To, DRAWN, HOLD, REST};
    use std::time::{Duration, Instant};

    const ENDS: (f32, f32) = (0.25, 4.);

    /// A gesture of many small events from `from`, and every size it was at.
    fn pinch(magnet: &mut Magnet, from: f32, by: f32, times: usize, notches: &[f32], start: Instant) -> Vec<To> {
        let mut now = from;
        (0..times)
            .map(|n| {
                let (to, _) = magnet.turn_at(now, by, notches, ENDS, start + Duration::from_millis(8) * n as u32);
                now = match to {
                    To::Size(z) => z,
                    To::Notch(ix) => notches[ix],
                };
                to
            })
            .collect()
    }

    #[test]
    fn a_zoom_stops_on_the_notch_and_leaves_it_with_no_jump() {
        let seen = pinch(&mut Magnet::default(), 0.8, 0.01, 60, &[1., 1.6], Instant::now());
        let held = seen.iter().filter(|t| **t == To::Notch(0)).count();
        assert!((10..=12).contains(&held), "{held}");
        // Coming on, it is drawn by no more than its reach; leaving, by a step.
        let on = seen.iter().position(|t| *t == To::Notch(0)).unwrap();
        let To::Size(before) = seen[on - 1] else { panic!() };
        let To::Size(after) = seen[on + held] else { panic!() };
        assert!((1. / before).ln() <= DRAWN + 0.011 && after > 1. && after < 1.011, "{before} {after}");
        assert!(matches!(seen.last(), Some(To::Size(z)) if *z > 1.2));
    }

    #[test]
    fn a_wheel_turned_hard_stops_on_every_notch() {
        let seen = pinch(&mut Magnet::default(), 0.7, 3., 8, &[1., 1.6], Instant::now());
        assert!(seen.contains(&To::Notch(0)) && seen.contains(&To::Notch(1)));
        let down = pinch(&mut Magnet::default(), 2., -3., 9, &[1., 1.6], Instant::now());
        assert!(down.contains(&To::Notch(0)) && down.contains(&To::Notch(1)));
    }

    #[test]
    fn a_new_gesture_leaves_a_notch_at_once() {
        let mut magnet = Magnet::default();
        let start = Instant::now();
        assert_eq!(magnet.turn_at(0.99, 0.01, &[1.], ENDS, start).0, To::Notch(0));
        assert_eq!(magnet.turn_at(1., 0.01, &[1.], ENDS, start + Duration::from_millis(8)).0, To::Notch(0));
        let (to, _) = magnet.turn_at(1., 0.01, &[1.], ENDS, start + REST * 2);
        assert!(matches!(to, To::Size(z) if z > 1. && z < 1.02));
    }

    #[test]
    fn turned_back_it_lands_again_and_a_size_set_elsewhere_is_begun_from() {
        let mut magnet = Magnet::default();
        let start = Instant::now();
        magnet.turn_at(0.99, 0.01, &[1.], ENDS, start);
        let (out, _) = magnet.turn_at(1., HOLD + 0.02, &[1.], ENDS, start);
        let To::Size(out) = out else { panic!() };
        assert_eq!(magnet.turn_at(out, -0.01, &[1.], ENDS, start), (To::Notch(0), true));
        let (to, _) = magnet.turn_at(3., 0.05, &[1.], ENDS, start);
        assert!(matches!(to, To::Size(z) if z > 3.));
        assert_eq!(magnet.turn_at(4., 0.05, &[1.], ENDS, start + REST * 2).0, To::Size(4.));
    }
}
