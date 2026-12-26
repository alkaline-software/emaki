//! A diagram's colors and its style, by Office's names for them: which of
//! the theme's colors each shape has, and which of the theme's edges, fills
//! and effects.

use super::lay::Role;
use crate::i18n::{phrase, t, tf};
use crate::parts::Theme;

/// A color of the theme with what is done to it, as a drawing has it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clr {
    slot: String,
    mods: Vec<(&'static str, i64)>,
}

impl Clr {
    fn new(slot: &str) -> Clr {
        Clr { slot: slot.into(), mods: Vec::new() }
    }

    fn with(mut self, name: &'static str, v: i64) -> Clr {
        self.mods.push((name, v));
        self
    }

    pub(super) fn xml(&self) -> String {
        if self.mods.is_empty() {
            return format!("<a:schemeClr val=\"{}\"/>", self.slot);
        }
        let mods: String = self.mods.iter().map(|(n, v)| format!("<a:{n} val=\"{v}\"/>")).collect();
        format!("<a:schemeClr val=\"{}\">{mods}</a:schemeClr>", self.slot)
    }
}

/// What a shape is colored with, and which of the theme's edges, fills and effects it has.
pub(super) struct Ink {
    pub fill: Option<Clr>,
    pub line: Option<Clr>,
    pub text: &'static str,
    pub refs: (u8, u8, u8),
}

/// The colorings Office offers, in its order, by their ids in a file.
pub const COLORS: [(&str, &str); 38] = [
    ("accent0_1", phrase("Dark 1 Outline")),
    ("accent0_2", phrase("Dark 2 Outline")),
    ("accent0_3", phrase("Dark 2 Fill")),
    ("colorful1", phrase("Colorful - Accent Colors")),
    ("colorful2", phrase("Colorful Range - Accent Colors {a} to {b}")),
    ("colorful3", phrase("Colorful Range - Accent Colors {a} to {b}")),
    ("colorful4", phrase("Colorful Range - Accent Colors {a} to {b}")),
    ("colorful5", phrase("Colorful Range - Accent Colors {a} to {b}")),
    ("accent1_1", phrase("Colored Outline - Accent {n}")),
    ("accent1_2", phrase("Colored Fill - Accent {n}")),
    ("accent1_3", phrase("Gradient Range - Accent {n}")),
    ("accent1_4", phrase("Gradient Loop - Accent {n}")),
    ("accent1_5", phrase("Transparent Gradient Range - Accent {n}")),
    ("accent2_1", "Colored Outline - Accent {n}"),
    ("accent2_2", "Colored Fill - Accent {n}"),
    ("accent2_3", "Gradient Range - Accent {n}"),
    ("accent2_4", "Gradient Loop - Accent {n}"),
    ("accent2_5", "Transparent Gradient Range - Accent {n}"),
    ("accent3_1", "Colored Outline - Accent {n}"),
    ("accent3_2", "Colored Fill - Accent {n}"),
    ("accent3_3", "Gradient Range - Accent {n}"),
    ("accent3_4", "Gradient Loop - Accent {n}"),
    ("accent3_5", "Transparent Gradient Range - Accent {n}"),
    ("accent4_1", "Colored Outline - Accent {n}"),
    ("accent4_2", "Colored Fill - Accent {n}"),
    ("accent4_3", "Gradient Range - Accent {n}"),
    ("accent4_4", "Gradient Loop - Accent {n}"),
    ("accent4_5", "Transparent Gradient Range - Accent {n}"),
    ("accent5_1", "Colored Outline - Accent {n}"),
    ("accent5_2", "Colored Fill - Accent {n}"),
    ("accent5_3", "Gradient Range - Accent {n}"),
    ("accent5_4", "Gradient Loop - Accent {n}"),
    ("accent5_5", "Transparent Gradient Range - Accent {n}"),
    ("accent6_1", "Colored Outline - Accent {n}"),
    ("accent6_2", "Colored Fill - Accent {n}"),
    ("accent6_3", "Gradient Range - Accent {n}"),
    ("accent6_4", "Gradient Loop - Accent {n}"),
    ("accent6_5", "Transparent Gradient Range - Accent {n}"),
];

/// A coloring's name in words.
pub fn color_said(id: &str) -> String {
    let Some((_, words)) = COLORS.iter().find(|c| c.0 == id) else { return id.into() };
    let digit = |at: usize| id.as_bytes().get(at).map_or(0, |b| usize::from(b.saturating_sub(b'0')));
    if id.starts_with("colorful") {
        let n = digit(8);
        return tf(words, &[("a", &n), ("b", &(n + 1))]);
    }
    tf(words, &[("n", &digit(6))])
}

/// The styles offered: those drawn here as Office draws them. Its nine in
/// three dimensions are kept in a file that has one.
pub const STYLES: [(&str, &str); 5] = [("simple1", phrase("Simple Fill")), ("simple2", phrase("White Outline")), ("simple3", phrase("Subtle Effect")), ("simple4", phrase("Moderate Effect")), ("simple5", phrase("Intense Effect"))];

pub fn style_said(id: &str) -> &str {
    STYLES.iter().find(|s| s.0 == id).map_or(id, |s| t(s.1))
}

/// How far a color goes from the first to the last.
fn share((i, n): (usize, usize)) -> f32 {
    if n < 2 { 0. } else { i as f32 / (n as f32 - 1.) }
}

/// There and back again, for a loop.
fn there_and_back((i, n): (usize, usize)) -> f32 {
    let t = share((i, n)) * 2.;
    if t > 1. { 2. - t } else { t }
}

/// From so dark to so light, through the color itself.
fn between(slot: &str, dark: i64, light: i64, t: f32) -> Clr {
    let (down, up) = ((100 - dark) as f32, (100 - light) as f32);
    let at = t * (down + up);
    if at < down { Clr::new(slot).with("shade", ((dark as f32 + at) * 1000.).round() as i64) } else { Clr::new(slot).with("tint", ((100. - (at - down)) * 1000.).round() as i64) }
}

/// From one of the theme's colors to another, by the difference, as Office writes it.
fn blend(a: usize, b: usize, t: f32, theme: &Theme) -> Clr {
    let own = Clr::new(&format!("accent{a}"));
    if t == 0. {
        return own;
    }
    let of = |n: usize| gpui::Hsla::from(gpui::rgb(theme.colors[(3 + n).min(9)]));
    let (x, y) = (of(a), of(b));
    // The shorter way round the ring of hues.
    let mut turn = y.h - x.h;
    if turn > 0.5 {
        turn -= 1.;
    } else if turn < -0.5 {
        turn += 1.;
    }
    let part = |v: f32, whole: f32| (v * t * whole).round() as i64;
    own.with("hueOff", part(turn, 21_600_000.)).with("satOff", part(y.s - x.s, 100_000.)).with("lumOff", part(y.l - x.l, 100_000.))
}

/// The color of a thing that is one of several.
fn series(scheme: &str, nth: (usize, usize), theme: &Theme) -> Clr {
    let (i, _) = nth;
    match scheme.split_once('_') {
        None => match scheme.strip_prefix("colorful").and_then(|n| n.parse::<usize>().ok()) {
            Some(k @ 2..=5) => blend(k, k + 1, share(nth), theme),
            _ => Clr::new(&format!("accent{}", 2 + i % 5)),
        },
        Some((base, variant)) => {
            let slot = slot_of(base, variant);
            match variant {
                _ if base == "accent0" => Clr::new(slot),
                "3" => between(slot, 80, 70, share(nth)),
                "4" => between(slot, 50, 55, there_and_back(nth)),
                "5" => Clr::new(slot).with("alpha", ((90. - 40. * share(nth)) * 1000.).round() as i64),
                _ => Clr::new(slot),
            }
        }
    }
}

fn slot_of<'a>(base: &'a str, variant: &str) -> &'a str {
    match (base, variant) {
        ("accent0", "1") => "dk1",
        ("accent0", _) => "dk2",
        _ => base,
    }
}

/// How a shape is drawn in a diagram of these colors and this style.
pub(super) fn ink(scheme: &str, style: &str, role: Role, nth: (usize, usize), theme: &Theme) -> Ink {
    let (base, variant) = scheme.split_once('_').unwrap_or((scheme, ""));
    let colorful = variant.is_empty();
    let kind = base.strip_prefix("colorful").and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
    let outlined = variant == "1" || scheme == "accent0_2";
    // What stands alone, and what goes with all of them.
    let one = if colorful { format!("accent{}", kind.max(2)) } else { slot_of(base, variant).to_string() };
    let one = one.as_str();
    let paper = if scheme == "accent0_3" { "lt2" } else { "lt1" };
    let of = series(scheme, nth, theme);
    let edge = |c: Clr| if outlined && c.mods.is_empty() { c.with("shade", 80_000) } else { c };
    let see = |mut c: Clr, a: i64| {
        c.mods.retain(|m| m.0 != "alpha");
        c.with("alpha", a)
    };
    let (fill, line, text) = match role {
        Role::Node if outlined => (Some(Clr::new("lt1")), Some(edge(of)), "dk1"),
        Role::Node => (Some(of), Some(Clr::new(paper)), "lt1"),
        Role::Lead if outlined => (Some(Clr::new("lt1")), Some(edge(Clr::new(one))), "dk1"),
        Role::Lead => {
            let c = match variant {
                "" => Clr::new(&format!("accent{}", kind.max(2) - 1)),
                "3" if base != "accent0" => Clr::new(one).with("shade", 80_000),
                "4" => Clr::new(one).with("shade", 60_000),
                "5" => Clr::new(one).with("alpha", 80_000),
                _ => Clr::new(one),
            };
            (Some(c), Some(Clr::new(paper)), "lt1")
        }
        Role::Arrow => {
            let c = match variant {
                "" => of,
                "3" if base != "accent0" => between(one, 90, 70, share(nth)),
                "4" => between(one, 90, 50, there_and_back(nth)),
                "5" => between(one, 90, 50, share(nth)),
                _ => Clr::new(one).with("tint", 60_000),
            };
            (Some(c.clone()), Some(c), if outlined { "dk1" } else { "lt1" })
        }
        Role::Line => {
            let c = match variant {
                "" => Clr::new(one),
                "3" if base != "accent0" => Clr::new(one).with("tint", 99_000),
                "4" | "5" => Clr::new(one).with("tint", 90_000),
                _ => Clr::new(one).with("shade", 60_000),
            };
            (None, Some(c), "tx1")
        }
        Role::Path => (None, Some(if colorful { of } else { Clr::new(one) }), "tx1"),
        Role::Pale if outlined => (Some(Clr::new("lt1").with("alpha", 90_000).with("tint", 40_000)), Some(Clr::new(one).with("alpha", 90_000)), "dk1"),
        Role::Pale => {
            let c = see(if colorful { of } else { Clr::new(one) }, 90_000).with("tint", if variant == "4" { 55_000 } else { 40_000 });
            (Some(c.clone()), Some(c), "dk1")
        }
        Role::Edge => (Some(Clr::new(paper)), Some(of), "dk1"),
        Role::Ground => (Some(Clr::new(one).with("tint", if variant == "4" { 55_000 } else { 40_000 })), None, "dk1"),
        Role::Venn => {
            let c = if outlined { Clr::new("lt1") } else { of.clone() };
            (Some(see(c, 50_000)), Some(if outlined { edge(of) } else { Clr::new(paper) }), "tx1")
        }
        Role::Bare => (None, None, "tx1"),
        Role::Image => (Some(if colorful { of } else { Clr::new(one) }.with("tint", 50_000)), Some(Clr::new(paper)), "lt1"),
    };
    let refs = refs(style, role);
    // Its lightest style sets dark words on a pale fill.
    let text = if style == "simple3" && text == "lt1" { "dk1" } else { text };
    Ink { fill: fill.filter(|_| refs.1 > 0), line: line.filter(|_| refs.0 > 0), text, refs }
}

/// The theme's edge, fill and effect a style gives a shape.
pub(super) fn refs(style: &str, role: Role) -> (u8, u8, u8) {
    let k = match style {
        "simple1" => 0,
        "simple2" => 1,
        "simple3" => 2,
        "simple4" => 3,
        // Those in three dimensions are nearest to the last without.
        _ => 4,
    };
    match role {
        Role::Node | Role::Lead | Role::Image => [(2, 1, 0), (3, 1, 1), (0, 2, 1), (0, 3, 2), (0, 3, 3)][k],
        Role::Arrow => [(0, 1, 0), (0, 1, 1), (0, 2, 1), (0, 3, 2), (0, 3, 3)][k],
        Role::Line => [(2, 0, 0), (2, 0, 0), (2, 0, 0), (1, 0, 0), (2, 0, 0)][k],
        Role::Path => (1, 0, 0),
        Role::Pale => [(2, 1, 0), (2, 1, 0), (1, 1, 0), (1, 1, 0), (1, 1, 2)][k],
        Role::Edge => [(2, 1, 0), (2, 1, 0), (1, 1, 0), (1, 1, 0), (1, 1, 2)][k],
        Role::Ground => [(0, 1, 0), (0, 1, 0), (0, 1, 1), (0, 1, 2), (0, 1, 2)][k],
        Role::Venn => [(2, 1, 0), (3, 1, 0), (0, 2, 0), (0, 3, 0), (0, 3, 3)][k],
        Role::Bare => (0, 0, 0),
    }
}
