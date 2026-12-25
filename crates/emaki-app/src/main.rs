//! Emaki: every coding-agent session on this machine, kept for good, in one
//! window you can also talk to.

// No console window beside the app on Windows. A debug build keeps one
// for its log; children are started without one (`emaki_core::process`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod a11y;
mod agents_page;
mod ambient;
mod assets;
mod beside;
mod branches;
mod browser;
mod copilot;
mod csd;
mod fonts;
mod format;
mod harness_page;
mod hub;
mod i18n;
mod lane;
mod licenses;
mod look;
mod panels;
mod pull_all;
mod pictures;
mod shortcuts;
mod sys;
mod term_ime;
mod term_panel;
mod transcript;
mod ui_state;
mod workbench;

use gpui::*;
use gpui_component::Root;
use i18n::t;
use workbench::{Workbench, COMPOSER_CONTEXT, FIND_CONTEXT, KEY_CONTEXT, SEARCH_CONTEXT, TERMINAL_CONTEXT};

actions!(emaki_app, [Quit, CloseWindow, Hide, HideOthers, ShowAll, Minimize, Zoom, ToggleFullScreen]);

pub use workbench::{ToggleChanges, CloseTab, Escape, FindInPage, FindNext, FindPrev, GoAgents, GoHome, GoSessions, NewBranch, OpenProject, NewSessionHere, OpenSettings, Refresh, ReopenTab, Send, Tab1, Tab2, Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, Tab9, TermBackTab, TermClear, TermNewTab, TermTab, ToggleAgent, ToggleFiles, ToggleOutline, ToggleShell, ToggleSearch, ToggleSidebar};

fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    // The commands whose keys Settings, Shortcuts, changes, first: a
    // binding of the same keys after them is asked first (⌘⇧G's Find
    // Previous, which passes it on to Changes and History while no find
    // is open). The menu names the first binding of an action, so the
    // sidebar's ⌘⇧B stands before its ⌘B.
    let mut keys = shortcuts::bindings(cx);
    keys.extend([
        KeyBinding::new("secondary-1", Tab1, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-2", Tab2, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-3", Tab3, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-4", Tab4, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-5", Tab5, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-6", Tab6, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-7", Tab7, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-8", Tab8, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-9", Tab9, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Escape, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Escape, Some(SEARCH_CONTEXT)),
        KeyBinding::new("escape", Escape, Some(FIND_CONTEXT)),
        KeyBinding::new("escape", Escape, Some(workbench::SETTINGS_CONTEXT)),
        // Find inside the conversation showing; ⌘G and ⌘⇧G step through
        // the hits from anywhere, Enter and ⇧Enter from the find field.
        KeyBinding::new("secondary-f", FindInPage, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-g", FindNext, Some(KEY_CONTEXT)),
        // The file's pane: what was changed in its editor goes to the file.
        KeyBinding::new("secondary-s", file_view::Save, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-g", FindPrev, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-enter", Send, Some(COMPOSER_CONTEXT)),
        // Markdown's marks around what is selected in the composer, as a
        // word processor's keys have them.
        // ⌘B and ⌘I are the editor's own (`file_view::live`).
        KeyBinding::new("secondary-u", workbench::ComposerUnderline, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("secondary-shift-x", workbench::ComposerStrike, Some(COMPOSER_CONTEXT)),
        // On the terminal card Tab is Claude Code's, not the toolkit's
        // move to the next field.
        KeyBinding::new("tab", TermTab, Some(TERMINAL_CONTEXT)),
        KeyBinding::new("shift-tab", TermBackTab, Some(TERMINAL_CONTEXT)),
        // Escape is the CLI's too (a panel it shows, a list, a stop):
        // the window's own binding is undone there, and the key reaches
        // the terminal's listener, which closes what floats over the page
        // first (`Workbench::floating_up`).
        KeyBinding::new("escape", NoAction, Some(TERMINAL_CONTEXT)),
        // The terminal panel's own: where it does not take one (the
        // agent's side has no tabs) the window's binding is next. ⌘W is
        // not here: the panel answers the global `CloseTab` below itself,
        // since a global binding outranks one bound to a context.
        KeyBinding::new("secondary-k", TermClear, Some(TERMINAL_CONTEXT)),
        KeyBinding::new("secondary-t", TermNewTab, Some(TERMINAL_CONTEXT)),
        KeyBinding::new("secondary-n", TermNewTab, Some(TERMINAL_CONTEXT)),
        KeyBinding::new("secondary-q", Quit, None),
        // ⌘, on macOS, Ctrl+, elsewhere; Win+, as well where there is a
        // Win key, though Windows itself may take it first (desktop peek).
        KeyBinding::new("secondary-,", OpenSettings, None),
        // Closes the session tab when one is showing, otherwise the window.
        // One global binding: a context-bound one loses to a global one
        // whenever the focus sits deeper than the workbench, in the composer.
        KeyBinding::new("secondary-w", CloseTab, None),
    ]);
    if !cfg!(target_os = "macos") {
        keys.push(KeyBinding::new("win-,", OpenSettings, None));
        // Off a Mac the window's keys are Ctrl's, and Ctrl with a letter in
        // a terminal is the shell's and the agent's (Ctrl+R, Ctrl+W,
        // Ctrl+L, Ctrl+E): there none of the window's applies, and the
        // panel's own take Ctrl+Shift, as Windows Terminal and GNOME's
        // terminal have them. Bound after the global ones, which these
        // have to outrank at the same depth.
        keys.extend(('a'..='z').map(|c| KeyBinding::new(&format!("ctrl-{c}"), NoAction, Some(TERMINAL_CONTEXT))));
        keys.extend([
            KeyBinding::new("ctrl-enter", NoAction, Some(TERMINAL_CONTEXT)),
            KeyBinding::new("ctrl-shift-k", TermClear, Some(TERMINAL_CONTEXT)),
            KeyBinding::new("ctrl-shift-t", TermNewTab, Some(TERMINAL_CONTEXT)),
            KeyBinding::new("ctrl-shift-w", CloseTab, Some(TERMINAL_CONTEXT)),
        ]);
    }
    if cfg!(target_os = "macos") {
        keys.extend([
            KeyBinding::new("secondary-h", Hide, None),
            KeyBinding::new("secondary-alt-h", HideOthers, None),
            KeyBinding::new("secondary-m", Minimize, None),
            KeyBinding::new("ctrl-secondary-f", ToggleFullScreen, None),
        ]);
    }
    // The file's panes', the rendered editor's (which the composer is) and
    // the code editor's.
    keys.extend(file_view::key_bindings());
    keys
}

/// The menus, in the window's language: made again when it changes
/// (`Workbench::set_language`).
pub(crate) fn app_menus() -> Vec<Menu> {
    let mac = cfg!(target_os = "macos");
    let mut app_items = vec![MenuItem::action(t("Settings…"), OpenSettings), MenuItem::separator()];
    if mac {
        app_items.extend([
            MenuItem::action(t("Hide Emaki"), Hide),
            MenuItem::action(t("Hide Others"), HideOthers),
            MenuItem::action(t("Show All"), ShowAll),
            MenuItem::separator(),
        ]);
    }
    app_items.push(MenuItem::action(t("Quit Emaki"), Quit));
    let mut menus = vec![
        Menu { name: "Emaki".into(), items: app_items, disabled: false },
        Menu {
            name: t("File").into(),
            disabled: false,
            items: vec![
                MenuItem::action(t("Open a Project"), OpenProject),
                MenuItem::action(t("New Session in This Project"), NewSessionHere),
                MenuItem::action(t("New Branch…"), NewBranch),
                MenuItem::action(t("Refresh"), Refresh),
                MenuItem::separator(),
                MenuItem::action(t("Save File"), file_view::Save),
                MenuItem::action(t("Export…"), file_view::Export),
                MenuItem::action(t("Print…"), file_view::Print),
                MenuItem::separator(),
                MenuItem::action(t("Reopen Closed Tab"), ReopenTab),
                MenuItem::action(t("Close Window"), CloseWindow),
            ],
        },
    ];
    if mac {
        menus.push(Menu {
            name: t("Edit").into(),
            disabled: false,
            items: vec![
                MenuItem::os_action(t("Undo"), gpui_component::input::Undo, OsAction::Undo),
                MenuItem::os_action(t("Redo"), gpui_component::input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(t("Cut"), gpui_component::input::Cut, OsAction::Cut),
                MenuItem::os_action(t("Copy"), gpui_component::input::Copy, OsAction::Copy),
                MenuItem::os_action(t("Paste"), gpui_component::input::Paste, OsAction::Paste),
                MenuItem::os_action(t("Select All"), gpui_component::input::SelectAll, OsAction::SelectAll),
            ],
        });
    }
    menus.push(Menu {
        name: t("View").into(),
        disabled: false,
        items: vec![
            MenuItem::action(t("Home"), GoHome),
            MenuItem::action(t("All Sessions"), GoSessions),
            MenuItem::action(t("Agents"), GoAgents),
            MenuItem::action(t("Search"), ToggleSearch),
            MenuItem::separator(),
            MenuItem::action(t("Find in Conversation"), FindInPage),
            MenuItem::action(t("Find Next"), FindNext),
            MenuItem::action(t("Find Previous"), FindPrev),
            MenuItem::separator(),
            MenuItem::action(t("Toggle Sidebar"), ToggleSidebar),
            MenuItem::action(t("Toggle Files"), ToggleFiles),
            MenuItem::action(t("Toggle Outline"), ToggleOutline),
            MenuItem::action(t("Toggle Rendered and Raw"), file_view::ToggleRaw),
            MenuItem::action(t("Toggle Shell Terminal"), ToggleShell),
            MenuItem::action(t("Toggle CLI Layout"), ToggleAgent),
        ],
    });
    menus.push(Menu {
        name: t("Window").into(),
        disabled: false,
        items: vec![MenuItem::action(t("Minimize"), Minimize), MenuItem::action(t("Zoom"), Zoom), MenuItem::action(t("Toggle Full Screen"), ToggleFullScreen)],
    });
    menus
}

fn with_active_window(cx: &mut App, f: impl FnOnce(&mut Window) + 'static) {
    let Some(w) = cx.active_window() else { return };
    cx.defer(move |cx| {
        w.update(cx, |_, window, _| f(window)).ok();
    });
}

/// The main window and its workbench, for an action that reached no view.
pub(crate) struct MainWorkbench(pub(crate) WeakEntity<Workbench>, pub(crate) AnyWindowHandle);

impl Global for MainWorkbench {}

/// Run `f` on the workbench of the active window, or with none there
/// close that window, which is what the action asked of a window bare.
/// The settings window is one with none: what reaches it bare closes it.
fn with_workbench(cx: &mut App, f: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static) {
    let Some(w) = cx.active_window() else { return };
    let workbench = cx.try_global::<MainWorkbench>().filter(|m| m.1 == w).and_then(|m| m.0.upgrade());
    cx.defer(move |cx| {
        w.update(cx, |_, window, cx| match workbench {
            Some(workbench) => workbench.update(cx, |w, cx| f(w, window, cx)),
            None => window.remove_window(),
        })
        .ok();
    });
}

/// Where the window was last time, if that spot is still on a screen.
/// The least the window is dragged to: the conversation at its least
/// with one pane beside it, the wider of the two there are, so a pane
/// asked for always has room, and the frame at both sides of them.
pub(crate) const MIN_W: Pixels = px(794.);
/// The least the window's height is dragged to: room for the outline's
/// entries, its summary and its buttons above the composer.
pub(crate) const MIN_H: Pixels = px(600.);

fn remembered_bounds(cx: &App) -> Option<Bounds<Pixels>> {
    let r = ui_state::UiState::load().window?;
    let b = Bounds { origin: point(px(r.x), px(r.y)), size: size(px(r.w).max(MIN_W), px(r.h).max(MIN_H)) };
    let center = point(b.origin.x + b.size.width / 2., b.origin.y + b.size.height / 2.);
    let display = cx.displays().into_iter().find(|d| d.bounds().contains(&center))?;
    Some(filled(b, display.visible_bounds()))
}

/// A window left a point or two short of an edge of the screen's usable
/// area reaches that edge. Whatever fills the screen with a window (a
/// tiling key, a window manager) can leave it that much short, and the
/// window behind it then shows as a line along that side: a white line
/// under a dark frame.
fn filled(b: Bounds<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let near = |a: Pixels, to: Pixels| a != to && (a - to).abs() <= px(2.);
    let (mut left, mut top, mut right, mut bottom) = (b.left(), b.top(), b.right(), b.bottom());
    if near(left, area.left()) {
        left = area.left();
    }
    if near(top, area.top()) {
        top = area.top();
    }
    if near(right, area.right()) {
        right = area.right();
    }
    if near(bottom, area.bottom()) {
        bottom = area.bottom();
    }
    Bounds::from_corners(point(left, top), point(right, bottom))
}

/// The appearance asked for: the host's beside another app, else the
/// settings'.
fn appearance() -> String {
    beside::look().unwrap_or_else(|| emaki_core::config::Config::load().app.appearance)
}

fn open_main_window(cx: &mut App) -> anyhow::Result<WindowHandle<Root>> {
    let beside = beside::on();
    let bounds = remembered_bounds(cx).filter(|_| !beside).unwrap_or_else(|| Bounds::centered(None, size(px(if beside { 480. } else { 1180. }), px(760.)), cx));
    let titlebar = if cfg!(target_os = "macos") {
        TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(point(px(sys::LIGHTS_ROW.0), px(sys::LIGHTS_ROW.1))) }
    } else {
        TitlebarOptions { title: Some("Emaki".into()), appears_transparent: false, traffic_light_position: None }
    };
    cx.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(titlebar),
            // Narrow enough for the sidebar to fold away (see NARROW_W) and
            // the conversation to run edge to edge, like the Claude app.
            window_min_size: Some(size(MIN_W, MIN_H)),
            // The Linux packages' desktop file is `Emaki.desktop`: the shell
            // finds the window's icon by this name, else a blank one.
            app_id: Some("Emaki".into()),
            // The top strip holds tabs, which are dragged along it, so the
            // app says which presses move the window (`drag_region`).
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            // The palette follows the system only when the settings say so;
            // a pinned appearance is re-asserted on every system change.
            window
                .observe_window_appearance(|window, cx| {
                    look::apply(&appearance(), Some(window), cx);
                })
                .detach();
            look::apply(&appearance(), Some(window), cx);
            a11y::install_window_focus_forwarder(window);
            let workbench = cx.new(|cx| Workbench::new(window, cx));
            window.focus(&workbench.read(cx).focus_handle(cx), cx);
            workbench.update(cx, |w, cx| {
                browser::install(cx);
                w.drafts_back(window, cx);
                w.fetch_chosen(cx);
            });
            // The window's own close button asks as Quit does when a file
            // has changes not saved.
            let asked = workbench.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                asked
                    .update(cx, |w, cx| {
                        let go = w.file_guard(crate::panels::FileThen::CloseWindow, cx);
                        if go {
                            file_view::drafts::settle(cx);
                            w.keep_composers(cx);
                            w.close_settings(cx);
                            w.save_ui_closing(window);
                        }
                        go
                    })
                    .unwrap_or(true)
            });
            cx.set_global(MainWorkbench(workbench.downgrade(), window.window_handle()));
            cx.new(|cx| Root::new(workbench, window, cx))
        },
    )
}

/// A click on the Dock icon, or a second launch: the main window opened
/// again when it was closed, and brought forward.
pub(crate) fn reopen(cx: &mut App) {
    // A panel beside another app has no Dock icon to click.
    if beside::on() {
        return;
    }
    let main = cx.try_global::<MainWorkbench>().map(|m| m.1);
    if !main.is_some_and(|h| cx.windows().contains(&h)) {
        if let Err(e) = open_main_window(cx) {
            eprintln!("emaki: could not open a window: {e}");
        }
    }
    cx.activate(true);
}

fn main() {
    // Velopack's installer and updater start the app with a hook to answer,
    // and it leaves at once. What NSIS's installer left goes once
    // Velopack's copy runs.
    #[cfg(windows)]
    {
        velopack::VelopackApp::build().run();
        emaki_core::update::drop_nsis_install();
    }
    // Who this is, for the studio's panes of files: what they fetch, the
    // words taught and the drafts are kept in Emaki's folder.
    file_core::install(file_core::Product { name: "Emaki", version: emaki_core::version(), root: emaki_core::paths::root });
    // Started by another app to be its panel, it is its own app all the
    // same, and one with no Dock icon.
    if std::env::args_os().any(|a| a == "--beside") {
        sys::beside::own();
    }
    // Started from the Dock there is no shell above us, and the PATH is
    // the system's: the person's own is asked of their shell, before any
    // thread or child is started, so that everything Claude Code runs
    // finds what their terminal finds.
    if std::env::var_os("SHLVL").is_none() {
        if let Some(path) = emaki_core::driver::login_shell_path() {
            std::env::set_var("PATH", path);
        }
    }
    // Beside another app when one started it (`beside.rs`). A host that is
    // gone by now leaves nothing to be.
    let host = match beside::join() {
        Ok(host) => host,
        Err(e) => {
            eprintln!("emaki: beside: {e}");
            std::process::exit(1);
        }
    };
    let app = if host.is_some() { beside::application() } else { gpui_platform::application() }.with_assets(assets::Assets);
    // A click on the Dock icon, or a second launch, after the window was
    // closed (⌘W on the last tab): open it again, or bring it forward.
    // The settings window alone is no main window.
    app.on_reopen(reopen);
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        // The toolkit's own hover labels (the editor's find) draw their
        // keys as every label here does.
        gpui_component::tooltip::set_label(|text, window, cx| workbench::tip(text, window, cx));
        if host.is_some() {
            sys::beside::no_dock();
        } else {
            sys::install_dock_icon();
            sys::hover_only_in_sight();
        }
        // The palette (cream and charcoal, one config per appearance) with
        // the accent from config painted in, then the appearance it asks for.
        let cfg = emaki_core::config::Config::load();
        // The words first: the menus and the window are named in them.
        i18n::set(&i18n::chosen(&cfg.app.language));
        shortcuts::set_chosen(&cfg.app.shortcuts);
        let mut app_cfg = cfg.app;
        // TsangerJinKai was one of the CJK faces, and is a custom one now:
        // a file that chose it keeps it where it is installed.
        if app_cfg.cjk_font == "tsanger" {
            match fonts::tsanger_in(&cx.text_system().all_font_names()) {
                Some(family) if app_cfg.cjk_custom.is_empty() || app_cfg.cjk_custom == family => {
                    app_cfg.cjk_font = fonts::CUSTOM.into();
                    app_cfg.cjk_custom = family;
                }
                _ => app_cfg.cjk_font = fonts::AUTO.into(),
            }
            let (font, custom) = (app_cfg.cjk_font.clone(), app_cfg.cjk_custom.clone());
            let _ = emaki_core::config::Config::edit(move |c| (c.app.cjk_font, c.app.cjk_custom) = (font, custom));
        }
        fonts::install(&app_cfg.chat_font, &app_cfg.cjk_font, fonts::Custom::of(&app_cfg, &cfg.terminal), cx);
        look::install(&app_cfg.accent, &cfg.terminal.font, cx);
        // The panes of files, with the fonts a file reads in.
        panels::take_old_drafts();
        panels::install(cx);
        panels::settle(&app_cfg, cx);
        shortcuts::install();
        look::apply(&appearance(), None, cx);

        cx.on_action(|_: &Quit, cx| cx.quit());
        // Close Window and ⌘W that no view heard: the focus is on nothing
        // the page draws, so the key came from the window's root, above
        // the workbench. They are handed to it all the same. Closing the
        // window here closed it with tabs open, whatever was not saved.
        cx.on_action(|_: &CloseWindow, cx| with_workbench(cx, |w, window, cx| w.close_window(window, cx)));
        cx.on_action(|_: &CloseTab, cx| with_workbench(cx, |w, window, cx| w.close_nearest(window, cx)));
        cx.on_action(|_: &Minimize, cx| with_active_window(cx, |w| w.minimize_window()));
        cx.on_action(|_: &Zoom, cx| with_active_window(cx, |w| w.zoom_window()));
        cx.on_action(|_: &ToggleFullScreen, cx| with_active_window(cx, |w| w.toggle_fullscreen()));
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());

        let keys = key_bindings(cx);
        cx.bind_keys(keys);
        cx.bind_keys(file_browser::key_bindings());
        cx.set_menus(app_menus());

        if let Err(e) = open_main_window(cx) {
            eprintln!("emaki: could not open a window: {e}");
            std::process::exit(1);
        }
        match host {
            Some(words) => beside::follow(words, cx),
            None => cx.activate(true),
        }
    });
}
