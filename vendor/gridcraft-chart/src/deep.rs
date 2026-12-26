//! Charts in three dimensions: a pie seen from its side, and a land of values from its side or from above. Columns, lines and areas stand in `render.rs` with the flat ones, and take their sides from here. (Studio addition.)

use std::f32::consts::TAU;

use gridcraft_model::{Chart, ChartKind};

use crate::axis::{Fmt, Scale, fixed_scale, nice_scale};
use crate::render::{Bx, Ctx, AXIS, GRID, LABEL_SIZE, TEXT, WHITE, cat_label, point_color};
use crate::{ChartData, HAlign, Prim, Rgba, VAlign};

/// A color in more light or in shade.
pub(crate) fn lit(c: Rgba, by: f32) -> Rgba {
    let one = |v: u8| if by >= 0. { v as f32 + (255. - v as f32) * by } else { v as f32 * (1. + by) }.round().clamp(0., 255.) as u8;
    [one(c[0]), one(c[1]), one(c[2]), c[3]]
}

/// A box by its front, with its top and its right side going back by `d`.
pub(crate) fn block(ctx: &mut Ctx, x: f32, y: f32, w: f32, h: f32, d: (f32, f32), fill: Rgba) {
    let poly = |pts: Vec<[f32; 2]>, fill| Prim::Polygon { pts, fill, stroke: None };
    ctx.out.push(poly(vec![[x, y], [x + d.0, y - d.1], [x + w + d.0, y - d.1], [x + w, y]], lit(fill, -0.18)));
    ctx.out.push(poly(vec![[x + w, y], [x + w + d.0, y - d.1], [x + w + d.0, y + h - d.1], [x + w, y + h]], lit(fill, -0.38)));
    ctx.rect(x, y, w, h, fill, None);
}

/// A band going back from a line: the ground of a line in three dimensions, and the top of an area.
pub(crate) fn band(ctx: &mut Ctx, pts: &[[f32; 2]], d: (f32, f32), fill: Rgba) {
    for p in pts.windows(2) {
        let steep = (p[1][1] - p[0][1]) / (p[1][0] - p[0][0]).abs().max(0.1);
        let fill = lit(fill, if steep < 0. { 0.18 } else { -0.18 });
        ctx.out.push(Prim::Polygon { pts: vec![p[0], [p[0][0] + d.0, p[0][1] - d.1], [p[1][0] + d.0, p[1][1] - d.1], p[1]], fill, stroke: Some((lit(fill, -0.1), 0.5)) });
    }
}

/// A pie lying down, with the edge that is turned to the eye.
pub(crate) fn pie(ctx: &mut Ctx, chart: &Chart, data: &ChartData, area: Bx) {
    let Some(s) = data.series.first() else { return };
    let vals: Vec<f64> = s.values.iter().take(2_000).map(|v| v.map_or(0., f64::abs)).collect();
    let total: f64 = vals.iter().sum();
    if !(total.is_finite() && total > 0.) {
        return;
    }
    let up = chart.more.deep.map_or(30, |d| d.0).clamp(10, 80) as f32;
    let (flat, thick) = (up.to_radians().sin(), up.to_radians().cos() * 0.26);
    let turn = chart.more.deep.map_or(0, |d| d.1) as f32 / 360. * TAU;
    let r = (area.w / 2. * 0.9).min(area.h / (2. * flat + thick) * 0.92);
    if r < 4. {
        return;
    }
    let (cx, cy) = (area.cx(), area.cy() - r * thick / 2.);
    let mut from = turn;
    let mut parts = vec![];
    for (j, v) in vals.iter().enumerate() {
        let sweep = (*v / total) as f32 * TAU;
        if sweep > 1e-4 {
            let mid = from + sweep / 2.;
            let out = ctx.apart(j) * r;
            parts.push((j, from, from + sweep, (cx + out * mid.sin(), cy - out * mid.cos() * flat), point_color(data, j)));
        }
        from += sweep;
    }
    let on = |c: (f32, f32), a: f32, down: f32| [c.0 + r * a.sin(), c.1 - r * a.cos() * flat + down];
    let arc = |a: f32, z: f32| {
        let n = (((z - a) / 0.05).ceil() as usize).clamp(1, 200);
        (0..=n).map(move |i| a + (z - a) * i as f32 / n as f32)
    };
    // The edges first, those at the back before those in front, and then the tops.
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| parts[*a].3.1.total_cmp(&parts[*b].3.1));
    for i in &order {
        let (_, a, z, c, fill) = parts[*i];
        let mut run: Vec<f32> = vec![];
        let mut edge = |run: &mut Vec<f32>| {
            if run.len() > 1 {
                let mut pts: Vec<[f32; 2]> = run.iter().map(|a| on(c, *a, 0.)).collect();
                pts.extend(run.iter().rev().map(|a| on(c, *a, r * thick)));
                ctx.out.push(Prim::Polygon { pts, fill: lit(fill, -0.3), stroke: None });
            }
            run.clear();
        };
        for a in arc(a, z) {
            // Turned to the eye it is on the near half.
            if a.cos() <= 0.001 { run.push(a) } else { edge(&mut run) }
        }
        edge(&mut run);
    }
    let mut labels = vec![];
    for (j, a, z, c, fill) in &parts {
        let mut pts: Vec<[f32; 2]> = arc(*a, *z).map(|a| on(*c, a, 0.)).collect();
        if z - a < TAU - 1e-3 {
            pts.push([c.0, c.1]);
        }
        ctx.out.push(Prim::Polygon { pts, fill: *fill, stroke: Some((WHITE, 1.)) });
        if let Some(t) = ctx.said(chart, data, 0, *j, s.values.get(*j).copied().flatten(), Some(vals[*j] / total)) {
            let mid = (a + z) / 2.;
            labels.push((c.0 + r * 0.62 * mid.sin(), c.1 - r * 0.62 * mid.cos() * flat, t, *fill));
        }
    }
    for (x, y, t, fill) in labels {
        ctx.lines(x, y, &t, crate::render::on(fill), HAlign::Center, VAlign::Middle);
    }
}

/// The heights a surface is parted at, and the color of each part.
fn bands(data: &ChartData) -> Option<(Scale, Fmt, Vec<(f64, f64, Rgba)>)> {
    let all = data.series.iter().flat_map(|s| s.values.iter().flatten().copied());
    let (lo, hi) = all.fold((f64::MAX, f64::MIN), |(a, z), v| (a.min(v), z.max(v)));
    if lo > hi {
        return None;
    }
    let mut scale = nice_scale(data.ways.low.unwrap_or(lo), data.ways.high.unwrap_or(hi), data.ways.low.is_none());
    // Few enough parts to be told by their colors.
    while scale.ticks().len() > 7 {
        let step = scale.step * 2.;
        scale = fixed_scale((scale.min / step).floor() * step, (scale.max / step).ceil() * step, step);
    }
    let ticks = scale.ticks();
    let parts = ticks.windows(2).enumerate().map(|(i, w)| (w[0], w[1], point_color(data, i))).collect();
    let fmt = Fmt::new(data.series.first().map_or("General", |s| s.number_format.as_str()));
    Some((scale, fmt, parts))
}

/// What a surface's legend says: each part from its foot to its top.
pub(crate) fn legend(data: &ChartData) -> Vec<(String, Rgba)> {
    let Some((scale, fmt, parts)) = bands(data) else { return vec![] };
    parts.into_iter().map(|(a, z, c)| (format!("{}-{}", fmt.format(a, Some(scale.step)), fmt.format(z, Some(scale.step))), c)).collect()
}

/// The part of a flat piece whose heights are in a band.
fn within(piece: &[[f32; 3]], lo: f32, hi: f32) -> Vec<[f32; 3]> {
    let cut = |piece: Vec<[f32; 3]>, keep: &dyn Fn(f32) -> bool, at: f32| {
        let mut out: Vec<[f32; 3]> = vec![];
        for i in 0..piece.len() {
            let (a, b) = (piece[i], piece[(i + 1) % piece.len()]);
            if keep(a[2]) {
                out.push(a);
            }
            if keep(a[2]) != keep(b[2]) {
                let t = (at - a[2]) / (b[2] - a[2]);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, at]);
            }
        }
        out
    };
    let low = cut(piece.to_vec(), &|v| v >= lo, lo);
    if low.len() < 3 { return vec![] }
    cut(low, &|v| v <= hi, hi)
}

/// A land of values: the categories go across, the series back, and the values up, each height in its color.
pub(crate) fn surface(ctx: &mut Ctx, chart: &Chart, data: &ChartData, area: Bx) {
    let Some((scale, fmt, parts)) = bands(data) else { return };
    let across = data.series.iter().map(|s| s.values.len()).max().unwrap_or(0).min(200);
    let back = data.series.len().min(200);
    if across < 2 || back < 2 {
        return;
    }
    let above = matches!(chart.kind, ChartKind::Contour | ChartKind::ContourWire);
    let wire = matches!(chart.kind, ChartKind::SurfaceWire | ChartKind::ContourWire);
    let ls = LABEL_SIZE;
    let names: Vec<String> = data.series.iter().take(back).map(|s| s.name.clone()).collect();
    let right = (names.iter().map(|n| ctx.tw(n, ls)).fold(0., f32::max) + 8.).min(area.w * 0.25);
    let ticks: Vec<(f64, String)> = scale.ticks().into_iter().map(|v| (v, fmt.format(v, Some(scale.step)))).collect();
    let left = if above { 4. } else { (ticks.iter().map(|t| ctx.tw(&t.1, ls)).fold(0., f32::max) + 8.).min(area.w * 0.3) };
    let plot = Bx { x: area.x + left, y: area.y + 4., w: area.w - left - right, h: area.h - ls * 1.6 - 6. };
    if !plot.ok() {
        return;
    }
    // Where a point of the box is on the page: a part of the way across, back and up.
    let deep = if above { (0., plot.h) } else { (plot.w * 0.26, plot.h * 0.34) };
    let tall = if above { 0. } else { plot.h - deep.1 };
    let wide = plot.w - deep.0;
    let put = |x: f32, y: f32, z: f32| [plot.x + x * wide + y * deep.0, plot.bottom() - y * deep.1 - z * tall];
    if !above {
        // The walls behind it, with the values' lines on them.
        for (v, t) in &ticks {
            let z = scale.frac(*v);
            if chart.gridlines {
                ctx.line(vec![put(0., 0., z), put(0., 1., z), put(1., 1., z)], GRID, 0.75);
            }
            let p = put(0., 0., z);
            ctx.text(p[0] - 4., p[1], t, ls, TEXT, HAlign::Right, VAlign::Middle);
        }
        ctx.line(vec![put(0., 0., 0.), put(1., 0., 0.), put(1., 1., 0.)], AXIS, 0.75);
    }
    let value = |i: usize, j: usize| data.series.get(j).and_then(|s| s.values.get(i).copied().flatten());
    let at = |i: usize, j: usize| value(i, j).map(|v| [i as f32 / (across - 1) as f32, j as f32 / (back - 1) as f32, scale.frac(v)]);
    let mut lines: Vec<(Vec<[f32; 2]>, Rgba)> = vec![];
    // From the back to the front, so what is near lies over what is far.
    for j in (0..back - 1).rev() {
        for i in 0..across - 1 {
            let (Some(a), Some(b), Some(c), Some(d)) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)) else { continue };
            let shade = if above { 0. } else { ((b[2] + c[2] - a[2] - d[2]) * -0.35).clamp(-0.22, 0.22) };
            // By its middle, as four pieces, so a saddle is told truly.
            let m = [(a[0] + c[0]) / 2., (a[1] + c[1]) / 2., (a[2] + b[2] + c[2] + d[2]) / 4.];
            for piece in [[d, c, m], [a, d, m], [b, c, m], [a, b, m]] {
                for (lo, hi, ink) in &parts {
                    let (lo, hi) = (scale.frac(*lo), scale.frac(*hi));
                    let part = within(&piece, lo, hi);
                    if part.len() < 3 {
                        continue;
                    }
                    if wire {
                        // The heights are told by the lines between them.
                        let edge: Vec<[f32; 2]> = part.iter().filter(|p| (p[2] - hi).abs() < 1e-5).map(|p| put(p[0], p[1], p[2])).collect();
                        if edge.len() == 2 && hi < 0.9999 {
                            lines.push((edge, *ink));
                        }
                    } else {
                        let ink = lit(*ink, shade);
                        ctx.out.push(Prim::Polygon { pts: part.iter().map(|p| put(p[0], p[1], p[2])).collect(), fill: ink, stroke: Some((ink, 0.5)) });
                    }
                }
            }
            let round: Vec<[f32; 2]> = [a, b, c, d, a].iter().map(|p| put(p[0], p[1], p[2])).collect();
            if wire && !above {
                let ink = parts.iter().find(|p| m[2] <= scale.frac(p.1)).map_or(TEXT, |p| p.2);
                ctx.out.push(Prim::Polygon { pts: round[..4].to_vec(), fill: WHITE, stroke: Some((ink, 1.)) });
            } else if !wire {
                ctx.line(round, [0, 0, 0, 60], 0.5);
            }
        }
    }
    if above {
        for (pts, ink) in lines {
            ctx.line(pts, ink, 1.25);
        }
        ctx.out.push(Prim::Rect { x: plot.x, y: plot.y, w: plot.w, h: plot.h, fill: None, stroke: Some((AXIS, 0.75)), radius: 0. });
    }
    let room = wide / (across - 1) as f32;
    let most = (0..across).map(|i| ctx.tw(&cat_label(data, i), ls)).fold(0., f32::max);
    let each = (((most + 6.) / room.max(0.01)).ceil() as usize).max(1);
    for i in (0..across).step_by(each) {
        let p = put(i as f32 / (across - 1) as f32, 0., 0.);
        ctx.text(p[0], plot.bottom() + 3., &cat_label(data, i), ls, TEXT, HAlign::Center, VAlign::Top);
    }
    let gap = deep.1 / (back - 1) as f32;
    let each = ((ls * 1.3 / gap.max(0.01)).ceil() as usize).max(1);
    for (j, name) in names.iter().enumerate().step_by(each) {
        let p = put(1., j as f32 / (back - 1) as f32, 0.);
        let t = ctx.fit(name, ls, right - 6.);
        ctx.text(p[0] + 5., p[1], &t, ls, TEXT, HAlign::Left, VAlign::Middle);
    }
}
