//! Words that stand at an angle: a cell's, a chart's axis'. The window
//! draws its letters upright only, so these are drawn as their outlines.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::*;
use hayro::kurbo::{PathEl, Point as At};
use wordcraft_fonts::FontDb;

pub(super) struct Turned<'a> {
    pub text: &'a str,
    pub family: &'a str,
    /// In the window's points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub ink: Hsla,
    /// With the clock, in radians.
    pub turn: f32,
}

struct Letter {
    path: std::sync::Arc<wordcraft_fonts::BezPath>,
    k: f64,
    at: f64,
}

/// The letters set along a line, how long it is, and how far it goes over
/// and under its base.
struct Line {
    letters: Vec<Letter>,
    long: f64,
    up: f64,
    down: f64,
}

/// What a line's letters go by: its words, how they are set, and which faces there are.
#[derive(PartialEq, Eq, Hash)]
struct Set {
    text: String,
    family: String,
    size: u32,
    bold: bool,
    italic: bool,
    faces: u64,
}

impl Turned<'_> {
    /// How long other words would be, set as these are.
    pub(super) fn of(&self, text: &str) -> f32 {
        Turned { text, ..*self }.long()
    }

    /// The line as it was set last, or set now. Its face is looked for among every face there is, and what is turned was set four times a frame, for its room, its length and its letters: a quarter of a frame of a workbook with slanted heads.
    fn set(&self) -> Rc<Line> {
        thread_local! {
            static SET: RefCell<HashMap<Set, Rc<Line>>> = RefCell::default();
        }
        /// The most lines kept: a sheet's in view many times over.
        const KEPT: usize = 600;
        let key = Set { text: self.text.into(), family: self.family.into(), size: self.size.to_bits(), bold: self.bold, italic: self.italic, faces: FontDb::global().generation() };
        SET.with(|set| {
            if let Some(line) = set.borrow().get(&key) {
                return line.clone();
            }
            let line = Rc::new(self.set_anew());
            let mut set = set.borrow_mut();
            if set.len() >= KEPT {
                set.clear();
            }
            set.insert(key, line.clone());
            line
        })
    }

    fn set_anew(&self) -> Line {
        let db = FontDb::global();
        let style = match (self.bold, self.italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (false, false) => "Regular",
        };
        let face = db.face(self.family, style);
        let size = self.size as f64;
        let (up, down) = face.vertical_metrics();
        let em = face.units_per_em().max(1.);
        let (mut letters, mut x) = (Vec::new(), 0.);
        for c in self.text.chars().filter(|c| !c.is_control()).take(2000) {
            let other = if face.covers(c) || c.is_whitespace() { None } else { db.fallback_styled(c, face.id(), self.bold, self.italic) };
            let from = other.unwrap_or_else(|| face.clone());
            let (glyph, k) = (from.glyph_for(c), size / from.units_per_em().max(1.));
            if !c.is_whitespace() {
                letters.push(Letter { path: db.outline(&from, glyph), k, at: x });
            }
            x += from.advance(glyph) * k;
        }
        Line { letters, long: x, up: up * size / em, down: down * size / em }
    }

    /// How long the line of it is.
    pub fn long(&self) -> f32 {
        self.set().long as f32
    }

    /// How tall the line of it is.
    pub fn tall(&self) -> f32 {
        let line = self.set();
        (line.up + line.down) as f32
    }

    /// Its line's upper left corner, turned as it is, with its middle at a point.
    pub fn corner(&self, middle: Point<Pixels>) -> Point<Pixels> {
        let (sin, cos) = self.turn.sin_cos();
        let (x, y) = (-self.long() / 2., -self.tall() / 2.);
        middle + point(px(x * cos - y * sin), px(x * sin + y * cos))
    }

    /// How much room it takes, turned as it is.
    pub fn room(&self) -> Size<Pixels> {
        let line = self.set();
        let (sin, cos) = (self.turn as f64).sin_cos();
        let tall = line.up + line.down;
        size(px((line.long * cos.abs() + tall * sin.abs()) as f32), px((line.long * sin.abs() + tall * cos.abs()) as f32))
    }

    /// Drawn with its middle at a point.
    pub fn paint(&self, middle: Point<Pixels>, window: &mut Window) {
        let line = self.set();
        let (sin, cos) = (self.turn as f64).sin_cos();
        let base = (line.up - line.down) / 2.;
        for l in &line.letters {
            let put = |q: At| {
                let (x, y) = (l.at + q.x * l.k - line.long / 2., q.y * l.k + base);
                point(middle.x + px((x * cos - y * sin) as f32), middle.y + px((x * sin + y * cos) as f32))
            };
            let mut path = PathBuilder::fill();
            let mut open = false;
            for el in l.path.elements() {
                match *el {
                    PathEl::MoveTo(a) => {
                        if std::mem::replace(&mut open, true) {
                            path.close();
                        }
                        path.move_to(put(a));
                    }
                    PathEl::LineTo(a) => path.line_to(put(a)),
                    PathEl::QuadTo(c, a) => path.curve_to(put(a), put(c)),
                    PathEl::CurveTo(b, c, a) => path.cubic_bezier_to(put(a), put(b), put(c)),
                    PathEl::ClosePath => {
                        if std::mem::take(&mut open) {
                            path.close();
                        }
                    }
                }
            }
            if open {
                path.close();
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, self.ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Turned;

    #[test]
    fn words_on_their_side_take_the_room_the_other_way() {
        let words = |turn: f32| Turned { text: "Quarterly", family: "Arial", size: 12., bold: false, italic: false, ink: gpui::black(), turn }.room();
        let (flat, up) = (words(0.), words(std::f32::consts::FRAC_PI_2));
        assert!((f32::from(flat.width) - f32::from(up.height)).abs() < 0.01 && (f32::from(flat.height) - f32::from(up.width)).abs() < 0.01);
        assert!(flat.width > flat.height);
    }
}
