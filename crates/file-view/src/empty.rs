//! What stands in the panel beside a file while there is nothing in it: a
//! drawing of what the product is about and what goes there, so an empty
//! panel is never a blank card (the standards' `docs/design.md`, A sidebar
//! with nothing in it): three sheets that fan out under a sun.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::v_flex;

use crate::widgets::Fig;

/// The drawing's size.
const W: f32 = 200.;
const H: f32 = 112.;
/// A sheet's, and a line's width.
const SHEET: (f32, f32) = (60., 78.);
const LINE: f32 = 1.5;

/// The drawing and the `words` under it, in the middle of the list's room
/// and a little above it, as the eye has the middle. It is the ground the
/// list is on and takes no press. `shown` is how far in it stands, from 0
/// to 1; `ground` the card's color as it is seen; `fig` the drawing's place
/// in its answer to the pointer, and `view` is drawn again as that moves.
pub fn nothing_in(fig: &Rc<RefCell<Fig>>, words: SharedString, shown: f32, ground: Hsla, theme: &gpui_component::Theme, view: EntityId) -> Div {
    v_flex()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .gap(px(14.))
        .pb(px(40.))
        .opacity(shown)
        .child(drawing(fig, ground, theme, view))
        .child(div().max_w_full().px(px(14.)).text_center().text_size(px(14.)).line_height(relative(1.35)).text_color(theme.muted_foreground).child(words))
}

/// The sheets fan out and close as the pointer crosses, and the sun rises
/// and sinks with it, on one spring (`widgets::Fig`): a frame is asked for
/// while it moves and none at rest.
fn drawing(fig: &Rc<RefCell<Fig>>, ground: Hsla, theme: &gpui_component::Theme, view: EntityId) -> impl IntoElement {
    let (wind, lift, moving) = fig.borrow_mut().step();
    let (w, h) = SHEET;
    let sheet = |across: f32, down: f32, strength: f32| div().absolute().left(px((W - w) / 2. + across)).top(px(H - h - 6. + down)).w(px(w)).h(px(h)).rounded(px(6.)).border(px(LINE)).border_color(theme.foreground.opacity(strength)).bg(ground);
    let line = |row: f32, long: f32| div().absolute().left(px(11.)).top(px(16. + 11. * row)).w(px(long)).h(px(LINE)).rounded_full().bg(theme.foreground.opacity(0.35));
    let fan = 38. + 8. * wind;
    let sun: Hsla = rgb(if theme.mode.is_dark() { 0xFFB83E } else { 0xD99A1F }).into();
    let (laid, moved, left) = (fig.clone(), fig.clone(), fig.clone());
    div()
        .id("nothing")
        .relative()
        .flex_shrink_0()
        .w(px(W))
        .h(px(H))
        .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
            moved.borrow_mut().ask(Some(e.position));
            cx.notify(view);
        })
        .on_hover(move |over: &bool, _, cx| {
            if !*over {
                left.borrow_mut().ask(None);
                cx.notify(view);
            }
        })
        // Where it is, for the pointer's place on it.
        .child(canvas(move |bounds, _, _| laid.borrow_mut().bounds = bounds, |_, _, _, _| ()).absolute().inset_0())
        .when(moving, |d| d.child(crate::widgets::next_frame()))
        .child(div().absolute().left(px(W * 0.7 - 4. * wind)).top(px(8. - 5. * lift)).size(px(14.)).rounded_full().border(px(LINE)).border_color(sun))
        .child(sheet(-fan, 6., 0.4))
        .child(sheet(fan, 6., 0.4))
        .child(sheet(0., 0., 0.75).child(line(0., 22.)).child(line(1., 36.)).child(line(2., 30.)).child(line(3., 34.)))
}
