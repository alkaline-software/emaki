//! The parts the grid is drawn in. Panes held still at the top and the left, a window parted in panes that each scroll, and the leaves of Page Layout are one thing here: along each axis the room is cut in zones, each with the lines it shows and how far they are moved. What is drawn, and what is pressed, goes by the zone.

use gridcraft_core::CellRef;
use gridcraft_model::Split;

use super::*;

/// How wide the bar between two panes is.
pub(super) const BAR: f64 = 5.;
/// What a headings' room is in Excel, in points, which its file counts in where a window is parted.
const HEADS: (f32, f32) = (23., 22.);
/// A pane is at least so large, or it is none.
const LEAST: f64 = 24.;

/// A part of the room along one axis.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Zone {
    pub lines: std::ops::Range<u32>,
    /// From where to where it is, from the first cell's corner.
    pub clip: (f64, f64),
    /// A line stands at its place in the sheet less this.
    pub off: f64,
    /// It is held still.
    pub still: bool,
}

/// A window parted. The grid's own place (`SheetPane::at`) is that of the pane in hand.
#[derive(Default)]
pub(super) struct Panes {
    /// How far over and down the parting is, in points of the grid; nothing where there is none.
    size: Cell<(f64, f64)>,
    /// The place of the halves not in hand.
    rest: Rc<Cell<(f64, f64)>>,
    /// The left half is in hand, and the upper one.
    first: Cell<(bool, bool)>,
    /// The parting of the workbook these are of, and the sheet.
    of: Cell<Option<(usize, Option<Split>)>>,
}

fn of<T>(col: bool, pair: (T, T)) -> T {
    if col { pair.0 } else { pair.1 }
}

fn with<T: Copy>(col: bool, pair: (T, T), new: T) -> (T, T) {
    if col { (new, pair.1) } else { (pair.0, new) }
}

impl Geo {
    /// Where a line begins, along either axis.
    pub(super) fn line(&self, col: bool, l: u32) -> f64 {
        if col { self.x(l) } else { self.y(l) }
    }

    pub(super) fn line_at(&self, col: bool, at: f64) -> u32 {
        if col { self.col_at(at) } else { self.row_at(at) }
    }
}

impl SheetPane {
    /// How far over or down the first pane goes, where the window is parted that way.
    pub(super) fn parting(&self, geo: &Geo, col: bool) -> Option<f64> {
        let size = of(col, self.panes.size.get());
        let room = of(col, self.room(geo));
        (size > 0. && !self.paging()).then(|| (size * geo.k).min(room - LEAST).max(0.))
    }

    pub(super) fn parted(&self) -> bool {
        self.panes.size.get() != (0., 0.) && !self.paging()
    }

    /// From where to where the pane in hand is.
    pub(super) fn span(&self, geo: &Geo, col: bool) -> (f64, f64) {
        let room = of(col, self.room(geo));
        if self.paging() {
            return (0., room);
        }
        match self.parting(geo, col) {
            Some(end) if of(col, self.panes.first.get()) => (0., end),
            Some(end) => (end + BAR, room),
            None => (of(col, geo.held_px()), room),
        }
    }

    /// The least and the most place of the pane in hand along an axis.
    pub(super) fn reach_of(&self, geo: &Geo, col: bool) -> (f64, f64) {
        if let Some(l) = self.leaves(geo) {
            return (0., (l.long(col) * geo.k - of(col, self.room(geo))).max(0.));
        }
        self.reach_in(geo, col, self.span(geo, col))
    }

    fn reach_in(&self, geo: &Geo, col: bool, span: (f64, f64)) -> (f64, f64) {
        // A little past the last cell, so the fill handle and the edge of the last column can be taken hold of.
        let least = if self.parting(geo, col).is_some() { -span.0 } else { 0. };
        let n = of(col, (geo.n.1, geo.n.0));
        (least, (geo.line(col, n) + of(col, (40., 24.)) - span.1).max(least))
    }

    /// The parts of the room along an axis. `band`: how far the pane in hand is pulled past its end.
    pub(super) fn zones(&self, geo: &Geo, col: bool, band: f64) -> Vec<Zone> {
        let (room, at) = (of(col, self.room(geo)), of(col, self.at.get()));
        let n = of(col, (geo.n.1, geo.n.0));
        let zone = |clip: (f64, f64), off: f64, least: u32| {
            let lines = if n == 0 || clip.1 <= clip.0 { 0..0 } else { geo.line_at(col, clip.0 + off).max(least)..(geo.line_at(col, clip.1 + off) + 1).min(n).max(least) };
            Zone { lines, clip, off, still: false }
        };
        if let Some(l) = self.leaves(geo) {
            return l.zones(geo, col, at - band, room);
        }
        if let Some(end) = self.parting(geo, col) {
            let (first, rest) = (of(col, self.panes.first.get()), of(col, self.panes.rest.get()));
            let (a, z) = if first { (at - band, rest) } else { (rest, at - band) };
            return vec![zone((0., end), a, 0), zone((end + BAR, room), z, 0)];
        }
        let held = of(col, (geo.held.1, geo.held.0));
        let still = of(col, geo.held_px());
        // The grid pulled past an edge takes what stays in view with it.
        let mut out = vec![zone((still, room), at - band, held)];
        if held > 0 {
            out.push(Zone { lines: 0..held, clip: (0., (still + band.max(0.)).min(room)), off: -band, still: true });
        }
        out
    }

    /// How far a line is moved: as the pane in hand has it.
    pub(super) fn off_of(&self, geo: &Geo, col: bool, line: u32) -> f64 {
        let at = of(col, self.at.get());
        if let Some(l) = self.leaves(geo) {
            return at - l.more(col, l.band(col, line)) * geo.k;
        }
        if line < of(col, (geo.held.1, geo.held.0)) { 0. } else { at }
    }

    /// The place in the sheet a point of the room is over, from the first cell's corner, with how far what is there is moved, and whether it is on the cells.
    pub(super) fn place_under(&self, geo: &Geo, col: bool, pos: f64) -> (f64, f64, bool) {
        let at = of(col, self.at.get());
        if let Some(l) = self.leaves(geo) {
            let j = l.band_near(col, (pos + at) / geo.k);
            let off = at - l.more(col, j) * geo.k;
            let (from, to) = l.lines(col, j);
            let (a, z) = (geo.line(col, from), geo.line(col, to + 1));
            let g = pos + off;
            return (g.clamp(a, (z - 0.01).max(a)), off, g >= a && g < z);
        }
        if let Some(end) = self.parting(geo, col) {
            let first = of(col, self.panes.first.get());
            let off = if (pos < end + BAR / 2.) == first { at } else { of(col, self.panes.rest.get()) };
            return (pos + off, off, true);
        }
        let off = if pos < of(col, geo.held_px()) { 0. } else { at };
        (pos + off, off, true)
    }

    /// The bar between panes a point is on, across and down.
    pub(super) fn bar_at(&self, geo: &Geo, x: f64, y: f64) -> Option<(bool, bool)> {
        let on = |col: bool, pos: f64| self.parting(geo, col).is_some_and(|end| (pos - end - BAR / 2.).abs() <= BAR / 2. + 1.);
        let hit = (on(true, x), on(false, y));
        (hit.0 || hit.1).then_some(hit)
    }

    /// The pane under a point is the one in hand.
    pub(super) fn take_pane(&self, p: Point<Pixels>) {
        let (geo, b) = (self.geo(), self.frame.get());
        let (x, y) = ((f32::from(p.x - b.left()) - geo.num_w) as f64, (f32::from(p.y - b.top()) - geo.head_h) as f64);
        for (col, pos) in [(true, x), (false, y)] {
            let Some(end) = self.parting(&geo, col).filter(|_| pos >= 0.) else { continue };
            let (first, was) = (pos < end + BAR / 2., self.panes.first.get());
            if first != of(col, was) {
                let (at, rest) = (self.at.get(), self.panes.rest.get());
                self.at.set(with(col, at, of(col, rest)));
                self.panes.rest.set(with(col, rest, of(col, at)));
                self.panes.first.set(with(col, was, first));
            }
        }
    }

    /// Every size is another one: what is not in hand goes with it.
    pub(super) fn panes_sized(&self, by: f64) {
        let rest = self.panes.rest.get();
        self.panes.rest.set((rest.0 * by, rest.1 * by));
    }

    /// The bar dragged: what is in either pane stays where it is on the screen.
    pub(super) fn bar_to(&self, geo: &Geo, bars: (bool, bool), p: Point<Pixels>) {
        let (b, room) = (self.frame.get(), self.room(geo));
        let mut size = self.panes.size.get();
        for (col, on, pos) in [(true, bars.0, f32::from(p.x - b.left()) - geo.num_w), (false, bars.1, f32::from(p.y - b.top()) - geo.head_h)] {
            if on {
                size = with(col, size, ((pos as f64 - BAR / 2.).clamp(0.5, (of(col, room) - BAR).max(1.))) / geo.k);
            }
        }
        self.panes.size.set(size);
    }

    /// The bar let go of: at an edge there are no panes that way.
    pub(super) fn bar_done(&mut self, bars: (bool, bool), cx: &mut Context<Self>) {
        let (geo, room) = (self.geo(), self.room(&self.geo()));
        let size = self.panes.size.get();
        let mut left = size;
        for (col, on) in [(true, bars.0), (false, bars.1)] {
            let px = of(col, size) * geo.k;
            if on && (px < LEAST || px > of(col, room) - LEAST - BAR) {
                left = with(col, left, 0.);
                // What is left is the pane that was large.
                let first = self.panes.first.get();
                if of(col, first) != (px >= LEAST) {
                    self.at.set(with(col, self.at.get(), of(col, self.panes.rest.get())));
                }
            }
        }
        if left != size {
            self.panes.size.set(left);
            self.part(left, None, cx);
        }
        self.panes_keep();
        cx.notify();
    }

    /// The window parted at the cell chosen, over it and left of it, or in the middle where that is no place for it; and whole again.
    pub(super) fn part_here(&mut self, cx: &mut Context<Self>) {
        if self.parted() {
            return self.whole_again((true, true), cx);
        }
        self.panes_keep();
        let (geo, at) = (self.geo(), self.at.get());
        let room = self.room(&geo);
        let place = |col: bool| {
            let held = of(col, geo.held_px());
            let (line, off, room) = (of(col, (self.sel.active.1, self.sel.active.0)), of(col, at) - held, of(col, room));
            let x = geo.line(col, line) - if line < of(col, (geo.held.1, geo.held.0)) { 0. } else { off + held };
            (x > LEAST && x < room - LEAST * 2.).then_some(x)
        };
        let (x, y) = (place(true), place(false));
        // Off the first cell it is the middle of the window.
        let (x, y) = if x.is_none() && y.is_none() { (Some(geo.line(true, geo.col_at(room.0 / 2. + at.0)) - at.0), Some(geo.line(false, geo.row_at(room.1 / 2. + at.1)) - at.1)) } else { (x, y) };
        let size = (x.unwrap_or(0.) / geo.k, y.unwrap_or(0.) / geo.k);
        let cell = CellRef::new(geo.row_at(at.1 + size.1 * geo.k + 1.), geo.col_at(at.0 + size.0 * geo.k + 1.));
        self.part(size, Some(cell), cx);
    }

    /// The panes along an axis gone, with what the one in hand shows.
    pub(super) fn whole_again(&mut self, bars: (bool, bool), cx: &mut Context<Self>) {
        let size = self.panes.size.get();
        let left = (if bars.0 { 0. } else { size.0 }, if bars.1 { 0. } else { size.1 });
        self.panes.size.set(left);
        self.part(left, None, cx);
        let at = self.at.get();
        self.scroll_to(at.0, at.1);
        cx.notify();
    }

    /// Says in the workbook how the window is parted, one step to undo.
    fn part(&mut self, size: (f64, f64), cell: Option<CellRef>, cx: &mut Context<Self>) {
        let (x, y) = self.twips(size);
        let mut with = serde_json::json!({ "x": x, "y": y });
        if let Some(c) = cell {
            with["cell"] = serde_json::json!(c.a1());
        } else {
            // As it stands already.
            self.run("view.split", with, cx);
            let now = self.data.book().map(|b| (b.ix(), b.sheet().split));
            self.panes.of.set(now);
            return;
        }
        self.run("view.split", with, cx);
    }

    fn heads(&self) -> (f64, f64) {
        if self.data.book().is_none_or(|b| b.sheet().show_headings) { (HEADS.0 as f64, HEADS.1 as f64) } else { (0., 0.) }
    }

    /// A parting as the file says it.
    fn twips(&self, size: (f64, f64)) -> (f64, f64) {
        let heads = self.heads();
        let one = |v: f64, head: f64| if v > 0. { ((v + head) * 20.).round() } else { 0. };
        (one(size.0, heads.0), one(size.1, heads.1))
    }

    /// The panes as the workbook has them, where that is not what is here: a sheet come to, a step undone.
    pub(super) fn panes_sync(&mut self) {
        let Some(now) = self.data.book().map(|b| (b.ix(), b.sheet().split)) else { return };
        if self.panes.of.get() == Some(now) {
            return;
        }
        let had = self.panes.size.get() != (0., 0.);
        self.panes.of.set(Some(now));
        let Some(s) = now.1 else {
            self.panes.size.set((0., 0.));
            self.panes.first.set((false, false));
            if had {
                let at = self.at.get();
                self.scroll_to(at.0, at.1);
            }
            return;
        };
        let heads = self.heads();
        let size = |v: f32, head: f64| if v > 0. { (v as f64 / 20. - head).max(4.) } else { 0. };
        self.panes.size.set((size(s.x, heads.0), size(s.y, heads.1)));
        self.panes.first.set((s.x > 0. && !s.hand.0, s.y > 0. && !s.hand.1));
        let geo = self.geo();
        let top = self.data.book().map(|b| b.sheet().view_top_left).unwrap_or_default();
        let (mut at, mut rest) = ((0., 0.), (0., 0.));
        for col in [true, false] {
            let line = |c: CellRef| geo.line(col, if col { c.col } else { c.row });
            let start = line(top);
            // Before the window has a size, all there is to go by is the file's.
            let size = of(col, self.panes.size.get()) * geo.k;
            let end = if of(col, self.room(&geo)) > 0. { self.parting(&geo, col).unwrap_or(size) } else { size };
            if size <= 0. {
                at = with(col, at, (start - of(col, geo.held_px())).max(0.));
                continue;
            }
            let last = line(s.cell) - end - BAR;
            let first = of(col, self.panes.first.get());
            at = with(col, at, if first { start } else { last });
            rest = with(col, rest, if first { last } else { start });
        }
        self.at.set(at);
        self.panes.rest.set(rest);
    }

    /// Where the panes are goes into the workbook, which is no change of its own: the first cell of the first pane and, where there is another, how the window is parted.
    pub(super) fn panes_keep(&mut self) {
        let geo = self.geo();
        let first = |col: bool| {
            let (at, rest) = (of(col, self.at.get()), of(col, self.panes.rest.get()));
            if let Some(l) = self.leaves(&geo) {
                let j = l.band_near(col, at / geo.k);
                let g = at - l.more(col, j) * geo.k + 1.;
                let (a, z) = l.lines(col, j);
                let line = geo.line_at(col, g.max(0.)).clamp(a, z);
                return (line, line);
            }
            match self.parting(&geo, col) {
                Some(end) => {
                    let (a, z) = if of(col, self.panes.first.get()) { (at, rest) } else { (rest, at) };
                    (geo.line_at(col, a + 1.), geo.line_at(col, z + end + BAR + 1.))
                }
                None => {
                    let line = geo.line_at(col, at + of(col, geo.held_px()) + 1.);
                    (line, line)
                }
            }
        };
        let (across, down) = (first(true), first(false));
        let top = CellRef::new(down.0, across.0);
        let (x, y) = self.twips(self.panes.size.get());
        let hand = self.panes.first.get();
        let was = self.data.book().and_then(|b| b.sheet().split);
        let split = was.map(|w| {
            let near = |new: f64, old: f32| if (new - old as f64).abs() < 21. { old } else { new as f32 };
            Split { x: near(x, w.x), y: near(y, w.y), cell: CellRef::new(down.1, across.1), hand: (x > 0. && !hand.0, y > 0. && !hand.1) }
        });
        // What is not here yet is not said to be.
        if self.panes.of.get().map(|o| o.1.is_some()) != Some(split.is_some()) || f32::from(self.frame.get().size.height) <= 0. {
            return;
        }
        if let Some(b) = self.data.book_mut() {
            b.left_at(top, split);
            self.panes.of.set(Some((b.ix(), split)));
        }
    }

    /// The bars at the ends of the panes, each to scroll its own.
    pub(super) fn bars(&self, geo: &Geo) -> Vec<(Bar, Option<bool>)> {
        let (frame, room) = (self.frame.get(), self.room(geo));
        let corner = point(frame.left() + px(geo.num_w), frame.top() + px(geo.head_h));
        let rect = |x: (f64, f64), y: (f64, f64)| Bounds::new(corner + point(px(x.0 as f32), px(y.0 as f32)), size(px((x.1 - x.0).max(0.) as f32), px((y.1 - y.0).max(0.) as f32)));
        if !self.parted() {
            let (x, y) = (self.span(geo, true), self.span(geo, false));
            let most = (self.reach_of(geo, true).1, self.reach_of(geo, false).1);
            return vec![(Bar { at: self.at.clone(), base: (0., 0.), axis: None, view: rect(x, y), all: size(px((most.0 + x.1 - x.0) as f32), px((most.1 + y.1 - y.0) as f32)) }, None)];
        }
        let mut out = Vec::new();
        for col in [true, false] {
            let spans = match self.parting(geo, col) {
                Some(end) => vec![((0., end), true), ((end + BAR, of(col, room)), false)],
                None => vec![(self.span(geo, col), false)],
            };
            for (span, first) in spans {
                let mine = self.parting(geo, col).is_none() || of(col, self.panes.first.get()) == first;
                let (least, most) = self.reach_in(geo, col, span);
                let long = px((most - least + span.1 - span.0) as f32);
                let view = if col { rect(span, (0., room.1)) } else { rect((0., room.0), span) };
                let all = if col { size(long, view.size.height) } else { size(view.size.width, long) };
                out.push((Bar { at: if mine { self.at.clone() } else { self.panes.rest.clone() }, base: with(col, (0., 0.), least), axis: Some(col), view, all }, Some(col)));
            }
        }
        out
    }

    /// The bars between the panes, and under the pointer the one that would be taken.
    pub(super) fn paint_bars(&self, b: Bounds<Pixels>, geo: &Geo, theme: &gpui_component::Theme, window: &mut Window) {
        let lit = match (self.grab, self.hit) {
            (Some(Grab::Bars { x, y }), _) | (None, Hit::Bars(x, y)) => (x, y),
            _ => (false, false),
        };
        for col in [true, false] {
            let Some(end) = self.parting(geo, col) else { continue };
            let from = px(end as f32);
            let at = if col { Bounds::new(point(b.left() + px(geo.num_w) + from, b.top()), size(px(BAR as f32), b.size.height)) } else { Bounds::new(point(b.left(), b.top() + px(geo.head_h) + from), size(b.size.width, px(BAR as f32))) };
            window.paint_quad(fill(at, if of(col, lit) { theme.primary.opacity(0.55) } else { theme.border }));
        }
    }
}

/// A pane's place as the toolkit's scrollbar asks for it. `base`: where its beginning is, and `axis`: the way it goes, or both.
#[derive(Clone)]
pub(super) struct Bar {
    at: Rc<Cell<(f64, f64)>>,
    base: (f64, f64),
    axis: Option<bool>,
    view: Bounds<Pixels>,
    all: Size<Pixels>,
}

impl gpui_component::scroll::ScrollbarHandle for Bar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.view
    }
    fn offset(&self) -> Point<Pixels> {
        let (x, y) = self.at.get();
        point(px(-(x - self.base.0) as f32), px(-(y - self.base.1) as f32))
    }
    fn set_offset(&self, to: Point<Pixels>) {
        let new = ((-f32::from(to.x) as f64).max(0.) + self.base.0, (-f32::from(to.y) as f64).max(0.) + self.base.1);
        self.at.set(match self.axis {
            Some(col) => with(col, self.at.get(), of(col, new)),
            None => new,
        });
    }
    fn content_size(&self) -> Size<Pixels> {
        self.all
    }
}
