//! A card of fields: what Word, Excel and PowerPoint ask for a line at a
//! time, a link's address, a size, a source. One card, a field a line,
//! Return says yes, and Escape or a press beside it no.

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};

use serde_json::{json, Value};

use crate::i18n::t;
use crate::widgets::{choice_pill, float_shadow, press_round, run, swallow_click, Press, MENU_IN};

const CONTEXT: &str = "AskCard";

actions!(asking, [Leave, NextField, LastField]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Leave, Some(CONTEXT)), KeyBinding::new("tab", NextField, Some(CONTEXT)), KeyBinding::new("shift-tab", LastField, Some(CONTEXT))]);
}

/// How a card is dressed.
#[derive(Clone, Copy)]
pub struct Dress {
    /// What every field is measured in, said after it.
    pub unit: &'static str,
    /// How wide it is.
    pub wide: f32,
    /// The word on its button.
    pub done: &'static str,
    /// Whether what it is about can be taken away from here.
    pub gone: bool,
}

impl Dress {
    pub fn plain(many: bool) -> Self {
        Dress { unit: "", wide: if many { 260. } else { 320. }, done: t("Done"), gone: false }
    }
}

pub struct Card<W> {
    pub what: W,
    pub(crate) fields: Vec<(SharedString, Entity<InputState>)>,
    at: Point<Pixels>,
    /// What it stands by, wherever that goes: a card with words in it stays.
    hung: Hung,
    spot: Bounds<Pixels>,
    /// Whether it stands over that place: its tool is at the window's foot.
    up: bool,
    dress: Dress,
    born: Instant,
}

/// A view that asks.
pub trait Asks: Sized + 'static {
    type What: Clone + 'static;
    fn card(&self) -> &Option<Card<Self::What>>;
    fn card_mut(&mut self) -> &mut Option<Card<Self::What>>;
    /// The keyboard goes to the file again.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn answered(&mut self, what: Self::What, typed: Vec<String>, cx: &mut Context<Self>);
    /// A part of the window that is not behind the card: a sheet, while a field waits for a cell of it.
    fn bare(&self, _: &Window) -> Option<Bounds<Pixels>> {
        None
    }
    /// How strongly the card is drawn, where what is under it is to be seen.
    fn strength(&self) -> f32 {
        1.
    }
    /// What the card is about is taken away.
    fn gone(&mut self, _: Self::What, _: &mut Context<Self>) {}
}

impl<W> Card<W> {
    /// What comes next is asked for in its one field, a comment's, of `who`.
    pub fn suggests(&self, who: Option<std::rc::Rc<dyn gpui_component::input::CompletionProvider>>, cx: &mut App) {
        if let [(_, field)] = &self.fields[..] {
            field.update(cx, |s, _| s.set_suggester(who));
        }
    }
}

/// A length or a number as it is typed, with a comma or a point.
pub fn number(typed: &str) -> Option<f64> {
    typed.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A chart's name as a field has it: in quotes where it holds what parts two
/// of them.
pub fn quoted(name: &str) -> String {
    if name.contains([',', '，', ';', '\t', '"']) || name.trim() != name { format!("\"{}\"", name.replace('"', "\"\"")) } else { name.into() }
}

/// The names in a field, read as `quoted` writes them.
pub fn named(typed: &str) -> Vec<String> {
    let (mut out, mut now, mut held, mut kept) = (Vec::new(), String::new(), false, false);
    let mut all = typed.chars().peekable();
    let end = |now: &mut String, kept: &mut bool| {
        let name = std::mem::take(now);
        if std::mem::take(kept) { name } else { name.trim().to_string() }
    };
    while let Some(c) = all.next() {
        match c {
            '"' if held && all.peek() == Some(&'"') => {
                all.next();
                now.push('"');
            }
            '"' if held => held = false,
            '"' if now.trim().is_empty() && !kept => {
                now.clear();
                (held, kept) = (true, true);
            }
            ',' | '，' | ';' | '\t' if !held => out.push(end(&mut now, &mut kept)),
            c if kept && !held && c.is_whitespace() => {}
            c => now.push(c),
        }
    }
    out.push(end(&mut now, &mut kept));
    out
}

/// `name: 1, 2, 3` read as a row of a chart: its name and its numbers, an
/// empty place none.
pub fn series(typed: &str) -> Option<Value> {
    let (name, values) = typed.rsplit_once([':', '：']).unwrap_or(("", typed));
    if typed.trim().is_empty() {
        return None;
    }
    let values: Vec<Value> = values.split([',', '，', ';', '\t']).map(|v| number(v).map_or(Value::Null, |n| json!(n))).collect();
    Some(json!({"name": name.trim(), "values": values}))
}

/// The card asked for, under a tool of the row or by the caret: each field
/// by its name, with what it holds to begin with.
pub fn open<V: Asks>(v: &mut V, what: V::What, fields: Vec<(SharedString, String)>, dress: Dress, spot: Bounds<Pixels>, window: &mut Window, cx: &mut Context<V>) {
    let many = fields.len() > 1;
    let fields: Vec<_> = fields
        .into_iter()
        .map(|(words, value)| {
            let field = cx.new(|cx| {
                let s = InputState::new(window, cx);
                if many { s } else { s.placeholder(words.clone()) }
            });
            field.update(cx, |s, cx| s.set_value(value, window, cx));
            cx.subscribe_in(&field, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    answer(this, window, cx);
                }
            })
            .detach();
            (words, field)
        })
        .collect();
    if let Some((_, first)) = fields.first() {
        first.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }
    let tall = if many { 34. * fields.len() as f32 + 60. } else { 44. };
    let up = crate::widgets::goes_up(spot, tall);
    let at = if up { spot.origin - point(px(0.), px(6.)) } else { spot.bottom_left() + point(px(0.), px(6.)) };
    *v.card_mut() = Some(Card { what, fields, at, hung: Hung::default(), spot, up, dress, born: Instant::now() });
    cx.notify();
}

/// The card put away. Whether there was one.
pub fn close<V: Asks>(v: &mut V, window: &mut Window, cx: &mut Context<V>) -> bool {
    let was = v.card_mut().take().is_some();
    if was {
        v.back(window, cx);
        cx.notify();
    }
    was
}

fn answer<V: Asks>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let Some(card) = v.card_mut().take() else { return };
    v.back(window, cx);
    let typed = card.fields.iter().map(|(_, f)| f.read(cx).value().trim().to_string()).collect();
    v.answered(card.what, typed, cx);
    cx.notify();
}

fn next_field<V: Asks>(v: &mut V, on: bool, window: &mut Window, cx: &mut Context<V>) {
    let Some(card) = v.card() else { return };
    let n = card.fields.len();
    let here = card.fields.iter().position(|(_, f)| f.read(cx).focus_handle(cx).is_focused(window)).unwrap_or(0);
    let to = card.fields[if on { (here + 1) % n } else { (here + n - 1) % n }].1.clone();
    to.update(cx, |s, cx| {
        s.focus(window, cx);
        s.select_all(window, cx);
    });
}

pub fn render<V: Asks>(v: &V, window: &mut Window, cx: &mut Context<V>) -> Option<AnyElement> {
    let ask = v.card().as_ref()?;
    let theme = cx.theme().clone();
    let (amount, moving) = run(ask.born, MENU_IN);
    if moving {
        window.request_animation_frame();
    }
    let many = ask.fields.len() > 1;
    let dress = ask.dress;
    // The names have the room the longest needs, up to some half of the card, and past that go on in a second line: at one width for all, a third of them were cut in one language or another.
    let said = ask.fields.iter().map(|(words, _)| crate::ribbon::measure(words, 12., FontWeight::NORMAL, cx) + 2.).fold(104., f32::max).min((dress.wide * 0.46).max(104.));
    let rows = ask.fields.iter().map(|(words, field)| {
        let field = Input::new(field).small().focus_bordered(many);
        if !many {
            return field.into_any_element();
        }
        h_flex()
            .gap(px(8.))
            .child(div().w(px(said)).flex_shrink_0().text_size(px(12.)).line_height(px(15.)).text_color(theme.muted_foreground).child(words.clone()))
            .child(div().flex_1().min_w_0().child(field))
            .when(!dress.unit.is_empty(), |d| d.child(div().w(px(20.)).flex_shrink_0().text_size(px(12.)).text_color(theme.muted_foreground).child(dress.unit)))
            .into_any_element()
    });
    let feet = many.then(|| {
        h_flex()
            .pt(px(4.))
            .gap(px(8.))
            .justify_end()
            .when(dress.gone, |d| {
                d.child(choice_pill("ask-gone", "icons/trash.svg", t("Remove"), Press::Danger, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    let what = this.card().as_ref().map(|c| c.what.clone());
                    close(this, window, cx);
                    if let Some(what) = what {
                        this.gone(what, cx);
                    }
                })))
            })
            .child(div().flex_1())
            .child(choice_pill("ask-done", "icons/check.svg", dress.done, Press::Primary, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                answer(this, window, cx);
            })))
    });
    let card = v_flex()
        .id("ask-card")
        .w(px(dress.wide))
        .p(px(if many { 12. } else { 6. }))
        .gap(px(6.))
        .rounded(px(10.))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow(float_shadow(&theme))
        .opacity(amount.min(v.strength()))
        .occlude()
        .key_context(CONTEXT)
        .on_action(cx.listener(|this, _: &Leave, window, cx| {
            close(this, window, cx);
        }))
        .on_action(cx.listener(|this, _: &NextField, window, cx| next_field(this, true, window, cx)))
        .on_action(cx.listener(|this, _: &LastField, window, cx| next_field(this, false, window, cx)))
        .children(rows)
        .children(feet);
    let sheet = press_round("ask-sheet", window.viewport_size(), v.bare(window), cx.listener(|this, _, window, cx| {
        close(this, window, cx);
    }));
    let (at, hung, spot) = (ask.hung.moved(ask.at), ask.hung.clone(), ask.spot);
    Some(
        deferred(div().child(anchored().position(Point::default()).child(sheet)).child(anchored().position(at).hangs_on(&hung, spot).when(ask.up, |a| a.anchor(Anchor::BottomLeft)).snap_to_window_with_margin(px(8.)).child(card)))
            .with_priority(1)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn a_number_is_read_with_a_comma_or_a_point() {
        assert_eq!(number(" 2,5 "), Some(2.5));
        assert_eq!(number("2.5"), Some(2.5));
        assert_eq!(number("wide"), None);
        assert_eq!(number("inf"), None);
    }
}
