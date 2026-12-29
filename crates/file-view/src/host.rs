//! What the panes take from the product they are in.

use std::borrow::Cow;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, KeyBinding};
use serde::{Deserialize, Serialize};

/// What differs from one product to another. Each has an answer already,
/// the plain one, but where what is remembered is kept.
pub trait Host: 'static {
    /// What the panes remember from one launch to the next.
    fn kept(&self) -> Kept;

    fn keep(&self, kept: Kept);

    /// Where a file's pages and headings are listed: beside it, or in a
    /// place of the product's own.
    fn navigation(&self) -> Navigation {
        Navigation::Beside
    }

    /// Where a file is saved and undone, looked through, and turned from as
    /// it reads to as it is written: at the ends of its tools' row, or in a
    /// head of the product's own.
    fn acts(&self) -> Acts {
        Acts::Row
    }

    /// How tall the rows of tools are.
    fn rows(&self) -> Rows {
        Rows::Tall
    }

    /// An address in a file that no app on the computer takes, which the
    /// product says over its window.
    fn unopened(&self, _address: &str) {}

    /// What a file is exported with: how what a text links to is found, and
    /// the faces it may be set in.
    fn export(&self) -> crate::export::Wants {
        crate::export::Wants { links: std::sync::Arc::new(crate::export::Named(self.notes())), ..Default::default() }
    }

    /// Shows the product's page of faces, where Office's are fetched
    /// (`aptos::Aptos`). None in a product without one: nothing leads there
    /// then.
    fn faces(&self) -> Option<fn(&mut App)> {
        None
    }

    /// How what a note names is found, offered as it is typed and kept: a
    /// library of notes, or the files beside it.
    fn notes(&self) -> std::sync::Arc<dyn file_core::notes::Notes> {
        std::sync::Arc::new(file_core::notes::Beside)
    }

    /// Whether ⌘K in a text as it reads makes a link, as in Word. False in a
    /// product whose window has ⌘K for its own: nothing is bound there to it nor
    /// to a chord it begins, so the window hears it at once. Asked as the keys
    /// are bound.
    fn link_key(&self) -> bool {
        true
    }

    /// How a note reads and is written down (`Page`), asked at every drawing.
    fn page(&self) -> Page {
        Page::default()
    }

    /// Whether the product draws the tools of a text of words itself, by what
    /// `Pane::here` says and with `Pane::make`: it has no row then. Every other
    /// kind of file keeps its own.
    fn draws_tools(&self) -> bool {
        false
    }

    /// What stands over a note's words, at the top of what they scroll in, as
    /// wide as they are: its name. None for a file on its own.
    fn over_words(&self, _pane: &gpui::Entity<crate::pane::Pane>, _window: &mut gpui::Window, _cx: &mut App) -> Option<gpui::AnyElement> {
        None
    }

    /// What only the product can do for a note, asked of it (`Asked`). It is
    /// asked once what is being done is over.
    fn asked(&self, _what: Asked, _cx: &mut App) {}

    /// The product's own choices for a file that stands in a note or that a
    /// link leads to, after those it has everywhere: each an icon, its words and
    /// the name it is asked by (`Asked::Choice`).
    fn choices(&self, _file: &Path) -> Vec<Choice> {
        Vec::new()
    }

    /// The same for the menu of a note's own words, after Select All: what of the
    /// product's a person looks for there. The file asked with is the note.
    fn choices_here(&self, _note: &Path) -> Vec<Choice> {
        Vec::new()
    }

    /// The product's own choices in the system's menu at a finger's caret, after
    /// the words' own, asked by the same name (`docs/touch.md`).
    fn choices_at_caret(&self) -> Vec<Choice> {
        Vec::new()
    }

    /// What of the product's a finger needs with something of a file's over the
    /// window: laid in it, `key` its name and `shown` how far it has come, 0 to
    /// 1. A system's view the product has over the window goes under it by this.
    fn covers(&self, _key: &'static str, _shown: f32) -> Option<gpui::AnyElement> {
        None
    }

    /// `does`, which reads and writes a note, while nothing else writes it:
    /// another program, or the cloud its folder is kept in.
    fn alone(&self, _file: &Path, does: &mut dyn FnMut()) {
        does()
    }

    /// The text a note's changes here are to be joined with the disk's against,
    /// where that is another than the one last read or written: the cloud put
    /// aside what was written here for what another device wrote
    /// (`file_core::together::began`). `saved` is that text, and `disk` what the
    /// file has.
    fn began(&self, _file: &Path, _saved: &str, _disk: &str) -> Option<std::sync::Arc<str>> {
        None
    }

    /// A note wrote itself: what the file had and since when, and what it has now.
    fn wrote(&self, _file: &Path, _was: &str, _when: Option<std::time::SystemTime>, _now: &str) {}

    /// A file whose words are not on this device (`Notes::at_hand`) asked for.
    fn bring(&self, _file: &Path) {}

    /// A file opened outside the product: with the app the system has for
    /// its kind.
    fn open_elsewhere(&self, path: &Path) {
        crate::sys::open(&path.to_string_lossy());
    }
}

/// A choice of the product's own in a file's menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: &'static str,
    pub icon: &'static str,
    /// In the window's language.
    pub words: String,
}

/// What a note asks of the product it is in. `from` is the note.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// A link that leads nowhere was pressed: the note of that name is to be
    /// made and opened (`Notes::makes`).
    Make { from: std::path::PathBuf, name: String },
    /// A file is to have another name, every link to it following
    /// (`Notes::renames`).
    Rename { from: std::path::PathBuf, file: std::path::PathBuf, name: String },
    /// One of the product's own choices for a file.
    Choice { from: std::path::PathBuf, file: std::path::PathBuf, id: &'static str },
    /// The note was written down by itself (`Page::saves`), as it is now.
    Written { file: std::path::PathBuf },
    /// What another program wrote in the note is joined with what was typed
    /// here: there to be said.
    Joined { file: std::path::PathBuf },
    /// A press landed in the file, which is the one worked in now.
    Pressed { file: std::path::PathBuf },
}

/// How a note reads and is written down, where a product's notes differ from a
/// file on its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// The widest its words are, in points.
    pub words: f32,
    /// How far its words stand clear of the pane's sides and its top, at least.
    pub sides: f32,
    pub top: f32,
    /// The room kept under its last line.
    pub foot: f32,
    /// The corners of the sheet it stands on, where the product rounds one, and
    /// how far the scrollbar keeps from the sheet's ends.
    pub corners: gpui::Corners<gpui::Pixels>,
    /// What the words stand on as they read, and the text as it is written, where
    /// it is not the sheet every file has.
    pub ground: Option<gpui::Hsla>,
    pub written: Option<gpui::Hsla>,
    pub bar: f32,
    /// A change writes itself down, this long after the first one since the
    /// last writing; what another program wrote meanwhile is joined with it.
    /// None where a person saves.
    pub saves: Option<std::time::Duration>,
    /// A sentence's first letter and, in English, a lone "i" are given their
    /// capitals as they are typed.
    pub capitals: bool,
}

impl Default for Page {
    fn default() -> Self {
        Page { words: crate::size::WORDS, sides: 18., top: 16., foot: 16., corners: gpui::Corners::default(), ground: None, written: None, bar: 0., saves: None, capitals: false }
    }
}

/// Where a file's pages and headings are listed (`panel.rs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Navigation {
    /// In a panel beside the file, with its button at the left of the file's
    /// tools: a product whose window is the file's.
    #[default]
    Beside,
    /// Where the product puts them: the file keeps its whole width and has no
    /// button for them, the product draws them with `Viewer::navigation`, and
    /// their keys are its own to answer (`ViewerEvent::Navigation`).
    Apart,
}

/// Where what is done to a file as a whole stands (`viewer/acts.rs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Acts {
    /// At the two ends of the tools' row.
    #[default]
    Row,
    /// In the head the product draws over the file, with `Viewer::acts` and
    /// what it names: the rows are the tools' alone, and a file with none has
    /// no row.
    Apart,
}

/// How tall a row of tools is, and all that stands in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rows {
    /// A window that is the file's.
    #[default]
    Tall,
    /// A narrow pane beside something else: as tall as a pane's head.
    Slim,
    /// A window a finger works.
    Finger,
}

/// How the panes were left, the same for every file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The contents beside a text are out.
    pub contents: Option<bool>,
    /// Every row of tools shows, in every kind of file: one value for all of
    /// them, which nothing but the button at a row's end changes. And Word's
    /// rulers do.
    pub all_tools: Option<bool>,
    pub ruler: Option<bool>,
    /// A deck's rulers, its gridlines and its guides show.
    pub deck_ruler: Option<bool>,
    pub deck_grid: Option<bool>,
    pub deck_guides: Option<bool>,
    /// The subtitles of a show, as they were last set.
    pub subtitles: Option<Subtitles>,
    /// The language words were last put into (`parts/translate.rs`).
    pub translate: Option<String>,
    /// A deck's notes show under its slide.
    pub notes: Option<bool>,
    /// A long line of a file as it is written goes on past the window's edge
    /// and is scrolled to.
    pub unwrapped: Option<bool>,
    /// The language the cells of a table are marked in for spelling and grammar
    /// where a file says no other, by `file_core::check::choices`; none until it is
    /// asked for, since most
    /// of what a table holds is names, codes and figures.
    pub tables_checked: Option<String>,
    /// The faces last chosen for words, the newest first, in every Office file.
    pub recent_faces: Vec<String>,
    /// How the export sheet was last left.
    pub export: Option<crate::export::Kept>,
}

/// The subtitles of a show, in every deck: PowerPoint keeps them with itself too, and none of it in the file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subtitles {
    /// They come with every show.
    pub always: bool,
    /// The language spoken, and the one they are in where that is another, by their tags.
    pub spoken: Option<String>,
    pub into: Option<String>,
    /// A microphone by its number, or the system's own.
    pub microphone: Option<String>,
    pub place: Place,
}

/// Where they stand: beside the slide, which gives them room, or over it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Place {
    #[default]
    Below,
    Above,
    Bottom,
    Top,
}

/// What of a product's settings the panes go by.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// How large a file is set as it reads, and as it is written, in points:
    /// what 100% is at the foot of each.
    pub preview: f32,
    pub editor: f32,
    /// A file that shows two ways opens as it is written.
    pub raw: bool,
    /// The language spelling and grammar are checked in where a file says no other,
    /// a key of `file_core::check::choices`: `auto` has it told from the text. None
    /// where nothing is marked.
    pub writing: Option<String>,
    /// The languages a save puts in form first, by `file_core::format`'s keys.
    pub formats: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { preview: 16., editor: 13., raw: false, writing: Some(file_core::check::AUTO.0.into()), formats: Vec::new() }
    }
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
    static ACTS: std::cell::Cell<Acts> = const { std::cell::Cell::new(Acts::Row) };
}

/// Who a comment and a tracked change are signed by: the name the person gave for themself, and "Author" where they gave none. The account's own name is never written into a file unasked.
static AUTHOR: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

pub fn set_author(name: &str) {
    if let Ok(mut author) = AUTHOR.write() {
        *author = name.trim().to_string();
    }
}

/// That name, empty where they gave none.
pub(crate) fn given_name() -> String {
    AUTHOR.read().map(|a| a.clone()).unwrap_or_default()
}

pub(crate) fn author() -> String {
    Some(given_name()).filter(|a| !a.is_empty()).unwrap_or_else(|| crate::i18n::t("Author").to_string())
}

/// The product's side, said once as it starts, after the toolkit's own
/// `init`: the languages code is colored in, the client that fetches what a
/// page shows, and every key of the panes. `file_core::install` comes before
/// it.
pub fn install(host: Rc<dyn Host>, cx: &mut App) {
    ACTS.set(host.acts());
    crate::office_ui::set_rows(host.rows());
    HOST.with(|h| *h.borrow_mut() = Some(host));
    crate::look::install_languages();
    crate::grammars::install_here();
    cx.set_http_client(std::sync::Arc::new(crate::Fetcher));
    // A notebook's kernel is gone with the app.
    cx.on_app_quit(|_| {
        file_core::jupyter::end_all();
        async {}
    })
    .detach();
    crate::word::bind_keys(cx);
    crate::deck::bind_keys(cx);
    crate::asking::bind_keys(cx);
    crate::office_ui::bind_keys(cx);
    crate::reader::bind_keys(cx);
    crate::export::bind_keys(cx);
    crate::pane::disk::bind_keys(cx);
}

/// The panes' keys that go among the window's own, which may be looked at
/// and changed there: the find's, the rendered editor's and the code
/// editor's.
pub fn key_bindings() -> Vec<KeyBinding> {
    use crate::viewer::PastePlain;
    use crate::pane::{CheckSpelling, FindAll, FindCase, FindClose, FindNextHere, FindRegex, FindWhole, FindPreviousHere, FIND_CONTEXT, PANE_CONTEXT};
    let mut keys = vec![
        KeyBinding::new("escape", FindClose, Some(PANE_CONTEXT)),
        KeyBinding::new("escape", FindClose, Some(FIND_CONTEXT)),
        KeyBinding::new("secondary-g", FindNextHere, Some(PANE_CONTEXT)),
        // The card's three ways of reading its words, as VS Code has them.
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-c" } else { "alt-c" }, FindCase, Some(FIND_CONTEXT)),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-w" } else { "alt-w" }, FindWhole, Some(FIND_CONTEXT)),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-r" } else { "alt-r" }, FindRegex, Some(FIND_CONTEXT)),
        KeyBinding::new("alt-enter", FindAll, Some(FIND_CONTEXT)),
        KeyBinding::new("secondary-shift-g", FindPreviousHere, Some(PANE_CONTEXT)),
        // A field's words have no look to lose, so there it is Paste itself.
        KeyBinding::new("secondary-shift-v", gpui_component::input::Paste, Some("Input")),
        KeyBinding::new("secondary-shift-v", PastePlain, Some(PANE_CONTEXT)),
        KeyBinding::new("secondary-shift-v", PastePlain, Some(crate::sublime::CONTEXT)),
        // Office's own, in every file whose words are checked.
        KeyBinding::new("f7", CheckSpelling, Some(PANE_CONTEXT)),
    ];
    keys.extend(crate::parts::key_bindings());
    keys.extend(crate::live::key_bindings());
    keys.extend(crate::pane::running::key_bindings());
    keys.extend(crate::sublime::bindings());
    keys
}

/// Whether ⌘K is the link's in a text as it reads (`Host::link_key`).
pub(crate) fn link_key() -> bool {
    host().is_none_or(|h| h.link_key())
}

pub(crate) fn host() -> Option<Rc<dyn Host>> {
    HOST.with(|h| h.borrow().clone())
}

/// Whether the product draws what is done to a file as a whole in a head of
/// its own.
pub(crate) fn acts_apart() -> bool {
    ACTS.get() == Acts::Apart
}

/// The tools that look through a file, one a kind.
const FINDS: [&str; 5] = ["tool-find", "table-find", "pdf-search", "sheet-find", "deck-find"];

/// Whether a tool stands in its row. The one that puts the pages and headings
/// beside the file is in no row where they are listed apart, nor is the find
/// where it is in the product's head. Every product has every other.
pub(crate) fn stands(id: &str) -> bool {
    !(acts_apart() && FINDS.contains(&id)) && !(matches!(id, "word-navigate" | "deck-navigate") && crate::panel::is_apart())
}

/// The product's notes (`Host::notes`).
pub(crate) fn notes() -> std::sync::Arc<dyn file_core::notes::Notes> {
    host().map_or_else(|| std::sync::Arc::new(file_core::notes::Beside) as _, |h| h.notes())
}

pub(crate) fn page() -> Page {
    host().map(|h| h.page()).unwrap_or_default()
}

/// Something asked of the product, once what is being done is over.
pub(crate) fn ask(what: Asked, cx: &mut App) {
    if let Some(host) = host() {
        cx.defer(move |cx| host.asked(what, cx));
    }
}

/// The product's files changed, some made, moved or gone: what every open note
/// names is looked for again.
pub fn notes_changed(cx: &mut App) {
    crate::pane::each(cx, |pane, cx| pane.look_for_names(cx));
}

pub(crate) fn kept() -> Kept {
    host().map(|h| h.kept()).unwrap_or_default()
}

/// What is remembered changed, at a press.
pub(crate) fn on(change: impl FnOnce(&mut Kept)) {
    if let Some(host) = host() {
        let mut kept = host.kept();
        change(&mut kept);
        host.keep(kept);
    }
}

/// The product's name.
pub(crate) fn app() -> &'static str {
    file_core::product().name
}

/// A variable a script sets for the product: `<NAME>_<what>`.
pub(crate) fn env(what: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(format!("{}_{what}", app().to_uppercase().replace(' ', "_")))
}

/// When the process began, where the product says, for a timed launch.
pub static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "icons/**"]
struct Own;

/// An icon the tools alone draw, by its path. The product's asset source
/// asks this after its own folder and before the studio's (`icons::load`).
pub fn load(path: &str) -> Option<Cow<'static, [u8]>> {
    Own::get(path).map(|f| f.data)
}

#[cfg(test)]
mod tests {
    fn carried(path: &str) -> bool {
        super::load(path).or_else(|| icons::load(path)).is_some()
    }

    /// Every icon the window names by path is carried: one that is not
    /// draws nothing, and nothing says so.
    #[test]
    fn every_named_icon_is_carried() {
        let missing = icons::missing(concat!(env!("CARGO_MANIFEST_DIR"), "/src"), carried);
        assert!(missing.is_empty(), "carried by nothing: {missing:?}");
    }

    /// A button's icon moves under the pointer and a segment's as it is
    /// chosen: all of them, or the one that does not reads as broken.
    #[test]
    fn no_icon_stands_still_among_the_moving() {
        let still = icons::moving::unmoved(concat!(env!("CARGO_MANIFEST_DIR"), "/src"), &["choice_pill", "small_pill", "disc_pill", "lively"], &["segmented", "segments_of", "segment"]);
        assert!(still.is_empty(), "nothing to play: {still:?}; name them in the icons' draw/motion.txt, and a segment's in on.txt too");
    }

    /// Every page of tools has an icon that is filled in and moves as the
    /// page is turned to, a thing's too.
    #[test]
    fn a_pages_icon_turns() {
        let pages = [include_str!("word/tools.rs"), include_str!("deck/tools.rs"), include_str!("sheet/tools.rs")].map(|src| {
            let lines = src.split("#[cfg(test)]").next().unwrap().lines().map(str::trim);
            let of = lines.filter(|l| l.starts_with("(Tab::") || l.starts_with("Here::") && l.contains("(\"icons/"));
            of.filter_map(|l| l.split('"').nth(1)).collect::<Vec<_>>()
        });
        assert!(pages.iter().all(|p| p.len() > 9), "{pages:?}");
        let still: Vec<_> = pages.concat().into_iter().filter(|icon| !icons::moving::turns(icon)).collect();
        assert!(still.is_empty(), "name them in the icons' draw/motion.txt and on.txt: {still:?}");
    }

    /// One thing has one icon, in every menu and every row. The names listed
    /// say two things.
    #[test]
    fn a_name_has_one_icon() {
        const SAID_OF_TWO: &[&str] = &["center", "custom", "fill", "group", "insert", "layout", "left", "line", "matrix", "next", "next slide", "note", "open", "previous", "right", "size", "square", "system"];
        let apart: Vec<_> = icons::told_apart(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).into_iter().filter(|(name, _)| !SAID_OF_TWO.contains(&name.as_str())).collect();
        assert!(apart.is_empty(), "{apart:#?}");
    }

    /// Every menu is the studio's own (`menu.rs`), and a field's needs nothing
    /// written for it: the product serves it (`FieldMenu`).
    #[test]
    fn no_menu_is_the_systems() {
        let bad = crate::menu::of_the_system(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    /// A cursor is named for what a press does (`cursors::Cursor`).
    #[test]
    fn no_cursor_is_named_by_its_shape() {
        let found = cursors::by_shape(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        assert!(found.is_empty(), "name what a press there does: {found:#?}");
    }
}
