//! The pointer on a PDF's marks: what is under it, a tool in the hand, a mark chosen, moved and drawn to another size, a new one drawn, and the keys that do the same.

use file_core::pdf_marks::{self as pdf, Dash, Family, FieldKind, Filled, Kind, Mark, Rgb, Spot, Type};
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::kurbo::{Affine, Point as Place};
use serde::{Deserialize, Serialize};

use super::marks::{Card, Named, System, What, Writing};
use crate::i18n::phrase;
use super::*;

/// A tool taken in the hand. The three over words and the pen stay in it until they are put away, being used many times over; the rest are done with once a mark is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Highlight,
    Underline,
    Strike,
    Note,
    Text,
    Ink,
    Line,
    Arrow,
    Box,
    Round,
    Oval,
    Bubble,
    Star,
    Hexagon,
    /// A glass kept on the page.
    Loupe,
    /// A part of a page, to be copied, cropped to or drawn over (`area.rs`).
    Area,
}

impl Hand {
    pub(super) fn kind(self) -> Kind {
        match self {
            Hand::Highlight => Kind::Highlight,
            Hand::Underline => Kind::Underline,
            Hand::Strike => Kind::Strike,
            Hand::Note => Kind::Note,
            Hand::Text => Kind::Text,
            Hand::Ink => Kind::Ink,
            Hand::Line | Hand::Arrow => Kind::Line,
            Hand::Box | Hand::Round => Kind::Box,
            Hand::Oval => Kind::Oval,
            Hand::Bubble | Hand::Star | Hand::Hexagon => Kind::Polygon,
            Hand::Loupe => Kind::Loupe,
            Hand::Area => Kind::Other,
        }
    }
}

/// What the next mark is made with, as the last one was: kept for every file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kit {
    pub(crate) marker: Rgb,
    /// An underline's and what is struck out's.
    pub(crate) under: Rgb,
    pub(crate) line: Rgb,
    pub(crate) fill: Option<Rgb>,
    pub(crate) note: Rgb,
    pub(crate) wide: f32,
    pub(crate) words: Rgb,
    pub(crate) size: f32,
    /// 0 without serifs, 1 with, 2 a typewriter's.
    pub(crate) family: u8,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    /// 0 left, 1 in the middle, 2 right.
    pub(crate) align: u8,
    /// 0 whole, 1 dashed, 2 dotted.
    pub(crate) dash: u8,
    /// Which of a line's ends are arrows: 1 its last, 2 its first, 3 both.
    pub(crate) heads: u8,
    /// A signature's ink.
    pub(crate) sign: Rgb,
    /// A loupe's rim, and how many times larger what is under it is.
    pub(crate) rim: Rgb,
    pub(crate) enlarges: f32,
    /// The shape last drawn, by its place among them (`tools::SHAPES`).
    pub(crate) shape: u8,
}

impl Default for Kit {
    fn default() -> Self {
        let red = [0.878, 0.192, 0.192];
        Kit { marker: MARKERS[0].1, under: red, line: red, fill: None, note: MARKERS[0].1, wide: 2., words: [0.; 3], size: 14., family: 0, bold: false, italic: false, align: 0, dash: 0, heads: 1, sign: [0.; 3], rim: [0.42, 0.45, 0.5], enlarges: 2., shape: 2 }
    }
}

/// The highlighter's colors, by their names: light enough that what is under one is read, on paper and on a dark page.
pub(super) const MARKERS: [(&str, Rgb); 5] = [(phrase("Yellow"), [1., 0.878, 0.4]), (phrase("Green"), [0.698, 0.949, 0.733]), (phrase("Blue"), [0.647, 0.847, 1.]), (phrase("Pink"), [1., 0.761, 0.855]), (phrase("Purple"), [0.816, 0.749, 1.])];

impl Kit {
    pub(super) fn now() -> Self {
        places::kept().kit.clone()
    }

    pub(super) fn keep(change: impl FnOnce(&mut Kit), cx: &mut App) {
        change(&mut places::kept().kit);
        cx.background_executor().spawn(async { places::write() }).detach();
    }

    pub(super) fn face(&self) -> Type {
        Type { family: family_of(self.family), bold: self.bold, italic: self.italic, size: self.size, ink: self.words, align: self.align }
    }
}

pub(super) const DASHES: [Dash; 3] = [Dash::None, Dash::Dashed, Dash::Dotted];

pub(super) fn dash_of(n: u8) -> Dash {
    DASHES[n.min(2) as usize]
}

/// How round the corners of a round box are.
const ROUND: f64 = 12.;

/// A shape in the box drawn for it, standing upright on a page that stands turned.
fn shape_in(hand: Hand, rect: [f64; 4], turn: u8) -> Vec<Spot> {
    let ([a, b, c, d, e, f], (w, h)) = pdf::upright(rect, turn);
    let to = |[x, y]: Spot| [a * x + c * y + e, b * x + d * y + f];
    match hand {
        Hand::Bubble => {
            let (p, q) = (to([0., h * 0.26]), to([w, h]));
            pdf::shapes::bubble([p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1])], to([w * 0.2, 0.]))
        }
        Hand::Star => pdf::shapes::star([0., 0., w, h]).into_iter().map(to).collect(),
        _ => pdf::shapes::hexagon([0., 0., w, h]).into_iter().map(to).collect(),
    }
}

pub(super) fn family_of(n: u8) -> Family {
    [Family::Sans, Family::Serif, Family::Mono][n.min(2) as usize]
}

/// What the hand has hold of.
pub(super) enum Grip {
    /// A mark carried: from where, as it was, and whether it has gone anywhere.
    Move(Named, Spot, Mark, bool),
    /// One of its eight handles, from its upper left round as it stands on the screen, or one end of a line.
    Handle(Named, usize, Mark, bool),
    /// A new one being drawn on a page, from where.
    Draw(u32, Spot, Mark),
    /// A press on a mark over words, which chooses it if the pointer stays.
    Tap(Named, Point<Pixels>),
    /// A part of a page being drawn out, from where.
    Area(u32, Spot),
}

/// The name the part of a page chosen goes by where a mark's would stand: no mark has it.
pub(super) const AREA: u64 = 0;

/// How far from a line a press is still on it, on the screen.
const NEAR: f64 = 5.;
/// How large a handle is, and how much more of it answers.
pub(super) const HANDLE: f32 = 7.;
const REACH: f32 = 4.;
/// The handle of a bubble's point, after the eight of its box.
pub(super) const TIP: usize = 8;
/// The least a new shape is drawn: under it a press was only a press.
const LEAST: f64 = 4.;
/// How wide a loupe put by a press alone is, on the screen, and its rim on the page.
const LOUPE: f64 = 170.;
const RIM: f32 = 1.5;
/// How large a note's sign is.
const NOTE: f64 = 20.;

fn off_line(p: Spot, a: Spot, b: Spot) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dy * dy;
    let t = if long < 1e-9 { 0. } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0., 1.) };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Whether a point of the page is on a mark, `near` being how far off it still is.
fn is_on(m: &Mark, p: Spot, near: f64) -> bool {
    let [x0, y0, x1, y1] = m.rect;
    let within = |by: f64| p[0] >= x0 - by && p[0] <= x1 + by && p[1] >= y0 - by && p[1] <= y1 + by;
    if !within(near) {
        return false;
    }
    let edge = near + m.wide as f64 / 2.;
    match m.kind {
        Kind::Highlight | Kind::Underline | Kind::Strike => m.quads.iter().any(|q| {
            let of = |n: usize| q.iter().map(move |c| c[n]);
            let (lo, hi) = ([of(0).fold(f64::MAX, f64::min), of(1).fold(f64::MAX, f64::min)], [of(0).fold(f64::MIN, f64::max), of(1).fold(f64::MIN, f64::max)]);
            p[0] >= lo[0] && p[0] <= hi[0] && p[1] >= lo[1] && p[1] <= hi[1]
        }),
        Kind::Ink | Kind::Line => m.strokes.iter().any(|s| s.windows(2).any(|w| off_line(p, w[0], w[1]) <= edge) || s.len() == 1 && off_line(p, s[0], s[0]) <= edge),
        Kind::Polygon => {
            let line = m.strokes.first().map_or(&[][..], |s| s);
            let sides = || (0..line.len()).map(|n| (line[n], line[(n + 1) % line.len()]));
            let inside = || sides().filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]).count() % 2 == 1;
            sides().any(|(a, b)| off_line(p, a, b) <= edge) || m.fill.is_some() && inside()
        }
        Kind::Box if m.fill.is_none() => within(near) && !(p[0] > x0 + edge && p[0] < x1 - edge && p[1] > y0 + edge && p[1] < y1 - edge),
        Kind::Oval | Kind::Loupe => {
            let (rx, ry) = (((x1 - x0) / 2.).max(0.1), ((y1 - y0) / 2.).max(0.1));
            let far = ((p[0] - (x0 + x1) / 2.) / rx).hypot((p[1] - (y0 + y1) / 2.) / ry);
            let by = edge / rx.min(ry);
            far <= 1. + by && (m.fill.is_some() || m.kind == Kind::Loupe || far >= 1. - by)
        }
        _ => within(0.),
    }
}

impl Reader {
    // -- where things are ---------------------------------------------------------

    /// How many points of the window a unit of a leaf's page is.
    pub(super) fn zoom_of(&self, leaf: u32) -> f64 {
        self.doc().and_then(|d| d.place_of(leaf)).map_or(self.layout.usual, |page| self.layout.zoom(page)) as f64
    }

    /// What takes a page's own units to the view as it stands: past its corner, turned and as large as it is read.
    pub(super) fn onto(&self, page: usize) -> Option<Affine> {
        let doc = self.doc()?;
        if page >= self.layout.len() || page >= doc.len() {
            return None;
        }
        let [left, top, ..] = self.layout.page(page);
        let (x, y) = self.roll.at();
        Some(Affine::translate((left - x, top - y)) * Affine::scale(self.layout.zoom(page) as f64) * work::turn_of(self.turn, doc.sizes[page]) * doc.pdf.pages().get(page)?.initial_transform(true).to_kurbo())
    }

    /// The page under a point of the window, its leaf, and the point in the page's own units.
    pub(super) fn spot(&self, at: Point<Pixels>) -> Option<(usize, u32, Spot)> {
        let (page, ..) = self.on_page(at)?;
        let view = self.roll.0.view.get();
        let p = self.onto(page)?.inverse() * Place::new(f32::from(at.x - view.origin.x) as f64, f32::from(at.y - view.origin.y) as f64);
        Some((page, self.doc()?.leaves[page].0, [p.x, p.y]))
    }

    /// A box of a page in the view, from the view's corner: left, top, right, bottom.
    pub(super) fn box_in(&self, page: usize, [x0, y0, x1, y1]: [f64; 4]) -> Option<[f32; 4]> {
        let to = self.onto(page)?;
        let (a, b) = (to * Place::new(x0, y0), to * Place::new(x1, y1));
        Some([a.x.min(b.x) as f32, a.y.min(b.y) as f32, a.x.max(b.x) as f32, a.y.max(b.y) as f32])
    }

    /// The same from the page's corner.
    pub(super) fn box_on(&self, page: usize, rect: [f64; 4]) -> Option<[f32; 4]> {
        let b = self.box_in(page, rect)?;
        let [left, top, ..] = self.layout.page(page);
        let (x, y) = self.roll.at();
        let (dx, dy) = ((left - x) as f32, (top - y) as f32);
        Some([b[0] - dx, b[1] - dy, b[2] - dx, b[3] - dy])
    }

    /// The mark a point of the window is on, the last drawn first.
    pub(super) fn mark_at(&self, at: Point<Pixels>) -> Option<(Named, Mark)> {
        let (_, leaf, p) = self.spot(at)?;
        let near = NEAR / self.zoom_of(leaf);
        self.marking.marks(leaf).iter().rev().find(|m| is_on(m, p, near)).map(|m| ((leaf, m.id), m.clone()))
    }

    pub(super) fn field_at(&self, at: Point<Pixels>) -> Option<(usize, u32, usize)> {
        let (page, leaf, p) = self.spot(at)?;
        if !self.marking.may().fill {
            return None;
        }
        let all = self.marking.fields.get(&leaf)?;
        let ix = all.iter().rposition(|f| p[0] >= f.rect[0] && p[0] <= f.rect[2] && p[1] >= f.rect[1] && p[1] <= f.rect[3])?;
        Some((page, leaf, ix))
    }

    /// The handles of the mark chosen, in the view: a line's two ends, or eight round its box.
    pub(super) fn handles(&self) -> Vec<(usize, Point<Pixels>)> {
        if let Some((leaf, rect)) = self.marking.area {
            let Some([x0, y0, x1, y1]) = self.doc().and_then(|d| d.place_of(leaf)).and_then(|page| self.box_in(page, rect)) else { return Vec::new() };
            let (mx, my) = ((x0 + x1) / 2., (y0 + y1) / 2.);
            return [(x0, y0), (mx, y0), (x1, y0), (x1, my), (x1, y1), (mx, y1), (x0, y1), (x0, my)].into_iter().enumerate().map(|(n, (x, y))| (n, point(px(x), px(y)))).collect();
        }
        let Some((named, mark)) = self.marking.chosen.and_then(|c| Some((c, self.marking.mark(c)?))) else { return Vec::new() };
        let Some(page) = self.doc().and_then(|d| d.place_of(named.0)) else { return Vec::new() };
        if mark.held || !self.marking.may().mark || mark.kind.on_words() || mark.kind == Kind::Note || self.marking.writing.is_some() {
            return Vec::new();
        }
        if mark.kind == Kind::Line {
            let Some(to) = self.onto(page) else { return Vec::new() };
            let ends = mark.strokes.first().into_iter().flat_map(|s| s.first().into_iter().chain(s.last()));
            return ends.enumerate().map(|(n, p)| (n, to * Place::new(p[0], p[1]))).map(|(n, p)| (n, point(px(p.x as f32), px(p.y as f32)))).collect();
        }
        let Some([x0, y0, x1, y1]) = self.box_in(page, mark.rect) else { return Vec::new() };
        let (mx, my) = ((x0 + x1) / 2., (y0 + y1) / 2.);
        let all = [(x0, y0), (mx, y0), (x1, y0), (x1, my), (x1, y1), (mx, y1), (x0, y1), (x0, my)];
        // A small one has its corners alone, and words their two sides: they are as tall as they are.
        let shows = |n: usize| if mark.kind == Kind::Text { n == 3 || n == 7 } else if matches!(mark.kind, Kind::Sign | Kind::Loupe) { n % 2 == 0 } else { n % 2 == 0 || if n % 4 == 1 { x1 - x0 > 40. } else { y1 - y0 > 40. } };
        let mut out: Vec<_> = all.into_iter().enumerate().filter(|(n, _)| shows(*n)).map(|(n, (x, y))| (n, point(px(x), px(y)))).collect();
        // A loupe's knob, on its rim, says how far it enlarges.
        if let (Kind::Loupe, Some(to)) = (mark.kind, self.onto(page)) {
            let at = pdf::knob(&mark, self.upright(page));
            let p = to * Place::new(at[0], at[1]);
            out.insert(0, (TIP, point(px(p.x as f32), px(p.y as f32))));
        }
        // A bubble's point is taken by itself.
        if let (Some((_, tip)), Some(to)) = (pdf::shapes::bubble_of(&mark), self.onto(page)) {
            let p = to * Place::new(tip[0], tip[1]);
            out.insert(0, (TIP, point(px(p.x as f32), px(p.y as f32))));
        }
        out
    }

    pub(super) fn handle_at(&self, at: Point<Pixels>) -> Option<usize> {
        let at = at - self.roll.0.view.get().origin;
        self.handles().into_iter().find(|(_, p)| (at.x - p.x).abs() <= px(HANDLE / 2. + REACH) && (at.y - p.y).abs() <= px(HANDLE / 2. + REACH)).map(|h| h.0)
    }

    /// What the pointer looks like where it is, where the marks have a say in it.
    pub(super) fn marks_cursor(&self, at: Point<Pixels>) -> Option<Cursor> {
        if self.framed || self.unmarked {
            return None;
        }
        if let Some(grip) = &self.marking.grip {
            return Some(match grip {
                Grip::Move(_, _, _, true) => Cursor::Move,
                Grip::Handle(named, n, ..) => self.handle_cursor(*named, *n),
                Grip::Draw(..) | Grip::Area(..) => Cursor::Draw,
                _ => return None,
            });
        }
        if let Some((leaf, _)) = self.marking.area {
            if let Some(n) = self.handle_at(at) {
                return Some(self.handle_cursor((leaf, AREA), n));
            }
            if self.on_area(at) {
                return Some(Cursor::Move);
            }
        }
        if let Some(hand) = self.marking.hand {
            return Some(match hand {
                Hand::Highlight | Hand::Underline | Hand::Strike => Cursor::Paint,
                Hand::Text => Cursor::DrawText,
                _ => Cursor::Draw,
            });
        }
        if let (Some(named), Some(n)) = (self.marking.chosen, self.handle_at(at)) {
            return Some(self.handle_cursor(named, n));
        }
        if let Some((_, leaf, ix)) = self.field_at(at) {
            return Some(match self.marking.fields.get(&leaf)?[ix].kind {
                FieldKind::Words { .. } | FieldKind::Choice { typed: true, .. } => Cursor::Text,
                _ => Cursor::Press,
            });
        }
        let (_, mark) = self.mark_at(at)?;
        match mark.kind {
            Kind::Note => Some(Cursor::Press),
            // Its words are chosen as any are.
            kind if kind.on_words() => None,
            _ if mark.held || !self.marking.may().mark => None,
            _ => Some(Cursor::Move),
        }
    }

    fn handle_cursor(&self, named: Named, n: usize) -> Cursor {
        if self.marking.mark(named).is_some_and(|m| m.kind == Kind::Line) {
            return Cursor::Adjust;
        }
        match n {
            TIP => Cursor::Adjust,
            0 | 4 => Cursor::CornerDown,
            2 | 6 => Cursor::CornerUp,
            1 | 5 => Cursor::Height,
            _ => Cursor::Width,
        }
    }

    // -- a press ----------------------------------------------------------------------

    /// A press on the pages that is the marks' business. Whether it was.
    pub(super) fn marks_press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let writing = self.marking.writing.is_some();
        self.put_down(window, cx);
        window.focus(&self.focus, cx);
        if self.framed || self.unmarked {
            return false;
        }
        if self.area_press(e.position, cx) {
            return true;
        }
        let Some((_, leaf, at)) = self.spot(e.position) else { return false };
        if let Some(hand) = self.marking.hand {
            if hand.kind().on_words() {
                self.marking.chosen = None;
                return false;
            }
            self.begin(hand, leaf, at, window, cx);
            return true;
        }
        if let (Some(named), Some(n)) = (self.marking.chosen, self.handle_at(e.position)) {
            if let Some(mark) = self.marking.mark(named) {
                self.marking.grip = Some(Grip::Handle(named, n, mark, false));
                cx.notify();
                return true;
            }
        }
        if let Some((page, leaf, ix)) = self.field_at(e.position) {
            self.marking.chosen = None;
            self.fill_in(page, leaf, ix, e.position, window, cx);
            return true;
        }
        let card = self.marking.card.take().map(|c| c.of);
        let Some((named, mark)) = self.mark_at(e.position) else {
            let had = self.marking.chosen.take().is_some() || card.is_some() || writing;
            if had {
                cx.notify();
            }
            return false;
        };
        if mark.kind.on_words() {
            self.marking.chosen = None;
            if e.click_count == 1 && !e.modifiers.shift {
                self.marking.grip = Some(Grip::Tap(named, e.position));
            }
            return false;
        }
        self.sel = None;
        self.marking.chosen = Some(named);
        let may = self.marking.may().mark && !mark.held;
        if mark.kind == Kind::Text && e.click_count >= 2 && may {
            self.write_in(named, window, cx);
        } else {
            // A second press on a note puts its card away.
            if mark.kind == Kind::Note && card != Some(named) {
                self.open_card(named, window, cx);
            }
            if may {
                self.marking.grip = Some(Grip::Move(named, at, mark, false));
            }
        }
        cx.notify();
        true
    }

    /// The pointer carried with a button down. Whether the marks have it.
    pub(super) fn marks_dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        // It stays on the page it began on.
        let on = match &self.marking.grip {
            None => return false,
            Some(Grip::Tap(_, from)) => {
                if (at - *from).magnitude() > 3. {
                    self.marking.grip = None;
                }
                return false;
            }
            Some(Grip::Move((leaf, _), ..) | Grip::Handle((leaf, _), ..) | Grip::Draw(leaf, ..) | Grip::Area(leaf, _)) => *leaf,
        };
        let Some(page) = self.doc().and_then(|d| d.place_of(on)) else { return true };
        let (Some(to), view) = (self.onto(page), self.roll.0.view.get()) else { return true };
        let p = to.inverse() * Place::new(f32::from(at.x - view.origin.x) as f64, f32::from(at.y - view.origin.y) as f64);
        let p = [p.x, p.y];
        let zoom = self.layout.zoom(page) as f64;
        let turn = self.upright(page);
        let mut grip = self.marking.grip.take();
        let mut lift = None;
        let (hand, paper) = (self.marking.hand, self.paper(page));
        match &mut grip {
            Some(Grip::Area(leaf, from)) => self.marking.area = Some((*leaf, within([from[0].min(p[0]), from[1].min(p[1]), from[0].max(p[0]), from[1].max(p[1])], paper))),
            Some(Grip::Move((leaf, AREA), from, was, _)) => {
                let mut now = was.clone();
                now.move_by(p[0] - from[0], p[1] - from[1]);
                onto_paper(&mut now, paper);
                self.marking.area = Some((*leaf, now.rect));
            }
            Some(Grip::Handle((leaf, AREA), n, was, _)) => self.marking.area = Some((*leaf, within(sized(was, *n, p, turn, self.shift).rect, paper))),
            Some(Grip::Move(named, from, was, gone)) => {
                let by = (p[0] - from[0], p[1] - from[1]);
                if !*gone && by.0.hypot(by.1) * zoom > 3. {
                    *gone = true;
                    self.marking.card = None;
                    lift = Some((*named, was.clone()));
                }
                if *gone {
                    let mut now = was.clone();
                    now.move_by(by.0, by.1);
                    self.hold_over(named.0, now);
                }
            }
            Some(Grip::Handle(named, n, was, gone)) => {
                if !*gone {
                    *gone = true;
                    lift = Some((*named, was.clone()));
                }
                let now = sized(was, *n, p, turn, self.shift);
                self.hold_over(named.0, now);
            }
            Some(Grip::Draw(leaf, from, mark)) => {
                match mark.kind {
                    Kind::Ink => {
                        let strokes = Arc::make_mut(&mut mark.strokes);
                        if let Some(s) = strokes.last_mut().filter(|s| s.last().is_none_or(|l| (l[0] - p[0]).hypot(l[1] - p[1]) * zoom > 1.)) {
                            s.push(p);
                        }
                    }
                    Kind::Line => {
                        let end = if self.shift { square_line(*from, p) } else { p };
                        mark.strokes = Arc::new(vec![vec![*from, end]]);
                        mark.bound();
                    }
                    _ => {
                        let mut to = p;
                        if self.shift || mark.kind == Kind::Loupe {
                            let long = (p[0] - from[0]).abs().max((p[1] - from[1]).abs());
                            to = [from[0] + long.copysign(p[0] - from[0]), from[1] + long.copysign(p[1] - from[1])];
                        }
                        mark.rect = [from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])];
                        if let (Kind::Polygon, Some(hand)) = (mark.kind, hand) {
                            mark.strokes = Arc::new(vec![shape_in(hand, mark.rect, turn)]);
                            mark.bound();
                        }
                    }
                }
                let (leaf, mark) = (*leaf, mark.clone());
                self.hold_over(leaf, mark);
            }
            _ => {}
        }
        self.marking.grip = grip;
        if let Some((named, mark)) = lift {
            self.lift(named, &mark, cx);
        }
        cx.notify();
        true
    }

    /// The mark in the hand as it is now, drawn over its page.
    fn hold_over(&mut self, leaf: u32, mark: Mark) {
        self.marking.over.retain(|(_, m)| m.id != mark.id);
        self.marking.over.push((leaf, mark));
    }

    /// A mark taken off its page while it is in the hand, with its picture made to carry where the window cannot draw it itself.
    fn lift(&mut self, named: Named, mark: &Mark, cx: &mut Context<Self>) {
        self.marking.lifted = Some(named);
        self.picture_of(named, mark, cx);
        self.show_anew(cx);
    }

    /// The picture of one mark alone, for the hand.
    fn picture_of(&mut self, named: Named, mark: &Mark, cx: &mut Context<Self>) {
        let (Some(doc), Some((own, base))) = (self.doc().cloned(), self.marking.base.clone()) else { return };
        let Some(page) = doc.place_of(named.0) else { return };
        if super::over::draws(mark.kind) || self.marking.pictures.get(&named).is_some_and(|(_, at)| *at == self.picture_key(page)) {
            return;
        }
        let key = self.picture_key(page);
        let up = doc.pdf.pages().get(page).map(|p| p.initial_transform(true).to_kurbo());
        let Some(up) = up else { return };
        let (a, b) = (up * Place::new(mark.rect[0], mark.rect[1]), up * Place::new(mark.rect[2], mark.rect[3]));
        let flat = [a.x.min(b.x) as f32, a.y.min(b.y) as f32, a.x.max(b.x) as f32, a.y.max(b.y) as f32];
        let at = layout::turn_box(flat, doc.sizes[page], self.turn);
        let (edits, turn, night, pixels) = (self.marking.now.clone(), self.turn, self.night, self.layout.zoom(page) * self.scale);
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let kept: Vec<file::Kept> = edits.leaves.iter().map(|l| (l.key, false)).collect();
                    let how = |after| pdf::How { only: Some(named), after, ..Default::default() };
                    let alone = doc.changed(&own, &kept, |after| base.tail(&edits, &System, &how(after)).ok())?;
                    work::picture(&alone, page, turn, at, pixels, night)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(image) = made {
                    if let Some((old, _)) = this.marking.pictures.insert(named, (image, key)) {
                        drop_images(vec![old], cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What a mark's picture was made for.
    fn picture_key(&self, page: usize) -> u32 {
        tiles::steps(self.layout.zoom(page) * self.scale) * 8 + self.turn as u32 * 2 + u32::from(self.night)
    }

    /// The button let go. Whether the marks had it.
    pub(super) fn marks_released(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(grip) = self.marking.grip.take() else {
            // The words gone over with a tool in the hand are marked with it.
            if let Some(hand) = self.marking.hand.filter(|h| h.kind().on_words() && self.sel.is_some()) {
                self.mark_words(hand.kind(), cx);
            }
            return false;
        };
        let step = Some(self.marking.name());
        match grip {
            Grip::Area(..) => self.area_drawn(),
            Grip::Tap(named, _) => {
                if self.sel.is_none() {
                    self.marking.chosen = Some(named);
                    if self.marking.mark(named).is_some_and(|m| !m.words.trim().is_empty()) {
                        self.open_card(named, window, cx);
                    }
                }
            }
            Grip::Move(named, _, _, true) | Grip::Handle(named, _, _, true) if named.1 != AREA => {
                self.marking.lifted = None;
                let now = self.marking.over.iter().find(|(_, m)| m.id == named.1).map(|(_, m)| m.clone());
                if let Some(mut now) = now {
                    if now.kind == Kind::Text {
                        self.fit_words(&mut now, named.0, true);
                    }
                    if now.kind == Kind::Loupe {
                        let zoom = now.zoom;
                        Kit::keep(|k| k.enlarges = zoom, cx);
                    }
                    self.marking.pictures.remove(&named);
                    self.change_mark(named, step, |m| *m = now, cx);
                }
                self.show_anew(cx);
            }
            Grip::Draw(leaf, from, mut mark) => {
                let zoom = self.zoom_of(leaf);
                let small = |m: &Mark| (m.rect[2] - m.rect[0]).max(m.rect[3] - m.rect[1]) * zoom < LEAST;
                match mark.kind {
                    Kind::Ink => {
                        let strokes = mark.strokes.iter().map(|s| pdf::thinned(s, 0.35 / zoom)).collect();
                        mark.strokes = Arc::new(strokes);
                        mark.bound();
                        self.marking.over.retain(|(_, m)| m.id != mark.id);
                        self.put_mark(leaf, mark, false, None, cx);
                    }
                    Kind::Line if !mark.strokes.first().is_some_and(|s| s.len() == 2 && (s[0][0] - s[1][0]).hypot(s[0][1] - s[1][1]) * zoom >= LEAST) => self.marking.over.retain(|(_, m)| m.id != mark.id),
                    // Pressed and no more, one as large as is read through stands there.
                    Kind::Loupe if small(&mark) => {
                        let half = LOUPE / 2. / zoom;
                        mark.rect = [from[0] - half, from[1] - half, from[0] + half, from[1] + half];
                        self.marking.over.retain(|(_, m)| m.id != mark.id);
                        self.put_mark(leaf, mark, true, None, cx);
                        self.marking.hand = None;
                    }
                    Kind::Text => self.begin_words(leaf, from, (!small(&mark)).then_some(mark.rect), window, cx),
                    _ if small(&mark) => self.marking.over.retain(|(_, m)| m.id != mark.id),
                    _ => {
                        self.marking.over.retain(|(_, m)| m.id != mark.id);
                        self.put_mark(leaf, mark, true, None, cx);
                        self.marking.hand = None;
                    }
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }

    // -- making marks -------------------------------------------------------------------

    /// How a page stands as it is read, in quarters: words written on it stand upright by it.
    pub(super) fn upright(&self, page: usize) -> u8 {
        let own = self.doc().and_then(|d| Some(match d.pdf.pages().get(page)?.rotation() {
            hayro::hayro_syntax::page::Rotation::None => 0,
            hayro::hayro_syntax::page::Rotation::Horizontal => 1,
            hayro::hayro_syntax::page::Rotation::Flipped => 2,
            hayro::hayro_syntax::page::Rotation::FlippedHorizontal => 3,
        }));
        (own.unwrap_or(0) + self.turn) % 4
    }

    /// A tool pressed on a page.
    fn begin(&mut self, hand: Hand, leaf: u32, at: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let kit = Kit::now();
        self.sel = None;
        self.marking.chosen = None;
        let mut mark = Mark::new(self.marking.name(), hand.kind());
        (mark.ink, mark.wide, mark.dash) = (Some(kit.line), kit.wide, dash_of(kit.dash));
        match hand {
            Hand::Area => {
                self.marking.grip = Some(Grip::Area(leaf, at));
                return cx.notify();
            }
            Hand::Note => {
                let half = NOTE / 2.;
                mark.rect = [at[0] - half, at[1] - half, at[0] + half, at[1] + half];
                mark.ink = Some(kit.note);
                self.marking.hand = None;
                let named = self.put_mark(leaf, mark, true, None, cx);
                self.open_card(named, window, cx);
                return;
            }
            Hand::Ink => mark.strokes = Arc::new(vec![vec![at]]),
            Hand::Line | Hand::Arrow => {
                mark.strokes = Arc::new(vec![vec![at, at]]);
                mark.heads = if hand == Hand::Arrow { heads_of(if kit.heads == 0 { 1 } else { kit.heads }) } else { (false, false) };
            }
            Hand::Box | Hand::Round | Hand::Oval | Hand::Bubble | Hand::Star | Hand::Hexagon => {
                mark.fill = kit.fill;
                if hand == Hand::Round {
                    mark.round = ROUND as f32;
                }
            }
            Hand::Loupe => (mark.ink, mark.wide, mark.dash, mark.zoom) = (Some(kit.rim), RIM, Dash::None, kit.enlarges),
            Hand::Text => mark.ink = None,
            _ => return,
        }
        mark.rect = [at[0], at[1], at[0], at[1]];
        self.marking.grip = Some(Grip::Draw(leaf, at, mark));
        cx.notify();
    }

    /// The words chosen, marked: a mark a page, over all its lines of them.
    pub(super) fn mark_words(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.refuse(cx) {
            return;
        }
        let (Some((from, to)), Some(doc)) = (self.sel, self.doc().cloned()) else { return };
        let kit = Kit::now();
        let ink = if kind == Kind::Highlight { kit.marker } else { kit.under };
        let gather = move |doc: &Doc| {
            let mut out = Vec::new();
            for page in from.0..=to.0.min(doc.len() - 1) {
                let words = doc.words(page);
                let range = if page == from.0 { from.1 } else { 0 }..if page == to.0 { to.1 } else { usize::MAX };
                let Some(down) = doc.pdf.pages().get(page).map(|p| p.initial_transform(true).to_kurbo().inverse()) else { continue };
                let quads: Vec<[Spot; 4]> = words
                    .marks_with_way(range.start.min(words.len())..range.end)
                    .into_iter()
                    .map(|([x0, y0, x1, y1], way)| {
                        // The corners as the words run: the two over them, then the two under.
                        let c = match way {
                            0 => [(x0, y0), (x1, y0), (x0, y1), (x1, y1)],
                            1 => [(x1, y0), (x1, y1), (x0, y0), (x0, y1)],
                            2 => [(x1, y1), (x0, y1), (x1, y0), (x0, y0)],
                            _ => [(x0, y1), (x0, y0), (x1, y1), (x1, y0)],
                        };
                        c.map(|(x, y)| down * Place::new(x as f64, y as f64)).map(|p| [p.x, p.y])
                    })
                    .collect();
                if !quads.is_empty() {
                    out.push((doc.leaves[page].0, quads));
                }
            }
            out
        };
        self.sel = None;
        cx.notify();
        if to.0 - from.0 < 4 {
            let all = gather(&doc);
            return self.words_marked(kind, ink, all, cx);
        }
        cx.spawn(async move |this, cx| {
            let all = cx.background_executor().spawn(async move { gather(&doc) }).await;
            let _ = this.update(cx, |this, cx| this.words_marked(kind, ink, all, cx));
        })
        .detach();
    }

    fn words_marked(&mut self, kind: Kind, ink: Rgb, all: Vec<(u32, Vec<[Spot; 4]>)>, cx: &mut Context<Self>) {
        // One step for all the pages of it.
        let step = Some(self.marking.name());
        for (leaf, quads) in all {
            let mut mark = Mark { ink: Some(ink), quads, by: crate::host::given_name(), when: pdf::now(), ..Mark::new(self.marking.name(), kind) };
            mark.bound();
            self.change_marks(leaf, step, |marks| marks.push(mark), cx);
        }
    }

    /// Whether the file is not to be changed, which is said.
    pub(super) fn refuse(&mut self, cx: &mut Context<Self>) -> bool {
        let why = self.refused();
        if let Some(why) = &why {
            if self.marking.base.is_none() || !self.forbidden(super::owner::Forbid::Change, cx) {
                cx.emit(ReaderEvent::Bad(why.clone()));
            }
        }
        why.is_some() || self.marking.base.is_none()
    }

    /// A tool's button pressed: what is chosen is marked with it, or it is taken in the hand, or put away where it is there already.
    pub(crate) fn take(&mut self, hand: Hand, window: &mut Window, cx: &mut Context<Self>) {
        self.put_down(window, cx);
        self.contact_away(None, cx);
        if self.refuse(cx) {
            return;
        }
        window.focus(&self.focus, cx);
        if hand.kind().on_words() && self.sel.is_some() {
            self.mark_words(hand.kind(), cx);
            return;
        }
        self.marking.chosen = None;
        self.marking.card = None;
        // The part of a page chosen is its tool's: a second press puts it away.
        if self.marking.area.take().is_some() && hand == Hand::Area {
            self.marking.hand = None;
            return cx.notify();
        }
        self.marking.hand = (self.marking.hand != Some(hand)).then_some(hand);
        self.sel = None;
        cx.notify();
    }

    // -- words on the page and in cards ----------------------------------------------------

    /// Words begun on a page, in a box drawn for them or as wide as they come to be.
    fn begin_words(&mut self, leaf: u32, at: Spot, drawn: Option<[f64; 4]>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.doc().and_then(|d| d.place_of(leaf)) else { return };
        let kit = Kit::now();
        let turn = self.upright(page);
        let mut mark = Mark { face: kit.face(), turn, ..Mark::new(self.marking.name(), Kind::Text) };
        let tall = kit.size as f64 * pdf::LINE + 4.;
        mark.rect = drawn.unwrap_or_else(|| {
            // The press is at the first line's middle.
            let (dx, dy) = (kit.size as f64, tall);
            let (right, down) = ways(turn);
            let from = [at[0] - down[0] * tall / 2., at[1] - down[1] * tall / 2.];
            let to = [from[0] + right[0] * dx + down[0] * dy, from[1] + right[1] * dx + down[1] * dy];
            [from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])]
        });
        self.marking.hand = None;
        self.marking.over.retain(|(_, m)| m.kind != Kind::Text);
        let step = self.marking.name();
        let named = self.put_mark(leaf, mark, true, Some(step), cx);
        self.write_in(named, window, cx);
        if let Some(w) = self.marking.writing.as_mut() {
            (w.wide, w.step) = (drawn.is_some(), step);
        }
    }

    /// The words of a mark opened to be written in, where they stand.
    pub(super) fn write_in(&mut self, named: Named, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mark) = self.marking.mark(named) else { return };
        self.marking.card = None;
        self.marking.chosen = Some(named);
        self.marking.lifted = Some(named);
        let step = self.marking.name();
        // One as wide as its words grows with them; one drawn to a width keeps it.
        let has = if mark.turn % 2 == 1 { mark.rect[3] - mark.rect[1] } else { mark.rect[2] - mark.rect[0] };
        let wide = (has - pdf::text_box(&mark, None, &System).0).abs() > 1.5;
        self.marking.writing = Some(Writing { what: What::Mark(named), lines: true, step, wide });
        self.page_words.update(cx, |s, cx| {
            s.set_value(mark.words.clone(), window, cx);
            s.focus(window, cx);
        });
        self.show_anew(cx);
        cx.notify();
    }

    /// The box of a mark's words made as tall as they are, and as wide where nobody set how wide.
    pub(super) fn fit_words(&self, mark: &mut Mark, leaf: u32, wide: bool) {
        let Some(page) = self.doc().and_then(|d| d.place_of(leaf)) else { return };
        let [x0, y0, x1, y1] = mark.rect;
        let odd = mark.turn % 2 == 1;
        let has = if odd { y1 - y0 } else { x1 - x0 };
        // As far as the page goes the way they run.
        let paper = self.marking.base.as_ref().map(|_| self.paper(page)).unwrap_or(mark.rect);
        let room = match mark.turn % 4 {
            0 => paper[2] - x0,
            1 => paper[3] - y0,
            2 => x1 - paper[0],
            _ => y1 - paper[1],
        }
        .max(20.);
        let least = mark.face.size as f64;
        let limit = if wide { has.max(least) } else { room };
        let (w, h) = pdf::text_box(mark, Some(limit), &System);
        let (w, h) = (if wide { limit } else { w.max(least) }, h);
        // Its first letter stays where it is.
        mark.rect = match mark.turn % 4 {
            0 => [x0, y1 - h, x0 + w, y1],
            1 => [x0, y0, x0 + h, y0 + w],
            2 => [x1 - w, y0, x1, y0 + h],
            _ => [x1 - h, y1 - w, x1, y1],
        };
    }

    /// A page's own paper, in its units.
    pub(super) fn paper(&self, page: usize) -> [f64; 4] {
        self.doc().and_then(|d| d.pdf.pages().get(page).map(|p| p.intersected_crop_box())).map_or([0., 0., 612., 792.], |b| [b.x0, b.y0, b.x1, b.y1])
    }

    /// The card with a mark's words, out beside it.
    pub(super) fn open_card(&mut self, named: Named, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mark) = self.marking.mark(named) else { return };
        let step = self.marking.name();
        self.marking.chosen = Some(named);
        self.marking.card = Some(Card { of: named, born: Instant::now(), step });
        self.card_words.update(cx, |s, cx| {
            s.set_value(mark.words.clone(), window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// What was typed on the page, in a field or in a card.
    pub(super) fn words_typed(&mut self, card: bool, cx: &mut Context<Self>) {
        if card {
            let Some((of, step)) = self.marking.card.as_ref().map(|c| (c.of, c.step)) else { return };
            let words = self.card_words.read(cx).value().to_string();
            return self.change_mark(of, Some(step), |m| m.words = words, cx);
        }
        let Some(w) = &self.marking.writing else { return };
        let (step, wide) = (Some(w.step), w.wide);
        match w.what {
            What::Mark(named) => {
                let words = self.page_words.read(cx).value().to_string();
                let Some(mut mark) = self.marking.mark(named).filter(|m| m.words != words) else { return };
                mark.words = words;
                self.fit_words(&mut mark, named.0, wide);
                self.change_mark(named, step, |m| *m = mark, cx);
            }
            What::Field(leaf, ix) => {
                let lines = w.lines;
                let words = if lines { self.page_words.read(cx).value().to_string() } else { self.field_words.read(cx).value().to_string() };
                let Some(field) = self.marking.fields.get(&leaf).and_then(|f| f.get(ix)).cloned() else { return };
                let words = match field.kind {
                    FieldKind::Words { most: Some(most), .. } => words.chars().take(most).collect(),
                    _ => words,
                };
                self.fill(&field, Filled::Words(words), step, cx);
            }
        }
    }

    /// What is being written is done with: words with nothing in them leave no mark behind.
    pub(super) fn put_down(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.marking.writing.take() else { return };
        if let What::Mark(named) = w.what {
            self.marking.lifted = None;
            if self.marking.mark(named).is_some_and(|m| m.words.trim().is_empty()) {
                self.change_marks(named.0, Some(w.step), |all| all.retain(|m| m.id != named.1), cx);
                self.marking.chosen = None;
            }
        }
        self.show_anew(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // -- a form ------------------------------------------------------------------------------

    /// What a field holds now.
    pub(super) fn filled(&self, field: &pdf::Field) -> Filled {
        self.marking.now.fields.get(&field.of).cloned().unwrap_or_else(|| field.value.clone())
    }

    pub(super) fn fill(&mut self, field: &pdf::Field, with: Filled, same: Option<u64>, cx: &mut Context<Self>) {
        let (of, own) = (field.of, field.value.clone());
        // One of several says what holds by itself, never that another does not.
        let whole = !matches!(field.kind, FieldKind::Radio(_));
        self.change(same, |edits| {
            if edits.fields.get(&of) == Some(&with) {
                return;
            }
            let all = Arc::make_mut(&mut edits.fields);
            if whole && with == own {
                all.remove(&of);
            } else {
                all.insert(of, with);
            }
        }, cx);
    }

    /// A field pressed.
    fn fill_in(&mut self, page: usize, leaf: u32, ix: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.marking.fields.get(&leaf).and_then(|f| f.get(ix)).cloned() else { return };
        let now = self.filled(&field);
        match &field.kind {
            FieldKind::Check(on) => {
                let with = if now == Filled::On(Some(on.clone())) { None } else { Some(on.clone()) };
                self.fill(&field, Filled::On(with), None, cx);
            }
            FieldKind::Radio(on) => self.fill(&field, Filled::On(Some(on.clone())), None, cx),
            FieldKind::Choice { all, typed: false, .. } => {
                let items = all.iter().take(500).map(|(key, said)| ("", MenuDo::Read(ReadDo::Pick(leaf, ix, key.clone(), said.clone()), now == Filled::Words(key.clone())))).collect();
                let view = self.roll.0.view.get().origin;
                let under = self.box_in(page, field.rect).map_or(at, |b| view + point(px(b[0]), px(b[3] + 4.)));
                cx.emit(ReaderEvent::Menu(under, items));
            }
            FieldKind::Words { lines, .. } => self.write_field(leaf, ix, *lines, window, cx),
            FieldKind::Choice { .. } => self.write_field(leaf, ix, false, window, cx),
        }
        cx.notify();
    }

    fn write_field(&mut self, leaf: u32, ix: usize, lines: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.marking.fields.get(&leaf).and_then(|f| f.get(ix)).cloned() else { return };
        let words = match self.filled(&field) {
            Filled::Words(words) => words,
            Filled::On(_) => return,
        };
        let step = self.marking.name();
        self.marking.writing = Some(Writing { what: What::Field(leaf, ix), lines, step, wide: true });
        if lines {
            self.page_words.update(cx, |s, cx| {
                s.set_value(words, window, cx);
                s.focus(window, cx);
            });
        } else {
            let secret = matches!(field.kind, FieldKind::Words { secret: true, .. });
            self.field_words.update(cx, |s, cx| {
                s.set_masked(secret, window, cx);
                s.set_value(words, window, cx);
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        cx.notify();
    }

    /// Tab: the next field of words, or the one before, on this page and the ones after it.
    pub(super) fn next_field(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(What::Field(leaf, ix)) = self.marking.writing.as_ref().map(|w| match w.what {
            What::Field(leaf, ix) => What::Field(leaf, ix),
            What::Mark(named) => What::Mark(named),
        }) else {
            return;
        };
        let Some(doc) = self.doc().cloned() else { return };
        let all: Vec<(usize, u32, usize, bool)> = doc
            .leaves
            .iter()
            .enumerate()
            .flat_map(|(page, (leaf, _))| self.marking.fields.get(leaf).into_iter().flat_map(move |f| f.iter().enumerate().map(move |(ix, f)| (page, *leaf, ix, f))))
            .filter_map(|(page, leaf, ix, f)| match f.kind {
                FieldKind::Words { lines, .. } => Some((page, leaf, ix, lines)),
                FieldKind::Choice { typed: true, .. } => Some((page, leaf, ix, false)),
                _ => None,
            })
            .collect();
        let Some(at) = all.iter().position(|f| (f.1, f.2) == (leaf, ix)) else { return };
        let to = if back { (at + all.len() - 1) % all.len() } else { (at + 1) % all.len() };
        self.put_down(window, cx);
        let (page, leaf, ix, lines) = all[to];
        self.write_field(leaf, ix, lines, window, cx);
        if let Some(rect) = self.marking.fields.get(&leaf).and_then(|f| f.get(ix)).map(|f| f.rect) {
            self.go_mark(page, &Mark { rect, ..Mark::new(0, Kind::Box) }, false, cx);
        }
    }

    // -- the keys and the clipboard --------------------------------------------------------------

    /// A key on the pages that is the marks' business. Whether it was.
    pub(super) fn marks_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.framed || self.unmarked {
            return false;
        }
        let m = &e.keystroke.modifiers;
        let cmd = m.secondary(cx) && !m.alt;
        if !(cmd && e.keystroke.key == "z") && self.picked_key(e, window, cx) {
            return true;
        }
        let chosen = self.marking.chosen.filter(|c| self.marking.mark(*c).is_some());
        let may = self.marking.may().mark;
        match (e.keystroke.key.as_str(), chosen) {
            ("z", _) if cmd => self.step_back(m.shift, window, cx),
            ("backspace" | "delete", Some(named)) if !m.modified() && may => self.cut_mark(named, cx),
            ("c", Some(named)) if cmd && !m.shift && self.sel.is_none() => self.copy_mark(named, cx),
            ("x", Some(named)) if cmd && !m.shift && may => {
                self.copy_mark(named, cx);
                self.cut_mark(named, cx);
            }
            ("c", _) if cmd && !m.shift && self.marking.area.is_some() => self.area_copy(cx),
            ("v", _) if cmd && !m.shift => return self.paste_mark(None, cx),
            ("enter", Some(named)) if !m.modified() && may => match self.marking.mark(named).map(|m| m.kind) {
                Some(Kind::Text) => self.write_in(named, window, cx),
                _ => self.open_card(named, window, cx),
            },
            (key @ ("left" | "right" | "up" | "down"), Some(named)) if !cmd && !m.alt && !m.control && may => {
                let Some(mark) = self.marking.mark(named).filter(|m| !m.kind.on_words() && !m.held) else { return false };
                let Some(page) = self.doc().and_then(|d| d.place_of(named.0)) else { return false };
                let (right, down) = ways(self.upright(page));
                let by = if m.shift { 10. } else { 1. };
                let way = match key {
                    "left" => right.map(|v| -v * by),
                    "right" => right.map(|v| v * by),
                    "up" => down.map(|v| -v * by),
                    _ => down.map(|v| v * by),
                };
                // Steps one after another are one step back.
                let same = Some(mark.id << 8 | 1);
                self.change_mark(named, same, |m| m.move_by(way[0], way[1]), cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn copy_mark(&mut self, named: Named, cx: &mut Context<Self>) {
        let Some(mark) = self.marking.mark(named) else { return };
        // What a highlight is over is what a person copies of it.
        let words = if mark.kind.on_words() { self.under_mark(named, &mark).unwrap_or_default() } else { mark.words.clone() };
        let n = COPIED.with(|c| {
            let mut c = c.borrow_mut();
            c.0 += 1;
            c.1 = Some(mark);
            c.0
        });
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(words, format!("{MINE}:{}:{n}", std::process::id())));
    }

    /// The words a mark lies on.
    pub(super) fn under_mark(&self, named: Named, mark: &Mark) -> Option<String> {
        let doc = self.doc()?;
        let page = doc.place_of(named.0)?;
        Some(under(doc, page, mark, &doc.words(page)))
    }

    /// A mark that would stand over one like it, moved a little beside it.
    pub(super) fn beside_others(&self, leaf: u32, mark: &mut Mark) {
        while self.marking.marks(leaf).iter().any(|m| m.kind == mark.kind && (m.rect[0] - mark.rect[0]).abs() < 1. && (m.rect[1] - mark.rect[1]).abs() < 1.) {
            mark.move_by(12., -12.);
        }
    }

    /// A mark on the clipboard put on the page read now, or where a menu was asked for. Whether there was one.
    pub(super) fn paste_mark(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) -> bool {
        let Some(mark) = copied(cx) else { return false };
        if self.refuse(cx) {
            return true;
        }
        let Some(doc) = self.doc().cloned() else { return true };
        let page = at.and_then(|at| self.on_page(at)).map_or_else(|| self.page_now(), |p| p.0);
        let leaf = doc.leaves[page].0;
        let id = self.marking.name();
        let Some(mut mark) = mark.copied(id) else { return true };
        let [x0, y0, x1, y1] = mark.rect;
        let paper = self.paper(page);
        let mid = |a: f64, b: f64| (a + b) / 2.;
        match at.and_then(|at| self.spot(at)) {
            Some((_, _, p)) => mark.move_by(p[0] - mid(x0, x1), p[1] - mid(y0, y1)),
            // Over one like it, a little beside it.
            None => self.beside_others(leaf, &mut mark),
        }
        onto_paper(&mut mark, paper);
        self.put_mark(leaf, mark, true, None, cx);
        true
    }
}

/// All of a mark on the paper, where it has the room.
pub(super) fn onto_paper(mark: &mut Mark, paper: [f64; 4]) {
    let [x0, y0, x1, y1] = mark.rect;
    let into = |a: f64, b: f64, lo: f64, hi: f64| if a < lo { lo - a } else if b > hi { (hi - b).max(lo - a) } else { 0. };
    mark.move_by(into(x0, x1, paper[0], paper[2]), into(y0, y1, paper[1], paper[3]));
}

/// What of a box is on the paper.
fn within(b: [f64; 4], paper: [f64; 4]) -> [f64; 4] {
    [b[0].clamp(paper[0], paper[2]), b[1].clamp(paper[1], paper[3]), b[2].clamp(paper[0], paper[2]), b[3].clamp(paper[1], paper[3])]
}

/// Whether a line's first and last ends are arrows, as the kit has it.
pub(super) fn heads_of(n: u8) -> (bool, bool) {
    (n & 2 != 0, n & 1 != 0)
}

const MINE: &str = "pdf-mark";

thread_local! {
    /// The mark last copied, and which copy it was.
    static COPIED: std::cell::RefCell<(u64, Option<Mark>)> = const { std::cell::RefCell::new((0, None)) };
}

/// The mark on the clipboard, where the last thing copied was one here.
pub(super) fn copied(cx: &App) -> Option<Mark> {
    let said = cx.read_from_clipboard()?.metadata()?.strip_prefix(MINE)?.to_string();
    COPIED.with(|c| {
        let c = c.borrow();
        c.1.clone().filter(|_| said == format!(":{}:{}", std::process::id(), c.0))
    })
}

/// The words of a page a mark lies on.
pub(super) fn under(doc: &Doc, page: usize, mark: &Mark, words: &Words) -> String {
    let Some(up) = doc.pdf.pages().get(page).map(|p| p.initial_transform(true).to_kurbo()) else { return String::new() };
    let lines = mark.quads.iter().map(|q| {
        let all = q.map(|c| up * Place::new(c[0], c[1]));
        let b = all.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]);
        words.inside(b.map(|v| v as f32))
    });
    lines.filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Which way words run and which way is down, on a page that stands turned.
pub(super) fn ways(turn: u8) -> (Spot, Spot) {
    match turn % 4 {
        0 => ([1., 0.], [0., -1.]),
        1 => ([0., 1.], [1., 0.]),
        2 => ([-1., 0.], [0., 1.]),
        _ => ([0., -1.], [-1., 0.]),
    }
}

/// A line held to the eight ways of a compass.
fn square_line(from: Spot, to: Spot) -> Spot {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let (long, step) = (dx.hypot(dy), std::f64::consts::FRAC_PI_4);
    let (s, c) = ((dy.atan2(dx) / step).round() * step).sin_cos();
    [from[0] + long * c, from[1] + long * s]
}

/// A mark drawn to another size by its handle `n`, which is where the pointer is now: `turn` is how its page stands on the screen. With ⇧ held its shape stays.
fn sized(was: &Mark, n: usize, p: Spot, turn: u8, shape: bool) -> Mark {
    let mut now = was.clone();
    // A signature is never drawn out of its shape, and a loupe is round.
    let shape = shape || matches!(was.kind, Kind::Sign | Kind::Loupe);
    if n == TIP && was.kind == Kind::Loupe {
        now.zoom = pdf::turned_to(was, p, turn);
        return now;
    }
    if let (TIP, Some((body, _))) = (n, pdf::shapes::bubble_of(was)) {
        now.strokes = Arc::new(vec![pdf::shapes::bubble(body, p)]);
        now.bound();
        return now;
    }
    if was.kind == Kind::Line {
        let mut ends = was.strokes.first().cloned().unwrap_or_default();
        if ends.len() >= 2 {
            let last = ends.len() - 1;
            let (own, other) = if n == 0 { (0, last) } else { (last, 0) };
            ends[own] = if shape { square_line(ends[other], p) } else { p };
        }
        now.strokes = Arc::new(vec![ends]);
        now.bound();
        return now;
    }
    // Which sides of the box on the paper the handle moves: -1 the lesser, 1 the greater.
    let (x, y) = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)][n.min(7)];
    let (right, down) = ways(turn);
    let side = |axis: usize| (x as f64 * right[axis] + y as f64 * down[axis]).round() as i32;
    let mut b = was.rect;
    for axis in 0..2 {
        match side(axis) {
            -1 => b[axis] = p[axis].min(b[axis + 2] - 2.),
            1 => b[axis + 2] = p[axis].max(b[axis] + 2.),
            _ => {}
        }
    }
    if shape && x != 0 && y != 0 {
        let (w, h) = (was.rect[2] - was.rect[0], was.rect[3] - was.rect[1]);
        let k = ((b[2] - b[0]) / w.max(0.1)).max((b[3] - b[1]) / h.max(0.1));
        for (axis, long) in [(0, w * k), (1, h * k)] {
            if side(axis) == -1 { b[axis] = b[axis + 2] - long } else { b[axis + 2] = b[axis] + long }
        }
    }
    now.fit(b);
    now
}

#[cfg(test)]
mod tests {
    use super::{is_on, sized, square_line, Arc, Kind, Mark};

    #[test]
    fn a_press_is_on_what_is_seen_of_a_mark() {
        let shape = |kind, fill| Mark { rect: [0., 0., 100., 50.], fill, wide: 2., ..Mark::new(1, kind) };
        assert!(is_on(&shape(Kind::Box, None), [1., 20.], 3.) && !is_on(&shape(Kind::Box, None), [50., 25.], 3.));
        assert!(is_on(&shape(Kind::Box, Some([1.; 3])), [50., 25.], 3.));
        assert!(is_on(&shape(Kind::Oval, None), [50., 0.], 3.) && !is_on(&shape(Kind::Oval, None), [2., 2.], 3.) && !is_on(&shape(Kind::Oval, None), [50., 25.], 3.));
        let line = Mark { strokes: Arc::new(vec![vec![[0., 0.], [100., 50.]]]), ..shape(Kind::Line, None) };
        assert!(is_on(&line, [50., 25.], 3.) && !is_on(&line, [80., 10.], 3.));
    }

    #[test]
    fn a_handle_moves_the_side_it_stands_on() {
        let m = Mark { rect: [10., 10., 110., 60.], ..Mark::new(1, Kind::Box) };
        // The lower right corner as the page is read, whose foot is the lesser height on paper.
        assert_eq!(sized(&m, 4, [150., 0.], 0, false).rect, [10., 0., 150., 60.]);
        // Turned a quarter, that corner is the greater of both.
        assert_eq!(sized(&m, 4, [150., 90.], 1, false).rect, [10., 10., 150., 90.]);
        assert_eq!(sized(&m, 4, [210., 60.], 0, true).rect, [10., -40., 210., 60.]);
        // Never through itself.
        assert_eq!(sized(&m, 3, [-50., 0.], 0, false).rect, [10., 10., 12., 60.]);
        let far = square_line([0., 0.], [10., 1.]);
        assert!(far[1].abs() < 1e-9 && far[0] > 10.);
    }
}
