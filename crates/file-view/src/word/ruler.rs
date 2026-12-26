//! Word's rulers: one over the pages, with the margins, the indents and
//! the tab stops of the paragraph the caret is in, and one down the page's
//! left, with the margins above and below. Each is taken with the pointer
//! and moved, by quarters of a centimeter, or freely with ⌥ held; nothing
//! is changed until it is let go of, and a line down the page shows where
//! it will be.

use wordcraft_doc::props::{TabAlign, TabStop};
use gpui_component::tooltip::ManagedTooltipExt as _;
use wordcraft_geom::Rect;
use wordcraft_layout::Placed;

use super::*;
use crate::widgets::{chosen, tip, Lights as _};

/// How tall the one over the pages is, and how wide the one beside them,
/// which stands in the room the pages leave anyway.
pub(super) const TALL: f32 = 22.;
const WIDE: f32 = 15.;
const CM: f32 = 28.346_457;
/// How near the pointer is to a mark to be on it.
const NEAR: f32 = 6.;

thread_local! {
    /// Whether the rulers show, in every document.
    static OUT: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn out() -> bool {
    OUT.with(|o| {
        let out = o.get().unwrap_or_else(|| crate::kept().ruler.unwrap_or(false));
        o.set(Some(out));
        out
    })
}

pub(super) fn turn(cx: &mut Context<WordPane>) {
    let to = !out();
    OUT.with(|o| o.set(Some(to)));
    crate::on(|ui| ui.ruler = Some(to));
    cx.notify();
}

/// What a ruler has to take.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mark {
    Left,
    First,
    Right,
    Tab(usize),
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
}

/// One taken: where it is now, in points of the page, and whether it has
/// been moved.
#[derive(Clone, Copy)]
pub(super) struct Taken {
    mark: Mark,
    at: f32,
    was: f32,
    /// A tab stop pulled off the ruler goes.
    off: bool,
}

impl Mark {
    /// A margin is a line pulled one way; an indent or a tab stop is a thing
    /// taken hold of.
    fn cursor(self, held: bool) -> Cursor {
        match self {
            Mark::MarginLeft | Mark::MarginRight => Cursor::ColumnWidth,
            Mark::MarginTop | Mark::MarginBottom => Cursor::RowHeight,
            _ if held => Cursor::Grabbing,
            _ => Cursor::Grab,
        }
    }
}

impl Taken {
    pub(super) fn cursor(&self, held: bool) -> Cursor {
        self.mark.cursor(held)
    }
}

/// What the rulers are drawn from: the page, its text's room, and the
/// paragraph's own measures.
#[derive(Clone)]
pub(super) struct Measured {
    page: usize,
    paper: (f32, f32),
    body: Rect,
    /// The column or the cell the paragraph stands in: its left, and how
    /// wide it is.
    column: (f32, f32),
    left: f32,
    first: f32,
    right: f32,
    tabs: Vec<TabStop>,
}

impl Measured {
    fn place(&self, mark: Mark) -> f32 {
        let (x, w) = self.column;
        match mark {
            Mark::Left => x + self.left,
            Mark::First => x + self.left + self.first,
            Mark::Right => x + w - self.right,
            Mark::Tab(i) => x + self.tabs.get(i).map_or(0., |t| t.pos),
            Mark::MarginLeft => self.body.x,
            Mark::MarginRight => self.body.x + self.body.w,
            Mark::MarginTop => self.body.y,
            Mark::MarginBottom => self.body.y + self.body.h,
        }
    }

    /// The mark under a place on the ruler over the pages, `low` in its
    /// lower half: where two stand on one spot, the first line's is above
    /// and the rest below, as they are drawn.
    fn over(&self, x: f32, near: f32, low: bool) -> Option<Mark> {
        let on = |m: Mark| (self.place(m) - x).abs() <= near;
        let marks = if low { [Mark::Left, Mark::Right, Mark::First] } else { [Mark::First, Mark::Right, Mark::Left] };
        marks.into_iter().find(|m| on(*m)).or_else(|| (0..self.tabs.len()).map(Mark::Tab).find(|m| on(*m))).or_else(|| [Mark::MarginLeft, Mark::MarginRight].into_iter().find(|m| on(*m)))
    }
}

/// A place by quarters of a centimeter from where the ruler counts.
fn stepped(at: f32, zero: f32, free: bool) -> f32 {
    if free { at } else { zero + ((at - zero) / (CM / 4.)).round() * (CM / 4.) }
}

impl WordPane {
    /// How far the rulers are out, from none to all.
    pub(super) fn ruled(&self) -> f32 {
        chosen("word-rulers", out() && !self.as_sheet() && !self.alone)
    }

    pub(super) fn measured(&self, layout: &DocLayout) -> Option<Measured> {
        let at = &self.session.sel.focus;
        let hint = self.session.page_hint;
        let page = layout.caret_on(at, hint).map_or(hint, |c| c.page);
        let p = layout.pages.get(page)?;
        let how = self.session.doc.styles.resolve_para(&self.session.doc.para_at(at)?.props);
        let x = p.items.iter().chain(&p.header).chain(&p.footer).find_map(|i| match i {
            Placed::Lines { story, path, x, .. } if *story == at.story && *path == at.path => Some(*x),
            _ => None,
        });
        let wide = {
            let columns = self.section().map(|s| s.columns.clone()).unwrap_or_default();
            let n = columns.count.max(1) as f32;
            let mut left = p.body.x;
            let each: Vec<(f32, f32)> = (0..columns.count.max(1) as usize).map(|i| {
                let (w, gap) = columns.widths.get(i).copied().unwrap_or(((p.body.w - columns.space * (n - 1.)) / n, columns.space));
                let this = (left, w);
                left += w + gap;
                this
            }).collect();
            // A cell's own room is as far as its table's next column.
            match self.cell_room(at) {
                Some(w) => w,
                None => each.iter().find(|(l, _)| x.is_none_or(|x| (x - l).abs() < 2.)).map_or(p.body.w, |e| e.1),
            }
        };
        Some(Measured { page, paper: (p.w - p.markup, p.h), body: p.body, column: (x.unwrap_or(p.body.x), wide), left: how.indent_left, first: how.indent_first, right: how.indent_right, tabs: how.tabs.iter().filter(|t| t.align != TabAlign::Clear).copied().collect() })
    }

    /// How wide the cell the caret is in is, inside its margins.
    fn cell_room(&self, at: &Pos) -> Option<f32> {
        let (_, _, column) = at.path.cell()?;
        let table = self.table_here()?;
        let m = table.props.cell_margins;
        table.grid.get(column).map(|w| (w - m.map_or(10.8, |m| m[1] + m[3])).max(10.))
    }

    /// The mark of a ruler under a point of the window.
    fn mark_under(&mut self, down: bool, at: Point<Pixels>) -> Option<Mark> {
        let layout = self.session.layout();
        let m = self.measured(&layout)?;
        let zoom = self.zoom_on(&layout, m.page);
        let page = self.places.borrow().get(m.page).copied()?;
        let near = NEAR / zoom;
        if down {
            let y = f32::from(at.y - page.top()) / zoom;
            return [Mark::MarginTop, Mark::MarginBottom].into_iter().find(|k| (m.place(*k) - y).abs() <= near);
        }
        let low = self.ruler_at.get().is_none_or(|b| at.y > b.center().y);
        m.over(f32::from(at.x - page.left()) / zoom, near, low)
    }

    fn ruler_over(&mut self, down: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let cursor = match &self.taken {
            Some(taken) => taken.cursor(true),
            None => self.mark_under(down, at).map_or(Cursor::Arrow, |mark| mark.cursor(false)),
        };
        if cursor != self.ruler_cursor {
            self.ruler_cursor = cursor;
            cx.notify();
        }
    }

    fn ruler_press(&mut self, down: bool, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let layout = self.session.layout();
        let Some(m) = self.measured(&layout) else { return };
        let zoom = self.zoom_on(&layout, m.page);
        let Some(page) = self.places.borrow().get(m.page).copied() else { return };
        let mark = if down {
            self.mark_under(true, e.position)
        } else {
            let x = f32::from(e.position.x - page.left()) / zoom;
            self.mark_under(false, e.position).or_else(|| {
                // Nothing there: a tab stop, where the text can go.
                let (left, wide) = m.column;
                if x <= left || x >= left + wide {
                    return None;
                }
                let at = stepped(x, left, e.modifiers.alt) - left;
                self.run("para.tabs", json!({"set": [{"pos": at, "align": TABS[self.tab_kind].0}]}), cx);
                let layout = self.session.layout();
                let i = self.measured(&layout)?.tabs.iter().position(|t| (t.pos - at).abs() < 0.6)?;
                Some(Mark::Tab(i))
            })
        };
        let Some(mark) = mark else { return };
        let layout = self.session.layout();
        let at = self.measured(&layout).map_or(0., |m| m.place(mark));
        self.taken = Some(Taken { mark, at, was: at, off: false });
        cx.notify();
    }

    /// The pointer moved with a mark in hand.
    pub(super) fn ruler_pull(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            return self.ruler_drop(cx);
        }
        let layout = self.session.layout();
        let (Some(m), Some(mut taken)) = (self.measured(&layout), self.taken) else { return };
        let zoom = self.zoom_on(&layout, m.page);
        let Some(page) = self.places.borrow().get(m.page).copied() else { return };
        let free = e.modifiers.alt;
        let (left, wide) = m.column;
        let (x, y) = (f32::from(e.position.x - page.left()) / zoom, f32::from(e.position.y - page.top()) / zoom);
        // The words keep some room between two margins or two indents.
        const LEAST: f32 = 36.;
        taken.at = match taken.mark {
            Mark::MarginTop => stepped(y, 0., free).clamp(0., m.body.y + m.body.h - LEAST),
            Mark::MarginBottom => stepped(y, m.paper.1, free).clamp(m.body.y + LEAST, m.paper.1),
            Mark::MarginLeft => stepped(x, 0., free).clamp(0., m.body.x + m.body.w - LEAST),
            Mark::MarginRight => stepped(x, m.paper.0, free).clamp(m.body.x + LEAST, m.paper.0),
            Mark::Left | Mark::First => stepped(x, left, free).clamp(0., m.place(Mark::Right) - LEAST / 2.),
            Mark::Right => stepped(x, left, free).clamp(m.place(Mark::Left) + LEAST / 2., m.paper.0),
            Mark::Tab(_) => stepped(x, left, free).clamp(left + 1., left + wide),
        };
        if let (Mark::Tab(_), Some(ruler)) = (taken.mark, self.ruler_at.get()) {
            taken.off = e.position.y > ruler.bottom() + px(24.) || e.position.y < ruler.top() - px(24.);
        }
        self.taken = Some(taken);
        cx.notify();
    }

    /// Let go of: it is made so.
    pub(super) fn ruler_drop(&mut self, cx: &mut Context<Self>) {
        let Some(taken) = self.taken.take() else { return };
        cx.notify();
        let layout = self.session.layout();
        let Some(m) = self.measured(&layout) else { return };
        if (taken.at - taken.was).abs() < 0.05 && !taken.off {
            return;
        }
        let (left, wide) = m.column;
        let gutter = self.section().map_or(0., |s| s.gutter);
        match taken.mark {
            // The first line and the rest move together, as Word's box
            // under the two does.
            Mark::Left => self.act("para.indents", json!({"left": taken.at - left}), cx),
            Mark::First => self.act("para.indents", json!({"firstLine": taken.at - left - m.left}), cx),
            Mark::Right => self.act("para.indents", json!({"right": left + wide - taken.at}), cx),
            Mark::MarginLeft => self.act("layout.margins", json!({"left": (taken.at - gutter).max(0.)}), cx),
            Mark::MarginRight => self.act("layout.margins", json!({"right": m.paper.0 - taken.at}), cx),
            Mark::MarginTop => self.act("layout.margins", json!({"top": taken.at}), cx),
            Mark::MarginBottom => self.act("layout.margins", json!({"bottom": m.paper.1 - taken.at}), cx),
            Mark::Tab(i) => {
                let Some(tab) = m.tabs.get(i).copied() else { return };
                let mut with = json!({"clear": [tab.pos]});
                if !taken.off {
                    with["set"] = json!([TabStop { pos: taken.at - left, ..tab }]);
                }
                self.act("para.tabs", with, cx);
            }
        }
    }

    /// Where the line down or across the page is while a mark is in hand:
    /// its page, its place, and whether it goes down.
    pub(super) fn ruler_line(&self, layout: &DocLayout) -> Option<(usize, f32, bool)> {
        let taken = self.taken.filter(|t| !t.off)?;
        Some((self.measured(layout)?.page, taken.at, !matches!(taken.mark, Mark::MarginTop | Mark::MarginBottom)))
    }

    /// The ruler over the pages, `amount` of the way out.
    pub(super) fn render_ruler(&self, layout: &DocLayout, amount: f32, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if amount <= 0. {
            return None;
        }
        let m = self.measured(layout);
        let zoom = m.as_ref().map_or(1., |m| self.zoom_on(layout, m.page));
        let (places, taken, look) = (self.places.clone(), self.taken, Look::of(theme));
        let at = self.ruler_at.clone();
        let kind = TABS[self.tab_kind];
        let corner = div()
            .id("word-tab-kind")
            .absolute()
            .left_0()
            .top_0()
            .w(px(TALL))
            .h(px(TALL))
            .bg(theme.background)
            .cursor_pointer()
            .lights("word-tab-kind", theme.foreground.opacity(0.07))
            .managed_tooltip(move |window, cx| tip(t(kind.1), window, cx))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation()
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.tab_kind = (this.tab_kind + 1) % TABS.len();
                cx.notify();
            }))
            .child(canvas(|_, _, _| (), move |b, _, window, _| tab(kind.2, b.center() + point(px(0.), px(3.)), look.ink, window)).size_full());
        Some(
            div()
                .relative()
                .w_full()
                .h(px(TALL * amount))
                .flex_shrink_0()
                .overflow_hidden()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .id("word-ruler")
                        .absolute()
                        .inset_0()
                        .pointer(self.ruler_cursor)
                        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.ruler_over(false, e.position, cx)))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.ruler_press(false, e, window, cx)))
                        .child(canvas(move |bounds, _, _| at.set(Some(bounds)), move |b, _, window, cx| {
                            let Some((m, page)) = m.and_then(|m| Some((m.clone(), places.borrow().get(m.page).copied()?))) else { return };
                            window.with_content_mask(Some(ContentMask { bounds: b }), |window| m.across(b, page.left(), zoom, taken, look, window, cx));
                        }).size_full()),
                )
                .child(corner)
                .into_any_element(),
        )
    }

    /// The ruler down the pages' left.
    pub(super) fn render_side_ruler(&self, layout: &DocLayout, amount: f32, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if amount <= 0. {
            return None;
        }
        let m = self.measured(layout)?;
        let zoom = self.zoom_on(layout, m.page);
        let (places, taken, look) = (self.places.clone(), self.taken, Look::of(theme));
        Some(
            div()
                .id("word-side-ruler")
                .absolute()
                .left(px(1.))
                .top_0()
                .bottom_0()
                .w(px(WIDE))
                .opacity(amount)
                .pointer(self.ruler_cursor)
                .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.ruler_over(true, e.position, cx)))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.ruler_press(true, e, window, cx)))
                .child(canvas(|_, _, _| (), move |b, _, window, cx| {
                    let Some(page) = places.borrow().get(m.page).copied() else { return };
                    window.with_content_mask(Some(ContentMask { bounds: b }), |window| m.down(b, page.top(), zoom, taken, look, window, cx));
                }).size_full())
                .into_any_element(),
        )
    }
}

/// The kinds of tab stop a press on the ruler puts down, by the engine's
/// name and by their own.
const TABS: [(&str, &str, TabAlign); 4] = [("left", phrase("Left Tab"), TabAlign::Left), ("center", phrase("Center Tab"), TabAlign::Center), ("right", phrase("Right Tab"), TabAlign::Right), ("decimal", phrase("Decimal Tab"), TabAlign::Decimal)];

#[derive(Clone, Copy)]
struct Look {
    ink: Hsla,
    pale: Hsla,
    /// The ground of the text's room, and of the margins.
    room: Hsla,
    edge: Hsla,
    lit: Hsla,
}

impl Look {
    fn of(theme: &gpui_component::Theme) -> Self {
        let dark = theme.mode.is_dark();
        Look { ink: theme.foreground.opacity(0.75), pale: theme.muted_foreground, room: if dark { theme.foreground.opacity(0.13) } else { gpui::white() }, edge: theme.foreground.opacity(if dark { 0.05 } else { 0.07 }), lit: theme.primary }
    }
}

/// A tab stop's sign, its foot at a point.
fn tab(kind: TabAlign, at: Point<Pixels>, ink: Hsla, window: &mut Window) {
    let bar = |x: f32, y: f32, w: f32, h: f32, window: &mut Window| window.paint_quad(fill(Bounds::new(at + point(px(x), px(y)), size(px(w), px(h))), ink));
    bar(-0.75, -6., 1.5, 6., window);
    match kind {
        TabAlign::Right => bar(-5., -1.5, 5.75, 1.5, window),
        TabAlign::Center | TabAlign::Decimal => bar(-4., -1.5, 8., 1.5, window),
        TabAlign::Bar => {}
        _ => bar(-0.75, -1.5, 5.75, 1.5, window),
    }
    if kind == TabAlign::Decimal {
        bar(2., -5., 1.75, 1.75, window);
    }
}

/// A number on a ruler, its middle at a point.
fn number(n: i32, at: Point<Pixels>, ink: Hsla, window: &mut Window, cx: &mut App) {
    let words: SharedString = n.to_string().into();
    let run = TextRun { len: words.len(), font: window.text_style().font(), color: ink, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(words, px(9.), &[run], None);
    let _ = line.paint(at - point(line.width() / 2., px(6.)), px(12.), TextAlign::Left, None, window, cx);
}

impl Measured {
    /// Every centimeter's number, or every second or fifth where they
    /// stand close.
    fn every(zoom: f32) -> i32 {
        let cm = CM * zoom;
        if cm >= 20. { 1 } else if cm >= 11. { 2 } else { 5 }
    }

    /// The numbers and the ticks between two places, counted from a third.
    fn ticks(from: f32, to: f32, zero: f32, zoom: f32, mut put: impl FnMut(f32, Option<i32>)) {
        let every = Self::every(zoom);
        for half in (((from - zero) / CM * 2.).ceil() as i32)..=(((to - zero) / CM * 2.).floor() as i32) {
            let at = zero + half as f32 * CM / 2.;
            if half == 0 || (every > 1 && half % 2 != 0) {
                continue;
            }
            let n = half / 2;
            put(at, (half % 2 == 0 && n % every == 0).then_some(n.abs()));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn across(&self, b: Bounds<Pixels>, left: Pixels, zoom: f32, taken: Option<Taken>, look: Look, window: &mut Window, cx: &mut App) {
        let x = |at: f32| left + px(at * zoom);
        let place = |mark: Mark| taken.filter(|t| t.mark == mark).map_or(self.place(mark), |t| t.at);
        let (top, tall) = (b.bottom() - px(18.), px(13.));
        let band = |from: f32, to: f32| Bounds::from_corners(point(x(from), top), point(x(to), top + tall));
        let (ml, mr) = (place(Mark::MarginLeft), place(Mark::MarginRight));
        window.paint_quad(fill(band(0., self.paper.0), look.edge).corner_radii(px(3.)));
        window.paint_quad(fill(band(ml, mr), look.room).corner_radii(px(3.)));
        let middle = top + tall / 2.;
        Self::ticks(0., self.paper.0, self.column.0, zoom, |at, n| match n {
            Some(n) => number(n, point(x(at), middle), look.pale, window, cx),
            None => window.paint_quad(fill(Bounds::new(point(x(at), middle - px(2.)), size(px(1.), px(4.))), look.pale.opacity(0.6))),
        });
        for (i, stop) in self.tabs.iter().enumerate() {
            let held = taken.filter(|t| t.mark == Mark::Tab(i));
            if held.is_none_or(|t| !t.off) {
                tab(stop.align, point(x(place(Mark::Tab(i))), top + tall - px(1.)), if held.is_some() { look.lit } else { look.ink }, window);
            }
        }
        // The first line goes with the left indent as that is moved.
        let by = taken.filter(|t| t.mark == Mark::Left).map_or(0., |t| t.at - t.was);
        for (mark, at, down) in [(Mark::First, place(Mark::First) + by, true), (Mark::Left, place(Mark::Left), false), (Mark::Right, place(Mark::Right), false)] {
            let ink = if taken.is_some_and(|t| t.mark == mark) { look.lit } else { look.ink };
            let (tip_y, base) = if down { (top + px(5.), top - px(2.)) } else { (top + tall - px(4.), top + tall + px(3.)) };
            let mut path = PathBuilder::fill();
            path.move_to(point(x(at), tip_y));
            path.line_to(point(x(at) + px(4.5), base));
            path.line_to(point(x(at) - px(4.5), base));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn down(&self, b: Bounds<Pixels>, top: Pixels, zoom: f32, taken: Option<Taken>, look: Look, window: &mut Window, cx: &mut App) {
        let y = |at: f32| top + px(at * zoom);
        let place = |mark: Mark| taken.filter(|t| t.mark == mark).map_or(self.place(mark), |t| t.at);
        let band = |from: f32, to: f32| Bounds::from_corners(point(b.left() + px(1.), y(from)), point(b.right() - px(1.), y(to)));
        window.paint_quad(fill(band(0., self.paper.1), look.edge).corner_radii(px(3.)));
        window.paint_quad(fill(band(place(Mark::MarginTop), place(Mark::MarginBottom)), look.room).corner_radii(px(3.)));
        Self::ticks(0., self.paper.1, self.body.y, zoom, |at, n| match n {
            Some(n) => number(n, point(b.center().x, y(at)), look.pale, window, cx),
            None => window.paint_quad(fill(Bounds::new(point(b.center().x - px(2.), y(at)), size(px(4.), px(1.))), look.pale.opacity(0.6))),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{stepped, Mark, Measured, CM};
    use wordcraft_doc::props::{TabAlign, TabStop};
    use wordcraft_geom::Rect;

    #[test]
    fn a_mark_is_found_where_it_is_drawn() {
        let m = Measured { page: 0, paper: (600., 800.), body: Rect::new(70., 70., 460., 660.), column: (70., 460.), left: 36., first: -36., right: 0., tabs: vec![TabStop { pos: 200., align: TabAlign::Right, leader: Default::default() }] };
        assert_eq!(m.over(106., 4., true), Some(Mark::Left));
        // The first line hangs back to the margin, and is taken before it.
        assert_eq!(m.over(70., 4., false), Some(Mark::First));
        assert_eq!(m.over(530., 4., true), Some(Mark::Right));
        assert_eq!(m.over(271., 4., true), Some(Mark::Tab(0)));
        assert_eq!(m.over(400., 4., true), None);
        assert_eq!(stepped(100., 0., true), 100.);
        assert!((stepped(100., 0., false) / (CM / 4.)).fract().abs() < 1e-3);
        let mut seen = Vec::new();
        Measured::ticks(0., 5. * CM, 2. * CM, 1.3, |_, n| seen.extend(n));
        assert_eq!(seen, [2, 1, 1, 2, 3]);
    }
}
