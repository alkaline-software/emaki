//! The grid's drawing: the cells in view, the heads beside them, what is
//! chosen, and a workbook's charts and pictures. The rows and columns that
//! stay in view are drawn apart from those that scroll, each part cut to
//! its own room.

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_model::style::{BorderLine, PatternType, Underline, VAlign, VertAlign};
use gridcraft_model::{Color, HAlign, Theme};
use file_core::table::query::Kind;

use super::borders::{Edges, Grid};
use super::letters::Turned;
use super::panes::Zone;
use super::*;
use crate::look::sheet_ground;
use crate::widgets::mix;

pub(crate) mod on_paper;
mod writing;

/// A cell as it is drawn.
#[derive(Clone)]
pub(in crate::sheet) struct Look {
    text: String,
    ink: Option<Hsla>,
    fill: Option<Hsla>,
    size: f32,
    family: Option<SharedString>,
    bold: bool,
    italic: bool,
    under: bool,
    strike: bool,
    /// 0 at the left, 1 in the middle, 2 at the right.
    side: u8,
    /// 0 at the top, 1 in the middle, 2 at the bottom.
    stand: u8,
    indent: f32,
    /// A report's label that folds, and whether it is folded.
    fold: Option<bool>,
    wrap: bool,
    /// Words that go on over the empty cells beside them, as a
    /// spreadsheet's do; a table's are cut with three dots.
    over: bool,
    /// A number, which shows as `####` where it does not fit.
    figure: bool,
    /// The number itself, where it has no format of its own.
    plain: Option<f64>,
    /// A letter that fills what room is left, and where in the text: an account's `$` at the left of its cell and its figures at the right.
    spread: Option<(char, usize)>,
    bar: Option<(f32, Hsla, bool)>,
    lines: Option<Box<[BorderLine; 4]>>,
    note: bool,
    link: bool,
    /// How far it is turned against the clock, in degrees, or `STACKED`.
    turn: i16,
    /// Over the line (1) or under it (-1), and small.
    over_line: i8,
    double: bool,
    /// Made small enough for its cell.
    shrink: bool,
    /// A box to tick, and whether it is.
    tick: Option<bool>,
    icon: Option<(String, usize)>,
    /// Its words where they have several looks: how long each run is, with its font and its ink.
    runs: Vec<(usize, Option<(gridcraft_model::Font, Option<Hsla>)>)>,
}

impl Look {
    /// The runs of a part of its words, each from where it begins there to where it ends.
    fn runs_in(&self, part: std::ops::Range<usize>) -> Vec<(std::ops::Range<usize>, Option<&(gridcraft_model::Font, Option<Hsla>)>)> {
        let mut at = 0;
        let mut out = Vec::new();
        for (long, font) in &self.runs {
            let (from, to) = (at.max(part.start), (at + long).min(part.end));
            if from < to {
                out.push((from - part.start..to - part.start, font.as_ref()));
            }
            at += long;
        }
        out
    }
}

impl Look {
    /// Whether some of its words are of another size than the others, or over or under their line.
    fn uneven(&self) -> bool {
        self.runs.iter().filter_map(|r| r.1.as_ref()).any(|(f, _)| (f.size - self.size).abs() > 0.01 || f.vert != gridcraft_model::VertAlign::Baseline)
    }

    /// Its words in the lines of a cell so wide, each with how tall it is, by the face each run has.
    fn broken(&self, text: &str, own: &super::fit::Face, wide: f32) -> Vec<(std::ops::Range<usize>, f32)> {
        if self.runs.is_empty() || self.runs.iter().map(|r| r.0).sum::<usize>() != text.len() {
            return own.broken(text, wide).into_iter().map(|p| (p, own.line())).collect();
        }
        let faces: Vec<_> = self.runs.iter().map(|(n, f)| (*n, super::fit::run_face(f.as_ref().map(|f| &f.0), own))).collect();
        super::fit::broken_in(text, &faces, wide).into_iter().map(|(p, tall)| (p, if tall > 0. { tall } else { own.line() })).collect()
    }

    /// How tall a line of its words is, set in letters of `words`.
    fn tall(&self, words: Pixels) -> Pixels {
        words * 1.25 * if self.uneven() { self.largest() / self.size.max(0.1) } else { 1. }
    }

    /// Where words so tall stand under the top of a cell.
    fn top(&self, cell: Pixels, h: Pixels) -> Pixels {
        match self.stand {
            0 => px(1.),
            1 => (cell - px(1.) - h) / 2.,
            _ => cell - px(1.) - h,
        }
    }

    /// Small words stand at the top or the foot of the line they would have had, whose letters are `whole` large.
    fn lift(&self, whole: Pixels, tall: Pixels) -> Pixels {
        match self.over_line {
            0 => px(0.),
            up => (whole * 1.25 - tall) / 2. * -(up as f32) - if self.stand == 2 { (whole * 1.25 - tall) / 2. } else if self.stand == 0 { -(whole * 1.25 - tall) / 2. } else { px(0.) },
        }
    }

    /// The size of its largest words.
    fn largest(&self) -> f32 {
        self.runs.iter().map(|r| r.1.as_ref().map_or(self.size, |(f, _)| f.size)).reduce(f32::max).unwrap_or(self.size)
    }
}

/// How large a run is among letters `size` large in points, how far over its line it stands (`paint/on_paper.rs` has the same).
fn stands(font: Option<&gridcraft_model::Font>, size: f32) -> (f32, f32) {
    use gridcraft_model::VertAlign;
    match font {
        None => (size, 0.),
        Some(f) => match f.vert {
            VertAlign::Baseline => (f.size, 0.),
            VertAlign::Superscript => (f.size * 0.66, f.size * 0.34),
            VertAlign::Subscript => (f.size * 0.66, f.size * -0.12),
        },
    }
}

/// What a cell's words are set with: its face and its ink, and the runs that have their own.
struct Setting<'a> {
    look: &'a Look,
    face: Font,
    ink: Hsla,
    /// The window's own face, for one this machine lacks: what the system would put in its place has no bold.
    lacking: SharedString,
}

impl<'a> Setting<'a> {
    fn of(look: &'a Look, book: bool, theme: &gpui_component::Theme, window: &Window) -> Self {
        let lacking = theme.font_family.clone();
        let mut face = font(look.family.as_ref().and_then(|f| crate::office_faces::family(f, window)).unwrap_or_else(|| lacking.clone()));
        face.fallbacks = if book { crate::office_faces::behind(window) } else { None };
        face.weight = if look.bold { if book { FontWeight::BOLD } else { FontWeight::SEMIBOLD } } else { FontWeight::NORMAL };
        face.style = if look.italic { FontStyle::Italic } else { FontStyle::Normal };
        let ink = if look.link { readable(theme.link, look.fill.unwrap_or(sheet_ground(theme))) } else { look.ink.unwrap_or(theme.foreground) };
        Setting { look, face, ink, lacking }
    }

    fn run(&self, len: usize) -> TextRun {
        let (look, ink) = (self.look, self.ink);
        TextRun {
            len,
            font: self.face.clone(),
            color: ink,
            background_color: None,
            underline: (look.under || look.link).then_some(UnderlineStyle { thickness: px(1.), color: Some(ink), wavy: false }),
            strikethrough: look.strike.then_some(StrikethroughStyle { thickness: px(1.), color: Some(ink) }),
        }
    }

    /// A part of the words, in its runs where they have several looks.
    fn set(&self, part: std::ops::Range<usize>, window: &Window) -> Vec<TextRun> {
        if self.look.runs.is_empty() {
            return vec![self.run(part.len())];
        }
        let of = |(at, font): (std::ops::Range<usize>, Option<&(gridcraft_model::Font, Option<Hsla>)>)| {
            let Some((f, own)) = font else { return self.run(at.len()) };
            let mut face = gpui::font(crate::office_faces::family(&f.name.clone().into(), window).unwrap_or_else(|| self.lacking.clone()));
            face.fallbacks = crate::office_faces::behind(window);
            face.weight = if f.bold { FontWeight::BOLD } else { FontWeight::NORMAL };
            face.style = if f.italic { FontStyle::Italic } else { FontStyle::Normal };
            let ink = own.unwrap_or(self.ink);
            TextRun { len: at.len(), font: face, color: ink, background_color: None, underline: (f.underline != Underline::None).then_some(UnderlineStyle { thickness: px(1.), color: Some(ink), wavy: false }), strikethrough: f.strike.then_some(StrikethroughStyle { thickness: px(1.), color: Some(ink) }) }
        };
        self.look.runs_in(part).into_iter().map(of).collect()
    }

    /// The same set in a line, `words` large where the runs say nothing else.
    fn lay(&self, text: SharedString, part: std::ops::Range<usize>, words: Pixels, window: &mut Window) -> Laid {
        let look = self.look;
        let runs = self.set(part.clone(), window);
        if !look.uneven() {
            return Laid::Even(window.text_system().shape_line(text, words, &runs, None));
        }
        // What the whole was made smaller by to fit its cell, each run is too.
        let by = f32::from(words) / look.size.max(0.1);
        let mut pieces = Vec::new();
        for ((at, font), run) in look.runs_in(part.clone()).into_iter().zip(runs) {
            let Some(some) = text.get(at.clone()) else { continue };
            let (size, lift) = stands(font.map(|f| &f.0), look.size);
            pieces.push((window.text_system().shape_line(some.to_string().into(), px(size * by), &[run], None), px(lift * by), at));
        }
        let own = window.text_system().shape_line("x".into(), words, &[self.run(1)], None);
        // As the largest of them stands, so does the line.
        let most = |of: fn(&ShapedLine) -> Pixels| pieces.iter().filter(|p| p.1 == px(0.)).map(|p| of(&p.0)).fold(px(0.), Pixels::max);
        let (up, down) = (most(|l| l.ascent), most(|l| l.descent));
        let (up, down) = if up > px(0.) { (up, down) } else { (own.ascent, own.descent) };
        Laid::Runs { wide: pieces.iter().map(|p| p.0.width()).fold(px(0.), |a, b| a + b), up, down, pieces }
    }
}

/// A line of words as it is set: in one piece, or, where they are not all one size, a piece for each run.
enum Laid {
    Even(ShapedLine),
    Runs { pieces: Vec<(ShapedLine, Pixels, std::ops::Range<usize>)>, wide: Pixels, up: Pixels, down: Pixels },
}

impl Laid {
    fn width(&self) -> Pixels {
        match self {
            Laid::Even(l) => l.width(),
            Laid::Runs { wide, .. } => *wide,
        }
    }

    /// Where each piece of it is painted, its line's top at `at` and as tall as `tall`: all of them stand on one foot.
    fn each(&self, at: Point<Pixels>, tall: Pixels) -> Vec<(&ShapedLine, Point<Pixels>, std::ops::Range<usize>)> {
        match self {
            Laid::Even(l) => vec![(l, at, 0..usize::MAX)],
            Laid::Runs { pieces, up, down, .. } => {
                let foot = at.y + (tall - *up - *down) / 2. + *up;
                let mut x = at.x;
                pieces
                    .iter()
                    .map(|(l, lift, part)| {
                        let own = point(x, foot - *lift - (tall - l.ascent - l.descent) / 2. - l.ascent);
                        x += l.width();
                        (l, own, part.clone())
                    })
                    .collect()
            }
        }
    }

    fn paint(&self, at: Point<Pixels>, tall: Pixels, window: &mut Window, cx: &mut App) {
        for (l, at, _) in self.each(at, tall) {
            let _ = l.paint(at, tall, TextAlign::Left, None, window, cx);
        }
    }

    /// The second line under words underlined twice.
    fn paint_double(&self, at: Point<Pixels>, tall: Pixels, words: Pixels, ink: Hsla, window: &mut Window) {
        let (up, down) = match self { Laid::Even(l) => (l.ascent, l.descent), Laid::Runs { up, down, .. } => (*up, *down) };
        let y = at.y + (tall - up - down) / 2. + up + words * 0.1 + px(3.);
        window.paint_quad(fill(Bounds::new(point(at.x, y), size(self.width(), px(1.))), ink));
    }
}

/// Letters one under another, as a cell's turn has it.
const STACKED: i16 = 255;

impl Default for Look {
    fn default() -> Self {
        Look {
            text: String::new(),
            ink: None,
            fill: None,
            size: 9.,
            family: None,
            bold: false,
            italic: false,
            under: false,
            strike: false,
            side: 0,
            stand: 1,
            indent: 0.,
            fold: None,
            wrap: false,
            over: false,
            figure: false,
            plain: None,
            spread: None,
            bar: None,
            lines: None,
            note: false,
            link: false,
            turn: 0,
            over_line: 0,
            double: false,
            shrink: false,
            tick: None,
            runs: Vec::new(),
            icon: None,
        }
    }
}

pub(super) fn rgb([r, g, b]: [u8; 3]) -> Hsla {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. }.into()
}

/// How light a color looks, from 0 to 1.
pub(super) fn light(c: Hsla) -> f32 {
    let c = Rgba::from(c);
    0.299 * c.r + 0.587 * c.g + 0.114 * c.b
}

/// A cell's own ink where it can be read on its ground; one that cannot (a
/// workbook's dark blue on the dark appearance) is made lighter or darker
/// until it can.
pub(super) fn readable(ink: Hsla, ground: Hsla) -> Hsla {
    if (light(ink) - light(ground)).abs() >= 0.35 {
        return ink;
    }
    let mut out = ink;
    out.l = if light(ground) < 0.5 { (1. - ink.l).clamp(0.62, 0.95) } else { (1. - ink.l).clamp(0.05, 0.4) };
    out
}

/// How a cell's words are set while they are written: as they are drawn.
pub(super) struct Hand {
    pub font: Font,
    pub words: Pixels,
    pub tall: Pixels,
    /// From the cell's left to its words.
    pub left: Pixels,
    pub ink: Hsla,
    pub ground: Hsla,
    stand: u8,
    /// The side its words are at: 0 the left, 1 neither, 2 the right.
    side: u8,
    look: Look,
}

/// Where what is written in a cell stands, from the cell's left and top.
pub(super) struct Stand {
    pub left: Pixels,
    pub top: Pixels,
    /// How wide it is, and how tall each line of it.
    pub wide: Pixels,
    pub line: Pixels,
    /// It goes on in a new line at the cell's side.
    pub wraps: bool,
}

impl Hand {
    /// Where `words` stand in a cell so large, `k` the zoom: on the pixels they have as they are only read.
    pub fn stand(&self, words: &str, cell: Size<Pixels>, k: f32, window: &mut Window) -> Stand {
        let room = cell.width - self.left;
        let (line, tall, wide) = match self.look.wrap {
            true => {
                let measure = super::fit::Face::new(self.look.family.as_deref().unwrap_or_default(), self.look.size, self.look.bold, self.look.italic);
                let lines = Look { runs: Vec::new(), ..self.look.clone() }.broken(words, &measure, (f32::from(cell.width - px(self.look.indent * k)) / k).round());
                let one = px(measure.line() * k);
                (one, one * lines.len().max(1) as f32, room)
            }
            false => (self.tall, self.tall * words.split('\n').count() as f32, self.width(words, window)),
        };
        let top = match self.stand {
            0 => px(1.),
            1 => (cell.height - px(1.) - tall) / 2.,
            _ => cell.height - px(1.) - tall,
        };
        // Each line has whole points here, and the letters the middle of it.
        let whole = line.round();
        let left = match self.side {
            0 => self.left,
            _ if self.look.wrap || words.contains('\n') => self.left,
            1 => (cell.width - wide) / 2.,
            _ => cell.width - self.left - wide,
        };
        Stand { left, top: top.max(px(0.)) + (line - whole) / 2., wide, line: whole, wraps: self.look.wrap }
    }

    pub fn width(&self, words: &str, window: &mut Window) -> Pixels {
        let of = |line: &str| {
            let run = TextRun { len: line.len(), font: self.font.clone(), color: self.ink, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(line.to_string().into(), self.words, &[run], None).width()
        };
        words.lines().map(of).fold(px(0.), |a, b| a.max(b))
    }
}

impl SheetPane {
    pub(super) fn hand(&self, r: u32, c: u32, geo: &Geo, theme: &gpui_component::Theme, window: &Window) -> Hand {
        let look = self.look(r, c, theme);
        let (book, k) = (self.data.book().is_some(), geo.k as f32);
        let mut face = font(look.family.as_ref().and_then(|f| crate::office_faces::family(f, window)).unwrap_or_else(|| theme.font_family.clone()));
        face.fallbacks = if self.data.book().is_some() { crate::office_faces::behind(window) } else { None };
        face.weight = if look.bold { if book { FontWeight::BOLD } else { FontWeight::SEMIBOLD } } else { FontWeight::NORMAL };
        face.style = if look.italic { FontStyle::Italic } else { FontStyle::Normal };
        let words = px(look.size * k);
        let side = self.side_written(r, c, &look);
        Hand { font: face, words, tall: words * 1.25, left: self.pad(k) + px(look.indent * k), ink: look.ink.unwrap_or(theme.foreground), ground: look.fill.unwrap_or(sheet_ground(theme)), stand: look.stand, side, look }
    }

    /// The side a cell's words are at while they are written: theirs, for one opened with what it shows. A formula, and what is typed over a cell that names no side, begin at the left.
    fn side_written(&self, r: u32, c: u32, look: &Look) -> u8 {
        let named = self.data.book().is_some_and(|b| b.style_of(CellRef::new(r, c)).align.h != HAlign::General);
        let over = self.edit.as_ref().is_none_or(|e| e.over);
        let same = look.text == self.data.holds(r, c);
        if look.turn == 0 && (named && !self.data.holds(r, c).starts_with('=') || same && !over) { look.side } else { 0 }
    }

    /// The room between a cell's side and its words.
    fn pad(&self, k: f32) -> Pixels {
        px(if self.data.text().is_some() { 8. * self.zoom } else { super::fit::SIDES / 2. * k })
    }

    fn look(&self, r: u32, c: u32, theme: &gpui_component::Theme) -> Look {
        Self::look_of(&self.data, r, c, theme)
    }

    /// How a cell looks, on the screen and on paper (`on_paper.rs`).
    fn look_of(data: &Data, r: u32, c: u32, theme: &gpui_component::Theme) -> Look {
        match data {
            Data::Text(d) => {
                let row = d.row(r);
                let mut text = d.table.cell(row, c as usize).into_owned();
                if let Some(at) = text.find(['\n', '\r']) {
                    text.truncate(at);
                    text.push('…');
                }
                let named = r < d.head;
                let kind = d.kinds.get(c as usize).copied().unwrap_or(Kind::Text);
                Look { text, bold: named, side: if kind == Kind::Number { 2 } else { 0 }, ..Default::default() }
            }
            Data::Book(b) => {
                let (wb, s, at) = (b.wb(), b.sheet(), CellRef::new(r, c));
                let st = b.style_of(at);
                let st = &*st;
                let value = s.value_ref(at);
                let cf = b.look_of(at);
                let mut spread = None;
                let (text, special) = match value {
                    None | Some(Value::Empty) => (String::new(), None),
                    Some(Value::Number(n)) if *n == 0. && !s.show_zeros => (String::new(), None),
                    Some(v) => {
                        if s.show_formulas {
                            (gridcraft_engine::display::edit_text(wb, s, at), None)
                        } else {
                            let f = gridcraft_engine::display::format(v, st.num_fmt.as_str(), wb);
                            spread = f.fill.filter(|(_, i)| f.text.is_char_boundary(*i));
                            (if spread.is_some() { f.text } else { gridcraft_engine::display::cell_text(wb, s, at) }, f.color)
                        }
                    }
                };
                let tick = b.box_at(at);
                let text = if tick.is_some() || cf.as_ref().is_some_and(|c| c.hide_value) { String::new() } else { text };
                let color = |c: &Color| c.resolve(&wb.theme).map(rgb);
                let part = cf.as_ref().and_then(|c| c.style.as_ref());
                let solid = |st: &gridcraft_model::Style| match st.fill.pattern {
                    PatternType::None => None,
                    PatternType::Solid => color(&st.fill.fg).or_else(|| color(&st.fill.bg)),
                    _ => color(&st.fill.bg).or_else(|| color(&st.fill.fg)),
                };
                let fill = cf.as_ref().and_then(|c| c.scale_fill.map(rgb)).or_else(|| part.and_then(|p| color(&p.fill.bg).or_else(|| solid(p)))).or_else(|| {
                    // A table's pale bands are the window's own ground tinted
                    // on a dark page; a fill of the cell's own is as it is.
                    let of_table = theme.mode.is_dark() && wb.styles.get(s.style_id(at)).fill.pattern == PatternType::None;
                    solid(st).map(|f| if of_table && light(f) > 0.5 { sheet_ground(theme).blend(hsla(f.h, f.s, 0.5, if f.s < 0.05 { 0.12 } else { 0.22 })) } else { f })
                });
                let own = part.and_then(|p| color(&p.font.color)).or_else(|| special.and_then(format_ink)).or_else(|| plain_ink(&st.font.color, &wb.theme));
                let ground = fill.unwrap_or(sheet_ground(theme));
                let ink = own.map(|i| readable(i, ground)).or_else(|| fill.map(|f| if light(f) > 0.5 { gpui::black() } else { gpui::white() })).or_else(|| (!theme.mode.is_dark()).then(gpui::black));
                let number = matches!(value, Some(Value::Number(_)));
                let side = match st.align.h {
                    HAlign::General => match value {
                        // Words that are turned, and numbers, start at the side they rise from.
                        Some(Value::Number(_) | Value::Text(_)) if st.align.rotation != 0 => match st.align.rotation {
                            STACKED => 1,
                            90 => 2,
                            -90 => 0,
                            turn => if turn > 0 { 0 } else { 2 },
                        },
                        Some(Value::Number(_)) => 2,
                        Some(Value::Bool(_) | Value::Error(_)) => 1,
                        _ => 0,
                    },
                    HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => 1,
                    HAlign::Right => 2,
                    _ => 0,
                };
                let side = if s.show_formulas { 0 } else { side };
                let b4 = &st.borders;
                // Words of several looks, each run readable on the cell's ground.
                let runs = if special.is_none() && !text.is_empty() && !text.contains('\r') {
                    b.runs(at).iter().map(|(n, f)| (*n, f.as_ref().map(|f| (f.clone(), plain_ink(&f.color, &wb.theme).map(|i| readable(i, ground)))))).collect()
                } else {
                    Vec::new()
                };
                let runs: Vec<_> = if runs.iter().map(|r: &(usize, _)| r.0).sum::<usize>() == text.len() { runs } else { Vec::new() };
                let lined = [&b4.top, &b4.right, &b4.bottom, &b4.left].iter().any(|l| !l.is_none());
                let link = s.hyperlinks.contains_key(&at);
                Look {
                    text,
                    ink,
                    fill,
                    size: st.font.size,
                    family: Some(st.font.name.clone().into()),
                    bold: st.font.bold || part.is_some_and(|p| p.font.bold),
                    italic: st.font.italic || part.is_some_and(|p| p.font.italic),
                    under: st.font.underline != Underline::None,
                    strike: st.font.strike,
                    side,
                    stand: match st.align.v {
                        VAlign::Top => 0,
                        VAlign::Center | VAlign::Distributed => 1,
                        _ => 2,
                    },
                    indent: st.align.indent as f32 * 6.75 + if b.fold_at(at).is_some() { FOLD } else { 0. },
                    fold: b.fold_at(at),
                    // A number stands on one line whatever its cell says,
                    // or its last figures would be on one that is not seen.
                    wrap: st.align.wrap && !number,
                    over: !number,
                    figure: number,
                    spread,
                    plain: match value {
                        Some(Value::Number(n)) if gridcraft_engine::display::number_format(st.num_fmt.as_str()).is_general() => Some(*n),
                        _ => None,
                    },
                    bar: cf.as_ref().and_then(|c| c.bar).map(|(w, c, fades)| (w, rgb(c), fades)),
                    lines: lined.then(|| Box::new([b4.top, b4.right, b4.bottom, b4.left])),
                    note: s.comments.contains_key(&at),
                    link,
                    turn: st.align.rotation,
                    over_line: match st.font.vert {
                        VertAlign::Superscript => 1,
                        VertAlign::Subscript => -1,
                        VertAlign::Baseline => 0,
                    },
                    double: matches!(st.font.underline, Underline::Double | Underline::DoubleAccounting),
                    shrink: st.align.shrink && !st.align.wrap,
                    tick,
                    icon: cf.as_ref().and_then(|c| c.icon.clone()),
                    runs,
                }
            }
        }
    }

    /// What a press where the pointer is does; while something is held, what
    /// is being done, wherever it is carried.
    fn cursor(&self, keys: Modifiers) -> Cursor {
        let brush = self.data.book().is_some_and(|b| b.session.format_painter.is_some());
        let cell = if brush { Cursor::PaintCell } else { Cursor::Cell };
        match (self.grab, self.hit) {
            (Some(Grab::Size { col, .. }), _) => if col { Cursor::ColumnWidth } else { Cursor::RowHeight },
            (Some(Grab::Move { .. }), _) => Cursor::Grabbing,
            (Some(Grab::Fill(_)), _) | (None, Hit::Fill) => Cursor::Fill,
            (Some(Grab::Cols), _) => Cursor::Column,
            (Some(Grab::Rows), _) => Cursor::Row,
            (Some(Grab::Cells | Grab::Point(..) | Grab::Refer(..)), _) => cell,
            (Some(Grab::Object { hand: Some(h), .. }), _) | (None, Hit::Hand(h)) => self.hand_cursor(h),
            (Some(Grab::Draw { .. }), _) | (None, Hit::Draw) => Cursor::Draw,
            (Some(Grab::Span { .. } | Grab::Knob { .. }), _) | (None, Hit::Fold(..) | Hit::Outline(_) | Hit::Knob(..)) => Cursor::Press,
            (None, Hit::Gutter) => Cursor::Arrow,
            (None, Hit::End(_)) => Cursor::Text,
            (Some(Grab::Bars { x, y }), _) | (None, Hit::Bars(x, y)) => match (x, y) {
                (true, true) => Cursor::Move,
                (true, false) => Cursor::ColumnWidth,
                _ => Cursor::RowHeight,
            },
            (Some(Grab::Margin(m)), _) | (None, Hit::Margin(m)) => if m.col { Cursor::ColumnWidth } else { Cursor::RowHeight },
            (Some(Grab::Break { it, .. }), _) | (None, Hit::Break(it)) => if it.col { Cursor::ColumnWidth } else { Cursor::RowHeight },
            (None, Hit::Object(o)) if o.what == super::objects::What::Slicer && self.slicers.over => Cursor::Press,
            (Some(Grab::Object { .. }), _) | (None, Hit::Object(_)) => Cursor::Move,
            (None, Hit::ColEdge(_)) => Cursor::ColumnWidth,
            (None, Hit::RowEdge(_)) => Cursor::RowHeight,
            // One chosen is taken hold of by a press, to stand elsewhere.
            (None, Hit::Col(c)) => if self.held_whole(true, c) && self.can_move(true) { Cursor::Grab } else { Cursor::Column },
            (None, Hit::Row(r)) => if self.held_whole(false, r) && self.can_move(false) { Cursor::Grab } else { Cursor::Row },
            (None, Hit::Filter(..) | Hit::Tick(..) | Hit::List) => Cursor::Press,
            (None, Hit::Cell(r, c)) if (self.link_over && !brush && !keys.modified()) || (crate::scroll::command(&keys) && self.link_at((r, c)).is_some()) => Cursor::Press,
            (Some(Grab::Carry { .. }), _) => if self.copying { Cursor::Copy } else { Cursor::Grabbing },
            (None, Hit::Edge(..)) => Cursor::Grab,
            (None, Hit::Cell(..) | Hit::Corner) => cell,
            (None, Hit::None) => Cursor::Arrow,
        }
    }

    pub(super) fn drawing(&self, geo: Rc<Geo>, band: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity();
        let (frame, own) = (self.frame.clone(), me.downgrade());
        canvas(
            move |bounds, window, cx| {
                // The room it has is known as it is laid out: a window made
                // larger is drawn again to fill it.
                if frame.replace(bounds).size != bounds.size {
                    let own = own.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = own.update(cx, |_, cx| cx.notify());
                    });
                }
                let _ = cx;
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window, cx| {
                let theme = cx.theme().clone();
                let style = me.read(cx).cursor(window.modifiers()).style();
                window.set_cursor_style(style, &hitbox);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    me.update(cx, |s, cx| s.paint(bounds, &geo, band, &theme, window, cx));
                });
                // What is dragged is followed wherever the pointer goes: over the foot, the tools and off the window.
                let own = me.downgrade();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && !hitbox.is_hovered(window) {
                        let _ = own.update(cx, |s, cx| if s.grab.is_some() { s.drag(e, window, cx) });
                    }
                });
            },
        )
        .size_full()
        .into_any_element()
    }

    /// The rows and the columns that show, but those that stay at the top and
    /// the left.
    pub(super) fn in_view(&self, geo: &Geo) -> [Vec<std::ops::Range<u32>>; 2] {
        [false, true].map(|col| {
            let mut all: Vec<_> = self.zones(geo, col, 0.).into_iter().map(|z| z.lines).collect();
            all.sort_by_key(|r| r.start);
            // Two panes may show the same lines.
            let mut out: Vec<std::ops::Range<u32>> = Vec::new();
            for r in all {
                match out.last_mut() {
                    Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                    _ => out.push(r),
                }
            }
            out
        })
    }

    /// The wavy lines under what is marked in a cell, for a line of its words
    /// set at `at`: `part` is what of the cell's words the line has.
    #[allow(clippy::too_many_arguments)]
    fn paint_wrong(&self, cell: (u32, u32), wrong: &[file_core::check::Issue], part: std::ops::Range<usize>, line: &Laid, at: Point<Pixels>, tall: Pixels, foot: Pixels, window: &mut Window, cx: &App) {
        for (line, at, own) in line.each(at, tall) {
            let part = part.start + own.start..part.end.min(part.start.saturating_add(own.end));
            self.paint_wrong_in(cell, wrong, part, line, at, tall, foot, window, cx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_wrong_in(&self, cell: (u32, u32), wrong: &[file_core::check::Issue], part: std::ops::Range<usize>, line: &ShapedLine, at: Point<Pixels>, tall: Pixels, foot: Pixels, window: &mut Window, cx: &App) {
        for i in wrong {
            let (from, to) = (i.range.start.max(part.start), i.range.end.min(part.end));
            if from >= to {
                continue;
            }
            let (a, b) = (line.x_for_index(from - part.start), line.x_for_index(to - part.start));
            // In a row as short as its words it stays off the ring round the
            // cell chosen.
            let foot = (at.y + (tall - line.ascent - line.descent) / 2. + line.ascent + line.descent * 0.618).min(foot - px(5.));
            crate::proof::line(point(at.x + a, foot), b - a, crate::proof::ink(i.kind, cx), window);
            self.under.borrow_mut().push((cell, Bounds::new(point(at.x + a, at.y), size(b - a, tall)), i.range.clone()));
        }
    }

    fn paint(&self, b: Bounds<Pixels>, geo: &Geo, band: (f32, f32), theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let held = geo.held_px();
        let (x0, y0) = (b.left() + px(geo.num_w), b.top() + px(geo.head_h));
        let (cols, rows) = (self.zones(geo, true, band.0 as f64), self.zones(geo, false, band.1 as f64));
        self.under.borrow_mut().clear();
        // A chart that was not in the last frame is let go of.
        self.charted.borrow_mut().retain(|_, c| c.go_on());
        self.slicers_begin();
        self.controls_begin();
        let (hx, hy) = (px(held.0 as f32), px(held.1 as f32));
        self.paint_leaves(b, geo, band, theme, window, cx);
        for (row, col) in rows.iter().flat_map(|r| cols.iter().map(move |c| (r, c))) {
            if row.lines.is_empty() || col.lines.is_empty() || col.clip.1 <= col.clip.0 || row.clip.1 <= row.clip.0 {
                continue;
            }
            let clip = Bounds::from_corners(point(x0 + px(col.clip.0 as f32), y0 + px(row.clip.0 as f32)), point(x0 + px(col.clip.1 as f32), y0 + px(row.clip.1 as f32)));
            let o = point(x0 - px(col.off as f32), y0 - px(row.off as f32));
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                self.paint_part(row.lines.clone(), col.lines.clone(), o, clip, geo, row.still, theme, window, cx);
                self.paint_objects(o, geo, theme, window, cx);

                self.paint_breaks(o, clip, geo, theme, window, cx);
                self.paint_arrows(o, clip, geo, window);
            });
        }
        self.paint_unprinted(b, geo, band, theme, window);
        // The line under the rows that stay, and after the columns.
        let edge = theme.foreground.opacity(0.18);
        if geo.held.0 > 0 {
            window.paint_quad(fill(Bounds::new(point(b.left(), y0 + hy - px(1.) + px(band.1)), size(b.size.width, px(1.))), if self.data.text().is_some() { theme.border } else { edge }));
        }
        if geo.held.1 > 0 {
            window.paint_quad(fill(Bounds::new(point(x0 + hx - px(1.) + px(band.0), b.top()), size(px(1.), b.size.height)), edge));
        }
        self.paint_heads(b, geo, &rows, &cols, theme, window, cx);
        self.paint_rulers(b, geo, band, theme, window, cx);
        self.paint_bars(b, geo, theme, window);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_part(&self, rows: std::ops::Range<u32>, cols: std::ops::Range<u32>, o: Point<Pixels>, clip: Bounds<Pixels>, geo: &Geo, held: bool, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let book = self.data.book();
        let dark = theme.mode.is_dark();
        let x = |c: u32| o.x + px(geo.x(c) as f32);
        let y = |r: u32| o.y + px(geo.y(r) as f32);
        let gridlines = book.is_none_or(|b| b.sheet().show_gridlines);
        let line = match book {
            Some(_) if dark => theme.foreground.opacity(0.1),
            // Excel's own gray.
            Some(_) => rgb([0xD4, 0xD4, 0xD4]),
            None => theme.border,
        };
        let seen = RangeRef::new(CellRef::new(rows.start, cols.start), CellRef::new(rows.end - 1, cols.end - 1));
        let merges: Vec<RangeRef> = book.map(|b| b.sheet().merges.iter().filter(|m| m.intersects(&seen)).copied().collect()).unwrap_or_default();
        let merged = |r: u32, c: u32| merges.iter().find(|m| m.contains(CellRef::new(r, c))).copied();
        if held && book.is_none() {
            window.paint_quad(fill(clip, theme.sidebar));
        } else if held {
            window.paint_quad(fill(clip, sheet_ground(theme)));
        }
        self.paint_ground(o, clip, geo.k as f32, window, cx);
        // The lines between the cells, under everything.
        let (right, bottom) = (x(cols.end).min(clip.right()), y(rows.end).min(clip.bottom()));
        if gridlines {
            for c in cols.clone() {
                window.paint_quad(fill(Bounds::from_corners(point(x(c + 1) - px(1.), clip.top().max(y(rows.start))), point(x(c + 1), bottom)), line));
            }
            for r in rows.clone() {
                window.paint_quad(fill(Bounds::from_corners(point(clip.left().max(x(cols.start)), y(r + 1) - px(1.)), point(right, y(r + 1))), line));
            }
        }
        let mut looks: Vec<(u32, u32, Bounds<Pixels>, Look)> = Vec::new();
        for r in rows.clone() {
            if geo.y(r + 1) <= geo.y(r) {
                continue;
            }
            for c in cols.clone() {
                if geo.x(c + 1) <= geo.x(c) {
                    continue;
                }
                let m = merged(r, c);
                if let Some(m) = m {
                    // Drawn once, by the first of its cells in view.
                    if (r, c) != (m.start.row.max(rows.start), m.start.col.max(cols.start)) {
                        continue;
                    }
                    let place = Bounds::from_corners(point(x(m.start.col), y(m.start.row)), point(x(m.end.col + 1), y(m.end.row + 1)));
                    looks.push((m.start.row, m.start.col, place, self.look(m.start.row, m.start.col, theme)));
                    continue;
                }
                looks.push((r, c, Bounds::from_corners(point(x(c), y(r)), point(x(c + 1), y(r + 1))), self.look(r, c, theme)));
            }
        }
        // Words that begin left of the view and reach into it.
        if book.is_some() && cols.start > 0 {
            for r in rows.clone() {
                if self.data.is_filled(r, cols.start) {
                    continue;
                }
                if let Some(c) = (cols.start.saturating_sub(12)..cols.start).rev().find(|c| self.data.is_filled(r, *c)) {
                    if merged(r, c).is_none() && geo.x(c + 1) > geo.x(c) {
                        let look = self.look(r, c, theme);
                        if look.over && !look.wrap {
                            looks.push((r, c, Bounds::from_corners(point(x(c), y(r)), point(x(c + 1), y(r + 1))), Look { fill: None, lines: None, ..look }));
                        }
                    }
                }
            }
        }
        // Cells at a slant that stand beside the view and lean into it.
        if let Some(b) = book {
            let s = b.sheet();
            let leans = |r: u32, c: u32| slant::slants(b.wb().styles.get(s.style_id(CellRef::new(r, c))).align.rotation);
            let beside = |c: &u32| *c < gridcraft_core::MAX_COLS && geo.x(c + 1) > geo.x(*c);
            for r in rows.clone().filter(|r| geo.y(r + 1) > geo.y(*r)) {
                for c in (cols.start.saturating_sub(12)..cols.start).chain(cols.end..cols.end + 12).filter(beside).filter(|c| leans(r, *c)) {
                    if merged(r, c).is_none() && !looks.iter().any(|l| (l.0, l.1) == (r, c)) {
                        looks.push((r, c, Bounds::from_corners(point(x(c), y(r)), point(x(c + 1), y(r + 1))), self.look(r, c, theme)));
                    }
                }
            }
            looks.sort_by_key(|l| (l.0, l.1));
        }
        // The borders. A cell with one about it leans as its words do (`slant.rs`).
        let mut edges = Edges::default();
        let mut lean: HashMap<(u32, u32), i16> = HashMap::new();
        let last = |r: u32, c: u32| merged(r, c).map_or((r, c), |m| (m.end.row, m.end.col));
        for (r, c, _, look) in &looks {
            if look.fill.is_some_and(|f| light(f) > 0.5) {
                edges.lit(*r, *c);
            }
            if let Some(lines) = &look.lines {
                edges.cell((*r, *c), last(*r, *c), lines);
            }
        }
        for (r, c, _, look) in looks.iter().filter(|l| slant::slants(l.3.turn)) {
            if edges.about((*r, *c), last(*r, *c)) {
                lean.insert((*r, *c), look.turn);
            }
        }
        // Words that run on over the cells beside theirs: no line is drawn
        // across them.
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        if let Some(b) = book {
            for (r, c, place, look) in &looks {
                if look.over && !look.text.is_empty() && !look.wrap && look.turn == 0 && !look.text.contains('\n') && b.sheet().merge_at(CellRef::new(*r, *c)).is_none() {
                    let (a, z) = self.runs_over(*r, *c, place, look, geo, &theme.font_family, window);
                    if a < z {
                        runs.push((*r, a, z));
                    }
                }
            }
        }
        if gridlines {
            for (r, a, z) in &runs {
                for c in *a..*z {
                    window.paint_quad(fill(Bounds::from_corners(point(x(c + 1) - px(1.), y(*r)), point(x(c + 1), y(r + 1) - px(1.))), sheet_ground(theme)));
                }
            }
        }
        for (r, c, place, look) in &looks {
            let inner = Bounds::from_corners(place.origin, point(place.right() - px(1.), place.bottom() - px(1.)));
            if lean.contains_key(&(*r, *c)) {
                if gridlines {
                    // No line of the grid's at its sides.
                    window.paint_quad(fill(Bounds::from_corners(point(place.left() - px(1.), place.top()), point(place.right(), place.bottom() - px(1.))), sheet_ground(theme)));
                }
            } else if let Some(f) = look.fill {
                window.paint_quad(fill(Bounds::from_corners(point(place.left() - px(1.), place.top() - px(1.)), place.bottom_right()), f));
            } else if place.size.height > y(*r + 1) - y(*r) || merged(*r, 0).is_some() || book.is_some_and(|_| place.size.width > px(0.) && !merges.is_empty() && merged_box(place, &merges, &x, &y)) {
                // Merged cells have no lines across them.
                window.paint_quad(fill(inner, sheet_ground(theme)));
            }
            if let Some((w, color, fades)) = look.bar {
                let mut bar = inner.dilate(px(-2.));
                bar.size.width = bar.size.width * w.clamp(0., 1.);
                window.paint_quad(fill(bar, bar_ground(color, fades)).corner_radii(px(2.)));
            }
        }
        // How a cell with a fill stands: 0 for an upright one.
        let stood: HashMap<(u32, u32), i16> = looks.iter().filter(|l| l.3.fill.is_some()).map(|l| ((l.0, l.1), lean.get(&(l.0, l.1)).copied().unwrap_or(0))).collect();
        for (r, c, place, look) in &looks {
            let (Some(turn), Some(ground)) = (lean.get(&(*r, *c)), look.fill) else { continue };
            let one = point(px(1.), px(1.));
            let (before, after) = (c.checked_sub(1).and_then(|c| stood.get(&(*r, c))).copied(), stood.get(&(*r, last(*r, *c).1 + 1)).copied());
            leaning(&slant::filled(flat(Bounds::from_corners(place.origin - one, place.bottom_right() - one)), *turn, before, after), ground, window);
        }
        // What is chosen is washed under the words.
        let wash = theme.primary.opacity(if dark { 0.16 } else { 0.09 });
        let n = geo.n;
        let many = !self.single();
        let boxed = |g: Rg| {
            let g = g.within(n)?;
            (g.r0 < rows.end && g.r1 >= rows.start && g.c0 < cols.end && g.c1 >= cols.start).then(|| Bounds::from_corners(point(x(g.c0.max(cols.start.saturating_sub(1))), y(g.r0.max(rows.start.saturating_sub(1)))), point(x((g.c1 + 1).min(cols.end + 1)), y((g.r1 + 1).min(rows.end + 1)))))
        };
        let chosen = self.object.is_none();
        if many && chosen {
            for g in &self.sel.ranges {
                if let Some(p) = boxed(*g) {
                    window.paint_quad(fill(p, wash));
                }
            }
        }
        for (r, c) in self.found_in(&rows, &cols) {
            let p = Bounds::from_corners(point(x(c), y(r)), point(x(c + 1) - px(1.), y(r + 1) - px(1.)));
            let ground = gpui::rgba(if self.sel.active == (r, c) { crate::sight::HERE } else { crate::sight::FOUND });
            window.paint_quad(fill(p, Hsla::from(ground).opacity(if dark { 0.7 } else { 1. })));
        }
        let writing = self.edit.as_ref().filter(|e| e.place == Place::Cell && !self.away()).map(|e| e.at);
        let mirrored = self.edit.as_ref().filter(|e| e.place == Place::Bar && !self.away()).map(|e| (e.at, self.written(cx)));
        for (r, c, place, look) in &looks {
            if writing == Some((*r, *c)) {
                continue;
            }
            match &mirrored {
                Some((at, words)) if *at == (*r, *c) => self.paint_words(*r, *c, *place, &self.look_written(theme, cx).map_or_else(|| { let look = self.look(*r, *c, theme); Look { text: words.clone(), side: self.side_written(*r, *c, &look), figure: false, runs: Vec::new(), ..look } }, |w| w.0), geo, lean.contains_key(&(*r, *c)), theme, window, cx),
                _ if !look.text.is_empty() => {
                    let mut place = *place;
                    if look.icon.is_some() {
                        let room = px((look.size * 1.25 + 4.) * geo.k as f32).min(place.size.width);
                        (place.origin.x, place.size.width) = (place.origin.x + room, place.size.width - room);
                    }
                    self.paint_words(*r, *c, place, look, geo, lean.contains_key(&(*r, *c)), theme, window, cx)
                }
                _ => {}
            }
            if let Some((set, at)) = &look.icon {
                let s = px(look.size * 1.15 * geo.k as f32);
                let top = match look.stand { 0 => place.top() + px(2.), 1 => place.center().y - s / 2., _ => place.bottom() - px(3.) - s };
                paint_icon(set, *at, Bounds::new(point(place.left() + px(3. * geo.k as f32), top), size(s, s)), theme, window);
            }
            if let Some(on) = look.tick {
                self.paint_tick(on, tick_box(*place, geo.k as f32), look.ink, theme, window);
            }
            if let Some(folded) = look.fold {
                let b = fold_box(*place, look.indent - FOLD, geo.k as f32);
                let ink = look.ink.unwrap_or(theme.foreground).opacity(0.65);
                window.paint_quad(outline(b, ink, gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(px(2.)));
                let c = b.center();
                let half = b.size.width * 0.25;
                window.paint_quad(fill(Bounds::from_corners(point(c.x - half, c.y - px(0.5)), point(c.x + half, c.y + px(0.5))), ink));
                if folded {
                    window.paint_quad(fill(Bounds::from_corners(point(c.x - px(0.5), c.y - half), point(c.x + px(0.5), c.y + half)), ink));
                }
            }
            if look.note {
                let t = point(place.right() - px(1.), place.top());
                let mut path = gpui::PathBuilder::fill();
                path.move_to(point(t.x - px(6.), t.y));
                path.line_to(t);
                path.line_to(point(t.x, t.y + px(6.)));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, theme.danger);
                }
            }
        }
        if let Some(b) = book {
            for (r, a, z) in &runs {
                for c in *a..*z {
                    edges.clear(*r, c + 1);
                }
            }
            if !edges.is_empty() {
                let ink = |c: &Color, lit: bool| {
                    let own = plain_ink(c, &b.wb().theme);
                    if dark && !lit { own.map_or(theme.foreground, |c| readable(c, sheet_ground(theme))) } else { own.unwrap_or(gpui::black()) }
                };
                let (x, y) = (|c: u32| f32::from(x(c)), |r: u32| f32::from(y(r)));
                for (r, c, place, look) in &looks {
                    let Some(turn) = lean.get(&(*r, *c)) else { continue };
                    let end = last(*r, *c);
                    let next = lean.contains_key(&(*r, end.1 + 1));
                    let lit = look.fill.is_some_and(|f| light(f) > 0.5);
                    for (line, parts) in slant::lines(&mut edges, (*r, *c), end, flat(*place), *turn, next, self.zoom) {
                        for (from, to, wide) in parts {
                            let mut path = PathBuilder::stroke(px(wide));
                            path.move_to(point(px(from.0), px(from.1)));
                            path.line_to(point(px(to.0), px(to.1)));
                            if let Ok(path) = path.build() {
                                window.paint_path(path, ink(&line.color, lit));
                            }
                        }
                    }
                }
                let view = [clip.left().into(), clip.top().into(), clip.size.width.into(), clip.size.height.into()];
                for (color, lit, [left, top, wide, tall]) in edges.bars(&Grid { x: &x, y: &y, zoom: self.zoom, view }) {
                    window.paint_quad(fill(Bounds::new(point(px(left), px(top)), size(px(wide), px(tall))), ink(&color, lit)));
                }
            }
        }
        if let Some(b) = book {
            for spark in b.sheet().sparklines.iter().filter(|s| rows.contains(&s.cell.row) && cols.contains(&s.cell.col)) {
                let (r, c) = (spark.cell.row, spark.cell.col);
                let k = geo.k as f32;
                let p = Bounds::from_corners(point(x(c), y(r)), point(x(c + 1), y(r + 1))).dilate(px(-2. * k));
                let ink = spark.color.resolve(&b.wb().theme).unwrap_or([0x2B, 0x7C, 0xD3]);
                let prims = gridcraft_chart::render_sparkline(spark.kind, &b.spark(spark), [ink[0], ink[1], ink[2], 255], spark.markers, f32::from(p.size.width) / k, f32::from(p.size.height) / k);
                self.paint_prims(&prims, p, k, &theme.font_family, theme, window, cx);
            }
        }
        // The buttons that drop a column's filter.
        for r in rows.clone().filter(|r| held || book.is_some() || *r < geo.held.0) {
            for c in cols.clone() {
                if !self.drops(r, c) {
                    continue;
                }
                let on = self.filtered(c, r);
                let here = matches!(self.hit, Hit::Cell(hr, hc) | Hit::Edge(hr, hc) | Hit::Filter(hr, hc) if (hr, hc) == (r, c)) || matches!(self.hit, Hit::Col(hc) if hc == c) || self.pop.as_ref().is_some_and(|p| p.col == c);
                if !on && !here && book.is_none() {
                    continue;
                }
                let over = matches!(self.hit, Hit::Filter(hr, hc) if (hr, hc) == (r, c));
                // As large as the row it is in lets it be.
                let k = self.zoom.min(1.);
                let s = px(16. * k);
                let p = Bounds::new(point(x(c + 1) - s - px(3. * k), y(r) + (y(r + 1) - y(r) - s) / 2.), size(s, s));
                window.paint_quad(fill(p, if on { theme.primary } else { theme.background }).corner_radii(px(4. * k)));
                if over && !on {
                    window.paint_quad(fill(p, theme.foreground.opacity(0.08)).corner_radii(px(4. * k)));
                }
                let ink = if on { theme.primary_foreground } else { theme.muted_foreground };
                paint_drop(p.center(), 13. * k, ink, window, cx);
            }
        }
        // Where a printed page ends by hand, and what of the sheet is printed.
        if let Some(print) = book.filter(|_| !self.paging()).map(|b| &b.sheet().print) {
            let ink = theme.muted_foreground.opacity(0.8);
            let mut line = |at: Bounds<Pixels>| dashes(at, px(5.), px(3.), ink, window);
            for r in print.row_breaks.iter().filter(|r| rows.contains(r) && **r > 0) {
                line(Bounds::from_corners(point(clip.left().max(x(cols.start)), y(*r) - px(1.)), point(right, y(*r))));
            }
            for c in print.col_breaks.iter().filter(|c| cols.contains(c) && **c > 0) {
                line(Bounds::from_corners(point(x(*c) - px(1.), clip.top().max(y(rows.start))), point(x(*c), bottom)));
            }
            if let Some(p) = print.print_area.and_then(|a| boxed(Rg { r0: a.start.row, c0: a.start.col, r1: a.end.row, c1: a.end.col })) {
                dashed(p, ink, window);
            }
        }
        if let Some(Grab::Carry { to: Some(to), .. }) = self.grab {
            if let Some(p) = boxed(to) {
                window.paint_quad(fill(p, wash));
                window.paint_quad(outline(p, theme.primary, gpui::BorderStyle::Solid).border_widths(px(2.)));
            }
        }
        // What is being filled, and what was copied.
        if let Some(Grab::Fill(Some(to))) = self.grab {
            if let Some(p) = boxed(to) {
                dashed(p, theme.primary, window);
            }
        }
        if let Some((g, ix)) = self.copied {
            if ix == self.data.key().2 {
                if let Some(p) = boxed(g) {
                    dashed(p, theme.primary, window);
                }
            }
        }
        // The cells the formula being written names, each in its own color.
        if self.edit.is_some() && book.is_some() {
            let words = self.written(cx);
            let here = book.map(|b| b.sheet().name.to_lowercase());
            // One with no sheet named is on the formula's own.
            let away = self.away();
            let inks = [theme.blue, theme.red, theme.magenta, theme.green, theme.cyan];
            let pointed = self.edit.as_ref().and_then(|e| e.pointed.as_ref()).map(|p| p.0.end);
            for (i, (span, _, g)) in super::names::named(&words).into_iter().enumerate().filter(|(_, n)| n.1.as_ref().map_or(!away, |s| Some(s.to_lowercase()) == here)) {
                let Some(p) = boxed(g) else { continue };
                let ink = inks[i % inks.len()];
                window.paint_quad(fill(p, ink.opacity(0.07)));
                if pointed == Some(span.end) {
                    dashed(p, ink, window);
                } else {
                    let p = Bounds::from_corners(point(p.left() - px(1.), p.top() - px(1.)), p.bottom_right());
                    window.paint_quad(outline(p, ink, gpui::BorderStyle::Solid).border_widths(px(1.5)));
                }
            }
        }
        // The frame around the last block, and the cell that is written in.
        if self.edit.is_none() && chosen {
            for (i, g) in self.sel.ranges.iter().enumerate() {
                if let Some(p) = boxed(*g) {
                    let last = i + 1 == self.sel.ranges.len();
                    let p = Bounds::from_corners(point(p.left() - px(1.), p.top() - px(1.)), p.bottom_right());
                    // Only its edge would show, at the end of the pane before.
                    let seen = p.intersect(&clip).size;
                    if seen.width <= px(1.) || seen.height <= px(1.) {
                        continue;
                    }
                    let w = if last { px(2.) } else { px(1.) };
                    // On a dark ground the frame is told by the pale line within it.
                    if !dark && looks.iter().any(|(r, c, _, look)| g.has(*r, *c) && look.fill.is_some_and(|f| light(f) < 0.55)) {
                        window.paint_quad(outline(p.dilate(-w), sheet_ground(theme), gpui::BorderStyle::Solid));
                    }
                    window.paint_quad(outline(p, theme.primary, gpui::BorderStyle::Solid).border_widths(w).corner_radii(px(2.)));
                }
            }
            let a = self.sel.active;
            if many && rows.contains(&a.0) && cols.contains(&a.1) {
                let p = Bounds::from_corners(point(x(a.1), y(a.0)), point(x(a.1 + 1) - px(1.), y(a.0 + 1) - px(1.)));
                window.paint_quad(outline(p, theme.primary.opacity(0.6), gpui::BorderStyle::Solid));
            }
        }
        // These are told by where the pane in hand has them, and stand here as this one has its cells.
        let base = self.frame.get().origin + point(px(geo.num_w), px(geo.head_h));
        let moved = |r: u32, c: u32| point(o.x - base.x + px(self.off_of(geo, true, c) as f32), o.y - base.y + px(self.off_of(geo, false, r) as f32)) + self.frame.get().origin;
        if let Some((h, end)) = self.handle_box(geo).zip(self.sel.last().within(geo.n)).filter(|(_, g)| rows.contains(&g.r1) && cols.contains(&g.c1)) {
            let h = Bounds::new(h.origin + moved(end.r1, end.c1), h.size);
            window.paint_quad(fill(h.dilate(px(1.)), sheet_ground(theme)).corner_radii(px(3.)));
            window.paint_quad(fill(h, theme.primary).corner_radii(px(2.)));
        }
        if let Some(p) = self.list_box(geo) {
            let p = Bounds::new(p.origin + moved(self.sel.active.0, self.sel.active.1), p.size);
            window.paint_quad(fill(p, mix(theme.background, theme.muted, if self.hit == Hit::List { 1. } else { 0. })).corner_radii(px(4.)).border_widths(px(1.)).border_color(theme.border));
            paint_drop(p.center(), 13., theme.muted_foreground, window, cx);
        }
        // Where the columns or rows being carried would come to stand.
        if let Some(Grab::Move { col, to: Some(to), .. }) = self.grab {
            let p = if col { Bounds::new(point(x(to) - px(1.5), clip.top()), size(px(3.), clip.size.height)) } else { Bounds::new(point(clip.left(), y(to) - px(1.5)), size(clip.size.width, px(3.))) };
            window.paint_quad(fill(p, theme.primary).corner_radii(px(1.5)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_words(&self, r: u32, c: u32, place: Bounds<Pixels>, look: &Look, geo: &Geo, leans: bool, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let k = geo.k as f32;
        let whole = px(look.size * k);
        let words = if look.over_line == 0 { whole } else { whole * 0.66 };
        let book_bold = self.data.book().is_some();
        // No more of a long text is set than could ever show.
        let cut = |text: &str, n: usize| -> String { text.char_indices().nth(n).map_or_else(|| text.to_string(), |(i, _)| text[..i].to_string()) };
        let pad = self.pad(k);
        let setting = Setting::of(look, book_bold, theme, window);
        let Setting { face, ink, .. } = &setting;
        let ink = *ink;
        let run = |len: usize| setting.run(len);
        let lay = |text: SharedString, part: std::ops::Range<usize>, words: Pixels, window: &mut Window| setting.lay(text, part, words, window);
        // The words' own box, for a press on a link: the cell until it is known.
        let link_at = |b: Bounds<Pixels>| if look.link { self.link_words.borrow_mut().insert((r, c), b.intersect(&place)); };
        link_at(place);
        if look.turn != 0 {
            return self.paint_turned(place, look, whole, leans, &face.family, face, ink, window, cx);
        }
        // What fits, and where a line ends, is by the book's own face.
        let measure = book_bold.then(|| super::fit::Face::new(look.family.as_deref().unwrap_or_default(), look.size, look.bold, look.italic));
        let tall = look.tall(words);
        let indent = px(look.indent * k);
        let room = place.size.width - pad * 2. - indent;
        let book = self.data.book().is_some();
        let top = |h: Pixels| place.top() + look.top(place.size.height, h);
        let lift = look.lift(whole, tall);
        // Only where the letters drawn are the cell's own.
        let wrong = if look.figure || look.text.contains('\r') { Vec::new() } else { self.wrong(r, c, &look.text) };
        if look.wrap || (book && look.text.contains('\n') && !look.figure) {
            let text = SharedString::from(cut(&look.text, 4000).replace('\r', ""));
            if let Some(measure) = &measure {
                let wide = if look.wrap { (f32::from(place.size.width - indent) / k).round() } else { f32::MAX };
                let parts = look.broken(&text, measure, wide);
                let mut y = top(px(parts.iter().map(|p| p.1).sum::<f32>() * k)).max(place.top());
                window.with_content_mask(Some(ContentMask { bounds: place }), |window| {
                    for (part, line) in parts {
                        let line = px(line * k);
                        if y > place.bottom() {
                            break;
                        }
                        let from = part.start;
                        let part: SharedString = text[part].trim_end().to_string().into();
                        let n = part.len();
                        let set = lay(part, from..from + n, words, window);
                        let x = match look.side {
                            0 => place.left() + pad + indent,
                            1 => place.left() + (place.size.width - set.width()) / 2.,
                            _ => place.right() - pad - indent - set.width(),
                        };
                        set.paint(point(x, y), line, window, cx);
                        self.paint_wrong((r, c), &wrong, from..from + n, &set, point(x, y), line, place.bottom(), window, cx);
                        y += line;
                    }
                });
                return;
            }
            let n = text.len();
            let Ok(lines) = window.text_system().shape_text(text, words, &[run(n)], look.wrap.then_some(room.max(px(8.))), None) else { return };
            let h: Pixels = lines.iter().map(|l| l.size(tall).height).fold(px(0.), |a, b| a + b);
            let mut at = point(place.left() + pad + indent, top(h).max(place.top()));
            let align = [TextAlign::Left, TextAlign::Center, TextAlign::Right][look.side as usize];
            let clip = ContentMask { bounds: place };
            window.with_content_mask(Some(clip), |window| {
                for l in lines {
                    let h = l.size(tall).height;
                    let _ = l.paint(at, tall, align, Some(Bounds::new(at, size(room, h))), window, cx);
                    at.y += h;
                }
            });
            return;
        }
        let text: SharedString = cut(&look.text.replace(['\n', '\r'], " "), ((f32::from(if look.over { room.max(px(3000.)) } else { room }) / f32::from(words).max(1.)) * 4.) as usize + 8).into();
        let n = text.len();
        let mut line = lay(text.clone(), 0..n, words, window);
        // How much of the cell's words the line has.
        let mut has = n;
        let mut clip = place;
        clip.size.width -= px(1.);
        let mut words = words;
        if look.shrink && line.width() > room && room > px(0.) {
            words = (words * (room / line.width()) * 0.99).max(px(1.));
            line = lay(text.clone(), 0..n, words, window);
        }
        // The line at its side is part of it.
        let wide = (f32::from(place.size.width - indent) / k).round();
        let over = match &measure {
            Some(m) if look.figure => !m.fits(&text, wide),
            _ => line.width() > room,
        };
        if over {
            if look.figure {
                // A number is never shown in part: one with no format of its own is rounded to what fits.
                let less = look.plain.and_then(|n| measure.as_ref()?.number(n, wide));
                let hashes = measure.as_ref().map_or((f32::from(room) / (f32::from(words) * 0.6)).max(1.) as usize, |m| m.hashes(wide));
                let text: SharedString = less.unwrap_or_else(|| "#".repeat(hashes)).into();
                let n = text.len();
                line = Laid::Even(window.text_system().shape_line(text, words, &[run(n)], None));
            } else if look.over {
                // Over the empty cells beside it.
                let (a, z) = self.beside(r, c, line.width() - room, look.side, geo);
                let (left, after) = (px((geo.x(c) - geo.x(a)) as f32), px((geo.x(z + 1) - geo.x(c + 1)) as f32));
                clip.origin.x -= left;
                clip.size.width += left + after;
            } else if !book {
                let dots: SharedString = {
                    let at = if let Laid::Even(line) = &line { line.closest_index_for_x((room - words * 0.8).max(px(0.))) } else { 0 };
                    let mut at = at.min(text.len());
                    while !text.is_char_boundary(at) {
                        at -= 1;
                    }
                    has = text[..at].trim_end().len();
                    format!("{}…", text[..at].trim_end()).into()
                };
                let n = dots.len();
                line = Laid::Even(window.text_system().shape_line(dots, words, &[run(n)], None));
            }
        }
        let x = match look.side {
            0 => place.left() + pad + indent,
            1 => place.left() + (place.size.width - line.width()) / 2.,
            _ => place.right() - pad - indent - line.width(),
        };
        if let Some((with, i)) = look.spread.filter(|(_, i)| !over && *i <= text.len()) {
            let (a, z): (SharedString, SharedString) = (text[..i].to_string().into(), text[i..].to_string().into());
            let set = |t: SharedString, window: &mut Window| {
                let n = t.len();
                window.text_system().shape_line(t, words, &[run(n)], None)
            };
            let (a, z) = (set(a, window), set(z, window));
            let y = top(tall) + lift;
            let (from, to) = (place.left() + pad + indent + a.width(), place.right() - pad - z.width());
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                let _ = a.paint(point(place.left() + pad + indent, y), tall, TextAlign::Left, None, window, cx);
                let _ = z.paint(point(to, y), tall, TextAlign::Left, None, window, cx);
                if with != ' ' {
                    let one = set(with.to_string().into(), window).width().max(px(1.));
                    let filled = set(with.to_string().repeat(((to - from) / one).max(0.) as usize).into(), window);
                    let _ = filled.paint(point(from, y), tall, TextAlign::Left, None, window, cx);
                }
            });
            return;
        }
        let at = point(x, top(tall) + lift);
        link_at(Bounds::new(at, size(line.width(), tall)));
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            line.paint(at, tall, window, cx);
            self.paint_wrong((r, c), &wrong, 0..has, &line, at, tall, place.bottom(), window, cx);
            if look.double {
                line.paint_double(at, tall, words, ink, window);
            }
        });
    }

    /// The empty cells beside a cell that words `need` wider than it go on
    /// over: the first of them and the last, itself among them.
    fn beside(&self, r: u32, c: u32, need: Pixels, side: u8, geo: &Geo) -> (u32, u32) {
        let free = |c: u32| !self.data.is_filled(r, c) && self.data.book().is_none_or(|b| b.sheet().merge_at(CellRef::new(r, c)).is_none());
        let wide = |c: u32| px((geo.x(c + 1) - geo.x(c)) as f32);
        let (want_left, want_right) = match side {
            0 => (px(0.), need),
            1 => (need / 2., need / 2.),
            _ => (need, px(0.)),
        };
        let (mut a, mut z, mut left, mut after) = (c, c, px(0.), px(0.));
        while after < want_right && z + 1 < geo.n.1 && z - c < 60 && free(z + 1) {
            z += 1;
            after += wide(z);
        }
        while left < want_left && a > 0 && c - a < 60 && free(a - 1) {
            a -= 1;
            left += wide(a);
        }
        (a, z)
    }

    /// The first and last cell a cell's words are drawn over.
    fn runs_over(&self, r: u32, c: u32, place: &Bounds<Pixels>, look: &Look, geo: &Geo, own: &SharedString, window: &mut Window) -> (u32, u32) {
        let k = geo.k as f32;
        let words = px(look.size * k) * if look.over_line == 0 { 1. } else { 0.66 };
        let room = place.size.width - px(super::fit::SIDES * k + look.indent * k);
        // Most words are shorter than their cell, whatever their letters.
        let large = look.runs.iter().filter_map(|r| r.1.as_ref()).map(|(f, _)| f.size / look.size.max(0.1)).fold(1f32, f32::max);
        if look.text.len() as f32 * words * large < room {
            return (c, c);
        }
        let mut face = font(look.family.as_ref().and_then(|f| crate::office_faces::family(f, window)).unwrap_or_else(|| own.clone()));
        face.fallbacks = if self.data.book().is_some() { crate::office_faces::behind(window) } else { None };
        face.weight = if look.bold { FontWeight::BOLD } else { FontWeight::NORMAL };
        face.style = if look.italic { FontStyle::Italic } else { FontStyle::Normal };
        let text: SharedString = look.text.chars().take(4000).collect::<String>().into();
        let run = |len: usize, font: Font| TextRun { len, font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let need = if look.uneven() {
            let by = f32::from(words) / look.size.max(0.1);
            look.runs_in(0..text.len()).into_iter().fold(px(0.), |all, (at, own)| {
                let size = stands(own.map(|f| &f.0), look.size).0;
                let mut face = face.clone();
                if let Some((f, _)) = own {
                    face.family = crate::office_faces::family(&f.name.clone().into(), window).unwrap_or(face.family);
                    face.weight = if f.bold { FontWeight::BOLD } else { FontWeight::NORMAL };
                }
                let some: SharedString = text.get(at).unwrap_or_default().to_string().into();
                let n = some.len();
                all + window.text_system().shape_line(some, px(size * by), &[run(n, face)], None).width()
            }) - room
        } else {
            window.text_system().shape_line(text.clone(), words, &[run(text.len(), face)], None).width() - room
        };
        if need > px(0.) { self.beside(r, c, need, look.side, geo) } else { (c, c) }
    }

    /// Words turned in their cell, or one letter under another.
    #[allow(clippy::too_many_arguments)]
    fn paint_turned(&self, place: Bounds<Pixels>, look: &Look, words: Pixels, leans: bool, family: &SharedString, face: &Font, ink: Hsla, window: &mut Window, cx: &mut Context<Self>) {
        let pad = px(2.);
        let stand = |h: Pixels| match look.stand {
            0 => place.top() + pad,
            1 => place.top() + (place.size.height - h) / 2.,
            _ => place.bottom() - pad - h,
        };
        let aside = |w: Pixels| match look.side {
            0 => place.left() + pad,
            1 => place.left() + (place.size.width - w) / 2.,
            _ => place.right() - pad - w,
        };
        if look.turn == STACKED {
            let tall = words * 1.15;
            let letters: Vec<char> = look.text.chars().filter(|c| !c.is_control()).take(200).collect();
            // Letters that do not all fit are cut where the cell does not hold them, as Excel's are.
            let mut y = stand(tall * letters.len() as f32);
            window.with_content_mask(Some(ContentMask { bounds: place }), |window| {
                for c in letters {
                    let run = TextRun { len: c.len_utf8(), font: face.clone(), color: ink, background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(c.to_string().into(), words, &[run], None);
                    let _ = line.paint(point(aside(words) + (words - line.width()) / 2., y), tall, TextAlign::Left, None, window, cx);
                    y += tall;
                }
            });
            return;
        }
        let text = look.text.replace(['\n', '\r'], " ");
        let turned = Turned { text: &text, family, size: words.into(), bold: look.bold, italic: look.italic, ink, turn: -(look.turn as f32).to_radians() };
        let room = turned.room();
        // Words at a slant go on over the cells beside them.
        let mut clip = place;
        if look.turn.abs() < 90 {
            let more = if leans { px(slant::along(look.turn, place.size.height.into()).abs()) } else { px(0.) } + room.width;
            clip = Bounds::new(point(place.left() - more, place.top()), size(place.size.width + more * 2., place.size.height));
        }
        let y = stand(room.height) + room.height / 2.;
        let middle = if leans {
            let (x, y) = slant::middle(flat(place), look.turn, look.side, turned.tall(), y.into(), pad.into());
            point(px(x), px(y))
        } else {
            point(aside(room.width) + room.width / 2., y)
        };
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            turned.paint(middle, window);
        });
    }

    fn paint_tick(&self, on: bool, p: Bounds<Pixels>, own: Option<Hsla>, theme: &gpui_component::Theme, window: &mut Window) {
        let ink = own.unwrap_or(theme.primary);
        let round = p.size.width * 0.22;
        if !on {
            window.paint_quad(outline(p, theme.muted_foreground, gpui::BorderStyle::Solid).border_widths(px(1.25)).corner_radii(round));
            return;
        }
        window.paint_quad(fill(p, ink).corner_radii(round));
        let at = |x: f32, y: f32| point(p.left() + p.size.width * x, p.top() + p.size.height * y);
        let mut path = PathBuilder::stroke((p.size.width * 0.12).max(px(1.25)));
        path.move_to(at(0.26, 0.52));
        path.line_to(at(0.43, 0.69));
        path.line_to(at(0.75, 0.33));
        if let Ok(path) = path.build() {
            window.paint_path(path, if light(ink) > 0.6 { gpui::black() } else { gpui::white() });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_heads(&self, b: Bounds<Pixels>, geo: &Geo, rows: &[Zone], cols: &[Zone], theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        self.paint_gutter(b, geo, rows, cols, theme, window, cx);
        // The names and the numbers stand after the outline.
        let b = Bounds::from_corners(b.origin + point(px(geo.gut.0), px(geo.gut.1)), b.bottom_right());
        let (num_w, head_h) = (geo.num_w - geo.gut.0, geo.head_h - geo.gut.1);
        if head_h == 0. {
            return;
        }
        let (ground, line, lit, gone) = (theme.sidebar, theme.border, theme.primary.opacity(0.16), theme.muted_foreground.opacity(0.7));
        let top = Bounds::new(b.origin, size(b.size.width, px(head_h)));
        let side = Bounds::new(point(b.left(), b.top() + px(head_h)), size(px(num_w), b.size.height - px(head_h)));
        window.paint_quad(fill(top, ground));
        window.paint_quad(fill(side, ground));
        let n = geo.n;
        let chosen: Vec<Rg> = self.sel.ranges.iter().filter_map(|g| g.within(n)).collect();
        let label = |words: String, p: Bounds<Pixels>, here: bool, window: &mut Window, cx: &mut Context<Self>| {
            if here {
                window.paint_quad(fill(p, lit));
            }
            let run = TextRun { len: words.len(), font: font(theme.font_family.clone()), color: if here { theme.foreground } else { theme.muted_foreground }, background_color: None, underline: None, strikethrough: None };
            let set = window.text_system().shape_line(words.into(), px(11.), &[run], None);
            let at = point(p.left() + (p.size.width - set.width()) / 2., p.top() + (p.size.height - px(15.)) / 2.);
            window.with_content_mask(Some(ContentMask { bounds: p }), |window| {
                let _ = set.paint(at, px(15.), TextAlign::Left, None, window, cx);
            });
        };
        let typed = self.data.text();
        let x0 = b.left() + px(num_w);
        for zone in cols {
            let off = -zone.off as f32;
            window.with_content_mask(Some(ContentMask { bounds: Bounds::from_corners(point(x0 + px(zone.clip.0 as f32), b.top()), point(x0 + px(zone.clip.1 as f32), b.top() + px(head_h))) }), |window| {
                for c in zone.lines.clone() {
                    let (l, r) = (x0 + px(geo.x(c) as f32 + off), x0 + px(geo.x(c + 1) as f32 + off));
                    if r <= l {
                        continue;
                    }
                    let p = Bounds::from_corners(point(l, b.top()), point(r, b.top() + px(head_h)));
                    let here = chosen.iter().any(|g| (g.c0..=g.c1).contains(&c));
                    let words = typed.and_then(|d| d.holds(c)).map(str::to_string).unwrap_or_else(|| gridcraft_core::col_to_letters(c));
                    label(words, p, here, window, cx);
                    window.paint_quad(fill(Bounds::new(point(r - px(1.), b.top()), size(px(1.), px(head_h))), line));
                    // Where columns are hidden two lines stand close.
                    let (before, after) = (c > 0 && geo.x(c) <= 0., c + 1 < n.1 && geo.x(c + 2) <= geo.x(c + 1));
                    for x in [before.then_some(l), after.then_some(r - px(4.))].into_iter().flatten() {
                        window.paint_quad(fill(Bounds::new(point(x, b.top()), size(px(1.), px(head_h))), gone));
                        window.paint_quad(fill(Bounds::new(point(x + px(3.), b.top()), size(px(1.), px(head_h))), gone));
                    }
                }
            });
        }
        let y0 = b.top() + px(head_h);
        for zone in rows {
            let off = -zone.off as f32;
            window.with_content_mask(Some(ContentMask { bounds: Bounds::from_corners(point(b.left(), y0 + px(zone.clip.0 as f32)), point(b.left() + px(num_w), y0 + px(zone.clip.1 as f32))) }), |window| {
                for r in zone.lines.clone() {
                    let (t, e) = (y0 + px(geo.y(r) as f32 + off), y0 + px(geo.y(r + 1) as f32 + off));
                    if e <= t {
                        continue;
                    }
                    let p = Bounds::from_corners(point(b.left(), t), point(b.left() + px(num_w), e));
                    let here = chosen.iter().any(|g| (g.r0..=g.r1).contains(&r));
                    let words = match &self.data {
                        Data::Text(d) if r < d.head => String::new(),
                        Data::Text(d) => (d.row(r) + 1 - d.head as usize).to_string(),
                        Data::Book(_) => (r + 1).to_string(),
                    };
                    label(words, p, here, window, cx);
                    window.paint_quad(fill(Bounds::new(point(b.left(), e - px(1.)), size(px(num_w), px(1.))), line));
                    // The numbers say where a filter leaves rows out, and these the ones hidden by hand.
                    let (before, after) = (r > 0 && geo.y(r) <= 0. && !self.kept_out(r - 1), r + 1 < n.0 && geo.y(r + 2) <= geo.y(r + 1) && !self.kept_out(r + 1));
                    for y in [before.then_some(t), after.then_some(e - px(4.))].into_iter().flatten() {
                        window.paint_quad(fill(Bounds::new(point(b.left(), y), size(px(num_w), px(1.))), gone));
                        window.paint_quad(fill(Bounds::new(point(b.left(), y + px(3.)), size(px(num_w), px(1.))), gone));
                    }
                }
            });
        }
        window.paint_quad(fill(Bounds::new(b.origin, size(px(num_w), px(head_h))), ground));
        window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + px(head_h - 1.)), size(b.size.width, px(1.))), line));
        window.paint_quad(fill(Bounds::new(point(b.left() + px(num_w - 1.), b.top()), size(px(1.), b.size.height)), line));
    }
}

/// The sign of a button that drops something, `side` wide in the middle of it.
/// A box as numbers: left, top, wide, tall.
fn flat(b: Bounds<Pixels>) -> [f32; 4] {
    [b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into()]
}

/// A shape with straight sides, filled.
fn leaning(corners: &[(f32, f32)], ground: Hsla, window: &mut Window) {
    let mut path = PathBuilder::fill();
    for (n, (x, y)) in corners.iter().enumerate() {
        let at = point(px(*x), px(*y));
        if n == 0 { path.move_to(at) } else { path.line_to(at) }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, ground);
    }
}

fn paint_drop(at: Point<Pixels>, side: f32, ink: Hsla, window: &mut Window, cx: &mut App) {
    let _ = window.paint_svg(Bounds::centered_at(at, size(px(side), px(side))), "icons/chevron-down.svg".into(), None, gpui::TransformationMatrix::unit(), ink, cx);
}

/// Where a cell's box to tick stands in it.
pub(super) fn tick_box(place: Bounds<Pixels>, k: f32) -> Bounds<Pixels> {
    let s = px(10.5 * k).min(place.size.height - px(4.)).max(px(6.));
    Bounds::centered_at(place.center(), size(s, s))
}

/// What a bar in a cell is painted with: one color, or one that fades along it.
pub(super) fn bar_ground(color: Hsla, fades: bool) -> gpui::Background {
    if fades { gpui::linear_gradient(90., gpui::linear_color_stop(color.opacity(0.8), 0.), gpui::linear_color_stop(color.opacity(0.18), 1.)) } else { color.opacity(0.7).into() }
}

/// The room of what folds a report's label, before its words.
const FOLD: f32 = 11.;

/// What folds a label, after what it is set in by.
pub(super) fn fold_box(place: Bounds<Pixels>, indent: f32, k: f32) -> Bounds<Pixels> {
    let s = px(8.5 * k).min(place.size.height - px(3.)).max(px(6.));
    Bounds::new(point(place.left() + px((super::fit::SIDES / 2. + indent) * k), place.center().y - s / 2.), size(s, s))
}

/// One of a set of small marks: its color goes from the least, red, to the
/// most, green, and its drawing is the set's.
pub(super) fn paint_icon(set: &str, at: usize, p: Bounds<Pixels>, theme: &gpui_component::Theme, window: &mut Window) {
    let n = gridcraft_engine::cf::icon_count(set).max(2);
    let at = at.min(n - 1);
    let part = at as f32 / (n - 1) as f32;
    let (red, yellow, green) = (rgb([0xD1, 0x3B, 0x2F]), rgb([0xF2, 0xB8, 0x2E]), rgb([0x2E, 0x9E, 0x4F]));
    let gray = theme.muted_foreground;
    let color = if set.contains("Gray") {
        gray
    } else if part < 0.2 {
        red
    } else if part > 0.8 {
        green
    } else {
        yellow
    };
    let to = |x: f32, y: f32| point(p.left() + p.size.width * x, p.top() + p.size.height * y);
    let draw = |pts: &[(f32, f32)], stroke: Option<f32>, ink: Hsla, window: &mut Window| {
        let mut path = stroke.map_or_else(PathBuilder::fill, |w| PathBuilder::stroke((p.size.width * w).max(px(1.))));
        path.move_to(to(pts[0].0, pts[0].1));
        pts[1..].iter().for_each(|(x, y)| path.line_to(to(*x, *y)));
        if stroke.is_none() {
            path.close();
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ink);
        }
    };
    let disc = |ink: Hsla, window: &mut Window| window.paint_quad(fill(p, ink).corner_radii(p.size.width / 2.));
    let kind = set.trim_start_matches(|c: char| c.is_ascii_digit());
    match kind {
        k if k.starts_with("Arrows") => {
            // From straight down round to straight up.
            let turn = std::f32::consts::PI * (1. - part);
            let (sin, cos) = turn.sin_cos();
            let pts: Vec<(f32, f32)> = [(0., -0.46), (0.38, -0.04), (0.14, -0.04), (0.14, 0.46), (-0.14, 0.46), (-0.14, -0.04), (-0.38, -0.04)].iter().map(|(x, y)| (0.5 + x * cos - y * sin, 0.5 + x * sin + y * cos)).collect();
            draw(&pts, None, color, window);
        }
        "Triangles" if at == 1 => draw(&[(0.1, 0.4), (0.9, 0.4), (0.9, 0.6), (0.1, 0.6)], None, yellow, window),
        "Triangles" if at == 0 => draw(&[(0.08, 0.25), (0.92, 0.25), (0.5, 0.8)], None, red, window),
        "Triangles" => draw(&[(0.08, 0.75), (0.92, 0.75), (0.5, 0.2)], None, green, window),
        "Flags" => {
            draw(&[(0.22, 0.05), (0.22, 0.97)], Some(0.09), gray, window);
            draw(&[(0.26, 0.06), (0.92, 0.3), (0.26, 0.56)], None, color, window);
        }
        "Symbols" | "Symbols2" => {
            let ink = if kind == "Symbols" {
                disc(color, window);
                gpui::white()
            } else {
                color
            };
            match at {
                0 => {
                    draw(&[(0.31, 0.31), (0.69, 0.69)], Some(0.12), ink, window);
                    draw(&[(0.69, 0.31), (0.31, 0.69)], Some(0.12), ink, window);
                }
                1 => {
                    draw(&[(0.5, 0.2), (0.5, 0.58)], Some(0.13), ink, window);
                    draw(&[(0.5, 0.7), (0.5, 0.82)], Some(0.13), ink, window);
                }
                _ => draw(&[(0.27, 0.52), (0.43, 0.68), (0.74, 0.33)], Some(0.12), ink, window),
            }
        }
        "Signs" if at == 0 => draw(&[(0.5, 0.02), (0.98, 0.5), (0.5, 0.98), (0.02, 0.5)], None, red, window),
        "Signs" if at == 1 => draw(&[(0.5, 0.06), (0.98, 0.92), (0.02, 0.92)], None, yellow, window),
        "Stars" => {
            let star: Vec<(f32, f32)> = (0..10).map(|i| (i as f32 / 10. * std::f32::consts::TAU, if i % 2 == 0 { 0.5 } else { 0.21 })).map(|(a, r)| (0.5 + a.sin() * r, 0.52 - a.cos() * r)).collect();
            draw(&star, None, yellow.opacity([0.25, 0.6, 1.][at.min(2)]), window);
        }
        "Rating" => {
            for i in 0..4 {
                let h = 0.25 + 0.25 * i as f32;
                let x = 0.02 + 0.25 * i as f32;
                let on = if n == 5 { i < at } else { i <= at };
                draw(&[(x, 1. - h), (x + 0.19, 1. - h), (x + 0.19, 1.), (x, 1.)], None, if on { rgb([0x2B, 0x7C, 0xD3]) } else { gray.opacity(0.35) }, window);
            }
        }
        "Boxes" => {
            for i in 0..4 {
                let (x, y) = ((i % 2) as f32 * 0.52, (1 - i / 2) as f32 * 0.52);
                draw(&[(x, y), (x + 0.45, y), (x + 0.45, y + 0.45), (x, y + 0.45)], None, if i < at { rgb([0x2B, 0x7C, 0xD3]) } else { gray.opacity(0.35) }, window);
            }
        }
        "Quarters" => {
            window.paint_quad(outline(p, gray, gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(p.size.width / 2.));
            if at > 0 {
                let mut pie = vec![(0.5, 0.5)];
                pie.extend((0..=at * 8).map(|i| i as f32 / 32. * std::f32::consts::TAU).map(|a| (0.5 + a.sin() * 0.5, 0.5 - a.cos() * 0.5)));
                draw(&pie, None, gray, window);
            }
        }
        "RedToBlack" => disc([gpui::black(), gray, rgb([0xE9, 0x9C, 0x95]), red][at.min(3)], window),
        _ => disc(if n == 4 && at == 0 { theme.foreground } else if n == 4 { [red, red, yellow, green][at.min(3)] } else { color }, window),
    }
}

/// Whether a box is one of the merged blocks'.
fn merged_box(p: &Bounds<Pixels>, merges: &[RangeRef], x: &dyn Fn(u32) -> Pixels, y: &dyn Fn(u32) -> Pixels) -> bool {
    merges.iter().any(|m| p.origin == point(x(m.start.col), y(m.start.row)))
}

/// A color of the workbook's as ink: none where it is the usual black, which
/// is the appearance's own.
pub(super) fn plain_ink(c: &Color, theme: &Theme) -> Option<Hsla> {
    match c {
        Color::Auto => None,
        c => c.resolve(theme).filter(|rgb| *rgb != [0, 0, 0]).map(rgb),
    }
}

fn format_ink(c: gridcraft_numfmt::FormatColor) -> Option<Hsla> {
    use gridcraft_numfmt::FormatColor as F;
    Some(rgb(match c {
        F::Blue => [0, 0, 255],
        F::Cyan => [0, 255, 255],
        F::Green => [0, 160, 0],
        F::Magenta => [255, 0, 255],
        F::Red => [255, 0, 0],
        F::White => [255, 255, 255],
        F::Yellow => [255, 255, 0],
        _ => return None,
    }))
}

fn dashes(p: Bounds<Pixels>, on: Pixels, off: Pixels, ink: Hsla, window: &mut Window) {
    let across = p.size.width > p.size.height;
    let seen = window.content_mask().bounds;
    let p = if across { Bounds::from_corners(point(p.left().max(seen.left() - on * 2.), p.top()), point(p.right().min(seen.right()), p.bottom())) } else { Bounds::from_corners(point(p.left(), p.top().max(seen.top() - on * 2.)), point(p.right(), p.bottom().min(seen.bottom()))) };
    let (mut at, end) = if across { (p.left(), p.right()) } else { (p.top(), p.bottom()) };
    while at < end {
        let to = (at + on).min(end);
        window.paint_quad(fill(if across { Bounds::from_corners(point(at, p.top()), point(to, p.bottom())) } else { Bounds::from_corners(point(p.left(), at), point(p.right(), to)) }, ink));
        at = to + off;
    }
}

/// A dashed frame.
fn dashed(p: Bounds<Pixels>, ink: Hsla, window: &mut Window) {
    let w = px(1.5);
    for side in [
        Bounds::new(p.origin, size(p.size.width, w)),
        Bounds::new(point(p.left(), p.bottom() - w), size(p.size.width, w)),
        Bounds::new(p.origin, size(w, p.size.height)),
        Bounds::new(point(p.right() - w, p.top()), size(w, p.size.height)),
    ] {
        dashes(side, px(5.), px(3.), ink, window);
    }
}
