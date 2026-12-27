//! A name written over where it stands: a sheet's on its tab, a section's in
//! its head. The words stay where they are, at their size and in their ink, and
//! what holds them stays what it is: the caret and what is chosen come to them.
//! Return, and leaving it for something else, keep what was written; Escape
//! has the name as it was. Nothing is asked in a card for what can be seen and
//! written in.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::Sizable as _;
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState, Textarea, TextareaState};

pub(crate) mod chart;
mod over;
pub(crate) use over::{hit, Field, Row, Shown, Written};

/// What of the field is the caret's, after its last letter.
pub(crate) const CARET: f32 = 2.;
/// What a field of several lines keeps free after its longest: it is given so much more than the words had.
pub(crate) const AFTER: Pixels = px(10.);

/// A field of several lines in the place of words, `words` large in lines of `line`: their own ink, and no room, ground or edge of its own. Its face and its weight are those of what it stands in.
pub(crate) fn lines(field: &Entity<TextareaState>, words: Pixels, line: Pixels, ink: Hsla) -> Textarea {
    Textarea::new(field).with_size(gpui_component::Size::Size(words / 0.875)).appearance(false).bordered(false).flush(true).line_height(line).text_color(ink)
}

/// How it is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Over {
    /// Return.
    Done,
    /// The keyboard went somewhere else, and stays there.
    Left,
    /// Escape: the name is what it was.
    Undone,
}

pub(crate) type Done<V> = fn(&mut V, Over, &mut Window, &mut Context<V>);

pub(crate) struct Naming<K> {
    /// What has the name.
    pub of: K,
    field: Entity<InputState>,
    _sub: Subscription,
}

impl<K> Naming<K> {
    /// The keyboard in the name, all of it chosen.
    pub fn begin<V: 'static>(of: K, name: &str, done: Done<V>, window: &mut Window, cx: &mut Context<V>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(name.to_string(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&field, window, move |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => done(this, Over::Done, window, cx),
            InputEvent::Blur => done(this, Over::Left, window, cx),
            // What holds it is as wide as the name.
            _ => cx.notify(),
        });
        Self { of, field, _sub: sub }
    }

    pub fn typed(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    /// In the place of the words, in a row: it takes the room they have, and
    /// the caret's after them.
    pub fn draw<V: 'static>(&self, centered: bool, done: Done<V>, cx: &mut Context<V>) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .mr(px(-CARET))
            .when(centered, |d| d.ml(px(-CARET)))
            .cursor_text()
            .on_action(cx.listener(move |this, _: &Escape, window, cx| done(this, Over::Undone, window, cx)))
            // Return ends with it: it went on to the list under it, and a deck had a slide more.
            .on_action(|_: &Enter, _, _| {})
            // A press in it is its own, not the tab's or the head's.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Input::new(&self.field).in_place().when(centered, |i| i.text_center()))
            .into_any_element()
    }
}
