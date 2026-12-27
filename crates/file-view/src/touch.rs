//! What a finger has in the panes on an iPhone and an iPad (`docs/touch.md`):
//! the system's edit menu and its loupe over words, the light under a press, a
//! scroller pulled past its end, and the sizes and the room of what stands over
//! a page. Off those two everything here is off, at no cost: `ON` is false, and
//! what asks it is left out as the crate is built.
//!
//! What a finger does in the words is the rendered editor's
//! (`live/editor/touch.rs`). The product says how its window stands as it draws
//! (`set_window`, `set_finger`), and what of its own the menu at a caret has
//! (`Host::choices_at_caret`).

use std::cell::{Cell, RefCell};

use gpui::*;
use gpui_component::ActiveTheme as _;

use crate::i18n::t;

mod stretch;
#[cfg(target_os = "ios")]
mod system;

pub use stretch::Stretches;

/// Whether a finger works the panes, and no pointer.
pub const ON: bool = cfg!(target_os = "ios");

/// A measure for a pointer, and the one for a finger.
pub(crate) const fn by(pointer: f32, finger: f32) -> f32 {
    if ON { finger } else { pointer }
}

// -- the window --------------------------------------------------------------

thread_local! {
    static KEPT: Cell<Edges<Pixels>> = const { Cell::new(Edges { top: px(0.), right: px(0.), bottom: px(0.), left: px(0.) }) };
    static TALL: Cell<f32> = const { Cell::new(f32::MAX) };
    static NARROW: Cell<bool> = const { Cell::new(false) };
    static RESTS: Cell<bool> = const { Cell::new(false) };
    static DOWN: Cell<bool> = const { Cell::new(false) };
    /// Where each thing a finger presses stood in the frame drawn last.
    static PRESSED: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
}

/// How tall the window is, what the system keeps of it at each edge (the status
/// bar, the home indicator, the keyboard while it is out), and whether it is as
/// narrow as a phone's. Said by the product as it begins to draw.
pub fn set_window(tall: Pixels, kept: Edges<Pixels>, narrow: bool) {
    TALL.set(f32::from(tall - kept.top - kept.bottom));
    KEPT.set(kept);
    NARROW.set(narrow);
}

/// The room what floats over the window keeps from its edges: `gap`, past what
/// the system keeps there.
pub(crate) fn margin(gap: f32) -> Edges<Pixels> {
    let k = KEPT.get();
    Edges { top: k.top + px(gap), right: k.right + px(gap), bottom: k.bottom + px(gap), left: k.left + px(gap) }
}

/// How tall what floats may be, `most` where the window has the room.
pub(crate) fn no_taller(most: f32) -> f32 {
    most.min((TALL.get() - 28.).max(120.))
}

/// Where a card this tall that drops from `at` begins, so its foot stands over
/// what the system keeps of the window: gpui holds a card inside the window, and
/// the keyboard is part of the window.
pub fn over_the_keys(at: Point<Pixels>, tall: f32) -> Point<Pixels> {
    if !ON {
        return at;
    }
    let top = KEPT.get().top + px(8.);
    point(at.x, at.y.min(top + px(TALL.get() - 16. - tall)).max(top))
}

pub(crate) fn kept() -> Edges<Pixels> {
    KEPT.get()
}

/// Whether what stands in a note takes the page's whole width, whatever its
/// line asks: in a window as narrow as a phone's, where a width is no
/// finger's to set.
pub(crate) fn full_width() -> bool {
    ON && NARROW.get()
}

// -- a press -----------------------------------------------------------------

/// Whether a finger rests on the window, and whether one is down at all, said
/// by the product as each frame is built.
pub fn set_finger(rests: bool, down: bool) {
    RESTS.set(rests);
    DOWN.set(down);
    PRESSED.with_borrow_mut(Vec::clear);
}

/// Whether a finger is down on the window, from the moment it landed.
pub fn finger_down() -> bool {
    DOWN.get()
}

/// Whether a thing a finger presses stood at `at` in the frame drawn last.
pub fn pressed_at(at: &Point<Pixels>) -> bool {
    PRESSED.with_borrow(|p| p.iter().any(|b| b.contains(at)))
}

/// The light under a finger: laid first in anything a finger presses, it fills
/// it with a wash of the ink, round at `radius`, while a finger rests there.
/// gpui draws no hover's style after a touch, and a press's only between the
/// button's going down and coming up, which a tap sends together. It asks the
/// window's own reading of what is under the finger, so nothing lights under a
/// sheet or a menu.
pub fn light(radius: f32) -> Option<AnyElement> {
    ON.then(|| {
        canvas(
            |bounds, window, _| {
                PRESSED.with_borrow_mut(|p| p.push(bounds));
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window, cx| {
                if RESTS.get() && hitbox.is_hovered(window) {
                    window.paint_quad(fill(bounds, cx.theme().foreground.opacity(0.1)).corner_radii(px(radius)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    })
}

// -- the system's edit menu and loupe ------------------------------------------

/// A choice of the system's edit menu, over what is selected or at a caret.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Cut,
    Copy,
    Paste,
    /// The word at the caret, and the whole text.
    Select,
    SelectAll,
    /// What could stand in place of the marked word at the caret, and what
    /// settles that word.
    Fix(String),
    Learn,
    Ignore,
    /// One of the product's own (`Host::choices_at_caret`).
    Own(crate::Choice),
}

impl Choice {
    /// Its words in the menu.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub(crate) fn words(&self) -> String {
        match self {
            Choice::Cut => t("Cut").into(),
            Choice::Copy => t("Copy").into(),
            Choice::Paste => t("Paste").into(),
            Choice::Select => t("Select").into(),
            Choice::SelectAll => t("Select All").into(),
            Choice::Fix(with) => crate::proof::said(with).to_string(),
            Choice::Learn => t("Learn Spelling").into(),
            Choice::Ignore => t("Ignore").into(),
            Choice::Own(choice) => choice.words.clone(),
        }
    }
}

/// The system's edit menu over `at`, in the window's points: what is chosen in
/// it comes back once, and nothing where it is put away.
pub(crate) fn edit_menu(_window: &Window, _at: Bounds<Pixels>, _choices: Vec<Choice>) -> Option<futures::channel::oneshot::Receiver<Choice>> {
    #[cfg(target_os = "ios")]
    return system::show(_window, _at, _choices);
    #[cfg(not(target_os = "ios"))]
    None
}

/// The menu goes where what it stands over went.
pub(crate) fn edit_menu_follow(_at: Bounds<Pixels>) {
    #[cfg(target_os = "ios")]
    system::follow(_at);
}

pub(crate) fn edit_menu_hide() {
    #[cfg(target_os = "ios")]
    system::hide();
}

pub(crate) fn edit_menu_shown() -> bool {
    #[cfg(target_os = "ios")]
    return system::shown();
    #[cfg(not(target_os = "ios"))]
    false
}

/// The system's loupe over a finger that moves the caret or an end of the
/// selection: where the finger is and the caret it moves; none puts it away.
pub(crate) fn loupe(_window: &Window, _at: Option<(Point<Pixels>, Bounds<Pixels>)>) {
    #[cfg(target_os = "ios")]
    system::loupe(_window, _at);
}
