//! Where Word draws the lines of underlined and struck text, and how thick. (Studio addition: upstream drew every one at a share of the letters' size, whatever the face, and all the dashes alike.)
//!
//! Measured in Word for Mac 16.118 at 12, 24 and 72 points with fifteen faces. A line's place and thickness are the face's own (`post` and `OS/2`): `top` is its upper edge under the baseline and `thick` its thickness, and every kind of line is made of those two.

use wordcraft_doc::Rgb;
use wordcraft_doc::props::Underline;
use wordcraft_fonts::FontFace;
use wordcraft_geom::Rect;

use crate::display::Draw;
use crate::para::{ClKind, Line, ParaLayout, StyleRun};

/// A line's upper edge, down from the baseline, and its thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rule {
    pub top: f32,
    pub thick: f32,
}

/// The two rules of a face, in ems: under it, and through it.
fn of(face: &FontFace) -> (Rule, Rule) {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u32, (Rule, Rule)>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&face.id()) {
        return *v;
    }
    let em = face.upem.max(1.0);
    let (mut under, mut through) = (Rule { top: 0.1, thick: 0.05 }, Rule { top: -0.26, thick: 0.05 });
    if let Some(f) = face.skrifa() {
        use skrifa::raw::TableProvider;
        // A face without the numbers, or with ones past belief, keeps the usual ones.
        let rule = |top: f64, thick: f64, or: Rule| if thick > 0.0 && thick < em * 0.3 && top.abs() < em { Rule { top: (top / em) as f32, thick: (thick / em) as f32 } } else { or };
        if let Ok(p) = f.post() {
            under = rule(-f64::from(p.underline_position().to_i16()), f64::from(p.underline_thickness().to_i16()), under);
        }
        if let Ok(t) = f.os2() {
            through = rule(-f64::from(t.y_strikeout_position()), f64::from(t.y_strikeout_size()), through);
        }
    }
    if face.is_east_asian() {
        // Under Chinese, Japanese and Korean text the line is a twentieth of an em, near the foot of the characters, whatever the face says.
        let (_, down) = wordcraft_fonts::word::line_metrics(face);
        under = Rule { top: (down / em) as f32 * 0.73, thick: 0.05 };
    }
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(face.id(), (under, through));
    (under, through)
}

/// The line through `st`'s letters.
pub(crate) fn through(st: &StyleRun) -> Rule {
    let r = of(&st.face).1;
    Rule { top: r.top * st.size, thick: r.thick * st.size }
}

/// The line under the letters at cluster `at`, and how far its baseline is raised. Underlined text that runs on is under one straight line: the mean of its parts', each counted by its size. Beside letters on the baseline, raised and lowered ones have no say in it, and it passes under them where it is.
pub(crate) fn under(pl: &ParaLayout, line: &Line, at: usize) -> Option<(Rule, f32)> {
    let style = |k: usize| pl.clusters.get(k).map(|c| c.style).and_then(|s| Some((s, pl.styles.get(s as usize)?)));
    let (_, own) = style(at)?;
    let alike = |k: usize| pl.clusters.get(k).is_some_and(|c| matches!(c.kind, ClKind::Text | ClKind::Space | ClKind::Marker)) && style(k).is_some_and(|(_, s)| s.rc.underline == own.rc.underline);
    let mut from = at;
    while own.rc.underline != Underline::None && from > line.c0 && alike(from - 1) {
        from -= 1;
    }
    let mut to = at + 1;
    while own.rc.underline != Underline::None && to < line.c1 && alike(to) {
        to += 1;
    }
    let mut parts: Vec<(u16, &StyleRun)> = Vec::new();
    for k in from..to {
        let Some(part) = style(k).filter(|_| k == at || pl.clusters.get(k).is_some_and(|c| c.kind == ClKind::Text)) else { continue };
        if parts.last().is_none_or(|p| p.0 != part.0) {
            parts.push(part);
        }
    }
    let shift = if parts.iter().any(|(_, s)| s.shift == 0.0) { 0.0 } else { own.shift };
    let (mut top, mut thick, mut whole) = (0.0, 0.0, 0.0);
    for (_, s) in parts.iter().filter(|(_, s)| s.shift == shift) {
        let r = of(&s.face).0;
        // Each part's rule is in ems and it counts by its size: size twice.
        top += r.top * s.size * s.size;
        thick += r.thick * s.size * s.size;
        whole += s.size;
    }
    (whole > 0.0).then(|| (Rule { top: top / whole, thick: thick / whole }, shift))
}

/// The dashes of a kind of line and the gaps after them, in points: the same at every size.
fn dashes(u: Underline) -> &'static [f32] {
    match u {
        Underline::Dotted | Underline::DottedHeavy => &[1.44, 1.44],
        Underline::Dash | Underline::DashHeavy => &[3.84, 1.92],
        Underline::DashLong | Underline::DashLongHeavy => &[7.92, 3.84],
        Underline::DotDash | Underline::DotDashHeavy => &[2.88, 0.96, 0.96, 0.96],
        Underline::DotDotDash | Underline::DotDotDashHeavy => &[2.16, 0.72, 0.72, 0.72, 0.72, 0.72],
        _ => &[],
    }
}

/// Draws a line of the kind `u` from `x0` to `x1` under the baseline `base`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(u: Underline, x0: f32, x1: f32, base: f32, r: Rule, color: Rgb, alpha: f32, out: &mut Vec<Draw>) {
    let Rule { top, thick } = r;
    let mut bar = |a: f32, b: f32, from: f32, tall: f32| {
        out.push(Draw::Fill { rect: Rect::new(a, base + from, b - a, tall), color, alpha });
    };
    let heavy = matches!(u, Underline::Thick | Underline::DottedHeavy | Underline::DashHeavy | Underline::DashLongHeavy | Underline::DotDashHeavy | Underline::DotDotDashHeavy);
    // A heavy line starts half way up to the letters and ends a little lower.
    let (from, tall) = if heavy { (top / 2.0, (top + thick) / 2.0) } else { (top, thick) };
    match u {
        Underline::None => {}
        Underline::Double => {
            bar(x0, x1, top / 2.0, thick / 2.0);
            bar(x0, x1, top + thick / 2.0, thick / 2.0);
        }
        Underline::Wave | Underline::WaveHeavy => wave(x0, x1, base + top / 2.0, thick, if u == Underline::Wave { 0.24 } else { 0.96 }, color, alpha, out),
        Underline::DoubleWave => {
            wave(x0, x1, base + top / 2.0, thick * 0.45, 0.24, color, alpha, out);
            wave(x0, x1, base + top / 2.0 + thick * 0.55, thick * 0.45, 0.24, color, alpha, out);
        }
        _ => {
            let on = dashes(u);
            if on.is_empty() {
                return bar(x0, x1, from, tall);
            }
            let (mut x, mut k) = (x0, 0);
            // A hostile width would be dashes without end.
            while x < x1 && k < 20_000 {
                let w = on.get(k % on.len()).copied().unwrap_or(1.0);
                if k % 2 == 0 {
                    bar(x, (x + w).min(x1), from, tall);
                }
                x += w;
                k += 1;
            }
        }
    }
}

/// A wave `tall` high from `top`, a crest every 2.4 points.
#[allow(clippy::too_many_arguments)]
fn wave(x0: f32, x1: f32, top: f32, tall: f32, width: f32, color: Rgb, alpha: f32, out: &mut Vec<Draw>) {
    let (half, mid) = (((tall - 0.24) / 2.0).max(0.2), top + tall / 2.0);
    let n = (((x1 - x0) / 0.3).ceil() as usize).clamp(1, 20_000);
    let pts = (0..=n).map(|i| x0 + (x1 - x0) * i as f32 / n as f32).map(|x| (x, mid - half * ((x - x0) / 2.4 * std::f32::consts::TAU).cos())).collect();
    out.push(Draw::Ink { pts, color, width, alpha });
}
