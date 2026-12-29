//! The card each of these things is chosen in: over the page, under the
//! tool that dropped it, in and out over a moment, put away by Escape, by a
//! press beside it and by a second press on the tool.

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{v_flex, ActiveTheme as _};

use crate::office_ui::PutAway;
use crate::widgets::{float_shadow, next_frame, press_off, run, MENU_IN, MENU_OUT};

/// Escape is bound for the cards of the tools (`office_ui::bind_keys`), and these are the same.
const CONTEXT: &str = "OfficePicker";

/// What the window's edge is kept clear by.
const EDGE: f32 = 8.;

#[derive(Clone)]
struct Out {
    under: Bounds<Pixels>,
    hung: Hung,
    at: Instant,
    going: bool,
}

/// Whether a card is out, and where.
#[derive(Default)]
pub struct Shell {
    out: Option<Out>,
    /// What has the keyboard again once it is away.
    back: Option<FocusHandle>,
}

/// A view that is such a card.
pub trait Drops: Sized + 'static {
    fn shell(&mut self) -> &mut Shell;
    /// A key pressed while the card itself has the keyboard, and no field in it.
    fn struck(&mut self, _: &KeyDownEvent, _: &mut Window, _: &mut Context<Self>) {}
}

impl Shell {
    /// Whether it is out, and not on its way.
    pub fn is_out(&self) -> bool {
        self.out.as_ref().is_some_and(|o| !o.going)
    }

    /// What it drops from.
    pub fn under(&self) -> Option<Bounds<Pixels>> {
        self.out.as_ref().map(|o| o.hung.bounds(o.under))
    }

    /// It stands under another place from now on.
    pub fn stand_under(&mut self, under: Bounds<Pixels>) {
        if let Some(out) = self.out.as_mut().filter(|o| !o.going) {
            (out.under, out.hung) = (under, Hung::default());
        }
    }
}

/// Whether nothing of it is out, coming or going. Such a card draws nothing, and asks this before it makes what would be in it: the cards stand over every frame of a file, and the layouts of the diagrams and the icons, made for no one, were a fifth of a frame.
pub fn away<V: Drops>(v: &mut V) -> bool {
    v.shell().out.is_none()
}

/// Drops the card from under a control, or puts it away when it is out.
/// Whether it is out after.
pub fn drop_card<V: Drops>(v: &mut V, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<V>) -> bool {
    if v.shell().is_out() {
        put_away(v, window, cx);
        return false;
    }
    let back = window.focused(cx);
    let shell = v.shell();
    shell.back = back;
    shell.out = Some(Out { under, hung: Hung::default(), at: Instant::now(), going: false });
    cx.notify();
    true
}

pub fn put_away<V: Drops>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let shell = v.shell();
    let Some(out) = shell.out.as_mut().filter(|o| !o.going) else { return };
    (out.going, out.at) = (true, Instant::now());
    if let Some(back) = shell.back.take() {
        window.focus(&back, cx);
    }
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(MENU_OUT).await;
        let _ = this.update(cx, |this, cx| {
            let shell = this.shell();
            if shell.out.as_ref().is_some_and(|o| o.going && o.at.elapsed() >= MENU_OUT) {
                shell.out = None;
            }
            cx.notify();
        });
    })
    .detach();
    cx.notify();
}

/// How wide a card that would be `wide` is in this window.
pub fn width(wide: f32, window: &Window) -> f32 {
    wide.min(f32::from(window.viewport_size().width) - 2. * EDGE)
}

/// How tall one is under the control it dropped from, no less than `least`:
/// one with no room under it stands higher.
pub fn height<V: Drops>(v: &mut V, tall: f32, least: f32, window: &Window) -> f32 {
    let room = f32::from(window.viewport_size().height);
    let under = v.shell().out.as_ref().map_or(0., |o| f32::from(o.hung.bounds(o.under).bottom()));
    tall.min((room - under - 4. - EDGE).max(least)).min(room - 2. * EDGE)
}

/// The card with this in it, drawn over the whole of the view it is a child
/// of. `focus` has the keyboard while nothing in it does.
pub fn render<V: Drops>(v: &mut V, focus: &FocusHandle, body: Div, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
    let theme = cx.theme().clone();
    let Some(Out { under: tied, hung, at, going }) = v.shell().out.clone() else { return div().into_any_element() };
    let (t, moving) = run(at, if going { MENU_OUT } else { MENU_IN });
    let t = if going { 1. - t } else { t };
    let under = hung.bounds(tied);
    let at = point(under.left(), under.bottom() + px(4. * t));
    let card = v_flex()
        .id("part-card")
        .track_focus(focus)
        .occlude()
        .key_context(CONTEXT)
        .on_action(cx.listener(|this, _: &PutAway, window, cx| put_away(this, window, cx)))
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.struck(e, window, cx)))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_size(px(12.5))
        .text_color(theme.popover_foreground)
        .shadow(float_shadow(&theme))
        .opacity(t)
        .child(body)
        .when(moving, |d| d.child(next_frame()));
    let sheet = div().absolute().inset_0();
    let room = window.viewport_size();
    let sheet = if going { sheet.into_any_element() } else { press_off(sheet.id("part-sheet"), cx.listener(|this, _, window, cx| put_away(this, window, cx))).into_any_element() };
    deferred(
        div()
            .child(anchored().position(Point::default()).child(div().relative().w(room.width).h(room.height).child(sheet)))
            .child(anchored().position(at).hangs(&hung, tied, crate::widgets::told(cx, |this: &mut V, window, cx| put_away(this, window, cx))).snap_to_window_with_margin(px(EDGE)).child(card)),
    )
    .with_priority(1)
    .into_any_element()
}
