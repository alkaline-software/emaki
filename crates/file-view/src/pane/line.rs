//! Go to a line of the text as it is written: a card with a field for its
//! number, `120` or `120:8` with a column. The view goes there as it is typed;
//! ↩ stays, and Esc, or the same key again, goes back to where it was.

use gpui_component::input::{Input, InputEvent, InputState};

use super::*;

/// The card, and where the caret and the view were as it came out.
pub(crate) struct LineAsk {
    input: Entity<InputState>,
    from: Option<(std::ops::Range<usize>, Point<Pixels>)>,
    _sub: Subscription,
}

impl LineAsk {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Pane>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let _sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change if this.line_ask.from.is_some() => this.line_typed(cx),
            InputEvent::PressEnter { .. } if this.line_ask.from.is_some() => this.line_shut(true, window, cx),
            _ => {}
        });
        Self { input, from: None, _sub }
    }
}

/// The line and the column asked for, from 0: the last line for one past it.
fn asked(words: &str, lines: usize) -> Option<(usize, usize)> {
    let mut parts = words.trim().splitn(2, [':', ',']);
    let line = parts.next()?.trim().parse::<usize>().ok()?;
    let column = parts.next().and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(1);
    Some((line.clamp(1, lines.max(1)) - 1, column.max(1) - 1))
}

impl Pane {
    /// Out, or away again where it is out already.
    pub(crate) fn line_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.line_ask.from.is_some() {
            return self.line_shut(false, window, cx);
        }
        let Some(state) = self.editor.as_ref().filter(|_| self.writes_here()).map(|ed| ed.state.clone()) else { return };
        // One card stands there at a time.
        if self.finder.open {
            self.text_find_close(window, cx);
        }
        let s = state.read(cx);
        self.line_ask.from = Some((s.selected_range(), s.scroll_offset()));
        self.line_ask.input.update(cx, |i, cx| {
            i.set_placeholder(t("Go to Line"), window, cx);
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    /// The card away and the keyboard back in the text, where it went to, or
    /// where it was. Whether it was out.
    pub(crate) fn line_shut(&mut self, stay: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((sel, at)) = self.line_ask.from.take() else { return };
        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| {
                if !stay {
                    s.set_selected_range(sel, cx);
                    s.set_scroll_offset(at, cx);
                }
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    pub(crate) fn line_out(&self) -> bool {
        self.line_ask.from.is_some()
    }

    fn line_typed(&mut self, cx: &mut Context<Self>) {
        let words = self.line_ask.input.read(cx).value().to_string();
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let text = s.text();
            let Some((line, column)) = asked(&words, text.len_lines(ropey::LineType::LF)) else { return };
            let from = text.line_to_byte_idx(line, ropey::LineType::LF);
            let words: String = text.line(line, ropey::LineType::LF).chars().take_while(|c| !matches!(c, '\n' | '\r')).take(column).collect();
            let (caret, at) = (from + words.len(), s.scroll_offset());
            let to = s.line_top(line).zip(s.line_height()).and_then(|((top, room), tall)| jumped(top, top + tall, at.y, room));
            s.set_selected_range(caret..caret, cx);
            s.set_scroll_offset(point(at.x, to.unwrap_or(at.y)), cx);
        });
        cx.notify();
    }

    /// The card, where the find's stands, with the line gone to of how many.
    pub(super) fn line_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.line_out() || !self.writes_here() {
            return None;
        }
        let theme = cx.theme().clone();
        let state = self.editor.as_ref()?.state.read(cx);
        let place = format!("{} / {}", state.cursor_position().line + 1, state.text().len_lines(ropey::LineType::LF));
        let field = Input::new(&self.line_ask.input).small().focus_bordered(false).suffix(div().pl(px(6.)).text_size(px(11.)).text_color(theme.muted_foreground).child(place));
        Some(
            crate::widgets::find_card("file-line", 10., &theme)
                .key_context(FIND_CONTEXT)
                .on_action(|_: &gpui_component::input::Enter, _, _| {})
                .child(h_flex().gap(px(2.)).child(div().w(px(200.)).child(field)).child(crate::widgets::card_button("file-line-close", "icons/close.svg", t("Close"), false, true, &theme).on_click(cx.listener(|this, _, window, cx| this.line_shut(false, window, cx)))))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::asked;
    use core::prelude::v1::test;

    #[test]
    fn a_line_is_asked_for_by_its_number() {
        assert_eq!(asked("12", 100), Some((11, 0)));
        assert_eq!(asked(" 12:5 ", 100), Some((11, 4)));
        assert_eq!(asked("900", 100), Some((99, 0)));
        assert_eq!(asked("0", 100), Some((0, 0)));
        assert_eq!(asked("", 100), None);
        assert_eq!(asked("x", 100), None);
    }
}
