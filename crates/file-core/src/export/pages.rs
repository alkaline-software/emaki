//! A PDF that was made, or one that was opened, as its pages: how large each
//! is, one drawn at any size, and one as a PNG. Every preview and every
//! picture comes from here, off the bytes that are written, so what shows is
//! what is made.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::{self, color::AlphaColor};
use hayro::RenderCache;

/// A page drawn: from its top to its foot, four bytes a pixel, red first.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The most pixels a page is drawn across or down: the renderer counts them
/// in sixteen bits.
const MOST: f32 = 65_000.;
/// The most of them in one picture, a quarter of a gigabyte.
const MOST_PIXELS: f32 = 64_000_000.;

pub struct Pages {
    bytes: Arc<Vec<u8>>,
    pdf: Pdf,
    settings: InterpreterSettings,
}

impl Pages {
    /// The pages of a PDF. `settings` says where a face it names and does not
    /// carry is found.
    pub fn open(bytes: Arc<Vec<u8>>, settings: InterpreterSettings) -> Result<Self, String> {
        let read = bytes.clone();
        // The parser is someone else's, and a panic off the main thread
        // would take the app with it.
        let pdf = catch_unwind(AssertUnwindSafe(|| Pdf::new(read).map_err(|e| format!("{e:?}")))).unwrap_or_else(|_| Err("the PDF could not be read".into()))?;
        if pdf.pages().is_empty() {
            return Err("there is no page in it".into());
        }
        Ok(Pages { bytes, pdf, settings })
    }

    /// Those of a PDF made here, which carries all it needs.
    pub fn made(bytes: Vec<u8>) -> Result<Self, String> {
        Self::open(Arc::new(bytes), InterpreterSettings::default())
    }

    pub fn bytes(&self) -> &Arc<Vec<u8>> {
        &self.bytes
    }

    #[allow(clippy::len_without_is_empty)] // There is always a page.
    pub fn len(&self) -> usize {
        self.pdf.pages().len()
    }

    /// A page's size in points.
    pub fn size(&self, page: usize) -> Option<(f32, f32)> {
        size(&self.pdf, page)
    }

    /// A page on white paper, so many pixels to a point, or fewer where that
    /// is more than one picture holds.
    pub fn draw(&self, page: usize, pixels: f32) -> Option<Picture> {
        draw(&self.pdf, page, pixels, [255; 4], &self.settings)
    }

    /// A part of a page, from so far down it and so tall.
    pub fn band(&self, page: usize, from: f32, tall: f32, pixels: f32) -> Option<Picture> {
        band(&self.pdf, page, from, tall, pixels, [255; 4], &self.settings)
    }

    /// A page as a PNG.
    pub fn png(&self, page: usize, pixels: f32) -> Result<Vec<u8>, String> {
        let drawn = self.draw(page, pixels).ok_or("the page could not be drawn")?;
        super::png(drawn.width, drawn.height, &drawn.rgba, self.size(page).map_or(72., |(w, _)| drawn.width as f32 / w * 72.))
    }
}

fn size(pdf: &Pdf, page: usize) -> Option<(f32, f32)> {
    pdf.pages().get(page).map(|p| p.render_dimensions()).filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0. && *h > 0.)
}

/// A page of a PDF on paper of a color, as `Pages::draw` draws one.
pub fn draw(pdf: &Pdf, page: usize, pixels: f32, paper: [u8; 4], settings: &InterpreterSettings) -> Option<Picture> {
    band(pdf, page, 0., size(pdf, page)?.1, pixels, paper, settings)
}

/// How many pixels to a point a picture so wide and tall can have, at most so
/// many.
pub fn most(w: f32, h: f32, pixels: f32) -> f32 {
    pixels.max(0.01).min(MOST / w.max(h)).min((MOST_PIXELS / (w * h)).sqrt())
}

fn band(pdf: &Pdf, page: usize, from: f32, h: f32, pixels: f32, [r, g, b, a]: [u8; 4], settings: &InterpreterSettings) -> Option<Picture> {
    let (w, whole) = size(pdf, page)?;
    let k = most(w, h, pixels);
    let (width, height) = (((w * k).round() as u16).max(1), ((h * k).round() as u16).max(1));
    catch_unwind(AssertUnwindSafe(|| {
        let page = pdf.pages().get(page)?;
        let cache = RenderCache::new();
        let mut ctx = vello_cpu::RenderContext::new(width, height);
        let place = hayro::kurbo::Affine::scale_non_uniform(width as f64 / w as f64, height as f64 / h as f64) * hayro::kurbo::Affine::translate((0., -from.clamp(0., whole) as f64)) * hayro::hayro_interpret::util::TransformExt::to_kurbo(&page.initial_transform(true));
        hayro::render_into(page, &cache, settings, &Default::default(), &mut ctx, place);
        ctx.flush();
        let mut out = vello_cpu::Pixmap::new(width, height);
        let clear = vello_cpu::RasterizerSettings { target_init: vello_cpu::TargetInit::Clear(AlphaColor::from_rgba8(r, g, b, a)), ..Default::default() };
        ctx.render_with(&mut out, &mut vello_cpu::Resources::default(), clear);
        Some(Picture { width: width as u32, height: height as u32, rgba: out.data_as_u8_slice().to_vec() })
    }))
    .ok()
    .flatten()
}
