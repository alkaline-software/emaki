//! What the strips of Word, Excel and PowerPoint share: the button, the
//! hairline between groups, the control that drops a list, and the card
//! it drops (`Picker`): a list that is filtered as it is typed in, a
//! palette of colors, a grid of drawings, the size of a table.
//!
//! None of it knows a document. A view makes one `Picker`, opens it under
//! a control with what it is to show (`Picker::open`), draws it over the
//! page, and hears what was chosen as a `Picked`: the name it was opened
//! with, and the key of the choice. What a key means is the view's own.
//!
//! ```ignore
//! let picker = cx.new(|cx| Picker::new(window, cx));
//! cx.subscribe_in(&picker, window, |this, _, e: &Picked, window, cx| this.chose(e.what, &e.key, window, cx));
//! // Under a control laid with `widgets::anchor(&anchors, "font")`:
//! picker.update(cx, |p, cx| p.open("font", under, Card::List(List { rows, chosen, width: 240., entry: Entry::Filter }), window, cx));
//! ```

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, Theme};

use crate::widgets::{chosen, hover_layer, mix, next_frame, strength, Lights as _};
use crate::i18n::t;
use crate::widgets::{anchor, float_shadow, run, swallow_click, tip, Anchors, MENU_IN, MENU_OUT};

actions!(office, [PutAway]);

/// The key context of a card that is out.
const CONTEXT: &str = "OfficePicker";

/// Escape is bound here: the window has it for itself, and a key that is
/// bound reaches no listener.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", PutAway, Some(CONTEXT))]);
}

/// Whether the words at the selection have what a button gives: none of
/// them, all, or some.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lit {
    #[default]
    Off,
    On,
    Some,
}

impl Lit {
    /// What many answers come to; nothing asked is `Off`.
    pub fn of(all: impl IntoIterator<Item = bool>) -> Lit {
        let mut all = all.into_iter();
        let Some(first) = all.next() else { return Lit::Off };
        match (first, all.all(|x| x == first)) {
            (_, false) => Lit::Some,
            (true, _) => Lit::On,
            (false, _) => Lit::Off,
        }
    }
}

/// How large what stands in a row of tools is, by `Host::rows`: one set of
/// sizes for every kind of file in a product.
#[derive(Clone, Copy)]
struct Sizes {
    /// A button, and the icon in it.
    button: f32,
    icon: f32,
    /// A control with words in it: a list's, a page's number, the zoom.
    field: f32,
    /// Its words, and a tool's name.
    words: f32,
    /// A hairline between two groups, with its room.
    hairline: f32,
    /// The narrow part after a button that drops the kinds there are of what
    /// it does.
    kinds: f32,
}

const TALL: Sizes = Sizes { button: 28., icon: 16., field: 26., words: 12., hairline: 15., kinds: 15. };
const FINGER: Sizes = Sizes { button: 40., icon: 19., field: 36., words: 15., hairline: 15., kinds: 22. };
const SLIM: Sizes = Sizes { button: 24., icon: 14., field: 22., words: 11.5, hairline: 13., kinds: 13. };

thread_local! {
    static SIZES: std::cell::Cell<(crate::Rows, Sizes)> = const { std::cell::Cell::new((crate::Rows::Tall, TALL)) };
}

pub(crate) fn set_rows(rows: crate::Rows) {
    SIZES.set((rows, match rows {
        crate::Rows::Tall => TALL,
        crate::Rows::Slim => SLIM,
        crate::Rows::Finger => FINGER,
    }));
}

/// `tall` in tall rows and `slim` in slim ones, for what one place alone
/// measures; a finger's is a tall one's and a fifth more.
pub(crate) fn by_rows(tall: f32, slim: f32) -> f32 {
    match SIZES.get().0 {
        crate::Rows::Tall => tall,
        crate::Rows::Slim => slim,
        crate::Rows::Finger => (tall * 1.2).round(),
    }
}

/// How large a button of a strip is, and the icon in it.
pub fn button() -> f32 {
    SIZES.get().1.button
}

pub fn icon_w() -> f32 {
    SIZES.get().1.icon
}

/// Between a button's edge and its icon.
fn inset() -> f32 {
    (button() - icon_w()) / 2.
}

/// How tall a control with words in it is, and how large words in a row are.
pub fn field_h() -> f32 {
    SIZES.get().1.field
}

pub fn words_size() -> f32 {
    SIZES.get().1.words
}

/// A button of a strip. The keyboard stays where it is at a press. Lit it
/// stands on a wash of the accent, lit in part on half of one with its
/// icon still in the ink; with nothing to act on it is pale and takes no
/// press, so give it an `on_click` only where `live`.
pub fn strip_button(id: impl Into<SharedString>, icon: &'static str, words: impl Into<SharedString>, lit: Lit, live: bool, theme: &Theme) -> Stateful<Div> {
    strip_tool(id, icon, None, Some(words.into()), None, theme.muted_foreground, lit, live, theme)
}

/// How much wider than its words a button with its name beside its icon is.
pub fn said_w() -> f32 {
    inset() + icon_w() + 5. + inset() + 2.
}

/// The narrow part after a button that drops the kinds there are of what it
/// does.
pub fn kinds_w() -> f32 {
    SIZES.get().1.kinds
}

/// The name beside a tool's icon: how wide it stands whole, and how much of
/// it is there, less than 1 on its way out and back.
pub struct Name {
    pub words: SharedString,
    pub wide: f32,
    pub share: f32,
}

/// A button of a strip with its name beside its icon, where it has one to
/// show, and a bar of color under the icon, for one that gives a color. `hue`
/// is the icon's ink where nothing is on or under the pointer. The
/// tooltip says what neither does: with the name there, its keys alone.
#[allow(clippy::too_many_arguments)]
pub fn strip_tool(id: impl Into<SharedString>, icon: &'static str, said: Option<Name>, words: Option<SharedString>, color: Option<Option<Hsla>>, hue: Hsla, lit: Lit, live: bool, theme: &Theme) -> Stateful<Div> {
    // How much of the name is there: with none of it the button is a
    // square, and between the two it is as wide as what it has.
    let share = said.as_ref().map_or(0., |n| n.share);
    let said = said.filter(|n| n.share > 0.).map(|n| {
        let name = div().whitespace_nowrap().child(n.words);
        if n.share < 1. { name.flex_shrink_0().w(px(n.wide * n.share)).overflow_hidden().opacity(n.share) } else { name }
    });
    let named = share > 0.;
    let edge = theme.foreground.opacity(0.18);
    let bar = color.map(|color| {
        let bar = div().absolute().bottom(px(by_rows(3.5, 2.5))).left(px(inset())).w(px(icon_w())).h(px(3.5)).rounded(px(1.75)).border_1().border_color(edge).opacity(if live { 1. } else { 0.4 });
        match color {
            Some(c) => bar.bg(c),
            None => bar,
        }
    });
    let (ink, wash) = (theme.foreground, theme.foreground.opacity(0.07));
    let on = theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 });
    let id: SharedString = id.into();
    // What it does may come to be possible, or stop, as something is
    // typed: it goes to its full ink and back.
    let alive = chosen(&format!("{id}:live"), live);
    let held = strength(&id, match lit {
        _ if !live => 0.,
        Lit::On => 1.,
        Lit::Some => 0.5,
        Lit::Off => 0.,
    });
    let over = crate::widgets::lit(&id) * alive;
    // Lit in part the icon stays in the ink.
    let inked = |rest: Hsla| mix(mix(rest.opacity(0.4 + 0.6 * alive), ink, over), theme.link, (held * 2. - 1.).max(0.));
    div()
        .id(id.clone())
        .relative()
        .flex_shrink_0()
        .h(px(button()))
        .flex()
        .items_center()
        .map(|d| if named { d.pl(px(inset())).pr(px(inset() + 2. * share)).gap(px(5. * share)).text_size(px(words_size())).whitespace_nowrap() } else { d.w(px(button())).justify_center() })
        .rounded(px(7.))
        .bg(mix(wash.opacity(over), on, held))
        .text_color(inked(theme.muted_foreground))
        .child(hover_layer(id))
        .when(alive > 0. && alive < 1., |d| d.child(next_frame()))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .when(live, |d| d.cursor_pointer())
        .when_some(words, |d, words| d.managed_tooltip(move |window, cx| tip(words.clone(), window, cx)))
        .child(div().flex_shrink_0().when(bar.is_some(), |d| d.pb(px(4.))).child(Icon::default().path(icon).with_size(px(icon_w())).text_color(inked(hue))))
        .children(said)
        .children(bar)
}

/// The narrow part after a button: a press on it drops the kinds there are.
pub fn kinds_button(id: &'static str, words: impl Into<SharedString>, live: bool, anchors: &Anchors, theme: &Theme) -> Stateful<Div> {
    let (words, wash) = (words.into(), theme.foreground.opacity(0.07));
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .w(px(kinds_w()))
        .h(px(button()))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(theme.muted_foreground.opacity(if live { 1. } else { 0.4 }))
        .when(live, |d| d.cursor_pointer().lights(id, wash))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
        .child(anchor(anchors, id))
        .child(Icon::default().path("icons/chevron-down.svg").with_size(px(10.)))
}

/// The button at a row's end that puts what is under the row out and away:
/// its arrow turns over as it goes.
pub fn turn_button(id: &'static str, out: bool, words: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let words = words.into();
    let turn = chosen(&format!("{id}:turn"), out);
    div()
        .id(id)
        .flex_shrink_0()
        .size(px(button()))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .text_color(theme.muted_foreground)
        .lights(id, theme.foreground.opacity(0.07))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
        .child(Icon::default().path("icons/chevron-down.svg").with_size(px(icon_w())).rotate(radians(turn * std::f32::consts::PI)))
        .when(turn > 0. && turn < 1., |d| d.child(next_frame()))
}

/// The hairline between two groups of a strip, and with its room at both
/// sides.
pub fn hairline(theme: &Theme) -> Div {
    let line = if theme.mode.is_dark() { theme.foreground.opacity(0.14) } else { theme.border };
    div().flex_shrink_0().w(px(1.)).h(px(icon_w())).bg(line)
}

pub fn divider(theme: &Theme) -> Div {
    hairline(theme).mx(px((hairline_w() - 3.) / 2.))
}

thread_local! {
    /// What each control with words in it says, while they are there: what is dropped from it writes them over where they are.
    static BOXES: std::cell::RefCell<std::collections::HashMap<&'static str, SharedString>> = Default::default();
}

/// Whether a control has its words there to be written over, and is no icon in a narrow row or a line of a menu.
pub fn says(id: &str) -> bool {
    BOXES.with_borrow(|all| all.contains_key(id))
}

/// The narrowest such a control stands with its words.
const BOX: f32 = 44.;

/// The room round such a control's words: before them, after its sign, and between, and how much less the sign is.
fn box_room(width: f32) -> (f32, f32, f32, f32) {
    // A narrow one keeps its room for the words.
    let snug = ((96. - width) / 20.).clamp(0., 1.);
    (9. - 2. * snug, 9. - 4. * snug, 4. - 2. * snug, snug)
}

/// A control with words in it that drops a list, as wide as the row it is in
/// has it whatever it says, and with so much of its words there: with none it
/// is a button with its icon, whose tooltip says them.
#[allow(clippy::too_many_arguments)]
pub fn drop_button(id: &'static str, icon: &'static str, words: impl Into<SharedString>, hint: impl Into<SharedString>, (width, there): (f32, f32), live: bool, anchors: &Anchors, theme: &Theme) -> Stateful<Div> {
    drop_box(id, icon, words, hint, (width, there), live, None, anchors, theme)
}

/// The same with its words as they are written over: `field` in their place.
#[allow(clippy::too_many_arguments)]
pub fn drop_box(id: &'static str, icon: &'static str, words: impl Into<SharedString>, hint: impl Into<SharedString>, (width, there): (f32, f32), live: bool, field: Option<AnyElement>, anchors: &Anchors, theme: &Theme) -> Stateful<Div> {
    let (wash, words, hint) = (theme.foreground.opacity(0.05), words.into(), hint.into());
    BOXES.with_borrow_mut(|all| if there >= 1. { all.insert(id, words.clone()) } else { all.remove(id) });
    let ink = if live { theme.foreground } else { theme.muted_foreground.opacity(0.5) };
    let hint = if words.is_empty() || words == hint { hint } else { format!("{hint} · {words}").into() };
    let (before, after, between, snug) = box_room(width);
    let sign = if live { theme.muted_foreground } else { ink };
    h_flex()
        .id(id)
        .relative()
        .flex_shrink_0()
        .h(px(field_h()))
        .w(px(width))
        .justify_center()
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border.opacity(there))
        .text_size(px(words_size()))
        .text_color(ink)
        .when(live, |d| d.cursor_pointer().lights(id, wash))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
        .managed_tooltip(move |window, cx| tip(hint.clone(), window, cx))
        .child(anchor(anchors, id))
        .when(there > 0., |d| {
            d.child(
                h_flex()
                    .size_full()
                    .min_w_0()
                    .overflow_hidden()
                    .pl(px(before))
                    .pr(px(after))
                    .gap(px(between))
                    .opacity((2. * there - 1.).max(0.))
                    .child(field.unwrap_or_else(|| div().flex_1().min_w_0().truncate().child(words).into_any_element()))
                    .child(Icon::default().path("icons/chevron-down.svg").with_size(px(11. - snug)).text_color(theme.muted_foreground)),
            )
        })
        .when(there < 1., |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity((1. - 2. * there).max(0.)).child(Icon::default().path(icon).with_size(px(icon_w())).text_color(sign))))
}

/// How much of a row a button takes, with the gap after it, and a hairline
/// with its margins.
pub fn step() -> f32 {
    button() + 2.
}

pub fn hairline_w() -> f32 {
    SIZES.get().1.hairline
}

/// Where a tool that went to the last button's menu drops its card: under
/// that button, kept under the tool's own id.
pub fn under_more(anchors: &Anchors, tool: &'static str, more: &'static str) {
    let at = anchors.borrow().get(more).copied();
    if let Some(at) = at {
        anchors.borrow_mut().insert(tool, at);
    }
}

/// The button a folded group stands as, lit as its tools are. Where it
/// stands is kept in `anchors` under its id, for the menu it drops.
pub fn fold_button(id: &'static str, icon: &'static str, words: impl Into<SharedString>, lit: Lit, live: bool, anchors: &Anchors, theme: &Theme) -> Stateful<Div> {
    strip_button(id, icon, words, lit, live, theme).child(anchor(anchors, id))
}

/// A row of a list.
#[derive(Clone, Default)]
pub struct Row {
    pub key: SharedString,
    pub words: SharedString,
    /// A family its words are drawn in, by the name a file has for it, and whether bold and italic.
    pub face: Option<SharedString>,
    pub look: (bool, bool),
    pub stand: Stand,
    /// What else is said of it, at its end.
    pub aside: Option<SharedString>,
    /// What it is found by besides its words.
    pub finds: Option<Arc<file_browser::names::Finds>>,
    /// The rows of a card beside it: a family's weights.
    pub more: Option<Rc<Vec<Row>>>,
}

/// What a row is among the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Choice,
    /// The name of the rows under it, and no choice.
    Head,
    /// A choice that stands again further down: gone as soon as something is looked for.
    Aside,
    /// A choice that shows only where what is typed finds it.
    Found,
}

impl Row {
    pub fn new(key: impl Into<SharedString>, words: impl Into<SharedString>) -> Self {
        Row { key: key.into(), words: words.into(), ..Default::default() }
    }
}

/// What can be typed over a list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Nothing: a short list.
    None,
    /// Words that leave only the rows with them.
    Filter,
    /// A value of its own, which ↩ chooses as it is typed: a font size.
    Value,
}

pub struct List {
    pub rows: Vec<Row>,
    /// The key of the row that is so now.
    pub chosen: Option<SharedString>,
    pub width: f32,
    pub entry: Entry,
}

/// What a list of faces has besides its rows.
#[derive(Clone, Default)]
pub struct Sets {
    /// The key of the one face in use, among its family's.
    pub face: Option<SharedString>,
    /// Collections, each with the keys of the rows in it: one chosen leaves those alone.
    pub sets: Vec<(SharedString, Rc<std::collections::HashSet<SharedString>>)>,
}

/// The card beside a row that has one.
struct Beside {
    /// The row's key, and its place among those that show.
    of: SharedString,
    at: usize,
    since: Instant,
    /// The row of it the arrows are on.
    lit: Option<usize>,
    list: UniformListScrollHandle,
}

#[derive(Clone)]
pub struct Swatch {
    pub key: SharedString,
    pub color: Hsla,
}

/// A palette: the theme's colors, each column one of them from light to
/// dark, the standard ones, and any other by its hex.
pub struct Colors {
    pub theme: Vec<Vec<Swatch>>,
    pub standard: Vec<Swatch>,
    /// The choice of no color, by its key and its words.
    pub none: Option<Row>,
    pub chosen: Option<SharedString>,
    /// Rows under the palette: an outline's widths.
    pub more: Vec<Row>,
}

impl Colors {
    /// Office's ten standard colors, their keys `#RRGGBB`.
    pub fn standard() -> Vec<Swatch> {
        [0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060, 0x7030A0u32].into_iter().map(|c| Swatch { key: format!("#{c:06X}").into(), color: rgb(c).into() }).collect()
    }
}

/// The signs offered where a deck or a workbook takes one.
pub const SYMBOLS: &str = "•–—…“”‘’«»©®™§¶†‡°′″×÷±≈≠≤≥∞√∑∏∫∂∆πµαβγδεθλσφωΩ←→↑↓↔⇒⇔✓✗★☆●○■□▲△▼▽◆◇♥€£¥¢½¼¾²³";

/// What a cell of a grid is drawn with, in the ink it is given.
pub type Draw = Rc<dyn Fn(Bounds<Pixels>, Hsla, &mut Window)>;

#[derive(Clone)]
pub enum Face {
    Draw(Draw),
    /// A picture as wide as its cell, blank until there is one.
    Picture(Option<Arc<RenderImage>>),
    /// A drawing in the window's ink, on the card's own ground.
    Plain(Option<Arc<RenderImage>>),
    /// A letter, a sign.
    Letter(SharedString),
    /// The first lines of a list: how far in each begins, and its number.
    Lines(Vec<(f32, SharedString)>),
}

/// A line as each style of border and underline has it, across the middle
/// of its cell.
pub fn stroke(style: &'static str) -> Draw {
    Rc::new(move |b, ink, window| {
        let y = f32::from(b.center().y).round();
        let (x0, x1) = (f32::from(b.left()) + 4., f32::from(b.right()) - 4.);
        let bar = |x: f32, y: f32, w: f32, h: f32, window: &mut Window| window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), ink));
        // What is drawn and what is left, over and over.
        let steps: &[(f32, f32)] = match style {
            "dotted" => &[(1.5, 2.5)],
            "dashed" => &[(6., 3.)],
            "dotDash" => &[(6., 3.), (1.5, 3.)],
            "dotDotDash" => &[(6., 3.), (1.5, 3.), (1.5, 3.)],
            "double" => return [-2., 1.].into_iter().for_each(|d| bar(x0, y + d, x1 - x0, 1., window)),
            "thick" => return bar(x0, y - 1.5, x1 - x0, 3., window),
            "wave" => return crate::proof::wave(point(px(x0), px(y)), point(px(x1), px(y)), ink, window),
            _ => return bar(x0, y - 0.5, x1 - x0, 1., window),
        };
        let mut x = x0;
        for (on, off) in steps.iter().cycle() {
            if x + on > x1 {
                break;
            }
            bar(x, y - 0.75, *on, 1.5, window);
            x += on + off;
        }
    })
}

#[derive(Clone)]
pub struct Cell {
    pub key: SharedString,
    pub words: SharedString,
    pub face: Face,
}

/// Cells in rows: a gallery of shapes, of layouts.
pub struct Cells {
    pub cells: Vec<Cell>,
    pub across: usize,
    pub size: (f32, f32),
    /// The words under each, over its tooltip.
    pub named: bool,
    pub chosen: Option<SharedString>,
    /// Rows under them.
    pub more: Vec<Row>,
}

/// Cells under headings: every shape there is.
pub struct Groups {
    pub groups: Vec<(SharedString, Vec<Cell>)>,
    pub across: usize,
    pub size: (f32, f32),
    pub chosen: Option<SharedString>,
}

/// How tall a heading over a group of cells is.
const HEADING: f32 = 26.;
/// The room round the cells of a card, and between two.
const AIR: f32 = 5.;
const BETWEEN: f32 = 2.;
/// What a card that scrolls keeps free at its right for the bar.
const BAR: f32 = 8.;
/// How tall a cell's name is on one line, and on two.
const NAME: f32 = 16.;
const NAMES: f32 = 27.;

/// How much of a card of cells shows at once: all of it where that is no more
/// than `most`, or as many whole rows as go into it, `ends` being where each
/// ends. A row cut in two at the foot read as a fault.
fn whole_rows(ends: &[f32], most: f32) -> f32 {
    let whole = ends.last().copied().unwrap_or(0.);
    if whole <= most { whole } else { ends.iter().copied().take_while(|end| *end <= most).last().unwrap_or(most) }
}

impl Cells {
    /// A cell is as wide as the longest of the names, where they are the program's own and no picture of a page is stretched by it, and no more stand side by side than the window has room for.
    fn fit(&mut self, room: f32, cx: &App) {
        let own = self.named && !self.cells.iter().any(|c| matches!(c.face, Face::Picture(_)));
        if own {
            let widest = self.cells.iter().map(|c| crate::ribbon::measure(&c.words, 10.5, FontWeight::NORMAL, cx)).fold(0., f32::max);
            self.size.0 = self.size.0.max(widest + 10.).min(self.size.0 * 1.8);
        }
        let most = ((room - 36.) / (self.size.0 + BETWEEN)).floor().max(1.) as usize;
        self.across = self.across.min(most);
    }

    /// A name too long for one line has two, and so have the others beside it.
    fn line(&self, cx: &App) -> f32 {
        if self.named && self.cells.iter().any(|c| crate::ribbon::measure(&c.words, 10.5, FontWeight::NORMAL, cx) > self.size.0 - 8.) { NAMES } else { NAME }
    }
}

/// What a `Picker` shows.
pub enum Card {
    List(List),
    Colors(Colors),
    Cells(Cells),
    Groups(Groups),
    /// A table's size, as many rows and columns at most. Its key is
    /// `rows,columns`.
    Table(usize, usize),
}

/// A choice made: what the picker was opened as, and the choice's key.
pub struct Picked {
    pub what: &'static str,
    pub key: SharedString,
}

struct Open {
    what: &'static str,
    under: Bounds<Pixels>,
    card: Card,
    at: Instant,
    going: bool,
    /// The words of the control it was dropped from, where they are written over in it and in no field of the card's.
    boxed: Option<SharedString>,
}

/// The card a control of a strip drops, over the page. One to a view.
pub struct Picker {
    open: Option<Open>,
    entry: Entity<InputState>,
    /// The row lit by the arrows.
    lit: usize,
    /// The size of table under the pointer.
    cell: (usize, usize),
    list: UniformListScrollHandle,
    rows: ScrollHandle,
    /// The choice of a palette or a gallery the arrows are on, by its key.
    spot: Option<SharedString>,
    /// How tall the names under a gallery's cells are.
    name_line: f32,
    /// The keys were used in this card, so where they are shows.
    keyed: bool,
    /// What takes the keys while a card is out.
    keys: Option<Subscription>,
    /// What has the keyboard again once a choice is made.
    back: Option<FocusHandle>,
    /// A list of faces' own: its collections, the one chosen, and the card beside a family.
    sets: Sets,
    within: Option<usize>,
    beside: Option<Beside>,
    /// The row the pointer went to, for as long as it takes to be meant.
    due: Option<Task<()>>,
    _subs: [Subscription; 1],
}

impl EventEmitter<Picked> for Picker {}

const ROW: f32 = 26.;
/// As many rows as a list shows at once, and as many of a list of faces, which has several parts.
const ROWS: usize = 12;
const FACES: usize = 18;

/// The row of the collections, and what the key of one of them begins with.
const SETS: &str = "\u{1e}";
const SET: &str = "\u{1e}set:";

/// Whether a face in use, by its key, is this row's: its own, or one of those beside it.
fn holds(row: &Row, chosen: Option<&SharedString>) -> bool {
    let Some(chosen) = chosen else { return false };
    let name = |key: &SharedString| crate::font_list::asked(key).0.eq_ignore_ascii_case(crate::font_list::asked(chosen).0);
    row.stand != Stand::Head && (row.key == *chosen || name(&row.key) || row.more.as_ref().is_some_and(|more| more.iter().any(|f| name(&f.key))))
}

/// Whether a face, by its key, is beside this row.
fn has(row: &Row, face: &SharedString) -> bool {
    row.more.as_ref().is_some_and(|more| more.iter().any(|f| f.key == *face))
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let entry = cx.new(|cx| InputState::new(window, cx));
        let sub = cx.subscribe_in(&entry, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => {
                this.lit = 0;
                (this.beside, this.due) = (None, None);
                this.list.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.enter(window, cx),
            _ => {}
        });
        Picker { open: None, entry, lit: 0, cell: (0, 0), list: UniformListScrollHandle::new(), rows: ScrollHandle::new(), spot: None, name_line: NAME, keyed: false, keys: None, back: None, sets: Sets::default(), within: None, beside: None, due: None, _subs: [sub] }
    }

    /// Which card is out, if one is.
    pub fn out(&self) -> Option<&'static str> {
        self.open.as_ref().filter(|o| !o.going).map(|o| o.what)
    }

    /// Said to the window's router as it is drawn: nothing under a card
    /// scrolls, and its list does.
    pub fn name(&self, scrollers: &crate::scroll::Scrollers) {
        match self.open.as_ref().filter(|o| !o.going).map(|o| &o.card) {
            None => {}
            Some(Card::List(_)) => {
                scrollers.name_over(&self.list.0.borrow().base_handle);
                if let Some(b) = &self.beside {
                    scrollers.name_over(&b.list.0.borrow().base_handle);
                }
            }
            Some(Card::Cells(_) | Card::Groups(_)) => scrollers.name_over(&self.rows),
            Some(_) => scrollers.over(),
        }
    }

    /// A list of faces dropped (`font_list::list`), with what it has besides its rows.
    pub fn open_faces(&mut self, what: &'static str, under: Bounds<Pixels>, (list, sets): (List, Sets), window: &mut Window, cx: &mut Context<Self>) {
        self.open(what, under, Card::List(list), window, cx);
        self.sets = sets;
    }

    /// Drops `card` from under a control, or puts it away when it is the
    /// one already out, so a second press on the control closes it.
    pub fn open(&mut self, what: &'static str, under: Bounds<Pixels>, mut card: Card, window: &mut Window, cx: &mut Context<Self>) {
        if self.out() == Some(what) {
            return self.close(window, cx);
        }
        if let Card::Cells(cells) = &mut card {
            cells.fit(f32::from(window.viewport_size().width), cx);
            self.name_line = cells.line(cx);
        }
        if self.out().is_none() {
            self.back = window.focused(cx);
        }
        self.cell = (0, 0);
        self.lit = 0;
        self.spot = None;
        self.keyed = false;
        (self.sets, self.within, self.beside, self.due) = (Sets::default(), None, None, None);
        self.rows.set_offset(Point::default());
        if let Card::List(list) = &card {
            let at = list.rows.iter().filter(|r| r.stand != Stand::Found).position(|r| r.stand != Stand::Head && holds(r, list.chosen.as_ref()));
            self.lit = at.unwrap_or(0);
            // About its middle, and from a whole row.
            self.list.scroll_to_item(self.lit.saturating_sub(ROWS / 2), ScrollStrategy::Top);
        }
        let boxed = BOXES.with_borrow(|all| all.get(what).cloned()).filter(|_| under.size.width >= px(BOX) && matches!(&card, Card::List(l) if l.entry != Entry::None));
        let typed = match &card {
            Card::List(_) if boxed.is_some() => boxed.clone().unwrap_or_default(),
            Card::List(l) if l.entry == Entry::Value => l.chosen.clone().unwrap_or_default(),
            _ => SharedString::default(),
        };
        let words = match &card {
            Card::Colors(_) => "#RRGGBB",
            Card::List(l) if l.entry == Entry::Filter && boxed.is_none() => t("Find"),
            _ => "",
        };
        self.entry.update(cx, |s, cx| {
            s.set_placeholder(words, window, cx);
            s.set_value(typed, window, cx);
        });
        // A palette's field has the keyboard too: what is typed there is a color.
        if matches!(&card, Card::List(l) if l.entry != Entry::None) || matches!(&card, Card::Colors(_)) {
            self.entry.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        self.open = Some(Open { what, under, card, at: Instant::now(), going: false, boxed });
        self.keys = Some(self.take_keys(window, cx));
        cx.notify();
    }

    /// Whether the words of this control are written over in it (`drop_box`): it leaves their place to the field.
    pub fn writes(&self, id: &str) -> bool {
        self.open.as_ref().is_some_and(|o| !o.going && o.what == id && o.boxed.is_some())
    }

    /// Whether the words are still what the control says.
    fn untouched(&self, typed: &str) -> bool {
        self.open.as_ref().and_then(|o| o.boxed.as_ref()).is_some_and(|was| was.trim() == typed.trim())
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|o| !o.going) else { return };
        (open.going, open.at) = (true, Instant::now());
        self.keys = None;
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENU_OUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.open.as_ref().is_some_and(|o| o.going && o.at.elapsed() >= MENU_OUT) {
                    this.open = None;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick(&mut self, key: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(what) = self.out() else { return };
        // A collection leaves its own faces in the list, and the list open.
        if let Some(set) = key.strip_prefix(SET) {
            self.within = set.parse().ok();
            (self.lit, self.beside, self.due) = (0, None, None);
            self.list.scroll_to_item(0, ScrollStrategy::Top);
            return cx.notify();
        }
        self.close(window, cx);
        cx.emit(Picked { what, key });
    }

    /// The rows of a list that have the words typed, by their places.
    fn left(&self, list: &List, cx: &App) -> Vec<usize> {
        let typed = self.entry.read(cx).value().trim().to_string();
        let untouched = self.untouched(&typed);
        let typed = typed.to_lowercase();
        let within = self.within.and_then(|w| self.sets.sets.get(w)).map(|(_, keys)| keys);
        let there = |r: &Row| within.is_none_or(|keys| r.stand == Stand::Choice && keys.contains(&r.key) || r.stand == Stand::Found && list.rows.iter().any(|f| keys.contains(&f.key) && has(f, &r.key)));
        if list.entry != Entry::Filter || typed.is_empty() || untouched {
            return (0..list.rows.len()).filter(|i| list.rows[*i].stand != Stand::Found && there(&list.rows[*i])).collect();
        }
        // Those that begin with it first, then those that have it.
        let how_well = |r: &Row| match &r.finds {
            Some(finds) => finds.found(&typed),
            None => {
                let words = r.words.to_lowercase();
                words.contains(&typed).then(|| u8::from(!words.starts_with(&typed)))
            }
        };
        let mut left: Vec<(u8, usize)> = list.rows.iter().enumerate().filter(|(_, r)| matches!(r.stand, Stand::Choice | Stand::Found) && there(r)).filter_map(|(i, r)| Some((how_well(r)?, i))).collect();
        // A family found has its faces beside it: they show by themselves where only they are found.
        let families: std::collections::HashSet<SharedString> = left.iter().filter_map(|(_, i)| list.rows[*i].more.as_ref()).flat_map(|more| more.iter().map(|f| f.key.clone())).collect();
        left.retain(|(_, i)| list.rows[*i].stand != Stand::Found || !families.contains(&list.rows[*i].key));
        left.sort();
        left.into_iter().map(|(_, i)| i).collect()
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.entry.read(cx).value().trim().to_string();
        // What the control says already is no choice, but for a row gone to since.
        if self.untouched(&typed) && !self.keyed {
            return self.close(window, cx);
        }
        let key = match self.open.as_ref().map(|o| &o.card) {
            Some(Card::List(list)) if list.entry == Entry::Value => (!typed.is_empty()).then(|| typed.into()),
            Some(Card::List(list)) => {
                let left = self.left(list, cx);
                let beside = self.beside.as_ref().and_then(|b| b.lit).and_then(|ix| self.beside_rows()?.get(ix).map(|r| r.key.clone()));
                // As in Office, a face is asked for by its name though it is not here.
                let own = || (left.is_empty() && !typed.is_empty() && self.faces()).then(|| typed.clone().into());
                beside.or_else(|| left.get(self.lit).map(|i| &list.rows[*i]).filter(|r| r.stand != Stand::Head).map(|r| r.key.clone())).or_else(own)
            }
            Some(Card::Colors(_)) => hex(&typed).map(Into::into),
            _ => None,
        };
        if let Some(key) = key {
            self.pick(key, window, cx);
        }
    }

    /// ↑ and ↓ in a list with a field, taken before the field has them: with its words chosen it kept the first for itself.
    fn go(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.beside_rows();
        if let Some((b, rows)) = self.beside.as_mut().filter(|b| b.lit.is_some()).zip(rows) {
            let to = (b.lit.unwrap_or(0) as isize + by).clamp(0, rows.len().saturating_sub(1) as isize) as usize;
            b.lit = Some(to);
            b.list.scroll_to_item(to, ScrollStrategy::Nearest);
            return cx.notify();
        }
        let Some(Card::List(list)) = self.open.as_ref().map(|o| &o.card) else { return };
        let left = self.left(list, cx);
        // Past the names of the parts.
        let mut to = self.lit as isize + by;
        while left.get(to.max(0) as usize).is_some_and(|i| list.rows[*i].stand == Stand::Head) && to >= 0 {
            to += by;
        }
        if to < 0 {
            to = if left.first().is_some_and(|i| list.rows[*i].stand == Stand::Head) { 1 } else { 0 };
        }
        self.lit = (to as usize).min(left.len().saturating_sub(1));
        self.keyed = true;
        self.beside = None;
        self.list.scroll_to_item(self.lit, ScrollStrategy::Nearest);
        if list.entry == Entry::Value {
            let key = list.rows.get(self.lit).map(|r| r.key.clone()).unwrap_or_default();
            self.entry.update(cx, |s, cx| s.set_value(key, window, cx));
        }
        cx.notify();
    }

    /// While a card is out no key goes to the page under it: Return went into
    /// the document, and an arrow moved its caret (December 2026). A field in
    /// the card has what is typed in it.
    fn take_keys(&self, window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        let (this, home) = (cx.weak_entity(), window.window_handle());
        cx.intercept_keystrokes(move |e, window, cx| {
            if window.window_handle() != home {
                return;
            }
            let took = this.update(cx, |this, cx| this.struck(&e.keystroke, window, cx)).unwrap_or(false);
            if took {
                cx.stop_propagation();
            }
        })
    }

    /// What a key does in the card, and whether it was the card's to have.
    fn struck(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.open.as_ref().filter(|o| !o.going) else { return false };
        let writes = self.entry.focus_handle(cx).is_focused(window);
        let m = &key.modifiers;
        if m.platform || m.control || m.function {
            if !writes {
                self.close(window, cx);
            }
            return false;
        }
        let name = key.key.as_str();
        if name == "escape" {
            self.close(window, cx);
            return true;
        }
        let arrow = matches!(name, "up" | "down" | "left" | "right");
        match &open.card {
            // Beside a family the arrows are on, → goes to its weights and ← comes back: the field has them otherwise.
            Card::List(l) if l.entry != Entry::None => {
                let took = match name {
                    "left" if self.beside.as_ref().is_some_and(|b| b.lit.is_some()) => {
                        self.beside = None;
                        true
                    }
                    "right" if self.keyed && self.beside.as_ref().is_none_or(|b| b.lit.is_none()) => self.go_beside(cx),
                    "right" => self.beside.as_ref().is_some_and(|b| b.lit.is_some()),
                    "up" | "down" => {
                        self.go(if name == "up" { -1 } else { 1 }, window, cx);
                        true
                    }
                    _ => false,
                };
                if took {
                    cx.notify();
                }
                return took;
            }
            Card::List(l) => {
                let n = l.rows.len();
                let typed = key.key_char.as_deref().unwrap_or(name).to_lowercase();
                let to = match name {
                    "down" => Some((self.lit + 1) % n.max(1)),
                    "up" => Some((self.lit + n.max(1) - 1) % n.max(1)),
                    "home" => Some(0),
                    "end" => n.checked_sub(1),
                    "enter" | "space" => {
                        self.enter(window, cx);
                        None
                    }
                    _ => (1..=n).map(|by| (self.lit + by) % n).find(|ix| typed.chars().count() == 1 && l.rows[*ix].words.to_lowercase().starts_with(&typed)),
                };
                if let Some(to) = to {
                    (self.lit, self.keyed) = (to, true);
                    self.list.scroll_to_item(to, ScrollStrategy::Nearest);
                }
            }
            Card::Table(rows, columns) => {
                let (r, c) = self.cell;
                self.cell = match name {
                    "down" => ((r + 1).min(*rows), c.max(1)),
                    "up" => (r.saturating_sub(1).max(1), c.max(1)),
                    "right" => (r.max(1), (c + 1).min(*columns)),
                    "left" => (r.max(1), c.saturating_sub(1).max(1)),
                    _ => (r, c),
                };
                if name == "enter" && r > 0 {
                    self.pick(format!("{r},{c}").into(), window, cx);
                }
            }
            card => {
                // In a palette's field the arrows are the field's once there is something in it.
                if writes && !self.entry.read(cx).value().is_empty() {
                    return false;
                }
                let (spots, tall) = spots(card, self.name_line);
                let on = self.spot.clone().or_else(|| match card {
                    Card::Colors(c) => c.chosen.clone(),
                    Card::Cells(c) => c.chosen.clone(),
                    Card::Groups(c) => c.chosen.clone(),
                    _ => None,
                });
                let at = spots.iter().position(|s| Some(&s.2) == on.as_ref());
                if name == "enter" || (name == "space" && !writes) {
                    if let Some(key) = self.spot.clone() {
                        self.pick(key, window, cx);
                    }
                    return true;
                }
                if !arrow {
                    return !writes;
                }
                if let Some((_, y, key)) = beside(&spots, at, name).map(|ix| spots[ix].clone()) {
                    self.spot = Some(key);
                    if tall > 0. && y < 100_000 {
                        let (top, seen) = (y as f32, f32::from(self.rows.bounds().size.height) - 2. * AIR);
                        let from = -f32::from(self.rows.offset().y);
                        let to = if top < from { top } else if top + tall > from + seen { top + tall - seen } else { from };
                        self.rows.set_offset(point(px(0.), px(-to)));
                    }
                }
            }
        }
        cx.notify();
        true
    }

    fn field(&self, theme: &Theme) -> Div {
        div()
            .h(px(28.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(gpui_component::input::ground(theme))
            .text_size(px(12.5))
            .child(Input::new(&self.entry).appearance(false).bordered(false))
    }

    /// Whether the list out is one of faces.
    fn faces(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.what.ends_with("-font"))
    }

    fn beside_rows(&self) -> Option<Rc<Vec<Row>>> {
        let of = &self.beside.as_ref()?.of;
        if of.as_ref() == SETS {
            return Some(Rc::new(self.sets.sets.iter().enumerate().map(|(ix, (name, _))| Row::new(format!("{SET}{ix}"), name.clone())).collect()));
        }
        let Card::List(list) = &self.open.as_ref()?.card else { return None };
        list.rows.iter().find(|r| r.key == *of && r.more.is_some())?.more.clone()
    }

    /// The card beside the row at `at`, or none where the row has none.
    fn show_beside(&mut self, of: Option<SharedString>, at: usize, cx: &mut Context<Self>) {
        if self.beside.as_ref().map(|b| (&b.of, b.at)) == of.as_ref().map(|of| (of, at)) {
            return;
        }
        self.beside = of.map(|of| Beside { of, at, since: Instant::now(), lit: None, list: UniformListScrollHandle::new() });
        cx.notify();
    }

    /// → on a row with a card beside it: into that card.
    fn go_beside(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Card::List(list)) = self.open.as_ref().map(|o| &o.card) else { return false };
        let Some(row) = self.left(list, cx).get(self.lit).map(|i| list.rows[*i].clone()) else { return false };
        if row.more.is_none() {
            return false;
        }
        self.show_beside(Some(row.key), self.lit, cx);
        if let Some(b) = self.beside.as_mut() {
            b.lit = Some(0);
        }
        true
    }

    /// The pointer is on a row: its card comes, and another's goes, once it has stayed a moment. On its way into a card it crosses the rows between.
    fn over(&mut self, of: Option<SharedString>, at: usize, cx: &mut Context<Self>) {
        let wait = if self.beside.is_some() { 180 } else { 90 };
        self.due = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
            let _ = this.update(cx, |this, cx| this.show_beside(of, at, cx));
        }));
    }

    fn row(&self, ix: usize, row: &Row, here: bool, lit: bool, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        if row.stand == Stand::Head {
            return h_flex()
                .id(("pick-head", ix))
                .h(px(ROW))
                .w_full()
                .px(px(8.))
                .pt(px(6.))
                .when(ix > 0, |d| d.child(div().absolute().top_0().left(px(8.)).right(px(8.)).h(px(1.)).bg(theme.border)))
                .text_size(px(11.))
                .text_color(theme.muted_foreground)
                .child(div().min_w_0().truncate().child(row.words.clone()));
        }
        self.choice(("pick-row", ix), row, here, lit, theme, cx)
    }

    /// How far down a face's words go for their line to stand where the window's own does: one with its letters high in their box stood over its row.
    fn drop_by(face: &Font, cx: &App) -> f32 {
        const SIZE: f32 = 12.5;
        let text = cx.text_system();
        let middle = |f: &Font| {
            let id = text.resolve_font(f);
            f32::from(text.ascent(id, px(SIZE))) - f32::from(text.descent(id, px(SIZE)).abs())
        };
        let own = font(cx.theme().font_family.clone());
        ((middle(&own) - middle(face)) / 2.).clamp(-6., 6.)
    }

    fn choice(&self, id: impl Into<ElementId>, row: &Row, here: bool, lit: bool, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let ix = id.into();
        let (key, wash) = (row.key.clone(), theme.foreground.opacity(0.07));
        h_flex()
            .id(ix)
            .h(px(ROW))
            .w_full()
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .lights_or(format!("pick-row-{}", row.key), lit, wash, wash)
            .child({
                let mut words = div().flex_1().min_w_0().truncate();
                if let Some(face) = &row.face {
                    let mut face = font(face.clone());
                    (face.weight, face.style) = (if row.look.0 { FontWeight::BOLD } else { FontWeight::NORMAL }, if row.look.1 { FontStyle::Italic } else { FontStyle::Normal });
                    words = words.relative().top(px(Self::drop_by(&face, cx))).font(face);
                }
                words.child(row.words.clone())
            })
            .children(row.aside.clone().map(|said| div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(said)))
            .when(here, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(13.)).flex_shrink_0().text_color(theme.link)))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.pick(key.clone(), window, cx);
            }))
    }

    /// A row, its words in its own face, with what it does at the pointer.
    fn whole_row(&self, at: usize, r: &Row, list: &List, lit: bool, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut r = r.clone();
        r.face = r.face.filter(|f| !crate::font_list::of_drawings(f)).and_then(|f| crate::office_faces::family(&f, window));
        let (of, open) = (r.more.is_some().then(|| r.key.clone()), self.beside.as_ref().is_some_and(|b| b.of == r.key && b.at == at));
        let here = holds(&r, list.chosen.as_ref()) && (r.stand != Stand::Found || self.sets.face.as_ref() == Some(&r.key));
        let head = r.stand == Stand::Head;
        self.row(at, &r, here, lit || open, theme, cx)
            // The sign keeps its place, so every row's words end at one line.
            .when(self.faces() && !head, |d| d.child(div().w(px(12.)).flex_shrink_0().children(of.is_some().then(|| Icon::default().path("icons/chevron-right.svg").with_size(px(12.)).text_color(theme.muted_foreground)))))
            .when(self.faces(), |d| d.on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.over(of.clone(), at, cx) })))
    }

    /// Over a list of faces: the machine's collections, or the one it is kept to, which a press lets go.
    fn sets_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.sets.sets.is_empty() {
            return None;
        }
        let kept = self.within.and_then(|w| self.sets.sets.get(w)).map(|(name, _)| name.clone());
        let open = self.beside.as_ref().is_some_and(|b| b.of.as_ref() == SETS);
        let (wash, one) = (theme.foreground.opacity(0.07), kept.is_some());
        let icon = |path: &'static str| Icon::default().path(path).with_size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground);
        Some(
            h_flex()
                .id("pick-sets")
                .h(px(ROW))
                .w_full()
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .lights_or("pick-sets", open, wash, wash)
                .child(div().flex_1().min_w_0().truncate().child(kept.unwrap_or_else(|| t("Font Collections").into())))
                .child(icon(if one { "icons/x.svg" } else { "icons/chevron-right.svg" }))
                .on_hover(cx.listener(move |this, on: &bool, _, cx| if *on { this.over((!one).then(|| SETS.into()), usize::MAX, cx) }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    if one {
                        this.within = None;
                        (this.lit, this.beside, this.due) = (0, None, None);
                        this.list.scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    } else {
                        let open = this.beside.as_ref().is_some_and(|b| b.of.as_ref() == SETS);
                        this.due = None;
                        this.show_beside((!open).then(|| SETS.into()), usize::MAX, cx);
                    }
                })),
        )
    }

    /// The card beside a row, and where it stands: at the list's right, or at its left where the window ends, its first row level with the one it is of.
    fn beside_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use gpui_component::scroll::ScrollableElement as _;
        const WIDE: f32 = 190.;
        let (b, rows) = (self.beside.as_ref()?, self.beside_rows()?);
        let (seen, scrolled) = {
            let state = self.list.0.borrow();
            (state.base_handle.bounds(), state.base_handle.offset().y)
        };
        let view = window.viewport_size();
        let sets = b.of.as_ref() == SETS;
        let top = if sets { seen.top() - px(ROW + 5.) } else { seen.top() + scrolled + px(b.at as f32 * ROW) };
        // Rolled out of the list, the row takes its card with it.
        if !sets && (top + px(ROW / 2.) < seen.top() || top + px(ROW / 2.) > seen.bottom()) {
            return None;
        }
        let shows = rows.len().min(((f32::from(view.height) - 40.) / ROW) as usize).min(ROWS);
        let tall = shows as f32 * ROW + 12.;
        let right = seen.right() + px(8.);
        let left = if right + px(WIDE + 8.) > view.width { seen.left() - px(8. + WIDE) } else { right };
        let top = (top - px(6.)).min(view.height - px(tall + 8.)).max(px(8.));
        let bar = rows.len() > shows;
        let handle = b.list.clone();
        let list = {
            let rows = rows.clone();
            uniform_list(
                "pick-beside",
                rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, window: &mut Window, cx| {
                    let theme = cx.theme().clone();
                    let (lit, face) = (this.beside.as_ref().and_then(|b| b.lit), this.sets.face.clone());
                    range
                        .filter_map(|at| {
                            let mut r = rows.get(at)?.clone();
                            r.face = r.face.filter(|f| !crate::font_list::of_drawings(f)).and_then(|f| crate::office_faces::family(&f, window));
                            let here = face.as_ref() == Some(&r.key);
                            Some(this.choice(("pick-beside-row", at), &r, here, lit == Some(at), &theme, cx))
                        })
                        .collect()
                }),
            )
            .track_scroll(&handle)
            .h(px(shows as f32 * ROW))
        };
        let (t, moving) = run(b.since, MENU_IN);
        let card = div()
            .id("pick-beside-card")
            .occlude()
            .w(px(WIDE))
            .p(px(5.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(theme))
            .opacity(t)
            // Come to, it stays: the rows crossed on the way are not meant.
            .on_hover(cx.listener(|this, on: &bool, _, _| if *on { this.due = None }))
            .child(div().relative().child(div().when(bar, |d| d.pr(px(BAR))).child(list)).when(bar, |d| d.flashing_scrollbar(&handle.0.borrow().base_handle)))
            .when(moving, |d| d.child(next_frame()));
        Some(anchored().position(point(left, top)).child(card).into_any_element())
    }

    fn list(&self, list: &List, under: Bounds<Pixels>, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        use gpui_component::scroll::ScrollableElement as _;
        let left = self.left(list, cx);
        let n = left.len();
        let typing = self.entry.read(cx).value().trim().to_string();
        let none = (n == 0 && list.entry == Entry::Filter).then(|| if self.faces() { Row { words: crate::i18n::tf("Use {name}", &[("name", &typing)]).into(), key: typing.clone().into(), ..Default::default() } } else { Row { words: t("No Results").into(), stand: Stand::Head, ..Default::default() } });
        // What is looked for is looked for in all of them, or in the collection chosen.
        let looks = !typing.is_empty() && !self.untouched(&typing);
        let sets = if looks && self.within.is_none() { None } else { self.sets_row(theme, cx) };
        // As many as there is room for under the control, and no more than are taken in at once.
        let most = if self.faces() { FACES } else { ROWS };
        let room = f32::from(window.viewport_size().height - under.bottom()) - 30. - if sets.is_some() { ROW + 11. } else { 0. };
        let shows = n.min(most).min(((room / ROW) as usize).max(4));
        let bar = n > shows;
        let (lit, typed) = (self.lit, list.entry != Entry::None);
        let rows = uniform_list(
            "pick-rows",
            n,
            cx.processor(move |this, range: std::ops::Range<usize>, window: &mut Window, cx| {
                let theme = cx.theme().clone();
                let Some(Open { card: Card::List(list), .. }) = this.open.as_ref() else { return Vec::new() };
                range.filter_map(|at| left.get(at).and_then(|i| list.rows.get(*i)).map(|r| this.whole_row(at, r, list, (typed || this.keyed) && at == lit && this.beside.as_ref().is_none_or(|b| b.lit.is_none()), &theme, window, cx))).collect()
            }),
        )
        .track_scroll(&self.list)
        .h(px(ROW * shows as f32));
        let rows = div().relative().child(div().when(bar, |d| d.pr(px(BAR))).child(rows)).when(bar, |d| d.flashing_scrollbar(&self.list.0.borrow().base_handle));
        let lacks = self.open.as_ref().filter(|o| o.what.ends_with("-font")).and(list.chosen.as_ref()).and_then(|name| self.lacks(name, theme, cx));
        v_flex().w(px(list.width)).p(px(5.)).gap(px(5.)).when(typed && self.open.as_ref().is_none_or(|o| o.boxed.is_none()), |d| d.child(self.field(theme)))
            .children(sets.map(|sets| v_flex().gap(px(5.)).child(sets).when(n > 0 && self.within.is_none(), |d| d.child(div().h(px(1.)).mx(px(8.)).bg(theme.border)))))
            .when(n > 0, |d| d.child(rows))
            .children(none.map(|r| self.row(0, &r, false, true, theme, cx)))
            .children(lacks)
    }

    /// Under the faces, what the one in use is set in where it is not here and there is something to fetch for it: a press goes to the product's page of faces.
    fn lacks(&self, name: &str, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = crate::host().and_then(|h| h.faces())?;
        let said = crate::office_faces::set_in_for(name, crate::office_faces::For::of(self.out().unwrap_or(""))).filter(|_| crate::office_faces::fetched(name))?;
        let row = h_flex()
            .id("pick-lacks")
            .w_full()
            .min_h(px(ROW))
            .px(px(8.))
            .py(px(5.))
            .gap(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .lights("pick-lacks", theme.foreground.opacity(0.07))
            .child(div().flex_1().min_w_0().text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(said))
            .child(Icon::default().path("icons/download.svg").with_size(px(13.)).flex_shrink_0().text_color(theme.link))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.close(window, cx);
                page(cx);
            }));
        Some(v_flex().gap(px(5.)).child(div().h(px(1.)).bg(theme.border)).child(row).into_any_element())
    }

    fn colors(&self, colors: &Colors, theme: &Theme, cx: &mut Context<Self>) -> Div {
        const SIDE: f32 = 18.;
        const GAP: f32 = 4.;
        let edge = theme.foreground.opacity(0.14);
        let ring = theme.primary;
        let swatch = |id: usize, s: &Swatch, cx: &mut Context<Self>| {
            let (key, here) = (s.key.clone(), self.spot.as_ref().or(colors.chosen.as_ref()) == Some(&s.key));
            let light = format!("swatch-{id}");
            div()
                .id(("swatch", id))
                .size(px(SIDE))
                .flex_shrink_0()
                .rounded(px(5.))
                .bg(s.color)
                .border_1()
                .border_color(edge)
                .cursor_pointer()
                .child(div().absolute().inset(px(-1.)).rounded(px(5.)).border_2().border_color(ring.opacity(crate::widgets::lit(&light).max(chosen(&light, here)))))
                .child(hover_layer(light))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.pick(key.clone(), window, cx);
                }))
        };
        let wide = colors.theme.len().max(10) as f32 * (SIDE + GAP) - GAP;
        let columns = h_flex().items_start().gap(px(GAP)).children(colors.theme.iter().enumerate().map(|(c, column)| {
            // The color itself stands apart from its lighter and darker.
            v_flex().gap(px(GAP)).children(column.iter().enumerate().map(|(r, s)| div().when(r == 0, |d| d.pb(px(3.))).child(swatch(c * 16 + r, s, cx))))
        }));
        let standard = h_flex().gap(px(GAP)).children(colors.standard.iter().enumerate().map(|(i, s)| swatch(1000 + i, s, cx)));
        let rule = || div().h(px(1.)).bg(theme.border);
        v_flex()
            .w(px(wide + 18.))
            .p(px(8.))
            .gap(px(8.))
            .children(colors.none.as_ref().map(|r| self.row(0, r, colors.chosen.as_ref() == Some(&r.key), self.spot.as_ref() == Some(&r.key), theme, cx).mx(px(-3.)).w(px(wide + 6.))))
            .when(!colors.theme.is_empty(), |d| d.child(columns))
            .child(standard)
            .child(self.field(theme))
            .when(!colors.more.is_empty(), |d| d.child(rule()).child(v_flex().mx(px(-3.)).children(colors.more.iter().enumerate().map(|(i, r)| self.row(i + 1, r, colors.chosen.as_ref() == Some(&r.key), self.spot.as_ref() == Some(&r.key), theme, cx)))))
    }

    /// Cells side by side, `from` being the number of the first in the card.
    #[allow(clippy::too_many_arguments)]
    fn cells_of(&self, cells: &[Cell], from: usize, across: usize, (w, tall): (f32, f32), named: bool, chosen: Option<&SharedString>, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let wash = theme.foreground.opacity(0.07);
        let on = theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 });
        let line = self.name_line;
        h_flex().flex_wrap().gap(px(BETWEEN)).w(px(across as f32 * (w + BETWEEN) - BETWEEN)).children(cells.iter().enumerate().map(|(i, c)| {
            let i = from + i;
            let (key, words, here) = (c.key.clone(), c.words.clone(), self.spot.as_ref().or(chosen) == Some(&c.key));
            let face: AnyElement = match &c.face {
                Face::Draw(draw) => {
                    let (draw, ink) = (draw.clone(), if here { theme.link } else { theme.muted_foreground });
                    canvas(|_, _, _| (), move |b, _, window, _| draw(b, ink, window)).size_full().into_any_element()
                }
                Face::Picture(picture) => div().size_full().rounded(px(4.)).border_1().border_color(theme.border).bg(gpui::white()).overflow_hidden().children(picture.clone().map(|p| img(ImageSource::Render(p)).size_full())).into_any_element(),
                // Out of the way of the sum, or it is as tall as its width asks and stands over its name.
                Face::Plain(picture) => div().size_full().relative().children(picture.clone().map(|p| img(ImageSource::Render(p)).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Contain))).into_any_element(),
                Face::Letter(letter) => div().size_full().flex().items_center().justify_center().text_size(px(if letter.chars().count() > 2 { 11.5 } else { 15. })).child(letter.clone()).into_any_element(),
                Face::Lines(lines) => v_flex()
                    .size_full()
                    .justify_center()
                    .gap(px(3.))
                    .px(px(3.))
                    .children(lines.iter().map(|(from, number)| {
                        h_flex().h(px(15.)).pl(px(*from)).gap(px(5.)).items_center().text_size(px(11.)).whitespace_nowrap().child(number.clone()).child(div().flex_1().min_w_0().h(px(1.5)).rounded(px(1.)).bg(theme.foreground.opacity(0.22)))
                    }))
                    .into_any_element(),
            };
            v_flex()
                .id(("pick-cell", i))
                .w(px(w))
                .h(px(tall))
                .p(px(4.))
                .gap(px(2.))
                .rounded(px(6.))
                .cursor_pointer()
                .lights_or(format!("pick-cell-{i}"), here, wash, on)
                .child(div().w_full().flex_1().min_h_0().child(face))
                .map(|d| if named { d.child(div().h(px(line)).w_full().map(|d| if line > NAME { d.line_height(px(13.5)).line_clamp(2).text_ellipsis() } else { d.truncate() }).text_center().text_size(px(10.5)).text_color(theme.muted_foreground).child(words)) } else { d.managed_tooltip(move |window, cx| tip(words.clone(), window, cx)) })
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.pick(key.clone(), window, cx);
                }))
        }))
    }

    /// What scrolls in a card: `ends` is where each of its rows does.
    fn scrolled(&self, body: Div, ends: Vec<f32>, under: Bounds<Pixels>, more: f32, window: &Window) -> Div {
        use gpui_component::scroll::ScrollableElement as _;
        let room = f32::from(window.viewport_size().height - under.bottom()) - 16. - more;
        let ends: Vec<f32> = ends.into_iter().map(|end| end + AIR).collect();
        let tall = whole_rows(&ends, 440f32.min(room.max(160.))) + if ends.len() == 1 { AIR } else { 0. };
        let whole = ends.last().is_none_or(|end| *end <= tall);
        let tall = if whole { ends.last().map_or(0., |end| end - BETWEEN + AIR) } else { tall };
        div().relative().child(div().id("pick-cells").h(px(tall)).overflow_y_scroll().track_scroll(&self.rows).p(px(AIR)).when(!whole, |d| d.pr(px(AIR + BAR))).child(body)).flashing_scrollbar(&self.rows)
    }

    fn cells(&self, cells: &Cells, under: Bounds<Pixels>, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let tall = cell_tall(cells, self.name_line);
        let rows = cells.cells.len().div_ceil(cells.across.max(1));
        let body = self.cells_of(&cells.cells, 0, cells.across, (cells.size.0, tall), cells.named, cells.chosen.as_ref(), theme, cx);
        let ends = (1..=rows).map(|n| n as f32 * (tall + BETWEEN)).collect();
        let more = (!cells.more.is_empty()).then(|| v_flex().p(px(5.)).border_t_1().border_color(theme.border).children(cells.more.iter().enumerate().map(|(i, r)| self.row(i, r, false, self.spot.as_ref() == Some(&r.key), theme, cx))));
        div().child(self.scrolled(body, ends, under, if cells.more.is_empty() { 0. } else { cells.more.len() as f32 * ROW + 11. }, window)).children(more)
    }

    fn groups(&self, of: &Groups, under: Bounds<Pixels>, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let (across, tall) = (of.across.max(1), of.size.1);
        let (mut from, mut down, mut ends) = (0, 0., Vec::new());
        let body = v_flex().children(of.groups.iter().map(|(words, cells)| {
            let first = from;
            from += cells.len();
            down += HEADING;
            for _ in 0..cells.len().div_ceil(across) {
                down += tall + BETWEEN;
                ends.push(down);
            }
            v_flex()
                .pb(px(BETWEEN))
                .child(div().h(px(HEADING)).px(px(5.)).flex().items_center().text_size(px(11.5)).text_color(theme.muted_foreground).child(words.clone()))
                .child(self.cells_of(cells, first, across, (of.size.0, tall), false, of.chosen.as_ref(), theme, cx))
        }).collect::<Vec<_>>());
        self.scrolled(body, ends, under, 0., window)
    }

    fn table(&self, rows: usize, columns: usize, theme: &Theme, cx: &mut Context<Self>) -> Div {
        const SIDE: f32 = 16.;
        let (r, c) = self.cell;
        let on = theme.primary.opacity(0.3);
        v_flex()
            .p(px(8.))
            .gap(px(6.))
            .child(v_flex().children((1..=rows).map(|y| {
                h_flex().children((1..=columns).map(|x| {
                    let lit = y <= r && x <= c;
                    // The cells touch, so the pointer is always on one.
                    div()
                        .id(("pick-size", y * 100 + x))
                        .size(px(SIDE + 3.))
                        .p(px(1.5))
                        .cursor_pointer()
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.cell != (y, x) {
                                this.cell = (y, x);
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.pick(format!("{y},{x}").into(), window, cx);
                        }))
                        .child(div().size_full().rounded(px(3.)).border_1().border_color(if lit { theme.primary } else { theme.foreground.opacity(0.24) }).when(lit, |d| d.bg(on)))
                }))
            })))
            .child(div().h(px(16.)).text_center().text_size(px(11.5)).text_color(theme.muted_foreground).child(if r > 0 { format!("{r} × {c}") } else { String::new() }))
    }
}

/// Where each choice of a palette or a gallery stands, by its column and its
/// row, with its key; and how tall a row is where the card scrolls: there a
/// row is said by how many points down it begins.
fn spots(card: &Card, line: f32) -> (Vec<(i32, i32, SharedString)>, f32) {
    let rows = |list: &[Row], from: i32| list.iter().enumerate().map(|(i, r)| (0, from + i as i32, r.key.clone())).collect::<Vec<_>>();
    match card {
        Card::Colors(c) => {
            let mut all: Vec<_> = c.none.iter().map(|r| (0, -1, r.key.clone())).collect();
            all.extend(c.theme.iter().enumerate().flat_map(|(x, column)| column.iter().enumerate().map(move |(y, s)| (x as i32, y as i32, s.key.clone()))));
            all.extend(c.standard.iter().enumerate().map(|(x, s)| (x as i32, 100, s.key.clone())));
            all.extend(rows(&c.more, 200));
            (all, 0.)
        }
        Card::Cells(c) => {
            let (across, tall) = (c.across.max(1), cell_tall(c, line) + BETWEEN);
            let mut all: Vec<_> = c.cells.iter().enumerate().map(|(i, s)| ((i % across) as i32, (i as f32 / across as f32).floor() as i32 * tall as i32, s.key.clone())).collect();
            all.extend(rows(&c.more, 100_000));
            (all, tall)
        }
        Card::Groups(g) => {
            let (across, tall) = (g.across.max(1), g.size.1 + BETWEEN);
            let (mut all, mut down) = (Vec::new(), 0.);
            for (_, cells) in &g.groups {
                down += HEADING;
                all.extend(cells.iter().enumerate().map(|(i, s)| ((i % across) as i32, (down + (i / across) as f32 * tall) as i32, s.key.clone())));
                down += cells.len().div_ceil(across) as f32 * tall;
            }
            (all, tall)
        }
        _ => (Vec::new(), 0.),
    }
}

/// How tall a cell stands, its words with it, which have `line` of it.
fn cell_tall(cells: &Cells, line: f32) -> f32 {
    cells.size.1 + if cells.named { line + 4. } else { 0. }
}

/// The choice an arrow goes to from the one it is on: along its own row, or to
/// the nearest of the row over or under it. With none it goes to the first.
pub(crate) fn beside(spots: &[(i32, i32, SharedString)], at: Option<usize>, arrow: &str) -> Option<usize> {
    let Some(at) = at else { return (!spots.is_empty()).then_some(0) };
    let (x, y, _) = spots[at];
    let near = |ix: &usize| (spots[*ix].0 - x).abs();
    let all = 0..spots.len();
    match arrow {
        "left" => all.filter(|ix| spots[*ix].1 == y && spots[*ix].0 < x).min_by_key(near),
        "right" => all.filter(|ix| spots[*ix].1 == y && spots[*ix].0 > x).min_by_key(near),
        "up" => all.clone().map(|ix| spots[ix].1).filter(|to| *to < y).max().and_then(|to| all.filter(|ix| spots[*ix].1 == to).min_by_key(near)),
        _ => all.clone().map(|ix| spots[ix].1).filter(|to| *to > y).min().and_then(|to| all.filter(|ix| spots[*ix].1 == to).min_by_key(near)),
    }
    .or(Some(at))
}

/// How many of a gallery's things, each this wide, stand beside each other: as many as it has across, or as the window has room for.
pub fn side_by_side(most: usize, wide: f32, window: &Window) -> usize {
    let room = f32::from(window.viewport_size().width) - 28.;
    (((room + 4.) / (wide + 4.)) as usize).clamp(1, most)
}

/// `#RRGGBB` of what was typed: six digits or three, with the sign or
/// without.
fn hex(typed: &str) -> Option<String> {
    let d = typed.trim().trim_start_matches('#');
    if !d.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match d.len() {
        6 => Some(format!("#{}", d.to_uppercase())),
        3 => Some(format!("#{}", d.chars().flat_map(|c| [c, c]).collect::<String>().to_uppercase())),
        _ => None,
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(open) = self.open.as_ref() else { return div().into_any_element() };
        let body = match &open.card {
            Card::List(l) => self.list(l, open.under, &theme, window, cx),
            Card::Colors(c) => self.colors(c, &theme, cx),
            Card::Cells(c) => self.cells(c, open.under, &theme, window, cx),
            Card::Groups(g) => self.groups(g, open.under, &theme, window, cx),
            Card::Table(r, c) => self.table(*r, *c, &theme, cx),
        };
        let (t, moving) = run(open.at, if open.going { MENU_OUT } else { MENU_IN });
        let t = if open.going { 1. - t } else { t };
        let at = point(open.under.left(), open.under.bottom() + px(4.));
        let going = open.going;
        let beside = if going { None } else { self.beside_card(&theme, window, cx) };
        let card = body
            .id("pick-card")
            .occlude()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &PutAway, window, cx| this.close(window, cx)))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(&theme))
            .opacity(t)
            .when(moving, |d| d.child(crate::widgets::next_frame()));
        let sheet = div().absolute().inset_0();
        // The control's own words, in the control, with what is chosen of them and the caret.
        let written = open.boxed.as_ref().filter(|_| !going).map(|_| {
            let (b, (before, after, between, snug)) = (open.under, box_room(open.under.size.width.into()));
            // Its place is told from inside its line.
            let sign = after + between + 11. - snug;
            let at = b.origin + point(px(before), px(0.));
            let words = h_flex()
                .occlude()
                .cursor_text()
                .w(b.size.width - px(before + sign - crate::naming::CARET))
                .h(b.size.height)
                .text_size(px(words_size()))
                .text_color(theme.foreground)
                .key_context(CONTEXT)
                .on_action(cx.listener(|this, _: &PutAway, window, cx| this.close(window, cx)))
                .child(Input::new(&self.entry).in_place());
            // What is anchored stands at whole points, and the control between them.
            let whole = at.map(|v| v.floor());
            anchored().position(whole).child(div().pl(at.x - whole.x).pt(at.y - whole.y).child(words))
        });
        div()
            .absolute()
            .inset_0()
            .child(if going { sheet.into_any_element() } else { crate::widgets::press_off(sheet.id("pick-sheet"), cx.listener(|this, _, window, cx| this.close(window, cx))).into_any_element() })
            .child(anchored().position(at).snap_to_window_with_margin(px(8.)).child(card))
            .children(beside)
            .children(written)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{beside, hex, spots, Card, Colors, Lit, Row, Swatch, whole_rows, NAME};

    #[test]
    fn a_gallery_ends_at_a_whole_row() {
        assert_eq!(whole_rows(&[30., 60., 90.], 100.), 90.);
        assert_eq!(whole_rows(&[30., 60., 90.], 75.), 60.);
        assert_eq!(whole_rows(&[30., 60., 90.], 10.), 10.);
        assert_eq!(whole_rows(&[], 10.), 0.);
    }

    #[test]
    fn the_arrows_go_from_choice_to_choice() {
        let row = |key: &'static str| Row::new(key, key);
        let one = |key: &'static str| Swatch { key: key.into(), color: gpui::black() };
        let card = Card::Colors(Colors { theme: vec![vec![one("a0"), one("a1")], vec![one("b0"), one("b1")]], standard: vec![one("s0"), one("s1"), one("s2")], none: Some(row("none")), chosen: None, more: vec![row("thin"), row("thick")] });
        let (all, _) = spots(&card, NAME);
        let go = |from: &str, arrow: &str| all[beside(&all, all.iter().position(|s| s.2 == from), arrow).unwrap()].2.to_string();
        assert_eq!((go("", "down"), go("none", "down"), go("a0", "right"), go("b0", "right")), ("none".into(), "a0".into(), "b0".into(), "b0".into()));
        assert_eq!((go("b1", "down"), go("s2", "up"), go("s2", "down"), go("thin", "down"), go("thick", "down")), ("s1".into(), "b1".into(), "thin".into(), "thick".into(), "thick".into()));
        assert_eq!(go("a0", "up"), "none");
    }

    #[test]
    fn many_answers_come_to_one() {
        assert_eq!(Lit::of([]), Lit::Off);
        assert_eq!(Lit::of([true, true]), Lit::On);
        assert_eq!(Lit::of([false]), Lit::Off);
        assert_eq!(Lit::of([true, false, true]), Lit::Some);
    }

    #[test]
    fn a_color_typed_is_six_digits_or_three() {
        assert_eq!(hex("#1a2B3c").as_deref(), Some("#1A2B3C"));
        assert_eq!(hex(" f0c ").as_deref(), Some("#FF00CC"));
        assert_eq!(hex("12345"), None);
        assert_eq!(hex("zzz"), None);
    }
}
