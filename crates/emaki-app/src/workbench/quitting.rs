//! What ends with the app: the sessions at work in it. A quit asks about them once, and an update waits for them (`docs/window.md`, The menu bar, and no window; Updates).

use super::*;
use crate::panels::FileThen;

/// The question before an end that stops sessions.
#[derive(Clone)]
pub(super) struct QuitAsk {
    /// How many there were as it was asked: the words do not change under a hand on its way.
    n: usize,
    serial: u32,
    then: FileThen,
}

/// Whether a session of any window's has something of ours running behind it, for a quit with no window to ask in.
pub(crate) fn anything_runs(cx: &App) -> bool {
    cx.try_global::<AppHub>().is_some_and(|hub| hub.0.runs_any())
}

impl Workbench {
    /// The sessions at work, by the sidebar's dot, that would stop with the app: one in a terminal of the person's own goes on there.
    pub(super) fn stops_with_us(&self) -> usize {
        self.refs.iter().filter(|r| (self.driven(&r.session_id) || self.hub.terminal_for(&r.session_id).is_some()) && self.is_blue(r)).count()
    }

    /// Whether the app may end with what is at work in it. With something it may not, and the question is up; answered yes, it may from then on.
    pub(crate) fn work_guard(&mut self, then: FileThen, cx: &mut Context<Self>) -> bool {
        // Beside another app the panel goes with its host, and asks nothing.
        if self.quit_sure || crate::beside::on() {
            return true;
        }
        let n = self.stops_with_us();
        if n == 0 {
            return true;
        }
        let serial = self.quit_ask.as_ref().map_or(0, |a| a.serial + 1);
        if self.quit_ask.is_none() {
            self.quit_ask = Some(QuitAsk { n, serial, then });
            // Nothing else is asked at once, and Escape is this one's.
            self.close_menu(cx);
        }
        cx.notify();
        false
    }

    pub(super) fn quit_answer(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.quit_ask.take() else { return };
        cx.notify();
        if !yes {
            let had = self.quit_keys.take();
            return self.keys_back(had, window, cx);
        }
        self.quit_sure = true;
        match ask.then {
            FileThen::CloseWindow => self.close_window(window, cx),
            _ => self.quit(cx),
        }
    }

    /// A quit asked for with no window, once this one knows its sessions.
    pub(crate) fn quit_once_known(&mut self, cx: &mut Context<Self>) {
        self.quit_due = true;
        self.quit_if_due(cx);
    }

    pub(super) fn quit_if_due(&mut self, cx: &mut Context<Self>) {
        if self.indexed && std::mem::take(&mut self.quit_due) {
            self.quit(cx);
        }
    }

    pub(super) fn render_quit_ask(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(ask) = self.quit_ask.clone() else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let answer = |yes: bool| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                this.quit_answer(yes, window, cx);
            })
        };
        let no = choice_pill("quit-ask-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(answer(false));
        let yes = choice_pill("quit-ask-yes", "icons/logout.svg", t("Quit"), Press::Danger, false, &theme).on_click(answer(true));
        let _ = window;
        div()
            .id("quit-ask-keys")
            .track_focus(&self.quit_focus)
            .absolute()
            .inset_0()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" && !e.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.quit_answer(true, window, cx);
                }
            }))
            .child(self.ask_card(
                "quit-ask",
                None,
                ask.serial,
                count(ask.n, "{n} session is still working", "{n} sessions are still working"),
                count(ask.n, "If you quit now, it stops where it is.", "If you quit now, they stop where they are."),
                [t("Cancel"), t("Quit")],
                None,
                no,
                yes,
                cx,
            ))
            .into_any_element()
    }

    /// The keyboard is the question's while it is up, and goes back after a no.
    pub(super) fn quit_ask_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quit_ask.is_some() && !self.quit_focus.is_focused(window) {
            self.quit_keys = window.focused(cx);
            window.focus(&self.quit_focus, cx);
        }
    }

    // -- an update that waits ---------------------------------------------

    /// A new version is here. It is put in place, and Emaki starts again, once nothing at work would stop with it, or at a press.
    pub(super) fn update_fetched(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.update.progress = None;
        self.update.fetched = Some(file);
        self.update_if_free(false, cx);
    }

    /// Looked at as the sessions' dots are (`note_blue`), while an update waits.
    pub(super) fn update_if_free(&mut self, now: bool, cx: &mut Context<Self>) {
        if self.update.fetched.is_none() {
            return;
        }
        let waits = self.stops_with_us();
        if waits > 0 && !now {
            if self.update.waits != waits {
                self.update.waits = waits;
                cx.notify();
            }
            return;
        }
        // Pressed for, what stops with it is known.
        self.quit_sure |= now;
        if let Some(file) = self.update.fetched.take() {
            self.hub.apply_update(file);
        }
        cx.notify();
    }
}
