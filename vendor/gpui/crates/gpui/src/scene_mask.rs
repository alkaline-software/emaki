//! What clips a primitive, as the shaders of an Apple system read it: a
//! rectangle, and one box with round corners. (Studio addition.)
//!
//! A clip was a rectangle alone, so whatever reached a round box's corner was
//! drawn square past its curve, and every place that did so covered the corner
//! in a color that had to be the ground's.

use crate::{Bounds, Corners, Pixels, ScaledPixels, Size, point, px};

/// The rectangle, and the round box: none where its corners are square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct SceneMask {
    pub bounds: Bounds<ScaledPixels>,
    pub round: Bounds<ScaledPixels>,
    pub radii: Corners<ScaledPixels>,
}

impl SceneMask {
    /// A rectangle alone.
    pub fn of(bounds: Bounds<ScaledPixels>) -> Self {
        Self { bounds, ..Self::default() }
    }

    /// The same round box, and another rectangle.
    pub fn within(self, bounds: Bounds<ScaledPixels>) -> Self {
        Self { bounds, ..self }
    }

    /// Cut by the innermost of `clips` that cuts any of what is `seen`: most of
    /// what a round box holds is by no corner of it, and is drawn as ever. What a
    /// kept view paints again has its own already, which may be of a box in it.
    pub(crate) fn cut_by(&mut self, clips: &[RoundClip], seen: &Bounds<ScaledPixels>) {
        if self.radii == Corners::default()
            && let Some(clip) = clips.iter().rev().find(|clip| clip.cuts(seen)) {
            (self.round, self.radii) = (clip.bounds, clip.radii);
        }
    }
}

/// A round box that clips what is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoundClip {
    pub bounds: Bounds<ScaledPixels>,
    pub radii: Corners<ScaledPixels>,
    /// How far down its upper corners reach, and how far up its lower ones.
    top: ScaledPixels,
    bottom: ScaledPixels,
}

impl RoundClip {
    fn new(bounds: Bounds<ScaledPixels>, radii: Corners<ScaledPixels>) -> Self {
        Self { bounds, radii, top: radii.top_left.max(radii.top_right), bottom: radii.bottom_left.max(radii.bottom_right) }
    }

    /// Asked of everything drawn, most of it words far from any corner: what is
    /// between the corners from top to bottom is let go at two comparisons.
    fn cuts(&self, seen: &Bounds<ScaledPixels>) -> bool {
        let (b, r) = (&self.bounds, &self.radii);
        let (over, under) = (seen.top() < b.top() + self.top, seen.bottom() > b.bottom() - self.bottom);
        if !over && !under {
            return false;
        }
        let near = |r: ScaledPixels, left: bool, top: bool| {
            r > ScaledPixels(0.)
                && (if top { seen.top() < b.top() + r } else { seen.bottom() > b.bottom() - r })
                && (if left { seen.left() < b.left() + r } else { seen.right() > b.right() - r })
        };
        (over && (near(r.top_left, true, true) || near(r.top_right, false, true))) || (under && (near(r.bottom_right, false, false) || near(r.bottom_left, true, false)))
    }
}

/// The box a round one clips its insides to: under half of its border, which is
/// drawn over them, and with none a hair past its own edge, so neither its
/// ground nor the page shows between the two as an arc.
pub(crate) fn round_clip(bounds: Bounds<Pixels>, radii: Corners<Pixels>, borders: [Pixels; 4], scale: f32) -> Option<RoundClip> {
    let [top, right, bottom, left] = borders;
    let radii = radii.clamp_radii_for_quad_size(bounds.size);
    if radii == Corners::default() || bounds.size == Size::default() {
        return None;
    }
    let hair = px(0.25 / scale.max(0.1));
    let inset = |w: Pixels| if w > px(0.) { w / 2. } else { -hair };
    let (t, r, b, l) = (inset(top), inset(right), inset(bottom), inset(left));
    let inner = Bounds::from_corners(point(bounds.left() + l, bounds.top() + t), point(bounds.right() - r, bounds.bottom() - b));
    let less = |radius: Pixels, a: Pixels, b: Pixels| if radius > px(0.) { (radius - a.max(b)).max(px(0.)) } else { px(0.) };
    let radii = Corners { top_left: less(radii.top_left, l, t), top_right: less(radii.top_right, r, t), bottom_right: less(radii.bottom_right, r, b), bottom_left: less(radii.bottom_left, l, b) };
    Some(RoundClip::new(inner.scale(scale), radii.scale(scale)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::size;

    fn at(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
        Bounds { origin: point(ScaledPixels(x), ScaledPixels(y)), size: size(ScaledPixels(w), ScaledPixels(h)) }
    }

    #[test]
    fn only_what_is_by_a_corner_is_cut_and_by_the_innermost_box_there() {
        let clip = |b, r| RoundClip::new(b, Corners::all(ScaledPixels(r)));
        let (outer, inner) = (clip(at(0., 0., 400., 400.), 20.), clip(at(0., 0., 100., 100.), 10.));
        // What is seen is always inside every box round it.
        let cut = |clips: &[RoundClip], seen| {
            let mut mask = SceneMask::of(seen);
            mask.cut_by(clips, &seen);
            let first = mask;
            mask.cut_by(&[outer], &seen);
            assert!(first.radii == Corners::default() || mask == first, "painted again as it was");
            first.radii.top_left.0
        };
        assert_eq!(cut(&[outer], at(0., 0., 400., 30.)), 20.);
        assert_eq!(cut(&[outer], at(0., 50., 400., 30.)), 0.);
        assert_eq!(cut(&[outer, inner], at(20., 20., 40., 40.)), 0.);
        assert_eq!(cut(&[outer, inner], at(0., 0., 100., 20.)), 10.);
        // By a corner of the outer and none of the inner.
        assert_eq!(cut(&[outer, inner], at(10., 11., 40., 40.)), 20.);
    }

    #[test]
    fn a_box_with_a_border_clips_under_it() {
        let b = Bounds { origin: point(px(10.), px(10.)), size: size(px(100.), px(50.)) };
        let clip = round_clip(b, Corners::all(px(8.)), [px(1.); 4], 2.).unwrap();
        assert_eq!((clip.bounds, clip.radii.top_left), (at(21., 21., 198., 98.), ScaledPixels(15.)));
        assert!(round_clip(b, Corners::default(), [px(1.); 4], 2.).is_none());
    }
}
