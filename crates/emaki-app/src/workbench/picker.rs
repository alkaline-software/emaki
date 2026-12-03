//! Open a Project's folder picker: a window of its own, as Settings is,
//! with the close button alone among the traffic lights. The same on
//! this computer and on a remote, and on every system: the system's own
//! dialog reaches no remote, and a list hanging off a button read as a
//! second, lesser way.
//!
//! At its left a rail, as Settings has: the computers, the projects
//! worked in last on the one chosen, and its places (home, desktop,
//! documents, downloads). At its right the folder: back and forward,
//! where it is as a path whose every step is pressed to go there, a
//! search of what it holds, then what it holds, folders to go into and
//! files shown quiet, each with the day it was last changed. At its foot
//! New Folder, and Cancel and Open. Open opens the folder chosen, or the
//! one showing with none chosen, as its plus opens a folder
//! (`new_session_in`).
//!
//! Its state is the workbench's, as the settings window's is
//! (`PickerView` draws `render_picker`): its listeners are the
//! workbench's, and what it reads (the computers, their links, the
//! projects) is at hand.

use super::*;
use emaki_core::browse::{Entry, Listing};

const PICKER_CONTEXT: &str = "FolderPicker";

const PICKER_W: Pixels = px(840.);
const PICKER_H: Pixels = px(560.);
const PICKER_MIN: Size<Pixels> = Size { width: px(640.), height: px(420.) };
const RAIL_W: Pixels = px(208.);
const TOP_H: Pixels = px(52.);
const ROW_H: f32 = 30.;
const DATE_W: f32 = 150.;
/// How long typed letters add up to one name to go to.
const TYPED_FOR: Duration = Duration::from_millis(900);

/// A folder being read, read, or not readable.
#[derive(Default)]
enum Read {
    #[default]
    Asking,
    Ready(Rc<Listing>),
    Failed(String),
}

/// Where the picker is: a computer (none for this one) and a folder of
/// it, as the computer names it (empty for its home, until read).
type Spot = (Option<String>, String);

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) window: Option<AnyWindowHandle>,
    place: Option<String>,
    path: String,
    back: Vec<Spot>,
    ahead: Vec<Spot>,
    read: Read,
    serial: u64,
    /// The folder chosen in the one showing, by name.
    chosen: Option<String>,
    /// Chosen once the folder is read again (one just made).
    choose_after: Option<String>,
    hidden: bool,
    /// Each computer's home and the folders in it, for its places.
    homes: HashMap<Option<String>, (String, Vec<String>)>,
    /// The folder each computer was left in, to open there again.
    last: HashMap<Option<String>, String>,
    search: Option<Entity<InputState>>,
    /// The folder the search was cleared for.
    searched_in: String,
    naming: Option<Entity<InputState>>,
    naming_failed: Option<String>,
    focus: Option<FocusHandle>,
    scroll: UniformListScrollHandle,
    typed: (String, Option<Instant>),
}

/// The picker's window draws the workbench's picker, as `SettingsView`
/// draws its settings.
pub(crate) struct PickerView {
    workbench: WeakEntity<Workbench>,
}

impl PickerView {
    fn new(workbench: WeakEntity<Workbench>, cx: &mut Context<Self>) -> Self {
        if let Some(w) = workbench.upgrade() {
            cx.observe(&w, |_, _, cx| cx.notify()).detach();
        }
        cx.on_release(|this: &mut Self, cx| {
            if let Some(w) = this.workbench.upgrade() {
                w.update(cx, |w, _| w.picker_detach());
            }
        })
        .detach();
        PickerView { workbench }
    }
}

impl Render for PickerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.workbench.upgrade() {
            Some(w) => w.update(cx, |w, cx| w.render_picker(window, cx)),
            None => div().into_any_element(),
        }
    }
}

/// The picker's window, centered on the screen.
fn open_picker_window(workbench: WeakEntity<Workbench>, cx: &mut App) {
    let bounds = Bounds::centered(None, size(PICKER_W, PICKER_H), cx);
    let title: SharedString = t(OPEN_TITLE).into();
    let titlebar = if cfg!(target_os = "macos") {
        TitlebarOptions { title: Some(title), appears_transparent: true, traffic_light_position: Some(point(px(17.), px(19.))) }
    } else {
        TitlebarOptions { title: Some(title), appears_transparent: false, traffic_light_position: None }
    };
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(titlebar),
            window_min_size: Some(PICKER_MIN),
            is_minimizable: false,
            app_id: Some("Emaki".into()),
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            crate::a11y::install_window_focus_forwarder(window);
            if let Some(w) = workbench.upgrade() {
                w.update(cx, |w, cx| w.picker_attach(window, cx));
            }
            let view = cx.new(|cx| PickerView::new(workbench.clone(), cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        },
    );
    match opened {
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, _| {
                crate::sys::close_only(window);
                if std::env::var_os("EMAKI_GO").is_some() {
                    crate::sys::keep_on_top(window);
                }
                window.activate_window();
            });
        }
        Err(e) => eprintln!("emaki: could not open the folder picker: {e}"),
    }
}

/// A folder in another, as the computer writes it.
fn join(path: &str, name: &str) -> String {
    if path.ends_with('/') || path.ends_with('\\') {
        format!("{path}{name}")
    } else if cfg!(windows) && !path.starts_with('/') {
        format!("{path}\\{name}")
    } else {
        format!("{path}/{name}")
    }
}

impl Workbench {
    /// Open a Project: the picker comes forward on the computer the
    /// sidebar shows, in the folder that computer was left in, or opens.
    pub(crate) fn picker_open(&mut self, cx: &mut Context<Self>) {
        let place = self.side_place_now(&self.side_places());
        if self.picker.window.is_none() || self.picker.place != place {
            let start = self.picker.last.get(&place).cloned().unwrap_or_default();
            self.picker.back.clear();
            self.picker.ahead.clear();
            self.picker_go(place, start, false, cx);
        }
        let this = cx.entity().downgrade();
        let open = self.picker.window;
        cx.defer(move |cx| {
            cx.activate(true);
            if let Some(h) = open {
                if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
                    return;
                }
            }
            open_picker_window(this, cx);
        });
    }

    /// What belongs to the picker's window is made with it.
    fn picker_attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.window = Some(window.window_handle());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.picker.focus = Some(focus);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search")));
        cx.subscribe_in(&search, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.picker.chosen = None;
                cx.notify();
            }
            // ↩ in the search goes into the one folder it leaves, or the
            // first of several.
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.picker_rows(cx).into_iter().find(|e| e.dir) {
                    this.picker_into(&first.name, cx);
                    if let Some(f) = this.picker.focus.clone() {
                        window.focus(&f, cx);
                    }
                }
            }
            _ => {}
        })
        .detach();
        self.picker.search = Some(search);
    }

    fn picker_detach(&mut self) {
        self.picker.window = None;
        self.picker.search = None;
        self.picker.naming = None;
        self.picker.focus = None;
    }

    /// Go to a folder of a computer (its home for an empty path), read
    /// off the main thread. `record` keeps where it was for Back.
    fn picker_go(&mut self, place: Option<String>, path: String, record: bool, cx: &mut Context<Self>) {
        let p = &mut self.picker;
        if record && matches!(p.read, Read::Ready(_)) {
            p.back.push((p.place.clone(), p.path.clone()));
            p.ahead.clear();
        }
        p.place = place.clone();
        p.path = path.clone();
        p.chosen = None;
        p.naming = None;
        p.naming_failed = None;
        p.read = Read::Asking;
        p.serial += 1;
        let serial = p.serial;
        let task = cx.background_spawn({
            let place = place.clone();
            async move { emaki_core::browse::list(place.as_deref(), &path) }
        });
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                let p = &mut this.picker;
                if p.serial != serial {
                    return;
                }
                match got {
                    Ok(listing) => {
                        // The home's folders name the computer's places;
                        // read elsewhere first, the home alone is known.
                        if listing.path == listing.home {
                            p.homes.insert(place.clone(), (listing.home.clone(), listing.entries.iter().filter(|e| e.dir).map(|e| e.name.clone()).collect()));
                        } else if p.homes.get(&place).is_none_or(|(h, _)| *h != listing.home) {
                            p.homes.insert(place.clone(), (listing.home.clone(), Vec::new()));
                        }
                        p.path = listing.path.clone();
                        p.last.insert(place.clone(), listing.path.clone());
                        p.chosen = p.choose_after.take().filter(|n| listing.entries.iter().any(|e| e.dir && e.name == *n));
                        p.read = Read::Ready(Rc::new(listing));
                        p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        if let Some(name) = p.chosen.clone() {
                            this.picker_reveal(&name, cx);
                        }
                    }
                    Err(e) => this.picker.read = Read::Failed(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What the folder showing holds, as the list shows it: hidden ones
    /// left out unless asked for (⌘⇧.), and narrowed by the search.
    fn picker_rows(&self, cx: &App) -> Vec<Entry> {
        let Read::Ready(listing) = &self.picker.read else { return Vec::new() };
        let q = self.picker.search.as_ref().map(|s| s.read(cx).value().trim().to_lowercase()).unwrap_or_default();
        listing.entries.iter().filter(|e| self.picker.hidden || !e.name.starts_with('.')).filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).cloned().collect()
    }

    fn picker_into(&mut self, name: &str, cx: &mut Context<Self>) {
        let to = join(&self.picker.path, name);
        self.picker_go(self.picker.place.clone(), to, true, cx);
    }

    fn picker_up(&mut self, cx: &mut Context<Self>) {
        if let Some(up) = emaki_core::browse::parent(&self.picker.path) {
            let from = std::path::Path::new(&self.picker.path).file_name().map(|n| n.to_string_lossy().to_string());
            self.picker.choose_after = from;
            self.picker_go(self.picker.place.clone(), up, true, cx);
        }
    }

    fn picker_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let p = &mut self.picker;
        let Some(to) = (if forward { p.ahead.pop() } else { p.back.pop() }) else { return };
        let here = (p.place.clone(), p.path.clone());
        if forward { p.back.push(here) } else { p.ahead.push(here) }
        self.picker_go(to.0, to.1, false, cx);
    }

    /// Scroll the list to a folder of it.
    fn picker_reveal(&mut self, name: &str, cx: &App) {
        if let Some(ix) = self.picker_rows(cx).iter().position(|e| e.name == name) {
            self.picker.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }

    /// The folder Open opens: the one chosen, else the one showing.
    fn picker_target(&self) -> Option<String> {
        let Read::Ready(_) = &self.picker.read else { return None };
        Some(match &self.picker.chosen {
            Some(name) => join(&self.picker.path, name),
            None => self.picker.path.clone(),
        })
    }

    /// Open the folder: the picker goes, and the folder is opened as its
    /// plus opens it, at the main window's next draw (`pending_new_in`).
    fn picker_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.picker_target() else { return };
        let folder = match &self.picker.place {
            Some(id) => emaki_core::remote::folder(id, &path),
            None => path,
        };
        self.pending_new_in = Some(folder);
        window.remove_window();
        cx.notify();
    }

    /// New Folder: a row at the head of the list to name it in.
    fn picker_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.picker.read, Read::Ready(_)) {
            return;
        }
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(t("Untitled Folder"), window, cx);
            s
        });
        cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let name = input.read(cx).value().trim().to_string();
                this.picker_make(name, window, cx);
            }
        })
        .detach();
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.picker.naming = Some(input);
        self.picker.naming_failed = None;
        self.picker.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// The folder named is made where the picker is, and chosen there.
    fn picker_make(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if name.is_empty() {
            return;
        }
        let (place, path, serial) = (self.picker.place.clone(), self.picker.path.clone(), self.picker.serial);
        let task = cx.background_spawn({
            let place = place.clone();
            let (path, name) = (path.clone(), name.clone());
            async move { emaki_core::browse::make_folder(place.as_deref(), &path, &name) }
        });
        if let Some(f) = self.picker.focus.clone() {
            window.focus(&f, cx);
        }
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.picker.serial != serial {
                    return;
                }
                match got {
                    Ok(_) => {
                        this.picker.choose_after = Some(name);
                        this.picker_go(place, path, false, cx);
                    }
                    Err(e) => {
                        this.picker.naming_failed = Some(e);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// The keys of the list, as a file browser has them: ↑ and ↓ choose
    /// among the folders, ⌘↓ goes into the one chosen and ⌘↑ up a
    /// folder, ⌘[ and ⌘] back and forward, ↩ opens, ⌘⇧N makes a
    /// folder, ⌘⇧. shows what is hidden, and letters typed go to the
    /// folder their name starts with. A field with the keyboard keeps its
    /// keys.
    fn picker_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let typing = [self.picker.search.as_ref(), self.picker.naming.as_ref()].into_iter().flatten().any(|i| i.read(cx).focus_handle(cx).is_focused(window));
        let k = &e.keystroke;
        let (cmd, shift) = (k.modifiers.secondary(), k.modifiers.shift);
        if typing {
            if k.key == "escape" {
                if self.picker.naming.take().is_some() {
                    self.picker.naming_failed = None;
                } else if let Some(s) = self.picker.search.clone() {
                    s.update(cx, |s, cx| s.set_value("", window, cx));
                }
                if let Some(f) = self.picker.focus.clone() {
                    window.focus(&f, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let folders: Vec<String> = self.picker_rows(cx).into_iter().filter(|e| e.dir).map(|e| e.name).collect();
        let at = self.picker.chosen.as_ref().and_then(|c| folders.iter().position(|n| n == c));
        let mut done = true;
        match k.key.as_str() {
            "down" if cmd => {
                if let Some(name) = self.picker.chosen.clone() {
                    self.picker_into(&name, cx);
                }
            }
            "up" if cmd => self.picker_up(cx),
            "down" | "up" if !folders.is_empty() => {
                let next = match (at, k.key == "down") {
                    (None, true) => 0,
                    (None, false) => folders.len() - 1,
                    (Some(i), true) => (i + 1).min(folders.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.picker.chosen = Some(folders[next].clone());
                let name = folders[next].clone();
                self.picker_reveal(&name, cx);
            }
            "[" if cmd => self.picker_step(false, cx),
            "]" if cmd => self.picker_step(true, cx),
            "enter" => self.picker_choose(window, cx),
            "escape" if self.picker.chosen.is_some() => self.picker.chosen = None,
            "escape" => window.remove_window(),
            "n" if cmd && shift => self.picker_new_folder(window, cx),
            "." if cmd && shift => self.picker.hidden = !self.picker.hidden,
            _ => match k.key_char.as_deref().filter(|c| !cmd && !k.modifiers.control && !c.trim().is_empty()) {
                Some(c) => {
                    let fresh = self.picker.typed.1.is_none_or(|at| at.elapsed() > TYPED_FOR);
                    if fresh {
                        self.picker.typed.0.clear();
                    }
                    self.picker.typed.0.push_str(&c.to_lowercase());
                    self.picker.typed.1 = Some(Instant::now());
                    let typed = self.picker.typed.0.clone();
                    if let Some(name) = folders.iter().find(|n| n.to_lowercase().starts_with(&typed)).cloned() {
                        self.picker.chosen = Some(name.clone());
                        self.picker_reveal(&name, cx);
                    }
                }
                None => done = false,
            },
        }
        if done {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn render_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        // A new folder starts with no search.
        if self.picker.searched_in != self.picker.path {
            self.picker.searched_in = self.picker.path.clone();
            if let Some(s) = self.picker.search.clone().filter(|s| !s.read(cx).value().is_empty()) {
                s.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        let mut root = div()
            .id("picker-window")
            .key_context(PICKER_CONTEXT)
            .size_full()
            .relative()
            .bg(theme.popover)
            .text_color(theme.foreground)
            .text_size(px(13.))
            .on_action(cx.listener(|_, _: &CloseTab, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.picker_key(e, window, cx)));
        if let Some(f) = &self.picker.focus {
            root = root.track_focus(f);
        }
        root.child(
            h_flex()
                .size_full()
                .items_stretch()
                .child(self.picker_rail(cx))
                .child(v_flex().flex_1().min_w_0().min_h_0().child(self.picker_top(cx)).child(self.picker_list(cx)).child(self.picker_foot(cx))),
        )
        .into_any_element()
    }

    /// The rail: the computers, the projects worked in last on the one
    /// chosen, and its places.
    fn picker_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let here = p.path.clone();
        let group = |name: &'static str| div().px(px(10.)).pt(px(14.)).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t(name));
        let row = |id: SharedString, icon: AnyElement, name: String, on: bool| {
            h_flex()
                .id(id)
                .h(px(28.))
                .px(px(10.))
                .gap(px(9.))
                .items_center()
                .cursor_pointer()
                .relative()
                .group("picker-nav")
                .child(crate::look::row_plate(8., (false, false)).map(|d| if on { d.bg(theme.sidebar_accent) } else { d.group_hover("picker-nav", |s| s.bg(theme.sidebar_accent.opacity(0.6))) }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().flex().flex_shrink_0().text_color(if on { theme.foreground } else { theme.muted_foreground }).child(icon))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).when(on, |d| d.font_weight(FontWeight::MEDIUM)).text_color(if on { theme.foreground } else { theme.sidebar_foreground }).child(name))
        };
        let line_icon = |path: &'static str| Icon::default().path(path).with_size(px(15.)).into_any_element();
        let mut rail = v_flex().size_full().px(px(10.)).pb(px(12.)).child(group(phrase("Computers")));
        for (place, name) in self.side_places().into_iter().filter(|(p, _)| p.as_deref() != Some(ADD_PLACE)) {
            let (icon, _, tint) = self.place_look(place.as_deref(), &theme);
            let on = place == p.place;
            let to = place.clone();
            let mark = div().flex().when_some(tint, |d, c| d.text_color(c)).child(Icon::default().path(icon).with_size(px(15.))).into_any_element();
            let key = format!("picker-place-{}", place.as_deref().unwrap_or("local"));
            rail = rail.child(row(key.into(), mark, name, on).on_click(cx.listener(move |this, _, _, cx| {
                if this.picker.place != to {
                    let start = this.picker.last.get(&to).cloned().unwrap_or_default();
                    this.picker_go(to.clone(), start, true, cx);
                }
            })));
        }
        let recent = self.home_projects_on(p.place.as_deref());
        if !recent.is_empty() {
            rail = rail.child(group(phrase("Recent")));
            for (ix, cwd) in recent.into_iter().enumerate() {
                let path = emaki_core::remote::split(&cwd).map(|(_, p)| p.to_string()).unwrap_or_else(|| cwd.clone());
                let on = path == here;
                let (place, to) = (p.place.clone(), path.clone());
                rail = rail.child(row(format!("picker-recent-{ix}").into(), line_icon("icons/folder.svg"), folder_name(&path), on).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), to.clone(), true, cx))));
            }
        }
        if let Some((home, names)) = p.homes.get(&p.place) {
            rail = rail.child(group(phrase("Places")));
            let mut places = vec![(home.clone(), "icons/house.svg", folder_name(home))];
            for (name, icon) in [("Desktop", "icons/device-desktop.svg"), ("Documents", "icons/file-text.svg"), ("Downloads", "icons/download.svg")] {
                if names.iter().any(|n| n == name) {
                    places.push((join(home, name), icon, name.to_string()));
                }
            }
            for (ix, (path, icon, name)) in places.into_iter().enumerate() {
                let on = path == here;
                let place = p.place.clone();
                rail = rail.child(row(format!("picker-spot-{ix}").into(), line_icon(icon), name, on).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), path.clone(), true, cx))));
            }
        }
        Self::drag_region(
            div().w(RAIL_W).h_full().flex_shrink_0().pt(TOP_H - px(14.)).bg(if theme.mode.is_dark() { theme.sidebar } else { theme.muted.opacity(0.5) }).border_r_1().border_color(theme.border),
            cx,
        )
        .child(div().id("picker-rail").size_full().overflow_y_scroll().child(rail))
        .into_any_element()
    }

    /// The top: back and forward, the path, each step pressed to go
    /// there, and the search.
    fn picker_top(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let arrow = |id: &'static str, icon: &'static str, on: bool, tip: &'static str| {
            div()
                .id(id)
                .size(px(26.))
                .flex_shrink_0()
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!on, |d| d.opacity(0.4))
                .when(on, |d| d.cursor_pointer().hover(|s| s.bg(theme.muted).text_color(theme.foreground)).managed_tooltip(move |window, cx| crate::workbench::tip(t(tip), window, cx)))
                .child(Icon::default().path(icon).with_size(px(16.)))
        };
        // The path from the computer's top to where the picker is, the
        // home written as the home's name; the last step in the ink, the
        // others quiet and pressed to go there. Past the room, the first
        // steps go and an ellipsis stands for them.
        let home = p.homes.get(&p.place).map(|(h, _)| h.clone()).unwrap_or_default();
        let mut steps: Vec<(String, String)> = Vec::new();
        let mut at = Some(p.path.clone()).filter(|s| !s.is_empty());
        while let Some(path) = at {
            let name = if path == "/" { "/".to_string() } else { folder_name(&path) };
            let stop = path == home;
            at = if stop { None } else { emaki_core::browse::parent(&path) };
            steps.push((path, name));
        }
        steps.reverse();
        let cut = steps.len().saturating_sub(4);
        let mut crumbs = h_flex().flex_1().min_w_0().gap(px(2.)).items_center().overflow_hidden();
        if cut > 0 {
            crumbs = crumbs.child(div().px(px(4.)).text_color(theme.muted_foreground).child("…")).child(Icon::default().path("icons/chevron-right.svg").with_size(px(12.)).text_color(theme.muted_foreground.opacity(0.6)));
        }
        let n = steps.len();
        for (ix, (path, name)) in steps.into_iter().enumerate().skip(cut) {
            let last = ix + 1 == n;
            let place = p.place.clone();
            crumbs = crumbs.child(
                div()
                    .id(("picker-crumb", ix))
                    .min_w_0()
                    .flex_shrink_1()
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .truncate()
                    .text_size(px(13.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .map(|d| if last { d.font_weight(FontWeight::SEMIBOLD).text_color(theme.foreground) } else { d.text_color(theme.muted_foreground).cursor_pointer().hover(|s| s.bg(theme.muted).text_color(theme.foreground)) })
                    .when(!last, |d| d.on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), path.clone(), true, cx))))
                    .child(name),
            );
            if !last {
                crumbs = crumbs.child(Icon::default().path("icons/chevron-right.svg").with_size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground.opacity(0.6)));
            }
        }
        let search = p.search.as_ref().map(|s| {
            h_flex()
                .id("picker-search")
                .track_focus(&s.read(cx).focus_handle(cx))
                .w(px(200.))
                .flex_shrink_0()
                .h(px(28.))
                .px(px(9.))
                .gap(px(6.))
                .items_center()
                .rounded(px(8.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.foreground.opacity(if theme.mode.is_dark() { 0.16 } else { 0.14 }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Icon::default().path("icons/search.svg").with_size(px(13.)).text_color(theme.muted_foreground))
                .child(div().flex_1().min_w_0().child(Input::new(s).appearance(false).bordered(false).px_0()))
        });
        Self::drag_region(h_flex().h(TOP_H).flex_shrink_0().px(px(14.)).gap(px(6.)).items_center().border_b_1().border_color(theme.border), cx)
            .child(arrow("picker-back", "icons/chevron-left.svg", !p.back.is_empty(), phrase("Back")).on_click(cx.listener(|this, _, _, cx| this.picker_step(false, cx))))
            .child(arrow("picker-ahead", "icons/chevron-right.svg", !p.ahead.is_empty(), phrase("Forward")).on_click(cx.listener(|this, _, _, cx| this.picker_step(true, cx))))
            .child(div().w(px(4.)))
            .child(crumbs)
            .children(search)
            .into_any_element()
    }

    /// What the folder holds: a head naming the columns, then a row a
    /// folder or a file. A folder is chosen at a press and gone into at
    /// two; a file is shown quiet and takes no press.
    fn picker_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let head = h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .px(px(22.))
            .items_center()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(div().flex_1().pl(px(26.)).child(t("Name")))
            .child(div().w(px(DATE_W)).child(t("Date Modified")));
        let body: AnyElement = match &self.picker.read {
            Read::Asking => {
                let words: SharedString = match &self.picker.place {
                    Some(id) => tf("Asking {remote}…", &[("remote", &emaki_core::remote::find(id).map(|d| d.name).unwrap_or_else(|| id.clone()))]).into(),
                    None => SharedString::default(),
                };
                div().flex_1().flex().items_center().justify_center().text_color(theme.muted_foreground).child(words).into_any_element()
            }
            Read::Failed(e) => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .px(px(40.))
                .child(Icon::default().path("icons/folder-off.svg").with_size(px(26.)).text_color(theme.muted_foreground.opacity(0.7)))
                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(t("The folders could not be read")))
                .child(div().text_size(px(12.)).text_color(theme.muted_foreground).text_center().child(e.clone()))
                .into_any_element(),
            Read::Ready(_) => {
                let rows = Rc::new(self.picker_rows(cx));
                let chosen = self.picker.chosen.clone();
                let entity = cx.entity().downgrade();
                let focus = self.picker.focus.clone();
                let (sel_bg, sel_ink) = (theme.primary, theme.primary_foreground);
                let (ink, quiet, hover) = (theme.foreground, theme.muted_foreground, theme.foreground.opacity(if dark { 0.06 } else { 0.045 }));
                let list = uniform_list("picker-rows", rows.len(), move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
                    range
                        .map(|ix| {
                            let e = rows[ix].clone();
                            let on = e.dir && chosen.as_deref() == Some(e.name.as_str());
                            let day = e.modified.map(|m| crate::format::day(m as f64)).unwrap_or_default();
                            let (name, entity, focus) = (e.name.clone(), entity.clone(), focus.clone());
                            h_flex()
                                .id(("picker-row", ix))
                                .h(px(ROW_H))
                                .mx(px(10.))
                                .px(px(12.))
                                .gap(px(10.))
                                .items_center()
                                .rounded(px(7.))
                                .when(on, |d| d.bg(sel_bg))
                                .when(!e.dir, |d| d.opacity(0.45))
                                .when(e.dir && !on, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                                .when(e.dir, |d| {
                                    d.on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                                        // The list takes the keyboard back
                                        // from the search.
                                        if let Some(f) = &focus {
                                            window.focus(f, cx);
                                        }
                                        let name = name.clone();
                                        let _ = entity.update(cx, |this, cx| {
                                            if ev.click_count >= 2 {
                                                this.picker_into(&name, cx);
                                            } else {
                                                this.picker.chosen = Some(name);
                                                cx.notify();
                                            }
                                        });
                                    })
                                })
                                .child(img(crate::file_icons::path(&e.name, e.dir, false, dark)).size(px(16.)).flex_shrink_0())
                                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if on { sel_ink } else { ink }).child(e.name.clone()))
                                .child(div().w(px(DATE_W)).flex_shrink_0().truncate().text_size(px(12.)).text_color(if on { sel_ink.opacity(0.85) } else { quiet }).child(day))
                        })
                        .collect()
                })
                .track_scroll(&self.picker.scroll)
                .flex_1()
                .py(px(6.));
                // A new listing comes in over a moment.
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .children(self.picker.naming.as_ref().map(|input| {
                        v_flex()
                            .flex_shrink_0()
                            .pt(px(6.))
                            .child(
                                h_flex()
                                    .h(px(ROW_H))
                                    .mx(px(10.))
                                    .px(px(12.))
                                    .gap(px(10.))
                                    .items_center()
                                    .rounded(px(7.))
                                    .bg(theme.primary.opacity(0.12))
                                    .child(img(crate::file_icons::path("folder", true, false, dark)).size(px(16.)).flex_shrink_0())
                                    .child(div().flex_1().min_w_0().track_focus(&input.read(cx).focus_handle(cx)).child(Input::new(input).appearance(false).bordered(false).px_0()))
                                    .child(div().w(px(DATE_W)).flex_shrink_0()),
                            )
                            .children(self.picker.naming_failed.clone().map(|e| div().mx(px(22.)).pt(px(4.)).text_size(px(12.)).text_color(theme.danger).child(e)))
                    }))
                    .child(list)
                    .with_animation(ElementId::NamedInteger("picker-in".into(), self.picker.serial), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t))
                    .into_any_element()
            }
        };
        v_flex().flex_1().min_h_0().child(head).child(body).into_any_element()
    }

    /// The foot: New Folder at the left, Cancel and Open at the right.
    fn picker_foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let ready = matches!(self.picker.read, Read::Ready(_));
        h_flex()
            .h(px(58.))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .child(choice_pill("picker-new", "icons/folder-plus.svg", t("New Folder"), Press::Quiet, !ready, &theme).when(ready, |d| d.on_click(cx.listener(|this, _, window, cx| this.picker_new_folder(window, cx)))))
            .child(div().flex_1())
            .child(choice_pill("picker-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|_, _, window, _| window.remove_window())))
            .child(choice_pill("picker-open", "icons/folder-open.svg", t("Open"), Press::Primary, !ready, &theme).when(ready, |d| d.on_click(cx.listener(|this, _, window, cx| this.picker_choose(window, cx)))))
            .into_any_element()
    }
}
