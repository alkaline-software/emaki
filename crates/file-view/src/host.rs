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

    /// Which tools the rows of every kind of file have. A page with
    /// none of its tools listed is not there, and what is in no row is
    /// still done by its keys and its menus.
    fn tools(&self) -> Tools {
        Tools::All
    }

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

    /// What a file is exported with: how what a text links to is found, and
    /// the faces it may be set in.
    fn export(&self) -> crate::export::Wants {
        crate::export::Wants::default()
    }

    /// A file opened outside the product: with the app the system has for
    /// its kind.
    fn open_elsewhere(&self, path: &Path) {
        crate::sys::open(&path.to_string_lossy());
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
}

/// The tools a product shows, by their ids (`Viewer::tools_there_are`).
#[derive(Debug, Clone, Copy, Default)]
pub enum Tools {
    #[default]
    All,
    Only(&'static [&'static str]),
}

/// The tools most reached for, a row a page: what a product shows where a
/// file is beside its own work and not the work itself.
pub const BASIC: Tools = Tools::Only(&[
    // A text, code, a table that is a text, a PDF: what stands in their one
    // row.
    "tool-h1", "tool-h2", "tool-h3", "tool-bold", "tool-italic", "tool-underline", "tool-strike", "tool-code", "tool-link", "tool-bullets", "tool-numbers", "tool-tasks", "tool-quote", "tool-outdent", "tool-indent", "tool-table", "tool-picture",
    "tool-comment", "tool-up", "tool-down", "tool-duplicate", "tool-find",
    "table-row-above", "table-row-below", "table-col-left", "table-col-right", "table-sort", "table-filter", "table-find",
    "pdf-mark", "pdf-two", "pdf-turn", "pdf-night", "pdf-search",
    "pdf-highlight", "pdf-underline", "pdf-strike", "pdf-note", "pdf-text", "pdf-draw", "pdf-shape", "pdf-ink", "pdf-fill", "pdf-width", "pdf-face", "pdf-size", "pdf-bold", "pdf-italic",
    // Word: words, what is put in, what others said of it.
    "word-style", "word-font", "word-size", "word-bold", "word-italic", "word-underline", "word-strike", "word-ink", "word-marker", "word-clear", "word-left", "word-center", "word-right", "word-justify", "word-spacing", "word-bullets", "word-numbers", "word-outdent", "word-indent",
    "word-table", "word-picture", "word-link", "word-equation", "word-symbol", "word-header", "word-footer", "word-number", "word-newpage",
    "word-comment", "word-comment-back", "word-comment-on", "word-track", "word-markup", "word-accept", "word-reject", "word-all", "word-count",
    // And the page of a table, a formula, a header, a picture, a shape or a chart.
    "word-row-above", "word-row-below", "word-col-left", "word-col-right", "word-row-gone", "word-col-gone", "word-merge", "word-split", "word-table-style", "word-table-gone",
    "word-eq-symbol", "word-eq-ready", "word-eq-number", "word-eq-done",
    "word-hf-header", "word-hf-footer", "word-hf-date", "word-hf-picture", "word-hf-gone", "word-hf-done",
    "word-wrap", "word-pic-align", "word-pic-size", "word-pic-turn", "word-pic-caption", "word-pic-alt", "word-pic-gone",
    "word-shape-fill", "word-shape-edge",
    "word-chart-kind", "word-chart-data", "word-chart-title",
    // Excel: cells, what is put in, order and filters.
    "sheet-font", "sheet-size", "sheet-bold", "sheet-italic", "sheet-underline", "sheet-ink", "sheet-fill", "sheet-borders", "sheet-left", "sheet-center", "sheet-right", "sheet-wrap", "sheet-merge", "sheet-number", "sheet-percent", "sheet-comma", "sheet-decimal-more", "sheet-decimal-less", "sheet-sum",
    "sheet-chart", "sheet-table", "sheet-picture", "sheet-link", "sheet-comment",
    "sheet-sort", "sheet-filter", "sheet-filter-off", "sheet-reapply", "sheet-repeated",
    "sheet-freeze", "sheet-find",
    // And the page of a table, a chart, a picture or a shape.
    "sheet-table-look", "sheet-table-head", "sheet-table-total", "sheet-table-rows", "sheet-table-plain",
    "sheet-chart-kind", "sheet-chart-data", "sheet-chart-turn", "sheet-chart-title", "sheet-chart-labels",
    "sheet-picture-swap", "sheet-alt",
    "sheet-shape-fill", "sheet-shape-line", "sheet-shape-write",
    // PowerPoint: slides and words, what is put in, the show.
    "deck-new", "deck-layout", "deck-font", "deck-size", "deck-bold", "deck-italic", "deck-underline", "deck-color", "deck-left", "deck-center", "deck-right", "deck-bullets", "deck-numbers", "deck-outdent", "deck-indent", "deck-slide-twice", "deck-slide-gone",
    "deck-text", "deck-shape", "deck-picture", "deck-table", "deck-chart", "deck-link",
    "deck-present", "deck-present-here", "deck-hide",
    // And the page of a shape, a picture, a table or a chart.
    "deck-fill", "deck-line", "deck-change", "deck-place", "deck-stack", "deck-alt", "deck-thing-gone",
    "deck-crop",
    "deck-row-over", "deck-row-under", "deck-col-left", "deck-col-right", "deck-row-gone", "deck-col-gone", "deck-join", "deck-table-style",
    "deck-chart-kind", "deck-chart-data", "deck-chart-title",
]);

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
    /// A deck's notes show under its slide.
    pub notes: Option<bool>,
    /// A long line of a file as it is written goes on past the window's edge
    /// and is scrolled to.
    pub unwrapped: Option<bool>,
    /// How the export sheet was last left.
    pub export: Option<crate::export::Kept>,
}

/// What of a product's settings the panes go by.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// How large a file is set as it reads, and as it is written, in points.
    pub preview: f32,
    pub editor: f32,
    /// A file that shows two ways opens as it is written.
    pub raw: bool,
    /// The language spelling and grammar are checked in, one of
    /// `file_core::check::LANGUAGES`; none where nothing is marked.
    pub writing: Option<String>,
    /// The languages a save puts in form first, by `file_core::format`'s keys.
    pub formats: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { preview: 16., editor: 13., raw: false, writing: Some("en-US".into()), formats: Vec::new() }
    }
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
    static TOOLS: std::cell::Cell<Tools> = const { std::cell::Cell::new(Tools::All) };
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
    TOOLS.set(host.tools());
    ACTS.set(host.acts());
    crate::office_ui::set_rows(host.rows());
    HOST.with(|h| *h.borrow_mut() = Some(host));
    crate::look::install_languages();
    crate::grammars::install_here();
    cx.set_http_client(std::sync::Arc::new(crate::Fetcher));
    crate::word::bind_keys(cx);
    crate::deck::bind_keys(cx);
    crate::asking::bind_keys(cx);
    crate::office_ui::bind_keys(cx);
    crate::reader::bind_keys(cx);
    crate::export::bind_keys(cx);
}

/// The panes' keys that go among the window's own, which may be looked at
/// and changed there: the find's, the rendered editor's and the code
/// editor's.
pub fn key_bindings() -> Vec<KeyBinding> {
    use crate::pane::{FindCase, FindClose, FindNextHere, FindRegex, FindWhole, FindPreviousHere, FIND_CONTEXT, PANE_CONTEXT};
    let mut keys = vec![
        KeyBinding::new("escape", FindClose, Some(PANE_CONTEXT)),
        KeyBinding::new("escape", FindClose, Some(FIND_CONTEXT)),
        KeyBinding::new("secondary-g", FindNextHere, Some(PANE_CONTEXT)),
        // The card's three ways of reading its words, as VS Code has them.
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-c" } else { "alt-c" }, FindCase, Some(FIND_CONTEXT)),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-w" } else { "alt-w" }, FindWhole, Some(FIND_CONTEXT)),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-alt-r" } else { "alt-r" }, FindRegex, Some(FIND_CONTEXT)),
        KeyBinding::new("secondary-shift-g", FindPreviousHere, Some(PANE_CONTEXT)),
    ];
    keys.extend(crate::live::key_bindings());
    keys.extend(crate::sublime::bindings());
    keys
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

/// Whether the product shows a tool. The one that puts the pages and headings
/// beside the file is in no row where they are listed apart, nor is the find
/// where it is in the product's head.
pub(crate) fn lists(id: &str) -> bool {
    if acts_apart() && FINDS.contains(&id) {
        return false;
    }
    if matches!(id, "word-navigate" | "deck-navigate") && crate::panel::is_apart() {
        return false;
    }
    match TOOLS.get() {
        Tools::All => true,
        Tools::Only(ids) => ids.contains(&id),
    }
}

pub(crate) fn lists_all() -> bool {
    matches!(TOOLS.get(), Tools::All)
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
    /// What the short list names is a tool there is.
    #[test]
    fn every_basic_tool_is_one() {
        let all = [include_str!("word/tools.rs"), include_str!("word/more.rs"), include_str!("sheet/tools.rs"), include_str!("sheet/more.rs"), include_str!("deck/tools.rs"), include_str!("deck/more.rs"), include_str!("pane/bar.rs"), include_str!("sheet/strip.rs"), include_str!("reader/tools.rs"), include_str!("reader/strip.rs")].concat();
        let super::Tools::Only(ids) = super::BASIC else { panic!() };
        let none: Vec<_> = ids.iter().filter(|id| !all.contains(&format!("\"{id}\""))).collect();
        assert!(none.is_empty(), "{none:?}");
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
    }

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
