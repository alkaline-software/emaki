/*!
A crate for rendering PDF files.

This crate allows you to render pages of a PDF file into bitmaps. It is supposed to be relatively
lightweight, since we do not have any dependencies on the GPU. All the rendering happens on the CPU.

The ultimate goal of this crate is to be a *feature-complete* and *performant* PDF rasterizer.
With that said, we are currently still very far away from reaching that goal: So far, no effort
has been put into performance optimizations, as we are still working on implementing missing features.
However, this crate is currently the most comprehensive and feature-complete
implementation of a PDF rasterizer in pure Rust. This claim is supported by the fact that we currently
include over 1000 PDF files in our regression test suite. The majority of those have been scraped
from the `pdf.js` and `PDFBOX` test suites and therefore represent a very large and diverse sample
of PDF files.

As mentioned, there are still some serious limitations, including lack of support for
encrypted/password-protected PDF files, blending and isolation, knockout groups as well as a range
of smaller features such as color key masking. But you should be able to render the vast majority
of PDF files without too many issues.

## Safety
This crate forbids unsafe code via a crate-level attribute.

## Examples
For usage examples, see the [example](https://github.com/LaurenzV/hayro/tree/master/hayro/examples) in
the GitHub repository.

## Cargo features
This crate has one optional feature:
- `embed-fonts`: See the description of [`hayro-interpret`](https://docs.rs/hayro-interpret/latest/hayro_interpret/#cargo-features) for more information.
*/

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use fearless_simd::Level;
use hayro_interpret::Device;
use hayro_interpret::FillRule;
use hayro_interpret::InterpreterCache;
use hayro_interpret::InterpreterSettings;
use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::util::{RectExt, TransformExt};
use hayro_interpret::{BlendMode, Context, DrawMode, DrawProps, ImageDrawProps, SoftMask};
use hayro_interpret::{ClipPath, interpret_page};
use kurbo::{Affine, BezPath, Rect, Shape};
use pic_scale::Scaler;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use hayro_interpret;
pub use hayro_interpret::hayro_syntax;
pub use kurbo;
pub use vello_cpu;

use vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::peniko::{Compose, Fill, Mix};
use vello_cpu::{Mask, Pixmap, RenderContext, peniko};

mod clip;
mod glyph;
mod image;
mod mask;
mod night;
mod paint;
mod path;

pub(crate) struct GlobalState {
    level: Level,
    outline_cache: Rc<RefCell<FxHashMap<u128, Rc<BezPath>>>>,
    scaler: Scaler,
    force_image_interpolation: bool,
    // (Studio addition.) Dark pages, and what ends a drawing nobody wants.
    pub(crate) night: bool,
    pub(crate) page_area: f64,
    pub(crate) page_extent: (f64, f64),
    stop: Option<Arc<AtomicBool>>,
}

impl GlobalState {
    pub(crate) fn new(cache: &RenderCache<'_>, settings: &RenderSettings) -> Self {
        Self {
            level: Level::new(),
            outline_cache: cache.outline_cache.clone(),
            scaler: Scaler::new(image::RESAMPLING_FUNCTION),
            force_image_interpolation: settings.force_image_interpolation,
            night: settings.night,
            page_area: f64::MAX,
            page_extent: (f64::MAX, f64::MAX),
            stop: None,
        }
    }

    /// (Studio addition.) Unwinds out of the interpreter once the drawing
    /// is not wanted any more.
    fn check(&self) {
        if self
            .stop
            .as_ref()
            .is_some_and(|stop| stop.load(Ordering::Relaxed))
        {
            std::panic::resume_unwind(Box::new(Stopped));
        }
    }
}

/// (Studio addition.) What a stopped drawing unwinds with.
#[derive(Debug, Clone, Copy)]
pub struct Stopped;

pub(crate) struct Renderer<'a> {
    global: &'a GlobalState,
    pub(crate) ctx: &'a mut RenderContext,
    pub(crate) inside_pattern: bool,
    pub(crate) soft_mask_cache: FxHashMap<u128, Mask>,
    pub(crate) in_type3_glyph: bool,
    // (Studio addition.) A mask's own colors are coverage and are kept, so
    // this is the page's `night` and false in one.
    pub(crate) night: bool,
    pub(crate) in_text: bool,
    // How deep in a layer laid over the page as a highlighter is.
    pub(crate) highlight_depth: usize,
    pub(crate) layers: Vec<bool>,
    // What words may stand on that is not paper, in the order it is laid,
    // and whether it is light there: a colored box, a picture.
    pub(crate) grounds: Vec<(Rect, bool)>,
}

impl<'r> Renderer<'r> {
    pub(crate) fn new(ctx: &'r mut RenderContext, global: &'r GlobalState) -> Self {
        Self {
            global,
            ctx,
            inside_pattern: false,
            soft_mask_cache: FxHashMap::default(),
            in_type3_glyph: false,
            night: global.night,
            in_text: false,
            highlight_depth: 0,
            layers: Vec::new(),
            grounds: Vec::new(),
        }
    }

    /// (Studio addition.) Something words may stand on, kept on a dark page.
    pub(crate) fn lay(&mut self, at: Rect, light: bool) {
        const MOST: usize = 4096;
        if self.grounds.len() < MOST && at.width() >= 6.0 && at.height() >= 6.0 {
            self.grounds.push((at, light));
        }
    }

    /// (Studio addition.) Whether words at a point of a dark page stand on
    /// something left light, where they keep the color they were written in.
    pub(crate) fn on_light(&self, at: kurbo::Point) -> bool {
        self.grounds
            .iter()
            .rev()
            .find(|(r, _)| r.contains(at))
            .is_some_and(|(_, light)| *light)
    }

    /// (Studio addition.) Whether what is painted now is laid over the page
    /// as a highlighter is, which keeps room for the words under it.
    pub(crate) fn is_highlight(&self) -> bool {
        self.highlight_depth != 0 || self.ctx.blend_mode().mix == Mix::Screen
    }

    /// (Studio addition.) Nothing of `bbox`, in device pixels, is in what
    /// is being drawn: a tile of a page skips the rest of the page.
    pub(crate) fn misses_target(&self, bbox: Rect) -> bool {
        bbox.x1 < 0.0
            || bbox.y1 < 0.0
            || bbox.x0 > f64::from(self.ctx.width())
            || bbox.y0 > f64::from(self.ctx.height())
    }

    fn child_context(&self, width: u16, height: u16) -> RenderContext {
        RenderContext::new_with(width, height, derive_settings(self.ctx.render_settings()))
    }

    fn apply_draw_props(&mut self, props: &DrawProps<'_>) {
        self.ctx.set_transform(props.transform);
        self.apply_soft_mask(props.soft_mask.as_ref());
        self.ctx
            .set_blend_mode(convert_blend_mode(props.blend_mode, self.night));
    }

    fn apply_image_props(&mut self, props: &ImageDrawProps<'_>) {
        self.ctx.set_transform(props.transform);
        self.apply_soft_mask(props.soft_mask.as_ref());
        self.ctx
            .set_blend_mode(convert_blend_mode(props.blend_mode, self.night));
    }
}

impl<'a, 'r> Device<'a> for Renderer<'r> {
    fn draw_image(&mut self, image: hayro_interpret::Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.global.check();
        Self::draw_pdf_image(self, image, props);
    }

    fn push_clip_path(&mut self, clip_path: &ClipPath) {
        Self::push_clip_path(self, clip_path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        Self::push_clip_rect(self, rect);
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend_mode: BlendMode,
    ) {
        Self::push_transparency_group(self, opacity, mask, blend_mode);
    }

    fn pop_clip(&mut self) {
        Self::pop_clip(self);
    }

    fn pop_transparency_group(&mut self) {
        Self::pop_transparency_group(self);
    }

    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, draw_mode: &DrawMode) {
        self.global.check();
        Self::draw_path(self, path, props, draw_mode);
    }

    fn draw_rect(&mut self, rect: &Rect, props: DrawProps<'a>, draw_mode: &DrawMode) {
        self.global.check();
        Self::draw_rect(self, rect, props, draw_mode);
    }

    fn draw_glyph_run(
        &mut self,
        glyph_run: &GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        draw_mode: &DrawMode,
    ) {
        self.global.check();
        Self::draw_glyph_run(self, glyph_run, props, draw_mode);
    }
}

/// A cache used by the renderer.
///
/// Ideally, such a cache should be constructed once per PDF and then reused across
/// multiple render invocations on the same document.
#[derive(Clone, Default)]
pub struct RenderCache<'a> {
    pub(crate) interpreter_cache: InterpreterCache<'a>,
    pub(crate) outline_cache: Rc<RefCell<FxHashMap<u128, Rc<BezPath>>>>,
}

impl<'a> RenderCache<'a> {
    /// (Studio addition.) The interpreter's part of the cache, for reading a
    /// page's words with what drawing it has read.
    pub fn interpreter(&self) -> &InterpreterCache<'a> {
        &self.interpreter_cache
    }

    /// Create a new render cache.
    pub fn new() -> Self {
        Self {
            interpreter_cache: InterpreterCache::new(),
            outline_cache: Rc::new(RefCell::new(FxHashMap::default())),
        }
    }
}

/// Settings for rendering a page.
#[derive(Clone, Copy, Default)]
pub struct RenderSettings {
    /// Whether all images should forcibly be rendered with bilinear interpolation.
    pub force_image_interpolation: bool,
    /// (Studio addition.) Draw the page for the dark: every paint is given
    /// its dark counterpart as it is painted, its hue kept, and pictures are
    /// left as they are. The paper is the caller's to clear to
    /// ([`NIGHT_PAPER`]).
    pub night: bool,
}

/// (Studio addition.) The paper of a page drawn with [`RenderSettings::night`].
/// A gray of no hue: it lies in windows of every color. (Darkline's own was blue.)
pub const NIGHT_PAPER: [u8; 4] = [0x28, 0x28, 0x28, 255];

/// Settings for the output pixmap.
#[derive(Clone, Copy)]
pub struct PixmapSettings {
    /// Horizontal scale factor.
    pub x_scale: f32,
    /// Vertical scale factor.
    pub y_scale: f32,
    /// Background color.
    pub bg_color: AlphaColor<Srgb>,
}

impl Default for PixmapSettings {
    fn default() -> Self {
        Self {
            x_scale: 1.0,
            y_scale: 1.0,
            bg_color: TRANSPARENT,
        }
    }
}

/// Render a page to a pixmap with the given settings.
///
/// This is a "simplified" method in case all you want to achieve is rendering a
/// page with a certain scale factor.
///
/// If you want to have more control over how exactly the page is rendered (e.g. with
/// an arbitrary transform or into a custom pixel buffer), use [`render_into`]
pub fn render<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    interpreter_settings: &InterpreterSettings,
    render_settings: &RenderSettings,
    pixmap_settings: &PixmapSettings,
) -> Pixmap {
    let (width, height) = page.render_dimensions();
    let mut ctx = RenderContext::new(
        (width * pixmap_settings.x_scale) as u16,
        (height * pixmap_settings.y_scale) as u16,
    );
    let transform = Affine::scale_non_uniform(
        pixmap_settings.x_scale as f64,
        pixmap_settings.y_scale as f64,
    ) * page.initial_transform(true).to_kurbo();
    render_into(
        page,
        cache,
        interpreter_settings,
        render_settings,
        &mut ctx,
        transform,
    );
    ctx.flush();

    let mut pixmap = Pixmap::new(ctx.width(), ctx.height());
    ctx.render_with(
        &mut pixmap,
        &mut vello_cpu::Resources::default(),
        vello_cpu::RasterizerSettings {
            target_init: vello_cpu::TargetInit::Clear(pixmap_settings.bg_color),
            ..Default::default()
        },
    );
    pixmap
}

/// Render a page into the given [`RenderContext`] with the
/// given transform.
///
/// See the [following example](https://github.com/LaurenzV/hayro/blob/main/hayro/examples/render.rs)
/// if you are unsure how to call this method.
pub fn render_into<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    interpreter_settings: &InterpreterSettings,
    render_settings: &RenderSettings,
    ctx: &mut RenderContext,
    transform: Affine,
) {
    render_into_until(
        page,
        cache,
        interpreter_settings,
        render_settings,
        ctx,
        transform,
        None,
    );
}

/// (Studio addition.) [`render_into`], ended early once `stop` is set: it
/// unwinds then, with [`Stopped`], which the caller catches.
pub fn render_into_until<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    interpreter_settings: &InterpreterSettings,
    render_settings: &RenderSettings,
    ctx: &mut RenderContext,
    transform: Affine,
    stop: Option<Arc<AtomicBool>>,
) {
    let mut state = Context::new(
        transform,
        Rect::new(0.0, 0.0, ctx.width() as f64, ctx.height() as f64),
        &cache.interpreter_cache,
        page.xref(),
        interpreter_settings.clone(),
    );
    ctx.take_current_state();
    ctx.reset_mask();
    ctx.reset_filter_effect();

    let mut global = GlobalState::new(cache, render_settings);
    let crop = page.intersected_crop_box().to_kurbo();
    let extent = transform.transform_rect_bbox(crop);
    global.page_area = transform.determinant().abs() * crop.area();
    global.page_extent = (extent.width(), extent.height());
    global.stop = stop;
    let mut device = Renderer::new(ctx, &global);
    let mut clip_path = page.intersected_crop_box().to_kurbo().to_path(0.1);
    clip_path.apply_affine(transform);
    device.push_clip_path(&ClipPath {
        path: clip_path,
        fill: FillRule::NonZero,
    });

    interpret_page(page, &mut state, &mut device);

    device.pop_clip();
}

// Just a convenience method for testing.
#[doc(hidden)]
pub fn render_pdf(
    pdf: &Pdf,
    scale: f32,
    settings: InterpreterSettings,
    range: Option<RangeInclusive<usize>>,
) -> Option<Vec<Pixmap>> {
    let cache = RenderCache::new();
    let rendered = pdf
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(idx, page)| {
            if range.clone().is_some_and(|range| !range.contains(&idx)) {
                return None;
            }

            let pixmap = render(
                page,
                &cache,
                &settings,
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );

            Some(pixmap)
        })
        .collect();

    Some(rendered)
}

pub(crate) fn derive_settings(settings: &vello_cpu::RenderSettings) -> vello_cpu::RenderSettings {
    vello_cpu::RenderSettings {
        num_threads: 0,
        ..*settings
    }
}

fn convert_fill_rule(fill_rule: FillRule) -> Fill {
    match fill_rule {
        FillRule::NonZero => Fill::NonZero,
        FillRule::EvenOdd => Fill::EvenOdd,
    }
}

fn convert_blend_mode(blend_mode: BlendMode, night: bool) -> peniko::BlendMode {
    let mix = match blend_mode {
        BlendMode::Normal => Mix::Normal,
        BlendMode::Multiply => Mix::Multiply,
        BlendMode::Screen => Mix::Screen,
        BlendMode::Overlay => Mix::Overlay,
        BlendMode::Darken => Mix::Darken,
        BlendMode::Lighten => Mix::Lighten,
        BlendMode::ColorDodge => Mix::ColorDodge,
        BlendMode::ColorBurn => Mix::ColorBurn,
        BlendMode::HardLight => Mix::HardLight,
        BlendMode::SoftLight => Mix::SoftLight,
        BlendMode::Difference => Mix::Difference,
        BlendMode::Exclusion => Mix::Exclusion,
        BlendMode::Hue => Mix::Hue,
        BlendMode::Saturation => Mix::Saturation,
        BlendMode::Color => Mix::Color,
        BlendMode::Luminosity => Mix::Luminosity,
    };

    // (Studio addition.) A highlighter multiplies, which can only darken the
    // paper: on dark paper its dual is what shows.
    let mix = match mix {
        Mix::Multiply if night => Mix::Screen,
        Mix::Screen if night => Mix::Multiply,
        Mix::Darken if night => Mix::Lighten,
        Mix::Lighten if night => Mix::Darken,
        other => other,
    };

    peniko::BlendMode::new(mix, Compose::SrcOver)
}
