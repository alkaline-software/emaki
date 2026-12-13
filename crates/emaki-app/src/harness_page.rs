//! The agents page's other half: the harnesses built on Pi the person
//! added (`emaki_core::harness`), a card each after Pi's, and the
//! page inside one, which is its fields. One being added is the same page
//! with nothing kept until Add is pressed.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};

use emaki_core::agents::Found;
use emaki_core::config::Config;
use emaki_core::harness::{self, Entry, Harness};
use emaki_core::model::AgentId;

use crate::agents_page::{Air, TILE};
use crate::fonts::Faced as _;
use crate::i18n::{t, tf};
use crate::workbench::{agent_color, agent_icon, swallow_click, Notice, Press, Workbench, CONTENT_W};

/// The page open on one being added: no harness has this id.
pub(crate) const NEW: &str = "pi:new";

/// The three fields, and what goes in them at the next draw.
pub(crate) struct Fields {
    pub name: Entity<InputState>,
    pub command: Entity<InputState>,
    pub sessions: Entity<InputState>,
    pub fill: Option<Entry>,
    /// The color of the one being added.
    pub accent: String,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let field = |window: &mut Window, cx: &mut Context<Workbench>| cx.new(|cx| InputState::new(window, cx));
        let it = Fields { name: field(window, cx), command: field(window, cx), sessions: field(window, cx), fill: None, accent: String::new() };
        for input in [&it.name, &it.command, &it.sessions] {
            cx.subscribe_in(input, window, |this, _, ev: &InputEvent, _, cx| match ev {
                // Kept once the field is left or Return pressed: a
                // command half typed starts nothing.
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.harness_keep(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
            .detach();
        }
        it
    }
}

impl Workbench {
    /// The harness whose page is open, or is being added.
    fn harness_open(&self) -> Option<&'static str> {
        self.agent_open.filter(|id| *id == NEW || Harness::of(id).is_some_and(|h| h != Harness::PI))
    }

    pub(crate) fn harness_page_open(&self) -> bool {
        self.harness_open().is_some()
    }

    fn harness_entry(&self, id: &str) -> Entry {
        if id == NEW {
            return Entry { command: "pi".into(), accent: self.harness_fields.accent.clone(), ..Default::default() };
        }
        harness::added().into_iter().find(|e| e.id == id).unwrap_or_default()
    }

    pub(crate) fn show_harness(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if id == NEW {
            // The next color none of them wears.
            let worn: Vec<String> = harness::added().into_iter().map(|e| e.accent).collect();
            let free = crate::look::ACCENTS.iter().find(|a| !worn.iter().any(|w| w == a.key)).unwrap_or(&crate::look::ACCENTS[0]);
            self.harness_fields.accent = free.key.into();
        }
        self.harness_fields.fill = Some(self.harness_entry(id));
        self.show_agents(Some(id), cx);
    }

    /// What the fields are to hold, put there by a draw, which has the
    /// window; and what a sessions folder left empty is.
    pub(crate) fn harness_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.harness_fields.fill.take() else { return };
        for (input, value) in [(&self.harness_fields.name, e.name), (&self.harness_fields.command, e.command), (&self.harness_fields.sessions, e.sessions)] {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        }
    }

    /// The entry as the fields have it.
    fn harness_typed(&self, cx: &App) -> Entry {
        let read = |i: &Entity<InputState>| i.read(cx).value().trim().to_string();
        let f = &self.harness_fields;
        Entry { name: read(&f.name), command: read(&f.command), sessions: read(&f.sessions), ..self.harness_entry(self.harness_open().unwrap_or(NEW)) }
    }

    /// The open one's fields kept, where they changed and still say what
    /// it is called and what starts it.
    fn harness_keep(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.harness_open().filter(|id| *id != NEW && self.harness_fields.fill.is_none()) else { return };
        let typed = self.harness_typed(cx);
        if typed.name.is_empty() || typed.command.is_empty() || typed == self.harness_entry(id) {
            return;
        }
        let mut list = harness::added();
        if let Some(e) = list.iter_mut().find(|e| e.id == id) {
            *e = typed;
        }
        self.harness_set(list, cx);
    }

    fn harness_color(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.harness_fields.accent = key.into();
        if let Some(id) = self.harness_open().filter(|id| *id != NEW) {
            let mut list = harness::added();
            if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                e.accent = key.into();
            }
            self.harness_set(list, cx);
        }
        cx.notify();
    }

    pub(crate) fn harness_add(&mut self, cx: &mut Context<Self>) {
        let mut e = self.harness_typed(cx);
        if e.name.is_empty() || e.command.is_empty() || !harness::room() {
            return;
        }
        let mut list = harness::added();
        e.id = harness::new_id(&e.name, &list);
        let Some(h) = Harness::of(&e.id) else { return };
        list.push(e);
        // In sight when the person goes back to the cards: Pi is before it.
        self.agents_lanes[1].show(list.len());
        self.harness_set(list, cx);
        self.agent_open = Some(h.id());
        self.save_ui(true);
    }

    /// Off the list. Its sessions stay where they are, and adding it again
    /// under its name brings them back.
    pub(crate) fn harness_remove(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let list: Vec<Entry> = harness::added().into_iter().filter(|e| e.id != id).collect();
        if self.new_agent.as_str() == id {
            self.new_agent = AgentId::Pi(Harness::PI);
        }
        if self.settings_agent.as_str() == id {
            self.settings_agent = AgentId::Pi(Harness::PI);
        }
        // Its sessions leave the window with it: their tabs, and what
        // runs of them.
        let its = format!("{id}:");
        for sid in self.refs.iter().filter(|r| r.agent.as_str() == id).map(|r| r.session_id.clone()).collect::<Vec<_>>() {
            self.hub.stop_terminal(&sid);
        }
        self.tabs.retain(|t| !t.starts_with(&its));
        self.begun.retain(|d| d.agent.as_str() != id);
        self.last_session = self.last_session.take().filter(|k| !k.starts_with(&its));
        if self.selected.as_ref().is_some_and(|k| k.starts_with(&its)) {
            self.selected = None;
            self.detail = None;
        }
        self.harness_set(list, cx);
        self.show_agents(None, cx);
        self.save_ui(true);
    }

    /// The list changed: kept, its sessions looked for, and what each
    /// offers asked again.
    fn harness_set(&mut self, list: Vec<Entry>, cx: &mut Context<Self>) {
        harness::set(list.clone());
        self.cfg.harnesses = list.clone();
        if let Err(e) = Config::edit(move |c| c.harnesses = list) {
            self.notice = Some(Notice::error(tf("could not save settings: {e}", &[("e", &e)])));
        }
        self.hub.harnesses_changed();
        self.look_for_agents(cx);
        cx.notify();
    }

    /// The person's own, after Pi in its lane: a card each, then the place
    /// to add one while there is room (`harness::MOST`).
    pub(crate) fn harness_cards(&self, w: f32, air: Air, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards: Vec<AnyElement> = harness::added().iter().filter_map(|e| Some(self.harness_card(Harness::of(&e.id)?, e, w, air, cx))).collect();
        if harness::room() {
            let (hover, ink) = (cx.theme().muted.opacity(0.5), cx.theme().foreground);
            let add = self.ghost_card("harness-new", "icons/plus.svg", t("Add Agent"), true, w, cx).cursor_pointer().hover(move |s| s.bg(hover).text_color(ink)).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.show_harness(NEW, cx);
            }));
            cards.push(add.into_any_element());
        }
        cards
    }

    fn harness_card(&self, h: Harness, e: &Entry, w: f32, air: Air, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let agent = AgentId::Pi(h);
        let ink = agent_color(agent, &theme);
        let n = self.refs.iter().filter(|r| r.agent == agent).count();
        let found = self.agent_found(h.id()).map(Found::installed);
        let program = match found {
            Some(false) => self.fact_in(false, t("Command not found"), theme.warning, None, ink, cx),
            Some(true) => self.agent_fact(true, t("Installed"), None, ink, cx),
            None => self.agent_fact(false, t("Looking…"), None, ink, cx),
        };
        let mut facts = vec![program];
        // One that is Pi with something added signs in as Pi does; where a
        // fork keeps its sign-in is the fork's own.
        if h.is_pi() {
            let signed = self.agent_found(Harness::PI.id()).is_some_and(|f| f.signed);
            facts.push(self.agent_fact(signed, if signed { t("Signed in") } else { t("No sign-in seen") }, None, ink, cx));
        }
        facts.push(self.sessions_fact(n, ink, cx));
        let id = h.id();
        let tile = self.tile_of(px(TILE), agent_icon(agent, px(TILE / 2.), ink), cx);
        let command = div().font_family(theme.mono_font_family.clone()).child(e.command.clone());
        self.lane_card(id, ink, w, air, tile, e.name.clone().into(), t("Built on Pi"), command, facts, cx).on_click(cx.listener(move |this, _, _, cx| this.show_harness(id, cx))).into_any_element()
    }

    /// The page inside one, or the one being added.
    pub(crate) fn harness_inside(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let display = crate::fonts::display_family(cx);
        let id = self.harness_open().unwrap_or(NEW);
        let new = id == NEW;
        let (kept, typed) = (self.harness_entry(id), self.harness_typed(cx));
        let shade = |key: &str| Rgba::try_from(crate::look::accent_hex(key, dark)).map(Hsla::from).unwrap_or(theme.primary);
        let ink = shade(&kept.accent);
        let ready = !typed.name.is_empty() && !typed.command.is_empty();

        let hover = theme.foreground;
        let title = if typed.name.is_empty() { t("New agent").to_string() } else { typed.name.clone() };
        let crumb = h_flex()
            .gap(px(6.))
            .items_center()
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(div().id("agents-up").cursor_pointer().hover(move |s| s.text_color(hover)).on_click(cx.listener(|this, _, _, cx| this.show_agents(None, cx))).child(t("Agents")))
            .child(Icon::new(IconName::ChevronRight).with_size(px(11.)))
            .child(div().min_w_0().truncate().child(title.clone()));
        let missing = !new && self.agent_found(id).is_some_and(|f| !f.installed());
        let head = h_flex()
            .gap(px(16.))
            .items_center()
            .child(self.tile_of(px(56.), agent_icon(AgentId::Pi(Harness::PI), px(28.), ink), cx))
            .child(div().flex_1().min_w_0().truncate().text_size(px(30.)).faced(display, cx).child(title));

        let well = if dark { theme.sidebar } else { theme.muted };
        let field = |id: &'static str, label: &'static str, hint: String, mono: bool, note: Option<AnyElement>, input: &Entity<InputState>, cx: &mut Context<Self>| {
            let empty = input.read(cx).value().is_empty();
            v_flex()
                .w_full()
                .gap(px(5.))
                .child(h_flex().gap(px(8.)).items_center().child(div().flex_1().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(label)).children(note))
                .child(
                    div()
                        .id(id)
                        .relative()
                        .track_focus(&input.read(cx).focus_handle(cx))
                        .h(px(34.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(well)
                        .text_size(px(13.))
                        .when(mono, |d| d.font_family(theme.mono_font_family.clone()).text_size(px(12.5)))
                        // Drawn here and not as the field's own, which is
                        // set once: it follows the command.
                        .when(empty && !hint.is_empty(), |d| d.child(div().absolute().left(px(10.)).right(px(10.)).truncate().text_color(theme.muted_foreground.opacity(0.7)).child(hint)))
                        .child(Input::new(input).appearance(false).bordered(false).px(px(0.)).on_secondary_click(self.input_menu(input, false, cx))),
                )
        };
        let ring = if dark { theme.sidebar } else { theme.popover };
        let colors = v_flex().gap(px(8.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(t("Color"))).child(h_flex().gap(px(12.)).children(crate::look::ACCENTS.iter().map(|a| {
            let (key, name, active) = (a.key, t(a.name), crate::look::accent(&kept.accent).key == a.key);
            div()
                .id(SharedString::from(format!("harness-color-{key}")))
                .group("accent")
                .size(px(24.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(shade(key))
                .managed_tooltip(move |window, cx| crate::workbench::tip(name, window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.harness_color(key, cx)))
                .child(div().size(px(16.)).rounded_full().border_2().border_color(if active { ring } else { ring.opacity(0.) }).when(!active, |d| d.group_hover("accent", |s| s.border_color(ring.opacity(0.55)))))
        })));
        // Where its sessions are when the field says nothing, by the
        // command as it stands.
        let place = harness::sessions_for(&Entry { sessions: String::new(), id: if new { harness::new_id(&typed.name, &harness::added()) } else { id.to_string() }, ..typed.clone() });
        let not_found = missing.then(|| div().text_size(px(12.)).text_color(theme.warning).child(t("Command not found")).into_any_element());
        let card = v_flex()
            .w_full()
            .p(px(20.))
            .gap(px(16.))
            .rounded(px(14.))
            .border_1()
            .border_color(theme.border)
            .bg(if dark { theme.muted.opacity(0.35) } else { theme.popover })
            .child(field("harness-name", t("Name"), String::new(), false, None, &self.harness_fields.name, cx))
            .child(field("harness-command", t("Command"), "pi --extension ~/my-agent".into(), true, not_found, &self.harness_fields.command, cx))
            .child(field("harness-sessions", t("Sessions folder"), crate::agents_page::tilde(&place.to_string_lossy()), true, None, &self.harness_fields.sessions, cx))
            .child(colors);
        let foot = if new {
            h_flex().justify_end().child(crate::workbench::choice_pill("harness-keep", "icons/plus.svg", t("Add Agent"), Press::Primary, !ready, &theme).when(ready, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.harness_add(cx);
                }))
            }))
        } else {
            h_flex().justify_end().child(crate::branches::small_pill("harness-remove", "icons/trash.svg", t("Remove"), Press::Danger, false, &theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.harness_remove(id, cx);
            })))
        };
        let n = self.refs.iter().filter(|r| r.agent.as_str() == id).count();
        let kept = Harness::of(id).filter(|_| n > 0).map(|h| self.sessions_row(AgentId::Pi(h), n, ink, cx));
        v_flex().w_full().max_w(CONTENT_W).pt(px(20.)).pb(px(40.)).gap(px(16.)).child(crumb).child(head).child(card).children(kept).child(foot)
    }
}
