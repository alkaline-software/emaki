//! A film or a sound on a line of its own: drawn as the system decodes it
//! (`media.rs`), with a press that plays and stops it and a line to go along.

use std::path::Path;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

use super::{Figure, Place};
use crate::media::{self, Clip};
use crate::widgets::{swallow_click, Lights as _};

pub(super) const SOUND_H: f32 = 52.;

pub(super) struct Player {
    clip: Clip,
    film: bool,
    /// It was played: its first picture gives way to it.
    begun: bool,
    /// The line to go along, as last painted.
    line: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    beating: bool,
}

impl Player {
    pub fn open(file: &Path, film: bool) -> Option<Player> {
        let clip = Clip::open(file, film, None)?;
        Some(Player { clip, film, begun: false, line: Default::default(), beating: false })
    }

    fn turn(&mut self) {
        if self.clip.playing() {
            self.clip.pause();
        } else {
            if self.clip.long().is_some_and(|l| l > 0 && self.clip.at() + 40 >= l) {
                self.clip.seek(0);
            }
            self.begun = true;
            self.clip.play();
        }
    }

    fn go(&mut self, x: Pixels) {
        let line = self.line.get();
        let share = (f32::from(x - line.left()) / f32::from(line.size.width).max(1.)).clamp(0., 1.);
        if let Some(long) = self.clip.long() {
            self.begun = true;
            self.clip.seek((long as f64 * share as f64) as u64);
        }
    }

    pub fn draw(&mut self, place: Place, window: &mut Window, cx: &mut Context<Figure>) -> AnyElement {
        let theme = cx.theme().clone();
        let (at, long, on) = (self.clip.at(), self.clip.long().unwrap_or(0), self.clip.playing());
        // While it plays its line moves: a film at the screen's pace, a
        // sound's four times a second.
        if on && self.film {
            window.request_animation_frame();
        } else if on && !self.beating {
            self.beating = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let _ = this.update(cx, |this, cx| {
                    if let super::Body::Clip(p) = &mut this.body {
                        p.beating = false;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        let ink = if self.film { gpui::white() } else { theme.foreground };
        let key = format!("figure-{}-play", cx.entity_id());
        let line = self.line.clone();
        let share = if long > 0 { (at as f32 / long as f32).min(1.) } else { 0. };
        let press = |does: fn(&mut Player, &MouseDownEvent)| {
            cx.listener(move |this: &mut Figure, ev: &MouseDownEvent, window, cx| {
                swallow_click(window, cx);
                if let super::Body::Clip(p) = &mut this.body {
                    does(p, ev);
                }
                cx.notify();
            })
        };
        let row = h_flex()
            .w_full()
            .h(px(if self.film { 40. } else { SOUND_H - 2. }))
            .px(px(12.))
            .gap(px(10.))
            .text_color(ink)
            .child(
                div()
                    .id("play")
                    .relative()
                    .size(px(28.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .lights(key, ink.opacity(0.14))
                    .on_mouse_down(MouseButton::Left, press(|p, _| p.turn()))
                    .child(Icon::default().path(if on { "icons/pause.svg" } else { "icons/play.svg" }).with_size(px(15.)).text_color(ink)),
            )
            .child(
                div()
                    .id("along")
                    .relative()
                    .flex_1()
                    .h(px(20.))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, press(|p, ev| p.go(ev.position.x)))
                    .child(canvas(move |b, _, _| line.set(b), |_, _, _, _| ()).absolute().inset_0())
                    .child(div().absolute().top(px(8.)).left_0().right_0().h(px(4.)).rounded_full().bg(ink.opacity(0.2)))
                    .child(div().absolute().top(px(8.)).left_0().w(relative(share)).h(px(4.)).rounded_full().bg(ink)),
            )
            .child(div().flex_shrink_0().whitespace_nowrap().text_size(px(11.5)).text_color(ink.opacity(0.75)).child(format!("{} / {}", media::said(at, false), media::said(long, false))));
        if !self.film {
            return div().size_full().child(row).into_any_element();
        }
        // A film plays on a Mac alone, and gpui has what draws its frames there.
        #[cfg(target_os = "macos")]
        let picture = self.clip.frame().map(|frame| surface(frame).w(px(place.w - 2.)).h(px(place.h - 2.)).object_fit(ObjectFit::Fill));
        #[cfg(not(target_os = "macos"))]
        let picture: Option<Div> = {
            let _ = &place;
            None
        };
        let ground = linear_gradient(180., linear_color_stop(black().opacity(0.), 0.), linear_color_stop(black().opacity(0.6), 1.));
        div()
            .relative()
            .size_full()
            .bg(black())
            .children(picture)
            .child(div().absolute().left_0().right_0().bottom_0().rounded_b(px(super::ROUND - 1.)).when(true, |d| d.bg(ground)).child(row))
            .into_any_element()
    }
}
