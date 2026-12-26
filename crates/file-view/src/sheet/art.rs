//! How a picture and a shape are drawn as they are turned, cut and colored: the picture's own points made anew, a shape's outline from the presets.

use deckcraft_engine::geom::preset::{build, is_line_like, FillMode};
use deckcraft_engine::geom::{preset_flatten, PathEl};
use gridcraft_model::{Member, PictureLook, Recolor, Shape, ShapeKind, Theme, Turned};

use super::paint::rgb;
use super::*;

/// The most points across a picture is made anew with.
const MOST: f32 = 2200.;

/// The room left clear about a turned picture, in points of the grid, so that nothing of it is at the picture's own edge.
pub(super) const MARGIN: f32 = 1.;

/// A point about another, turned with the clock.
pub(super) fn about(p: Point<Pixels>, c: Point<Pixels>, degrees: f32) -> Point<Pixels> {
    if degrees == 0. {
        return p;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (x, y) = (f32::from(p.x - c.x), f32::from(p.y - c.y));
    point(c.x + px(x * cos - y * sin), c.y + px(x * sin + y * cos))
}

/// The upright frame around one that is turned.
pub(super) fn round(b: Bounds<Pixels>, degrees: f32) -> Bounds<Pixels> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let (rw, rh) = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
    Bounds::centered_at(b.center(), size(px(rw), px(rh)))
}

/// Whether a picture is shown as its file has it.
pub(super) fn plain(look: &PictureLook) -> bool {
    *look == PictureLook { line: look.line, ..Default::default() }
}

/// The number a look is known by, for the picture kept of it.
pub(super) fn mark(look: &PictureLook, data: &[u8], shape: (f32, f32)) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::hash::DefaultHasher::new();
    (data.len(), format!("{:?}", PictureLook { line: None, ..look.clone() })).hash(&mut h);
    if look.place.angle != 0. {
        ((shape.0 / shape.1.max(0.01) * 100.) as u32).hash(&mut h);
    }
    h.finish()
}

/// A picture as it is shown: cut, colored, turned about its middle in a frame `w` by `h`.
pub(super) fn made(bytes: &[u8], look: &PictureLook, theme: &Theme, (w, h): (f32, f32)) -> Option<image::RgbaImage> {
    let whole = std::panic::catch_unwind(|| image::load_from_memory(bytes).ok()).ok().flatten()?.into_rgba8();
    let (iw, ih) = (whole.width() as f32, whole.height() as f32);
    let [l, t, r, b] = look.crop;
    // Cut by less than nothing there is room about it.
    let (x0, y0, x1, y1) = (l * iw, t * ih, iw * (1. - r), ih * (1. - b));
    let (cw, ch) = ((x1 - x0).max(1.), (y1 - y0).max(1.));
    let shrink = (MOST / cw.max(ch)).min(1.);
    let (cw2, ch2) = ((cw * shrink).round().max(1.) as u32, (ch * shrink).round().max(1.) as u32);
    let gain = if look.contrast >= 0 { 1. / (1. - (look.contrast as f32 / 100.).min(0.99)) } else { 1. + look.contrast as f32 / 100. };
    let lift = look.bright as f32 / 100.;
    let duo = if let Recolor::Duotone(a, b) = look.recolor { Some((a.resolve(theme).unwrap_or([0; 3]), b.resolve(theme).unwrap_or([255; 3]))) } else { None };
    let color = |p: [f32; 4]| -> [f32; 4] {
        let mut c = [p[0] / 255., p[1] / 255., p[2] / 255.];
        let gray = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        match look.recolor {
            Recolor::None => {}
            Recolor::Grayscale => c = [gray; 3],
            Recolor::BlackAndWhite(at) => c = [if gray * 100. < at as f32 { 0. } else { 1. }; 3],
            Recolor::Duotone(..) => {
                if let Some((a, b)) = duo {
                    c = std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * gray) / 255.);
                }
            }
        }
        if look.bright != 0 || look.contrast != 0 {
            c = c.map(|v| ((v - 0.5) * gain + 0.5 + lift).clamp(0., 1.));
        }
        [c[0] * 255., c[1] * 255., c[2] * 255., p[3] * (1. - look.clear.min(100) as f32 / 100.)]
    };
    let at = |x: f32, y: f32| -> [f32; 4] {
        if x < -0.5 || y < -0.5 || x > iw - 0.5 || y > ih - 0.5 {
            return [255., 255., 255., 0.];
        }
        // Between its four nearest points.
        let (fx, fy) = (x.clamp(0., iw - 1.), y.clamp(0., ih - 1.));
        let (ax, ay) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - ax, fy - ay);
        let mut out = [0.; 4];
        for (dx, dy, part) in [(0., 0., (1. - tx) * (1. - ty)), (1., 0., tx * (1. - ty)), (0., 1., (1. - tx) * ty), (1., 1., tx * ty)] {
            let p = whole.get_pixel((ax + dx).min(iw - 1.) as u32, (ay + dy).min(ih - 1.) as u32).0;
            for i in 0..4 {
                out[i] += p[i] as f32 * part;
            }
        }
        out
    };
    let Turned { angle, flip_h, flip_v } = look.place;
    let own = |u: f32, v: f32| {
        // From a part of the frame to a point of the file.
        let (u, v) = (if flip_h { 1. - u } else { u }, if flip_v { 1. - v } else { v });
        at(x0 + u * cw - 0.5, y0 + v * ch - 0.5)
    };
    let put = |p: [f32; 4]| image::Rgba(color(p).map(|v| v.round().clamp(0., 255.) as u8));
    if angle == 0. {
        return Some(image::RgbaImage::from_fn(cw2, ch2, |x, y| put(own((x as f32 + 0.5) / cw2 as f32, (y as f32 + 0.5) / ch2 as f32))));
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let (rw, rh) = (w * cos.abs() + h * sin.abs() + MARGIN * 2., w * sin.abs() + h * cos.abs() + MARGIN * 2.);
    let k = (cw / w.max(1.)).max(ch / h.max(1.)).min(MOST / rw.max(rh).max(1.)).max(0.05);
    let (ow, oh) = ((rw * k).round().max(1.) as u32, (rh * k).round().max(1.) as u32);
    Some(image::RgbaImage::from_fn(ow, oh, |x, y| {
        let (dx, dy) = ((x as f32 + 0.5) / k - rw / 2., (y as f32 + 0.5) / k - rh / 2.);
        let (ux, uy) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        let (u, v) = (ux / w.max(1.) + 0.5, uy / h.max(1.) + 0.5);
        // The edge fades over one point.
        let soft = ((0.5 - (u - 0.5).abs()) * w * k).min((0.5 - (v - 0.5).abs()) * h * k) + 0.5;
        if soft <= 0. {
            return image::Rgba([0; 4]);
        }
        let mut p = own(u.clamp(0., 1.), v.clamp(0., 1.));
        p[3] *= soft.min(1.);
        put(p)
    }))
}

/// The outline a shape has, by the file's name for it.
pub(super) fn outline_of(s: &Shape) -> &str {
    s.format.geom.as_deref().unwrap_or(match s.kind {
        ShapeKind::RoundedRectangle => "roundRect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Triangle => "triangle",
        ShapeKind::Line | ShapeKind::Arrow => "line",
        _ => "rect",
    })
}

/// A part of a shape's outline, as points: how it is filled, and whether it has the line.
pub(super) struct Part {
    pub runs: Vec<(Vec<Point<Pixels>>, bool)>,
    pub fill: Option<f32>,
    pub stroke: bool,
}

/// A shape's outline in a frame, turned and seen from behind where it is. What lightens or darkens a part is how far it does.
pub(super) fn parts(name: &str, adjust: &[f64], place: Turned, b: Bounds<Pixels>, k: f32) -> Vec<Part> {
    // It is built at the size it has unzoomed, so that its corners keep their shape.
    let (w, h) = (f32::from(b.size.width) / k, f32::from(b.size.height) / k);
    let Some(g) = build(name, w as f64, h as f64, adjust) else { return Vec::new() };
    let c = b.center();
    let to = |p: deckcraft_engine::geom::Point| {
        let x = if place.flip_h { w - p.x as f32 } else { p.x as f32 };
        let y = if place.flip_v { h - p.y as f32 } else { p.y as f32 };
        about(b.origin + point(px(x * k), px(y * k)), c, place.angle)
    };
    g.paths
        .iter()
        .map(|sub| {
            let mut runs: Vec<(Vec<Point<Pixels>>, bool)> = Vec::new();
            preset_flatten(&sub.path, &mut |el| match el {
                PathEl::MoveTo(p) => runs.push((vec![to(p)], false)),
                PathEl::LineTo(p) => {
                    if let Some(l) = runs.last_mut() {
                        l.0.push(to(p));
                    }
                }
                PathEl::ClosePath => {
                    if let Some(l) = runs.last_mut() {
                        l.1 = true;
                    }
                }
                _ => {}
            });
            runs.retain(|r| r.0.len() > 1);
            let fill = match sub.fill {
                FillMode::None => None,
                _ if is_line_like(name) => None,
                FillMode::Norm => Some(0.),
                FillMode::Lighten => Some(0.4),
                FillMode::LightenLess => Some(0.2),
                FillMode::Darken => Some(-0.4),
                FillMode::DarkenLess => Some(-0.2),
            };
            Part { runs, fill, stroke: sub.stroke }
        })
        .collect()
}

/// A color a way toward white or black.
pub(super) fn toward(c: Hsla, by: f32) -> Hsla {
    let mut c = c;
    c.l = if by > 0. { c.l + (1. - c.l) * by } else { c.l * (1. + by) };
    c
}

/// The lengths of a line's dashes, in its own widths.
pub(super) fn dashes(name: Option<&str>) -> Option<&'static [f32]> {
    Some(match name? {
        "dot" | "sysDot" => &[1., 1.],
        "dash" | "sysDash" => &[3., 2.],
        "lgDash" => &[8., 3.],
        "dashDot" | "sysDashDot" => &[4., 3., 1., 3.],
        "lgDashDot" => &[8., 3., 1., 3.],
        "lgDashDotDot" | "sysDashDotDot" => &[8., 3., 1., 3., 1., 3.],
        _ => return None,
    })
}

/// A group's things with their frames in it: seen from behind and turned as the group is.
pub(super) fn members<'a>(s: &'a Shape, b: Bounds<Pixels>) -> impl Iterator<Item = (Bounds<Pixels>, Turned, &'a Member)> + 'a {
    let place = s.format.place;
    s.format.group.iter().map(move |g| {
        let [mut x, mut y, w, h] = g.at;
        if place.flip_h {
            x = 1. - x - w;
        }
        if place.flip_v {
            y = 1. - y - h;
        }
        let own = match &g.what {
            Member::Picture(i) => i.look.place,
            Member::Shape(s) => s.format.place,
        };
        let r = Bounds::new(b.origin + point(b.size.width * x, b.size.height * y), size(b.size.width * w, b.size.height * h));
        let r = Bounds::centered_at(about(r.center(), b.center(), place.angle), r.size);
        let behind = place.flip_h != place.flip_v;
        let turn = Turned { angle: (place.angle + if behind { -own.angle } else { own.angle }).rem_euclid(360.), flip_h: own.flip_h != place.flip_h, flip_v: own.flip_v != place.flip_v };
        (r, turn, &g.what)
    })
}

/// The ink of a color in a theme.
pub(super) fn ink(c: &gridcraft_model::Color, theme: &Theme) -> Option<Hsla> {
    c.resolve(theme).map(rgb)
}

#[cfg(test)]
mod tests {
    use gridcraft_model::{PictureLook, Recolor, Theme, Turned};

    use super::made;

    #[test]
    fn a_picture_is_cut_turned_and_colored() {
        // Red at the left, blue at the right.
        let two = image::RgbaImage::from_fn(40, 20, |x, _| if x < 20 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) });
        let mut png = std::io::Cursor::new(Vec::new());
        two.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let theme = Theme::default();
        let of = |look: PictureLook, frame| made(&png, &look, &theme, frame).unwrap();
        let cut = of(PictureLook { crop: [0.5, 0., 0., 0.], ..Default::default() }, (20., 20.));
        assert_eq!((cut.dimensions(), cut.get_pixel(1, 1).0), ((20, 20), [0, 0, 255, 255]));
        let behind = of(PictureLook { place: Turned { flip_h: true, ..Default::default() }, ..Default::default() }, (40., 20.));
        assert_eq!(behind.get_pixel(1, 1).0, [0, 0, 255, 255]);
        // Turned with the clock its left is at the top.
        let up = of(PictureLook { place: Turned { angle: 90., ..Default::default() }, ..Default::default() }, (40., 20.));
        assert_eq!((up.dimensions(), up.get_pixel(10, 4).0, up.get_pixel(10, 36).0, up.get_pixel(0, 0).0[3]), ((22, 42), [255, 0, 0, 255], [0, 0, 255, 255], 0));
        let gray = of(PictureLook { recolor: Recolor::Grayscale, clear: 50, ..Default::default() }, (40., 20.));
        assert_eq!(gray.get_pixel(1, 1).0, [76, 76, 76, 128]);
        assert_eq!(of(PictureLook { bright: 100, ..Default::default() }, (40., 20.)).get_pixel(1, 1).0, [255; 4]);
    }
}
