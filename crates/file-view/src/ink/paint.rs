//! Ink drawn: a hand's movement made into a stroke, a stroke into outlines for the window, and strokes into a picture, which is what shows of ink at rest and what a file has beside its InkML for a program that knows none.
//!
//! Both are the same shape. The window fills outlines (`outlines`); the picture asks at each pixel how far it is from the way the brush went (`picture`), so no seam and no hole comes of a stroke that crosses itself.

use file_core::signatures::{evened_out, outline, turns};
use gpui::{point, px, Bounds, FillOptions, FillRule, Hsla, PathBuilder, PathStyle, Pixels, Point, Rgba, Window};

use super::stroke::{far, rgb, to_way, Brush, Dot, Effect, Frame, Spot, Stroke, NEW};

/// Where the pen was, in points of the page, and how hard it was pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raw {
    pub at: Spot,
    pub press: f32,
}

/// How far off the line between its neighbors a point is that is still left out, on the screen: too little to be seen, and as fine as a file's units are.
const FINE: f64 = 0.06;

/// A hand's movement as the points of a stroke: evened out, joined by a curve and taken down to those the curve needs. `zoom` is how many points of the screen one of the page's is, for a tremble is the hand's and not the page's.
pub fn made(raw: &[Raw], zoom: f64) -> Vec<Dot> {
    let zoom = zoom.max(0.01);
    let mut all: Vec<Raw> = Vec::with_capacity(raw.len());
    for r in raw {
        if all.last().is_none_or(|l| far(l.at, r.at) * zoom > 0.4) {
            all.push(*r);
        }
    }
    if all.len() < 2 {
        return all.first().map(|r| Dot::new(r.at, r.press)).into_iter().collect();
    }
    let line: Vec<Spot> = all.iter().map(|r| r.at.map(|v| v * zoom)).collect();
    let press: Vec<f32> = (0..all.len()).map(|n| [n.saturating_sub(1), n, (n + 1).min(all.len() - 1)].iter().map(|k| all[*k].press).sum::<f32>() / 3.).collect();
    let mut dots = vec![Dot::new(line[0], press[0])];
    // From one sharp turn to the next is a way of its own, or its curve would run past the point of the turn.
    let (sharp, last) = (turns(&line), line.len() - 1);
    let mut from = 0;
    for to in (1..=last).filter(|n| sharp[*n] || *n == last) {
        let run = evened_out(line[from..=to].to_vec(), &vec![false; to - from + 1]);
        for (n, [a, b, c]) in file_core::pdf_marks::curves(&run).into_iter().enumerate() {
            let begun = run[n];
            let steps = (far(begun, c) / 1.2).ceil().max(1.) as usize;
            for k in 1..=steps {
                let (t, u) = (k as f64 / steps as f64, 1. - k as f64 / steps as f64);
                let at = [0, 1].map(|i| u * u * u * begun[i] + 3. * u * u * t * a[i] + 3. * u * t * t * b[i] + t * t * t * c[i]);
                dots.push(Dot::new(at, press[from + n] + (press[from + n + 1] - press[from + n]) * t as f32));
            }
        }
        from = to;
    }
    let keep = file_core::pdf_marks::thinly(&dots.iter().map(|d| d.at).collect::<Vec<_>>(), FINE);
    let (mut out, last) = (Vec::new(), dots.len() - 1);
    for (n, d) in dots.into_iter().enumerate() {
        let turned = out.last().is_some_and(|l: &Dot| (l.press - d.press).abs() > 0.04);
        if keep[n] || turned || n == last {
            out.push(d);
        }
    }
    out.iter_mut().for_each(|d| d.at = d.at.map(|v| v / zoom));
    out
}

/// A stroke's points as its brush joins them: those of a curved one with the curve's between them.
fn joined(s: &Stroke) -> std::borrow::Cow<'_, [Dot]> {
    if !s.brush.curved || s.dots.len() < 3 {
        return std::borrow::Cow::Borrowed(&s.dots);
    }
    let line: Vec<Spot> = s.dots.iter().map(|d| d.at).collect();
    let mut out = vec![s.dots[0]];
    for (n, [a, b, c]) in file_core::pdf_marks::curves(&line).into_iter().enumerate() {
        let steps = (far(line[n], c) / 1.5).ceil().clamp(1., 24.) as usize;
        for k in 1..=steps {
            let (t, u) = (k as f64 / steps as f64, 1. - k as f64 / steps as f64);
            let at = [0, 1].map(|i| u * u * u * line[n][i] + 3. * u * u * t * a[i] + 3. * u * t * t * b[i] + t * t * t * c[i]);
            out.push(Dot { at, press: s.dots[n].press + (s.dots[n + 1].press - s.dots[n].press) * t as f32, of: NEW });
        }
    }
    std::borrow::Cow::Owned(out)
}

fn disc([x, y]: Spot, r: f64) -> Vec<Spot> {
    (0..20).map(|n| (n as f64 / 20. * std::f64::consts::TAU).sin_cos()).map(|(s, c)| [x + r * c, y + r * s]).collect()
}

/// What a tip with corners leaves between two places: the box at one, the box at the other, and all between them.
fn swept(a: Spot, b: Spot, half: Spot) -> Vec<Spot> {
    let [w, h] = half;
    let (right, down) = (b[0] >= a[0], b[1] >= a[1]);
    // Round it one way, whichever way it went.
    let ([x0, y0], [x1, y1]) = (a, b);
    match (right, down) {
        (true, true) => vec![[x0 - w, y0 - h], [x0 + w, y0 - h], [x1 + w, y1 - h], [x1 + w, y1 + h], [x1 - w, y1 + h], [x0 - w, y0 + h]],
        (false, false) => swept(b, a, half),
        (true, false) => vec![[x0 - w, y0 - h], [x1 - w, y1 - h], [x1 + w, y1 - h], [x1 + w, y1 + h], [x0 + w, y0 + h], [x0 - w, y0 + h]],
        (false, true) => swept(b, a, half),
    }
}

/// The outlines a stroke fills: what is inside any of them is ink, by the nonzero rule.
pub fn outlines(s: &Stroke) -> Vec<Vec<Spot>> {
    let dots = joined(s);
    let b = &s.brush;
    let Some(first) = dots.first() else { return Vec::new() };
    if b.flat {
        let half = [b.wide / 2., b.tall / 2.];
        return if dots.len() == 1 { vec![swept(first.at, first.at, half)] } else { dots.windows(2).map(|w| swept(w[0].at, w[1].at, half)).collect() };
    }
    if s.long() < 1e-6 {
        return vec![disc(first.at, b.reach(first.press).max(0.1))];
    }
    vec![outline(&dots.iter().map(|d| (d.at, b.reach(d.press) * 2.)).collect::<Vec<_>>())]
}

/// How many colors an effect is drawn in: as many fills each time, whatever the stroke.
const SHADES: usize = 32;

/// The fills a stroke is drawn with in the window: one, and for an effect one for each of its colors, whether any of it has that color or not, so a stroke under way is drawn again in its own place.
fn fills(s: &Stroke) -> Vec<(Vec<Vec<Spot>>, [u8; 3])> {
    let colors = s.brush.effect.colors();
    if colors.is_empty() {
        return vec![(outlines(s), rgb(s.brush.color))];
    }
    let along = |p: Spot| ((p[0] + p[1] * 0.6) / 150.).rem_euclid(1.);
    let mut out: Vec<(Vec<Vec<Spot>>, [u8; 3])> = (0..SHADES).map(|n| (Vec::new(), s.brush.at([150. * (n as f64 + 0.5) / SHADES as f64, 0.]))).collect();
    let dots = joined(s);
    if dots.len() == 1 {
        out[(along(dots[0].at) * SHADES as f64) as usize % SHADES].0 = outlines(s);
    }
    for w in dots.windows(2) {
        let steps = (far(w[0].at, w[1].at) / 3.).ceil().max(1.) as usize;
        for k in 0..steps {
            let [a, b] = [k, k + 1].map(|k| Dot::between(&w[0], &w[1], k as f64 / steps as f64));
            let of = (along([(a.at[0] + b.at[0]) / 2., (a.at[1] + b.at[1]) / 2.]) * SHADES as f64) as usize % SHADES;
            if far(a.at, b.at) > 1e-6 {
                out[of].0.push(outline(&[(a.at, s.brush.reach(a.press) * 2.), (b.at, s.brush.reach(b.press) * 2.)]));
            }
        }
    }
    out
}

/// A color as the window has it.
pub fn hue([r, g, b]: [u8; 3], there: f32) -> Hsla {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: there }.into()
}

/// The path of closed lines, each point of them put where `at` says and joined to the next by a curve or straight: what is inside any of them is ink.
pub fn path(lines: &[Vec<Spot>], curved: bool, at: impl Fn(Spot) -> Point<Pixels>) -> Option<gpui::Path> {
    let mut path = PathBuilder::fill();
    path.style = PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero });
    for line in lines.iter().filter(|l| l.len() > 2) {
        path.move_to(at(line[0]));
        if curved {
            for [a, b, c] in file_core::pdf_marks::closed_curves(line) {
                path.cubic_bezier_to(at(c), at(a), at(b));
            }
        } else {
            line[1..].iter().for_each(|p| path.line_to(at(*p)));
        }
        path.close();
    }
    path.build().ok()
}

/// A stroke in the window. It paints as many things each time for a brush, nothing of it in sight or not: `ground` is where it would be if there is none of it.
pub fn paint(s: &Stroke, at: impl Fn(Spot) -> Point<Pixels> + Copy, there: f32, ground: Point<Pixels>, window: &mut Window) {
    for (lines, color) in fills(s) {
        // Nothing of this color: a point of no size keeps its place.
        let nothing = vec![[0., 0.], [1e-3, 0.], [0., 1e-3]];
        let made = if lines.is_empty() { path(&[nothing], false, |p| ground + point(px(p[0] as f32), px(p[1] as f32))) } else { path(&lines, false, at) };
        if let Some(made) = made {
            window.paint_path(made, hue(color, s.brush.strength() * there));
        }
    }
}

// -- a picture of it ------------------------------------------------------------------

/// The most pixels a picture has, each way and in all.
const SIDE: f64 = 6000.;
const AREA: f64 = 24e6;

/// Strokes as a picture with nothing behind them, `scale` pixels to a point of the page, and the box of the page it is of. Smaller where it would be too large, and none where there is no ink.
pub fn picture(strokes: &[Stroke], scale: f64) -> Option<(image::RgbaImage, Frame)> {
    let of = strokes.iter().filter(|s| !s.dots.is_empty()).map(Stroke::inked).reduce(Frame::and)?;
    let of = of.out(1. / scale);
    let scale = scale.min(SIDE / of.wide().max(of.tall())).min((AREA / (of.wide() * of.tall()).max(1e-6)).sqrt());
    let (w, h) = (((of.wide() * scale).ceil() as usize).max(1), ((of.tall() * scale).ceil() as usize).max(1));
    let of = Frame::new(of.x0, of.y0, of.x0 + w as f64 / scale, of.y0 + h as f64 / scale);
    if !scale.is_finite() || w * h > 2 * AREA as usize {
        return None;
    }
    let mut out = image::RgbaImage::new(w as u32, h as u32);
    let mut cover = vec![0f32; w * h];
    for s in strokes {
        let put = |p: Spot| [(p[0] - of.x0) * scale - 0.5, (p[1] - of.y0) * scale - 0.5];
        let dots = joined(s);
        let b = &s.brush;
        // The pixels a box of it takes, and one more each way.
        let room = |f: Frame| {
            let f = f.out(1.5);
            let at = |v: f64, most: usize| v.clamp(0., most as f64) as usize;
            (at(f.x0.floor(), w), at(f.x1.ceil() + 1., w), at(f.y0.floor(), h), at(f.y1.ceil() + 1., h))
        };
        let legs: Vec<(Dot, Dot)> = if dots.len() == 1 { vec![(dots[0], dots[0])] } else { dots.windows(2).map(|w| (w[0], w[1])).collect() };
        for (p, q) in legs {
            let (a, c) = (put(p.at), put(q.at));
            let leg = Frame::round([a, c]).unwrap_or_default();
            if b.flat {
                let half = [b.wide / 2. * scale, b.tall / 2. * scale];
                let sides = swept(a, c, half);
                let (x0, x1, y0, y1) = room(leg.out_by(half[0], half[1]));
                for y in y0..y1 {
                    for x in x0..x1 {
                        let off = outside([x as f64, y as f64], &sides);
                        let have = &mut cover[y * w + x];
                        *have = have.max((0.5 - off).clamp(0., 1.) as f32);
                    }
                }
            } else {
                let [r, s] = [p, q].map(|d| (b.reach(d.press) * scale).max(0.35));
                let (x0, x1, y0, y1) = room(leg.out(r.max(s)));
                let long = far(a, c);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let at = [x as f64, y as f64];
                        let along = if long < 1e-9 { 0. } else { (((at[0] - a[0]) * (c[0] - a[0]) + (at[1] - a[1]) * (c[1] - a[1])) / (long * long)).clamp(0., 1.) };
                        let off = to_way(at, a, c) - (r + (s - r) * along);
                        let have = &mut cover[y * w + x];
                        *have = have.max((0.5 - off).clamp(0., 1.) as f32);
                    }
                }
            }
        }
        let f = s.inked();
        let (x0, x1, y0, y1) = room(Frame::round([put([f.x0, f.y0]), put([f.x1, f.y1])]).unwrap_or_default());
        let one = rgb(b.color);
        for y in y0..y1 {
            for x in x0..x1 {
                let have = std::mem::take(&mut cover[y * w + x]) * b.strength();
                if have <= 0. {
                    continue;
                }
                let ink = if b.effect.colors().is_empty() { one } else { b.at([of.x0 + (x as f64 + 0.5) / scale, of.y0 + (y as f64 + 0.5) / scale]) };
                let under = out.get_pixel_mut(x as u32, y as u32);
                let below = under.0[3] as f32 / 255. * (1. - have);
                let all = have + below;
                let mix = |k: usize| ((ink[k] as f32 * have + under.0[k] as f32 * below) / all).round() as u8;
                under.0 = [mix(0), mix(1), mix(2), (all * 255.).round() as u8];
            }
        }
    }
    Some((out, of))
}

/// How far a pixel is outside a shape with no hollow, below nothing inside it.
fn outside(p: Spot, sides: &[Spot]) -> f64 {
    let mut most = f64::MIN;
    for n in 0..sides.len() {
        let (a, b) = (sides[n], sides[(n + 1) % sides.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        if long > 1e-9 {
            most = most.max(((p[0] - a[0]) * dy - (p[1] - a[1]) * dx) / long);
        }
    }
    most
}

/// A picture as a PNG.
pub fn png(picture: &image::RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let made = picture.write_to(&mut out, image::ImageFormat::Png);
    if made.is_ok() { out.into_inner() } else { Vec::new() }
}

/// A brush in a small room, as a row of tools and a card show it: a wave of it, or a line where the room is low.
pub fn sample(b: &Brush, room: Bounds<Pixels>, window: &mut Window) {
    let (w, h) = (f32::from(room.size.width) as f64, f32::from(room.size.height) as f64);
    let tall = (h * 0.24).min(5.);
    let dots = (0..=40).map(|n| n as f64 / 40.).map(|t| Dot::new([5. + (w - 10.) * t, h / 2. - (t * std::f64::consts::TAU).sin() * tall], 0.5)).collect();
    let s = Stroke::new(std::sync::Arc::new(Brush { steady: true, ..b.clone() }), dots);
    paint(&s, |p| room.origin + point(px(p[0] as f32), px(p[1] as f32)), 1., room.origin, window);
}

/// Whether an effect's look is of many colors.
pub fn many(e: Effect) -> bool {
    !e.colors().is_empty()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::stroke::Kind;
    use super::*;

    fn raw(n: usize, at: impl Fn(f64) -> Spot) -> Vec<Raw> {
        (0..=n).map(|k| Raw { at: at(k as f64 / n as f64), press: 0.5 }).collect()
    }

    #[test]
    fn a_hand_is_evened_out_and_ends_where_it_did() {
        // A half circle with the pointer's whole steps in it.
        let all = raw(120, |t| [(100. * (t * 3.1416).cos()).round(), (100. * (t * 3.1416).sin()).round()]);
        let dots = made(&all, 1.);
        assert_eq!((dots[0].at, dots[dots.len() - 1].at), (all[0].at, all[120].at));
        assert!(dots.len() < 60, "{} points", dots.len());
        let off = dots.iter().map(|d| (d.at[0].hypot(d.at[1]) - 100.).abs()).fold(0., f64::max);
        assert!(off < 0.6, "{off}");
        // A corner stays one.
        let dots = made(&raw(80, |t| if t < 0.5 { [t * 200., 0.] } else { [100., (t - 0.5) * 200.] }), 1.);
        assert!(dots.iter().any(|d| far(d.at, [100., 0.]) < 0.1));
        assert_eq!(made(&[Raw { at: [3., 4.], press: 1. }], 1.).len(), 1);
        assert!(made(&[], 1.).is_empty());
    }

    /// What the window fills, asked at a place.
    fn filled(lines: &[Vec<Spot>], p: Spot) -> bool {
        lines.iter().map(|l| (0..l.len()).map(|n| (l[n], l[(n + 1) % l.len()])).map(|(a, b)| {
            let side = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
            if a[1] <= p[1] && b[1] > p[1] && side > 0. { 1 } else if a[1] > p[1] && b[1] <= p[1] && side < 0. { -1 } else { 0 }
        }).sum::<i32>()).sum::<i32>() != 0
    }

    #[test]
    fn the_window_and_the_picture_have_one_shape() {
        let knot = |t: f64| [60. + 40. * (t * 9.).cos(), 40. + 25. * (t * 14.).sin()];
        for (kind, mm) in [(Kind::Pen, 1.5), (Kind::Highlighter, 6.), (Kind::Pencil, 3.5)] {
            let s = Stroke::new(Arc::new(Brush::new(kind, 0x112233, mm, Effect::None)), made(&raw(300, knot), 1.));
            let (picture, of) = picture(std::slice::from_ref(&s), 2.).unwrap();
            let lines = outlines(&s);
            let (mut apart, mut all) = (0, 0);
            for (x, y, p) in picture.enumerate_pixels() {
                let at = [of.x0 + (x as f64 + 0.5) / 2., of.y0 + (y as f64 + 0.5) / 2.];
                let there = p.0[3] as f32 / 255. / s.brush.strength();
                all += (there > 0.5) as usize;
                // A pixel at the edge may be either.
                if !(0.02..0.98).contains(&there) {
                    apart += (filled(&lines, at) != (there > 0.5)) as usize;
                }
            }
            assert!(all > 1000 && apart * 400 < all, "{kind:?}: {apart} of {all} pixels are not alike");
        }
    }

    #[test]
    fn a_marker_over_itself_is_no_darker() {
        let s = Stroke::new(Arc::new(Brush::new(Kind::Highlighter, 0xFFFC00, 6., Effect::None)), [[0., 0.], [50., 0.], [0., 0.]].map(|p| Dot::new(p, 0.5)).to_vec());
        let (p, _) = picture(&[s], 1.).unwrap();
        assert_eq!(p.pixels().map(|p| p.0[3]).max(), Some(128));
        assert_eq!(p.get_pixel(p.width() / 2, p.height() / 2).0, [255, 252, 0, 128]);
    }

    #[test]
    fn a_picture_is_never_too_large() {
        let s = Stroke::new(Arc::new(Brush::new(Kind::Pen, 0, 0.5, Effect::Rainbow)), vec![Dot::new([0., 0.], 0.5), Dot::new([90000., 10.], 0.5)]);
        let (p, of) = picture(&[s], 4.).unwrap();
        assert!(p.width() <= 6001 && of.wide() >= 90000.);
        assert!(picture(&[], 4.).is_none());
        assert!(!png(&p).is_empty());
    }

    #[test]
    fn an_effect_is_as_many_fills_whatever_the_stroke() {
        let b = Arc::new(Brush::new(Kind::Pen, 0, 3.5, Effect::Galaxy));
        let short = Stroke::new(b.clone(), vec![Dot::new([0., 0.], 0.5)]);
        let long = Stroke::new(b, vec![Dot::new([0., 0.], 0.5), Dot::new([500., 90.], 0.5)]);
        assert_eq!(fills(&short).len(), fills(&long).len());
    }
}
