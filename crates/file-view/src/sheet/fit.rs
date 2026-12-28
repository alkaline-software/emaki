//! How much room a workbook's words take: a row's height, a column's width and where words break over lines, by the rules Excel was measured to go by (`docs/sheet.md`). A letter is as wide as whole points of it, as Excel sets one, so what fits here fits there.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex};

use gridcraft_core::{CellRef, MAX_COLS, Value};
use gridcraft_engine::display;
use gridcraft_model::{DEFAULT_COL_WIDTH, LineInfo, Sheet, Style, Workbook};
use wordcraft_fonts::FontFace;

/// A dot of a file's sizes, which are 96 to the inch, in points of a letter, which the window's grid counts in.
pub const DOT: f32 = 0.75;
/// What a cell keeps clear at its two sides together.
pub const SIDES: f32 = 5.;
/// The most a row can be.
const TALLEST: f32 = 409.;

/// A cell's face, as its widths are asked for.
#[derive(Clone)]
pub struct Face {
    face: Option<Arc<FontFace>>,
    size: f32,
    bold: bool,
    widths: Arc<Mutex<HashMap<char, f32>>>,
}

type Widths = Arc<Mutex<HashMap<char, f32>>>;
/// By the family, its style and size, and the faces there were (`office_faces::arrivals`).
type Kept = HashMap<(String, bool, bool, u32, usize), (Option<Arc<FontFace>>, Widths)>;

impl Face {
    pub fn new(family: &str, size: f32, bold: bool, italic: bool) -> Face {
        static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Default::default);
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let (face, widths) = kept.entry((family.to_string(), bold, italic, size.to_bits(), crate::office_faces::arrivals())).or_insert_with(|| (crate::office_faces::face(&crate::office_faces::in_cells(family), bold, italic), Widths::default())).clone();
        Face { face, size, bold, widths }
    }

    pub fn of(st: &Style) -> Face {
        Face::new(&st.font.name, st.font.size, st.font.bold, st.font.italic)
    }

    fn letter(&self, c: char) -> f32 {
        *self.widths.lock().unwrap_or_else(|e| e.into_inner()).entry(c).or_insert_with(|| {
            if c.is_control() {
                return 0.;
            }
            let own = self.face.as_ref().and_then(|f| {
                let g = f.glyph_for(c);
                (g != 0).then(|| (f.advance(g) / f.units_per_em().max(1.)) as f32)
            });
            // A letter its face lacks is another's: as wide as it is tall in East Asia, about half of that elsewhere.
            let em = own.unwrap_or(if super::data::width_of(c.encode_utf8(&mut [0; 4])) > 1 { 1. } else if self.bold { 0.56 } else { 0.52 });
            (em * self.size).round()
        })
    }

    /// How wide words are.
    pub fn width(&self, text: &str) -> f32 {
        text.chars().map(|c| self.letter(c)).sum()
    }

    /// From one line's foot to the next one's. The Calibri that comes with Windows and the one in Office for the Mac differ in the height they give a Mac and agree in the one they give Windows, so each system's own is asked for.
    pub fn line(&self) -> f32 {
        let (up, down) = self.face.as_ref().map_or((0., 0.), |f| {
            let (a, d) = if crate::sys::ROWS_AS_WINDOWS { f.windows_metrics() } else { f.vertical_metrics() };
            let em = f.units_per_em().max(1.);
            ((a / em) as f32, (d.abs() / em) as f32)
        });
        ((up.max(1.) + down.max(0.2)) * self.size.round() + 2.).round()
    }

    /// The words of a cell so wide, in lines. A word longer than a line is broken where the line ends; a letter of East Asia is a word to itself, and a mark that ends a phrase stays with what is before it.
    pub fn broken(&self, text: &str, wide: f32) -> Vec<Range<usize>> {
        broken(text, wide, &|_, c| self.letter(c))
    }
}

/// The same where the words are of several faces: `letter` says how wide the one at a byte is.
fn broken(text: &str, wide: f32, letter: &dyn Fn(usize, char) -> f32) -> Vec<Range<usize>> {
    let room = (wide - SIDES).max(1.);
    let mut out = Vec::new();
    let mut from = 0;
    for part in text.split('\n') {
        break_line(text, from..from + part.len(), room, letter, &mut out);
        from += part.len() + 1;
    }
    out
}

/// Words of several looks in lines, each with how tall it is: as the tallest of its letters. Each run is as long as it says.
pub fn broken_in(text: &str, runs: &[(usize, Face)], wide: f32) -> Vec<(Range<usize>, f32)> {
    let ends: Vec<usize> = runs.iter().scan(0, |at, r| { *at += r.0; Some(*at) }).collect();
    let of = |at: usize| ends.iter().position(|e| at < *e).unwrap_or(runs.len().saturating_sub(1));
    let parts = broken(text, wide, &|at, c| runs.get(of(at)).map_or(0., |r| r.1.letter(c)));
    parts
        .into_iter()
        .map(|p| {
            let last = of(p.end.saturating_sub(1).max(p.start));
            let tall = (of(p.start)..=last).filter_map(|n| runs.get(n)).map(|r| r.1.line()).fold(0., f32::max);
            (p, tall)
        })
        .collect()
}

/// How wide a part of them is.
fn across(text: &str, part: Range<usize>, runs: &[(usize, Face)]) -> f32 {
    let mut from = 0;
    runs.iter()
        .map(|(n, face)| {
            let own = part.start.max(from)..part.end.min(from + n);
            from += n;
            if own.start < own.end { text.get(own).map_or(0., |t| face.width(t)) } else { 0. }
        })
        .sum()
}

fn break_line(text: &str, line: Range<usize>, room: f32, letter: &dyn Fn(usize, char) -> f32, out: &mut Vec<Range<usize>>) {
    let alone = |c: char| super::data::width_of(c.encode_utf8(&mut [0; 4])) > 1;
    let ends = |c: char| "，。、；：？！）」』】》〉”’…,.;:?!)]}%".contains(c);
    let opens = |c: char| "（「『【《〈“‘([{".contains(c);
    let (mut start, mut at, mut may) = (line.start, 0f32, None::<usize>);
    let mut was: Option<char> = None;
    for (i, c) in text[line.clone()].char_indices().map(|(i, c)| (i + line.start, c)) {
        let w = letter(i, c);
        if let Some(b) = was {
            let after_space = b == ' ' && c != ' ';
            let between = (alone(b) || alone(c)) && !ends(c) && !opens(b) && b != ' ' && c != ' ';
            let hyphen = b == '-' && c.is_alphabetic();
            if after_space || between || hyphen {
                may = Some(i);
            }
        }
        // Spaces at a line's end hang over it.
        if c != ' ' && at + w > room && i > start {
            let cut = may.filter(|m| *m > start).unwrap_or(i);
            out.push(start..cut);
            (start, may) = (cut, None);
            at = text[cut..i].char_indices().map(|(n, c)| letter(cut + n, c)).sum();
        }
        at += w;
        was = Some(c);
    }
    out.push(start..line.end);
}

impl Face {
    /// A number as Excel shows one that has no format of its own in a column so wide: rounded to what fits, and `None` where nothing of it does.
    pub fn number(&self, n: f64, wide: f32) -> Option<String> {
        let digit = self.letter('0').max(1.);
        let room = wide - SIDES - if n < 0. { self.letter('-') } else { 0. };
        let mut fits = (room / digit) as usize;
        // A power of ten with one figure before it is narrower than its count of letters.
        if fits == 4 && room >= digit * 4. + digit * 0.66 {
            fits = 5;
        }
        let said = gridcraft_numfmt::format_general_fit(n.abs(), fits.min(11));
        let said = said.or_else(|| (n.abs() < 1. && fits > 0).then(|| "0".into()))?;
        (said.chars().count() <= fits).then(|| if n < 0. && said != "0" { format!("-{said}") } else { said })
    }

    /// How many `#` stand for a number that does not fit.
    pub fn hashes(&self, wide: f32) -> usize {
        ((wide - SIDES) / self.letter('#').max(1.)).max(1.) as usize
    }

    /// Whether words, or a number, go in a cell so wide.
    pub fn fits(&self, text: &str, wide: f32) -> bool {
        self.width(text) <= wide - SIDES
    }
}

/// How wide a column stands in the window for the width a file gives it. Excel on a Mac counts a figure as six points of a letter 11 high, where Windows counts seven dots of a screen for one 15 high: its columns are a tenth wider beside their words, and a workbook made there breaks its lines there.
pub fn shown(width: f32) -> f32 {
    if !crate::sys::COLUMNS_IN_POINTS {
        width * DOT
    } else if (width - DEFAULT_COL_WIDTH).abs() < 0.01 {
        53.
    } else {
        (width * 6. / 7.).round()
    }
}

/// The width a file is given for a column that stands so wide.
pub fn kept(width: f32) -> f32 {
    if !crate::sys::COLUMNS_IN_POINTS {
        return (width / DOT).round();
    }
    let points = width.round();
    if points == 53. { DEFAULT_COL_WIDTH } else { (points * 7. / 6.).round() }
}

/// A column's width counted in figures, as Excel says it.
pub fn figures(width: f32) -> f32 {
    let (figure, had) = if crate::sys::COLUMNS_IN_POINTS { (6., shown(width)) } else { (7., width) };
    ((had - 5.) / figure * 100.).round().max(0.) / 100.
}

/// The width a file is given for so many figures.
pub fn of_figures(n: f32) -> f32 {
    if crate::sys::COLUMNS_IN_POINTS { kept(n * 6. + 5.) } else { (n * 7. + 5.).round() }
}

/// The height a row's words ask for, as a file is given one, and `None` where that is the sheet's own.
pub fn row(wb: &Workbook, sheet: &Sheet, row: u32, rich: &HashMap<usize, &str>) -> Option<f32> {
    let mut need = 0f32;
    for (col, cell) in sheet.cells.row(row, 0, MAX_COLS - 1) {
        let st = wb.styles.get(cell.style);
        let face = Face::of(st);
        let line = face.line();
        let at = CellRef::new(row, col);
        let empty = matches!(cell.value, Value::Empty);
        let merged = sheet.merge_at(at).is_some_and(|m| !m.is_single());
        let h = if empty || merged {
            line - 1.
        } else if st.align.rotation != 0 {
            let text = display::cell_text(wb, sheet, at);
            match st.align.rotation {
                255 => line * text.chars().count() as f32,
                turn => {
                    let turn = (turn as f32).to_radians();
                    face.width(&text) * turn.sin().abs() + line * turn.cos().abs() + 2.
                }
            }
        } else {
            if let Value::Text(text) = &cell.value {
                let runs = rich.get(&(text.as_ptr() as usize)).and_then(|raw| gridcraft_xlsx::runs_in(raw)).filter(|r| r.iter().map(|r| r.0).sum::<usize>() == text.len());
                if let Some(runs) = runs {
                    let faces: Vec<_> = runs.iter().map(|(n, f)| (*n, run_face(f.as_ref(), &face))).collect();
                    let lines = broken_in(text, &faces, if st.align.wrap { shown(sheet.col_width(col)) } else { f32::MAX });
                    let tall = lines.iter().map(|l| l.1.max(1.)).sum::<f32>();
                    need = need.max(if lines.len() > 1 { tall } else { tall - 1. });
                    continue;
                }
            }
            let lines = match &cell.value {
                Value::Text(text) if st.align.wrap => face.broken(text, shown(sheet.col_width(col))).len(),
                Value::Text(text) => text.lines().count().max(1),
                _ => 1,
            };
            if lines > 1 { line * lines as f32 } else { line - 1. }
        };
        need = need.max(h);
    }
    let need = need.min(TALLEST) / DOT;
    (need > sheet.default_row_height + 0.5).then_some(need)
}

/// The face a run is measured with, in a cell whose own is `own`: one raised or lowered is smaller (`paint.rs`, `stands`).
pub fn run_face(font: Option<&gridcraft_model::Font>, own: &Face) -> Face {
    let small = |f: &gridcraft_model::Font| if f.vert == gridcraft_model::VertAlign::Baseline { 1. } else { 0.66 };
    font.map_or_else(|| own.clone(), |f| Face::new(&f.name, f.size * small(f), f.bold, f.italic))
}

/// The width a column's words ask for, as a file is given one.
pub fn column(wb: &Workbook, sheet: &Sheet, col: u32) -> Option<f32> {
    let used = sheet.used_range()?;
    let whole = gridcraft_core::RangeRef::new(CellRef::new(used.start.row, col), CellRef::new(used.end.row, col));
    let mut most = 0f32;
    let rich = gridcraft_xlsx::rich(wb);
    for (at, cell) in sheet.cells.iter_range(whole) {
        if matches!(cell.value, Value::Empty) || sheet.merge_at(at).is_some_and(|m| !m.is_single()) {
            continue;
        }
        let st = wb.styles.get(cell.style);
        let face = Face::of(st);
        let text = display::cell_text(wb, sheet, at);
        let runs = match &cell.value {
            Value::Text(words) => rich.get(&(words.as_ptr() as usize)).and_then(|raw| gridcraft_xlsx::runs_in(raw)).filter(|r| **words == *text && r.iter().map(|r| r.0).sum::<usize>() == text.len()),
            _ => None,
        };
        let wide = match runs {
            Some(runs) => {
                let faces: Vec<_> = runs.iter().map(|(n, f)| (*n, run_face(f.as_ref(), &face))).collect();
                broken_in(&text, &faces, f32::MAX).into_iter().map(|l| across(&text, l.0, &faces)).fold(0., f32::max)
            }
            None => text.lines().map(|l| face.width(l)).fold(0., f32::max),
        };
        // Excel leaves a little more beside longer words.
        most = most.max((wide * 1.03 + 12.).round() + st.align.indent as f32 * 6.75 + sheet.filter_button_space(at) * DOT);
    }
    (most > 0.).then(|| kept(most).clamp(8., 1785.))
}

/// The width a figure in a cell asks of its column, as a file is given one, where the figure does not fit: a date or an amount that would be a row of `#`. None for words, which run over or are cut.
pub fn figure(wb: &Workbook, sheet: &Sheet, at: CellRef) -> Option<f32> {
    if !matches!(sheet.value_ref(at), Some(Value::Number(_))) {
        return None;
    }
    let st = wb.styles.get(sheet.style_id(at));
    let face = Face::of(st);
    let text = display::cell_text(wb, sheet, at);
    let had = shown(sheet.col_width(at.col));
    (st.align.rotation == 0 && !st.align.shrink && !face.fits(&text, had)).then(|| kept((face.width(&text) + SIDES + 2.).ceil()))
}

/// The rows whose height is not the person's own, made as tall as their words, among those the engine has just sized, which has no faces to measure with.
pub fn settle(wb: &mut Arc<Workbook>, was: &Workbook) {
    for ix in 0..wb.sheets.len() {
        let before = was.sheets.iter().find(|s| s.name == wb.sheets[ix].name);
        if before.is_some_and(|b| Arc::ptr_eq(b, &wb.sheets[ix]) || b.rows == wb.sheets[ix].rows) {
            continue;
        }
        let sheet = wb.sheets[ix].clone();
        // One the engine finds nothing tall in has lost its height, though a run of its words may ask for it.
        let was = before.iter().flat_map(|b| b.rows.iter()).filter(|(_, i)| i.size.is_some() && !i.custom).map(|(r, _)| r);
        let new = sheet
            .rows
            .keys()
            .chain(was)
            .filter(|r| {
                let of = |s: &Sheet| s.rows.get(r).and_then(|i| i.size);
                sheet.rows.get(r).is_none_or(|i| !i.custom) && before.is_none_or(|b| of(b) != of(&sheet)) && (of(&sheet).is_some() || before.is_some_and(|b| of(b).is_some()))
            })
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        if new.is_empty() {
            continue;
        }
        let rich = gridcraft_xlsx::rich(wb);
        let new = new.into_iter().map(|r| (r, row(wb, &sheet, r, &rich))).collect();
        give(wb, ix, new);
    }
}

/// Heights written down as ones a person did not choose.
pub fn give(wb: &mut Arc<Workbook>, ix: usize, rows: Vec<(u32, Option<f32>)>) {
    if rows.is_empty() {
        return;
    }
    if rows.iter().all(|(r, size)| wb.sheets[ix].rows.get(r).and_then(|i| i.size) == *size) {
        return;
    }
    let sheet = Arc::make_mut(&mut Arc::make_mut(wb).sheets[ix]);
    for (r, size) in rows {
        if size.is_none() && !sheet.rows.contains_key(&r) {
            continue;
        }
        let line = sheet.rows.entry(r).or_default();
        line.size = size;
        if *line == LineInfo::default() {
            sheet.rows.remove(&r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_two_sizes_break_and_stand_by_each() {
        let (small, large) = (Face::new("Calibri", 11., false, false), Face::new("Calibri", 22., false, false));
        let text = "one two three";
        let runs = [(4, small.clone()), (3, large.clone()), (6, small.clone())];
        // In one line it is as tall as the largest; broken, each is as its own words are.
        let whole = broken_in(text, &runs, f32::MAX);
        assert_eq!((whole.len(), whole[0].1), (1, large.line()));
        let wide = small.width("one ") + large.width("two") + SIDES + 1.;
        let parts = broken_in(text, &runs, wide);
        assert_eq!(parts.iter().map(|p| &text[p.0.clone()]).collect::<Vec<_>>(), ["one two ", "three"]);
        assert_eq!((parts[0].1, parts[1].1), (large.line(), small.line()));
        assert!((across(text, 0..text.len(), &runs) - small.width("one ") - large.width("two") - small.width(" three")).abs() < 0.01);
    }

    /// What Excel showed for the same numbers in the same columns, in Calibri 11 (`docs/sheet.md`). Only where that face is.
    #[test]
    fn numbers_narrow_as_excels_do() {
        let face = Face::new("Calibri", 11., false, false);
        if face.face.is_none() {
            return;
        }
        let at = |n: f64, w: f32| face.number(n, w).unwrap_or_else(|| "#".repeat(face.hashes(w)));
        for (n, seen) in [
            (1234567.891, &[(17., "##"), (26., "####"), (33., "1E+06"), (46., "1E+06"), (48., "1234568"), (60., "1234567.9"), (72., "1234567.891")][..]),
            (0.1234567890123, &[(17., "0"), (24., "0.1"), (36., "0.123"), (53., "0.123457"), (72., "0.123456789")]),
            (-1234567.891, &[(17., "##"), (36., "-1E+06"), (50., "-1234568"), (62., "-1234567.9")]),
            (123456789012., &[(33., "1E+11"), (48., "1.2E+11"), (72., "1.23457E+11")]),
            (99999.5, &[(33., "1E+05"), (41., "100000"), (48., "99999.5")]),
        ] {
            for (w, said) in seen {
                assert_eq!(at(n, *w), *said, "{n} at {w}");
            }
        }
        for (text, w) in [("1234.50", 45.), ("25.6%", 34.), ("2024-01-01", 60.)] {
            assert!(face.fits(text, w) && !face.fits(text, w - 2.), "{text}");
        }
    }

    #[test]
    fn lines_break_where_excels_do() {
        let face = Face::new("Calibri", 11., false, false);
        if face.face.is_none() {
            return;
        }
        let lines = |text: &str, w: f32| face.broken(text, w).into_iter().map(|r| text[r].trim_end().to_string()).collect::<Vec<_>>();
        assert_eq!(lines("Wrapped text that goes over several lines in its cell, as Excel breaks it", 94.), ["Wrapped text that", "goes over several", "lines in its cell, as", "Excel breaks it"]);
        assert_eq!(lines("A long word: incomprehensibilities", 77.), ["A long word:", "incomprehensi", "bilities"]);
        assert_eq!(lines("中文自动换行的单元格，看看在哪里断行", 53.), ["中文自动", "换行的单", "元格，看", "看在哪里", "断行"]);
        assert_eq!(lines("one\n\nthree", 77.), ["one", "", "three"]);
        assert_eq!(face.line(), 16.);
        assert_eq!(Face::new("Calibri", 28., false, false).line(), 38.);
        assert_eq!(face.face.as_ref().unwrap().windows_metrics(), (1950., 550.));
    }

    #[test]
    fn a_columns_width_comes_back() {
        for w in [20., 64., 90., 110., 500.] {
            assert!((kept(shown(w)) - w).abs() <= 1., "{w}");
            assert!((of_figures(figures(w)) - w).abs() <= 1., "{w}");
        }
    }
}
