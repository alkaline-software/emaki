//! The file panel: Emaki's own, wherever the window asks for a folder or
//! files (Open a Project, Attach, the person's picture), the same on
//! every system and on every computer, remote ones included. The
//! system's dialog shows only this computer's disk, and a copy of a
//! remote's folders shown in it read as this computer's.
//!
//! It is laid out as a Mac's open panel is: a window of its own with the
//! close button alone among the traffic lights; at its left a sidebar,
//! the computers first (where the system's has its locations), then the
//! projects worked in last on the computer showing and its places; at
//! its top back and forward, the folder as a button that lists the
//! folders it is in, and the search; then the folder's list, its columns
//! named over it (Name, Size, Date Modified), a folder opened in place
//! by its arrow, the rows on alternate grounds; at its foot New Folder
//! (for a folder), Cancel and the panel's own action. The list is in the
//! files panel's order: folders first, then the files, by name.
//!
//! A folder shows four ways, as the Finder offers: as icons, as the
//! list, in columns and as icons (`View`, the two besides the list in
//! `views.rs`).
//!
//! Where this computer's files are asked for, the person may have the
//! system's dialog in its place (Settings, Files): a remote's are only
//! in this panel.
//!
//! Its state is the workbench's, as the settings window's is
//! (`PickerView` draws `render_picker`): its listeners are the
//! workbench's, and what it reads (the computers, their links, the
//! projects) is at hand.

mod views;

use super::*;
use emaki_core::browse::{Entry, Listing};
pub(crate) use views::View;

const PANEL_CONTEXT: &str = "FilePanel";

const PANEL_W: Pixels = px(820.);
const PANEL_H: Pixels = px(520.);
const PANEL_MIN: Size<Pixels> = Size { width: px(640.), height: px(400.) };
const SIDE_W: Pixels = px(190.);
const BAR_H: f32 = 52.;
const HEAD_H: f32 = 26.;
const ROW_H: f32 = 24.;
const FOOT_H: f32 = 56.;
/// The list's columns, one set for its head and every row: the room
/// at the list's sides; inside a row, before its first column and after
/// its last; a level's indent; the arrow's column; the icon and the room
/// after it; the fixed columns at the right, each after a gap.
const LIST_X: f32 = 8.;
const CELL_X: f32 = 8.;
const STEP: f32 = 16.;
const TWIST_W: f32 = 18.;
const ICON_W: f32 = 16.;
const ICON_GAP: f32 = 6.;
const SIZE_W: f32 = 72.;
const DATE_W: f32 = 136.;
const COL_GAP: f32 = 16.;
/// Name's column: as wide as the longest name showing needs, from its
/// default to its most; dragged, as wide as it was left, and never under
/// its least. The others' least and most when dragged.
const NAME_W: f32 = 280.;
const NAME_MAX: f32 = 560.;
const NAME_MIN: f32 = 140.;
const NAME_MOST: f32 = 900.;
const SIZE_MIN: f32 = 52.;
const DATE_MIN: f32 = 84.;
const COL_MOST: f32 = 420.;
/// The computer switcher at the sidebar's head, and a place's row.
const SWITCH_H: f32 = 34.;
const PLACE_H: f32 = 26.;
/// A group's head in the panel's sidebar: Pinned's, set by its pin button
/// under the padding, and Recent's, made as tall.
const RECENT_HEAD_H: f32 = 33.;
/// The list of folders the folder showing is in, under its button.
const CRUMBS_W: f32 = 260.;
/// From a list's edge to a row's icon (its line, its padding, a row's
/// padding), and from the computer switcher's and the folder button's
/// edge to theirs, the same: a list opens flush with its button's left
/// edge, its rows' icons and names in the button's columns.
const MENU_IN: f32 = 1. + 5. + 8.;
/// The sidebar's rows and headings stand in the switcher's column.
const SWITCH_IN: f32 = MENU_IN;
const FOLDER_IN: f32 = MENU_IN;
/// A home's own folders, named in the person's language as the system's
/// file manager names them.
const OWN_FOLDERS: [&str; 9] = [phrase("Desktop"), phrase("Documents"), phrase("Downloads"), phrase("Movies"), phrase("Music"), phrase("Pictures"), phrase("Public"), phrase("Applications"), phrase("Library")];
/// How long typed letters add up to one name to go to.
const TYPED_FOR: Duration = Duration::from_millis(900);

/// The panel's settings key for the system's dialog in its place.
pub(crate) const SYSTEM_BROWSER: &str = "system";

/// What the panel is asked for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub(crate) enum Purpose {
    /// A folder to begin a session in, on any computer.
    #[default]
    Project,
    /// Files of this computer to attach to the message.
    Attach,
    /// A picture of this computer for the person's own.
    Picture,
}

impl Purpose {
    /// A remote's folders can be what is asked for.
    fn remote_ok(self) -> bool {
        self == Purpose::Project
    }

    /// The window's title.
    fn title(self) -> &'static str {
        match self {
            Purpose::Project => OPEN_TITLE,
            Purpose::Attach => phrase("Attach"),
            Purpose::Picture => phrase("Choose"),
        }
    }

    /// The button that does what the panel is for.
    fn action(self) -> (&'static str, &'static str) {
        match self {
            Purpose::Project => ("icons/folder-open.svg", phrase("Open")),
            Purpose::Attach => ("icons/plus.svg", phrase("Attach")),
            Purpose::Picture => ("icons/image.svg", phrase("Choose")),
        }
    }

    /// Whether a file of this name can be chosen; a folder always can,
    /// and is gone into where a file is asked for.
    fn takes_file(self, name: &str) -> bool {
        match self {
            Purpose::Project => false,
            Purpose::Attach => true,
            Purpose::Picture => crate::pictures::is_picture(name),
        }
    }
}

/// A folder being read, read, or not readable.
#[derive(Default)]
enum Read {
    #[default]
    Asking,
    Ready(Rc<Listing>),
    Failed(String),
}

/// Where the panel is: a computer (none for this one) and a folder of
/// it, as the computer names it (empty for its home, until read).
type Spot = (Option<String>, String);

/// A row of the list: the thing, where it is and how deep.
#[derive(Clone)]
struct Row {
    path: String,
    entry: Entry,
    depth: usize,
}

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) window: Option<AnyWindowHandle>,
    purpose: Purpose,
    place: Option<String>,
    path: String,
    back: Vec<Spot>,
    ahead: Vec<Spot>,
    read: Read,
    serial: u64,
    /// The folders opened in place by their arrows, and what they hold.
    open: HashSet<String>,
    kids: HashMap<String, Read>,
    /// A folder opening or shutting in place: which way, since when,
    /// and the change's number.
    folds: HashMap<String, (bool, Instant, u64)>,
    fold_serial: u64,
    /// What is chosen, by path, and the row a ⇧ press reaches from.
    chosen: Vec<String>,
    anchor: Option<String>,
    /// Chosen once the folder is read again (one just made, or the one
    /// come up from).
    choose_after: Option<String>,
    /// Each computer's home and the folders in it, for its places.
    homes: HashMap<Option<String>, (String, Vec<String>)>,
    /// The folder each purpose left each computer in, to open there again.
    last: HashMap<(Purpose, Option<String>), String>,
    search: Option<Entity<InputState>>,
    /// The folder the search was cleared for.
    searched_in: String,
    naming: Option<Entity<InputState>>,
    naming_failed: Option<String>,
    focus: Option<FocusHandle>,
    scroll: ScrollHandle,
    typed: (String, Option<Instant>),
    /// The list of the folders the one showing is in.
    crumbs: bool,
    /// What is hidden is left out (⌘⇧.).
    hide: bool,
    /// The computer switcher's list is open.
    computers: bool,
    /// The columns as dragged; the one held (which, where the press was,
    /// its width then); Name's width fitting the names showing, and what
    /// it was counted for; Name's width at this draw.
    cols: Cols,
    col_drag: Option<(usize, f32, f32)>,
    name_fit: Option<((u64, u64, bool, String, usize), f32)>,
    name_now: f32,
    /// A row took this press, so the list's own lets the chosen be.
    row_pressed: bool,
    /// iCloud Drive, where this computer has it, looked for as the panel
    /// opens.
    cloud: Option<String>,
    /// Places as the person made them, a computer's under its id ("" for
    /// this one); those coming, going (computer, path, where it stood)
    /// and moving to another place in the list (by how many rows).
    places: std::collections::BTreeMap<String, Vec<String>>,
    places_coming: HashMap<String, (Instant, u64)>,
    places_gone: Vec<(String, String, usize, Instant)>,
    places_slide: HashMap<String, (f32, Instant, u64)>,
    places_serial: u64,
    /// The menu a right press opens: where, and the rows it is for.
    menu: Option<(Point<Pixels>, Vec<String>)>,
    /// A row's name being written, in a field where it stands.
    renaming: Option<(String, Entity<InputState>)>,
    /// What was just done, or why it was not, at the foot for a moment.
    note: Option<(SharedString, bool, Instant)>,
    /// The folders read again after a change, and the rows that came
    /// (growing in) and went (folder, place among its rows, the row,
    /// shrinking away where it stood).
    reload_serial: u64,
    rows_coming: HashMap<String, Instant>,
    rows_gone: Vec<(String, usize, Row, Instant)>,
    /// Where a row stood before the folder was read again, for the
    /// icons, whose tiles slide to their new place.
    rows_moved: HashMap<String, (usize, Instant)>,
    /// How the folder shows.
    view: View,
    /// In columns, the folders chosen on the way to the column in use,
    /// each in the one before, the first in the folder showing.
    trail: Vec<String>,
    /// Each column's scroll, by its folder, and the columns' own across.
    col_scrolls: HashMap<String, ScrollHandle>,
    cols_scroll: ScrollHandle,
    /// How many columns stood at the last draw, so a new one is brought
    /// into sight.
    cols_seen: usize,
    /// How many icons a row holds at this draw.
    grid_cols: usize,
    /// A row to bring into sight at the next draw, once the view it is
    /// in has its size.
    reveal_after: Option<String>,
    /// The pictures the panel draws, and the folder they are of: let go
    /// with the folder and with the window.
    pictures: Option<Entity<crate::pictures::Kept>>,
    pictures_for: String,
    /// The one picture shown large (a column's preview),
    /// and its file: let go as another is shown.
    preview_pictures: Option<Entity<crate::pictures::Kept>>,
    preview_for: String,
    /// The pane's width at this draw.
    pane_w: f32,
    /// The theme's icons drawn large, each written at the size it is
    /// drawn (an icon is drawn at the size it says it is): held while
    /// the panel's pictures are.
    big_icons: std::cell::RefCell<HashMap<(SharedString, u32), Arc<gpui::Image>>>,
    /// The columns sliding across after a column came or went: from
    /// where, to where, since when.
    cols_slide: std::cell::Cell<Option<(f32, f32, Instant)>>,
    /// Where the folder's button was drawn, in the window: its list of
    /// the folders it is in opens under it.
    folder_at: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
}

/// The list's columns as the person left them: Name's width when dragged
/// (none fits it to the names), Size's and Date Modified's.
#[derive(Clone, Copy, PartialEq)]
struct Cols {
    name: Option<f32>,
    size: f32,
    date: f32,
}

impl Default for Cols {
    fn default() -> Self {
        Cols { name: None, size: SIZE_W, date: DATE_W }
    }
}

impl Picker {
    /// What the window kept of the panel: Places and the columns.
    pub(crate) fn from_ui(ui: &crate::ui_state::UiState) -> Self {
        let view = ui.panel_view.as_deref().and_then(View::parse).unwrap_or_default();
        let mut p = Picker { places: ui.panel_places.clone(), view, ..Default::default() };
        if let Some((name, size, date)) = ui.panel_cols {
            p.cols = Cols { name: name.map(|n| n.clamp(NAME_MIN, NAME_MOST)), size: size.clamp(SIZE_MIN, COL_MOST), date: date.clamp(DATE_MIN, COL_MOST) };
        }
        p
    }

    pub(crate) fn places_kept(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        self.places.clone()
    }

    pub(crate) fn cols_kept(&self) -> Option<(Option<f32>, f32, f32)> {
        (self.cols != Cols::default()).then_some((self.cols.name, self.cols.size, self.cols.date))
    }

    pub(crate) fn view_kept(&self) -> Option<String> {
        (self.view != View::default()).then(|| self.view.key().to_string())
    }
}

/// A place dragged to another place in Places.
#[derive(Clone)]
struct DragPlace {
    path: String,
}

/// Rows dragged from the list: onto a folder, into it (⌥ copies), onto
/// Places, the folders there.
#[derive(Clone)]
struct DragItems {
    paths: Vec<String>,
}

/// A choice of the panel's menu.
#[derive(Clone)]
enum PanelDo {
    Go(String),
    Take(Vec<String>),
    Place(Vec<String>),
    Unpin(Vec<String>),
    CopyPath(Vec<String>),
    Reveal(String),
    NewFolder,
    Rename(String),
    Duplicate(Vec<String>),
    Trash(Vec<String>),
}

/// The panel's window draws the workbench's panel, as `SettingsView`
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

/// The panel's window, centered on the screen.
fn open_picker_window(workbench: WeakEntity<Workbench>, title: SharedString, cx: &mut App) {
    let bounds = Bounds::centered(None, size(PANEL_W, PANEL_H), cx);
    let titlebar = if cfg!(target_os = "macos") {
        TitlebarOptions { title: Some(title), appears_transparent: true, traffic_light_position: Some(point(px(17.), px(19.))) }
    } else {
        TitlebarOptions { title: Some(title), appears_transparent: false, traffic_light_position: None }
    };
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(titlebar),
            window_min_size: Some(PANEL_MIN),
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
        Err(e) => eprintln!("emaki: could not open the file panel: {e}"),
    }
}

/// A folder in another, as the computer writes it.
/// One that is whole as it is, an app's in iCloud Drive (`read_folder`),
/// is itself.
fn join(path: &str, name: &str) -> String {
    if crate::sys::cloud::is_app(name) {
        name.to_string()
    } else if path.ends_with('/') || path.ends_with('\\') {
        format!("{path}{name}")
    } else if cfg!(windows) && !path.starts_with('/') {
        format!("{path}\\{name}")
    } else {
        format!("{path}/{name}")
    }
}

/// The folder a folder is in. What an app has in iCloud Drive is in
/// iCloud Drive, which is in nothing, as the Finder has them.
fn parent_of(path: &str) -> Option<String> {
    if crate::sys::cloud::is_drive(path) {
        return None;
    }
    if crate::sys::cloud::is_app(path) {
        return crate::sys::cloud::drive();
    }
    emaki_core::browse::parent(path)
}

/// A folder read, iCloud Drive with what the apps have in it beside the
/// person's own: each an entry named by its whole path, in its name's
/// place among the folders.
fn read_folder(place: Option<&str>, path: &str) -> Result<Listing, String> {
    let mut l = emaki_core::browse::list(place, path)?;
    if place.is_none() && crate::sys::cloud::is_drive(&l.path) {
        let modified = |at: &str| std::fs::metadata(at).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
        l.entries.extend(crate::sys::cloud::apps().into_iter().map(|at| Entry { modified: modified(&at), name: at, dir: true, size: None }));
        l.entries.sort_by_cached_key(|e| (!e.dir, emaki_core::browse::natural_key(&step_name(&e.name))));
    }
    Ok(l)
}

/// What the list shows: what the files panel shows (`browse::left_out`),
/// hidden ones too, unless they are asked to go (⌘⇧.).
fn shown(e: &Entry, hide: bool) -> bool {
    !emaki_core::browse::left_out(&e.name) && !(hide && e.name.starts_with('.'))
}

/// A folder whose name starts with a dot, for a project: a tool's or the
/// system's (`.cargo`, `.config`), almost never a project, so the panel
/// draws it pale, as it does a file, and cannot choose it.
fn dot_folder(purpose: Purpose, e: &Entry) -> bool {
    purpose == Purpose::Project && e.dir && e.name.starts_with('.')
}

/// A folder's list in the panel's order: the files panel's, but for a
/// project the folders that can be chosen first, then the dot folders,
/// then the files.
fn in_order(mut l: Listing, purpose: Purpose) -> Listing {
    l.entries.sort_by_key(|e| (!e.dir, dot_folder(purpose, e)));
    l
}

/// These less what is an app's own folder in iCloud Drive, which is not
/// the person's to move, copy or throw away: everything the app keeps is
/// in it.
fn not_an_apps(paths: Vec<String>) -> Vec<String> {
    paths.into_iter().filter(|p| !crate::sys::cloud::is_app(p)).collect()
}

/// How many of the longest names `picker_name_fit` shapes.
const FIT_SHAPED: usize = 64;

/// The last step of a path, the path itself at the top; iCloud Drive by
/// its name, and an app's folder in it by the app's.
fn step_name(path: &str) -> String {
    if crate::sys::cloud::is_drive(path) {
        return t("iCloud Drive").to_string();
    }
    if let Some(app) = crate::sys::cloud::app_title(path) {
        return app;
    }
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string())
}

/// What a folder is called in the window: one of a home's own folders
/// in the person's language (`OWN_FOLDERS`), as the system's file
/// manager names it in theirs; any other by its name.
fn folder_title(path: &str, home: Option<&str>) -> String {
    let name = step_name(path);
    if home.is_some_and(|h| parent_of(path).as_deref() == Some(h)) {
        if let Some(own) = OWN_FOLDERS.iter().find(|k| **k == name) {
            return t(own).to_string();
        }
    }
    name
}

/// A place's icon: the home's, a home's own folders', a folder's.
fn place_icon(path: &str, home: Option<&str>) -> &'static str {
    if home == Some(path) {
        return "icons/house.svg";
    }
    if crate::sys::cloud::is_drive(path) {
        return "icons/cloud.svg";
    }
    match (home.is_some_and(|h| parent_of(path).as_deref() == Some(h)), step_name(path).as_str()) {
        (true, "Desktop") => "icons/device-desktop.svg",
        (true, "Documents") => "icons/file-text.svg",
        (true, "Downloads") => "icons/download.svg",
        _ => "icons/folder.svg",
    }
}

impl Workbench {
    /// Open a Project: the panel on the computer the sidebar shows. The
    /// folder chosen opens as its plus opens a folder (`pending_new_in`,
    /// at the main window's next draw).
    pub(crate) fn picker_open(&mut self, cx: &mut Context<Self>) {
        // A panel beside another app has its project.
        if crate::beside::on() {
            return;
        }
        let place = self.side_place_now(&self.side_places());
        self.panel_open(Purpose::Project, place, cx);
    }

    /// The panel comes forward for `purpose`, on `place` where the
    /// purpose may be a remote's, in the folder it left that computer
    /// in, else the computer's home.
    pub(crate) fn panel_open(&mut self, purpose: Purpose, place: Option<String>, cx: &mut Context<Self>) {
        let place = place.filter(|_| purpose.remote_ok());
        if place.is_none() && self.cfg.app.file_browser == SYSTEM_BROWSER {
            return self.system_open(purpose, cx);
        }
        self.panel_builtin(purpose, place, cx);
    }

    /// The system's dialog in the panel's place, for this computer's
    /// files: what it gives is taken as the panel's action takes it. Where
    /// there is none (a Linux desktop without its portal), the panel.
    fn system_open(&mut self, purpose: Purpose, cx: &mut Context<Self>) {
        let (_, word) = purpose.action();
        let asked = cx.prompt_for_paths(PathPromptOptions { files: purpose != Purpose::Project, directories: purpose == Purpose::Project, multiple: purpose == Purpose::Attach, prompt: Some(t(word).into()) });
        cx.spawn(async move |this, cx| {
            let got = asked.await;
            let _ = this.update(cx, |this, cx| match got {
                Ok(Ok(Some(paths))) => this.system_took(purpose, paths, cx),
                Ok(Ok(None)) => {}
                Ok(Err(e)) => {
                    eprintln!("emaki: the system's dialog did not open: {e}");
                    this.panel_builtin(purpose, None, cx);
                }
                Err(_) => this.panel_builtin(purpose, None, cx),
            });
        })
        .detach();
    }

    /// What the system's dialog gave, taken as the panel's action takes it.
    fn system_took(&mut self, purpose: Purpose, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        match purpose {
            Purpose::Project => {
                if let Some(dir) = paths.into_iter().find(|p| p.is_dir()) {
                    self.pending_new_in = Some(dir.to_string_lossy().to_string());
                }
            }
            Purpose::Attach if !paths.is_empty() => self.attach_paths(&paths, cx),
            Purpose::Picture => {
                if let Some(pic) = paths.into_iter().find(|p| crate::pictures::is_picture(&p.to_string_lossy())) {
                    self.use_avatar(pic, cx);
                }
            }
            Purpose::Attach => {}
        }
        cx.notify();
    }

    /// Emaki's own panel, for `purpose` on `place`.
    fn panel_builtin(&mut self, purpose: Purpose, place: Option<String>, cx: &mut Context<Self>) {
        self.picker.cloud = crate::sys::cloud::drive();
        let retitle = self.picker.purpose != purpose;
        if self.picker.window.is_none() || retitle || self.picker.place != place {
            self.picker.purpose = purpose;
            self.picker.back.clear();
            self.picker.ahead.clear();
            self.picker.crumbs = false;
            let start = self.picker.last.get(&(purpose, place.clone())).cloned().unwrap_or_default();
            self.picker_go(place, start, false, cx);
        }
        let this = cx.entity().downgrade();
        let open = self.picker.window;
        let title: SharedString = t(purpose.title()).into();
        cx.defer(move |cx| {
            cx.activate(true);
            if let Some(h) = open {
                let shown = h.update(cx, |_, window, _| {
                    if retitle {
                        window.set_window_title(&title);
                    }
                    window.activate_window();
                });
                if shown.is_ok() {
                    return;
                }
            }
            open_picker_window(this, title, cx);
        });
    }

    /// What belongs to the panel's window is made with it.
    fn picker_attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.window = Some(window.window_handle());
        self.picker.pictures = Some(crate::pictures::Kept::new(cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.picker.focus = Some(focus);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search")));
        cx.subscribe_in(&search, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.picker.chosen.clear();
                this.picker.trail.clear();
                cx.notify();
            }
            // ↩ in the search goes into the first folder it leaves.
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.picker_rows(cx).into_iter().find(|r| r.entry.dir) {
                    this.picker_go(this.picker.place.clone(), first.path, true, cx);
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
        self.picker.crumbs = false;
        self.picker.pictures = None;
        self.picker.preview_pictures = None;
        self.picker.big_icons.borrow_mut().clear();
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
        p.chosen.clear();
        p.anchor = None;
        p.open.clear();
        p.kids.clear();
        p.folds.clear();
        p.trail.clear();
        p.col_scrolls.clear();
        p.rows_moved.clear();
        p.naming = None;
        p.naming_failed = None;
        p.crumbs = false;
        p.read = Read::Asking;
        p.serial += 1;
        let (serial, purpose) = (p.serial, p.purpose);
        let task = cx.background_spawn({
            let place = place.clone();
            async move { read_folder(place.as_deref(), &path) }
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
                        p.last.insert((purpose, place.clone()), listing.path.clone());
                        let after = p.choose_after.take().filter(|c| listing.entries.iter().any(|e| join(&listing.path, &e.name) == *c));
                        p.read = Read::Ready(Rc::new(in_order(listing, purpose)));
                        p.scroll.set_offset(point(px(0.), px(0.)));
                        p.cols_scroll.set_offset(point(px(0.), px(0.)));
                        if let Some(path) = after {
                            p.chosen = vec![path.clone()];
                            p.anchor = Some(path.clone());
                            p.reveal_after = Some(path);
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

    /// Every row the list shows, in order: the folder's, and under a
    /// folder opened in place what it holds. With a search, the folder's
    /// own that match it, none opened.
    fn picker_rows(&self, cx: &App) -> Vec<Row> {
        let Read::Ready(listing) = &self.picker.read else { return Vec::new() };
        let q = self.picker.search.as_ref().map(|s| s.read(cx).value().trim().to_lowercase()).unwrap_or_default();
        let mut out = Vec::new();
        // In columns, the search narrows the first column alone.
        let first = self.picker.view != View::Columns || self.picker.trail.is_empty();
        if !q.is_empty() && first {
            out.extend(listing.entries.iter().filter(|e| shown(e, self.picker.hide) && step_name(&e.name).to_lowercase().contains(&q)).map(|e| Row { path: join(&listing.path, &e.name), entry: e.clone(), depth: 0 }));
            return out;
        }
        match self.picker.view {
            View::List => self.rows_into(&listing.path, &listing.entries, 0, &mut out),
            // In columns, the column in use: the last folder of the trail's.
            View::Columns => match self.picker.trail.last() {
                Some(dir) => {
                    if let Some(Read::Ready(l)) = self.picker.kids.get(dir) {
                        out.extend(Self::level_rows(dir, &l.entries, self.picker.hide));
                    }
                }
                None => out.extend(Self::level_rows(&listing.path, &listing.entries, self.picker.hide)),
            },
            View::Icons => out.extend(Self::level_rows(&listing.path, &listing.entries, self.picker.hide)),
        }
        out
    }

    /// A folder's own rows, none opened.
    fn level_rows<'a>(dir: &'a str, entries: &'a [Entry], hide: bool) -> impl Iterator<Item = Row> + 'a {
        entries.iter().filter(move |e| shown(e, hide)).map(move |e| Row { path: join(dir, &e.name), entry: e.clone(), depth: 0 })
    }

    /// The folder the panel is in for what it does with no row chosen
    /// (opens it, pins it, makes a folder in it): the one showing, or in
    /// columns the one whose column is in use.
    fn picker_here(&self) -> String {
        match self.picker.view {
            View::Columns => self.picker.trail.last().cloned().unwrap_or_else(|| self.picker.path.clone()),
            _ => self.picker.path.clone(),
        }
    }

    fn rows_into(&self, dir: &str, entries: &[Entry], depth: usize, out: &mut Vec<Row>) {
        for e in entries.iter().filter(|e| shown(e, self.picker.hide)) {
            let path = join(dir, &e.name);
            let open = e.dir && self.picker.open.contains(&path);
            out.push(Row { path: path.clone(), entry: e.clone(), depth });
            if open {
                if let Some(Read::Ready(l)) = self.picker.kids.get(&path) {
                    self.rows_into(&path, &l.entries, depth + 1, out);
                }
            }
        }
    }

    /// Whether a row can be chosen: a folder, but for a project one
    /// whose name starts with a dot, and a file when it is what the panel
    /// asks for.
    fn picker_takes(&self, row: &Row) -> bool {
        (row.entry.dir && !dot_folder(self.picker.purpose, &row.entry)) || self.picker.purpose.takes_file(&row.entry.name)
    }

    /// A folder opened in place by its arrow, or shut, in motion: what it
    /// holds is read first where it was not.
    fn picker_twist(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = &mut self.picker;
        if p.open.remove(path) {
            // What is chosen inside goes with it.
            let inside = format!("{}{}", path.trim_end_matches(['/', '\\']), std::path::MAIN_SEPARATOR);
            let slash = format!("{}/", path.trim_end_matches('/'));
            p.chosen.retain(|c| !c.starts_with(&inside) && !c.starts_with(&slash));
            self.picker_fold(path, false, cx);
            return;
        }
        p.open.insert(path.to_string());
        if matches!(p.kids.get(path), Some(Read::Ready(_))) {
            self.picker_fold(path, true, cx);
            return;
        }
        self.picker_read_kids(path, cx);
    }

    /// What a folder holds, read off the main thread, once at a time:
    /// for the list's arrow, which opens it in place once read, and for
    /// its column.
    fn picker_read_kids(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = &mut self.picker;
        if matches!(p.kids.get(path), Some(Read::Asking)) {
            return;
        }
        p.kids.insert(path.to_string(), Read::Asking);
        let (place, serial, at) = (p.place.clone(), p.serial, path.to_string());
        let task = cx.background_spawn(async move { read_folder(place.as_deref(), &at) });
        let at = path.to_string();
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.picker.serial != serial {
                    return;
                }
                match got {
                    Ok(l) => {
                        this.picker.kids.insert(at.clone(), Read::Ready(Rc::new(in_order(l, this.picker.purpose))));
                        if this.picker.open.contains(&at) {
                            this.picker_fold(&at, true, cx);
                        }
                    }
                    Err(e) => {
                        this.picker.kids.insert(at.clone(), Read::Failed(e));
                        this.picker.open.remove(&at);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A folder's rows begin to come or go, and are drawn once more when
    /// the motion is over.
    fn picker_fold(&mut self, path: &str, opening: bool, cx: &mut Context<Self>) {
        self.picker.fold_serial += 1;
        self.picker.folds.insert(path.to_string(), (opening, Instant::now(), self.picker.fold_serial));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLDER_ANIM + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                this.picker.folds.retain(|_, (_, at, _)| at.elapsed() < FOLDER_ANIM);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn picker_up(&mut self, cx: &mut Context<Self>) {
        if let Some(up) = parent_of(&self.picker.path) {
            self.picker.choose_after = Some(self.picker.path.clone());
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

    /// Scroll the list so a row is in sight; in another view, as that
    /// view has its rows.
    fn picker_reveal(&mut self, path: &str, cx: &App) {
        let Some(ix) = self.picker_rows(cx).iter().position(|r| r.path == path) else { return };
        if self.picker.view != View::List {
            return self.view_reveal(ix);
        }
        let s = &self.picker.scroll;
        let room = f32::from(s.bounds().size.height);
        if room <= 0. {
            return;
        }
        let top = ix as f32 * ROW_H;
        let at = -f32::from(s.offset().y);
        let to = if top < at { top } else if top + ROW_H > at + room { top + ROW_H - room } else { return };
        s.set_offset(point(px(0.), px(-to.max(0.))));
    }

    /// A press on a row: it alone is chosen, or with ⌘ added or taken
    /// away, or with ⇧ every row from the last pressed, where more than
    /// one may be chosen. Two presses go into a folder, and take a file.
    fn picker_press(&mut self, path: &str, keys: Modifiers, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.picker_rows(cx);
        let Some(row) = rows.iter().find(|r| r.path == path).cloned() else { return };
        if !self.picker_takes(&row) {
            // A dot folder cannot be chosen, but two presses still go in.
            if clicks >= 2 && row.entry.dir {
                self.picker_go(self.picker.place.clone(), row.path, true, cx);
            }
            return;
        }
        if clicks >= 2 {
            if row.entry.dir {
                self.picker_go(self.picker.place.clone(), row.path, true, cx);
            } else {
                self.picker.chosen = vec![row.path];
                self.picker_choose(window, cx);
            }
            return;
        }
        let p = &mut self.picker;
        // A press on a row among several chosen lets them be, so they can
        // be dragged together; its release, with no drag, chooses it
        // alone (`picker_release`).
        if !keys.secondary() && !keys.shift && p.chosen.len() > 1 && p.chosen.contains(&row.path) {
            p.anchor = Some(row.path);
            return;
        }
        if keys.secondary() {
            if let Some(ix) = p.chosen.iter().position(|c| *c == row.path) {
                p.chosen.remove(ix);
            } else {
                p.chosen.push(row.path.clone());
            }
            p.anchor = Some(row.path);
        } else if keys.shift && p.anchor.is_some() {
            let from = p.anchor.as_ref().and_then(|a| rows.iter().position(|r| r.path == *a)).unwrap_or(0);
            let to = rows.iter().position(|r| r.path == row.path).unwrap_or(0);
            let (a, b) = (from.min(to), from.max(to));
            p.chosen = rows[a..=b].iter().filter(|r| r.entry.dir || p.purpose.takes_file(&r.entry.name)).map(|r| r.path.clone()).collect();
        } else {
            p.chosen = vec![row.path.clone()];
            p.anchor = Some(row.path);
        }
        cx.notify();
    }

    /// What the action button would take now: the folder for a project
    /// (the one chosen, else the one showing); the files chosen for the
    /// others, or the one folder chosen, to go into.
    fn picker_can_go(&self, cx: &App) -> bool {
        if !matches!(self.picker.read, Read::Ready(_)) {
            return false;
        }
        // Nothing chosen: no rows to look through, as at most draws.
        if self.picker.chosen.is_empty() {
            return self.picker.purpose == Purpose::Project;
        }
        let rows = self.picker_rows(cx);
        let chosen: Vec<&Row> = rows.iter().filter(|r| self.picker.chosen.contains(&r.path)).collect();
        match self.picker.purpose {
            Purpose::Project => chosen.len() <= 1,
            Purpose::Attach => chosen.iter().any(|r| !r.entry.dir) || matches!(chosen[..], [r] if r.entry.dir),
            Purpose::Picture => matches!(chosen[..], [_]),
        }
    }

    /// Do what the panel is for, and close it.
    fn picker_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.picker_can_go(cx) {
            return;
        }
        let rows = self.picker_rows(cx);
        let chosen: Vec<Row> = rows.into_iter().filter(|r| self.picker.chosen.contains(&r.path)).collect();
        let (place, purpose) = (self.picker.place.clone(), self.picker.purpose);
        match purpose {
            Purpose::Project => {
                let path = chosen.first().map(|r| r.path.clone()).unwrap_or_else(|| self.picker_here());
                self.picker.last.insert((purpose, place.clone()), parent_of(&path).filter(|_| !chosen.is_empty()).unwrap_or_else(|| path.clone()));
                self.pending_new_in = Some(match &place {
                    Some(id) => emaki_core::remote::folder(id, &path),
                    None => path,
                });
                window.remove_window();
                cx.notify();
            }
            Purpose::Attach | Purpose::Picture => {
                let files: Vec<PathBuf> = chosen.iter().filter(|r| !r.entry.dir).map(|r| PathBuf::from(&r.path)).collect();
                if files.is_empty() {
                    if let [r] = &chosen[..] {
                        self.picker_go(place, r.path.clone(), true, cx);
                    }
                    return;
                }
                window.remove_window();
                if purpose == Purpose::Attach {
                    self.attach_paths(&files, cx);
                } else {
                    self.use_avatar(files[0].clone(), cx);
                }
                cx.notify();
            }
        }
    }

    /// New Folder: a row at the head of the list to name it in.
    fn picker_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.picker.read, Read::Ready(_)) || self.picker.purpose != Purpose::Project {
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
        self.picker.scroll.set_offset(point(px(0.), px(0.)));
        if let Some(s) = self.picker.col_scrolls.get(&self.picker_here()) {
            s.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// The folder named is made where the panel is, and chosen there.
    fn picker_make(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if name.is_empty() {
            return;
        }
        let (place, path, serial) = (self.picker.place.clone(), self.picker_here(), self.picker.serial);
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
                    // In the folder showing, it is read again with the new
                    // one chosen; in a column further in, that column is.
                    Ok(made) if path == this.picker.path => {
                        this.picker.choose_after = Some(made);
                        this.picker_go(place, path, false, cx);
                    }
                    Ok(made) => {
                        this.picker.naming = None;
                        this.picker.chosen = vec![made.clone()];
                        this.picker.anchor = Some(made.clone());
                        this.picker.reveal_after = Some(made);
                        this.picker_reload(cx);
                    }
                    // The list says why in the new row; the others at the
                    // foot.
                    Err(e) if this.picker.view != View::List => {
                        this.picker_say(e, true, cx);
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

    // ------------------------------------------- what the panel does to the disk

    /// Things on this computer's disk can be changed here as in the
    /// files panel, through its journal, so ⌘Z takes back the last thing
    /// done in either; a remote's are read only.
    fn picker_local(&self) -> bool {
        self.picker.place.is_none()
    }

    /// What was done, or why not, at the panel's foot for a moment.
    fn picker_say(&mut self, words: impl Into<SharedString>, error: bool, cx: &mut Context<Self>) {
        self.picker.note = Some((words.into(), error, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                if this.picker.note.as_ref().is_some_and(|(_, _, at)| at.elapsed() >= Duration::from_secs(4)) {
                    this.picker.note = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The folder showing and those opened in place read again, what is
    /// chosen kept, each row that came growing in and each that went
    /// shrinking away where it stood; and the files panel reads its tree
    /// again.
    fn picker_reload(&mut self, cx: &mut Context<Self>) {
        self.tree_reread();
        let before = self.picker_rows(cx);
        let p = &mut self.picker;
        p.reload_serial += 1;
        let (serial, again, place) = (p.serial, p.reload_serial, p.place.clone());
        let mut dirs: Vec<String> = std::iter::once(p.path.clone()).chain(p.open.iter().cloned()).chain(p.trail.iter().cloned()).collect();
        if let [one] = &p.chosen[..] {
            if p.view == View::Columns && matches!(p.kids.get(one), Some(Read::Ready(_))) {
                dirs.push(one.clone());
            }
        }
        dirs.sort();
        dirs.dedup();
        let task = cx.background_spawn(async move { dirs.into_iter().map(|d| { let got = read_folder(place.as_deref(), &d); (d, got) }).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.picker.serial != serial || this.picker.reload_serial != again {
                    return;
                }
                for (dir, read) in got {
                    let p = &mut this.picker;
                    match read {
                        Ok(l) if dir == p.path => p.read = Read::Ready(Rc::new(in_order(l, p.purpose))),
                        Ok(l) => {
                            p.kids.insert(dir, Read::Ready(Rc::new(in_order(l, p.purpose))));
                        }
                        Err(_) if dir != p.path => {
                            p.kids.remove(&dir);
                            p.open.remove(&dir);
                            if let Some(i) = p.trail.iter().position(|t| *t == dir) {
                                p.trail.truncate(i);
                            }
                        }
                        Err(e) => p.read = Read::Failed(e),
                    }
                }
                let after = this.picker_rows(cx);
                let now = Instant::now();
                let p = &mut this.picker;
                for r in after.iter().filter(|r| !before.iter().any(|b| b.path == r.path)) {
                    p.rows_coming.insert(r.path.clone(), now);
                }
                for (ix, r) in before.iter().enumerate().filter(|(_, r)| !after.iter().any(|a| a.path == r.path)) {
                    let dir = parent_of(&r.path).unwrap_or_default();
                    // Its place among its own folder's rows.
                    let at = before[..ix].iter().filter(|b| b.depth == r.depth && parent_of(&b.path).as_deref() == Some(dir.as_str())).count();
                    p.rows_gone.push((dir, at, r.clone(), now));
                }
                // The icons slide a tile that stays to where
                // it stands now.
                if p.view == View::Icons {
                    for (to, r) in after.iter().enumerate() {
                        if let Some(from) = before.iter().position(|b| b.path == r.path).filter(|from| *from != to) {
                            p.rows_moved.insert(r.path.clone(), (from, now));
                        }
                    }
                }
                p.chosen.retain(|c| after.iter().any(|a| a.path == *c));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FOLDER_ANIM + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.picker.rows_coming.retain(|_, at| at.elapsed() < FOLDER_ANIM);
                        this.picker.rows_gone.retain(|(_, _, _, at)| at.elapsed() < FOLDER_ANIM);
                        this.picker.rows_moved.retain(|_, (_, at)| at.elapsed() < FOLDER_ANIM);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            });
        })
        .detach();
    }

    /// ⌘⌫: the rows go to the journal's hold, so ⌘Z brings them back
    /// exactly, and reach the system's trash once it no longer can. One
    /// that cannot be held goes to the trash at once.
    fn picker_trash(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let paths = not_an_apps(paths);
        if !self.picker_local() || paths.is_empty() {
            return;
        }
        let tops = crate::panels::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        let (mut moves, mut straight, mut failed) = (Vec::new(), 0, None);
        for path in &tops {
            let slot = self.fs_journal.slot(path);
            match emaki_core::fsops::move_path(path, &slot) {
                Ok(()) => moves.push((path.clone(), slot)),
                Err(_) => match crate::sys::trash_path(path) {
                    Ok(()) => straight += 1,
                    Err(e) => {
                        failed = Some(e);
                        continue;
                    }
                },
            }
            self.tree_forget(path, cx);
        }
        let held = moves.len();
        if !moves.is_empty() {
            self.fs_done(emaki_core::fsops::Kind::Removed, moves);
        }
        let what = match tops.as_slice() {
            [one] => crate::panels::path_name(one),
            many => count(many.len(), "{n} item", "{n} items"),
        };
        let key = if cfg!(target_os = "macos") { "⌘Z" } else { "Ctrl+Z" };
        match failed {
            Some(e) => self.picker_say(tf("not removed: {e}", &[("e", &e)]), true, cx),
            None if held == 0 && straight > 0 && cfg!(target_os = "windows") => self.picker_say(tf("{what} moved to the Recycle Bin", &[("what", &what)]), false, cx),
            None if held == 0 && straight > 0 => self.picker_say(tf("{what} moved to the Trash", &[("what", &what)]), false, cx),
            None => self.picker_say(tf("{what} removed. {key} puts it back", &[("what", &what), ("key", &key)]), false, cx),
        }
        self.picker.chosen.clear();
        self.picker_reload(cx);
    }

    /// Rows let go on a folder: moved into it, or with ⌥ copied there.
    fn picker_move(&mut self, paths: Vec<String>, dir: String, copy: bool, cx: &mut Context<Self>) {
        if !self.picker_local() {
            return;
        }
        let to_dir = PathBuf::from(&dir);
        let paths = not_an_apps(paths);
        if !to_dir.is_dir() || paths.is_empty() {
            return;
        }
        let (mut moves, mut made, mut refused) = (Vec::new(), Vec::new(), None);
        for from in crate::panels::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>()) {
            if to_dir.starts_with(&from) {
                refused = Some(tf("{name} cannot be moved into itself", &[("name", &crate::panels::path_name(&from))]));
                continue;
            }
            if copy {
                match emaki_core::files::copy_into(&from, &to_dir) {
                    Ok(to) => made.push(to),
                    Err(why) => refused = Some(tf("{name} was not copied: {why}", &[("name", &crate::panels::path_name(&from)), ("why", &why)])),
                }
                continue;
            }
            if from.parent() == Some(to_dir.as_path()) {
                continue;
            }
            let to = to_dir.join(from.file_name().unwrap_or_default());
            match emaki_core::fsops::move_path(&from, &to) {
                Ok(()) => {
                    self.tree_follow(&from, &to, cx);
                    moves.push((from, to));
                }
                Err(why) => refused = Some(why),
            }
        }
        let landed: Vec<PathBuf> = moves.iter().map(|(_, to)| to.clone()).chain(made.iter().cloned()).collect();
        if !moves.is_empty() {
            self.fs_done(emaki_core::fsops::Kind::Moved, moves);
        }
        if !made.is_empty() {
            let back = made.iter().map(|to| (self.fs_journal.slot(to), to.clone())).collect();
            self.fs_done(emaki_core::fsops::Kind::Copied, back);
        }
        match (refused, landed.as_slice()) {
            (Some(why), _) => self.picker_say(why, true, cx),
            (None, []) => {}
            (None, [one]) if copy => self.picker_say(tf("copied as {name}", &[("name", &crate::panels::path_name(one))]), false, cx),
            (None, [one]) => self.picker_say(tf("{name} moved", &[("name", &crate::panels::path_name(one))]), false, cx),
            (None, many) => self.picker_say(count(many.len(), "{n} item moved", "{n} items moved"), false, cx),
        }
        self.picker.chosen = landed.iter().map(|p| p.to_string_lossy().to_string()).collect();
        self.picker_reload(cx);
    }

    /// Files dropped from the system's file manager: copied into the
    /// folder they are let go on, and taken back by ⌘Z.
    fn picker_copy_in(&mut self, files: &[PathBuf], dir: String, cx: &mut Context<Self>) {
        if !self.picker_local() {
            return;
        }
        let to_dir = PathBuf::from(&dir);
        let mut made = Vec::new();
        for file in files {
            match emaki_core::files::copy_into(file, &to_dir) {
                Ok(to) => made.push(to),
                Err(why) => {
                    self.picker_say(tf("{name} was not copied in: {why}", &[("name", &crate::panels::path_name(file)), ("why", &why)]), true, cx);
                    break;
                }
            }
        }
        if let Some(last) = made.last() {
            self.picker_say(tf("copied in as {name}", &[("name", &crate::panels::path_name(last))]), false, cx);
        }
        if !made.is_empty() {
            self.picker.chosen = made.iter().map(|p| p.to_string_lossy().to_string()).collect();
            let back = made.iter().map(|to| (self.fs_journal.slot(to), to.clone())).collect();
            self.fs_done(emaki_core::fsops::Kind::Copied, back);
        }
        self.picker_reload(cx);
    }

    /// ⌘D: a copy of each beside it, under a free name.
    fn picker_duplicate(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let paths = not_an_apps(paths);
        if !self.picker_local() || paths.is_empty() {
            return;
        }
        let mut made = Vec::new();
        for path in crate::panels::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>()) {
            let Some(dir) = path.parent().map(std::path::Path::to_path_buf) else { continue };
            match emaki_core::files::copy_into(&path, &dir) {
                Ok(to) => made.push(to),
                Err(why) => {
                    self.picker_say(tf("{name} was not copied: {why}", &[("name", &crate::panels::path_name(&path)), ("why", &why)]), true, cx);
                    break;
                }
            }
        }
        if let [one] = made.as_slice() {
            self.picker_say(tf("copied as {name}", &[("name", &crate::panels::path_name(one))]), false, cx);
        }
        if !made.is_empty() {
            self.picker.chosen = made.iter().map(|p| p.to_string_lossy().to_string()).collect();
            let back = made.iter().map(|to| (self.fs_journal.slot(to), to.clone())).collect();
            self.fs_done(emaki_core::fsops::Kind::Copied, back);
        }
        self.picker_reload(cx);
    }

    /// Rename: the row's name in a field where it stands, all but its
    /// extension chosen, as a file manager has it; ↩ keeps it, Escape
    /// lets it be.
    fn picker_rename_start(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.picker_local() || crate::sys::cloud::is_app(&path) {
            return;
        }
        let name = step_name(&path);
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name.clone(), window, cx);
            s
        });
        let at = path.clone();
        cx.subscribe_in(&input, window, move |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let name = input.read(cx).value().trim().to_string();
                this.picker_rename_done(&at, name, window, cx);
            }
        })
        .detach();
        let stem = if std::path::Path::new(&path).is_dir() { name.len() } else { name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len()) };
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.set_selected_range(0..stem, cx);
        });
        self.picker.chosen = vec![path.clone()];
        self.picker.renaming = Some((path, input));
        cx.notify();
    }

    fn picker_rename_done(&mut self, from: &str, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.renaming = None;
        if let Some(f) = self.picker.focus.clone() {
            window.focus(&f, cx);
        }
        let from = PathBuf::from(from);
        if name.is_empty() || name.contains('/') || (cfg!(windows) && name.contains('\\')) || Some(name.as_str()) == from.file_name().and_then(|n| n.to_str()) {
            return cx.notify();
        }
        let to = from.with_file_name(&name);
        match emaki_core::fsops::move_path(&from, &to) {
            Ok(()) => {
                self.tree_follow(&from, &to, cx);
                self.fs_done(emaki_core::fsops::Kind::Renamed, vec![(from, to.clone())]);
                self.picker.chosen = vec![to.to_string_lossy().to_string()];
            }
            Err(why) => self.picker_say(why, true, cx),
        }
        self.picker_reload(cx);
    }

    /// ⌘Z and ⌘⇧Z: the last thing done to this computer's files, here or
    /// in the files panel, taken back or done again, and what came back
    /// chosen where it shows.
    fn picker_undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        if !self.picker_local() {
            return;
        }
        let hold = crate::panels::fs_hold();
        let ran = if redo { self.fs_journal.redo() } else { self.fs_journal.undo() };
        let op = match ran {
            None => return self.picker_say(if redo { t("nothing to do again") } else { t("nothing to take back") }, false, cx),
            Some(Err((why, held))) => {
                crate::panels::fs_flush(held);
                return self.picker_say(if redo { tf("not done again: {why}", &[("why", &why)]) } else { tf("not taken back: {why}", &[("why", &why)]) }, true, cx);
            }
            Some(Ok(op)) => op,
        };
        let mut back = Vec::new();
        for (before, after) in &op.moves {
            let (from, to) = if redo { (before, after) } else { (after, before) };
            match (from.starts_with(&hold), to.starts_with(&hold)) {
                (false, true) => self.tree_forget(from, cx),
                (true, false) => back.push(to.to_string_lossy().to_string()),
                _ => {
                    self.tree_follow(from, to, cx);
                    back.push(to.to_string_lossy().to_string());
                }
            }
        }
        self.picker.chosen = back;
        self.picker_reload(cx);
    }

    /// What a menu's choice does.
    fn picker_do(&mut self, what: PanelDo, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.menu = None;
        match what {
            PanelDo::Go(path) => self.picker_go(self.picker.place.clone(), path, true, cx),
            PanelDo::Take(paths) => {
                self.picker.chosen = paths;
                self.picker_choose(window, cx);
            }
            PanelDo::Place(paths) => {
                for path in paths {
                    self.picker_place_put(path, None, cx);
                }
            }
            PanelDo::Unpin(paths) => {
                let list = self.picker_places().into_iter().filter(|x| !paths.contains(x)).collect();
                self.picker_places_set(list, cx);
            }
            PanelDo::CopyPath(paths) => cx.write_to_clipboard(ClipboardItem::new_string(paths.join("\n"))),
            PanelDo::Reveal(path) => crate::sys::reveal_path(&PathBuf::from(path)),
            PanelDo::NewFolder => self.picker_new_folder(window, cx),
            PanelDo::Rename(path) => self.picker_rename_start(path, window, cx),
            PanelDo::Duplicate(paths) => self.picker_duplicate(paths, cx),
            PanelDo::Trash(paths) => self.picker_trash(paths, cx),
        }
        cx.notify();
    }

    /// The menu's choices for what a right press was on: rows (the
    /// chosen, with the one pressed among them), or the folder showing.
    /// Grouped as the window's menus are: what opens or takes it, what
    /// copies it or shows it elsewhere, what changes it, and what cannot
    /// be taken back by a press last, after a line.
    fn picker_menu_items(&self, targets: &[String], cx: &App) -> Vec<Option<(&'static str, SharedString, PanelDo, bool)>> {
        let rows = self.picker_rows(cx);
        let local = self.picker_local();
        let picked: Vec<&Row> = rows.iter().filter(|r| targets.contains(&r.path)).collect();
        let dirs: Vec<String> = picked.iter().filter(|r| r.entry.dir).map(|r| r.path.clone()).collect();
        let mut out: Vec<Option<(&'static str, SharedString, PanelDo, bool)>> = Vec::new();
        // What the panel is for, named apart from Open, which goes into
        // a folder: a project is opened as Open a Project opens it.
        let (icon, word) = match self.picker.purpose {
            Purpose::Project => (OPEN_ICON, OPEN_TITLE),
            other => other.action(),
        };
        if picked.is_empty() {
            let here = self.picker_here();
            if self.picker.purpose == Purpose::Project {
                out.push(Some((icon, t(word).into(), PanelDo::Take(Vec::new()), false)));
                out.push(None);
            }
            out.push(Some(if self.picker_places().contains(&here) {
                ("icons/pinned-off.svg", t("Unpin").into(), PanelDo::Unpin(vec![here.clone()]), false)
            } else {
                ("icons/pin.svg", t("Pin").into(), PanelDo::Place(vec![here.clone()]), false)
            }));
            out.push(Some(("icons/link.svg", t("Copy Path").into(), PanelDo::CopyPath(vec![here.clone()]), false)));
            if local {
                out.push(Some(("icons/folder-open.svg", t(crate::sys::REVEAL_LABEL).into(), PanelDo::Reveal(here), false)));
            }
            if self.picker.purpose == Purpose::Project {
                out.push(None);
                out.push(Some(("icons/folder-plus.svg", t("New Folder").into(), PanelDo::NewFolder, false)));
            }
            return out;
        }
        if let [one] = picked.as_slice() {
            if one.entry.dir {
                out.push(Some(("icons/folder-open.svg", t("Open").into(), PanelDo::Go(one.path.clone()), false)));
            }
        }
        let takes = match self.picker.purpose {
            Purpose::Project => picked.len() == 1 && picked[0].entry.dir,
            Purpose::Attach => picked.iter().any(|r| !r.entry.dir),
            Purpose::Picture => picked.len() == 1 && !picked[0].entry.dir,
        };
        if takes {
            out.push(Some((icon, t(word).into(), PanelDo::Take(targets.to_vec()), false)));
        }
        let places = self.picker_places();
        // Pin while any chosen folder is not pinned; Unpin once all are.
        let new_places: Vec<String> = dirs.iter().filter(|d| !places.contains(d)).cloned().collect();
        if !new_places.is_empty() {
            out.push(Some(("icons/pin.svg", t("Pin").into(), PanelDo::Place(new_places), false)));
        } else if !dirs.is_empty() {
            out.push(Some(("icons/pinned-off.svg", t("Unpin").into(), PanelDo::Unpin(dirs.clone()), false)));
        }
        out.push(None);
        out.push(Some(("icons/link.svg", t("Copy Path").into(), PanelDo::CopyPath(targets.to_vec()), false)));
        if local {
            if let [one] = picked.as_slice() {
                out.push(Some(("icons/folder-open.svg", t(crate::sys::REVEAL_LABEL).into(), PanelDo::Reveal(one.path.clone()), false)));
            }
            if targets.iter().any(|p| crate::sys::cloud::is_app(p)) {
                return out;
            }
            out.push(None);
            if let [one] = picked.as_slice() {
                out.push(Some(("icons/pencil-simple.svg", t("Rename").into(), PanelDo::Rename(one.path.clone()), false)));
            }
            out.push(Some(("icons/copy-plus.svg", t("Duplicate").into(), PanelDo::Duplicate(targets.to_vec()), false)));
            out.push(None);
            let trash = if cfg!(target_os = "windows") { "Move to Recycle Bin" } else { "Move to Trash" };
            out.push(Some(("icons/trash.svg", t(trash).into(), PanelDo::Trash(targets.to_vec()), true)));
        }
        out
    }

    /// The menu a right press opens, where it was pressed and kept in the
    /// window; over everything, it takes every press while open, and one
    /// off it only shuts it.
    fn picker_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let open = self.picker.menu.is_some();
        let moving = self.presence("picker-menu", open, cx);
        let (at, targets) = self.picker.menu.clone()?;
        let items = self.picker_menu_items(&targets, cx);
        let mut menu = v_flex().w(px(220.)).p(px(5.)).rounded(px(10.)).bg(theme.popover).border_1().border_color(theme.border).shadow(float_shadow(&theme)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let mut rows = 0usize;
        let mut lines = 0usize;
        for (ix, item) in items.into_iter().enumerate() {
            match item {
                None if rows > 0 => {
                    lines += 1;
                    menu = menu.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(if theme.mode.is_dark() { theme.foreground.opacity(0.12) } else { theme.border }));
                }
                None => {}
                Some((icon, word, what, danger)) => {
                    rows += 1;
                    let ink = if danger { theme.danger } else { theme.foreground };
                    let (lit, lit_ink) = if danger { (theme.danger, theme.danger_foreground) } else { (theme.primary, theme.primary_foreground) };
                    menu = menu.child(
                        h_flex()
                            .id(("picker-menu-item", ix))
                            .h(px(28.))
                            .px(px(8.))
                            .gap(px(8.))
                            .items_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(ink)
                            .hover(move |s| s.bg(lit).text_color(lit_ink))
                            .child(Icon::default().path(icon).with_size(px(14.)))
                            .child(div().flex_1().min_w_0().truncate().child(word))
                            .on_click(cx.listener(move |this, _, window, cx| this.picker_do(what.clone(), window, cx))),
                    );
                }
            }
        }
        // Kept inside the window, its height known from its rows.
        let tall = 10. + rows as f32 * 28. + lines as f32 * 9.;
        let room = window.viewport_size();
        let x = f32::from(at.x).min(f32::from(room.width) - 228.).max(8.);
        let y = if f32::from(at.y) + tall > f32::from(room.height) - 8. { (f32::from(at.y) - tall).max(8.) } else { f32::from(at.y) };
        // Off the presence's clock on a box with no id: keyed on the
        // change's number, its rows had new ids as it came to rest
        // (`docs/design.md`, A motion keeps no id).
        let t = moving.map(|(coming, _)| Self::amount_of(coming, self.progress("picker-menu"))).unwrap_or(1.);
        let menu = div().absolute().left(px(x)).top(px(y)).child(menu).opacity(t).mt(px(-3. * (1. - t))).children(moving.map(|_| crate::workbench::next_frame()));
        Some(
            div()
                .id("picker-menu-over")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.picker.menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.picker.menu = None;
                        cx.notify();
                    }),
                )
                .child(menu)
                .into_any_element(),
        )
    }

    /// The keys of the list, as a Mac's list has them: ↑ and ↓ choose
    /// among the rows (⇧ adds to them where more may be chosen), → opens
    /// a folder in place and ← shuts it, ⌘↓ goes into the folder chosen
    /// and ⌘↑ up, ⌘[ and ⌘] back and forward, ↩ does what the panel is
    /// for, ⌘A chooses every file, ⌘⇧N makes a folder, ⌘⇧. hides what
    /// is hidden or shows it again, and letters typed
    /// go to the row their name starts with. A field with the keyboard
    /// keeps its keys.
    fn picker_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let typing = [self.picker.search.as_ref(), self.picker.naming.as_ref(), self.picker.renaming.as_ref().map(|(_, i)| i)].into_iter().flatten().any(|i| i.read(cx).focus_handle(cx).is_focused(window));
        let k = &e.keystroke;
        let (cmd, shift) = (k.modifiers.secondary(), k.modifiers.shift);
        if typing {
            if k.key == "escape" {
                if self.picker.naming.take().is_some() || self.picker.renaming.take().is_some() {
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
        if (self.picker.crumbs || self.picker.computers || self.picker.menu.is_some()) && k.key == "escape" {
            self.picker.crumbs = false;
            self.picker.computers = false;
            self.picker.menu = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // ⌘1 to ⌘4: the four views, as the Finder has them.
        if cmd && !shift && !k.modifiers.alt {
            if let Some(v) = View::ALL.into_iter().find(|v| v.digit() == k.key) {
                self.picker_set_view(v, cx);
                cx.stop_propagation();
                return;
            }
        }
        // The arrows, as each view lays its rows out.
        if self.view_key(k, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let rows: Vec<Row> = self.picker_rows(cx).into_iter().filter(|r| self.picker_takes(r)).collect();
        let last = self.picker.anchor.clone().filter(|a| self.picker.chosen.contains(a)).or_else(|| self.picker.chosen.last().cloned());
        let at = last.as_ref().and_then(|c| rows.iter().position(|r| r.path == *c));
        let one = |p: &mut Picker, r: &Row| {
            p.chosen = vec![r.path.clone()];
            p.anchor = Some(r.path.clone());
        };
        let mut done = true;
        match k.key.as_str() {
            "down" if cmd => {
                if let Some(r) = at.map(|i| rows[i].clone()).filter(|r| r.entry.dir) {
                    self.picker_go(self.picker.place.clone(), r.path, true, cx);
                }
            }
            "up" if cmd => self.picker_up(cx),
            "down" | "up" if !rows.is_empty() => {
                let next = match (at, k.key == "down") {
                    (None, true) => 0,
                    (None, false) => rows.len() - 1,
                    (Some(i), true) => (i + 1).min(rows.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                let r = rows[next].clone();
                if shift && at.is_some() {
                    if !self.picker.chosen.contains(&r.path) {
                        self.picker.chosen.push(r.path.clone());
                    }
                    self.picker.anchor = Some(r.path.clone());
                } else {
                    one(&mut self.picker, &r);
                }
                self.picker_reveal(&r.path, cx);
            }
            "right" | "left" => {
                if let Some(r) = at.map(|i| rows[i].clone()) {
                    let open = self.picker.open.contains(&r.path);
                    if r.entry.dir && (open != (k.key == "right")) {
                        self.picker_twist(&r.path, cx);
                    } else if k.key == "left" && r.depth > 0 {
                        // To the folder it is in.
                        if let Some(up) = parent_of(&r.path).and_then(|u| rows.iter().find(|x| x.path == u).cloned()) {
                            one(&mut self.picker, &up);
                            self.picker_reveal(&up.path, cx);
                        }
                    }
                }
            }
            "[" if cmd => self.picker_step(false, cx),
            "]" if cmd => self.picker_step(true, cx),
            "a" if cmd => {
                self.picker.chosen = rows.iter().map(|r| r.path.clone()).collect();
            }
            "backspace" | "delete" if cmd => {
                let paths = self.picker.chosen.clone();
                self.picker_trash(paths, cx);
            }
            "z" if cmd && shift => self.picker_undo(true, cx),
            "z" if cmd => self.picker_undo(false, cx),
            "d" if cmd => {
                let paths = self.picker.chosen.clone();
                self.picker_duplicate(paths, cx);
            }
            "enter" => self.picker_choose(window, cx),
            "escape" if !self.picker.chosen.is_empty() => self.picker.chosen.clear(),
            "escape" => window.remove_window(),
            "n" if cmd && shift => self.picker_new_folder(window, cx),
            "." if cmd && shift => self.picker.hide = !self.picker.hide,
            _ => match k.key_char.as_deref().filter(|c| !cmd && !k.modifiers.control && !c.trim().is_empty()) {
                Some(c) => {
                    let fresh = self.picker.typed.1.is_none_or(|at| at.elapsed() > TYPED_FOR);
                    if fresh {
                        self.picker.typed.0.clear();
                    }
                    self.picker.typed.0.push_str(&c.to_lowercase());
                    self.picker.typed.1 = Some(Instant::now());
                    let typed = self.picker.typed.0.clone();
                    if let Some(r) = rows.iter().find(|r| step_name(&r.entry.name).to_lowercase().starts_with(&typed)).cloned() {
                        one(&mut self.picker, &r);
                        self.picker_reveal(&r.path, cx);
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
        // Name's width at this draw: as dragged, else as the longest name
        // showing needs, between its default and its most; never more
        // than the pane leaves it, never under its least.
        let pane = f32::from(window.viewport_size().width) - f32::from(SIDE_W);
        let room = pane - 2. * LIST_X - 2. * CELL_X - 2. * COL_GAP - self.picker.cols.size - self.picker.cols.date;
        let want = match self.picker.cols.name {
            Some(w) => w,
            None => self.picker_name_fit(window, cx).clamp(NAME_W, NAME_MAX),
        };
        self.picker.name_now = want.min(room).max(NAME_MIN);
        self.view_prepare(pane, cx);
        let dragging = self.picker.col_drag.is_some();
        let mut root = div()
            .id("picker-window")
            .key_context(PANEL_CONTEXT)
            .size_full()
            .relative()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_size(px(13.))
            .when(dragging, |d| d.cursor(CursorStyle::ResizeLeftRight))
            .on_action(cx.listener(|_, _: &CloseTab, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.picker_key(e, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.picker_col_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.picker_col_let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.picker_col_let_go(cx)));
        if let Some(f) = &self.picker.focus {
            root = root.track_focus(f);
        }
        let body = match self.picker.view {
            View::List => self.picker_list(cx),
            _ => self.view_body(cx),
        };
        let pane = v_flex().flex_1().min_w_0().min_h_0().relative().child(self.picker_top(cx)).child(body).child(self.picker_foot(cx)).children(self.picker_crumbs(cx));
        root.child(h_flex().size_full().items_stretch().child(self.picker_side(cx)).child(pane)).children(self.picker_computers(cx)).children(self.picker_menu(window, cx)).into_any_element()
    }

    /// How wide Name's column must be for the longest name showing,
    /// counted again only when what shows changes.
    fn picker_name_fit(&mut self, window: &Window, cx: &App) -> f32 {
        let q = self.picker.search.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default();
        // The key by a count of the rows, not the rows: built at every
        // draw only to be counted, a folder of 3,000 was copied whole.
        let n = match &self.picker.read {
            Read::Ready(l) if q.trim().is_empty() => count_rows(self, &l.path, &l.entries),
            Read::Ready(l) => l.entries.len(),
            _ => 0,
        };
        let key = (self.picker.serial, self.picker.fold_serial, self.picker.hide, q, n);
        if let Some((k, w)) = &self.picker.name_fit {
            if *k == key {
                return *w;
            }
        }
        let font = font(cx.theme().font_family.clone());
        let home = self.picker.homes.get(&self.picker.place).map(|(h, _)| h.clone());
        let mut most = 0f32;
        // The widest name is among the longest: those are shaped, not all
        // of a folder of thousands, whose first draw took a tenth of a
        // second to shape every name.
        let mut rows = self.picker_rows(cx);
        if rows.len() > FIT_SHAPED {
            rows.sort_by_cached_key(|r| std::cmp::Reverse(r.depth * 4 + folder_title(&r.path, home.as_deref()).chars().count()));
            rows.truncate(FIT_SHAPED);
        }
        for r in &rows {
            let text = folder_title(&r.path, home.as_deref());
            let run = TextRun { len: text.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            let w = f32::from(window.text_system().shape_line(text.into(), px(13.), &[run], None).width);
            most = most.max(STEP * r.depth as f32 + TWIST_W + ICON_W + ICON_GAP + w + 10.);
        }
        self.picker.name_fit = Some((key, most));
        most
    }

    /// A column's edge held and moved: the column as wide as the pointer
    /// makes it, between its least and its most.
    fn picker_col_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((ix, x0, w0)) = self.picker.col_drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.picker_col_let_go(cx);
            return;
        }
        let w = w0 + f32::from(e.position.x) - x0;
        let c = &mut self.picker.cols;
        match ix {
            0 => c.name = Some(w.clamp(NAME_MIN, NAME_MOST)),
            1 => c.size = w.clamp(SIZE_MIN, COL_MOST),
            _ => c.date = w.clamp(DATE_MIN, COL_MOST),
        }
        cx.notify();
    }

    fn picker_col_let_go(&mut self, cx: &mut Context<Self>) {
        if self.picker.col_drag.take().is_some() {
            self.save_ui(true);
            cx.notify();
        }
    }

    /// A column back as it was: Name fitting the names, the others at
    /// their default.
    fn picker_col_reset(&mut self, ix: usize, cx: &mut Context<Self>) {
        let c = &mut self.picker.cols;
        match ix {
            0 => c.name = None,
            1 => c.size = SIZE_W,
            _ => c.date = DATE_W,
        }
        self.picker.col_drag = None;
        self.save_ui(true);
        cx.notify();
    }

    /// The width of a column at this draw.
    fn picker_col_w(&self, ix: usize) -> f32 {
        match ix {
            0 => self.picker.name_now,
            1 => self.picker.cols.size,
            _ => self.picker.cols.date,
        }
    }

    /// The places of the computer showing: as the person made them, else
    /// as they are to begin with.
    fn picker_places(&self) -> Vec<String> {
        self.picker.places.get(self.picker.place.as_deref().unwrap_or("")).cloned().unwrap_or_else(|| self.picker_places_own())
    }

    /// The places a computer begins with: its home, the Documents in it,
    /// and on a Mac its iCloud Drive, which is nowhere a person would
    /// look for it on the disk.
    fn picker_places_own(&self) -> Vec<String> {
        let p = &self.picker;
        let Some((home, names)) = p.homes.get(&p.place) else { return Vec::new() };
        let documents = names.iter().any(|n| n == "Documents").then(|| join(home, "Documents"));
        std::iter::once(home.clone()).chain(documents).chain(p.cloud.clone().filter(|_| p.place.is_none())).collect()
    }

    /// Whether the person has made any computer's places their own.
    pub(super) fn picker_places_made(&self) -> bool {
        !self.picker.places.is_empty()
    }

    /// Every computer's places as they are to begin with (Settings,
    /// Files).
    pub(super) fn picker_places_reset(&mut self, cx: &mut Context<Self>) {
        let old = self.picker_places();
        self.picker.places.clear();
        self.picker_places_moved(old, cx);
    }

    /// Places as they are to be, kept, each change in motion: one that
    /// comes grows in, one that goes shrinks away where it stood, and
    /// one moved slides from where it was.
    fn picker_places_set(&mut self, list: Vec<String>, cx: &mut Context<Self>) {
        let old = self.picker_places();
        if old == list {
            return;
        }
        let key = self.picker.place.clone().unwrap_or_default();
        // Back as they began, they are the computer's again.
        if list == self.picker_places_own() {
            self.picker.places.remove(&key);
        } else {
            self.picker.places.insert(key, list);
        }
        self.picker_places_moved(old, cx);
    }

    /// The places of the computer showing go from what they were to what
    /// they are, in motion, and are kept.
    fn picker_places_moved(&mut self, old: Vec<String>, cx: &mut Context<Self>) {
        let list = self.picker_places();
        let key = self.picker.place.clone().unwrap_or_default();
        let now = Instant::now();
        let p = &mut self.picker;
        p.places_serial += 1;
        let serial = p.places_serial;
        let same: bool = old.len() == list.len() && old.iter().all(|o| list.contains(o));
        for path in list.iter().filter(|x| !old.contains(x)) {
            p.places_coming.insert(path.clone(), (now, serial));
        }
        for (ix, path) in old.iter().enumerate().filter(|(_, x)| !list.contains(x)) {
            p.places_gone.push((key.clone(), path.clone(), ix, now));
        }
        if same {
            for (to, path) in list.iter().enumerate() {
                if let Some(from) = old.iter().position(|o| o == path).filter(|from| *from != to) {
                    p.places_slide.insert(path.clone(), (from as f32 - to as f32, now, serial));
                }
            }
        }
        self.save_ui(true);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLD_ANIM + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                let p = &mut this.picker;
                p.places_coming.retain(|_, (at, _)| at.elapsed() < FOLD_ANIM);
                p.places_gone.retain(|(_, _, _, at)| at.elapsed() < FOLD_ANIM);
                p.places_slide.retain(|_, (_, at, _)| at.elapsed() < FOLD_ANIM);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A folder put in Places before `before` (at the end with none), or
    /// a place moved there.
    fn picker_place_put(&mut self, path: String, before: Option<String>, cx: &mut Context<Self>) {
        let mut list = self.picker_places();
        list.retain(|x| *x != path);
        let at = before.and_then(|b| list.iter().position(|x| *x == b)).unwrap_or(list.len());
        list.insert(at, path);
        self.picker_places_set(list, cx);
    }

    /// Which of these rows are folders.
    fn picker_folders_of(&self, paths: &[String], cx: &App) -> Vec<String> {
        self.picker_rows(cx).into_iter().filter(|r| r.entry.dir && paths.contains(&r.path)).map(|r| r.path).collect()
    }

    fn picker_place_remove(&mut self, path: &str, cx: &mut Context<Self>) {
        let list = self.picker_places().into_iter().filter(|x| x != path).collect();
        self.picker_places_set(list, cx);
    }

    /// The sidebar: the computer showing, as the main window's sidebar
    /// shows it at its foot, a button that lists the others; then the
    /// projects worked in last on it, and its places.
    fn picker_side(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let here = p.path.clone();
        let home = p.homes.get(&p.place).map(|(h, _)| h.clone());
        let row = |id: SharedString, icon: AnyElement, name: String, on: bool, group: SharedString| {
            h_flex()
                .id(id)
                .h(px(PLACE_H))
                .px(px(SWITCH_IN))
                .gap(px(8.))
                .items_center()
                .cursor_pointer()
                .relative()
                .group(group.clone())
                .child(crate::look::row_plate(6., (false, false)).map(|d| if on { d.bg(theme.sidebar_accent) } else { d.group_hover(group, |s| s.bg(theme.sidebar_accent.opacity(0.5))) }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if on { theme.foreground } else { theme.sidebar_foreground }).child(name))
        };
        let accent = theme.primary;
        let line_icon = |path: &'static str| Icon::default().path(path).with_size(px(15.)).text_color(accent).into_any_element();
        let mut side = v_flex().pb(px(12.)).child(self.picker_switch(cx)).child(self.picker_places_block(&here, home.as_deref(), cx));
        let pinned = self.picker_places();
        // Recent leaves out what is pinned: a folder is shown once, under
        // Pinned. One just pinned shrinks away here as it grows in there,
        // and one just let go grows back in.
        let key = p.place.clone().unwrap_or_default();
        let mut recent: Vec<(String, Option<bool>)> = Vec::new();
        for cwd in self.home_projects_on(p.place.as_deref()) {
            let path = emaki_core::remote::split(&cwd).map(|(_, p)| p.to_string()).unwrap_or_else(|| cwd.clone());
            if pinned.contains(&path) {
                if p.places_coming.get(&path).is_some_and(|(at, _)| at.elapsed() < FOLD_ANIM) {
                    recent.push((path, Some(false)));
                }
            } else if p.places_gone.iter().any(|(k, x, _, at)| *k == key && *x == path && at.elapsed() < FOLD_ANIM) {
                recent.push((path, Some(true)));
            } else {
                recent.push((path, None));
            }
        }
        let any = recent.iter().any(|(_, m)| *m != Some(false));
        let head_moving = self.presence(&format!("picker-recent-head-{key}"), any, cx);
        if any || head_moving.is_some() {
            // As tall as Pinned's head, whose pin button sets its height.
            let head = h_flex().h(px(RECENT_HEAD_H)).px(px(SWITCH_IN)).pt(px(14.)).pb(px(3.)).items_center().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t(phrase("Recent")));
            let wrap = div().overflow_hidden().flex_shrink_0().child(head);
            side = side.child(match head_moving {
                Some((coming, serial)) => wrap
                    .with_animation(ElementId::Name(format!("picker-recent-head-{serial}").into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), move |d, t| {
                        let t = if coming { t } else { 1. - t };
                        d.h(px(RECENT_HEAD_H * t)).opacity(t)
                    })
                    .into_any_element(),
                None => wrap.into_any_element(),
            });
        }
        for (path, motion) in recent {
            let on = motion.is_none() && path == here;
            let (place, to) = (p.place.clone(), path.clone());
            let group = SharedString::from(format!("picker-recent-g-{path}"));
            let pin = self.picker_pin(SharedString::from(format!("picker-recent-pin-{path}")), path.clone(), motion == Some(false), group.clone(), cx);
            let row = row(format!("picker-recent-{path}").into(), line_icon("icons/folder.svg"), folder_name(&path), on, group).child(pin).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), to.clone(), true, cx)));
            let wrap = div().overflow_hidden().flex_shrink_0().child(row);
            // Off its own clock on a box with no id, so the row and its pin
            // keep their ids as it comes to rest (`docs/design.md`, A motion
            // keeps no id).
            side = side.child(match motion {
                Some(coming) => {
                    let at = if coming {
                        p.places_gone.iter().find(|(k, x, _, _)| *k == key && *x == path).map(|(_, _, _, at)| *at)
                    } else {
                        p.places_coming.get(&path).map(|(at, _)| *at)
                    };
                    let t = Self::amount_of(coming, at.map(|at| crate::workbench::run(at, FOLD_ANIM).0).unwrap_or(1.));
                    wrap.h(px(PLACE_H * t)).opacity(t).child(crate::workbench::next_frame()).into_any_element()
                }
                None => wrap.into_any_element(),
            });
        }
        let top = if cfg!(target_os = "macos") { BAR_H - 8. } else { 8. };
        Self::drag_region(
            v_flex().w(SIDE_W).h_full().flex_shrink_0().pt(px(top)).bg(if theme.mode.is_dark() { theme.sidebar } else { theme.muted.opacity(0.5) }).border_r_1().border_color(theme.border),
            cx,
        )
        // A folder let go anywhere under the computer goes at the end of
        // Places, as on their own head; on a place, before it.
        .child(
            div()
                .id("picker-side")
                .flex_1()
                .min_h_0()
                .px(px(10.))
                .overflow_y_scroll()
                .on_drop(cx.listener(|this, d: &DragPlace, _, cx| this.picker_place_put(d.path.clone(), None, cx)))
                .on_drop(cx.listener(|this, d: &DragItems, _, cx| {
                    for dir in this.picker_folders_of(&d.paths, cx) {
                        this.picker_place_put(dir, None, cx);
                    }
                }))
                .child(side),
        )
        .into_any_element()
    }

    /// The computer showing, drawn as the main window's sidebar draws it
    /// at its foot: on a card, its icon in its link's color, its name and
    /// the sign of a list, which lists the computers there are. Where
    /// only this computer can be asked for, the card alone.
    fn picker_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let (icon, _, tint) = self.place_look(p.place.as_deref(), &theme);
        let name = self.side_places().into_iter().find(|(q, _)| *q == p.place).map(|(_, n)| n).unwrap_or_default();
        let many = p.purpose.remote_ok() && !emaki_core::remote::remotes().is_empty();
        let card = if theme.mode.is_dark() { theme.background.opacity(0.55) } else { theme.background };
        h_flex()
            .id("picker-switch")
            .h(px(SWITCH_H))
            .px(px(SWITCH_IN - 1.))
            .gap(px(8.))
            .items_center()
            .rounded(px(9.))
            .border_1()
            .border_color(theme.border)
            .bg(card)
            .relative()
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(many, |d| {
                d.cursor_pointer()
                    .group("picker-switch")
                    .child(crate::look::row_plate(7., (false, false)).inset_0().map(|d| if p.computers { d.bg(theme.sidebar_accent) } else { d.group_hover("picker-switch", |s| s.bg(theme.sidebar_accent.opacity(0.5))) }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.picker.computers = !this.picker.computers;
                        this.picker.crumbs = false;
                        cx.notify();
                    }))
            })
            .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(Icon::default().path(icon).with_size(px(15.)).text_color(tint.unwrap_or(theme.primary))))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .when(many, |d| d.child(Icon::default().path("icons/chevrons-up-down.svg").with_size(px(13.)).flex_shrink_0().text_color(theme.muted_foreground)))
            .into_any_element()
    }

    /// The computers there are, under the switcher, the one showing
    /// ticked: a press opens one where the panel last left it. Over
    /// everything, it takes every press while open, and a press off it
    /// only shuts it.
    fn picker_computers(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let moving = self.presence("picker-computers", p.computers, cx);
        if !p.computers && moving.is_none() {
            return None;
        }
        let mut menu = v_flex().w(px(260.)).p(px(5.)).rounded(px(10.)).bg(theme.popover).border_1().border_color(theme.border).shadow(float_shadow(&theme)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (place, name) in self.side_places().into_iter().filter(|(q, _)| q.as_deref() != Some(ADD_PLACE)) {
            let (icon, _, tint) = self.place_look(place.as_deref(), &theme);
            let on = place == p.place;
            let to = place.clone();
            menu = menu.child(
                h_flex()
                    .id(SharedString::from(format!("picker-computer-{}", place.as_deref().unwrap_or("local"))))
                    .h(px(28.))
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.primary).text_color(theme.primary_foreground))
                    .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(Icon::default().path(icon).with_size(px(15.)).when_some(tint, |i, c| i.text_color(c))))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().w(px(12.)).flex().flex_shrink_0().justify_center().when(on, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(12.)))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picker.computers = false;
                        if this.picker.place != to {
                            let start = this.picker.last.get(&(this.picker.purpose, to.clone())).cloned().unwrap_or_default();
                            this.picker_go(to.clone(), start, true, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        let top = if cfg!(target_os = "macos") { BAR_H - 8. } else { 8. } + SWITCH_H + 4.;
        let t = moving.map(|(coming, _)| Self::amount_of(coming, self.progress("picker-computers"))).unwrap_or(1.);
        // Flush with the switcher, its icons and names in the switcher's
        // columns (`SWITCH_IN`).
        let menu = div().absolute().left(px(10.)).top(px(top)).child(menu).opacity(t).mt(px(-4. * (1. - t))).children(moving.map(|_| crate::workbench::next_frame()));
        Some(
            div()
                .id("picker-computers-over")
                .absolute()
                .inset_0()
                .when(p.computers, |d| {
                    d.occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.picker.computers = false;
                            cx.notify();
                        }),
                    )
                })
                .child(menu)
                .into_any_element(),
        )
    }

    /// Places: the person's own, each a row that goes there. A folder
    /// dragged from the list onto them is one more, where it is let go;
    /// a place dragged onto another moves there; the plus at the head
    /// adds the folder showing, and a place's cross takes it away.
    fn picker_places_block(&self, here: &str, home: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let accent = theme.primary;
        let list = self.picker_places();
        let key = p.place.clone().unwrap_or_default();
        let ready = matches!(p.read, Read::Ready(_)) && !here.is_empty();
        let can_add = ready && !list.iter().any(|x| x == here);
        let head = h_flex()
            .id("picker-places-head")
            .px(px(SWITCH_IN))
            .pt(px(14.))
            .pb(px(3.))
            .items_center()
            .group("picker-places-head")
            .child(div().flex_1().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Pinned")))
            .when(can_add, |d| {
                let path = here.to_string();
                d.child(
                    div()
                        .id("picker-place-add")
                        .size(px(16.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(theme.muted_foreground)
                        .opacity(0.)
                        .group_hover("picker-places-head", |s| s.opacity(1.))
                        .hover(|s| s.bg(theme.sidebar_accent).text_color(theme.foreground))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .managed_tooltip(|window, cx| crate::workbench::tip(t("Pin"), window, cx))
                        .on_click(cx.listener(move |this, _, _, cx| this.picker_place_put(path.clone(), None, cx)))
                        .child(Icon::default().path("icons/pin.svg").with_size(px(12.))),
                )
            });
        // The rows, with those going drawn where they stood.
        let mut rows: Vec<(String, bool)> = list.iter().map(|x| (x.clone(), false)).collect();
        for (k, path, ix, at) in &p.places_gone {
            if *k == key && at.elapsed() < FOLD_ANIM && !list.contains(path) {
                rows.insert((*ix).min(rows.len()), (path.clone(), true));
            }
        }
        let mut block = v_flex().child(head);
        for (path, going) in rows {
            let name = folder_title(&path, home);
            let icon = Icon::default().path(place_icon(&path, home)).with_size(px(15.)).text_color(accent);
            let on = !going && path == here;
            let group = SharedString::from(format!("picker-place-{path}"));
            let mut row = h_flex()
                .id(SharedString::from(format!("picker-place-row-{path}")))
                .h(px(PLACE_H))
                .px(px(SWITCH_IN))
                .gap(px(8.))
                .items_center()
                .relative()
                .group(group.clone())
                .child(crate::look::row_plate(6., (false, false)).map(|d| if on { d.bg(theme.sidebar_accent) } else { d.group_hover(group.clone(), |s| s.bg(theme.sidebar_accent.opacity(0.5))) }))
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if on { theme.foreground } else { theme.sidebar_foreground }).child(name.clone()));
            if !going {
                let (go, gone, onto, dragged) = (path.clone(), path.clone(), path.clone(), path.clone());
                let place = p.place.clone();
                row = row
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), go.clone(), true, cx)))
                    .on_drag(DragPlace { path: dragged }, move |_, _, _, cx| cx.new(|_| TabGhost(name.clone())))
                    .drag_over::<DragPlace>(move |s, _, _, _| s.border_t_2().border_color(accent))
                    .drag_over::<DragItems>(move |s, _, _, _| s.border_t_2().border_color(accent))
                    .on_drop(cx.listener(move |this, d: &DragPlace, _, cx| {
                        cx.stop_propagation();
                        if d.path != onto {
                            this.picker_place_put(d.path.clone(), Some(onto.clone()), cx);
                        }
                    }))
                    .on_drop({
                        let onto = path.clone();
                        cx.listener(move |this, d: &DragItems, _, cx| {
                            cx.stop_propagation();
                            for dir in this.picker_folders_of(&d.paths, cx) {
                                this.picker_place_put(dir, Some(onto.clone()), cx);
                            }
                        })
                    })
                    .child(self.picker_pin(SharedString::from(format!("picker-place-pin-{path}")), gone, true, group.clone(), cx));
            }
            // In motion: growing in, shrinking away, or sliding from where
            // it stood.
            let coming = p.places_coming.get(&path).copied().filter(|(at, _)| !going && at.elapsed() < FOLD_ANIM);
            let slide = p.places_slide.get(&path).copied().filter(|(_, at, _)| !going && at.elapsed() < FOLD_ANIM);
            let wrap = div().overflow_hidden().flex_shrink_0().child(row);
            block = block.child(if going {
                let serial = p.places_gone.iter().position(|(_, x, _, _)| *x == path).unwrap_or(0);
                wrap.with_animation(ElementId::Name(format!("picker-place-out-{path}-{serial}").into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), |d, t| d.h(px(PLACE_H * (1. - t))).opacity(1. - t)).into_any_element()
            // Coming and sliding, off their own clocks on the box with no id,
            // so the row and its pin keep their ids as they come to rest
            // (`docs/design.md`, A motion keeps no id).
            } else if let Some((at, _)) = coming {
                let t = crate::workbench::run(at, FOLD_ANIM).0;
                wrap.h(px(PLACE_H * t)).opacity(t).child(crate::workbench::next_frame()).into_any_element()
            } else if let Some((rows, at, _)) = slide {
                let t = crate::workbench::run(at, FOLD_ANIM).0;
                wrap.overflow_hidden().relative().top(px(rows * PLACE_H * (1. - t))).child(crate::workbench::next_frame()).into_any_element()
            } else {
                wrap.into_any_element()
            });
        }
        let tint = accent.opacity(0.08);
        div()
            .id("picker-places")
            .rounded(px(8.))
            .pb(px(4.))
            .drag_over::<DragPlace>(move |s, _, _, _| s.bg(tint))
            .drag_over::<DragItems>(move |s, _, _, _| s.bg(tint))
            .child(block)
            .into_any_element()
    }

    /// A folder's pin in the sidebar, as a project's in the main sidebar:
    /// a pinned one wears it filled at all times, another shows it under
    /// the pointer on its row (`group`); a press pins or lets go.
    fn picker_pin(&self, id: SharedString, path: String, is_pinned: bool, group: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .id(id)
            .size(px(18.))
            .flex_shrink_0()
            .rounded(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .when(!is_pinned, |d| d.opacity(0.).group_hover(group, |s| s.opacity(1.)))
            .text_color(theme.muted_foreground)
            .hover(|s| s.bg(if theme.mode.is_dark() { theme.border } else { theme.foreground.opacity(0.14) }).text_color(theme.foreground))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .managed_tooltip(move |window, cx| crate::workbench::tip(if is_pinned { t("Unpin") } else { t("Pin") }, window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                cx.stop_propagation();
                if is_pinned {
                    this.picker_place_remove(&path, cx);
                } else {
                    this.picker_place_put(path.clone(), None, cx);
                }
            }))
            .child(Icon::default().path(if is_pinned { "icons/pin-filled.svg" } else { "icons/pin.svg" }).with_size(px(13.)))
            .into_any_element()
    }

    /// The top: back and forward as one control, the folder showing as a
    /// button that lists the folders it is in, and the search.
    fn picker_top(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let p = &self.picker;
        let ground = theme.foreground.opacity(if dark { 0.07 } else { 0.055 });
        let lit = theme.foreground.opacity(if dark { 0.12 } else { 0.1 });
        // Each half rounds its own outer corners: the control's clip is
        // square, so a hover fill would show square in its round ends.
        let arrow = |id: &'static str, icon: &'static str, on: bool, left: bool| {
            div()
                .id(id)
                .w(px(30.))
                .h_full()
                .when(left, |d| d.rounded_l(px(7.)))
                .when(!left, |d| d.rounded_r(px(7.)))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.foreground)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!on, |d| d.opacity(0.3))
                .when(on, |d| d.cursor_pointer().hover(move |s| s.bg(lit)))
                .child(Icon::default().path(icon).with_size(px(15.)))
        };
        let nav = h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .rounded(px(7.))
            .overflow_hidden()
            .bg(ground)
            .items_center()
            .child(arrow("picker-back", "icons/chevron-left.svg", !p.back.is_empty(), true).on_click(cx.listener(|this, _, _, cx| this.picker_step(false, cx))))
            .child(div().w(px(1.)).h(px(14.)).bg(theme.foreground.opacity(0.14)))
            .child(arrow("picker-ahead", "icons/chevron-right.svg", !p.ahead.is_empty(), false).on_click(cx.listener(|this, _, _, cx| this.picker_step(true, cx))));
        let name = if p.path.is_empty() { String::new() } else { step_name(&p.path) };
        let folder = div()
            .id("picker-folder")
            .relative()
            .h(px(28.))
            .max_w(px(CRUMBS_W))
            .min_w_0()
            .px(px(FOLDER_IN))
            .gap(px(7.))
            .flex()
            .items_center()
            .rounded(px(7.))
            .cursor_pointer()
            .when(p.crumbs, |d| d.bg(lit))
            .hover(move |s| s.bg(ground))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.picker.crumbs = !this.picker.crumbs && !this.picker.path.is_empty();
                this.picker.computers = false;
                cx.notify();
            }))
            .child(img(crate::file_icons::path(&name, true, false, dark)).size(px(16.)).flex_shrink_0())
            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .child(Icon::default().path("icons/chevrons-up-down.svg").with_size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground))
            .child({
                let at = p.folder_at.clone();
                canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
            });
        let search = p.search.as_ref().map(|s| {
            h_flex()
                .id("picker-search")
                .track_focus(&s.read(cx).focus_handle(cx))
                .w(px(180.))
                .min_w(px(96.))
                .flex_shrink(1.)
                .h(px(28.))
                .px(px(8.))
                .gap(px(5.))
                .items_center()
                .rounded(px(7.))
                .bg(ground)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Icon::default().path("icons/search.svg").with_size(px(13.)).text_color(theme.muted_foreground))
                .child(div().flex_1().min_w_0().child(Input::new(s).appearance(false).bordered(false).px_0()))
        });
        Self::drag_region(h_flex().h(px(BAR_H)).flex_shrink_0().px(px(14.)).gap(px(10.)).items_center(), cx)
            .child(nav)
            .child(div().flex_1().min_w_0().flex().justify_center().child(folder))
            .child(self.picker_views(cx))
            .children(search)
            .into_any_element()
    }

    /// The folders the one showing is in, from it up to the top, then the
    /// computer, which goes to its home: under the folder's button, over
    /// everything, gone at a press anywhere else.
    fn picker_crumbs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let p = &self.picker;
        let moving = self.presence("picker-crumbs", p.crumbs, cx);
        if !p.crumbs && moving.is_none() {
            return None;
        }
        let dark = theme.mode.is_dark();
        let mut steps: Vec<String> = Vec::new();
        let mut at = Some(p.path.clone()).filter(|s| !s.is_empty());
        while let Some(path) = at {
            at = parent_of(&path);
            steps.push(path);
        }
        let item = |id: SharedString, icon: AnyElement, name: String, on: bool| {
            h_flex()
                .id(id)
                .h(px(26.))
                .px(px(8.))
                .gap(px(7.))
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(theme.primary).text_color(theme.primary_foreground))
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().child(name))
                // The tick at the row's end, as the computers' list has
                // it: before the icon it pushed the list out past its
                // button's left edge to line the icons up.
                .child(div().w(px(12.)).flex().flex_shrink_0().justify_center().when(on, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(12.)))))
        };
        let mut menu = v_flex().w(px(CRUMBS_W)).p(px(5.)).rounded(px(10.)).bg(theme.popover).border_1().border_color(theme.border).shadow(float_shadow(&theme)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (ix, path) in steps.into_iter().enumerate() {
            let name = step_name(&path);
            let icon = img(crate::file_icons::path(&name, true, false, dark)).size(px(16.)).into_any_element();
            let place = p.place.clone();
            menu = menu.child(item(format!("picker-crumb-{ix}").into(), icon, name, ix == 0).on_click(cx.listener(move |this, _, _, cx| {
                if this.picker.path != path {
                    this.picker_go(place.clone(), path.clone(), true, cx);
                } else {
                    this.picker.crumbs = false;
                    cx.notify();
                }
            })));
        }
        let (icon, _, tint) = self.place_look(p.place.as_deref(), &theme);
        let computer = self.side_places().into_iter().find(|(q, _)| *q == p.place).map(|(_, n)| n).unwrap_or_default();
        let place = p.place.clone();
        menu = menu.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme.border)).child(
            item("picker-crumb-computer".into(), Icon::default().path(icon).with_size(px(15.)).when_some(tint, |i, c| i.text_color(c)).into_any_element(), computer, false).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), String::new(), true, cx))),
        );
        let t = moving.map(|(coming, _)| Self::amount_of(coming, self.progress("picker-crumbs"))).unwrap_or(1.);
        // Under the folder's button, flush with its left edge, as the
        // computers' list is under theirs, and kept inside the pane.
        let (x, y) = match p.folder_at.get() {
            // Flush with the button, its icons and names in the button's
            // columns (`FOLDER_IN`).
            Some(b) => (f32::from(b.left()) - f32::from(SIDE_W), f32::from(b.bottom()) + 4.),
            None => (14., BAR_H - 8.),
        };
        let x = x.min(p.pane_w - CRUMBS_W - 8.).max(8.);
        let menu = div().absolute().left(px(x)).top(px(y)).child(menu).opacity(t).mt(px(-4. * (1. - t))).children(moving.map(|_| crate::workbench::next_frame()));
        Some(
            div()
                .id("picker-crumbs-over")
                .absolute()
                .inset_0()
                // Every press is its own while it is open: one off it only
                // shuts it, the folder's button too, which would open it
                // again.
                .when(p.crumbs, |d| {
                    d.occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.picker.crumbs = false;
                            cx.notify();
                        }),
                    )
                })
                .child(menu)
                .into_any_element(),
        )
    }

    /// The list: its columns named, then its rows, on alternate grounds
    /// down to its foot, as a Mac's list has them.
    fn picker_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        // A column's edge: the line between two names, which a drag moves
        // and a double press puts back, the column's own default.
        let held = self.picker.col_drag.map(|(ix, _, _)| ix);
        let line = theme.border;
        let lit = theme.primary.opacity(0.6);
        let grip = |ix: usize| {
            div()
                .id(("picker-grip", ix))
                .w(px(COL_GAP))
                .h(px(HEAD_H))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .group("picker-grip")
                .child(div().w(px(1.)).h(px(14.)).bg(if held == Some(ix) { lit } else { line }).group_hover("picker-grip", move |s| s.bg(lit)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            this.picker_col_reset(ix, cx);
                        } else {
                            this.picker.col_drag = Some((ix, f32::from(ev.position.x), this.picker_col_w(ix)));
                            cx.notify();
                        }
                    }),
                )
        };
        // A column's name: a double press on it puts it back too.
        let cell = |ix: usize, el: Div| {
            el.id(("picker-col", ix)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.picker_col_reset(ix, cx);
                    }
                }),
            )
        };
        let head = h_flex()
            .h(px(HEAD_H))
            .flex_shrink_0()
            .mx(px(LIST_X))
            .px(px(CELL_X))
            .items_center()
            .overflow_hidden()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(cell(0, div().w(px(self.picker.name_now)).flex_shrink_0().min_w_0().pl(px(TWIST_W)).truncate().child(t("Name"))))
            .child(grip(0))
            .child(cell(1, div().w(px(self.picker.cols.size)).flex_shrink_0().flex().justify_end().overflow_hidden().child(t("Size"))))
            .child(grip(1))
            .child(cell(2, div().w(px(self.picker.cols.date)).flex_shrink_0().truncate().child(t("Date Modified"))))
            .child(grip(2))
            .child(div().flex_1());
        let body: AnyElement = match &self.picker.read {
            Read::Asking | Read::Failed(_) => self.picker_waiting(cx).unwrap_or_else(|| div().into_any_element()),
            Read::Ready(listing) => {
                let listing = listing.clone();
                let searching = self.picker.search.as_ref().is_some_and(|s| !s.read(cx).value().trim().is_empty());
                let flat = self.picker_rows(cx);
                let mut rows = v_flex();
                if let Some(input) = self.picker.naming.clone() {
                    rows = rows.child(self.picker_naming_row(&input, cx));
                }
                // At rest the rows are the flat list's, and only those in
                // sight are built, with room for the rest above and below
                // (`docs/optimize.md`): a folder of 3,000 built each row at
                // every draw. While a folder opens or shuts, or a row comes
                // or goes, the tree is built whole, each row where the
                // motion has it.
                let p = &self.picker;
                let moving = !searching && (p.folds.values().any(|(_, at, _)| at.elapsed() < FOLDER_ANIM) || p.rows_coming.values().any(|at| at.elapsed() < FOLDER_ANIM) || p.rows_gone.iter().any(|(_, _, _, at)| at.elapsed() < FOLDER_ANIM));
                if moving {
                    rows = rows.children(self.picker_level(&listing.path, &listing.entries, 0, &flat, cx));
                } else {
                    let len = flat.len();
                    let lead = if p.naming.is_some() { ROW_H } else { 0. };
                    let at = (-f32::from(p.scroll.offset().y) - lead).max(0.);
                    let room = f32::from(p.scroll.bounds().size.height);
                    let room = if room > 0. { room } else { 1200. };
                    let first = ((at / ROW_H).floor() as usize).saturating_sub(1).min(len);
                    let last = (((at + room) / ROW_H).ceil() as usize + 1).clamp(first, len);
                    if first > 0 {
                        rows = rows.child(div().h(px(first as f32 * ROW_H)).flex_shrink_0());
                    }
                    for r in &flat[first..last] {
                        rows = rows.child(self.picker_row(r, &flat, cx));
                    }
                    if last < len {
                        rows = rows.child(div().h(px((len - last) as f32 * ROW_H)).flex_shrink_0());
                    }
                }
                let stripe = theme.foreground.opacity(if dark { 0.03 } else { 0.035 });
                let stripes = canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let mut y = bounds.top() + px(ROW_H);
                        while y < bounds.bottom() {
                            window.paint_quad(fill(Bounds::new(point(bounds.left(), y), size(bounds.size.width, px(ROW_H))), stripe).corner_radii(px(6.)));
                            y += px(ROW_H * 2.);
                        }
                    },
                )
                .absolute()
                .inset_0();
                let content = v_flex()
                    .id(SharedString::from(format!("picker-content-{}", self.picker.serial)))
                    .relative()
                    .min_h_full()
                    .mx(px(LIST_X))
                    .child(stripes)
                    .child(rows)
                    // A press off the rows lets the chosen go, a right press
                    // there is the folder's menu, and what is let go there
                    // goes into the folder showing. A row's own press comes
                    // first, and these let it be.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            if std::mem::take(&mut this.picker.row_pressed) {
                                return;
                            }
                            if let Some(f) = this.picker.focus.clone() {
                                window.focus(&f, cx);
                            }
                            if !this.picker.chosen.is_empty() {
                                this.picker.chosen.clear();
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            if std::mem::take(&mut this.picker.row_pressed) {
                                return;
                            }
                            this.picker.chosen.clear();
                            this.picker.crumbs = false;
                            this.picker.menu = Some((ev.position, Vec::new()));
                            cx.notify();
                        }),
                    )
                    .on_drop(cx.listener(|this, d: &DragItems, window, cx| {
                        let dir = this.picker.path.clone();
                        this.picker_move(d.paths.clone(), dir, window.modifiers().alt, cx);
                    }))
                    .on_drop(cx.listener(|this, d: &ExternalPaths, _, cx| {
                        let dir = this.picker.path.clone();
                        this.picker_copy_in(d.paths(), dir, cx);
                    }))
                    .with_animation(ElementId::Name(format!("picker-fade-{}-list", self.picker.serial).into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t));
                let ground = theme.background;
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("picker-scroll").size_full().overflow_y_scroll().track_scroll(&self.picker.scroll).child(content))
                    .child(crate::look::edge_fade(&self.picker.scroll, ground, true))
                    .child(crate::look::edge_fade(&self.picker.scroll, ground, false))
                    .vertical_scrollbar(&self.picker.scroll)
                    .into_any_element()
            }
        };
        v_flex().flex_1().min_h_0().child(head).child(div().h(px(1.)).flex_shrink_0().bg(theme.border.opacity(0.7))).child(body).into_any_element()
    }

    /// Where the folder is not read: while a remote's is asked for, it
    /// says so; one that could not be read says why.
    fn picker_waiting(&self, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        match &self.picker.read {
            Read::Asking => {
                let words: SharedString = match &self.picker.place {
                    Some(id) => tf("Asking {remote}…", &[("remote", &emaki_core::remote::find(id).map(|d| d.name).unwrap_or_else(|| id.clone()))]).into(),
                    None => SharedString::default(),
                };
                Some(div().flex_1().flex().items_center().justify_center().text_color(theme.muted_foreground).child(words).into_any_element())
            }
            Read::Failed(e) => Some(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .px(px(40.))
                    .child(Icon::default().path("icons/folder-off.svg").with_size(px(26.)).text_color(theme.muted_foreground.opacity(0.7)))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(t("The folders could not be read")))
                    .child(div().text_size(px(12.)).text_color(theme.muted_foreground).text_center().child(e.clone()))
                    .into_any_element(),
            ),
            Read::Ready(_) => None,
        }
    }

    /// The rows of one folder at one depth, a folder opened in place
    /// followed by its own in a box that opens to their height and shuts
    /// from it; a row just come grows in, and one just gone shrinks away
    /// where it stood.
    fn picker_level(&self, dir: &str, entries: &[Entry], depth: usize, flat: &[Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        // Those gone stand where they stood, past the rows left at most.
        let len = entries.iter().filter(|e| shown(e, self.picker.hide)).count();
        let gone: Vec<(usize, Row, u64)> = self
            .picker
            .rows_gone
            .iter()
            .enumerate()
            .filter(|(_, (d, _, r, at))| d == dir && r.depth == depth && at.elapsed() < FOLDER_ANIM)
            .map(|(n, (_, ix, r, _))| ((*ix).min(len), r.clone(), n as u64))
            .collect();
        let ghost = |out: &mut Vec<AnyElement>, at: usize, this: &Self, cx: &mut Context<Self>| {
            for (_, r, n) in gone.iter().filter(|(ix, _, _)| *ix == at) {
                let row = this.picker_row(r, &[], cx);
                out.push(div().overflow_hidden().flex_shrink_0().child(row).with_animation(ElementId::Name(format!("picker-row-out-{}-{n}", r.path).into()), Animation::new(FOLDER_ANIM).with_easing(ease_out_quint()), |d, t| d.h(px(ROW_H * (1. - t))).opacity(1. - t)).into_any_element());
            }
        };
        let mut at = 0usize;
        for e in entries.iter().filter(|e| shown(e, self.picker.hide)) {
            ghost(&mut out, at, self, cx);
            at += 1;
            let path = join(dir, &e.name);
            let row = self.picker_row(&Row { path: path.clone(), entry: e.clone(), depth }, flat, cx);
            out.push(match self.picker.rows_coming.get(&path).filter(|t| t.elapsed() < FOLDER_ANIM) {
                // Off its own clock on a box with no id, so the row keeps its
                // id as it comes to rest (`docs/design.md`, A motion keeps no id).
                Some(at) => {
                    let t = crate::workbench::run(*at, FOLDER_ANIM).0;
                    div().overflow_hidden().flex_shrink_0().h(px(ROW_H * t)).opacity(t).child(row).child(crate::workbench::next_frame()).into_any_element()
                }
                None => row,
            });
            if !e.dir {
                continue;
            }
            let open = self.picker.open.contains(&path);
            let fold = self.picker.folds.get(&path).copied().filter(|(_, at, _)| at.elapsed() < FOLDER_ANIM);
            if !open && fold.is_none() {
                continue;
            }
            let Some(Read::Ready(l)) = self.picker.kids.get(&path) else { continue };
            let l = l.clone();
            let inner = self.picker_level(&path, &l.entries, depth + 1, flat, cx);
            let n = count_rows(self, &path, &l.entries) as f32;
            let body = v_flex().overflow_hidden().children(inner);
            out.push(match fold {
                Some((opening, at, _)) => {
                    let t = Self::amount_of(opening, crate::workbench::run(at, FOLDER_ANIM).0);
                    body.h(px(n * ROW_H * t)).opacity(t).child(crate::workbench::next_frame()).into_any_element()
                }
                None => body.into_any_element(),
            });
        }
        ghost(&mut out, len, self, cx);
        out
    }

    /// One row: the arrow of a folder, its icon and name (or the field
    /// its name is written in), then its size and the day it was changed,
    /// in the head's columns. A press chooses it, two go into a folder or
    /// take a file, a right press opens the menu; it is dragged onto a
    /// folder to go into it (⌥ copies) and onto Places, and a folder
    /// takes what is let go on it, from the list or from the system's
    /// file manager.
    fn picker_row(&self, r: &Row, flat: &[Row], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let takes = self.picker_takes(r);
        let live = !flat.is_empty();
        let on = live && self.picker.chosen.contains(&r.path);
        // Where it stands among the rows, for whether the rows beside it
        // are chosen too: asked only of a chosen row. Asked of every row,
        // the walk made a folder of 3,000 rows millions of comparisons a
        // frame.
        let ix = if on { flat.iter().position(|x| x.path == r.path) } else { None };
        let near = |d: isize| ix.and_then(|i| flat.get((i as isize + d) as usize).filter(|_| i as isize + d >= 0)).is_some_and(|x| self.picker.chosen.contains(&x.path));
        let joined = (on && near(-1), on && near(1));
        let open = r.entry.dir && self.picker.open.contains(&r.path);
        // Chosen, on the accent: filled in the light appearance, its words
        // in the accent's ink; in the dark, a deep wash of it under the
        // page's ink, which the light accent's own ink cannot be read on.
        let (sel, ink, quiet) = match (on, dark) {
            (true, false) => (theme.primary, theme.primary_foreground, theme.primary_foreground.opacity(0.8)),
            (true, true) => (theme.primary.opacity(0.42), theme.foreground, theme.foreground.opacity(0.75)),
            _ => (theme.primary, theme.foreground, theme.muted_foreground),
        };
        let size: SharedString = if r.entry.dir { "--".into() } else { r.entry.size.map(human_size).unwrap_or_default().into() };
        let day: SharedString = r.entry.modified.map(|m| crate::format::day(m as f64)).unwrap_or_default().into();
        let hover = theme.foreground.opacity(if dark { 0.06 } else { 0.05 });
        let group = SharedString::from(format!("picker-row-{}", r.path));
        let home = self.picker.homes.get(&self.picker.place).map(|(h, _)| h.clone());
        let title = folder_title(&r.path, home.as_deref());
        let twist_path = r.path.clone();
        let twist = div()
            .id(SharedString::from(format!("picker-twist-{}", r.path)))
            .w(px(TWIST_W))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when(r.entry.dir, |d| {
                d.child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).with_size(px(10.)).text_color(quiet)).when(live, |d| {
                    d.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.picker.row_pressed = true;
                            if let Some(f) = this.picker.focus.clone() {
                                window.focus(&f, cx);
                            }
                            this.picker_twist(&twist_path, cx);
                        }),
                    )
                })
            });
        let naming = self.picker.renaming.as_ref().filter(|(p, _)| *p == r.path).map(|(_, i)| i.clone());
        let name: AnyElement = match naming {
            Some(input) => div()
                .flex_1()
                .min_w_0()
                .h(px(20.))
                .px(px(4.))
                .rounded(px(4.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.primary)
                .flex()
                .items_center()
                .text_color(theme.foreground)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Input::new(&input).appearance(false).bordered(false).px_0().text_size(px(13.)))
                .into_any_element(),
            None => div().flex_1().min_w_0().truncate().text_color(ink).child(title.clone()).into_any_element(),
        };
        let mut row = h_flex()
            .id(SharedString::from(format!("picker-row-{}", r.path)))
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(CELL_X))
            .items_center()
            .relative()
            .rounded(px(6.))
            .overflow_hidden()
            .group(group.clone())
            .child(crate::look::row_plate(6., joined).map(|d| if on { d.bg(sel) } else if takes && live { d.group_hover(group.clone(), move |s| s.bg(hover)) } else { d }))
            .when(!takes, |d| d.opacity(0.4))
            .child(
                h_flex()
                    .w(px(self.picker.name_now))
                    .flex_shrink_0()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .pl(px(STEP * r.depth as f32))
                    .child(twist)
                    .child(row_icon(crate::file_icons::path(&step_name(&r.entry.name), r.entry.dir, open, dark), on && !dark, ink))
                    .child(div().w(px(ICON_GAP)).flex_shrink_0())
                    .child(name),
            )
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.picker.cols.size)).flex_shrink_0().flex().justify_end().overflow_hidden().text_size(px(12.)).text_color(quiet).child(size))
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.picker.cols.date)).flex_shrink_0().truncate().text_size(px(12.)).text_color(quiet).child(day))
            .child(div().flex_1());
        if !live {
            return row.into_any_element();
        }
        let path = r.path.clone();
        if takes {
            let (press, release, right) = (path.clone(), path.clone(), path.clone());
            let paths = if on { self.picker.chosen.clone() } else { vec![path.clone()] };
            let ghost: SharedString = match paths.as_slice() {
                [_] => title.clone().into(),
                many => count(many.len(), "{n} item", "{n} items").into(),
            };
            row = row
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.picker.row_pressed = true;
                        if let Some(f) = this.picker.focus.clone() {
                            window.focus(&f, cx);
                        }
                        this.picker_press(&press, ev.modifiers, ev.click_count, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let keys = ev.modifiers();
                    if ev.click_count() == 1 && !keys.secondary() && !keys.shift && this.picker.chosen.len() > 1 && this.picker.chosen.contains(&release) {
                        this.picker.chosen = vec![release.clone()];
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.picker.row_pressed = true;
                        if let Some(f) = this.picker.focus.clone() {
                            window.focus(&f, cx);
                        }
                        if !this.picker.chosen.contains(&right) {
                            this.picker.chosen = vec![right.clone()];
                            this.picker.anchor = Some(right.clone());
                        }
                        this.picker.crumbs = false;
                        this.picker.menu = Some((ev.position, this.picker.chosen.clone()));
                        cx.notify();
                    }),
                )
                .on_drag(DragItems { paths }, move |_, _, _, cx| cx.new(|_| TabGhost(ghost.to_string())));
        } else if r.entry.dir {
            // A dot folder for a project: pale and never chosen, but two
            // presses go into it, as its arrow opens it in place.
            let into = path.clone();
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.picker.row_pressed = true;
                    this.picker_press(&into, ev.modifiers, ev.click_count, window, cx);
                }),
            );
        }
        if r.entry.dir && self.picker_local() {
            let tint = theme.primary.opacity(if dark { 0.3 } else { 0.18 });
            let (into, into_files) = (path.clone(), path.clone());
            row = row
                .drag_over::<DragItems>(move |s, _, _, _| s.bg(tint))
                .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(tint))
                .on_drop(cx.listener(move |this, d: &DragItems, window, cx| {
                    cx.stop_propagation();
                    if !d.paths.contains(&into) {
                        this.picker_move(d.paths.clone(), into.clone(), window.modifiers().alt, cx);
                    }
                }))
                .on_drop(cx.listener(move |this, d: &ExternalPaths, _, cx| {
                    cx.stop_propagation();
                    this.picker_copy_in(d.paths(), into_files.clone(), cx);
                }));
        }
        row.into_any_element()
    }

    /// The row a new folder is named in, at the list's head, in the rows'
    /// columns; what went wrong in making it stands in its date's place.
    fn picker_naming_row(&self, input: &Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        h_flex()
            .id("picker-naming")
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(CELL_X))
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().w(px(TWIST_W)).flex_shrink_0())
            .child(img(crate::file_icons::path("", true, false, dark)).size(px(ICON_W)).flex_shrink_0())
            .child(div().w(px(ICON_GAP)).flex_shrink_0())
            .child(div().w(px((self.picker.name_now - TWIST_W - ICON_W - ICON_GAP).max(40.))).flex_shrink_0().h(px(20.)).px(px(4.)).rounded(px(4.)).border_1().border_color(theme.primary).flex().items_center().child(Input::new(input).appearance(false).bordered(false).px_0().text_size(px(13.))))
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.picker.cols.size + COL_GAP + self.picker.cols.date)).flex_shrink_0().truncate().text_size(px(12.)).text_color(theme.danger).children(self.picker.naming_failed.clone()))
            .into_any_element()
    }

    /// The foot: New Folder where a folder is asked for, then Cancel and
    /// what the panel is for.
    fn picker_foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let ready = matches!(self.picker.read, Read::Ready(_));
        let go = self.picker_can_go(cx);
        let (icon, word) = self.picker.purpose.action();
        h_flex()
            .h(px(FOOT_H))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .when(self.picker.purpose == Purpose::Project, |d| {
                d.child(choice_pill("picker-new", "icons/folder-plus.svg", t("New Folder"), Press::Quiet, !ready, &theme).when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.picker_new_folder(window, cx)))))
            })
            .child(div().flex_1().min_w_0().px(px(4.)).children(self.picker.note.clone().map(|(words, error, at)| {
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(if error { theme.danger } else { theme.muted_foreground })
                    .child(words)
                    .with_animation(ElementId::Name(format!("picker-note-{:?}", at).into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), |d, t| d.opacity(t))
            })))
            .child(choice_pill("picker-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|_, _, window, _| window.remove_window())))
            .child(choice_pill("picker-go", icon, t(word), Press::Primary, !go, &theme).when(go, |b| b.on_click(cx.listener(|this, _, window, cx| this.picker_choose(window, cx)))))
            .into_any_element()
    }

    /// Probe steps on the panel's window: `panelgo:<path>`; `panelpress:<keystroke>` as the
    /// keyboard presses it there, `panelclick:<x>:<y>[:<presses>]` a press
    /// there, in points from its top left, and `panelpointer:<x>:<y>`.
    pub(crate) fn picker_probe(&mut self, step: &str, cx: &mut Context<Self>) {
        // `panelgo:<path>` goes to that folder, as a place in the sidebar does.
        if let Some(path) = step.strip_prefix("panelgo:") {
            self.picker_go(self.picker.place.clone(), path.to_string(), true, cx);
            return;
        }
        // `panelsize:<w>:<h>` makes the window that size.
        if let Some(wh) = step.strip_prefix("panelsize:") {
            let n: Vec<f32> = wh.split(':').filter_map(|v| v.parse().ok()).collect();
            if let (Some(handle), [w, h]) = (self.picker.window, &n[..]) {
                let (w, h) = (*w, *h);
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.resize(size(px(w), px(h))));
                });
            }
            return;
        }
        let Some(handle) = self.picker.window else {
            eprintln!("emaki: {step}: no file panel");
            return;
        };
        let step = step.to_string();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                if let Some(key) = step.strip_prefix("panelpress:") {
                    if let Ok(key) = gpui::Keystroke::parse(key) {
                        window.dispatch_keystroke(key, cx);
                    }
                    return;
                }
                // A right press there, or a drag from one place to another.
                if let Some(rest) = step.strip_prefix("panelright:") {
                    let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = n[..] {
                        let at = point(px(x), px(y));
                        window.dispatch_event(gpui::PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
                        window.dispatch_event(gpui::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Right, position: at, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
                        window.dispatch_event(gpui::PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Right, position: at, modifiers: Modifiers::default(), click_count: 1 }), cx);
                    }
                    return;
                }
                if let Some(rest) = step.strip_prefix("paneldrag:") {
                    let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                    if let [x, y, x2, y2] = n[..] {
                        let (from, to) = (point(px(x), px(y)), point(px(x2), px(y2)));
                        window.dispatch_event(gpui::PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers: Modifiers::default() }), cx);
                        window.dispatch_event(gpui::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: from, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
                        for step in 1..=10 {
                            let at = from + (to - from) * (step as f32 / 10.);
                            window.dispatch_event(gpui::PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }), cx);
                        }
                        window.dispatch_event(gpui::PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: to, modifiers: Modifiers::default(), click_count: 1 }), cx);
                    }
                    return;
                }
                let (pointer, rest) = match step.strip_prefix("panelclick:") {
                    Some(r) => (false, r),
                    None => (true, step.strip_prefix("panelpointer:").unwrap_or("")),
                };
                let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                let (Some(x), Some(y)) = (n.first(), n.get(1)) else { return };
                let at = point(px(*x), px(*y));
                window.dispatch_event(gpui::PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
                if pointer {
                    return;
                }
                let presses = n.get(2).map(|c| *c as usize).unwrap_or(1).max(1);
                for count in 1..=presses {
                    window.dispatch_event(gpui::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: count, first_mouse: false }), cx);
                    window.dispatch_event(gpui::PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: count }), cx);
                }
            });
        });
    }
}

/// A row's icon, in its colors; on a row chosen in the light appearance,
/// filled with the accent, in the row's ink alone, as its name is, where
/// the colors are lost on the accent.
fn row_icon(path: SharedString, on_accent: bool, ink: Hsla) -> AnyElement {
    if on_accent {
        svg().path(path).size(px(ICON_W)).flex_shrink_0().text_color(ink).into_any_element()
    } else {
        img(path).size(px(ICON_W)).flex_shrink_0().into_any_element()
    }
}

/// How many rows a folder opened in place shows: its own, and those of
/// the folders in it opened in place too.
fn count_rows(w: &Workbench, dir: &str, entries: &[Entry]) -> usize {
    let mut n = 0;
    for e in entries.iter().filter(|e| shown(e, w.picker.hide)) {
        n += 1;
        let path = join(dir, &e.name);
        if e.dir && w.picker.open.contains(&path) {
            if let Some(Read::Ready(l)) = w.picker.kids.get(&path) {
                n += count_rows(w, &path, &l.entries);
            }
        }
    }
    n
}
