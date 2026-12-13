//! A terminal as a place the system types in: what an input method
//! composes is drawn at the cursor, and what it settles on goes to the
//! program (`docs/channels.md`, The terminal panel).
//!
//! A key that types a character is left by the terminal's own key
//! listener and comes back here from the system, which hands it to the
//! input method first: Chinese, Japanese and Korean, a dead key's accent,
//! the emoji picker, a dictation app. Every other key, ⌥ chords among
//! them, is the terminal's before the system sees it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::*;
use unicode_width::UnicodeWidthStr as _;

use crate::workbench::{mac_meta, Workbench};

/// The terminal that has the keyboard.
#[derive(Clone, Copy)]
pub(crate) enum Into {
    /// The panel's shell, or the agent's in the CLI layout (`true`).
    Side(bool),
    /// The agent's, on the card over the composer.
    Card,
}

/// The letters an input method is still composing. Nothing of them has
/// reached the program.
pub(crate) type Composing = Rc<RefCell<String>>;

/// Whether a key types a character, which is the system's to hand over.
/// One that is a chord of the terminal's is not, whatever the keyboard
/// would type with it (⌥P is π on a Mac and Claude Code's own).
pub(crate) fn types(k: &Keystroke) -> bool {
    let m = &k.modifiers;
    !m.platform
        && !m.control
        && (cfg!(target_os = "macos") || !m.alt)
        && mac_meta(k).is_none()
        && k.key_char.as_ref().is_some_and(|c| !c.is_empty() && !c.chars().any(char::is_control))
}

/// How many cells the words take: a wide letter is two.
pub(crate) fn cells(words: &str) -> usize {
    words.width()
}

/// The words of `composing` before a place counted in UTF-16, as the
/// system counts.
fn before(composing: &str, utf16: usize) -> &str {
    let mut seen = 0;
    let end = composing.char_indices().find(|(_, c)| {
        seen += c.len_utf16();
        seen > utf16
    });
    &composing[..end.map_or(composing.len(), |(i, _)| i)]
}

pub(crate) struct TermInput {
    pub workbench: WeakEntity<Workbench>,
    pub into: Into,
    pub composing: Composing,
    /// The cell what is composed begins at, in the window: an input
    /// method's list opens under it.
    pub spot: Bounds<Pixels>,
}

impl TermInput {
    fn redraw(&self, window: &mut Window, cx: &mut App) {
        let _ = self.workbench.update(cx, |_, cx| cx.notify());
        window.invalidate_character_coordinates();
    }
}

impl InputHandler for TermInput {
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<UTF16Selection> {
        let end = self.composing.borrow().encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        let len = self.composing.borrow().encode_utf16().count();
        (len > 0).then_some(0..len)
    }

    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut App) -> Option<String> {
        let composing = self.composing.borrow();
        let (a, b) = (before(&composing, range.start), before(&composing, range.end));
        *adjusted = Some(a.encode_utf16().count()..b.encode_utf16().count().max(a.encode_utf16().count()));
        Some(composing.get(a.len()..b.len()).unwrap_or_default().to_string())
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        self.composing.borrow_mut().clear();
        if !text.is_empty() {
            let into = self.into;
            let _ = self.workbench.update(cx, |this, cx| this.term_typed(into, text, cx));
        }
        self.redraw(window, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, window: &mut Window, cx: &mut App) {
        *self.composing.borrow_mut() = text.to_string();
        let into = self.into;
        let _ = self.workbench.update(cx, |this, cx| this.term_composing(into, cx));
        window.invalidate_character_coordinates();
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.composing.borrow_mut().clear();
        self.redraw(window, cx);
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        let along = cells(before(&self.composing.borrow(), range.start));
        Some(Bounds::new(self.spot.origin + point(self.spot.size.width * along as f32, px(0.)), self.spot.size))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }

    /// A key held repeats, as in any terminal: the Mac's list of accents
    /// would take its place.
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Keystroke, Modifiers};

    use super::{before, cells, types};

    fn key(key: &str, char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke { modifiers, key: key.into(), key_char: char.map(str::to_string) }
    }

    #[test]
    fn a_key_that_types_is_the_systems_and_a_chord_is_the_terminals() {
        assert!(types(&key("n", Some("n"), Modifiers::default())));
        assert!(types(&key("n", Some("N"), Modifiers::shift())));
        assert!(types(&key("space", Some(" "), Modifiers::default())));
        assert!(!types(&key("enter", Some("\n"), Modifiers::default())));
        assert!(!types(&key("tab", Some("\t"), Modifiers::default())));
        assert!(!types(&key("left", None, Modifiers::default())));
        assert!(!types(&key("c", Some("c"), Modifiers::control())));
        assert!(!types(&key("v", Some("v"), Modifiers::command())));
        // ⌥P, Alt to the program; a German keyboard's ⌥L is its @.
        assert!(!types(&key("p", Some("π"), Modifiers::alt())));
        assert_eq!(types(&key("l", Some("@"), Modifiers::alt())), cfg!(target_os = "macos"));
    }

    #[test]
    fn composed_words_are_counted_as_the_system_counts_and_as_the_screen_does() {
        assert_eq!(cells("ni hao"), 6);
        assert_eq!(cells("你好a"), 5);
        assert_eq!(before("你好a", 2), "你好");
        assert_eq!(before("😀a", 1), "");
        assert_eq!(before("😀a", 2), "😀");
        assert_eq!(before("ni", 9), "ni");
    }
}
