//! The agents page's other half: the harnesses built on Pi the person
//! added (`emaki_core::harness`), a card each after Pi's, and the
//! page inside one, which is its fields. One being added is the same page
//! with nothing kept until Add is pressed. One built here is a folder
//! (`emaki_core::workshop`): the page that begins one asks what it should
//! do and how it is told that it is done, and hands that to a coding agent
//! in a session of its own, with the guide. Pi's page leads there, and
//! shows the guide (`docs/agents.md`, Building one).

use file_view::widgets::{hover_layer, Lights as _};
use crate::look::{light, toward, under};
use std::path::Path;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};

use emaki_core::agents::Found;
use emaki_core::config::Config;
use emaki_core::harness::{self, Entry, Harness};
use emaki_core::model::AgentId;
use emaki_core::workshop;

use crate::agents_page::{Air, TILE};
use crate::fonts::Faced as _;
use crate::i18n::{t, tf};
use crate::workbench::{agent_color, agent_icon, swallow_click, Notice, Press, Workbench, CONTENT_W};

/// The page open on one being added: no harness has this id.
pub(crate) const NEW: &str = "pi:new";

/// The page that shows the guide to building one.
pub(crate) const GUIDE: &str = "pi:guide";

/// The fields, and what goes in them at the next draw.
pub(crate) struct Fields {
    pub name: Entity<InputState>,
    pub command: Entity<InputState>,
    pub sessions: Entity<InputState>,
    /// Of one built here: what it does in a line, and its model.
    pub about: Entity<InputState>,
    pub model: Entity<InputState>,
    /// Of one to be built: what it should do, and how it is told that it
    /// is done.
    pub goal: Entity<TextareaState>,
    pub done: Entity<TextareaState>,
    pub fill: Option<Entry>,
    /// The name, the goal and the rest of one to be built, from a script.
    pub want: Option<(String, String, String)>,
    /// How one is added: `build` or `command`.
    pub way: &'static str,
    /// Who builds it; none for the first there is.
    pub builder: Option<AgentId>,
    /// The color of the one being added.
    pub accent: String,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let field = |window: &mut Window, cx: &mut Context<Workbench>| cx.new(|cx| InputState::new(window, cx));
        let long = |window: &mut Window, cx: &mut Context<Workbench>| cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8));
        let it = Fields {
            name: field(window, cx),
            command: field(window, cx),
            sessions: field(window, cx),
            about: field(window, cx),
            model: field(window, cx),
            goal: long(window, cx),
            done: long(window, cx),
            fill: None,
            want: None,
            way: "build",
            builder: None,
            accent: String::new(),
        };
        for input in [&it.goal, &it.done] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        for input in [&it.name, &it.command, &it.sessions, &it.about, &it.model] {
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
            self.harness_fields.want = Some(Default::default());
        }
        self.harness_fields.fill = Some(self.harness_entry(id));
        self.show_agents(Some(id), cx);
    }

    /// What the fields are to hold, put there by a draw, which has the
    /// window; and what a sessions folder left empty is.
    pub(crate) fn harness_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.harness_fields.fill.take() {
            let model = e.dir.as_deref().and_then(workshop::card).map(|c| c.model).unwrap_or_default();
            let f = &self.harness_fields;
            for (input, value) in [(&f.name, e.name), (&f.command, e.command), (&f.sessions, e.sessions), (&f.about, e.about), (&f.model, model)] {
                // One that says it already keeps its caret.
                if input.read(cx).value() != value {
                    input.update(cx, |s, cx| s.set_value(value, window, cx));
                }
            }
        }
        if let Some((name, goal, done)) = self.harness_fields.want.take() {
            if !name.is_empty() {
                self.harness_fields.name.update(cx, |s, cx| s.set_value(name, window, cx));
            }
            for (input, value) in [(&self.harness_fields.goal, goal), (&self.harness_fields.done, done)] {
                input.update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
        if let Some(say) = self.harness_build_due.take() {
            self.harness_build(say, window, cx);
        }
    }

    /// The entry as the fields have it.
    fn harness_typed(&self, cx: &App) -> Entry {
        let read = |i: &Entity<InputState>| i.read(cx).value().trim().to_string();
        let f = &self.harness_fields;
        let is = self.harness_entry(self.harness_open().unwrap_or(NEW));
        // What one built here is called and does is its own to change; how
        // it starts is its folder's.
        if is.dir.is_some() {
            return Entry { name: read(&f.name), about: read(&f.about), ..is };
        }
        Entry { name: read(&f.name), command: read(&f.command), sessions: read(&f.sessions), ..is }
    }

    /// The open one's fields kept, where they changed and still say what
    /// it is called and what starts it.
    fn harness_keep(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.harness_open().filter(|id| *id != NEW && self.harness_fields.fill.is_none()) else { return };
        let (typed, is) = (self.harness_typed(cx), self.harness_entry(id));
        if let Some(dir) = &is.dir {
            let model = self.harness_fields.model.read(cx).value().trim().to_string();
            return self.harness_card_edit(dir, move |card| {
                if !typed.name.is_empty() {
                    card.name = typed.name;
                }
                card.description = typed.about;
                card.model = model;
            }, cx);
        }
        if typed.name.is_empty() || typed.command.is_empty() || typed == is {
            return;
        }
        let mut list = harness::listed();
        if let Some(e) = list.iter_mut().find(|e| e.id == id) {
            *e = typed;
        }
        self.harness_set(list, cx);
    }

    /// What `agent.json` says of one built here, changed where it differs.
    fn harness_card_edit(&mut self, dir: &Path, change: impl FnOnce(&mut workshop::Card), cx: &mut Context<Self>) {
        let Some(was) = workshop::card(dir) else { return };
        let mut card = was.clone();
        change(&mut card);
        if card == was {
            return;
        }
        if let Err(e) = workshop::write_card(dir, &card) {
            self.notice = Some(Notice::error(tf("could not save settings: {e}", &[("e", &e)])));
        }
        harness::look();
        self.harness_changed(cx);
    }

    fn harness_color(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.harness_fields.accent = key.into();
        if let Some(id) = self.harness_open().filter(|id| *id != NEW) {
            if let Some(dir) = self.harness_entry(id).dir {
                return self.harness_card_edit(&dir, |card| card.accent = key.into(), cx);
            }
            let mut list = harness::listed();
            if let Some(e) = list.iter_mut().find(|e| e.id == id) {
                e.accent = key.into();
            }
            self.harness_set(list, cx);
        }
        cx.notify();
    }

    /// The coding agents on this computer that can build one, Claude Code
    /// first as everywhere.
    fn harness_builders(&self) -> Vec<AgentId> {
        emaki_core::agents::all().iter().filter(|a| self.agent_found(a.id).is_some_and(Found::installed)).filter_map(|a| a.reads).collect()
    }

    fn harness_builder(&self) -> Option<AgentId> {
        let there = self.harness_builders();
        self.harness_fields.builder.filter(|a| there.contains(a)).or(there.first().copied())
    }

    /// Start Building: the folder with what was said of it, which is an
    /// agent from then on, and a session in it with the builder, told what
    /// is wanted (`say`) in the window's language, so it answers in it.
    fn harness_build(&mut self, say: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(builder) = self.harness_builder() else { return };
        let read = |v: SharedString| v.trim().to_string();
        let f = &self.harness_fields;
        let wanted = workshop::Wanted { name: read(f.name.read(cx).value()), goal: read(f.goal.read(cx).value()), done: read(f.done.read(cx).value()), accent: f.accent.clone() };
        if wanted.name.is_empty() || wanted.goal.is_empty() || !harness::room() {
            return;
        }
        let id = harness::new_id(&wanted.name, &harness::added());
        let dir = match workshop::begin(&id, &wanted) {
            Ok(dir) => dir,
            Err(e) => {
                self.notice = Some(Notice::error(tf("could not save settings: {e}", &[("e", &e)])));
                return cx.notify();
            }
        };
        harness::look();
        self.agents_lanes[1].show(harness::added().len());
        self.harness_changed(cx);
        let mut words = format!("{}\n\n{}\n{}", t("Build this Pi agent with me. AGENTS.md in this folder says how."), t("What should it do?"), wanted.goal);
        if !wanted.done.is_empty() {
            words.push_str(&format!("\n\n{}\n{}", t("How can you tell it is done?"), wanted.done));
        }
        self.harness_session(&dir, builder, window, cx);
        self.say_due = say.then_some(words);
        // Back on the agents page it is the cards that show.
        self.agent_open = None;
    }

    /// A session in a folder with that agent, whichever one a new session
    /// has otherwise.
    fn harness_session(&mut self, dir: &Path, agent: AgentId, window: &mut Window, cx: &mut Context<Self>) {
        let usual = std::mem::replace(&mut self.new_agent, agent);
        self.new_session_in(&dir.to_string_lossy(), window, cx);
        self.new_agent = usual;
    }

    /// One was made, changed or taken away outside the page.
    pub(crate) fn harness_built(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.agent_open.filter(|id| *id != NEW && id.starts_with(harness::ADDED)) {
            if !harness::added().iter().any(|e| e.id == id) {
                self.agent_open = None;
            } else {
                self.harness_fields.fill = Some(self.harness_entry(id));
            }
        }
        self.harness_changed(cx);
    }

    pub(crate) fn harness_add(&mut self, cx: &mut Context<Self>) {
        let mut e = self.harness_typed(cx);
        if e.name.is_empty() || e.command.is_empty() || !harness::room() {
            return;
        }
        let mut list = harness::listed();
        e.id = harness::new_id(&e.name, &harness::added());
        let Some(h) = Harness::of(&e.id) else { return };
        list.push(e);
        // In sight when the person goes back to the cards: Pi is before it.
        self.agents_lanes[1].show(list.len());
        self.harness_set(list, cx);
        self.agent_open = Some(h.id());
        self.save_ui(true);
    }

    /// Off the list. Its sessions stay where they are, and adding it again
    /// under its name brings them back. One built here is its folder, which
    /// goes in the system's trash.
    pub(crate) fn harness_remove(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let list: Vec<Entry> = harness::listed().into_iter().filter(|e| e.id != id).collect();
        if let Some(dir) = self.harness_entry(id).dir {
            if let Err(e) = crate::sys::trash_path(&dir) {
                self.notice = Some(Notice::error(e));
                return cx.notify();
            }
            harness::look();
        }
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

    /// The list of those added by a command changed, and is kept.
    fn harness_set(&mut self, list: Vec<Entry>, cx: &mut Context<Self>) {
        harness::set(list.clone());
        self.cfg.harnesses = list.clone();
        if let Err(e) = Config::edit(move |c| c.harnesses = list) {
            self.notice = Some(Notice::error(tf("could not save settings: {e}", &[("e", &e)])));
        }
        self.harness_changed(cx);
    }

    /// Their sessions looked for, and what each offers asked again.
    fn harness_changed(&mut self, cx: &mut Context<Self>) {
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
            let add = self.ghost_card("harness-new", "icons/plus.svg", t("Add Agent"), true, w, cx).cursor_pointer().text_color(toward(cx.theme().muted_foreground, ink, "harness-new")).lights("harness-new", hover).on_click(cx.listener(|this, _, window, cx| {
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
        // What one built here does; of another, its command is all there is.
        let command = if e.dir.is_some() { div().child(e.about.clone()) } else { div().font_family(theme.mono_font_family.clone()).child(e.command.clone()) };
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
        let (built, parts) = (kept.dir.clone(), kept.parts.clone());
        let building = new && self.harness_fields.way == "build";
        let builder = self.harness_builder();
        let ready = if building { !typed.name.is_empty() && !self.harness_fields.goal.read(cx).value().trim().is_empty() && builder.is_some() } else { !typed.name.is_empty() && !typed.command.is_empty() };

        let hover = theme.foreground;
        let title = if typed.name.is_empty() { t("New agent").to_string() } else { typed.name.clone() };
        let crumb = h_flex()
            .gap(px(6.))
            .items_center()
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(div().id("agents-up").cursor_pointer().text_color(toward(theme.muted_foreground, hover, "agents-up")).child(hover_layer("agents-up")).on_click(cx.listener(|this, _, _, cx| this.show_agents(None, cx))).child(t("Agents")))
            .child(Icon::new(IconName::ChevronRight).with_size(px(11.)))
            .child(div().min_w_0().truncate().child(title.clone()));
        let missing = !new && self.agent_found(id).is_some_and(|f| !f.installed());
        let head = h_flex()
            .gap(px(16.))
            .items_center()
            .child(self.tile_of(px(56.), agent_icon(AgentId::Pi(Harness::PI), px(28.), ink), cx))
            .child(div().flex_1().min_w_0().truncate().text_size(px(30.)).faced(display, cx).child(title));

        let field = |id: &'static str, label: &'static str, hint: String, mono: bool, note: Option<AnyElement>, input: &Entity<InputState>, cx: &mut Context<Self>| {
            let empty = input.read(cx).value().is_empty();
            v_flex()
                .w_full()
                .gap(px(5.))
                .child(h_flex().gap(px(8.)).items_center().child(div().flex_1().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(label)).children(note))
                .child(
                    // A field words are typed in, as one is everywhere:
                    // a plate of a shade with no edge read as a bar, and
                    // in the dark one as nothing on the card.
                    crate::workbench::typed_look(id, div().track_focus(&input.read(cx).focus_handle(cx)), &theme)
                        .relative()
                        .h(px(34.))
                        .px(px(10.))
                        .flex()
                        .items_center()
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
                .child(hover_layer(light(SharedString::from(format!("harness-color-{key}")))))
                .size(px(24.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(shade(key))
                .managed_tooltip(move |window, cx| crate::workbench::tip(name, window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.harness_color(key, cx)))
                .child(div().size(px(16.)).rounded_full().border_2().border_color(under(SharedString::from(format!("harness-color-{key}")), active, ring.opacity(0.55), ring)))
        })));
        // Where its sessions are when the field says nothing, by the
        // command as it stands.
        let place = harness::sessions_for(&Entry { sessions: String::new(), id: if new { harness::new_id(&typed.name, &harness::added()) } else { id.to_string() }, ..typed.clone() });
        let not_found = missing.then(|| div().text_size(px(12.)).text_color(theme.warning).child(t("Command not found")).into_any_element());
        // A field of several lines, as tall as what is in it up to a limit.
        let long = |id: &'static str, label: &'static str, input: &Entity<TextareaState>, cx: &mut Context<Self>| {
            v_flex().w_full().gap(px(5.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(label)).child(
                crate::workbench::typed_look(id, div().track_focus(&input.read(cx).focus_handle(cx)), &theme)
                    // The field has its own room inside, as wide as the
                    // others' is here.
                    .py(px(2.))
                    .text_size(px(13.))
                    .child(Textarea::new(input).appearance(false).bordered(false).on_secondary_click(self.input_menu(input, false, cx))),
            )
        };
        let frame = v_flex()
            .w_full()
            .p(px(20.))
            .gap(px(16.))
            .rounded(px(14.))
            .border_1()
            .border_color(theme.border)
            .bg(if dark { theme.muted.opacity(0.35) } else { theme.popover })
            .child(field("harness-name", t("Name"), String::new(), false, None, &self.harness_fields.name, cx));
        let card = if building {
            let who = builder.map(|now| {
                let options = self.harness_builders().into_iter().map(|a| (a.as_str(), a.display_name().to_string(), None)).collect();
                let pick = self.segmented_sized("harness-builder", options, now.as_str(), Rc::new(|this: &mut Self, key, _, cx| {
                    this.harness_fields.builder = AgentId::parse(key);
                    cx.notify();
                }), false, cx);
                v_flex().gap(px(8.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(t("Build it with"))).child(h_flex().child(pick))
            });
            frame.child(long("harness-goal", t("What should it do?"), &self.harness_fields.goal, cx)).child(long("harness-done", t("How can you tell it is done?"), &self.harness_fields.done, cx)).child(colors).children(who)
        } else if built.is_some() {
            frame.child(field("harness-about", t("What it does"), String::new(), false, None, &self.harness_fields.about, cx)).child(field("harness-model", t("Model"), t("The one chosen in Pi").into(), false, None, &self.harness_fields.model, cx)).child(colors)
        } else {
            frame
            .child(field("harness-command", t("Command"), "pi --extension ~/my-agent".into(), true, not_found, &self.harness_fields.command, cx))
            .child(field("harness-sessions", t("Sessions folder"), crate::agents_page::tilde(&place.to_string_lossy()), true, None, &self.harness_fields.sessions, cx))
            .child(colors)
        };
        let foot = if building {
            h_flex().justify_end().child(crate::workbench::choice_pill("harness-build", "icons/hammer.svg", t("Start Building"), Press::Primary, !ready, &theme).when(ready, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.harness_build(true, window, cx);
                }))
            }))
        } else if new {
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
        // How one is added: built with a coding agent, or one that is
        // there already, by what starts it.
        let way = new.then(|| {
            let options = vec![("build", t("Build One").to_string(), None), ("command", t("Add by Command").to_string(), None)];
            let pick = self.segmented_sized("harness-way", options, self.harness_fields.way, Rc::new(|this: &mut Self, key, _, cx| {
                this.harness_fields.way = key;
                cx.notify();
            }), false, cx);
            h_flex().gap(px(8.)).items_center().child(pick).child(div().flex_1()).child(self.guide_button("harness-guide", cx))
        });
        // What can be done with one built here, and what it has so far.
        let does = built.as_ref().map(|dir| {
            let (work, show) = (dir.clone(), dir.clone());
            let agent = Harness::of(id).map(AgentId::Pi);
            let pill = |id: &'static str, icon: &'static str, label: &'static str| crate::branches::small_pill(id, icon, label, Press::Quiet, false, &theme);
            h_flex()
                .gap(px(8.))
                .items_center()
                .children(agent.map(|agent| {
                    pill("harness-use", "icons/plus.svg", t("New Session")).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.new_agent = agent;
                        this.save_ui(true);
                        this.picker_open(cx);
                    }))
                }))
                .children(builder.map(|builder| {
                    pill("harness-work", "icons/hammer.svg", t("Keep Building")).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.harness_session(&work, builder, window, cx);
                    }))
                }))
                .child(pill("harness-folder", "icons/folder-open.svg", t("Show Folder")).on_click(move |_, window, cx| {
                    swallow_click(window, cx);
                    crate::sys::reveal_path(&show);
                }))
                .child(div().flex_1())
                .child(self.guide_button("harness-guide", cx))
        });
        let has = built.as_ref().map(|_| {
            let many = |n: usize| (n > 0).then(|| n.to_string().into_any_element());
            let one = |n: usize, label: &'static str, cx: &App| self.agent_fact(n > 0, label, many(n), ink, cx);
            v_flex()
                .w_full()
                .px(px(20.))
                .py(px(14.))
                .rounded(px(14.))
                .border_1()
                .border_color(theme.border)
                .bg(if dark { theme.muted.opacity(0.35) } else { theme.popover })
                .child(self.agent_fact(parts.instructions, t("Instructions"), None, ink, cx))
                .child(self.agent_fact(parts.check, t("A check before it finishes"), None, ink, cx))
                .child(one(parts.skills, t("Skills"), cx))
                .child(one(parts.prompts, t("Prompts"), cx))
                .child(one(parts.tools, t("Tools"), cx))
        });
        v_flex().w_full().max_w(CONTENT_W).pt(px(20.)).pb(px(40.)).gap(px(16.)).child(crumb).child(head).children(way).children(does).child(card).children(has).children(kept).child(foot)
    }

    fn guide_button(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        crate::branches::small_pill(id, "icons/book-open.svg", t("Guide"), Press::Quiet, false, &theme)
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.show_agents(Some(GUIDE), cx);
            }))
            .into_any_element()
    }

    /// On Pi's page: what building one takes, the button that begins it,
    /// the words that begin it in any session, and the switch that lets
    /// every agent find the guide by itself.
    pub(crate) fn build_your_own(&self, ink: Hsla, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let step = |n: usize, words: &'static str| {
            h_flex().items_start().gap(px(8.)).text_size(px(13.)).line_height(px(20.)).child(div().w(px(16.)).flex_shrink_0().text_color(theme.muted_foreground).child(format!("{n}."))).child(div().flex_1().min_w_0().text_color(theme.foreground.opacity(0.85)).child(words))
        };
        let mut tinted = theme.clone();
        tinted.primary = ink;
        tinted.link = ink;
        let room = harness::room();
        let begin = crate::branches::small_pill("pi-build", "icons/hammer.svg", t("Build an Agent"), Press::Primary, !room, &tinted).when(room, |d| {
            d.on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.harness_fields.way = "build";
                this.show_harness(NEW, cx);
            }))
        });
        let rule = || div().w_full().h(px(1.)).bg(theme.border);
        let ask = tf("Build a Pi agent for Emaki with me, following {guide}", &[("guide", &workshop::guide_name())]);
        let switch = self.switch(
            "pi-skill",
            workshop::skill_on(),
            Rc::new(|this: &mut Self, on, _, cx| {
                if let Err(e) = workshop::set_skill(on) {
                    this.notice = Some(Notice::error(tf("could not save settings: {e}", &[("e", &e)])));
                }
                cx.notify();
            }),
            cx,
        );
        v_flex()
            .w_full()
            .p(px(20.))
            .gap(px(14.))
            .rounded(px(14.))
            .border_1()
            .border_color(theme.border)
            .bg(if dark { theme.muted.opacity(0.35) } else { theme.popover })
            .child(h_flex().gap(px(8.)).items_center().child(div().flex_1().min_w_0().truncate().text_size(px(14.5)).font_weight(FontWeight::MEDIUM).child(t("Build your own"))).child(self.guide_button("pi-guide", cx)).child(begin))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(step(1, t("Say what it should do, and how you can tell it is done.")))
                    .child(step(2, t("A coding agent asks what it needs to know, writes it and tests it with you.")))
                    .child(step(3, t("It joins the Pi family. Come back to the same session to change it."))),
            )
            .child(rule())
            .child(v_flex().gap(px(8.)).child(div().text_size(px(13.)).text_color(theme.foreground.opacity(0.85)).child(t("Or ask in any session:"))).child(self.command_box("pi-build-ask".into(), ask.into(), false, cx)))
            .child(rule())
            .child(
                h_flex()
                    .gap(px(16.))
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(div().text_size(px(13.)).child(t("Any session knows how")))
                            .child(div().text_size(px(12.)).line_height(px(17.)).text_color(theme.muted_foreground).child(t("Adds a skill to Claude Code, Codex, Antigravity CLI and Pi, so asking for a Pi agent is enough."))),
                    )
                    .child(switch),
            )
    }

    /// The guide as it reads.
    pub(crate) fn guide_inside(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let hover = theme.foreground;
        let up = |id: &'static str, name: &'static str, to: Option<&'static str>, cx: &mut Context<Self>| div().id(id).cursor_pointer().text_color(toward(theme.foreground, hover, id)).child(hover_layer(light(id))).on_click(cx.listener(move |this, _, _, cx| this.show_agents(to, cx))).child(name);
        let next = || Icon::new(IconName::ChevronRight).with_size(px(11.));
        let crumb = h_flex().gap(px(6.)).items_center().text_size(px(12.5)).text_color(theme.muted_foreground).child(up("agents-up", t("Agents"), None, cx)).child(next()).child(up("agents-up-pi", "Pi", Some("pi"), cx)).child(next()).child(t("Guide"));
        v_flex().w_full().max_w(CONTENT_W).pt(px(20.)).pb(px(40.)).gap(px(16.)).child(crumb).child(div().w_full().child(crate::transcript::md_view("pi-agent-guide".into(), workshop::guide(), cx)))
    }
}
