//! Pictures of what is put in a document: an SVG drawn at a size, and
//! shapes of a drawing drawn as a slide's are, by the deck's engine.

use std::sync::{Arc, LazyLock};

use deckcraft_model::Presentation;
use gpui::{size, DevicePixels, RenderImage, SvgRenderer, SvgSize};

use super::{sample, Piece, Theme};

/// An SVG drawn `wide` pixels across, as the window draws a picture.
pub fn svg_image(svg: &str, wide: u32) -> Option<Arc<RenderImage>> {
    static SVG: LazyLock<SvgRenderer> = LazyLock::new(|| SvgRenderer::new(Arc::new(())));
    let tree = SVG.parse_svg(svg.as_bytes()).ok()?;
    let own = SVG.render_parsed(&tree, 1.).ok()?.size(0);
    let tall = (wide as f32 * own.height.0 as f32 / own.width.0.max(1) as f32).round().max(1.);
    SVG.render_parsed(&tree, SvgSize::Size(size(DevicePixels(wide as i32), DevicePixels(tall as i32)))).ok()
}

/// The same as a PNG, what it does not draw left clear.
pub fn svg_png(svg: &str, wide: u32) -> Option<Vec<u8>> {
    let shot = svg_image(svg, wide)?;
    let own = shot.size(0);
    let mut pixels = shot.as_bytes(0)?.to_vec();
    // Blue first, as the window has it.
    pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    png(own.width.0 as u32, own.height.0 as u32, pixels)
}

/// Straight pixels, red first, as a PNG.
pub fn png(w: u32, h: u32, pixels: Vec<u8>) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(w, h, pixels)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

pub fn png_of(picture: &image::RgbaImage) -> Option<Vec<u8>> {
    png(picture.width(), picture.height(), picture.as_raw().clone())
}

/// A picture's bytes as the window draws them.
pub fn image_of(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    shown(image::load_from_memory(bytes).ok()?.into_rgba8())
}

/// Straight pixels, red first, as the window draws them: blue first, and as straight.
pub fn shown(mut picture: image::RgbaImage) -> Option<Arc<RenderImage>> {
    picture.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

/// The shapes of a piece made for a slide, as the deck's engine has them.
pub fn shapes(piece: &Piece, theme: &Theme) -> Option<Presentation> {
    deckcraft_pptx::import(&sample::deck(theme, piece.size, &[vec![piece.clone()]])).ok()
}

/// A piece made for a slide, at its corner, drawn `scale` pixels a point on
/// nothing. It takes some milliseconds: the words are laid out.
pub fn shot(piece: &Piece, theme: &Theme, scale: f32) -> Option<image::RgbaImage> {
    crate::office_faces::bring([theme.words.as_str(), theme.heads.as_str()], crate::office_faces::For::Deck);
    clear(shapes(piece, theme)?, scale)
}

/// What a deck's first slide has, with no paper under it.
fn clear(mut deck: Presentation, scale: f32) -> Option<image::RgbaImage> {
    use deckcraft_model::{Shape, ShapeId, ShapeKind, Xfrm};
    /// What the engine leaves round a shape drawn by itself, in points.
    const ROUND: f64 = 8.;
    let whole = Xfrm::new(0., 0., deck.slide_size.width, deck.slide_size.height);
    let id = ShapeId(deck.alloc_id() + 100_000);
    let slide = Arc::make_mut(deck.slides.first_mut()?);
    let children = std::mem::take(&mut slide.shapes);
    slide.shapes.push(Shape { id, xfrm: Some(whole), kind: ShapeKind::Group { children, child: whole }, ..Default::default() });
    let scale = f64::from(scale);
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| deckcraft_render::render_shape(&deck, &deck.slides[0], id, scale))).ok()??;
    let round = (ROUND * scale).round() as u32;
    let size = |v: f64| ((v * scale).round() as u32).max(1);
    let picture = image::RgbaImage::from_raw(made.width, made.height, made.to_straight())?;
    Some(image::imageops::crop_imm(&picture, round, round, size(whole.w), size(whole.h)).to_image())
}

#[cfg(test)]
mod tests {
    /// Half clear, a color is as bright as it was drawn.
    #[test]
    fn what_is_half_clear_keeps_its_color() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><rect width=\"10\" height=\"10\" fill=\"#805020\" fill-opacity=\"0.5\"/></svg>";
        let made = image::load_from_memory(&super::svg_png(svg, 20).unwrap()).unwrap().into_rgba8();
        let p = made.get_pixel(10, 10).0;
        assert!(p[0].abs_diff(0x80) < 4 && p[1].abs_diff(0x50) < 4 && p[2].abs_diff(0x20) < 4 && p[3].abs_diff(128) < 3, "{p:?}");
    }
}
