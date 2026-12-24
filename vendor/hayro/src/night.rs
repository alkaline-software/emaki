//! Dark pages: a paint's dark counterpart, given before it is painted. (Studio addition.)
//!
//! Ported from Darkline (<https://github.com/anomalyco/darkline>), `crates/core/src/hayro/render/night.rs`,
//! Copyright (c) 2026 Anomaly, MIT OR Apache-2.0.

use hayro_interpret::{ImageData, LumaData, RgbData};
use std::sync::LazyLock;
use vello_cpu::color::{AlphaColor, LinearSrgb, Oklab, Srgb};

/// A straight-alpha color as it is painted on a dark page: words, what is
/// laid over words as a highlighter is, or anything else.
pub(crate) fn paint([r, g, b, a]: [u8; 4], text: bool, highlight: bool) -> [u8; 4] {
    if r == g && g == b {
        return neutral(r, a);
    }
    night(AlphaColor::from_rgba8(r, g, b, a), text, highlight)
        .to_rgba8()
        .to_u8_array()
}

/// A gradient's stop.
pub(crate) fn shade(on: bool, color: AlphaColor<Srgb>) -> AlphaColor<Srgb> {
    if on { night(color, false, false) } else { color }
}

/// The colors of a shading's texture, one after another. The same color
/// comes hundreds of times running, so the last ones are kept.
pub(crate) fn shades(on: bool) -> impl FnMut([f32; 4]) -> AlphaColor<Srgb> {
    let mut kept = on.then(|| vec![None; 256]);
    move |sample| {
        let color = AlphaColor::<Srgb>::new(sample);
        let Some(kept) = &mut kept else { return color };
        let [r, g, b, _] = color.to_rgba8().to_u8_array();
        let slot = &mut kept[usize::from(
            r.wrapping_mul(17)
                .wrapping_add(g.wrapping_mul(5))
                .wrapping_add(b),
        )];
        if let Some((key, mapped)) = *slot
            && key == [r, g, b]
        {
            return AlphaColor::<Srgb>::new(mapped).with_alpha(sample[3]);
        }
        let [x, y, z, _] = paint([r, g, b, 255], false, false);
        let mapped = AlphaColor::<Srgb>::from_rgba8(x, y, z, 255);
        *slot = Some(([r, g, b], mapped.components));
        mapped.with_alpha(sample[3])
    }
}

/// Gray from paper to ink: paper is the dark window's slate, ink a soft
/// white, with a little more between the middle tones, where rules and
/// small print are.
fn neutral(gray: u8, alpha: u8) -> [u8; 4] {
    let g = u32::from(gray);
    let ink = [216, 219, 222];
    let [r, g, b] = std::array::from_fn(|i| {
        let reach = ink[i] - u32::from(crate::NIGHT_PAPER[i]);
        (ink[i] - (g * (765 + g) * reach + 130_050) / 260_100) as u8
    });
    [r, g, b, alpha]
}

fn night(color: AlphaColor<Srgb>, text: bool, highlight: bool) -> AlphaColor<Srgb> {
    static BASE: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let [r, g, b, _] = neutral(i as u8, 255);
            AlphaColor::<Srgb>::from_rgba8(r, g, b, 255)
                .convert::<Oklab>()
                .components[0]
        })
    });
    let [r, g, blue, alpha] = color.components;
    let spread = r.max(g).max(blue) - r.min(g).min(blue);
    let [l, a, b, _] = color.convert::<Oklab>().components;
    // What is nearly gray follows the grays' ramp. A strong color keeps more
    // of its own lightness, so the bright end of a chart's scale still
    // stands out; a highlighter leaves room for the words on it.
    let accent = (spread * 2.5).min(1.0);
    let gray = ((r * 0.213 + g * 0.715 + blue * 0.072) * 255.0)
        .round()
        .clamp(0.0, 255.0) as usize;
    let base = BASE[gray];
    let vivid = if highlight {
        0.43
    } else if text {
        0.76
    } else {
        (0.93 - l * 0.72).max(l * 0.91).max(0.59)
    };
    let target = base + (vivid - base) * accent;
    // Too strong for the screen at that lightness, it is made paler along
    // its own hue: cut off at red, green and blue, a blue turns purple.
    let at =
        |c: f32| AlphaColor::<Oklab>::new([target, a * c, b * c, alpha]).convert::<LinearSrgb>();
    let (mut high, mut low, mut c) = (1.0, 0.0, 1.0);
    for _ in 0..7 {
        let rgb = at(c);
        if rgb.components[..3]
            .iter()
            .all(|x| (0.0..=1.0).contains(x))
        {
            if c == 1.0 {
                return rgb.convert();
            }
            low = c;
        } else {
            high = c;
        }
        c = (low + high) * 0.5;
    }
    at(low).convert()
}

pub(crate) fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((54 * u16::from(r) + 183 * u16::from(g) + 19 * u16::from(b) + 128) >> 8) as u8
}

fn spread([r, g, b]: [u8; 3]) -> u8 {
    r.max(g).max(b) - r.min(g).min(b)
}

/// A picture on a dark page, whole, before any of it is cut or scaled: left
/// as it is, unless it is a page itself (a scan, as large as the paper and
/// mostly white with dark marks), a drawing in dark lines on nothing, or a
/// letter. Those are darkened as the page is. And whether it was left.
pub(crate) fn adapt(
    image: ImageData,
    alpha: Option<&LumaData>,
    paper_sized: bool,
    glyph: bool,
) -> (ImageData, bool) {
    if !paper_sized && !glyph && alpha.is_none() {
        return (image, true);
    }
    let (w, h, pixels) = match &image {
        ImageData::Luma(i) => (i.width, i.height, i.data.len()),
        ImageData::Rgb(i) => (i.width, i.height, i.data.len() / 3),
    };
    let whole = |w: u32, h: u32, n: usize| n > 0 && u64::from(w) * u64::from(h) == n as u64;
    if !whole(w, h, pixels) || alpha.is_some_and(|m| !whole(m.width, m.height, m.data.len())) {
        return (image, true);
    }
    let at = |i: usize| match &image {
        ImageData::Luma(gray) => [gray.data[i]; 3],
        ImageData::Rgb(rgb) => [rgb.data[i * 3], rgb.data[i * 3 + 1], rgb.data[i * 3 + 2]],
    };
    let (mut visible, mut colored, mut paper, mut dark) = (0, 0, 0, 0);
    let mut transparent = false;
    // Samples at even steps with a step's worth of chance in each: a regular
    // stride along a scan of text can land between every line.
    let mut seed = 17_u32;
    let count = pixels.min(4096);
    for n in 0..count {
        seed = seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let i = ((n as u64 * 65536 + u64::from(seed >> 16)) * pixels as u64
            / (count as u64 * 65536)) as usize;
        if let Some(mask) = alpha {
            let x = (i as u64 % u64::from(w)) * u64::from(mask.width) / u64::from(w);
            let y = (i as u64 / u64::from(w)) * u64::from(mask.height) / u64::from(h);
            let opacity = mask.data[(y * u64::from(mask.width) + x) as usize];
            transparent |= opacity < 240;
            if opacity < 12 {
                continue;
            }
        }
        let rgb = at(i);
        let y = luma(rgb);
        // Cream stock is paper too.
        colored += i32::from(spread(rgb) > if y >= 200 { 64 } else { 28 });
        visible += 1;
        paper += i32::from(y >= 200);
        dark += i32::from(y <= 80);
    }
    if visible == 0 {
        return (image, true);
    }
    // Mostly paper and few middle tones, or dark line work on nothing. A
    // stamp or a highlighter on a page leaves it a page.
    let scan = paper_sized && paper * 100 >= visible * 56 && (paper + dark) * 100 >= visible * 78;
    let drawing = transparent && dark * 100 >= visible * 80;
    if (!scan && !drawing && !glyph) || colored * 100 > visible * if scan { 8 } else { 1 } {
        return (image, true);
    }
    // A scanner's shadow and stock a little off white are paper.
    let ramp: [[u8; 3]; 256] = std::array::from_fn(|i| {
        let v = if scan {
            (i.saturating_sub(16) * 255 / 206).min(255)
        } else {
            i
        };
        let [r, g, b, _] = neutral(v as u8, 255);
        [r, g, b]
    });
    let mut data = Vec::with_capacity(pixels * 3);
    for i in 0..pixels {
        let rgb = at(i);
        let plain = ramp[usize::from(luma(rgb))];
        // From paper into a colored mark by steps, so no bright fringe
        // stands where they meet.
        let weight = u16::from(spread(rgb).saturating_sub(64).min(64));
        if weight == 0 {
            data.extend_from_slice(&plain);
        } else {
            let mark = paint([rgb[0], rgb[1], rgb[2], 255], false, false);
            data.extend((0..3).map(|c| {
                ((u16::from(plain[c]) * (64 - weight) + u16::from(mark[c]) * weight) / 64) as u8
            }));
        }
    }
    let (interpolate, scale_factors) = match &image {
        ImageData::Luma(i) => (i.interpolate, i.scale_factors),
        ImageData::Rgb(i) => (i.interpolate, i.scale_factors),
    };
    let made = RgbData {
        data,
        width: w,
        height: h,
        interpolate,
        scale_factors,
    };
    (ImageData::Rgb(made), false)
}
