//! What went wrong, said where the person is. A session has a row for it under
//! its composer (`docs/composer.md`, Notices); the settings and every page with
//! no composer have none, and there it stands over the page's foot for as long.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

use super::{float_shadow, Notice, Page, Workbench};
use crate::i18n::tf;

impl Workbench {
    /// Whether something the person chose was written down: what was not is
    /// said, since it holds only until Emaki quits.
    pub(crate) fn kept(&mut self, done: Result<(), impl std::fmt::Display>) {
        if let Err(e) = done {
            self.notice = Some(Notice::error(tf("The settings could not be written: {e}", &[("e", &e)])));
        }
    }

    /// What the system would not take.
    pub(crate) fn say_refused(&mut self, what: crate::sys::Refused, cx: &mut Context<Self>) {
        self.notice = Some(Notice::error(match &what {
            crate::sys::Refused::NoApp(what) => tf("No app on this computer opens {what}", &[("what", what)]),
            crate::sys::Refused::Gone(path) => tf("There is no file at {path}", &[("path", path)]),
        }));
        cx.notify();
    }

    /// Something a file says, over the file where it shows.
    pub(crate) fn file_says(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.notice = Some(notice.of_file());
        cx.notify();
    }

    /// Whether what is said is said over the file: the row under the composer
    /// is out of sight beside an enlarged file and an agent's own screen, and
    /// too short for why a file was not saved.
    pub(crate) fn notice_on_file(&self) -> bool {
        self.notice.as_ref().is_some_and(|n| n.of_file) && self.file_pane_shown()
    }

    /// A press on it: what was made is shown in its folder, and it goes.
    pub(crate) fn notice_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::swallow_click(window, cx);
        if let Some(file) = self.notice.take().and_then(|n| n.made) {
            crate::sys::reveal_path(&file);
        }
        cx.notify();
    }

    /// The words of a notice that stands over a page.
    fn notice_pill(&self, n: &Notice, cx: &App) -> Div {
        let theme = cx.theme();
        let (icon, ink) = if n.error { ("icons/triangle-alert.svg", theme.danger) } else { ("icons/info.svg", theme.link) };
        h_flex()
            .max_w(relative(0.86))
            .min_h(px(32.))
            .px(px(14.))
            .py(px(6.))
            .gap(px(8.))
            .rounded(px(16.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(theme))
            .child(Icon::default().path(icon).with_size(px(14.)).flex_shrink_0().text_color(ink))
            .child(div().min_w_0().text_size(px(12.5)).line_height(px(18.)).text_color(theme.popover_foreground).text_ellipsis().line_clamp(3).child(SharedString::from(n.text.clone())))
    }

    /// What the file said, at its pane's foot, over a workbook's row of sheets:
    /// at the head it lay on the find.
    pub(crate) fn notice_in_pane(&self, cx: &mut Context<Self>) -> Leaving {
        let said = self.notice.as_ref().filter(|_| self.notice_on_file()).map(|n| {
            let pill = self.notice_pill(n, cx).id("file-notice").cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.notice_pressed(window, cx)));
            div().absolute().bottom(px(44.)).left_0().right_0().flex().justify_center().child(pill)
        });
        super::sheet("file-notice", said)
    }

    /// The notice over the foot of what is drawn: in the settings while they
    /// are in front, what did not go alone, and in the window where no row for
    /// one is in sight: a page with no composer, an enlarged file, an agent's
    /// own screen. It takes no room and no press.
    pub(super) fn notice_over(&self, in_settings: bool, window: &Window, cx: &App) -> Leaving {
        let no_row = self.page != Page::Session || self.cli_layout || self.file_big && self.file_pane_shown();
        let here = |n: &&Notice| if in_settings { n.error && (window.is_window_active() || crate::sys::scripted()) } else { no_row && !self.notice_on_file() };
        let said = self.notice.as_ref().filter(here).map(|n| {
            div()
                .absolute()
                // The settings' last card ends 48 points over their foot.
                .bottom(px(if in_settings { 8. } else { 18. }))
                .right_0()
                .map(|d| d.left(if in_settings { super::settings::SETTINGS_RAIL_W } else { self.content_left() }))
                .flex()
                .justify_center()
                .child(self.notice_pill(n, cx))
        });
        super::sheet(if in_settings { "settings-notice" } else { "page-notice" }, said)
    }
}
