//! What Word's kinds of border are made of, and where the lines of a box meet. (Studio addition: upstream drew nine of the twenty-five kinds, as one line or two about the middle of where one would be, and gave them all one line's room.)
//!
//! Measured in Word for Mac 16.118 at nine widths. A border is one to five lines, given here from the top down or from the left across: the order is the same on every side of a box. The width a file states is one line's, so a double border is three times as wide.

use wordcraft_doc::Rgb;
use wordcraft_doc::props::{Border, BorderStyle};
use wordcraft_geom::Rect;

use crate::Placed;
use crate::display::Draw;

/// What Word leaves at a paragraph's sides between its text and its shading, beside the space a border asks for.
pub(crate) const SIDE: f32 = 4.0 / 3.0;

/// One line of a border: how far in it starts, its thickness, and its share of the border's color.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Strand {
    at: f32,
    thick: f32,
    shade: f32,
}

fn strands(b: &Border) -> Vec<Strand> {
    use BorderStyle as S;
    if !b.is_visible() {
        return Vec::new();
    }
    let w = b.width.clamp(0.25, 12.0);
    let (thin, wide, half) = (0.75, 1.5, w / 2.0);
    // Lines and the gaps between them, turn about.
    let parts: Vec<f32> = match b.style {
        S::Double => vec![w, w, w],
        S::Triple => vec![w; 5],
        S::ThinThickSmallGap => vec![w, thin, thin],
        S::ThickThinSmallGap => vec![thin, thin, w],
        S::ThinThickThinSmallGap => vec![thin, thin, w, thin, thin],
        S::ThinThickMediumGap => vec![w, half, half],
        S::ThickThinMediumGap => vec![half, half, w],
        S::ThinThickThinMediumGap => vec![half, half, w, half, half],
        S::ThinThickLargeGap => vec![wide, w, thin],
        S::ThickThinLargeGap => vec![thin, w, wide],
        S::ThinThickThinLargeGap => vec![thin, w, wide, w, thin],
        S::ThreeDEmboss | S::ThreeDEngrave => {
            let t = if w < 3.0 { thin } else { wide };
            let (first, last) = if b.style == S::ThreeDEmboss { (1.0, 0.33) } else { (0.33, 1.0) };
            return vec![Strand { at: 0.0, thick: t, shade: first }, Strand { at: t, thick: w, shade: 0.42 }, Strand { at: t + w, thick: t, shade: last }];
        }
        // Word has two waves, the larger for a width of 1.5 points and no other.
        S::Wave if (w - 1.5).abs() < 0.06 => vec![3.75],
        S::Wave | S::DashDotStroked => vec![3.0],
        S::DoubleWave => vec![DOUBLE_WAVE.0],
        _ => vec![w],
    };
    let mut at = 0.0;
    let mut out = Vec::new();
    for (i, t) in parts.into_iter().enumerate() {
        if i % 2 == 0 {
            out.push(Strand { at, thick: t, shade: 1.0 });
        }
        at += t;
    }
    out
}

/// The room of a double wave, and how much of it the wave is, from the inside.
const DOUBLE_WAVE: (f32, f32) = (5.25, 4.8);

/// How wide a border is, all its lines together.
pub(crate) fn band(b: Option<Border>) -> f32 {
    b.as_ref().map(strands).and_then(|s| s.last().map(|l| l.at + l.thick)).unwrap_or(0.0)
}

/// The dots Word counts dashes and patterns in: 300 to the inch.
const PX: f32 = 0.24;

/// How thick a pattern's strokes are drawn: a little over Word's one dot, which on a screen is nearly nothing.
const INK: f32 = 0.5;

/// A border whose line is a pattern of strokes.
fn patterned(b: &Border) -> bool {
    matches!(b.style, BorderStyle::Wave | BorderStyle::DoubleWave | BorderStyle::DashDotStroked)
}

/// A border that is no whole line: those at the sides have the corners at the top, and the one along the foot has those there.
fn tiled(b: &Border) -> bool {
    patterned(b) || !dashes(b.style, 0.0).is_empty()
}

/// The border that shows where two meet: the wider.
pub(crate) fn wider(a: Option<Border>, b: Option<Border>) -> Option<Border> {
    if band(b) > band(a) { b } else { a.filter(Border::is_visible).or(b) }
}

/// Whose a side of a box is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    /// This box's alone: all its lines are drawn.
    Own,
    /// Shared with a neighbor: drawn as far as its middle, from where the neighbor draws the rest.
    Shared,
    /// Shared, and one line: the neighbor draws it.
    Theirs,
}

/// The lines round `inner`, whose sides are the borders' inner edges. `sides` are the top, left, bottom and right borders.
pub(crate) fn frame(inner: Rect, sides: [Option<Border>; 4], whose: [Side; 4], out: &mut Vec<Placed>) {
    let shared = whose.map(|w| w != Side::Own);
    // Each side's lines from the inside out, with how far out each starts.
    let lines: [Vec<Strand>; 4] = std::array::from_fn(|i| {
        let Some(b) = sides[i].as_ref() else { return Vec::new() };
        let (mut s, all) = (strands(b), band(Some(*b)));
        if i < 2 {
            // The top and the left ones are listed from the outside in.
            s.reverse();
            for l in &mut s {
                l.at = all - l.at - l.thick;
            }
        }
        if let ([l], BorderStyle::DoubleWave) = (&mut s[..], b.style) {
            l.thick = DOUBLE_WAVE.1;
        }
        s
    });
    let bands: [f32; 4] = std::array::from_fn(|i| band(sides[i]));
    let drawn: [usize; 4] = std::array::from_fn(|i| if shared[i] { lines[i].len().div_ceil(2) } else { lines[i].len() });
    // How far out line `r` of a side goes at its corner with side `i`: over that side's own line of the same place, or up to it.
    let reach = |i: usize, r: usize, over: bool| -> f32 {
        let Some(l) = lines[i].get(r.min(lines[i].len().saturating_sub(1))) else { return 0.0 };
        if shared[i] && r >= drawn[i] {
            return bands[i] / 2.0;
        }
        if over { l.at + l.thick } else { l.at }
    };
    let (x0, y0, x1, y1) = (inner.x, inner.y, inner.right(), inner.bottom());
    for (i, b) in sides.iter().enumerate() {
        let Some(b) = b else { continue };
        for (r, l) in lines[i].iter().enumerate().take(if whose[i] == Side::Theirs && lines[i].len() == 1 { 0 } else { drawn[i] }) {
            let mid = l.at + l.thick / 2.0;
            let c = b.color.unwrap_or(Rgb::BLACK);
            let dim = |v: u8| (f32::from(v) * l.shade).round() as u8;
            let border = Border { width: l.thick, color: Some(Rgb(dim(c.0), dim(c.1), dim(c.2))), style: if lines[i].len() > 1 { BorderStyle::Single } else { b.style }, space: 0.0 };
            // The lines across have the corners, those down run between them.
            let (top, side) = (!tiled(b), tiled(b));
            out.push(match i {
                0 => Placed::Rule { x0: x0 - reach(1, r, top), y0: y0 - mid, x1: x1 + reach(3, r, top), y1: y0 - mid, border },
                2 => Placed::Rule { x0: x0 - reach(1, r, true), y0: y1 + mid, x1: x1 + reach(3, r, true), y1: y1 + mid, border },
                1 => Placed::Rule { x0: x0 - mid, y0: y0 - reach(0, r, side), x1: x0 - mid, y1: y1 + reach(2, r, false), border },
                _ => Placed::Rule { x0: x1 + mid, y0: y0 - reach(0, r, side), x1: x1 + mid, y1: y1 + reach(2, r, false), border },
            });
        }
    }
}

/// The dashes of a border and the gaps after them, in widths of its line, that width in whole dots. They are counted from the page's corner, so the lines of a table fall in with each other.
fn dashes(s: BorderStyle, dots: f32) -> &'static [f32] {
    use BorderStyle as S;
    // Which dash is the first one, Word has by the width.
    match (s, dots as u32) {
        (S::Dotted, _) => &[1.0, 1.0],
        (S::DashSmallGap, _) => &[4.0, 1.0],
        (S::Dashed, _) => &[4.0, 4.0],
        (S::DotDash, 1 | 4 | 12) => &[7.0, 3.0, 3.0, 3.0],
        (S::DotDash, _) => &[3.0, 3.0, 7.0, 3.0],
        (S::DotDotDash, 1 | 4 | 12) => &[6.0, 2.0, 2.0, 2.0, 2.0, 2.0],
        (S::DotDotDash, 2 | 25) => &[2.0, 2.0, 2.0, 2.0, 6.0, 2.0],
        (S::DotDotDash, _) => &[2.0, 2.0, 6.0, 2.0, 2.0, 2.0],
        _ => &[],
    }
}

/// Draws one line of a border from `(x0, y0)` to `(x1, y1)`, level or upright.
pub(crate) fn draw(x0: f32, y0: f32, x1: f32, y1: f32, b: &Border, alpha: f32, out: &mut Vec<Draw>) {
    let color = b.color.unwrap_or(Rgb::BLACK);
    let across = (y1 - y0).abs() <= (x1 - x0).abs();
    let (from, to, mid) = if across { (x0.min(x1), x0.max(x1), y0) } else { (y0.min(y1), y0.max(y1), x0) };
    let w = b.width.max(0.25);
    let mut bar = |a: f32, b: f32| {
        let (len, off) = (b - a, mid - w / 2.0);
        out.push(Draw::Fill { rect: if across { Rect::new(a, off, len, w) } else { Rect::new(off, a, w, len) }, color, alpha });
    };
    let dots = (w / PX + 0.01).floor().max(1.0);
    let on = dashes(b.style, dots);
    if !on.is_empty() {
        let unit = dots * PX;
        let whole: f32 = on.iter().sum::<f32>() * unit;
        let mut x = (from / whole).floor() * whole;
        let mut k = 0;
        // A hostile length would be dashes without end.
        while x < to && k < 20_000 {
            let len = on.get(k % on.len()).copied().unwrap_or(1.0) * unit;
            let (a, z) = (x.max(from), (x + len).min(to));
            if k % 2 == 0 && z > a {
                bar(a, z);
            }
            x += len;
            k += 1;
        }
        return;
    }
    if !patterned(b) {
        return bar(from, to);
    }
    // Word's patterns are of tiles, counted from the page's corner along the line and from the border's own edge across it.
    let mut ink = |pts: Vec<(f32, f32)>| {
        let pts = pts.into_iter().map(|(a, z)| if across { (a, mid - w / 2.0 + z) } else { (mid - w / 2.0 + z, a) }).collect();
        out.push(Draw::Ink { pts, color, width: INK, alpha });
    };
    let tile = |long: f32| ((from / long).floor() as i32..).map(move |n| n as f32 * long).take(20_000).take_while(move |x| *x < to);
    match b.style {
        BorderStyle::DashDotStroked => {
            // Five strokes together and one alone, each leaning one along for one across.
            let tall = 12.0 * PX;
            for x in tile(24.0 * PX) {
                for c in [1.0, 4.0, 7.0, 10.0, 16.0, 22.0].map(|k| x + k * PX) {
                    let (a, z) = ((c - tall).max(from), c.min(to));
                    if z > a {
                        ink(vec![(a, c - a), (z, c - z)]);
                    }
                }
            }
        }
        BorderStyle::Wave => {
            let n = if w > 3.5 { 15.0 } else { 12.0 };
            let one = move |x: f32| [(0.0, n - 0.5), (0.5, n - 0.5), (n - 0.5, 0.5), (n + 0.5, 0.5), (2.0 * n - 0.5, n - 0.5)].map(|(a, z)| (x + a * PX, z * PX));
            ink(cut(tile(2.0 * n * PX).flat_map(one).chain([(to + 2.0 * n * PX, 0.0)]), from, to));
        }
        BorderStyle::DoubleWave => {
            for off in [0.0, 10.0] {
                for x in tile(21.0 * PX) {
                    ink(cut([(0.7, 9.5), (9.6, 0.6), (10.5, 0.6), (19.4, 9.5), (20.3, 9.5)].map(|(a, z)| (x + a * PX, (z + off) * PX)).into_iter(), from, to));
                }
            }
        }
        _ => {}
    }
}

/// A line of points as far as it is between `from` and `to`.
fn cut(pts: impl Iterator<Item = (f32, f32)>, from: f32, to: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut last: Option<(f32, f32)> = None;
    for p in pts {
        if let Some(l) = last.filter(|l| p.0 > l.0) {
            let at = |x: f32| (x, l.1 + (p.1 - l.1) * (x - l.0) / (p.0 - l.0));
            let (a, z) = (l.0.max(from), p.0.min(to));
            if z > a {
                if out.is_empty() {
                    out.push(at(a));
                }
                out.push(at(z));
            }
        }
        last = Some(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(style: BorderStyle, width: f32) -> Option<Border> {
        Some(Border { style, width, color: Some(Rgb(200, 100, 0)), space: 0.0 })
    }

    #[test]
    fn a_border_is_as_wide_as_its_lines() {
        for (s, w, whole) in [
            (BorderStyle::Single, 3.0, 3.0),
            (BorderStyle::Double, 1.5, 4.5),
            (BorderStyle::Triple, 1.5, 7.5),
            (BorderStyle::ThinThickSmallGap, 3.0, 4.5),
            (BorderStyle::ThinThickThinMediumGap, 3.0, 9.0),
            (BorderStyle::ThickThinLargeGap, 3.0, 5.25),
            (BorderStyle::ThreeDEmboss, 3.0, 6.0),
            (BorderStyle::Wave, 0.75, 3.0),
            (BorderStyle::Wave, 1.5, 3.75),
            (BorderStyle::Wave, 3.0, 3.0),
        ] {
            assert_eq!(band(of(s, w)), whole, "{s:?}");
        }
        assert_eq!(band(None), 0.0);
        assert_eq!(band(Some(Border::default())), 0.0);
    }

    #[test]
    fn a_pattern_is_counted_from_the_pages_corner_and_stays_in_its_line() {
        for style in [BorderStyle::Wave, BorderStyle::DoubleWave, BorderStyle::DashDotStroked] {
            let mut v = Vec::new();
            draw(66.0, 100.0, 90.0, 100.0, &of(style, 3.0).unwrap(), 1.0, &mut v);
            let pts: Vec<(f32, f32)> = v.iter().flat_map(|d| if let Draw::Ink { pts, .. } = d { pts.clone() } else { Vec::new() }).collect();
            assert!(pts.len() > 8 && pts.iter().all(|p| (65.99..=90.01).contains(&p.0) && (98.4..=103.4).contains(&p.1)), "{style:?} {pts:?}");
        }
        // A crest in the middle of each tile of 5.76 points.
        let mut v = Vec::new();
        draw(66.0, 100.0, 90.0, 100.0, &of(BorderStyle::Wave, 3.0).unwrap(), 1.0, &mut v);
        let Draw::Ink { pts, .. } = &v[0] else { panic!() };
        assert!(pts.windows(2).any(|p| ((p[0].0 + p[1].0) / 2.0 - 72.0).abs() < 0.01 && p[0].1 == p[1].1 && p[0].1 < 99.0), "{pts:?}");
        // An end past belief makes no more than so many.
        let mut v = Vec::new();
        draw(0.0, 0.0, f32::MAX, 0.0, &of(BorderStyle::DashDotStroked, 3.0).unwrap(), 1.0, &mut v);
        assert!(v.len() <= 120_000);
    }

    #[test]
    fn a_double_box_is_two_closed_ones() {
        let mut v = Vec::new();
        let b = of(BorderStyle::Double, 1.0);
        frame(Rect::new(10.0, 10.0, 100.0, 50.0), [b; 4], [Side::Own; 4], &mut v);
        let r: Vec<_> = v.iter().filter_map(|p| if let Placed::Rule { x0, y0, x1, y1, .. } = p { Some((*x0, *y0, *x1, *y1)) } else { None }).collect();
        assert_eq!(r.len(), 8);
        // The inner line and the outer, along the top; and the left ones between the lines across.
        assert!(r.contains(&(9.0, 9.5, 111.0, 9.5)) && r.contains(&(7.0, 7.5, 113.0, 7.5)), "{r:?}");
        assert!(r.contains(&(9.5, 10.0, 9.5, 60.0)) && r.contains(&(7.5, 8.0, 7.5, 62.0)), "{r:?}");
    }

    #[test]
    fn a_cell_draws_its_half_of_a_border_it_shares() {
        let mut v = Vec::new();
        let b = of(BorderStyle::Double, 1.0);
        frame(Rect::new(10.0, 10.0, 100.0, 50.0), [b; 4], [Side::Own, Side::Own, Side::Shared, Side::Shared], &mut v);
        // Two along the top and two down the left, one each at the shared sides; the outer line along the top goes on to the middle of the shared one, where the next cell's begins.
        assert_eq!(v.len(), 6);
        assert!(v.iter().any(|p| matches!(p, Placed::Rule { y0, x1, .. } if *y0 == 7.5 && *x1 == 111.5)));
    }
}
