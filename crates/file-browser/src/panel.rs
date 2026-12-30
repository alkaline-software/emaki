//! The panel: laid out as a Mac's open panel is, a window of its own with
//! the close button alone among the traffic lights; at its left a sidebar,
//! the computer first (a list of them where the product has others), then
//! the folders pinned and those used last on it; at its top back and
//! forward, the folder as a button that lists the folders it is in, the
//! views and the search; then the folder's list, its columns named over it
//! (Name, Size, Date Modified), a folder opened in place by its arrow, the
//! rows on alternate grounds; at its foot New Folder (where a folder is
//! what is asked for, or a place to save), Cancel and the panel's own
//! action. The list is in the order of the head pressed, which wears an arrow
//! and turns round at the next press; the button beside the views says the order
//! in all three of them.
//!
//! A folder shows three ways: as the list, in columns and as icons
//! (`View`, the two besides the list in `views.rs`).
//!
//! One `Browser` is the product's, kept from one asking to the next, so it
//! opens where it was left and ⌘Z still takes back what was done in it;
//! `PanelView` draws it in the window that is open.

mod name;
mod order;
mod views;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};

use crate::disk::{self, By, Entry, Journal, Listing, Order};
use crate::widgets::*;
use crate::words::{count, day, phrase, speak, t, tf};
use crate::{cloud, Ask, Chosen, Computer, Host, Kept, Pictures, Remote, Want};
use name::Name;
use views::View;

actions!(file_panel, [NewFolder]);

/// The keys an app may have for itself under the panel's: bound with the
/// app's own, and again wherever those are.
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("secondary-shift-n", NewFolder, Some(PANEL_CONTEXT))]
}

const PANEL_CONTEXT: &str = "FilePanel";

const PANEL_W: Pixels = px(820.);
const PANEL_H: Pixels = px(520.);
const PANEL_MIN: Size<Pixels> = Size { width: px(700.), height: px(400.) };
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

/// A folder's rows coming and going, and what slides to its place.
const FOLDER_ANIM: Duration = Duration::from_millis(200);
/// The strip a new file is named in, over the foot.
const SAVE_H: f32 = 48.;
/// What the system's file manager is called where something is shown in it.
const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    phrase("Reveal in Finder")
} else if cfg!(target_os = "windows") {
    phrase("Show in Explorer")
} else {
    phrase("Show in folder")
};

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

/// What the rows of a list were put together from: the folder, what is
/// searched for in it, whether hidden ones are left out, and the folders
/// opened in place.
#[derive(PartialEq)]
struct Listed {
    of: ByPlace,
    search: String,
    hide: bool,
    opened: Vec<(String, ByPlace)>,
}

/// A folder as it was read, the same one only where it is the same reading.
struct ByPlace(Rc<Listing>);

impl PartialEq for ByPlace {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Past so many rows none grows in or shrinks away: a motion builds every row
/// of the list at every frame.
const MOVES_MOST: usize = 3000;

/// A row of the list: the thing, where it is and how deep.
#[derive(Clone)]
struct Row {
    path: String,
    entry: Entry,
    depth: usize,
}

/// Who reads a folder: nobody for this computer's, else the product's way
/// to the computer of this id.
type Reader = Option<(Arc<dyn Remote>, String)>;

pub struct Browser {
    host: Rc<dyn Host>,
    window: Option<AnyWindowHandle>,
    /// What is asked for, and who waits for the answer.
    ask: Ask,
    tell: Option<oneshot::Sender<Option<Chosen>>>,
    /// The other computers there are, as of this draw.
    known: Vec<Computer>,
    motion: Motion,
    /// What was done to the disk, from its first use on.
    journal: Option<Journal>,
    /// The name of a new file, in its field; and one that is there, asked
    /// about before it is written over.
    saving: Option<Entity<InputState>>,
    replacing: Option<PathBuf>,
    /// A press on the bar that nothing else took: it moves the window.
    win_move: bool,
    folder_middle: Cell<Option<(f32, f32)>>,
    place: Option<String>,
    path: String,
    back: Vec<Spot>,
    ahead: Vec<Spot>,
    read: Read,
    /// The rows as last put together, of each folder and of the list with
    /// what is searched for or opened in it. Every frame asks for them, some
    /// several times, and a folder may have tens of thousands.
    levels: RefCell<HashMap<String, (Rc<Listing>, bool, Rc<Vec<Row>>)>>,
    listed: RefCell<Option<(Listed, Rc<Vec<Row>>)>>,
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
    /// The folder each asking left each computer in, to open there again.
    last: HashMap<(&'static str, Option<String>), String>,
    search: Option<Entity<InputState>>,
    /// The folder the search was cleared for.
    searched_in: String,
    naming: Option<Name>,
    naming_failed: Option<String>,
    /// The folder so named is being made: Return sent it off, and the field
    /// left right after does not send it again.
    making: bool,
    focus: Option<FocusHandle>,
    scroll: ScrollHandle,
    typed: (String, Option<Instant>),
    /// The list of the folders the one showing is in.
    crumbs: bool,
    crumbs_scroll: ScrollHandle,
    /// The order things stand in, how often it was changed, what it was before
    /// the last press on a head, which a second press at once puts back, and
    /// its list, out or away.
    order: Order,
    orders: u64,
    order_was: Option<Order>,
    ordering: bool,
    order_scroll: ScrollHandle,
    order_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    order_hung: Hung,
    /// What is hidden is left out (⌘⇧.).
    hide: bool,
    /// The computer switcher's list is open.
    computers: bool,
    computers_scroll: ScrollHandle,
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
    places: BTreeMap<String, Vec<String>>,
    given: BTreeSet<String>,
    places_coming: HashMap<String, (Instant, u64)>,
    places_gone: Vec<(String, String, usize, Instant)>,
    places_slide: HashMap<String, (f32, Instant, u64)>,
    places_serial: u64,
    /// The menu a right press opens: where, and the rows it is for; and
    /// the last one, drawn while it goes.
    menu: Option<(Point<Pixels>, Vec<String>, Hung)>,
    menu_was: Option<(Point<Pixels>, Vec<String>, Hung)>,
    /// A row's name being written, in a field where it stands.
    renaming: Option<(String, Name)>,
    /// How tall a name being written under an icon came out.
    name_tall: Rc<Cell<f32>>,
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
    side_scroll: ScrollHandle,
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
    pictures: Option<Rc<dyn Pictures>>,
    pictures_for: String,
    /// The one picture shown large (a column's preview),
    /// and its file: let go as another is shown.
    preview_pictures: Option<Rc<dyn Pictures>>,
    preview_for: String,
    /// The pane's width at this draw.
    pane_w: f32,
    pane_h: f32,
    /// The theme's icons drawn large, each written at the size it is
    /// drawn (an icon is drawn at the size it says it is): held while
    /// the panel's pictures are.
    big_icons: RefCell<HashMap<(SharedString, u32), Arc<Image>>>,
    /// The columns sliding across after a column came or went: from
    /// where, to where, since when.
    cols_slide: Cell<Option<(f32, f32, Instant)>>,
    /// Where the folder's button was drawn, in the window: its list of
    /// the folders it is in opens under it.
    folder_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// What keeps the folders' list by that button, wherever it goes.
    folder_hung: Hung,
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

impl Browser {
    pub(crate) fn new(host: Rc<dyn Host>, cx: &mut Context<Self>) -> Self {
        // What is held to be put back goes to the trash as the app goes.
        cx.on_app_quit(|this, _| {
            this.let_go();
            async {}
        })
        .detach();
        let kept = host.kept();
        let cols = kept.columns.map_or_else(Cols::default, |(name, size, date)| Cols { name: name.map(|n| n.clamp(NAME_MIN, NAME_MOST)), size: size.clamp(SIZE_MIN, COL_MOST), date: date.clamp(DATE_MIN, COL_MOST) });
        Browser {
            host,
            ask: Ask::new("", Want::Folder, "", "icons/folder-open.svg", ""),
            places: kept.places,
            given: kept.given,
            order: kept.order,
            orders: Default::default(),
            order_was: Default::default(),
            ordering: Default::default(),
            order_scroll: Default::default(),
            order_at: Default::default(),
            order_hung: Hung::default(),
            view: kept.view.as_deref().and_then(View::parse).unwrap_or_default(),
            cols,
            window: Default::default(),
            tell: Default::default(),
            known: Default::default(),
            motion: Default::default(),
            journal: Default::default(),
            saving: Default::default(),
            replacing: Default::default(),
            win_move: Default::default(),
            folder_middle: Default::default(),
            place: Default::default(),
            path: Default::default(),
            back: Default::default(),
            ahead: Default::default(),
            read: Default::default(),
            serial: Default::default(),
            open: Default::default(),
            kids: Default::default(),
            folds: Default::default(),
            fold_serial: Default::default(),
            levels: Default::default(),
            listed: Default::default(),
            chosen: Default::default(),
            anchor: Default::default(),
            choose_after: Default::default(),
            homes: Default::default(),
            last: Default::default(),
            search: Default::default(),
            searched_in: Default::default(),
            naming: Default::default(),
            naming_failed: Default::default(),
            making: Default::default(),
            focus: Default::default(),
            scroll: Default::default(),
            typed: Default::default(),
            crumbs: Default::default(),
            crumbs_scroll: Default::default(),
            hide: Default::default(),
            computers: Default::default(),
            computers_scroll: Default::default(),
            col_drag: Default::default(),
            name_fit: Default::default(),
            name_now: Default::default(),
            row_pressed: Default::default(),
            cloud: Default::default(),
            places_coming: Default::default(),
            places_gone: Default::default(),
            places_slide: Default::default(),
            places_serial: Default::default(),
            menu: Default::default(),
            menu_was: Default::default(),
            renaming: Default::default(),
            name_tall: Default::default(),
            note: Default::default(),
            reload_serial: Default::default(),
            rows_coming: Default::default(),
            rows_gone: Default::default(),
            rows_moved: Default::default(),
            trail: Default::default(),
            col_scrolls: Default::default(),
            cols_scroll: Default::default(),
            side_scroll: Default::default(),
            cols_seen: Default::default(),
            grid_cols: Default::default(),
            reveal_after: Default::default(),
            pictures: Default::default(),
            pictures_for: Default::default(),
            preview_pictures: Default::default(),
            preview_for: Default::default(),
            pane_w: Default::default(),
            pane_h: Default::default(),
            big_icons: Default::default(),
            cols_slide: Default::default(),
            folder_at: Default::default(),
            folder_hung: Hung::default(),
        }
    }

    /// What the person made of the panel is kept.
    fn keep(&self, cx: &mut Context<Self>) {
        let kept = Kept {
            view: (self.view != View::default()).then(|| self.view.key().to_string()),
            columns: (self.cols != Cols::default()).then_some((self.cols.name, self.cols.size, self.cols.date)),
            places: self.places.clone(),
            order: self.order,
            given: self.given.clone(),
        };
        self.host.keep(kept, cx);
    }

    fn reader(&self) -> Reader {
        self.host.remote().zip(self.place.clone())
    }

    fn done(&mut self, chosen: Option<Chosen>) {
        if let Some(tell) = self.tell.take() {
            let _ = tell.send(chosen);
        }
    }

    // ------------------------------------------------ what was done, taken back

    /// What was done to the disk. What a launch before left held, a quit or
    /// a crash ago, goes to the trash first: nothing knows any more where
    /// it came from.
    fn journal(&mut self) -> &mut Journal {
        if self.journal.is_none() {
            let hold = self.host.hold();
            Journal::tidy(&hold);
            self.flush(Journal::leftovers(&hold));
            self.journal = Some(Journal::new(hold));
        }
        self.journal.as_mut().expect("just made")
    }

    /// What is held and can no longer be put back is let go: it is in the
    /// trash already, or goes there now.
    fn flush(&self, held: Vec<PathBuf>) {
        let left = if self.host.trashes() { crate::held::let_go(held) } else { held };
        if left.is_empty() {
            return;
        }
        for path in &left {
            if let Err(e) = self.host.trash(path) {
                eprintln!("{}: {} stays held: {e}", self.host.app(), path.display());
            }
        }
        Journal::tidy(&self.host.hold());
    }

    fn did(&mut self, kind: disk::Kind, moves: Vec<(PathBuf, PathBuf)>) {
        let slots: Vec<PathBuf> = if kind == disk::Kind::Removed && self.host.trashes() { moves.iter().map(|(_, slot)| slot.clone()).collect() } else { Vec::new() };
        let out = self.journal().record(disk::Op { kind, moves });
        self.flush(out);
        crate::held::removed(slots);
    }

    fn let_go(&mut self) {
        if let Some(mut journal) = self.journal.take() {
            self.flush(journal.close());
        }
    }
}

/// What follows the pointer while something is dragged: its name on a
/// plate.
struct Ghost(String);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().h(px(30.)).max_w(px(240.)).px(px(10.)).flex().items_center().rounded(px(8.)).bg(theme.muted).border_1().border_color(theme.border).text_size(px(12.5)).text_color(theme.foreground).truncate().opacity(0.9).child(self.0.clone())
    }
}

/// Where a path is once `from` is `to`: it itself, and what is under it.
fn carried(path: &str, from: &str, to: &str) -> String {
    match path.strip_prefix(from) {
        Some("") => to.to_string(),
        Some(rest) if rest.starts_with(std::path::is_separator) => format!("{to}{rest}"),
        _ => path.to_string(),
    }
}

fn human_size(bytes: u64) -> String {
    const K: f64 = 1024.;
    match bytes as f64 {
        b if b < K => format!("{bytes} B"),
        b if b < K * K => format!("{} KB", bytes / 1024),
        b if b < K * K * K => format!("{:.1} MB", b / K / K),
        b => format!("{:.1} GB", b / K / K / K),
    }
}

/// A row of a list that opens over the panel: the accent comes up under
/// the pointer, and its words turn to the accent's ink.
fn menu_row(id: SharedString, ink: Hsla, (held, held_ink): (Hsla, Hsla)) -> Stateful<Div> {
    let by = lit(&id);
    h_flex().id(id.clone()).relative().px(px(8.)).items_center().rounded(px(6.)).cursor_pointer().bg(held.opacity(by)).text_color(mix(ink, held_ink, by)).child(hover_layer(id))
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

/// The panel's window draws the product's panel.
struct PanelView {
    browser: Entity<Browser>,
}

impl PanelView {
    fn new(browser: Entity<Browser>, cx: &mut Context<Self>) -> Self {
        cx.observe(&browser, |_, _, cx| cx.notify()).detach();
        cx.on_release(|this: &mut Self, cx| this.browser.update(cx, |b, _| b.picker_detach())).detach();
        PanelView { browser }
    }
}

impl Render for PanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drawing(window, cx);
        self.browser.update(cx, |b, cx| b.render_picker(window, cx))
    }
}

/// The panel's window, centered on the screen.
fn open_window(browser: Entity<Browser>, host: Rc<dyn Host>, title: SharedString, cx: &mut App) {
    let bounds = Bounds::centered(None, size(PANEL_W, PANEL_H), cx);
    let titlebar = if cfg!(target_os = "macos") {
        TitlebarOptions { title: Some(title), appears_transparent: true, traffic_light_position: Some(point(px(17.), px(19.))) }
    } else {
        TitlebarOptions { title: Some(title), appears_transparent: false, traffic_light_position: None }
    };
    let opened = cx.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(titlebar),
            window_min_size: Some(PANEL_MIN),
            is_minimizable: false,
            app_id: Some(host.app().into()),
            app_owns_titlebar_drag: true,
            ..Default::default()
        },
        |window, cx| {
            browser.update(cx, |b, cx| b.picker_attach(window, cx));
            let view = cx.new(|cx| PanelView::new(browser.clone(), cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        },
    );
    match opened {
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, cx| {
                crate::system::close_only(window);
                window.on_window_should_close(cx, move |_, cx| {
                    browser.update(cx, |b, _| b.naming_lets_go());
                    true
                });
                host.opened(window);
                window.activate_window();
            });
        }
        Err(e) => {
            eprintln!("{}: could not open the file panel: {e}", host.app());
            browser.update(cx, |b, _| b.done(None));
        }
    }
}

/// A folder in another, as the computer writes it.
/// One that is whole as it is, an app's in iCloud Drive (`read_folder`),
/// is itself.
fn join(path: &str, name: &str) -> String {
    if cloud::is_app(name) {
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
    if cloud::is_drive(path) {
        return None;
    }
    if cloud::is_app(path) {
        return cloud::drive();
    }
    disk::parent(path)
}

/// A folder read, iCloud Drive with what the apps have in it beside the
/// person's own: each an entry named by its whole path, in its name's
/// place among the folders.
fn read_folder(reader: &Reader, path: &str, how: How) -> Result<Listing, String> {
    let mut l = match reader {
        Some((remote, id)) => remote.list(id, path)?,
        None => disk::list(path)?,
    };
    if reader.is_none() && cloud::is_drive(&l.path) {
        let modified = |at: &str| std::fs::metadata(at).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
        l.entries.extend(cloud::apps().into_iter().map(|at| Entry { modified: modified(&at), name: at, dir: true, size: None }));
    }
    how.set(&mut l);
    Ok(l)
}

/// What the list shows: what is a person's (`disk::left_out`),
/// hidden ones too, unless they are asked to go (⌘⇧.).
fn shown(e: &Entry, hide: bool) -> bool {
    !disk::left_out(&e.name) && !(hide && e.name.starts_with('.'))
}

/// A folder whose name starts with a dot, where a folder is asked for: a tool's or the
/// system's (`.cargo`, `.config`), almost never the one meant, so the panel
/// draws it pale, as it does a file, and cannot choose it.
fn dot_folder(ask: &Ask, e: &Entry) -> bool {
    ask.folder() && e.dir && e.name.starts_with('.')
}

/// How a folder's list is put in order: the order asked for, and whether a
/// folder is what is to be chosen in it.
#[derive(Clone, Copy, PartialEq)]
struct How {
    order: Order,
    folders: bool,
}

impl How {
    fn set(self, l: &mut Listing) {
        disk::arrange(&mut l.entries, self.order, self.folders, |e| step_name(&e.name));
    }
}

/// These less what is an app's own folder in iCloud Drive, which is not
/// the person's to move, copy or throw away: everything the app keeps is
/// in it.
fn not_an_apps(paths: Vec<String>) -> Vec<String> {
    paths.into_iter().filter(|p| !cloud::is_app(p)).collect()
}

/// How many of the longest names `picker_name_fit` shapes.
const FIT_SHAPED: usize = 64;

/// The last step of a path, the path itself at the top; iCloud Drive by
/// its name, and an app's folder in it by the app's.
fn step_name(path: &str) -> String {
    if cloud::is_drive(path) {
        return t("iCloud Drive").to_string();
    }
    if let Some(app) = cloud::app_title(path) {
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
    if cloud::is_drive(path) {
        return "icons/cloud.svg";
    }
    match (home.is_some_and(|h| parent_of(path).as_deref() == Some(h)), step_name(path).as_str()) {
        (true, "Desktop") => "icons/device-desktop.svg",
        (true, "Documents") => "icons/file-text.svg",
        (true, "Downloads") => "icons/download.svg",
        _ => "icons/folder.svg",
    }
}

/// The folders of a home its places begin with, in the Finder's order.
const FIRST: [&str; 3] = ["Desktop", "Documents", "Downloads"];

/// Desktop and Downloads put in a list a person made, where the Finder has them:
/// on both sides of Documents, else after the home, else at the end. What is
/// there stays as it stands. `there` is the path of one that is in the home.
fn give(list: &mut Vec<String>, home: &str, there: impl Fn(&str) -> Option<String>) {
    let [desktop, documents, downloads] = FIRST;
    let place = |list: &[String], path: &str| list.iter().position(|p| p == path);
    let around = |list: &[String]| place(list, &join(home, documents));
    if let Some(path) = there(desktop).filter(|p| !list.contains(p)) {
        let at = around(list).or_else(|| place(list, home).map(|at| at + 1)).unwrap_or(list.len());
        list.insert(at, path);
    }
    if let Some(path) = there(downloads).filter(|p| !list.contains(p)) {
        let at = around(list).or_else(|| place(list, &join(home, desktop))).or_else(|| place(list, home)).map_or(list.len(), |at| at + 1);
        list.insert(at, path);
    }
}

impl Browser {
    /// Something is asked for. Whoever still waited is let be.
    pub(crate) fn ask(&mut self, ask: Ask, tell: oneshot::Sender<Option<Chosen>>, cx: &mut Context<Self>) {
        speak(self.host.language());
        self.done(None);
        let place = ask.computer.clone().filter(|_| ask.remote && self.host.remote().is_some());
        if place.is_none() && self.host.system(cx) {
            return self.ask_system(ask, tell, cx);
        }
        self.panel_open(ask, place, tell, cx);
    }

    /// The system's dialog in the panel's place, for this computer's
    /// files. Where there is none (a Linux desktop without its portal), the
    /// panel.
    fn ask_system(&mut self, mut ask: Ask, tell: oneshot::Sender<Option<Chosen>>, cx: &mut Context<Self>) {
        // It remembers where it was left by itself.
        if let Some(folder) = ask.choose.as_ref().and_then(|c| c.parent()) {
            ask.start = Some(folder.to_path_buf());
        } else if !ask.saves() && self.last.contains_key(&(ask.key, None)) {
            ask.start = None;
        }
        let asked = crate::system::ask(&ask, cx);
        cx.spawn(async move |this, cx| {
            let got = asked.await.unwrap_or(Ok(None));
            let _ = this.update(cx, |this, cx| match got {
                Ok(chosen) => {
                    if let Some(folder) = chosen.as_ref().and_then(|c| parent_of(c.paths.first()?)) {
                        this.last.insert((ask.key, None), folder);
                    }
                    let _ = tell.send(chosen);
                }
                Err(e) => {
                    eprintln!("{}: the system's dialog did not open: {e}", this.host.app());
                    this.panel_open(ask, None, tell, cx);
                }
            });
        })
        .detach();
    }

    /// The panel comes forward on `place`, in the folder this asking left
    /// that computer in, else where it says to begin, else the home.
    fn panel_open(&mut self, ask: Ask, place: Option<String>, tell: oneshot::Sender<Option<Chosen>>, cx: &mut Context<Self>) {
        self.cloud = cloud::drive();
        self.known = self.host.computers(cx);
        let title = ask.title.clone();
        let begins = ask.start.as_ref().filter(|_| place.is_none()).map(|p| p.to_string_lossy().to_string());
        let last = self.last.get(&(ask.key, place.clone())).cloned();
        let there = ask.choose.as_ref().filter(|c| place.is_none() && c.exists()).map(|c| c.to_string_lossy().to_string());
        let beside = there.as_deref().and_then(parent_of);
        let start = beside.or_else(|| if ask.saves() { begins.or(last) } else { last.or(begins) });
        self.choose_after = there;
        self.ask = ask;
        self.tell = Some(tell);
        self.back.clear();
        self.ahead.clear();
        self.replacing = None;
        self.renaming = None;
        self.note = None;
        (self.crumbs, self.ordering, self.computers, self.menu) = (false, false, false, None);
        self.picker_go(place, start.unwrap_or_default(), false, cx);
        let (this, host, open) = (cx.entity(), self.host.clone(), self.window);
        cx.defer(move |cx| {
            if host.comes_forward() {
                cx.activate(true);
            }
            if let Some(h) = open {
                let shown = h.update(cx, |_, window, cx| {
                    window.set_window_title(&title);
                    this.update(cx, |b, cx| b.save_field(window, cx));
                    window.activate_window();
                });
                if shown.is_ok() {
                    return;
                }
            }
            open_window(this, host, title, cx);
        });
    }

    /// The field a new file is named in, all but its extension chosen, with
    /// the keyboard; none where nothing is saved.
    fn save_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Want::Save { name } = self.ask.want.clone() else {
            self.saving = None;
            return;
        };
        let stem = name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len());
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name, window, cx);
            s
        });
        cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.picker_choose(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.set_selected_range(0..stem, cx);
        });
        self.saving = Some(input);
        cx.notify();
    }

    /// The name in the field, where it can be a file's here.
    fn save_name(&self, cx: &App) -> Option<String> {
        let name = self.saving.as_ref()?.read(cx).value().trim().to_string();
        let whole = !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !(cfg!(windows) && name.contains(['\\', ':', '*', '?', '"', '<', '>', '|']));
        (whole && (self.ask.takes)(&name)).then_some(name)
    }

    /// Where a new file would go: into the folder chosen, beside the file
    /// chosen, else in the folder showing.
    fn save_folder(&self, cx: &App) -> String {
        let one = match &self.chosen[..] {
            [one] => self.picker_rows(cx).iter().find(|r| r.path == *one).cloned(),
            _ => None,
        };
        match one {
            Some(r) if r.entry.dir => r.path,
            Some(r) => parent_of(&r.path).unwrap_or_else(|| self.picker_here()),
            None => self.picker_here(),
        }
    }

    /// A file chosen gives a new one its name.
    fn save_as_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(input), [one]) = (self.saving.clone(), &self.chosen[..]) else { return };
        let Some(row) = self.picker_rows(cx).iter().find(|r| r.path == *one && !r.entry.dir).cloned() else { return };
        input.update(cx, |s, cx| s.set_value(row.entry.name, window, cx));
    }

    /// What belongs to the panel's window is made with it.
    fn picker_attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window = Some(window.window_handle());
        self.pictures = self.host.pictures(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.focus = Some(focus);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search")));
        cx.subscribe_in(&search, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.chosen.clear();
                this.trail.clear();
                cx.notify();
            }
            // ↩ in the search goes into the first folder it leaves.
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.picker_rows(cx).iter().find(|r| r.entry.dir).cloned() {
                    this.picker_go(this.place.clone(), first.path, true, cx);
                    if let Some(f) = this.focus.clone() {
                        window.focus(&f, cx);
                    }
                }
            }
            _ => {}
        })
        .detach();
        self.search = Some(search);
        self.save_field(window, cx);
    }

    /// The panel is on its way out: a folder still being named is not made.
    fn naming_lets_go(&mut self) {
        (self.naming, self.naming_failed) = (None, None);
    }

    fn picker_detach(&mut self) {
        self.done(None);
        self.window = None;
        self.saving = None;
        self.replacing = None;
        self.menu = None;
        self.computers = false;
        self.search = None;
        self.naming = None;
        self.focus = None;
        (self.crumbs, self.ordering) = (false, false);
        self.pictures = None;
        self.preview_pictures = None;
        self.big_icons.borrow_mut().clear();
    }

    /// Go to a folder of a computer (its home for an empty path), read
    /// off the main thread. `record` keeps where it was for Back.
    fn picker_go(&mut self, place: Option<String>, path: String, record: bool, cx: &mut Context<Self>) {
        self.rename_keep(cx);
        self.naming_keep(false, cx);
        let p = &mut *self;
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
        (p.naming_failed, p.making) = (None, false);
        p.crumbs = false;
        p.read = Read::Asking;
        p.serial += 1;
        let (serial, key, how) = (p.serial, p.ask.key, p.how());
        let reader = p.reader();
        let here = place.is_none();
        let task = cx.background_spawn(async move {
            let got = read_folder(&reader, &path, how);
            // Of this computer's home the folders its places begin with are
            // looked for where another folder is read first. Whether they are
            // there, no more: the system asks the person before it lets an app
            // see what is in one, and that is theirs to begin, by going there.
            let first: Vec<String> = match &got {
                Ok(l) if here => FIRST.iter().filter(|name| Path::new(&l.home).join(name).is_dir()).map(|name| name.to_string()).collect(),
                _ => Vec::new(),
            };
            (got, first)
        });
        cx.spawn(async move |this, cx| {
            let (got, first) = task.await;
            let _ = this.update(cx, |this, cx| {
                let p = &mut *this;
                if p.serial != serial {
                    return;
                }
                let mut given = false;
                match got {
                    Ok(mut listing) => {
                        // Another order was asked for as it was read.
                        if p.how() != how {
                            p.how().set(&mut listing);
                        }
                        // The home's folders name the computer's places.
                        if listing.path == listing.home {
                            p.homes.insert(place.clone(), (listing.home.clone(), listing.entries.iter().filter(|e| e.dir).map(|e| e.name.clone()).collect()));
                        } else if p.homes.get(&place).is_none_or(|(h, _)| *h != listing.home) {
                            p.homes.insert(place.clone(), (listing.home.clone(), first));
                        }
                        given = p.places_given();
                        p.path = listing.path.clone();
                        p.last.insert((key, place.clone()), listing.path.clone());
                        let after = p.choose_after.take().filter(|c| listing.entries.iter().any(|e| join(&listing.path, &e.name) == *c));
                        p.read = Read::Ready(Rc::new(listing));
                        p.scroll.set_offset(point(px(0.), px(0.)));
                        p.cols_scroll.set_offset(point(px(0.), px(0.)));
                        if let Some(path) = after {
                            p.chosen = vec![path.clone()];
                            p.anchor = Some(path.clone());
                            p.reveal_after = Some(path);
                        }
                    }
                    Err(e) => this.read = Read::Failed(e),
                }
                if given {
                    this.keep(cx);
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
    fn picker_rows(&self, cx: &App) -> Rc<Vec<Row>> {
        let Read::Ready(listing) = &self.read else { return Rc::default() };
        let q = self.search.as_ref().map(|s| s.read(cx).value().trim().to_lowercase()).unwrap_or_default();
        // In columns, the search narrows the first column alone, and with
        // none the rows are those of the column in use: the last folder of the
        // trail's.
        let first = self.view != View::Columns || self.trail.is_empty();
        let searching = !q.is_empty() && first;
        if !searching {
            match self.trail.last().filter(|_| self.view == View::Columns) {
                Some(dir) => return match self.kids.get(dir) {
                    Some(Read::Ready(l)) => self.level_rows(dir, l),
                    _ => Rc::default(),
                },
                None if self.view != View::List || self.open.is_empty() => return self.level_rows(&listing.path, listing),
                None => {}
            }
        }
        let mut opened = Vec::new();
        if !searching {
            opened.extend(self.open.iter().filter_map(|dir| match self.kids.get(dir) {
                Some(Read::Ready(l)) => Some((dir.clone(), ByPlace(l.clone()))),
                _ => None,
            }));
            opened.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let key = Listed { of: ByPlace(listing.clone()), search: if searching { q } else { String::new() }, hide: self.hide, opened };
        if let Some((_, rows)) = self.listed.borrow().as_ref().filter(|(k, _)| *k == key) {
            return rows.clone();
        }
        let mut out = Vec::new();
        if searching {
            out.extend(listing.entries.iter().filter(|e| shown(e, self.hide) && step_name(&e.name).to_lowercase().contains(&key.search)).map(|e| Row { path: join(&listing.path, &e.name), entry: e.clone(), depth: 0 }));
        } else {
            self.rows_into(&listing.path, &listing.entries, 0, &mut out);
        }
        let out = Rc::new(out);
        *self.listed.borrow_mut() = Some((key, out.clone()));
        out
    }

    /// A folder's own rows, none opened.
    fn level_rows(&self, dir: &str, listing: &Rc<Listing>) -> Rc<Vec<Row>> {
        let mut levels = self.levels.borrow_mut();
        if let Some((_, _, rows)) = levels.get(dir).filter(|(l, hide, _)| Rc::ptr_eq(l, listing) && *hide == self.hide) {
            return rows.clone();
        }
        // More than the columns there is room for.
        if levels.len() > 16 {
            levels.clear();
        }
        let rows: Rc<Vec<Row>> = Rc::new(listing.entries.iter().filter(|e| shown(e, self.hide)).map(|e| Row { path: join(dir, &e.name), entry: e.clone(), depth: 0 }).collect());
        levels.insert(dir.to_string(), (listing.clone(), self.hide, rows.clone()));
        rows
    }

    /// The folder the panel is in for what it does with no row chosen
    /// (opens it, pins it, makes a folder in it): the one showing, or in
    /// columns the one whose column is in use.
    fn picker_here(&self) -> String {
        match self.view {
            View::Columns => self.trail.last().cloned().unwrap_or_else(|| self.path.clone()),
            _ => self.path.clone(),
        }
    }

    fn rows_into(&self, dir: &str, entries: &[Entry], depth: usize, out: &mut Vec<Row>) {
        for e in entries.iter().filter(|e| shown(e, self.hide)) {
            let path = join(dir, &e.name);
            let open = e.dir && self.open.contains(&path);
            out.push(Row { path: path.clone(), entry: e.clone(), depth });
            if open {
                if let Some(Read::Ready(l)) = self.kids.get(&path) {
                    self.rows_into(&path, &l.entries, depth + 1, out);
                }
            }
        }
    }

    /// Whether a row can be chosen: a folder, but where one is asked for one
    /// whose name starts with a dot, and a file when it is what the panel
    /// asks for.
    fn picker_takes(&self, row: &Row) -> bool {
        (row.entry.dir && !dot_folder(&self.ask, &row.entry)) || self.ask.takes_file(&row.entry.name)
    }

    /// A folder opened in place by its arrow, or shut, in motion: what it
    /// holds is read first where it was not.
    fn picker_twist(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = &mut *self;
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
        let p = &mut *self;
        if matches!(p.kids.get(path), Some(Read::Asking)) {
            return;
        }
        p.kids.insert(path.to_string(), Read::Asking);
        let (reader, serial, at, how) = (p.reader(), p.serial, path.to_string(), p.how());
        let task = cx.background_spawn(async move { read_folder(&reader, &at, how) });
        let at = path.to_string();
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.serial != serial {
                    return;
                }
                match got {
                    Ok(mut l) => {
                        if this.how() != how {
                            this.how().set(&mut l);
                        }
                        this.kids.insert(at.clone(), Read::Ready(Rc::new(l)));
                        if this.open.contains(&at) {
                            this.picker_fold(&at, true, cx);
                        }
                    }
                    Err(e) => {
                        this.kids.insert(at.clone(), Read::Failed(e));
                        this.open.remove(&at);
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
        self.fold_serial += 1;
        if matches!(self.kids.get(path), Some(Read::Ready(l)) if l.entries.len() > MOVES_MOST) {
            return cx.notify();
        }
        self.folds.insert(path.to_string(), (opening, Instant::now(), self.fold_serial));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLDER_ANIM + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                this.folds.retain(|_, (_, at, _)| at.elapsed() < FOLDER_ANIM);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn picker_up(&mut self, cx: &mut Context<Self>) {
        if let Some(up) = parent_of(&self.path) {
            self.choose_after = Some(self.path.clone());
            self.picker_go(self.place.clone(), up, true, cx);
        }
    }

    fn picker_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let p = &mut *self;
        let Some(to) = (if forward { p.ahead.pop() } else { p.back.pop() }) else { return };
        let here = (p.place.clone(), p.path.clone());
        if forward { p.back.push(here) } else { p.ahead.push(here) }
        self.picker_go(to.0, to.1, false, cx);
    }

    /// Scroll the list so a row is in sight; in another view, as that
    /// view has its rows.
    fn picker_reveal(&mut self, path: &str, cx: &App) {
        let Some(ix) = self.picker_rows(cx).iter().position(|r| r.path == path) else { return };
        if self.view != View::List {
            return self.view_reveal(ix);
        }
        let s = &self.scroll;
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
                self.picker_go(self.place.clone(), row.path, true, cx);
            }
            return;
        }
        if clicks >= 2 {
            if row.entry.dir {
                self.picker_go(self.place.clone(), row.path, true, cx);
            } else {
                self.chosen = vec![row.path];
                self.picker_choose(window, cx);
            }
            return;
        }
        let p = &mut *self;
        // A press on a row among several chosen lets them be, so they can
        // be dragged together; its release, with no drag, chooses it
        // alone (`picker_release`).
        if !keys.secondary(cx) && !keys.shift && p.chosen.len() > 1 && p.chosen.contains(&row.path) {
            p.anchor = Some(row.path);
            return;
        }
        if keys.secondary(cx) {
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
            p.chosen = rows[a..=b].iter().filter(|r| r.entry.dir || p.ask.takes_file(&r.entry.name)).map(|r| r.path.clone()).collect();
        } else {
            p.chosen = vec![row.path.clone()];
            p.anchor = Some(row.path);
        }
        self.save_as_chosen(window, cx);
        cx.notify();
    }

    /// What the action button would take now: a folder (the one chosen,
    /// else the one showing); the files chosen, or the one folder chosen, to
    /// go into; a name a new file can have.
    fn picker_can_go(&self, cx: &App) -> bool {
        if !matches!(self.read, Read::Ready(_)) {
            return false;
        }
        if self.ask.saves() {
            return self.chosen.len() <= 1 && self.save_name(cx).is_some();
        }
        // Nothing chosen: no rows to look through, as at most draws.
        if self.chosen.is_empty() {
            return self.ask.folder();
        }
        let rows = self.picker_rows(cx);
        let chosen = those(&rows, &self.chosen);
        match self.ask.want {
            Want::Folder => chosen.len() <= 1,
            Want::Files { many: true } => chosen.iter().any(|r| !r.entry.dir) || matches!(chosen[..], [r] if r.entry.dir),
            _ => matches!(chosen[..], [_]),
        }
    }

    /// Do what the panel is for, and close it.
    fn picker_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A name still being written is the file's before the file is taken, and
        // a folder being made is made: another computer's is on its way, and the
        // one chosen before it is not what is asked for.
        self.rename_keep(cx);
        self.naming_keep(false, cx);
        if self.making || !self.picker_can_go(cx) {
            return;
        }
        let rows = self.picker_rows(cx);
        let chosen: Vec<Row> = those(&rows, &self.chosen).into_iter().cloned().collect();
        let place = self.place.clone();
        match self.ask.want {
            Want::Folder => {
                let path = chosen.first().map(|r| r.path.clone()).unwrap_or_else(|| self.picker_here());
                self.last.insert((self.ask.key, place.clone()), parent_of(&path).filter(|_| !chosen.is_empty()).unwrap_or_else(|| path.clone()));
                self.answer(vec![path], window);
            }
            Want::Files { .. } => {
                let files: Vec<String> = chosen.iter().filter(|r| !r.entry.dir).map(|r| r.path.clone()).collect();
                if files.is_empty() {
                    if let [r] = &chosen[..] {
                        self.picker_go(place, r.path.clone(), true, cx);
                    }
                    return;
                }
                self.answer(files, window);
            }
            Want::Save { .. } => {
                let Some(name) = self.save_name(cx) else { return };
                let to = PathBuf::from(join(&self.save_folder(cx), &name));
                if to.is_dir() {
                    return self.picker_say(tf("{name} is a folder", &[("name", &name)]), true, cx);
                }
                if to.exists() {
                    self.replacing = Some(to);
                    if let Some(f) = self.focus.clone() {
                        window.focus(&f, cx);
                    }
                    return cx.notify();
                }
                self.answer(vec![to.to_string_lossy().to_string()], window);
            }
        }
        cx.notify();
    }

    /// The answer, and the window with it.
    fn answer(&mut self, paths: Vec<String>, window: &mut Window) {
        let computer = self.place.clone();
        self.done(Some(Chosen { computer, paths }));
        window.remove_window();
    }

    /// The file asked about is written over, or let be, the name with the
    /// keyboard again.
    fn replace(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.replacing.take() else { return };
        if yes {
            self.answer(vec![to.to_string_lossy().to_string()], window);
        } else if let Some(input) = self.saving.clone() {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// Whether a folder can be made here.
    fn makes(&self) -> bool {
        self.ask.folder() || self.ask.saves()
    }

    /// New Folder: a row at the head of the list has the name offered, to be
    /// written over, and the folder is made with it (`naming_keep`): nothing is on
    /// the disk before, so Escape there leaves nothing made.
    fn picker_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.read, Read::Ready(_)) || !self.makes() {
            return;
        }
        self.rename_keep(cx);
        self.naming_keep(false, cx);
        // What is searched for would leave its row out.
        if let Some(s) = self.search.clone().filter(|s| !s.read(cx).value().is_empty()) {
            s.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let here = self.picker_here();
        let taken = |name: &str| match self.picker_local() {
            true => std::fs::symlink_metadata(Path::new(&here).join(name)).is_ok(),
            false => match if here == self.path { Some(&self.read) } else { self.kids.get(&here) } {
                Some(Read::Ready(l)) => l.entries.iter().any(|e| e.name == name),
                _ => false,
            },
        };
        let offered = self.ask.fresh.clone().filter(|name| !taken(name)).map_or_else(|| disk::free_name(t("Untitled Folder"), taken), |name| name.to_string());
        self.name_tall.set(0.);
        self.naming = Some(Name::begin(&offered, 0..offered.len(), self.view == View::Icons, Self::naming_heard, window, cx));
        self.naming_failed = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if let Some(s) = self.col_scrolls.get(&self.picker_here()) {
            s.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// The new folder's name is written, or left as it is.
    fn naming_heard(&mut self, field: EntityId, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.naming.as_ref().filter(|n| n.is(field) && !self.making).map(|n| n.typed(cx)) else { return };
        if !self.picker_local() {
            return self.picker_make(name.trim().to_string(), back, window, cx);
        }
        self.naming_keep(back, cx);
        if let Some(f) = self.focus.clone().filter(|_| back && self.naming.is_none()) {
            window.focus(&f, cx);
        }
    }

    /// The folder being named is made, on this computer, its row where it stands
    /// among the others at once: at Return (`back`), which keeps the field where it
    /// could not be, and when the name is left for something else. With no name
    /// there is none.
    fn naming_keep(&mut self, back: bool, cx: &mut Context<Self>) {
        if !self.picker_local() {
            return;
        }
        let Some(field) = self.naming.take() else { return };
        cx.notify();
        let (name, here) = (field.typed(cx).trim().to_string(), self.picker_here());
        if name.is_empty() {
            self.naming = back.then_some(field);
            return;
        }
        match disk::make_folder(&here, &name) {
            Ok(made) => {
                self.naming_failed = None;
                let to = PathBuf::from(&made);
                let slot = self.journal().slot(&to);
                self.did(disk::Kind::Made, vec![(slot, to)]);
                self.made_here(&here, &name);
                self.chosen = vec![made.clone()];
                self.anchor = Some(made.clone());
                self.reveal_after = Some(made);
                self.picker_reload(cx);
            }
            Err(why) if back && self.view == View::List => (self.naming, self.naming_failed) = (Some(field), Some(why)),
            Err(why) => {
                self.naming = back.then_some(field);
                self.picker_say(why, true, cx);
            }
        }
    }

    /// A folder just made, in the rows there are before they are read again: what
    /// is pressed next finds it.
    fn made_here(&mut self, dir: &str, name: &str) {
        let how = self.how();
        let read = if dir == self.path { Some(&mut self.read) } else { self.kids.get_mut(dir) };
        if let Some(Read::Ready(l)) = read {
            let mut to = Listing::clone(l);
            to.entries.push(Entry { name: name.to_string(), dir: true, modified: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs() as i64), size: None });
            how.set(&mut to);
            *l = Rc::new(to);
        }
    }

    /// The folder named is made where the panel is on another computer, and chosen there; the
    /// keyboard is the list's again (`back`), or stays where it went.
    fn picker_make(&mut self, name: String, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if name.is_empty() {
            if !back {
                self.naming = None;
                cx.notify();
            }
            return;
        }
        self.making = true;
        let (place, path, serial) = (self.place.clone(), self.picker_here(), self.serial);
        let task = cx.background_spawn({
            let (reader, path, name) = (self.reader(), path.clone(), name.clone());
            async move {
                match &reader {
                    Some((remote, id)) => remote.make_folder(id, &path, &name),
                    None => disk::make_folder(&path, &name),
                }
            }
        });
        if let Some(f) = self.focus.clone().filter(|_| back) {
            window.focus(&f, cx);
        }
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.serial != serial {
                    return;
                }
                this.making = false;
                match got {
                    // In the folder showing, it is read again with the new
                    // one chosen; in a column further in, that column is.
                    Ok(made) if path == this.path => {
                        this.choose_after = Some(made);
                        this.picker_go(place, path, false, cx);
                    }
                    Ok(made) => {
                        this.naming = None;
                        this.chosen = vec![made.clone()];
                        this.anchor = Some(made.clone());
                        this.reveal_after = Some(made);
                        this.picker_reload(cx);
                    }
                    // The list says why in the new row; the others at the
                    // foot.
                    Err(e) if this.view != View::List => {
                        this.picker_say(e, true, cx);
                    }
                    Err(e) => {
                        this.naming_failed = Some(e);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    // ------------------------------------------- what the panel does to the disk

    /// Things on this computer's disk can be changed here, through a
    /// journal, so ⌘Z takes back the last thing done; a remote's are read
    /// only.
    fn picker_local(&self) -> bool {
        self.place.is_none()
    }

    /// What was done, or why not, at the panel's foot for a moment.
    fn picker_say(&mut self, words: impl Into<SharedString>, error: bool, cx: &mut Context<Self>) {
        self.note = Some((words.into(), error, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                if this.note.as_ref().is_some_and(|(_, _, at)| at.elapsed() >= Duration::from_secs(4)) {
                    this.note = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The folder showing and those opened in place read again, what is
    /// chosen kept, each row that came growing in and each that went
    /// shrinking away where it stood.
    fn picker_reload(&mut self, cx: &mut Context<Self>) {
        let before = self.picker_rows(cx);
        let p = &mut *self;
        p.reload_serial += 1;
        let (serial, again, reader, how) = (p.serial, p.reload_serial, p.reader(), p.how());
        let mut dirs: Vec<String> = std::iter::once(p.path.clone()).chain(p.open.iter().cloned()).chain(p.trail.iter().cloned()).collect();
        if let [one] = &p.chosen[..] {
            if p.view == View::Columns && matches!(p.kids.get(one), Some(Read::Ready(_))) {
                dirs.push(one.clone());
            }
        }
        dirs.sort();
        dirs.dedup();
        let task = cx.background_spawn(async move { dirs.into_iter().map(|d| { let got = read_folder(&reader, &d, how); (d, got) }).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.serial != serial || this.reload_serial != again {
                    return;
                }
                for (dir, read) in got {
                    let p = &mut *this;
                    let read = read.map(|mut l| {
                        if p.how() != how {
                            p.how().set(&mut l);
                        }
                        Rc::new(l)
                    });
                    match read {
                        Ok(l) if dir == p.path => p.read = Read::Ready(l),
                        Ok(l) => {
                            p.kids.insert(dir, Read::Ready(l));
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
                let p = &mut *this;
                let few = before.len().max(after.len()) <= MOVES_MOST;
                let stood: HashSet<&str> = before.iter().map(|r| r.path.as_str()).collect();
                let stands: HashSet<&str> = after.iter().map(|r| r.path.as_str()).collect();
                for r in after.iter().filter(|r| few && !stood.contains(r.path.as_str())) {
                    p.rows_coming.insert(r.path.clone(), now);
                }
                for (ix, r) in before.iter().enumerate().filter(|(_, r)| few && !stands.contains(r.path.as_str())) {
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
                p.chosen.retain(|c| stands.contains(c.as_str()));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(FOLDER_ANIM + Duration::from_millis(20)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.rows_coming.retain(|_, at| at.elapsed() < FOLDER_ANIM);
                        this.rows_gone.retain(|(_, _, _, at)| at.elapsed() < FOLDER_ANIM);
                        this.rows_moved.retain(|_, (_, at)| at.elapsed() < FOLDER_ANIM);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            });
        })
        .detach();
    }

    /// ⌘⌫: the rows go to the system's trash, and to the journal's hold, so
    /// ⌘Z brings them back exactly (`held`). One that cannot be held goes to
    /// the trash alone.
    fn picker_trash(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let paths = not_an_apps(paths);
        if !self.picker_local() || paths.is_empty() {
            return;
        }
        let tops = disk::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        let (mut moves, mut straight, mut failed) = (Vec::new(), 0, None);
        for path in &tops {
            let slot = self.journal().slot(path);
            match disk::move_path(path, &slot) {
                Ok(()) => moves.push((path.clone(), slot)),
                Err(_) => match self.host.trash(path) {
                    Ok(()) => straight += 1,
                    Err(e) => {
                        failed = Some(e);
                        continue;
                    }
                },
            }
            self.host.moved(path, None, cx);
        }
        let held = moves.len();
        if !moves.is_empty() {
            self.did(disk::Kind::Removed, moves);
        }
        let what = match tops.as_slice() {
            [one] => disk::path_name(one),
            many => count(many.len(), "{n} item", "{n} items"),
        };
        let key = if cfg!(target_os = "macos") { "⌘Z" } else { "Ctrl+Z" };
        match failed {
            Some(e) => self.picker_say(tf("not removed: {e}", &[("e", &e)]), true, cx),
            None if held == 0 && straight > 0 && cfg!(target_os = "windows") => self.picker_say(tf("{what} moved to the Recycle Bin", &[("what", &what)]), false, cx),
            None if held == 0 && straight > 0 => self.picker_say(tf("{what} moved to the Trash", &[("what", &what)]), false, cx),
            None => self.picker_say(tf("{what} removed. {key} puts it back", &[("what", &what), ("key", &key)]), false, cx),
        }
        self.chosen.clear();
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
        for from in disk::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>()) {
            if to_dir.starts_with(&from) {
                refused = Some(tf("{name} cannot be moved into itself", &[("name", &disk::path_name(&from))]));
                continue;
            }
            if copy {
                match disk::copy_into(&from, &to_dir) {
                    Ok(to) => made.push(to),
                    Err(why) => refused = Some(tf("{name} was not copied: {why}", &[("name", &disk::path_name(&from)), ("why", &why)])),
                }
                continue;
            }
            if from.parent() == Some(to_dir.as_path()) {
                continue;
            }
            let to = to_dir.join(from.file_name().unwrap_or_default());
            match disk::move_path(&from, &to) {
                Ok(()) => {
                    self.host.moved(&from, Some(&to), cx);
                    moves.push((from, to));
                }
                Err(why) => refused = Some(why),
            }
        }
        let landed: Vec<PathBuf> = moves.iter().map(|(_, to)| to.clone()).chain(made.iter().cloned()).collect();
        if !moves.is_empty() {
            self.did(disk::Kind::Moved, moves);
        }
        if !made.is_empty() {
            let back = made.iter().map(|to| (self.journal().slot(to), to.clone())).collect();
            self.did(disk::Kind::Copied, back);
        }
        match (refused, landed.as_slice()) {
            (Some(why), _) => self.picker_say(why, true, cx),
            (None, []) => {}
            (None, [one]) if copy => self.picker_say(tf("copied as {name}", &[("name", &disk::path_name(one))]), false, cx),
            (None, [one]) => self.picker_say(tf("{name} moved", &[("name", &disk::path_name(one))]), false, cx),
            (None, many) => self.picker_say(count(many.len(), "{n} item moved", "{n} items moved"), false, cx),
        }
        self.chosen = landed.iter().map(|p| p.to_string_lossy().to_string()).collect();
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
            match disk::copy_into(file, &to_dir) {
                Ok(to) => made.push(to),
                Err(why) => {
                    self.picker_say(tf("{name} was not copied in: {why}", &[("name", &disk::path_name(file)), ("why", &why)]), true, cx);
                    break;
                }
            }
        }
        if let Some(last) = made.last() {
            self.picker_say(tf("copied in as {name}", &[("name", &disk::path_name(last))]), false, cx);
        }
        if !made.is_empty() {
            self.chosen = made.iter().map(|p| p.to_string_lossy().to_string()).collect();
            let back = made.iter().map(|to| (self.journal().slot(to), to.clone())).collect();
            self.did(disk::Kind::Copied, back);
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
        for path in disk::tops_of(&paths.iter().map(PathBuf::from).collect::<Vec<_>>()) {
            let Some(dir) = path.parent().map(std::path::Path::to_path_buf) else { continue };
            match disk::copy_into(&path, &dir) {
                Ok(to) => made.push(to),
                Err(why) => {
                    self.picker_say(tf("{name} was not copied: {why}", &[("name", &disk::path_name(&path)), ("why", &why)]), true, cx);
                    break;
                }
            }
        }
        if let [one] = made.as_slice() {
            self.picker_say(tf("copied as {name}", &[("name", &disk::path_name(one))]), false, cx);
        }
        if !made.is_empty() {
            self.chosen = made.iter().map(|p| p.to_string_lossy().to_string()).collect();
            let back = made.iter().map(|to| (self.journal().slot(to), to.clone())).collect();
            self.did(disk::Kind::Copied, back);
        }
        self.picker_reload(cx);
    }

    /// Rename: the row's name in a field where it stands, all but its
    /// extension chosen, as a file manager has it; ↩ keeps it, Escape
    /// lets it be.
    fn picker_rename_start(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.picker_local() || cloud::is_app(&path) {
            return;
        }
        let name = step_name(&path);
        let stem = if std::path::Path::new(&path).is_dir() { name.len() } else { name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len()) };
        let field = Name::begin(&name, 0..stem, self.view == View::Icons, Self::rename_heard, window, cx);
        self.chosen = vec![path.clone()];
        self.name_tall.set(0.);
        self.renaming = Some((path, field));
        cx.notify();
    }

    fn rename_heard(&mut self, field: EntityId, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        // One let go of already says nothing more.
        if self.renaming.as_ref().is_none_or(|(_, n)| !n.is(field)) {
            return;
        }
        self.rename_keep(cx);
        if let Some(f) = self.focus.clone().filter(|_| back) {
            window.focus(&f, cx);
        }
    }

    /// A name being written goes on in the view come to, as that one has names.
    fn names_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.view == View::Icons;
        if let Some(name) = self.renaming.as_ref().map(|(_, n)| n.clone()).and_then(|n| n.turned(lines, Self::rename_heard, window, cx)) {
            self.renaming = self.renaming.take().map(|(path, _)| (path, name));
        }
        if let Some(name) = self.naming.clone().and_then(|n| n.turned(lines, Self::naming_heard, window, cx)) {
            self.naming = Some(name);
        }
    }

    /// The name being written is the file's: at Return, and when it is left
    /// for something else. One that cannot be a name, or none, leaves it the
    /// one it had.
    fn rename_keep(&mut self, cx: &mut Context<Self>) {
        let Some((path, field)) = self.renaming.take() else { return };
        let name = field.typed(cx).trim().to_string();
        let from = PathBuf::from(&path);
        if name.is_empty() || name.contains('/') || (cfg!(windows) && name.contains('\\')) || Some(name.as_str()) == from.file_name().and_then(|n| n.to_str()) {
            return cx.notify();
        }
        let to = from.with_file_name(&name);
        match disk::move_path(&from, &to) {
            Ok(()) => {
                self.host.moved(&from, Some(&to), cx);
                self.did(disk::Kind::Renamed, vec![(from, to.clone())]);
                self.renamed_here(&path, &to.to_string_lossy(), &name);
            }
            Err(why) => self.picker_say(why, true, cx),
        }
        self.picker_reload(cx);
    }

    /// The new name in the rows there are, at once and where the old one
    /// stood, with what was chosen and opened: the folder is read again after
    /// it, and until then its old name stood there for a moment.
    fn renamed_here(&mut self, from: &str, to: &str, name: &str) {
        let (old, dir) = (step_name(from), parent_of(from).unwrap_or_default());
        let named = |read: &mut Read| {
            if let Read::Ready(l) = read {
                let mut l2 = Listing::clone(l);
                if let Some(e) = l2.entries.iter_mut().find(|e| e.name == old) {
                    e.name = name.to_string();
                }
                *l = Rc::new(l2);
            }
        };
        if self.path == dir {
            named(&mut self.read);
        }
        if let Some(read) = self.kids.get_mut(&dir) {
            named(read);
        }
        let now = |p: &str| carried(p, from, to);
        for p in self.chosen.iter_mut().chain(self.trail.iter_mut()).chain(self.anchor.iter_mut()) {
            *p = now(p);
        }
        self.open = self.open.drain().map(|p| now(&p)).collect();
        self.col_scrolls = self.col_scrolls.drain().map(|(p, s)| (now(&p), s)).collect();
        self.kids = self
            .kids
            .drain()
            .map(|(p, read)| {
                let read = match read {
                    Read::Ready(l) if now(&l.path) != l.path => Read::Ready(Rc::new(Listing { path: now(&l.path), ..Listing::clone(&l) })),
                    read => read,
                };
                (now(&p), read)
            })
            .collect();
    }

    /// ⌘Z and ⌘⇧Z: the last thing done to this computer's files here, taken back or done again, and what came back
    /// chosen where it shows.
    fn picker_undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        if !self.picker_local() {
            return;
        }
        let hold = self.host.hold();
        let ran = if redo { self.journal().redo() } else { self.journal().undo() };
        let op = match ran {
            None => return self.picker_say(if redo { t("nothing to do again") } else { t("nothing to take back") }, false, cx),
            Some(Err((why, held))) => {
                self.flush(held);
                return self.picker_say(if redo { tf("not done again: {why}", &[("why", &why)]) } else { tf("not taken back: {why}", &[("why", &why)]) }, true, cx);
            }
            Some(Ok(op)) => op,
        };
        // Out of the holding folder is out of the trash, and into it in.
        if op.kind == disk::Kind::Removed && self.host.trashes() {
            let slots = op.moves.iter().map(|(_, slot)| slot.clone()).collect();
            if redo { crate::held::removed(slots) } else { crate::held::came_back(slots) }
        }
        let mut back = Vec::new();
        for (before, after) in &op.moves {
            let (from, to) = if redo { (before, after) } else { (after, before) };
            match (from.starts_with(&hold), to.starts_with(&hold)) {
                (false, true) => self.host.moved(from, None, cx),
                (true, false) => back.push(to.to_string_lossy().to_string()),
                _ => {
                    self.host.moved(from, Some(to), cx);
                    back.push(to.to_string_lossy().to_string());
                }
            }
        }
        self.chosen = back;
        self.picker_reload(cx);
    }

    /// What a menu's choice does.
    fn picker_do(&mut self, what: PanelDo, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match what {
            PanelDo::Go(path) => self.picker_go(self.place.clone(), path, true, cx),
            PanelDo::Take(paths) => {
                self.chosen = paths;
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
            PanelDo::Reveal(path) => self.host.reveal(&PathBuf::from(path)),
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
        let picked = those(&rows, targets);
        let dirs: Vec<String> = picked.iter().filter(|r| r.entry.dir).map(|r| r.path.clone()).collect();
        let mut out: Vec<Option<(&'static str, SharedString, PanelDo, bool)>> = Vec::new();
        // What the panel is for, named apart from Open, which goes into
        // a folder: a folder is taken as the window's title says.
        let (icon, word) = (self.ask.icon, if self.ask.folder() { self.ask.title.clone() } else { self.ask.word.clone() });
        if picked.is_empty() {
            let here = self.picker_here();
            if self.ask.folder() {
                out.push(Some((icon, word, PanelDo::Take(Vec::new()), false)));
                out.push(None);
            }
            out.push(Some(if self.picker_places().contains(&here) {
                ("icons/pinned-off.svg", t("Unpin").into(), PanelDo::Unpin(vec![here.clone()]), false)
            } else {
                ("icons/pin.svg", t("Pin").into(), PanelDo::Place(vec![here.clone()]), false)
            }));
            out.push(Some(("icons/link.svg", t("Copy Path").into(), PanelDo::CopyPath(vec![here.clone()]), false)));
            if local {
                out.push(Some(("icons/folder-search.svg", t(REVEAL_LABEL).into(), PanelDo::Reveal(here), false)));
            }
            if self.makes() {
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
        let takes = match self.ask.want {
            Want::Folder => picked.len() == 1 && picked[0].entry.dir,
            Want::Files { many: true } => picked.iter().any(|r| !r.entry.dir),
            Want::Files { many: false } => picked.len() == 1 && !picked[0].entry.dir,
            Want::Save { .. } => false,
        };
        if takes {
            out.push(Some((icon, word, PanelDo::Take(targets.to_vec()), false)));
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
                out.push(Some(("icons/folder-search.svg", t(REVEAL_LABEL).into(), PanelDo::Reveal(one.path.clone()), false)));
            }
            if targets.iter().any(|p| cloud::is_app(p)) {
                return out;
            }
            out.push(None);
            if let [one] = picked.as_slice() {
                out.push(Some(("icons/pencil-simple.svg", t("Rename").into(), PanelDo::Rename(one.path.clone()), false)));
            }
            out.push(Some(("icons/copy-plus.svg", t("Duplicate").into(), PanelDo::Duplicate(targets.to_vec()), false)));
            out.push(None);
            let trash = if cfg!(target_os = "windows") { t("Move to Recycle Bin") } else { t("Move to Trash") };
            out.push(Some(("icons/trash.svg", trash.into(), PanelDo::Trash(targets.to_vec()), true)));
        }
        out
    }

    /// The menu a right press opens, where it was pressed and kept in the
    /// window; over everything, it takes every press while open, and one
    /// off it only shuts it.
    fn picker_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let open = self.menu.is_some();
        let (t, moving) = self.motion.stands("menu", open);
        if !open && !moving {
            return None;
        }
        let (at, targets, hung) = self.menu.clone().or_else(|| self.menu_was.clone())?;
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
                    let held = if danger { (theme.danger, theme.danger_foreground) } else { (theme.primary, theme.primary_foreground) };
                    menu = menu.child(
                        menu_row(format!("browser-menu-{ix}").into(), ink, held)
                            .h(px(28.))
                            .gap(px(8.))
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
        let menu = div().absolute().left(px(x)).top(px(y)).child(menu).opacity(t).when(moving, |d| d.child(next_frame()));
        if !open {
            return Some(menu.into_any_element());
        }
        // Its row is elsewhere in a window of another size.
        let this = cx.weak_entity();
        let menu = hanging(&hung, at, move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        }, menu);
        Some(
            div()
                .id("browser-menu-over")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.menu = None;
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
        let k = &e.keystroke;
        let (cmd, shift) = (k.modifiers.secondary(cx), k.modifiers.shift);
        if self.replacing.is_some() {
            if k.key == "escape" {
                self.replace(false, window, cx);
            }
            return cx.stop_propagation();
        }
        // Escape in the name of a new file is the panel's, and so are the
        // keys that go about the disk.
        let saving = self.saving.as_ref().is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window));
        if saving && k.key == "escape" && !self.crumbs && !self.ordering && !self.computers && self.menu.is_none() {
            cx.stop_propagation();
            return window.remove_window();
        }
        // ⌘1 to ⌘3: the three views, as the Finder has them, from the
        // search and the name of a new file too. A name being written is
        // finished first.
        if cmd && !shift && !k.modifiers.alt && self.naming.is_none() && self.renaming.is_none() {
            if let Some(v) = View::ALL.into_iter().find(|v| v.digit() == k.key) {
                self.picker_set_view(v, cx);
                cx.stop_propagation();
                return;
            }
        }
        let about = cmd && matches!(k.key.as_str(), "1" | "2" | "3" | "[" | "]" | "." | "w");
        let typing = (saving && !about && k.key != "escape") || self.search.as_ref().is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window)) || [self.naming.as_ref(), self.renaming.as_ref().map(|(_, n)| n)].into_iter().flatten().any(|n| n.has_keys(window, cx));
        if typing {
            if k.key == "escape" {
                if self.naming.take().is_some() || self.renaming.take().is_some() {
                    self.naming_failed = None;
                } else if let Some(s) = self.search.clone() {
                    s.update(cx, |s, cx| s.set_value("", window, cx));
                }
                if let Some(f) = self.focus.clone() {
                    window.focus(&f, cx);
                }
                cx.stop_propagation();
                cx.notify();
            } else if cmd && k.key == "w" {
                cx.stop_propagation();
                window.remove_window();
            }
            return;
        }
        if (self.crumbs || self.ordering || self.computers || self.menu.is_some()) && k.key == "escape" {
            (self.crumbs, self.ordering) = (false, false);
            self.computers = false;
            self.menu = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // The arrows, as each view lays its rows out.
        if self.view_key(k, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let rows: Vec<Row> = self.picker_rows(cx).iter().filter(|r| self.picker_takes(r)).cloned().collect();
        let last = self.anchor.clone().filter(|a| self.chosen.contains(a)).or_else(|| self.chosen.last().cloned());
        let at = last.as_ref().and_then(|c| rows.iter().position(|r| r.path == *c));
        let one = |p: &mut Browser, r: &Row| {
            p.chosen = vec![r.path.clone()];
            p.anchor = Some(r.path.clone());
        };
        let mut done = true;
        match k.key.as_str() {
            "down" if cmd => {
                if let Some(r) = at.map(|i| rows[i].clone()).filter(|r| r.entry.dir) {
                    self.picker_go(self.place.clone(), r.path, true, cx);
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
                    if !self.chosen.contains(&r.path) {
                        self.chosen.push(r.path.clone());
                    }
                    self.anchor = Some(r.path.clone());
                } else {
                    one(self, &r);
                }
                self.picker_reveal(&r.path, cx);
            }
            "right" | "left" => {
                if let Some(r) = at.map(|i| rows[i].clone()) {
                    let open = self.open.contains(&r.path);
                    if r.entry.dir && (open != (k.key == "right")) {
                        self.picker_twist(&r.path, cx);
                    } else if k.key == "left" && r.depth > 0 {
                        // To the folder it is in.
                        if let Some(up) = parent_of(&r.path).and_then(|u| rows.iter().find(|x| x.path == u).cloned()) {
                            one(self, &up);
                            self.picker_reveal(&up.path, cx);
                        }
                    }
                }
            }
            "[" if cmd => self.picker_step(false, cx),
            "]" if cmd => self.picker_step(true, cx),
            "a" if cmd => {
                self.chosen = rows.iter().map(|r| r.path.clone()).collect();
            }
            "backspace" | "delete" if cmd => {
                let paths = self.chosen.clone();
                self.picker_trash(paths, cx);
            }
            "z" if cmd && shift => self.picker_undo(true, cx),
            "z" if cmd => self.picker_undo(false, cx),
            "d" if cmd => {
                let paths = self.chosen.clone();
                self.picker_duplicate(paths, cx);
            }
            "enter" => self.picker_choose(window, cx),
            "escape" if !self.chosen.is_empty() => self.chosen.clear(),
            "escape" => window.remove_window(),
            "w" if cmd => window.remove_window(),
            "n" if cmd && shift => self.picker_new_folder(window, cx),
            "." if cmd && shift => self.hide = !self.hide,
            _ => match k.key_char.as_deref().filter(|c| !cmd && !k.modifiers.control && !c.trim().is_empty()) {
                Some(c) => {
                    let fresh = self.typed.1.is_none_or(|at| at.elapsed() > TYPED_FOR);
                    if fresh {
                        self.typed.0.clear();
                    }
                    self.typed.0.push_str(&c.to_lowercase());
                    self.typed.1 = Some(Instant::now());
                    let typed = self.typed.0.clone();
                    if let Some(r) = rows.iter().find(|r| step_name(&r.entry.name).to_lowercase().starts_with(&typed)).cloned() {
                        one(self, &r);
                        self.picker_reveal(&r.path, cx);
                    }
                }
                None => done = false,
            },
        }
        if done {
            self.save_as_chosen(window, cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn render_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        speak(self.host.language());
        self.known = self.host.computers(cx);
        if self.menu.is_some() {
            self.menu_was = self.menu.clone();
        }
        // A new folder starts with no search.
        if self.searched_in != self.path {
            self.searched_in = self.path.clone();
            if let Some(s) = self.search.clone().filter(|s| !s.read(cx).value().is_empty()) {
                s.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        self.names_turn(window, cx);
        // Name's width at this draw: as dragged, else as the longest name
        // showing needs, between its default and its most; never more
        // than the pane leaves it, never under its least.
        let pane = f32::from(window.viewport_size().width) - f32::from(SIDE_W);
        let room = pane - 2. * LIST_X - 2. * CELL_X - 2. * COL_GAP - self.cols.size - self.cols.date;
        let want = match self.cols.name {
            Some(w) => w,
            None => self.picker_name_fit(window, cx).clamp(NAME_W, NAME_MAX),
        };
        self.name_now = want.min(room).max(NAME_MIN);
        self.pane_h = f32::from(window.viewport_size().height);
        self.view_prepare(pane, cx);
        let dragging = self.col_drag.is_some();
        let mut root = self
            .host
            .root(div().id("browser-window"))
            .key_context(PANEL_CONTEXT)
            .size_full()
            .relative()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_size(px(13.))
            .when(dragging, |d| d.cursor(CursorStyle::ResizeLeftRight))
            .on_action(cx.listener(|this, _: &NewFolder, window, cx| this.picker_new_folder(window, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.picker_key(e, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.picker_col_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.picker_col_let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.picker_col_let_go(cx)));
        if let Some(f) = &self.focus {
            root = root.track_focus(f);
        }
        let body = match self.view {
            View::List => self.picker_list(cx),
            _ => self.view_body(cx),
        };
        let pane = v_flex().flex_1().min_w_0().min_h_0().relative().child(self.picker_top(cx)).child(body).children(self.save_strip(cx)).child(self.picker_foot(cx)).children(self.picker_crumbs(cx)).children(self.picker_orders(cx));
        root.child(h_flex().size_full().items_stretch().child(self.picker_side(cx)).child(pane)).children(self.picker_computers(cx)).children(self.picker_menu(window, cx)).children(self.replace_card(cx)).into_any_element()
    }

    /// How wide Name's column must be for the longest name showing,
    /// counted again only when what shows changes.
    fn picker_name_fit(&mut self, window: &Window, cx: &App) -> f32 {
        let q = self.search.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default();
        let rows = self.picker_rows(cx);
        let key = (self.serial, self.fold_serial, self.hide, q, rows.len());
        if let Some((k, w)) = &self.name_fit {
            if *k == key {
                return *w;
            }
        }
        let font = font(cx.theme().font_family.clone());
        let home = self.homes.get(&self.place).map(|(h, _)| h.clone());
        let mut most = 0f32;
        // The widest name is among the longest: those are shaped, not all
        // of a folder of thousands, whose first draw took a tenth of a
        // second to shape every name.
        let mut rows: Vec<&Row> = rows.iter().collect();
        if rows.len() > FIT_SHAPED {
            rows.sort_by_cached_key(|r| std::cmp::Reverse(r.depth * 4 + folder_title(&r.path, home.as_deref()).chars().count()));
            rows.truncate(FIT_SHAPED);
        }
        for r in rows {
            let text = folder_title(&r.path, home.as_deref());
            let run = TextRun { len: text.len(), font: font.clone(), color: black(), background_color: None, underline: None, strikethrough: None };
            let w = f32::from(window.text_system().shape_line(text.into(), px(13.), &[run], None).width);
            most = most.max(STEP * r.depth as f32 + TWIST_W + ICON_W + ICON_GAP + w + 10.);
        }
        self.name_fit = Some((key, most));
        most
    }

    /// A column's edge held and moved: the column as wide as the pointer
    /// makes it, between its least and its most.
    fn picker_col_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((ix, x0, w0)) = self.col_drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.picker_col_let_go(cx);
            return;
        }
        let w = w0 + f32::from(e.position.x) - x0;
        let c = &mut self.cols;
        match ix {
            0 => c.name = Some(w.clamp(NAME_MIN, NAME_MOST)),
            1 => c.size = w.clamp(SIZE_MIN, COL_MOST),
            _ => c.date = w.clamp(DATE_MIN, COL_MOST),
        }
        cx.notify();
    }

    fn picker_col_let_go(&mut self, cx: &mut Context<Self>) {
        if self.col_drag.take().is_some() {
            self.keep(cx);
            cx.notify();
        }
    }

    /// A column back as it was: Name fitting the names, the others at
    /// their default.
    fn picker_col_reset(&mut self, ix: usize, cx: &mut Context<Self>) {
        let c = &mut self.cols;
        match ix {
            0 => c.name = None,
            1 => c.size = SIZE_W,
            _ => c.date = DATE_W,
        }
        self.col_drag = None;
        self.keep(cx);
        cx.notify();
    }

    /// The width of a column at this draw.
    fn picker_col_w(&self, ix: usize) -> f32 {
        match ix {
            0 => self.name_now,
            1 => self.cols.size,
            _ => self.cols.date,
        }
    }

    /// The places of the computer showing: as the person made them, else
    /// as they are to begin with.
    fn picker_places(&self) -> Vec<String> {
        self.places.get(self.place.as_deref().unwrap_or("")).cloned().unwrap_or_else(|| self.picker_places_own())
    }

    /// The places a computer begins with: its home, the Desktop, Documents and
    /// Downloads in it, in the Finder's order, and on a Mac its iCloud Drive,
    /// which is nowhere a person would look for it on the disk.
    fn picker_places_own(&self) -> Vec<String> {
        let p = self;
        let Some((home, names)) = p.homes.get(&p.place) else { return Vec::new() };
        let first = FIRST.iter().filter(|first| names.iter().any(|n| n == *first)).map(|name| join(home, name));
        std::iter::once(home.clone()).chain(first).chain(p.cloud.clone().filter(|_| p.place.is_none())).collect()
    }

    /// Places a person made their own before Desktop and Downloads were among
    /// the first are given the two, once.
    /// Whether they were.
    fn places_given(&mut self) -> bool {
        let key = self.place.clone().unwrap_or_default();
        // Of another computer nothing is known until its home is read.
        let Some((home, names)) = self.homes.get(&self.place).filter(|(_, names)| !names.is_empty()) else { return false };
        let Some(list) = self.places.get_mut(&key).filter(|_| !self.given.contains(&key)) else { return false };
        give(list, home, |name| names.iter().any(|n| n == name).then(|| join(home, name)));
        self.given.insert(key.clone());
        // Theirs are the first ones now, and those they stay.
        if self.places.get(&key).is_some_and(|list| *list == self.picker_places_own()) {
            self.places.remove(&key);
        }
        true
    }

    /// Whether the person has made any computer's places their own.
    pub(crate) fn places_made(&self) -> bool {
        !self.places.is_empty()
    }

    /// Every computer's places as they are to begin with (Settings,
    /// Files).
    pub(crate) fn places_reset(&mut self, cx: &mut Context<Self>) {
        let old = self.picker_places();
        self.places.clear();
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
        let key = self.place.clone().unwrap_or_default();
        // Those a person makes now are made with the first ones in sight.
        self.given.insert(key.clone());
        // Back as they began, they are the computer's again.
        if list == self.picker_places_own() {
            self.places.remove(&key);
        } else {
            self.places.insert(key, list);
        }
        self.picker_places_moved(old, cx);
    }

    /// The places of the computer showing go from what they were to what
    /// they are, in motion, and are kept.
    fn picker_places_moved(&mut self, old: Vec<String>, cx: &mut Context<Self>) {
        let list = self.picker_places();
        let key = self.place.clone().unwrap_or_default();
        let now = Instant::now();
        let p = &mut *self;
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
        self.keep(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOLD_ANIM + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                let p = &mut *this;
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
        self.picker_rows(cx).iter().filter(|r| r.entry.dir && paths.contains(&r.path)).map(|r| r.path.clone()).collect()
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
        let p = self;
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
                .child(row_plate(6., (false, false)).bg(ground(&group, on, theme.sidebar_accent.opacity(0.5), theme.sidebar_accent)))
                .child(hover_layer(group))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if on { theme.foreground } else { theme.sidebar_foreground }).child(name))
        };
        let accent = theme.link;
        let line_icon = |path: &'static str| Icon::default().path(path).with_size(px(15.)).text_color(accent).into_any_element();
        let mut side = v_flex().pb(px(12.)).child(self.picker_switch(cx)).child(self.picker_places_block(&here, home.as_deref(), cx));
        let pinned = self.picker_places();
        // Recent leaves out what is pinned: a folder is shown once, under
        // Pinned. One just pinned shrinks away here as it grows in there,
        // and one just let go grows back in.
        let key = p.place.clone().unwrap_or_default();
        let mut recent: Vec<(String, Option<bool>)> = Vec::new();
        for path in self.host.recent(p.place.as_deref(), cx) {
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
        let (head, head_moving) = self.motion.stands(&format!("recent-{key}"), any);
        if any || head_moving {
            // As tall as Pinned's head, whose pin button sets its height.
            let words = h_flex().h(px(RECENT_HEAD_H)).px(px(SWITCH_IN)).pt(px(14.)).pb(px(3.)).items_center().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Recent"));
            side = side.child(div().overflow_hidden().flex_shrink_0().h(px(RECENT_HEAD_H * head)).opacity(head).child(words).when(head_moving, |d| d.child(next_frame())));
        }
        for (path, motion) in recent {
            let on = motion.is_none() && path == here;
            let (place, to) = (p.place.clone(), path.clone());
            let group = SharedString::from(format!("browser-recent-g-{path}"));
            let pin = self.picker_pin(SharedString::from(format!("browser-recent-pin-{path}")), path.clone(), motion == Some(false), group.clone(), cx);
            let row = row(format!("browser-recent-{path}").into(), line_icon(place_icon(&path, home.as_deref())), folder_title(&path, home.as_deref()), on, group).child(pin).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), to.clone(), true, cx)));
            let wrap = div().overflow_hidden().flex_shrink_0().child(row);
            // Off its own clock on a box with no id, so the row and its pin
            // keep their ids as it comes to rest (`the design standard`, A motion
            // keeps no id).
            side = side.child(match motion {
                Some(coming) => {
                    let at = if coming {
                        p.places_gone.iter().find(|(k, x, _, _)| *k == key && *x == path).map(|(_, _, _, at)| *at)
                    } else {
                        p.places_coming.get(&path).map(|(at, _)| *at)
                    };
                    let t = toward(coming, at.map(|at| run(at, FOLD_ANIM).0).unwrap_or(1.));
                    wrap.h(px(PLACE_H * t)).opacity(t).child(next_frame()).into_any_element()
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
            div().relative().flex_1().min_h_0().child(div()
                .id("browser-side")
                .size_full()
                .px(px(10.))
                .overflow_y_scroll()
                .track_scroll(&self.side_scroll)
                .on_drop(cx.listener(|this, d: &DragPlace, _, cx| this.picker_place_put(d.path.clone(), None, cx)))
                .on_drop(cx.listener(|this, d: &DragItems, _, cx| {
                    for dir in this.picker_folders_of(&d.paths, cx) {
                        this.picker_place_put(dir, None, cx);
                    }
                }))
                .child(side))
                .vertical_scrollbar(&self.side_scroll),
        )
        .into_any_element()
    }

    /// The computer showing, drawn as the main window's sidebar draws it
    /// at its foot: on a card, its icon in its link's color, its name and
    /// the sign of a list, which lists the computers there are. Where
    /// only this computer can be asked for, the card alone.
    fn picker_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let p = self;
        let (icon, tint) = self.place_look(p.place.as_deref());
        let name = self.place_name(p.place.as_deref());
        let many = p.ask.remote && !p.known.is_empty();
        let card = if theme.mode.is_dark() { theme.background.opacity(0.55) } else { theme.background };
        h_flex()
            .id("browser-switch")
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
                    .child(row_plate(8., (false, false)).inset_0().bg(ground("browser-switch", p.computers, theme.sidebar_accent.opacity(0.5), theme.sidebar_accent)))
                    .child(hover_layer("browser-switch"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.computers = !this.computers;
                        this.computers_scroll.set_offset(Point::default());
                        (this.crumbs, this.ordering) = (false, false);
                        cx.notify();
                    }))
            })
            .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(Icon::default().path(icon).with_size(px(15.)).text_color(tint.unwrap_or(theme.link))))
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
        let p = self;
        let (out, moving) = self.motion.stands("computers", p.computers);
        if !p.computers && !moving {
            return None;
        }
        let mut rows: Vec<(f32, AnyElement)> = Vec::new();
        for (place, name) in std::iter::once((None, t("This computer").to_string())).chain(p.known.iter().map(|c| (Some(c.id.clone()), c.name.clone()))) {
            let (icon, tint) = self.place_look(place.as_deref());
            let on = place == p.place;
            let to = place.clone();
            rows.push((
                28.,
                menu_row(format!("browser-computer-{}", place.as_deref().unwrap_or("")).into(), theme.foreground, (theme.primary, theme.primary_foreground))
                    .h(px(28.))
                    .gap(px(8.))
                    .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(Icon::default().path(icon).with_size(px(15.)).when_some(tint, |i, c| i.text_color(c))))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().w(px(12.)).flex().flex_shrink_0().justify_center().when(on, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(12.)))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.computers = false;
                        if this.place != to {
                            let start = this.last.get(&(this.ask.key, to.clone())).cloned().unwrap_or_default();
                            this.picker_go(to.clone(), start, true, cx);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            ));
        }
        let top = if cfg!(target_os = "macos") { BAR_H - 8. } else { 8. } + SWITCH_H + 4.;
        // Flush with the switcher, its icons and names in the switcher's
        // columns (`SWITCH_IN`).
        let menu = drop_card(260., rows, self.pane_h - top, &self.computers_scroll, &theme);
        let menu = div().absolute().left(px(10.)).top(px(top)).child(menu).opacity(out).when(moving, |d| d.child(next_frame()));
        Some(
            div()
                .id("browser-computers-over")
                .absolute()
                .inset_0()
                .when(p.computers, |d| {
                    let shut = |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                        this.computers = false;
                        cx.notify();
                    };
                    d.occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut))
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
        let p = self;
        let accent = theme.link;
        let list = self.picker_places();
        let key = p.place.clone().unwrap_or_default();
        let ready = matches!(p.read, Read::Ready(_)) && !here.is_empty();
        let can_add = ready && !list.iter().any(|x| x == here);
        let head = h_flex()
            .id("browser-places-head")
            .px(px(SWITCH_IN))
            .pt(px(14.))
            .pb(px(3.))
            .items_center()
            .relative()
            .child(hover_layer("browser-places-head"))
            .child(div().flex_1().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(t("Pinned")))
            .when(can_add, |d| {
                let path = here.to_string();
                d.child(
                    div()
                        .id("browser-place-add")
                        .size(px(16.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .relative()
                        .text_color(mix(theme.muted_foreground, theme.foreground, lit("browser-place-add")))
                        .opacity(lit("browser-places-head"))
                        .lights("browser-place-add", theme.sidebar_accent)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .managed_tooltip(|window, cx| tip(t("Pin"), window, cx))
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
            let group = SharedString::from(format!("browser-place-{path}"));
            let mut row = h_flex()
                .id(SharedString::from(format!("browser-place-row-{path}")))
                .h(px(PLACE_H))
                .px(px(SWITCH_IN))
                .gap(px(8.))
                .items_center()
                .relative()
                .child(row_plate(6., (false, false)).bg(ground(&group, on, theme.sidebar_accent.opacity(0.5), theme.sidebar_accent)))
                .child(hover_layer(group.clone()))
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if on { theme.foreground } else { theme.sidebar_foreground }).child(name.clone()));
            if !going {
                let (go, gone, onto, dragged) = (path.clone(), path.clone(), path.clone(), path.clone());
                let place = p.place.clone();
                row = row
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), go.clone(), true, cx)))
                    .on_drag(DragPlace { path: dragged }, move |_, _, _, cx| cx.new(|_| Ghost(name.clone())))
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
                    .child(self.picker_pin(SharedString::from(format!("browser-place-pin-{path}")), gone, true, group.clone(), cx));
            }
            // In motion: growing in, shrinking away, or sliding from where
            // it stood.
            let coming = p.places_coming.get(&path).copied().filter(|(at, _)| !going && at.elapsed() < FOLD_ANIM);
            let slide = p.places_slide.get(&path).copied().filter(|(_, at, _)| !going && at.elapsed() < FOLD_ANIM);
            let wrap = div().overflow_hidden().flex_shrink_0().child(row);
            block = block.child(if going {
                let serial = p.places_gone.iter().position(|(_, x, _, _)| *x == path).unwrap_or(0);
                wrap.with_animation(ElementId::Name(format!("browser-place-out-{path}-{serial}").into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), |d, t| d.h(px(PLACE_H * (1. - t))).opacity(1. - t)).into_any_element()
            // Coming and sliding, off their own clocks on the box with no id,
            // so the row and its pin keep their ids as they come to rest
            // (`the design standard`, A motion keeps no id).
            } else if let Some((at, _)) = coming {
                let t = run(at, FOLD_ANIM).0;
                wrap.h(px(PLACE_H * t)).opacity(t).child(next_frame()).into_any_element()
            } else if let Some((rows, at, _)) = slide {
                let t = run(at, FOLD_ANIM).0;
                wrap.overflow_hidden().relative().top(px(rows * PLACE_H * (1. - t))).child(next_frame()).into_any_element()
            } else {
                wrap.into_any_element()
            });
        }
        let tint = accent.opacity(0.08);
        div()
            .id("browser-places")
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
        let key = id.clone();
        div()
            .id(id)
            .size(px(18.))
            .flex_shrink_0()
            .rounded(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .when(!is_pinned, |d| d.opacity(lit(&group)))
            .inks(key, theme.muted_foreground, theme.foreground)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .managed_tooltip(move |window, cx| tip(if is_pinned { t("Unpin") } else { t("Pin") }, window, cx))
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
        let p = self;
        let well = gpui_component::input::ground(&theme);
        let wash = theme.foreground.opacity(if dark { 0.12 } else { 0.1 });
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
                .relative()
                .when(on, |d| d.cursor_pointer().lights(id, wash))
                .child(Icon::default().path(icon).with_size(px(15.)))
        };
        let nav = h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .rounded(px(7.))
            .overflow_hidden()
            .bg(well)
            .items_center()
            .child(arrow("browser-back", "icons/chevron-left.svg", !p.back.is_empty(), true).on_click(cx.listener(|this, _, _, cx| this.picker_step(false, cx))))
            .child(div().w(px(1.)).h(px(14.)).bg(theme.foreground.opacity(0.14)))
            .child(arrow("browser-ahead", "icons/chevron-right.svg", !p.ahead.is_empty(), false).on_click(cx.listener(|this, _, _, cx| this.picker_step(true, cx))));
        let name = if p.path.is_empty() { String::new() } else { step_name(&p.path) };
        let folder = div()
            .id("browser-folder")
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
            .lights_or("browser-folder", p.crumbs, well, wash)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.crumbs = !this.crumbs && !this.path.is_empty();
                this.ordering = false;
                this.folder_hung = Hung::default();
                this.crumbs_scroll.set_offset(Point::default());
                this.computers = false;
                cx.notify();
            }))
            .child(icons::icon(self.host.icon(&name, true, false, dark), px(16.)).flex_shrink_0())
            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .child(Icon::default().path("icons/chevrons-up-down.svg").with_size(px(12.)).flex_shrink_0().text_color(theme.muted_foreground))
            .child({
                let at = p.folder_at.clone();
                canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
            })
            .child(mark("browser-folder"));
        let search = p.search.as_ref().map(|s| {
            h_flex()
                .id("browser-search")
                .track_focus(&s.read(cx).focus_handle(cx))
                .w(px(180.))
                .min_w(px(96.))
                .flex_shrink(1.)
                .h(px(28.))
                .px(px(8.))
                .gap(px(5.))
                .items_center()
                .rounded(px(7.))
                .bg(well)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Icon::default().path("icons/search.svg").with_size(px(13.)).text_color(theme.muted_foreground))
                .child(div().flex_1().min_w_0().child(Input::new(s).appearance(false).bordered(false).px_0()))
        });
        Self::drag_region(h_flex().h(px(BAR_H)).flex_shrink_0().px(px(14.)).gap(px(10.)).items_center(), cx)
            .child(nav)
            // The search gives way before the folder's name does.
            .child(div().flex_1().min_w(px(148.)).flex().justify_center().child(folder))
            .child(self.picker_views(cx))
            .child(self.picker_order(cx))
            .children(search)
            .into_any_element()
    }

    /// The folders the one showing is in, from it up to the top, then the
    /// computer, which goes to its home: under the folder's button, over
    /// everything, gone at a press anywhere else.
    fn picker_crumbs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let p = self;
        let (t, moving) = self.motion.stands("crumbs", p.crumbs);
        if !p.crumbs && !moving {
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
            menu_row(id, theme.foreground, (theme.primary, theme.primary_foreground))
                .h(px(26.))
                .gap(px(7.))
                .child(div().w(px(16.)).flex().flex_shrink_0().justify_center().child(icon))
                .child(div().flex_1().min_w_0().truncate().child(name))
                // The tick at the row's end, as the computers' list has
                // it: before the icon it pushed the list out past its
                // button's left edge to line the icons up.
                .child(div().w(px(12.)).flex().flex_shrink_0().justify_center().when(on, |d| d.child(Icon::default().path("icons/check.svg").with_size(px(12.)))))
        };
        let mut rows: Vec<(f32, AnyElement)> = Vec::new();
        for (ix, path) in steps.into_iter().enumerate() {
            let name = step_name(&path);
            let icon = icons::icon(self.host.icon(&name, true, false, dark), px(16.)).into_any_element();
            let place = p.place.clone();
            rows.push((26., item(format!("browser-crumb-{ix}").into(), icon, name, ix == 0).on_click(cx.listener(move |this, _, _, cx| {
                if this.path != path {
                    this.picker_go(place.clone(), path.clone(), true, cx);
                } else {
                    this.crumbs = false;
                    cx.notify();
                }
            })).into_any_element()));
        }
        let (icon, tint) = self.place_look(p.place.as_deref());
        let computer = self.place_name(p.place.as_deref());
        let place = p.place.clone();
        rows.push((9., div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme.border).into_any_element()));
        rows.push((
            26.,
            item("browser-crumb-computer".into(), Icon::default().path(icon).with_size(px(15.)).when_some(tint, |i, c| i.text_color(c)).into_any_element(), computer, false).on_click(cx.listener(move |this, _, _, cx| this.picker_go(place.clone(), String::new(), true, cx))).into_any_element(),
        ));
        // Under the folder's button, flush with its left edge, as the
        // computers' list is under theirs, and kept inside the pane.
        let (x, y) = match p.folder_at.get() {
            // Flush with the button, its icons and names in the button's
            // columns (`FOLDER_IN`).
            Some(b) => (f32::from(b.left()) - f32::from(SIDE_W), f32::from(b.bottom()) + 4.),
            None => (14., BAR_H - 8.),
        };
        let x = x.min(p.pane_w - CRUMBS_W - 8.).max(8.);
        let menu = drop_card(CRUMBS_W, rows, self.pane_h - y, &self.crumbs_scroll, &theme);
        let menu = div().absolute().left(px(x)).top(px(y)).child(menu).opacity(t).when(moving, |d| d.child(next_frame()));
        let menu = match p.folder_at.get().filter(|_| p.crumbs) {
            Some(at) => {
                let this = cx.weak_entity();
                hanging(&p.folder_hung, at, move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.crumbs = false;
                        cx.notify();
                    });
                }, menu)
                .into_any_element()
            }
            None => menu.into_any_element(),
        };
        Some(
            div()
                .id("browser-crumbs-over")
                .absolute()
                .inset_0()
                // Every press is its own while it is open: one off it only
                // shuts it, the folder's button too, which would open it
                // again.
                .when(p.crumbs, |d| {
                    let shut = |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                        this.crumbs = false;
                        cx.notify();
                    };
                    d.occlude().on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut))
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
        let held = self.col_drag.map(|(ix, _, _)| ix);
        let line = theme.border;
        let bright = theme.primary.opacity(0.6);
        let grip = |ix: usize| {
            div()
                .id(("browser-grip", ix))
                .w(px(COL_GAP))
                .h(px(HEAD_H))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .relative()
                .child(hover_layer(format!("browser-grip-{ix}")))
                .child(div().w(px(1.)).h(px(14.)).bg(if held == Some(ix) { bright } else { mix(line, bright, lit(&format!("browser-grip-{ix}"))) }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            this.picker_col_reset(ix, cx);
                        } else {
                            this.col_drag = Some((ix, f32::from(ev.position.x), this.picker_col_w(ix)));
                            cx.notify();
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
            .child(self.picker_head_cell(0, cx))
            .child(grip(0))
            .child(self.picker_head_cell(1, cx))
            .child(grip(1))
            .child(self.picker_head_cell(2, cx))
            .child(grip(2))
            .child(div().flex_1());
        let body: AnyElement = match &self.read {
            Read::Asking | Read::Failed(_) => self.picker_waiting(cx).unwrap_or_else(|| div().into_any_element()),
            Read::Ready(listing) => {
                let listing = listing.clone();
                let searching = self.search.as_ref().is_some_and(|s| !s.read(cx).value().trim().is_empty());
                let flat = self.picker_rows(cx);
                let mut rows = v_flex();
                if let Some(input) = self.naming.clone() {
                    rows = rows.child(self.picker_naming_row(&input, cx));
                }
                // At rest the rows are the flat list's, and only those in
                // sight are built, with room for the rest above and below: a
                // folder of 3,000 built each row at every draw. While a folder opens or shuts, or a row comes
                // or goes, the tree is built whole, each row where the
                // motion has it.
                let p = self;
                let moving = !searching && flat.len() <= MOVES_MOST && (p.folds.values().any(|(_, at, _)| at.elapsed() < FOLDER_ANIM) || p.rows_coming.values().any(|at| at.elapsed() < FOLDER_ANIM) || p.rows_gone.iter().any(|(_, _, _, at)| at.elapsed() < FOLDER_ANIM));
                if moving {
                    rows = rows.children(self.picker_level(&listing.path, &listing.entries, 0, &flat, cx));
                } else {
                    let len = flat.len();
                    let lead = if p.naming.is_some() { ROW_H } else { 0. };
                    let room = f32::from(p.scroll.bounds().size.height);
                    let room = if room > 0. { room } else { 1200. };
                    let at = (scrolled(&p.scroll, lead + len as f32 * ROW_H, room) - lead).max(0.);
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
                    .id(SharedString::from(format!("browser-content-{}", self.serial)))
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
                            if std::mem::take(&mut this.row_pressed) {
                                return;
                            }
                            if let Some(f) = this.focus.clone() {
                                window.focus(&f, cx);
                            }
                            if !this.chosen.is_empty() {
                                this.chosen.clear();
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            if std::mem::take(&mut this.row_pressed) {
                                return;
                            }
                            this.chosen.clear();
                            this.crumbs = false;
                            this.menu = Some((ev.position, Vec::new(), Hung::default()));
                            cx.notify();
                        }),
                    )
                    .on_drop(cx.listener(|this, d: &DragItems, window, cx| {
                        let dir = this.path.clone();
                        this.picker_move(d.paths.clone(), dir, window.modifiers().alt, cx);
                    }))
                    .on_drop(cx.listener(|this, d: &ExternalPaths, _, cx| {
                        let dir = this.path.clone();
                        this.picker_copy_in(d.paths(), dir, cx);
                    }))
                    .with_animation(ElementId::Name(format!("browser-fade-{}-{}-list", self.serial, self.orders).into()), Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()), |d, t| d.opacity(t));
                let ground = theme.background;
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("browser-scroll").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(content))
                    .child(edge_fade(&self.scroll, ground, true))
                    .child(edge_fade(&self.scroll, ground, false))
                    .vertical_scrollbar(&self.scroll)
                    .into_any_element()
            }
        };
        v_flex().flex_1().min_h_0().child(head).child(div().h(px(1.)).flex_shrink_0().bg(theme.border.opacity(0.7))).child(body).into_any_element()
    }

    /// Where the folder is not read: while a remote's is asked for, it
    /// says so; one that could not be read says why.
    fn picker_waiting(&self, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        match &self.read {
            Read::Asking => {
                let words: SharedString = match &self.place {
                    Some(id) => tf("Asking {remote}…", &[("remote", &self.place_name(Some(id)))]).into(),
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
        let len = entries.iter().filter(|e| shown(e, self.hide)).count();
        let gone: Vec<(usize, Row, u64)> = self
            .rows_gone
            .iter()
            .enumerate()
            .filter(|(_, (d, _, r, at))| d == dir && r.depth == depth && at.elapsed() < FOLDER_ANIM)
            .map(|(n, (_, ix, r, _))| ((*ix).min(len), r.clone(), n as u64))
            .collect();
        let ghost = |out: &mut Vec<AnyElement>, at: usize, this: &Self, cx: &mut Context<Self>| {
            for (_, r, n) in gone.iter().filter(|(ix, _, _)| *ix == at) {
                let row = this.picker_row(r, &[], cx);
                out.push(div().overflow_hidden().flex_shrink_0().child(row).with_animation(ElementId::Name(format!("browser-row-out-{}-{n}", r.path).into()), Animation::new(FOLDER_ANIM).with_easing(ease_out_quint()), |d, t| d.h(px(ROW_H * (1. - t))).opacity(1. - t)).into_any_element());
            }
        };
        let mut at = 0usize;
        for e in entries.iter().filter(|e| shown(e, self.hide)) {
            ghost(&mut out, at, self, cx);
            at += 1;
            let path = join(dir, &e.name);
            let row = self.picker_row(&Row { path: path.clone(), entry: e.clone(), depth }, flat, cx);
            out.push(match self.rows_coming.get(&path).filter(|t| t.elapsed() < FOLDER_ANIM) {
                // Off its own clock on a box with no id, so the row keeps its
                // id as it comes to rest (`the design standard`, A motion keeps no id).
                Some(at) => {
                    let t = run(*at, FOLDER_ANIM).0;
                    div().overflow_hidden().flex_shrink_0().h(px(ROW_H * t)).opacity(t).child(row).child(next_frame()).into_any_element()
                }
                None => row,
            });
            if !e.dir {
                continue;
            }
            let open = self.open.contains(&path);
            let fold = self.folds.get(&path).copied().filter(|(_, at, _)| at.elapsed() < FOLDER_ANIM);
            if !open && fold.is_none() {
                continue;
            }
            let Some(Read::Ready(l)) = self.kids.get(&path) else { continue };
            let l = l.clone();
            let inner = self.picker_level(&path, &l.entries, depth + 1, flat, cx);
            let n = count_rows(self, &path, &l.entries) as f32;
            let body = v_flex().overflow_hidden().children(inner);
            out.push(match fold {
                Some((opening, at, _)) => {
                    let t = toward(opening, run(at, FOLDER_ANIM).0);
                    body.h(px(n * ROW_H * t)).opacity(t).child(next_frame()).into_any_element()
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
        let on = live && self.chosen.contains(&r.path);
        // Where it stands among the rows, for whether the rows beside it
        // are chosen too: asked only of a chosen row. Asked of every row,
        // the walk made a folder of 3,000 rows millions of comparisons a
        // frame.
        let ix = if on { flat.iter().position(|x| x.path == r.path) } else { None };
        let near = |d: isize| ix.and_then(|i| flat.get((i as isize + d) as usize).filter(|_| i as isize + d >= 0)).is_some_and(|x| self.chosen.contains(&x.path));
        let joined = (on && near(-1), on && near(1));
        let open = r.entry.dir && self.open.contains(&r.path);
        // Chosen, on the accent: filled in the light appearance, its words
        // in the accent's ink; in the dark, a deep wash of it under the
        // page's ink, which the light accent's own ink cannot be read on.
        let (sel, ink, quiet) = match (on, dark) {
            (true, false) => (theme.primary, theme.primary_foreground, theme.primary_foreground.opacity(0.8)),
            (true, true) => (theme.primary.opacity(0.42), theme.foreground, theme.foreground.opacity(0.75)),
            _ => (theme.primary, theme.foreground, theme.muted_foreground),
        };
        let size: SharedString = if r.entry.dir { "--".into() } else { r.entry.size.map(human_size).unwrap_or_default().into() };
        let changed: SharedString = r.entry.modified.map(day).unwrap_or_default().into();
        let hover = theme.foreground.opacity(if dark { 0.06 } else { 0.05 });
        let group = SharedString::from(format!("browser-row-{}", r.path));
        let home = self.homes.get(&self.place).map(|(h, _)| h.clone());
        let title = folder_title(&r.path, home.as_deref());
        let twist_path = r.path.clone();
        let twist = div()
            .id(SharedString::from(format!("browser-twist-{}", r.path)))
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
                            this.row_pressed = true;
                            if let Some(f) = this.focus.clone() {
                                window.focus(&f, cx);
                            }
                            this.picker_twist(&twist_path, cx);
                        }),
                    )
                })
            });
        let naming = self.renaming.as_ref().filter(|(p, _)| *p == r.path).map(|(_, i)| i.clone());
        let name: AnyElement = match naming {
            Some(name) => name.in_row(&theme),
            None => div().flex_1().min_w_0().truncate().text_color(ink).child(title.clone()).into_any_element(),
        };
        let mut row = h_flex()
            .id(SharedString::from(format!("browser-row-{}", r.path)))
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(CELL_X))
            .items_center()
            .relative()
            .rounded(px(6.))
            .overflow_hidden()
            .child(row_plate(6., joined).bg(if on { sel } else { hover.opacity(lit(&group)) }))
            .when(takes && live, |d| d.child(hover_layer(group)))
            .when(!takes, |d| d.opacity(0.4))
            .child(
                h_flex()
                    .w(px(self.name_now))
                    .flex_shrink_0()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .pl(px(STEP * r.depth as f32))
                    .child(twist)
                    .child(self.row_art(r, open, on && !dark, ink, cx))
                    .child(div().w(px(ICON_GAP)).flex_shrink_0())
                    .child(name),
            )
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.cols.size)).flex_shrink_0().flex().justify_end().overflow_hidden().text_size(px(12.)).text_color(quiet).child(size))
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.cols.date)).flex_shrink_0().truncate().text_size(px(12.)).text_color(quiet).child(changed))
            .child(div().flex_1());
        if !live {
            return row.into_any_element();
        }
        let path = r.path.clone();
        if takes {
            let (press, release, right) = (path.clone(), path.clone(), path.clone());
            let paths = if on { self.chosen.clone() } else { vec![path.clone()] };
            let ghost: SharedString = match paths.as_slice() {
                [_] => title.clone().into(),
                many => count(many.len(), "{n} item", "{n} items").into(),
            };
            row = row
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.row_pressed = true;
                        if let Some(f) = this.focus.clone() {
                            window.focus(&f, cx);
                        }
                        this.picker_press(&press, ev.modifiers, ev.click_count, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    let keys = ev.modifiers();
                    if ev.click_count() == 1 && !keys.secondary(cx) && !keys.shift && this.chosen.len() > 1 && this.chosen.contains(&release) {
                        this.chosen = vec![release.clone()];
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.row_pressed = true;
                        if let Some(f) = this.focus.clone() {
                            window.focus(&f, cx);
                        }
                        if !this.chosen.contains(&right) {
                            this.chosen = vec![right.clone()];
                            this.anchor = Some(right.clone());
                        }
                        this.crumbs = false;
                        this.menu = Some((ev.position, this.chosen.clone(), Hung::default()));
                        cx.notify();
                    }),
                )
                .on_drag(DragItems { paths }, move |_, _, _, cx| cx.new(|_| Ghost(ghost.to_string())));
        } else if r.entry.dir {
            // A dot folder where a folder is asked for: pale and never chosen, but two
            // presses go into it, as its arrow opens it in place.
            let into = path.clone();
            row = row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.row_pressed = true;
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
    fn picker_naming_row(&self, name: &Name, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        h_flex()
            .id("browser-naming")
            .h(px(ROW_H))
            .flex_shrink_0()
            .px(px(CELL_X))
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().w(px(TWIST_W)).flex_shrink_0())
            .child(icons::icon(self.host.icon("", true, false, dark), px(ICON_W)).flex_shrink_0())
            .child(div().w(px(ICON_GAP)).flex_shrink_0())
            .child(div().w(px((self.name_now - TWIST_W - ICON_W - ICON_GAP).max(40.))).flex_shrink_0().flex().child(name.in_row(&theme)))
            .child(div().w(px(COL_GAP)).flex_shrink_0())
            .child(div().w(px(self.cols.size + COL_GAP + self.cols.date)).flex_shrink_0().truncate().text_size(px(12.)).text_color(theme.danger).children(self.naming_failed.clone()))
            .into_any_element()
    }

    /// The foot: New Folder where a folder is asked for, then Cancel and
    /// what the panel is for.
    fn picker_foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let ready = matches!(self.read, Read::Ready(_));
        let go = self.picker_can_go(cx);
        let (icon, word) = (self.ask.icon, self.ask.word.clone());
        h_flex()
            .h(px(FOOT_H))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(8.))
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .when(self.makes(), |d| {
                d.child(choice_pill("browser-new", "icons/folder-plus.svg", t("New Folder"), Press::Quiet, !ready, &theme).when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.picker_new_folder(window, cx)))))
            })
            .child(div().flex_1().min_w_0().px(px(4.)).children(self.note.clone().map(|(words, error, at)| {
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(if error { theme.danger } else { theme.muted_foreground })
                    .child(words)
                    .with_animation(ElementId::Name(format!("browser-note-{:?}", at).into()), Animation::new(FOLD_ANIM).with_easing(ease_out_quint()), |d, t| d.opacity(t))
            })))
            .child(choice_pill("browser-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.naming_lets_go())).on_click(cx.listener(|_, _, window, _| window.remove_window())))
            .child(choice_pill("browser-go", icon, word, Press::Primary, !go, &theme).when(go, |b| b.on_click(cx.listener(|this, _, window, cx| this.picker_choose(window, cx)))))
            .into_any_element()
    }

    /// The strip a new file is named in, over the foot: the icon of the
    /// kind its name makes it, and the name.
    fn save_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let input = self.saving.as_ref()?;
        let theme = cx.theme().clone();
        let name = input.read(cx).value().to_string();
        Some(
            h_flex()
                .h(px(SAVE_H))
                .flex_shrink_0()
                .px(px(16.))
                .gap(px(10.))
                .items_center()
                .border_t_1()
                .border_color(theme.border)
                .child(icons::icon(self.host.icon(&name, false, false, theme.mode.is_dark()), px(20.)).flex_shrink_0())
                .child(h_flex().flex_1().min_w_0().h(px(30.)).px(px(10.)).items_center().rounded(px(7.)).bg(gpui_component::input::ground(&theme))
                    // The field says its Return itself and passes it on: it
                    // chose twice, and came back as a letter over what was selected.
                    .on_action(|_: &gpui_component::input::Enter, _, _| {})
                    .child(Input::new(input).appearance(false).bordered(false).px_0().text_size(px(13.))))
                .into_any_element(),
        )
    }

    /// A name that is taken: whether the file there is written over.
    fn replace_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let to = self.replacing.as_ref()?;
        let theme = cx.theme().clone();
        let words = tf("{name} is already there. Replace it?", &[("name", &disk::path_name(to))]);
        Some(
            div()
                .id("browser-replace-over")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(black().opacity(if theme.mode.is_dark() { 0.4 } else { 0.18 }))
                .child(
                    v_flex()
                        .w(px(360.))
                        .p(px(18.))
                        .gap(px(16.))
                        .rounded(px(12.))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .shadow(float_shadow(&theme))
                        .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(words))
                        .child(
                            h_flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(choice_pill("browser-replace-no", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| this.replace(false, window, cx))))
                                .child(choice_pill("browser-replace-yes", "icons/check.svg", t("Replace"), Press::Danger, false, &theme).on_click(cx.listener(|this, _, window, cx| this.replace(true, window, cx)))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A computer's icon, and its color where the product gives it one.
    fn place_look(&self, id: Option<&str>) -> (&'static str, Option<Hsla>) {
        self.known.iter().find(|c| Some(c.id.as_str()) == id).map_or(("icons/device-desktop.svg", None), |c| (c.icon, c.tint))
    }

    fn place_name(&self, id: Option<&str>) -> String {
        match id {
            None => t("This computer").to_string(),
            Some(id) => self.known.iter().find(|c| c.id == id).map_or_else(|| id.to_string(), |c| c.name.clone()),
        }
    }

    /// The bar's empty room moves the window once the pointer moves with
    /// the button down, unless something on it took the press first; two
    /// presses are the title bar's.
    fn drag_region(el: Div, cx: &mut Context<Self>) -> Div {
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, window, _| {
                this.win_move = ev.click_count != 2;
                if !this.win_move {
                    window.titlebar_double_click();
                }
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, _| {
            if std::mem::take(&mut this.win_move) && ev.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        }))
    }

    /// Its window while it asks.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    /// Probe steps on the panel's window: `panelgo:<path>`; `panelpress:<keystroke>` as the
    /// keyboard presses it there, `panelclick:<x>:<y>[:<presses>]` a press
    /// there, in points from its top left, and `panelpointer:<x>:<y>`.
    pub fn probe(&mut self, step: &str, cx: &mut Context<Self>) {
        // `panelgo:<path>` goes to that folder, as a place in the sidebar does.
        if let Some(path) = step.strip_prefix("panelgo:") {
            self.picker_go(self.place.clone(), path.to_string(), true, cx);
            return;
        }
        // `panelsize:<w>:<h>` makes the window that size.
        if let Some(wh) = step.strip_prefix("panelsize:") {
            let n: Vec<f32> = wh.split(':').filter_map(|v| v.parse().ok()).collect();
            if let (Some(handle), [w, h]) = (self.window, &n[..]) {
                let (w, h) = (*w, *h);
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.resize(size(px(w), px(h))));
                });
            }
            return;
        }
        let Some(handle) = self.window else {
            eprintln!("{}: {step}: no file panel", self.host.app());
            return;
        };
        let step = step.to_string();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                if let Some(key) = step.strip_prefix("panelpress:") {
                    if let Ok(key) = Keystroke::parse_with_os(key, cx.platform_info().os) {
                        window.dispatch_keystroke(key, cx);
                    }
                    return;
                }
                // A right press there, or a drag from one place to another.
                if let Some(rest) = step.strip_prefix("panelright:") {
                    let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = n[..] {
                        let at = point(px(x), px(y));
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Right, position: at, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Right, position: at, modifiers: Modifiers::default(), click_count: 1 }), cx);
                    }
                    return;
                }
                if let Some(rest) = step.strip_prefix("paneldrag:") {
                    let n: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
                    if let [x, y, x2, y2] = n[..] {
                        let (from, to) = (point(px(x), px(y)), point(px(x2), px(y2)));
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers: Modifiers::default() }), cx);
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: from, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx);
                        for step in 1..=10 {
                            let at = from + (to - from) * (step as f32 / 10.);
                            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }), cx);
                        }
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: to, modifiers: Modifiers::default(), click_count: 1 }), cx);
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
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
                if pointer {
                    return;
                }
                let presses = n.get(2).map(|c| *c as usize).unwrap_or(1).max(1);
                for count in 1..=presses {
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: count, first_mouse: false }), cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: count }), cx);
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
        icons::icon(path, px(ICON_W)).flex_shrink_0().into_any_element()
    }
}

/// How far there something is, `t` of its time on its way in or out.
fn toward(coming: bool, t: f32) -> f32 {
    if coming { t } else { 1. - t }
}

/// A list dropped from a control: a card as wide as asked, of rows each as
/// tall as is said beside it, in `room` from its top to the pane's foot. What
/// does not fit is scrolled to, the card cut at a whole row.
fn drop_card(wide: f32, rows: Vec<(f32, AnyElement)>, room: f32, scroll: &ScrollHandle, theme: &gpui_component::Theme) -> Div {
    // Its padding, its edges and the room under it.
    let most = (room - 12. - 8.).max(60.);
    let (mut tall, mut cut) = (0., false);
    for (h, _) in &rows {
        cut |= tall + h > most;
        if !cut {
            tall += h;
        }
    }
    v_flex()
        .relative()
        .w(px(wide))
        .p(px(5.))
        .rounded(px(10.))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow(float_shadow(theme))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(v_flex().id("browser-drop-rows").h(px(tall)).overflow_y_scroll().track_scroll(scroll).children(rows.into_iter().map(|(h, row)| div().h(px(h)).flex_shrink_0().child(row))))
        .when(cut, |d| d.flashing_scrollbar(scroll))
}

/// How far down a list is, `tall` in all and shown `room` high. The scroller
/// takes a wheel turned past the end as it is until it is next laid out, and
/// the rows for a place past the end are none: the list went blank for a frame.
fn scrolled(s: &ScrollHandle, tall: f32, room: f32) -> f32 {
    (-f32::from(s.offset().y)).min(tall - room).max(0.)
}

/// The rows at these paths. All of a folder may be chosen, and each row looked
/// for among all of them is a folder's length squared.
fn those<'a>(rows: &'a [Row], paths: &[String]) -> Vec<&'a Row> {
    let paths: HashSet<&str> = paths.iter().map(String::as_str).collect();
    rows.iter().filter(|r| paths.contains(r.path.as_str())).collect()
}

/// How many rows a folder opened in place shows: its own, and those of
/// the folders in it opened in place too.
fn count_rows(w: &Browser, dir: &str, entries: &[Entry]) -> usize {
    let mut n = 0;
    for e in entries.iter().filter(|e| shown(e, w.hide)) {
        n += 1;
        let path = join(dir, &e.name);
        if e.dir && w.open.contains(&path) {
            if let Some(Read::Ready(l)) = w.kids.get(&path) {
                n += count_rows(w, &path, &l.entries);
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::{carried, give, join};

    /// Someone's own places take Desktop and Downloads in as the Finder has
    /// them, and nothing of theirs moves among the rest.
    #[cfg(unix)]
    #[test]
    fn the_two_new_places_go_in_beside_documents() {
        let given = |list: &[&str]| {
            let mut list: Vec<String> = list.iter().map(|p| p.to_string()).collect();
            give(&mut list, "/h", |name| Some(join("/h", name)));
            list.join(" ")
        };
        assert_eq!(given(&["/h", "/h/Documents", "/work"]), "/h /h/Desktop /h/Documents /h/Downloads /work");
        assert_eq!(given(&["/work", "/h/Documents"]), "/work /h/Desktop /h/Documents /h/Downloads");
        assert_eq!(given(&["/work", "/h", "/b"]), "/work /h /h/Desktop /h/Downloads /b");
        assert_eq!(given(&["/work"]), "/work /h/Desktop /h/Downloads");
        assert_eq!(given(&[]), "/h/Desktop /h/Downloads");
        // One that is there stays where it is.
        assert_eq!(given(&["/h/Downloads", "/h", "/h/Documents"]), "/h/Downloads /h /h/Desktop /h/Documents");
        // And one that is not on the disk is not made up.
        let mut none = vec!["/h".to_string()];
        give(&mut none, "/h", |_| None);
        assert_eq!(none, ["/h"]);
    }

    /// A folder given another name takes what is under it along, and nothing
    /// whose name only begins the same.
    #[test]
    fn a_renamed_folder_carries_what_is_in_it() {
        assert_eq!(carried("/a/old", "/a/old", "/a/new"), "/a/new");
        assert_eq!(carried("/a/older/x", "/a/old", "/a/new"), "/a/older/x");
        #[cfg(unix)]
        assert_eq!(carried("/a/old/x/y", "/a/old", "/a/new"), "/a/new/x/y");
    }
}
