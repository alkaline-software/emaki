//! (Studio addition.) What a slide is drawn on: the rasterizer, or a tape of
//! what was asked of it. The tape is for who writes the slide in another
//! form, a PDF's: the same drawing, shape for shape and letter for letter,
//! whatever it is drawn on. A part of it can be played on the rasterizer
//! again ([`play`]): what another form cannot say, a blur, is a picture there.

use kurbo::{Affine, BezPath, Rect, Shape as _, Stroke};
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::{PaintType, RenderSettings, Resources, peniko};

/// A blur over a layer: how far it spreads, in the canvas's own units.
#[derive(Clone, Copy, Debug)]
pub struct Blur(pub f64);

impl Blur {
    fn filter(self, by: f64) -> Filter {
        Filter::from_primitive(FilterPrimitive::GaussianBlur { std_deviation: (self.0 * by).clamp(0.0, 500.0) as f32, edge_mode: EdgeMode::None })
    }
}

/// One thing asked of the canvas.
#[derive(Clone)]
pub enum Op {
    Fill { path: BezPath, even_odd: bool, paint: PaintType, at: Affine },
    Stroke { path: BezPath, stroke: Stroke, paint: PaintType, at: Affine },
    /// A run of letters, faded by `opacity`.
    Words { run: Box<deckcraft_text::GlyphRun>, at: Affine, opacity: f64 },
    Push { clip: Option<BezPath>, at: Affine, blend: Option<peniko::BlendMode>, opacity: Option<f32>, blur: Option<Blur> },
    Pop,
}

struct Tape {
    ops: Vec<Op>,
    at: Affine,
    paint: PaintType,
    stroke: Stroke,
    even_odd: bool,
}

enum On {
    Pixels(Box<vello_cpu::RenderContext>),
    Tape(Box<Tape>),
}

pub struct RenderContext(On);

impl RenderContext {
    pub fn new_with(width: u16, height: u16, settings: RenderSettings) -> Self {
        RenderContext(On::Pixels(Box::new(vello_cpu::RenderContext::new_with(width, height, settings))))
    }

    pub fn tape() -> Self {
        RenderContext(On::Tape(Box::new(Tape { ops: Vec::new(), at: Affine::IDENTITY, paint: peniko::Color::BLACK.into(), stroke: Stroke::default(), even_odd: false })))
    }

    pub fn taken(self) -> Vec<Op> {
        match self.0 {
            On::Tape(t) => t.ops,
            On::Pixels(_) => Vec::new(),
        }
    }

    /// How many pixels a picture is wanted in for one of the canvas's units:
    /// a tape's is a point, and what is made of it is looked at closely.
    pub(crate) fn fineness(&self) -> f64 {
        if matches!(self.0, On::Tape(_)) { 3.0 } else { 1.0 }
    }

    pub fn set_transform(&mut self, at: Affine) {
        match &mut self.0 {
            On::Pixels(c) => c.set_transform(at),
            On::Tape(t) => t.at = at,
        }
    }

    pub fn set_paint(&mut self, paint: impl Into<PaintType>) {
        match &mut self.0 {
            On::Pixels(c) => c.set_paint(paint),
            On::Tape(t) => t.paint = paint.into(),
        }
    }

    pub fn set_stroke(&mut self, stroke: Stroke) {
        match &mut self.0 {
            On::Pixels(c) => c.set_stroke(stroke),
            On::Tape(t) => t.stroke = stroke,
        }
    }

    pub fn set_fill_rule(&mut self, rule: peniko::Fill) {
        match &mut self.0 {
            On::Pixels(c) => c.set_fill_rule(rule),
            On::Tape(t) => t.even_odd = rule == peniko::Fill::EvenOdd,
        }
    }

    pub fn fill_path(&mut self, path: &BezPath) {
        match &mut self.0 {
            On::Pixels(c) => c.fill_path(path),
            On::Tape(t) => t.ops.push(Op::Fill { path: path.clone(), even_odd: t.even_odd, paint: t.paint.clone(), at: t.at }),
        }
    }

    pub fn fill_rect(&mut self, rect: &Rect) {
        match &mut self.0 {
            On::Pixels(c) => c.fill_rect(rect),
            On::Tape(_) => self.fill_path(&rect.to_path(0.1)),
        }
    }

    pub fn stroke_path(&mut self, path: &BezPath) {
        match &mut self.0 {
            On::Pixels(c) => c.stroke_path(path),
            On::Tape(t) => t.ops.push(Op::Stroke { path: path.clone(), stroke: t.stroke.clone(), paint: t.paint.clone(), at: t.at }),
        }
    }

    /// A run of letters kept whole on a tape: whether it was.
    pub(crate) fn keeps_words(&mut self, run: &deckcraft_text::GlyphRun, at: Affine, opacity: f64) -> bool {
        let On::Tape(t) = &mut self.0 else { return false };
        t.ops.push(Op::Words { run: Box::new(run.clone()), at, opacity });
        true
    }

    pub fn push_layer(&mut self, clip: Option<&BezPath>, blend: Option<peniko::BlendMode>, opacity: Option<f32>, mask: Option<vello_cpu::Mask>, blur: Option<Blur>) {
        match &mut self.0 {
            On::Pixels(c) => c.push_layer(clip, blend, opacity, mask, blur.map(|b| b.filter(1.0))),
            On::Tape(t) => t.ops.push(Op::Push { clip: clip.cloned(), at: t.at, blend, opacity, blur }),
        }
    }

    pub fn push_clip_layer(&mut self, path: &BezPath) {
        self.push_layer(Some(path), None, None, None, None);
    }

    pub fn pop_layer(&mut self) {
        match &mut self.0 {
            On::Pixels(c) => c.pop_layer(),
            On::Tape(t) => t.ops.push(Op::Pop),
        }
    }

    pub fn flush(&mut self) {
        if let On::Pixels(c) = &mut self.0 {
            c.flush();
        }
    }

    pub fn render(&mut self, to: vello_cpu::PixmapMut, resources: &mut Resources) {
        if let On::Pixels(c) = &mut self.0 {
            c.render(to, resources);
        }
    }
}

/// A part of a tape drawn as a picture on nothing: `width` by `height` of the
/// tape's units, so many pixels to each.
pub fn play(ops: &[Op], width: f64, height: f64, pixels: f64) -> crate::Image {
    let side = |v: f64| (v * pixels).round().clamp(1.0, 16_000.0) as u16;
    let (w, h) = (side(width), side(height));
    let by = Affine::scale(pixels);
    // A layer with a blur is drawn on one thread alone (`needs_filters`).
    let mut ctx = RenderContext::new_with(w, h, RenderSettings { num_threads: 0, ..Default::default() });
    for op in ops {
        match op {
            Op::Fill { path, even_odd, paint, at } => {
                ctx.set_transform(by * *at);
                ctx.set_paint(paint.clone());
                ctx.set_fill_rule(if *even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
                ctx.fill_path(path);
                ctx.set_fill_rule(peniko::Fill::NonZero);
            }
            Op::Stroke { path, stroke, paint, at } => {
                ctx.set_transform(by * *at);
                ctx.set_paint(paint.clone());
                ctx.set_stroke(stroke.clone());
                ctx.stroke_path(path);
            }
            Op::Words { run, at, opacity } => {
                for (gid, x, y) in &run.glyphs {
                    crate::draw_glyph(&mut ctx, run, *gid, by * *at * Affine::translate((*x, *y)), *opacity);
                }
            }
            Op::Push { clip, at, blend, opacity, blur } => {
                ctx.set_transform(by * *at);
                ctx.push_layer(clip.as_ref(), *blend, *opacity, None, blur.map(|b| Blur(b.0 * pixels)));
            }
            Op::Pop => ctx.pop_layer(),
        }
    }
    ctx.flush();
    let mut out = vec![0u8; w as usize * h as usize * 4];
    if let Some(to) = vello_cpu::PixmapMut::new(w, h, &mut out) {
        ctx.render(to, &mut Resources::default());
    }
    crate::Image { width: w as u32, height: h as u32, pixels: out }
}
