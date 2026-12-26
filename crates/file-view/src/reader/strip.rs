//! Which page a PDF is at and how large it is, at the right end of the
//! tools' row. What is done to its pages is in `pane/bar.rs`.

use super::*;

use crate::shortcuts::keyed;
use crate::widgets::swallow_click;

use crate::office_ui::{divider, page_box, view_one, view_row, view_w, zoom_parts};

impl Reader {
    /// The page read now in its field, unless another is being typed there.
    pub(super) fn page_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.page_input.read(cx);
        self.asking.set(input.focus_handle(cx).is_focused(window));
        if self.asking.get() || !self.is_open() {
            return;
        }
        let now = (self.page_now() + 1).to_string();
        if input.value().as_ref() != now.as_str() {
            self.page_input.update(cx, |s, cx| s.set_value(now, window, cx));
        }
    }

    /// ⌥⌘G: the keyboard in the page's field.
    pub(super) fn ask_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking.set(true);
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
        let field = |here_too: bool| if live && here_too { gpui_component::input::Input::new(&self.page_input).appearance(false).bordered(false).px(px(0.)).into_any_element() } else { div().child(if live { (self.page_now() + 1).to_string() } else { "–".into() }).into_any_element() };
        let page = page_box("pdf-page-field", field(share >= 0.), total, live, keyed(t("Go to Page"), "pdf-go").into(), cx).track_focus(&focus).on_mouse_down(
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
        // Its number is typed in the same place.
        let writing = self.asking.get();
        let one = view_one("pdf-view", Some((field(share < 0. && writing), total)), self.fit.words(self.layout.usual, crate::i18n::phrase("Whole Page")), live, &self.anchors, cx).when(share < 0. && writing, |d| d.track_focus(&focus)).when(live && !writing, |d| {
            d.on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                let items = vec![(t("Go to Page"), MenuDo::Read(ReadDo::Ask, false)), ("", MenuDo::Rule), (t("Zoom In"), MenuDo::Read(ReadDo::Closer(true), false)), (t("Zoom Out"), MenuDo::Read(ReadDo::Closer(false), false)), ("", MenuDo::Rule)];
                this.drop_view("pdf-view", items, cx);
            }))
        });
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
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.drop_view("pdf-percent", Vec::new(), cx);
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
        view_row(parts, Some(one.into_any_element()), view_w(Some(total), share, cx), share).into_any_element()
    }

    /// The sizes there are, under the control that says which it is, after
    /// what else that one stands for.
    fn drop_view(&self, at: &'static str, mut items: Vec<(&'static str, MenuDo)>, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(at).copied() else { return };
        items.extend(self.sizes_offered());
        cx.emit(ReaderEvent::Menu(point(under.left(), under.bottom() + px(4.)), items));
    }

    /// How wide `view_strip` stands.
    pub(crate) fn view_wide(&self, share: f32, cx: &App) -> f32 {
        view_w(Some(self.doc().map_or(0, |d| d.len())), share, cx)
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
