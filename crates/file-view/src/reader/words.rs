//! The words of a page: every letter with its place, in the order they are
//! read. A page shown is a picture, so a selection, the find and a copy are
//! made of these.

use std::ops::Range;

use hayro::hayro_interpret::font::{Glyph as Drawn, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask};
use hayro::hayro_syntax::object::{Array, Dict};
use hayro::kurbo::{Affine, BezPath, Point, Rect};

use super::file::Doc;

/// Room between two letters, in ems, that is a space.
const SPACE: f32 = 0.18;
/// A letter's box over and under its baseline, in ems.
const OVER: f64 = 880.;
const UNDER: f64 = -220.;

/// A letter whose word the file does not say, and nothing here can tell.
pub(super) const UNSAID: char = '\u{FFFD}';

/// What stands between a letter and the one before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gap {
    None,
    Space,
    Line,
}

#[derive(Clone, Debug)]
pub(crate) struct Letter {
    /// Its box on the page: left, top, right, bottom.
    pub(crate) at: [f32; 4],
    /// Its part of `Words::text`.
    text: (u32, u32),
    pub(crate) gap: Gap,
    /// Which way the line runs, in quarter turns: right, down, left, up.
    way: u8,
}

#[derive(Default, Debug)]
pub(crate) struct Words {
    text: String,
    pub(crate) letters: Vec<Letter>,
    /// The letters of each line.
    pub(crate) lines: Vec<Range<usize>>,
}

/// A letter as the page draws it.
#[derive(Clone)]
struct Raw {
    at: [f32; 4],
    text: String,
    em: f32,
    way: u8,
    /// Along its line from start to end, and the baseline's place across.
    from: f32,
    to: f32,
    base: f32,
}

#[derive(Default)]
struct Collect {
    out: Vec<Raw>,
}

impl Collect {
    fn letter(&mut self, place: Affine, advance: f64, text: String) {
        let at = |x: f64, y: f64| place * Point::new(x, y);
        let (start, end, up) = (at(0., 0.), at(advance, 0.), at(0., 1000.));
        let em = (up - start).hypot() as f32;
        if em < 0.5 || ![start.x, start.y, end.x, end.y, up.x, up.y].iter().all(|v| v.is_finite()) {
            return;
        }
        let run = end - start;
        let way = if run.x.abs() >= run.y.abs() { if run.x >= 0. { 0 } else { 2 } } else if run.y >= 0. { 1 } else { 3 };
        let corners = [at(0., UNDER), at(advance, UNDER), at(0., OVER), at(advance, OVER)];
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for c in corners {
            (x0, y0, x1, y1) = (x0.min(c.x), y0.min(c.y), x1.max(c.x), y1.max(c.y));
        }
        let frame = |p: Point| match way {
            0 => (p.x, p.y),
            1 => (p.y, -p.x),
            2 => (-p.x, -p.y),
            _ => (-p.y, p.x),
        };
        let ((from, base), (to, _)) = (frame(start), frame(end));
        self.out.push(Raw { at: [x0 as f32, y0 as f32, x1 as f32, y1 as f32], text, em, way, from: from as f32, to: to.max(from) as f32, base: base as f32 });
    }
}

impl<'a> Device<'a> for Collect {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                // A letter the file does not say is one all the same: it is
                // chosen and marked as the rest are, or a page of them has
                // nothing on it for the pointer.
                None => match &**glyph {
                    Drawn::Outline(outline) if outline.outline().elements().is_empty() => continue,
                    _ => UNSAID.to_string(),
                },
            };
            if text.chars().all(char::is_control) {
                continue;
            }
            // A letter's own room is a thousand to the em.
            let advance = match &**glyph {
                Drawn::Outline(outline) => outline.advance_width().filter(|w| *w > 0.).unwrap_or(500.) as f64,
                Drawn::Type3(_) => 500.,
            };
            self.letter(props.transform * glyph.transform(), advance, text);
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// The words of a page, by the same reading of it that draws it: the page's
/// own, then what is written on it since (a note typed on it). A page the
/// interpreter stops on has the words up to there, and what stands on a page
/// takes none of the page's own with it, however it is made.
pub(crate) fn read<'a>(doc: &'a Doc, page: usize, cache: &InterpreterCache<'a>) -> Words {
    let Some(p) = doc.pdf.pages().get(page) else { return Words::default() };
    let (w, h) = p.render_dimensions();
    let letters = |render_annotations: bool| {
        let mut words = Collect::default();
        let whole = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // What a loupe shows is there already: read again, it was found twice and counted twice.
            let settings = InterpreterSettings { render_annotations, skip_annotation: file_core::pdf_marks::is_loupe, ..super::faces::settings() };
            let mut context = Context::new(p.initial_transform(true).to_kurbo(), Rect::new(0., 0., w as f64, h as f64), cache, p.xref(), settings);
            interpret_page(p, &mut context, &mut words);
        }));
        (words.out, whole.is_ok())
    };
    let (mut raw, whole) = letters(false);
    let drawn_on = || p.raw().get::<Array<'_>>("Annots").is_some_and(|all| all.iter::<Dict<'_>>().any(|a| a.contains_key("AP")));
    if whole && std::panic::catch_unwind(std::panic::AssertUnwindSafe(drawn_on)).unwrap_or(false) {
        // A letter as large as the page is a mark, and a press anywhere
        // would be on it.
        let (own, most) = (raw.len(), w.max(h) / 4.);
        raw.extend(letters(true).0.into_iter().skip(own).filter(|l| l.em < most));
    }
    Words::from(raw)
}

/// A stretch of a line as it was drawn, and its box.
struct Piece {
    letters: Vec<Raw>,
    at: [f32; 4],
}

impl Piece {
    fn em(&self) -> f32 {
        self.letters.first().map_or(1., |l| l.em)
    }
}

fn around(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The pieces in the order a page is read, columns one after another: cut
/// at the widest gutter that runs the whole height, else at the widest
/// band with nothing in it, and each side the same way again.
fn by_place(pieces: &[Piece], mut of: Vec<usize>, out: &mut Vec<usize>, deep: usize) {
    if of.len() <= 1 || deep > 200 {
        out.extend(of);
        return;
    }
    // The widest room no piece reaches into, across (0) or down (1).
    let widest = |of: &mut Vec<usize>, axis: usize| {
        of.sort_by(|a, b| pieces[*a].at[axis].total_cmp(&pieces[*b].at[axis]));
        let (mut end, mut best) = (pieces[of[0]].at[axis + 2], (0., 0));
        for (n, ix) in of.iter().enumerate().skip(1) {
            let room = pieces[*ix].at[axis] - end;
            if room > best.0 {
                best = (room, n);
            }
            end = end.max(pieces[*ix].at[axis + 2]);
        }
        best
    };
    let em = of.iter().map(|ix| pieces[*ix].em()).fold(0., f32::max);
    let (room, at) = widest(&mut of, 0);
    let cut = if room > em * 0.9 { at } else { widest(&mut of, 1).1 };
    if cut == 0 {
        of.sort_by(|a, b| pieces[*a].at[1].total_cmp(&pieces[*b].at[1]).then(pieces[*a].at[0].total_cmp(&pieces[*b].at[0])));
        out.extend(of);
        return;
    }
    let rest = of.split_off(cut);
    by_place(pieces, of, out, deep + 1);
    by_place(pieces, rest, out, deep + 1);
}

/// Whether a page is drawn out of its reading order: one piece after
/// another in the same column mostly goes down, and here too many go up.
fn out_of_order(pieces: &[Piece]) -> bool {
    let (mut pairs, mut ups) = (0, 0);
    for (ix, b) in pieces.iter().enumerate() {
        // The last one drawn over or under it, a few back at most.
        let over = |a: &&Piece| a.at[2].min(b.at[2]) - a.at[0].max(b.at[0]) > 0.3 * (a.at[2] - a.at[0]).min(b.at[2] - b.at[0]);
        if let Some(a) = pieces[ix.saturating_sub(8)..ix].iter().rev().find(over) {
            pairs += 1;
            ups += usize::from(b.at[1] < a.at[1] - a.em());
        }
    }
    ups > 2 && ups * 100 > pairs * 15
}

impl Words {
    /// Each letter: its words, its box and which way its line runs.
    pub(super) fn each(&self) -> impl Iterator<Item = (&str, [f32; 4], u8)> {
        self.letters.iter().filter_map(|l| Some((self.text.get(l.text.0 as usize..l.text.1 as usize)?, l.at, l.way)))
    }

    fn from(raw: Vec<Raw>) -> Self {
        // Pieces of lines first: letters on one baseline, each after the last.
        let mut pieces: Vec<Piece> = Vec::new();
        for l in raw {
            if let Some(p) = pieces.last_mut() {
                let was = p.letters.last().expect("a piece has a letter");
                let em = was.em.max(l.em);
                if was.way == l.way && (l.base - was.base).abs() < em * 0.5 && l.from > was.from - was.em && l.from - was.to < em * 6. {
                    p.at = around(p.at, l.at);
                    p.letters.push(l);
                    continue;
                }
            }
            pieces.push(Piece { at: l.at, letters: vec![l] });
        }
        if out_of_order(&pieces) {
            let mut order = Vec::with_capacity(pieces.len());
            by_place(&pieces, (0..pieces.len()).collect(), &mut order, 0);
            let mut all: Vec<Option<Piece>> = pieces.into_iter().map(Some).collect();
            pieces = order.into_iter().filter_map(|ix| all[ix].take()).collect();
        }
        let mut words = Words::default();
        let mut last: Option<Raw> = None;
        for l in pieces.into_iter().flat_map(|p| p.letters) {
            let blank = |s: &str| s.chars().all(char::is_whitespace);
            let gap = match &last {
                None => Gap::Line,
                Some(was) => {
                    let em = was.em.max(l.em);
                    if was.way != l.way || (l.base - was.base).abs() > em * 0.5 || l.from < was.from - was.em {
                        Gap::Line
                    } else if l.from - was.to > l.em * SPACE && !blank(&was.text) && !blank(&l.text) {
                        Gap::Space
                    } else {
                        Gap::None
                    }
                }
            };
            let ix = words.letters.len();
            match words.lines.last_mut() {
                Some(line) if gap != Gap::Line => line.end = ix + 1,
                _ => words.lines.push(ix..ix + 1),
            }
            let from = words.text.len() as u32;
            words.text.push_str(&l.text);
            words.letters.push(Letter { at: l.at, text: (from, words.text.len() as u32), gap, way: l.way });
            last = Some(l);
        }
        words
    }

    pub(crate) fn len(&self) -> usize {
        self.letters.len()
    }

    pub(crate) fn of(&self, ix: usize) -> &str {
        let (from, to) = self.letters[ix].text;
        &self.text[from as usize..to as usize]
    }

    /// The words from one place between letters to another, a line of the
    /// page a line.
    pub(crate) fn text(&self, range: Range<usize>) -> String {
        let range = range.start..range.end.min(self.len());
        let mut out = String::new();
        for ix in range.clone() {
            if ix > range.start {
                match self.letters[ix].gap {
                    Gap::Space => out.push(' '),
                    Gap::Line => out.push('\n'),
                    Gap::None => {}
                }
            }
            out.push_str(self.of(ix));
        }
        out
    }

    fn line_box(&self, line: &Range<usize>) -> [f32; 4] {
        self.letters[line.clone()].iter().map(|l| l.at).reduce(around).unwrap_or_default()
    }

    /// The place between two letters nearest to a point of the page: of the
    /// nearest line, before or after the letter there by the half of it the
    /// point is on.
    pub(crate) fn caret(&self, x: f32, y: f32) -> Option<usize> {
        let off = |v: f32, a: f32, b: f32| if v < a { a - v } else if v > b { v - b } else { 0. };
        let far = |line: &&Range<usize>| {
            let (at, along) = (self.line_box(line), self.letters[line.start].way % 2 == 0);
            let (dx, dy) = (off(x, at[0], at[2]), off(y, at[1], at[3]));
            if along { dy * 4. + dx } else { dx * 4. + dy }
        };
        let line = self.lines.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let before = |l: &Letter| {
            let (mx, my) = ((l.at[0] + l.at[2]) / 2., (l.at[1] + l.at[3]) / 2.);
            match l.way {
                0 => mx < x,
                1 => my < y,
                2 => mx > x,
                _ => my > y,
            }
        };
        Some(line.start + self.letters[line.clone()].iter().take_while(|l| before(l)).count())
    }

    /// The letter a point is on, not the room between words or lines.
    pub(crate) fn on(&self, x: f32, y: f32) -> Option<usize> {
        self.letters.iter().enumerate().position(|(ix, l)| x >= l.at[0] && x <= l.at[2] && y >= l.at[1] && y <= l.at[3] && !self.of(ix).trim().is_empty())
    }

    /// The word a letter is in, by the rule every pane has (`words.rs`), or
    /// one mark by itself.
    pub(crate) fn word(&self, at: usize) -> Range<usize> {
        if self.letters.is_empty() {
            return 0..0;
        }
        let at = at.min(self.len() - 1);
        let blank = |ix: usize| self.of(ix).trim().is_empty();
        let (mut a, mut b) = (at, at + 1);
        while a > 0 && self.letters[a].gap == Gap::None && !blank(a - 1) {
            a -= 1;
        }
        while b < self.len() && self.letters[b].gap == Gap::None && !blank(b) {
            b += 1;
        }
        // Where each letter of the run ends in its words: a ligature is one
        // letter of the page and several of the word.
        let run: String = (a..b).map(|ix| self.of(ix)).collect();
        let ends: Vec<usize> = (a..b).scan(0, |to, ix| { *to += self.of(ix).len(); Some(*to) }).collect();
        let word = crate::words::of_letter(&run, ends[at - a] - self.of(at).len());
        let place = |byte: usize| ends.iter().take_while(|end| **end <= byte).count();
        a + place(word.start)..a + place(word.end - 1) + 1
    }

    pub(crate) fn line(&self, at: usize) -> Range<usize> {
        self.lines.iter().find(|l| l.contains(&at)).or(self.lines.last()).cloned().unwrap_or(0..0)
    }

    /// The boxes a stretch of the words is marked with, one a line.
    pub(crate) fn marks(&self, range: Range<usize>) -> Vec<[f32; 4]> {
        self.marks_with_way(range).into_iter().map(|(b, _)| b).collect()
    }

    /// The same, each with the way its line runs, in quarter turns: right,
    /// down, left, up.
    pub(crate) fn marks_with_way(&self, range: Range<usize>) -> Vec<([f32; 4], u8)> {
        let range = range.start..range.end.min(self.len());
        let first = self.lines.partition_point(|l| l.end <= range.start);
        self.lines[first..].iter().take_while(|l| l.start < range.end).map(|l| (self.line_box(&(l.start.max(range.start)..l.end.min(range.end))), self.letters[l.start].way)).collect()
    }

    /// The words whose middle is in a box of the page.
    pub(crate) fn inside(&self, b: [f32; 4]) -> String {
        let mut out = String::new();
        for (ix, l) in self.letters.iter().enumerate() {
            let (x, y) = ((l.at[0] + l.at[2]) / 2., (l.at[1] + l.at[3]) / 2.);
            if x < b[0] || x > b[2] || y < b[1] || y > b[3] {
                continue;
            }
            if !out.is_empty() && l.gap != Gap::None {
                out.push(' ');
            }
            out.push_str(self.of(ix));
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Letters a tenth of a point wide apart, each line at its place.
    pub(crate) fn page(lines: &[(f32, f32, &str)]) -> Words {
        let mut raw = Collect::default();
        for (x, y, text) in lines {
            for (n, c) in text.chars().enumerate() {
                if c != ' ' {
                    raw.letter(Affine::new([0.01, 0., 0., -0.01, (*x + n as f32 * 5.) as f64, *y as f64]), 500., c.to_string());
                }
            }
        }
        Words::from(raw.out)
    }

    #[test]
    fn words_are_read_by_their_places() {
        let words = page(&[(10., 20., "two words"), (10., 34., "below")]);
        assert_eq!(words.text(0..words.len()), "two words\nbelow");
        assert_eq!(words.lines, vec![0..8, 8..13]);
        // The middle of "words", and its end past the last letter.
        let on = words.on(10. + 5.5 * 5., 18.).unwrap();
        assert_eq!(words.text(words.word(on)), "words");
        assert_eq!(words.text(words.line(on)), "two words");
        assert_eq!(words.caret(500., 18.), Some(8));
        assert_eq!(words.caret(0., 500.), Some(8));
        assert_eq!(words.on(10. + 3.5 * 5., 18.), None);
    }

    #[test]
    fn a_page_drawn_out_of_order_is_read_by_its_columns() {
        // Two columns under a title, drawn from the foot up.
        let mut lines = Vec::new();
        for n in (0..6).rev() {
            lines.push((100., 60. + 12. * n as f32, "right"));
            lines.push((10., 60. + 12. * n as f32, "left"));
        }
        lines.push((10., 20., "a title over both columns"));
        let words = page(&lines);
        let text = words.text(0..words.len());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "a title over both columns");
        assert!(lines[1..7].iter().all(|l| *l == "left") && lines[7..].iter().all(|l| *l == "right"), "{lines:?}");
    }

    #[test]
    fn a_line_that_runs_up_the_page_is_one_line() {
        let mut raw = Collect::default();
        for (n, c) in "side".chars().enumerate() {
            raw.letter(Affine::new([0., -0.01, -0.01, 0., 20., 200. - n as f64 * 5.]), 500., c.to_string());
        }
        let words = Words::from(raw.out);
        assert_eq!(words.text(0..4), "side");
        assert_eq!(words.lines.len(), 1);
        assert_eq!(words.caret(18., 100.), Some(4));
        assert_eq!(words.caret(18., 300.), Some(0));
    }
}
