//! A text's picture over the whole window: it grows from where it stands to as
//! large as the window lets it and never past its own pixels, on a dark ground,
//! and goes back there as it closes. ← and → go to the text's other pictures;
//! Escape, Space and a press on the ground close it.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, Icon, Sizable as _};

use crate::figure::ROUND;
use crate::touch;
use crate::viewer::Viewer;
use crate::widgets::{lit, hover_layer, swallow_click, Glide, SLIDE};

/// Clear round the picture, and over it for what a window has at its top.
const CLEAR: f32 = 48.;
const CLEAR_TOP: f32 = 56.;

/// A picture, and how large it is.
pub(crate) struct Seen {
    pub path: PathBuf,
    pub size: (f32, f32),
}

pub(crate) struct LightBox {
    pictures: Vec<Seen>,
    at: usize,
    /// The one it opened on, and where that one stands.
    first: usize,
    from: Bounds<Pixels>,
    open: Glide,
    /// The next one coming in where it stands.
    turned: Glide,
    focus: FocusHandle,
    /// What had the keyboard, which has it again.
    before: Option<FocusHandle>,
    kept: Entity<crate::pictures::Kept>,
}

impl LightBox {
    pub fn new(pictures: Vec<Seen>, at: usize, from: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Viewer>) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        window.focus(&focus, cx);
        LightBox { pictures, at, first: at, from, open: Glide::going(0., 1., SLIDE), turned: Glide::rest(1., SLIDE), focus, before, kept: crate::pictures::Kept::new(cx) }
    }

    fn step(&mut self, on: bool) {
        let to = if on { self.at + 1 } else { self.at.wrapping_sub(1) };
        if to < self.pictures.len() && self.open.to() > 0. {
            self.at = to;
            self.turned = Glide::going(0., 1., SLIDE);
        }
    }

    /// Whether it is closed and gone.
    pub fn over(&self) -> bool {
        self.open.to() < 0.5 && self.open.done()
    }

    fn close(&mut self, window: &mut Window, cx: &mut App) {
        if self.open.to() > 0. {
            self.open.head(0.);
            if let Some(before) = self.before.take() {
                window.focus(&before, cx);
            }
        }
    }
}

impl Viewer {
    pub(crate) fn close_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.picture.as_mut().filter(|b| b.open.to() > 0.) else { return false };
        b.close(window, cx);
        cx.notify();
        true
    }

    pub(crate) fn render_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.picture.as_ref().is_some_and(LightBox::over) {
            self.picture = None;
        }
        let b = self.picture.as_ref()?;
        let (shown, turning) = (b.open.now(), b.turned.now());
        let moves = !b.open.done() || !b.turned.done();
        let seen = b.pictures.get(b.at)?;
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let (pw, ph) = (seen.size.0.max(1.), seen.size.1.max(1.));
        // On a phone it spans the screen side to side, between what the system
        // keeps at the top and the foot, its buttons over it.
        let kept = touch::kept();
        let (side, top, foot) = if touch::full_width() { (0., f32::from(kept.top), f32::from(kept.bottom)) } else { (CLEAR, CLEAR_TOP + f32::from(kept.top), CLEAR + f32::from(kept.bottom)) };
        let k = ((vw - side * 2.) / pw).min((vh - top - foot) / ph).clamp(0.01, 1.);
        let (tw, th) = (pw * k, ph * k);
        let (tx, ty) = ((vw - tw) / 2., top + (vh - top - foot - th) / 2.);
        let along = |a: Pixels, b: f32| f32::from(a) + (b - f32::from(a)) * shown;
        let (x, y, w, h, alpha) = if b.at == b.first {
            (along(b.from.left(), tx), along(b.from.top(), ty), along(b.from.size.width, tw), along(b.from.size.height, th), 1.)
        } else {
            (tx, ty, tw, th, shown.min(turning))
        };
        let path = crate::pictures::drawable(&seen.path).unwrap_or_else(|| seen.path.clone());
        let source = crate::pictures::through(&b.kept, ImageSource::Resource(Resource::Path(path.into())), 0);
        let (count, at) = (b.pictures.len(), b.at);
        let white = gpui::white();
        let round = |id: &'static str, icon: &'static str, dim: bool| {
            let ground = white.opacity(0.12 + 0.1 * if dim { 0. } else { lit(id) });
            div().id(id).relative().size(px(touch::by(34., 44.))).rounded_full().flex().items_center().justify_center().cursor_pointer().bg(ground).when(dim, |d| d.opacity(0.35)).child(hover_layer(id)).children(touch::light(999.)).child(Icon::default().path(icon).with_size(px(16.)).text_color(white))
        };
        self.scrollers.over();
        Some(
            div()
                .id("lightbox")
                .track_focus(&b.focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    cx.stop_propagation();
                    match ev.keystroke.key.as_str() {
                        "escape" | "space" | "enter" => {
                            this.close_picture(window, cx);
                        }
                        "left" | "up" | "right" | "down" => {
                            if let Some(b) = &mut this.picture {
                                b.step(matches!(ev.keystroke.key.as_str(), "right" | "down"));
                            }
                            cx.notify();
                        }
                        _ => {}
                    }
                }))
                .absolute()
                .inset_0()
                .occlude()
                .bg(black().opacity(0.86 * shown))
                .children(crate::host().and_then(|h| h.covers("file-picture", shown)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_picture(window, cx);
                }))
                .child(img(source).absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).rounded(px(ROUND)).opacity(alpha).object_fit(ObjectFit::Fill))
                .child(div().absolute().top(px(14.) + kept.top).right(px(16.) + kept.right).opacity(shown).child(round("lightbox-close", "icons/close.svg", false).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.close_picture(window, cx);
                }))))
                .when(count > 1, |d| {
                    let step = |id, icon, on: bool, dim: bool, cx: &mut Context<Self>| {
                        round(id, icon, dim).on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            if let Some(b) = &mut this.picture {
                                b.step(on);
                            }
                            cx.notify();
                        }))
                    };
                    d.child(
                        h_flex()
                            .absolute()
                            .bottom(px(7.) + kept.bottom)
                            .left_0()
                            .right_0()
                            .justify_center()
                            .gap(px(14.))
                            .opacity(shown)
                            .child(step("lightbox-previous", "icons/chevron-left.svg", false, at == 0, cx))
                            .child(div().min_w(px(56.)).text_center().text_size(px(12.5)).text_color(white.opacity(0.8)).child(format!("{} / {count}", at + 1)))
                            .child(step("lightbox-next", "icons/chevron-right.svg", true, at + 1 >= count, cx)),
                    )
                })
                .when(moves, |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }
}
