//! The panel's own drawing: the studio's controls and motions, as a
//! product's `widgets.rs` has them, so that the panel looks the same in
//! every product and needs nothing of one. A rule changed there is changed
//! here too.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

/// A fold, a row that comes or goes, a switch, something small that is
/// there or is not.
pub const FOLD_ANIM: Duration = Duration::from_millis(200);

/// A choice's plate sliding, a sidebar, a tab.
pub const SLIDE: Duration = Duration::from_millis(220);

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
    /// When the frame being drawn began, while one is (`clock`).
    static FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether the person asked for less motion.
    static STILL: Cell<bool> = const { Cell::new(false) };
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
        let turned = l.was.replace(on).is_some_and(|was| was != on);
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
        if on.to() != to {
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
    let icon = if off { icon.into() } else { lively(&key, icon) };
    let by = if off { 0. } else { lit(&key) };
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

/// Asks for the next frame while it is drawn, and takes no room: what a
/// motion drawn off our own clock puts in what it moves while it runs,
/// where `with_animation` would have asked for the frames. It has no id,
/// so whether it is there changes the id of nothing near it.
pub fn next_frame() -> AnyElement {
    canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| ()).absolute().size_0().into_any_element()
}

/// The icon a key's sign is drawn with: none for a character that is not
/// one. Off a Mac ⌘ and ⌥ are the words Ctrl and Alt on their caps.
fn key_sign(c: char) -> Option<&'static str> {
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
enum KeyPiece {
    Words(String),
    Keys(Vec<String>),
}

/// A line cut into its words and its shortcuts. A shortcut is a run of
/// signs with the one key after them (a letter, a digit, a mark, or one
/// of `KEY_WORDS`). Brackets that hold only shortcuts are dropped: the
/// caps set them apart already.
fn key_pieces(text: &str) -> Vec<KeyPiece> {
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
fn key_cap(key: &str) -> Div {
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

/// A hover's label, with the keys it names on caps: what every
/// `managed_tooltip` in the window builds. The toolkit's managed tooltip
/// comes in, and slides to the next element on a row; gpui's plain
/// `.tooltip` jumps in and out, and a row with both read as two kinds.
pub fn tip(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    let text: SharedString = text.into();
    gpui_component::tooltip::Tooltip::element(move |_, _| key_text(&text)).build(window, cx)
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

/// What moves in the panel: what comes and goes, and a choice's plate.
#[derive(Default)]
pub struct Motion {
    amounts: RefCell<HashMap<String, Glide>>,
    plates: RefCell<HashMap<&'static str, Plate>>,
    /// Where each segment sat at the last draw, relative to its track.
    segments: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

impl Motion {
    /// How far in something that comes and goes stands, from 0 to 1, and
    /// whether it moves. Asked at every draw whether it is there or not:
    /// turned round part way it goes back from where it is, and the first
    /// sight plays nothing.
    pub fn stands(&self, key: &str, on: bool) -> (f32, bool) {
        let to = if on { 1. } else { 0. };
        let mut all = self.amounts.borrow_mut();
        let g = all.entry(key.to_string()).or_insert(Glide::rest(to, FOLD_ANIM));
        g.head(to);
        (g.now(), !g.done())
    }

    /// A choice among a few: a muted track, the chosen one on a raised
    /// plate. The plate is one element under the row, placed from where
    /// each segment sat at the last draw, and slides from where it is
    /// seen to the new choice over a moment, turned round part way too. On the first draw, before any
    /// segment is measured, the chosen one paints its own plate, so nothing flashes. `fill` shares
    /// the width it is given among the choices.
    /// Each choice is its key, the keys that choose it, on the hover, and
    /// its word.
    #[allow(clippy::type_complexity)]
    pub fn segmented<V: 'static>(&self, control: &'static str, options: Vec<(&'static str, &'static str, SharedString)>, current: &'static str, fill: bool, on: Rc<dyn Fn(&mut V, &'static str, &mut Window, &mut Context<V>)>, cx: &mut Context<V>) -> AnyElement {
        let (pad, seg_h, seg_px, round) = (px(3.), px(22.), px(8.), px(6.));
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
            .children(options.into_iter().map(|(key, icon, name)| {
                let active = key == current;
                let on = on.clone();
                let light = format!("seg-{control}-{key}");
                let there = chosen(&light, active);
                // The one come to moves; the one left does not.
                let turning = turned(&light, icon, active);
                let icon = if active { turning } else { icon.into() };
                let quiet = mix(theme.muted_foreground, theme.foreground, lit(&light));
                h_flex()
                    .id(SharedString::from(format!("{control}-{key}")))
                    .h(seg_h)
                    .px(seg_px)
                    .items_center()
                    .rounded(round)
                    .cursor_pointer()
                    .when(fill, |d| d.flex_1().justify_center())
                    .when(active && !measured, |d| d.bg(plate_bg).shadow_sm())
                    .text_color(mix(quiet, theme.foreground, there))
                    .child(hover_layer(light))
                    .on_click(cx.listener(move |this, _, window, cx| on(this, key, window, cx)))
                    .managed_tooltip(move |window, cx| tip(name.clone(), window, cx))
                    .child(Icon::default().path(icon).with_size(px(15.)))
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

/// How tall a scroller's edge fade stands.
pub const FADE_H: f32 = 28.;
/// How far from the end of a scroll its edge's fade is whole.
const FADE_ROOM: f32 = 56.;

/// How strong an edge's fade stands with this much left to scroll past
/// it: none at the end, whole once `FADE_ROOM` is left, so it comes and
/// goes with the scroll and does not snap on at the first pixel.
fn fade_strength(room: f32) -> f32 {
    let t = (room / FADE_ROOM).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A scroller's edge fading into its ground while there is more beyond
/// it: what is cut says so. Set after the scroller
/// in the box it fills, and before its scrollbar, which stays on top. It
/// takes no press and no hover, so a row under it is still a row.
///
/// It reads the handle as it is placed, since a scroller's length is
/// known only once it is laid out: read in `render` it would be a frame
/// late, and missing from the first frame of a long file. `ground` is the
/// color the scroller stands on, whole: a ground that is a wash over
/// another is the two blended.
///
/// The box it comes in is across the scroller at that edge; a caller
/// moves an edge of it where something else stands there (the
/// editor's ruler).
pub fn edge_fade(handle: &ScrollHandle, ground: Hsla, top: bool) -> Div {
    let handle = handle.clone();
    let paint = canvas(
        move |bounds, window, _| {
            let (at, most) = (-handle.offset().y, handle.max_offset().y);
            (fade_strength(f32::from(if top { at } else { most - at })), window.round_within(bounds))
        },
        move |bounds, (strength, corners), window, _| {
            if strength <= 0. {
                return;
            }
            let (from, to) = if top { (ground.opacity(strength), ground.opacity(0.)) } else { (ground.opacity(0.), ground.opacity(strength)) };
            window.paint_quad(fill(bounds, linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.))).corner_radii(corners));
        },
    )
    .size_full();
    let edge = div().absolute().left_0().right_0().h(px(FADE_H));
    if top { edge.top_0() } else { edge.bottom_0() }.child(paint)
}

/// `edge_fade` at a side of what scrolls across (the file panel's
/// columns): the ground over what is cut there,
/// as strong as there is more to see that way.
pub fn side_fade(handle: &ScrollHandle, ground: Hsla, left: bool) -> Div {
    let handle = handle.clone();
    let paint = canvas(
        move |bounds, window, _| {
            let (at, most) = (-handle.offset().x, handle.max_offset().x);
            (fade_strength(f32::from(if left { at } else { most - at })), window.round_within(bounds))
        },
        move |bounds, (strength, corners), window, _| {
            if strength <= 0. {
                return;
            }
            let (from, to) = if left { (ground.opacity(strength), ground.opacity(0.)) } else { (ground.opacity(0.), ground.opacity(strength)) };
            window.paint_quad(fill(bounds, linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))).corner_radii(corners));
        },
    )
    .size_full();
    let edge = div().absolute().top_0().bottom_0().w(px(FADE_H));
    if left { edge.left_0() } else { edge.right_0() }.child(paint)
}

/// The room between a list row's plate and its edge, at its top and foot.
pub const ROW_BREATH: f32 = 1.5;

/// What lights a row of a list: drawn as the row's first child, under
/// its content, a little in from its top and foot (`ROW_BREATH`) so two
/// lit rows stand apart. The row keeps its whole height for the pointer.
/// Where two chosen rows join into one block, `joined` takes the room
/// and the rounding away at that side. The caller gives it its ground,
/// chosen or under the pointer.
pub fn row_plate(radius: f32, joined: (bool, bool)) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(if joined.0 { 0. } else { ROW_BREATH }))
        .bottom(px(if joined.1 { 0. } else { ROW_BREATH }))
        .rounded(px(radius))
        .when(joined.0, |d| d.rounded_t(px(0.)))
        .when(joined.1, |d| d.rounded_b(px(0.)))
}

#[cfg(test)]
mod tests {
    /// Every icon the panel names is one of the studio's.
    #[test]
    fn every_named_icon_is_carried() {
        let missing = icons::missing(concat!(env!("CARGO_MANIFEST_DIR"), "/src"), |path| icons::load(path).is_some());
        assert!(missing.is_empty(), "carried by nothing: {missing:?}");
    }

    /// What makes a thing blink or jump is not written anywhere in the
    /// window's sources: each of these was, looked right in a picture of
    /// either state, and was seen only by whoever went back and forth.
    #[test]
    fn nothing_blinks_by_the_way_it_is_written() {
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
        let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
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
                let src = std::fs::read_to_string(&path).unwrap();
                // As it is meant and not as it is broken over lines, less
                // its comments, and the line each letter came from.
                let code: Vec<(char, usize)> = src.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")).flat_map(|(n, l)| l.chars().filter(|c| !c.is_whitespace()).map(move |c| (c, n + 1))).collect();
                let text: String = code.iter().map(|c| c.0).collect();
                for (what, instead, _) in never.iter().filter(|n| !(clocks && n.2)) {
                    for (at, _) in text.match_indices(*what) {
                        let line = code[text[..at].chars().count()].1;
                        found.push(format!("{}:{line}: `{what}`: {instead}", path.display()));
                    }
                }
            }
        }
        assert!(found.is_empty(), "\n{}", found.join("\n"));
    }
}
