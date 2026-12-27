//! What stands beside a file, inside its sheet: its pages small, or its
//! headings, folded and unfolded, with a field that finds one. A PDF, a
//! Word document, a deck and a text with headings all have this one panel,
//! drawn once here, and each says what is in it. Its edge is dragged to
//! another width, the same beside every file.
//!
//! It moves only for a press (`Panel::turn`). A tab shown, a file read or a
//! window narrowed finds it there or away, with nothing played: the
//! panel's coming keyed on the file that showed played its going over the
//! next one.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use cursors::{Cursor, Pointer as _};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{v_flex, ActiveTheme as _, Icon, Sizable as _};

use crate::widgets::Lights as _;
use crate::reader::{places, search};
use crate::widgets::{hover_layer, mix, swallow_click, weighted, Glide, Motion, SLIDE, Swap};

pub use crate::reader::places::Beside;

const LEAST: f32 = 128.;
const MOST: f32 = 420.;
/// What the file keeps however wide it is pulled.
const FILE_LEAST: f32 = 260.;
/// A heading's row, and the room at each side of the list.
const ROW: f32 = crate::touch::by(27., 40.);
pub const PAD: f32 = 8.;
/// What a small page's row has besides its picture: its number and the room
/// around both.
const THUMB_ROW: f32 = crate::touch::by(34., 44.);

/// A heading as the panel has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub title: String,
    pub depth: usize,
    /// It has headings under it.
    pub kids: bool,
    /// There is a place it goes to.
    pub goes: bool,
}

/// Headings by their levels, as headings of the panel: the least level at
/// the edge.
pub fn heads_by_level(heads: impl Iterator<Item = (usize, String)>) -> Vec<Head> {
    let all: Vec<(usize, String)> = heads.collect();
    let least = all.iter().map(|h| h.0).min().unwrap_or(0);
    let deeper: Vec<bool> = (0..all.len()).map(|ix| all.get(ix + 1).is_some_and(|next| next.0 > all[ix].0)).collect();
    all.into_iter().zip(deeper).map(|((level, title), kids)| Head { title, depth: level - least, kids, goes: true }).collect()
}

/// A page small in the list.
pub struct Thumb {
    pub page: usize,
    pub size: (f32, f32),
    pub image: Option<Arc<RenderImage>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Pull {
    from: f32,
    wide: f32,
}

/// A small page carried to another place among the rest.
#[derive(Clone, Copy)]
pub struct Carry {
    pub from: usize,
    /// Before which page it would stand.
    pub to: usize,
    /// It has gone far enough to be more than a press.
    pub moved: bool,
    at: Point<Pixels>,
}

impl Carry {
    /// One let go before `to`, carried by a hand of the owner's own.
    pub(crate) fn over(from: usize, to: usize) -> Self {
        Carry { from, to, moved: true, at: Point::default() }
    }
}

/// A box dragged over small pages to choose them, in the points of the list they are in, and what was chosen before it where it adds to that.
#[derive(Clone)]
pub(crate) struct Lasso<T> {
    from: (f32, f32),
    last: (f32, f32),
    /// It has gone far enough to be more than a press.
    pub(crate) moved: bool,
    pub(crate) had: Vec<T>,
}

impl<T> Lasso<T> {
    pub(crate) fn new(from: (f32, f32), had: Vec<T>) -> Self {
        Lasso { from, last: from, moved: false, had }
    }

    /// Drawn on to a point. Whether it is a box by now.
    pub(crate) fn to(&mut self, to: (f32, f32)) -> bool {
        self.last = to;
        self.moved |= (to.0 - self.from.0).hypot(to.1 - self.from.1) >= 4.;
        self.moved
    }

    pub(crate) fn bounds(&self) -> [f32; 4] {
        let ((a, b), (c, d)) = (self.from, self.last);
        [a.min(c), b.min(d), a.max(c), b.max(d)]
    }

    pub(crate) fn draw(&self, theme: &gpui_component::Theme) -> Div {
        let [x0, y0, x1, y1] = self.bounds();
        div().absolute().left(px(x0)).top(px(y0)).w(px(x1 - x0)).h(px(y1 - y0)).rounded(px(3.)).border_1().border_color(theme.primary.opacity(0.7)).bg(theme.primary.opacity(0.1))
    }
}

type Rows = Rc<Vec<(usize, bool)>>;

/// What has a panel, and what a press in it does.
pub trait Paneled: Sized + 'static {
    fn panel(&mut self) -> &mut Panel;
    /// How wide the sheet is, the panel's room in it.
    fn panel_room(&self) -> f32;
    /// A heading was chosen, by its place among the headings.
    fn panel_head(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>);
    /// A page was chosen.
    fn panel_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>);
    /// A right click on a page.
    fn panel_page_menu(&mut self, _page: usize, _at: Point<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Whether its pages can be carried into another order.
    fn panel_carries(&self) -> bool {
        false
    }
    /// Whether several of its pages can be chosen at once (`Panel::picked`).
    fn panel_picks(&self) -> bool {
        false
    }
    /// A page was pressed, with what keys held.
    fn panel_press(&mut self, page: usize, _held: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        self.panel_page(page, window, cx);
    }
    /// A dragged box is over these pages, and adds to those chosen before it; none, and nothing before it, is a press beside every page.
    fn panel_boxed(&mut self, _pages: &[usize], _had: &[usize], _cx: &mut Context<Self>) {}
    /// One was let go.
    fn panel_carried(&mut self, _carry: &Carry, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// The other of the two was chosen, and is to be kept.
    fn panel_turned(&mut self, _cx: &mut Context<Self>) {}
}

pub struct Panel {
    what: Beside,
    /// What it shows as it goes, and as it comes again.
    was: Beside,
    /// How far out it is, on its way since the press that turned it.
    way: Glide,
    /// How much of its width is out in this draw, 0 to 1.
    out: f32,
    wide: f32,
    pub filter: Option<Entity<InputState>>,
    pub scroll: ScrollHandle,
    heads: Rc<Vec<Head>>,
    folded: HashSet<usize>,
    /// How many times the headings or what is folded changed.
    changes: u64,
    rows: RefCell<Option<(String, u64, Rows)>>,
    pull: Option<Pull>,
    carry: Option<Carry>,
    let_go: bool,
    lasso: Option<Lasso<usize>>,
    /// The pages chosen, where several can be: said before each draw.
    pub picked: HashSet<usize>,
    /// The file has a list of marks besides.
    pub marks: bool,
    /// The page or the row last brought into view in it.
    here: Option<(Beside, usize)>,
    motion: Motion,
    /// The one of the two it shows as it is changed for the other, how far
    /// down that one was scrolled, and whether it is the one being drawn.
    swap: Swap<Beside>,
    gone_at: f32,
    held: bool,
    /// How wide and tall the place the product lists it in is, while that is
    /// open (`Navigation::Apart`).
    apart: Option<(f32, f32)>,
    /// Beside its file wherever the product lists others: one that is only looked
    /// at has no other place for it.
    pub(crate) stays: bool,
}

impl Panel {
    pub fn new(filter: Option<Entity<InputState>>) -> Self {
        Panel {
            what: Beside::None,
            was: Beside::Pages,
            way: Glide::rest(0., SLIDE),
            out: 0.,
            wide: 0.,
            filter,
            scroll: ScrollHandle::new(),
            heads: Default::default(),
            folded: HashSet::new(),
            changes: 0,
            rows: Default::default(),
            pull: None,
            carry: None,
            let_go: false,
            lasso: None,
            picked: HashSet::new(),
            marks: false,
            here: None,
            motion: Motion::default(),
            swap: Swap::default(),
            gone_at: 0.,
            held: false,
            apart: None,
            stays: false,
        }
    }

    pub fn what(&self) -> Beside {
        self.what
    }

    pub fn is_out(&self) -> bool {
        self.apart.is_some() || !self.elsewhere() && self.what != Beside::None
    }

    /// Whether it is the product's to list, in a place of its own.
    fn elsewhere(&self) -> bool {
        !self.stays && is_apart()
    }

    /// Listed in a place of the product's, this large, or in none now.
    pub fn stand(&mut self, room: Option<(f32, f32)>) {
        self.apart = room;
        self.wide = room.map_or(self.wide, |r| r.0);
    }

    /// How tall it stands: its own place, or the file's sheet, `beside` tall.
    pub fn tall(&self, beside: f32) -> f32 {
        self.apart.map_or(beside, |r| r.1)
    }

    /// There or away with nothing played: a place kept, another file.
    pub fn set(&mut self, what: Beside) {
        self.what = what;
        if what != Beside::None {
            self.was = what;
        }
        self.way = Glide::rest(if what != Beside::None { 1. } else { 0. }, SLIDE);
        self.swap = Swap::default();
    }

    /// The other of the two chosen: the one goes as the other comes.
    fn change(&mut self, to: Beside) {
        self.gone_at = -f32::from(self.scroll.offset().y);
        (self.what, self.was, self.here) = (to, to, None);
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    /// The one still on its way out in this draw, where it shows `what`. It
    /// is drawn as ever between `hold(true)` and `hold(false)`, and stays
    /// where it was scrolled to.
    pub fn going(&mut self, what: Beside) -> Option<Beside> {
        self.swap.head(what);
        self.swap.seen().into_iter().map(|(k, _)| k).find(|k| *k != what)
    }

    pub fn hold(&mut self, on: bool) {
        self.held = on;
    }

    /// How far down the list being drawn is scrolled.
    fn at(&self) -> f32 {
        if self.held { self.gone_at } else { -f32::from(self.scroll.offset().y) }
    }

    /// Out or away at a press. A second press while it moves turns it back
    /// from where it had got.
    pub fn turn(&mut self, to: Beside) {
        if (to == Beside::None) != (self.what == Beside::None) {
            self.way.head(if to == Beside::None { 0. } else { 1. });
        }
        self.what = to;
        if to != Beside::None {
            self.was = to;
        }
    }

    /// Before the sheet is laid out: how far out it is, in a sheet this
    /// wide.
    pub fn step(&mut self, room: f32) {
        // Apart from the file it takes none of its room.
        if self.elsewhere() {
            self.out = 0.;
            return;
        }
        self.out = self.way.now();
        let mut kept = places::kept();
        kept.side = kept.side.clamp(LEAST, MOST);
        // The window may be narrower than it was pulled for.
        self.wide = kept.side.min((room - FILE_LEAST).clamp(LEAST, MOST)).round();
    }

    pub fn moving(&self) -> bool {
        !self.elsewhere() && !self.way.done()
    }

    pub fn pulling(&self) -> bool {
        self.pull.is_some()
    }

    /// The room it takes in this draw, and how wide it is once it is out.
    pub fn takes(&self) -> f32 {
        (self.wide * self.out).round()
    }

    pub fn wide(&self) -> f32 {
        self.wide
    }

    /// What it shows in this draw, where the file has headings or none.
    pub fn shows(&self, heads: bool, pages: bool) -> Beside {
        // Not chosen by anyone yet: the headings where there are some.
        if self.apart.is_some() && self.what == Beside::None && heads {
            return Beside::Contents;
        }
        match self.was {
            Beside::Marks if self.marks => Beside::Marks,
            Beside::Contents if heads || !pages => Beside::Contents,
            _ if pages => Beside::Pages,
            _ => Beside::Contents,
        }
    }

    pub fn has_heads(&self) -> bool {
        !self.heads.is_empty()
    }

    /// The file's headings, with those it says are folded, or with what is
    /// folded here where it says nothing: the same file, changed.
    pub fn take_heads(&mut self, heads: Vec<Head>, folded: Option<HashSet<usize>>) {
        match folded {
            Some(folded) => self.folded = folded,
            None => self.folded.retain(|ix| heads.get(*ix).is_some_and(|h| h.kids)),
        }
        self.heads = Rc::new(heads);
        self.changes += 1;
    }

    /// What scrolls in it, for the window's router.
    pub fn scroller(&self) -> Option<ScrollHandle> {
        (self.out > 0. || self.apart.is_some()).then(|| self.scroll.clone())
    }

    /// A row brought into view where it is not.
    fn keep(&self, top: f32, tall: f32) {
        let room = f32::from(self.scroll.bounds().size.height);
        if room <= tall {
            return;
        }
        let seen = -f32::from(self.scroll.offset().y);
        let to = if top < seen { top - PAD } else if top + tall > seen + room - PAD { top + tall + PAD - room } else { return };
        self.scroll.set_offset(point(px(0.), px(-to.max(0.))));
    }

    // -- the pages ------------------------------------------------------------

    /// How large a page is in the list: as wide as the list, a tall one no
    /// taller than one and a half of that.
    pub fn thumb(&self, (w, h): (f32, f32)) -> (f32, f32) {
        let most = (self.wide - 2. * PAD - 20.).max(60.);
        let k = (most / w.max(1.)).min(most * 1.5 / h.max(1.));
        (w * k, h * k)
    }

    /// The heights the small pages begin at, and where the last ends.
    pub fn tops(&self, sizes: impl Iterator<Item = (f32, f32)>) -> Vec<f32> {
        let mut y = 0.;
        let mut out = vec![0.];
        for size in sizes {
            y += self.thumb(size).1 + THUMB_ROW;
            out.push(y);
        }
        out
    }

    /// Those in view in a list this tall.
    pub fn seen(&self, tops: &[f32], tall: f32) -> Range<usize> {
        let top = self.at() - PAD;
        let first = tops.partition_point(|y| *y <= top).saturating_sub(1).min(tops.len() - 1);
        first..tops.partition_point(|y| *y < top + tall).min(tops.len() - 1).max(first)
    }

    /// The rows in view of a list of them, each `row` tall.
    pub fn rows_seen(&self, row: f32, tall: f32, all: usize) -> Range<usize> {
        let from = ((self.at() / row).max(0.) as usize).min(all);
        from..(from + (tall / row) as usize + 2).min(all)
    }

    /// The small pages, the one read now lit and kept in view.
    pub fn draw_pages<V: Paneled>(&mut self, tops: &[f32], pages: Vec<Thumb>, now: usize, ground: Hsla, cx: &mut Context<V>) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.held && self.here != Some((Beside::Pages, now)) && now + 1 < tops.len() {
            self.here = Some((Beside::Pages, now));
            self.keep(tops[now], tops[now + 1] - tops[now]);
        }
        let owner = cx.entity_id();
        let carried = self.carry.filter(|c| c.moved);
        let several = self.picked.len() > 1;
        // Where each page's picture ends at its sides: beside it a drag draws a box.
        let wide = self.wide - 2. * PAD;
        let rows = pages.into_iter().map(|Thumb { page, size: (w, h), image }| {
            let on = if several { self.picked.contains(&page) } else { page == now };
            let goes = carried.is_some_and(|c| c.from == page || several && on && self.picked.contains(&c.from));
            v_flex()
                .id(("panel-page", page))
                .absolute()
                .top(px(tops[page]))
                .left_0()
                .right_0()
                .h(px(h + THUMB_ROW - 4.))
                .pt(px(6.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .lights_or(format!("panel-page-{owner}-{page}"), on, theme.foreground.opacity(0.06), theme.primary.opacity(0.16))
                .when(goes, |d| d.opacity(0.45))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        let x = f32::from(e.position.x - this.panel().scroll.bounds().left()) - PAD;
                        if this.panel_picks() && (x - wide / 2.).abs() > w / 2. + 2. {
                            // The press by itself is still the page's.
                            return;
                        }
                        if this.panel_picks() {
                            cx.stop_propagation();
                        }
                        if this.panel_carries() {
                            this.panel().carry = Some(Carry { from: page, to: page, moved: false, at: e.position });
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.panel_page_menu(page, e.position, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    swallow_click(window, cx);
                    // Carried and let go over itself, it was no press.
                    if !std::mem::take(&mut this.panel().let_go) {
                        this.panel_press(page, e.modifiers(), window, cx);
                    }
                }))
                .child(div().w(px(w)).h(px(h)).flex_shrink_0().border_1().border_color(theme.border).bg(ground).children(image.map(|i| img(ImageSource::Render(i)).size_full())))
                .child(div().h(px(20.)).flex().items_center().text_size(px(10.5)).text_color(mix(theme.muted_foreground, theme.foreground, crate::widgets::chosen(&format!("panel-page-{owner}-{page}"), on))).child((page + 1).to_string()))
                .into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();
        let line = carried.map(|c| div().absolute().left(px(4.)).right(px(4.)).top(px((tops[c.to.min(tops.len() - 1)] - 1.).max(0.))).h(px(2.)).rounded(px(1.)).bg(theme.primary));
        let hears = self.carry.is_some().then(|| self.carry_hears(tops, cx));
        let boxed = self.lasso.as_ref().filter(|l| l.moved).map(|l| l.draw(&theme));
        let drawn = self.lasso.is_some().then(|| self.lasso_hears(tops, cx));
        // As tall as its room, so a press under the last page is heard.
        let list = div().relative().w_full().h(px(*tops.last().unwrap_or(&0.))).min_h_full().children(rows).children(line).children(boxed).children(hears).children(drawn);
        let list = list.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if !this.panel_picks() {
                    return;
                }
                let panel = this.panel();
                let had = if e.modifiers.shift || e.modifiers.secondary(cx) { panel.picked.iter().copied().collect() } else { Vec::new() };
                panel.lasso = Some(Lasso::new(panel.spot(e.position), had));
                cx.notify();
            }),
        );
        self.scrolls(list)
    }

    /// A point of the window in the list, from its corner.
    fn spot(&self, at: Point<Pixels>) -> (f32, f32) {
        let (room, off) = (self.scroll.bounds(), self.scroll.offset());
        (f32::from(at.x - room.left()) - PAD, f32::from(at.y - room.top() - off.y) - PAD)
    }

    /// While a box is drawn over the pages, the pointer is followed wherever it goes.
    fn lasso_hears<V: Paneled>(&self, tops: &[f32], cx: &mut Context<V>) -> AnyElement {
        let (this, up, tops) = (cx.entity().downgrade(), cx.entity().downgrade(), tops.to_vec());
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let held = e.pressed_button == Some(MouseButton::Left);
                        let _ = this.update(cx, |this, cx| {
                            let panel = this.panel();
                            if !held {
                                panel.lasso = None;
                                return cx.notify();
                            }
                            let to = panel.spot(e.position);
                            let Some(lasso) = panel.lasso.as_mut() else { return };
                            if !lasso.to(to) {
                                return;
                            }
                            let ([_, y0, _, y1], had) = (lasso.bounds(), lasso.had.clone());
                            panel.let_go = true;
                            let (room, off) = (panel.scroll.bounds(), panel.scroll.offset());
                            let by = if e.position.y < room.top() + px(28.) { 10. } else if e.position.y > room.bottom() - px(28.) { -10. } else { 0. };
                            if by != 0. {
                                panel.scroll.set_offset(point(off.x, (off.y + px(by)).clamp(-panel.scroll.max_offset().y, px(0.))));
                            }
                            let over: Vec<usize> = tops.windows(2).enumerate().filter(|(_, t)| t[0] < y1 && t[1] - 4. > y0).map(|(n, _)| n).collect();
                            this.panel_boxed(&over, &had, cx);
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = up.update(cx, |this, cx| {
                            this.panel().lasso = None;
                            // The click that may come of it is over with this event.
                            cx.defer_in(window, |this, _, _| this.panel().let_go = false);
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// While a page is held, the pointer is followed wherever it goes.
    fn carry_hears<V: Paneled>(&self, tops: &[f32], cx: &mut Context<V>) -> AnyElement {
        let (this, up, tops) = (cx.entity().downgrade(), cx.entity().downgrade(), tops.to_vec());
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let held = e.pressed_button == Some(MouseButton::Left);
                        let _ = this.update(cx, |this, cx| {
                            let panel = this.panel();
                            // Let go before anything heard it: a press and no more.
                            if !held {
                                panel.carry = None;
                                return cx.notify();
                            }
                            let room = panel.scroll.bounds();
                            let off = panel.scroll.offset();
                            let Some(carry) = panel.carry.as_mut() else { return };
                            if !carry.moved && (e.position - carry.at).magnitude() < 4. {
                                return;
                            }
                            carry.moved = true;
                            let y = f32::from(e.position.y - room.top() - off.y) - PAD;
                            // Before the page whose upper half it is over.
                            carry.to = tops.windows(2).take_while(|t| (t[0] + t[1]) / 2. < y).count();
                            // Near an end the list comes along.
                            let by = if e.position.y < room.top() + px(28.) { 10. } else if e.position.y > room.bottom() - px(28.) { -10. } else { 0. };
                            if by != 0. {
                                panel.scroll.set_offset(point(off.x, (off.y + px(by)).clamp(-panel.scroll.max_offset().y, px(0.))));
                            }
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = up.update(cx, |this, cx| {
                            if let Some(carry) = this.panel().carry.take() {
                                this.panel().let_go = carry.moved;
                                if carry.moved {
                                    this.panel_carried(&carry, window, cx);
                                    // The click that may come of it is over with this event.
                                    cx.defer_in(window, |this, _, _| this.panel().let_go = false);
                                }
                                cx.notify();
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .cursor(Cursor::Grabbing.style())
        .into_any_element()
    }

    // -- the headings ---------------------------------------------------------

    /// The headings that show, the one the reader is under lit. `tall` is
    /// the list's room.
    pub fn draw_heads<V: Paneled>(&mut self, under: Option<usize>, tall: f32, cx: &mut Context<V>) -> AnyElement {
        let theme = cx.theme().clone();
        let heads = self.heads.clone();
        let asked = self.filter.as_ref().map(|f| f.read(cx).value().to_string()).unwrap_or_default();
        let shown: Rows = {
            let mut kept = self.rows.borrow_mut();
            match &*kept {
                Some((was, changes, rows)) if *was == asked && *changes == self.changes => rows.clone(),
                _ => {
                    let made: Rows = Rc::new(rows(&heads, &self.folded, &asked));
                    *kept = Some((asked.clone(), self.changes, made.clone()));
                    made
                }
            }
        };
        // The heading itself, or what it is folded into.
        let here = under.and_then(|under| shown.iter().rposition(|(ix, _)| *ix <= under));
        if let Some(here) = here {
            if !self.held && self.here != Some((Beside::Contents, here)) {
                self.here = Some((Beside::Contents, here));
                self.keep(here as f32 * ROW, ROW);
            }
        }
        let filtered = !asked.trim().is_empty();
        // With nothing to fold there is no column to fold it by.
        let folds = heads.iter().any(|h| h.kids);
        let top = self.at();
        let from = ((top / ROW).max(0.) as usize).min(shown.len());
        let to = (from + (tall / ROW) as usize + 2).min(shown.len());
        let rows: Vec<AnyElement> = (from..to)
            .map(|n| {
                let (ix, own) = shown[n];
                let h = &heads[ix];
                let (goes, lit) = (h.goes, here == Some(n));
                let open = !self.folded.contains(&ix);
                let turns = h.kids && !filtered;
                let owner = cx.entity_id();
                let (light, fold) = (format!("panel-head-{owner}-{ix}"), format!("panel-fold-{owner}-{ix}"));
                let there = crate::widgets::chosen(&light, lit);
                div()
                    .id(("panel-head", ix))
                    .absolute()
                    .top(px(ROW * n as f32))
                    .left_0()
                    .right_0()
                    .h(px(ROW))
                    .flex()
                    .items_center()
                    .pl(px(if folds { 2. } else { 9. } + 12. * h.depth.min(8) as f32))
                    .pr(px(8.))
                    .text_size(px(12.5))
                                        .child(crate::look::row_plate(6., (false, false)).lights_or(light.clone(), lit, theme.foreground.opacity(if goes { 0.06 } else { 0. }), theme.primary.opacity(0.1)))
                    .when(goes, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.panel_head(ix, window, cx);
                        }))
                    })
                    .when(folds, |d| {
                        d.child(
                            div()
                                .id(("panel-fold", ix))
                                .w(px(16.))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(turns, |d| {
                                    d.cursor_pointer()
                                        .text_color(mix(theme.muted_foreground, theme.foreground, crate::widgets::lit(&fold)))
                                        .child(hover_layer(fold))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            swallow_click(window, cx);
                                            let panel = this.panel();
                                            if !panel.folded.remove(&ix) {
                                                panel.folded.insert(ix);
                                            }
                                            panel.changes += 1;
                                            cx.notify();
                                        }))
                                        .child(Icon::default().path(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).with_size(px(11.)))
                                }),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(weighted(h.title.clone(), there, theme.link, if own && (filtered || h.depth == 0) { theme.foreground } else { theme.muted_foreground })))
                    .into_any_element()
            })
            .collect();
        self.scrolls(div().relative().w_full().h(px(ROW * shown.len() as f32)).children(rows))
    }

    pub fn scrolls(&self, list: Div) -> AnyElement {
        if self.held {
            return div().relative().size_full().overflow_hidden().child(div().absolute().top(px(-self.gone_at)).left_0().right_0().px(px(PAD)).py(px(PAD)).child(list)).into_any_element();
        }
        div().relative().size_full().child(div().id("panel-list").size_full().overflow_y_scroll().track_scroll(&self.scroll).px(px(PAD)).py(px(PAD)).child(list)).vertical_scrollbar(&self.scroll).into_any_element()
    }

    // -- the panel ------------------------------------------------------------

    /// The panel as wide as it stands now: which of the two over it where
    /// the file has `both`, the field with the headings, and the list, with
    /// the one on its way out (`going`) under it.
    pub fn draw<V: Paneled>(&self, both: bool, what: Beside, list: AnyElement, gone: Option<AnyElement>, cx: &mut Context<V>) -> AnyElement {
        let theme = cx.theme().clone();
        // The field goes with the headings, whichever way they go.
        let field = self.filter.as_ref().filter(|_| (what == Beside::Contents || gone.is_some()) && (both || !self.heads.is_empty())).map(|filter| {
            let focus = filter.read(cx).focus_handle(cx);
            div()
                .id("panel-filter")
                .track_focus(&focus)
                .h(px(26.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .bg(gpui_component::input::ground(&theme))
                .text_size(px(12.))
                .child(gpui_component::input::Input::new(filter).appearance(false).bordered(false).px(px(0.)))
        });
        let choices = both.then(|| {
            let now = match what {
                Beside::Contents => "contents",
                Beside::Marks => "marks",
                _ => "pages",
            };
            let turn: Rc<dyn Fn(&mut V, &'static str, &mut Window, &mut Context<V>)> = Rc::new(|this, to, window, cx| {
                swallow_click(window, cx);
                let panel = this.panel();
                panel.change(match to {
                    "contents" => Beside::Contents,
                    "marks" => Beside::Marks,
                    _ => Beside::Pages,
                });
                this.panel_turned(cx);
                cx.notify();
            });
            let mut of = vec![("pages", "icons/gallery-vertical-end.svg", "".into())];
            if !self.heads.is_empty() || !self.marks {
                of.push(("contents", "icons/list-details.svg", "".into()));
            }
            if self.marks {
                of.push(("marks", "icons/message.svg", "".into()));
            }
            self.motion.segmented("panel-of", of, now, true, turn, cx)
        });
        let under = choices.is_some();
        let head = choices.map(|c| div().flex_shrink_0().px(px(PAD)).pt(px(PAD)).child(c));
        let field = field.map(|f| div().flex_shrink_0().px(px(PAD)).pt(px(if under { 6. } else { PAD })).child(f).into_any_element());
        let (over, below) = if what == Beside::Contents { (field, None) } else { (None, field) };
        let by = self.swap.seen();
        let far = |showing: bool| by.iter().find(|(k, _)| (*k == what) == showing).map_or(1., |(_, by)| *by);
        let layer = |field: Option<AnyElement>, list: AnyElement, by: f32| v_flex().absolute().inset_0().opacity(by).children(field).child(div().relative().flex_1().min_h_0().child(list));
        let lists = div()
            .relative()
            .flex_1()
            .min_h_0()
            .children(gone.map(|gone| layer(below, gone, far(false)).child(div().absolute().inset_0().occlude())))
            .child(layer(over, list, far(true)))
            .when(self.swap.moving(), |d| d.child(crate::widgets::next_frame()));
        if self.apart.is_some() {
            return v_flex().size_full().children(head).child(lists).into_any_element();
        }
        let pull = self.pull;
        let this = cx.entity().downgrade();
        let body = v_flex()
            .relative()
            .w(px(self.wide))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(crate::look::layers(&theme).tools)
            .children(head)
            .child(lists)
            // Its edge, pulled to another width.
            .child(
                div()
                    .id("panel-edge")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(-3.))
                    .w(px(7.))
                    .occlude()
                    .pointer(Cursor::ColumnWidth)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            swallow_click(window, cx);
                            let panel = this.panel();
                            panel.pull = Some(Pull { from: f32::from(e.position.x), wide: panel.wide });
                            cx.notify();
                        }),
                    )
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, _, window, _| {
                                let Some(pull) = pull else { return };
                                let on = this.clone();
                                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Capture {
                                        cx.stop_propagation();
                                        let _ = on.update(cx, |this, cx| {
                                            places::kept().side = (pull.wide + f32::from(e.position.x) - pull.from).clamp(LEAST, (this.panel_room() - FILE_LEAST).clamp(LEAST, MOST));
                                            cx.notify();
                                        });
                                    }
                                });
                                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Capture {
                                        let _ = this.update(cx, |this, cx| {
                                            this.panel().pull = None;
                                            cx.background_executor().spawn(async { places::write() }).detach();
                                            cx.notify();
                                        });
                                    }
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            );
        div().h_full().flex_shrink_0().w(px(self.takes())).when(self.moving(), |d| d.overflow_hidden().opacity(self.out).child(crate::widgets::next_frame())).child(body).into_any_element()
    }
}

/// Whether the product lists a file's pages and headings in a place of its
/// own.
pub(crate) fn is_apart() -> bool {
    crate::host().is_some_and(|h| h.navigation() == crate::Navigation::Apart)
}

/// The headings that show: not under a folded one, or with something looked
/// for, those that have it and what they are under. Each with whether it is
/// one of those itself.
fn rows(heads: &[Head], folded: &HashSet<usize>, asked: &str) -> Vec<(usize, bool)> {
    if let Some(asked) = search::Folded::new(asked) {
        let mut out: Vec<(usize, bool)> = Vec::new();
        // What the one at hand is under, a place a depth.
        let mut over: Vec<usize> = Vec::new();
        for (ix, h) in heads.iter().enumerate() {
            over.truncate(h.depth);
            if asked.is_in(&h.title) {
                for up in &over {
                    if out.iter().rev().take_while(|(o, _)| *o >= over[0]).all(|(o, _)| o != up) {
                        out.push((*up, false));
                    }
                }
                out.push((ix, true));
            }
            over.push(ix);
        }
        return out;
    }
    let mut out = Vec::new();
    let mut under: Option<usize> = None;
    for (ix, h) in heads.iter().enumerate() {
        if under.is_some_and(|d| h.depth > d) {
            continue;
        }
        under = folded.contains(&ix).then_some(h.depth);
        out.push((ix, true));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{heads_by_level, rows, Beside, Head, HashSet, Panel};

    fn heads() -> Vec<Head> {
        heads_by_level([(1, "One"), (2, "First Café"), (2, "Second"), (3, "Deep"), (1, "Two")].iter().map(|(l, t)| (*l, t.to_string())))
    }

    #[test]
    fn levels_are_depths_from_the_least() {
        assert_eq!(heads().iter().map(|h| (h.depth, h.kids)).collect::<Vec<_>>(), [(0, true), (1, false), (1, true), (2, false), (0, false)]);
    }

    #[test]
    fn a_folded_heading_hides_what_is_under_it() {
        let folded = HashSet::from([2]);
        assert_eq!(rows(&heads(), &folded, "").iter().map(|r| r.0).collect::<Vec<_>>(), [0, 1, 2, 4]);
        assert_eq!(rows(&heads(), &HashSet::from([0]), "").iter().map(|r| r.0).collect::<Vec<_>>(), [0, 4]);
    }

    #[test]
    fn a_heading_looked_for_shows_with_what_it_is_under() {
        let folded = HashSet::from([0, 2]);
        assert_eq!(rows(&heads(), &folded, "deep"), [(0, false), (2, false), (3, true)]);
        assert_eq!(rows(&heads(), &folded, "cafe"), [(0, false), (1, true)]);
        assert_eq!(rows(&heads(), &folded, "e"), [(0, true), (1, true), (2, true), (3, true)]);
    }

    /// Nothing plays unless a press turned it, and what the file has no
    /// room for in one form shows in the other.
    #[test]
    fn it_moves_for_a_press_alone() {
        let mut panel = Panel::new(None);
        panel.set(Beside::Contents);
        assert!(!panel.moving());
        panel.set(Beside::None);
        assert!(!panel.moving());
        panel.turn(Beside::Contents);
        assert!(panel.moving() && panel.is_out());
        assert!(panel.shows(true, true) == Beside::Contents && panel.shows(false, true) == Beside::Pages && panel.shows(false, false) == Beside::Contents);
    }
}
