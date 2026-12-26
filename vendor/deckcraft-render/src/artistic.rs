//! What is done to a picture that a file has no word for but its outcome: softer and sharper, warmer and cooler, more and less colored, and the artistic effects by the file's names for them. The outcome is a picture of its own (`bake`), which is what every program draws. (Studio addition.)

use deckcraft_model::style::PictureAdjust;
use image::{Rgba, RgbaImage};

/// The effects there are, by the file's names, in the order of Office's gallery.
pub const EFFECTS: [&str; 22] = [
    "artisticMarker",
    "artisticPencilGrayscale",
    "artisticPencilSketch",
    "artisticLineDrawing",
    "artisticChalkSketch",
    "artisticPaintStrokes",
    "artisticPaintBrush",
    "artisticGlowDiffused",
    "artisticBlur",
    "artisticLightScreen",
    "artisticWatercolorSponge",
    "artisticFilmGrain",
    "artisticMosiaicBubbles",
    "artisticGlass",
    "artisticCement",
    "artisticTexturizer",
    "artisticCrisscrossEtching",
    "artisticPastelsSmooth",
    "artisticPlasticWrap",
    "artisticCutout",
    "artisticPhotocopy",
    "artisticGlowEdges",
];

/// The picture with all of it done, as a PNG. None where nothing here reads it.
pub fn bake(bytes: &[u8], a: &PictureAdjust) -> Option<Vec<u8>> {
    let img = done(bytes, a)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The same with its two colors, its gray and its clear color too, as its size and its pixels: a small picture of what a choice would come to.
pub fn look_of(bytes: &[u8], a: &PictureAdjust) -> Option<(u32, u32, Vec<u8>)> {
    let mut img = done(bytes, a)?;
    crate::images::apply_adjust(&mut img, &PictureAdjust { grayscale: a.grayscale, duotone: a.duotone.clone(), clear_color: a.clear_color, ..Default::default() });
    Some((img.width(), img.height(), img.into_raw()))
}

fn done(bytes: &[u8], a: &PictureAdjust) -> Option<RgbaImage> {
    let mut img = crate::images::decode(bytes)?;
    const MOST: u32 = 4096;
    let (w, h) = img.dimensions();
    if w.max(h) > MOST {
        let k = MOST as f64 / w.max(h) as f64;
        img = image::imageops::resize(&img, ((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1), image::imageops::FilterType::Triangle);
    }
    if let Some((name, strength)) = &a.artistic {
        img = effect(&img, name, *strength);
    }
    if a.sharpen != 0.0 {
        img = sharper(&img, a.sharpen.clamp(-1.0, 1.0));
    }
    if let Some(t) = a.temperature {
        warmer(&mut img, t);
    }
    crate::images::apply_adjust(&mut img, &PictureAdjust { saturation: a.saturation, brightness: a.brightness, contrast: a.contrast, ..Default::default() });
    Some(img)
}

fn luma(p: &Rgba<u8>) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

fn blur(img: &RgbaImage, by: f32) -> RgbaImage {
    image::imageops::fast_blur(img, by.max(0.1))
}

/// Each letter of a picture's color from what stands there in it.
fn each(img: &RgbaImage, f: impl Fn(u32, u32, &Rgba<u8>) -> [f32; 3]) -> RgbaImage {
    RgbaImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let c = f(x, y, p).map(|v| v.round().clamp(0.0, 255.0) as u8);
        Rgba([c[0], c[1], c[2], p[3]])
    })
}

fn sharper(img: &RgbaImage, by: f64) -> RgbaImage {
    let soft = blur(img, if by < 0.0 { 0.5 + 4.0 * -by as f32 } else { 2.0 });
    if by < 0.0 {
        return soft;
    }
    let by = by as f32 * 2.5;
    each(img, |x, y, p| {
        let s = soft.get_pixel(x, y);
        [0, 1, 2].map(|i| p[i] as f32 + (p[i] as f32 - s[i] as f32) * by)
    })
}

/// The white of a lamp of so many kelvins against a day's 6500 (Tanner Helland's fit).
fn lamp(k: f64) -> [f64; 3] {
    let t = (k / 100.0).clamp(10.0, 400.0);
    let r = if t <= 66.0 { 255.0 } else { 329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2) };
    let g = if t <= 66.0 { 99.470_802_586_1 * t.ln() - 161.119_568_166_1 } else { 288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2) };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    [r, g, b].map(|v| v.clamp(1.0, 255.0))
}

/// Below 6500 a picture is cooler and above it warmer, as Office counts.
fn warmer(img: &mut RgbaImage, k: f64) {
    let (now, day) = (lamp(6500.0 * 6500.0 / k.clamp(1500.0, 11500.0)), lamp(6500.0));
    let by = [0, 1, 2].map(|i: usize| now[i] / day[i]);
    let even = 3.0 / (by[0] + by[1] + by[2]);
    for p in img.pixels_mut() {
        for i in 0..3 {
            p[i] = (p[i] as f64 * by[i] * even).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// How sharply the light changes at each point, 0 to about 255.
fn edges(img: &RgbaImage) -> impl Fn(u32, u32) -> f32 + '_ {
    let (w, h) = img.dimensions();
    move |x, y| {
        let at = |dx: i64, dy: i64| luma(img.get_pixel((x as i64 + dx).clamp(0, w as i64 - 1) as u32, (y as i64 + dy).clamp(0, h as i64 - 1) as u32));
        let gx = at(1, -1) + 2.0 * at(1, 0) + at(1, 1) - at(-1, -1) - 2.0 * at(-1, 0) - at(-1, 1);
        let gy = at(-1, 1) + 2.0 * at(0, 1) + at(1, 1) - at(-1, -1) - 2.0 * at(0, -1) - at(1, -1);
        (gx * gx + gy * gy).sqrt() / 4.0
    }
}

/// A grain that is the same each time.
fn grain(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0 - 0.5
}

/// Strokes of a brush: the most even of the four squares round each point (Kuwahara's filter).
fn strokes(img: &RgbaImage, r: i64) -> RgbaImage {
    let (w, h) = (img.width() as i64, img.height() as i64);
    // Sums over a corner's box, for each color and for the light and its square.
    let mut sum = vec![[0f64; 5]; ((w + 1) * (h + 1)) as usize];
    let ix = |x: i64, y: i64| (y * (w + 1) + x) as usize;
    for y in 0..h {
        let mut row = [0f64; 5];
        for x in 0..w {
            let p = img.get_pixel(x as u32, y as u32);
            let l = luma(p) as f64;
            for (i, v) in [p[0] as f64, p[1] as f64, p[2] as f64, l, l * l].into_iter().enumerate() {
                row[i] += v;
                sum[ix(x + 1, y + 1)][i] = sum[ix(x + 1, y)][i] + row[i];
            }
        }
    }
    each(img, |x, y, _| {
        let (x, y) = (x as i64, y as i64);
        let mut best = (f64::MAX, [0f32; 3]);
        for (ax, ay) in [(x - r, y - r), (x, y - r), (x - r, y), (x, y)] {
            let (x0, y0, x1, y1) = (ax.max(0), ay.max(0), (ax + r + 1).min(w), (ay + r + 1).min(h));
            let n = ((x1 - x0) * (y1 - y0)).max(1) as f64;
            let of = |i: usize| (sum[ix(x1, y1)][i] - sum[ix(x0, y1)][i] - sum[ix(x1, y0)][i] + sum[ix(x0, y0)][i]) / n;
            let uneven = of(4) - of(3) * of(3);
            if uneven < best.0 {
                best = (uneven, [of(0) as f32, of(1) as f32, of(2) as f32]);
            }
        }
        best.1
    })
}

fn mixed(p: &Rgba<u8>, with: f32, t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| p[i] as f32 * (1.0 - t) + with * t)
}

fn effect(img: &RgbaImage, name: &str, strength: f64) -> RgbaImage {
    // What is a stroke or a grain is as large on a large picture as on a small one.
    let size = (img.width().max(img.height()) as f32 / 900.0).max(0.6);
    let r = |of: f32| ((of * size).round() as i64).max(1);
    let step = |v: u32| (v as f32 / size) as u32;
    // A pencil's drawing: the paper white but where the light changes.
    let pencil = |soft: f32| {
        let s = blur(img, soft * size);
        move |x: u32, y: u32, p: &Rgba<u8>| {
            let (l, b) = (luma(p), luma(s.get_pixel(x, y)));
            (l * 256.0 / (b + 1.0)).min(255.0)
        }
    };
    let relief = |img: &RgbaImage, x: u32, y: u32| {
        let at = |dx: i64, dy: i64| luma(img.get_pixel((x as i64 + dx).clamp(0, img.width() as i64 - 1) as u32, (y as i64 + dy).clamp(0, img.height() as i64 - 1) as u32));
        at(1, 1) - at(-1, -1)
    };
    match name {
        "artisticBlur" => blur(img, 0.5 + strength.clamp(0.0, 1.0) as f32 * 40.0 * size),
        "artisticPencilGrayscale" => {
            let d = pencil(6.0);
            each(img, |x, y, p| [d(x, y, p) * 0.75 + luma(p) * 0.25 + grain(step(x), step(y)) * 18.0; 3])
        }
        "artisticPencilSketch" => {
            let d = pencil(4.0);
            each(img, |x, y, p| {
                let hatch = if (step(x) + step(y)) % 5 < 2 { (150.0 - luma(p)).max(0.0) * 0.6 } else { 0.0 };
                [d(x, y, p) - hatch; 3]
            })
        }
        "artisticLineDrawing" => {
            let (d, s) = (pencil(3.0), strokes(img, r(2.0)));
            each(img, |x, y, p| {
                let t = d(x, y, p) / 255.0;
                let c = s.get_pixel(x, y);
                [0, 1, 2].map(|i| (c[i] as f32 * 0.55 + 115.0) * t * t)
            })
        }
        "artisticChalkSketch" => {
            let d = pencil(8.0);
            each(img, |x, y, p| {
                let v = d(x, y, p) + grain(step(x), step(y)) * 70.0;
                mixed(&Rgba([v.clamp(0.0, 255.0) as u8; 4]), luma(p), 0.35)
            })
        }
        "artisticMarker" => {
            let s = strokes(img, r(5.0));
            each(&s, |x, y, p| {
                let band = if (step(x) + step(y) / 2) % 7 == 0 { 12.0 } else { 0.0 };
                let l = luma(p);
                [0, 1, 2].map(|i| (l + (p[i] as f32 - l) * 1.5) * 0.9 + 38.0 - band)
            })
        }
        "artisticPaintStrokes" => strokes(&strokes(img, r(4.0)), r(3.0)),
        "artisticPaintBrush" => strokes(img, r(7.0)),
        "artisticWatercolorSponge" => {
            let s = blur(&strokes(img, r(6.0)), size);
            each(&s, |x, y, p| {
                let g = grain(step(x) / 5, step(y) / 5) * 26.0;
                [0, 1, 2].map(|i| p[i] as f32 * 0.85 + 38.0 + g)
            })
        }
        "artisticPastelsSmooth" => {
            let s = blur(&strokes(img, r(4.0)), 1.5 * size);
            each(&s, |x, y, p| mixed(p, 255.0, 0.12).map(|v| v + grain(step(x), step(y)) * 14.0))
        }
        "artisticCutout" => {
            let s = strokes(&blur(img, 2.0 * size), r(6.0));
            each(&s, |_, _, p| [0, 1, 2].map(|i| (p[i] as f32 / 51.0).round() * 51.0))
        }
        "artisticGlowDiffused" => {
            let s = blur(img, 9.0 * size);
            each(img, |x, y, p| {
                let s = s.get_pixel(x, y);
                [0, 1, 2].map(|i| 255.0 - (255.0 - p[i] as f32) * (255.0 - s[i] as f32 * 0.7) / 255.0)
            })
        }
        "artisticGlowEdges" => {
            let s = blur(img, size);
            let e = edges(&s);
            each(&s, |x, y, p| {
                let t = (e(x, y) / 32.0).min(1.6);
                [0, 1, 2].map(|i| (p[i] as f32 * 0.7 + 70.0) * t)
            })
        }
        "artisticPhotocopy" => {
            let s = blur(img, 1.2 * size);
            let e = edges(&s);
            each(&s, |x, y, p| {
                let l = luma(p);
                [if l < 70.0 { l } else { 255.0 - (e(x, y) * 7.0).min(235.0) }; 3]
            })
        }
        "artisticFilmGrain" => each(img, |x, y, p| {
            let g = grain(step(x), step(y)) * 62.0;
            [0, 1, 2].map(|i| p[i] as f32 + g)
        }),
        "artisticLightScreen" => each(img, |x, y, p| {
            let cell = (7.0 * size).max(3.0);
            let of = |v: u32| ((v as f32 % cell) / cell - 0.5) * 2.0;
            let dot = 1.0 - (of(x).powi(2) + of(y).powi(2)).sqrt();
            [0, 1, 2].map(|i| p[i] as f32 * (0.62 + 0.62 * dot))
        }),
        "artisticMosiaicBubbles" => {
            let cell = (12.0 * size).max(3.0);
            each(img, |x, y, _| {
                let (cx, cy) = ((x as f32 / cell).floor(), (y as f32 / cell).floor());
                let mid = |c: f32, most: u32| (((c + 0.5) * cell) as u32).min(most - 1);
                let c = img.get_pixel(mid(cx, img.width()), mid(cy, img.height()));
                let (dx, dy) = ((x as f32 / cell - cx - 0.5) * 2.0, (y as f32 / cell - cy - 0.5) * 2.0);
                let far = (dx * dx + dy * dy).sqrt();
                let light = if far > 1.0 { -38.0 } else { (1.0 - ((dx + 0.35).powi(2) + (dy + 0.35).powi(2)).sqrt()) * 46.0 };
                [0, 1, 2].map(|i| c[i] as f32 + light)
            })
        }
        "artisticGlass" => {
            let (w, h) = (img.width() as f32, img.height() as f32);
            each(img, |x, y, _| {
                let by = 6.0 * size;
                let (gx, gy) = (step(x) / 4, step(y) / 4);
                let (ox, oy) = (grain(gx, gy) * by * 2.0, grain(gy + 977, gx) * by * 2.0);
                let c = img.get_pixel((x as f32 + ox).clamp(0.0, w - 1.0) as u32, (y as f32 + oy).clamp(0.0, h - 1.0) as u32);
                [0, 1, 2].map(|i| c[i] as f32 + (ox + oy) * 1.5 / size)
            })
        }
        "artisticCement" => {
            let s = blur(img, 1.5 * size);
            each(img, |x, y, p| {
                let c = grain(step(x) / 2, step(y) / 2) * 34.0 + relief(&s, x, y) * 1.4;
                mixed(p, luma(p), 0.45).map(|v| v * 0.9 + 16.0 + c)
            })
        }
        "artisticTexturizer" => each(img, |x, y, p| {
            let (a, b) = (step(x) % 6, step(y) % 6);
            let weave = if (step(x) / 6 + step(y) / 6) % 2 == 0 { a as f32 - 2.5 } else { b as f32 - 2.5 };
            [0, 1, 2].map(|i| p[i] as f32 + weave * 9.0)
        }),
        "artisticCrisscrossEtching" => {
            let e = edges(img);
            each(img, |x, y, p| {
                let l = luma(p);
                let (a, b) = (step(x) + step(y), step(x) + 4096 - step(y) % 4096);
                let cut = |on: bool, under: f32| if on && l < under { 52.0 } else { 0.0 };
                let v = cut(a % 6 < 2, 190.0) + cut(b % 6 < 2, 130.0) + e(x, y);
                [0, 1, 2].map(|i| p[i] as f32 * 0.8 + 46.0 - v)
            })
        }
        "artisticPlasticWrap" => {
            let s = strokes(&blur(img, 2.0 * size), r(4.0));
            let soft = blur(&s, 2.0 * size);
            each(&s, |x, y, p| {
                let shine = (relief(&soft, x, y) * 5.0).clamp(-40.0, 120.0);
                [0, 1, 2].map(|i| p[i] as f32 + shine)
            })
        }
        _ => img.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn sample() -> Vec<u8> {
        let img = RgbaImage::from_fn(120, 80, |x, y| if (x / 20 + y / 20) % 2 == 0 { Rgba([200, 60, 40, 255]) } else { Rgba([(x * 2) as u8, 160, (y * 3) as u8, 255]) });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn each_effect_makes_another_picture_of_the_same_size() {
        let from = sample();
        let mut all: Vec<Vec<u8>> = vec![from.clone()];
        for name in EFFECTS {
            let to = bake(&from, &PictureAdjust { artistic: Some((name.into(), 0.1)), ..Default::default() }).unwrap();
            let img = crate::images::decode(&to).unwrap();
            assert_eq!(img.dimensions(), (120, 80), "{name}");
            assert!(!all.contains(&to), "{name}");
            all.push(to);
        }
    }

    #[test]
    fn a_picture_warmer_has_more_red_and_less_blue() {
        let of = |a: PictureAdjust| {
            let img = crate::images::decode(&bake(&sample(), &a).unwrap()).unwrap();
            img.pixels().fold([0f64; 3], |s, p| [s[0] + p[0] as f64, s[1] + p[1] as f64, s[2] + p[2] as f64])
        };
        let (was, warm, cool) = (of(Default::default()), of(PictureAdjust { temperature: Some(8800.0), ..Default::default() }), of(PictureAdjust { temperature: Some(4700.0), ..Default::default() }));
        assert!(warm[0] > was[0] && warm[2] < was[2] && cool[0] < was[0] && cool[2] > was[2]);
        let none = of(PictureAdjust { saturation: Some(0.0), ..Default::default() });
        assert!((none[0] - none[2]).abs() < 1.0);
    }
}
