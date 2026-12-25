//! Aptos in a product's settings: a row with the face, whether it is here,
//! and a press that has it from Microsoft (`file_core::aptos`). Its terms are
//! shown as the file brings them, and it is installed once they are agreed
//! to. With Office on the machine it is read from inside Office and the row
//! says so. Under it a row has the open faces that stand in for Office's
//! others (`file_core::look_alikes`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};

use crate::i18n::{t, tf};
use crate::widgets::{choice_pill, float_shadow, next_frame, run, small_pill, tip, MENU_IN, Press};

enum State {
    Rest,
    /// Coming, and how many bytes have.
    Coming(Arc<AtomicU64>),
    /// Why it did not come.
    Failed(SharedString),
    /// Here and waiting for its terms to be agreed to, since when.
    Terms(SharedString, Instant),
}

pub struct Aptos {
    state: State,
    /// The open faces in place of Office's others (`file_core::look_alikes`).
    open: State,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Aptos {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // A window gone with the terms unanswered has agreed to nothing.
        cx.on_release(|this, _| if matches!(this.state, State::Terms(..)) { file_core::aptos::refuse() }).detach();
        Aptos { state: State::Rest, open: State::Rest, focus: cx.focus_handle(), scroll: ScrollHandle::new() }
    }

    pub fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, State::Coming(_) | State::Terms(..)) {
            return;
        }
        let came = Arc::new(AtomicU64::new(0));
        self.state = State::Coming(came.clone());
        cx.notify();
        let work = cx.background_executor().spawn(async move { file_core::aptos::fetch(&|n| came.store(n, Ordering::Relaxed)) });
        cx.spawn_in(window, async move |this, cx| {
            let got = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.state = match got {
                    Ok(terms) => {
                        window.focus(&this.focus, cx);
                        State::Terms(terms.into(), Instant::now())
                    }
                    Err(e) => State::Failed(e.into()),
                };
                cx.notify();
            });
        })
        .detach();
        self.count(cx);
    }

    /// The open faces fetched and put in place. They are free to give away, so there is nothing to agree to.
    pub fn fetch_open(&mut self, cx: &mut Context<Self>) {
        if matches!(self.open, State::Coming(_)) {
            return;
        }
        let came = Arc::new(AtomicU64::new(0));
        self.open = State::Coming(came.clone());
        cx.notify();
        let work = cx.background_executor().spawn(async move { file_core::look_alikes::fetch(&|n| came.store(n, Ordering::Relaxed)) });
        cx.spawn(async move |this, cx| {
            let got = work.await;
            let _ = this.update(cx, |this, cx| {
                this.open = match got {
                    Ok(_) => {
                        cx.defer(crate::office_faces::arrived);
                        State::Rest
                    }
                    Err(e) => State::Failed(e.into()),
                };
                cx.notify();
            });
        })
        .detach();
        self.count(cx);
    }

    /// The percent, a few times a second for as long as anything comes.
    fn count(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let coming = this.update(cx, |this, cx| {
                cx.notify();
                matches!(this.state, State::Coming(_)) || matches!(this.open, State::Coming(_))
            });
            if !coming.unwrap_or(false) {
                return;
            }
        })
        .detach();
    }

    fn answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Terms(..)) {
            return;
        }
        self.state = State::Rest;
        if !yes {
            file_core::aptos::refuse();
        } else {
            match file_core::aptos::agree() {
                Ok(_) => cx.defer(crate::office_faces::arrived),
                Err(e) => self.state = State::Failed(e.into()),
            }
        }
        cx.notify();
    }

    /// For a probe: what the row shows, and its terms answered.
    pub fn probe(&mut self, step: &str, window: &mut Window, cx: &mut Context<Self>) {
        match step {
            "agree" => self.answer(true, cx),
            "refuse" => self.answer(false, cx),
            "open" => self.fetch_open(cx),
            _ => self.fetch(window, cx),
        }
    }

    /// The terms over the window, in a card of their own.
    fn terms(&self, words: &SharedString, since: Instant, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (amount, moving) = run(since, MENU_IN);
        let room = window.viewport_size();
        let paragraphs = words.lines().map(|l| div().min_h(px(9.)).child(l.to_string()));
        let card = v_flex()
            .id("aptos-terms")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.answer(false, cx);
                }
            }))
            .occlude()
            .w(px(520.).min(room.width - px(48.)))
            .h(px(460.).min(room.height - px(48.)))
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .opacity(amount)
            .child(div().px(px(18.)).pt(px(16.)).pb(px(10.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Microsoft Aptos Fonts"))
            .child(
                div().relative().flex_1().min_h_0().child(
                    div().id("aptos-words").size_full().overflow_y_scroll().track_scroll(&self.scroll).px(px(18.)).child(v_flex().gap(px(4.)).pb(px(12.)).text_size(px(12.)).line_height(px(17.)).text_color(theme.foreground.opacity(0.85)).children(paragraphs)),
                ).vertical_scrollbar(&self.scroll),
            )
            .child(
                h_flex()
                    .px(px(18.))
                    .py(px(12.))
                    .gap(px(8.))
                    .justify_end()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(choice_pill("aptos-refuse", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, _, cx| this.answer(false, cx))))
                    .child(choice_pill("aptos-agree", "icons/check.svg", t("Agree and Install"), Press::Primary, false, &theme).on_click(cx.listener(|this, _, _, cx| this.answer(true, cx)))),
            )
            .when(moving, |d| d.child(next_frame()));
        let ground = h_flex().id("aptos-ground").occlude().w(room.width).h(room.height).items_center().justify_center().bg(black().opacity(0.25 * amount)).child(card);
        deferred(anchored().position(Point::default()).child(ground)).with_priority(1).into_any_element()
    }
}

impl Render for Aptos {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let here = file_core::aptos::folder().is_some();
        let office = crate::sys::office_fonts().is_some();
        if here || office {
            // Read in for the row's own sample, once.
            crate::office_faces::bring(["Aptos"], crate::office_faces::For::Sheet);
            crate::office_faces::read_in(cx);
        }
        let said = |words: &str| h_flex().gap(px(5.)).text_size(px(12.5)).text_color(theme.muted_foreground).child(Icon::default().path("icons/check.svg").with_size(px(13.))).child(words.to_string()).into_any_element();
        let load = |words: String, off: bool| small_pill("aptos-fetch", "icons/download.svg", words, Press::Quiet, off, &theme).h(px(28.));
        let size = format!("{:.1} MB", file_core::aptos::BYTES as f64 / 1e6);
        let side = match &self.state {
            _ if here => said(t("Installed")),
            _ if office => said(t("Comes with Office")),
            State::Coming(came) => {
                let part = came.load(Ordering::Relaxed) * 100 / file_core::aptos::BYTES;
                load(tf("Downloading… {percent}%", &[("percent", &part.min(100))]), true).into_any_element()
            }
            State::Failed(why) => {
                let why = why.clone();
                h_flex()
                    .gap(px(8.))
                    .child(div().id("aptos-failed").text_size(px(12.5)).text_color(theme.danger).managed_tooltip(move |window, cx| tip(why.clone(), window, cx)).child(t("Download failed")))
                    // Where the file is no longer the one known, Microsoft's own page has it.
                    .child(small_pill("aptos-page", "icons/external-link.svg", "microsoft.com", Press::Quiet, false, &theme).h(px(28.)).on_click(|_, _, cx| cx.open_url(file_core::aptos::PAGE)))
                    .child(load(tf("Download {size}", &[("size", &size)]), false).on_click(cx.listener(|this, _, window, cx| this.fetch(window, cx))))
                    .into_any_element()
            }
            State::Rest | State::Terms(..) => load(tf("Download {size}", &[("size", &size)]), false).on_click(cx.listener(|this, _, window, cx| this.fetch(window, cx))).into_any_element(),
        };
        let open_here = file_core::look_alikes::folder().is_some();
        let open_size = format!("{:.1} MB", file_core::look_alikes::BYTES as f64 / 1e6);
        let open_load = |words: String, off: bool| small_pill("look-alikes-fetch", "icons/download.svg", words, Press::Quiet, off, &theme).h(px(28.));
        let open_side = match &self.open {
            _ if open_here => said(t("Installed")),
            State::Coming(came) => open_load(tf("Downloading… {percent}%", &[("percent", &(came.load(Ordering::Relaxed) * 100 / file_core::look_alikes::BYTES).min(100))]), true).into_any_element(),
            State::Failed(why) => {
                let why = why.clone();
                h_flex()
                    .gap(px(8.))
                    .child(div().id("look-alikes-failed").text_size(px(12.5)).text_color(theme.danger).managed_tooltip(move |window, cx| tip(why.clone(), window, cx)).child(t("Download failed")))
                    .child(open_load(tf("Download {size}", &[("size", &open_size)]), false).on_click(cx.listener(|this, _, _, cx| this.fetch_open(cx))))
                    .into_any_element()
            }
            _ => open_load(tf("Download {size}", &[("size", &open_size)]), false).on_click(cx.listener(|this, _, _, cx| this.fetch_open(cx))).into_any_element(),
        };
        let row = || h_flex().w_full().min_h(px(44.)).px(px(14.)).gap(px(12.)).justify_between();
        let terms = match &self.state {
            State::Terms(words, since) => {
                let (words, since) = (words.clone(), *since);
                Some(self.terms(&words, since, window, cx))
            }
            _ => None,
        };
        v_flex()
            .w_full()
            .child(row().child(div().text_size(px(13.)).when(here || office, |d| d.font_family("Aptos")).child("Aptos")).child(side))
            .child(row().border_t_1().border_color(theme.border).child(div().text_size(px(13.)).child(t("Stand-ins for Other Office Fonts"))).child(open_side))
            .children(terms)
    }
}
