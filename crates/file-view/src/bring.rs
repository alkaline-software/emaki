//! A picture brought to a deck or a document made one Office shows as it is
//! meant to be seen: a phone's photo is stored on its side with a word on which way
//! is up, which Office and the engines do not read, and a HEIC, a WebP or
//! an SVG is a file they do not open. Off the main thread: a photo of a
//! phone takes a while.

use std::path::Path;

use gpui::SvgRenderer;
use image::ImageFormat as F;

/// A drawing's pixels to a side, at least: it is drawn once and shown at any size.
const DRAWN: f32 = 2000.;

/// The bytes to put in the file, and none where no reader here opens them. `path` is where they are, for the system's own reader.
pub(crate) fn ready(bytes: Vec<u8>, path: Option<&Path>, svg: &SvgRenderer) -> Option<Vec<u8>> {
    use image::metadata::Orientation;
    use image::ImageDecoder as _;
    let format = image::guess_format(&bytes).ok();
    if let Some(format) = format {
        let read = || image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_decoder().ok();
        if let Some(turned) = read().map(|mut d| d.orientation().unwrap_or(Orientation::NoTransforms)) {
            if turned == Orientation::NoTransforms && matches!(format, F::Png | F::Jpeg | F::Gif | F::Bmp | F::Tiff) {
                return Some(bytes);
            }
            if let Some(mut picture) = read().and_then(|d| image::DynamicImage::from_decoder(d).ok()) {
                picture.apply_orientation(turned);
                return written(&picture, format == F::Jpeg);
            }
        }
    }
    if format.is_none() && bytes.windows(4).take(4096).any(|w| w == b"<svg") {
        if let Some(png) = drawn(&bytes, svg) {
            return Some(png);
        }
    }
    path.and_then(by_system)
}

fn written(picture: &image::DynamicImage, photo: bool) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    if photo {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&picture.to_rgb8()).ok()?;
    } else {
        picture.write_to(&mut out, F::Png).ok()?;
    }
    Some(out.into_inner())
}

/// An SVG as a PNG, with the ground it does not draw left clear.
fn drawn(bytes: &[u8], svg: &SvgRenderer) -> Option<Vec<u8>> {
    let small = svg.render_single_frame(bytes, 1.).ok()?.size(0);
    let by = (DRAWN / small.width.0.max(small.height.0).max(1) as f32).max(1.);
    let shot = svg.render_single_frame(bytes, by).ok()?;
    let size = shot.size(0);
    let mut pixels = shot.as_bytes(0)?.to_vec();
    // Blue first and with its clearness in it, as the window draws it.
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 255 / a).min(255) as u8);
        }
    }
    written(&image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?), false)
}

/// What the Mac's own reader opens: a photo as a JPEG, anything else as a PNG.
#[cfg(target_os = "macos")]
fn by_system(path: &Path) -> Option<Vec<u8>> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let photo = matches!(ext.as_str(), "heic" | "heif" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2");
    let to = std::env::temp_dir().join(format!("file-picture-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let how: &[&str] = if photo { &["-s", "format", "jpeg", "-s", "formatOptions", "92"] } else { &["-s", "format", "png"] };
    let done = file_core::process::command("/usr/bin/sips").args(how).arg(path).arg("--out").arg(&to).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let bytes = std::fs::read(&to).ok().filter(|b| done && !b.is_empty());
    let _ = std::fs::remove_file(&to);
    bytes
}

#[cfg(not(target_os = "macos"))]
fn by_system(_: &Path) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg() -> SvgRenderer {
        SvgRenderer::new(std::sync::Arc::new(()))
    }

    /// A JPEG with the word a camera leaves for a photo taken on its side.
    fn on_its_side() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(40, 20, image::Rgb([200, 0, 0])).write_to(&mut out, F::Jpeg).unwrap();
        let plain = out.into_inner();
        let mut exif = b"\xff\xe1\x00\x22Exif\x00\x00MM\x00\x2a\x00\x00\x00\x08\x00\x01\x01\x12\x00\x03\x00\x00\x00\x01\x00\x06\x00\x00\x00\x00\x00\x00".to_vec();
        let mut all = plain[..2].to_vec();
        all.append(&mut exif);
        all.extend_from_slice(&plain[2..]);
        all
    }

    #[test]
    fn a_photo_on_its_side_is_put_the_right_way_up() {
        let made = ready(on_its_side(), None, &svg()).unwrap();
        let picture = image::load_from_memory(&made).unwrap();
        assert_eq!((picture.width(), picture.height()), (20, 40));
        // One that stands as it is stored goes in as it is.
        assert_eq!(ready(made.clone(), None, &svg()).unwrap(), made);
    }

    #[test]
    fn what_powerpoint_does_not_open_is_made_a_png() {
        let mut webp = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(6, 4, image::Rgba([1, 2, 3, 255])).write_to(&mut webp, F::WebP).unwrap();
        let drawing = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><rect width="10" height="10" fill="#f00" fill-opacity="0.5"/></svg>"##;
        for bytes in [webp.into_inner(), drawing.to_vec()] {
            let made = ready(bytes, None, &svg()).unwrap();
            assert_eq!(image::guess_format(&made).unwrap(), F::Png);
        }
        let made = image::load_from_memory(&ready(drawing.to_vec(), None, &svg()).unwrap()).unwrap().to_rgba8();
        assert_eq!((made.width(), made.height()), (1000, 2000));
        let p = made.get_pixel(500, 500).0;
        assert!(p[0] > 250 && p[1] < 5 && (120..=135).contains(&p[3]) && made.get_pixel(500, 1500).0[3] == 0, "{p:?}");
        assert!(ready(b"no picture".to_vec(), None, &svg()).is_none());
    }
}
