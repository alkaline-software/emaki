//! Fills: solid, gradient, picture and pattern paints.

use deckcraft_color::Rgba;
use deckcraft_geom::preset::FillMode;
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{Fill, GradientShape, PictureFill, PictureMode};
use deckcraft_model::{PhType, Presentation};
use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use crate::canvas::RenderContext;
use vello_cpu::peniko;

use crate::{color, images, shade};

#[allow(clippy::too_many_arguments)]
pub fn fill_path(
    ctx: &mut RenderContext,
    rctx: &Ctx,
    fill: &Fill,
    ph: Option<Rgba>,
    path: &BezPath,
    bounds: Rect,
    m: Affine,
    mode: FillMode,
    alpha: f64,
    pres: &Presentation,
) {
    ctx.set_transform(m);
    match fill {
        Fill::None | Fill::Group | Fill::Background => {}
        Fill::Solid { color: c } => {
            let col = shade(rctx.color(c, ph), mode);
            ctx.set_paint(color(col, alpha));
            ctx.fill_path(path);
        }
        Fill::Gradient(g) => {
            if g.stops.is_empty() {
                return;
            }
            let mut stops: Vec<(f32, peniko::Color)> =
                g.stops.iter().map(|s| (s.pos.clamp(0.0, 1.0) as f32, color(shade(rctx.color(&s.color, ph), mode), alpha))).collect();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let stops: Vec<peniko::ColorStop> = mixed(&stops).into_iter().map(|(o, c)| peniko::ColorStop { offset: o, color: c.into() }).collect();
            let grad = match &g.shape {
                GradientShape::Linear { angle, .. } => {
                    // Angle measured clockwise from left→right; span the bounds along that direction.
                    let a = angle.to_radians();
                    let (dx, dy) = (a.cos(), a.sin());
                    let c = bounds.center();
                    let half = (bounds.width() * dx.abs() + bounds.height() * dy.abs()) / 2.0;
                    peniko::Gradient::new_linear(Point::new(c.x - dx * half, c.y - dy * half), Point::new(c.x + dx * half, c.y + dy * half))
                        .with_stops(stops.as_slice())
                }
                GradientShape::Path { focus, .. } => {
                    let fx = bounds.x0 + bounds.width() * (focus[0] + (1.0 - focus[2])) / 2.0;
                    let fy = bounds.y0 + bounds.height() * (focus[1] + (1.0 - focus[3])) / 2.0;
                    // Reach the farthest corner, so a gradient from a corner covers the whole box.
                    let r = [(bounds.x0, bounds.y0), (bounds.x1, bounds.y0), (bounds.x0, bounds.y1), (bounds.x1, bounds.y1)]
                        .iter()
                        .map(|(x, y)| ((x - fx).powi(2) + (y - fy).powi(2)).sqrt())
                        .fold(1e-6, f64::max);
                    peniko::Gradient::new_radial(Point::new(fx, fy), r as f32).with_stops(stops.as_slice())
                }
            };
            ctx.set_paint(grad);
            ctx.fill_path(path);
        }
        Fill::Picture(pf) => {
            ctx.push_clip_layer(path);
            picture(ctx, pres, pf, bounds, m, None);
            ctx.pop_layer();
        }
        Fill::Pattern(p) => {
            let fg = rctx.color(&p.fg, ph);
            let bg = rctx.color(&p.bg, ph);
            ctx.set_paint(color(bg, alpha));
            ctx.fill_path(path);
            ctx.push_clip_layer(path);
            ctx.set_paint(color(fg, alpha));
            pattern(ctx, &p.preset, bounds);
            ctx.pop_layer();
        }
    }
}

/// PowerPoint's patterns, eight rows of eight bits each, the first bit at the left: read off its own pages. (Studio addition: upstream drew every one as dots or bars. The product's reader of a .ppt tells a pattern by them.)
#[rustfmt::skip]
pub fn bits(preset: &str) -> [u8; 8] {
    match preset {
        "pct5" => [0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00],
        "pct10" => [0x80, 0x00, 0x08, 0x00, 0x80, 0x00, 0x08, 0x00],
        "pct20" => [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00],
        "pct25" => [0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22],
        "pct30" => [0xaa, 0x44, 0xaa, 0x11, 0xaa, 0x44, 0xaa, 0x11],
        "pct40" => [0xaa, 0x55, 0xaa, 0x51, 0xaa, 0x55, 0xaa, 0x15],
        "pct50" => [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
        "pct60" => [0xee, 0x55, 0xbb, 0x55, 0xee, 0x55, 0xbb, 0x55],
        "pct70" => [0x77, 0xdd, 0x77, 0xdd, 0x77, 0xdd, 0x77, 0xdd],
        "pct75" => [0x77, 0xff, 0xdd, 0xff, 0x77, 0xff, 0xdd, 0xff],
        "pct80" => [0xef, 0xff, 0xfe, 0xff, 0xef, 0xff, 0xfe, 0xff],
        "pct90" => [0xff, 0xff, 0xff, 0xf7, 0xff, 0xff, 0xff, 0x7f],
        "horz" => [0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        "vert" => [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "ltHorz" => [0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00],
        "ltVert" => [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88],
        "dkHorz" => [0xff, 0xff, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00],
        "dkVert" => [0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc],
        "narHorz" => [0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00],
        "narVert" => [0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55],
        "dashHorz" => [0xf0, 0x00, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x00],
        "dashVert" => [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08],
        "cross" | "lgGrid" => [0xff, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "dnDiag" => [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
        "upDiag" => [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80],
        "ltDnDiag" => [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
        "ltUpDiag" => [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88],
        "dkDnDiag" => [0xcc, 0x66, 0x33, 0x99, 0xcc, 0x66, 0x33, 0x99],
        "dkUpDiag" => [0x33, 0x66, 0xcc, 0x99, 0x33, 0x66, 0xcc, 0x99],
        "wdDnDiag" => [0xc1, 0xe0, 0x70, 0x38, 0x1c, 0x0e, 0x07, 0x83],
        "wdUpDiag" => [0x83, 0x07, 0x0e, 0x1c, 0x38, 0x70, 0xe0, 0xc1],
        "dashDnDiag" => [0x00, 0x00, 0x88, 0x44, 0x22, 0x11, 0x00, 0x00],
        "dashUpDiag" => [0x00, 0x00, 0x11, 0x22, 0x44, 0x88, 0x00, 0x00],
        "diagCross" => [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
        "smCheck" => [0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66, 0x99],
        "lgCheck" => [0xf0, 0xf0, 0xf0, 0xf0, 0x0f, 0x0f, 0x0f, 0x0f],
        "smGrid" => [0xff, 0x88, 0x88, 0x88, 0xff, 0x88, 0x88, 0x88],
        "dotGrid" => [0xaa, 0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00],
        "smConfetti" => [0x80, 0x08, 0x40, 0x02, 0x10, 0x01, 0x20, 0x04],
        "lgConfetti" => [0xb1, 0x30, 0x03, 0x1b, 0xd8, 0xc0, 0x0c, 0x8d],
        "horzBrick" => [0xff, 0x80, 0x80, 0x80, 0xff, 0x08, 0x08, 0x08],
        "diagBrick" => [0x01, 0x02, 0x04, 0x08, 0x18, 0x24, 0x42, 0x81],
        "solidDmnd" => [0x10, 0x38, 0x7c, 0xfe, 0x7c, 0x38, 0x10, 0x00],
        "openDmnd" => [0x82, 0x44, 0x28, 0x10, 0x28, 0x44, 0x82, 0x01],
        "dotDmnd" => [0x80, 0x00, 0x22, 0x00, 0x08, 0x00, 0x22, 0x00],
        "plaid" => [0xaa, 0x55, 0xaa, 0x55, 0xf0, 0xf0, 0xf0, 0xf0],
        "sphere" => [0x77, 0x89, 0x8f, 0x8f, 0x77, 0x98, 0xf8, 0xf8],
        "weave" => [0x88, 0x54, 0x22, 0x45, 0x88, 0x14, 0x22, 0x51],
        "divot" => [0x00, 0x10, 0x08, 0x10, 0x00, 0x80, 0x01, 0x80],
        "shingle" => [0x03, 0x84, 0x48, 0x30, 0x0c, 0x02, 0x01, 0x01],
        "wave" => [0x00, 0x18, 0x25, 0xc0, 0x00, 0x18, 0x25, 0xc0],
        "trellis" => [0xff, 0x66, 0xff, 0x99, 0xff, 0x66, 0xff, 0x99],
        "zigZag" => [0x81, 0x42, 0x24, 0x18, 0x81, 0x42, 0x24, 0x18],
        _ => [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
    }
}

/// Draw a pattern's foreground marks over `bounds`: a bit is a point, counted from the shape's corner.
fn pattern(ctx: &mut RenderContext, preset: &str, b: Rect) {
    let bits = bits(preset);
    let (w, h) = (b.width(), b.height());
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return;
    }
    // One too large to have a mark a point has larger ones.
    let cell = (w.max(h) / 2_000.0).max(1.0);
    let (nx, ny) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
    let mut p = BezPath::new();
    let on = |i: usize, j: usize| bits.get(j % 8).is_some_and(|r| r & (0x80 >> (i % 8)) != 0);
    for j in 0..ny {
        let y = b.y0 + j as f64 * cell;
        let mut i = 0;
        while i < nx {
            let from = i;
            while i < nx && on(i, j) {
                i += 1;
            }
            if i > from {
                p.extend(Rect::new(b.x0 + from as f64 * cell, y, b.x0 + i as f64 * cell, y + cell).path_elements(0.1));
            }
            i += 1;
        }
    }
    ctx.fill_path(&p);
}

/// The colors between two stops. PowerPoint mixes the numbers when there are three or more, and leans to the light when there are two alone: a channel that falls does so slowly at first, and one that rises fast. Read off its window and its pages. (Studio addition.)
fn mixed(stops: &[(f32, peniko::Color)]) -> Vec<(f32, peniko::Color)> {
    const STEPS: usize = 12;
    let [(p, a), (q, b)] = stops else { return stops.to_vec() };
    let (ca, cb) = (a.components, b.components);
    (0..=STEPS)
        .map(|k| {
            let t = k as f32 / STEPS as f32;
            let lean = |i: usize| ca[i] + (cb[i] - ca[i]) * if cb[i] < ca[i] { t * t } else { 1.0 - (1.0 - t) * (1.0 - t) };
            (p + (q - p) * t, peniko::Color::new([lean(0), lean(1), lean(2), ca[3] + (cb[3] - ca[3]) * t]))
        })
        .collect()
}

/// Draw a picture fill into `bounds` (shape-local) honouring crop and stretch/tile modes; an animated
/// GIF shows its frame at `gif_time` seconds.
pub fn picture(ctx: &mut RenderContext, pres: &Presentation, pf: &PictureFill, bounds: Rect, m: Affine, gif_time: Option<f64>) {
    // What has its outcome beside it is drawn from that, as PowerPoint draws it; a recoloring has its two colors by their numbers. (Studio addition.)
    let mut own = pf.clone();
    if let Some(b) = own.baked.take().filter(|b| pres.media(*b).is_some()) {
        own.media = b;
        own.adjust = deckcraft_model::style::PictureAdjust { grayscale: pf.adjust.grayscale, duotone: pf.adjust.duotone.clone(), clear_color: pf.adjust.clear_color, ..Default::default() };
    }
    if let (Some((a, b)), Some(scheme)) = (own.adjust.duotone.take(), pres.masters.first().map(|m| m.scheme())) {
        let rgb = |c: &deckcraft_model::ColorRef| deckcraft_model::ColorRef::rgb(c.resolve(&scheme, None));
        own.adjust.duotone = Some((rgb(&a), rgb(&b)));
    }
    let pf = &own;
    let Some(item) = pres.media(pf.media) else {
        missing(ctx, bounds);
        return;
    };
    let px_scale = crate::scale_of(m) * ctx.fineness();
    let want = (bounds.width().max(bounds.height()) * px_scale).max(1.0);
    let frame = gif_time.and_then(|t| images::gif_pixmap(&item.data, &pf.adjust, t));
    let Some(pm) = frame.or_else(|| images::decode_for(&item.data, want, &pf.adjust)) else {
        missing(ctx, bounds);
        return;
    };
    let (iw, ih) = (pm.width() as f64, pm.height() as f64);
    if iw < 1.0 || ih < 1.0 {
        return;
    }
    let dest = match &pf.mode {
        PictureMode::Stretch { fill_rect } => {
            let [l, t, r, b] = *fill_rect;
            let inner = Rect::new(
                bounds.x0 + l * bounds.width(),
                bounds.y0 + t * bounds.height(),
                bounds.x1 - r * bounds.width(),
                bounds.y1 - b * bounds.height(),
            );
            crate::crop_dest(inner, pf.crop)
        }
        PictureMode::Tile { .. } => bounds,
    };
    let alpha = pf.alpha.unwrap_or(1.0).clamp(0.0, 1.0);
    let image = vello_cpu::Image {
        image: vello_cpu::ImageSource::Pixmap(pm.clone()),
        sampler: peniko::ImageSampler { quality: peniko::ImageQuality::High, ..Default::default() },
    };
    if let PictureMode::Tile { sx, sy, tx, ty, .. } = &pf.mode {
        let (sx, sy) = (if *sx > 0.0 { *sx } else { 1.0 }, if *sy > 0.0 { *sy } else { 1.0 });
        let tile_w = iw * 0.75 * sx;
        let tile_h = ih * 0.75 * sy;
        let nx = ((bounds.width() / tile_w.max(1.0)).ceil() as i64).clamp(0, 200);
        let ny = ((bounds.height() / tile_h.max(1.0)).ceil() as i64).clamp(0, 200);
        for j in -1..=ny {
            for i in -1..=nx {
                let r = Rect::new(bounds.x0 + tx + i as f64 * tile_w, bounds.y0 + ty + j as f64 * tile_h, 0.0, 0.0);
                let r = Rect::new(r.x0, r.y0, r.x0 + tile_w, r.y0 + tile_h);
                draw_image(ctx, &image, iw, ih, r, m, alpha);
            }
        }
        return;
    }
    draw_image(ctx, &image, iw, ih, dest, m, alpha);
}

fn draw_image(ctx: &mut RenderContext, image: &vello_cpu::Image, iw: f64, ih: f64, dest: Rect, m: Affine, alpha: f64) {
    let t = m * Affine::translate(dest.origin().to_vec2()) * Affine::scale_non_uniform(dest.width() / iw, dest.height() / ih);
    ctx.set_transform(t);
    if alpha < 0.999 {
        ctx.push_layer(None, None, Some(alpha as f32), None, None);
    }
    ctx.set_paint(image.clone());
    ctx.fill_rect(&Rect::new(0.0, 0.0, iw, ih));
    if alpha < 0.999 {
        ctx.pop_layer();
    }
}

fn missing(ctx: &mut RenderContext, b: Rect) {
    ctx.set_paint(peniko::Color::from_rgba8(230, 230, 230, 255));
    ctx.fill_rect(&b);
    ctx.set_paint(peniko::Color::from_rgba8(160, 160, 160, 255));
    ctx.set_stroke(kurbo::Stroke::new(1.0));
    let mut p = BezPath::new();
    p.move_to((b.x0, b.y0));
    p.line_to((b.x1, b.y1));
    p.move_to((b.x1, b.y0));
    p.line_to((b.x0, b.y1));
    ctx.stroke_path(&p);
}

/// The speaker / film glyph on audio and video objects without a poster.
pub fn media_glyph(ctx: &mut RenderContext, video: bool, b: Rect) {
    let s = b.width().min(b.height());
    let c = b.center();
    if video {
        let r = s * 0.18;
        ctx.set_paint(peniko::Color::from_rgba8(255, 255, 255, 220));
        ctx.fill_path(&kurbo::Circle::new(c, r * 1.4).to_path(0.1));
        let mut tri = BezPath::new();
        tri.move_to((c.x - r * 0.45, c.y - r * 0.7));
        tri.line_to((c.x + r * 0.75, c.y));
        tri.line_to((c.x - r * 0.45, c.y + r * 0.7));
        tri.close_path();
        ctx.set_paint(peniko::Color::from_rgba8(30, 30, 30, 255));
        ctx.fill_path(&tri);
        return;
    }
    let k = s / 48.0;
    let mut p = BezPath::new();
    p.move_to((c.x - 14.0 * k, c.y - 6.0 * k));
    p.line_to((c.x - 6.0 * k, c.y - 6.0 * k));
    p.line_to((c.x + 4.0 * k, c.y - 15.0 * k));
    p.line_to((c.x + 4.0 * k, c.y + 15.0 * k));
    p.line_to((c.x - 6.0 * k, c.y + 6.0 * k));
    p.line_to((c.x - 14.0 * k, c.y + 6.0 * k));
    p.close_path();
    ctx.set_paint(peniko::Color::from_rgba8(0x2E, 0x6F, 0xD8, 255));
    ctx.fill_path(&p);
    let mut w = BezPath::new();
    for r in [9.0, 15.0] {
        let arc = kurbo::Arc::new((c.x + 4.0 * k, c.y), (r * k, r * k), -0.8, 1.6, 0.0);
        w.extend(arc.path_elements(0.1));
    }
    ctx.set_stroke(kurbo::Stroke::new(2.5 * k).with_caps(kurbo::Cap::Round));
    ctx.stroke_path(&w);
}

/// A content-type icon drawn in empty picture/chart/table placeholders.
pub fn placeholder_icon(ctx: &mut RenderContext, kind: PhType, b: Rect) {
    let s = (b.width().min(b.height()) * 0.18).clamp(10.0, 48.0);
    let c = Point::new(b.center().x, b.center().y - s * 0.3);
    let r = Rect::new(c.x - s / 2.0, c.y - s / 2.0, c.x + s / 2.0, c.y + s / 2.0);
    ctx.set_paint(peniko::Color::from_rgba8(0x8C, 0x8C, 0x8C, 255));
    ctx.set_stroke(kurbo::Stroke::new(s * 0.06).with_join(kurbo::Join::Round));
    match kind {
        PhType::Chart => {
            for (i, h) in [0.45, 0.8, 0.6].iter().enumerate() {
                let x = r.x0 + s * (0.1 + 0.3 * i as f64);
                ctx.fill_rect(&Rect::new(x, r.y1 - s * h, x + s * 0.2, r.y1));
            }
        }
        PhType::Table => {
            ctx.stroke_path(&r.to_path(0.1));
            let mut p = BezPath::new();
            for k in 1..3 {
                let x = r.x0 + s * k as f64 / 3.0;
                let y = r.y0 + s * k as f64 / 3.0;
                p.move_to((x, r.y0));
                p.line_to((x, r.y1));
                p.move_to((r.x0, y));
                p.line_to((r.x1, y));
            }
            ctx.stroke_path(&p);
        }
        _ => {
            ctx.stroke_path(&r.to_path(0.1));
            let mut m = BezPath::new();
            m.move_to((r.x0, r.y1));
            m.line_to((r.x0 + s * 0.35, r.y0 + s * 0.45));
            m.line_to((r.x0 + s * 0.6, r.y0 + s * 0.7));
            m.line_to((r.x0 + s * 0.75, r.y0 + s * 0.55));
            m.line_to((r.x1, r.y1));
            m.close_path();
            ctx.fill_path(&m);
            ctx.fill_path(&kurbo::Circle::new((r.x0 + s * 0.72, r.y0 + s * 0.25), s * 0.1).to_path(0.1));
        }
    }
}
