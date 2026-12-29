//! The window's shared drawing: one way to draw each thing, used by every
//! view and never drawn again by hand. A button is `choice_pill`; on or
//! off is `Motion::switch`; a choice among a few is `Motion::segmented`; a
//! key is drawn on caps by `key_text`; a hover's label is `tip`; a page's
//! content comes in by `page_in`; something over the window comes in by
//! `fade_in`; something small that is there or is not plays its change by
//! `Motion::amount`; what lights under the pointer or is on goes by
//! `hover_layer`, `lit` and `chosen`; any other number on its way is a
//! `Glide`; a drawing that answers the pointer goes by `Fig`.
//!
//! The timings are the studio's (the standards' `docs/design.md`,
//! Motion, Timing), and every motion eases with `ease_out_quint`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

/// A menu or a list coming in, and going out.
pub const MENU_IN: Duration = Duration::from_millis(140);
pub const MENU_OUT: Duration = Duration::from_millis(110);
/// A fold, a row that comes or goes, a switch, something small that is
/// there or is not.
pub const FOLD_ANIM: Duration = Duration::from_millis(200);
/// A choice's plate sliding, a sidebar, a tab.
pub const SLIDE: Duration = Duration::from_millis(220);
/// A page's content fading in.
pub const PAGE_IN: Duration = Duration::from_millis(240);

/// A ground under the pointer coming and going, and what a press lights.
pub const HOVER: Duration = Duration::from_millis(180);

/// gpui's `ease_out_cubic` is private to its animations; a color's fade
/// and a plate's slide take this, which leaves room to see them go.
pub fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// How far along an eased motion is `t` of its time in.
pub fn eased(t: f32) -> f32 {
    ease_out_quint()(t)
}

/// One number on its way to another: a length, how far something is out,
/// how lit it is. Whatever a press can turn round part way is one of
/// these, and nothing else keeps a clock for it. It sets off from where it
/// stands, so it is turned round, or sent elsewhere, at any moment with no
/// jump; a clock run backwards by the time it had left is not that, since
/// an eased motion is most of the way there long before half its time.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    to: f32,
    /// When it set off; none at rest.
    at: Option<Instant>,
    len: Duration,
    curve: fn(f32) -> f32,
}

impl Glide {
    /// At rest at `value`. It eases as every motion does.
    pub fn rest(value: f32, len: Duration) -> Self {
        Self { from: value, to: value, at: None, len, curve: eased }
    }

    /// Setting off now from one value to another.
    pub fn going(from: f32, to: f32, len: Duration) -> Self {
        Self { from, to, at: Some(clock()), len, curve: eased }
    }

    /// With the gentler curve, for a color, and for a plate whose way is
    /// short: `ease_out_quint` does most of a short way in two frames.
    pub fn soft(self) -> Self {
        Self { curve: ease_out_cubic, ..self }
    }

    /// Off for `to` from where it stands, unless it is going there. Asked
    /// at every draw. As it sets off the window has another frame, whatever
    /// is drawn of it (`drawing`): at its first it stands where it stood, and
    /// what is drawn only once it is partly there asked for none.
    pub fn head(&mut self, to: f32) {
        if self.turn(to) {
            BEGUN.with(|b| b.borrow_mut().insert((HERE.get(), "a motion".into())));
        }
    }

    /// The same for a light, whose layer asks for the frames (`hover_layer`).
    fn turn(&mut self, to: f32) -> bool {
        let off = (self.to - to).abs() > 0.01;
        if off {
            *self = Self { from: self.now(), to, at: Some(clock()), ..*self };
        }
        off
    }

    pub fn now(&self) -> f32 {
        let Some(at) = self.at.filter(|_| !self.done()) else { return self.to };
        self.from + (self.to - self.from) * (self.curve)((since(at).as_secs_f32() / self.len.as_secs_f32()).min(1.))
    }

    pub fn to(&self) -> f32 {
        self.to
    }

    pub fn done(&self) -> bool {
        self.at.is_none_or(|at| since(at) >= self.len)
    }
}

/// What shows in one place, changed there for another: the one before goes
/// as the next comes, together never less than whole, so the place is not
/// bare between the two. Turned back, or on to a third, each sets off from
/// where it is seen. The first sight plays nothing.
pub struct Swap<K> {
    /// The one showing last, and before it those on their way out.
    seen: Vec<(K, Glide)>,
}

impl<K> Default for Swap<K> {
    fn default() -> Self {
        Self { seen: Vec::new() }
    }
}

impl<K: Copy + PartialEq> Swap<K> {
    /// Asked at every draw which it is.
    pub fn head(&mut self, to: K) {
        if let Some(at) = self.seen.iter().position(|(k, _)| *k == to) {
            let one = self.seen.remove(at);
            self.seen.push(one);
        } else {
            let first = self.seen.is_empty();
            self.seen.push((to, if first { Glide::rest(1., HOVER).soft() } else { Glide::rest(0., HOVER).soft() }));
        }
        let last = self.seen.len() - 1;
        for (i, (_, by)) in self.seen.iter_mut().enumerate() {
            by.head(if i == last { 1. } else { 0. });
        }
        self.seen.retain(|(_, by)| by.to() > 0. || !by.done());
    }

    /// Each to be drawn and how far there it is, the one showing last, on
    /// top: the others are drawn as they were and take no press.
    pub fn seen(&self) -> Vec<(K, f32)> {
        self.seen.iter().map(|(k, by)| (*k, by.now())).collect()
    }

    pub fn moving(&self) -> bool {
        self.seen.iter().any(|(_, by)| !by.done())
    }

    /// `to` drawn in the place of what was there, each by `draw`, which is
    /// told whether it is the one showing. The place is as tall as that one;
    /// one going lies under it, `up` from the top by as far as it was
    /// scrolled, and takes no press.
    pub fn drawn(&mut self, to: K, up: Pixels, mut draw: impl FnMut(K, bool) -> AnyElement) -> Div {
        self.head(to);
        let mut place = div().relative().w_full();
        for (k, by) in self.seen() {
            let el = div().w_full().opacity(by).child(draw(k, k == to));
            place = place.child(if k == to { el } else { el.absolute().top(up).left_0().child(div().absolute().inset_0().occlude()) });
        }
        place.when(self.moving(), |d| d.child(next_frame()))
    }
}

/// The card beside a list, with what the row under the pointer holds. It is
/// one card for all of the rows: it slides to the next one's place and takes
/// its height while what is in it is swapped, and only the first to show and
/// the last to go fade the card itself. A card a row, one going as the next
/// came, was thin between the two and jumped to its place, and a pointer
/// drawn down the list made it flicker at every row.
pub struct Flyout {
    out: Glide,
    top: Glide,
    high: Glide,
    pub within: Swap<usize>,
}

impl Flyout {
    pub fn away() -> Self {
        Self { out: Glide::rest(0., HOVER).soft(), top: Glide::rest(0., SLIDE).soft(), high: Glide::rest(0., SLIDE).soft(), within: Swap::default() }
    }

    /// Asked at every draw: the row whose card shows, with the card's top
    /// and its height, or none.
    pub fn head(&mut self, to: Option<(usize, f32, f32)>) {
        let Some((row, top, high)) = to else { return self.out.head(0.) };
        if self.out.now() <= 0. {
            *self = Self { top: Glide::rest(top, SLIDE).soft(), high: Glide::rest(high, SLIDE).soft(), ..Self::away() };
        }
        self.out.head(1.);
        self.top.head(top);
        self.high.head(high);
        self.within.head(row);
    }

    /// How far out it is, its top and its height, on whole pixels.
    pub fn seen(&self) -> (f32, f32, f32) {
        let whole = |v: f32| (v * 2.).round() / 2.;
        (self.out.now(), whole(self.top.now()), whole(self.high.now()))
    }

    pub fn moving(&self) -> bool {
        !(self.out.done() && self.top.done() && self.high.done()) || self.within.moving()
    }
}

/// How lit one thing stands: by the pointer over it, and by being on,
/// chosen or showing. The two are one ground, so a press takes the one
/// into the other.
struct Light {
    hover: Glide,
    on: Option<Glide>,
    /// When its icon set off, and how long it moves (`lively`).
    plays: Option<(Instant, Duration)>,
    /// The icon asked for last, whose motion a pointer coming to it starts.
    icon: &'static str,
    /// Whether the switch it is stood on when it was drawn last (`turned`).
    was: Option<bool>,
    /// How many layers of it are drawn (`Drawn`).
    drawn: usize,
}

impl Light {
    /// Its icon sets off, unless it is still under way.
    fn play(&mut self) {
        if let Some(len) = icons::moving::length(self.icon).filter(|_| !self.playing()) {
            self.plays = Some((clock(), len));
        }
    }

    fn playing(&self) -> bool {
        self.plays.is_some_and(|(at, len)| since(at) < len)
    }

    fn shown(&self) -> SharedString {
        match self.plays {
            Some((at, _)) => icons::moving::at(self.icon, since(at)),
            None => self.icon.into(),
        }
    }
}

impl Default for Light {
    fn default() -> Self {
        Self { hover: Glide::rest(0., HOVER).soft(), on: None, plays: None, icon: "", was: None, drawn: 0 }
    }
}

thread_local! {
    /// Everything that lights, by its window and its key, for as long as it
    /// is drawn.
    static LIGHTS: RefCell<HashMap<u64, HashMap<SharedString, Light>>> = RefCell::default();
    /// What began to move in the frame being drawn, by its window and its
    /// key, and has asked for no frame of its own (`drawing`).
    static BEGUN: RefCell<HashSet<(u64, SharedString)>> = RefCell::default();
    /// The window being drawn.
    static HERE: Cell<u64> = const { Cell::new(0) };
    /// How tall it is.
    static TALL: Cell<f32> = const { Cell::new(0.) };
    /// When the frame being drawn began, while one is (`clock`).
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether the person asked for less motion.
    static STILL: Cell<bool> = const { Cell::new(false) };
    /// What each window showed last, and the window whose frame being drawn
    /// is the first of another (`shows`).
    static SHOWN: RefCell<HashMap<u64, u64>> = RefCell::default();
    static NEW: Cell<Option<u64>> = const { Cell::new(None) };
    /// How deep in what is shown the drawing is (`within`).
    static WITHIN: Cell<u32> = const { Cell::new(0) };
}

/// What a window shows, a file by its own number, said as it begins to be
/// drawn. Two files of a kind have the same tools under the same keys, and
/// one shown in the other's place found its tools as the other had left them,
/// or as they were when one of its kind was last seen: the arrow of the tools
/// turned over once more in every file gone to, and one's alignment faded
/// into the other's. In the first frame of another everything stands where it
/// belongs, and only what changes after that moves.
pub fn shows(what: u64) {
    let here = HERE.get();
    if SHOWN.with(|s| s.borrow_mut().insert(here, what)) != Some(what) {
        NEW.set(Some(here));
    }
}

/// Held while something of what is shown is drawn: the tabs over it move as
/// it changes, and it does not.
pub struct Within(());

pub fn within() -> Within {
    WITHIN.set(WITHIN.get() + 1);
    Within(())
}

impl Drop for Within {
    fn drop(&mut self) {
        WITHIN.set(WITHIN.get() - 1);
    }
}

/// Whether what is being drawn is seen for the first time in its place.
fn first_seen() -> bool {
    WITHIN.get() > 0 && NEW.get() == Some(HERE.get())
}

/// The moment a motion goes by: one for all of a frame. What a thing drew
/// itself at and whether it is to have another frame are asked one after the
/// other, and with a clock read at each, a motion whose end fell between the
/// two had no last frame: an icon stayed a sixtieth of a second short of
/// where it stands, until something else had the window drawn.
fn clock() -> Instant {
    FRAME.get().unwrap_or_else(Instant::now)
}

/// How long ago `at` was, by it.
fn since(at: Instant) -> Duration {
    clock().saturating_duration_since(at)
}

/// Said by each window's root as it begins to draw: one thing has one key
/// in every window, and lights in the one the pointer is in.
///
/// What begins to move in the frame has the next one too, whatever draws it:
/// on its first frame a thing on its way out stands exactly where it stood, so
/// a caller that asks for frames while it is partly there asks for none, and it
/// went only once something else had the window drawn.
pub fn drawing(window: &mut Window, cx: &mut App) {
    STILL.set(cx.reduce_motion());
    FRAME.set(Some(Instant::now()));
    cx.defer(|_| FRAME.set(None));
    let here = window.window_handle().window_id().as_u64();
    HERE.set(here);
    NEW.set(None);
    TALL.set(f32::from(window.viewport_size().height));
    window.defer(cx, move |window, _| {
        let begun = BEGUN.with(|b| {
            let mut all = b.borrow_mut();
            let before = all.len();
            all.retain(|(at, _)| *at != here);
            all.len() < before
        });
        if begun {
            window.refresh();
        }
    });
}

/// How tall what floats in the window drawn now may be, `most` where it has
/// the room.
pub(crate) fn no_taller(most: f32) -> f32 {
    let view = TALL.get();
    crate::touch::no_taller(if view > 0. { most.min((view - 28.).max(120.)) } else { most })
}

/// The bar of what scrolls in a card, laid over it `pad` further to the right,
/// in the card's own padding, so it stands beside the rows and not on them.
pub(crate) fn bar_beside<H: gpui_component::scroll::ScrollbarHandle + Clone>(handle: &H, pad: f32) -> Div {
    use gpui_component::scroll::ScrollableElement as _;
    div().absolute().top_0().bottom_0().left_0().right(px(-pad)).flashing_scrollbar(handle)
}

/// Whether what drops from a control goes up from it: a control at the
/// window's foot has no room for it below, where it was pushed up over the
/// control and took the press that would have put it away.
pub fn goes_up(under: Bounds<Pixels>, tall: f32) -> bool {
    const APART: f32 = 4. + 8.;
    f32::from(under.bottom()) + tall + APART > TALL.get() && f32::from(under.top()) >= tall + APART
}

/// How lit something under the pointer stands, from 0 to 1. It comes and
/// goes over `HOVER` from wherever it stood, so a pointer that passes over
/// turns back with no jump.
pub fn lit(key: &str) -> f32 {
    LIGHTS.with(|l| l.borrow().get(&HERE.get()).and_then(|l| l.get(key)).map_or(0., |l| l.hover.now()))
}

/// The icon of a button that does something when pressed: it moves once as
/// the pointer comes to the button, all of which starts it. Asked at every
/// draw, before the `hover_layer` of the same key, which asks for the
/// frames.
pub fn lively(key: &str, icon: &'static str) -> SharedString {
    with_light(key, |l| {
        l.icon = icon;
        l.shown()
    })
}

/// The icon of a switch: filled while it is on, and moving once as it is
/// turned. The first sight plays nothing.
pub fn turned(key: &str, icon: &'static str, on: bool) -> SharedString {
    with_light(key, |l| {
        let first = first_seen();
        if first {
            l.plays = None;
        }
        let turned = l.was.replace(on).is_some_and(|was| was != on) && !first;
        let worn = icons::moving::worn(icon, on);
        // A pointer passing over leaves a switch be.
        l.icon = worn;
        if turned && !STILL.get() {
            l.plays = None;
            l.play();
        }
        let shown = l.shown();
        l.icon = "";
        if l.playing() { shown } else { worn.into() }
    })
}

fn with_light<T>(key: &str, then: impl FnOnce(&mut Light) -> T) -> T {
    LIGHTS.with(|l| then(l.borrow_mut().entry(HERE.get()).or_default().entry(key.to_string().into()).or_default()))
}

/// How far on something stands, from 0 to 1: a tool, a row chosen, the
/// section showing. The first sight plays nothing, nor does the first
/// after it was not drawn. Asked at every draw with a `hover_layer` of the
/// same key in what it colors, which asks for the frames.
pub fn chosen(key: &str, on: bool) -> f32 {
    strength(key, if on { 1. } else { 0. })
}

/// The same for what may be on in part.
pub fn strength(key: &str, to: f32) -> f32 {
    LIGHTS.with(|l| {
        let mut all = l.borrow_mut();
        let on = all.entry(HERE.get()).or_default().entry(key.to_string().into()).or_default().on.get_or_insert(Glide::rest(to, HOVER).soft());
        if first_seen() {
            *on = Glide::rest(to, HOVER).soft();
        } else if on.to() != to {
            on.turn(to);
            if !on.done() {
                BEGUN.with(|b| b.borrow_mut().insert((HERE.get(), key.to_string().into())));
            }
        }
        on.now()
    })
}

/// The ground of what lights: `wash` under the pointer and `held` while it
/// is on, each as far as it has come.
pub fn ground(key: &str, on: bool, wash: Hsla, held: Hsla) -> Hsla {
    mix(wash.opacity(lit(key)), held, chosen(key, on))
}

/// One layer of a light in a window, kept by gpui with what it keeps of the
/// element and dropped the frame the element is no longer drawn: a row
/// scrolled away or a menu closed under the pointer is dark when it is
/// seen again.
struct Drawn(u64, SharedString);

impl Drawn {
    fn new(here: u64, key: SharedString) -> Self {
        LIGHTS.with(|l| l.borrow_mut().entry(here).or_default().entry(key.clone()).or_default().drawn += 1);
        Self(here, key)
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        // The app may be on its way out, and the lights gone before it.
        let _ = LIGHTS.try_with(|l| {
            let mut windows = l.borrow_mut();
            let Some(all) = windows.get_mut(&self.0) else { return };
            if let Some(light) = all.get_mut(&self.1) {
                light.drawn = light.drawn.saturating_sub(1);
                if light.drawn == 0 {
                    all.remove(&self.1);
                }
            }
            if all.is_empty() {
                windows.remove(&self.0);
            }
        });
    }
}

/// A layer under an element's own children that hears the pointer come and
/// go, for `lit`: a hover's ground fades in and out with it, where gpui's
/// `hover` style is there or not from one frame to the next. It takes no
/// press and blocks nothing. The key is the thing's own in its window: two
/// things of one key light together. A press held leaves it lit.
pub fn hover_layer(key: impl Into<SharedString>) -> AnyElement {
    let key: SharedString = key.into();
    let here = HERE.get();
    let held = key.clone();
    let layer = canvas(
        move |bounds, window, _| {
            window.with_global_id(ElementId::Name(format!("hover-{held}").into()), |id, window| {
                window.with_element_state(id, |drawn: Option<Drawn>, _| ((), drawn.unwrap_or_else(|| Drawn::new(here, held.clone()))))
            });
            // Asked here, once all that colors itself by the key has: a layer
            // made before the plate it is under was asked would find nothing
            // moving yet, and the plate stood as it was until something else
            // had the window drawn.
            BEGUN.with(|b| b.borrow_mut().remove(&(here, held.clone())));
            if LIGHTS.with(|l| l.borrow().get(&here).and_then(|l| l.get(&held)).is_some_and(|l| !l.hover.done() || l.playing() || l.on.is_some_and(|on| !on.done()))) {
                window.request_animation_frame();
            }
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |_, hitbox, window, cx| {
            window.note_light(&hitbox, lit(&key));
            let view = window.current_view();
            let turn = move |on: bool| {
                LIGHTS.with(|l| {
                    let mut all = l.borrow_mut();
                    let Some(light) = all.get_mut(&here).and_then(|l| l.get_mut(&key)) else { return false };
                    let was = light.hover.to();
                    light.hover.turn(if on { 1. } else { 0. });
                    if on && was < 0.5 && !STILL.get() {
                        light.play();
                    }
                    was != light.hover.to()
                })
            };
            // What came under a pointer that did not move, or went.
            if turn(hitbox.is_hovered(window) && !cx.has_active_drag()) {
                window.defer(cx, move |_, cx| cx.notify(view));
            }
            let left = turn.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && turn(hitbox.is_hovered(window) && !cx.has_active_drag()) {
                    cx.notify(view);
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && left(false) {
                    cx.notify(view);
                }
            });
        },
    );
    div().absolute().inset_0().child(layer.size_full()).into_any_element()
}

/// What lights under the pointer, laid on an element that is drawn by hand.
pub trait Lights: Styled + ParentElement + Sized {
    /// A wash under the pointer.
    fn lights(self, key: impl Into<SharedString>, wash: Hsla) -> Self {
        let key = key.into();
        let by = lit(&key);
        let d = if by > 0. { self.bg(wash.opacity(by)) } else { self };
        d.child(hover_layer(key))
    }

    /// A wash under the pointer, and another ground while it is on.
    fn lights_or(self, key: impl Into<SharedString>, on: bool, wash: Hsla, held: Hsla) -> Self {
        let key = key.into();
        self.bg(ground(&key, on, wash, held)).child(hover_layer(key))
    }

    /// Its ink alone, from `rest` to `to`: a button on something that lights
    /// already, or stands lit (a row, a tab, a tile, a field). A plate lit on a
    /// lit plate read as a hover inside a hover.
    fn inks(self, key: impl Into<SharedString>, rest: Hsla, to: Hsla) -> Self {
        let key = key.into();
        self.text_color(mix(rest, to, lit(&key))).child(hover_layer(key))
    }
}

impl<T: Styled + ParentElement> Lights for T {}

/// A small button on a row that lights: its icon alone, `side` square, in the
/// muted ink until the pointer is on it, and no plate (`Lights::inks`). One that
/// takes something away goes to the danger's ink.
pub fn row_button(id: impl Into<SharedString>, icon: &'static str, words: impl Into<SharedString>, (side, size): (f32, f32), live: bool, theme: &gpui_component::Theme) -> Stateful<Div> {
    use gpui_component::tooltip::ManagedTooltipExt as _;
    let (id, words): (SharedString, SharedString) = (id.into(), words.into());
    let alive = chosen(&format!("{id}:live"), live);
    let to = if icon == "icons/trash.svg" { theme.danger } else { theme.foreground };
    let rest = theme.muted_foreground.opacity(0.4 + 0.6 * alive);
    div()
        .id(id.clone())
        .relative()
        .flex_shrink_0()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .inks(id, rest, if live { to } else { rest })
        .when(alive > 0. && alive < 1., |d| d.child(next_frame()))
        .when(live, |d| d.cursor_pointer())
        .child(Icon::default().path(icon).with_size(px(size)))
        .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation()
        })
}

/// A color part of the way to another.
pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    // Through the colors as they cover what is under them, so a half clear
    // one and a whole one meet with nothing darker between them.
    let (a, b) = (from.to_rgb(), to.to_rgb());
    let alpha = a.a + (b.a - a.a) * t;
    if alpha <= 0. {
        return transparent_black();
    }
    let along = |x: f32, y: f32| (x * a.a + (y * b.a - x * a.a) * t) / alpha;
    Rgba { r: along(a.r, b.r), g: along(a.g, b.g), b: along(a.b, b.b), a: alpha }.into()
}

/// The ground round a picture that is a button, `on` from 0 to 1.
pub fn disc_ground(theme: &gpui_component::Theme, on: f32) -> Hsla {
    theme.foreground.opacity(0.14 * on)
}

/// Words heavier while they are on, `there` from 0 to 1, in one ink then
/// and another at rest: the two weights one over the other, one of them
/// always whole, since two halves over each other are paler than either
/// and the words would dim on their way. The heavier gives the room, so the
/// change moves nothing beside them.
pub fn weighted(words: impl Into<SharedString>, there: f32, on: Hsla, off: Hsla) -> Div {
    let words: SharedString = words.into();
    let ink = mix(off, on, there);
    let name = |weight, by: f32| div().truncate().font_weight(weight).text_color(ink).opacity((by * 2.).min(1.)).child(words.clone());
    div().relative().min_w_0().child(name(FontWeight::MEDIUM, there)).when(there < 1., |d| d.child(name(FontWeight::NORMAL, 1. - there).absolute().inset_0()))
}

/// What lies past the round corners of a box, covered in the ground it stands
/// on, where the engine clips to a square. On an Apple system a box that hides
/// what is past it clips to its curves itself, and this paints nothing.
pub fn round_corners(ground: Hsla, round: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            if cfg!(target_vendor = "apple") {
                return;
            }
            let r = px(round);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                // Its inside is the same ink, clear: the curve is mixed of the two.
                window.paint_quad(quad(b.dilate(r), r * 2., ground.alpha(0.), r, ground, BorderStyle::Solid));
            });
        },
    )
    .absolute()
    .inset_0()
}

/// What a button is, which is how its pill is drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    /// One of several, or the way out: an outline. The default.
    Quiet,
    /// The one thing a page waits on: filled with the accent.
    Primary,
    /// What cannot be taken back: the danger's ink and outline.
    Danger,
}

/// The window's button: a pill with an icon before its word. Every
/// button is one; the toolkit's `Button` is only for a button that is an
/// icon alone. `off` is one that cannot be pressed now: paler, and the
/// caller gives it no click (`.when(!off, ..)`).
pub fn choice_pill(id: impl Into<ElementId>, icon: &'static str, label: impl Into<SharedString>, kind: Press, off: bool, theme: &gpui_component::Theme) -> Stateful<Div> {
    let ink = match kind {
        Press::Danger => theme.danger,
        Press::Primary => theme.primary_foreground,
        Press::Quiet => theme.foreground,
    };
    let id: ElementId = id.into();
    let key = format!("pill-{id}");
    let by = if off { 0. } else { lit(&key) };
    let icon = if off { icon.into() } else { lively(&key, icon) };
    let (ground, edge) = match kind {
        Press::Danger => (theme.danger.opacity(0.1 * by), theme.danger.opacity(0.35)),
        Press::Primary => (mix(theme.primary, theme.primary.opacity(0.85), by), theme.primary),
        // An edge of the ink, not the border's color: on a card the
        // border is the card's own shade and the pill had no outline.
        Press::Quiet => (theme.foreground.opacity(0.06 * by), theme.foreground.opacity(0.16)),
    };
    h_flex()
        .id(id)
        .h(px(28.))
        .px(px(12.))
        .gap(px(6.))
        .flex_shrink_0()
        .items_center()
        .rounded_full()
        .text_size(px(12.5))
        .text_color(ink)
        .border_1()
        .border_color(edge)
        .bg(ground)
        .when(!off, |d| d.child(hover_layer(key)))
        .child(Icon::default().path(icon).with_size(px(14.)).text_color(ink))
        .child(label.into())
        .map(|d| if off { d.opacity(0.4) } else { d.cursor_pointer() })
}

/// `choice_pill` in the size a strip or a foot line takes.
pub fn small_pill(id: impl Into<ElementId>, icon: &'static str, label: impl Into<SharedString>, kind: Press, off: bool, theme: &gpui_component::Theme) -> Stateful<Div> {
    choice_pill(id, icon, label, kind, off, theme).h(px(24.)).px(px(10.)).gap(px(5.)).text_size(px(12.))
}

/// The first page's button: a round outline with its icon on a disc of the
/// accent, its word, and its keys. `on` is how far it stands lit by itself,
/// while what it opened is out.
pub fn disc_pill(id: &'static str, icon: &'static str, label: impl Into<SharedString>, keys: Option<String>, on: f32, theme: &gpui_component::Theme) -> Stateful<Div> {
    let key = format!("pill-{id}");
    let icon = lively(&key, icon);
    h_flex()
        .id(id)
        .flex_shrink_0()
        .h(px(38.))
        .pl(px(5.))
        .pr(px(13.))
        .gap(px(9.))
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(theme.foreground.opacity(0.16))
        .bg(theme.foreground.opacity(0.06 * lit(&key).max(on)))
        .cursor_pointer()
        .child(hover_layer(key))
        .child(div().size(px(26.)).flex_shrink_0().rounded_full().bg(theme.primary).flex().items_center().justify_center().child(Icon::default().path(icon).with_size(px(15.)).text_color(theme.primary_foreground)))
        .child(div().text_size(px(13.)).text_color(theme.foreground).child(label.into()))
        .children(keys.map(|k| kbd_hint(&k, theme)))
}



/// Asks for the next frame while it is drawn, and takes no room: what a
/// motion drawn off our own clock puts in what it moves while it runs,
/// where `with_animation` would have asked for the frames. It has no id,
/// so whether it is there changes the id of nothing near it.
pub fn next_frame() -> AnyElement {
    canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| ()).absolute().size_0().into_any_element()
}

/// The icon a key's sign is drawn with: none for a character that is not
/// one. Off a Mac ⌘ and ⌥ are the words Ctrl and Alt on their caps.
pub fn key_sign(c: char) -> Option<&'static str> {
    Some(match c {
        '⌘' if cfg!(target_os = "macos") => "icons/key-command.svg",
        '⌥' if cfg!(target_os = "macos") => "icons/key-option.svg",
        '⇧' => "icons/key-shift.svg",
        '⌃' => "icons/chevron-up.svg",
        '↩' => "icons/key-return.svg",
        '⇥' => "icons/key-tab.svg",
        '↑' => "icons/arrow-up.svg",
        '↓' => "icons/arrow-down.svg",
        '←' => "icons/arrow-left.svg",
        '→' => "icons/arrow-right.svg",
        '⌫' => "icons/backspace.svg",
        '⌦' => "icons/key-delete.svg",
        _ => return None,
    })
}

/// The signs a key is written with.
const KEY_SIGNS: [char; 12] = ['⌘', '⌥', '⇧', '⌃', '↩', '⇥', '↑', '↓', '←', '→', '⌫', '⌦'];

/// A word a sign can stand before as one key: "⇧Tab".
const KEY_WORDS: [&str; 5] = ["Tab", "Esc", "Enter", "Space", "Return"];

/// A piece of a line that names keys: words, or one shortcut's keys.
pub enum KeyPiece {
    Words(String),
    Keys(Vec<String>),
}

/// A line cut into its words and its shortcuts. A shortcut is a run of
/// signs with the one key after them (a letter, a digit, a mark, or one
/// of `KEY_WORDS`). Brackets that hold only shortcuts are dropped: the
/// caps set them apart already.
pub fn key_pieces(text: &str) -> Vec<KeyPiece> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<KeyPiece> = Vec::new();
    let mut words = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !KEY_SIGNS.contains(&chars[i]) {
            words.push(chars[i]);
            i += 1;
            continue;
        }
        let mut keys: Vec<String> = Vec::new();
        while i < chars.len() && KEY_SIGNS.contains(&chars[i]) {
            keys.push(chars[i].to_string());
            i += 1;
        }
        let rest: String = chars[i..].iter().collect();
        if let Some(w) = KEY_WORDS.iter().find(|w| rest.starts_with(**w)) {
            keys.push(w.to_string());
            i += w.chars().count();
        } else if let Some(c) = chars.get(i).filter(|c| !c.is_whitespace() && !matches!(c, ')' | '(' | '）' | '（')) {
            let alone = chars.get(i + 1).is_none_or(|n| !n.is_alphanumeric());
            if alone && (c.is_alphanumeric() || matches!(c, ',' | '.' | '/' | '[' | ']' | '-' | '=')) {
                keys.push(c.to_uppercase().to_string());
                i += 1;
            }
        }
        if !words.is_empty() {
            out.push(KeyPiece::Words(std::mem::take(&mut words)));
        }
        out.push(KeyPiece::Keys(keys));
    }
    if !words.is_empty() {
        out.push(KeyPiece::Words(words));
    }
    // "(⌘K)": the brackets go.
    let mut at = 0;
    while at + 2 < out.len() + 1 {
        let opens = matches!(&out[at], KeyPiece::Words(w) if w.ends_with(['(', '（']));
        if opens && matches!(out.get(at + 1), Some(KeyPiece::Keys(_))) && matches!(out.get(at + 2), Some(KeyPiece::Words(w)) if w.starts_with([')', '）'])) {
            if let KeyPiece::Words(w) = &mut out[at] {
                w.pop();
            }
            if let KeyPiece::Words(w) = &mut out[at + 2] {
                w.remove(0);
            }
        }
        at += 1;
    }
    out.retain(|p| !matches!(p, KeyPiece::Words(w) if w.trim().is_empty() && w.is_empty()));
    out
}

const KEY_CAP: f32 = 17.;

/// One key on its cap: a small plate, every one the same height and no
/// narrower than that, the key in its middle. A sign is an icon and a
/// letter a letter, both of one size; on equal plates they read as one
/// size, which side by side on a line of words they never did.
pub fn key_cap(key: &str) -> Div {
    key_cap_sized(key, KEY_CAP, 10.5)
}

/// The same at a height and a size of its own, for a list of commands.
pub fn key_cap_sized(key: &str, cap: f32, size: f32) -> Div {
    let sign = key.chars().next().filter(|_| key.chars().count() == 1).and_then(key_sign);
    let word = match key {
        "⌘" => "Ctrl",
        "⌥" => "Alt",
        other => other,
    };
    div()
        .flex_shrink_0()
        .h(px(cap))
        .min_w(px(cap))
        .px(px(3.5))
        .rounded(px(4.5))
        .bg(hsla(0., 0., 0.5, 0.17))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(size))
        .line_height(px(cap))
        .font_weight(FontWeight::MEDIUM)
        .map(|d| match sign {
            Some(path) => d.child(Icon::default().path(path).with_size(px(size))),
            None => d.child(word.to_string()),
        })
}

/// Words that name keys, written as the Mac has them ("Search (⌘K)"),
/// with each shortcut drawn as its keys on caps. Every place the window
/// shows a key goes through this (or `kbd_hint`, or `tip`); a string with
/// a sign in it is never handed to the window as it is.
pub fn key_text(text: &str) -> Div {
    let mut row = h_flex().flex_shrink_0().items_center();
    for piece in key_pieces(text) {
        row = match piece {
            KeyPiece::Words(w) => row.child(div().flex_shrink_0().child(w.replace(' ', "\u{a0}"))),
            KeyPiece::Keys(keys) => row.child(h_flex().flex_shrink_0().gap(px(2.)).mx(px(1.)).children(keys.iter().map(|k| key_cap(k)))),
        };
    }
    row
}

/// A shortcut beside what it does, in the quiet ink.
#[allow(dead_code)] // the studio's, for a key drawn by itself
pub fn kbd_hint(text: &str, theme: &gpui_component::Theme) -> Div {
    key_text(text).text_color(theme.muted_foreground)
}

/// A hover's label, with the keys it names on caps: what every
/// `managed_tooltip` in the window builds. The toolkit's managed tooltip
/// comes in, and slides to the next element on a row; gpui's plain
/// `.tooltip` jumps in and out, and a row with both read as two kinds.
pub fn tip(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    let text: SharedString = text.into();
    gpui_component::tooltip::Tooltip::element(move |_, _| key_text(&text)).build(window, cx)
}

/// A page's content, fading in where it stands when it arrives,
/// keyed on the page so it plays once each time the page is shown.
pub fn page_in(id: impl Into<SharedString>, el: Div) -> AnyElement {
    el.with_animation(ElementId::Name(id.into()), Animation::new(PAGE_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t)).into_any_element()
}

/// Something that lies over the whole window with no way out of its own
/// (a question, a lightbox), fading in once each time it appears. The id
/// is the element's own: forgotten once it is no longer drawn.
#[allow(dead_code)] // for a product's sheet; the sample has none
pub fn fade_in(id: &'static str, el: impl IntoElement) -> impl IntoElement {
    div().absolute().inset_0().child(el).with_animation(id, Animation::new(MENU_IN).with_easing(ease_out_quint()), |d, t| d.opacity(t))
}

/// The shadow under a floating card: a wide soft drop in the ink's own
/// hue and a hairline of contact, so the card lifts off the page rather
/// than sitting in a gray halo. Nothing casts a shadow at rest.
pub fn float_shadow(theme: &gpui_component::Theme) -> Vec<BoxShadow> {
    let dark = theme.mode.is_dark();
    let ink = if dark { black() } else { theme.foreground };
    vec![
        BoxShadow { color: ink.opacity(if dark { 0.45 } else { 0.08 }), offset: point(px(0.), px(12.)), blur_radius: px(32.), spread_radius: px(-8.), inset: false },
        BoxShadow { color: ink.opacity(if dark { 0.3 } else { 0.05 }), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false },
    ]
}

/// A click the window takes for itself. The toolkit's text selection
/// begins a drag at every left press and ends it at the release; a
/// handler that only stops the release leaves every later move extending
/// a selection nobody is making.
pub fn swallow_click(window: &mut Window, cx: &mut App) {
    gpui_base::TextSelection::end(window, cx);
    cx.stop_propagation();
}

/// A segmented control's plate: the choice it is on, where it was seen when
/// it set off for that (its left and its width), and how far it has come.
struct Plate {
    on: &'static str,
    from: Option<(Pixels, Pixels)>,
    run: Glide,
}

impl Plate {
    /// Where it is now, on its way to a segment that stands there.
    fn seen(&self, to: Bounds<Pixels>) -> (Pixels, Pixels) {
        let (x, w) = self.from.filter(|_| !self.run.done()).unwrap_or((to.origin.x, to.size.width));
        let t = self.run.now();
        (x + (to.origin.x - x) * t, w + (to.size.width - w) * t)
    }
}

/// What moves in a view: what it has drawn that comes and goes, and its
/// choices' plates. A view keeps one and draws its switches, choices and
/// small things through it, so a change is played once and the first sight
/// plays nothing.
#[derive(Default)]
pub struct Motion {
    /// How far there each thing is that comes and goes.
    amounts: RefCell<HashMap<String, Glide>>,
    plates: RefCell<HashMap<&'static str, Plate>>,
    /// Where each segment sat at the last draw, relative to its track.
    segments: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

impl Motion {
    /// How far in something that comes and goes stands while it moves,
    /// eased, from 0, away, to 1, there; nothing at rest. Asked at every
    /// draw whether it is there or not, so a change is seen as one; one
    /// turned round part way goes back from where it is. What was never
    /// drawn before is not played, and one going is drawn once more, as
    /// nothing, when its time is up. Drawn on the thing itself or on a box
    /// with no id, with `next_frame` in it while it moves, never with
    /// `with_animation` around what has an id (`docs/design.md`, A motion
    /// keeps no id).
    pub fn amount<V: 'static>(&self, id: &str, on: bool, cx: &mut Context<V>) -> Option<f32> {
        let to = if on { 1. } else { 0. };
        let mut all = self.amounts.borrow_mut();
        let amount = all.entry(id.to_string()).or_insert(Glide::rest(to, FOLD_ANIM));
        if amount.to() != to {
            amount.head(to);
            if !on {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FOLD_ANIM + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        (!amount.done()).then(|| amount.now())
    }

    /// A switch, for what is on or off: the track fills with the accent
    /// and the knob slides to its end, both over a moment. A press
    /// anywhere on it turns it.
    #[allow(clippy::type_complexity)]
    pub fn switch<V: 'static>(&self, id: &'static str, on: bool, turn: Rc<dyn Fn(&mut V, bool, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        self.switch_live(id, on, true, turn, cx)
    }

    /// A switch that can be dead: pale and deaf in its place while what
    /// it turns on cannot work, the way `drop_control` dims.
    #[allow(clippy::type_complexity)]
    pub fn switch_live<V: 'static>(&self, id: &'static str, on: bool, live: bool, turn: Rc<dyn Fn(&mut V, bool, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        const W: f32 = 36.;
        const H: f32 = 20.;
        const KNOB: f32 = 16.;
        const INSET: f32 = 2.;
        let travel = W - KNOB - INSET * 2.;
        let theme = cx.theme().clone();
        let moving = self.amount(&format!("switch-{id}"), on, cx);
        let there = moving.unwrap_or(if on { 1. } else { 0. });
        let fill = div().absolute().inset_0().rounded_full().bg(theme.primary).opacity(there);
        let knob = div().absolute().top(px(INSET)).left(px(INSET + travel * there)).size(px(KNOB)).rounded_full().bg(white()).shadow_sm();
        div()
            .id(SharedString::from(format!("switch-{id}")))
            .relative()
            .flex_shrink_0()
            .w(px(W))
            .h(px(H))
            .rounded_full()
            .bg(theme.switch)
            .opacity(if live { 1. } else { 0.45 })
            .when(live, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| turn(this, !on, window, cx))))
            .child(fill)
            .child(knob)
            .when(moving.is_some(), |d| d.child(next_frame()))
            .into_any_element()
    }

    /// A choice among a few: a muted track, the chosen one on a raised
    /// plate. The plate is one element under the row, placed from where
    /// each segment sat at the last draw, and slides from where it is
    /// seen to the new choice over a moment, turned round part way too. On the first draw, before any segment is measured, the
    /// chosen one paints its own plate, so nothing flashes. `fill` shares
    /// the width it is given among the choices.
    #[allow(clippy::type_complexity)]
    pub fn segmented<V: 'static>(&self, control: &'static str, options: Vec<(&'static str, &'static str, SharedString)>, current: &'static str, fill: bool, on: Rc<dyn Fn(&mut V, &'static str, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        self.segments_of(control, options, current, fill, px(11.), on, cx)
    }

    /// The same with `side` left and right of each word: many of them in a
    /// narrow page stand closer, so the longest language has room for all.
    #[allow(clippy::too_many_arguments)]
    pub fn segments_of<V: 'static>(&self, control: &'static str, options: Vec<(&'static str, &'static str, SharedString)>, current: &'static str, fill: bool, seg_px: Pixels, on: Rc<dyn Fn(&mut V, &'static str, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        self.segments_inked(control, options, current, fill, seg_px, &|_| None, on, cx)
    }

    /// The same with marks that have a color of their own, by the choice's
    /// key (`ink`): quiet at rest, in their color under the pointer and
    /// while chosen.
    #[allow(clippy::too_many_arguments)]
    pub fn segments_inked<V: 'static>(&self, control: &'static str, options: Vec<(&'static str, &'static str, SharedString)>, current: &'static str, fill: bool, seg_px: Pixels, ink: &dyn Fn(&str) -> Option<Hsla>, on: Rc<dyn Fn(&mut V, &'static str, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        let (pad, seg_h, seg_text, round) = (px(3.), px(22.), px(12.5), px(6.));
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let track_bg = if dark { theme.tab_bar_segmented } else { theme.muted };
        let plate_bg = if dark { theme.secondary_active } else { theme.popover };
        let (seen, moving) = {
            let segments = self.segments.borrow();
            let place = |key: &str| segments.get(&format!("{control}-{key}")).copied();
            let mut plates = self.plates.borrow_mut();
            let plate = plates.entry(control).or_insert(Plate { on: current, from: None, run: Glide::rest(1., SLIDE) });
            if plate.on != current {
                let from = place(plate.on).map(|b| plate.seen(b));
                *plate = Plate { on: current, from, run: Glide::going(0., 1., SLIDE).soft() };
            }
            (place(current).map(|b| (plate.seen(b), b)), !plate.run.done())
        };
        let plate = seen.map(|((x, w), b)| div().absolute().left(x).top(b.origin.y).w(w).h(b.size.height).rounded(round).bg(plate_bg).shadow_sm().when(moving, |d| d.child(next_frame())));
        let measured = plate.is_some();
        let ids: Vec<String> = options.iter().map(|(k, _, _)| format!("{control}-{k}")).collect();
        let segments = self.segments.clone();
        let entity = cx.entity().downgrade();
        let row = h_flex()
            .gap(px(2.))
            .when(fill, |d| d.flex_1().min_w_0())
            // Where each segment landed, relative to the track. A change
            // is noted, and the next draw places the plate from it.
            .on_children_prepainted(move |bounds, _, cx| {
                let Some(first) = bounds.first() else { return };
                let mut changed = false;
                let mut map = segments.borrow_mut();
                for (id, b) in ids.iter().zip(bounds.iter()) {
                    let rel = Bounds { origin: point(b.origin.x - first.origin.x + pad, pad), size: b.size };
                    if map.get(id) != Some(&rel) {
                        map.insert(id.clone(), rel);
                        changed = true;
                    }
                }
                drop(map);
                if changed {
                    let _ = entity.update(cx, |_, cx| cx.notify());
                }
            })
            .children(options.into_iter().map(|(key, icon, label)| {
                let active = key == current;
                let on = on.clone();
                let light = format!("seg-{control}-{key}");
                let there = chosen(&light, active);
                // The one come to moves; the one left does not.
                let turning = turned(&light, icon, active);
                let icon = if active { turning } else { icon.into() };
                let quiet = mix(theme.muted_foreground, theme.foreground, lit(&light));
                let own = ink(key).map(|own| mix(theme.muted_foreground, own, lit(&light).max(there)));
                h_flex()
                    .id(SharedString::from(format!("{control}-{key}")))
                    .h(seg_h)
                    .px(seg_px)
                    .gap(px(5.))
                    .items_center()
                    .rounded(round)
                    .cursor_pointer()
                    .text_size(seg_text)
                    .when(fill, |d| d.flex_1().justify_center())
                    .when(active && !measured, |d| d.bg(plate_bg).shadow_sm())
                    .text_color(mix(quiet, theme.foreground, there))
                    .child(hover_layer(light))
                    .on_click(cx.listener(move |this, _, window, cx| on(this, key, window, cx)))
                    .when(!icon.is_empty(), |d| d.child(Icon::default().path(icon).with_size(seg_text + px(1.5)).when_some(own, |i, own| i.text_color(own))))
                    .child(weighted(label, there, theme.foreground, quiet))
            }));
        h_flex()
            .id(SharedString::from(format!("{control}-track")))
            .relative()
            .p(pad)
            .rounded(round + px(2.))
            .bg(track_bg)
            .map(|d| if fill { d.w_full() } else { d.flex_shrink_0() })
            .children(plate)
            .child(row)
            .into_any_element()
    }
}

/// How far a motion that began at `at` and runs `len` has come, eased, and
/// whether it still runs: for a motion with a clock of its own, drawn with
/// no id (`next_frame`).
pub fn run(at: Instant, len: Duration) -> (f32, bool) {
    let r = since(at).as_secs_f32() / len.as_secs_f32();
    (eased(r.min(1.)), r < 1.)
}

/// Pixels of red, green, blue and alpha made blue first, as the toolkit takes a picture. A pixel at a time as one number, which the compiler does sixteen of at once: a byte at a time it was a fifth of what drawing a page took.
pub fn blue_first(pixels: &mut [u8]) {
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    for p in pixels {
        let v = u32::from_le_bytes(*p);
        *p = ((v & 0xFF00_FF00) | ((v & 0xFF) << 16) | ((v >> 16) & 0xFF)).to_le_bytes();
    }
}

/// Width and height from the first bytes of a PNG, JPEG, GIF or WebP.
/// A thumbnail is sized from this so the whole picture shows, never a crop.
pub fn image_dims(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| -> Option<u32> { b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])) };
    let be16 = |i: usize| -> Option<u32> { b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as u32) };
    let le16 = |i: usize| -> Option<u32> { b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u32) };
    let le24 = |i: usize| -> Option<u32> { b.get(i..i + 3).map(|s| s[0] as u32 | (s[1] as u32) << 8 | (s[2] as u32) << 16) };
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(&b"WEBP"[..]) {
        return match b.get(12..16)? {
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let (b1, b2, b3, b4) = (*b.get(21)? as u32, *b.get(22)? as u32, *b.get(23)? as u32, *b.get(24)? as u32);
                Some((1 + ((b1 | b2 << 8) & 0x3fff), 1 + ((b2 >> 6 | b3 << 2 | (b4 & 0xf) << 10) & 0x3fff)))
            }
            b"VP8X" => Some((1 + le24(24)?, 1 + le24(27)?)),
            _ => None,
        };
    }
    if b.starts_with(b"\xff\xd8") {
        // Walk the segments to the first start-of-frame.
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = b[i + 1];
            if marker == 0xff {
                i += 1;
                continue;
            }
            if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            if matches!(marker, 0xd0..=0xd9) || marker == 0x01 {
                i += 2;
                continue;
            }
            i += 2 + be16(i + 2)? as usize;
        }
    }
    None
}

/// `image_dims` over the head of a file: enough for any header, including a
/// JPEG behind a large EXIF block.
pub fn file_image_dims(path: &std::path::Path) -> Option<(u32, u32)> {
    use std::io::Read as _;
    let mut head = Vec::with_capacity(1 << 18);
    std::fs::File::open(path).ok()?.take(1 << 18).read_to_end(&mut head).ok()?;
    image_dims(&head)
}

/// The lines of a crate's sources that make a thing blink or jump, for its
/// test: each of these was written once, looked right in a picture of either
/// state, and was seen only by whoever went back and forth.
pub fn blinks(src: &str) -> Vec<String> {
    const LIGHT: &str = "a hover style is there or not from one frame to the next: `Lights::lights`, or `hover_layer` and `lit`";
    const CLOCK: &str = "a clock of its own cannot be turned round: `Glide`, or `run` for what only comes or only goes";
    // In two pieces each, so that this list is not what it finds. The
    // last ones are written here, where the clocks are, and nowhere
    // else.
    let never = [
        (concat!(".on_mouse_down", "_out("), "the press goes on to the control, whose click opens it again: `press_off` under the card", false),
        (concat!(".hover", "(|"), LIGHT, false),
        (concat!(".hover", "(move|"), LIGHT, false),
        (concat!(".group_", "hover("), LIGHT, false),
        (concat!(".repeat", "()"), "it asks for every frame the display has: `ambient::phase`", false),
        (concat!("elapsed().as_secs_f32()", "/"), CLOCK, true),
        (concat!("ease_out_quint()", "("), CLOCK, true),
    ];
    let mut found = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(src)];
    while let Some(dir) = folders.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let clocks = path.ends_with("src/widgets.rs");
            let written = std::fs::read_to_string(&path).unwrap();
            // As it is meant and not as it is broken over lines, less
            // its comments, and the line each letter came from.
            let code: Vec<(char, usize)> = written.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")).flat_map(|(n, l)| l.chars().filter(|c| !c.is_whitespace()).map(move |c| (c, n + 1))).collect();
            let text: String = code.iter().map(|c| c.0).collect();
            for (what, instead, _) in never.iter().filter(|n| !(clocks && n.2)) {
                for (at, _) in text.match_indices(*what) {
                    let line = code[text[..at].chars().count()].1;
                    found.push(format!("{}:{line}: `{what}`: {instead}", path.display()));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui's glob brings its own `test` attribute.
    use super::{key_pieces, KeyPiece};
    use super::{Flyout, Glide, Plate, Swap, FOLD_ANIM, HOVER, SLIDE};
    use gpui::{point, px, size, Bounds};
    use std::time::Instant;

    fn part_way(from: f32, to: f32) -> Glide {
        Glide { at: Instant::now().checked_sub(SLIDE / 4), ..Glide::going(from, to, SLIDE) }
    }

    /// A fade that begins has a next frame though nothing drew it moving: on
    /// its first it stands where it stood, and stayed there.
    #[test]
    fn what_begins_to_fade_has_a_next_frame() {
        let begun = || super::BEGUN.with(|b| b.borrow().iter().any(|(_, key)| key == "a-row"));
        assert_eq!(super::chosen("a-row", true), 1.);
        assert!(!begun(), "the first sight plays nothing");
        assert!(super::chosen("a-row", false) > 0.9);
        assert!(begun());
        // What comes out of nothing is not drawn at its first frame, and so
        // asks for no other by itself.
        super::BEGUN.with(|b| b.borrow_mut().clear());
        let mut out = Glide::rest(0., SLIDE);
        out.head(0.);
        assert!(super::BEGUN.with(|b| b.borrow().is_empty()));
        out.head(1.);
        assert!(super::BEGUN.with(|b| !b.borrow().is_empty()));
    }

    /// Drawn short of its end, a motion is not done for the rest of the
    /// frame, however long that takes.
    #[test]
    fn a_motion_has_its_last_frame() {
        let g = Glide { at: Instant::now().checked_sub(HOVER * 9 / 10), ..Glide::going(0., 1., HOVER) };
        super::FRAME.set(Some(Instant::now()));
        let drawn = g.now();
        std::thread::sleep(HOVER / 5);
        assert!(drawn < 1. && g.now() == drawn && !g.done());
        super::FRAME.set(None);
        assert!(g.done() && g.now() == 1.);
    }

    /// Turned round at any moment it goes on from where it is seen, and
    /// asked for the same again it does not start over.
    #[test]
    fn a_glide_turns_round_with_no_jump() {
        let mut out = part_way(0., 1.);
        let seen = out.now();
        assert!(seen > 0.5 && seen < 1.);
        out.head(0.);
        assert!((out.now() - seen).abs() < 0.05, "{seen} then {}", out.now());
        let begun = out.at;
        out.head(0.);
        assert!(out.at == begun && out.to() == 0.);
        assert!(Glide::rest(1., FOLD_ANIM).done() && Glide::rest(1., FOLD_ANIM).now() == 1.);
    }

    /// So does the plate of a choice, from between two segments.
    #[test]
    fn a_plate_turns_round_with_no_jump() {
        let [one, two] = [3., 103.].map(|x| Bounds { origin: point(px(x), px(3.)), size: size(px(100.), px(22.)) });
        let going = Plate { on: "two", from: Some((one.origin.x, one.size.width)), run: part_way(0., 1.) };
        let seen = going.seen(two);
        assert!(seen.0 > one.origin.x && seen.0 < two.origin.x);
        let back = Plate { on: "one", from: Some(seen), run: Glide::going(0., 1., SLIDE) };
        assert!((back.seen(one).0 - seen.0).abs() < px(8.));
        assert!(Plate { run: Glide::rest(1., SLIDE), ..back }.seen(one).0 == one.origin.x);
    }

    /// What is swapped is never bare between the two, and turned back part
    /// way it goes on from where it is seen.
    #[test]
    fn a_swap_is_never_bare() {
        let part = |s: &mut Swap<u8>| s.seen.iter_mut().filter(|(_, g)| !g.done()).for_each(|(_, g)| g.at = Instant::now().checked_sub(HOVER / 4));
        let mut s = Swap::default();
        s.head(1);
        assert_eq!(s.seen(), [(1, 1.)]);
        s.head(2);
        part(&mut s);
        let half = s.seen();
        assert_eq!((half[0].0, half[1].0), (1, 2));
        assert!((half[0].1 + half[1].1 - 1.).abs() < 0.02 && half[1].1 > 0.2 && half[1].1 < 0.9, "{half:?}");
        s.head(1);
        let back = s.seen();
        assert!(back[1].0 == 1 && (back[1].1 - half[0].1).abs() < 0.05 && (back[0].1 - half[1].1).abs() < 0.05, "{half:?} then {back:?}");
    }

    /// The card beside a list stays whole from row to row and slides from
    /// where it is seen; it opens at its row's place and not from the last's.
    #[test]
    fn a_flyout_is_one_card() {
        let mut f = Flyout::away();
        f.head(Some((0, 10., 100.)));
        assert_eq!((f.seen().1, f.seen().2), (10., 100.));
        f.out = Glide::rest(1., HOVER);
        f.head(Some((1, 50., 200.)));
        for g in [&mut f.top, &mut f.high] {
            g.at = Instant::now().checked_sub(SLIDE / 4);
        }
        let (out, top, high) = f.seen();
        assert!(out == 1. && top > 10. && top < 50. && high > 100. && high < 200., "{out} {top} {high}");
        f.head(Some((0, 10., 100.)));
        assert!((f.seen().1 - top).abs() < 2., "{top} then {}", f.seen().1);
        f.head(None);
        f.out = Glide::rest(0., HOVER);
        f.head(Some((1, 50., 200.)));
        assert_eq!((f.seen().1, f.seen().2), (50., 200.));
    }

    /// Nothing here is written in a way that blinks (`super::blinks`).
    #[test]
    fn nothing_blinks_by_the_way_it_is_written() {
        let found = super::blinks(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        assert!(found.is_empty(), "\n{}", found.join("\n"));
    }

    fn shown(text: &str) -> Vec<String> {
        key_pieces(text)
            .into_iter()
            .map(|p| match p {
                KeyPiece::Words(w) => w,
                KeyPiece::Keys(k) => format!("[{}]", k.join(" ")),
            })
            .collect()
    }

    #[test]
    fn pixels_are_made_blue_first() {
        let mut p: Vec<u8> = (0..70).collect();
        super::blue_first(&mut p);
        assert_eq!(&p[..8], [2, 1, 0, 3, 6, 5, 4, 7]);
        assert_eq!(&p[64..], [66, 65, 64, 67, 68, 69]);
    }

    #[test]
    fn a_shortcut_is_its_keys_and_its_brackets_go() {
        assert_eq!(shown("Search (⌘K)"), ["Search ", "[⌘ K]"]);
        assert_eq!(shown("⇧Tab"), ["[⇧ Tab]"]);
        assert_eq!(shown("插入列（⌥←）"), ["插入列", "[⌥ ←]"]);
        assert_eq!(shown("Delete Row (⌘⌫)"), ["Delete Row ", "[⌘ ⌫]"]);
        assert_eq!(shown("Send ⌘↩"), ["Send ", "[⌘ ↩]"]);
        assert_eq!(shown("No keys here"), ["No keys here"]);
    }
}

/// The layer over the whole window under a sheet's, a menu's or a list's
/// card: a press anywhere off the card, either button, puts it away and
/// goes no further, so nothing under it is pressed. It takes no hover:
/// what stands beside the card answers the pointer as ever, and only the
/// card, which occludes, hides what is under it from the pointer. A layer
/// that occluded the window left everything beside a card dead to it.
pub fn press_off<E: InteractiveElement>(el: E, off: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> E {
    // A finger has no hover to leave, and one held beside the card is a press off it.
    let el = if crate::touch::ON { el.occlude() } else { el };
    let off = Rc::new(off);
    let right = off.clone();
    el.on_mouse_down(MouseButton::Left, move |e, window, cx| {
        swallow_click(window, cx);
        off(e, window, cx)
    })
    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
        swallow_click(window, cx);
        right(e, window, cx)
    })
}

/// The same with a part of the window left out of it (`but`), which answers the pointer as if no card were there: the sheet, while a field of the card waits for a cell of it.
pub fn press_round(id: &'static str, room: Size<Pixels>, but: Option<Bounds<Pixels>>, off: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Div {
    let off = Rc::new(off);
    let parts = match but {
        None => vec![(px(0.), px(0.), room.width, room.height)],
        Some(b) => vec![(px(0.), px(0.), room.width, b.top()), (px(0.), b.top(), b.left(), b.size.height), (b.right(), b.top(), room.width - b.right(), b.size.height), (px(0.), b.bottom(), room.width, room.height - b.bottom())],
    };
    div().relative().w(room.width).h(room.height).children(parts.into_iter().enumerate().filter(|(_, p)| p.2 > px(0.) && p.3 > px(0.)).map(|(n, (x, y, w, h))| {
        let off = off.clone();
        press_off(div().id((id, n)).absolute().left(x).top(y).w(w).h(h), move |e, window, cx| off(e, window, cx))
    }))
}

/// Where each control that drops a menu was last drawn, by its id, so its
/// menu drops from under it (`Menus::show_under`), not from where the
/// pointer pressed.
pub type Anchors = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

/// What is told where a card has nothing left to hang from (`Anchored::hangs`): the view it is of, to put it away.
pub fn told<V: 'static>(cx: &Context<V>, does: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let this = cx.weak_entity();
    move |window, cx| drop(this.update(cx, |this, cx| does(this, window, cx)))
}

/// Laid in a control, keeps its bounds in `anchors` under `id` as it is drawn.
pub fn anchor(anchors: &Anchors, id: &'static str) -> AnyElement {
    let anchors = anchors.clone();
    let kept = canvas(move |b, _, _| { anchors.borrow_mut().insert(id, b); }, |_, _, _, _| ()).absolute().top_0().left_0().size_full();
    // What drops from it goes where it goes (`gpui::Hung`).
    div().absolute().top_0().left_0().size_full().child(kept).child(gpui::mark(id)).into_any_element()
}

/// Where a drawing is in its answer to the pointer: how far it is drawn to
/// one side and how high, each from -1 to 1 with rest at 0. Both follow the
/// pointer on a spring, a little past and back, and go to rest once it has
/// left. The drawing moves its parts by the two, each by its own measure.
#[derive(Default)]
pub struct Fig {
    at: (f32, f32),
    speed: (f32, f32),
    to: (f32, f32),
    stepped: Option<Instant>,
    /// Where the drawing was last laid out, for the pointer's place on it.
    pub bounds: Bounds<Pixels>,
}

impl Fig {
    /// The pointer's place on the drawing, or none when it has left.
    pub fn ask(&mut self, at: Option<Point<Pixels>>) {
        let b = self.bounds;
        self.to = match at {
            Some(at) if b.size.width > px(0.) && b.size.height > px(0.) => (((at.x - b.left()) / b.size.width * 2. - 1.).clamp(-1., 1.), ((at.y - b.top()) / b.size.height * 2. - 1.).clamp(-1., 1.)),
            _ => (0., 0.),
        };
    }

    /// A frame's worth of the spring: how far across and how high it
    /// stands, and whether it is still moving, when the next frame is asked
    /// for. At rest none is.
    pub fn step(&mut self) -> (f32, f32, bool) {
        const STIFF: f32 = 90.;
        const DAMP: f32 = 13.;
        let now = Instant::now();
        let dt = self.stepped.map(|at| now.duration_since(at).as_secs_f32()).unwrap_or(0.).min(1. / 30.) / 2.;
        self.stepped = Some(now);
        let pull = |at: &mut f32, speed: &mut f32, to: f32| {
            for _ in 0..2 {
                *speed += (STIFF * (to - *at) - DAMP * *speed) * dt;
                *at += *speed * dt;
            }
            (*at - to).abs() < 0.002 && speed.abs() < 0.01
        };
        let across = pull(&mut self.at.0, &mut self.speed.0, self.to.0);
        let high = pull(&mut self.at.1, &mut self.speed.1, self.to.1);
        let still = across && high;
        if still {
            (self.at, self.speed, self.stepped) = (self.to, (0., 0.), None);
        }
        (self.at.0, self.at.1, !still)
    }
}

/// A control that does not apply here, dimmed in its place and dead to the
/// pointer: a layer over it occludes, since an element's own `occlude`
/// hides only what was drawn before it, never its children.
#[allow(dead_code)] // for a product's control that does not always apply; the sample has none
pub fn dimmed(el: impl IntoElement, off: bool) -> AnyElement {
    if !off {
        return el.into_any_element();
    }
    div().relative().opacity(0.45).child(el).child(div().absolute().inset_0().occlude()).into_any_element()
}

/// A button of a find's card with the gap after it, as far as its second row
/// stands in under the button that brings it out.
pub const FIND_STEP: f32 = FIND_BUTTON + 2.;
const FIND_BUTTON: f32 = crate::touch::by(24., 34.);

/// A field of a find's card.
pub fn find_input(input: &Entity<gpui_component::input::InputState>) -> gpui_component::input::Input {
    use gpui_component::Sizable as _;
    let field = gpui_component::input::Input::new(input).focus_bordered(false);
    if crate::touch::ON { field.h(px(FIND_BUTTON)).text_size(px(16.)) } else { field.small() }
}

/// A small button of a card that stands over a document: its find's. The
/// keyboard stays in the card's field.
pub fn card_button(id: &'static str, icon: &'static str, words: impl Into<SharedString>, on: bool, live: bool, theme: &gpui_component::Theme) -> Stateful<Div> {
    use gpui_component::tooltip::ManagedTooltipExt as _;
    let (wash, words) = (theme.foreground.opacity(0.07), words.into());
    div()
        .id(id)
        .flex_shrink_0()
        .size(px(FIND_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::touch::by(6., 8.)))
        .text_color(mix(theme.muted_foreground, theme.link, chosen(id, on)))
        .lights_or(id, on, if live { wash } else { transparent_black() }, theme.primary.opacity(0.14))
        .when(!live, |d| d.opacity(0.4))
        .cursor_pointer()
        .children(live.then(|| crate::touch::light(crate::touch::by(6., 8.))).flatten())
        .child(Icon::default().path(icon).with_size(px(crate::touch::by(14., 17.))))
        .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// How wide a find card's field is in a page `w` wide, and whether what it
/// matches by (`options` of them) stands in a row under it. `others` is how many
/// more buttons are beside the field. In a narrow page the words looked for keep
/// their room and the options go down.
pub fn find_field(w: f32, others: usize, options: usize) -> (f32, bool) {
    let room = |buttons: usize| w - 32. - 14. - buttons as f32 * FIND_STEP;
    if room(others + options) >= 120. || options == 0 { (room(others + options).clamp(90., 200.), false) } else { (room(others).clamp(90., 200.), true) }
}

/// That row.
pub fn find_options(apart: bool, indent: f32, options: Vec<AnyElement>) -> Option<Div> {
    apart.then(|| gpui_component::h_flex().gap(px(2.)).pl(px(indent)).children(options))
}

/// The card itself, at the top right of what it is over.
pub fn find_card(id: &'static str, top: f32, theme: &gpui_component::Theme) -> Stateful<Div> {
    gpui_component::v_flex()
        .id(id)
        .absolute()
        .top(px(top))
        .right(px(16.))
        .p(px(6.))
        .gap(px(4.))
        .rounded(px(10.))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow(float_shadow(theme))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}
