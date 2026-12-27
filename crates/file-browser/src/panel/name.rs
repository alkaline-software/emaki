//! A name written over where it stands: a row's, or a new folder's. Its letters
//! are on the plain name's, whose face, size and line are taken from what holds
//! both, and its ground and its line go round them. In a row it is one line; under
//! an icon it breaks as the plain name does and grows by a line where it needs
//! one, over what is under it.

use std::ops::Range;

use gpui_component::input::{Enter, Textarea, TextareaState};

use super::*;

/// From the edge of what a name is written in to its first letter, the edge's
/// own line in it: it reaches so far past the words on both sides, and they
/// stand where they stood.
pub(super) const NAME_IN: f32 = 5.;
/// How tall it is in a row.
const NAME_H: f32 = 20.;
/// Over and under the lines of one under an icon, its edge in it.
const LINES_IN: f32 = 2.;
/// What the toolkit keeps for the caret at each side of centered lines
/// (`Textarea::in_place`). More or less of it, and a word breaks a letter later
/// or sooner than it does as it is read.
const CARET: f32 = 1.;
/// More lines than a name can have: a system's longest is 255 letters.
const LINES_MOST: usize = 60;

/// What is told of a name being written: which field it was, and whether it
/// ended with Return or was left for something else.
type Heard = fn(&mut Browser, EntityId, bool, &mut Window, &mut Context<Browser>);

#[derive(Clone, PartialEq)]
pub(super) enum Name {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl Name {
    /// The keyboard in a name, so much of it chosen; in lines under an icon.
    pub fn begin(name: &str, chosen: Range<usize>, lines: bool, heard: Heard, window: &mut Window, cx: &mut Context<Browser>) -> Self {
        macro_rules! begun {
            ($field:expr) => {{
                let field = $field;
                cx.subscribe_in(&field, window, move |this, field, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => heard(this, field.entity_id(), true, window, cx),
                    InputEvent::Blur => heard(this, field.entity_id(), false, window, cx),
                    _ => cx.notify(),
                })
                .detach();
                field.update(cx, |s, cx| {
                    s.set_value(name.to_string(), window, cx);
                    s.focus(window, cx);
                    s.set_selected_range(chosen, cx);
                    // One longer than its room still shows from its first letter.
                    s.set_scroll_offset(Point::default(), cx);
                });
                field
            }};
        }
        if lines {
            Name::Lines(begun!(cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, LINES_MOST).submit_on_enter(true))))
        } else {
            Name::Line(begun!(cx.new(|cx| InputState::new(window, cx))))
        }
    }

    /// The same name in the other of the two, the view having changed under it.
    pub fn turned(&self, lines: bool, heard: Heard, window: &mut Window, cx: &mut Context<Browser>) -> Option<Self> {
        if lines == matches!(self, Name::Lines(_)) {
            return None;
        }
        let chosen = match self {
            Name::Line(f) => f.read(cx).selected_range(),
            Name::Lines(f) => f.read(cx).selected_range(),
        };
        Some(Self::begin(&self.typed(cx), chosen, lines, heard, window, cx))
    }

    /// What is written, in one line whatever came into it.
    pub fn typed(&self, cx: &App) -> String {
        match self {
            Name::Line(f) => f.read(cx).value().to_string(),
            Name::Lines(f) => one_line(&f.read(cx).value()),
        }
    }

    pub fn is(&self, id: EntityId) -> bool {
        match self {
            Name::Line(f) => f.entity_id() == id,
            Name::Lines(f) => f.entity_id() == id,
        }
    }

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        match self {
            Name::Line(f) => f.read(cx).focus_handle(cx).is_focused(window),
            Name::Lines(f) => f.read(cx).focus_handle(cx).is_focused(window),
        }
    }

    /// In a row, in the room its words have.
    pub fn in_row(&self, theme: &gpui_component::Theme) -> AnyElement {
        // What is chosen is lit no taller than this, inside the line round it.
        plate(theme).flex_1().min_w_0().h(px(NAME_H)).mx(px(-NAME_IN)).px(px(NAME_IN - 1.)).flex().items_center().line_height(px(NAME_H - 4.)).child(self.field(false)).into_any_element()
    }

    /// Under an icon, where names stand in `w` points in the middle, each line so
    /// tall: its first line on the name's first. How tall it all is, is said to
    /// `tall`.
    pub fn in_tile(&self, w: f32, line: f32, tall: impl Fn(Bounds<Pixels>, &mut Window) + 'static, theme: &gpui_component::Theme) -> AnyElement {
        plate(theme)
            .relative()
            .flex_shrink_0()
            .w(px(w + 2. * NAME_IN))
            .mt(px(-LINES_IN))
            .px(px(NAME_IN - 1. - CARET))
            .py(px(LINES_IN - 1.))
            .line_height(px(line))
            // It stands over the names under it, and takes what is done on it.
            .occlude()
            .child(self.field(true))
            .child(canvas(move |bounds, window, _| tall(bounds, window), |_, _, _, _| {}).absolute().inset_0())
            .into_any_element()
    }

    fn field(&self, center: bool) -> AnyElement {
        match self {
            Name::Line(f) => Input::new(f).in_place().when(center, |i| i.text_center()).into_any_element(),
            Name::Lines(f) => {
                let to = f.clone();
                div()
                    .w_full()
                    // A name is one line, however many it is set in.
                    .capture_action(|a: &Enter, window, cx| {
                        if a.shift {
                            cx.stop_propagation();
                            window.dispatch_action(Box::new(Enter { shift: false, ..a.clone() }), cx);
                        }
                    })
                    .child(Textarea::new(f).in_place().when(center, |t| t.text_center()).on_paste(move |item, window, cx| {
                        let Some(words) = item.text().filter(|t| t.contains(['\n', '\r'])) else { return false };
                        to.update(cx, |s, cx| s.replace(one_line(&words), window, cx));
                        true
                    }))
                    .into_any_element()
            }
        }
    }
}

/// The ground a name is written on. A press on it is its own, and Return ends
/// with it.
fn plate(theme: &gpui_component::Theme) -> Div {
    div()
        .rounded(px(4.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.primary)
        .text_color(theme.foreground)
        .cursor_text()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_action(|_: &Enter, _, _| {})
}

/// Words with each break of a line as one space, as a field of one line takes
/// them.
fn one_line(words: &str) -> String {
    words.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::one_line;

    #[test]
    fn no_break_of_a_line_is_in_a_name() {
        assert_eq!(one_line("a\r\nb\nc\rd"), "a b c d");
        assert_eq!(one_line("年度报告 2026.md"), "年度报告 2026.md");
    }
}
