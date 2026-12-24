//! The words of a metafile, drawn as the outlines of their letters. (Studio
//! addition: upstream skips the text records, so a diagram pasted as a
//! picture came without a word in it.)
//!
//! A record gives a string, the point it hangs from and, nearly always, how
//! far each letter is from the last, so the letters stand where the program
//! that made the picture had them even in a face that stands in for its own.

use crate::canvas::Canvas;
use crate::geom::{Op, P};
use wordcraft_fonts::FontDb;

/// A LOGFONT, as much of it as is drawn. `Copy`, as every object of the
/// table is: the name is kept in the record's own 32 places.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Font {
    /// Logical units: the em's height below zero, the line's above it.
    height: f64,
    /// The line's turn, in tenths of a degree against the clock.
    turn: f64,
    bold: bool,
    italic: bool,
    name: [char; 32],
}

impl Default for Font {
    fn default() -> Self {
        Font::new(0.0, 0.0, 400, false, "Arial")
    }
}

impl Font {
    pub fn new(height: f64, turn: f64, weight: i32, italic: bool, family: &str) -> Self {
        let mut name = ['\0'; 32];
        // An upright face for a line written downward has an @ before it.
        for (to, c) in name.iter_mut().zip(family.trim_start_matches('@').chars()) {
            *to = c;
        }
        Font { height, turn, bold: weight >= 600, italic, name }
    }

    fn family(&self) -> String {
        self.name.iter().take_while(|c| **c != '\0').collect()
    }
}

/// Draws `units` hung from `at` (or from where the pen is, when the anchor
/// says so), each letter `dx` from the last.
pub(crate) fn draw(cv: &mut Canvas, at: P, units: &[u16], dx: &[f64]) {
    let font = cv.font;
    let db = FontDb::global();
    let style = match (font.bold, font.italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    };
    let face = db.face(&font.family(), style);
    let (up, down) = face.vertical_metrics();
    let em = face.units_per_em();
    // No height asks for the default, 12 points at 96 dots an inch.
    let size = match font.height {
        h if h < 0.0 => -h,
        h if h > 0.0 => h * em / (up + down).max(1.0),
        _ => 16.0,
    };

    // Each letter, its face and how far it goes.
    let mut letters = Vec::new();
    let mut i = 0;
    for c in char::decode_utf16(units.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let wide = c.len_utf16();
        let own = if face.covers(c) || c.is_whitespace() || c.is_control() { None } else { db.fallback_styled(c, face.id(), font.bold, font.italic) };
        let from = own.unwrap_or_else(|| face.clone());
        let glyph = from.glyph_for(c);
        let given: Option<f64> = dx.get(i..i + wide).map(|d| d.iter().sum());
        let goes = given.unwrap_or_else(|| from.advance(glyph) * size / from.units_per_em());
        letters.push((from, glyph, goes, c.is_whitespace() || c.is_control()));
        i += wide;
    }
    let long: f64 = letters.iter().map(|l| l.2).sum();

    const UPDATE_CP: u32 = 1;
    let origin = if cv.align & UPDATE_CP != 0 { cv.at() } else { at };
    let left = match cv.align & 6 {
        6 => -long / 2.0,
        2 => -long,
        _ => 0.0,
    };
    let base = match cv.align & 24 {
        24 => 0.0,
        8 => -down * size / em,
        _ => up * size / em,
    };
    // Letters stand upright whichever way the page counts its heights.
    let flip = if cv.map.up() { -1.0 } else { 1.0 };
    let (sin, cos) = (font.turn / 10.0).to_radians().sin_cos();
    let map = cv.map;
    let place = |x: f64, y: f64| map.device((origin.0 + x * cos + y * sin, origin.1 + flip * (y * cos - x * sin)));

    let mut ops = Vec::new();
    let mut x = left;
    for (from, glyph, goes, blank) in &letters {
        if !blank {
            let k = size / from.units_per_em();
            let p = |q: kurbo::Point| place(x + q.x * k, base + q.y * k);
            let mut pen = kurbo::Point::ZERO;
            for el in db.outline(from, *glyph).elements() {
                match *el {
                    kurbo::PathEl::MoveTo(a) => {
                        ops.push(Op::M(p(a)));
                        pen = a;
                    }
                    kurbo::PathEl::LineTo(a) => {
                        ops.push(Op::L(p(a)));
                        pen = a;
                    }
                    kurbo::PathEl::QuadTo(c, a) => {
                        ops.push(Op::C(p(pen + (c - pen) * (2.0 / 3.0)), p(a + (c - a) * (2.0 / 3.0)), p(a)));
                        pen = a;
                    }
                    kurbo::PathEl::CurveTo(b, c, a) => {
                        ops.push(Op::C(p(b), p(c), p(a)));
                        pen = a;
                    }
                    kurbo::PathEl::ClosePath => ops.push(Op::Z),
                }
            }
        }
        x += goes;
    }
    cv.letters(ops);
    if cv.align & UPDATE_CP != 0 {
        cv.move_to((origin.0 + long * cos, origin.1 - flip * long * sin));
    }
}
