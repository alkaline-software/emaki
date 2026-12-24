//! The emoji of a page. The engine's renderer fills outlines, and an emoji's
//! face has pictures and none, so its place was left empty: they are put on
//! the page's picture once it is drawn, at the pixels it is drawn for.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use image::RgbaImage;
use wordcraft_layout::display::Draw;

/// How many are kept, each at the size it was drawn for.
const KEPT: usize = 512;

type Key = (u32, u32, u32);
/// By face, glyph and pixels an em: the picture, and where it stands from
/// the glyph's place, in pixels.
static DRAWN: LazyLock<Mutex<HashMap<Key, Option<Arc<(RgbaImage, f32, f32)>>>>> = LazyLock::new(Default::default);

fn drawn(face: &wordcraft_fonts::FaceRef, gid: u32, px: f32) -> Option<Arc<(RgbaImage, f32, f32)>> {
    let key = (face.id(), gid, px.round() as u32);
    if let Some(kept) = DRAWN.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return kept.clone();
    }
    let db = wordcraft_fonts::FontDb::global();
    let made = db.glyph_picture(face, gid, px).and_then(|p| {
        let whole = image::load_from_memory_with_format(&p.png, image::ImageFormat::Png).ok()?;
        let (w, h) = ((p.w * px).round().max(1.) as u32, (p.h * px).round().max(1.) as u32);
        Some(Arc::new((whole.resize_exact(w, h, image::imageops::FilterType::CatmullRom).to_rgba8(), p.x * px, p.y * px)))
    });
    let mut all = DRAWN.lock().unwrap_or_else(|p| p.into_inner());
    if all.len() >= KEPT {
        all.clear();
    }
    all.insert(key, made.clone());
    made
}

/// Puts the emoji of what is on a page on its picture, red first and nothing
/// seen through, `scale` pixels a point. The picture may be of a part of the
/// page, `down` pixels from its top.
pub(super) fn put_on(sheet: &[Draw], pixels: &mut [u8], wide: u32, down: u32, scale: f32) {
    let tall = pixels.len() as u32 / 4 / wide.max(1);
    for draw in sheet {
        let Draw::Glyphs { face, size, glyphs, alpha, .. } = draw else { continue };
        if *alpha <= 0. {
            continue;
        }
        for &(gid, x, y) in glyphs {
            let Some(glyph) = drawn(face, gid, size * scale) else { continue };
            let (picture, dx, dy) = &*glyph;
            let (left, top) = ((x * scale + dx).round() as i64, (y * scale + dy).round() as i64 - i64::from(down));
            for (px, py, from) in picture.enumerate_pixels() {
                let (at_x, at_y) = (left + i64::from(px), top + i64::from(py));
                if from[3] == 0 || !(0..i64::from(wide)).contains(&at_x) || !(0..i64::from(tall)).contains(&at_y) {
                    continue;
                }
                let at = (at_y as usize * wide as usize + at_x as usize) * 4;
                let over = f32::from(from[3]) / 255. * alpha;
                for c in 0..3 {
                    let was = f32::from(pixels[at + c]);
                    pixels[at + c] = (was + (f32::from(from[c]) - was) * over).round() as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// An emoji is seen on its page where the machine has a face for it.
    #[test]
    fn an_emoji_is_drawn_on_its_page() {
        let put = |text: &str| {
            let doc = wordcraft_doc::Document::from_text(text);
            let layout = wordcraft_engine::Session::new(doc.clone()).layout();
            let how = wordcraft_render::RenderOptions::default();
            let mut shot = wordcraft_render::render_page(&doc, &layout.pages[0], 2., &how);
            let was = shot.pixels.clone();
            super::put_on(&wordcraft_layout::display::page_display(&doc, &layout.pages[0], &how.display), &mut shot.pixels, shot.width, 0, 2.);
            shot.pixels.chunks_exact(4).zip(was.chunks_exact(4)).filter(|(a, b)| a != b).count()
        };
        assert_eq!(put("A"), 0);
        if cfg!(target_os = "macos") {
            for text in ["\u{1F600}", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", "\u{1F1E6}\u{1F1FA}"] {
                assert!(put(text) > 80, "{text}");
            }
        }
    }
}
