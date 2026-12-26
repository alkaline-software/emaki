//! The person's pens: the row of them on the Draw page, each with its thickness and its color, one row for every kind of file, kept from one launch to the next in the product's `state/ink.json`.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard};

use gpui::App;
use serde::{Deserialize, Serialize};

use super::stroke::{Brush, Effect, Kind, MM};
use crate::i18n::{phrase, t, tf};

/// The most pens there are at a time.
pub const MOST: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pen {
    pub kind: Kind,
    pub color: u32,
    /// How thick it is, in millimeters.
    pub mm: f32,
    #[serde(default)]
    pub effect: Effect,
}

/// The colors a pen is offered in, by their names: Office's own for its inks.
pub const PEN_COLORS: [(&str, u32); 16] = [
    (phrase("Black"), 0x000000),
    (phrase("Dark Gray"), 0x333333),
    (phrase("Gray"), 0x849398),
    (phrase("White"), 0xFFFFFF),
    (phrase("Red"), 0xE71224),
    (phrase("Orange"), 0xF6630D),
    (phrase("Yellow"), 0xFFC114),
    (phrase("Light Green"), 0x66CC00),
    (phrase("Green"), 0x008C3A),
    (phrase("Light Blue"), 0x33CCFF),
    (phrase("Sky Blue"), 0x00A0D7),
    (phrase("Dark Blue"), 0x004F8B),
    (phrase("Purple"), 0x5B2D90),
    (phrase("Magenta"), 0xAB008B),
    (phrase("Plum"), 0xCC0066),
    (phrase("Pink"), 0xFF0066),
];

/// And a highlighter in.
pub const MARKER_COLORS: [(&str, u32); 16] = [
    (phrase("Yellow"), 0xFFFC00),
    (phrase("Lime"), 0x00F900),
    (phrase("Turquoise"), 0x00FDFF),
    (phrase("Pink"), 0xFF40FF),
    (phrase("Orange"), 0xFF8517),
    (phrase("Light Green"), 0xA2D762),
    (phrase("Light Blue"), 0xA9D8FF),
    (phrase("Rose|ink"), 0xFFACD5),
    (phrase("Red"), 0xFF2500),
    (phrase("Dark Red"), 0xEF0C4D),
    (phrase("Green"), 0x00B44B),
    (phrase("Blue"), 0x0069AF),
    (phrase("Lavender"), 0xD9AEFF),
    (phrase("Light Gray"), 0xE6E6E6),
    (phrase("Gray"), 0x969696),
    (phrase("Black"), 0x000000),
];

const EFFECTS: [(Effect, &str); 8] = [
    (Effect::Rainbow, phrase("Rainbow")),
    (Effect::Galaxy, phrase("Galaxy")),
    (Effect::Lava, phrase("Lava")),
    (Effect::Ocean, phrase("Ocean")),
    (Effect::RoseGold, phrase("Rose Gold")),
    (Effect::Gold, phrase("Gold")),
    (Effect::Silver, phrase("Silver")),
    (Effect::Bronze, phrase("Bronze")),
];

/// What an effect is called.
pub fn effect_name(e: Effect) -> &'static str {
    EFFECTS.iter().find(|x| x.0 == e).map_or("", |x| x.1)
}

impl Pen {
    /// One as it is added: the first thickness and color Office gives its kind.
    pub fn new(kind: Kind) -> Self {
        match kind {
            Kind::Pen => Pen { kind, color: 0x000000, mm: 0.35, effect: Effect::None },
            Kind::Pencil => Pen { kind, color: 0x849398, mm: 0.5, effect: Effect::None },
            Kind::Highlighter => Pen { kind, color: 0xFFFC00, mm: 6., effect: Effect::None },
        }
    }

    pub fn brush(&self) -> Brush {
        Brush::new(self.kind, self.color, self.mm as f64, if self.kind == Kind::Pen { self.effect } else { Effect::None })
    }

    /// The colors its kind is offered in, and the thicknesses in millimeters.
    pub fn colors(kind: Kind) -> &'static [(&'static str, u32); 16] {
        if kind == Kind::Highlighter { &MARKER_COLORS } else { &PEN_COLORS }
    }

    pub fn widths(kind: Kind) -> [f32; 5] {
        if kind == Kind::Highlighter { [2., 4., 6., 8., 10.] } else { [0.25, 0.35, 0.5, 1., 3.5] }
    }

    pub fn icon(kind: Kind) -> &'static str {
        match kind {
            Kind::Pen => "icons/pen.svg",
            Kind::Pencil => "icons/pencil.svg",
            Kind::Highlighter => "icons/highlighter.svg",
        }
    }

    pub fn kind_name(kind: Kind) -> &'static str {
        match kind {
            Kind::Pen => phrase("Pen"),
            Kind::Pencil => phrase("Pencil"),
            Kind::Highlighter => phrase("Highlighter"),
        }
    }

    /// The name of its color or its effect, or the color itself where it has none.
    fn color_name(&self) -> String {
        if self.kind == Kind::Pen && self.effect != Effect::None {
            return t(effect_name(self.effect)).to_string();
        }
        Self::colors(self.kind).iter().find(|c| c.1 == self.color).map_or_else(|| format!("#{:06X}", self.color), |c| t(c.0).to_string())
    }

    /// What it is called, as Office says it: "Pen: Black, 0.35 mm".
    pub fn said(&self) -> String {
        tf("{pen}: {color}, {width}", &[("pen", &t(Self::kind_name(self.kind))), ("color", &self.color_name()), ("width", &width_said(self.mm))])
    }
}

/// A thickness in the window's language.
pub fn width_said(mm: f32) -> String {
    let n = format!("{mm}");
    let n = if matches!(crate::i18n::lang(), "de" | "fr" | "es") { n.replace('.', ",") } else { n };
    tf("{n} mm", &[("n", &n)])
}

/// How an eraser goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Eraser {
    /// The whole stroke it touches.
    #[default]
    Stroke,
    /// The piece of a stroke between those it crosses.
    Segment,
    /// What it goes over, so large.
    Small,
    Medium,
    Large,
}

impl Eraser {
    pub const ALL: [(Eraser, &'static str, &'static str); 5] = [
        (Eraser::Stroke, "icons/eraser.svg", phrase("Stroke Eraser")),
        (Eraser::Segment, "icons/eraser-segment.svg", phrase("Segment Eraser")),
        (Eraser::Small, "icons/eraser-small.svg", phrase("Small Eraser")),
        (Eraser::Medium, "icons/eraser-medium.svg", phrase("Medium Eraser")),
        (Eraser::Large, "icons/eraser-large.svg", phrase("Large Eraser")),
    ];

    /// Half of how wide it is on the page.
    pub fn half(self) -> f64 {
        match self {
            Eraser::Stroke | Eraser::Segment => 0.6 * MM,
            Eraser::Small => 1.5 * MM,
            Eraser::Medium => 3. * MM,
            Eraser::Large => 6. * MM,
        }
    }
}

/// The row, and what was last in the hand.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Pens {
    pub all: Vec<Pen>,
    pub last: usize,
    pub eraser: Eraser,
}

impl Default for Pens {
    fn default() -> Self {
        // As Office's own row begins.
        let all = vec![Pen::new(Kind::Pen), Pen { color: 0xE71224, ..Pen::new(Kind::Pen) }, Pen::new(Kind::Pencil), Pen::new(Kind::Highlighter)];
        Pens { all, last: 0, eraser: Eraser::Stroke }
    }
}

impl Pens {
    /// As read, with nothing in it a pen cannot be.
    fn sound(mut self) -> Self {
        self.all.truncate(MOST);
        for p in &mut self.all {
            p.color &= 0xFFFFFF;
            p.mm = if p.mm.is_finite() { p.mm.clamp(0.1, 20.) } else { Pen::new(p.kind).mm };
        }
        self.last = self.last.min(self.all.len().saturating_sub(1));
        self
    }

    /// One more, beside the last of its kind and in the first color of it that none has: its place, none where there are as many as there can be.
    pub fn add(&mut self, kind: Kind) -> Option<usize> {
        if self.all.len() >= MOST {
            return None;
        }
        let new = Pen::new(kind);
        let taken = |c: u32| self.all.iter().any(|p| p.kind == kind && p.color == c && p.effect == Effect::None);
        // White is no first color for a page.
        let color = std::iter::once(new.color).chain(Pen::colors(kind).iter().map(|c| c.1)).find(|c| *c != 0xFFFFFF && !taken(*c)).unwrap_or(new.color);
        let at = self.all.iter().rposition(|p| p.kind == kind).map_or(self.all.len(), |n| n + 1);
        self.all.insert(at, Pen { color, ..new });
        Some(at)
    }

    pub fn remove(&mut self, at: usize) {
        if at < self.all.len() {
            self.all.remove(at);
            self.last = if self.last > at { self.last - 1 } else { self.last }.min(self.all.len().saturating_sub(1));
        }
    }
}

fn file() -> PathBuf {
    file_core::paths::state_dir().join("ink.json")
}

static PENS: LazyLock<Mutex<Pens>> = LazyLock::new(|| Mutex::new(file_core::paths::read_json(&file()).and_then(|v| serde_json::from_value::<Pens>(v).ok()).unwrap_or_default().sound()));

fn held() -> MutexGuard<'static, Pens> {
    PENS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pens there are.
pub fn pens() -> Pens {
    held().clone()
}

/// The pens changed, and written down off the main thread.
pub fn change<R>(how: impl FnOnce(&mut Pens) -> R, cx: &mut App) -> R {
    let (out, now) = {
        let mut all = held();
        let was = all.clone();
        let out = how(&mut all);
        (out, (*all != was).then(|| serde_json::to_value(&*all).ok()).flatten())
    };
    if now.is_some() {
        cx.background_executor()
            .spawn(async {
                // As they are when it is written, and not as they were asked to be: two of these may pass each other.
                let all = held();
                if let Ok(v) = serde_json::to_value(&*all) {
                    let _ = file_core::paths::write_json(&file(), &v);
                }
            })
            .detach();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pen_is_added_beside_its_kind_in_a_color_of_its_own() {
        let mut p = Pens::default();
        assert_eq!(p.add(Kind::Pen), Some(2));
        assert_eq!(p.all[2].color, 0x333333);
        assert_eq!(p.add(Kind::Highlighter), Some(5));
        assert_eq!(p.all[5].color, 0x00F900);
        while p.add(Kind::Pencil).is_some() {}
        assert_eq!(p.all.len(), MOST);
        p.last = MOST - 1;
        p.remove(0);
        assert_eq!((p.all.len(), p.last), (MOST - 1, MOST - 2));
        for _ in 0..MOST {
            p.remove(0);
        }
        assert_eq!((p.all.len(), p.last), (0, 0));
        assert_eq!(p.add(Kind::Pen), Some(0));
    }

    #[test]
    fn what_was_written_down_is_read_and_made_sound() {
        let p = Pens::default();
        assert_eq!(serde_json::from_value::<Pens>(serde_json::to_value(&p).unwrap()).unwrap(), p);
        let odd: Pens = serde_json::from_str(r#"{"all":[{"kind":"pen","color":4294967295,"mm":-3.0}],"last":9}"#).unwrap();
        let odd = odd.sound();
        assert_eq!((odd.all[0].color, odd.all[0].mm, odd.last), (0xFFFFFF, 0.1, 0));
    }

    #[test]
    fn a_marker_is_as_office_makes_it() {
        let b = Pen::new(Kind::Highlighter).brush();
        assert!((b.wide / MM - 3.).abs() < 1e-6 && (b.tall / MM - 6.).abs() < 1e-6 && b.flat && b.masks && b.steady);
        assert_eq!(b.kind(), Kind::Highlighter);
        assert_eq!(Pen::new(Kind::Pencil).brush().kind(), Kind::Pencil);
    }
}
