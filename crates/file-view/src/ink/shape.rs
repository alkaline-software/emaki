//! Ink to Shape: which shape a drawing means, told by its geometry alone. A line, an arrow, a rectangle, an ellipse, a triangle, a diamond; and none where it is none of these, for a drawing taken for the wrong thing is worse than one left as it was.

use std::sync::Arc;

use super::stroke::{far, to_way, Brush, Frame, Spot, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Triangle,
    Diamond,
}

impl Shape {
    /// What DrawingML calls it (`a:prstGeom`). An arrow is the line with a head at its end.
    pub fn preset(self) -> &'static str {
        match self {
            Shape::Line | Shape::Arrow => "line",
            Shape::Rectangle => "rect",
            Shape::Ellipse => "ellipse",
            Shape::Triangle => "triangle",
            Shape::Diamond => "diamond",
        }
    }
}

/// A shape found: where it is, and the brush its outline is drawn with.
#[derive(Clone, PartialEq, Debug)]
pub struct Shaped {
    pub shape: Shape,
    /// Its box before it is turned.
    pub frame: Frame,
    /// How far it is turned about the box's middle, in degrees by the clock.
    pub turn: f64,
    /// A line's ends, from the first drawn to the last: an arrow's head is at the second.
    pub ends: [Spot; 2],
    /// Where along its foot a triangle's top stands, from 0 to 1 (`adj`).
    pub apex: f64,
    pub brush: Arc<Brush>,
}

impl Shaped {
    /// Whether a line's box is turned over, sideways and top to bottom, for its ends to be where they are.
    pub fn flips(&self) -> (bool, bool) {
        (self.ends[1][0] < self.ends[0][0], self.ends[1][1] < self.ends[0][1])
    }
}

/// The strokes that are one shape together, each as its place in `all`: those that touch, or nearly do for their size.
pub fn groups(all: &[Stroke]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for n in 0..all.len() {
        let near = |k: &usize| {
            let (a, b) = (&all[n], &all[*k]);
            let by = a.long().max(b.long()) * 0.14;
            let ends = |s: &Stroke| [s.dots[0].at, s.dots[s.dots.len() - 1].at];
            if a.dots.is_empty() || b.dots.is_empty() || !a.frame().out(by).meets(&b.frame()) {
                return false;
            }
            ends(a).iter().any(|p| b.legs().any(|(x, y)| to_way(*p, x.at, y.at) < by)) || ends(b).iter().any(|p| a.legs().any(|(x, y)| to_way(*p, x.at, y.at) < by))
        };
        let (mut with, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|g| g.iter().any(near));
        out = rest;
        let mut one: Vec<usize> = with.drain(..).flatten().collect();
        one.push(n);
        one.sort_unstable();
        out.push(one);
    }
    out.sort();
    out
}

/// The shape these strokes together are.
pub fn found(strokes: &[Stroke]) -> Option<Shaped> {
    let ways: Vec<Vec<Spot>> = strokes.iter().filter(|s| s.long() > 1.).map(|s| even(&s.dots.iter().map(|d| d.at).collect::<Vec<_>>())).collect();
    let brush = strokes.iter().max_by(|a, b| a.long().total_cmp(&b.long()))?.brush.clone();
    let line = |shape, a: Spot, b: Spot| {
        let [a, b] = upright(a, b);
        Shaped { shape, frame: Frame::round([a, b]).unwrap_or_default(), turn: 0., ends: [a, b], apex: 0.5, brush: brush.clone() }
    };
    if ways.is_empty() {
        return None;
    }
    if let Some((a, b)) = arrow(&ways) {
        return Some(line(Shape::Arrow, a, b));
    }
    let way = chained(ways)?;
    let (first, last) = (way[0], way[way.len() - 1]);
    let size = Frame::round(way.iter().copied()).map(|f| f.wide().hypot(f.tall()))?;
    let long = length(&way);
    if size < 6. {
        return None;
    }
    let off = way.iter().map(|p| to_way(*p, first, last)).fold(0., f64::max);
    if far(first, last) > size * 0.85 && off < size * 0.09 && long < far(first, last) * 1.2 {
        return Some(line(Shape::Line, first, last));
    }
    // It comes back to where it began, or as good as.
    if far(first, last) > long * 0.17 {
        return None;
    }
    let ring = ringed(way);
    let area = area(&ring).abs();
    if area < size * size * 0.04 {
        return None;
    }
    let unit = area.sqrt();
    let corners = |count: usize| {
        let c = cornered(&ring, count);
        let off = mean(ring.iter().map(|p| (0..count).map(|k| to_way(*p, c[k], c[(k + 1) % count])).fold(f64::MAX, f64::min))) / unit;
        (c, off)
    };
    let (three, off3) = corners(3);
    let (four, off4) = corners(4);
    let (oval, off_o) = ovaled(&ring, unit);
    // One more corner always fits better, so it has to by enough to be meant.
    let best = [(off3, 3), (off4 + 0.02, 4), (off_o, 0)].into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    if best.0 > 0.075 {
        return None;
    }
    let shaped = |shape, frame, turn, apex| Shaped { shape, frame, turn, ends: [[0.; 2]; 2], apex, brush: brush.clone() };
    Some(match best.1 {
        3 => {
            let (frame, turn, apex) = triangle(&three);
            shaped(Shape::Triangle, frame, turn, apex)
        }
        4 => {
            let (shape, frame, turn) = four_sided(&four)?;
            shaped(shape, frame, turn, 0.5)
        }
        _ => shaped(Shape::Ellipse, oval.0, oval.1, 0.5),
    })
}

fn mean(all: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = all.fold((0., 0.), |(s, n), v| (s + v, n + 1.));
    sum / f64::max(count, 1.)
}

fn length(way: &[Spot]) -> f64 {
    way.windows(2).map(|w| far(w[0], w[1])).sum()
}

/// A way's points at even steps.
fn even(way: &[Spot]) -> Vec<Spot> {
    const COUNT: usize = 96;
    let step = length(way) / COUNT as f64;
    if step <= 0. {
        return way.to_vec();
    }
    let (mut out, mut due) = (vec![way[0]], step);
    for w in way.windows(2) {
        let long = far(w[0], w[1]);
        let mut at = 0.;
        while due <= long - at + 1e-9 && long > 0. {
            at += due;
            out.push([0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * (at / long).min(1.)));
            due = step;
        }
        due -= long - at;
    }
    out.push(way[way.len() - 1]);
    out
}

/// Strokes that follow one another as one way, whichever end of each comes next. None where one of them has no end near the way's.
fn chained(mut ways: Vec<Vec<Spot>>) -> Option<Vec<Spot>> {
    let all: f64 = ways.iter().map(|w| length(w)).sum();
    ways.sort_by(|a, b| length(a).total_cmp(&length(b)));
    let mut way = ways.pop()?;
    while !ways.is_empty() {
        let (tail, head) = (way[way.len() - 1], way[0]);
        let (n, gap, turned, before) = ways
            .iter()
            .enumerate()
            .flat_map(|(n, w)| {
                let (a, b) = (w[0], w[w.len() - 1]);
                [(n, far(tail, a), false, false), (n, far(tail, b), true, false), (n, far(head, b), false, true), (n, far(head, a), true, true)]
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        // A dab beside the rest says nothing.
        if length(&ways[n]) < all * 0.05 {
            ways.remove(n);
            continue;
        }
        if gap > all * 0.12 {
            return None;
        }
        let mut next = ways.remove(n);
        if turned {
            next.reverse();
        }
        if before {
            next.extend(way);
            way = next;
        } else {
            way.extend(next);
        }
    }
    Some(way)
}

/// A way that comes back to its beginning, closed: what runs past where it began is left off, and its steps are even again.
fn ringed(way: Vec<Spot>) -> Vec<Spot> {
    let n = way.len();
    let tenth = n / 7;
    let (mut best, mut at) = (f64::MAX, (0, n - 1));
    for a in 0..tenth.max(1) {
        for b in n - tenth.max(1)..n {
            let gap = far(way[a], way[b]) + (a + n - 1 - b) as f64 * 1e-3;
            if gap < best {
                (best, at) = (gap, (a, b));
            }
        }
    }
    let mut ring = way[at.0..=at.1].to_vec();
    ring.push(ring[0]);
    let mut ring = even(&ring);
    ring.pop();
    ring
}

fn area(ring: &[Spot]) -> f64 {
    (0..ring.len()).map(|n| (ring[n], ring[(n + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.
}

/// So many corners a ring turns at most: begun with all its points and the one that says least taken out over and over, then each side laid through the points along it and the corners put where the sides meet.
fn cornered(ring: &[Spot], count: usize) -> Vec<Spot> {
    let mut left: Vec<usize> = (0..ring.len()).collect();
    while left.len() > count {
        let n = left.len();
        let says = |k: usize| {
            let (a, b, c) = (ring[left[(k + n - 1) % n]], ring[left[k]], ring[left[(k + 1) % n]]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
        };
        let least = (0..n).min_by(|a, b| says(*a).total_cmp(&says(*b))).unwrap_or(0);
        left.remove(least);
    }
    let sides: Vec<Option<(Spot, Spot)>> = (0..count)
        .map(|k| {
            let (a, b) = (left[k], left[(k + 1) % count]);
            let span = (b + ring.len() - a) % ring.len();
            // Away from the corners, which a hand rounds.
            let (from, to) = (a + span / 6, a + span - span / 6);
            laid((from..=to).map(|n| ring[n % ring.len()]))
        })
        .collect();
    (0..count)
        .map(|k| {
            let was = ring[left[k]];
            let meet = sides[(k + count - 1) % count].zip(sides[k]).and_then(|(a, b)| met(a, b));
            meet.filter(|m| far(*m, was) < area(ring).abs().sqrt() * 0.4).unwrap_or(was)
        })
        .collect()
}

/// The line that goes best through places: one of them and its way.
fn laid(all: impl Iterator<Item = Spot> + Clone) -> Option<(Spot, Spot)> {
    let n = all.clone().count() as f64;
    if n < 3. {
        return None;
    }
    let sum = all.clone().fold([0.; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let at = [sum[0] / n, sum[1] / n];
    let (xx, yy, xy) = all.fold((0., 0., 0.), |(xx, yy, xy), p| {
        let (x, y) = (p[0] - at[0], p[1] - at[1]);
        (xx + x * x, yy + y * y, xy + x * y)
    });
    let (s, c) = (0.5 * (2. * xy).atan2(xx - yy)).sin_cos();
    Some((at, [c, s]))
}

fn met((p, r): (Spot, Spot), (q, s): (Spot, Spot)) -> Option<Spot> {
    let by = r[0] * s[1] - r[1] * s[0];
    let t = ((q[0] - p[0]) * s[1] - (q[1] - p[1]) * s[0]) / by;
    (by.abs() > 0.15).then(|| [p[0] + r[0] * t, p[1] + r[1] * t])
}

fn spun(p: Spot, round: Spot, by: f64) -> Spot {
    let (s, c) = by.to_radians().sin_cos();
    let (x, y) = (p[0] - round[0], p[1] - round[1]);
    [round[0] + x * c - y * s, round[1] + x * s + y * c]
}

/// The oval as large and as long as a ring, by how its room is spread, and how far the ring is from it.
fn ovaled(ring: &[Spot], unit: f64) -> ((Frame, f64), f64) {
    // The moments of all that is inside, in slices from the first point.
    let o = ring[0];
    let (mut a, mut mx, mut my, mut xx, mut yy, mut xy) = (0., 0., 0., 0., 0., 0.);
    for n in 0..ring.len() {
        let (p, q) = (ring[n], ring[(n + 1) % ring.len()]);
        let (x0, y0, x1, y1) = (p[0] - o[0], p[1] - o[1], q[0] - o[0], q[1] - o[1]);
        let c = x0 * y1 - x1 * y0;
        a += c / 2.;
        mx += (x0 + x1) * c / 6.;
        my += (y0 + y1) * c / 6.;
        xx += (x0 * x0 + x0 * x1 + x1 * x1) * c / 12.;
        yy += (y0 * y0 + y0 * y1 + y1 * y1) * c / 12.;
        xy += (x0 * y1 + 2. * x0 * y0 + 2. * x1 * y1 + x1 * y0) * c / 24.;
    }
    let (cx, cy) = (mx / a, my / a);
    let (xx, yy, xy) = (xx / a - cx * cx, yy / a - cy * cy, xy / a - cx * cy);
    let turn = 0.5 * (2. * xy).atan2(xx - yy);
    let root = ((xx - yy).powi(2) / 4. + xy * xy).sqrt();
    let (long, short) = (2. * ((xx + yy) / 2. + root).max(0.).sqrt(), 2. * ((xx + yy) / 2. - root).max(1e-9).sqrt());
    let middle = [o[0] + cx, o[1] + cy];
    let off = mean(ring.iter().map(|p| {
        let q = spun(*p, middle, -turn.to_degrees());
        let (x, y) = ((q[0] - middle[0]) / long, (q[1] - middle[1]) / short);
        let r = x.hypot(y).max(1e-6);
        far([x, y], [x / r, y / r]) * (long + short) / 2.
    })) / unit;
    // Lying or standing where it is as good as that, and a circle where it is as good as one.
    let (mut w, mut h, mut turn) = (long, short, turn.to_degrees());
    if short / long > 0.86 {
        let r = (long * short).sqrt();
        (w, h, turn) = (r, r, 0.);
    } else if turn.abs() < 14. || short / long > 0.75 && turn.abs() < 45. {
        turn = 0.;
    } else if turn.abs() > 76. || short / long > 0.75 {
        (w, h, turn) = (short, long, 0.);
    }
    ((Frame::new(middle[0] - w, middle[1] - h, middle[0] + w, middle[1] + h), turn), off)
}

/// A rectangle or a diamond by its four corners.
fn four_sided(c: &[Spot]) -> Option<(Shape, Frame, f64)> {
    let middle = [mean(c.iter().map(|p| p[0])), mean(c.iter().map(|p| p[1]))];
    let side = |k: usize| far(c[k], c[(k + 1) % 4]);
    let angle = |a: Spot, b: Spot| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    // How far a way is from lying or standing.
    let lies = |d: f64| {
        let d = d.rem_euclid(90.);
        if d > 45. { d - 90. } else { d }
    };
    let sharp = |k: usize| {
        let (a, b, d) = (c[(k + 3) % 4], c[k], c[(k + 1) % 4]);
        let (u, v) = ([a[0] - b[0], a[1] - b[1]], [d[0] - b[0], d[1] - b[1]]);
        ((u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-9)).clamp(-1., 1.).acos().to_degrees()
    };
    let corners: Vec<f64> = (0..4).map(sharp).collect();
    if corners.iter().any(|a| !(38. ..=142.).contains(a)) {
        return None;
    }
    let frame = Frame::round(c.iter().copied())?;
    let across = [lies(angle(c[0], c[2])), lies(angle(c[1], c[3]))];
    let sides: Vec<f64> = (0..4).map(|k| lies(angle(c[k], c[(k + 1) % 4]))).collect();
    let lying = mean(sides.iter().map(|d| d.abs()));
    if across.iter().all(|d| d.abs() < 17.) && lying > 17. {
        return Some((Shape::Diamond, frame, 0.));
    }
    if corners.iter().any(|a| (a - 90.).abs() > 28.) {
        return None;
    }
    // The way of its sides, a longer one saying more: four times an angle is the same for all four.
    let (sin, cos) = (0..4).map(|k| (4. * angle(c[k], c[(k + 1) % 4]).to_radians()).sin_cos()).zip((0..4).map(side)).fold((0., 0.), |(s, c), ((sin, cos), by)| (s + sin * by, c + cos * by));
    let turn = (sin.atan2(cos) / 4.).to_degrees();
    let turn = if turn.abs() < 11. { 0. } else { turn };
    let laid: Vec<Spot> = c.iter().map(|p| spun(*p, middle, -turn)).collect();
    // Each side where its two corners are between them.
    let mut xs: Vec<f64> = laid.iter().map(|p| p[0]).collect();
    let mut ys: Vec<f64> = laid.iter().map(|p| p[1]).collect();
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let (mut w, mut h) = ((xs[2] + xs[3] - xs[0] - xs[1]) / 4., (ys[2] + ys[3] - ys[0] - ys[1]) / 4.);
    if w.min(h) / w.max(h) > 0.9 {
        (w, h) = ((w + h) / 2., (w + h) / 2.);
    }
    let m = [(xs[0] + xs[1] + xs[2] + xs[3]) / 4., (ys[0] + ys[1] + ys[2] + ys[3]) / 4.];
    let m = spun(m, middle, turn);
    Some((Shape::Rectangle, Frame::new(m[0] - w, m[1] - h, m[0] + w, m[1] + h), turn))
}

/// A triangle's box, its turn, and where along its foot its top stands. Its foot is the side that lies, or the longest.
fn triangle(c: &[Spot]) -> (Frame, f64, f64) {
    let angle = |k: usize| (c[(k + 1) % 3][1] - c[k][1]).atan2(c[(k + 1) % 3][0] - c[k][0]).to_degrees();
    let lies = |k: usize| {
        let d = angle(k).rem_euclid(180.);
        d.min(180. - d)
    };
    let long = |k: usize| far(c[k], c[(k + 1) % 3]);
    // Where the top stands over the side, from its first end to its second.
    let over = |k: usize| {
        let (a, b, t) = (c[k], c[(k + 1) % 3], c[(k + 2) % 3]);
        ((t[0] - a[0]) * (b[0] - a[0]) + (t[1] - a[1]) * (b[1] - a[1])) / long(k).powi(2).max(1e-9)
    };
    let flat = (0..3).filter(|k| lies(*k) < 14. && (-0.06..=1.06).contains(&over(*k))).min_by(|a, b| lies(*a).total_cmp(&lies(*b)));
    let foot = flat.unwrap_or_else(|| (0..3).max_by(|a, b| long(*a).total_cmp(&long(*b))).unwrap_or(0));
    let (a, b, top) = (c[foot], c[(foot + 1) % 3], c[(foot + 2) % 3]);
    // Turned so that the foot lies and the top is over it.
    let mut turn = angle(foot);
    if spun(top, a, -turn)[1] > a[1] {
        turn += 180.;
    }
    let turn = (turn + 180.).rem_euclid(360.) - 180.;
    let snapped = (turn / 90.).round() * 90.;
    let turn = if (turn - snapped).abs() < 14. { snapped } else { turn };
    let laid = [a, b, top].map(|p| spun(p, [0., 0.], -turn));
    let f = Frame::round(laid).unwrap_or_default();
    let foot_y = (laid[0][1] + laid[1][1]) / 2.;
    let (x0, x1) = (laid[0][0].min(laid[1][0]), laid[0][0].max(laid[1][0]));
    let apex = ((laid[2][0] - x0) / (x1 - x0).max(1e-9)).clamp(0., 1.);
    let apex = if (apex - 0.5).abs() < 0.09 { 0.5 } else if apex < 0.07 { 0. } else if apex > 0.93 { 1. } else { apex };
    let m = spun([(x0 + x1) / 2., (f.y0 + foot_y) / 2.], [0., 0.], turn);
    let (w, h) = ((x1 - x0) / 2., (foot_y - f.y0) / 2.);
    (Frame::new(m[0] - w, m[1] - h, m[0] + w, m[1] + h), if turn == -180. { 180. } else { turn }, apex)
}

/// A line that all but lies or stands does.
fn upright(a: Spot, b: Spot) -> [Spot; 2] {
    let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
    let few = 4f64.to_radians().tan();
    let m = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
    if dy < dx * few {
        [[a[0], m[1]], [b[0], m[1]]]
    } else if dx < dy * few {
        [[m[0], a[1]], [m[0], b[1]]]
    } else {
        [a, b]
    }
}

/// An arrow: from where to where. A straight shaft, and at one of its ends two barbs, one to each side of it, going back: drawn apart, together, or in one movement with it.
fn arrow(ways: &[Vec<Spot>]) -> Option<(Spot, Spot)> {
    let bent = |w: &[Spot]| {
        let long = far(w[0], w[w.len() - 1]);
        w.iter().map(|p| to_way(*p, w[0], w[w.len() - 1])).fold(0., f64::max) / long.max(1e-9)
    };
    let headed = |tail: Spot, tip: Spot, rest: &[&[Spot]]| {
        let long = far(tail, tip);
        let (ux, uy) = ((tip[0] - tail[0]) / long, (tip[1] - tail[1]) / long);
        let (mut left, mut right) = (0f64, 0f64);
        for p in rest.iter().flat_map(|w| w.iter()) {
            let (dx, dy) = (p[0] - tip[0], p[1] - tip[1]);
            let (along, side) = (dx * ux + dy * uy, dy * ux - dx * uy);
            // All of it is by the tip, and no farther before it than a hand slips.
            if dx.hypot(dy) > long * 0.62 || along > long * 0.12 {
                return false;
            }
            if along < 0. {
                (left, right) = (left.max(side), right.max(-side));
            }
        }
        let (least, most) = (left.min(right), left.max(right));
        least > long * 0.05 && least > most * 0.35
    };
    let longest = (0..ways.len()).max_by(|a, b| length(&ways[*a]).total_cmp(&length(&ways[*b])))?;
    let shaft = &ways[longest];
    if ways.len() > 1 && ways.len() < 5 && bent(shaft) < 0.12 {
        let rest: Vec<&[Spot]> = ways.iter().enumerate().filter(|(n, _)| *n != longest).map(|(_, w)| w.as_slice()).collect();
        // Barbs that make a ring with the shaft are a triangle's sides, and those are as long as it.
        if rest.iter().all(|w| length(w) < length(shaft) * 1.2) {
            let (a, b) = (shaft[0], shaft[shaft.len() - 1]);
            for (tail, tip) in [(a, b), (b, a)] {
                if headed(tail, tip, &rest) {
                    return Some((tail, tip));
                }
            }
        }
    }
    if ways.len() == 1 {
        // The shaft goes as far as it is straight; what follows is the head.
        let w = shaft;
        let reach = w.iter().map(|p| far(w[0], *p)).fold(0., f64::max);
        let tips = (w.len() / 3..w.len() * 9 / 10).filter(|n| {
            let (tail, tip) = (w[0], w[*n]);
            far(tail, tip) > reach * 0.9 && bent(&w[..=*n]) < 0.07 && length(&w[..=*n]) < far(tail, tip) * 1.08 && headed(tail, tip, &[&w[*n..]])
        });
        return tips.max_by(|a, b| far(w[0], w[*a]).total_cmp(&far(w[0], w[*b]))).map(|n| (w[0], w[n]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::stroke::Dot;
    use super::*;

    /// Drawn by a hand that trembles, through these places.
    fn hand(all: &[Spot], shake: f64) -> Stroke {
        let mut seed = 7u32;
        let mut slip = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 16) as f64 / 65535. - 0.5) * 2. * shake
        };
        let dots = all.windows(2).flat_map(|w| (0..12).map(|k| k as f64 / 12.).map(|t| [0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t)).collect::<Vec<_>>()).chain(all.last().copied()).map(|p| Dot::new([p[0] + slip(), p[1] + slip()], 0.5)).collect();
        Stroke::new(Arc::new(Brush::default()), dots)
    }

    fn is(all: &[Stroke]) -> Option<Shape> {
        found(all).map(|s| s.shape)
    }

    fn round(cx: f64, cy: f64, rx: f64, ry: f64, turn: f64) -> Vec<Spot> {
        (0..=30).map(|n| n as f64 / 30. * 6.283).map(|a| spun([cx + rx * a.cos(), cy + ry * a.sin()], [cx, cy], turn)).collect()
    }

    #[test]
    fn each_shape_is_told() {
        assert_eq!(is(&[hand(&[[0., 0.], [100., 40.]], 1.)]), Some(Shape::Line));
        assert_eq!(is(&[hand(&[[0., 0.], [100., 3.], [98., 62.], [1., 60.], [2., 3.]], 1.)]), Some(Shape::Rectangle));
        assert_eq!(is(&[hand(&[[50., 0.], [100., 40.], [50., 80.], [0., 40.], [52., 2.]], 1.)]), Some(Shape::Diamond));
        assert_eq!(is(&[hand(&[[50., 0.], [100., 80.], [0., 82.], [48., 3.]], 1.)]), Some(Shape::Triangle));
        assert_eq!(is(&[hand(&round(0., 0., 60., 35., 0.), 1.)]), Some(Shape::Ellipse));
        assert_eq!(is(&[hand(&[[0., 0.], [100., 0.], [80., -15.], [100., 0.], [82., 14.]], 0.7)]), Some(Shape::Arrow));
        // Drawn in several movements, each its own way round.
        assert_eq!(is(&[hand(&[[0., 0.], [100., 0.]], 1.), hand(&[[98., 60.], [99., 2.]], 1.), hand(&[[2., 1.], [0., 61.], [97., 59.]], 1.)]), Some(Shape::Rectangle));
        assert_eq!(is(&[hand(&[[0., 0.], [100., 0.]], 0.7), hand(&[[80., -15.], [101., 0.], [82., 14.]], 0.7)]), Some(Shape::Arrow));
        assert_eq!(is(&[hand(&[[0., 0.], [100., 0.]], 0.7), hand(&[[101., 0.], [82., -14.]], 0.7), hand(&[[100., 1.], [80., 15.]], 0.7)]), Some(Shape::Arrow));
    }

    #[test]
    fn what_is_no_shape_is_let_be() {
        let wave: Vec<Spot> = (0..60).map(|n| [n as f64 * 3., (n as f64 * 0.4).sin() * 20.]).collect();
        assert_eq!(is(&[hand(&wave, 0.5)]), None);
        assert_eq!(is(&[hand(&[[0., 0.], [10., 60.], [20., 0.], [30., 60.], [40., 0.]], 0.5)]), None);
        assert_eq!(is(&[Stroke::new(Arc::new(Brush::default()), vec![Dot::new([0., 0.], 0.5)])]), None);
    }

    #[test]
    fn a_shape_is_where_it_was_drawn() {
        let s = found(&[hand(&[[10., 10.], [110., 12.], [109., 72.], [11., 70.], [10., 11.]], 0.5)]).unwrap();
        assert!(s.turn == 0. && (s.frame.x0 - 10.).abs() < 3. && (s.frame.y1 - 71.).abs() < 3., "{s:?}");
        let s = found(&[hand(&round(5., 6., 60., 25., 30.), 0.5)]).unwrap();
        assert!((s.turn - 30.).abs() < 3. && (s.frame.wide() - 120.).abs() < 4. && (s.frame.tall() - 50.).abs() < 4., "{s:?}");
        let s = found(&[hand(&round(5., 6., 30., 31., 0.), 0.5)]).unwrap();
        assert!((s.frame.wide() - s.frame.tall()).abs() < 1e-9, "a circle is one");
        // Standing on its top.
        let s = found(&[hand(&[[50., 80.], [100., 0.], [0., 2.], [48., 78.]], 0.5)]).unwrap();
        assert!(s.turn.abs() == 180. && s.apex == 0.5 && (s.frame.tall() - 79.).abs() < 5., "{s:?}");
        let s = found(&[hand(&[[100., 50.], [0., 0.]], 0.5)]).unwrap();
        assert_eq!(s.flips(), (true, true));
        let s = found(&[hand(&[[0., 0.], [100., 50.], [92., 32.], [100., 50.], [80., 52.]], 0.3)]).unwrap();
        assert!(s.shape == Shape::Arrow && far(s.ends[1], [100., 50.]) < 4., "{s:?}");
    }

    #[test]
    fn shapes_apart_are_each_their_own() {
        let all = [hand(&[[0., 0.], [100., 0.]], 0.5), hand(&round(300., 300., 40., 40., 0.), 0.5), hand(&[[80., -15.], [101., 0.], [82., 14.]], 0.5)];
        assert_eq!(groups(&all), [vec![0, 2], vec![1]]);
    }

    /// How many of what people drew are told, where the drawings are given (`INK_DRAWN`, a folder of Google's Quick, Draw! files): one line for each kind.
    #[test]
    #[ignore = "wants a folder of drawings"]
    fn drawings_of_people() {
        let folder = std::path::PathBuf::from(std::env::var("INK_DRAWN").unwrap());
        for name in ["circle", "square", "triangle", "line", "diamond"] {
            let text = std::fs::read_to_string(folder.join(format!("qd-{name}.ndjson"))).unwrap();
            let mut told = std::collections::BTreeMap::<String, usize>::new();
            let mut all = 0;
            for row in text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter(|v| v["recognized"] == true) {
                let strokes: Vec<Stroke> = row["drawing"].as_array().unwrap().iter().map(|s| {
                    let of = |k: usize| s[k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
                    Stroke::new(Arc::new(Brush::default()), of(0).into_iter().zip(of(1)).map(|(x, y)| Dot::new([x, y], 0.5)).collect())
                }).collect();
                all += 1;
                *told.entry(found(&strokes).map_or("nothing".into(), |s| format!("{:?}", s.shape))).or_default() += 1;
            }
            println!("{name}: {told:?} of {all}");
        }
    }
}
