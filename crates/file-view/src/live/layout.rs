//! A text laid out: what each line of it is on the page. `Reader` holds
//! what a layout goes by and nothing that can change under it. The editor
//! keeps the result (`Cache`) and paints it.
//!
//! All the vertical measures come from `Rhythm`, and from `rhythm.rs`
//! behind it. A row's height goes by its kind and how its words wrap,
//! not by what its neighbors hold, so a word typed on a blank line moves
//! nothing, and a line stands at the same height in both modes. A blank
//! line is a whole line, as tall as a line of words, with the caret on it
//! or not: the room between two blocks is that line.
//!
//! From the note editor's `layout.rs`. A picture, a file in a frame, a card and a
//! block of HTML as it reads are not laid out here: each shows as the
//! text it is written as.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::Arc;

use file_core::check::{Issue, Kind};
use file_core::math::Formula;
use gpui::*;

use super::editor::{Look, Mark, Mode};
use super::html::Rgb;
use super::lines::{Doc, ListKind, Pos};
use super::markdown::{self, Align, Analysis, LineKind, Shown, SpanKind, Table};
use super::rhythm;

/// Each level of a list, and each level of a quote, stands this far in.
pub const LIST_INDENT: f32 = 26.;
pub const QUOTE_INDENT: f32 = 18.;
/// A bullet as the conversation draws it (the vendored
/// `render_list_item_row`), in rems from the item's words: its hairline
/// begins this far before them, is this long at the first level and
/// below it, and stands at this share of the first line's height.
const BULLET_IN: f32 = 0.95;
const BULLET_LONG: (f32, f32) = (0.55, 0.35);
const BULLET_Y: f32 = 0.54;
/// How far code stands in from its plate's edge.
pub const PLATE_X: f32 = 12.;
pub const CELL_X: f32 = 10.;
/// A column is never narrower.
const LEAST_COLUMN: f32 = 48.;
/// How narrow a column gives way to before its table scrolls sideways:
/// about two lines of its longest cell, between these two, as the reading
/// view holds its tables (the vendored `render_scroll_table`).
const COLUMN_FLOOR: (f32, f32) = (160., 480.);
/// A width no line reaches: a cell set at it is on one line.
const UNWRAPPED: f32 = 1.0e6;

/// Every vertical measure of a text at its sizes, in whole pixels, so
/// the words' baselines stand on the pixel grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rhythm {
    pub line: f32,
    pub code_line: f32,
    pub cell_px: f32,
    pub cell_line: f32,
    pub cell_y: f32,
}

impl Rhythm {
    pub fn of(look: &Look) -> Rhythm {
        let (cell, line) = look.cells.unwrap_or((rhythm::CELL, rhythm::CELL_LINE));
        let cell_px = look.text_px * cell;
        let cell_line = (cell_px * line).round();
        Rhythm { line: look.line_px.round().max(1.), code_line: (look.mono_px * rhythm::CODE_LINE).round(), cell_px, cell_line, cell_y: (cell_line * 0.3).round() }
    }

    /// The caret's height in words of a size, on a line of a height.
    pub fn caret(font_px: f32, line_h: f32) -> f32 {
        (font_px * rhythm::CARET).round().min(line_h)
    }

    /// A heading's size, its line and the room over it.
    fn heading(&self, look: &Look, level: u8) -> (f32, f32, f32) {
        let h = look.headings.as_ref().map_or(rhythm::HEADINGS[(level as usize).clamp(1, 6) - 1], |own| own[(level as usize).clamp(1, 6) - 1]);
        let size = look.text_px * h.scale;
        (size, (size * h.line).round(), (self.line * h.above).round())
    }
}

/// What a line's layout is known by, hashed: every line of the text is at
/// every key, and the standard hasher, which guards against words chosen to
/// clash, took a quarter of the layout. A clash here is a line drawn as it was.
#[derive(Clone, Copy, Default)]
struct Keys(u64);

impl Keys {
    fn new() -> Self {
        Keys(0x9e37_79b9_7f4a_7c15)
    }

    fn mix(&mut self, word: u64) {
        let wide = u128::from(self.0 ^ word) * 0xd6e8_feb8_6659_fd93_u128;
        self.0 = (wide as u64) ^ ((wide >> 64) as u64) ^ word.rotate_left(29);
    }
}

impl Hasher for Keys {
    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for word in &mut words {
            self.mix(u64::from_le_bytes(word.try_into().unwrap_or_default()));
        }
        let mut last = [0; 8];
        last[..words.remainder().len()].copy_from_slice(words.remainder());
        self.mix(u64::from_le_bytes(last) ^ (bytes.len() as u64) << 56);
    }

    fn write_u8(&mut self, n: u8) {
        self.mix(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.mix(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }

    fn finish(&self) -> u64 {
        let mut end = *self;
        end.mix(0x2545_f491_4f6c_dd1d);
        end.0
    }
}

/// Where a link leads.
#[derive(Clone)]
pub enum Target {
    Link(String),
}

/// Words from one `<br>` to the next, laid out in a box.
pub struct Para {
    /// The bytes of the line it holds.
    pub from: usize,
    pub to: usize,
    pub shown: Shown,
    pub line: WrappedLine,
    /// Where it begins, from the flow's top.
    pub top: f32,
    /// Where each wrapped row begins, past the box's left, when the box
    /// is not set from the left; empty when it is.
    pub rows_x: Vec<f32>,
    /// Which words are links, by their shown range, and where each leads.
    pub links: Vec<(Range<usize>, Target)>,
    /// Shown ranges with a plate behind them (code), or a wash (a highlight).
    pub chips: Vec<(Range<usize>, Hsla)>,
    /// Shown ranges that are the room of a formula, painted over them in the
    /// color of the words there.
    pub maths: Vec<(Range<usize>, Arc<Formula>, Hsla)>,
}

impl Para {
    fn x_of(&self, row: usize) -> f32 {
        self.rows_x.get(row).copied().unwrap_or(0.)
    }

    fn rows(&self) -> usize {
        self.line.wrap_boundaries().len() + 1
    }
}

/// The words of a line, or of a cell: one or more paragraphs in a box.
pub struct Flow {
    pub paras: Vec<Para>,
    pub line_h: f32,
    /// How far a plate reaches past its words at each end.
    pub pad: f32,
    /// The caret's height here, standing in the middle of a line.
    pub caret_h: f32,
    pub height: f32,
    pub width: f32,
    pub align: TextAlign,
}

impl Flow {
    fn para_of(&self, col: usize) -> Option<&Para> {
        self.paras.iter().find(|p| col <= p.to).or(self.paras.last())
    }

    /// Where a byte of the line stands, from the box's top left.
    pub fn caret(&self, col: usize) -> (f32, f32) {
        let Some(p) = self.para_of(col) else { return (0., 0.) };
        let lh = px(self.line_h);
        let at = p.line.position_for_index(p.shown.to_shown(col), lh).unwrap_or_default();
        let row = (f32::from(at.y) / self.line_h) as usize;
        (f32::from(at.x) + p.x_of(row), p.top + f32::from(at.y))
    }

    /// `caret`, drawn at the start of the row a wrapped row runs on to
    /// when `col` is where it wraps: there the end of the row above and
    /// the start of the row below are one byte, which `caret` draws at
    /// the end of the row above.
    pub fn caret_lower(&self, col: usize) -> (f32, f32) {
        let up = self.caret(col);
        let Some(p) = self.para_of(col) else { return up };
        let row = ((up.1 - p.top) / self.line_h).round().max(0.) as usize;
        if row + 1 >= p.rows() {
            return up;
        }
        if let Some(x) = p.line.row_caret(row + 1, p.shown.to_shown(col)) {
            let begins = p.line.row_start(row + 1) == Some(p.shown.to_shown(col));
            return if begins { (f32::from(x) + p.x_of(row + 1), p.top + (row + 1) as f32 * self.line_h) } else { up };
        }
        let start = point(px(0.), px((row as f32 + 1.5) * self.line_h));
        let next = match p.line.closest_index_for_position(start, px(self.line_h)) {
            Ok(i) | Err(i) => i,
        };
        if next != p.shown.to_shown(col) {
            return up;
        }
        (p.x_of(row + 1), p.top + (row + 1) as f32 * self.line_h)
    }

    /// The bytes of the wrapped row `col` is drawn on, and of the paragraph it is in; `lower` as in `caret_lower`.
    pub fn row_of(&self, col: usize, lower: bool) -> Option<(Range<usize>, Range<usize>)> {
        let p = self.para_of(col)?;
        let (_, y) = if lower { self.caret_lower(col) } else { self.caret(col) };
        let row = (((y - p.top) / self.line_h).round().max(0.) as usize).min(p.rows() - 1);
        let middle = p.top + (row as f32 + 0.5) * self.line_h;
        let from = if row == 0 { p.from } else { self.col_at(-1e6, middle) };
        let to = if row + 1 == p.rows() { p.to } else { self.col_at(1e6, middle) };
        Some((from..to.max(from), p.from..p.to))
    }

    fn para_at(&self, y: f32) -> Option<&Para> {
        self.paras.iter().rev().find(|p| p.top <= y).or(self.paras.first())
    }

    /// The byte of the line nearest a point of the box.
    pub fn col_at(&self, x: f32, y: f32) -> usize {
        let Some(p) = self.para_at(y) else { return 0 };
        let local_y = (y - p.top).max(0.);
        let row = ((local_y / self.line_h) as usize).min(p.rows() - 1);
        // Asked at the middle of the row it is in, never below the last:
        // gpui takes a point under a paragraph's last row for its first
        // byte, so a press under the composer's words, with the least
        // move before its release, selected the last paragraph whole.
        let local = point(px(x - p.x_of(row)), px((row as f32 + 0.5) * self.line_h));
        let ix = match p.line.closest_index_for_position(local, px(self.line_h)) {
            Ok(i) | Err(i) => i,
        };
        p.shown.to_source(ix.min(p.shown.text.len()), p.to).clamp(p.from, p.to)
    }

    /// The link under a point of the box.
    pub fn link_at(&self, x: f32, y: f32) -> Option<Target> {
        let p = self.para_at(y)?;
        let local_y = (y - p.top).max(0.);
        let row = ((local_y / self.line_h) as usize).min(p.rows() - 1);
        let ix = p.line.index_for_position(point(px(x - p.x_of(row)), px(local_y)), px(self.line_h)).ok()?;
        p.links.iter().find(|(r, _)| r.contains(&ix)).map(|(_, t)| t.clone())
    }

    /// The box of the link's words on the row under a point of the box.
    pub fn link_box(&self, x: f32, y: f32) -> Option<Bounds<Pixels>> {
        let p = self.para_at(y)?;
        let local_y = (y - p.top).max(0.);
        let row = ((local_y / self.line_h) as usize).min(p.rows() - 1);
        let ix = p.line.index_for_position(point(px(x - p.x_of(row)), px(local_y)), px(self.line_h)).ok()?;
        let (range, _) = p.links.iter().find(|(r, _)| r.contains(&ix))?;
        let mut boxes = Vec::new();
        self.para_boxes(p, range.clone(), Point::default(), &mut boxes);
        boxes.into_iter().find(|b| b.contains(&point(px(x), px(y))))
    }

    /// The boxes a run of the line's bytes takes, one a wrapped row.
    pub fn boxes(&self, from: usize, to: usize, origin: Point<Pixels>) -> Vec<Bounds<Pixels>> {
        let mut out = Vec::new();
        for p in &self.paras {
            let (a, b) = (from.max(p.from), to.min(p.to));
            if a > b {
                continue;
            }
            self.para_boxes(p, p.shown.to_shown(a)..p.shown.to_shown(b), origin, &mut out);
        }
        out
    }

    fn para_boxes(&self, p: &Para, range: Range<usize>, origin: Point<Pixels>, out: &mut Vec<Bounds<Pixels>>) {
        let top = origin.y + px(p.top);
        for mut b in text_boxes(&p.line, range, self.line_h, point(origin.x, top)) {
            let row = (f32::from(b.origin.y - top) / self.line_h).round() as usize;
            b.origin.x += px(p.x_of(row));
            out.push(b);
        }
    }

    /// Each paragraph's chips, as boxes.
    pub fn chips(&self, origin: Point<Pixels>) -> Vec<(Bounds<Pixels>, Hsla)> {
        let mut out = Vec::new();
        for p in &self.paras {
            for (range, color) in &p.chips {
                let mut boxes = Vec::new();
                self.para_boxes(p, range.clone(), origin, &mut boxes);
                out.extend(boxes.into_iter().map(|b| (b, *color)));
            }
        }
        out
    }

    /// The words, those a find found (`found`, from and to on the line) in the
    /// text's own ink: code's or a link's cannot be read on the find's colors.
    pub fn paint(&self, origin: Point<Pixels>, found: &[(usize, usize)], ink: Hsla, window: &mut Window, cx: &mut App) {
        for p in &self.paras {
            let mut line = None;
            for (from, to) in found {
                let (a, b) = ((*from).max(p.from), (*to).min(p.to));
                if a < b {
                    line = Some(line.as_ref().unwrap_or(&p.line).inked(p.shown.to_shown(a)..p.shown.to_shown(b), ink));
                }
            }
            let line = line.as_ref().unwrap_or(&p.line);
            let at = point(origin.x, origin.y + px(p.top));
            let bounds = (self.align != TextAlign::Left).then(|| Bounds::new(at, size(px(self.width), px(self.height))));
            let _ = line.paint(at, px(self.line_h), self.align, bounds, window, cx);
            for (range, formula, color) in &p.maths {
                self.paint_formula(p, range, formula, *color, origin, window, cx);
            }
        }
    }
}

impl Flow {
    /// A formula over its room, in its middle and on the words' baseline.
    #[allow(clippy::too_many_arguments)]
    fn paint_formula(&self, p: &Para, range: &Range<usize>, formula: &Formula, color: Hsla, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let mut boxes = Vec::new();
        self.para_boxes(p, range.clone(), origin, &mut boxes);
        // One word to the wrapper, so on the last of the rows it is said to be on.
        let Some(room) = boxes.last() else { return };
        let layout = &p.line.unwrapped_layout;
        let scale = layout.font_size * crate::prose::MATH_SCALE;
        let (w, h) = (scale * formula.width, scale * formula.height);
        let baseline = room.origin.y + (px(self.line_h) - layout.ascent - layout.descent) / 2. + layout.ascent;
        let at = point(room.origin.x + (room.size.width - w) / 2., baseline - scale * formula.baseline);
        let mut h_ = Keys::new();
        formula.svg.hash(&mut h_);
        let key = SharedString::from(format!("__formula__{}", h_.finish()));
        let _ = window.paint_svg(Bounds::new(at, size(w, h)), key, Some(&formula.svg), TransformationMatrix::unit(), color, cx);
    }
}

/// The boxes a range of a wrapped line's text takes, one a wrapped row.
pub fn text_boxes(line: &WrappedLine, range: Range<usize>, line_h: f32, origin: Point<Pixels>) -> Vec<Bounds<Pixels>> {
    let mut out = Vec::new();
    if range.start > range.end {
        return out;
    }
    let lh = px(line_h);
    // Words written from right to left do not stand from the range's first
    // place to its last.
    if line.goes_back() && range.start < range.end {
        for row in 0..=line.wrap_boundaries().len() {
            let y = origin.y + lh * row as f32;
            out.extend(line.row_spans(row, &range).into_iter().map(|span| Bounds::new(point(origin.x + span.start, y), size(span.end - span.start, lh))));
        }
        return out;
    }
    // The rows' starts, by the glyph each wrap begins at.
    let mut starts: Vec<usize> = vec![0];
    starts.extend((1..=line.wrap_boundaries().len()).filter_map(|row| line.row_start(row)));
    let len = line.len();
    for (ri, &row_start) in starts.iter().enumerate() {
        let row_end = starts.get(ri + 1).copied().unwrap_or(len);
        let a = range.start.max(row_start);
        let b = range.end.min(row_end);
        if a > b || (a == b && !(range.start == range.end && a == row_start)) {
            continue;
        }
        // A row's first byte is also the row before's end, and gpui answers
        // for that one.
        let xa = if a == row_start { px(0.) } else { line.position_for_index(a, lh).map(|p| p.x).unwrap_or_default() };
        let xb = if b == row_end && ri + 1 < starts.len() {
            // To the row's end: the x of its last glyph plus its width.
            line.position_for_index(b, lh).map(|p| if (p.y / lh) as usize > ri { px(f32::from(line.width())) } else { p.x }).unwrap_or(line.width())
        } else {
            line.position_for_index(b, lh).map(|p| p.x).unwrap_or(line.width())
        };
        let w = (xb - xa).max(px(0.));
        out.push(Bounds::new(point(origin.x + xa, origin.y + lh * ri as f32), size(w, lh)));
    }
    out
}

/// A line laid out at a width: its words and the widgets beside them.
pub struct TextRow {
    pub flow: Flow,
    /// Where the words begin, from the element's left.
    pub inset: f32,
    pub top_pad: f32,
    pub widgets: Vec<Widget>,
}

pub enum Widget {
    /// A bullet's hairline: a short thin line from `x` at `y`, `w` long.
    Bullet { x: f32, y: f32, w: f32 },
    /// A number before its item.
    Number { line: ShapedLine, x: f32, y: f32 },
    /// A task's box.
    Task { bounds: Bounds<Pixels>, done: bool },
    /// An indent guide: a hairline at `x` down the whole row.
    Guide { x: f32 },
    /// A quote's bar at `x`.
    /// A quote's bar, in a GitHub alert's color where it is one.
    Bar { x: f32, color: Option<Rgb> },
}

/// How a table's columns stand: each column's width and left edge, from
/// the table's left, and how its words stand in it.
pub struct Grid {
    pub cols: Vec<f32>,
    pub xs: Vec<f32>,
    pub width: f32,
    /// The width the table has on the page. Wider than that, it shows
    /// that much of itself and scrolls sideways.
    pub room: f32,
    /// How far it is scrolled: what of its left is out of sight.
    pub slide: Cell<f32>,
    /// Which grid this is, of all a layout has made: a row laid out on it
    /// is kept for as long as its table keeps this one (`make_grids`).
    pub serial: u64,
}

impl Grid {
    /// How wide the table shows.
    pub fn shown(&self) -> f32 {
        self.width.min(self.room)
    }

    /// The most it scrolls.
    pub fn slack(&self) -> f32 {
        (self.width - self.room).max(0.)
    }

    /// Scrolled to `to`, held to what there is. Whether it moved.
    pub fn slide_to(&self, to: f32) -> bool {
        let to = to.clamp(0., self.slack());
        let moved = (to - self.slide.get()).abs() > 0.01;
        self.slide.set(to);
        moved
    }
}

/// One row of a table on a line of its own.
pub struct TableRow {
    pub grid: Rc<Grid>,
    /// Whether this is the table's head.
    pub head: bool,
    /// Each cell's words, and where they stand in the line. Shared with
    /// the row as it was on another grid, where its column is as wide.
    pub cells: Vec<Rc<Flow>>,
    pub spots: Vec<Range<usize>>,
    pub height: f32,
    pub inset: f32,
    pub cell_y: f32,
    /// The key of what the row is made from but its grid: a row with
    /// this one's is this row at other widths (`Reader::table_row`).
    pub made_of: u64,
}

impl TableRow {
    /// Where the first column's left edge is, in the line: left of the
    /// table's own left by as much as the table is scrolled.
    pub fn left(&self) -> f32 {
        self.inset - self.grid.slide.get()
    }

    /// `x` in the line held to what shows of the table, so a point beside
    /// it is the column at that edge and not one out of sight.
    pub fn within(&self, x: f32) -> f32 {
        x.clamp(self.inset, self.inset + (self.grid.shown() - 1.).max(0.))
    }

    /// The column a place in the line stands in.
    pub fn column_of(&self, col: usize) -> usize {
        self.spots.iter().position(|s| col <= s.end).unwrap_or(self.spots.len().saturating_sub(1))
    }

    /// The column under `x`, from the table's left.
    pub fn column_at(&self, x: f32) -> usize {
        self.grid.xs.iter().rposition(|at| *at <= x).unwrap_or(0).min(self.cells.len().saturating_sub(1))
    }
}

pub enum Row {
    Text(TextRow),
    /// Room with nothing to draw, a line's or a fence's, which holds its
    /// height whether what stands there shows or not. On a hidden opening
    /// fence, the language's mark: its name shaped, its icon and color.
    Pad { lang: Option<(ShapedLine, SharedString, Hsla)>, h: f32 },
    /// A line drawn as part of another, of no height.
    Hidden,
    Rule { inset: f32, line_h: f32 },
    Table(TableRow),
}

impl Row {
    pub fn height(&self) -> f32 {
        match self {
            Row::Text(r) => r.top_pad + r.flow.height,
            Row::Pad { h, .. } => *h,
            Row::Hidden => 0.,
            Row::Rule { line_h, .. } => *line_h,
            Row::Table(t) => t.height,
        }
    }
}

pub struct Entry {
    pub key: u64,
    pub height: f32,
    pub row: Rc<Row>,
}

#[derive(Default)]
pub struct Cache {
    pub width: f32,
    pub look_key: u64,
    pub entries: Vec<Entry>,
    pub tops: Vec<f32>,
    pub total: f32,
    /// How many lines are as tall as they are thought to be, their rows those of
    /// another width or size (`Haste`), and how tall a line of words was in it.
    pub rough: usize,
    pub line_px: f32,
    /// The key of what the last layout read (`Reader::inputs_key`).
    pub read: Option<u64>,
    /// Each code block's colors, by its first line: the key of the text
    /// they were read from, and a list a line of (bytes, ink).
    pub code_colors: HashMap<usize, (u64, Vec<Vec<(Range<usize>, Hsla)>>)>,
    /// A highlighter a language, kept: making one reads its grammar.
    pub highlighters: HashMap<String, gpui_component::highlighter::SyntaxHighlighter>,
    /// The languages whose grammar is still being made ready elsewhere: their
    /// blocks stand in one ink (`editor/still.rs`).
    pub waits: Vec<String>,
    /// Each table's grid, by its first line, with the key it was made for.
    pub grids: HashMap<usize, (u64, Rc<Grid>)>,
    /// How many grids have been made, which numbers the next.
    pub grid_serial: u64,
    /// What each cell of a table's row asks with no caret near, by the
    /// key of what the row is made from (`Reader::row_asks`): its longest
    /// line and its longest run that cannot break.
    pub asks: HashMap<u64, Rc<Vec<(f32, f32)>>>,
}

/// The key of a row that is not laid out for how the text is drawn now.
const ROUGH: u64 = 0;

/// A layout that does not keep the window waiting: at another width or size the
/// lines `near` what is in sight are laid out, and of the rest as many as go into
/// `budget`, the others as tall as they are thought to be till a later frame has
/// them. A whole long text laid out at every step of a pinch was a tenth of a
/// second a step.
pub struct Haste {
    pub near: Range<usize>,
    pub budget: std::time::Duration,
}

/// The narrow no-break space set around code among words, as the reading
/// view sets it: gpui's line wrapper keeps it with its word.
const CODE_PAD: char = '\u{202F}';
/// A hidden backtick's room: the plate's padding and its margin.
const PADS: &str = "\u{202F}\u{202F}";
/// A hidden backtick's room at the edge of its paragraph: the padding.
const PAD: &str = "\u{202F}";
/// A space before marked code, and one after it, each with the margin.
const SPACE_PAD: &str = " \u{202F}";
const PAD_SPACE: &str = "\u{202F} ";

/// Whether every byte of `range` is in one of `out`.
fn covered(out: &[Range<usize>], range: Range<usize>) -> bool {
    let mut at = range.start;
    while at < range.end {
        match out.iter().filter(|h| h.start <= at && at < h.end).map(|h| h.end).max() {
            Some(end) => at = end,
            None => return false,
        }
    }
    true
}

/// A style a byte of the source.
#[derive(Clone, Copy, PartialEq)]
struct St {
    weight: FontWeight,
    italic: bool,
    strike: bool,
    mono: bool,
    /// Code among words, set in the look's smaller cut of the mono face.
    inline: bool,
    color: Hsla,
    chip: Option<Hsla>,
    underline: Option<Hsla>,
    wavy: Option<Hsla>,
    /// Up (above 0) or down, by the face's own figures.
    raise: i8,
}

fn ink_of(c: Rgb) -> Hsla {
    Rgba { r: c.0 as f32 / 255., g: c.1 as f32 / 255., b: c.2 as f32 / 255., a: 1. }.into()
}

/// What a layout goes by, and nothing that can change under it.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub doc: &'a Doc,
    pub analysis: &'a Analysis,
    pub look: &'a Look,
    pub rhythm: Rhythm,
    pub mode: Mode,
    /// The selection, while the marks around it show.
    pub sel: Option<(Pos, Pos)>,
    /// Those of the carets beside the main one, in the text's order and none over
    /// another, while they do.
    pub others: &'a [(Pos, Pos)],
    /// What the check marked, in order, and the offset of a word still
    /// being typed, which waits for its mark.
    pub issues: &'a [Issue],
    pub quiet: Option<usize>,
    /// The host's own styles, by bytes of the whole text, drawn over the
    /// editor's.
    pub marks: &'a [(Range<usize>, Mark)],
    /// A table's columns as a drag has them: its first line, and each width.
    pub hold: Option<&'a (usize, Vec<f32>)>,
    /// The lines the view around draws, shut: first, last, and the
    /// height of what is drawn (`editor::Piece`).
    pub pieces: &'a [(usize, usize, f32)],
    /// Formulas are drawn as they read, and how many times some were set since;
    /// none where the text is not one with any.
    pub maths: Option<u64>,
    /// The editor's count of its readings of the text (`Editor::version`):
    /// each new text, or a new way of reading it, has a new one.
    pub version: u64,
}

impl<'a> Reader<'a> {
    /// One of the fixed rooms at the look's scale.
    fn by(&self, room: f32) -> f32 {
        room * self.look.k
    }

    /// Whether the selection touches a line.
    pub fn on_line(&self, line: usize) -> bool {
        self.sel_among(line, line)
    }

    /// Whether anything selected, or a caret, is on lines `first` to `last`.
    fn sel_among(&self, first: usize, last: usize) -> bool {
        let on = |(a, b): &(Pos, Pos)| a.line <= last && b.line >= first;
        self.sel.as_ref().is_some_and(on) || self.others.get(self.others.partition_point(|(_, b)| b.line < first)).is_some_and(on)
    }

    fn touches(&self, r: &Range<usize>, inclusive: bool) -> bool {
        // By the reading's line starts: summing the lines before each end,
        // at every span of every line, cost a long file milliseconds a
        // layout.
        let at = |p: Pos| self.analysis.line_starts.get(p.line).map_or_else(|| self.doc.offset_of(p), |s| s + p.col);
        let on = |(a, b): &(Pos, Pos)| {
            let (ga, gb) = (at(*a), at(*b));
            if inclusive { ga <= r.end && gb >= r.start } else { ga < r.end && gb > r.start }
        };
        if self.sel.as_ref().is_some_and(on) {
            return true;
        }
        let near = &self.others[self.others.partition_point(|(_, b)| at(*b) < r.start)..];
        near.iter().take_while(|(a, _)| at(*a) <= r.end).any(on)
    }

    /// What a formula reads as, where it is on one line, is set and has the caret
    /// nowhere by it.
    pub fn formula(&self, s: &markdown::Span) -> Option<Arc<Formula>> {
        self.maths?;
        let src = self.formula_source(s).filter(|_| !self.touches(&s.range, true))?;
        file_core::math::known(src, file_core::math::Dialect::Tex, false).flatten()
    }

    /// Whether the caret, or what is selected, is by a span, whose marks show.
    pub fn by_caret(&self, s: &markdown::Span) -> bool {
        self.touches(&s.range, true)
    }

    /// What is written between a formula's dollars, for one among words.
    pub fn formula_source(&self, s: &markdown::Span) -> Option<&str> {
        if s.kind != SpanKind::Math || s.open.len() != 1 {
            return None;
        }
        let line = self.analysis.line_starts.partition_point(|at| *at <= s.range.start).checked_sub(1)?;
        let start = self.analysis.line_starts[line];
        self.doc.line(line).get(s.open.end - start..s.close.start - start)
    }

    /// The marks hidden on a line, in the line's bytes, by the mode and
    /// where the caret is.
    pub fn hidden_on(&self, line: usize) -> Vec<Range<usize>> {
        let info = &self.analysis.lines[line];
        let in_table = matches!(info.kind, LineKind::TableFirst(_) | LineKind::TableRow(_));
        // A cell is a line of its own: the row's bars never show.
        let on_line = self.on_line(line) && !in_table;
        let start = self.analysis.line_starts[line];
        let mut hidden = Vec::new();
        if !on_line {
            hidden.extend(info.marks.iter().cloned());
        }
        // The indent the blocks around the line take is never drawn.
        if !info.lead.is_empty() {
            hidden.push(info.lead.clone());
        }
        if let Some(m) = &info.list {
            hidden.push(0..m.marker.end);
        } else if info.quote_depth > 0 && !on_line {
            // The quote's marks are in `marks`; the room before them goes too.
            if let Some(first) = info.marks.first() {
                hidden.push(0..first.start);
            }
        }
        for &ix in &self.analysis.line_spans[line] {
            let s = &self.analysis.spans[ix];
            // A picture is not drawn: it shows as it is written.
            if matches!(s.kind, SpanKind::Image(_)) {
                continue;
            }
            let inclusive = !matches!(s.kind, SpanKind::Link(_) | SpanKind::Break);
            if self.touches(&s.range, inclusive) {
                continue;
            }
            for r in [&s.open, &s.close] {
                let (a, b) = (r.start.max(start), r.end.min(start + self.doc.line(line).len()));
                if a < b {
                    hidden.push(a - start..b - start);
                }
            }
        }
        hidden
    }

    fn block_revealed(&self, first: usize, last: usize) -> bool {
        self.sel_among(first, last)
    }

    /// Whether a line shows as it is written: a block's lines go together.
    fn revealed(&self, line: usize) -> bool {
        match &self.analysis.lines[line].kind {
            LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::Code => self.analysis.code_block_at(line).is_none_or(|b| self.block_revealed(b.first, b.last)),
            LineKind::TableFirst(_) | LineKind::TableRow(_) => false,
            _ => self.on_line(line),
        }
    }

    fn issues_on(&self, line: usize) -> &'a [Issue] {
        let from = self.analysis.line_starts[line];
        let to = from + self.doc.line(line).len();
        let a = self.issues.partition_point(|i| i.range.end <= from);
        let b = self.issues.partition_point(|i| i.range.start < to.max(from + 1));
        self.issues.get(a..b.max(a)).unwrap_or(&[])
    }

    /// The host's styles that touch a line.
    fn marks_on(&self, line: usize) -> impl Iterator<Item = &'a (Range<usize>, Mark)> {
        let from = self.analysis.line_starts[line];
        let to = from + self.doc.line(line).len();
        self.marks.iter().filter(move |(r, _)| r.start < to && r.end > from)
    }

    pub fn look_key(&self) -> u64 {
        let mut h = Keys::new();
        let look = self.look;
        look.text_family.hash(&mut h);
        look.mono_family.hash(&mut h);
        look.inline_family.hash(&mut h);
        look.ui_family.hash(&mut h);
        look.text_fallbacks.hash(&mut h);
        look.mono_fallbacks.hash(&mut h);
        look.text_px.to_bits().hash(&mut h);
        look.k.to_bits().hash(&mut h);
        look.mono_px.to_bits().hash(&mut h);
        look.line_px.to_bits().hash(&mut h);
        look.strong.0.to_bits().hash(&mut h);
        look.colors.hash(&mut h);
        (std::sync::Arc::as_ptr(&look.syntax) as usize).hash(&mut h);
        (self.mode as u8).hash(&mut h);
        h.finish()
    }

    /// What a layout reads, as one key: the text's reading, the
    /// selection, the look and the width, and what the host lays over the
    /// text (marks, issues, pieces, a table's columns held in a drag).
    fn inputs_key(&self, look_key: u64, width: f32) -> u64 {
        let mut h = Keys::new();
        (self.version, self.doc.revision, look_key, width.to_bits(), self.sel, self.others, self.quiet, self.maths).hash(&mut h);
        for i in self.issues {
            (&i.range, i.kind == Kind::Spelling).hash(&mut h);
        }
        self.marks.hash(&mut h);
        for (first, last, tall) in self.pieces {
            (first, last, tall.to_bits()).hash(&mut h);
        }
        self.hold.map(|(first, cols)| (first, cols.iter().map(|c| c.to_bits()).collect::<Vec<_>>())).hash(&mut h);
        h.finish()
    }

    /// The whole text laid out at `width`, line by line, each only when
    /// its key changed. The tops and the total follow.
    pub fn lay_out_note(&self, cache: &mut Cache, width: f32, window: &mut Window) {
        self.lay_out_in(cache, width, None, window);
    }

    /// The same, in haste where the text is drawn while it is laid out.
    pub fn lay_out_in(&self, cache: &mut Cache, width: f32, haste: Option<Haste>, window: &mut Window) {
        let look_key = self.look_key();
        let n = self.doc.line_count();
        // Nothing a layout reads has changed: the layout stands. It is
        // asked for at every frame the editor is drawn, and more than once
        // in one.
        let read = self.inputs_key(look_key, width);
        if cache.read == Some(read) {
            self.lay_rough(cache, width, haste, window);
            return;
        }

        cache.read = Some(read);
        // What a cell asks goes by the faces and sizes, not by the width.
        if cache.look_key != look_key {
            cache.asks.clear();
        }
        if cache.width != width || cache.look_key != look_key {
            match haste.is_some() && cache.entries.len() == n {
                true => self.guess(cache, width),
                false => {
                    cache.entries.clear();
                    cache.rough = 0;
                }
            }
            cache.width = width;
            cache.look_key = look_key;
            cache.line_px = self.look.line_px;
        }
        // Lines come or go: a line's row is found by its key where the
        // line now stands elsewhere, so what is under an edit is not laid
        // out again.
        let moved: HashMap<u64, (f32, Rc<Row>)> = if cache.entries.len() != n { cache.entries.iter().filter(|e| e.key != ROUGH).map(|e| (e.key, (e.height, e.row.clone()))).collect() } else { HashMap::new() };
        cache.entries.truncate(n);
        self.color_code(cache);
        let near = haste.as_ref().map(|h| h.near.clone());
        self.make_grids(cache, width, near.as_ref(), window);
        cache.rough = 0;
        for line in 0..n {
            let piece = self.piece_on(line);
            if piece.is_none() && near.as_ref().is_some_and(|near| !near.contains(&line)) && cache.entries.get(line).is_some_and(|e| e.key == ROUGH) {
                cache.rough += 1;
                continue;
            }
            self.lay_line(cache, line, piece, width, &moved, window);
        }
        self.put_tops(cache);
        self.lay_rough(cache, width, haste, window);
    }

    /// Every row as tall as it is likely to be at another width and size, for its
    /// lines to be laid out as they come to be looked at.
    fn guess(&self, cache: &mut Cache, width: f32) {
        let (line, k) = (cache.line_px.max(1.), self.look.line_px / cache.line_px.max(1.));
        // A line of words breaks where it did when its room grows with them.
        let by = k * cache.width / width.max(1.);
        for e in &mut cache.entries {
            e.key = ROUGH;
            e.height *= if e.height < line * 1.5 { k } else { k * by };
        }
    }

    /// Lines still to be laid out are, those by what is in sight first, for as long
    /// as there is time in this frame; all of them where there is no haste.
    fn lay_rough(&self, cache: &mut Cache, width: f32, haste: Option<Haste>, window: &mut Window) {
        if cache.rough == 0 {
            return;
        }
        let n = cache.entries.len();
        let (near, budget) = haste.map_or((0..n, None), |h| (h.near.start.min(n)..h.near.end.min(n), Some(h.budget)));
        let since = std::time::Instant::now();
        let none = HashMap::new();
        let mut table = None;
        for line in near.clone().chain(near.end..n).chain((0..near.start).rev()) {
            if cache.entries[line].key != ROUGH {
                continue;
            }
            if budget.is_some_and(|b| since.elapsed() >= b) && !near.contains(&line) {
                break;
            }
            // Its columns first, which may still be another width's.
            if let LineKind::TableFirst(t) | LineKind::TableRow(t) = self.analysis.lines[line].kind {
                if table.replace(t) != Some(t) {
                    let mut was = std::mem::take(&mut cache.grids);
                    self.make_grid(cache, &self.analysis.tables[t], &mut was, false, width, window);
                    was.extend(std::mem::take(&mut cache.grids));
                    cache.grids = was;
                }
            }
            self.lay_line(cache, line, self.piece_on(line), width, &none, window);
            cache.rough -= 1;
            if cache.rough == 0 {
                break;
            }
        }
        self.put_tops(cache);
    }

    /// The lines about to be drawn are laid out, whatever the time: whether any of
    /// them was not.
    pub fn lay_seen(&self, cache: &mut Cache, lines: Range<usize>, window: &mut Window) -> bool {
        if cache.rough == 0 || cache.entries.get(lines.start..lines.end.min(cache.entries.len())).is_none_or(|all| all.iter().all(|e| e.key != ROUGH)) {
            return false;
        }
        let width = cache.width;
        self.lay_rough(cache, width, Some(Haste { near: lines, budget: std::time::Duration::ZERO }), window);
        true
    }

    fn put_tops(&self, cache: &mut Cache) {
        let mut y = 0.;
        cache.tops.clear();
        for e in &cache.entries {
            cache.tops.push(y);
            y += e.height;
        }
        cache.total = y;
    }

    /// The piece a line is in, whether it is its first, and how tall the piece is.
    fn piece_on(&self, line: usize) -> Option<(bool, f32)> {
        // In order, so the one a line may be in is the last that begins by it:
        // looked for from the first at every line, a text of two thousand
        // formulas took a quarter of its key here.
        self.pieces[..self.pieces.partition_point(|(f, ..)| *f <= line)].last().filter(|(_, l, _)| line <= *l).map(|(f, _, h)| (*f == line, *h))
    }

    /// One line's row, where what it is made from is another than it was.
    fn lay_line(&self, cache: &mut Cache, line: usize, piece: Option<(bool, f32)>, width: f32, moved: &HashMap<u64, (f32, Rc<Row>)>, window: &mut Window) {
        let hidden = self.hidden_on(line);
        let colors: Vec<(Range<usize>, Hsla)> = code_colors_of(self.analysis, cache, line).to_vec();
        let revealed = self.revealed(line);
        let text = self.doc.line(line);
        let info = &self.analysis.lines[line];
        let mut h = Keys::new();
        piece.map(|(first, tall)| (first, tall.to_bits())).hash(&mut h);
        text.hash(&mut h);
        for (r, c) in &colors {
            r.hash(&mut h);
            c.hash(&mut h);
        }
        hidden.hash(&mut h);
        info.kind.hash_key(&mut h);
        info.task_done.hash(&mut h);
        info.list_depth.hash(&mut h);
        info.quote_depth.hash(&mut h);
        info.quote_in.hash(&mut h);
        info.alert.hash(&mut h);
        info.lead.hash(&mut h);
        revealed.hash(&mut h);
        (line == 0).hash(&mut h);
        // Ranges by the line's own bytes, as the row is made from them:
        // by the whole text's, a letter typed changed the key of every
        // line under it.
        let start = self.analysis.line_starts[line];
        let local = |r: &Range<usize>| r.start.saturating_sub(start).min(text.len())..r.end.saturating_sub(start).min(text.len());
        for i in self.issues_on(line) {
            local(&i.range).hash(&mut h);
            (i.kind == Kind::Spelling).hash(&mut h);
            (self.quiet == Some(i.range.end)).hash(&mut h);
        }
        for (r, style) in self.marks_on(line) {
            local(r).hash(&mut h);
            style.hash(&mut h);
        }
        for &ix in &self.analysis.line_spans[line] {
            let s = &self.analysis.spans[ix];
            for r in [&s.range, &s.open, &s.close] {
                local(r).hash(&mut h);
            }
            if s.kind == SpanKind::Math && self.maths.is_some() {
                self.formula(s).is_some().hash(&mut h);
            }
            // Where a link by name leads is found after its words are drawn.
            if let SpanKind::Link(url) = &s.kind {
                url.starts_with("[[?").hash(&mut h);
            }
        }
        // A table's row, apart from its grid.
        let mut made_of = 0;
        if let LineKind::TableFirst(t) | LineKind::TableRow(t) = info.kind {
            // The grid it is laid out on, not the key of the table's
            // words: by that, a letter typed in one cell laid out
            // every row of its table again, their columns as before.
            let table = &self.analysis.tables[t];
            table.aligns.iter().for_each(|a| std::mem::discriminant(a).hash(&mut h));
            made_of = h.clone().finish();
            cache.grids.get(&table.first).map(|(_, g)| g.serial).hash(&mut h);
        }
        let key = h.finish().max(ROUGH + 1);
        let fresh = cache.entries.get(line).is_none_or(|e| e.key != key);
        let found = if fresh { moved.get(&key) } else { None };
        if let Some((height, row)) = found {
            let entry = Entry { key, height: *height, row: row.clone() };
            if line < cache.entries.len() {
                cache.entries[line] = entry;
            } else {
                cache.entries.push(entry);
            }
        } else if fresh {
            let row = match piece {
                // A piece's first line holds its height; the rest none.
                Some((true, tall)) => Row::Pad { lang: None, h: tall },
                Some((false, _)) => Row::Hidden,
                None => {
                    // The row that stood here, for a table's row on a
                    // new grid to keep its cells from.
                    let was = cache.entries.get(line).map(|e| e.row.clone());
                    self.lay_out(line, &hidden, &colors, revealed, width, &cache.grids, (made_of, was.as_deref()), window)
                }
            };
            let height = row.height();
            let entry = Entry { key, height, row: Rc::new(row) };
            if line < cache.entries.len() {
                cache.entries[line] = entry;
            } else {
                cache.entries.push(entry);
            }
        }
    }

    fn font(&self, family: &SharedString, weight: FontWeight, italic: bool) -> Font {
        let fallbacks = if *family == self.look.mono_family || self.look.inline_family.as_ref() == Some(family) { self.look.mono_fallbacks.clone() } else { self.look.text_fallbacks.clone() };
        Font { family: family.clone(), features: FontFeatures::default(), fallbacks, weight, style: if italic { FontStyle::Italic } else { FontStyle::Normal } }
    }

    /// Each code block's colors read again where its text changed: the
    /// toolkit's tree-sitter highlighter for the fence's language, with
    /// the inks the look's `syntax` names. A block with no language, or
    /// one the toolkit has no grammar for, keeps the plain ink, and so
    /// does one whose reading fails: the highlighter is a third party's,
    /// and runs where a panic is caught.
    fn color_code(&self, cache: &mut Cache) {
        use gpui_component::highlighter::SyntaxHighlighter;
        // Each block's colors carried to where it stands now, found by its
        // first line or, where lines came or went above it, by its text's
        // key; read again only where its text changed.
        let mut was = std::mem::take(&mut cache.code_colors);
        for b in &self.analysis.code_blocks {
            if b.lang.is_empty() || b.markup.is_some() || cache.waits.contains(&b.lang) {
                continue;
            }
            let last = if b.closed { b.last.saturating_sub(1) } else { b.last };
            let lines: Vec<&str> = (b.first + 1..=last).filter(|&l| l < self.doc.line_count()).map(|l| self.doc.line(l)).collect();
            let code = lines.join("\n");
            let mut h = Keys::new();
            b.lang.hash(&mut h);
            code.hash(&mut h);
            (std::sync::Arc::as_ptr(&self.look.syntax) as usize).hash(&mut h);
            let key = h.finish();
            let kept = match was.get(&b.first) {
                Some((k, _)) if *k == key => was.remove(&b.first),
                _ => was.iter().find(|(_, (k, _))| *k == key).map(|(f, _)| *f).and_then(|f| was.remove(&f)),
            };
            if let Some(kept) = kept {
                cache.code_colors.insert(b.first, kept);
                continue;
            }
            let syntax = self.look.syntax.clone();
            let highlighters = &mut cache.highlighters;
            let read = catch_unwind(AssertUnwindSafe(|| {
                let hl = highlighters.entry(b.lang.clone()).or_insert_with(|| SyntaxHighlighter::new(&b.lang));
                let rope = ropey::Rope::from_str(&code);
                hl.update(None, &rope, None);
                hl.styles(&(0..code.len()), syntax.as_ref())
            }));
            let Ok(styled) = read else {
                // What a panic left of it is not read again.
                cache.highlighters.remove(&b.lang);
                cache.code_colors.insert(b.first, (key, vec![Vec::new(); lines.len()]));
                continue;
            };
            // The block's bytes to each line's own.
            let mut per_line: Vec<Vec<(Range<usize>, Hsla)>> = vec![Vec::new(); lines.len()];
            let mut starts = Vec::with_capacity(lines.len());
            let mut at = 0;
            for l in &lines {
                starts.push(at);
                at += l.len() + 1;
            }
            for (range, style) in styled {
                let Some(color) = style.color else { continue };
                for (ix, l) in lines.iter().enumerate() {
                    let (ls, le) = (starts[ix], starts[ix] + l.len());
                    let (a, bb) = (range.start.max(ls), range.end.min(le));
                    if a < bb {
                        per_line[ix].push((a - ls..bb - ls, color));
                    }
                }
            }
            cache.code_colors.insert(b.first, (key, per_line));
        }
    }

    /// Each byte's style on a line, and where its links lead.
    fn styled(&self, line: usize, base_weight: FontWeight, mono_line: bool, muted_line: bool, colors: &[(Range<usize>, Hsla)]) -> (Vec<St>, Vec<(Range<usize>, Target)>) {
        let info = &self.analysis.lines[line];
        let text = self.doc.line(line);
        let inks = &self.look.colors;
        let dark = inks.dark;
        let muted = inks.muted;
        let ink = inks.ink;
        let link = inks.link;
        let base = St { weight: base_weight, italic: false, strike: info.task_done, mono: mono_line, inline: false, color: if muted_line || info.task_done { muted } else { ink }, chip: None, underline: None, wavy: None, raise: 0 };
        let mut styles = vec![base; text.len()];
        let paint = |styles: &mut Vec<St>, r: Range<usize>, f: &dyn Fn(&mut St)| {
            for s in styles.iter_mut().take(r.end.min(text.len())).skip(r.start.min(text.len())) {
                f(s);
            }
        };
        // Code's own colors, from its language's grammar.
        for (r, c) in colors {
            paint(&mut styles, r.clone(), &|s| s.color = *c);
        }
        // Marks shown are quiet.
        for m in &info.marks {
            paint(&mut styles, m.clone(), &|s| {
                s.color = muted;
                s.weight = FontWeight::NORMAL;
            });
        }
        if let Some(m) = &info.list {
            paint(&mut styles, 0..m.marker.end, &|s| {
                s.color = muted;
                s.strike = false;
            });
        }
        let start = self.analysis.line_starts[line];
        let local = |r: &Range<usize>| r.start.saturating_sub(start).min(text.len())..r.end.saturating_sub(start).min(text.len());
        let chip_bg = inks.accent.opacity(if dark { 0.16 } else { 0.10 });
        let highlight_bg = inks.highlight.opacity(if dark { 0.35 } else { 0.4 });
        let mut links: Vec<(Range<usize>, Target)> = Vec::new();
        let mut spans: Vec<&markdown::Span> = self.analysis.line_spans[line].iter().map(|&ix| &self.analysis.spans[ix]).collect();
        // The outer first, so an inner span paints over it.
        spans.sort_by_key(|s| std::cmp::Reverse(s.range.len()));
        for s in spans {
            let inner = local(&s.inner());
            let (open, close) = (local(&s.open), local(&s.close));
            let marks_muted = |st: &mut St| {
                st.color = muted;
                st.weight = base_weight;
                st.italic = false;
            };
            match &s.kind {
                SpanKind::Strong => paint(&mut styles, inner.clone(), &|st| st.weight = self.look.strong),
                SpanKind::Em => paint(&mut styles, inner.clone(), &|st| st.italic = true),
                SpanKind::Strike => paint(&mut styles, inner.clone(), &|st| {
                    st.strike = true;
                    st.color = muted;
                }),
                SpanKind::Code => paint(&mut styles, inner.clone(), &|st| {
                    st.mono = true;
                    st.color = link;
                    st.chip = Some(chip_bg);
                }),
                // Drawn, it has the ink of the words it is among.
                SpanKind::Math if self.formula(s).is_some() => {}
                SpanKind::Math => paint(&mut styles, inner.clone(), &|st| {
                    st.mono = true;
                    st.color = link;
                }),
                SpanKind::Highlight => paint(&mut styles, inner.clone(), &|st| st.chip = Some(highlight_bg)),
                SpanKind::Link(url) => {
                    // A note still to be made, quieter than one that is there.
                    let gone = super::markdown::wiki_of(url).is_some_and(|(_, leads)| !leads);
                    paint(&mut styles, inner.clone(), &|st| {
                        st.color = if gone { link.opacity(0.55) } else { link };
                        st.underline = (!gone).then(|| link.opacity(0.5));
                    });
                    links.push((inner.clone(), Target::Link(url.clone())));
                }
                // A picture's words, as they stand among its marks: it
                // leads nowhere and nothing of it hides.
                SpanKind::Image(_) => paint(&mut styles, inner.clone(), &|st| {
                    st.color = link;
                    st.italic = true;
                }),
                SpanKind::Footnote if !s.open.is_empty() => paint(&mut styles, local(&s.range), &|st| st.italic = true),
                SpanKind::Footnote => paint(&mut styles, local(&s.range), &|st| st.color = link),
                SpanKind::Underline => paint(&mut styles, inner.clone(), &|st| st.underline = Some(st.color)),
                SpanKind::Sub => paint(&mut styles, inner.clone(), &|st| st.raise = -1),
                SpanKind::Sup => paint(&mut styles, inner.clone(), &|st| st.raise = 1),
                SpanKind::Small => paint(&mut styles, inner.clone(), &|st| st.color = muted),
                SpanKind::Color(color, wash) => paint(&mut styles, inner.clone(), &|st| {
                    if let Some(c) = color {
                        st.color = ink_of(*c);
                    }
                    if let Some(w) = wash {
                        st.chip = Some(ink_of(*w).opacity(0.5));
                    }
                }),
                SpanKind::Source => paint(&mut styles, local(&s.range), &|st| {
                    st.mono = true;
                    st.color = muted;
                }),
                SpanKind::Break | SpanKind::Quiet => paint(&mut styles, local(&s.range), &|st| {
                    st.mono = true;
                    st.color = muted;
                }),
            }
            paint(&mut styles, open, &marks_muted);
            paint(&mut styles, close, &marks_muted);
        }
        // The host's styles, over the editor's own.
        for (r, mark) in self.marks_on(line) {
            let (style, mark) = (mark.style, *mark);
            paint(&mut styles, local(r), &|st| {
                if mark.mono || mark.code {
                    st.mono = true;
                }
                if mark.code {
                    st.color = link;
                    st.chip = Some(chip_bg);
                }
                if let Some(c) = style.color {
                    st.color = c;
                }
                if let Some(w) = style.font_weight {
                    st.weight = w;
                }
                if let Some(s) = style.font_style {
                    st.italic = s != FontStyle::Normal;
                }
                if let Some(bg) = style.background_color {
                    st.chip = Some(bg);
                }
                if let Some(u) = style.underline {
                    st.underline = Some(u.color.unwrap_or(st.color));
                }
                if style.strikethrough.is_some() {
                    st.strike = true;
                }
                if let Some(f) = style.fade_out {
                    st.color.fade_out(f);
                }
            });
        }
        for issue in self.issues_on(line) {
            if issue.kind == Kind::Spelling && self.quiet == Some(issue.range.end) {
                continue;
            }
            let color = if issue.kind == Kind::Spelling { inks.spelling } else { inks.grammar };
            paint(&mut styles, local(&issue.range), &|st| st.wavy = Some(color));
        }
        // Code among words, in a line that is not code, is in the cut.
        if !mono_line {
            for st in styles.iter_mut().filter(|st| st.mono) {
                st.inline = true;
            }
        }
        (styles, links)
    }

    /// Where a run of a line breaks at each `<br>` that does not show.
    fn para_ranges(&self, line: usize, range: Range<usize>, hidden: &[Range<usize>]) -> Vec<Range<usize>> {
        let start = self.analysis.line_starts[line];
        let mut out = Vec::new();
        let mut at = range.start;
        for &ix in &self.analysis.line_spans[line] {
            let s = &self.analysis.spans[ix];
            if s.kind != SpanKind::Break || s.range.start < start + range.start || s.range.end > start + range.end {
                continue;
            }
            let (a, b) = (s.range.start - start, s.range.end - start);
            if hidden.iter().any(|h| h.start <= a && b <= h.end) {
                out.push(at..a);
                at = b;
            }
        }
        out.push(at..range.end);
        out
    }

    /// The words of a run of a line in a box of `wrap` wide.
    #[allow(clippy::too_many_arguments)]
    fn flow(&self, line: usize, range: Range<usize>, styles: &[St], links: &[(Range<usize>, Target)], hidden: &[Range<usize>], font_px: f32, line_h: f32, wrap: f32, align: TextAlign, ink: Hsla, window: &mut Window) -> Flow {
        let text = self.doc.line(line);
        let mut paras = Vec::new();
        let mut top = 0.;
        let pads = self.code_pads(line, hidden);
        let start = self.analysis.line_starts[line];
        let maths: Vec<(Range<usize>, Arc<Formula>)> = match self.maths {
            Some(_) => self.analysis.line_spans[line].iter().map(|&ix| &self.analysis.spans[ix]).filter_map(|s| Some((s.range.start.checked_sub(start)?..s.range.end - start, self.formula(s)?))).filter(|(r, _)| range.start <= r.start && r.end <= range.end).collect(),
            None => Vec::new(),
        };
        // One taller than the line has room for makes the lines so much taller.
        let line_h = if maths.is_empty() { line_h } else { self.formula_line(&maths, font_px, line_h, window) };
        // Most lines are of one style, and are not looked through byte by byte:
        // one with marks of its own (a heading's, a quote's) has theirs besides.
        let info = &self.analysis.lines[line];
        let plain = self.analysis.line_spans[line].is_empty() && info.kind != LineKind::Code && info.marks.is_empty() && info.list.is_none() && self.issues_on(line).is_empty() && self.marks_on(line).next().is_none();
        for r in self.para_ranges(line, range, hidden) {
            let mut out: Vec<Range<usize>> = hidden.to_vec();
            out.push(0..r.start);
            out.push(r.end..text.len());
            // A hidden backtick stands as the room around code's plate,
            // and is no longer hidden.
            let pads: Vec<&(usize, &str)> = pads.iter().filter(|(at, _)| r.contains(at)).collect();
            for (at, _) in &pads {
                out = out.into_iter().flat_map(|h| if h.contains(at) { vec![h.start..*at, at + 1..h.end] } else { vec![h] }).filter(|h| h.start < h.end).collect();
            }
            // A formula stands as the room it takes, its dollars with it.
            let maths: Vec<&(Range<usize>, Arc<Formula>)> = maths.iter().filter(|(m, _)| r.start <= m.start && m.end <= r.end).collect();
            for (m, _) in &maths {
                out = out.into_iter().flat_map(|h| [h.start..h.end.min(m.start), h.start.max(m.end)..h.end]).filter(|h| h.start < h.end).collect();
            }
            let mut swaps = raised_chars(text, r.clone(), styles, &out);
            swaps.retain(|(s, _)| !maths.iter().any(|(m, _)| m.start < s.end && s.start < m.end));
            swaps.extend(maths.iter().map(|(m, f)| (m.clone(), formula_room(f, m.len()))));
            // Code that begins or ends the paragraph stands at its edge,
            // as a letter would: its backtick there is the plate's padding
            // alone, with no margin outside it. A line a wrap begins is
            // gpui's line wrapper's, which leaves the margin at the end of
            // the line before.
            let edge = |at: usize| covered(&out, 0..at) || covered(&out, at + 1..text.len());
            swaps.extend(pads.iter().map(|(at, with)| (*at..at + 1, if *with == PADS && edge(*at) { PAD.to_string() } else { with.to_string() })));
            swaps.sort_by_key(|(r, _)| r.start);
            swaps.dedup_by(|b, a| b.0.start < a.0.end);
            let shown = Shown::with(text, &out, &swaps);
            let mut runs: Vec<TextRun> = Vec::new();
            let mut chips: Vec<(Range<usize>, Hsla)> = Vec::new();
            let mut set: Vec<(Range<usize>, Arc<Formula>, Hsla)> = Vec::new();
            for &(d, s, len, out_len) in &shown.pieces {
                if let Some((_, f)) = maths.iter().find(|(m, _)| m.start == s && m.len() == len) {
                    // Its first letter's, past the dollar, which has a mark's ink.
                    let st = styles[(s + 1).min(styles.len() - 1)];
                    let font = Font { family: crate::fonts::math_family(), features: FontFeatures::default(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
                    runs.push(TextRun { len: out_len, font, color: st.color, background_color: None, underline: st.underline.map(|c| UnderlineStyle { thickness: px(1.), color: Some(c), wavy: false }), strikethrough: st.strike.then(|| StrikethroughStyle { thickness: px(1.), color: Some(st.color) }) });
                    if let Some(c) = st.chip {
                        chips.push((d..d + out_len, c));
                    }
                    set.push((d..d + out_len, f.clone(), st.color));
                    continue;
                }
                let mut at = s;
                while at < s + len {
                    let Some(&st) = styles.get(at) else { break };
                    let mut end = at + 1;
                    // A run ends where the style changes, and only at a
                    // character's start: a style from outside (a mark of
                    // the host's, a spelling mark carried over an edit)
                    // may begin or end inside one.
                    if plain {
                        end = s + len;
                    }
                    while end < s + len && (styles.get(end) == Some(&st) || !text.is_char_boundary(end)) {
                        end += 1;
                    }
                    let family = match (st.inline, &self.look.inline_family) {
                        (true, Some(cut)) => cut,
                        _ if st.mono => &self.look.mono_family,
                        _ => &self.look.text_family,
                    };
                    let underline = match (st.wavy, st.underline) {
                        (Some(c), _) => Some(UnderlineStyle { thickness: px(1.), color: Some(c), wavy: true }),
                        (None, Some(c)) => Some(UnderlineStyle { thickness: px(1.), color: Some(c), wavy: false }),
                        _ => None,
                    };
                    let swapped = len != out_len;
                    if swapped {
                        end = s + len;
                    }
                    runs.push(TextRun { len: if swapped { out_len } else { end - at }, font: self.font(family, st.weight, st.italic), color: st.color, background_color: None, underline, strikethrough: st.strike.then(|| StrikethroughStyle { thickness: px(1.), color: Some(st.color) }) });
                    if let Some(c) = st.chip {
                        let dr = if swapped { d..d + out_len } else { d + (at - s)..d + (end - s) };
                        match chips.last_mut() {
                            Some((r, col)) if r.end == dr.start && *col == c => r.end = dr.end,
                            _ => chips.push((dr, c)),
                        }
                    }
                    at = end;
                }
            }
            let shown_links: Vec<(Range<usize>, Target)> = links
                .iter()
                .filter_map(|(l, t)| {
                    let (a, b) = (shown.to_shown(l.start.max(r.start)), shown.to_shown(l.end.min(r.end)));
                    (a < b).then(|| (a..b, t.clone()))
                })
                .collect();
            let mut lines = window.text_system().shape_text(SharedString::from(shown.text.clone()), px(font_px), &runs, Some(px(wrap)), None).unwrap_or_default();
            let wrapped = lines.pop().unwrap_or_else(|| {
                let run = TextRun { len: 1, font: self.font(&self.look.text_family, FontWeight::NORMAL, false), color: ink, background_color: None, underline: None, strikethrough: None };
                window.text_system().shape_text(" ".into(), px(font_px), &[run], None, None).ok().and_then(|mut v| v.pop()).unwrap_or_default()
            });
            let mut para = Para { from: r.start, to: r.end, shown, line: wrapped, top, rows_x: Vec::new(), links: shown_links, chips, maths: set };
            if align != TextAlign::Left {
                let len = para.line.len();
                para.rows_x = text_boxes(&para.line, 0..len, line_h, point(px(0.), px(0.)))
                    .iter()
                    .map(|b| match align {
                        TextAlign::Center => (wrap - f32::from(b.size.width)) / 2.,
                        _ => wrap - f32::from(b.size.width),
                    })
                    .collect();
            }
            top += para.rows() as f32 * line_h;
            paras.push(para);
        }
        // A plate reaches past its code by one narrow space, the inner of
        // the two each end has (`code_pads`).
        // It is asked of the face where there is a plate, and few lines have one.
        let pad = if paras.iter().all(|p| p.chips.is_empty()) {
            2.
        } else {
            let font = self.font(&self.look.text_family, FontWeight::NORMAL, false);
            window.text_system().advance(window.text_system().resolve_font(&font), px(font_px), CODE_PAD).map_or(2., |s| f32::from(s.width))
        };
        Flow { paras, line_h, caret_h: Rhythm::caret(font_px, line_h), height: top, width: wrap, align, pad }
    }

    /// The line's height that has room for formulas among words so large.
    fn formula_line(&self, maths: &[(Range<usize>, Arc<Formula>)], font_px: f32, line_h: f32, window: &mut Window) -> f32 {
        let text = window.text_system();
        let font = text.resolve_font(&self.font(&self.look.text_family, FontWeight::NORMAL, false));
        let (up, down) = (f32::from(text.ascent(font, px(font_px))), f32::from(text.descent(font, px(font_px))).abs());
        let scale = font_px * crate::prose::MATH_SCALE;
        let spare = (line_h - up - down) / 2.;
        let over = maths.iter().map(|(_, f)| (scale * f.baseline - up - spare).max(scale * (f.height - f.baseline) - down - spare)).fold(0., f32::max);
        line_h + (over.max(0.) * 2.).ceil()
    }

    /// Where on a line code among words has room around its plate, as
    /// the reading view gives it (`CODE_PAD`, the vendored toolkit's
    /// `style.rs`): by the line's bytes, what is drawn there in place of
    /// the one byte. A code span's backticks, while they are hidden, stand
    /// as two narrow spaces each, the plate's padding and its margin; and
    /// a space beside code the view marks (a command, a file named) has a
    /// narrow one beside it, toward the code.
    fn code_pads(&self, line: usize, hidden: &[Range<usize>]) -> Vec<(usize, &'static str)> {
        let text = self.doc.line(line);
        let start = self.analysis.line_starts[line];
        let local = |r: &Range<usize>| r.start.saturating_sub(start).min(text.len())..r.end.saturating_sub(start).min(text.len());
        let hid = |r: &Range<usize>| !r.is_empty() && hidden.iter().any(|h| h.start <= r.start && r.end <= h.end);
        let mut pads = Vec::new();
        for &ix in &self.analysis.line_spans[line] {
            let s = &self.analysis.spans[ix];
            if s.kind != SpanKind::Code {
                continue;
            }
            for mark in [local(&s.open), local(&s.close)] {
                if hid(&mark) {
                    pads.push((mark.start, PADS));
                }
            }
        }
        for (r, mark) in self.marks_on(line) {
            if !mark.code {
                continue;
            }
            let r = local(r);
            if r.start > 0 && text.as_bytes()[r.start - 1] == b' ' && !hidden.iter().any(|h| h.contains(&(r.start - 1))) {
                pads.push((r.start - 1, SPACE_PAD));
            }
            if text.as_bytes().get(r.end) == Some(&b' ') && !hidden.iter().any(|h| h.contains(&r.end)) {
                pads.push((r.end, PAD_SPACE));
            }
        }
        pads.sort();
        pads.dedup_by_key(|(at, _)| *at);
        pads
    }

    /// One line laid out: its words with the hidden marks taken out, in
    /// runs of the faces and inks its spans ask for, and its widgets.
    #[allow(clippy::too_many_arguments)]
    fn lay_out(&self, line: usize, hidden: &[Range<usize>], colors: &[(Range<usize>, Hsla)], revealed: bool, width: f32, grids: &HashMap<usize, (u64, Rc<Grid>)>, was: (u64, Option<&Row>), window: &mut Window) -> Row {
        let info = &self.analysis.lines[line];
        let rhythm = self.rhythm;
        let px_text = self.look.text_px;
        let muted = self.look.colors.muted;

        // What stands in place of the line, when the caret is away.
        if let LineKind::TableFirst(t) | LineKind::TableRow(t) = &info.kind {
            let table = &self.analysis.tables[*t];
            let (Some(row), Some((_, grid))) = (table.row_of(line), grids.get(&table.first)) else { return Row::Hidden };
            return self.table_row(table, row, grid.clone(), hidden, was, window);
        }
        if !revealed {
            match &info.kind {
                LineKind::FenceOpen(lang) => {
                    // The language's mark at the plate's top right: its icon
                    // in its color and its name.
                    let lang = (!lang.is_empty()).then(|| {
                        let mark = super::langs::of(lang);
                        let font = Font { family: self.look.ui_family.clone(), features: FontFeatures::default(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
                        let run = TextRun { len: mark.name.len(), font, color: muted, background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(SharedString::from(mark.name.clone()), px(self.by(super::editor::MARK_PX)), &[run], None);
                        (line, mark.icon, gpui::rgb(mark.rgb).into())
                    });
                    return Row::Pad { lang, h: rhythm.code_line };
                }
                LineKind::FenceClose => return Row::Pad { lang: None, h: rhythm.code_line },
                LineKind::SetextUnderline => return Row::Pad { lang: None, h: rhythm.line },
                LineKind::Rule => return Row::Rule { inset: self.inset_of(info), line_h: rhythm.line },
                _ => {}
            }
        }
        // The size, weight and line of the words.
        let (font_px, base_weight, line_h, top_pad) = match &info.kind {
            LineKind::Heading(level) => {
                let (size, line_h, above) = rhythm.heading(self.look, *level);
                let weight = if *level == 1 { FontWeight::BOLD } else { FontWeight::SEMIBOLD };
                (size, weight, line_h, if line == 0 { 0. } else { above })
            }
            LineKind::Code | LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Html | LineKind::Source | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::TableFirst(_) | LineKind::TableRow(_) => (self.look.mono_px, FontWeight::NORMAL, rhythm.code_line, 0.),
            _ => (px_text, FontWeight::NORMAL, rhythm.line, 0.),
        };
        // A block of HTML shows as it is written, as code does.
        let mono_line = matches!(info.kind, LineKind::Code | LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Html | LineKind::Source | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::TableFirst(_) | LineKind::TableRow(_));
        let muted_line = matches!(info.kind, LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Html | LineKind::Source | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::SetextUnderline);
        let (styles, links) = self.styled(line, base_weight, mono_line, muted_line, colors);

        let inset = self.inset_of(info);
        let on_plate = matches!(info.kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose);
        let wrap = (width - inset - if on_plate { self.by(PLATE_X) } else { 0. }).max(40.);
        let len = self.doc.line(line).len();
        let flow = self.flow(line, 0..len, &styles, &links, hidden, font_px, line_h, wrap, TextAlign::Left, self.look.colors.ink, window);
        // With a tall formula in it, by the line as it came out.
        let widgets = self.widgets(line, top_pad, flow.line_h, window);
        Row::Text(TextRow { flow, inset, top_pad, widgets })
    }

    /// The widgets beside a line's words.
    fn widgets(&self, line: usize, top_pad: f32, line_h: f32, window: &mut Window) -> Vec<Widget> {
        let info = &self.analysis.lines[line];
        let text = self.doc.line(line);
        let px_text = self.look.text_px;
        let muted = self.look.colors.muted;
        let mut widgets = Vec::new();
        if let Some(m) = &info.list {
            let depth = m.depth as f32;
            // By the item's words, not by code a fence on its line sets in.
            let inset = self.column_of(info);
            let x_mark = inset - self.by(LIST_INDENT) * 0.5;
            match m.kind {
                // A hairline in the quiet ink, as the conversation's, shorter
                // below the first level.
                ListKind::Bullet => {
                    let rem = f32::from(window.rem_size());
                    let long = if m.depth == 0 { BULLET_LONG.0 } else { BULLET_LONG.1 };
                    widgets.push(Widget::Bullet { x: inset - self.by(BULLET_IN * rem), y: top_pad + line_h * BULLET_Y, w: self.by(long * rem) });
                }
                ListKind::Ordered(n) => {
                    // The number as it is written. Typst's `+` and LaTeX's
                    // `\item` have none, and are counted.
                    let written = text.get(m.marker.start..m.marker.end).unwrap_or("").trim();
                    let number = if written.starts_with(|c: char| c.is_ascii_digit()) { written.to_string() } else { format!("{n}.") };
                    let run = TextRun { len: number.len(), font: self.font(&self.look.text_family, FontWeight::NORMAL, false), color: muted, background_color: None, underline: None, strikethrough: None };
                    let shaped = window.text_system().shape_line(number.into(), px(px_text), &[run], None);
                    let x = inset - self.by(6.) - f32::from(shaped.width());
                    widgets.push(Widget::Number { line: shaped, x, y: top_pad });
                }
                ListKind::Task(done) => {
                    let side = (px_text * 0.95).round();
                    let bounds = Bounds::new(point(px(x_mark - side / 2.), px(top_pad + (line_h - side) / 2.)), size(px(side), px(side)));
                    widgets.push(Widget::Task { bounds, done });
                }
            }
            for d in 0..depth as usize {
                widgets.push(Widget::Guide { x: self.guide_x(info, d) });
            }
        } else if info.list_depth > 0 && info.kind != LineKind::Blank {
            for d in 0..info.list_depth {
                widgets.push(Widget::Guide { x: self.guide_x(info, d) });
            }
        }
        for d in 0..info.quote_depth {
            let lists = info.quote_in.get(d).copied().unwrap_or(0).min(info.list_depth);
            widgets.push(Widget::Bar { x: self.by(QUOTE_INDENT) * d as f32 + self.by(LIST_INDENT) * lists as f32 + self.by(2.), color: info.alert });
        }
        widgets
    }

    /// Where the guide of a list's level stands: in by the quotes that are
    /// around that level.
    fn guide_x(&self, info: &markdown::LineInfo, level: usize) -> f32 {
        let quotes = info.quote_in.iter().filter(|lists| **lists <= level).count();
        self.by(QUOTE_INDENT) * quotes as f32 + self.by(LIST_INDENT) * (level as f32 + 0.5)
    }

    /// Where a line's words begin: in by its quotes and its list levels.
    pub fn base_inset(&self, info: &markdown::LineInfo) -> f32 {
        self.by(QUOTE_INDENT) * info.quote_depth as f32
    }

    /// Where the words of a line's block begin: in by its quotes and its
    /// list levels. A code block's plate starts here, so one in a list
    /// item stands under the item's words.
    pub fn column_of(&self, info: &markdown::LineInfo) -> f32 {
        let base = self.base_inset(info);
        match &info.list {
            Some(m) => base + self.by(LIST_INDENT) * (m.depth as f32 + 1.),
            None => base + self.by(LIST_INDENT) * info.list_depth as f32,
        }
    }

    /// Code and its fences stand in from the plate's edge.
    fn inset_of(&self, info: &markdown::LineInfo) -> f32 {
        let on_plate = matches!(info.kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose);
        self.column_of(info) + if on_plate { self.by(PLATE_X) } else { 0. }
    }

    // -- tables -------------------------------------------------------------

    /// Each table's columns made again where its words changed, as they
    /// stand with no caret near, so a cell's marks showing never moves
    /// the grid. As far as the room goes each column is as wide as its
    /// longest line asks; past that each keeps its longest word and the
    /// room left is shared by what the rest ask, as a browser sets a
    /// table, so a word is broken only where the room gives out. In haste a
    /// table none of whose rows is laid out keeps the grid it had till one is.
    fn make_grids(&self, cache: &mut Cache, width: f32, near: Option<&Range<usize>>, window: &mut Window) {
        // As the code's colors: carried by first line or by key.
        let mut was = std::mem::take(&mut cache.grids);
        for t in &self.analysis.tables {
            let late = near.is_some_and(|near| (t.last < near.start || near.end <= t.first) && cache.entries.get(t.first..=t.last).is_some_and(|all| all.iter().all(|e| e.key == ROUGH)));
            self.make_grid(cache, t, &mut was, late, width, window);
        }
        // What is kept of rows that are gone (each letter typed in a row
        // leaves the row as it was) is let go once it outgrows the rows
        // there are.
        let rows: usize = self.analysis.tables.iter().map(|t| t.cells.len()).sum();
        if cache.asks.len() > rows * 2 + 256 {
            let at_rest = Reader { sel: None, others: &[], ..*self };
            let live: std::collections::HashSet<u64> = self.analysis.tables.iter().flat_map(|t| (0..t.cells.len()).map(|ri| at_rest.asks_key(t, ri, &at_rest.hidden_on(t.line_of(ri))))).collect();
            cache.asks.retain(|key, _| live.contains(key));
        }
    }

    /// One table's, from what it `was`: the one it had, where it is `late`.
    fn make_grid(&self, cache: &mut Cache, t: &Table, was: &mut HashMap<usize, (u64, Rc<Grid>)>, late: bool, width: f32, window: &mut Window) {
        let mut h = Keys::new();
        width.to_bits().hash(&mut h);
        // Where it stands in its line, which its room goes by.
        self.inset_of(&self.analysis.lines[t.first]).to_bits().hash(&mut h);
        self.look.text_family.hash(&mut h);
        self.look.text_px.to_bits().hash(&mut h);
        t.rows.hash(&mut h);
        t.shares.iter().flatten().for_each(|s| s.to_bits().hash(&mut h));
        let held = self.hold.filter(|(first, _)| *first == t.first);
        held.iter().flat_map(|(_, c)| c).for_each(|c| c.to_bits().hash(&mut h));
        let key = h.finish();
        let kept = match was.get(&t.first) {
            Some((k, _)) if *k == key => was.remove(&t.first),
            _ => was.iter().find(|(_, (k, _))| *k == key).map(|(f, _)| *f).and_then(|f| was.remove(&f)),
        };
        if let Some(kept) = kept {
            cache.grids.insert(t.first, kept);
            return;
        }
        if let Some(old) = late.then(|| was.remove(&t.first)).flatten() {
            cache.grids.insert(t.first, old);
            return;
        }
        let room = (width - self.inset_of(&self.analysis.lines[t.first])).max(80.);
        let cols = match held {
            Some((_, c)) if c.len() == t.columns() => c.clone(),
            _ => self.columns_of(t, room, &mut cache.asks, window),
        };
        // The same columns in the same room, as after most letters
        // typed in a cell: the grid stands, and with it every row
        // laid out on it but the one typed in.
        if let Some((_, old)) = was.get(&t.first).filter(|(_, g)| g.cols == cols && g.room == room) {
            cache.grids.insert(t.first, (key, old.clone()));
            return;
        }
        let mut xs = Vec::with_capacity(cols.len());
        let mut x = 0.;
        for c in &cols {
            xs.push(x);
            x += c;
        }
        // Made again as its words change, it stays scrolled where it was.
        let slid = was.get(&t.first).map_or(0., |(_, g)| g.slide.get());
        cache.grid_serial += 1;
        let grid = Grid { cols, xs, width: x, room, slide: Cell::new(0.), serial: cache.grid_serial };
        grid.slide_to(slid);
        cache.grids.insert(t.first, (key, Rc::new(grid)));
    }

    /// The key of what a table's row asks at rest (`row_asks`): its line
    /// and what is read of it, in the line's own bytes, as a row's key is.
    fn asks_key(&self, t: &Table, ri: usize, hidden: &[Range<usize>]) -> u64 {
        let line = t.line_of(ri);
        let text = self.doc.line(line);
        let start = self.analysis.line_starts[line];
        let local = |r: &Range<usize>| r.start.saturating_sub(start).min(text.len())..r.end.saturating_sub(start).min(text.len());
        let mut h = Keys::new();
        text.hash(&mut h);
        (ri == 0 && !self.look.plain_head, t.columns(), self.rhythm.cell_px.to_bits()).hash(&mut h);
        t.cells.get(ri).hash(&mut h);
        hidden.hash(&mut h);
        for (r, style) in self.marks_on(line) {
            local(r).hash(&mut h);
            style.hash(&mut h);
        }
        for &ix in &self.analysis.line_spans[line] {
            let s = &self.analysis.spans[ix];
            for r in [&s.range, &s.open, &s.close] {
                local(r).hash(&mut h);
            }
        }
        h.finish()
    }

    /// What each cell of a table's row asks, set as it is drawn on one
    /// line however long: code is in its own face with its plate's room,
    /// wider than the words' face. Measured in the words' face, a column
    /// of file names came out narrower than its names, and each broke
    /// before its end. Kept by the row's key, so a letter typed in a
    /// table measures its own row and a new width measures none: setting
    /// a cell is shaping its words, the most of a table's layout.
    fn row_asks(&self, t: &Table, ri: usize, asks: &mut HashMap<u64, Rc<Vec<(f32, f32)>>>, window: &mut Window) -> Rc<Vec<(f32, f32)>> {
        let line = t.line_of(ri);
        let hidden = self.hidden_on(line);
        let key = self.asks_key(t, ri, &hidden);
        if let Some(kept) = asks.get(&key) {
            return kept.clone();
        }
        let weight = if ri == 0 && !self.look.plain_head { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        let (styles, links) = self.styled(line, weight, false, false, &[]);
        let n = t.columns();
        let mut row = vec![(0f32, 0f32); n];
        for (ci, spot) in t.cells[ri].iter().enumerate().take(n) {
            let flow = self.flow(line, spot.clone(), &styles, &links, &hidden, self.rhythm.cell_px, self.rhythm.cell_line, UNWRAPPED, TextAlign::Left, self.look.colors.ink, window);
            for para in &flow.paras {
                if para.shown.text.is_empty() {
                    continue;
                }
                let laid = &para.line.unwrapped_layout;
                row[ci].0 = row[ci].0.max(f32::from(laid.width));
                for word in unbroken(&para.shown.text) {
                    row[ci].1 = row[ci].1.max(f32::from(laid.x_for_index(word.end) - laid.x_for_index(word.start)));
                }
            }
        }
        let row = Rc::new(row);
        asks.insert(key, row.clone());
        row
    }

    fn columns_of(&self, t: &Table, room: f32, asks: &mut HashMap<u64, Rc<Vec<(f32, f32)>>>, window: &mut Window) -> Vec<f32> {
        let n = t.columns();
        let at_rest = Reader { sel: None, others: &[], ..*self };
        let (mut most, mut least) = (vec![0f32; n], vec![0f32; n]);
        for ri in 0..t.cells.len() {
            for (ci, (line, word)) in at_rest.row_asks(t, ri, asks, window).iter().enumerate().take(n) {
                most[ci] = most[ci].max(*line);
                least[ci] = least[ci].max(*word);
            }
        }
        let pad = self.by(CELL_X) * 2. + 1.;
        let narrow = self.by(LEAST_COLUMN);
        let most: Vec<f32> = most.iter().map(|w| (w + pad).max(narrow)).collect();
        let word: Vec<f32> = least.iter().zip(&most).map(|(w, m)| (w + pad).max(narrow).min(*m)).collect();
        // A person's shares are of the room, or of as much more as keeps
        // every column its longest word: then the table scrolls. A table
        // narrower than its room gives a column that asks for it more.
        if let Some(shares) = t.shares.as_ref().filter(|s| s.len() == n) {
            let total: f32 = shares.iter().sum::<f32>().max(1.);
            if total < 100. {
                return shares.iter().zip(&word).map(|(s, w)| (s / 100. * room).round().max(*w)).collect();
            }
            let across = shares.iter().zip(&word).map(|(s, w)| w / (s / total).max(0.01)).fold(room, f32::max);
            return shares.iter().map(|s| (s / total * across).round().max(narrow)).collect();
        }
        shared(&most, &floors(&most, &word, self.look.k), room)
    }

    /// A table's row on its grid. `was` is the key of what the row is
    /// made from but its grid, and the row that stood on its line: where
    /// that is this row on another grid (a column widened by a letter
    /// typed, or dragged), a cell whose column is as wide as it was is
    /// kept as it is, and only the others are set again.
    fn table_row(&self, t: &Table, row: usize, grid: Rc<Grid>, hidden: &[Range<usize>], was: (u64, Option<&Row>), window: &mut Window) -> Row {
        let line = t.line_of(row);
        let rhythm = self.rhythm;
        let weight = if row == 0 && !self.look.plain_head { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        let (made_of, was) = was;
        let was = match was {
            Some(Row::Table(r)) if r.made_of == made_of => Some(r),
            _ => None,
        };
        let mut styled = None;
        let spots: Vec<Range<usize>> = t.cells.get(row).cloned().unwrap_or_default();
        let mut cells = Vec::with_capacity(grid.cols.len());
        let mut tallest = rhythm.cell_line;
        for (ci, col) in grid.cols.iter().enumerate() {
            if let Some(kept) = was.filter(|r| r.grid.cols.get(ci) == Some(col)).and_then(|r| r.cells.get(ci)) {
                tallest = tallest.max(kept.height);
                cells.push(kept.clone());
                continue;
            }
            let (styles, links) = styled.get_or_insert_with(|| self.styled(line, weight, false, false, &[]));
            let range = spots.get(ci).cloned().unwrap_or_else(|| {
                let end = self.doc.line(line).len();
                end..end
            });
            let align = match t.aligns.get(ci) {
                Some(Align::Center) => TextAlign::Center,
                Some(Align::Right) => TextAlign::Right,
                _ => TextAlign::Left,
            };
            let wrap = (col - self.by(CELL_X) * 2.).max(10.);
            let flow = self.flow(line, range, styles, links, hidden, rhythm.cell_px, rhythm.cell_line, wrap, align, self.look.colors.ink, window);
            tallest = tallest.max(flow.height);
            cells.push(Rc::new(flow));
        }
        let inset = self.inset_of(&self.analysis.lines[line]);
        Row::Table(TableRow { grid, head: row == 0, cells, spots, height: tallest + rhythm.cell_y * 2., inset, cell_y: rhythm.cell_y, made_of })
    }
}

/// The room a formula takes among words. Never as many bytes as what it stands
/// for: a place inside it would be taken for one in the formula as written.
fn formula_room(f: &Formula, written: usize) -> String {
    static GLUE: std::sync::LazyLock<(f32, f32)> = std::sync::LazyLock::new(file_core::math::glue);
    let mut room = gpui_component::text::math_room(f.width * crate::prose::MATH_SCALE, *GLUE);
    if room.len() == written {
        room.insert(0, '\u{2060}');
    }
    room
}

/// What of a run stands raised or lowered and has a character of its own
/// for it: text has one size to a line, so `<sup>2</sup>` is drawn as `²`.
/// Hidden bytes are passed by, and a word with no such character stands
/// as it is.
fn raised_chars(text: &str, range: Range<usize>, styles: &[St], hidden: &[Range<usize>]) -> Vec<(Range<usize>, String)> {
    let Some(words) = text.get(range.clone()) else { return Vec::new() };
    let mut swaps = Vec::new();
    for (i, c) in words.char_indices() {
        let at = range.start + i;
        let raise = styles.get(at).map_or(0, |s| s.raise);
        if raise == 0 || hidden.iter().any(|h| h.contains(&at)) {
            continue;
        }
        if let Some(to) = raised(c, raise > 0) {
            swaps.push((at..at + c.len_utf8(), to.to_string()));
        }
    }
    swaps
}

/// A character's raised or lowered form, where Unicode has one.
fn raised(c: char, up: bool) -> Option<char> {
    const UP: &[(char, char)] = &[('0', '⁰'), ('1', '¹'), ('2', '²'), ('3', '³'), ('4', '⁴'), ('5', '⁵'), ('6', '⁶'), ('7', '⁷'), ('8', '⁸'), ('9', '⁹'), ('+', '⁺'), ('-', '⁻'), ('=', '⁼'), ('(', '⁽'), (')', '⁾'), ('a', 'ᵃ'), ('b', 'ᵇ'), ('c', 'ᶜ'), ('d', 'ᵈ'), ('e', 'ᵉ'), ('f', 'ᶠ'), ('g', 'ᵍ'), ('h', 'ʰ'), ('i', 'ⁱ'), ('j', 'ʲ'), ('k', 'ᵏ'), ('l', 'ˡ'), ('m', 'ᵐ'), ('n', 'ⁿ'), ('o', 'ᵒ'), ('p', 'ᵖ'), ('r', 'ʳ'), ('s', 'ˢ'), ('t', 'ᵗ'), ('u', 'ᵘ'), ('v', 'ᵛ'), ('w', 'ʷ'), ('x', 'ˣ'), ('y', 'ʸ'), ('z', 'ᶻ')];
    const DOWN: &[(char, char)] = &[('0', '₀'), ('1', '₁'), ('2', '₂'), ('3', '₃'), ('4', '₄'), ('5', '₅'), ('6', '₆'), ('7', '₇'), ('8', '₈'), ('9', '₉'), ('+', '₊'), ('-', '₋'), ('=', '₌'), ('(', '₍'), (')', '₎'), ('a', 'ₐ'), ('e', 'ₑ'), ('h', 'ₕ'), ('i', 'ᵢ'), ('j', 'ⱼ'), ('k', 'ₖ'), ('l', 'ₗ'), ('m', 'ₘ'), ('n', 'ₙ'), ('o', 'ₒ'), ('p', 'ₚ'), ('r', 'ᵣ'), ('s', 'ₛ'), ('t', 'ₜ'), ('u', 'ᵤ'), ('v', 'ᵥ'), ('x', 'ₓ')];
    (if up { UP } else { DOWN }).iter().find(|(from, _)| *from == c).map(|(_, to)| *to)
}

/// How narrow each column gives way to: about two lines of its longest
/// cell (`most`), held between `COLUMN_FLOOR`'s two, never under its
/// longest word (`word`) and never over what it asks.
pub fn floors(most: &[f32], word: &[f32], k: f32) -> Vec<f32> {
    most.iter().zip(word).map(|(m, w)| (m / 2.).clamp(COLUMN_FLOOR.0 * k, COLUMN_FLOOR.1 * k).max(*w).min(*m)).collect()
}

/// The widths of columns that want `most` and hold at `least`, in `room`.
/// With no room for `least` they keep it, wider than the room together:
/// the table scrolls sideways. Squeezed into the room, each column broke
/// its words a letter a line.
pub fn shared(most: &[f32], least: &[f32], room: f32) -> Vec<f32> {
    let (top, bottom): (f32, f32) = (most.iter().sum(), least.iter().sum());
    if top <= room {
        return most.to_vec();
    }
    if bottom >= room {
        return least.to_vec();
    }
    let k = (room - bottom) / (top - bottom).max(1.);
    least.iter().zip(most).map(|(l, m)| (l + (m - l) * k).floor()).collect()
}

/// The runs that cannot break, by their bytes: a word, with the no-break
/// spaces beside it (the room around code's plate, `CODE_PAD`); a wide
/// character breaks anywhere, so it is its own.
pub fn unbroken(text: &str) -> Vec<Range<usize>> {
    let wide = |c: char| (c as u32) >= 0x2E80;
    let space = |c: char| c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}');
    let mut runs = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if space(c) || wide(c) {
            if let Some(s) = start.take() {
                runs.push(s..i);
            }
            if wide(c) {
                runs.push(i..i + c.len_utf8());
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        runs.push(s..text.len());
    }
    runs
}

/// The colors of a code line, from its block's reading.
fn code_colors_of<'c>(analysis: &Analysis, cache: &'c Cache, line: usize) -> &'c [(Range<usize>, Hsla)] {
    let Some(b) = analysis.code_block_at(line) else { return &[] };
    let Some((_, per_line)) = cache.code_colors.get(&b.first) else { return &[] };
    line.checked_sub(b.first + 1).and_then(|ix| per_line.get(ix)).map(|v| v.as_slice()).unwrap_or(&[])
}

trait HashKey {
    fn hash_key(&self, h: &mut Keys);
}

impl HashKey for LineKind {
    fn hash_key(&self, h: &mut Keys) {
        match self {
            LineKind::Text => 0u8.hash(h),
            LineKind::Blank => 1u8.hash(h),
            LineKind::Heading(l) => (2u8, l).hash(h),
            LineKind::SetextUnderline => 3u8.hash(h),
            LineKind::FenceOpen(l) => (4u8, l).hash(h),
            LineKind::FenceClose => 5u8.hash(h),
            LineKind::Code => 6u8.hash(h),
            LineKind::FrontMatterEdge => 7u8.hash(h),
            LineKind::FrontMatter => 8u8.hash(h),
            LineKind::Rule => 9u8.hash(h),
            LineKind::TableFirst(t) => (10u8, t).hash(h),
            LineKind::TableRow(t) => (11u8, t).hash(h),
            LineKind::Html => 12u8.hash(h),
            LineKind::Source => 13u8.hash(h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::editor::Look;
    use super::{formula_room, SpanKind};
    use super::{floors, shared, unbroken, Reader, Rhythm};
    use crate::live::lines::{Doc, Pos};
    use crate::live::markdown;

    /// A formula among words stands for its source once it is set, and its marks
    /// come back with the caret by it.
    #[test]
    fn a_formula_is_drawn_while_the_caret_is_elsewhere() {
        let text = "So $x^2$ is\nnot $a\nb$";
        let doc = Doc::from_text(text);
        let analysis = markdown::analyze(text);
        let look = Look::default();
        let mut reader = Reader { doc: &doc, analysis: &analysis, look: &look, rhythm: Rhythm::of(&look), maths: Some(0), mode: Default::default(), sel: None, others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        let maths: Vec<&markdown::Span> = analysis.spans.iter().filter(|s| s.kind == SpanKind::Math).collect();
        // One over two lines is the reading view's.
        assert_eq!(maths.iter().map(|s| reader.formula_source(s)).collect::<Vec<_>>(), [Some("x^2"), None]);
        file_core::math::formula("x^2", file_core::math::Dialect::Tex, false);
        let set = reader.formula(maths[0]).expect("set");
        reader.sel = Some((Pos::new(0, 5), Pos::new(0, 5)));
        assert!(reader.formula(maths[0]).is_none() && reader.by_caret(maths[0]));
        reader.maths = None;
        assert!(reader.formula(maths[0]).is_none());
        // Its room is told from what it stands for by its length alone.
        let room = formula_room(&set, 5);
        assert_eq!((formula_room(&set, room.len()).len() == room.len(), room.chars().all(|c| "\u{2060}\u{A0}\u{202F}".contains(c))), (false, true));
    }

    #[test]
    fn columns_share_the_room_as_a_browser_shares_it() {
        // All fits: each as wide as it asks.
        assert_eq!(shared(&[100., 200.], &[50., 50.], 400.), vec![100., 200.]);
        // No room for all: each keeps its word, the rest shared by what it asks.
        assert_eq!(shared(&[100., 300.], &[100., 100.], 300.), vec![100., 200.]);
        // Not even for what each holds at: they keep it, past the room.
        assert_eq!(shared(&[100., 300.], &[200., 200.], 300.), vec![200., 200.]);
    }

    #[test]
    fn a_column_holds_at_two_lines_of_its_words() {
        // Half of what it asks, between the two bounds, never under its
        // longest word and never over what it asks.
        assert_eq!(floors(&[100., 400., 2000., 300.], &[60., 80., 90., 260.], 1.), vec![100., 200., 480., 260.]);
    }

    #[test]
    fn a_grid_scrolls_no_further_than_it_has() {
        let grid = super::Grid { cols: vec![300., 300.], xs: vec![0., 300.], width: 600., room: 400., slide: Default::default(), serial: 0 };
        assert_eq!((grid.shown(), grid.slack()), (400., 200.));
        assert!(grid.slide_to(500.));
        assert_eq!(grid.slide.get(), 200.);
        assert!(!grid.slide_to(900.));
        assert!(grid.slide_to(-5.));
        assert_eq!(grid.slide.get(), 0.);
    }

    #[test]
    fn a_word_is_what_cannot_break() {
        let words = |text: &'static str| unbroken(text).into_iter().map(|r| &text[r]).collect::<Vec<_>>();
        assert_eq!(words("Pharmacy Medicines"), vec!["Pharmacy", "Medicines"]);
        assert_eq!(words("酮康唑"), vec!["酮", "康", "唑"]);
        assert_eq!(words("OTC 口腔"), vec!["OTC", "口", "腔"]);
        assert!(words("   ").is_empty());
        // Code's room is part of its word: the two break together or not at all.
        assert_eq!(words("see \u{202F}\u{202F}a.pdf\u{202F}\u{202F} now"), vec!["see", "\u{202F}\u{202F}a.pdf\u{202F}\u{202F}", "now"]);
    }

    #[test]
    fn the_caret_is_the_words_height_and_never_past_its_line() {
        assert_eq!(Rhythm::caret(16., 26.), 19.);
        assert_eq!(Rhythm::caret(26., 32.), 31.);
        assert_eq!(Rhythm::caret(40., 32.), 32.);
    }

    #[test]
    fn a_rhythm_is_in_whole_pixels() {
        for text_px in [14., 16., 17., 18., 23.] {
            let look = Look { text_px, mono_px: text_px - 2., line_px: text_px * 1.6, ..Look::default() };
            let r = Rhythm::of(&look);
            for v in [r.line, r.code_line, r.cell_line, r.cell_y] {
                assert_eq!(v, v.round());
            }
            for level in 1..=6 {
                let (_, line, above) = r.heading(&look, level);
                assert_eq!((line, above), (line.round(), above.round()));
            }
        }
    }

    /// What `hidden_on` hides on the first line of `text`, as the words
    /// left showing, with the selection from `a` to `b` or none.
    fn showing(text: &str, sel: Option<(usize, usize)>) -> String {
        let doc = Doc::from_text(text);
        let analysis = markdown::analyze(text);
        let look = Look::default();
        let reader = Reader { doc: &doc, analysis: &analysis, look: &look, rhythm: Rhythm::of(&look), maths: None, mode: Default::default(), sel: sel.map(|(a, b)| (Pos::new(0, a), Pos::new(0, b))), others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        markdown::Shown::new(doc.line(0), &reader.hidden_on(0)).text
    }

    #[test]
    fn a_spans_marks_hide_unless_the_caret_touches_it() {
        let text = "a **bold** and `code` and [link](http://x) end";
        // The caret away: every mark is hidden.
        assert_eq!(showing(text, None), "a bold and code and link end");
        // The caret at the span's end, its marks included: they show.
        assert_eq!(showing(text, Some((10, 10))), "a **bold** and code and link end");
        assert_eq!(showing(text, Some((2, 2))), "a **bold** and code and link end");
        // A link's marks show only with the caret inside it, not at its end.
        assert_eq!(showing(text, Some((42, 42))), "a bold and code and link end");
        assert_eq!(showing(text, Some((30, 30))), "a bold and code and [link](http://x) end");
    }

    #[test]
    fn marks_show_by_every_caret() {
        let text = "# one\n**a** b\n**c** d **e**\n> f";
        let (doc, analysis, look) = (Doc::from_text(text), markdown::analyze(text), Look::default());
        let at = |l, a, b| (Pos::new(l, a), Pos::new(l, b));
        let others = [at(0, 2, 2), at(2, 1, 1), at(3, 2, 3)];
        let reader = Reader { doc: &doc, analysis: &analysis, look: &look, rhythm: Rhythm::of(&look), maths: None, mode: Default::default(), sel: Some(at(1, 7, 7)), others: &others, issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        let shown: Vec<String> = (0..4).map(|l| markdown::Shown::new(doc.line(l), &reader.hidden_on(l)).text).collect();
        assert_eq!(shown, ["# one", "a b", "**c** d e", "> f"]);
    }

    #[test]
    fn a_lines_marks_hide_unless_the_caret_is_on_it() {
        assert_eq!(showing("## Title", None), "Title");
        assert_eq!(showing("## Title", Some((8, 8))), "## Title");
        assert_eq!(showing("> quoted", None), "quoted");
        // A list's marker is always the widget's.
        assert_eq!(showing("- [ ] task", None), "task");
        assert_eq!(showing("- [ ] task", Some((10, 10))), "task");
        assert_eq!(showing("12. item", Some((4, 4))), "item");
    }

    #[test]
    fn code_in_a_list_item_starts_at_the_items_words() {
        let text = "1. **Clean**: delete it:\n\n    ```bash\n    rm -rf a b\n    ```\n\n2. **Install**: run:\n   ```r\n   devtools::install(force = TRUE)\n   ```\n";
        let doc = Doc::from_text(text);
        let analysis = markdown::analyze(text);
        let look = Look::default();
        let reader = Reader { doc: &doc, analysis: &analysis, look: &look, rhythm: Rhythm::of(&look), maths: None, mode: Default::default(), sel: None, others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        let shown = |line: usize| markdown::Shown::new(doc.line(line), &reader.hidden_on(line)).text;
        // Every line of the code as markdown reads it, none of its indent
        // drawn, so a wrapped line goes on under its first.
        assert_eq!(shown(3), "rm -rf a b");
        assert_eq!(shown(8), "devtools::install(force = TRUE)");
        // The plate stands at the item's words, the code in from it.
        let words = reader.column_of(&analysis.lines[0]);
        for line in [2, 3, 4, 7, 8, 9] {
            assert_eq!(reader.column_of(&analysis.lines[line]), words, "line {line}");
        }
        assert_eq!(reader.inset_of(&analysis.lines[3]), words + super::PLATE_X);
        // A block at the margin is where it was.
        let top = markdown::analyze("```\nx\n```\n");
        let doc = Doc::from_text("```\nx\n```\n");
        let reader = Reader { doc: &doc, analysis: &top, look: &look, rhythm: Rhythm::of(&look), maths: None, mode: Default::default(), sel: None, others: &[], issues: &[], quiet: None, marks: &[], hold: None, pieces: &[], version: 0 };
        assert_eq!((reader.column_of(&top.lines[1]), reader.inset_of(&top.lines[1])), (0., super::PLATE_X));
    }

    #[test]
    fn a_picture_shows_as_it_is_written() {
        assert_eq!(showing("![alt](a.png)", None), "![alt](a.png)");
        assert_eq!(showing("see ![alt](a.png) and **b**", None), "see ![alt](a.png) and b");
    }
}
