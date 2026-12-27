//! What a PDF's owner lets the rest do with it, and the card that asks for the owner's password where something is forbidden: with it all is allowed, and nothing done meanwhile is lost.

use file_core::pdf_marks::Base;
use gpui_component::{h_flex, v_flex};

use super::*;
use crate::widgets::{choice_pill, float_shadow, swallow_click, Press};

/// What was about to be done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Forbid {
    Change,
    Copy,
    Print,
    /// Its lock taken off, or another put on.
    Unlock,
}

impl Forbid {
    fn said(self) -> &'static str {
        match self {
            Forbid::Change => t("The owner of this PDF lets nobody change it."),
            Forbid::Copy => t("The owner of this PDF lets nobody copy from it."),
            Forbid::Print => t("The owner of this PDF lets nobody print it."),
            Forbid::Unlock => t("Only the owner of this PDF can change its password."),
        }
    }
}

/// The card, since when, what for, and whether the last password was wrong.
pub(super) struct Asks {
    what: Forbid,
    since: Instant,
    wrong: bool,
}

impl Reader {
    fn allows(&self, what: Forbid) -> bool {
        let may = self.marking.may();
        match what {
            Forbid::Change => may.mark && may.pages,
            Forbid::Copy => may.copy,
            Forbid::Print => may.print,
            Forbid::Unlock => self.marking.base.as_ref().is_none_or(|(_, b)| b.owned()),
        }
    }

    /// Whether the owner forbids it. Where theirs is a lock a password opens, it is asked for; else it is said.
    pub(crate) fn forbidden(&mut self, what: Forbid, cx: &mut Context<Self>) -> bool {
        if self.allows(what) {
            return false;
        }
        if self.marking.base.as_ref().is_some_and(|(_, b)| !b.owned()) {
            self.asks = Some(Asks { what, since: Instant::now(), wrong: false });
        } else {
            cx.emit(ReaderEvent::Bad(what.said().into()));
        }
        cx.notify();
        true
    }

    pub(super) fn close_asks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had = self.asks.take().is_some();
        if had {
            self.owner_input.update(cx, |s, cx| s.set_value("", window, cx));
            window.focus(&self.focus, cx);
            cx.notify();
        }
        had
    }

    /// The password typed tried as the owner's.
    pub(super) fn owners_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.owner_input.read(cx).value().to_string();
        let Some((_, base)) = self.marking.base.clone().filter(|_| !typed.is_empty()) else { return };
        self.owner_input.update(cx, |s, cx| s.set_value("", window, cx));
        let read = base.owned_by(&typed);
        if let (Some(base), Some((_, now))) = (read, self.marking.base.as_mut()) {
            *now = Arc::new(base);
            self.password = typed;
            self.close_asks(window, cx);
        } else if let Some(asks) = &mut self.asks {
            asks.wrong = true;
        }
        cx.notify();
    }

    /// What its pages are made of now, for the sheet that makes another file of them.
    pub(crate) fn for_export(&self) -> Option<(Arc<Base>, file_core::pdf_marks::Edits)> {
        self.marking.base.as_ref().map(|(_, base)| (base.clone(), self.marking.now.clone()))
    }

    /// What the card of what the file says of itself has for its lock.
    pub(super) fn protection(&self) -> Option<String> {
        let (_, base) = self.marking.base.as_ref()?;
        let may = base.may();
        if !base.locked() {
            return (!may.mark).then(|| t("No changes allowed").into());
        }
        let mut all = Vec::new();
        if self.doc().is_some_and(|d| !d.key.is_empty()) {
            all.push(t("Password"));
        }
        for (allowed, words) in [(may.mark && may.pages, t("No changes allowed")), (may.copy, t("No copying allowed")), (may.print, t("No printing allowed"))] {
            if !allowed {
                all.push(words);
            }
        }
        if all.is_empty() {
            all.push(t("Password"));
        }
        Some(all.join("\n"))
    }

    pub(super) fn draw_asks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asks = self.asks.as_ref()?;
        let theme = cx.theme().clone();
        let input = self.owner_input.read(cx);
        let (focus, empty) = (input.focus_handle(cx), input.value().is_empty());
        if !focus.is_focused(window) && self.focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        let (come, moving) = crate::widgets::run(asks.since, crate::widgets::MENU_IN);
        let ground = crate::widgets::press_off(div().id("pdf-asks-off"), cx.listener(|this, _, window, cx| _ = this.close_asks(window, cx))).absolute().inset_0();
        let card = v_flex()
            .id("pdf-asks")
            .w(px(300.))
            .p(px(16.))
            .gap(px(12.))
            .occlude()
            .key_context(drops::CONTEXT)
            .on_action(cx.listener(|this, _: &crate::office_ui::PutAway, window, cx| _ = this.close_asks(window, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(&theme))
            .opacity(come)
            .child(div().child(asks.what.said()))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("pdf-owner")
                            .track_focus(&focus)
                            .flex_1()
                            .min_w_0()
                            .h(px(28.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(7.))
                            .bg(gpui_component::input::ground(&theme))
                            .child(gpui_component::input::Input::new(&self.owner_input).appearance(false).bordered(false).px(px(0.))),
                    )
                    .child(choice_pill("pdf-owner-go", "icons/arrow-right.svg", t("Unlock"), Press::Primary, empty, &theme).when(!empty, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.owners_word(window, cx);
                        }))
                    })),
            )
            // Room that is there before: nothing moves as it is said.
            .child(div().h(px(16.)).text_size(px(12.)).text_color(theme.danger).when(asks.wrong && empty, |d| d.child(t("That is not its password."))))
            .when(moving, |d| d.child(crate::widgets::next_frame()));
        Some(div().absolute().inset_0().child(ground).child(div().absolute().inset_0().flex().items_center().justify_center().child(card)).into_any_element())
    }
}

/// A file apart from the one that is open: its pages as they were chosen, and its lock as it was said (`export/make.rs`).
pub(crate) fn apart(base: &Base, edits: &file_core::pdf_marks::Edits, pages: &[usize]) -> Result<Vec<u8>, String> {
    let mut edits = edits.clone();
    let leaves = pages.iter().filter_map(|p| edits.leaves.get(*p).cloned()).collect();
    edits.leaves = Arc::new(leaves);
    base.apart(&edits, &marks::System, None).map_err(|_| t("This PDF cannot be written.").to_string())
}
