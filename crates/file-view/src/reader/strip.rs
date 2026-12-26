//! Which page a PDF is at and how large it is, at the right end of the
//! tools' row. What is done to its pages is in `pane/bar.rs`.

use super::*;

use crate::shortcuts::keyed;
use crate::widgets::swallow_click;

use crate::office_ui::{divider, page_box, page_more, view_row, zoom_parts, zoom_w, hairline_w, PAGE_W};

impl Reader {
    /// The page read now in its field, unless another is being typed there.
    pub(super) fn page_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.page_input.read(cx);
        if input.focus_handle(cx).is_focused(window) || !self.is_open() {
            return;
        }
        let now = (self.page_now() + 1).to_string();
        if input.value().as_ref() != now.as_str() {
            self.page_input.update(cx, |s, cx| s.set_value(now, window, cx));
        }
    }

    /// ⌥⌘G: the keyboard in the page's field.
    pub(super) fn ask_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    pub(super) fn page_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.page_input.read(cx).value().trim().parse::<i64>();
        window.focus(&self.focus, cx);
        if let Ok(page) = asked {
            self.go_page(page - 1, true, cx);
        }
        cx.notify();
    }

    /// Which page of how many, and how large: at the strip's right end, as
    /// every pane has its place and its zoom.
    pub(crate) fn view_strip(&self, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let live = self.is_open();
        let focus = self.page_input.read(cx).focus_handle(cx);
        let total = self.doc().map_or(0, |d| d.len());
        let inside = if live { gpui_component::input::Input::new(&self.page_input).appearance(false).bordered(false).px(px(0.)).into_any_element() } else { div().child("–").into_any_element() };
        let page = page_box("pdf-page-field", inside, total, live, keyed(t("Go to Page"), "pdf-go").into(), &theme).track_focus(&focus).on_mouse_down(
            MouseButton::Left,
            // The box's own edge puts the caret in it as its words do: it is lit whole.
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if live && !this.page_input.read(cx).focus_handle(cx).is_focused(window) {
                    this.ask_page(window, cx);
                }
            }),
        );
        let [out, how, closer] = zoom_parts(["pdf-out", "pdf-percent", "pdf-in"], (self.fit, self.layout.usual, crate::i18n::phrase("Whole Page")), live, &self.anchors, cx);
        let anchors = self.anchors.clone();
        let parts = vec![
            page.into_any_element(),
            divider(&theme).into_any_element(),
            out.when(live, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.zoom_step(Some(false), cx);
                }))
            })
            .into_any_element(),
            how.when(live, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    let under = anchors.borrow().get("pdf-percent").copied();
                    if let Some(under) = under {
                        let items = this.sizes_offered();
                        cx.emit(ReaderEvent::Menu(point(under.left(), under.bottom() + px(4.)), items));
                    }
                }))
            })
            .into_any_element(),
            closer
                .when(live, |d| {
                    d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.zoom_step(Some(true), cx);
                    }))
                })
                .into_any_element(),
        ];
        view_row(parts, share).into_any_element()
    }

    /// How wide `view_strip` stands.
    pub(crate) fn view_wide(&self, share: f32, cx: &App) -> f32 {
        PAGE_W + 2. * page_more(self.doc().map_or(0, |d| d.len())) + hairline_w() + zoom_w(share, cx)
    }

    /// The percent's menu, the one the pages are at marked.
    fn sizes_offered(&self) -> Vec<(&'static str, MenuDo)> {
        let item = |name, to| (name, MenuDo::Read(ReadDo::Size(to), self.fit == to));
        let mut items = vec![item(t("Fit Page"), Fit::Page), item(t("Fit Width"), Fit::Width), item(t("Whole Page"), Fit::Whole), ("", MenuDo::Rule)];
        for (name, to) in [("50%", 0.5), ("75%", 0.75), ("100%", 1.), ("125%", 1.25), ("150%", 1.5), ("200%", 2.), ("400%", 4.)] {
            items.push((name, MenuDo::Read(ReadDo::Size(Fit::At(to)), matches!(self.fit, Fit::At(z) if (z - to).abs() < 0.005))));
        }
        items
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_of_the_strip_has_its_keys() {
        for id in ["pdf-go", "pdf-right", "pdf-left", "pdf-back", "pdf-forward", "pdf-next", "pdf-previous", "pdf-fit"] {
            assert!(!crate::shortcuts::signs(id).is_empty(), "{id}");
        }
    }
}
