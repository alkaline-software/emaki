//! The settings window (⌘,), built from the studio's `settings-panel`
//! (the standards' `docs/design.md`, The settings): a window of its own, the
//! rail of sections at its left under the traffic lights, and at the right
//! the chosen section's name in the window's top over its groups, each a
//! card of rows with a name at the left and a control at the right. The
//! window draws the workbench's own state (`SettingsView`), so every change
//! is drawn at once in both windows and written to `config.json`.

use file_view::widgets::{chosen, hover_layer, lit, lively, mix, told, turned};
use crate::look::{light, over, toward, under};
use emaki_core::remote::Account;
use settings_panel::{card_ground, group, halves, line, line_noted, passing, rail_ground, APART, CARD_R, CONTROL_H, CONTROL_W, FOOT, LEAST, NOTE_FOR, PAGE_X, RAIL_ROW, RAIL_W, SIZE, TOP_H};
use super::*;

/// How long the settings take to fade into a new language.
const LANG_FADE: Duration = Duration::from_millis(240);

/// The update's button, as wide as its longest words in every language, so
/// they change in place.
const UPDATE_W: Pixels = px(224.);
/// The room at either side inside a font's tile.
const TILE_PAD: f32 = 10.;
/// How long Connect's left says it could not.
const REMOTE_SAID_FOR: Duration = Duration::from_millis(3600);
/// Connect, wide enough for "Connecting…" so it does not move as it says it.
const CONNECT_W: Pixels = px(118.);
/// A saved computer's own row, at the head of its entry.
const REMOTE_ROW_H: f32 = 52.;
/// A credential's round mark beside a saved computer's name, the gap
/// between two, and the room before the first, in the drawer that the
/// Credentials button slides out.
const MARK_D: f32 = 24.;
const MARK_GAP: f32 = 4.;
const DRAWER_PAD: f32 = 6.;
/// A way to a saved computer, a row under its own.
const WAY_ROW_H: f32 = 40.;
/// Where a saved computer's name starts, and the rows under it.
const REMOTE_INDENT: f32 = 14. + 34. + 12.;
/// How long the agents' sign-in, as a remote said it, stands before
/// Devices asks again.
const SIGN_CHECK_EVERY: Duration = Duration::from_secs(30);

/// A sign-in on a remote, an agent's or GitHub's, from Settings
/// (`remote_sign_in`).
pub(crate) struct RemoteLogin {
    pub(crate) id: String,
    pub(crate) account: Account,
    /// Which sign-in this is, so what an earlier one, cancelled, says
    /// when it ends is not taken for this one's.
    serial: u64,
    pub(crate) stage: LoginStage,
    login: Option<Arc<emaki_core::remote::Login>>,
    /// The code's field is emptied at the settings window's next draw.
    fresh: bool,
}

#[derive(Clone, PartialEq)]
pub(crate) enum LoginStage {
    /// Claude Code there is starting its sign-in.
    Starting,
    /// Its page is open in the browser here; the code is waited for.
    Code(String),
    /// Codex's page is open in the browser here, waiting for the code it
    /// gave, which is on the clipboard.
    Device { url: String, code: String },
    Sending,
    Failed(String),
}
/// What Devices takes besides its saved computers' card: the two
/// sections' names, the new computer's group, the saved group's head, this
/// computer's group, the gaps and the page's own padding. The card is no taller than the window
/// leaves under these, so the page itself does not scroll.
const REMOTE_REST: f32 = 406.;
/// The language list at General's name: as wide as its longest choice,
/// "ZH-CN" by its flag, or the system's name in any language.
const LANGUAGE_W: Pixels = px(136.);
/// How long a command in Shortcuts says what has the keys pressed.
const REFUSED_FOR: Duration = Duration::from_millis(2200);
/// A row of Shortcuts, two commands side by side.
const SHORTCUT_ROW: f32 = 36.;
/// The two choices of a side, wider than the other controls: each is
/// two names with their icons, which in French and German ran to the
/// track's edge at the controls' width.
const SIDES_W: Pixels = px(412.);
/// What a download of `whole` bytes says of how much is here, and where it is
/// heard, a hundredth of it at a time: the window is drawn again for what can
/// be seen. It ends as the download does.
fn steps(whole: u64) -> (impl Fn(u64) + std::marker::Send + 'static, futures::channel::mpsc::UnboundedReceiver<u64>) {
    let (told, heard) = futures::channel::mpsc::unbounded();
    let last = std::cell::Cell::new(0);
    let step = move |n: u64| {
        if n.abs_diff(last.get()) >= whole / 100 {
            last.set(n);
            let _ = told.unbounded_send(n);
        }
    };
    (step, heard)
}

/// How large a pack is, as its tile says it.
fn pack_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.;
    if mb < 10. { format!("{mb:.1} MB") } else { format!("{mb:.0} MB") }
}

/// How long the pieces of the panels' picture take to move to their sides.
pub(super) const SIDES_ANIM: Duration = Duration::from_millis(320);
/// The key context of the settings window, where Escape puts a list away.
pub const SETTINGS_CONTEXT: &str = "Settings";

/// The settings window's root: the workbench's settings, drawn in a
/// window of their own. Everything it draws is the workbench's, so a
/// listener on it is the workbench's too.
pub struct SettingsView {
    workbench: WeakEntity<Workbench>,
}

impl SettingsView {
    fn new(workbench: WeakEntity<Workbench>, cx: &mut Context<Self>) -> Self {
        if let Some(w) = workbench.upgrade() {
            cx.observe(&w, |_, _, cx| cx.notify()).detach();
        }
        // The window is gone: what belonged to it goes with it. Closing
        // it from code (⌘W) never asks, so this is the one place to hear.
        cx.on_release(|this: &mut Self, cx| {
            if let Some(w) = this.workbench.upgrade() {
                w.update(cx, |w, cx| w.settings_detach(cx));
            }
        })
        .detach();
        Self { workbench }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // What lights here is this window's own, not the main one's.
        file_view::widgets::drawing(window, cx);
        match self.workbench.upgrade() {
            Some(w) => w.update(cx, |w, cx| w.render_settings(window, cx)),
            None => div().into_any_element(),
        }
    }
}

/// Open the settings window, centered on the screen, as a Mac's settings
/// window opens.
fn open_settings_window(workbench: WeakEntity<Workbench>, cx: &mut App) {
    let bounds = Bounds::centered(None, SIZE, cx);
    let titlebar = if cfg!(target_os = "macos") {
        TitlebarOptions { title: Some(t("Settings").into()), appears_transparent: true, traffic_light_position: Some(point(px(17.), px(19.))) }
    } else {
        TitlebarOptions { title: Some(t("Settings").into()), appears_transparent: false, traffic_light_position: None }
    };
    let opened = cx.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(titlebar),
            window_min_size: Some(LEAST),
            app_id: Some("Emaki".into()),
            // The top is the app's to drag by (`drag_region`): left to
            // AppKit, a press on a control there moved the window.
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            crate::a11y::install_window_focus_forwarder(window);
            if let Some(w) = workbench.upgrade() {
                w.update(cx, |w, cx| w.settings_attach(window, cx));
            }
            let view = cx.new(|cx| SettingsView::new(workbench.clone(), cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        },
    );
    match opened {
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, _| {
                // A probe's windows stand over the others, where they draw.
                if std::env::var_os("EMAKI_GO").is_some() || std::env::var_os("EMAKI_LIVE").is_some() {
                    crate::sys::keep_on_top(window);
                }
                window.activate_window();
            });
        }
        Err(e) => eprintln!("emaki: could not open the settings: {e}"),
    }
}

/// What stands at the suggestions' Model row: the model, or why there is
/// none to ask, by the agent it is of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stands {
    Models(::copilot::Agent),
    Missing(::copilot::Agent),
    SignedOut(::copilot::Agent),
}

impl Stands {
    fn of(agent: ::copilot::Agent, why: Option<&::copilot::Failure>) -> Stands {
        match why {
            Some(::copilot::Failure::Missing) => Stands::Missing(agent),
            Some(::copilot::Failure::SignedOut) => Stands::SignedOut(agent),
            _ => Stands::Models(agent),
        }
    }
}

/// What is wrong with an agent that is here and signed in, in a line.
fn suggest_trouble(agent: ::copilot::Agent, why: ::copilot::Failure) -> Option<String> {
    use ::copilot::Failure;
    Some(match why {
        Failure::Missing | Failure::SignedOut => return None,
        Failure::Old => tf("Update {name} to use it here.", &[("name", &agent.name())]),
        Failure::Refused(words) if !words.trim().is_empty() => words,
        Failure::Refused(_) | Failure::Ended | Failure::Slow | Failure::Stopped => tf("{name} did not answer.", &[("name", &agent.name())]),
    })
}

/// A word in the place of a control, and what to do about it at the right
/// end, where the controls end.
fn stands_row(words: &'static str, does: AnyElement, theme: &gpui_component::Theme) -> AnyElement {
    h_flex().w(CONTROL_W).h(CONTROL_H).items_center().justify_between().child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(words)).child(does).into_any_element()
}

impl Workbench {
    /// Show the settings, on `section` when one is asked for: the window
    /// comes forward, or opens. It is opened once the update asking for
    /// it is over, since its first draw is the workbench's.
    pub(crate) fn open_settings(&mut self, section: Option<&str>, cx: &mut Context<Self>) {
        // The settings are the person's Emaki's, and a panel beside
        // another app follows them.
        if crate::beside::on() {
            return;
        }
        if let Some(name) = section {
            self.settings_go(name, cx);
            if self.pick.as_ref().is_some_and(|p| p.in_settings) {
                self.close_pick(cx);
            }
        }
        self.claude_own.borrow_mut().remove("");
        cx.notify();
        let this = cx.entity().downgrade();
        let open = self.settings_window;
        cx.defer(move |cx| {
            if !crate::sys::behind() {
                cx.activate(true);
            }
            if let Some(h) = open {
                if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
                    return;
                }
            }
            open_settings_window(this, cx);
        });
    }

    /// The page showing scrolled to its foot.
    pub(crate) fn settings_to_foot(&self) {
        self.settings_scroll.scroll_to_bottom();
    }

    /// A section, or a page of one, by its name (`settings_place`), with
    /// the page scrolled to its top.
    pub(crate) fn settings_go(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some((section, page)) = settings_place(name) else { return };
        let moved = self.settings_section != section || page.is_some_and(|p| self.settings_page(section) != p);
        self.settings_section = section;
        if let Some(page) = page {
            self.settings_pages.insert(section, page);
        }
        if moved {
            self.settings_scroll.set_offset(point(px(0.), px(0.)));
            self.close_settings_lists(cx);
            self.agents_asked(false, cx);
        }
        cx.notify();
    }

    /// What the section showing says of the agents, asked of them: whether
    /// the suggestions' is ready, and the models of one never heard, which
    /// has no list to choose from until a session of its own is begun. No
    /// model is called. `back` as the window comes to the front again.
    fn agents_asked(&mut self, back: bool, cx: &mut Context<Self>) {
        if !matches!(self.settings_section, "writing" | "agents") {
            return;
        }
        match (self.settings_section, back) {
            ("writing", true) => self.suggest_look_again(cx),
            ("writing", false) => self.suggest_look(cx),
            _ => {}
        }
        for agent in [AgentId::Codex, AgentId::Antigravity] {
            if self.new_options(agent).models.is_empty() {
                let _ = self.hub.commands_for(agent, "");
            }
        }
    }

    /// The page a section shows: the one chosen, else its first; none
    /// for a section of one page.
    pub(crate) fn settings_page(&self, section: &str) -> &'static str {
        let Some((_, pages)) = SETTINGS_PAGES.iter().find(|(s, _)| *s == section) else { return "" };
        self.settings_pages.get(section).copied().filter(|p| pages.iter().any(|(k, _)| k == p)).unwrap_or(pages[0].0)
    }

    /// Whether `window` is the settings window: a list or a menu opened
    /// in it is drawn there, not in the main window.
    pub(crate) fn is_settings_window(&self, window: &Window) -> bool {
        self.settings_window.is_some_and(|h| h.window_id() == window.window_handle().window_id())
    }

    /// Close the settings window, with the main window or at ⌘W.
    pub(crate) fn close_settings(&mut self, cx: &mut App) {
        if let Some(h) = self.settings_window {
            let _ = h.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// The window just opened: the name's field, which belongs to a
    /// window, made in it, and the keys given to the window.
    fn settings_attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_window = Some(window.window_handle());
        let machine = crate::sys::user_first_name();
        self.see_you(cx);
        self.formatters_look(cx);
        self.agents_asked(false, cx);
        self.ask_notify(false, cx);
        let saved = self.you.name.clone();
        let name_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(if machine.is_empty() { t("Your name").to_string() } else { machine });
            s.set_value(saved, window, cx);
            s
        });
        crate::workbench::hear(cx, &name_input, window, |this, input, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                let name = input.read(cx).value().trim().to_string();
                if name != this.you.name {
                    if let Err(e) = emaki_core::you::set_name(&name) {
                        this.kept(Err(e));
                    }
                    file_view::set_author(&name);
                    this.you.name = name;
                    cx.notify();
                }
            }
        })
        .detach();
        self.name_input = Some(name_input);
        // Devices' form: the address, and the password that lets this
        // computer in the first time. ↩ in either adds the remote.
        let remote_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Type address here")));
        // A computer may have no password, and one connected before needs
        // none again.
        let remote_password = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t("Type password if there is one")));
        for input in [&remote_input, &remote_password] {
            crate::workbench::hear(cx, input, window, |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::PressEnter { .. } => this.remote_add(cx),
                // Connect wakes as the address is typed.
                InputEvent::Change => cx.notify(),
                _ => {}
            })
            .detach();
        }
        self.remote_input = Some(remote_input);
        self.remote_password = Some(remote_password);
        // The code a remote's sign-in page shows; ↩ signs in.
        let remote_code = cx.new(|cx| InputState::new(window, cx).placeholder(t("Paste the code from the browser")));
        crate::workbench::hear(cx, &remote_code, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.remote_sign_in_finish(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        self.remote_code = Some(remote_code);
        // A saved computer's name, written in its row: ↩ or leaving the
        // field keeps it, Escape leaves it as it was.
        let remote_name = cx.new(|cx| InputState::new(window, cx));
        crate::workbench::hear(cx, &remote_name, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.remote_rename_commit(true, window, cx),
            InputEvent::Blur if this.remote_naming.is_some() => this.remote_rename_commit(false, window, cx),
            _ => {}
        })
        .detach();
        self.remote_name = Some(remote_name);
        // The font list's search: what is typed narrows it, ↑ and ↓ move
        // through what is left, ↩ chooses.
        let font_query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search fonts")));
        crate::workbench::hear(cx, &font_query, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => this.font_list_typed(cx),
            InputEvent::PressEnter { .. } => this.font_list_choose(None, window, cx),
            _ => {}
        })
        .detach();
        self.font_query = Some(font_query);
        // the Size page's fields: a number with a tenth at most, set at ↩ or
        // when the field is left; anything else put back as it was.
        self.size_inputs = SIZE_PLACES
            .iter()
            .map(|(key, _)| {
                let key: &'static str = key;
                let input = cx.new(|cx| InputState::new(window, cx).validate(|text, _| size_typable(text)));
                crate::workbench::hear(cx, &input, window, move |this, input, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.size_commit(key, input, window, cx);
                    }
                })
                .detach();
                (key, input)
            })
            .collect();
        // A list or a menu open in the window goes when another window is
        // used, as the Mac's own do.
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.close_settings_lists(cx);
                super::unhover(window, cx);
            } else if this.settings_section == "fonts" && !this.font_families_reading {
                // A face installed while the window was away is in the
                // list the next time it opens.
                this.font_families = None;
            } else if this.settings_section == "files" {
                this.formatters_look(cx);
            } else if this.settings_section == "writing" {
                this.agents_asked(true, cx);
            } else if this.settings_section == "devices" {
                // Back from the system's settings: Remote Login may have
                // been turned on or off there.
                this.ask_here(cx);
            }
        })
        .detach();
        window.focus(&self.settings_focus, cx);
    }

    /// What was typed in a place's field is its size, to a tenth and in
    /// range; anything that is no number leaves it, and the field says
    /// the size it has.
    fn size_commit(&mut self, key: &'static str, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let typed = input.read(cx).value().trim().parse::<f32>().ok().filter(|v| *v > 0.);
        if let Some(v) = typed {
            self.set_text_size(|s| *size_field(s, key) = emaki_core::config::TextSizes::typed(v), cx);
        }
        let now = size_words(*size_field(&mut self.cfg.app.text_sizes(), key));
        input.update(cx, |s, cx| s.set_value(now, window, cx));
    }

    /// The window is gone: its field, and a list or a menu it had open.
    fn settings_detach(&mut self, cx: &mut Context<Self>) {
        self.settings_window = None;
        // Each visit is for something else: the next opens at the first
        // section, but where something leads to another.
        self.settings_section = SETTINGS_SECTIONS[0].0;
        self.settings_pages.clear();
        self.settings_scroll.set_offset(point(px(0.), px(0.)));
        self.shortcut_rec = None;
        self.name_input = None;
        self.remote_input = None;
        self.remote_password = None;
        self.remote_code = None;
        self.remote_name = None;
        self.remote_naming = None;
        // A sign-in left part way ends with the window.
        self.remote_sign_in_cancel(cx);
        self.size_inputs.clear();
        if self.pick.as_ref().is_some_and(|p| p.in_settings) {
            self.pick = None;
        }
        if self.pick_gone.as_ref().is_some_and(|(p, _)| p.in_settings) {
            self.pick_gone = None;
        }
        if self.menu.as_ref().is_some_and(|m| m.in_settings) {
            self.menu = None;
        }
        if self.menu_gone.as_ref().is_some_and(|(m, _)| m.in_settings) {
            self.menu_gone = None;
        }
        cx.notify();
    }

    /// Put away a list or a menu open in the settings window, and stop a
    /// tile's wait for its keys.
    fn close_settings_lists(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_rec.take().is_some() {
            cx.notify();
        }
        if self.pick.as_ref().is_some_and(|p| p.in_settings) {
            self.close_pick(cx);
        }
        if self.menu.as_ref().is_some_and(|m| m.in_settings) {
            self.close_menu(cx);
        }
        if self.font_list.take().is_some() {
            cx.notify();
        }
    }

    /// The settings window's content: the rail, and the section with its
    /// name in the window's top, and over them a list or a menu opened
    /// here.
    pub(super) fn render_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let section = self.settings_section;
        // the Size page's fields say the sizes as they are, but for the one
        // being typed in.
        let sizes = self.cfg.app.text_sizes();
        for (key, input) in self.size_inputs.clone() {
            let now = size_words(*size_field(&mut sizes.clone(), key));
            if !input.read(cx).focus_handle(cx).is_focused(window) && input.read(cx).value() != now.as_str() {
                input.update(cx, |s, cx| s.set_value(now, window, cx));
            }
        }
        if let Some((place, words)) = self.size_probe.take() {
            if let Some((_, input)) = self.size_inputs.iter().find(|(k, _)| *k == place) {
                let input = input.clone();
                input.update(cx, |s, cx| s.set_value(words, window, cx));
                let key = SIZE_PLACES.iter().map(|(k, _)| *k).find(|k| *k == place).unwrap_or("conversation");
                self.size_commit(key, &input, window, cx);
            }
        }
        let page = self.settings_page(section);
        let rows = match (section, page) {
            ("fonts", "size") => self.text_rows(cx),
            ("fonts", _) => self.fonts_rows(cx),
            ("writing", _) => self.writing_rows(cx),
            ("files", _) => self.files_rows(cx),
            ("conversation", _) => self.conversation_rows(window, cx),
            ("agents", _) => self.agents_rows(cx),
            ("terminal", _) => self.terminal_rows(cx),
            ("devices", _) => self.remote_rows(window, cx),
            ("shortcuts", _) => self.shortcut_rows(cx),
            ("about", _) => self.about_rows(cx),
            _ => self.general_rows(cx),
        };
        let title = SETTINGS_SECTIONS.iter().find(|(k, _, _)| *k == section).map(|(_, name, _)| t(name)).unwrap_or(t("General"));
        // The window's language, at the right of General's name in the
        // window's top, as every product has it: the system's, or a
        // language by its flag and letters, in a list that drops down. A
        // press on it is not a drag of the top.
        let (lang_icon, lang_label) = match crate::i18n::CHOICES.iter().find(|(c, _, _)| *c == self.cfg.app.language) {
            Some((_, flag, letters)) => (*flag, letters.to_string()),
            None => ("icons/globe.svg", t("System").to_string()),
        };
        let language = page_in(
            "language-pick",
            div().w(LANGUAGE_W).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(self.settings_pick(PickFor::Language, "language", lang_icon, PillText::plain(lang_label), cx)),
        );
        // A section of more than one page has its pages at the right of
        // its name, as General has its language.
        let pages = SETTINGS_PAGES.iter().find(|(s, _)| *s == section).map(|(s, pages)| {
            let control: &'static str = if *s == "fonts" { "settings-pages-fonts" } else { "settings-pages-shortcuts" };
            let section: &'static str = s;
            page_in(
                control,
                div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(self.segmented(
                    control,
                    pages.iter().map(|(k, name)| (*k, t(name).to_string(), None)).collect(),
                    page,
                    Rc::new(move |this, key, _, cx| {
                        this.settings_pages.insert(section, key);
                        this.settings_scroll.set_offset(point(px(0.), px(0.)));
                        this.close_settings_lists(cx);
                        cx.notify();
                    }),
                    cx,
                )),
            )
        });
        let aside = match section {
            "general" => Some(language),
            _ => pages,
        };
        let (title_anim, page_anim): (&'static str, &'static str) = match (section, page) {
            ("fonts", "size") => ("title-fonts", "page-fonts-size"),
            ("fonts", _) => ("title-fonts", "page-fonts"),
            ("writing", _) => ("title-writing", "page-writing"),
            ("files", _) => ("title-files", "page-files"),
            ("conversation", _) => ("title-conversation", "page-conversation"),
            ("agents", _) => ("title-agents", "page-agents"),
            ("terminal", _) => ("title-terminal", "page-terminal"),
            ("devices", _) => ("title-devices", "page-devices"),
            ("shortcuts", "editor") => ("title-shortcuts", "page-shortcuts-editor"),
            ("shortcuts", "file") => ("title-shortcuts", "page-shortcuts-file"),
            ("shortcuts", _) => ("title-shortcuts", "page-shortcuts"),
            ("about", _) => ("title-about", "page-about"),
            _ => ("title-general", "page-general"),
        };
        div()
            .id("settings-window")
            .key_context(SETTINGS_CONTEXT)
            .track_focus(&self.settings_focus)
            .size_full()
            .relative()
            .bg(theme.popover)
            .text_color(theme.foreground)
            .text_size(px(13.))
            // Escape puts away a list or a menu opened here, and with
            // none open closes the window, as ⌘W does.
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                let open = this.pick.as_ref().is_some_and(|p| p.in_settings) || this.menu.as_ref().is_some_and(|m| m.in_settings) || this.font_list.is_some();
                if open {
                    this.close_settings_lists(cx);
                } else {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|_, _: &CloseTab, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &OpenSettings, window, _| window.activate_window()))
            // A tile waiting for its keys shows the modifiers held, and a
            // press anywhere else stops the wait.
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                if this.shortcut_rec.is_some() {
                    this.shortcut_held = e.modifiers;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.shortcut_rec.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(
                h_flex()
                    .size_full()
                    .items_stretch()
                    // A new language is faded into, rail and page alike, off
                    // the change's own clock: an animation keyed on it gave
                    // every element of the settings a new id, and each
                    // page's own coming played again under the fade
                    // (`docs/design.md`, A motion keeps no id).
                    .when_some(self.lang_at.map(|at| crate::workbench::run(at, LANG_FADE)).filter(|(_, runs)| *runs), |d, (t, _)| d.opacity(t).child(crate::workbench::next_frame()))
                    .child(self.settings_rail(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            // The window's top is dragged by, and holds the
                            // section's name level with the traffic lights,
                            // as the Mac's own settings do. It fades in with
                            // the page. What the section offers is at its
                            // right, and goes under it whole where a
                            // language's words leave no room for both.
                            .child(
                                // The window's own buttons stand at its right
                                // where the system draws none (`csd.rs`).
                                Self::drag_region(
                                    settings_panel::top(page_in(title_anim, h_flex().h(TOP_H).flex_shrink_0().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title)), aside, crate::csd::room(window, cx).1),
                                    cx,
                                ),
                            )
                            // The rows scroll under the top with the
                            // toolkit's scrollbar at their edge (it fades a
                            // second after the last scroll, as every
                            // scrollbar in the app does). Every section
                            // fits the window as it opens; the scroll is
                            // for a window made smaller.
                            .child(
                                v_flex()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        v_flex()
                                            .id("settings-body")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .track_scroll(&self.settings_scroll)
                                            .px(PAGE_X)
                                            .pt(px(2.))
                                            .pb(FOOT)
                                            .child(page_in(page_anim, v_flex().gap(APART).children(rows))),
                                    )
                                    .vertical_scrollbar(&self.settings_scroll),
                            ),
                    ),
            )
            .when_some(self.menu_gone.clone().filter(|(m, at)| m.in_settings && at.elapsed() < MENU_OUT), |d, (m, at)| d.child(self.render_menu(m, Some(at.elapsed()), window, cx)))
            .when_some(self.menu.clone().filter(|m| m.in_settings), |d, m| d.child(self.render_menu(m, None, window, cx)))
            .when_some(self.pick_gone.clone().filter(|(m, at)| m.in_settings && at.elapsed() < MENU_OUT), |d, (m, _)| d.child(self.render_pick(m, true, window, cx)))
            .when_some(self.pick.clone().filter(|m| m.in_settings), |d, m| d.child(self.render_pick(m, false, window, cx)))
            .when_some(self.font_list.clone(), |d, list| d.child(self.render_font_list(list, window, cx)))
            .child(self.notice_over(true, window, cx))
            .children(crate::csd::chrome(window, TOP_H / 2. - px(12.), |window, _| window.remove_window(), cx))
            .into_any_element()
    }

    /// The rail of sections at the window's left, under its traffic
    /// lights: an icon and a name per section, the chosen one on a plate.
    /// Updates wears a dot while a newer Emaki waits. Its empty room drags
    /// the window, as the top does.
    fn settings_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let current = self.settings_section;
        let update_waiting = self.update.available.is_some();
        Self::drag_region(
            v_flex()
                .w(RAIL_W)
                .h_full()
                .flex_shrink_0()
                .pt(TOP_H)
                .px(px(10.))
                .gap(px(2.))
                .bg(rail_ground(&theme))
                .border_r_1()
                .border_color(theme.border),
            cx,
        )
        .children(SETTINGS_SECTIONS.iter().map(|(key, label, icon)| {
            let active = *key == current;
            let key: &'static str = key;
            let dot = key == "about" && update_waiting;
            h_flex()
                .id(SharedString::from(format!("settings-nav-{key}")))
                .h(RAIL_ROW)
                .px(px(10.))
                .gap(px(9.))
                .items_center()
                .cursor_pointer()
                .relative()
                .child(hover_layer(light(SharedString::from(format!("settings-nav-{key}")))))
                .child(crate::look::row_plate(8., (false, false)).bg(under(SharedString::from(format!("settings-nav-{key}")), active, theme.sidebar_accent.opacity(0.6), theme.sidebar_accent)))
                // A press on a section is not a drag of the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.settings_section != key {
                        this.settings_section = key;
                        if key == "files" {
                            this.formatters_look(cx);
                        }
                        this.agents_asked(false, cx);
                        this.settings_scroll.set_offset(point(px(0.), px(0.)));
                        this.close_settings_lists(cx);
                    }
                    cx.notify();
                }))
                .child(Icon::default().path(turned(&format!("settings-nav-{key}"), icon, active)).with_size(px(15.)).text_color(if active { theme.foreground } else { theme.muted_foreground }))
                .child(div().flex_1().whitespace_nowrap().text_size(px(13.)).when(active, |d| d.font_weight(FontWeight::MEDIUM)).text_color(if active { theme.foreground } else { theme.sidebar_foreground }).child(t(label)))
                .when(dot, |d| d.child(div().size(px(7.)).rounded_full().bg(theme.primary)))
        }))
        .into_any_element()
    }

    /// A switch, for what is on or off: a track that fills with the
    /// accent and a knob that slides to its end, both over a moment as it
    /// is turned (`presence`). A press anywhere on it turns it.
    #[allow(clippy::type_complexity)]
    pub(crate) fn switch(&self, id: &'static str, on: bool, turn: Rc<dyn Fn(&mut Self, bool, &mut Window, &mut Context<Self>)>, cx: &mut Context<Self>) -> AnyElement {
        self.switch_live(id, on, true, turn, cx)
    }

    /// `switch`; not `live`, pale and taking no press.
    #[allow(clippy::type_complexity)]
    fn switch_live(&self, id: &'static str, on: bool, live: bool, turn: Rc<dyn Fn(&mut Self, bool, &mut Window, &mut Context<Self>)>, cx: &mut Context<Self>) -> AnyElement {
        const W: f32 = 36.;
        const H: f32 = 20.;
        const KNOB: f32 = 16.;
        const INSET: f32 = 2.;
        let travel = W - KNOB - INSET * 2.;
        let theme = cx.theme().clone();
        let moving = self.amount(&format!("switch-{id}"), on, cx);
        let at = move |t: f32| px(INSET + travel * t);
        let fill = div().absolute().inset_0().rounded_full().bg(theme.primary);
        let knob = div().absolute().top(px(INSET)).size(px(KNOB)).rounded_full().bg(gpui::white()).shadow_sm();
        let t = moving.unwrap_or(if on { 1. } else { 0. });
        let (fill, knob) = (fill.opacity(t), knob.left(at(t)).when(moving.is_some(), |d| d.child(crate::workbench::next_frame())));
        div()
            .id(SharedString::from(format!("switch-{id}")))
            .relative()
            .flex_shrink_0()
            .w(px(W))
            .h(px(H))
            .rounded_full()
            .bg(theme.switch)
            .when(!live, |d| d.opacity(0.45))
            .when(live, |d| {
                d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    turn(this, !on, window, cx)
                }))
            })
            .child(fill)
            .child(knob)
            .into_any_element()
    }

    /// A field in the settings, the controls' width: the name's text
    /// field (`name_input`, made with the window), in the focus wrapper
    /// every own input has.
    fn your_name_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(input) = self.name_input.clone() else { return div().w(CONTROL_W).h(CONTROL_H).into_any_element() };
        let value = input.read(cx).value().to_string();
        self.text_field("name-field", &input, "Your name", cx).aria_value(value).into_any_element()
    }

    /// A field words are typed in, the controls' width: on the page's own
    /// ground with an edge, so it reads as a place to type and not as a
    /// bar; the edge darker under the pointer, and the accent's while the
    /// field has the keyboard. In the focus wrapper every own input has.
    fn text_field(&self, id: &'static str, input: &Entity<InputState>, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        typed_look(id, div().track_focus(&input.read(cx).focus_handle(cx)), &theme)
            .role(Role::TextInput)
            .aria_label(t(label))
            .w(CONTROL_W)
            .h(CONTROL_H)
            .px(px(9.))
            .flex()
            .items_center()
            .text_size(px(12.5))
            .child(Input::new(input).appearance(false).bordered(false).px_0().on_secondary_click(self.input_menu(input, false, cx)))
    }

    /// A choice from a list, the controls' width (`settings_pick`).
    fn pick_field(&self, what: PickFor, id: &'static str, icon: &'static str, label: PillText, cx: &Context<Self>) -> AnyElement {
        div().w(CONTROL_W).child(self.settings_pick(what, id, icon, label, cx)).into_any_element()
    }

    /// General: who you are, how the window looks, and what the app does by
    /// itself. The groups and their rows stand in the studio's one order
    /// (`settings_panel::GENERAL`), and Emaki's own rows after the shared ones.
    fn general_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let app = self.cfg.app.clone();
        let dark = theme.mode.is_dark();
        let appearance_key = match app.appearance.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        };
        let appearance = div().w(CONTROL_W).child(self.segmented("appearance", vec![("system", t("System").into(), None), ("light", t("Light").into(), None), ("dark", t("Dark").into(), None)], appearance_key, Rc::new(|this, key, window, cx| this.set_appearance(key, window, cx)), cx)).into_any_element();

        // The picture at the start of the controls, what is done with it
        // after: a click on the picture chooses one too.
        let avatar = h_flex()
            .w(CONTROL_W)
            .gap(px(8.))
            .items_center()
            .child(self.avatar(28., cx).id("settings-avatar").cursor_pointer().opacity(1. - 0.15 * over("settings-avatar")).child(hover_layer("settings-avatar")).on_click(cx.listener(|this, _, _, cx| this.pick_avatar(cx))))
            .child(crate::branches::small_pill("avatar-choose", "icons/image.svg", t("Choose…"), Press::Quiet, false, &theme).h(CONTROL_H).on_click(cx.listener(|this, _, _, cx| this.pick_avatar(cx))))
            .when(self.you.picture.is_some(), |d| d.child(crate::branches::small_pill("avatar-remove", "icons/trash.svg", t("Remove"), Press::Quiet, false, &theme).h(CONTROL_H).on_click(cx.listener(|this, _, _, cx| this.set_picture(None, cx)))))
            .into_any_element();

        // Accents are swatches: a disc of the color, the chosen one with
        // a ring inside it in what is drawn on that color. The ring is inside so
        // every disc is one size, and the first and the last end where the
        // controls do. The chosen one's name is the row's line.
        let accents = h_flex()
            .w(CONTROL_W)
            .justify_between()
            .children(crate::look::offered().map(|a| {
                let active = crate::look::accent(&app.accent).key == a.key;
                let color: Hsla = gpui::Rgba::try_from(crate::look::accent_hex(a.key, dark)).map(Hsla::from).unwrap_or(theme.primary);
                let ring: Hsla = gpui::Rgba::try_from(crate::look::accent_ink(a.key, dark)).map(Hsla::from).unwrap_or(theme.background);
                let key = a.key;
                let name = t(a.name);
                div()
                    .id(SharedString::from(format!("accent-{key}")))
                    .child(hover_layer(light(SharedString::from(format!("accent-{key}")))))
                    .size(px(22.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(color)
                    .managed_tooltip(move |window, cx| crate::workbench::tip(name, window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.set_accent(key, window, cx)))
                    .child(div().size(px(14.)).rounded_full().border_2().border_color(under(SharedString::from(format!("accent-{key}")), active, ring.opacity(0.55), ring)))
            }))
            .into_any_element();
        let accent_name = t(crate::look::accent(&app.accent).name);
        let display_on = self.switch("keep-display-on", app.keep_display_on, Rc::new(|this, on, _, cx| this.set_keep_display_on(on, cx)), cx);

        let refused = self.away.refused.then(|| crate::branches::small_pill("notifications-pane", "icons/external-link.svg", t("System Settings"), Press::Quiet, false, &theme).h(CONTROL_H).on_click(|_, _, cx| crate::sys::open_url(&crate::sys::notifications_pane(), cx)));
        let notify = h_flex().gap(px(12.)).children(refused).child(self.switch("notify", app.notify, Rc::new(|this, on, _, cx| this.set_notify(on, cx)), cx)).into_any_element();
        let mut app_rows = vec![
            line(t("File browser"), None, self.file_browser_control(&theme, cx), &theme),
            line(t("Keep the display on while a session works"), None, display_on, &theme),
            line(t("Notify me when a session is done or needs me"), None, notify, &theme),
        ];
        // The Dock is the Mac's.
        if cfg!(target_os = "macos") {
            app_rows.push(line(t("Number on the Dock icon"), None, self.switch("dock-count", app.dock_count, Rc::new(|this, on, _, cx| this.set_dock_count(on, cx)), cx), &theme));
        }

        // A person's name, which Chinese has a word of its own for: the one in
        // the table is a file's.
        let name = if crate::i18n::lang().starts_with("zh") { "名字" } else { t("Name") };
        vec![
            group(Some(t("You").into()), None, vec![line(t("Picture"), None, avatar, &theme), line(name, None, self.your_name_field(cx), &theme)], &theme),
            group(Some(t("Appearance").into()), None, vec![line(t("Theme"), None, appearance, &theme), line(t("Accent"), Some(div().child(accent_name).into_any_element()), accents, &theme)], &theme),
            group(Some(t("App").into()), None, app_rows, &theme),
        ]
    }

    /// Where this computer's folders and files are chosen: Emaki's own
    /// panel or the system's dialog. A remote's are always in Emaki's.
    /// Before the choice, the reset of the folders pinned in the panel,
    /// pale while none is.
    fn file_browser_control(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let system = self.cfg.app.file_browser == crate::browser::SYSTEM;
        let choice = self.segmented(
            "file-browser",
            vec![("builtin", t("Built-in").into(), None), (crate::browser::SYSTEM, t("The System's").into(), None)],
            if system { crate::browser::SYSTEM } else { "builtin" },
            Rc::new(|this, key, _, cx| {
                this.cfg.app.file_browser = key.to_string();
                this.save_app_config();
                cx.notify();
            }),
            cx,
        );
        let none = !file_browser::places_made(cx);
        let reset = self.round_button("pinned-reset".into(), "icons/rotate.svg", t("Reset Pinned Folders").into(), false, none, theme, cx, |_, cx| file_browser::places_reset(cx));
        h_flex().gap(px(8.)).items_center().child(reset).child(div().w(CONTROL_W).child(choice)).into_any_element()
    }

    /// Fonts: the conversation's face, the CJK face behind it and the
    /// monospace face, each a tile drawn in itself, and in each a face of
    /// the system's (`custom_tile`): at the end of the CJK and monospace
    /// rows, and beside the chat font's two rows, as tall as both, since it
    /// is one more choice of the eight and of neither kind. Their sizes
    /// are the Size page's.
    fn fonts_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::fonts::{Custom, Slot, CUSTOM};
        let theme = cx.theme().clone();
        let app = self.cfg.app.clone();
        let chat_now: &str = if app.chat_font == CUSTOM { CUSTOM } else { crate::fonts::chat_face(&app.chat_font).key };
        let mono_now: &str = if self.cfg.terminal.font == CUSTOM { CUSTOM } else { crate::fonts::mono_face(&self.cfg.terminal.font).key };
        let cjk_now: &str = if app.cjk_font == CUSTOM { CUSTOM } else { crate::fonts::CJK.iter().find(|f| f.key == app.cjk_font).map(|f| f.key).unwrap_or(crate::fonts::AUTO) };
        // Auto's sample is drawn in the face the chat font gets behind it.
        let chat_serif = {
            let fonts = cx.global::<crate::fonts::ChatFonts>();
            crate::fonts::is_serif(&crate::fonts::chat_name(&app.chat_font, &fonts.custom), &fonts.custom)
        };
        // `kind`: 0 the chat face, 1 the monospace face, 2 the CJK face.
        // Each sample at a size that stands as tall as the others and fits
        // the narrowest tile: a CJK name of four characters, or five with
        // two figures.
        let sample_px = |kind: u8| match kind {
            1 => 12.,
            2 => 16.,
            _ => 20.,
        };
        let tile = |face: &'static crate::fonts::Face, now: &str, sample: &'static str, kind: u8, cx: &mut Context<Self>| {
            let (key, active) = (face.key, face.key == now);
            // A CJK tile's sample is its name in Chinese, drawn in the face
            // itself over its English name; Auto's is 汉字 in the face the
            // chat font gets.
            let (family, name, sample): (SharedString, SharedString, SharedString) = if kind == 2 {
                let name = if key == crate::fonts::AUTO { t("Auto").into() } else { face.name.into() };
                (crate::fonts::cjk_family(key, &Custom::default(), chat_serif).into(), name, crate::fonts::cjk_native(key).unwrap_or(sample).into())
            } else {
                (face.family.into(), face.name.into(), sample.into())
            };
            let slot = [Slot::Chat, Slot::Mono, Slot::Cjk][usize::from(kind)];
            self.font_tile(SharedString::from(format!("face-{key}")), Some(key), active, family, sample, sample_px(kind), name, None, &theme).on_click(cx.listener(move |this, _, window, cx| this.press_face(slot, key, window, cx)))
        };
        let tiles = |faces: &'static [crate::fonts::Face], now: &str, sample: &'static str, kind: u8, slot: Option<Slot>, cx: &mut Context<Self>| {
            let mut row = h_flex().gap(px(6.));
            for face in faces {
                row = row.child(tile(face, now, sample, kind, cx));
            }
            row.children(slot.map(|slot| self.custom_tile(slot, now == CUSTOM, sample, sample_px(kind), false, &theme, cx)))
        };
        // A kind of face, small and quiet, over its tiles.
        let kind = |name: &'static str| div().text_size(px(11.5)).text_color(theme.muted_foreground).child(name);
        // The two rows take four columns of five and the custom tile the
        // fifth: grown 4 to 1 from a basis of their three gaps and none,
        // every column is one tile's width.
        let gap = px(6.);
        let rows = v_flex()
            .flex_basis(gap * 3.)
            .flex_grow(4.)
            .min_w_0()
            .gap(gap)
            .child(kind(t("Serif")))
            .child(tiles(crate::fonts::SERIFS, chat_now, "Ag", 0, None, cx))
            .child(kind(t("Sans serif")))
            .child(tiles(crate::fonts::SANS, chat_now, "Ag", 0, None, cx));
        // Its top level with the first row's: under a label's room, kept
        // by an unseen label.
        let own = v_flex()
            .flex_basis(px(0.))
            .flex_grow(1.)
            .min_w_0()
            .gap(gap)
            .child(kind(t("Serif")).invisible())
            .child(div().flex_1().min_h_0().child(self.custom_tile(Slot::Chat, chat_now == CUSTOM, "Ag", 20., true, &theme, cx)));
        let chat = h_flex().px(px(14.)).py(px(10.)).gap(gap).items_stretch().child(rows).child(own).into_any_element();
        let mono = div().px(px(14.)).py(px(10.)).child(tiles(crate::fonts::monos(), mono_now, "fn(0) -> 1", 1, Some(Slot::Mono), cx)).into_any_element();
        // Five columns, as the chat font's and the monospace font's.
        let cjk = div().px(px(14.)).py(px(10.)).child(tiles(crate::fonts::CJK, cjk_now, "汉字", 2, Some(Slot::Cjk), cx)).into_any_element();
        vec![
            group(Some(t("Chat font").into()), self.fetch_all_pill(cx), vec![chat], &theme),
            group(Some(t("CJK font").into()), None, vec![cjk], &theme),
            group(Some(t("Monospace font").into()), None, vec![mono], &theme),
            group(None, None, vec![self.office_face(cx).into_any_element()], &theme),
        ]
    }

    /// The row for Office's own face, made as the section is first drawn.
    pub(crate) fn office_face(&mut self, cx: &mut Context<Self>) -> Entity<file_view::aptos::Aptos> {
        self.office_face.get_or_insert_with(|| cx.new(file_view::aptos::Aptos::new)).clone()
    }

    /// A face's tile: its sample drawn in it over its name, ringed in the
    /// accent while it is the one chosen. A face not fetched yet (`key`) draws
    /// its sample in the window's face, quiet, with a mark at its corner: the
    /// arrow to fetch it, or the alert when the last try failed; while it
    /// comes, a line along the tile's foot fills.
    #[allow(clippy::too_many_arguments)]
    fn font_tile(&self, id: SharedString, key: Option<&'static str>, active: bool, family: SharedString, sample: SharedString, sample_px: f32, name: SharedString, mark: Option<AnyElement>, theme: &gpui_component::Theme) -> Stateful<Div> {
        let ground = if theme.mode.is_dark() { theme.muted } else { theme.popover };
        let (primary, edge, quiet) = (theme.primary, theme.border, theme.muted_foreground);
        let there = chosen(&light(id.clone()), active);
        let pack = key.filter(|key| !crate::fonts::ready(key)).and_then(emaki_core::faces::pack);
        let ready = pack.is_none();
        let came = pack.and_then(|p| Some((*self.font_fetching.get(p.key)? as f32 / p.bytes.max(1) as f32).clamp(0., 1.)));
        let failed = came.is_none() && pack.is_some_and(|p| self.font_failed.contains(p.key));
        let words: Option<SharedString> = pack.map(|p| match came {
            Some(part) => tf("Downloading… {percent}%", &[("percent", &((part * 100.).round() as u32))]).into(),
            None if failed => t("Download failed").into(),
            None => tf("Download {size}", &[("size", &pack_size(p.bytes))]).into(),
        });
        let sign = pack.map(|_| {
            let (icon, ink) = if failed { ("icons/triangle-alert.svg", theme.danger) } else { ("icons/download.svg", quiet) };
            div().absolute().top(px(7.)).right(px(8.)).child(Icon::default().path(icon).with_size(px(12.)).text_color(ink))
        });
        let bar = came.map(|part| div().absolute().left(px(TILE_PAD)).right(px(TILE_PAD)).bottom(px(3.)).h(px(2.)).rounded_full().bg(edge).child(div().h_full().w(relative(part)).rounded_full().bg(primary)));
        v_flex()
            .id(id.clone())
            .flex_1()
            .min_w_0()
            .h(px(54.))
            .px(px(TILE_PAD))
            .justify_center()
            .gap(px(1.))
            .rounded(px(10.))
            .border_1()
            .cursor_pointer()
            .bg(ground)
            .relative()
            .border_color(mix(mix(edge, quiet, lit(&light(id.clone()))), primary, there))
            .bg(mix(ground, primary.opacity(0.08), there))
            .child(hover_layer(light(id.clone())))
            // One line, at a size that fits the narrowest tile: wrapped in
            // a narrow tile, or in a wider face drawn while its own loads,
            // the sample pushed the face's name out of the tile.
            .child(div().truncate().text_size(px(sample_px)).line_height(px(24.)).font_family(if ready { family } else { theme.font_family.clone() }).when(!ready, |d| d.text_color(quiet)).child(sample))
            // The sign of a list stands nearer the edge than words do, so the
            // longest language's name has room.
            .child(h_flex().gap(px(1.)).when(mark.is_some(), |d| d.mr(px(-5.))).items_center().child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(mix(quiet, theme.foreground, there)).child(name)).children(mark))
            .children(sign)
            .children(bar)
            .when_some(words, |d, words| d.managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx)))
    }

    /// A face's tile pressed: chosen when it is here, else fetched, and chosen
    /// once it has come.
    fn press_face(&mut self, slot: crate::fonts::Slot, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if crate::fonts::ready(key) {
            self.set_face(slot, key, Some(window), cx);
        } else {
            self.fetch_face(slot, key, true, cx);
        }
    }

    fn set_face(&mut self, slot: crate::fonts::Slot, key: &'static str, window: Option<&mut Window>, cx: &mut Context<Self>) {
        match slot {
            crate::fonts::Slot::Chat => self.set_chat_font(key, cx),
            crate::fonts::Slot::Cjk => self.set_cjk_font(key, cx),
            crate::fonts::Slot::Mono => self.set_mono_font(key, window, cx),
        }
    }

    fn face_of(&self, slot: crate::fonts::Slot) -> &str {
        match slot {
            crate::fonts::Slot::Chat => &self.cfg.app.chat_font,
            crate::fonts::Slot::Cjk => &self.cfg.app.cjk_font,
            crate::fonts::Slot::Mono => &self.cfg.terminal.font,
        }
    }

    /// Every face on the page that is not here, with the row each is in.
    fn faces_missing() -> Vec<(crate::fonts::Slot, &'static str)> {
        use crate::fonts::{Slot, CJK, MONOS, SANS, SERIFS};
        let rows = [(Slot::Chat, SERIFS), (Slot::Chat, SANS), (Slot::Cjk, CJK), (Slot::Mono, MONOS)];
        rows.iter().flat_map(|(slot, faces)| faces.iter().map(move |f| (*slot, f.key))).filter(|(_, key)| !crate::fonts::ready(key)).collect()
    }

    /// Download All, at the first group's title's right while a face is not
    /// here: a press fetches them all, each tile showing its own coming, and
    /// chooses none.
    fn fetch_all_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let missing = Self::faces_missing();
        if missing.is_empty() {
            return None;
        }
        let busy = missing.iter().all(|(_, key)| self.font_fetching.contains_key(key));
        let bytes: u64 = missing.iter().filter_map(|(_, key)| emaki_core::faces::pack(key)).map(|p| p.bytes).sum();
        let words: SharedString = tf("Download {size}", &[("size", &pack_size(bytes))]).into();
        let pill = crate::branches::small_pill("fetch-all", "icons/download.svg", t("Download All"), Press::Quiet, busy, cx.theme());
        Some(
            pill.when(!busy, |d| {
                d.managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx)).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    for (slot, key) in Self::faces_missing() {
                        this.fetch_face(slot, key, false, cx);
                    }
                }))
            })
            .into_any_element(),
        )
    }

    /// The faces the settings name that are not on the disk, fetched at the
    /// launch: one chosen in a version that carried it, or whose files were
    /// cleared, comes back without a press.
    pub(crate) fn fetch_chosen(&mut self, cx: &mut Context<Self>) {
        for (slot, key) in crate::fonts::wanted(&self.cfg.app, &self.cfg.terminal) {
            self.fetch_face(slot, key, false, cx);
        }
    }

    /// A face's pack fetched off the window's thread, its tile drawn again as
    /// the bytes come. Once it is here it is read in, and, when `choose`,
    /// chosen, unless another face was chosen in its row meanwhile; the window
    /// is set again either way, since another was standing in for it.
    fn fetch_face(&mut self, slot: crate::fonts::Slot, key: &'static str, choose: bool, cx: &mut Context<Self>) {
        let Some(pack) = emaki_core::faces::pack(key) else { return };
        if self.font_fetching.contains_key(key) {
            return;
        }
        self.font_failed.remove(key);
        let (step, mut heard) = steps(pack.bytes);
        self.font_fetching.insert(key, 0);
        let before = self.face_of(slot).to_string();
        cx.notify();
        let fetch = cx.background_spawn(async move { emaki_core::faces::fetch(pack, &|n, _| step(n)) });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(n) = heard.next().await {
                let _ = this.update(cx, |this, cx| {
                    this.font_fetching.insert(key, n);
                    cx.notify();
                });
            }
            let got = fetch.await;
            if got.is_ok() {
                cx.update(|cx| crate::fonts::add_fetched(key, cx));
            }
            let _ = this.update(cx, |this, cx| {
                this.font_fetching.remove(key);
                match got {
                    Ok(()) if choose && (this.face_of(slot) == before || this.face_of(slot) == key) => this.set_face(slot, key, None, cx),
                    Ok(()) => this.faces_came(cx),
                    Err(e) => {
                        eprintln!("emaki: {key} was not fetched: {e}");
                        this.font_failed.insert(key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A face of the system's: drawn in it and named, or "Custom" while
    /// none was chosen. A press chooses it when it has a face and is not
    /// chosen; otherwise, or pressed again, it opens the list of the
    /// system's faces (`render_font_list`). `tall` fills the room it is
    /// given, with a larger sample.
    #[allow(clippy::too_many_arguments)]
    fn custom_tile(&self, slot: crate::fonts::Slot, active: bool, sample: &'static str, sample_px: f32, tall: bool, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let chosen = crate::fonts::Custom::of(&self.cfg.app, &self.cfg.terminal);
        let family = slot.family(&chosen).to_string();
        let none = family.is_empty();
        // Named in its own language and in English where it has both, and
        // drawn in the style chosen, which is named after it.
        let about = crate::fonts::about(&family);
        let style = about.styles.iter().find(|s| s.ps == slot.style(&chosen)).map(|s| s.name.clone());
        // A CJK face's name in its own language is its sample, as on the
        // other CJK tiles, with the English under it, or the style chosen,
        // which the sample cannot show: the two names and the style would
        // not fit one column. All of it is the tile's hover.
        let cjk_name = (slot == crate::fonts::Slot::Cjk).then(|| about.native.clone()).flatten();
        let full: Option<SharedString> = (!none).then(|| {
            let both = crate::fonts::both_names(about.native.as_deref(), &family);
            match &style {
                Some(s) => format!("{both} · {s}").into(),
                None => both.into(),
            }
        });
        let (name, style): (SharedString, Option<String>) = match (&cjk_name, none) {
            (_, true) => (t("Custom").into(), style),
            (Some(_), _) => (style.clone().unwrap_or_else(|| family.clone()).into(), None),
            (None, _) => (crate::fonts::both_names(about.native.as_deref(), &family).into(), style),
        };
        // A long name drawn smaller, so it fits beside the × in the corner:
        // a CJK character an em wide, anything else about half.
        let sample_px = match (&cjk_name, self.font_tiles.borrow().get(&slot)) {
            (Some(n), Some(b)) => {
                let ems: f32 = n.chars().map(|c| if c.is_ascii() { 0.55 } else { 1. }).sum();
                let room = f32::from(b.size.width) - 2. * TILE_PAD - 14.;
                sample_px.min((room / ems.max(1.)).floor()).max(11.)
            }
            _ => sample_px,
        };
        let sample: SharedString = cjk_name.unwrap_or_else(|| sample.to_string()).into();
        let face: SharedString = if none {
            theme.font_family.clone()
        } else {
            let fonts = &cx.global::<crate::fonts::ChatFonts>().custom;
            match slot {
                crate::fonts::Slot::Chat => fonts.chat_family(),
                crate::fonts::Slot::Cjk => fonts.cjk_family(),
                crate::fonts::Slot::Mono => fonts.mono_family(),
            }
            .to_string()
            .into()
        };
        let open = self.font_list.as_ref().is_some_and(|l| l.slot == slot);
        let tiles = self.font_tiles.clone();
        let quiet = theme.muted_foreground;
        // The style chosen and the sign that it opens a list, after its
        // name.
        let mark = h_flex()
            .flex_shrink_0()
            .gap(px(4.))
            .items_center()
            .children(style.map(|s| div().text_size(px(11.5)).text_color(quiet).child(s)))
            .child(Icon::default().path("icons/chevrons-up-down.svg").with_size(px(11.)).flex_shrink_0().text_color(quiet))
            .into_any_element();
        // A face chosen can be put away by the × at the tile's corner,
        // there only while there is one, and coming and going over a
        // moment. Small and in the very corner, it stands over the
        // sample's line: lower, it met the monospace sample's end.
        let clear_key = format!("font-clear-{slot:?}");
        let moving = self.amount(&clear_key, !none, cx);
        let clear = (!none || moving.is_some()).then(|| {
            let ink = theme.foreground;
            div()
                .id(SharedString::from(format!("{clear_key}-x")))
                .absolute()
                .top(px(3.))
                .right(px(3.))
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .inks(light(SharedString::from(format!("{clear_key}-x"))), quiet, ink)
                .managed_tooltip(|window, cx| crate::workbench::tip(t("Clear"), window, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    swallow_click(window, cx);
                    if !none {
                        this.clear_custom_font(slot, window, cx);
                    }
                }))
                .child(Icon::default().path("icons/close.svg").with_size(px(10.)))
                // Off the presence's clock on the button itself: an id
                // with the change's number gave it a new one as it came to
                // rest (`docs/design.md`, A motion keeps no id).
                .when_some(moving, |d, k| d.opacity(k).child(crate::workbench::next_frame()))
        });
        let tile = if tall {
            let (primary, edge) = (theme.primary, theme.border);
            let ground = if theme.mode.is_dark() { theme.muted } else { theme.popover };
            v_flex()
                .id(SharedString::from(format!("face-custom-{slot:?}")))
                .size_full()
                .px(px(TILE_PAD))
                .justify_center()
                .gap(px(4.))
                .rounded(px(10.))
                .border_1()
                .cursor_pointer()
                .bg(ground)
                .border_color(if active || open { primary } else { edge })
                .when(active || open, |d| d.bg(primary.opacity(0.08)))
                .when(!(active || open), |d| d.border_color(toward(if active || open { primary } else { edge }, quiet, SharedString::from(format!("face-custom-{slot:?}")))).child(hover_layer(light(SharedString::from(format!("face-custom-{slot:?}"))))))
                .child(div().whitespace_nowrap().overflow_hidden().text_size(px(30.)).line_height(px(38.)).font_family(face).child(sample))
                .child(h_flex().mr(px(-5.)).gap(px(1.)).items_center().child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(if active { theme.foreground } else { quiet }).child(name)).child(mark))
        } else {
            self.font_tile(SharedString::from(format!("face-custom-{slot:?}")), None, active || open, face, sample, sample_px, name, Some(mark), theme)
        };
        tile.relative()
            // While none was chosen, the sample is the list's sign.
            .when(none, |d| d.text_color(quiet))
            .when_some(full, |d, full| d.managed_tooltip(move |window, cx| crate::workbench::tip(full.clone(), window, cx)))
            .children(clear)
            .child(canvas(move |b, _, _| { tiles.borrow_mut().insert(slot, b); }, |_, _, _, _| {}).absolute().inset_0())
            .child(gpui::mark("font-tile"))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                if !family.is_empty() && !active {
                    match slot {
                        crate::fonts::Slot::Chat => this.set_chat_font(crate::fonts::CUSTOM, cx),
                        crate::fonts::Slot::Cjk => this.set_cjk_font(crate::fonts::CUSTOM, cx),
                        crate::fonts::Slot::Mono => this.set_mono_font(crate::fonts::CUSTOM, Some(window), cx),
                    }
                } else {
                    this.font_list_open(slot, window, cx);
                }
            }))
            .into_any_element()
    }

    /// The list of the system's faces for `slot`, its search empty and
    /// its keyboard there, the face chosen in view and its family open
    /// where a style of it was chosen. The families are read the first
    /// time, off the main thread.
    pub(super) fn font_list_open(&mut self, slot: crate::fonts::Slot, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings_lists(cx);
        let serial = self.menu_serial.wrapping_add(1);
        self.menu_serial = serial;
        let chosen = crate::fonts::Custom::of(&self.cfg.app, &self.cfg.terminal);
        let (family, style) = (slot.family(&chosen).to_string(), slot.style(&chosen).to_string());
        let open = (!style.is_empty()).then(|| family.clone());
        self.font_list = Some(FontList { slot, by: self.font_tiles.borrow().get(&slot).copied().unwrap_or_default(), hung: Hung::default(), at: 0, serial, open, closing: None, turn: None });
        if let Some(query) = self.font_query.clone() {
            query.update(cx, |s, cx| s.set_value("", window, cx));
            let handle = query.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        self.font_list_show_chosen(&family, &style, cx);
        if self.font_families.is_none() && !self.font_families_reading {
            self.font_families_reading = true;
            #[cfg(target_os = "macos")]
            let read = cx.background_spawn(async move { crate::fonts::system_families() });
            #[cfg(not(target_os = "macos"))]
            let read = {
                let names = cx.text_system().all_font_names();
                cx.background_spawn(async move { crate::fonts::system_families_of(names) })
            };
            cx.spawn(async move |this, cx| {
                let families = read.await;
                let _ = this.update(cx, |this, cx| {
                    this.font_families_reading = false;
                    this.font_families = Some(Rc::new(families));
                    this.font_list_show_chosen(&family, &style, cx);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// ↑ and ↓ on the face chosen, its row in view.
    fn font_list_show_chosen(&mut self, family: &str, style: &str, cx: &App) {
        let Some(list) = self.font_list.clone() else { return };
        let rows = self.font_list_rows(&list, cx);
        self.font_list_scroll.reset(rows.iter().filter(|r| matches!(r, FontRow::Family(_))).count());
        let ix = rows.iter().position(|r| match r {
            FontRow::Family(f) => style.is_empty() && f == family,
            FontRow::Style(f, s) => f == family && s.ps == style,
        });
        if let Some(ix) = ix {
            if let Some(list) = self.font_list.as_mut() {
                list.at = ix;
            }
            // A few families over it, so it stands toward the middle.
            self.font_list_scroll.scroll_to(gpui::ListOffset { item_ix: font_item_of(&rows, ix).saturating_sub(4), offset_in_item: px(0.) });
        }
    }

    /// Words typed in the list's search: ↑ and ↓ from the top again, and
    /// the one family they leave, where they leave one, open.
    pub(super) fn font_list_typed(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = self.font_list.clone() {
            let rows = self.font_list_rows(&FontList { open: None, closing: None, ..list }, cx);
            self.font_list_scroll.reset(rows.len());
            let only = match rows.as_slice() {
                [FontRow::Family(f)] => Some(f.clone()),
                _ => None,
            };
            if let Some(list) = self.font_list.as_mut() {
                list.at = 0;
                list.open = only;
                list.closing = None;
                list.turn = None;
            }
        }
        self.font_list_scroll.scroll_to(gpui::ListOffset::default());
        cx.notify();
    }

    /// → on a family with styles opens it; ← on an open family, or on
    /// one of its styles, shuts it and stands on the family. Anything
    /// else is the search field's caret moving. True where the list took
    /// the key.
    fn font_list_turn(&mut self, open: bool, cx: &mut Context<Self>) -> bool {
        let Some(list) = self.font_list.clone() else { return false };
        let rows = self.font_list_rows(&list, cx);
        let Some(row) = rows.get(list.at) else { return false };
        let several = |f: &str| self.font_families.as_ref().is_some_and(|fams| fams.styles(f).len() > 1);
        let family = match (row, open) {
            (FontRow::Family(f), true) if several(f) && list.open.as_ref() != Some(f) => f.clone(),
            (FontRow::Family(f), false) if list.open.as_ref() == Some(f) => f.clone(),
            (FontRow::Style(f, _), false) if list.open.as_ref() == Some(f) => f.clone(),
            _ => return false,
        };
        self.font_list_toggle(family.clone(), cx);
        if let Some(list) = self.font_list.as_mut() {
            if let Some(ix) = rows.iter().position(|r| *r == FontRow::Family(family.clone())) {
                list.at = ix;
                self.font_list_scroll.scroll_to_reveal_item(font_item_of(&rows, ix));
            }
        }
        true
    }

    /// What the list shows now: its kind's families narrowed by what is
    /// typed, in any of a family's names or by how a Chinese one sounds;
    /// and under a family that is open, its styles. A family shutting
    /// keeps its styles while they go.
    fn font_list_rows(&self, list: &FontList, cx: &App) -> Vec<FontRow> {
        let Some(families) = &self.font_families else { return Vec::new() };
        let typed = self.font_query.as_ref().map(|q| q.read(cx).value().trim().to_string()).unwrap_or_default();
        let native = |f: &str| families.about.get(f).and_then(|a| a.native.as_deref()).unwrap_or("").to_string();
        let matched: Vec<&String> = families.of(list.slot.kinds()).iter().filter(|f| typed.is_empty() || file_view::font_list::goes_by(&[f.as_str(), &native(f)], &typed)).collect();
        let mut rows = Vec::with_capacity(matched.len());
        for family in matched {
            rows.push(FontRow::Family(family.clone()));
            let shows = [list.open.as_ref(), list.closing.as_ref()].into_iter().flatten().any(|f| f == family);
            if shows {
                rows.extend(families.styles(family).iter().map(|style| FontRow::Style(family.clone(), style.clone())));
            }
        }
        rows
    }

    /// A family's styles opened under it, or shut; one family is open at
    /// a time. They come and go over a moment, and the list's height with
    /// them.
    fn font_list_toggle(&mut self, family: String, cx: &mut Context<Self>) {
        let Some(list) = self.font_list.clone() else { return };
        let opening = list.open.as_ref() != Some(&family);
        let turn = list.turn.as_ref().map_or(1, |(_, _, n, _)| n.wrapping_add(1));
        let mut next = list;
        next.closing = next.open.take();
        if opening {
            next.open = Some(family.clone());
        }
        next.turn = Some((family, opening, turn, std::time::Instant::now()));
        let n = self.font_list_rows(&next, cx).len();
        next.at = next.at.min(n.saturating_sub(1));
        self.font_list = Some(next);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLD_ANIM).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(list) = this.font_list.as_mut().filter(|l| l.turn.as_ref().is_some_and(|(_, _, n, _)| *n == turn)) {
                    list.closing = None;
                    list.turn = None;
                    this.font_list_scroll.remeasure();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The row at `ix` of the list, or the one ↑ and ↓ are on, chosen: a
    /// family as it is, or one style of it.
    pub(super) fn font_list_choose(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.font_list.clone() else { return };
        let rows = self.font_list_rows(&list, cx);
        let Some(row) = rows.get(ix.unwrap_or(list.at.min(rows.len().saturating_sub(1)))).cloned() else { return };
        self.font_list = None;
        window.focus(&self.settings_focus, cx);
        let (family, style) = match row {
            FontRow::Family(f) => (f, String::new()),
            FontRow::Style(f, s) => (f, s.ps),
        };
        self.set_custom_font(list.slot, family, style, window, cx);
    }

    /// ↑ and ↓ in the list's field move through what it shows.
    fn font_list_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(list) = self.font_list.clone() else { return };
        let rows = self.font_list_rows(&list, cx);
        let n = rows.len();
        let Some(list) = self.font_list.as_mut() else { return };
        if n == 0 {
            return;
        }
        list.at = (list.at as isize + by).clamp(0, n as isize - 1) as usize;
        let item = font_item_of(&rows, list.at);
        self.font_list_scroll.scroll_to_reveal_item(item);
        cx.notify();
    }

    /// The list of the system's faces, hanging off its tile: a search
    /// field over the families, each named in its own language and in
    /// English where it has both; a family with several styles opens to
    /// them at its chevron, as Font Book's do, and the face or style
    /// chosen is ticked. Only the rows in view are drawn, and each in the
    /// window's face: drawn in its own, every face scrolled past would be
    /// loaded and kept.
    fn render_font_list(&self, list: FontList, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let view = window.viewport_size();
        let by = list.hung.bounds(list.by);
        let rows = Rc::new(self.font_list_rows(&list, cx));
        let chosen = crate::fonts::Custom::of(&self.cfg.app, &self.cfg.terminal);
        let (now, now_style) = (list.slot.family(&chosen).to_string(), list.slot.style(&chosen).to_string());
        let (w, gap) = (px(320.), px(6.));
        let left = by.left().min(view.width - px(12.) - w).max(px(12.));
        // Below the tile where there is the room, else over it.
        let below = view.height - by.bottom() - gap - px(12.);
        let above = by.top() - gap - px(12.);
        let up = below < px(260.) && above > below;
        let most = if up { above } else { below }.min(px(380.));
        const ROW_H: f32 = 30.;
        let list_h = (most - px(48.)).max(px(ROW_H * 3.));
        let field = div()
            .px(px(8.))
            .pb(px(6.))
            // Taken before the field, whose own ↑ and ↓ go to its start
            // and end.
            .capture_action(cx.listener(|this, _: &gpui_component::input::MoveUp, _, cx| {
                this.font_list_step(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::MoveDown, _, cx| {
                this.font_list_step(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::MoveRight, _, cx| {
                if this.font_list_turn(true, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::MoveLeft, _, cx| {
                if this.font_list_turn(false, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(self.font_query.as_ref().map(|q| {
                h_flex()
                    .h(px(30.))
                    .px(px(8.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(8.))
                    .bg(gpui_component::input::ground(&theme))
                    .child(Icon::default().path("icons/search.svg").with_size(px(13.)).text_color(theme.muted_foreground))
                    .child(div().flex_1().min_w_0().track_focus(&q.read(cx).focus_handle(cx)).child(Input::new(q).appearance(false).bordered(false).px_0().on_secondary_click(self.input_menu(q, false, cx))))
            }));
        let body: AnyElement = match self.font_families.clone() {
            None => div().px(px(14.)).py(px(10.)).text_size(px(12.5)).text_color(theme.muted_foreground).child(t("Reading fonts…")).into_any_element(),
            Some(_) if rows.is_empty() => div().px(px(14.)).py(px(10.)).text_size(px(12.5)).text_color(theme.muted_foreground).child(t("No font matches")).into_any_element(),
            Some(families) => {
                let (at, slot) = (list.at, list.slot);
                let dark = theme.mode.is_dark();
                let this = cx.entity().downgrade();
                // The list's items are the families, each with the styles
                // that show under it: the rows of the flat list (`rows`)
                // a family and the styles after it, by where each stands.
                let mut items: Vec<(usize, String, Vec<(usize, crate::fonts::Style)>)> = Vec::new();
                for (ix, row) in rows.iter().enumerate() {
                    match row {
                        FontRow::Family(f) => items.push((ix, f.clone(), Vec::new())),
                        FontRow::Style(_, st) => {
                            if let Some(item) = items.last_mut() {
                                item.2.push((ix, st.clone()));
                            }
                        }
                    }
                }
                // A family opening or shutting: how far, eased, and so how
                // tall its styles stand and how far its chevron has turned.
                // The list measures that family again at every frame
                // until it stands still.
                let turn = list.turn.clone().map(|(f, opening, _, at)| (f, opening, crate::workbench::run(at, FOLD_ANIM).0));
                let open_share = {
                    let (open, closing, turn) = (list.open.clone(), list.closing.clone(), turn.clone());
                    move |family: &str| -> f32 {
                        match &turn {
                            Some((f, true, e)) if f == family => *e,
                            _ if closing.as_deref() == Some(family) => 1. - turn.as_ref().map_or(1., |t| t.2),
                            _ if open.as_deref() == Some(family) => 1.,
                            _ => 0.,
                        }
                    }
                };
                if turn.as_ref().is_some_and(|t| t.2 < 1.) {
                    self.font_list_scroll.remeasure();
                    window.request_animation_frame();
                }
                let content: f32 = items.iter().map(|(_, f, styles)| ROW_H + ROW_H * styles.len() as f32 * open_share(f)).sum();
                let items = Rc::new(items);
                let quarter = std::f32::consts::FRAC_PI_2;
                let row_of = {
                    let this = this.clone();
                    move |ix: usize, name: String, style_row: bool, chosen: bool, chevron: Option<AnyElement>, theme: &gpui_component::Theme| {
                        let this = this.clone();
                        h_flex()
                            .id(("font-row", ix))
                            .h(px(ROW_H))
                            .flex_shrink_0()
                            .w_full()
                            .pl(px(if style_row { 30. } else { 4. }))
                            .pr(px(10.))
                            .gap(px(4.))
                            .items_center()
                            .rounded(px(7.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .lights_or(light(("font-row", ix)), ix == at, if dark { theme.foreground.opacity(0.06) } else { theme.muted }, if dark { theme.foreground.opacity(0.11) } else { theme.list_hover })
                            .when(!style_row, |d| d.child(div().size(px(18.)).flex_shrink_0().children(chevron)))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .when(chosen, |d| d.child(Icon::new(IconName::Check).with_size(px(12.)).text_color(theme.link)))
                            .on_click(move |_, window, cx| {
                                swallow_click(window, cx);
                                let _ = this.update(cx, |this, cx| {
                                    if this.font_list.as_ref().is_some_and(|l| l.slot == slot) {
                                        this.font_list_choose(Some(ix), window, cx);
                                    }
                                });
                            })
                    }
                };
                let draw = gpui::list(self.font_list_scroll.clone(), move |item, _window, cx| {
                    let theme = cx.theme().clone();
                    let Some((ix, family, styles)) = items.get(item).cloned() else { return div().into_any_element() };
                    let share = open_share(&family);
                    // The chevron of a family with styles, turned down as
                    // far as they show; a box as wide where it has none,
                    // so every name starts at one edge.
                    let chevron = (families.styles(&family).len() > 1).then(|| {
                        let this = this.clone();
                        let family = family.clone();
                        div()
                            .id(("font-open", ix))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .inks(light(("font-open", ix)), theme.muted_foreground, theme.foreground)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                swallow_click(window, cx);
                                let family = family.clone();
                                let _ = this.update(cx, |this, cx| this.font_list_toggle(family, cx));
                            })
                            .child(Icon::new(IconName::ChevronRight).with_size(px(12.)).rotate(gpui::radians(quarter * share)))
                            .into_any_element()
                    });
                    let head = row_of(ix, families.shown(&family), false, family == now && now_style.is_empty(), chevron, &theme);
                    // Its styles, in a box as tall as they show: it grows
                    // from nothing as the family opens and the families
                    // under it move down with it, and shrinks as it shuts.
                    let block = (!styles.is_empty()).then(|| {
                        div()
                            .h(px(ROW_H * styles.len() as f32 * share))
                            .overflow_hidden()
                            .child(v_flex().children(styles.iter().map(|(sx, st)| row_of(*sx, st.name.clone(), true, family == now && st.ps == now_style, None, &theme))))
                    });
                    v_flex().w_full().px(px(5.)).child(head).children(block).into_any_element()
                })
                .size_full();
                div().relative().h(px(content).min(list_h)).child(draw).flashing_scrollbar(&self.font_list_scroll).into_any_element()
            }
        };
        let card = v_flex()
            .id(("font-card", list.serial as usize))
            .absolute()
            .w(w)
            .pt(px(8.))
            .pb(px(5.))
            .overflow_hidden()
            .rounded(px(12.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .left(left)
            .map(|d| if up { d.bottom(view.height - by.top() + gap) } else { d.top(by.bottom() + gap) })
            .on_mouse_down(MouseButton::Left, |_, window, cx| swallow_click(window, cx))
            .child(field)
            .child(body)
            .with_animation(ElementId::Name(format!("font-list-in-{}", list.serial).into()), Animation::new(MENU_IN).with_easing(ease_out_quint()), move |d, t| d.opacity(t));
        let close = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.font_list = None;
            window.focus(&this.settings_focus, cx);
            cx.notify();
        };
        let card = hanging(&list.hung, list.by, told(cx, close), card);
        let shut = move |this: &mut Self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>| close(this, window, cx);
        div().id("font-list-sheet").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)).child(card).into_any_element()
    }

    /// Fonts, Size: a preset for every place at once, and each place's
    /// size under it, which a preset sets. Custom is the person's own,
    /// set here by a step or by what is typed, and kept while a preset is
    /// chosen; under a preset the sizes are its and are only shown.
    fn text_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let mut sizes = self.cfg.app.text_sizes();
        let now = match self.cfg.app.chat_size.as_str() {
            "small" => "small",
            "large" => "large",
            "custom" => "custom",
            _ => "medium",
        };
        let presets = div()
            .w(CONTROL_W)
            .child(self.segmented("size", vec![("small", t("Small").into(), None), ("medium", t("Medium").into(), None), ("large", t("Large").into(), None), ("custom", t("Custom").into(), None)], now, Rc::new(|this, key, _, cx| this.set_chat_size(key, cx)), cx))
            .into_any_element();
        let custom = now == "custom";
        let rows = SIZE_PLACES
            .iter()
            .map(|(key, name)| {
                let value = *size_field(&mut sizes, key);
                let control = h_flex().gap(px(8.)).items_center().children(self.size_reset(key, value, custom, cx)).child(self.stepper(key, value, custom, cx)).into_any_element();
                line(t(name), None, control, &theme)
            })
            .collect();
        vec![group(None, None, vec![line(t("Size"), None, presets, &theme)], &theme), group(None, None, rows, &theme)]
    }

    /// Under Custom, beside a size not Medium's: a button that puts it
    /// back to Medium's, which is Custom's own until it is changed. It
    /// comes and goes in motion (`presence`).
    fn size_reset(&self, key: &'static str, value: f32, custom: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let medium = *size_field(&mut emaki_core::config::TextSizes::MEDIUM.clone(), key);
        let shown = custom && value != medium;
        let id = format!("size-reset-{key}");
        let moving = self.presence(&id, shown, cx);
        if !shown && moving.is_none() {
            return None;
        }
        let theme = cx.theme().clone();
        let hover = theme.foreground.opacity(0.07);
        let tip: SharedString = tf("Reset to {size} pt", &[("size", &size_words(medium))]).into();
        let button = div()
            .id(SharedString::from(id.clone()))
            .size(px(26.))
            .flex_shrink_0()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .when(shown, |d| {
                d.cursor_pointer().lights(light(SharedString::from(id.clone())), hover).on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.set_text_size(|s| *size_field(s, key) = medium, cx);
                }))
            })
            .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
            .child(Icon::default().path("icons/rotate.svg").with_size(px(14.)).text_color(theme.muted_foreground));
        Some(match moving {
            Some((coming, _)) => button.opacity(Self::amount_of(coming, self.progress(&id))).child(crate::workbench::next_frame()).into_any_element(),
            None => button.into_any_element(),
        })
    }

    /// A size in points: a step down, the number in a field of its own
    /// with "pt" after it, and a step up, on the track a choice has
    /// (`segmented`). A step is a whole point; a tenth is only typed.
    /// Not `live`, it shows a preset's size and nothing in it moves it.
    fn stepper(&self, key: &'static str, value: f32, live: bool, cx: &mut Context<Self>) -> AnyElement {
        use emaki_core::config::TextSizes;
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let track = if dark { theme.tab_bar_segmented } else { theme.muted };
        let plate = if dark { theme.secondary_active } else { theme.popover };
        let step = |up: bool, icon: &'static str| {
            let to = TextSizes::step(value, up);
            let able = live && to != value;
            div()
                .id(SharedString::from(format!("size-{key}-{}", if up { "up" } else { "down" })))
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .when(able, |d| {
                    d.cursor_pointer().lights(light(SharedString::from(format!("size-{key}-{}", if up { "up" } else { "down" }))), plate).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.set_text_size(|s| *size_field(s, key) = to, cx);
                    }))
                })
                .child(Icon::default().path(icon).with_size(px(13.)).text_color(if able { theme.foreground } else { theme.muted_foreground.opacity(0.5) }))
        };
        let down = step(false, "icons/minus.svg");
        let up = step(true, "icons/plus.svg");
        // The number in the window's face, a weight over the words, in
        // the middle of its box and in full ink: under a preset only the
        // steps are quiet, and the field has no plate to type on.
        let face = theme.font_family.clone();
        let number = match self.size_inputs.iter().find(|(k, _)| *k == key).filter(|_| live) {
            Some((_, input)) => div()
                .id(SharedString::from(format!("size-{key}-field")))
                .track_focus(&input.read(cx).focus_handle(cx))
                .role(Role::TextInput)
                .aria_label(SIZE_PLACES.iter().find(|(k, _)| *k == key).map(|(_, n)| t(n)).unwrap_or(""))
                .aria_value(input.read(cx).value().to_string())
                .w(px(42.))
                .h(px(22.))
                .px(px(5.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .bg(plate)
                .cursor_text()
                .font_family(face)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.))
                .text_color(theme.foreground)
                // The number stands where a preset's does, at its size.
                .child(Input::new(input).in_place().text_center())
                .into_any_element(),
            None => div().w(px(42.)).text_center().font_family(face).font_weight(FontWeight::MEDIUM).text_size(px(13.)).text_color(theme.foreground).child(size_words(value)).into_any_element(),
        };
        h_flex()
            .w(px(140.))
            .h(CONTROL_H)
            .p(px(3.))
            .gap(px(4.))
            .rounded(px(8.))
            .bg(track)
            .items_center()
            .child(down)
            .child(h_flex().flex_1().justify_center().items_center().gap(px(3.)).child(number).child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child("pt")))
            .child(up)
            .into_any_element()
    }

    /// Conversation: how its tool calls are drawn and what sends a message,
    /// then what stands around it, over a picture of the window.
    fn conversation_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let fold = self.switch("fold-runs", self.cfg.app.fold_runs, Rc::new(|this, on, _, cx| this.set_fold_runs(on, cx)), cx);
        // The key that sends, drawn as the keyboard has it (`key_text`:
        // the Mac's signs on a Mac, Ctrl in words elsewhere), with what
        // makes a new line under its name.
        let enter_sends = self.cfg.app.send_key == "enter";
        let send = div().w(CONTROL_W).child(self.segmented("send-key", vec![("cmd-enter", "⌘↩".into(), None), ("enter", "↩".into(), None)], if enter_sends { "enter" } else { "cmd-enter" }, Rc::new(|this, key, _, cx| this.set_send_key(key, cx)), cx)).into_any_element();
        let send_note = key_text_wrap(if enter_sends { t("⇧↩ for a new line") } else { t("↩ or ⇧↩ for a new line") }).into_any_element();
        vec![
            group(
                None,
                None,
                vec![
                    line(t("Fold runs of tool calls"), Some(div().child(t("Three or more in a row show as one row that opens.")).into_any_element()), fold, &theme),
                    line(t("Send with"), Some(send_note), send, &theme),
                ],
                &theme,
            ),
            self.panels_group(window, cx),
        ]
    }

    /// Writing: the check on what is typed and its language, capitals, how
    /// its markdown is drawn, and what comes next.
    fn writing_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let app = self.cfg.app.clone();
        let spelling = app.check_writing;
        let check = self.switch("check-writing", spelling, Rc::new(|this, on, _, cx| this.set_writing(|a| a.check_writing = on, cx)), cx);
        // Dimmed and out of the pointer's reach while the check is off, as the
        // formatters' are.
        let chosen = emaki_core::check::choice(&app.check_language);
        let name = emaki_core::check::choices().find(|(key, _)| *key == chosen).map_or(emaki_core::check::AUTO.1, |(_, name)| name);
        let language = self.pick_field(PickFor::Writing, "writing-language", writing_flag(chosen), PillText::plain(t(name).into()), cx);
        let language = div().relative().w(CONTROL_W).when(!spelling, |d| d.opacity(0.45)).child(language).when(!spelling, |d| d.child(div().absolute().inset_0().occlude())).into_any_element();
        // Said only where a choice does nothing: off a Mac.
        let language_note = (!crate::sys::SYSTEM_SPELLING).then(|| div().child(t("Spanish, French and German are checked on a Mac only.")).into_any_element());
        let capitals = self.switch("auto-capitalize", app.auto_capitalize, Rc::new(|this, on, _, cx| this.set_writing(|a| a.auto_capitalize = on, cx)), cx);

        let live_markdown = self.switch("live-markdown", app.live_markdown, Rc::new(|this, on, _, cx| this.set_writing(|a| a.live_markdown = on, cx)), cx);

        let whose = crate::copilot::agent_of(&self.cfg);
        let suggest = self.switch("suggest-on", app.suggest, Rc::new(|this, on, _, cx| this.set_suggest(on, None, cx)), cx);
        let from = self.segmented(
            "suggest-from",
            ::copilot::Agent::ALL.map(|a| (a.key(), a.name().to_string(), None)).to_vec(),
            whose.key(),
            Rc::new(|this, key, _, cx| this.set_suggest(this.cfg.app.suggest, ::copilot::Agent::of(key), cx)),
            cx,
        );
        // Beside the group's name, where there is room for it in every state.
        let why = self.suggest_why();
        let trouble = why.clone().and_then(|why| suggest_trouble(whose, why)).map(|why| div().id("suggest-trouble").min_w_0().truncate().text_size(px(11.5)).text_color(theme.danger).child(why).into_any_element());
        // Where the words go is the one thing a person has to know before
        // they turn it on.
        let sent = div().child(tf("The words around the caret are sent to {maker}.", &[("maker", &whose.maker())])).into_any_element();
        // Its model is the agent's for all that is asked of it: shown here,
        // set in Agents.
        let mut stands = std::mem::take(&mut self.suggest_stands);
        let model = div().w(CONTROL_W).child(stands.drawn(Stands::of(whose, why.as_ref()), px(0.), |s, _| match s {
            Stands::Models(who) => {
                let name = self.helper_model_name(emaki_core::explain::window_agent(who));
                let pill = crate::branches::small_pill("suggest-model", "icons/cube.svg", name, Press::Quiet, false, &theme).h(CONTROL_H).on_click(cx.listener(|this, _, _, cx| this.settings_go("agents", cx)));
                h_flex().justify_end().child(pill).into_any_element()
            }
            // Both are done on the agent's own page, with the terminal beside
            // its steps.
            Stands::Missing(who) => stands_row(t("Not installed"), self.agent_pill("suggest-set-up", "icons/sparkles.svg", t("Set up"), who, cx), &theme),
            Stands::SignedOut(who) => stands_row(t("Not signed in"), self.agent_pill("suggest-sign-in", "icons/log-in.svg", t("Sign in"), who, cx), &theme),
        }));
        self.suggest_stands = stands;
        vec![
            group(None, None, vec![line(t("Check spelling and grammar"), None, check, &theme), line(t("Language"), language_note, language, &theme), line(t("Auto-capitalization"), None, capitals, &theme), line(t("Live markdown"), None, live_markdown, &theme)], &theme),
            group(
                Some(t("Suggestions").into()),
                trouble,
                vec![line(t("Suggest what comes next"), Some(sent), suggest, &theme), line(t("Written by"), None, div().w(CONTROL_W).child(from).into_any_element(), &theme), line(t("Model"), None, model.into_any_element(), &theme)],
                &theme,
            ),
        ]
    }

    /// A pill that goes to an agent's own page, in the main window.
    fn agent_pill(&self, id: &'static str, icon: &'static str, words: &'static str, agent: ::copilot::Agent, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let page = emaki_core::agents::by_id(emaki_core::explain::window_agent(agent).as_str()).map(|a| a.id);
        crate::branches::small_pill(id, icon, words, Press::Quiet, false, &theme).h(CONTROL_H).on_click(move |_, _, cx| crate::in_main(cx, move |w, _, cx| w.show_agents(page, cx))).into_any_element()
    }

    /// What stands around the conversation: whether it has an outline, and
    /// the side each side panel and each margin's control stands at, over a
    /// picture of the window whose pieces move to their places as a choice
    /// is made. Each pair is one choice, its two in the order they stand
    /// from left to right.
    fn panels_group(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (files_right, outline_right) = (self.files_right(), self.outline_right());
        // How far each pair has gone toward its right-hand order.
        let mut moving = false;
        let mut toward = |at: Option<Instant>, right: bool| {
            let to = if right { 1. } else { 0. };
            match at.map(|at| crate::workbench::run(at, SIDES_ANIM)) {
                Some((p, true)) => {
                    moving = true;
                    (1. - to) + (2. * to - 1.) * p
                }
                _ => to,
            }
        };
        let kf = toward(self.sides_anim[0], files_right);
        let ko = toward(self.sides_anim[1], outline_right);
        if moving {
            window.request_animation_frame();
        }
        let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;

        // The picture: the top strip, a side panel at either side of the
        // conversation, and in the conversation's margins the two seams.
        // No wider than the room its card has, measured as it is drawn:
        // on GNOME the page came out narrower than the window's width
        // says, and a picture of a set width ran out of its card.
        let room = self.panels_room.get();
        let w: f32 = if room > 0. { room.clamp(440., 568.) } else { 568. };
        const H: f32 = 150.;
        const STRIP: f32 = 20.;
        const BAND: f32 = 15.;
        const SIDE: f32 = 96.;
        const COL: f32 = 168.;
        let col_l = SIDE + (w - 2. * SIDE - COL) / 2.;
        let col_r = col_l + COL;
        // The seams stand out in the margins, as the window's do, so the
        // names under their knobs clear what the column holds.
        const SEAM_OUT: f32 = 26.;
        let (seam_l, seam_r) = (col_l - SEAM_OUT, col_r + SEAM_OUT);
        let ink = theme.muted_foreground;
        let bar = |x: f32, y: f32, w: f32| div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(4.)).rounded_full().bg(ink.opacity(0.22));
        let named = |x: f32, ground: Hsla, icon: &'static str, words: &'static str| {
            v_flex()
                .absolute()
                .top(px(STRIP))
                .bottom_0()
                .left(px(x))
                .w(px(SIDE))
                .items_center()
                .justify_center()
                .gap(px(5.))
                .bg(ground)
                .text_color(ink)
                .child(Icon::default().path(icon).with_size(px(15.)))
                .child(div().text_size(px(10.5)).child(words))
        };
        let strip_icon = |x: f32, icon: &'static str| div().absolute().top(px(5.)).left(px(x)).text_color(ink).child(Icon::default().path(icon).with_size(px(10.)));
        // What opens the two: the seams, the band's buttons, or nothing
        // drawn. Each fades where it stands as another is chosen.
        let handles = self.margin_handles();
        let handles_k = self.amount("picture-handles", handles, cx);
        let buttons_k = self.amount("picture-buttons", self.margin_buttons(), cx);
        if handles_k.is_some() || buttons_k.is_some() {
            window.request_animation_frame();
        }
        let handles_k = handles_k.unwrap_or(if handles { 1. } else { 0. });
        let buttons_k = buttons_k.unwrap_or(if self.margin_buttons() { 1. } else { 0. });
        let seam = |x: f32, icon: &'static str, words: &'static str| {
            // The line stops for the knob and the name under it.
            let (top, foot) = (STRIP + BAND + 7., H - 42.);
            let mid = (top + foot) / 2. - 8.;
            let line = |from: f32, to: f32| div().absolute().left(px(x - 0.75)).top(px(from)).h(px(to - from)).w(px(1.5)).bg(theme.primary.opacity(0.5));
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .opacity(handles_k)
                .child(line(top, mid - 9.))
                .child(line(mid + 30., foot))
                .child(
                    div()
                        .absolute()
                        .left(px(x - 9.))
                        .top(px(mid - 9.))
                        .size(px(18.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.primary.opacity(0.7))
                        .bg(theme.background)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme.link)
                        // No icon is the CLI's: an agent's mark, the one
                        // new sessions begin with.
                        .child(if icon.is_empty() { agent_mark(self.new_agent, px(10.), 1., &theme) } else { Icon::default().path(icon).with_size(px(10.)) }),
                )
                .child(div().absolute().left(px(x - 40.)).w(px(80.)).top(px(mid + 13.)).text_center().text_size(px(10.)).text_color(ink).child(words))
        };
        let picture = div()
            .relative()
            .w(px(w))
            .h(px(H))
            .mx_auto()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(div().absolute().top_0().left_0().right_0().h(px(STRIP)).border_b_1().border_color(theme.border).bg(theme.muted.opacity(0.3)))
            .child(div().absolute().top(px(5.)).left(px(w / 2. - 40.)).w(px(80.)).h(px(10.)).rounded(px(4.)).bg(theme.muted))
            .child(strip_icon(lerp(8., w - 20., kf), "icons/files.svg"))
            .child(strip_icon(lerp(w - 20., 8., kf), "icons/terminal.svg"))
            .child(named(lerp(0., w - SIDE, kf), crate::look::files_ground(&theme), "icons/files.svg", t("Files")))
            .child(named(lerp(w - SIDE, 0., kf), self.term_ground(cx), "icons/terminal.svg", t("Terminal")))
            // The conversation: a prompt, a reply, a prompt, the composer.
            .child(div().absolute().left(px(col_r - 14. - 64.)).top(px(STRIP + 21.)).w(px(64.)).h(px(12.)).rounded(px(6.)).bg(theme.muted))
            .child(bar(col_l + 14., STRIP + 40., 126.))
            .child(bar(col_l + 14., STRIP + 48.5, 110.))
            .child(bar(col_l + 14., STRIP + 57., 80.))
            .child(div().absolute().left(px(col_r - 14. - 48.)).top(px(STRIP + 69.)).w(px(48.)).h(px(12.)).rounded(px(6.)).bg(theme.muted))
            .child(div().absolute().left(px(col_l)).top(px(H - 32.)).w(px(COL)).h(px(22.)).rounded(px(8.)).border_1().border_color(theme.border))
            // The band of the path, over the conversation's pane.
            .child(div().absolute().left(px(SIDE)).top(px(STRIP)).w(px(w - 2. * SIDE)).h(px(BAND)).border_b_1().border_color(theme.border).bg(theme.muted.opacity(0.3)))
            .child(div().absolute().left(px(w / 2. - 30.)).top(px(STRIP + BAND / 2. - 2.)).w(px(60.)).h(px(3.)).rounded_full().bg(ink.opacity(0.22)))
            .child(div().absolute().top(px(STRIP + 2.5)).left(px(lerp(SIDE + 6., w - SIDE - 16., ko))).opacity(buttons_k).text_color(theme.link).child(Icon::default().path("icons/list-details.svg").with_size(px(10.))))
            .child(div().absolute().top(px(STRIP + 2.5)).left(px(lerp(w - SIDE - 16., SIDE + 6., ko))).opacity(buttons_k).child(agent_mark(self.new_agent, px(10.), 1., &theme)))
            .child(seam(lerp(seam_l, seam_r, ko), "icons/list-details.svg", t("Outline")))
            .child(seam(lerp(seam_r, seam_l, ko), "", t("Layout")));
        let held = self.panels_room.clone();
        let measure = canvas(
            move |bounds, window, _| {
                let room = f32::from(bounds.size.width);
                if (held.get() - room).abs() > 0.5 {
                    held.set(room);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        // Each choice is drawn as its two by their icons (`side_pair`).
        let files = div()
            .w(SIDES_W)
            .child(self.segmented("files-side", vec![("left", String::new(), None), ("right", String::new(), None)], if files_right { "right" } else { "left" }, Rc::new(|this, side, _, cx| this.set_side(true, side, cx)), cx))
            .into_any_element();
        let margins = div()
            .w(SIDES_W)
            .child(self.segmented("outline-side", vec![("left", String::new(), None), ("right", String::new(), None)], if outline_right { "right" } else { "left" }, Rc::new(|this, side, _, cx| this.set_side(false, side, cx)), cx))
            .into_any_element();
        let how = match self.cfg.app.margin_controls.as_str() { "buttons" => "buttons", "hidden" => "hidden", _ => "handles" };
        let controls = div()
            .w(SIDES_W)
            .child(self.segmented("margin-controls", vec![("handles", t("Handles").into(), None), ("buttons", t("Buttons").into(), None), ("hidden", t("Hidden").into(), None)], how, Rc::new(|this, how, _, cx| this.set_margin_controls(how, cx)), cx))
            .into_any_element();
        let outline = self.switch("outline-on", self.cfg.app.outline, Rc::new(|this, on, _, cx| this.set_outline(on, cx)), cx);
        group(
            Some(t("Panels").into()),
            None,
            vec![
                div().p(px(14.)).child(div().relative().w_full().child(measure).child(picture)).into_any_element(),
                line(t("Outline panel"), None, outline, &theme),
                line(t("Side panels"), None, files, &theme),
                line(t("Margins"), None, margins, &theme),
                line(t("Outline and layout"), None, controls, &theme),
            ],
            &theme,
        )
    }

    /// Agents: what a new session of each begins with, then what the window
    /// itself asks a small model for.
    fn agents_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![self.new_sessions_group(cx), self.model_calls_group(cx)]
    }

    /// What the window asks a small model for, each a call on the person's
    /// account, so each can be turned off, and which model each agent's
    /// sessions are asked of.
    fn model_calls_group(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let explain = self.switch("explain-on", self.cfg.explain.enabled, Rc::new(|this, on, _, cx| this.set_explain(on, cx)), cx);
        let summaries = self.switch("summaries-on", self.cfg.app.outline_summaries, Rc::new(|this, on, _, cx| this.set_summaries(on, cx)), cx);
        // Whose model it is stands beside the word.
        let model = |agent: AgentId, what: PickFor, id: &'static str| {
            let open = self.pick.as_ref().is_some_and(|p| p.what == what);
            settings_panel::row()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .items_center()
                        .child(div().pr(px(3.)).text_size(px(13.)).child(t("Model")))
                        .child(agent_mark(agent, px(13.), crate::look::reached(id, open), &theme))
                        .child(div().min_w_0().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(agent.display_name())),
                )
                .child(self.pick_field(what, id, "icons/cube.svg", PillText::plain(self.helper_model_name(agent)), cx))
                .into_any_element()
        };
        group(
            Some(t("Model calls").into()),
            None,
            vec![
                line(t("Explain tool calls"), None, explain, &theme),
                line(t("Outline summaries"), None, summaries, &theme),
                model(AgentId::ClaudeCode, PickFor::HelperClaude, "helper-claude"),
                model(AgentId::Codex, PickFor::HelperCodex, "helper-codex"),
                model(AgentId::Antigravity, PickFor::HelperAgy, "helper-antigravity"),
            ],
            &theme,
        )
    }

    /// What a new session of an agent begins with. Whose is chosen at the
    /// right of the group's name, by the agents' marks, and named after it.
    fn new_sessions_group(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let agent = self.settings_agent;
        // The same lists the pills under the composer open, since both
        // are whatever the agent offers: each agent's own three.
        let (mode, model, effort) = if agent.wired() {
            let (picks, ids) = match agent {
                AgentId::Antigravity => ([PickFor::AgyMode, PickFor::AgyModel, PickFor::AgyEffort], ["agy-mode", "agy-model", "agy-effort"]),
                // The first is not drawn: Pi has no modes.
                AgentId::Pi(_) => ([PickFor::PiModel(agent), PickFor::PiModel(agent), PickFor::PiEffort(agent)], ["pi-mode", "pi-model", "pi-effort"]),
                AgentId::Codex | AgentId::ClaudeCode => ([PickFor::CodexMode, PickFor::CodexModel, PickFor::CodexEffort], ["codex-mode", "codex-model", "codex-effort"]),
            };
            let options = self.new_options(agent);
            let next = self.next_of(agent).clone();
            let model = if next[1].is_empty() { options.models.first().map(|m| m.key.clone()).unwrap_or_default() } else { next[1].clone() };
            (
                self.pick_field(picks[0], ids[0], "icons/shield.svg", PillText { tail: "", ..mode_pill(&options, &self.default_mode_of(agent), &theme) }, cx),
                self.pick_field(picks[1], ids[1], "icons/cube.svg", PillText::plain(model_name(&options, &model)), cx),
                self.pick_field(picks[2], ids[2], "icons/gauge.svg", PillText { tail: "", ..effort_pill(&options, &model, &next[2], &theme) }, cx),
            )
        } else {
            let options = self.new_options(AgentId::ClaudeCode);
            let mode = self.default_mode_of(agent);
            let model = if self.cfg.driver.default_model.is_empty() { options.default_model.clone() } else { self.cfg.driver.default_model.clone() };
            (
                self.pick_field(PickFor::DefaultMode, "default-mode", "icons/shield.svg", PillText { tail: "", ..mode_pill(&options, &mode, &theme) }, cx),
                self.pick_field(PickFor::DefaultModel, "default-model", "icons/cube.svg", PillText::plain(model_name(&options, &model)), cx),
                self.pick_field(PickFor::DefaultEffort, "default-effort", "icons/gauge.svg", PillText { tail: "", ..effort_pill(&options, &model, &self.next_effort, &theme) }, cx),
            )
        };
        // Pi has no modes. Its row stands all the same, pale, so a press on
        // another agent's mark moves nothing under it.
        let mode = match agent {
            AgentId::Pi(_) => div().w(CONTROL_W).opacity(0.45).child(settings_panel::pick(Some(Icon::default().path("icons/shield.svg").with_size(px(14.)).text_color(theme.muted_foreground).into_any_element()), t("None"), 0., &theme)).into_any_element(),
            _ => mode,
        };
        let marks = self.segmented(
            "new-sessions-agent",
            AgentId::all().iter().map(|a| (a.as_str(), String::new(), None)).collect(),
            agent.as_str(),
            Rc::new(|this, key, _, cx| {
                if let Some(agent) = AgentId::parse(key) {
                    this.settings_agent = agent;
                    this.close_pick(cx);
                    cx.notify();
                }
            }),
            cx,
        );
        group(
            Some(format!("{} · {}", t("New sessions"), agent.display_name()).into()),
            Some(marks),
            vec![line(t("Permission mode"), None, mode, &theme), line(t("Model"), None, model, &theme), line(t("Effort"), None, effort, &theme)],
            &theme,
        )
    }

    /// Terminal: how it looks, then how it acts, and whose design it is.
    fn terminal_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let term = self.cfg.terminal.clone();
        let pick = |list: &[&'static str], now: &str| list.iter().copied().find(|k| *k == now).unwrap_or(list[0]);
        let term_theme = div().w(CONTROL_W).child(self.segmented("term-theme", vec![("match", t("Match window").into(), None), ("dark", t("Dark").into(), None), ("light", t("Light").into(), None)], pick(&["match", "dark", "light"], &term.theme), Rc::new(|this, key, _, cx| this.set_terminal(|t| t.theme = key.into(), cx)), cx)).into_any_element();
        let term_cursor = div().w(CONTROL_W).child(self.segmented("term-cursor", vec![("bar", t("Bar").into(), None), ("block", t("Block").into(), None), ("underline", t("Underline").into(), None)], pick(&["bar", "block", "underline"], &term.cursor), Rc::new(|this, key, _, cx| this.set_terminal(|t| t.cursor = key.into(), cx)), cx)).into_any_element();
        let term_blink = self.switch("term-blink", term.cursor_blink, Rc::new(|this, on, _, cx| this.set_terminal(|t| t.cursor_blink = on, cx)), cx);
        // The size is Fonts, Size's terminal: shown here, set there.
        let term_size = crate::branches::small_pill("term-size", "icons/a-large-small.svg", format!("{} pt", size_words(self.cfg.app.text_sizes().terminal)), Press::Quiet, false, &theme)
            .h(CONTROL_H)
            .on_click(cx.listener(|this, _, _, cx| this.settings_go("size", cx)))
            .into_any_element();
        let term_ligatures = self.switch("term-ligatures", term.ligatures, Rc::new(|this, on, _, cx| this.set_terminal(|t| t.ligatures = on, cx)), cx);
        let term_copy = self.switch("term-copy", term.copy_on_select, Rc::new(|this, on, _, cx| this.set_terminal(|t| t.copy_on_select = on, cx)), cx);
        // The face is the window's, set in Fonts.
        let fonts = crate::branches::small_pill("term-fonts", "icons/typography.svg", t("Open Fonts"), Press::Quiet, false, &theme)
            .h(CONTROL_H)
            .on_click(cx.listener(|this, _, _, cx| this.settings_go("faces", cx)))
            .into_any_element();
        // The marks it joins, with a zero-width mark between the two
        // letters of each, or the window's own face would join them here.
        // They are blanks of the sentence, so its words are kept whole.
        let joins = div().child(tf("Joins {arrow} and {unequal} into one mark.", &[("arrow", &"-\u{200C}>"), ("unequal", &"!\u{200C}=")])).into_any_element();
        let (link_color, link_hover) = (theme.muted_foreground, theme.link);
        let credit_link = |id: &'static str, name: &'static str, url: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .text_decoration_1()
                .text_color(toward(link_color, link_hover, id))
                .text_decoration_color(toward(link_color.opacity(0.6), link_hover, id))
                .child(hover_layer(id))
                .on_click(move |_, _, cx| crate::sys::open_url(url, cx))
                .child(name)
        };
        // The two names are links, set where each language's order puts
        // them.
        let credit = crate::i18n::weave(
            t("The styling and UI design are from {kaku}, made by {tw93}."),
            vec![("kaku", credit_link("term-credit", "Kaku", "https://kaku.fun").into_any_element()), ("tw93", credit_link("term-credit-author", "tw93", "https://github.com/tw93").into_any_element())],
            h_flex().flex_wrap().px(px(14.)).text_size(px(11.5)).text_color(theme.muted_foreground),
        )
        .into_any_element();
        vec![
            group(
                Some(t("Look").into()),
                None,
                vec![
                    line(t("Theme"), None, term_theme, &theme),
                    line(t("Cursor"), None, term_cursor, &theme),
                    line(t("Blinking cursor"), None, term_blink, &theme),
                    halves(line(t("Font"), None, fonts, &theme), line(t("Size"), None, term_size, &theme), &theme),
                ],
                &theme,
            ),
            group(Some(t("Behavior").into()), None, vec![line(t("Ligatures"), Some(joins), term_ligatures, &theme), line(t("Copy on select"), None, term_copy, &theme)], &theme),
            credit,
        ]
    }

    /// Devices: the other computers sessions run on, a row each with how
    /// its link stands, the way to add one, and this computer as another
    /// reaches it.
    fn remote_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        if self.here_asked.is_none_or(|at| at.elapsed() > Duration::from_secs(60)) {
            self.ask_here(cx);
        }
        if std::mem::take(&mut self.remote_clear) {
            for input in [self.remote_input.clone(), self.remote_password.clone()].into_iter().flatten() {
                input.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        let mut rows = Vec::new();
        // A target to connect to: its address, and its password the first
        // time; Connect at the group's head.
        let mut field = |id: &'static str, input: &Option<Entity<InputState>>, label: &'static str| -> AnyElement {
            match input {
                Some(input) => self.text_field(id, input, label, cx).into_any_element(),
                None => div().w(CONTROL_W).h(CONTROL_H).into_any_element(),
            }
        };
        let address = field("remote-address", &self.remote_input, "Target address");
        let password = field("remote-password", &self.remote_password, "Target password");
        let target = vec![line(t("Target address"), None, address, &theme), line(t("Target password"), None, password, &theme)];
        // Two sections, one a way: this computer reaching a target, in two
        // parts, a new computer and the saved ones; and another computer
        // reaching this one.
        // The saved computers' group stands under New computer with the
        // room between them its own, so it folds away with it.
        let mut reach = vec![group(Some(t("New connection").into()), Some(self.connect_control(cx)), target, &theme)];
        reach.extend(self.saved_group(window, cx));
        rows.push(section_spaced(t("This computer → Target computer"), reach, &theme));
        rows.push(div().pt(px(10.)).child(section(t("Other computer → This computer"), vec![self.here_group(window, cx)], &theme)).into_any_element());
        rows
    }

    /// Connect, at the head of This computer → Target computer: pressed
    /// once a target address is typed, faded until then, the fade coming
    /// and going over a moment. While it works it says so on itself, at
    /// its own width, and nothing else on the page changes until the
    /// target answers. When it could not, a word at its left says so and
    /// fades away.
    fn connect_control(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let adding = self.remote_adding;
        let typed = self.remote_input.as_ref().is_some_and(|i| !i.read(cx).value().trim().is_empty());
        let ready = typed && !adding;
        let moving = self.presence("remote-connect", ready, cx);
        let pill = crate::branches::small_pill("remote-connect", "icons/link.svg", if adding { t("Connecting…") } else { t("Connect") }, Press::Primary, !ready, &theme)
            .min_w(CONNECT_W)
            .justify_center()
            .when(ready, |d| d.on_click(cx.listener(|this, _, _, cx| this.remote_add(cx))));
        let pill = match moving {
            Some((coming, _)) => {
                let t = self.progress("remote-connect");
                pill.opacity(if coming { 0.4 + 0.6 * t } else { 1. - 0.6 * t }).child(crate::workbench::next_frame()).into_any_element()
            }
            None => pill.into_any_element(),
        };
        let words = self.remote_said.filter(|at| at.elapsed() < REMOTE_SAID_FOR && !adding).map(|_| {
            let serial = self.remote_said_n;
            let total = REMOTE_SAID_FOR.as_secs_f32();
            div()
                .text_size(px(12.))
                .text_color(theme.danger)
                .child(t("Connection failed"))
                .with_animation(ElementId::NamedInteger("remote-failed".into(), serial), Animation::new(REMOTE_SAID_FOR), move |d, t| {
                    let s = t * total;
                    d.opacity((s / 0.24).min(1.).min((total - s) / 0.4).clamp(0., 1.))
                })
                .into_any_element()
        });
        h_flex().gap(px(10.)).items_center().children(words).child(pill).into_any_element()
    }

    /// Saved computers: each target that answered, a row each as Kotoba
    /// lists its models, in a card no taller than leaves the page unscrolled
    /// in the window as it is (`REMOTE_REST`), scrolling inside past that
    /// with its cut edge faded. A computer kept grows in, and one removed
    /// folds away; the first and the last take the group's head with them.
    fn saved_group(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let mut list: Vec<(emaki_core::remote::Remote, Option<bool>)> = emaki_core::remote::remotes().into_iter().map(|d| (d, None)).collect();
        let born = self.remote_born.clone().filter(|(_, at)| at.elapsed() < FOLD_ANIM).map(|(id, _)| id);
        let leaving = self.remote_leaving.clone().filter(|(_, _, at)| at.elapsed() < FOLD_ANIM);
        // How far in a computer coming or going stands, off its own clock,
        // drawn on its row with no id (`docs/design.md`, A motion keeps no id).
        let (born_at, leaving_at) = (self.remote_born.as_ref().map(|(_, at)| *at), self.remote_leaving.as_ref().map(|(_, _, at)| *at));
        let amount = move |coming: bool| Self::amount_of(coming, if coming { born_at } else { leaving_at }.map(|at| crate::workbench::run(at, FOLD_ANIM).0).unwrap_or(1.));
        let alone = list.len() <= 1;
        if let Some((ix, d, _)) = &leaving {
            list.insert((*ix).min(list.len()), (d.clone(), Some(false)));
        }
        for (d, motion) in list.iter_mut() {
            if born.as_deref() == Some(d.id.as_str()) {
                *motion = Some(true);
            }
        }
        if list.is_empty() {
            return None;
        }
        // The whole group comes and goes with the first and the last.
        let whole = alone && list.iter().any(|(_, m)| m.is_some()) && list.len() == 1;
        let room = (f32::from(window.viewport_size().height) - f32::from(TOP_H) - REMOTE_REST).max(REMOTE_ROW_H + WAY_ROW_H);
        // A sign-in just begun starts with an empty field.
        if let Some(l) = self.remote_login.as_mut().filter(|l| l.fresh) {
            l.fresh = false;
            if let Some(input) = self.remote_code.clone() {
                input.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        if let Some(code) = self.remote_code_probe.take() {
            if let Some(input) = self.remote_code.clone() {
                input.update(cx, |s, cx| s.set_value(code, window, cx));
            }
            self.remote_sign_in_finish(cx);
        }
        // What the agents there say of their sign-in is asked again while
        // the section shows, so it says how they stand now.
        for (d, _) in list.iter() {
            self.sign_check(d, cx);
        }
        // A way just added grows in, and one just removed folds away.
        self.remote_way_born.retain(|(_, _, at)| at.elapsed() < FOLD_ANIM);
        if self.remote_way_leaving.as_ref().is_some_and(|(_, _, _, at)| at.elapsed() >= FOLD_ANIM) {
            self.remote_way_leaving = None;
        }
        // An entry is its computer's row and a row a way to it; the first
        // entry has no line over it. A sign-in going on there stands over
        // its ways, in their room, and takes none of its own.
        let signs: Vec<bool> = list.iter().map(|(d, _)| self.sign_shown(d, cx)).collect();
        let heights: Vec<f32> = list.iter().enumerate().map(|(i, (d, _))| REMOTE_ROW_H + WAY_ROW_H * d.ways.len() as f32 + if i > 0 { 1. } else { 0. }).collect();
        let full: f32 = heights.iter().sum();
        // Cut at an entry's end, never partway through one: the last shown
        // fades at its foot, which says there are more.
        let cut = full > room + 0.5;
        let shown = if cut {
            let mut upto = 0.;
            for h in &heights {
                if upto > 0. && upto + h > room {
                    break;
                }
                upto += h;
            }
            upto
        } else {
            full
        };
        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(i, (d, motion))| {
                let last = i + 1 == list.len();
                let row = v_flex()
                    .relative()
                    .flex_shrink_0()
                    .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                    .child(self.remote_row(d, &theme, cx))
                    .children(self.way_rows(d, &theme, cx))
                    .children(signs[i].then(|| self.sign_strip(d, last, &theme, cx)));
                let tall = heights[i];
                match motion.filter(|_| !whole) {
                    Some(coming) => {
                        let k = amount(coming);
                        row.overflow_hidden().h(px(tall * k)).opacity(k).child(crate::workbench::next_frame()).into_any_element()
                    }
                    None => row.into_any_element(),
                }
            })
            .collect();
        let scroll = self.remote_scroll.clone();
        // How far it can go, from the rows themselves: the handle knows only
        // after the list's first layout.
        let (off, max) = (-f32::from(scroll.offset().y), full - shown);
        let ground = card_ground(&theme);
        let fade = |top: bool| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(px(18.))
                .map(|d| if top { d.top_0() } else { d.bottom_0() })
                .bg(linear_gradient(if top { 0. } else { 180. }, linear_color_stop(ground.opacity(0.), 0.), linear_color_stop(ground, 1.)))
        };
        // As tall as its rows, up to the room: a row coming or going runs
        // the card's height with it. A height fixed from the rows counted
        // held the card at its old height while a row folded inside it,
        // and then it jumped.
        let body = div()
            .relative()
            .w_full()
            .rounded(CARD_R)
            .border_1()
            .border_color(theme.border)
            .bg(ground)
            .overflow_hidden()
            .child(v_flex().id("saved-remotes").w_full().max_h(px(shown)).overflow_y_scroll().track_scroll(&scroll).children(rows))
            .when(cut && off > 1., |d| d.child(fade(true)))
            .when(cut && off < max - 1., |d| d.child(fade(false)))
            .when(cut, |d| d.flashing_scrollbar(&scroll));
        let head = h_flex().min_h(px(20.)).px(px(14.)).items_center().child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Saved computers")));
        let group = v_flex().pt(px(GROUP_GAP)).gap(px(6.)).child(head).child(body);
        Some(match list.first().and_then(|(_, m)| *m).filter(|_| whole) {
            // The group's own height, the room over it, its head and its
            // card, grown or folded on one clock, the room scaled with the
            // height (docs/window.md, Motion).
            Some(coming) => {
                let total = GROUP_GAP + 26. + shown + 2.;
                let k = amount(coming);
                group.overflow_hidden().h(px(total * k)).pt(px(GROUP_GAP * k)).opacity(k).child(crate::workbench::next_frame()).into_any_element()
            }
            None => group.into_any_element(),
        })
    }

    /// A saved computer's row, as Kotoba lists a model: its mark on a
    /// tile, its name with the agents it has beside it, small, as Kotoba
    /// has a model's size, and its address under them, whole; at the right
    /// how it stands where that says more than its button (Connected, what
    /// it is doing, or that it failed), the one button for what can be done
    /// now, and the round bin. Each at a width of its own, so nothing moves
    /// as it changes.
    fn remote_row(&self, d: &emaki_core::remote::Remote, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        use emaki_core::remote::LinkState;
        let status = self.remote_links.get(&d.id).cloned().unwrap_or_default();
        let probe = status.probe.clone().or_else(|| emaki_core::remote::probed(&d.id));
        // What it can be signed in to, as it last said: the three agents
        // and GitHub, behind a button of a key and an arrow (named
        // Credentials on the hover) whose arrow slides them
        // out at its right, so the row holds one control however many
        // agents there are. Each is its mark in its own color, named on
        // the hover, with how it stands there at its top right: a tick, or
        // a mark that it is not signed in. One not installed there is pale
        // and offers nothing. One not signed in that a press can start
        // (`agent_mark_pressed`: its sign-in while connected, else the note
        // to connect first) is a round button, an edge and a hover around
        // its mark. The Antigravity CLI signs in at that computer's own
        // screen, so it offers nothing. The button's dot says, while the
        // marks are away, that one is waiting to be signed in.
        let connected = !d.off && self.remote_linked(&d.id);
        let reaching = !d.off && self.remote_links.get(&d.id).is_some_and(|s| matches!(s.state, LinkState::Connecting | LinkState::Connected | LinkState::Copying(..)));
        let signing = self.remote_login.as_ref().is_some_and(|l| l.id == d.id);
        let agents_said = match probe.as_ref() {
            Some(p) => {
                let all: Vec<Account> = AgentId::all().into_iter().filter(|a| !matches!(a, AgentId::Pi(_))).map(Account::Agent).chain([Account::GitHub]).collect();
                let has = |a: Account| match a {
                    Account::Agent(id) => p.has(id),
                    Account::GitHub => !p.gh.is_empty(),
                };
                let waiting = all.iter().any(|a| has(*a) && p.account_signed_in(*a) == Some(false));
                let open = self.remote_creds_open.contains(&d.id);
                let key = format!("remote-creds-{}", d.id);
                let moving = self.amount(&key, open, cx);
                let k = moving.unwrap_or(if open { 1. } else { 0. });
                let ring = theme.background.blend(card_ground(theme));
                let glyph = theme.background;
                let (green, warning, ink) = (theme.green, theme.warning, theme.foreground);
                let badge_of = move |ok: bool| {
                    let disc = div().absolute().top(px(-1.)).right(px(-1.)).size(px(10.)).rounded_full().border(px(1.5)).border_color(ring).flex().items_center().justify_center();
                    if ok {
                        disc.bg(green).child(Icon::new(IconName::Check).with_size(px(7.)).text_color(glyph))
                    } else {
                        disc.bg(warning).child(v_flex().items_center().gap(px(0.5)).child(div().w(px(1.5)).h(px(3.)).rounded_full().bg(glyph)).child(div().size(px(1.5)).rounded_full().bg(glyph)))
                    }
                };
                let marks: Vec<AnyElement> = all
                    .iter()
                    .map(|a| {
                        let a = *a;
                        let name = a.display_name();
                        let there = has(a);
                        let signed = if there { p.account_signed_in(a) } else { None };
                        let agy = a == Account::Agent(AgentId::Antigravity);
                        let pressable = signed == Some(false) && !agy && !signing && (connected || !reaching);
                        let tip: SharedString = match signed {
                            _ if !there => format!("{name} \u{b7} {}", t("Not installed")).into(),
                            Some(true) => format!("{name} \u{b7} {}", t("Signed in")).into(),
                            Some(false) if agy => format!("{name} \u{b7} {} \u{b7} {}", t("Not signed in"), t("Sign in on that computer")).into(),
                            Some(false) if pressable && connected => tf("Sign in to {agent}", &[("agent", &name)]).into(),
                            Some(false) if !connected => format!("{name} \u{b7} {} \u{b7} {}", t("Not signed in"), t("Connect to sign in")).into(),
                            Some(false) => format!("{name} \u{b7} {}", t("Not signed in")).into(),
                            None => name.into(),
                        };
                        // The edge comes and goes as the mark becomes a
                        // button or stops being one.
                        let edge = self.amount(&format!("remote-sign-{}-{}", d.id, a.as_str()), pressable, cx).unwrap_or(if pressable { 1. } else { 0. });
                        let light_id = SharedString::from(format!("remote-agent-{}-{}", d.id, a.as_str()));
                        // One not signed in is quiet until the pointer is on
                        // it to sign in; one that is has its color.
                        let mark = account_color(a, theme);
                        let mark = if signed == Some(false) { mix(theme.muted_foreground, mark, if pressable { over(light_id.clone()) } else { 0. }) } else { mark };
                        let id = d.id.clone();
                        div()
                            .id(light_id.clone())
                            .relative()
                            .size(px(MARK_D))
                            .flex_shrink_0()
                            .rounded_full()
                            .border_1()
                            .border_color(ink.opacity(0.22 * edge))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().flex().opacity(if there { 1. } else { 0.3 }).child(account_icon(a, px(14.), mark)))
                            .children(signed.map(badge_of))
                            .when(pressable, |d| {
                                d.cursor_pointer().border_color(toward(ink.opacity(0.22 * edge), ink.opacity(0.32), light_id.clone())).lights(light(light_id.clone()), ink.opacity(0.07)).on_click(cx.listener(move |this, _, window, cx| {
                                    swallow_click(window, cx);
                                    this.agent_mark_pressed(&id, a, cx);
                                }))
                            })
                            .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
                            .into_any_element()
                    })
                    .collect();
                let n = marks.len() as f32;
                let full = DRAWER_PAD + n * MARK_D + (n - 1.) * MARK_GAP;
                // The drawer: its width and its words run on one clock out
                // of the button and back, cut at its right, where it fades
                // while it moves. At rest shut it is not drawn.
                let ground = card_ground(theme);
                let drawer = (k > 0.).then(|| {
                    div()
                        .relative()
                        .flex_shrink_0()
                        .h(px(MARK_D + 4.))
                        .w(px(full * k))
                        .overflow_hidden()
                        .child(h_flex().absolute().left(px(DRAWER_PAD)).top(px(2.)).gap(px(MARK_GAP)).opacity(k).children(marks))
                        .when(moving.is_some(), |d| {
                            d.child(div().absolute().top_0().bottom_0().right_0().w(px(14.)).bg(linear_gradient(90., linear_color_stop(ground.opacity(0.), 0.), linear_color_stop(ground, 1.))))
                                .child(crate::workbench::next_frame())
                        })
                });
                let creds_id = d.id.clone();
                let button = h_flex()
                    .id(SharedString::from(format!("remote-creds-{}", d.id)))
                    .relative()
                    .h(px(24.))
                    .px(px(7.))
                    .gap(px(3.))
                    .flex_shrink_0()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .border_color(ink.opacity(0.16))
                    .bg(ink.opacity(0.05 * k))
                    .text_size(px(12.))
                    .text_color(ink)
                    .cursor_pointer()
                    .bg(toward(ink.opacity(0.05 * k), ink.opacity(0.07), SharedString::from(format!("remote-creds-{}", d.id)))).child(hover_layer(light(SharedString::from(format!("remote-creds-{}", d.id)))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.remote_creds_toggle(&creds_id, cx);
                    }))
                    .managed_tooltip(|window, cx| crate::workbench::tip(t("Credentials"), window, cx))
                    .child(Icon::default().path("icons/key.svg").with_size(px(13.)).text_color(theme.muted_foreground))
                    .child(Icon::default().path("icons/chevron-right.svg").with_size(px(13.)).text_color(theme.muted_foreground).rotate(gpui::Radians(std::f32::consts::PI * k)))
                    .when(waiting && k < 1., |d| d.child(div().absolute().top(px(-2.)).right(px(-2.)).size(px(8.)).rounded_full().border(px(1.5)).border_color(ring).bg(warning).opacity(1. - k)));
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .child(button)
                    .children(drawer)
                    .children(self.connect_first.as_ref().filter(|f| f.0 == d.id && f.2.elapsed() < REMOTE_SAID_FOR && !reaching).map(|(_, agent, _, serial)| {
                        let total = REMOTE_SAID_FOR.as_secs_f32();
                        h_flex()
                            .ml(px(8.))
                            .min_w_0()
                            .gap(px(4.))
                            .items_center()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(Icon::default().path("icons/arrow-down.svg").with_size(px(12.)).text_color(theme.muted_foreground))
                            .child(div().min_w_0().truncate().child(tf("Connect below to sign in to {agent}", &[("agent", &agent.display_name())])))
                            .with_animation(ElementId::NamedInteger("connect-first".into(), u64::from(*serial)), Animation::new(REMOTE_SAID_FOR), move |d, t| {
                                let s = t * total;
                                d.opacity((s / 0.24).min(1.).min((total - s) / 0.4).clamp(0., 1.))
                            })
                    }))
                    .into_any_element()
            }
            None => div().into_any_element(),
        };
        let lit = !d.off && status.state == LinkState::Connected;
        let id = d.id.clone();
        // Removing a computer is seldom wanted and cannot be taken back
        // from here: a round button, the bin alone, named on the hover,
        // which asks first. The question stands where the bin stood.
        let asking = self.remote_confirm.as_ref().filter(|(c, _)| *c == d.id).map(|(_, at)| *at);
        let end = match asking {
            Some(at) => {
                let (no, yes) = (id.clone(), id.clone());
                h_flex()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(t("Remove this computer?")))
                    .child(crate::branches::small_pill(SharedString::from(format!("remote-keep-{id}")), "icons/close.svg", t("Cancel"), Press::Quiet, false, theme).h(CONTROL_H).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        if this.remote_confirm.as_ref().is_some_and(|(c, _)| *c == no) {
                            this.remote_confirm = None;
                        }
                        cx.notify();
                    })))
                    .child(crate::branches::small_pill(SharedString::from(format!("remote-gone-{id}")), "icons/trash.svg", t("Remove"), Press::Danger, false, theme).h(CONTROL_H).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.remote_confirm = None;
                        this.remote_remove(&yes, cx);
                    })))
                    .with_animation(ElementId::Name(format!("remote-ask-{id}-{at:?}").into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), |e, t| e.opacity(t))
                    .into_any_element()
            }
            // Rename beside it, the pencil alone as the bin is; a double
            // click on the name does the same.
            None => {
                let target = id.clone();
                let rename = div()
                    .id(SharedString::from(format!("remote-rename-{id}")))
                    .size(CONTROL_H)
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.foreground.opacity(0.16))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(toward(theme.muted_foreground, theme.foreground, SharedString::from(format!("remote-rename-{id}")))).lights(light(SharedString::from(format!("remote-rename-{id}"))), theme.foreground.opacity(0.06))
                    .managed_tooltip(|window, cx| crate::workbench::tip(t("Rename"), window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.remote_rename(&target, window, cx);
                    }))
                    .child(Icon::default().path("icons/pencil-simple.svg").with_size(px(14.)));
                h_flex()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .child(rename)
                    .child(self.round_button(SharedString::from(format!("remote-remove-{id}")), "icons/trash.svg", t("Remove Computer").into(), true, false, theme, cx, move |this, cx| this.remote_confirm_ask(&id, cx)))
                    .into_any_element()
            }
        };
        // Its name, written in place on a double click (`remote_rename`).
        let name = match self.remote_name.as_ref().filter(|_| self.remote_naming.as_deref() == Some(d.id.as_str())) {
            Some(input) => self.name_field("remote-name", input, t("Computer name"), Self::remote_rename_cancel, cx).on_click(|_, window, cx| swallow_click(window, cx)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).into_any_element(),
            None => {
                let target = d.id.clone();
                div()
                    .id(SharedString::from(format!("remote-name-{}", d.id)))
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(d.name.clone())
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        if ev.click_count() >= 2 {
                            this.remote_rename(&target, window, cx);
                        }
                    }))
                    .into_any_element()
            }
        };
        h_flex()
            .h(px(REMOTE_ROW_H))
            .px(px(14.))
            .gap(px(12.))
            .items_center()
            .child(div().size(px(34.)).flex_shrink_0().rounded(px(8.)).bg(theme.muted).flex().items_center().justify_center().child(Icon::default().path(crate::workbench::REMOTE_ICON).with_size(px(17.)).text_color(if lit { theme.foreground } else { theme.muted_foreground })))
            .child(h_flex().flex_1().min_w_0().gap(px(8.)).items_center().child(name).child(agents_said))
            .child(end)
            .into_any_element()
    }

    /// A round button of a saved computer's entry, its icon alone and its
    /// name on the hover: the bin and a way's cross. `danger`, the danger's
    /// color under the pointer; `off`, paler and pressing nothing.
    #[allow(clippy::too_many_arguments)]
    fn round_button(&self, id: SharedString, icon: &'static str, tip: SharedString, danger: bool, off: bool, theme: &gpui_component::Theme, cx: &mut Context<Self>, press: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let (red, edge, quiet) = (theme.danger, theme.foreground.opacity(0.16), theme.foreground.opacity(0.06));
        let key = light(id.clone());
        let by = if off { 0. } else { lit(&key) };
        let size = if icon.ends_with("close.svg") { 12. } else { 14. };
        let icon = if off { icon.into() } else { lively(&key, icon) };
        div()
            .id(id)
            .size(CONTROL_H)
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .border_color(if danger { mix(edge, red.opacity(0.45), by) } else { edge })
            .bg(if danger { red.opacity(0.1 * by) } else { quiet.opacity(by) })
            .when(!off, |d| d.child(hover_layer(key)))
            .flex()
            .items_center()
            .justify_center()
            .text_color(if danger { mix(theme.muted_foreground, red, by) } else { theme.muted_foreground })
            .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
            .child(Icon::default().path(icon).with_size(px(size)))
            .map(|d| {
                if off {
                    d.opacity(0.4)
                } else {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            press(this, cx);
                        }))
                }
            })
    }

    /// The ways to a saved computer, a row each under its own, at its
    /// name's indent: which network it goes over (the one at home, or one
    /// that reaches it from anywhere), its address, and at the right how
    /// it stands, its button and its cross, at the widths the computer's
    /// row had them so nothing moves. One way is used at a time: it says
    /// how it stands and has Disconnect, and the others' Connect stays pale
    /// until it is disconnected. Disconnected, any way's Connect connects
    /// by it. A way's cross forgets it; the one in use is disconnected
    /// first, and the last asks as the computer's bin does, being the
    /// computer.
    fn way_rows(&self, d: &emaki_core::remote::Remote, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use emaki_core::remote::{LinkState, Way};
        let status = self.remote_links.get(&d.id).cloned().unwrap_or_default();
        let using = (!d.off).then(|| d.way());
        let mut ways: Vec<(Way, Option<bool>)> = d.ways.iter().map(|w| (w.clone(), self.remote_way_born.iter().any(|(id, b, _)| *id == d.id && b == w).then_some(true))).collect();
        if let Some((_, at, w, _)) = self.remote_way_leaving.as_ref().filter(|(id, ..)| *id == d.id) {
            ways.insert((*at).min(ways.len()), (w.clone(), Some(false)));
        }
        let alone = d.ways.len() == 1;
        ways.into_iter()
            .enumerate()
            .map(|(i, (w, motion))| {
                let active = using.as_ref() == Some(&w) && motion != Some(false);
                let lit = active && matches!(status.state, LinkState::Connected | LinkState::Copying(..));
                let key = format!("{}-{}-{i}", d.id, w.address());
                let quiet = |words: SharedString| div().text_color(theme.muted_foreground).child(words).into_any_element();
                // The way whose computer offered another key than the one
                // kept: disconnected, it says so in the warning's ink and
                // its Connect is the person's word to trust the new key.
                let changed = !active && motion.is_none() && self.remote_key_changed.get(&d.id) == Some(&w);
                let state = active.then(|| match &status.state {
                    LinkState::Connected => h_flex().gap(px(5.)).items_center().text_color(theme.green).child(Icon::new(IconName::Check).with_size(px(13.))).child(t("Connected")).into_any_element(),
                    LinkState::Connecting => quiet(t("Connecting…").into()),
                    LinkState::Copying(done, total) => quiet(tf("Copying… {percent}%", &[("percent", &(done * 100 / (*total).max(1)))]).into()),
                    LinkState::Asleep => h_flex().gap(px(5.)).items_center().text_color(theme.muted_foreground).child(Icon::default().path("icons/moon.svg").with_size(px(13.))).child(t("Asleep")).into_any_element(),
                    LinkState::Unreachable => quiet(t("Out of reach").into()),
                    LinkState::Failed(_) => quiet(t("Connection failed").into()),
                })
                .or_else(|| changed.then(|| div().text_color(theme.warning).child(t("Key changed")).into_any_element()));
                let id = d.id.clone();
                let action = if active {
                    crate::branches::small_pill(SharedString::from(format!("remote-off-{key}")), "icons/unlink.svg", t("Disconnect"), Press::Quiet, false, theme).h(CONTROL_H).min_w(CONNECT_W).justify_center().on_click(cx.listener(move |this, _, _, cx| this.remote_connect(&id, false, cx)))
                } else if changed {
                    let way = w.clone();
                    crate::branches::small_pill(SharedString::from(format!("remote-trust-{key}")), "icons/shield.svg", t("Trust New Key"), Press::Warning, false, theme).h(CONTROL_H).min_w(CONNECT_W).justify_center().on_click(cx.listener(move |this, _, _, cx| this.remote_trust_key(&id, &way, cx)))
                } else {
                    // Another way in use: pale until it is disconnected.
                    let busy = using.is_some();
                    let way = w.clone();
                    crate::branches::small_pill(SharedString::from(format!("remote-on-{key}")), "icons/link.svg", t("Connect"), Press::Quiet, busy, theme).h(CONTROL_H).min_w(CONNECT_W).justify_center().when(!busy, |p| p.on_click(cx.listener(move |this, _, _, cx| this.remote_connect_by(&id, &way, cx))))
                };
                let (id, way) = (d.id.clone(), w.clone());
                let cross = self.round_button(SharedString::from(format!("remote-way-x-{key}")), "icons/close.svg", t("Remove Connection").into(), true, active, theme, cx, move |this, cx| {
                    if alone {
                        this.remote_confirm_ask(&id, cx);
                    } else {
                        this.remote_remove_way(&id, &way, cx);
                    }
                });
                let row = div().flex_shrink_0().pl(px(REMOTE_INDENT)).pr(px(14.)).child(
                    h_flex()
                        .h(px(WAY_ROW_H))
                        .gap(px(10.))
                        .items_center()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(Icon::default().path(if w.local() { "icons/network.svg" } else { "icons/globe.svg" }).with_size(px(14.)).text_color(if lit { theme.foreground } else { theme.muted_foreground }))
                        .child(div().flex_shrink_0().text_size(px(12.5)).child(if w.local() { t("Local network") } else { t("Remote") }))
                        .child(div().flex_1().min_w_0().truncate().font_family(theme.mono_font_family.clone()).text_size(px(11.5)).text_color(theme.muted_foreground).child(w.address()))
                        // Only the way in use says how it stands; the
                        // others' addresses take its room.
                        .children(state.map(|s| h_flex().flex_shrink_0().text_size(px(12.)).child(s)))
                        .child(action)
                        .child(cross),
                );
                // Off the way's own clock on its row, with no id (`docs/design.md`,
                // A motion keeps no id).
                match motion {
                    Some(coming) => {
                        let at = if coming {
                            self.remote_way_born.iter().find(|(id, b, _)| *id == d.id && *b == w).map(|(_, _, at)| *at)
                        } else {
                            self.remote_way_leaving.as_ref().map(|(_, _, _, at)| *at)
                        };
                        let k = Self::amount_of(coming, at.map(|at| crate::workbench::run(at, FOLD_ANIM).0).unwrap_or(1.));
                        row.overflow_hidden().h(px(WAY_ROW_H * k)).opacity(k).child(crate::workbench::next_frame()).into_any_element()
                    }
                    None => row.into_any_element(),
                }
            })
            .collect()
    }

    /// Whether a saved computer's row has its sign-in line: a sign-in
    /// there from here is under way.
    fn sign_wanted(&self, d: &emaki_core::remote::Remote) -> bool {
        self.remote_login.as_ref().is_some_and(|l| l.id == d.id)
    }

    /// Ask a connected computer's agents again whether they are signed in,
    /// when they last said it a while ago and nothing is asking now.
    fn sign_check(&mut self, d: &emaki_core::remote::Remote, cx: &mut Context<Self>) {
        use emaki_core::remote::LinkState;
        let connected = !d.off && self.remote_links.get(&d.id).is_some_and(|s| s.state == LinkState::Connected);
        let due = self.sign_checks.get(&d.id).is_none_or(|(at, asking)| !asking && at.elapsed() >= SIGN_CHECK_EVERY);
        if !connected || !due || self.remote_login.as_ref().is_some_and(|l| l.id == d.id) {
            return;
        }
        let id = d.id.clone();
        self.sign_checks.insert(id.clone(), (Instant::now(), true));
        let remote = id.clone();
        let task = cx.background_spawn(async move { emaki_core::remote::check_sign_ins(&remote) });
        cx.spawn(async move |this, cx| {
            let said = task.await;
            this.update(cx, |this, cx| {
                this.sign_checks.insert(id.clone(), (Instant::now(), false));
                if let (Ok(p), Some(s)) = (said, this.remote_links.get_mut(&id)) {
                    s.probe = Some(p);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the strip is drawn: wanted, or folding away.
    fn sign_shown(&self, d: &emaki_core::remote::Remote, cx: &mut Context<Self>) -> bool {
        let key = format!("remote-sign-{}", d.id);
        let on = self.sign_wanted(d);
        self.presence(&key, on, cx);
        on || self.lingering(&key)
    }

    /// Under a saved computer while an agent there signs in from here:
    /// where the sign-in stands. Claude Code signs in there by its own
    /// `claude auth login`, its page opened in the browser here and the
    /// code it shows typed here (`remote_sign_in`). It grows in and folds
    /// away as the sidebar's small things do (`presence`), its words held
    /// at the indent of the row's name.
    fn sign_strip(&self, d: &emaki_core::remote::Remote, last: bool, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("remote-sign-{}", d.id);
        let (on, serial) = self.presences.borrow().get(&key).map(|(at, turns)| (at.to() > 0.5, *turns)).unwrap_or((true, 0));
        let stage = self.remote_login.as_ref().filter(|l| l.id == d.id).map(|l| l.stage.clone());
        let agent = self.remote_login.as_ref().filter(|l| l.id == d.id).map(|l| l.account).unwrap_or(Account::Agent(AgentId::ClaudeCode));
        let id = d.id.clone();
        let quiet = |words: String| div().min_w_0().truncate().text_color(theme.muted_foreground).child(words);
        let mut line = h_flex().size_full().pr(px(14.)).gap(px(10.)).items_center().text_size(px(12.));
        let going = stage.is_some();
        line = match stage {
            // Folding away, the sign-in over.
            None => line,
            Some(LoginStage::Starting) => line.child(quiet(t("Opening the sign-in page…").to_string())).child(div().flex_1()),
            Some(LoginStage::Code(url)) => {
                let field = self.remote_code.as_ref().map(|input| self.text_field("remote-code", input, "Paste the code from the browser", cx).flex_1().w_auto().min_w_0());
                let typed = self.remote_code.as_ref().is_some_and(|i| !i.read(cx).value().trim().is_empty());
                let edge = theme.foreground.opacity(0.16);
                let again = div()
                    .id(SharedString::from(format!("remote-sign-page-{id}")))
                    .size(CONTROL_H)
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(edge)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(toward(theme.muted_foreground, theme.foreground, SharedString::from(format!("remote-sign-page-{id}")))).lights(light(SharedString::from(format!("remote-sign-page-{id}"))), theme.muted)
                    .managed_tooltip(|window, cx| crate::workbench::tip(t("Open the page again"), window, cx))
                    .on_click(move |_, window, cx| {
                        swallow_click(window, cx);
                        crate::sys::open_url(&url, cx);
                    })
                    .child(Icon::default().path("icons/external-link.svg").with_size(px(14.)));
                line.children(field)
                    .child(again)
                    .child(crate::branches::small_pill(SharedString::from(format!("remote-sign-go-{id}")), "icons/log-in.svg", t("Sign In"), Press::Primary, !typed, theme).h(CONTROL_H).on_click(cx.listener(|this, _, _, cx| this.remote_sign_in_finish(cx))))
            }
            Some(LoginStage::Device { url, code }) => {
                let edge = theme.foreground.opacity(0.16);
                let round = |key: String, icon: &'static str, words: SharedString| {
                    div()
                        .id(SharedString::from(key.clone()))
                        .size(CONTROL_H)
                        .flex_shrink_0()
                        .rounded_full()
                        .border_1()
                        .border_color(edge)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(toward(theme.muted_foreground, theme.foreground, SharedString::from(key.clone()))).lights(light(SharedString::from(key.clone())), theme.muted)
                        .managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx))
                        .child(Icon::default().path(icon).with_size(px(14.)))
                };
                let copy_key = SharedString::from(format!("remote-code-copy-{id}"));
                let copied = self.copied.as_ref() == Some(&copy_key);
                let text = code.clone();
                line.child(quiet(t("Type this code on the page").to_string()))
                    .child(div().flex_shrink_0().px(px(8.)).h(CONTROL_H).flex().items_center().rounded(px(7.)).bg(theme.muted).font_family(theme.mono_font_family.clone()).text_size(px(13.)).text_color(theme.foreground).child(code))
                    .child(div().flex_1())
                    .child(round(format!("remote-code-copy-{id}"), if copied { "icons/check.svg" } else { "icons/copy.svg" }, if copied { t("Copied").into() } else { t("Copy").into() }).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.copy_text(copy_key.clone(), text.clone(), cx);
                    })))
                    .child(round(format!("remote-sign-page-{id}"), "icons/external-link.svg", t("Open the page again").into()).on_click(move |_, window, cx| {
                        swallow_click(window, cx);
                        crate::sys::open_url(&url, cx);
                    }))
            }
            Some(LoginStage::Sending) => line.child(quiet(t("Signing in…").to_string())).child(div().flex_1()),
            Some(LoginStage::Failed(e)) => {
                let id = id.clone();
                line.child(Icon::default().path("icons/triangle-alert.svg").with_size(px(13.)).text_color(theme.danger))
                    .child({
                        let said = tf("Could not sign in: {e}", &[("e", &e)]);
                        let whole = said.clone();
                        div().id(SharedString::from(format!("remote-sign-why-{id}"))).flex_1().min_w_0().truncate().text_color(theme.danger).child(said).managed_tooltip(move |window, cx| crate::workbench::tip(whole.clone(), window, cx))
                    })
                    .child(crate::branches::small_pill(SharedString::from(format!("remote-sign-again-{id}")), "icons/refresh.svg", t("Try Again"), Press::Quiet, false, theme).h(CONTROL_H).on_click(cx.listener(move |this, _, _, cx| this.remote_sign_in(&id, agent, cx))))
            }
        };
        // At its right end, whatever it is waiting on, the way out of it:
        // the sign-in there ended and the line folded away.
        let danger = theme.danger;
        let line = line.when(going, |l| {
            l.child(
                div()
                    .id(SharedString::from(format!("remote-sign-cancel-{id}")))
                    .size(CONTROL_H)
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(danger.opacity(0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(danger)
                    .border_color(toward(danger.opacity(0.45), danger, SharedString::from(format!("remote-sign-cancel-{id}")))).lights(light(SharedString::from(format!("remote-sign-cancel-{id}"))), danger.opacity(0.1))
                    .managed_tooltip(|window, cx| crate::workbench::tip(t("Cancel"), window, cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.remote_sign_in_cancel(cx);
                    }))
                    .child(Icon::new(IconName::Close).with_size(px(14.))),
            )
        });
        // Over the computer's ways, in their room, on the card's ground
        // with their hairline over it: opened at a press on a mark, it
        // moves nothing on the page (`docs/design.md`, A press moves
        // nothing), and the ways it covers wait while an agent there signs
        // in. It scrolls with its row. In the card's last entry it is
        // rounded at the card's foot. It fades in and out where it stands,
        // off the presence's clock on a box with no id, so the field keeps
        // its state. Tried and dropped: a line under the row, which
        // pushed every row under it down; and a card floating from the row,
        // which stayed on the page when the list scrolled the row away.
        let tall = WAY_ROW_H * d.ways.len().max(1) as f32;
        div()
            .absolute()
            .top(px(REMOTE_ROW_H))
            .left_0()
            .right_0()
            .h(px(tall))
            // Opaque: the card's light ground is a tint, and the ways
            // showed through it.
            .bg(theme.background.blend(card_ground(theme)))
            .when(last, |d| d.rounded_b(px(11.)))
            .pl(px(REMOTE_INDENT))
            .child(div().size_full().border_t_1().border_color(theme.border).child(line))
            // Off the presence's clock with no id: keyed on the change's
            // number, the field in it had a new id as it began to go.
            .map(|el| {
                let t = self.progress(&key);
                if serial == 0 || t >= 1. { el.opacity(if serial == 0 || on { 1. } else { 0. }) } else { el.opacity(Self::amount_of(on, t)).child(crate::workbench::next_frame()) }
            })
            .into_any_element()
    }

    /// `EMAKI_GO=signdemo:<id>`: the sign-in card under that saved
    /// computer as Codex's waiting on its code shows it, with a code of
    /// none's and nothing started, to be looked at.
    pub(crate) fn sign_demo(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remote_login = Some(RemoteLogin { id: id.to_string(), account: Account::Agent(AgentId::Codex), serial: 0, stage: LoginStage::Device { url: "https://example.com/device".into(), code: "ABCD-1234".into() }, login: None, fresh: false });
        cx.notify();
    }

    /// Sign an agent, or GitHub, in on a remote: its own sign-in started
    /// there, and its page opened in the browser here once it says where.
    /// Codex's and GitHub's code is put on the clipboard, and the sign-in
    /// waited for.
    pub(crate) fn remote_sign_in(&mut self, id: &str, agent: Account, cx: &mut Context<Self>) {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(login) = self.remote_login.take().and_then(|l| l.login) {
            login.cancel();
        }
        self.remote_login = Some(RemoteLogin { id: id.to_string(), account: agent, serial, stage: LoginStage::Starting, login: None, fresh: true });
        cx.notify();
        let remote = id.to_string();
        let task = cx.background_spawn(async move { emaki_core::remote::Login::start(&remote, agent) });
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let started = task.await;
            this.update(cx, |this, cx| {
                // Cancelled while it started, it is dropped, which ends it.
                let Some(l) = this.remote_login.as_mut().filter(|l| l.serial == serial && l.stage == LoginStage::Starting) else { return };
                match started {
                    Ok((login, page)) => {
                        // A probe prints it: a browser opened by a test is
                        // the person's.
                        if std::env::var_os("EMAKI_GO").is_some() {
                            eprintln!("emaki: sign-in page {} {}", page.url, page.code.as_deref().unwrap_or(""));
                        } else {
                            crate::sys::open_url(&page.url, cx);
                        }
                        let login = Arc::new(login);
                        l.login = Some(Arc::clone(&login));
                        match page.code {
                            Some(code) => {
                                // Nor does a probe take the person's clipboard.
                                if std::env::var_os("EMAKI_GO").is_none() {
                                    this.copy_text(SharedString::from(format!("remote-code-copy-{id}")), code.clone(), cx);
                                }
                                if let Some(l) = this.remote_login.as_mut() {
                                    l.stage = LoginStage::Device { url: page.url, code };
                                }
                                this.remote_sign_in_wait(id.clone(), serial, login, cx);
                            }
                            None => l.stage = LoginStage::Code(page.url),
                        }
                    }
                    Err(e) => l.stage = LoginStage::Failed(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Wait for a sign-in that ends by itself (Codex's), then ask the
    /// agents there again.
    fn remote_sign_in_wait(&mut self, id: String, serial: u64, login: Arc<emaki_core::remote::Login>, cx: &mut Context<Self>) {
        let remote = id.clone();
        let task = cx.background_spawn(async move { login.wait().and_then(|()| emaki_core::remote::check_sign_ins(&remote)) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            this.update(cx, |this, cx| this.remote_signed(serial, done, cx)).ok();
        })
        .detach();
    }

    /// Cancel: the sign-in there ended, and the line folds away. The page
    /// left open in the browser does nothing more.
    pub(crate) fn remote_sign_in_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(login) = self.remote_login.take().and_then(|l| l.login) {
            cx.background_spawn(async move { login.cancel() }).detach();
        }
        cx.notify();
    }

    /// How a sign-in ended: the agent signed in, and the line folds away
    /// with its mark now ticked; or why not.
    fn remote_signed(&mut self, serial: u64, done: Result<emaki_core::remote::Probe, String>, cx: &mut Context<Self>) {
        let Some(l) = self.remote_login.as_mut().filter(|l| l.serial == serial) else { return };
        let (id, agent) = (l.id.clone(), l.account);
        let id = id.as_str();
        l.login = None;
        match done {
            Ok(p) if p.account_signed_in(agent) == Some(true) => {
                self.remote_login = None;
                self.sign_checks.insert(id.to_string(), (Instant::now(), false));
                if let Some(s) = self.remote_links.get_mut(id) {
                    s.probe = Some(p);
                }
            }
            Ok(_) => l.stage = LoginStage::Failed(tf("{agent} there still says it is not signed in", &[("agent", &agent.display_name())]).to_string()),
            Err(e) => l.stage = LoginStage::Failed(e),
        }
        cx.notify();
    }

    /// The code typed: handed to the sign-in there, and Claude Code asked
    /// again whether it is signed in.
    pub(crate) fn remote_sign_in_finish(&mut self, cx: &mut Context<Self>) {
        let code = self.remote_code.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        let Some(l) = self.remote_login.as_mut().filter(|l| matches!(l.stage, LoginStage::Code(_))) else { return };
        let Some(login) = l.login.clone() else { return };
        if code.is_empty() {
            return;
        }
        l.stage = LoginStage::Sending;
        cx.notify();
        let id = l.id.clone();
        let remote = id.clone();
        let serial = l.serial;
        let task = cx.background_spawn(async move { login.finish(&code).and_then(|()| emaki_core::remote::check_sign_ins(&remote)) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            this.update(cx, |this, cx| this.remote_signed(serial, done, cx)).ok();
        })
        .detach();
    }

    /// This computer as another reaches it: whether its ssh server is on,
    /// the way to the system's switch for it, and what to type there.
    fn here_group(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let here = self.here.clone().unwrap_or_default();
        let mono = theme.mono_font_family.clone();
        let value = |id: &'static str, text: String| -> AnyElement {
            let copied = self.here_copied.as_ref().is_some_and(|(k, at)| k == id && at.elapsed() < Duration::from_millis(1600));
            let text_for_copy = text.clone();
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(div().max_w(px(300.)).truncate().font_family(mono.clone()).text_size(px(12.5)).text_color(if text.is_empty() { theme.muted_foreground } else { theme.foreground }).child(if text.is_empty() { t("Not found").to_string() } else { text }))
                .child(
                    div()
                        .id(SharedString::from(format!("copy-{id}")))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(toward(theme.muted_foreground, theme.foreground, SharedString::from(format!("copy-{id}")))).lights(light(SharedString::from(format!("copy-{id}"))), theme.muted)
                        .managed_tooltip(move |window, cx| crate::workbench::tip(if copied { t("Copied") } else { t("Copy") }, window, cx))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            if !text_for_copy.is_empty() {
                                cx.write_to_clipboard(ClipboardItem::new_string(text_for_copy.clone()));
                                this.here_copied = Some((id.to_string(), Instant::now()));
                                cx.notify();
                            }
                        }))
                        .child(Icon::default().path(if copied { "icons/check.svg" } else { "icons/copy.svg" }).with_size(px(14.))),
                )
                .into_any_element()
        };
        let state = div().text_size(px(12.5)).text_color(if here.listening { theme.green } else { theme.muted_foreground }).child(if self.here.is_none() { t("Looking…") } else if here.listening { t("On") } else { t("Off") });
        let control = h_flex()
            .gap(px(10.))
            .items_center()
            .child(state)
            .when(cfg!(target_os = "macos"), |d| {
                d.child(crate::branches::small_pill("open-sharing", "icons/external-link.svg", t("Open Sharing Settings"), Press::Quiet, false, &theme).h(CONTROL_H).on_click(|_, _, cx| crate::sys::open_url("x-apple.systempreferences:com.apple.Sharing-Settings.extension", cx)))
            })
            .into_any_element();
        let login_note = div().child(t("Turn on to let this computer be controlled")).into_any_element();
        // What the other computer's Target address takes: the account at
        // this computer's name.
        let by_name = if here.account.is_empty() || here.computer.is_empty() { String::new() } else { format!("{}@{}", here.account, here.computer) };
        let address_note = div().child(t("Provide to your controlling computer")).into_any_element();
        group(
            None,
            None,
            vec![line(t("Remote Login"), Some(login_note), control, &theme), line(t("Address"), Some(address_note), value("address", by_name), &theme)],
            &theme,
        )
    }

    /// Ask, off the window's thread, how this computer is reached.
    pub(crate) fn ask_here(&mut self, cx: &mut Context<Self>) {
        self.here_asked = Some(Instant::now());
        let task = cx.background_spawn(async move { emaki_core::remote::here() });
        cx.spawn(async move |this, cx| {
            let here = task.await;
            this.update(cx, |this, cx| {
                this.here = Some(here);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Add the remote the form names: reached first, with its password
    /// letting this computer's key in when the key alone is not let in,
    /// and kept only once it answers.
    pub(crate) fn remote_add(&mut self, cx: &mut Context<Self>) {
        if self.remote_adding {
            return;
        }
        let Some(input) = self.remote_input.clone() else { return };
        let typed = input.read(cx).value().trim().to_string();
        if typed.is_empty() {
            return;
        }
        let password = self.remote_password.as_ref().map(|p| p.read(cx).value().to_string()).unwrap_or_default();
        let (user, rest) = match typed.rsplit_once('@') {
            Some((u, h)) => (u.to_string(), h.to_string()),
            None => (String::new(), typed.clone()),
        };
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') && p.parse::<u16>().is_ok() => (h.to_string(), p.parse().unwrap_or(0)),
            _ => (rest.clone(), 0),
        };
        self.remote_adding = true;
        self.remote_said = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            use emaki_core::remote;
            // Kept only once it answers: nothing shows until then.
            let mut d = remote::draft(&host, &user, port);
            let existed = remote::remotes().iter().any(|k| k.id == d.id);
            let mut reached = remote::probe(&d);
            if matches!(&reached, Err(e) if e == "permission denied") && !password.is_empty() {
                reached = remote::install_key(&d, &password).and_then(|_| remote::probe(&d));
            }
            let p = reached.map_err(|e| if e == "permission denied" && password.is_empty() { "permission denied: no password was given".to_string() } else { e })?;
            // Named as its person names it (a Mac's Computer Name), else
            // by its host's name; never by its address.
            let name = p.name();
            if !name.is_empty() && !existed {
                d.name = name;
            }
            d.off = false;
            // A computer kept already by another way takes this one as a
            // way of its own.
            let before = remote::remotes();
            let kept = remote::settle(&d, &p).map_err(|e| e.to_string())?;
            let had = before.iter().find(|k| k.id == kept.id).map(|k| k.ways.clone());
            let added: Vec<remote::Way> = match &had {
                Some(had) => kept.ways.iter().filter(|w| !had.contains(w)).cloned().collect(),
                None => Vec::new(),
            };
            Ok((kept.id.clone(), had.is_some(), p, added))
        });
        cx.spawn(async move |this, cx| {
            let done: Result<(String, bool, emaki_core::remote::Probe, Vec<emaki_core::remote::Way>), String> = task.await;
            this.update(cx, |this, cx| {
                this.remote_adding = false;
                match done {
                    Ok((id, existed, probe, added)) => {
                        for w in added {
                            this.remote_way_born.push((id.clone(), w, Instant::now()));
                        }
                        this.remote_said = None;
                        this.remote_clear = true;
                        // It answered just now: connected by this way, it
                        // stands as connected while its link starts, and a
                        // new one grows in. A way added to a computer
                        // connected by another leaves that as it stands.
                        if emaki_core::remote::find(&id).is_some_and(|k| !k.off && probe.way.as_ref() == Some(&k.way())) {
                            this.remote_links.insert(id.clone(), emaki_core::remote::LinkStatus { state: emaki_core::remote::LinkState::Connected, probe: Some(probe) });
                        }
                        if !existed {
                            this.remote_born = Some((id, Instant::now()));
                        }
                        this.hub.link_remotes();
                        this.hub.refresh();
                    }
                    Err(e) => {
                        eprintln!("emaki: could not connect to the remote computer: {e}");
                        this.remote_failed(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Say at Connect's left that it could not, for a moment, and draw
    /// again once the words are gone.
    /// A press on an agent's mark beside a saved computer, as the probe's
    /// `remotesign` step makes it: what a click there does in each state.
    pub(crate) fn agent_mark_pressed(&mut self, id: &str, agent: Account, cx: &mut Context<Self>) {
        use emaki_core::remote::LinkState;
        let Some(d) = emaki_core::remote::find(id) else { return };
        let probe = self.remote_links.get(id).and_then(|s| s.probe.clone()).or_else(|| emaki_core::remote::probed(id));
        if probe.and_then(|p| p.account_signed_in(agent)) != Some(false) || agent == Account::Agent(AgentId::Antigravity) {
            return;
        }
        let reaching = !d.off && self.remote_links.get(id).is_some_and(|s| matches!(s.state, LinkState::Connecting | LinkState::Connected | LinkState::Copying(..)));
        if !d.off && self.remote_linked(id) && self.remote_login.as_ref().is_none_or(|l| l.id != id) {
            self.remote_sign_in(id, agent, cx);
        } else if !reaching {
            self.connect_first(id, agent, cx);
        }
    }

    /// Open or shut a saved computer's credentials beside its name.
    pub(crate) fn remote_creds_toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.remote_creds_open.remove(id) {
            self.remote_creds_open.insert(id.to_string());
        }
        cx.notify();
    }

    /// A press on an agent's mark that cannot sign in until the computer
    /// is reached: the words to the marks' right say so, and fade by
    /// themselves, as "Connection failed" does.
    pub(crate) fn connect_first(&mut self, id: &str, agent: Account, cx: &mut Context<Self>) {
        let serial = self.connect_first.as_ref().map_or(0, |f| f.3 + 1);
        self.connect_first = Some((id.to_string(), agent, Instant::now(), serial));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REMOTE_SAID_FOR).await;
            this.update(cx, |this, cx| {
                if this.connect_first.as_ref().is_some_and(|f| f.3 == serial) {
                    this.connect_first = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn remote_failed(&mut self, cx: &mut Context<Self>) {
        self.remote_said = Some(Instant::now());
        self.remote_said_n += 1;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REMOTE_SAID_FOR).await;
            this.update(cx, |this, cx| {
                if this.remote_said.is_some_and(|at| at.elapsed() >= REMOTE_SAID_FOR) {
                    this.remote_said = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Connect a saved remote again, or disconnect it: kept either way,
    /// its link started or ended, and said so at once in its row.
    pub(crate) fn remote_connect(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if let Err(e) = emaki_core::remote::set_off(id, !on) {
            self.kept(Err(e));
            return cx.notify();
        }
        if on {
            self.remote_links.insert(id.to_string(), emaki_core::remote::LinkStatus { state: emaki_core::remote::LinkState::Connecting, probe: emaki_core::remote::probed(id) });
        } else {
            self.remote_links.remove(id);
        }
        // A link already running, after a failure, tries again at once.
        self.hub.link_remotes();
        if on {
            self.hub.retry_remote(id);
        }
        self.hub.refresh();
        cx.notify();
    }

    /// Connect a saved computer by one of its ways: it is disconnected,
    /// so no other is in use.
    pub(crate) fn remote_connect_by(&mut self, id: &str, way: &emaki_core::remote::Way, cx: &mut Context<Self>) {
        if let Err(e) = emaki_core::remote::connect_by(id, way) {
            self.kept(Err(e));
            return cx.notify();
        }
        self.remote_connect(id, true, cx);
    }

    /// Write a saved computer's name in its row: the field holds the name,
    /// all of it chosen, and takes the keys.
    pub(crate) fn remote_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(input), Some(d)) = (self.remote_name.clone(), emaki_core::remote::find(id)) else { return };
        self.remote_naming = Some(id.to_string());
        input.update(cx, |s, cx| {
            s.set_value(d.name.clone(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    /// Keep the name written: an empty one leaves the name as it was.
    pub(crate) fn remote_rename_commit(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.remote_naming.take() else { return };
        let name = self.remote_name.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        if !name.is_empty() {
            if let Err(e) = emaki_core::remote::rename(&id, &name) {
                self.kept(Err(e));
            }
            self.relabel();
        }
        if refocus {
            window.focus(&self.settings_focus, cx);
        }
        cx.notify();
    }

    /// Escape in the name: as it was.
    pub(crate) fn remote_rename_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_naming = None;
        window.focus(&self.settings_focus, cx);
        cx.notify();
    }

    /// The bin pressed: ask, where the bin stood, whether to remove the
    /// computer.
    pub(crate) fn remote_confirm_ask(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remote_confirm = Some((id.to_string(), Instant::now()));
        cx.notify();
    }

    /// Forget one way to a saved computer: its row folds away. The way in
    /// use is not offered, and the last goes with the computer.
    /// The person's word that a saved computer's new key is its own (Trust
    /// New Key): the key kept for that way forgotten, off the window's
    /// thread, and the computer connected by it, which takes the key it is
    /// offered as a new computer's.
    pub(crate) fn remote_trust_key(&mut self, id: &str, way: &emaki_core::remote::Way, cx: &mut Context<Self>) {
        self.remote_key_changed.remove(id);
        let (id, way) = (id.to_string(), way.clone());
        let w = way.clone();
        let task = cx.background_spawn(async move { emaki_core::remote::forget_host_key(&w) });
        cx.spawn(async move |this, cx| {
            task.await;
            this.update(cx, |this, cx| this.remote_connect_by(&id, &way, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    /// The keys kept for these ways forgotten, off the window's thread: a
    /// computer removed, or one of its ways, is met as a new computer when
    /// it is saved again. A way another saved computer is reached by keeps
    /// its key.
    fn forget_keys(&self, gone: Vec<emaki_core::remote::Way>, cx: &mut Context<Self>) {
        let others: Vec<emaki_core::remote::Way> = emaki_core::remote::remotes().into_iter().flat_map(|d| d.ways).collect();
        let gone: Vec<emaki_core::remote::Way> = gone.into_iter().filter(|w| !others.iter().any(|o| o.host == w.host && o.port == w.port)).collect();
        if !gone.is_empty() {
            cx.background_spawn(async move { gone.iter().for_each(emaki_core::remote::forget_host_key) }).detach();
        }
    }

    pub(crate) fn remote_remove_way(&mut self, id: &str, way: &emaki_core::remote::Way, cx: &mut Context<Self>) {
        let Some(at) = emaki_core::remote::find(id).and_then(|d| d.ways.iter().position(|w| w == way)) else { return };
        if let Err(e) = emaki_core::remote::remove_way(id, way) {
            self.kept(Err(e));
            return cx.notify();
        }
        if self.remote_key_changed.get(id) == Some(way) {
            self.remote_key_changed.remove(id);
        }
        self.forget_keys(vec![way.clone()], cx);
        self.remote_way_leaving = Some((id.to_string(), at, way.clone(), Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLD_ANIM).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        self.hub.link_remotes();
        cx.notify();
    }

    /// Forget a remote: its link ends and its sessions leave the lists.
    /// What was copied of them stays on disk and comes back with it.
    pub(crate) fn remote_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let list = emaki_core::remote::remotes();
        // One that could not be taken off the list stays in it.
        if let Err(e) = emaki_core::remote::remove(id) {
            self.kept(Err(e));
            return cx.notify();
        }
        if let Some(ix) = list.iter().position(|d| d.id == id) {
            self.remote_leaving = Some((ix, list[ix].clone(), Instant::now()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FOLD_ANIM).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        self.remote_key_changed.remove(id);
        let ways = list.into_iter().find(|d| d.id == id).map(|d| d.ways).unwrap_or_default();
        self.forget_keys(ways, cx);
        self.remote_links.remove(id);
        self.hub.link_remotes();
        self.hub.refresh();
        cx.notify();
    }

    /// Shortcuts: the window's commands whose keys may change, or the
    /// file editor's, a group a card of rows as every section has them,
    /// two commands to a row: a name at the left, its keys at the right.
    /// A press on a command waits for its new keys, and one whose keys
    /// were changed has a button before them that puts its own back.
    fn shortcut_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        crate::shortcuts::on_page(self.settings_page("shortcuts"))
            .iter()
            .map(|(name, list)| {
                let last = list.len().div_ceil(2) - 1;
                let rows = list
                    .chunks(2)
                    .enumerate()
                    .map(|(i, pair)| {
                        // The corners of the card a cell stands in.
                        let round = |on: bool| if on { CARD_R - px(1.) } else { px(0.) };
                        let (top, foot) = (round(i == 0), round(i == last));
                        let left = self.shortcut_cell(&pair[0], Corners { top_left: top, bottom_left: foot, ..Default::default() }, cx);
                        // A short last row keeps its one command a half.
                        let right = pair.get(1).map_or_else(|| div().into_any_element(), |c| self.shortcut_cell(c, Corners { top_right: top, bottom_right: foot, ..Default::default() }, cx));
                        halves(left, right, &theme)
                    })
                    .collect();
                group(Some(t(name).into()), None, rows, &theme)
            })
            .collect()
    }

    /// One command: its name, or for a moment what has the keys just
    /// pressed; and its keys, or while it waits for new ones the
    /// modifiers held, in a field that takes the accent.
    fn shortcut_cell(&self, c: &'static crate::shortcuts::Command, corners: Corners<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        use crate::shortcuts;
        let theme = cx.theme().clone();
        let id = c.id;
        let waiting = self.shortcut_rec == Some(id);
        let refused = self.shortcut_refused.as_ref().filter(|(on, _, at)| *on == id && at.elapsed() < REFUSED_FOR).map(|(_, said, _)| said.clone());
        let keys = shortcuts::keys_of(id);
        let caps = if waiting { shortcuts::held(&self.shortcut_held) } else { shortcuts::caps(&keys) };
        let keys_shown = if caps.is_empty() {
            div().text_size(px(12.)).text_color(theme.link).child(t("Press a shortcut")).into_any_element()
        } else {
            // A chord's strokes stand apart.
            h_flex().gap(px(3.)).text_color(if waiting { theme.link } else { theme.foreground }).children(caps.iter().map(|k| if k.is_empty() { div().w(px(4.)) } else { crate::workbench::key_cap_sized(k, 20., 11.) })).into_any_element()
        };
        // New keys, or the wait begun or ended, fade in.
        let keys_shown = div().flex().items_center().child(keys_shown).with_animation(
            ElementId::Name(format!("shortcut-{id}-{keys}-{waiting}-{}", caps.concat()).into()),
            Animation::new(FOLD_ANIM).with_easing(ease_out_quint()),
            |d, t| d.opacity(t),
        );
        let key = SharedString::from(format!("shortcut-{id}"));
        let field = div()
            .flex_shrink_0()
            .h(px(28.))
            .px(px(4.))
            .flex()
            .items_center()
            .rounded(px(7.))
            .border_1()
            .border_color(if waiting { theme.primary } else { transparent_black() })
            .bg(if waiting { theme.primary.opacity(0.08) } else { transparent_black() })
            .child(keys_shown);
        let name = match refused {
            Some(said) => div().flex_1().min_w_0().overflow_hidden().text_size(px(13.)).text_color(theme.danger).child(crate::workbench::key_text(&said)),
            None => div().flex_1().min_w_0().truncate().text_size(px(13.)).child(t(c.name)),
        };
        h_flex()
            .id(key.clone())
            .relative()
            .child(hover_layer(light(key.clone())))
            // The whole of the cell takes the press, so the whole of it lights,
            // with the card's corners where it has them.
            .child(div().absolute().inset_0().rounded_tl(corners.top_left).rounded_tr(corners.top_right).rounded_bl(corners.bottom_left).rounded_br(corners.bottom_right).bg(toward(transparent_black(), theme.foreground.opacity(0.045), key)))
            .w_full()
            .h(px(SHORTCUT_ROW))
            // The keys end where a row's control does, their field a little
            // past them.
            .pl(px(14.))
            .pr(px(10.))
            .gap(px(8.))
            .items_center()
            .cursor_pointer()
            // Its own press is not the press elsewhere that stops a wait.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.shortcut_rec = if this.shortcut_rec == Some(id) { None } else { Some(id) };
                this.shortcut_held = window.modifiers();
                this.shortcut_refused = None;
                window.focus(&this.settings_focus, cx);
                cx.notify();
            }))
            .child(name)
            .children(self.shortcut_reset(c, cx))
            .child(field)
            .into_any_element()
    }

    /// Before the keys of a command whose keys were changed: a button
    /// that puts its own back, coming and going in motion as the Size page's
    /// does.
    fn shortcut_reset(&self, c: &'static crate::shortcuts::Command, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = c.id;
        let shown = crate::shortcuts::changed(id) && self.shortcut_rec != Some(id);
        let key = format!("shortcut-reset-{id}");
        let moving = self.presence(&key, shown, cx);
        if !shown && moving.is_none() {
            return None;
        }
        let theme = cx.theme().clone();
        let tip: SharedString = tf("Reset to {keys}", &[("keys", &crate::shortcuts::caps(c.keys).concat())]).into();
        let button = div()
            .id(SharedString::from(key.clone()))
            .flex_shrink_0()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.muted_foreground)
            .when(shown, |d| {
                d.cursor_pointer()
                    .inks(light(SharedString::from(key.clone())), theme.muted_foreground, theme.foreground)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        cx.stop_propagation();
                        this.set_shortcut(id, None, cx);
                    }))
            })
            .managed_tooltip(move |window, cx| crate::workbench::tip(tip.clone(), window, cx))
            .child(Icon::default().path("icons/rotate.svg").with_size(px(13.)));
        Some(match moving {
            Some((coming, _)) => button.opacity(Self::amount_of(coming, self.progress(&key))).child(crate::workbench::next_frame()).into_any_element(),
            None => button.into_any_element(),
        })
    }

    /// A key pressed anywhere while a tile waits for its keys, before any
    /// binding hears it (`Workbench::new`): Escape stops the wait, keys
    /// with ⌘ or Ctrl become the command's unless something has them
    /// already, which the tile says for a moment, and any other key is
    /// passed over. Whether the key was the tile's.
    pub(crate) fn shortcut_key(&mut self, k: &Keystroke, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.shortcut_rec else { return false };
        if !self.is_settings_window(window) {
            return false;
        }
        if k.key == "escape" && !k.modifiers.modified() {
            self.shortcut_rec = None;
            cx.notify();
            return true;
        }
        let said = match crate::shortcuts::recorded(k) {
            None => return true,
            Some(Err(needs)) => t(needs).to_string(),
            Some(Ok(keys)) => match crate::shortcuts::conflict(&keys, id, cx) {
                Some(by) => tf("Taken by {name}", &[("name", &t(by))]),
                None => {
                    self.set_shortcut(id, Some(keys), cx);
                    return true;
                }
            },
        };
        self.shortcut_refused = Some((id, said, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFUSED_FOR + Duration::from_millis(30)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
        true
    }

    /// A command's keys are these from now on, or its own with none: in
    /// `config.json`, in the window's bindings and menus, and in every
    /// label that names them.
    pub(crate) fn set_shortcut(&mut self, id: &'static str, keys: Option<String>, cx: &mut Context<Self>) {
        let Some(c) = crate::shortcuts::command(id) else { return };
        match keys.filter(|k| !crate::shortcuts::same(k, c.keys)) {
            Some(k) => self.cfg.app.shortcuts.insert(id.to_string(), k),
            None => self.cfg.app.shortcuts.remove(id),
        };
        self.shortcut_rec = None;
        self.shortcut_refused = None;
        crate::shortcuts::set_chosen(&self.cfg.app.shortcuts);
        let chosen = self.cfg.app.shortcuts.clone();
        if let Err(e) = Config::edit(move |c| c.app.shortcuts = chosen) {
            self.kept(Err(e));
        }
        crate::shortcuts::rebind(cx);
        cx.notify();
    }

    /// Which formatters' programs this machine lacks, looked for off the
    /// window's thread as Files is shown: a look is a few hundred files'
    /// stats, and one installed from a terminal is found there.
    pub(super) fn formatters_look(&mut self, cx: &mut Context<Self>) {
        use emaki_core::format::{missing_program, LANGS};
        let look = cx.background_spawn(async move { LANGS.iter().filter_map(|l| missing_program(l.key).map(|p| (l.key, p))).collect::<HashMap<_, _>>() });
        cx.spawn(async move |this, cx| {
            let lack = look.await;
            let _ = this.update(cx, |this, cx| {
                if this.format_missing != lack {
                    // A program that has come since the last look, fetched
                    // here or installed by hand, turns its languages on: it
                    // was had to format them.
                    let came: Vec<&'static str> = this.format_missing.keys().filter(|k| !lack.contains_key(*k)).copied().filter(|k| !this.cfg.app.format_langs.iter().any(|on| on == k)).collect();
                    this.format_missing = lack;
                    if !came.is_empty() {
                        this.cfg.app.format_langs.extend(came.iter().map(|k| k.to_string()));
                        this.save_app_config();
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A language's formatter where this machine lacks its program: a pill
    /// that fetches it from its own release, a line along its foot as it comes;
    /// or, for one that comes with other tools, one that opens the page saying
    /// how it is had. It is named for the formatter in every state, so nothing
    /// beside it moves: how far it is, or that it did not come, is the hover's.
    fn formatter_pill(&self, key: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let program = *self.format_missing.get(key)?;
        let entry = emaki_core::formatters::named(program)?;
        let theme = cx.theme().clone();
        let id: SharedString = format!("formatter-{key}").into();
        let pill = |icon| crate::branches::small_pill(id, icon, entry.name, Press::Quiet, false, &theme);
        let Some(source) = entry.source() else {
            let needs = entry.needs.as_ref()?;
            let (home, how) = (entry.home, needs.how);
            let said: SharedString = [tf("Needs {program}", &[("program", &needs.program)]), how.to_string()].iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join("\n").into();
            return Some(
                pill("icons/external-link.svg")
                    .managed_tooltip(move |window, cx| crate::workbench::tip(said.clone(), window, cx))
                    .on_click(move |_, _, cx| crate::sys::open_url(home, cx))
                    .into_any_element(),
            );
        };
        let came = self.formatter_fetching.get(program).map(|n| (*n as f32 / source.bytes.max(1) as f32).clamp(0., 1.));
        let (icon, words): (&'static str, SharedString) = match came {
            Some(part) => ("icons/download.svg", tf("Downloading… {percent}%", &[("percent", &((part * 100.).round() as u32))]).into()),
            None if self.formatter_failed.contains(program) => ("icons/triangle-alert.svg", t("Download failed").into()),
            None => ("icons/download.svg", tf("Download {size}", &[("size", &pack_size(source.bytes))]).into()),
        };
        Some(
            pill(icon)
                .managed_tooltip(move |window, cx| crate::workbench::tip(words.clone(), window, cx))
                .relative()
                .overflow_hidden()
                .when_some(came, |d, came| d.cursor_default().child(div().absolute().left_0().bottom_0().h(px(2.)).w(relative(came.max(0.02))).bg(theme.primary)))
                .when(came.is_none(), |d| {
                    d.on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.formatter_fetch(program, cx);
                    }))
                })
                .into_any_element(),
        )
    }

    /// A formatter's program fetched off the window's thread, its row looked
    /// at again once it is here.
    fn formatter_fetch(&mut self, program: &'static str, cx: &mut Context<Self>) {
        let Some(entry) = emaki_core::formatters::named(program) else { return };
        if self.formatter_fetching.contains_key(program) {
            return;
        }
        self.formatter_failed.remove(program);
        self.formatter_fetching.insert(program, 0);
        cx.notify();
        let whole = entry.source().map_or(1, |s| s.bytes);
        let (step, mut heard) = steps(whole);
        let fetch = cx.background_spawn(async move { emaki_core::formatters::fetch(entry, &|n, _| step(n)) });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(n) = heard.next().await {
                let _ = this.update(cx, |this, cx| {
                    this.formatter_fetching.insert(program, n);
                    cx.notify();
                });
            }
            let got = fetch.await;
            let _ = this.update(cx, |this, cx| {
                this.formatter_fetching.remove(program);
                match got {
                    Ok(_) => this.formatters_look(cx),
                    Err(e) => {
                        eprintln!("emaki: {program} was not fetched: {e}");
                        this.formatter_failed.insert(program);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Files: how a file that shows two ways opens, and the languages put in
    /// their form as a file is saved, two to a row, each with its formatter and
    /// a switch of its own. The rows are paler while formatting is off, and may
    /// be set all the same.
    fn files_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let formatting = self.cfg.app.format_on_save;
        let format_on_save = self.switch(
            "format-on-save",
            formatting,
            Rc::new(|this, on, _, cx| {
                this.cfg.app.format_on_save = on;
                this.save_app_config();
                cx.notify();
            }),
            cx,
        );
        let moving = self.amount("format-rows", formatting, cx);
        let there = moving.unwrap_or(if formatting { 1. } else { 0. });
        let half = || h_flex().w_full().h(px(40.)).px(px(14.)).gap(px(9.)).items_center();
        let mut language = |l: &emaki_core::format::Lang| {
            let key = l.key;
            // Off, pale and deaf while its program is not here: turned on,
            // it would leave the file as typed.
            let get = self.formatter_pill(key, cx);
            let missing = self.format_missing.contains_key(key);
            let on = !missing && self.cfg.app.format_langs.iter().any(|k| k == key);
            let switch = self.switch_live(
                key,
                on,
                !missing,
                Rc::new(move |this, on, _, cx| {
                    this.cfg.app.format_langs.retain(|k| k != key);
                    if on {
                        this.cfg.app.format_langs.push(key.to_string());
                    }
                    this.save_app_config();
                    cx.notify();
                }),
                cx,
            );
            half()
                .child(crate::assets::file_icon(l.file, dark, px(16.)).flex_shrink_0())
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(7.))
                        .items_baseline()
                        .child(div().flex_shrink_0().text_size(px(13.)).child(t(l.name)))
                        .when(get.is_none(), |d| d.child(div().min_w_0().truncate().text_size(px(11.5)).text_color(theme.muted_foreground).child(l.by))),
                )
                // A formatter this machine lacks: the pill that brings it,
                // in its name's place.
                .children(get)
                .child(switch)
                .into_any_element()
        };
        let rows = emaki_core::format::LANGS
            .chunks(2)
            .map(|pair| {
                let left = language(&pair[0]);
                let right = pair.get(1).map(&mut language).unwrap_or_else(|| half().into_any_element());
                div().opacity(0.75 + 0.25 * there).when(moving.is_some(), |d| d.child(crate::workbench::next_frame())).child(halves(left, right, &theme)).into_any_element()
            })
            .collect();
        let raw = self.cfg.app.file_view == "raw";
        let view = div().w(CONTROL_W).child(self.segmented("file-view", vec![("rendered", t("Rendered").into(), None), ("raw", t("Raw").into(), None)], if raw { "raw" } else { "rendered" }, Rc::new(|this, key, _, cx| this.set_file_view(key == "raw", cx)), cx)).into_any_element();
        vec![group(None, None, vec![line(t("Open files as"), None, view, &theme)], &theme), group(Some(t("Format on save").into()), Some(format_on_save), rows, &theme)]
    }

    /// Updates, at About's foot, as little as possible:
    /// what a check found, and one button that is "Check for updates"
    /// until a check finds something and "Update to x" after, in the
    /// same place. What a check found, or the new release's notes, stand
    /// beside the row's name, in room the row has in every state, and go
    /// after `NOTE_FOR`: a line under the name grew the row and
    /// moved the card under it (`docs/design.md`, A press moves nothing).
    /// A download's progress stays while it runs.
    fn updates_group(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let u = &self.update;
        let lasting = u.installing;
        let waits = u.fetched.is_some();
        let update_line = if waits {
            count(u.waits, "Restarts when {n} session is done", "Restarts when {n} sessions are done")
        } else if u.installing {
            match u.progress {
                Some((done, Some(total))) if total > 0 => tf("Downloading… {percent}%", &[("percent", &(done * 100 / total))]),
                Some(_) => t("Downloading…").to_string(),
                None => t("Installing… Emaki restarts by itself.").to_string(),
            }
        } else if !u.install_error.is_empty() {
            tf("The update did not go through: {e}", &[("e", &u.install_error)])
        } else if !u.error.is_empty() {
            t("Could not reach GitHub.").to_string()
        } else if u.available.is_none() && u.answered && !u.automatic {
            t("Up to date.").to_string()
        } else {
            String::new()
        };
        let can_install = u.available.is_some() && !u.installing && update::asset_name().is_some();
        let (checking, installing) = (u.checking, u.installing);
        let notes_url = u.available.as_deref().map(update::release_page);
        // At least `UPDATE_W`, so the words change in place; a language
        // whose words run longer widens it to them, its right edge where
        // the other controls end.
        let press = |id: &'static str, icon: &'static str, label: SharedString, kind: Press, off: bool| crate::branches::small_pill(id, icon, label, kind, off, &theme).h(CONTROL_H).min_w(UPDATE_W).justify_center();
        let button = if can_install {
            press("update-now", "icons/download.svg", tf("Update to {version}", &[("version", &u.available.as_deref().unwrap_or(""))]).into(), Press::Primary, false).on_click(cx.listener(|this, _, _, cx| this.install_update_now(cx))).into_any_element()
        } else if waits {
            press("update-restart", "icons/refresh.svg", t("Restart Now").into(), Press::Primary, false).on_click(cx.listener(|this, _, _, cx| this.update_if_free(true, cx))).into_any_element()
        } else if installing {
            press("update-busy", "icons/download.svg", t("Updating…").into(), Press::Quiet, true).into_any_element()
        } else {
            press("update-check", "icons/refresh.svg", if checking { t("Checking…") } else { t("Check for updates") }.into(), Press::Quiet, checking).on_click(cx.listener(|this, _, _, cx| this.check_updates_now(cx))).into_any_element()
        };
        let (link_color, link_hover) = (theme.muted_foreground, theme.link);
        // The version is on the title card above; the line says only what
        // a check found, or links the new release's notes.
        let words: Option<SharedString> = (!update_line.is_empty()).then(|| update_line.clone().into());
        let note: Option<AnyElement> = match (words, notes_url) {
            (Some(w), _) => {
                let whole = w.clone();
                Some(div().id("update-said").min_w_0().truncate().managed_tooltip(move |window, cx| crate::workbench::tip(whole.clone(), window, cx)).child(w).into_any_element())
            }
            (None, Some(url)) => Some(
                div()
                    .id("update-notes")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(toward(link_color, link_hover, "update-notes"))
                    .text_decoration_1()
                    .text_decoration_color(toward(link_color.opacity(0.6), link_hover, "update-notes"))
                    .child(hover_layer("update-notes"))
                    .on_click(move |_, _, cx| crate::sys::open_url(&url, cx))
                    .child(t("Release notes"))
                    .into_any_element(),
            ),
            (None, None) => None,
        };
        let note = note.and_then(|n| if lasting { Some(n) } else { passing("update-note", n, &u.said, NOTE_FOR, cx) });
        let auto_check = self.switch("update-auto", self.cfg.app.check_updates, Rc::new(|this, on, _, cx| this.set_check_updates(on, cx)), cx);
        group(None, None, vec![line_noted(t("Updates"), note, button, &theme), line(t("Check automatically"), None, auto_check, &theme)], &theme)
    }

    /// A file of Emaki's own (`licenses.rs`) in the file's pane. The pane
    /// stands on a project's page: false with none showing, and nothing is
    /// opened.
    pub(crate) fn show_own_file(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.page != Page::Session || self.files_root().is_none() {
            return false;
        }
        self.file_preview(path, window, cx);
        true
    }

    /// Who makes Emaki: the app on a title card, a sentence naming the
    /// studio and its two owners, each name a link to where they are
    /// found, and the updates last, so the credits stay with the card.
    fn about_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        // A copy from the Microsoft Store is updated by the Store.
        let updates = (!update::from_store()).then(|| self.updates_group(cx));
        let current = update::current_version();
        let link_hover = theme.link;
        let link = |id: &'static str, name: &'static str, url: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(toward(theme.foreground, link_hover, id))
                .text_decoration_1()
                .text_decoration_color(toward(theme.foreground.opacity(0.35), link_hover, id))
                .child(hover_layer(id))
                .on_click(move |_, _, cx| crate::sys::open_url(url, cx))
                .child(name)
        };
        let prose = || h_flex().flex_wrap().justify_center().text_size(px(13.5)).line_height(px(22.)).text_color(theme.muted_foreground);
        let go = |id: &'static str, icon: &'static str, label: &'static str, url: String| crate::branches::small_pill(id, icon, label, Press::Quiet, false, &theme).h(CONTROL_H).on_click(move |_, _, cx| crate::sys::open_url(&url, cx));
        let mut rows = vec![
            // A title card, set in the middle as a film's first one is:
            // who presents, the app as the sidebar names it, and its
            // version. The icon and the name are each a link to the
            // app's own page: two things to press, and the room between
            // them is not one.
            v_flex()
                .w_full()
                .items_center()
                .pt(px(24.))
                .pb(px(20.))
                .rounded(CARD_R)
                .border_1()
                .border_color(theme.border)
                .bg(card_ground(&theme))
                .child(crate::i18n::weave(t("{studio} presents"), vec![("studio", link("about-studio", "Alkaline Software", "https://github.com/alkaline-software").into_any_element())], prose().text_size(px(14.))))
                .child(div().id("about-icon").mt(px(18.)).cursor_pointer().opacity(1. - 0.18 * over("about-icon")).child(hover_layer("about-icon")).on_click(|_, _, cx| crate::sys::open_url("https://emaki.lol", cx)).child(img("icon/app-large.png").size(px(88.)).flex_shrink_0()))
                .child(
                    div()
                        .id("about-name")
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .opacity(1. - 0.18 * over("about-name")).child(hover_layer("about-name"))
                        .on_click(|_, _, cx| crate::sys::open_url("https://emaki.lol", cx))
                        .line_height(px(48.))
                        .text_color(theme.link)
                        .child(div().text_size(px(42.)).when_some(crate::fonts::wordmark_family(cx), |d, f| d.font_family(f)).child("Emaki"))
                        .child(crate::fonts::kanji(42., cx)),
                )
                .child(div().mt(px(4.)).text_size(px(12.5)).text_color(theme.muted_foreground).child(tf("Version {version}", &[("version", &current)])))
                .into_any_element(),
            v_flex()
                .w_full()
                .items_center()
                .gap(px(16.))
                .pt(px(4.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(go("about-site", "icons/globe.svg", t("Website"), "https://emaki.lol".into()))
                        .child(go("about-source", "icons/github.svg", "GitHub", update::repo_page()))
                        .child(go("about-notes", "icons/file-text.svg", t("Release Notes"), update::release_page(&current)))
                        .child(crate::branches::small_pill("about-licenses", "icons/book-open.svg", t("Licenses"), Press::Quiet, false, &theme).h(CONTROL_H).on_click(|_, _, cx| cx.defer(crate::licenses::show))),
                )
                .into_any_element(),
        ];
        // More room over it than the page's gap, so the pills close the
        // credits and the card starts something else.
        rows.extend(updates.map(|u| div().w_full().pt(px(12.)).child(u).into_any_element()));
        // The words of care, the README's too.
        let said = |words: &'static str| div().max_w(px(540.)).text_center().child(words);
        rows.push(
            v_flex()
                .w_full()
                .items_center()
                .pt(px(2.))
                .gap(px(5.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(theme.muted_foreground)
                .child(said(t("We do our best to keep your files safe and correct. Keep a copy of anything important; you use Emaki at your own risk.")))
                .child(said(t("Microsoft, Word, Excel and PowerPoint are trademarks of the Microsoft group of companies. Emaki is an independent app and is not affiliated with Microsoft.")))
                .into_any_element(),
        );
        rows
    }
}

/// The places text is set in, as the Size page names them.
const SIZE_PLACES: [(&str, &str); 5] = [("conversation", phrase("Conversation")), ("composer", phrase("Composer")), ("preview", phrase("Rendered editor")), ("editor", phrase("Raw editor")), ("terminal", phrase("Terminal"))];

/// A place's size in the sizes.
fn size_field<'a>(s: &'a mut emaki_core::config::TextSizes, key: &str) -> &'a mut f32 {
    match key {
        "conversation" => &mut s.conversation,
        "composer" => &mut s.composer,
        "preview" => &mut s.preview,
        "editor" => &mut s.editor,
        _ => &mut s.terminal,
    }
}

/// What a size's field takes as it is typed: two digits at most, and a
/// tenth after a point.
fn size_typable(text: &str) -> bool {
    let (whole, tenth) = text.split_once('.').unwrap_or((text, ""));
    whole.len() <= 2 && tenth.len() <= 1 && whole.chars().chain(tenth.chars()).all(|c| c.is_ascii_digit())
}

/// A size as its field says it: a whole point bare, a tenth after it.
fn size_words(v: f32) -> String {
    if v.fract() == 0. { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// The room between two groups of a section.
const GROUP_GAP: f32 = 14.;

/// A section whose groups after the first bring the room over them
/// themselves (`GROUP_GAP` as their top padding), so one that comes and
/// goes takes its room with it. A column's gap outlives a group folded
/// to nothing and went at once at the fold's end; a negative margin to
/// take it back stopped working once the group was shorter than the
/// margin, and the gap came back for the last frames.
fn section_spaced(title: &'static str, groups: Vec<AnyElement>, theme: &gpui_component::Theme) -> AnyElement {
    v_flex()
        .gap(px(12.))
        .child(div().px(px(2.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(title))
        .child(v_flex().children(groups))
        .into_any_element()
}

/// A section of a page above its groups, where a page has two ways or
/// sides to tell apart (Devices): its name a step larger and in the ink,
/// flush with the cards, over its groups.
fn section(title: &'static str, groups: Vec<AnyElement>, theme: &gpui_component::Theme) -> AnyElement {
    v_flex()
        .gap(px(12.))
        .child(div().px(px(2.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground).child(title))
        .child(v_flex().gap(px(GROUP_GAP)).children(groups))
        .into_any_element()
}

/// The list of the system's faces while it is open: the place it chooses
/// for, the row ↑ and ↓ are on, and the opening it belongs to; the family
/// whose styles show, one whose styles are going, and the last family
/// opened or shut (whether it opened, a count, and when).
#[derive(Clone)]
pub(crate) struct FontList {
    pub(crate) slot: crate::fonts::Slot,
    /// Its tile as it opened, and what keeps it by that, wherever it goes.
    pub(crate) by: Bounds<Pixels>,
    pub(crate) hung: Hung,
    pub(crate) at: usize,
    pub(crate) serial: u32,
    pub(crate) open: Option<String>,
    pub(crate) closing: Option<String>,
    pub(crate) turn: Option<(String, bool, u32, std::time::Instant)>,
}

/// The family a row of the list belongs to, as the list's item: the rows
/// before it that are families.
fn font_item_of(rows: &[FontRow], ix: usize) -> usize {
    rows.iter().take(ix + 1).filter(|r| matches!(r, FontRow::Family(_))).count().saturating_sub(1)
}

/// A row of the list of the system's faces: a family as it is, or one of
/// its styles.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FontRow {
    Family(String),
    Style(String, crate::fonts::Style),
}

/// The mark of what a remote computer can be signed in to: an agent's, or
/// GitHub's, the one the agents page draws.
fn account_icon(account: Account, size: Pixels, color: Hsla) -> Icon {
    match account {
        Account::Agent(a) => agent_icon(a, size, color),
        Account::GitHub => Icon::default().path("icons/agents/github.svg").with_size(size).text_color(color),
    }
}

/// Its color: an agent's own, and GitHub's the one its card on the agents
/// page wears (`agents_page::agent_ink`).
fn account_color(account: Account, theme: &gpui_component::Theme) -> Hsla {
    match account {
        Account::Agent(a) => agent_color(a, theme),
        Account::GitHub => emaki_core::agents::by_id("github").map(|a| crate::agents_page::agent_ink(a, theme)).unwrap_or(theme.foreground),
    }
}

/// How a field words are typed in looks, wherever it is (`text_field`, the
/// fields of a Pi agent's page): a soft ground with no line round it, for the
/// card it is on has one; a little more of it under the pointer, and the
/// accent's line while the field has the keyboard, which says which of
/// several is written in. Nothing goes past its edge: a glow round it
/// tinted the ground too, which is see-through. The element is the one
/// that tracks the field's focus.
pub(crate) fn typed_look(id: impl Into<ElementId>, d: Div, theme: &gpui_component::Theme) -> Stateful<Div> {
    let id: ElementId = id.into();
    let ground = gpui_component::input::ground(theme);
    let ring = theme.primary;
    d.rounded(px(8.))
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(toward(ground, theme.foreground.opacity(ground.a + 0.035), id.clone()))
        .child(hover_layer(light(id.clone())))
        .id(id)
        .cursor_text()
        .focus(move |s| s.border_color(ring))
}

#[cfg(test)]
mod tests {
    use super::{settings_place, suggest_trouble, Stands, SETTINGS_PAGES, SETTINGS_SECTIONS};
    use copilot::{Agent, Failure};

    /// What is wrong with the agent of the suggestions is said once: in the
    /// place of its model, or beside the group's name with the model left.
    #[test]
    fn what_is_wrong_with_the_suggestions_is_said_in_one_place() {
        for agent in Agent::ALL {
            for why in [Failure::Missing, Failure::SignedOut, Failure::Old, Failure::Ended, Failure::Refused("You've hit your limit".into())] {
                let instead = Stands::of(agent, Some(&why)) != Stands::Models(agent);
                assert_ne!(instead, suggest_trouble(agent, why.clone()).is_some(), "{agent:?} {why:?}");
            }
            assert_eq!(Stands::of(agent, None), Stands::Models(agent));
            assert!(crate::agents_page::choice_agent("suggest-from", agent.key()).is_some_and(|a| emaki_core::explain::studio_agent(a) == Some(agent)), "{agent:?} has its mark");
        }
    }

    /// The sections every product has are named, drawn and ordered as in the others.
    #[test]
    fn the_sections_are_the_studios() {
        assert_eq!(settings_panel::amiss(SETTINGS_SECTIONS), Vec::<String>::new());
    }

    /// A name a section had once leads to one there is, and a page's to its section.
    #[test]
    fn a_name_from_before_still_leads_somewhere() {
        for (was, now) in [("appearance", "general"), ("text", "fonts"), ("models", "agents"), ("sessions", "agents"), ("panels", "conversation"), ("remote", "devices"), ("updates", "about")] {
            assert_eq!(settings_place(was), Some((now, None)), "{was}");
            assert!(SETTINGS_SECTIONS.iter().any(|(k, _, _)| *k == now), "{now}");
        }
        for (section, pages) in SETTINGS_PAGES {
            for (page, _) in *pages {
                assert_eq!(settings_place(page), Some((*section, Some(*page))));
            }
        }
        assert_eq!(settings_place("nothing"), None);
    }

    /// Every command whose keys may change is on the page that a press on its name leads to.
    #[test]
    fn every_shortcut_is_on_its_page() {
        use crate::shortcuts::{groups, on_page, page_of};
        for c in groups(false).iter().chain(groups(true)).flat_map(|(_, list)| list.iter()) {
            assert!(on_page(page_of(c)).iter().any(|(_, list)| list.iter().any(|o| o.id == c.id)), "{}", c.id);
            assert_eq!(settings_place(page_of(c)), Some(("shortcuts", Some(page_of(c)))));
        }
    }
}
