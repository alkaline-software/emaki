//! The bevel of a table's cell, as PowerPoint draws it. (Studio addition: upstream had none.)
//!
//! A bevel is an edge of so many points round the cell that rises and falls by its preset, under one light: what is seen at a point is the cell's color made lighter or darker, and a gloss on it. Both were measured in PowerPoint's own picture of the twelve on cells of known grays, and are kept as it works: how steep each preset is along its edge (`SLOPES`), and what the light makes of a slope that faces each side (`LIGHT`). Within 5 levels of 255 of PowerPoint's.

use deckcraft_color::Rgba;
use kurbo::{Affine, BezPath, Point, Rect};
use vello_cpu::peniko;

use crate::canvas::RenderContext;
use crate::color;

/// How steep each preset is at 24 places from the edge inward, in degrees: up from the edge, and below nothing down again.
const SLOPES: [(&str, [i8; 24]); 12] = [
    ("circle", [75, 68, 62, 59, 53, 49, 45, 43, 39, 36, 34, 31, 28, 25, 22, 20, 17, 15, 13, 10, 8, 6, 3, 1]),
    ("relaxedInset", [80, 70, 65, 62, 56, 51, 47, 41, 37, 33, 30, 26, -17, -51, -51, -51, -47, -43, -39, -30, -23, -16, -6, -1]),
    ("cross", [21, 18, 0, 0, 0, 0, 0, 0, 0, 0, 48, 54, 22, 18, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ("coolSlant", [71, 70, 65, 65, 65, 65, 60, 49, 43, 31, 22, 15, 10, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ("angle", [45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45]),
    ("softRound", [80, 75, 67, 13, -31, -57, -63, -63, -59, -57, -51, -47, -44, -40, -34, -32, -27, -23, -18, -14, -12, -7, -4, -1]),
    ("convex", [18, 13, 7, 3, 16, 18, 24, 28, 33, 35, 38, 41, 43, 46, 49, 51, 57, 60, 62, 65, 65, 50, 66, 11]),
    ("slope", [80, 80, 73, 60, 46, 21, 11, 10, 2, 0, 0, 0, -2, -10, -15, -26, -46, -60, -90, -90, -70, -68, -28, 0]),
    ("divot", [75, 70, 66, 65, 58, 50, 44, 38, 34, 29, 21, 17, 14, 0, 0, 0, 0, 0, 0, 0, 47, 19, 11, 5]),
    ("riblet", [75, 67, 63, 59, 56, 52, 50, 47, 45, 42, 39, 31, 26, 19, 12, 8, 4, 1, 0, 0, 0, 59, 65, 10]),
    ("hardEdge", [80, 80, 80, 73, 75, 1, 3, 0, 0, 0, 0, 0, 0, 0, -8, -69, -28, -41, -31, -26, -18, -6, -3, -1]),
    ("artDeco", [54, 47, 51, 24, 21, 18, 13, 6, 67, 60, 53, 47, 44, 39, 34, 29, 24, 21, 19, 15, 12, 10, 7, 3]),
];

/// What the light makes of a slope that faces the left, the top, the right and the foot, for every five degrees from level: what the color is multiplied by, and the gloss over it.
const LIGHT: [[(f64, f64); 19]; 4] = [
    [(0.86, 0.000), (1.00, 0.000), (1.13, 0.004), (1.30, 0.023), (1.44, 0.058), (1.61, 0.102), (1.73, 0.188), (1.77, 0.275), (1.84, 0.277), (1.90, 0.275), (1.84, 0.213), (1.88, 0.128), (1.98, 0.066), (2.02, 0.031), (2.06, 0.009), (2.08, 0.004), (2.08, 0.004), (2.08, 0.004), (2.08, 0.004)],
    [(0.86, 0.000), (0.84, 0.004), (0.84, 0.008), (0.86, 0.030), (0.87, 0.066), (0.86, 0.101), (0.88, 0.124), (0.84, 0.149), (0.86, 0.114), (0.90, 0.077), (0.89, 0.048), (0.91, 0.021), (0.95, 0.004), (0.97, 0.000), (0.95, 0.000), (0.94, 0.000), (0.94, 0.000), (0.94, 0.000), (0.94, 0.000)],
    [(0.86, 0.000), (0.70, 0.000), (0.55, 0.000), (0.45, 0.000), (0.38, 0.000), (0.34, 0.000), (0.34, 0.000), (0.34, 0.000), (0.34, 0.000), (0.34, 0.000), (0.33, 0.000), (0.31, 0.000), (0.30, 0.000), (0.28, 0.000), (0.27, 0.000), (0.25, 0.000), (0.25, 0.000), (0.25, 0.000), (0.25, 0.000)],
    [(0.86, 0.000), (0.83, 0.000), (0.81, 0.000), (0.80, 0.000), (0.77, 0.004), (0.75, 0.004), (0.74, 0.008), (0.75, 0.008), (0.77, 0.004), (0.78, 0.000), (0.80, 0.000), (0.81, 0.000), (0.81, 0.000), (0.81, 0.000), (0.80, 0.000), (0.78, 0.000), (0.78, 0.000), (0.78, 0.000), (0.78, 0.000)],
];

/// The names a file has for them.
pub fn is_preset(name: &str) -> bool {
    SLOPES.iter().any(|s| s.0 == name)
}

fn lit(side: usize, slope: f64) -> (f64, f64) {
    let side = if slope < 0.0 { (side + 2) % 4 } else { side };
    let at = (slope.abs() / 5.0).min(18.0);
    let k = (at as usize).min(17);
    let ((a, s), (b, t)) = (LIGHT[side][k], LIGHT[side][k + 1]);
    let f = at - k as f64;
    (a + (b - a) * f, s + (t - s) * f)
}

/// How the cell's middle is lit, which is level.
const LEVEL: f64 = LIGHT[0][0].0;

fn made(base: Rgba, (by, gloss): (f64, f64)) -> peniko::Color {
    let of = |v: u8| (f64::from(v) * by + gloss * 255.0).round().clamp(0.0, 255.0) as u8;
    peniko::Color::from_rgba8(of(base.r), of(base.g), of(base.b), 255)
}

/// The edge's four sides, each with the way inward from it.
fn sides(r: Rect, wide: f64) -> [(BezPath, Point, Point); 4] {
    // A cell with no room for the whole of it has as much as meets in its middle.
    let b = wide.min(r.width() / 2.0).min(r.height() / 2.0);
    let path = |p: [(f64, f64); 4]| {
        let mut out = BezPath::new();
        out.move_to(p[0]);
        p[1..].iter().for_each(|q| out.line_to(*q));
        out.close_path();
        out
    };
    let (c, x0, y0, x1, y1) = (r.center(), r.x0, r.y0, r.x1, r.y1);
    [
        (path([(x0, y0), (x0 + b, y0 + b), (x0 + b, y1 - b), (x0, y1)]), Point::new(x0, c.y), Point::new(x0 + wide, c.y)),
        (path([(x0, y0), (x1, y0), (x1 - b, y0 + b), (x0 + b, y0 + b)]), Point::new(c.x, y0), Point::new(c.x, y0 + wide)),
        (path([(x1, y0), (x1, y1), (x1 - b, y1 - b), (x1 - b, y0 + b)]), Point::new(x1, c.y), Point::new(x1 - wide, c.y)),
        (path([(x0, y1), (x0 + b, y1 - b), (x1 - b, y1 - b), (x1, y1)]), Point::new(c.x, y1), Point::new(c.x, y1 - wide)),
    ]
}

/// A gradient inward from a side, of what each slope along it is made.
fn inward(slopes: &[i8; 24], side: usize, from: Point, to: Point, of: impl Fn((f64, f64)) -> peniko::Color) -> peniko::Gradient {
    let stops: Vec<(f32, peniko::Color)> = slopes.iter().enumerate().map(|(k, s)| ((k as f32 + 0.5) / 24.0, of(lit(side, f64::from(*s))))).collect();
    peniko::Gradient::new_linear(from, to).with_stops(stops.as_slice())
}

/// What a cell is filled with, for its bevel.
pub enum Ground<'a> {
    /// One color, or none.
    Plain(Option<Rgba>),
    /// Anything else, drawn by itself.
    Other(&'a dyn Fn(&mut RenderContext)),
}

/// A cell with nothing in it: PowerPoint lays a thin gray over what is behind, and lets the lit sides through it, white where they are brightest.
fn empty(ctx: &mut RenderContext, slopes: &[i8; 24], rect: Rect, m: Affine, sides: &[(BezPath, Point, Point); 4]) {
    const GRAY: f64 = 0.082;
    let veil = |l: (f64, f64)| {
        let over = (l.0 / LEVEL - 1.0).max(0.0) + l.1;
        if over > 0.16 { color(Rgba::WHITE, (over - 0.16).min(1.0) * 0.5) } else { color(Rgba::BLACK, GRAY * (1.0 - over / 0.16)) }
    };
    let b = (sides[0].0.elements().len() > 1).then(|| sides[0].2.x - sides[0].1.x).unwrap_or(0.0).min(rect.width() / 2.0).min(rect.height() / 2.0);
    ctx.set_transform(m);
    ctx.set_paint(veil((LEVEL, 0.0)));
    ctx.fill_rect(&rect.inset(-b));
    for (n, (path, from, to)) in sides.iter().enumerate() {
        ctx.set_paint(inward(slopes, n, *from, *to, veil));
        ctx.fill_path(path);
    }
}

/// A cell with its bevel, over the lines round it.
pub fn draw(ctx: &mut RenderContext, name: &str, wide: f64, rect: Rect, m: Affine, ground: Ground) {
    let slopes = &SLOPES.iter().find(|s| s.0 == name).unwrap_or(&SLOPES[0]).1;
    let sides = sides(rect, wide.max(0.1));
    match ground {
        Ground::Plain(base) => {
            let Some(base) = base else { return empty(ctx, slopes, rect, m, &sides) };
            let there = f64::from(base.a) / 255.0;
            // Drawn whole and then let through, or its sides show where they meet.
            if there < 1.0 {
                ctx.set_transform(Affine::IDENTITY);
                ctx.push_layer(None, None, Some(there as f32), None, None);
            }
            ctx.set_transform(m);
            ctx.set_paint(made(base, (LEVEL, 0.0)));
            // Within its edge, or a line of it is seen round the sides.
            let b = wide.min(rect.width() / 2.0).min(rect.height() / 2.0);
            ctx.fill_rect(&rect.inset(-b.min(0.5)));
            for (n, (path, from, to)) in sides.iter().enumerate() {
                ctx.set_paint(inward(slopes, n, *from, *to, |l| made(base, l)));
                ctx.fill_path(path);
            }
            if there < 1.0 {
                ctx.pop_layer();
            }
        }
        // Darker is black over it, and lighter is by how much a dodge takes out of the light: both multiply what is there, whatever it is.
        Ground::Other(fill) => {
            fill(ctx);
            ctx.set_transform(m);
            let b = wide.min(rect.width() / 2.0).min(rect.height() / 2.0);
            ctx.set_paint(color(Rgba::BLACK, 1.0 - LEVEL));
            ctx.fill_rect(&rect.inset(-b));
            let shade = |l: (f64, f64)| peniko::Color::from_rgba8(0, 0, 0, ((1.0 - l.0.min(1.0)) * 255.0).round() as u8);
            for (n, (path, from, to)) in sides.iter().enumerate() {
                ctx.set_paint(inward(slopes, n, *from, *to, shade));
                ctx.fill_path(path);
            }
            ctx.set_transform(Affine::IDENTITY);
            ctx.push_layer(None, Some(peniko::BlendMode::new(peniko::Mix::ColorDodge, peniko::Compose::SrcOver)), None, None, None);
            ctx.set_transform(m);
            for (n, (path, from, to)) in sides.iter().enumerate() {
                let light = |l: (f64, f64)| {
                    let v = ((1.0 - 1.0 / (l.0 + l.1).max(1.0)) * 255.0).round() as u8;
                    peniko::Color::from_rgba8(v, v, v, if v == 0 { 0 } else { 255 })
                };
                ctx.set_paint(inward(slopes, n, *from, *to, light));
                ctx.fill_path(path);
            }
            ctx.pop_layer();
        }
    }
}
