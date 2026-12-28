//! What the settings of every product are built from (the standards'
//! `docs/design.md`, The settings): one size, one order of sections with one
//! name and one icon each, one order of groups and rows on General, and the
//! group, the row and the field themselves. A product's settings are its own
//! rows put on these; what is the same setting stands in the same place in all
//! of them.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, v_flex, Icon, Sizable as _, Theme};

mod plan;
pub use plan::{amiss, Section, GENERAL};

/// The window's size as it opens, and the least it is dragged to. It is never
/// narrower than it opens: the rows are laid out for that width. Shorter, the
/// page scrolls.
pub const SIZE: Size<Pixels> = Size { width: px(860.), height: px(600.) };
pub const LEAST: Size<Pixels> = Size { width: px(860.), height: px(460.) };
/// The rail of sections, and a row of it.
pub const RAIL_W: Pixels = px(190.);
pub const RAIL_ROW: Pixels = px(30.);
/// The page's margin at either side, its foot's, and the window's top, clear for the traffic
/// lights and dragged by.
pub const PAGE_X: Pixels = px(36.);
pub const FOOT: Pixels = px(24.);
pub const TOP_H: Pixels = px(52.);
/// Between two groups.
pub const APART: Pixels = px(18.);
/// What the widest controls at a row's right take, so those on a page start
/// and end together, and how tall a control is.
pub const CONTROL_W: Pixels = px(336.);
pub const CONTROL_H: Pixels = px(28.);
pub const CARD_R: Pixels = px(12.);
/// A row's least height.
pub const ROW: Pixels = px(46.);

/// A group: its name over it, what belongs to the whole of it at the name's
/// right, and its rows on one card.
pub fn group(name: Option<SharedString>, aside: Option<AnyElement>, rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    let head = (name.is_some() || aside.is_some()).then(|| {
        h_flex()
            .min_h(px(20.))
            // In line with the rows' names and controls under it.
            .px(px(14.))
            .gap(px(12.))
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).children(name))
            .children(aside)
    });
    v_flex().gap(px(6.)).children(head).child(card(rows, theme)).into_any_element()
}

/// The ground of a group: a card a shade off the page, a hairline between its
/// rows, each cut to the card's corners.
pub fn card(rows: Vec<AnyElement>, theme: &Theme) -> Div {
    v_flex()
        .w_full()
        .rounded(CARD_R)
        .border_1()
        .border_color(theme.border)
        .bg(card_ground(theme))
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(i, row)| div().when(i > 0, |d| d.border_t_1().border_color(theme.border)).child(row)))
}

/// A card's ground: the muted shade thinned in the light appearance, the
/// sidebar's in the dark.
pub fn card_ground(theme: &Theme) -> Hsla {
    if theme.mode.is_dark() { theme.sidebar } else { theme.muted.opacity(0.4) }
}

/// The rail's ground.
pub fn rail_ground(theme: &Theme) -> Hsla {
    if theme.mode.is_dark() { theme.sidebar } else { theme.muted.opacity(0.5) }
}

/// The room of a row, for one laid out by itself.
pub fn row() -> Div {
    h_flex().w_full().min_h(ROW).px(px(14.)).py(px(8.)).gap(px(16.)).items_center()
}

/// A row: its name, under it a line only where the name does not say it all,
/// and its control at the right.
pub fn line(name: impl Into<SharedString>, detail: Option<AnyElement>, control: AnyElement, theme: &Theme) -> AnyElement {
    let detail = detail.map(|d| div().text_size(px(11.5)).line_height(px(15.)).text_color(theme.muted_foreground).child(d));
    row().child(v_flex().flex_1().min_w_0().gap(px(1.)).child(div().text_size(px(13.)).child(name.into())).children(detail)).child(div().flex_shrink_0().child(control)).into_any_element()
}

/// A row whose name has a note beside it, on the name's own line, in room the
/// row has in every state, so it is one height with the note or without it
/// (A press moves nothing).
pub fn line_noted(name: impl Into<SharedString>, note: Option<AnyElement>, control: AnyElement, theme: &Theme) -> AnyElement {
    row()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .items_baseline()
                .child(div().flex_shrink_0().text_size(px(13.)).child(name.into()))
                .children(note.map(|n| div().min_w_0().flex().text_size(px(11.5)).text_color(theme.muted_foreground).child(n))),
        )
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

/// Two short settings on one row, a hairline between them.
pub fn halves(left: AnyElement, right: AnyElement, theme: &Theme) -> AnyElement {
    h_flex().w_full().items_stretch().child(div().flex_1().min_w_0().child(left)).child(div().flex_1().min_w_0().border_l_1().border_color(theme.border).child(right)).into_any_element()
}

/// The window's top over a page: the section's name, and at its right what
/// the section offers, which goes under the name whole where a language's
/// words leave no room for both. `room` is what the system's own buttons take
/// at the right. The caller drags the window by it.
pub fn top(name: AnyElement, aside: Option<AnyElement>, room: Pixels) -> Div {
    h_flex()
        .min_h(TOP_H)
        .flex_wrap()
        .flex_shrink_0()
        .w_full()
        .pl(PAGE_X)
        .pr(PAGE_X + room)
        .items_center()
        .child(name)
        .when_some(aside, |d, aside| d.child(div().flex_1().min_w(px(20.))).child(h_flex().h(px(40.)).flex_shrink_0().child(aside)))
}

/// A field that drops a list down: a mark, the choice, and the sign of a list,
/// on a soft ground with no line of its own (No box in a box). `lit` is how far
/// the pointer's light has come, and an open list holds it lit. The caller
/// gives it its width, its id and what a press does.
pub fn pick(mark: Option<AnyElement>, words: impl Into<SharedString>, lit: f32, theme: &Theme) -> Div {
    h_flex()
        .relative()
        .h(CONTROL_H)
        .px(px(10.))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .bg(gpui_component::input::ground(theme))
        .text_size(px(12.5))
        .child(div().absolute().inset_0().rounded(px(8.)).bg(theme.foreground.opacity(0.05 * lit.clamp(0., 1.))))
        .children(mark)
        .child(div().flex_1().min_w_0().truncate().child(words.into()))
        .child(Icon::default().path("icons/chevrons-up-down.svg").with_size(px(13.)).flex_shrink_0().text_color(theme.muted_foreground))
}

/// A field that is written in, on the same ground.
pub fn field(theme: &Theme) -> Div {
    h_flex().w(CONTROL_W).h(CONTROL_H).px(px(10.)).items_center().rounded(px(8.)).bg(gpui_component::input::ground(theme))
}

/// How long a note a press leaves stands before it goes, and how long it takes
/// to come and to go (`passing`).
pub const NOTE_FOR: Duration = Duration::from_secs(6);
const NOTE_FADE: Duration = Duration::from_millis(400);

/// Where a note a press left is in its time (`passing`): not drawn yet, drawn
/// since an instant, or fading out since one. `New` again at each new saying.
#[derive(Clone, Copy, Default)]
pub enum Said {
    #[default]
    New,
    Since(Instant),
    Going(Instant),
}

/// A note a press left, fading in where it stands as it is first drawn,
/// standing `stay`, then fading out from the first frame after that; none once
/// it has gone. A frame is asked for at each end, since nothing else moves
/// then. The fade out is timed from the frame that starts it: the system wakes
/// a timer of six seconds up to a tenth of its wait late, and a fade timed from
/// the note's first drawing was cut to a frame or two.
pub fn passing<V: 'static>(id: &str, note: impl IntoElement, said: &Cell<Said>, stay: Duration, cx: &mut Context<V>) -> Option<AnyElement> {
    fn wake<V: 'static>(wait: Duration, cx: &mut Context<V>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
    let now = Instant::now();
    let out = match said.get() {
        Said::New => {
            said.set(Said::Since(now));
            wake(stay, cx);
            false
        }
        Said::Since(t) if now.duration_since(t) < stay => false,
        Said::Since(_) => {
            said.set(Said::Going(now));
            wake(NOTE_FADE, cx);
            true
        }
        Said::Going(t) if now.duration_since(t) < NOTE_FADE => true,
        Said::Going(_) => return None,
    };
    let key = ElementId::Name(format!("{id}-{}", if out { "out" } else { "in" }).into());
    // It may shrink, so words cut to the room there is end in an ellipsis.
    Some(div().min_w_0().child(note).with_animation(key, Animation::new(NOTE_FADE).with_easing(ease_out_quint()), move |d, t| d.opacity(if out { 1. - t } else { t })).into_any_element())
}
