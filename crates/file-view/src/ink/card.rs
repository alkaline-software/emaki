//! The card of a pen: how thick it is, its color, for a pen what it is filled with in place of one, and the way to take it out of the row. It stays while they are tried, and each choice is the pen's at once.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, Theme};

use super::paint;
use super::pens::{self, effect_name, width_said, Pen};
use super::stroke::{Brush, Dot, Effect, Kind, Stroke, MM};
use crate::i18n::{phrase, t};
use crate::reader::drops::Out;
use crate::widgets::{chosen, hover_layer, lit, swallow_click, tip, Lights as _, MENU_OUT};

pub(super) enum CardEvent {
    Changed,
    /// The pen of this place in the row is gone.
    Removed(usize),
}

pub(super) struct PenCard {
    out: Option<Out>,
    pen: usize,
    typed: Entity<InputState>,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    _typed: Subscription,
}

impl EventEmitter<CardEvent> for PenCard {}

/// A color's square, the gap between two, and eight of them.
const SIDE: f32 = 24.;
const GAP: f32 = 6.;
const WIDE: f32 = 8. * SIDE + 7. * GAP;
/// How tall a thickness's cell is.
const CELL: f32 = 32.;

impl PenCard {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder("#RRGGBB"));
        let heard = cx.subscribe_in(&typed, window, |this, state, e: &InputEvent, _, cx| {
            if let (InputEvent::PressEnter { .. }, Some(c)) = (e, color_typed(&state.read(cx).value())) {
                this.set(|p| (p.color, p.effect) = (c, Effect::None), cx);
            }
        });
        PenCard { out: None, pen: 0, typed, focus: cx.focus_handle(), back: None, _typed: heard }
    }

    pub(super) fn is_out(&self) -> bool {
        self.out.as_ref().is_some_and(|o| !o.going)
    }

    /// Out for this pen, or away where it is out for it already.
    pub(super) fn turn(&mut self, pen: usize, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_out() && self.pen == pen {
            return self.close(window, cx);
        }
        if !self.is_out() {
            self.back = window.focused(cx);
        }
        self.pen = pen;
        self.out = Some(Out::new(under));
        window.focus(&self.focus, cx);
        self.say(window, cx);
        cx.notify();
    }

    /// The field says the pen's color.
    fn say(&self, window: &mut Window, cx: &mut Context<Self>) {
        let color = pens::pens().all.get(self.pen).map(|p| format!("#{:06X}", p.color)).unwrap_or_default();
        self.typed.update(cx, |s, cx| s.set_value(color, window, cx));
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(out) = self.out.as_mut().filter(|o| !o.going) else { return };
        out.go();
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENU_OUT).await;
            let _ = this.update(cx, |this, cx| {
                this.out.take_if(|o| o.gone());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set(&mut self, how: impl FnOnce(&mut Pen), cx: &mut Context<Self>) {
        let at = self.pen;
        pens::change(|p| p.all.get_mut(at).map(how), cx);
        cx.emit(CardEvent::Changed);
        cx.notify();
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let at = self.pen;
        pens::change(|p| p.remove(at), cx);
        cx.emit(CardEvent::Removed(at));
    }

    fn draw_widths(&self, pen: Pen, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let all = Pen::widths(pen.kind);
        let wash = theme.foreground.opacity(0.07);
        let on = theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 });
        // Black on a dark card and white on a light one say nothing of how thick they are.
        let seen = if apart(pen.color, theme.popover) { pen } else { Pen { color: packed(theme.popover_foreground), ..pen } };
        h_flex().w(px(WIDE)).gap(px(2.)).children(all.into_iter().enumerate().map(|(n, mm)| {
            let brush = Pen { mm, ..seen }.brush();
            let key = format!("ink-width-{n}");
            let words = SharedString::from(width_said(mm));
            div()
                .id(SharedString::from(key.clone()))
                .w(px((WIDE - 2. * (all.len() - 1) as f32) / all.len() as f32))
                .h(px(CELL))
                .rounded(px(6.))
                .cursor_pointer()
                .lights_or(key, pen.mm == mm, wash, on)
                .child(canvas(|_, _, _| (), move |b, _, window, _| line(&brush, all[4], b, window)).size_full())
                .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.set(|p| p.mm = mm, cx);
                }))
        }))
    }

    /// Squares in rows of eight, each with what is in it, its name and what it makes of the pen.
    fn draw_squares(&self, of: &'static str, all: Vec<(SharedString, Brush, bool, Pen)>, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let (edge, ring) = (theme.foreground.opacity(0.14), theme.primary);
        h_flex().w(px(WIDE)).flex_wrap().gap(px(GAP)).children(all.into_iter().enumerate().map(|(n, (words, brush, here, to))| {
            let key = format!("ink-{of}-{n}");
            div()
                .id(SharedString::from(key.clone()))
                .relative()
                .size(px(SIDE))
                .flex_shrink_0()
                .rounded(px(6.))
                .cursor_pointer()
                .map(|d| {
                    if paint::many(brush.effect) {
                        d.child(canvas(|_, _, _| (), move |b, _, window, _| banded(brush.effect, b, window)).size_full())
                    } else {
                        d.bg(paint::hue(super::stroke::rgb(brush.color), 1.))
                    }
                })
                .child(div().absolute().inset_0().rounded(px(6.)).border_1().border_color(edge))
                .child(div().absolute().inset(px(-3.)).rounded(px(9.)).border_2().border_color(ring.opacity(lit(&key).mul_add(0.45, 0.).max(chosen(&key, here)))))
                .child(hover_layer(key))
                .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.set(|p| (p.color, p.effect) = (to.color, to.effect), cx);
                    this.say(window, cx);
                }))
        }))
    }
}

/// How light a color is to the eye, from 0 to 1.
fn light([r, g, b]: [f32; 3]) -> f32 {
    let one = |v: f32| if v <= 0.04 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * one(r) + 0.7152 * one(g) + 0.0722 * one(b)
}

/// Whether a color is told from what it lies on.
fn apart(c: u32, ground: Hsla) -> bool {
    let g = Rgba::from(ground);
    let (a, b) = (light(super::stroke::rgb(c).map(|v| v as f32 / 255.)), light([g.r, g.g, g.b]));
    (a.max(b) + 0.05) / (a.min(b) + 0.05) > 1.25
}

fn packed(c: Hsla) -> u32 {
    let c = Rgba::from(c);
    [c.r, c.g, c.b].iter().fold(0, |all, v| all << 8 | (v * 255.).round() as u32)
}

/// `#RRGGBB`, with its sign or without.
fn color_typed(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

/// A line as thick as the pen draws on a page at its own size, all of a kind smaller where the thickest of them has no room.
fn line(brush: &Brush, most: f32, b: Bounds<Pixels>, window: &mut Window) {
    let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
    let k = (96. / 72_f64).min((h - 6.) / (most as f64 * MM));
    let brush = Brush { wide: brush.wide * k, tall: brush.tall * k, steady: true, ..brush.clone() };
    let side = 8. + brush.wide / 2.;
    let dots = [side, w - side].map(|x| Dot::new([x, h / 2.], 0.5)).to_vec();
    paint::paint(&Stroke::new(Arc::new(brush), dots), |p| b.origin + point(px(p[0] as f32), px(p[1] as f32)), 1., b.origin, window);
}

/// An effect's colors across a square with round corners.
fn banded(effect: Effect, b: Bounds<Pixels>, window: &mut Window) {
    let all = effect.colors();
    let (last, r, none) = (all.len() - 2, px(6.), px(0.));
    let step = b.size.width / (last + 1) as f32;
    // The two at the ends first and wide enough for their corners, which a narrow box has less of; the others over them.
    let wide = step.max(r * 2.);
    for n in [0, last].into_iter().chain(1..last) {
        let [from, to] = [n, n + 1].map(|k| paint::hue(super::stroke::rgb(all[k]), 1.));
        let (x, w, stops, corners) = match n {
            0 => (none, wide, (0., step / wide), Corners { top_left: r, bottom_left: r, ..Corners::all(none) }),
            n if n == last => (b.size.width - wide, wide, (1. - step / wide, 1.), Corners { top_right: r, bottom_right: r, ..Corners::all(none) }),
            // A hair over the next, or the ground shows between them.
            n => (step * n as f32, step + px(if n + 1 < last { 0.5 } else { 0. }), (0., 1.), Corners::all(none)),
        };
        let ground = linear_gradient(90., linear_color_stop(from, stops.0), linear_color_stop(to, stops.1));
        window.paint_quad(quad(Bounds::new(b.origin + point(x, none), size(w, b.size.height)), corners, ground, Edges::default(), transparent_black(), BorderStyle::Solid));
    }
}

impl Render for PenCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // On its way out after its pen was taken out, it is as good as gone.
        let (Some(out), Some(pen)) = (&self.out, pens::pens().all.get(self.pen).copied()) else { return div().into_any_element() };
        let colors = Pen::colors(pen.kind).iter().map(|(name, c)| {
            let to = Pen { color: *c, effect: Effect::None, ..pen };
            (SharedString::from(t(name).to_string()), Brush { color: *c, ..Brush::default() }, pen.color == *c && pen.effect == Effect::None, to)
        });
        let effects = Effect::ALL.map(|e| (SharedString::from(t(effect_name(e)).to_string()), Brush { effect: e, ..Brush::default() }, pen.effect == e, Pen { effect: e, ..pen }));
        let rule = || div().h(px(1.)).bg(theme.border);
        let gone = match pen.kind {
            Kind::Pen => phrase("Delete Pen"),
            Kind::Pencil => phrase("Delete Pencil"),
            Kind::Highlighter => phrase("Delete Highlighter"),
        };
        let last = h_flex()
            .id("ink-remove")
            .h(px(28.))
            .mx(px(-6.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .lights("ink-remove", theme.foreground.opacity(0.07))
            .child(Icon::default().path("icons/trash.svg").with_size(px(14.)).text_color(theme.muted_foreground))
            .child(t(gone))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.remove(window, cx);
            }));
        let field = div().h(px(28.)).flex().items_center().rounded(px(6.)).bg(gpui_component::input::ground(&theme)).child(Input::new(&self.typed).appearance(false).bordered(false));
        let body = v_flex()
            .p(px(12.))
            .gap(px(11.))
            .child(self.draw_widths(pen, &theme, cx))
            .child(rule())
            .child(self.draw_squares("color", colors.collect(), &theme, cx))
            .when(pen.kind == Kind::Pen, |d| d.child(self.draw_squares("effect", effects.to_vec(), &theme, cx)))
            .child(field)
            .child(rule())
            .child(last.mb(px(-6.)).mt(px(-5.)));
        let body = body.id("ink-card").track_focus(&self.focus).on_action(cx.listener(|this, _: &crate::office_ui::PutAway, window, cx| this.close(window, cx)));
        out.draw(body, &theme, cx.listener(|this, _, window, cx| this.close(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{apart, color_typed};

    #[test]
    fn black_is_not_seen_on_a_dark_card() {
        let dark = gpui::rgb(0x0A0A0A).into();
        assert!(!apart(0x000000, dark) && !apart(0x101010, dark) && apart(0x5B2D90, dark) && apart(0xE71224, dark));
        assert!(!apart(0xFFFFFF, gpui::white()) && apart(0xFFC114, gpui::white()));
    }

    #[test]
    fn a_color_is_typed_with_its_sign_or_without() {
        assert_eq!((color_typed("#E71224"), color_typed(" e71224 "), color_typed("#12"), color_typed("#GGGGGG")), (Some(0xE71224), Some(0xE71224), None, None));
    }
}
