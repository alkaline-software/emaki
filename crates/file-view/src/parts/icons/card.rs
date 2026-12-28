//! The card icons are chosen in: what is typed over them, their groups at
//! the left, and the icons, of which several can be taken at once.

use std::collections::HashSet;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon as Sign, Sizable as _, Theme};

use super::{all, found, named, Icon, Look, GROUPS};
use crate::i18n::{count, phrase, t};
use crate::parts::card::{self, Drops, Shell};
use crate::scroll::Scrollers;
use crate::widgets::{chosen, choice_pill, hover_layer, mix, swallow_click, tip, Lights as _, Motion, Press};

/// The icons to put in, in the order they were chosen.
pub struct IconsPicked {
    pub icons: Vec<(&'static Icon, Look)>,
}

pub struct IconsCard {
    shell: Shell,
    focus: FocusHandle,
    typed: Entity<InputState>,
    group: usize,
    look: Look,
    picked: Vec<(&'static str, Look)>,
    /// What shows, found once at each change.
    shown: Vec<&'static Icon>,
    /// The one the arrows are on, and how many stand side by side.
    lit: Option<usize>,
    across: usize,
    grid: UniformListScrollHandle,
    groups: ScrollHandle,
    motion: Motion,
    _typing: Subscription,
}

impl EventEmitter<IconsPicked> for IconsCard {}

impl Drops for IconsCard {
    fn shell(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

/// An icon's cell, and its drawing in it.
const CELL: f32 = 48.;
const DRAWN: f32 = 26.;
const GAP: f32 = 2.;
const WIDE: f32 = 620.;
const TALL: f32 = 430.;

impl IconsCard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx));
        let _typing = cx.subscribe_in(&typed, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => this.find(cx),
            InputEvent::PressEnter { .. } => this.done(window, cx),
            _ => {}
        });
        IconsCard { shell: Shell::default(), focus: cx.focus_handle(), typed, group: 0, look: Look::Lines, picked: Vec::new(), shown: Vec::new(), lit: None, across: 1, grid: UniformListScrollHandle::new(), groups: ScrollHandle::new(), motion: Motion::default(), _typing }
    }

    pub fn is_out(&self) -> bool {
        self.shell.is_out()
    }

    /// Drops it from under a tool, or puts it away.
    pub fn open(&mut self, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !card::drop_card(self, under, window, cx) {
            return;
        }
        self.picked.clear();
        self.typed.update(cx, |s, cx| {
            s.set_placeholder(t("Search Icons"), window, cx);
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.find(cx);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        card::put_away(self, window, cx);
    }

    /// Said to the window's router as it is drawn: nothing under it scrolls.
    pub fn name(&self, scrollers: &Scrollers) {
        if self.is_out() {
            scrollers.name_over(&self.grid.0.borrow().base_handle);
            scrollers.name_over(&self.groups);
        }
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed.read(cx).value().to_string();
        self.shown = found(&typed, Some(GROUPS[self.group].0));
        self.shown.retain(|i| i.has(self.look));
        self.lit = None;
        self.grid.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn turn(&mut self, name: &'static str, cx: &mut Context<Self>) {
        let one = (name, self.look);
        match self.picked.iter().position(|p| *p == one) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(one),
        }
        cx.notify();
    }

    /// The arrows go among the icons, left and right once nothing is typed for them to go in. Space takes the one they are on beside those taken, and Return puts them in.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        if m.platform || m.control || m.alt || m.function || self.shown.is_empty() {
            return;
        }
        let (last, across) = (self.shown.len() - 1, self.across);
        let blank = self.typed.read(cx).value().is_empty();
        let to = match (e.keystroke.key.as_str(), self.lit) {
            ("down", None) => 0,
            ("right", None) if blank => 0,
            ("down", Some(at)) => (at + across).min(last),
            ("up", Some(at)) => at.saturating_sub(across),
            ("left", Some(at)) => at.saturating_sub(1),
            ("right", Some(at)) => (at + 1).min(last),
            ("space", Some(at)) => {
                self.turn(self.shown[at].name, cx);
                at
            }
            ("enter", Some(at)) => {
                if self.picked.is_empty() {
                    self.turn(self.shown[at].name, cx);
                }
                self.done(window, cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        self.lit = Some(to);
        self.grid.scroll_to_item(to / across, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let icons: Vec<_> = self.picked.drain(..).filter_map(|(name, look)| Some((named(name)?, look))).collect();
        if icons.is_empty() {
            return;
        }
        self.close(window, cx);
        cx.emit(IconsPicked { icons });
    }

    /// For a script: `find=heart`, `group=3`, `look=filled`, `pick=heart`, `done`.
    pub fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match what {
            "find" => self.typed.update(cx, |s, cx| s.set_value(with.to_string(), window, cx)),
            "group" => self.group = with.parse().unwrap_or(0).min(GROUPS.len() - 1),
            "look" => self.look = if with == "filled" { Look::Filled } else { Look::Lines },
            "pick" => match named(with) {
                Some(icon) => self.turn(icon.name, cx),
                None => return false,
            },
            "done" => self.done(window, cx),
            _ => return false,
        }
        self.find(cx);
        true
    }

    fn row(&self, ix: usize, across: usize, picked: &HashSet<&str>, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let look = self.look;
        let from = ix * across;
        let missing = across - self.shown.len().saturating_sub(from).min(across);
        // Over the whole width, and those of a short last row under those over them.
        h_flex().w_full().h(px(CELL + GAP)).justify_between().children(self.shown.iter().enumerate().skip(from).take(across).map(|(at, icon)| {
            let (name, said) = (icon.name, icon.said());
            let light = format!("part-icon-{name}");
            let on = chosen(&light, picked.contains(name));
            let ground = theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 });
            div()
                .id(SharedString::from(light.clone()))
                .relative()
                .size(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .bg(mix(theme.foreground.opacity(0.07 * if self.lit == Some(at) { 1.6 } else { crate::widgets::lit(&light) }), ground, on))
                .child(hover_layer(light))
                .child(svg().data(icon.svg(look).as_bytes()).size(px(DRAWN)).text_color(theme.foreground))
                .when(on > 0., |d| {
                    d.child(div().absolute().top(px(3.)).right(px(3.)).size(px(14.)).rounded_full().opacity(on).bg(theme.primary).flex().items_center().justify_center().child(Sign::default().path("icons/check.svg").with_size(px(10.)).text_color(theme.primary_foreground)))
                })
                .managed_tooltip(move |window, cx| tip(said.clone(), window, cx))
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    swallow_click(window, cx);
                    // A double press is that one and no other step.
                    if e.click_count() == 2 {
                        if !this.picked.iter().any(|p| p.0 == name) {
                            this.turn(name, cx);
                        }
                        return this.done(window, cx);
                    }
                    this.turn(name, cx)
                }))
        })).children((0..missing).map(|_| div().size(px(CELL))))
    }
}

impl Render for IconsCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if card::away(self) {
            return div().into_any_element();
        }
        if self.shell.is_out() && self.shown.is_empty() && all().is_empty() {
            return div().into_any_element();
        }
        let theme = cx.theme().clone();
        let wide = card::width(WIDE, window);
        let tall = card::height(self, TALL, 260., window);
        // Short of room the groups are their icons.
        let narrow = wide < 540.;
        let side = if narrow { 40. } else { 166. };
        let across = ((wide - side - 2. - 16. + GAP) / (CELL + GAP)).floor().max(1.) as usize;
        self.across = across;
        let searching = !self.typed.read(cx).value().trim().is_empty();
        let groups = v_flex().p(px(6.)).children(GROUPS.iter().enumerate().map(|(at, (key, sign, words))| {
            let id = format!("part-icons-{key}");
            let on = chosen(&id, at == self.group && !searching);
            let ink = mix(theme.muted_foreground, theme.link, on);
            h_flex()
                .id(SharedString::from(id.clone()))
                .h(px(27.))
                .px(px(if narrow { 6. } else { 8. }))
                .gap(px(7.))
                .rounded(px(6.))
                .cursor_pointer()
                .lights_or(id, at == self.group && !searching, theme.foreground.opacity(0.07), theme.primary.opacity(if theme.mode.is_dark() { 0.24 } else { 0.14 }))
                .children(named(sign).map(|i| svg().data(i.svg(Look::Lines).as_bytes()).flex_shrink_0().size(px(15.)).text_color(ink)))
                .when(!narrow, |d| d.child(div().flex_1().min_w_0().truncate().child(t(words))))
                .when(narrow, |d| d.managed_tooltip(move |window, cx| tip(t(words), window, cx)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.group = at;
                    this.typed.update(cx, |s, cx| s.set_value("", window, cx));
                    this.find(cx);
                }))
        }));
        let picked: HashSet<&'static str> = self.picked.iter().filter(|p| p.1 == self.look).map(|p| p.0).collect();
        let grid = uniform_list(
            "part-icons",
            self.shown.len().div_ceil(across),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme().clone();
                range.map(|ix| this.row(ix, across, &picked, &theme, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.grid)
        .size_full();
        let looks = self.motion.segmented(
            "part-icons-look",
            vec![("lines", "icons/pencil.svg", t(phrase("Lines|icons")).into()), ("filled", "icons/shapes.svg", t(phrase("Filled|icons")).into())],
            if self.look == Look::Lines { "lines" } else { "filled" },
            false,
            std::rc::Rc::new(|this: &mut Self, to, _, cx| {
                this.look = if to == "filled" { Look::Filled } else { Look::Lines };
                this.find(cx);
            }),
            cx,
        );
        let n = self.picked.len();
        let head = h_flex()
            .p(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().min_w_0().h(px(28.)).flex().items_center().rounded(px(6.)).bg(gpui_component::input::ground(&theme)).child(Input::new(&self.typed).appearance(false).bordered(false)))
            .child(looks);
        let foot = h_flex()
            .p(px(8.))
            .gap(px(8.))
            .border_t_1()
            .border_color(theme.border)
            .child(div().flex_1().pl(px(6.)).text_size(px(12.)).text_color(theme.muted_foreground).when(n > 0, |d| d.child(count(n, "{n} selected", "{n} selected"))))
            .child(choice_pill("part-icons-close", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.close(window, cx)
            })))
            .child(choice_pill("part-icons-insert", "icons/insert.svg", t("Insert"), Press::Primary, n == 0, &theme).when(n > 0, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.done(window, cx)
                }))
            }));
        // The groups end at a whole one, between the head and the foot.
        const ENDS: f32 = 45. + 44. + 6.;
        let tall = ENDS + ((tall - ENDS) / 27.).floor() * 27.;
        // And so do the icons, a row of which is as tall as it is.
        let seen = ((tall - ENDS - 2.) / (CELL + GAP)).floor().max(1.) * (CELL + GAP);
        let body = v_flex().w(px(wide)).h(px(tall)).capture_key_down(cx.listener(Self::key)).child(head).child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_start()
                .child(div().relative().w(px(side)).h_full().flex_shrink_0().border_r_1().border_color(theme.border).child(div().id("part-icon-groups").size_full().overflow_y_scroll().track_scroll(&self.groups).child(groups)).flashing_scrollbar(&self.groups))
                .child(div().relative().flex_1().min_w_0().h_full().p(px(8.)).pb_0().child(div().w_full().h(px(seen)).child(grid)).flashing_scrollbar(&self.grid.0.borrow().base_handle)),
        ).child(foot);
        let focus = self.focus.clone();
        card::render(self, &focus, body, window, cx)
    }
}
