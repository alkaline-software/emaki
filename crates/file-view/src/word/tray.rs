//! The panel at the pages' right, for a list that is worked through while the document is: the
//! drawings there are (Selection Pane), what the accessibility check found, the words that mean the
//! same. One at a time, each under its name, and its tool or its cross puts it away.

use gpui_component::Icon;

use super::*;
use crate::naming::{Naming, Over};
use crate::office_ui::{button, icon_w, strip_button, Lit};
use crate::widgets::{row_button, swallow_click, Glide, Lights as _, FOLD_ANIM};

/// What it lists.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Lists {
    Things,
    People,
    Changes,
}

pub(super) struct Tray {
    on: Option<Lists>,
    /// What it had, while it is on its way out.
    had: Option<Lists>,
    out: Glide,
    scroll: ScrollHandle,
    /// The line whose name is being written over, by its key.
    named: Option<Naming<SharedString>>,
}

impl Default for Tray {
    fn default() -> Self {
        Tray { on: None, had: None, out: Glide::rest(0., FOLD_ANIM), scroll: ScrollHandle::new(), named: None }
    }
}

/// How wide it stands, and the least the pages keep.
const WIDE: f32 = 264.;
const LEAST: f32 = 300.;

/// One line of a list: what a press on it does is told by its key.
pub(super) struct Line {
    pub(super) key: SharedString,
    pub(super) icon: &'static str,
    pub(super) words: SharedString,
    /// A second line, for what the first does not say.
    pub(super) under: SharedString,
    pub(super) on: bool,
    pub(super) pale: bool,
    /// Buttons at its end: a key, an icon and its name.
    pub(super) acts: Vec<(&'static str, &'static str, &'static str)>,
}

impl Line {
    pub(super) fn new(key: impl Into<SharedString>, icon: &'static str, words: impl Into<SharedString>) -> Self {
        Line { key: key.into(), icon, words: words.into(), under: "".into(), on: false, pale: false, acts: Vec::new() }
    }
}

/// What a list holds: lines, and names over some of them.
pub(super) enum Held {
    Head(SharedString),
    Line(Line),
}

impl Tray {
    pub(super) fn takes(&self) -> f32 {
        (WIDE * self.out.now()).round()
    }

    pub(super) fn shows(&self, what: &Lists) -> bool {
        self.on.as_ref() == Some(what)
    }

    pub(super) fn scroller(&self) -> Option<ScrollHandle> {
        self.on.as_ref().map(|_| self.scroll.clone())
    }
}

impl WordPane {
    /// Out with a list, or away where it is the one out.
    pub(super) fn turn_tray(&mut self, what: Lists, cx: &mut Context<Self>) {
        let on = if self.tray.shows(&what) { None } else { Some(what) };
        self.set_tray(on, cx);
    }

    pub(super) fn set_tray(&mut self, on: Option<Lists>, cx: &mut Context<Self>) {
        if on.is_some() {
            self.tray.scroll.set_offset(point(px(0.), px(0.)));
        }
        self.tray.named = None;
        self.tray.had = on.clone().or(self.tray.on.take());
        self.tray.out.head(f32::from(on.is_some()));
        self.tray.on = on;
        cx.notify();
    }

    fn tray_name(&self, of: &Lists) -> &'static str {
        match of {
            Lists::Things => phrase("Selection Pane"),
            Lists::People => phrase("Recipients"),
            Lists::Changes => phrase("Revisions"),
        }
    }

    pub(super) fn render_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let wide = self.tray.takes();
        if wide <= 0. {
            self.tray.had = None;
            return None;
        }
        if !self.tray.out.done() {
            window.request_animation_frame();
        }
        let what = self.tray.on.clone().or(self.tray.had.clone())?;
        let name = t(self.tray_name(&what));
        let held = match &what {
            Lists::Things => self.things_listed(),
            Lists::People => self.people_listed(),
            Lists::Changes => self.changes_listed(),
        };
        let theme = cx.theme().clone();
        let lines = held.into_iter().enumerate().map(|(ix, held)| match held {
            Held::Head(words) => div().px(px(8.)).pt(px(if ix == 0 { 2. } else { 10. })).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(words).into_any_element(),
            Held::Line(line) => self.tray_line(ix, line, &theme, cx),
        });
        let lines: Vec<_> = lines.collect();
        let body = v_flex()
            .w(px(WIDE))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.muted.opacity(0.25))
            .child(
                h_flex().flex_shrink_0().pl(px(16.)).pr(px(8.)).pt(px(8.)).pb(px(2.)).items_center().child(div().flex_1().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(
                    strip_button("word-tray-close", "icons/close.svg", t("Close"), Lit::Off, true, &theme).on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        window.focus(&this.focus, cx);
                        this.set_tray(None, cx);
                    })),
                ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("word-tray-list").size_full().overflow_y_scroll().track_scroll(&self.tray.scroll).p(px(8.)).child(v_flex().gap(px(1.)).children(lines)))
                    .vertical_scrollbar(&self.tray.scroll),
            );
        let there = div().h_full().flex_shrink_0().w(px(wide)).overflow_hidden().child(body);
        let there = if self.tray_fits() { there } else { there.absolute().top_0().right_0().bottom_0().bg(theme.background).shadow(crate::widgets::float_shadow(&theme)).occlude() };
        Some(there.into_any_element())
    }

    /// The name of a line written over where it stands.
    pub(super) fn name_line(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(words) = self.things_listed().into_iter().find_map(|h| match h {
            Held::Line(l) if l.key == *key => Some(l.words),
            _ => None,
        }) else {
            return;
        };
        self.tray.named = Some(Naming::begin(key.to_string().into(), &words, Self::line_named, window, cx));
        cx.notify();
    }

    fn line_named(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.tray.named.take() else { return };
        if over != Over::Left {
            window.focus(&self.focus, cx);
        }
        let name = naming.typed(cx).trim().to_string();
        let was = self.things_listed().into_iter().any(|h| matches!(h, Held::Line(l) if l.key == naming.of && l.words.as_ref() == name));
        if over != Over::Undone && !name.is_empty() && !was {
            self.thing_named(&naming.of, &name, cx);
        }
        cx.notify();
    }

    fn tray_line(&self, ix: usize, line: Line, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let light = format!("word-tray-{}", line.key);
        let (key, double) = (line.key.clone(), line.key.clone());
        let ink = if line.pale { theme.muted_foreground.opacity(0.6) } else { theme.foreground };
        let acts = line.acts.into_iter().map(|(act, icon, words)| {
            let key = line.key.clone();
            row_button(format!("word-tray-{key}-{act}"), icon, t(words), (button(), icon_w()), true, theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                window.focus(&this.focus, cx);
                this.tray_act(&key, act, window, cx);
            }))
        });
        // A button takes none of the row's air, so a row that has one is as tall as a row that has none.
        const AIR: f32 = 5.;
        let acts: Vec<_> = acts.map(|act| act.my(px(2. - AIR))).collect();
        h_flex()
            .id(("word-tray-line", ix))
            .relative()
            .min_h(px(button() + 4.))
            .py(px(AIR))
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(8.))
            .items_center()
            .cursor_pointer()
            .child(crate::look::row_plate(7., (false, false)).lights_or(light, line.on, theme.foreground.opacity(0.06), theme.primary.opacity(0.12)))
            .child(Icon::default().path(line.icon).with_size(px(15.)).text_color(if line.on { theme.link } else { theme.muted_foreground }))
            .child(v_flex().flex_1().min_w_0().child(match self.tray.named.as_ref().filter(|n| n.of == line.key) {
                Some(naming) => div().flex().text_size(px(12.5)).text_color(ink).child(naming.draw(false, Self::line_named, cx)),
                None => div().truncate().text_size(px(12.5)).text_color(ink).child(line.words),
            }).when(!line.under.is_empty(), |d| d.child(div().text_size(px(11.5)).line_height(px(15.)).text_color(theme.muted_foreground).child(line.under))))
            .children(acts)
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                swallow_click(window, cx);
                window.focus(&this.focus, cx);
                let act = if e.click_count() == 2 { "twice" } else if e.modifiers().shift || e.modifiers().secondary(cx) { "more" } else { "" };
                this.tray_act(if act == "twice" { &double } else { &key }, act, window, cx);
            }))
            .into_any_element()
    }

    /// A line of the list out pressed, or a button at its end.
    fn tray_act(&mut self, key: &str, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.tray.on {
            Some(Lists::Things) => self.thing_act(key, act, window, cx),
            Some(Lists::People) => self.person_act(key, act, window, cx),
            Some(Lists::Changes) => self.change_act(key, act, cx),
            None => {}
        }
    }

    /// Whether the panel has room beside the pages; in a narrow window it stands over them.
    fn tray_fits(&self) -> bool {
        self.sheet.0 - WIDE - self.side.panel.takes() >= LEAST
    }

    /// How much of the pages' room it takes.
    pub(super) fn tray_room(&self) -> f32 {
        if self.tray_fits() { self.tray.takes() } else { 0. }
    }
}
