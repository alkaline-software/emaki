//! The shapes drawn by their corners: a star, a six-sided one, and a bubble with a point that goes where a person puts it.

use super::mark::{Kind, Mark, Spot};

/// How many steps a round corner of a bubble is in.
const STEPS: usize = 8;
/// How many corners a bubble has in all: its four round ones, and its point between two feet.
const BUBBLE: usize = 4 * (STEPS + 1) + 3;
/// How round a bubble's corners are, where its sides have the room.
const ROUND: f64 = 10.;

/// Corners round a middle, by how far out each is, the first at the top.
fn round(n: usize, far: impl Fn(usize) -> f64) -> Vec<Spot> {
    (0..n).map(|k| (std::f64::consts::TAU * k as f64 / n as f64).sin_cos()).enumerate().map(|(k, (s, c))| [s * far(k), c * far(k)]).collect()
}

/// Corners stretched to fill a box.
fn filling(all: Vec<Spot>, [x0, y0, x1, y1]: [f64; 4]) -> Vec<Spot> {
    let of = |n: usize| all.iter().fold((f64::MAX, f64::MIN), |b, p| (b.0.min(p[n]), b.1.max(p[n])));
    let ((a, b), (c, d)) = (of(0), of(1));
    all.iter().map(|p| [x0 + (p[0] - a) / (b - a) * (x1 - x0), y0 + (p[1] - c) / (d - c) * (y1 - y0)]).collect()
}

/// A star of five points.
pub fn star(of: [f64; 4]) -> Vec<Spot> {
    filling(round(10, |k| if k % 2 == 0 { 1. } else { 0.42 }), of)
}

/// Six sides, flat over and under.
pub fn hexagon(of: [f64; 4]) -> Vec<Spot> {
    filling(round(6, |_| 1.).into_iter().map(|[x, y]| [y, x]).collect(), of)
}

/// A bubble: a box with round corners, and a point that leaves it by the side it is nearest.
pub fn bubble([x0, y0, x1, y1]: [f64; 4], tip: Spot) -> Vec<Spot> {
    let (w, h) = (x1 - x0, y1 - y0);
    let r = ROUND.min(w / 4.).min(h / 4.).max(0.);
    let (dx, dy) = ((tip[0] - (x0 + x1) / 2.) / w.max(1e-6), (tip[1] - (y0 + y1) / 2.) / h.max(1e-6));
    // The side it leaves by, from the foot on round to the left.
    let side = if dy.abs() >= dx.abs() { if dy < 0. { 0 } else { 2 } } else if dx > 0. { 1 } else { 3 };
    let half = 9f64.min(w / 6.).min(h / 6.);
    let foot = |v: f64, a: f64, b: f64| v.clamp((a + r + half).min((a + b) / 2.), (b - r - half).max((a + b) / 2.));
    let point = match side {
        0 => (foot(tip[0], x0, x1), y0),
        1 => (x1, foot(tip[1], y0, y1)),
        2 => (foot(tip[0], x0, x1), y1),
        _ => (x0, foot(tip[1], y0, y1)),
    };
    let mut out = Vec::with_capacity(BUBBLE);
    let middles = [(x0 + r, y0 + r), (x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r)];
    for (n, (cx, cy)) in middles.into_iter().enumerate() {
        for k in 0..=STEPS {
            let (s, c) = (std::f64::consts::FRAC_PI_2 * (n as f64 + 2. + k as f64 / STEPS as f64)).sin_cos();
            out.push([cx + r * c, cy + r * s]);
        }
        if n == side {
            let (ax, ay) = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][side];
            out.extend([[point.0 - ax * half, point.1 - ay * half], tip, [point.0 + ax * half, point.1 + ay * half]]);
        }
    }
    out
}

/// The box of a bubble and its point, where a mark is one.
pub fn bubble_of(m: &Mark) -> Option<([f64; 4], Spot)> {
    let [line] = &m.strokes[..] else { return None };
    if m.kind != Kind::Polygon || line.len() != BUBBLE {
        return None;
    }
    // Its point stands after one of its four corners.
    (0..4).find_map(|side| {
        let at = (side + 1) * (STEPS + 1) + 1;
        let rest = line.iter().enumerate().filter(|(n, _)| *n != at).map(|(_, p)| p);
        let b = rest.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let tip = line[at];
        bubble(b, tip).iter().zip(line).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.2).then_some((b, tip))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_bubble_is_known_again_and_keeps_its_corners() {
        let body = [10., 40., 130., 100.];
        for tip in [[30., 5.], [200., 70.], [60., 160.], [-40., 60.]] {
            let mut m = Mark { strokes: Arc::new(vec![bubble(body, tip)]), ..Mark::new(1, Kind::Polygon) };
            m.bound();
            assert_eq!(bubble_of(&m).unwrap().1, tip);
            let [x0, y0, x1, y1] = m.rect;
            m.fit([x0, y0, x0 + 2. * (x1 - x0), y0 + 3. * (y1 - y0)]);
            let (now, _) = bubble_of(&m).expect("a bubble still");
            assert!((now[2] - now[0] - 240.).abs() < 0.5 && (now[3] - now[1] - 180.).abs() < 0.5, "{now:?}");
        }
        assert!(bubble_of(&Mark { strokes: Arc::new(vec![star(body)]), ..Mark::new(1, Kind::Polygon) }).is_none());
    }

    #[test]
    fn a_shape_fills_its_box() {
        for all in [star([10., 20., 110., 60.]), hexagon([10., 20., 110., 60.])] {
            let b = all.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            assert!(b.iter().zip([10., 20., 110., 60.]).all(|(a, b)| (a - b).abs() < 1e-9), "{b:?}");
        }
    }
}
