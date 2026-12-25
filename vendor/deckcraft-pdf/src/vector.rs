//! (Studio addition.) A slide written as what it is made of: its shapes as
//! paths, its letters as text in their own faces, its pictures as pictures.
//! Upstream put one picture of the whole slide on the page and unseen text
//! over it. What a PDF cannot say, a blur and a layer cut out of another, is
//! a picture of that part alone ([`deckcraft_render::canvas::play`]).

use std::collections::HashMap;
use std::sync::Arc;

use deckcraft_render::canvas::{Op, play};
use krilla::color::rgb;
use krilla::geom::{Point, Size};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, LinearGradient, Paint, RadialGradient, SpreadMethod, Stop, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{GlyphId, KrillaGlyph};
use kurbo::Affine;

use super::{Exporter, tf, to_path};

/// How finely what is a picture is drawn, in pixels to a point.
const FINE: f64 = 2.5;
/// A picture with more pixels than this and nothing to see through is
/// packed as a photo.
const PHOTO: usize = 160_000;

/// The pictures written so far, by where their pixels are held: one on the
/// master is written once for all the slides.
pub(super) type Pictures = HashMap<usize, Option<Image>>;

fn norm(v: f32) -> NormalizedF32 {
    NormalizedF32::new(if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }).unwrap_or(NormalizedF32::ONE)
}

/// Whether a layer can be written as one: no blur in it, and nothing cut
/// out of what is under it.
fn plain(ops: &[Op]) -> bool {
    use peniko::{Compose, Mix};
    ops.iter().all(|op| match op {
        Op::Push { blend, blur, .. } => blur.is_none() && blend.is_none_or(|b| b.mix == Mix::Normal && b.compose == Compose::SrcOver),
        _ => true,
    })
}

/// Where the layer opened at `at` ends.
fn end_of(ops: &[Op], at: usize) -> usize {
    let mut depth = 0;
    for (i, op) in ops.iter().enumerate().skip(at) {
        match op {
            Op::Push { .. } => depth += 1,
            Op::Pop => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    ops.len().saturating_sub(1)
}

/// Pixels as a picture of the file's: a large one with nothing to see
/// through as a photo, any other pixel for pixel.
fn image_of(mut rgba: Vec<u8>, width: u32, height: u32) -> Option<Image> {
    if width == 0 || height == 0 {
        return None;
    }
    let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    if opaque && rgba.len() / 4 > PHOTO {
        let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let mut jpeg = Vec::new();
        let made = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode(&rgb, width, height, image::ExtendedColorType::Rgb8);
        if made.is_ok()
            && let Ok(image) = Image::from_jpeg(jpeg.into(), true)
        {
            return Some(image);
        }
    }
    // Straight, as a PDF has them.
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(Image::from_rgba8(rgba, width, height))
}

impl Exporter<'_> {
    pub(super) fn ops(&mut self, s: &mut Surface, ops: &[Op], view: Affine) {
        let mut i = 0;
        // How many things each layer open pushed on the page.
        let mut open: Vec<usize> = Vec::new();
        while let Some(op) = ops.get(i) {
            match op {
                Op::Fill { path, even_odd, paint, at } => self.fill(s, path, *even_odd, paint, view * *at),
                Op::Stroke { path, stroke, paint, at } => {
                    if let (Some(path), Some((paint, opacity))) = (to_path(path), paint_of(paint)) {
                        s.push_transform(&tf(view * *at));
                        s.set_fill(None);
                        s.set_stroke(Some(Stroke {
                            paint,
                            width: stroke.width.max(0.01) as f32,
                            miter_limit: stroke.miter_limit as f32,
                            line_cap: match stroke.start_cap {
                                kurbo::Cap::Butt => LineCap::Butt,
                                kurbo::Cap::Round => LineCap::Round,
                                kurbo::Cap::Square => LineCap::Square,
                            },
                            line_join: match stroke.join {
                                kurbo::Join::Bevel => LineJoin::Bevel,
                                kurbo::Join::Miter => LineJoin::Miter,
                                kurbo::Join::Round => LineJoin::Round,
                            },
                            opacity,
                            dash: (!stroke.dash_pattern.is_empty()).then(|| StrokeDash { array: stroke.dash_pattern.iter().map(|v| *v as f32).collect(), offset: stroke.dash_offset as f32 }),
                        }));
                        s.draw_path(&path);
                        s.set_stroke(None);
                        s.pop();
                    }
                }
                Op::Words { run, at, opacity } => self.words(s, run, view * *at, *opacity),
                Op::Push { clip, at, opacity, .. } => {
                    let end = end_of(ops, i);
                    if !plain(&ops[i..=end]) {
                        self.drawn(s, &ops[i..=end], view);
                        i = end + 1;
                        continue;
                    }
                    let mut pushed = 0;
                    if let Some(o) = opacity.filter(|o| *o < 0.999) {
                        s.push_opacity(norm(o));
                        pushed += 1;
                    }
                    if let Some(clip) = clip.as_ref().and_then(|c| to_path(&(view * *at * c))) {
                        s.push_clip_path(&clip, &FillRule::NonZero);
                        pushed += 1;
                    }
                    open.push(pushed);
                }
                Op::Pop => (0..open.pop().unwrap_or(0)).for_each(|_| s.pop()),
            }
            i += 1;
        }
        (0..open.into_iter().sum()).for_each(|_| s.pop());
    }

    fn fill(&mut self, s: &mut Surface, path: &kurbo::BezPath, even_odd: bool, paint: &vello_cpu::PaintType, at: Affine) {
        let Some(outline) = to_path(path) else { return };
        if let peniko::Brush::Image(image) = paint {
            // A picture's pixels stand from the corner of what it fills.
            let vello_cpu::ImageSource::Pixmap(pixels) = &image.image else { return };
            let key = Arc::as_ptr(pixels) as usize;
            let (w, h) = (u32::from(pixels.width()), u32::from(pixels.height()));
            let held = self.pictures.entry(key).or_insert_with(|| image_of(pixels.data_as_u8_slice().to_vec(), w, h)).clone();
            // Held for as long as its place is its name.
            self.held.push(pixels.clone());
            if let (Some(image), Some(size)) = (held, Size::from_wh(w as f32, h as f32)) {
                s.push_transform(&tf(at));
                s.push_clip_path(&outline, &FillRule::NonZero);
                s.draw_image(image, size);
                s.pop();
                s.pop();
            }
            return;
        }
        let Some((paint, opacity)) = paint_of(paint) else { return };
        s.push_transform(&tf(at));
        s.set_stroke(None);
        s.set_fill(Some(Fill { paint, opacity, rule: if even_odd { FillRule::EvenOdd } else { FillRule::NonZero } }));
        s.draw_path(&outline);
        s.set_fill(None);
        s.pop();
    }

    fn words(&mut self, s: &mut Surface, run: &deckcraft_text::GlyphRun, at: Affine, opacity: f64) {
        let Some(&(_, x0, y0)) = run.glyphs.first() else { return };
        if run.size <= 0.0 {
            return;
        }
        // What each letter says: one letter to a character, and the letters
        // after the first of what one character is drawn with say nothing.
        let mut text = String::new();
        let mut last = None;
        let mut ranges = Vec::with_capacity(run.glyphs.len());
        for i in 0..run.glyphs.len() {
            let from = text.len();
            match run.cells.get(i) {
                Some((at, _)) if last == Some(*at) => {}
                Some((at, c)) => {
                    last = Some(*at);
                    text.push(*c);
                }
                None if run.cells.is_empty() => text.push('•'),
                None => {}
            }
            ranges.push(from..text.len());
        }
        let color = rgb::Color::new(run.color.r, run.color.g, run.color.b);
        let alpha = norm((run.alpha * opacity * f64::from(run.color.a) / 255.0) as f32);
        let skew = if run.fake_italic { Affine::new([1.0, 0.0, -0.2, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
        let line = |c: rgb::Color, width: f64, opacity| Stroke { paint: c.into(), width: width as f32, opacity, line_join: LineJoin::Round, ..Default::default() };
        let stroke = match run.outline {
            Some((c, width)) => Some(line(rgb::Color::new(c.r, c.g, c.b), width, norm((opacity * f64::from(c.a) / 255.0) as f32))),
            None if run.fake_bold => Some(line(color, run.size * 0.025, alpha)),
            None => None,
        };
        let shown = run.alpha > 0.0 && run.color.a > 0;
        if !shown && stroke.is_none() {
            return;
        }
        s.push_transform(&tf(at * Affine::translate((x0, y0)) * skew));
        s.set_fill(shown.then(|| Fill { paint: color.into(), opacity: alpha, rule: FillRule::NonZero }));
        s.set_stroke(stroke);
        match self.font(&run.face) {
            Some(font) => {
                let upem = run.face.upem.max(1.0);
                let glyphs: Vec<KrillaGlyph> = run
                    .glyphs
                    .iter()
                    .enumerate()
                    .zip(ranges)
                    .map(|((i, g), range)| {
                        let next = run.glyphs.get(i + 1).map_or(g.1 + run.face.advance(g.0) * run.size / upem, |n| n.1);
                        KrillaGlyph::new(GlyphId::new(g.0), ((next - g.1) / run.size) as f32, 0.0, ((y0 - g.2) / run.size) as f32, 0.0, range, None)
                    })
                    .collect();
                s.draw_glyphs(Point::from_xy(0.0, 0.0), &glyphs, font, &text, run.size as f32, false);
            }
            // A face that cannot go in the file: its letters as they are drawn.
            None => {
                let k = run.size / run.face.upem.max(1.0);
                for (g, x, y) in &run.glyphs {
                    let mut path = (*deckcraft_fonts::FontDb::global().outline(&run.face, *g)).clone();
                    path.apply_affine(Affine::translate((x - x0, y - y0)) * Affine::scale(k));
                    if let Some(path) = to_path(&path) {
                        s.draw_path(&path);
                    }
                }
            }
        }
        s.set_fill(None);
        s.set_stroke(None);
        s.pop();
    }

    /// A part of the slide as a picture in its place, cut to what is seen.
    fn drawn(&mut self, s: &mut Surface, ops: &[Op], view: Affine) {
        let (w, h) = (self.pres.slide_size.width.max(1.0), self.pres.slide_size.height.max(1.0));
        let shot = play(ops, w, h, FINE);
        let (width, height) = (shot.width as usize, shot.height as usize);
        let seen = |x: usize, y: usize| shot.pixels.get((y * width + x) * 4 + 3).is_some_and(|a| *a > 0);
        let Some(top) = (0..height).find(|y| (0..width).any(|x| seen(x, *y))) else { return };
        let bottom = (top..height).rev().find(|y| (0..width).any(|x| seen(x, *y))).unwrap_or(top) + 1;
        let left = (0..width).find(|x| (top..bottom).any(|y| seen(*x, y))).unwrap_or(0);
        let right = (left..width).rev().find(|x| (top..bottom).any(|y| seen(*x, y))).unwrap_or(left) + 1;
        let cut: Vec<u8> = (top..bottom).flat_map(|y| shot.pixels[(y * width + left) * 4..(y * width + right) * 4].iter().copied()).collect();
        let (cw, ch) = (right - left, bottom - top);
        let k = (w / width as f64, h / height as f64);
        if let (Some(image), Some(size)) = (image_of(cut, cw as u32, ch as u32), Size::from_wh((cw as f64 * k.0) as f32, (ch as f64 * k.1) as f32)) {
            s.push_transform(&tf(view * Affine::translate((left as f64 * k.0, top as f64 * k.1))));
            s.draw_image(image, size);
            s.pop();
        }
    }
}

/// A paint as the PDF has one, and how much of it is seen; none for a
/// picture, which is no paint there.
fn paint_of(paint: &vello_cpu::PaintType) -> Option<(Paint, NormalizedF32)> {
    use peniko::{Brush, GradientKind};
    let straight = |c: peniko::Color| {
        let c = c.to_rgba8();
        (rgb::Color::new(c.r, c.g, c.b), norm(f32::from(c.a) / 255.0))
    };
    match paint {
        Brush::Solid(c) => {
            let (color, opacity) = straight(*c);
            Some((color.into(), opacity))
        }
        Brush::Gradient(g) => {
            let stops: Vec<Stop> = g
                .stops
                .iter()
                .map(|stop| {
                    let (color, opacity) = straight(stop.color.to_alpha_color());
                    Stop { offset: norm(stop.offset), color: color.into(), opacity }
                })
                .collect();
            let transform = Default::default();
            let paint = match &g.kind {
                GradientKind::Linear(l) => LinearGradient { x1: l.start.x as f32, y1: l.start.y as f32, x2: l.end.x as f32, y2: l.end.y as f32, transform, spread_method: SpreadMethod::Pad, stops, anti_alias: true }.into(),
                GradientKind::Radial(r) => RadialGradient {
                    fx: r.start_center.x as f32,
                    fy: r.start_center.y as f32,
                    fr: r.start_radius,
                    cx: r.end_center.x as f32,
                    cy: r.end_center.y as f32,
                    cr: r.end_radius,
                    transform,
                    spread_method: SpreadMethod::Pad,
                    stops,
                    anti_alias: true,
                }
                .into(),
                GradientKind::Sweep(_) => return None,
            };
            Some((paint, NormalizedF32::ONE))
        }
        Brush::Image(_) => None,
    }
}
