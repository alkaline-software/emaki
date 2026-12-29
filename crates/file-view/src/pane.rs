//! A file open in a tab: read off the disk, shown as its kind is shown,
//! and written in where it may be. Every tab has a `Pane` of its own, kept
//! whole while another tab shows, so its place, its history and what was
//! typed are there when it is back.
//!
//! A file that shows two ways (`shows_two_ways`) is drawn as it reads or
//! as it is written. As it is written it is always the toolkit's code
//! editor; a markdown, Quarto, LaTeX or Typst file as it reads is the
//! rendered editor (`pane/doc.rs`), and both are one text: the code
//! editor's, which the save writes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};

use file_core::git;

use crate::Settings;
use crate::i18n::{count, t, tf};
use crate::menu::MenuDo;
use crate::scroll::Scrollers;
use crate::widgets::{choice_pill, float_shadow, swallow_click, Press};

mod body;
mod deck;
pub(crate) mod disk;
mod doc;
mod links;
mod find;
mod find_pages;
pub(crate) mod framed;
mod given;
mod grid;
mod heads;
mod itself;
mod left;
mod line;
mod looked;
mod marks;
mod menus;
mod page;
mod plain;
mod read_keys;
pub(crate) mod running;
mod save;
pub mod still;
mod things;
mod tools;
mod turn;
pub(crate) mod written;
mod zoom;
mod bar;
mod beside;

pub(crate) use body::*;
pub use body::is_picture;
pub use disk::OnDisk;
pub use given::Side;
pub(crate) use find::{FindAll, FindCase, FindRegex, FindWhole};
pub(crate) use doc::{dialect_of, has_formula, same_rope, DocCanvas, Held};
pub(crate) use grid::*;
pub(crate) use heads::*;
pub use heads::{go_once_open, FileHead};
pub(crate) use marks::*;
pub use menus::edit_items;
pub(crate) use save::*;
pub use save::{load_drafts, Draft};
pub(crate) use tools::{Tool, ToolSet};
pub use bar::Bar;

/// The key context a pane stands in, and its find field's.
pub(crate) const PANE_CONTEXT: &str = "Pane";
pub(crate) const FIND_CONTEXT: &str = "PaneFind";

actions!(pane, [FindNextHere, FindPreviousHere, FindClose, CheckSpelling]);

/// A line of the code editor, as a share of its letters' size: 20 points at 13.
const CODE_LINE: f32 = 1.54;

/// The strip at the code editor's right edge its scrollbar and its marks
/// stand in.
pub(crate) const EDITOR_RULER: f32 = 12.;

/// What a pane asks of the window it is in.
pub enum PaneEvent {
    /// Something did not go: said over the page.
    Bad(String),
    /// Something was done that is not all in view: said the same way.
    Done(String),
    /// A menu at a point.
    Menu(Point<Pixels>, Vec<(&'static str, MenuDo)>),
    /// A menu under a tool of the file's row, whose choice is the pane's
    /// (`bar_pick`).
    Drop(&'static str, Bounds<Pixels>, Vec<crate::menu::Entry>),
    /// Another file, a link's or the next picture.
    Open(PathBuf),
    /// The file this tab shows is at another path now: moved by another
    /// program, saved under another name, or the picture stepped to.
    Moved { to: PathBuf },
    /// What the window's strip draws of the file changed: its changes, and
    /// how the disk stands to it (`Pane::on_disk`).
    Changed,
    /// It has no place yet: the window asks for one.
    SaveAs,
    /// A save that waited on its formatter, or asked which version to keep, is
    /// over, written or not.
    Saved,
    /// What is to be watched on the disk for it is another.
    Watch,
}

impl EventEmitter<PaneEvent> for Pane {}

/// Every pane there is, in whatever window, and the settings they go by.
#[derive(Default)]
struct Panes {
    open: Vec<WeakEntity<Pane>>,
    settings: Rc<Settings>,
}

impl Global for Panes {}

/// The settings every file goes by from now on: at the start and at every
/// change of them.
pub fn set(settings: Settings, cx: &mut App) {
    crate::proof::follow(&settings, cx);
    let settings = Rc::new(settings);
    cx.default_global::<Panes>().settings = settings.clone();
    each(cx, |p, cx| {
        p.cfg = p.sized(&settings);
        cx.notify();
    });
}

/// Something done to every pane there is.
pub(crate) fn each(cx: &mut App, mut to: impl FnMut(&mut Pane, &mut Context<Pane>)) {
    for pane in all(cx) {
        pane.update(cx, &mut to);
    }
}

/// Every pane there is.
pub(crate) fn all(cx: &App) -> Vec<Entity<Pane>> {
    cx.try_global::<Panes>().map(|p| p.open.iter().filter_map(WeakEntity::upgrade).collect()).unwrap_or_default()
}

pub struct Pane {
    /// The file, by where it is; for one never saved, by a name of its own
    /// under the app's folder, where nothing is written.
    pub path: PathBuf,
    /// A new file with no place on the disk yet, and its name.
    pub untitled: Option<String>,
    pub(crate) cfg: Rc<Settings>,
    pub(crate) scrollers: Rc<Scrollers>,
    /// It stands in a frame in a note (`pane/framed.rs`): read only, and
    /// nothing of it is remembered. A link pressed there goes by this.
    pub(crate) framed: Option<framed::Follows>,
    /// The tab is the one the window shows.
    pub(crate) shown: bool,
    /// Something of the window's is drawn over the page.
    pub(crate) covered: bool,
    /// The room the page has, as the window last laid it out, and how many
    /// of the screen's pixels a point is.
    pub(crate) room: (f32, f32),
    /// How much of the window what stands beside the file takes at its left.
    pub(crate) beside: f32,
    /// The row of tools: which, what they are drawn from, where each stands,
    /// and what a menu of theirs chose to be made.
    bar: crate::ribbon::Kept<Bar>,
    bar_now: bar::Now,
    pub(crate) anchors: crate::widgets::Anchors,
    bar_makes: Option<crate::live::Make>,
    pub(crate) ui_scale: f32,
    pub(crate) view: Option<FileView>,
    pub(crate) scroll: ScrollHandle,
    /// The file held open, so it is found again when another program moves
    /// it (`tick`).
    held: Option<(PathBuf, std::fs::File)>,
    git_seen: Option<marks::GitSeen>,
    /// What is drawn is counted, so another drawing fades in.
    pub(crate) serial: u64,
    /// The serial last seen to come in, and when (`Pane::came_in`).
    came: std::cell::Cell<(u64, std::time::Instant)>,
    pub(crate) mode_serial: u64,
    reads: u64,
    reading: bool,
    /// As it is written, where it shows two ways.
    pub(crate) raw: bool,
    /// Where the reader was, while the file is turned from one way to the
    /// other (`pane/turn.rs`), and how far down its rendered side was left.
    turn: Option<turn::Turn>,
    /// The person was last writing in the file, so its rendered side has the
    /// keyboard when it is turned back to.
    wrote_here: bool,
    /// The keyboard is a question's or a name's for a moment (`lends_keys`).
    lent: bool,
    /// How many changes were typed in it (`typed`).
    typed: u64,
    left_at: Pixels,
    turned: Option<turn::Came>,
    /// Where the file was left, still to be gone back to, and on the way there.
    left: crate::left::Left,
    going: left::Going,
    pub(crate) editor: Option<FileEditor>,
    pub(crate) draft: Option<Draft>,
    pub(crate) doc_canvas: Option<DocCanvas>,
    /// A note that writes itself down (`pane/itself.rs`): the writing that is
    /// due, a text to be taken in at the next draw, and what the code editor's
    /// capitals go by.
    write_due: Option<gpui::Task<()>>,
    taken: Option<given::Taken>,
    /// What the product asked of it from outside (`pane/given.rs`): its changes
    /// let go of, a place to be shown and since when.
    let_go: bool,
    /// The text last taken in from outside: come back as a change of this pane's
    /// own, it is not one, and no other window is told of it.
    took: Option<String>,
    /// What the editor has taken in and the words as they read have not is
    /// another device's.
    foreign_due: bool,
    place_due: Option<(std::ops::Range<usize>, std::time::Instant)>,
    /// It takes no change, and its words are this large where that is not what
    /// the settings say.
    reading_only: bool,
    sizes: Option<(f32, f32)>,
    /// How large its words are against that, for as long as it is open, and what
    /// is held still while a gesture turns it (`pane/zoom.rs`).
    larger: f32,
    held_under: Option<zoom::Under>,
    /// The language it was said to be in at its foot, kept with its place
    /// (`spelling.rs`).
    pub(crate) tongue: Option<&'static str>,
    /// How much of the page's foot something of the product's covers.
    foot_covered: f32,
    /// Only to be looked at (`pane/looked.rs`), and how large a picture is.
    looked: bool,
    enlarged: Option<f32>,
    /// The text as it is written stands beside it (`pane/beside.rs`), where,
    /// and whether that side was written in last; and files held over the page.
    beside_out: bool,
    beside_at: Rc<std::cell::Cell<Bounds<Pixels>>>,
    hand_beside: bool,
    held_at: Option<Point<Pixels>>,
    /// What the product stands over the words (`Host::over_words`), made for
    /// the draw at hand.
    over_now: std::cell::RefCell<Option<AnyElement>>,
    pub(crate) capitals: crate::live::Capitals,
    /// The files in the text's frames are to be looked at again.
    look_due: bool,
    /// Whether a notebook's cells can be written in, and of which reading.
    book_reads: std::cell::Cell<(usize, bool)>,
    /// A notebook's kernel, and the cells at work (`pane/running.rs`).
    pub(crate) runs: running::Runs,
    /// The pointer is under its last line, where a press writes on.
    under_words: bool,
    reading_view: std::cell::RefCell<Option<Entity<FileDoc>>>,
    pub(crate) focus: FocusHandle,
    pub focus_due: bool,
    /// The disk has another version than the changes here were made to, or
    /// nothing any more; the question a save asks of it, and the version it was
    /// answered may be written over (`pane/disk.rs`).
    newer: bool,
    gone: bool,
    clash: Option<disk::Clash>,
    over: Option<std::time::SystemTime>,
    pictures: Entity<crate::pictures::Kept>,
    // -- a Word document
    pub(crate) word: Option<crate::written::Office<crate::word::WordPane>>,
    word_scroll: Option<ScrollHandle>,
    /// A document read and not yet given its view.
    word_due: Option<(PathBuf, crate::word::Opened)>,
    /// The workbook showing opened with a password.
    secret: bool,
    // -- a deck
    deck: deck::DeckHere,
    /// The window is about to close on the file: a save of it is waited
    /// on to its end.
    pub closing: bool,
    /// A save waits on its formatter, on a thread of its own: the file is
    /// written when it answers.
    pub formatting: bool,
    // -- a PDF
    pub(crate) reader: Option<Entity<crate::reader::Reader>>,
    // -- a page of HTML
    html_shot: Option<(HtmlKey, Arc<crate::html_shot::Shot>)>,
    html_want: std::cell::Cell<f32>,
    html_fit_at: Option<(HtmlKey, std::time::Instant)>,
    html_busy: bool,
    pub(crate) html_web: Option<crate::html_web::Web>,
    html_web_none: bool,
    /// How large the page is drawn, and what its find has: how many, and
    /// which is gone to. None until it has answered.
    page_size: f32,
    page_found: Option<(usize, usize)>,
    magnet: crate::magnet::Magnet,
    pub(crate) finder: find::FindBar,
    /// What a link being typed may lead to (`pane/links.rs`).
    pub(crate) offers: links::Offers,
    line_ask: line::LineAsk,
    pub(crate) spell: crate::parts::spell::Speller<usize>,
    /// What is selected in the code editor, held by the pointer.
    pub(crate) carried: crate::sublime::Carried,
    // -- the find of a file as it reads
    pub(crate) text_find: gpui_component::text::TextFind,
    text_find_due: std::cell::Cell<bool>,
    /// The part of the file a link leads to, by its address, and since when:
    /// gone to once its headings are known and laid out (`pane/heads.rs`).
    part_due: Option<(String, std::time::Instant)>,
    /// The views a notebook is read in, for ⌘A.
    read_views: gpui_component::text::KeptViews,
    // -- a table, and its text on its way to the code editor
    pub(crate) sheet: Option<crate::written::Office<crate::sheet::SheetPane>>,
    pub(crate) grid_text: Option<Arc<str>>,
    pub(crate) password_input: Entity<gpui_component::input::InputState>,
    // -- the headings
    heads_spots: gpui_component::text::HeadingSpots,
    heads: Option<(HeadsOf, Rc<Vec<FileHead>>)>,
    heads_asked: Option<(HeadsOf, PathBuf)>,
    heads_for: Option<PathBuf>,
    head_pick: Option<(PathBuf, usize, u64)>,
    glide: u64,
    // -- the marks beside the editor
    pub(crate) peek: Option<FilePeek>,
    peek_serial: u64,
    peek_scroll: ScrollHandle,
    here: tools::HereKept,
    /// Where the code editor was last laid out, for the scroll router.
    pub(crate) editor_at: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The offer of a language's grammar, at the code's corner.
    pub(crate) grammar_offer: Option<crate::grammars::Offer>,
    _subs: Vec<Subscription>,
}

impl FileEditor {
    /// Whether what is in the editor is not what the file holds.
    pub(crate) fn dirty(&self, cx: &App) -> bool {
        self.saved.as_ref().is_some_and(|saved| !saved.is(self.state.read(cx).text()))
    }
}

impl Pane {
    /// A file opened in a tab, read now: what is on the disk shows in the
    /// tab's first frame where it can be read in a moment. `draft` is what was
    /// typed in it and not saved. One that never had a place
    /// (`untitled_path`) is a new file again, with what was typed.
    pub fn open(path: &Path, scrollers: Rc<Scrollers>, draft: Option<Draft>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if *path == untitled_path(&name) {
            return Self::untitled(&name, scrollers, draft.map(|d| d.text.to_string()).unwrap_or_default(), window, cx);
        }
        let mut me = Self::new(path, scrollers, window, cx);
        me.draft = draft;
        me.read(path, cx);
        me
    }

    /// A new file named `name`, with no place on the disk until it is
    /// saved.
    pub fn untitled(name: &str, scrollers: Rc<Scrollers>, text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = untitled_path(name);
        let mut me = Self::new(&path, scrollers, window, cx);
        me.untitled = Some(name.to_string());
        let word = path.extension().and_then(|e| e.to_str()).is_some_and(|e| crate::word::opens(&e.to_ascii_lowercase()) == Some(true));
        if word {
            crate::office_faces::bring(["Calibri", "Cambria", "Cambria Math"], crate::office_faces::For::Word);
            me.take_word(&path, crate::word::Opened::of(&path, wordcraft_doc::Document::new()), window, cx);
        }
        if path.extension().and_then(|e| e.to_str()).is_some_and(|e| crate::deck::opens(&e.to_ascii_lowercase()).is_some()) {
            me.new_deck(&path);
            me.view = Some(FileView { path: path.clone(), mtime: None, body: FileBody::Deck, source: None, coding: Default::default() });
            return me;
        }
        let book = path.extension().is_some_and(|e| e == "xlsx");
        me.view = Some(FileView { path: path.clone(), mtime: None, body: if word { FileBody::Word } else if book { FileBody::Grid(Arc::new(std::sync::Mutex::new(Some(crate::sheet::blank(&path))))) } else { edited_body(&path, "") }, source: (!word && !book).then(|| "".into()), coding: Default::default() });
        if !text.is_empty() {
            me.draft = Some(Draft { text: Typed::Text(text.into()), base: None });
        }
        me
    }

    fn new(path: &Path, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        use gpui_component::input::{InputEvent, InputState};
        let password_input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t("Password")));
        let me = cx.weak_entity();
        let all = cx.default_global::<Panes>();
        all.open.retain(|p| p.upgrade().is_some());
        all.open.push(me);
        let cfg = all.settings.clone();
        let subs = vec![
            // Whatever it tells its window, something may have been typed.
            cx.subscribe_self(|_, _: &PaneEvent, cx| crate::drafts::soon(cx)),
            cx.subscribe_in(&password_input, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.unlock(window, cx);
                }
            }),
        ];
        let left = crate::left::Left::of(path);
        let was = left::Place::of(&left);
        let tongue = was.as_ref().and_then(|p| Some(file_core::check::choice(p.language.as_deref()?)));
        let raw = was.and_then(|p| p.raw).unwrap_or(cfg.raw);
        Self {
            path: path.to_path_buf(),
            untitled: None,
            cfg,
            scrollers,
            framed: None,
            shown: true,
            covered: false,
            room: (0., 0.),
            beside: 0.,
            bar: crate::ribbon::Kept::new(Bar::None),
            bar_now: Default::default(),
            anchors: Default::default(),
            bar_makes: None,
            ui_scale: window.scale_factor(),
            view: None,
            scroll: ScrollHandle::new(),
            held: None,
            git_seen: None,
            serial: 0,
            came: std::cell::Cell::new((u64::MAX, std::time::Instant::now())),
            mode_serial: 0,
            reads: 0,
            reading: false,
            raw,
            turn: None,
            wrote_here: false,
            lent: false,
            typed: 0,
            left_at: px(0.),
            turned: None,
            left,
            going: Default::default(),
            editor: None,
            draft: None,
            doc_canvas: None,
            write_due: None,
            taken: None,
            foreign_due: false,
            let_go: false,
            took: None,
            place_due: None,
            reading_only: false,
            sizes: None,
            larger: 1.,
            held_under: None,
            tongue,
            foot_covered: 0.,
            looked: false,
            enlarged: None,
            beside_out: false,
            beside_at: Default::default(),
            hand_beside: false,
            held_at: None,
            over_now: Default::default(),
            capitals: Default::default(),
            look_due: false,
            book_reads: Default::default(),
            runs: Default::default(),
            under_words: false,
            reading_view: Default::default(),
            focus: cx.focus_handle(),
            focus_due: true,
            newer: false,
            gone: false,
            clash: None,
            over: None,
            pictures: crate::pictures::Kept::new(cx),
            word: None,
            word_scroll: None,
            word_due: None,
            secret: false,
            deck: Default::default(),
            closing: false,
            formatting: false,
            reader: None,
            html_shot: None,
            html_want: Default::default(),
            html_fit_at: None,
            html_busy: false,
            html_web: None,
            html_web_none: false,
            page_size: 1.,
            page_found: None,
            magnet: Default::default(),
            finder: find::FindBar::new(window, cx),
            offers: Default::default(),
            line_ask: line::LineAsk::new(window, cx),
            spell: crate::parts::spell::Speller::new(window, cx),
            carried: Default::default(),
            text_find: Default::default(),
            text_find_due: Default::default(),
            part_due: None,
            read_views: Default::default(),
            sheet: None,
            grid_text: None,
            password_input,
            heads_spots: Default::default(),
            heads: None,
            heads_asked: None,
            heads_for: None,
            head_pick: None,
            glide: 0,
            peek: None,
            peek_serial: 0,
            peek_scroll: ScrollHandle::new(),
            here: Default::default(),
            editor_at: Default::default(),
            grammar_offer: None,
            _subs: subs,
        }
    }

    /// The name on the file's tab.
    pub fn name(&self) -> String {
        self.untitled.clone().unwrap_or_else(|| self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
    }

    /// The name offered as it is saved somewhere: one of a kind that can
    /// be written, where its own cannot.
    pub fn name_to_save(&self, cx: &App) -> String {
        let name = self.name();
        match self.written_as(cx) {
            // Of its own kind and still not to be written over: beside it.
            Some(ext) if Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) => {
                format!("{} 2.{ext}", Path::new(&name).file_stem().unwrap_or_default().to_string_lossy())
            }
            Some(ext) => Path::new(&name).with_extension(ext).to_string_lossy().to_string(),
            None => name,
        }
    }

    /// The kind the file is saved as, where its own is read and not
    /// written (an older .doc, .xls or .ppt): it is another file then, so
    /// a save asks for its place.
    fn written_as(&self, cx: &App) -> Option<&'static str> {
        let ext = self.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        // A workbook that is written but has parts that are not keeps its
        // kind, and its macros with it.
        let book = ["xlsm", "xltx", "xltm"].into_iter().find(|k| *k == ext).unwrap_or("xlsx");
        let (written, to) = match self.view.as_ref()?.body {
            // One with more in it than is read here is kept as it is.
            FileBody::Word => (crate::word::opens(&ext).filter(|_| !self.word.as_ref().is_some_and(|w| w.read(cx).left_out())), "docx"),
            FileBody::Deck => (crate::deck::opens(&ext), "pptx"),
            _ => {
                let grid = self.grid()?.read(cx);
                (Some(grid.writes()), if grid.data.book().is_some() { book } else { "csv" })
            }
        };
        (written != Some(true)).then_some(to)
    }

    /// Whether a save asks for a place first: the file has none yet, or is
    /// of a kind that is only read.
    pub fn saves_elsewhere(&self, cx: &App) -> bool {
        self.untitled.is_some() || self.written_as(cx).is_some()
    }

    /// Where the system's web view stands in the window for a page of HTML: a
    /// press there is the page's, whatever the window draws under it.
    pub fn web_at(&self) -> Option<Bounds<Pixels>> {
        self.html_web.as_ref()?.placed_at()
    }

    /// The folder the file's own links and pages are read from.
    fn root(&self) -> PathBuf {
        self.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// Another file shows, or this one is let go: what stands in the window
    /// for it goes, and it keeps its place.
    pub fn behind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = false;
        // A question of a file no longer in view is let be.
        self.keeps(disk::Keeps::Neither, window, cx);
        self.html_web_sync(window, cx);
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.away(cx));
        }
        self.write_now(cx);
    }

    /// The file goes to another window as it is, with what is not saved, its
    /// undo steps and its place: once it is `behind` in the one it leaves,
    /// and before the other shows it. What is kept by the window is the new
    /// one's from here on: its router, the keyboard's comings and goings, and
    /// the web view of a page, which is moved and not read again. What the
    /// pane listens to and waits for gpui answers in the window that shows it.
    pub fn move_to(&mut self, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) {
        for (_, figure) in self.figures() {
            figure.update(cx, |f, cx| f.move_to(scrollers.clone(), window, cx));
        }
        self.scrollers = scrollers;
        if let Some(canvas) = &self.doc_canvas {
            canvas.editor.update(cx, |e, cx| e.move_window(cx));
        }
        if let Some(ed) = &self.editor {
            // What it was still coloring was the other window's to end.
            ed.state.update(cx, |s, cx| s.refresh(cx));
        }
        if let Some(grid) = self.grid().cloned() {
            grid.update(cx, |g, cx| g.move_to(window, cx));
        }
        if let Some(web) = self.html_web.as_mut() {
            web.move_to(window, cx);
        }
        cx.notify();
    }

    fn showing(&self) -> bool {
        self.shown && self.view.is_some()
    }

    pub(crate) fn open_menu(&mut self, at: Point<Pixels>, items: Vec<(&'static str, MenuDo)>, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::Menu(at, items));
    }

    /// A link followed: an address is the system's, a file is opened in a
    /// tab, a folder shown in the file manager.
    pub fn open_link(&mut self, url: &str, _: &mut Window, cx: &mut Context<Self>) {
        use crate::links::{target, Target};
        if let Some(follows) = &self.framed {
            return follows(url, cx);
        }
        if let Some((inside, _)) = crate::live::wiki_of(url) {
            return self.open_named(inside, cx);
        }
        match target(url) {
            Target::Here(part) => self.part_due = (!part.is_empty()).then(|| (part, std::time::Instant::now())),
            Target::Url(u) if !crate::sys::opens(&u) => cx.emit(PaneEvent::Bad(tf("No app on this computer opens {what}", &[("what", &u)]))),
            Target::Url(u) => cx.open_url(&u),
            Target::Path(p, part) => {
                let p = match p.strip_prefix("~") {
                    Ok(rest) => file_core::paths::home().join(rest),
                    Err(_) => p,
                };
                let found = if p.is_absolute() { p.clone() } else { self.root().join(&p) };
                if !found.exists() && crate::notes().library() {
                    // A library finds a file that is not where the link says.
                    return self.open_named(url.trim(), cx);
                }
                if found.is_dir() {
                    crate::sys::reveal(&found);
                } else if found.exists() {
                    heads::go_once_open(&found, part);
                    cx.emit(PaneEvent::Open(found));
                } else {
                    cx.emit(PaneEvent::Bad(tf("There is no file at {path}", &[("path", &p.display())])));
                }
            }
        }
    }

    /// What a scroller of the pane's own says of itself to the window's
    /// router.
    fn name_scrollers(&self, cx: &Context<Self>) {
        let Some(word) = self.word_here() else {
            return match self.sizes_words() {
                true => self.scrollers.name_zoom(&self.scroller(), self.words_wheel(cx)),
                false => self.scrollers.name(&self.scroller()),
            };
        };
        let to = word.downgrade();
        self.scrollers.name_zoom(
            &self.scroller(),
            Rc::new(move |e, _, cx| {
                let _ = to.update(cx, |w, cx| w.zoom_wheel(e, cx));
            }),
        );
        if let Some(list) = word.read(cx).side_scroller() {
            self.scrollers.name(&list);
        }
        // A comment's card stands over its page.
        if let Some(lines) = word.read(cx).comment_scroller() {
            self.scrollers.name(&lines);
        }
    }

    /// The scrollers of what stands over the window for a document, a table
    /// or a deck, said to its router, and that something does.
    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        if let Some(word) = &self.word {
            word.read(cx).name_over(scrollers, cx);
        }
        if let Some(deck) = self.deck() {
            deck.read(cx).name_over(scrollers, cx);
        }
        if let Some(grid) = self.grid() {
            grid.read(cx).name_over(scrollers, cx);
        }
        if let Some(reader) = &self.reader {
            reader.read(cx).name_over(scrollers, cx);
        }
    }

    /// Everything a frame is made from brought up to date. The window calls
    /// it before it draws the tab showing.
    pub(crate) fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ui_scale = window.scale_factor();
        self.sync_deck(window, cx);
        if self.newer && !self.dirty(cx) {
            self.tick(cx);
        }
        // Before the rendered editor is made to follow the text, so that a letter
        // typed next is typed in what was taken in; and after, for a file whose
        // editor is made just now.
        self.take_in(window, cx);
        self.sync_editor(window, cx);
        self.take_in(window, cx);
        if std::mem::take(&mut self.look_due) {
            self.look_at_things(window, cx);
        }
        self.grid_sync(window, cx);
        self.turn_sync(window, cx);
        if let Some((path, doc)) = self.word_due.take().filter(|(path, _)| self.view.as_ref().is_some_and(|v| v.path == *path)) {
            self.take_word(&path, doc, window, cx);
            if let (Some(word), Some(draft)) = (&self.word, self.draft.take()) {
                word.update(cx, |w, cx| w.restored(draft.base, cx));
            }
        }
        if let Some(word) = self.word_here() {
            let room = self.room;
            word.update(cx, |w, _| w.sheet = room);
        }
        if let Some(grid) = self.grid().cloned() {
            let wide = self.room.0;
            grid.update(cx, |s, _| s.wide = wide);
        }
        self.sync_reader(window, cx);
        self.focus_land(window, cx);
        self.beside_sync(window, cx);
        self.offers_sync(window, cx);
        self.writing_sync(cx);
        self.html_web_sync(window, cx);
        self.html_fit(cx);
        self.runs_sync(window, cx);
        self.find_follow(window, cx);
        self.text_find_show(window, cx);
        // Before a part or a place asked for is gone to: with one due, where
        // the file was left is let be.
        crate::left::keep(self, window, cx);
        self.part_go(window, cx);
        self.place_go(window, cx);
    }
}

/// Where a file never saved stands in name: under the app's own folder,
/// where nothing is ever written at it.
pub fn untitled_path(name: &str) -> PathBuf {
    file_core::paths::state_dir().join("untitled").join(name)
}

/// How long the file's pane takes to come and to go.
pub(crate) const FILE_ANIM: Duration = Duration::from_millis(200);

/// A markdown file as it reads, in a view of its own that the window
/// keeps from one frame to the next. The window draws a frame whenever
/// anything in it moves (a session's spinner, a card coming up), and a
/// long document took longer to lay out than a frame lasts: a frame that
/// changes nothing in the file neither lays it out nor paints it again.
/// A kept view is laid out at the height it is given rather than
/// measured, so it is given the height it last had, and a change of that
/// is taken up the frame after. It is drawn afresh whenever what it is
/// drawn from changes, and while it fades in, which it does itself: what
/// is kept keeps the opacity it was painted at, and a fade above it,
/// which a tab change starts again (the pane is then at another place in
/// the window's tree), left a kept file blank.
///
/// It keeps its text views' states too, one for each appearance, which a
/// view keeps by its place otherwise: a change of tab parsed the whole
/// file again on the window's thread.
pub(crate) struct FileDoc {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
    pub(crate) shown: Option<DocShown>,
    pub(crate) find: gpui_component::text::TextFind,
    pub(crate) spots: gpui_component::text::HeadingSpots,
    pub(crate) kept: gpui_component::text::KeptViews,
    /// The text's view and the YAML header's, light then dark.
    pub(crate) states: [Option<(Entity<gpui_component::text::TextViewState>, Entity<gpui_component::text::TextViewState>)>; 2],
    pub(crate) height: Rc<std::cell::Cell<Pixels>>,
    /// The serial of the fade the file came in with, and when it began.
    pub(crate) fade: (u64, std::time::Instant),
}

impl Pane {
    /// What the pane shows, fading in once each time it is another thing: a
    /// file read, a way of showing it. Off the pane's
    /// own clock, since an animation of gpui's begins again whenever it was
    /// not drawn the frame before, and a tab gone back to blinked.
    pub(crate) fn came_in(&self, what: Div) -> Div {
        if self.came.get().0 != self.serial {
            self.came.set((self.serial, std::time::Instant::now()));
        }
        let (t, moving) = crate::widgets::run(self.came.get().1, FILE_ANIM);
        what.opacity(t).when(moving, |d| d.child(crate::widgets::next_frame()))
    }
}

impl FileDoc {
    /// Still fading in, and so drawn afresh each frame.
    pub(crate) fn fading(&self) -> bool {
        self.fade.1.elapsed() < FILE_ANIM
    }
}

/// What a file's text is drawn with, besides the text.
#[derive(Clone, PartialEq)]
pub(crate) struct DocShown {
    pub(crate) quarto: Option<file_core::math::Dialect>,
    /// The words found, their case, and the current match, while the
    /// find bar is open.
    pub(crate) find: Option<(String, bool, usize)>,
    pub(crate) size: f32,
    /// The conversation's face, which a file as it reads is set in too.
    pub(crate) face: Option<SharedString>,
    pub(crate) pad: (f32, f32),
    pub(crate) look: (bool, Hsla, Hsla, Hsla),
}

impl Render for FileDoc {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _within = crate::widgets::within();
        let theme = cx.theme().clone();
        let Some(shown) = self.shown.clone() else { return div().into_any_element() };
        let pad_y = shown.pad.1;
        let appearance = usize::from(theme.mode.is_dark());
        let (text_state, fields_state) = self.states[appearance].get_or_insert_with(|| (cx.new(|cx| gpui_component::text::TextViewState::markdown("", cx)), cx.new(|cx| gpui_component::text::TextViewState::markdown("", cx)))).clone();
        // A YAML header is the file's fields, not its first words
        // (markdown reads it as a rule and a heading): a card over the
        // text, drawn as a table in the same text, so a selection runs
        // through it as through the rest.
        let (band, rest) = match file_core::files::front_matter(&self.text) {
            Some((fields, rest)) => {
                let band = div()
                    .id("doc-header")
                    .mt(px(6.))
                    .mb(px(pad_y))
                    .px(px(14.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .bg(theme.muted.opacity(if theme.mode.is_dark() { 0.5 } else { 0.55 }))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(shown.size))
                    .child(crate::prose::md_view_fields(fields_state, file_core::files::front_matter_table(&fields), self.kept.clone(), cx));
                (Some(band), rest.to_string())
            }
            None => (None, self.text.to_string()),
        };
        let find = shown.find.is_some().then(|| self.find.clone());
        let view = crate::prose::md_view_file(text_state, rest, shown.quarto, find, Some(self.spots.clone()), self.kept.clone(), None, None, crate::fonts::code_px(shown.size), cx);
        let height = self.height.clone();
        // It comes in as the pane's other contents do, over `FILE_ANIM`.
        let (t, moving) = crate::widgets::run(self.fade.1, FILE_ANIM);
        if moving {
            window.request_animation_frame();
        }
        v_flex()
            .w_full()
            .relative()
            .opacity(t)
            .children(band)
            .child(div().text_size(px(shown.size)).line_height(relative(1.6)).when_some(shown.face.clone(), |d, face| crate::fonts::Faced::faced(d, face, cx)).child(view))
            .child(
                canvas(
                    move |bounds, window, _| {
                        if (bounds.size.height - height.get()).abs() > px(0.5) {
                            height.set(bounds.size.height);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }
}
/// What a file is set in from its pane's edges: at the sides, and at
/// the top and the foot. A table's grid has none.
pub(crate) const FILE_PAD: (f32, f32) = (18., 16.);

/// The PDF's find: the card's own height and the room around it.
pub(crate) const FIND_CARD_H: f32 = 6. + 4. + 40.;

/// What `sync_file_editor` makes an editor from.
pub(crate) struct EditorWant {
    pub(crate) key: String,
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
    pub(crate) lang: &'static str,
    pub(crate) saved: Option<Arc<str>>,
    pub(crate) mtime: Option<std::time::SystemTime>,
}

/// The editor in the file's pane, and what it needs to save.
pub(crate) struct FileEditor {
    /// A name for the file and what it held when the editor was made.
    pub(crate) key: String,
    pub(crate) path: PathBuf,
    /// The language, as `render_md::lang_for_path` names it.
    pub(crate) lang: &'static str,
    /// A text of words whose columns are made with spaces (`pane/plain.rs`).
    pub(crate) lined_up: bool,
    pub(crate) state: Entity<gpui_component::input::EditorState>,
    /// What the file held when it was read or last saved here, and when
    /// it was written; None when the file is read only.
    pub(crate) saved: Option<Held>,
    pub(crate) mtime: Option<std::time::SystemTime>,
    /// What git has of the file (`git::base_text`), which the marks in
    /// the margin compare the editor's text with; none for a file git
    /// does not track. Whether the marks are to be worked out again,
    /// and whether they are being.
    pub(crate) base: Option<std::sync::Arc<str>>,
    pub(crate) marks_due: bool,
    pub(crate) marks_busy: bool,
    /// The places the text differs from git's copy, as last worked out:
    /// a mark's `id` is its place here.
    pub(crate) hunks: Vec<git::Hunk>,
    /// What is marked as misspelled or ungrammatical in a file of prose
    /// (`spelling.rs`), the text it was found in, the count of checks
    /// asked for, and whether the word at the caret is marked yet.
    pub(crate) issues: Vec<file_core::check::Issue>,
    pub(crate) issues_for: Held,
    pub(crate) check_serial: u64,
    /// The check under way, which ends with the file: let go on, it read a closed one to its end and held it.
    pub(crate) check: Option<gpui::Task<()>>,
    pub(crate) check_at_caret: bool,
    /// The count of what changes a mark (`proof::rev`) it was checked at.
    pub(crate) check_rev: u64,
    /// The marks drawn under those, a collection of the editor's
    /// decorations, made at the first marks.
    pub(crate) spell_marks: Option<gpui_component::input::TextDecorationCollection>,
    /// What the text was told to be in, once it was, and the language each part of
    /// it from a byte on is checked in.
    pub(crate) told: Option<file_core::tongue::Told>,
    pub(crate) spoken: Vec<(usize, Option<&'static str>)>,
}

/// How long `show_file` waits on a file's reading before letting the
/// window go on: about a frame and a half at most, so a file read in that
/// time shows as soon as it is clicked.
pub(crate) const READ_WAIT: std::time::Duration = std::time::Duration::from_millis(24);

impl Pane {
    /// A Word document is read off the main thread and given a pane of
    /// its own to be written in. One showing already stays, with what
    /// was written in it; when the file has changed on the disk and
    /// nothing here is unsaved, it is read again.
    pub(crate) fn show_word(&mut self, path: &Path, cx: &mut Context<Self>) {
        let on_disk = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        let have = self.word.as_ref().map(|w| w.read(cx)).filter(|w| w.path == path).map(|w| (w.dirty(), w.mtime));
        match have {
            Some((dirty, mtime)) if dirty || mtime == on_disk => return,
            Some(_) => {}
            None => {
                self.word = None;
                self.word_scroll = None;
            }
        }
        let (path, copy) = (path.to_path_buf(), self.draft.as_ref().and_then(Draft::copy));
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let (got, lost) = cx
                .background_executor()
                .spawn(async move {
                    let (got, lost) = drafted(copy, &from, crate::word::read);
                    (got.and_then(|doc| crate::word::Opened::laid(&from, doc)), lost)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.lost(&path, lost, cx);
                if !this.view.as_ref().is_some_and(|v| v.path == path) {
                    return;
                }
                match (got, this.word.clone().filter(|w| w.read(cx).path == path)) {
                    (Ok(doc), Some(pane)) => pane.update(cx, |pane, cx| pane.reload(doc.into_doc(), cx)),
                    (Ok(doc), None) => {
                        // The view is made where the window is at hand
                        // (`sync`).
                        this.word_due = Some((path, doc));
                    }
                    (Err(why), _) => {
                        this.word = None;
                        this.word_scroll = None;
                        if let Some(v) = this.view.as_mut() {
                            v.body = FileBody::None(tf("{app} cannot show this file: {why}.", &[("app", &crate::app()), ("why", &why)]));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A PDF's reader, made when the file is first drawn and kept while the
    /// tab shows it; one whose file was written anew reads it again.
    fn sync_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.view.as_ref().filter(|v| matches!(v.body, FileBody::Pdf)).map(|v| v.path.clone()) else {
            self.reader = None;
            return;
        };
        let (room, looked) = ((self.room, self.ui_scale), self.looked);
        if let Some(reader) = &self.reader {
            // Until it is read, what was typed is still the draft's alone.
            if self.draft.is_some() && !reader.read(cx).restoring() {
                self.draft = None;
            }
            reader.update(cx, |r, _| {
                if !looked && r.path != path {
                    r.path = path;
                }
                r.set_room(room.0, room.1);
            });
            return;
        }
        // What was typed and not saved is read in the file's place.
        let draft = self.draft.as_ref().and_then(|d| Some((d.copy()?, d.base)));
        let reader = cx.new(|cx| crate::reader::Reader::new(&path, draft, window, cx));
        cx.subscribe(&reader, |this, _, said: &crate::reader::ReaderEvent, cx| {
            match said {
                crate::reader::ReaderEvent::Shut(why) => {
                    if let Some(v) = this.view.as_mut() {
                        v.body = FileBody::None(why.clone());
                    }
                    this.serial += 1;
                }
                crate::reader::ReaderEvent::Menu(at, items) => this.open_menu(*at, items.clone(), cx),
                crate::reader::ReaderEvent::Lost(copy) => {
                    let (left, path) = (save::unread(copy), this.path.clone());
                    this.lost(&path, Some(left), cx);
                }
                crate::reader::ReaderEvent::Changed => cx.emit(PaneEvent::Changed),
                crate::reader::ReaderEvent::Bad(why) => cx.emit(PaneEvent::Bad(why.clone())),
            }
            cx.notify();
        })
        .detach();
        cx.observe(&reader, |_, _, cx| cx.notify()).detach();
        reader.update(cx, |r, _| {
            if looked {
                r.only_looked_at();
            }
            r.set_room(room.0, room.1);
        });
        self.reader = Some(reader);
        self.focus_due = true;
    }

    /// A Word document in a pane of its own, to be written in.
    fn take_word(&mut self, path: &Path, doc: crate::word::Opened, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = crate::written::made(|| cx.new(|cx| crate::word::WordPane::new(path, doc, window, cx))) else { return };
        cx.subscribe(&pane, |_, _, said: &crate::word::WordEvent, cx| {
            match said {
                crate::word::WordEvent::Said(words) => cx.emit(PaneEvent::Bad(words.clone())),
                crate::word::WordEvent::Done(words) => cx.emit(PaneEvent::Done(words.clone())),
                // As every other kind says it, or its draft was written only
                // when something else in the window changed.
                crate::word::WordEvent::Open(path) => cx.emit(PaneEvent::Open(path.clone())),
                crate::word::WordEvent::Dirty => cx.emit(PaneEvent::Changed),
            }
            cx.notify();
        })
        .detach();
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        self.word_scroll = Some(pane.read(cx).pages_scroll());
        self.word = Some(pane);
        self.focus_due = true;
    }

    /// Reads the file, off the main thread. One read in `READ_WAIT` shows
    /// at once, as if read here; a longer one (a large workbook, a long
    /// table in markdown, which its parser takes seconds over) shows when
    /// it is done, if it is still the last asked for, and the window goes
    /// on meanwhile: the file as it was stays, and a file not shown yet is
    /// a blank page.
    fn read(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.reads += 1;
        let serial = self.reads;
        let (from, copy) = (path.to_path_buf(), self.draft.as_ref().and_then(Draft::copy));
        let looked = self.looked;
        let shaper = crate::fonts::Shaper::of(self.cfg.editor, cx);
        let task = cx.background_executor().spawn(async move { if looked { (looked::read(&from), None) } else { read_drafted(&from, copy, shaper) } });
        match cx.foreground_executor().block_with_timeout(READ_WAIT, task) {
            Ok((view, lost)) => {
                self.reading = false;
                self.lost(path, lost, cx);
                self.put(view, cx);
            }
            Err(rest) => {
                self.reading = true;
                if self.view.as_ref().is_none_or(|v| v.path != path && !(self.looked && !matches!(v.body, FileBody::Reading))) {
                    self.view = Some(FileView { path: path.to_path_buf(), mtime: None, body: FileBody::Reading, source: None, coding: Default::default() });
                }
                cx.spawn(async move |this, cx| {
                    let (view, lost) = rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.reads != serial {
                            return;
                        }
                        this.reading = false;
                        this.lost(&view.path, lost, cx);
                        // What shows fades in, as another file does.
                        if this.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Reading)) {
                            this.serial += 1;
                        }
                        this.put(view, cx);
                        // One written again while it was being read.
                        this.tick(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// What was typed and not saved could not be read back: the file shows
    /// as it is, and the person is told where the rest was left.
    pub(crate) fn lost(&mut self, path: &Path, left: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(left) = left else { return };
        self.draft = None;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        cx.emit(PaneEvent::Bad(tf("What was not saved in {name} could not be read back. It is kept at {path}", &[("name", &name), ("path", &left.display())])));
    }

    /// A file that is gone, or that holds no text any more, with words typed
    /// in it that are not saved: the words show and can be saved, and what is
    /// said of the file is not put in their place. Kept as a draft over a page
    /// that said the file could not be read, they were nowhere to be seen, and
    /// a save did nothing.
    fn keep_words(&self, view: &mut FileView, cx: &App) {
        if view.source.is_some() || !matches!(view.body, FileBody::None(_) | FileBody::Code(..) | FileBody::Markdown(_) | FileBody::Html(_)) {
            return;
        }
        let was = self.view.as_ref().filter(|v| v.path == view.path && v.source.is_some()).map(|v| v.coding);
        if let Some(ed) = self.editor.as_ref().filter(|ed| ed.path == view.path && ed.dirty(cx)) {
            view.body = edited_body(&view.path, &ed.state.read(cx).value());
            view.source = ed.saved.as_ref().map(Held::whole);
        } else if let Some(words) = self.draft.as_ref().filter(|d| d.copy().is_none()).map(|d| d.text.to_string()) {
            view.body = edited_body(&view.path, &words);
            view.source = Some("".into());
        } else {
            return;
        }
        view.coding = was.unwrap_or_default();
    }

    /// The file read, put in its place.
    pub(crate) fn put(&mut self, mut view: FileView, cx: &mut Context<Self>) {
        self.keep_words(&mut view, cx);
        let path = view.path.clone();
        let path = path.as_path();
        let word = matches!(view.body, FileBody::Word);
        let deck = matches!(view.body, FileBody::Deck);
        if let Some(reader) = self.reader.clone().filter(|_| matches!(view.body, FileBody::Pdf)) {
            reader.update(cx, |r, cx| r.look_again(cx));
        }
        self.view = Some(view.clone());
        self.same_words(&view, cx);
        if word {
            self.show_word(path, cx);
        } else {
            self.word = None;
            self.word_scroll = None;
        }
        if deck {
            self.show_deck(path, cx);
        } else {
            self.deck = Default::default();
        }
    }

    /// Escape with the keyboard in the file's pane lets go of what is
    /// selected there, as an editor does: the editor's selection, words
    /// selected in a file as it reads, a block of a table's cells.
    /// Whether there was anything to let go.
    pub(crate) fn unselect(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(reader) = self.reader.clone() {
            return reader.update(cx, |r, cx| r.unselect(window, cx));
        }
        if self.view.is_none() || !self.focus.contains_focused(window, cx) {
            return false;
        }
        // The file being written in as it reads is left.
        if self.doc_leave(window, cx) {
            return true;
        }
        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()).filter(|state| !state.read(cx).selected_range().is_empty()) {
            state.update(cx, |s, cx| {
                let caret = s.cursor();
                s.set_selected_range(caret..caret, cx);
            });
            return true;
        }
        if gpui_base::TextSelection::has_selection(window, cx) {
            gpui_base::TextSelection::clear(window, cx);
            cx.notify();
            return true;
        }
        false
    }

    /// The pane's menu: what the place pressed offers, and nothing of
    /// the file's own. What is asked of the file (Add to Message, Open,
    /// Reveal, its paths) is on its tab; here it stood under a Copy that was about the words.
    pub(crate) fn pane_menu(&mut self, items: Vec<(&'static str, MenuDo)>, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.view.is_none() || items.is_empty() {
            return;
        }
        self.open_menu(at, items, cx);
    }

    /// A right click on a file that is not a PDF: Copy for the words
    /// selected. The text under the pointer selects its word at the same
    /// press, so what is selected is asked once the press has been handed
    /// round.
    pub(crate) fn body_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            let text = gpui_base::TextSelection::selected_text(window, cx);
            let link = crate::links::under_the_press();
            this.update(cx, |this, cx| {
                let mut items: Vec<(&'static str, MenuDo)> = Vec::new();
                match link {
                    Some(link) => items.extend(link),
                    None if !text.trim().is_empty() => items.push((t("Copy"), MenuDo::Copy(text))),
                    None => {}
                }
                if this.text_find_here() {
                    items.push((t("Select All"), MenuDo::Edit(crate::menu::EditDo::SelectAll, this.focus.clone())));
                }
                this.pane_menu(items, at, cx);
            });
        });
    }

    /// A file just opened or turned to has the keyboard
    /// (`focus_due`): its editor when it is drawn as written, else
    /// the pane as it reads.
    pub(crate) fn focus_land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not while it is being read: the keyboard went to the blank page, and
        // a file that took a moment to come in took no key.
        if !self.focus_due || !self.showing() || matches!(self.view.as_ref().map(|v| &v.body), Some(FileBody::Reading)) {
            return;
        }
        (self.focus_due, self.lent) = (false, false);
        let Some(v) = self.view.as_ref() else { return };
        let written = self.writes_here();
        // A file with nothing in it is there to be written in; one with
        // words in it is read first, with no mark of its markup showing.
        let empty = v.source.as_ref().is_some_and(|s| s.trim().is_empty()) || self.canvas().is_some_and(|e| e.read(cx).is_blank());
        let canvas = self.doc_canvas.as_ref().filter(|_| (empty || self.wrote_here) && self.doc_editable()).map(|c| c.editor.read(cx).keyboard());
        if matches!(v.body, FileBody::Locked(_)) {
            self.password_input.update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        if let Some(sheet) = self.grid() {
            let handle = sheet.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            return;
        }
        // A page of HTML reads its own keys: the arrows and Space scroll it.
        let page = self.html_web.as_ref().filter(|_| self.page_here()).and_then(|web| web.under()).map(|under| under.focus_handle(cx));
        let handle = match (self.editor.as_ref().filter(|_| written), canvas, &self.word) {
            (Some(ed), ..) => ed.state.read(cx).focus_handle(cx),
            (None, Some(canvas), _) => canvas,
            (None, None, Some(word)) => word.read(cx).focus_handle(cx),
            _ if self.deck().is_some() => self.deck().map_or(self.focus.clone(), |d| d.read(cx).focus_handle(cx)),
            _ => self.reader.as_ref().map(|r| r.read(cx).focus_handle(cx)).or(page).unwrap_or(self.focus.clone()),
        };
        window.focus(&handle, cx);
    }

    /// The editor for the file showing, made when the file, or what it
    /// holds, is another: code, or markdown as it is written.
    pub(crate) fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editor_only(window, cx);
        self.sync_marks(cx);
        // The file written in as it reads, kept as its editor has it, and kept
        // whole while the file shows as it is written: its undo, its caret.
        if self.doc_canvas_now(window, cx).is_none() && !self.doc_writable() {
            self.doc_canvas = None;
        }
    }

    fn sync_editor_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(want) = self.editor_want() else {
            // Kept, with its undo and its place, while the file shows its
            // other side.
            let turned = self.view.as_ref().is_some_and(|v| shows_two_ways(v) && v.source.is_some());
            if self.editor.as_ref().is_some_and(|ed| ed.path != self.path || !(turned || ed.dirty(cx))) && !matches!(self.view.as_ref().map(|v| &v.body), Some(FileBody::Reading)) {
                self.editor = None;
            }
            return;
        };
        if let Some(ed) = &self.editor {
            // The same file, changed in the editor and not saved: the
            // editor stays as it is whatever the disk now holds. Saving
            // asks.
            if ed.key == want.key {
                return;
            }
            // Letters an input method is making a word of are let be: at the
            // draw after them.
            if ed.path == want.path && ed.saved.is_some() && self.composing(cx) {
                return;
            }
            // Not with nothing unsaved either, where the cloud put what was
            // written here aside for another device's.
            let aside = || self.writes_itself().is_some() && want.saved.as_ref().zip(ed.saved.as_ref()).is_some_and(|(disk, saved)| crate::host().is_some_and(|h| h.began(&want.path, &saved.whole(), disk).is_some()));
            if ed.path == want.path && (ed.dirty(cx) || ed.mtime != want.mtime && aside()) {
                if let Some(disk) = want.saved.as_ref().filter(|_| ed.mtime != want.mtime) {
                    self.join_disk(&disk.clone(), want.mtime, &want.key, window, cx);
                }
                return;
            }
            // The file changed on the disk with nothing here unsaved: the
            // editor takes the stretch that differs, one step of its undo,
            // and the caret stays by the words it was in.
            if ed.path == want.path && ed.lang == want.lang && ed.saved.is_some() && want.saved.is_some() {
                if ed.state.read(cx).value().as_ref() != want.text.as_ref() {
                    // A file a person saves has it as a step of undo: what an
                    // agent wrote can be taken back where it shows.
                    self.foreign_due = self.writes_itself().is_some();
                    self.change_by_words(&want.text.clone(), window, cx);
                }
                if let Some(ed) = self.editor.as_mut() {
                    (ed.key, ed.saved, ed.mtime) = (want.key, want.saved.map(Held::new), want.mtime);
                    ed.marks_due = true;
                }
                return;
            }
        }
        let language = editor_language(want.lang);
        // What was typed and not saved is back, over the file it was typed
        // over.
        let draft = self.draft.take().filter(|_| want.saved.is_some());
        let mtime = draft.as_ref().map(|d| d.base).unwrap_or(want.mtime);
        let coding = self.view.as_ref().map(|v| v.coding).unwrap_or_default();
        let text = draft.map_or_else(|| want.text.to_string(), |d| coding.plain_text(&d.text.to_string()));
        // One step of indent is the file's own, and a new line starts
        // where the language says (`crate::editing`): its indent query
        // over the tree, compiled now so the first Enter can read it.
        let key = crate::editing::key(want.lang);
        let step = file_core::editing::unit(key, &text);
        let tabs = step == "\t";
        let columns = if tabs { file_core::editing::lang(key).map_or(4, |l| l.tab_width.max(1)) } else { step.len() };
        crate::editing::indent_query(language, key);
        let pane = cx.entity().downgrade();
        // A text of words is a page: its lines are folded, and have no numbers.
        let plain = self.plain_page();
        let lined_up = plain && plain::lined_up(&text);
        let paged = plain && !lined_up;
        let state = cx.new(|cx| {
            let mut state = gpui_component::input::EditorState::new(window, cx).language(language).line_number(!plain).folding(!plain).indent_guides(!plain).soft_wrap(paged || written::wraps()).tab_size(gpui_component::input::TabSize { tab_size: columns, hard_tabs: tabs });
            state.set_next_line_indent(move |line| Some(crate::editing::enter(language, key, line, &step)));
            // A pair's close as its open is typed, and a pair around a
            // selection, the language's.
            state.set_auto_pairs(crate::editing::pairs(key));
            state.lsp_mut().completion_provider = Some(std::rc::Rc::new(crate::suggest::Raw(pane)));
            // Its find's card is the pane's (`pane/find.rs`).
            state.set_search_apart(cx);
            state.set_value(text, window, cx);
            state
        });
        // A click on a mark in the margin opens that change.
        let opener = cx.entity().downgrade();
        state.update(cx, |s, _| {
            s.set_gutter_click(move |id, at, _, cx| {
                let _ = opener.update(cx, |this, cx| this.open_peek(id, at, cx));
            })
        });
        // The tab says "not saved" from the first letter, and the margin's
        // marks follow what is typed.
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&state, window, |this, state, ev: &gpui_component::input::InputEvent, window, cx| {
            if let gpui_component::input::InputEvent::Change = ev {
                let state = state.clone();
                this.raw_capital(&state, window, cx);
                if let Some(ed) = this.editor.as_mut().filter(|ed| ed.state == state) {
                    ed.marks_due = true;
                }
                this.typed += 1;
                this.wrote_here |= this.raw;
                this.let_go = false;
                cx.emit(PaneEvent::Changed);
                this.changed_here(cx);
                this.writing_changed(&state, cx);
            }
        })
        .detach();
        let path = want.path.clone();
        self.editor = Some(FileEditor { key: want.key, path: want.path, lang: want.lang, lined_up, state, saved: want.saved.map(Held::new), mtime, base: None, marks_due: false, marks_busy: false, hunks: Vec::new(), issues: Vec::new(), issues_for: Held::default(), check_serial: 0, check: None, check_at_caret: true, check_rev: 0, spell_marks: None, told: None, spoken: Vec::new() });
        self.read_base(path, cx);
        self.check_soon(cx);
        self.grammar_check(language, cx);
        cx.emit(PaneEvent::Changed);
    }

    /// What the file's pane wants an editor for, if anything: code, or
    /// markdown or a table as it is written.
    pub(crate) fn editor_want(&self) -> Option<EditorWant> {
        let v = self.view.as_ref()?;
        let (text, lang): (Arc<str>, &'static str) = match &v.body {
            FileBody::Code(text, lang, _) => (v.source.clone().unwrap_or_else(|| text.clone()), *lang),
            // A LaTeX or Typst file is its own words, not the markdown it
            // reads as.
            FileBody::Markdown(text) if self.raw => (v.source.clone().unwrap_or_else(|| text.clone()), if written_as(&v.path).is_some() { file_core::files::lang_for_path(&v.path.to_string_lossy()) } else { "markdown" }),
            // Markdown the pane holds whole has its editor as it reads
            // too: what is written in a block there is written in the
            // editor's text (`pane/doc.rs`), as a table's cell is.
            FileBody::Markdown(text) if v.source.is_some() && text.len() <= doc::most() => (v.source.clone()?, if written_as(&v.path).is_some() { file_core::files::lang_for_path(&v.path.to_string_lossy()) } else { "markdown" }),
            FileBody::Html(text) if self.raw => (v.source.clone().unwrap_or_else(|| text.clone()), "html"),
            FileBody::Notebook(_) if self.raw || v.source.as_ref().is_some_and(|s| s.len() <= file_core::notebook::MOST) => (v.source.clone()?, "json"),
            FileBody::Grid(_) if self.raw => (v.source.clone()?, if v.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv")) { "tsv" } else { "csv" }),
            _ => return None,
        };
        Some(EditorWant { key: format!("{}|{:?}|{}", v.path.display(), v.mtime, text.len()), path: v.path.clone(), text, lang, saved: v.source.clone(), mtime: v.mtime })
    }

    /// The file showing as it reads or as it is written, whichever it is
    /// not now: ⇧⌘V (`ToggleRaw`), wherever the keyboard is. False when
    /// no file that shows both ways is showing.
    pub(crate) fn toggle_raw(&mut self, cx: &mut Context<Self>) -> bool {
        let two = self.showing() && self.view.as_ref().is_some_and(shows_two_ways);
        if two {
            self.set_raw(!self.raw, cx);
        }
        two
    }

    /// Markdown as it reads, or as it is written.
    pub(crate) fn set_raw(&mut self, raw: bool, cx: &mut Context<Self>) {
        if self.raw != raw {
            self.turn_begin(cx);
            if self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Grid(_))) {
                self.grid_turn(raw, cx);
            }
            // As it reads, with changes not saved in its editor: it reads
            // as the editor has it, not as the disk does.
            if !raw {
                let edited = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| (ed.path.clone(), ed.state.read(cx).value().to_string()));
                if let (Some((path, text)), Some(v)) = (edited, self.view.as_mut()) {
                    if v.path == path && !matches!(v.body, FileBody::Grid(_)) {
                        v.body = edited_body(&path, &text);
                    }
                }
            }
            self.raw = raw;
            // The keyboard to the view turned to.
            self.focus_due = true;
            self.mode_serial += 1;
            self.serial += 1;
            cx.notify();
        }
    }

    /// What scrolls in the file's pane: a Word document's pages while one
    /// shows, which are drawn by a view of their own, else the pane's own
    /// scroller. Read from the pane's alone, the router took a Word
    /// document for whatever its stale bounds had been.
    pub(crate) fn scroller(&self) -> ScrollHandle {
        match (&self.word_scroll, &self.view) {
            (Some(pages), Some(v)) if matches!(v.body, FileBody::Word) => pages.clone(),
            _ => self.scroll.clone(),
        }
    }

    /// A picture the pane shows, read through its pictures
    /// (`file_pictures`), which go when another file is shown.
    pub(crate) fn pane_picture(&self, source: ImageSource) -> ImageSource {
        crate::pictures::through(&self.pictures, source, 0)
    }

    /// The file of the tab showing looked at: as it comes to be shown, as
    /// the system says it changed (`Shell::look`) and as the window comes to
    /// the front. It is read again when it has changed on the disk, and followed
    /// where another program moved it. Gone, its words stay, and it is read
    /// again once it is back.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if self.untitled.is_some() || self.reading {
            return;
        }
        self.look_due = true;
        self.look_for_names(cx);
        let Some(v) = self.view.as_ref() else { return };
        // What is looked at may be shown by another file, made of it.
        let path = if self.looked { self.path.clone() } else { v.path.clone() };
        match std::fs::metadata(&path) {
            Ok(meta) => {
                if file_core::follow::CAN_FOLLOW && self.held.as_ref().is_none_or(|(held, f)| *held != path || !file_core::follow::is_same(f, &meta)) {
                    self.held = std::fs::File::open(&path).ok().map(|f| (path.clone(), f));
                }
                let now = meta.modified().ok();
                // Its changes taken back since, what the disk had meanwhile is
                // still to be read.
                let left = self.newer && !self.dirty(cx);
                if now.is_some() && (now != v.mtime || left) {
                    self.read(&path, cx);
                    cx.notify();
                }
                self.look_at_disk(cx);
            }
            Err(_) => self.went(path, cx),
        }
        self.read_base(self.path.clone(), cx);
    }

    /// The file is not where it was. It is looked at again a moment later,
    /// since a program may write a file by deleting it, or by moving it aside
    /// as a backup, and making it anew: followed at once, the tab went with the
    /// backup, and what was typed was saved into that. Still gone, the tab
    /// follows it where its own handle says it went; with nowhere to follow it
    /// to, it is gone, and what was in it stays.
    fn went(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let _ = this.update(cx, |this, cx| {
                if this.path != path {
                } else if path.exists() {
                    this.tick(cx);
                } else if let Some(to) = this.where_it_went(&path) {
                    this.moved(to, cx);
                } else {
                    this.is_gone(cx);
                }
            });
        })
        .detach();
    }

    /// Where the file held open from `path` is now, if it is anywhere else and
    /// not thrown away.
    pub(crate) fn where_it_went(&self, path: &Path) -> Option<PathBuf> {
        self.held.as_ref().filter(|(held, _)| held == path).and_then(|(_, f)| file_core::follow::where_now(f)).filter(|p| p != path && p.is_file() && !in_trash(p))
    }

    /// Where the file it had at `from` is now, where another program moved it.
    /// It may have followed it already, to write it.
    pub fn went_to(&self, from: &Path) -> Option<PathBuf> {
        if self.path != from { Some(self.path.clone()) } else { self.where_it_went(from) }
    }

    /// The file this tab shows is at `to` now, what was typed in it with it.
    pub fn moved(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        self.path = to.clone();
        if self.looked {
            // Read again from there: what shows it may be made of its name.
            self.held = None;
            self.read(&to, cx);
            cx.emit(PaneEvent::Moved { to });
            return cx.notify();
        }
        if let Some(v) = self.view.as_mut() {
            v.path = to.clone();
        }
        // Each kind's own pane saves to where the file is now.
        if let Some(d) = &self.deck.pane {
            d.update(cx, |d, _| d.path = to.clone());
        }
        if let Some(w) = &self.word {
            w.update(cx, |w, _| w.moved(&to));
        }
        if let Some(s) = &self.sheet {
            s.update(cx, |s, _| s.path = to.clone());
        }
        if let Some(ed) = self.editor.as_mut() {
            ed.path = to.clone();
        }
        if let Some(c) = self.doc_canvas.as_mut() {
            c.path = to.clone();
        }
        self.held = None;
        self.gone = false;
        if let Some(want) = self.editor_want() {
            if let Some(ed) = self.editor.as_mut() {
                ed.key = want.key;
            }
        }
        cx.emit(PaneEvent::Moved { to });
        cx.notify();
    }

}

/// The toolkit's name for a language, or plain text where it has no
/// grammar for it.
pub(crate) fn editor_language(lang: &str) -> &'static str {
    match lang {
        "jsx" => "javascript",
        "scss" => "css",
        "python" => "python",
        "r" => "r",
        "javascript" => "javascript",
        "typescript" => "typescript",
        "tsx" => "tsx",
        "json" => "json",
        "bash" => "bash",
        "yaml" => "yaml",
        "toml" => "toml",
        "markdown" => "markdown",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "go" => "go",
        "rust" => "rust",
        "c" => "c",
        "cpp" => "cpp",
        "java" => "java",
        "ruby" => "ruby",
        "swift" => "swift",
        "lua" => "lua",
        "csv" => "csv",
        "tsv" => "tsv",
        "csharp" => "csharp",
        "kotlin" => "kotlin",
        "php" => "php",
        "zig" => "zig",
        "scala" => "scala",
        "elixir" => "elixir",
        "proto" => "proto",
        "graphql" => "graphql",
        "cmake" => "cmake",
        "make" => "make",
        "diff" => "diff",
        "svelte" => "svelte",
        "astro" => "astro",
        "julia" => "julia",
        "haskell" => "haskell",
        "dart" => "dart",
        "nix" => "nix",
        "dockerfile" => "dockerfile",
        "ocaml" => "ocaml",
        "powershell" => "powershell",
        "objc" => "objc",
        "xml" => "xml",
        "ini" => "ini",
        "hcl" => "hcl",
        "matlab" => "matlab",
        "fortran" => "fortran",
        // A language whose grammar is fetched goes by its key, colored
        // once its grammar is here (`grammars.rs`).
        other => file_core::grammars::GRAMMARS.iter().find(|g| g.key == other).map_or("text", |g| g.key),
    }
}

/// The stretch two texts differ by: the bytes of `old` that go and what
/// comes in their place, on characters' starts. None where they are one.
pub(crate) fn difference(old: &str, now: &str) -> Option<(std::ops::Range<usize>, String)> {
    if old == now {
        return None;
    }
    let head = file_core::doc_edit::alike(old.as_bytes(), now.as_bytes());
    let head = (0..=head).rev().find(|n| old.is_char_boundary(*n) && now.is_char_boundary(*n)).unwrap_or(0);
    let most = old.len().min(now.len()) - head;
    let tail = file_core::doc_edit::alike_back(old.as_bytes(), now.as_bytes()).min(most);
    let tail = (0..=tail).rev().find(|n| old.is_char_boundary(old.len() - n) && now.is_char_boundary(now.len() - n)).unwrap_or(0);
    Some((head..old.len() - tail, now[head..now.len() - tail].to_string()))
}

/// Whether a path is in a trash: a file put there is gone, not moved.
fn in_trash(path: &Path) -> bool {
    path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".Trash" | ".Trashes" | "Trash")))
}

impl Pane {
    /// How wide a text's column stands in this much room: made larger, the page
    /// grows with its words, and they break where they did.
    fn column(&self, room: f32) -> f32 {
        let page = crate::page();
        (room - 2. * page.sides).max(80.).min(page.words * self.larger)
    }

    /// How far the middle of the page is from the window's, in a window `w`
    /// wide with `beside` of it taken by the headings: what stands beside a
    /// page is brought to where it is in this frame first. The tools stand
    /// over the page (`size.rs`).
    pub(crate) fn aside(&mut self, w: f32, beside: f32, cx: &mut Context<Self>) -> f32 {
        if let Some(word) = self.word_here() {
            return word.update(cx, |d, _| d.aside_in(w));
        }
        if let Some(deck) = self.deck().cloned() {
            return deck.update(cx, |d, _| d.aside_in(w));
        }
        if let Some(reader) = &self.reader {
            return reader.update(cx, |r, cx| r.aside_in(w, cx));
        }
        match self.view.as_ref().map(|v| &v.body) {
            // As it is written too: turned over, its tools stay.
            Some(_) if self.plain_page() => crate::size::aside(w - beside, beside, self.column(w - beside)),
            Some(FileBody::Markdown(_)) => crate::size::aside(w - beside, beside, self.column(w - beside)),
            _ => 0.,
        }
    }

    /// What the file stands on: the sheet, or for a text of words what the
    /// product says of each of its sides.
    pub(crate) fn stands_on(&self, cx: &App) -> Hsla {
        let words = self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_))) || self.plain_page();
        let page = crate::page();
        let own = if self.raw && !self.plain_page() { page.written } else { page.ground };
        own.filter(|_| words).unwrap_or_else(|| crate::look::sheet_ground(cx.theme()))
    }

    /// The desk, for a file whose page does not fill the sheet: pages, a slide,
    /// a picture, and a text's column where there is room beside it. A product
    /// that has a sheet of its own for its words keeps it.
    pub(crate) fn desk(&self, w: f32, cx: &App) -> Option<Hsla> {
        let there = match self.view.as_ref().map(|v| &v.body)? {
            FileBody::Word | FileBody::Deck | FileBody::Pdf | FileBody::Picture(..) => true,
            FileBody::Markdown(_) | FileBody::Notebook(_) | FileBody::Code(..) => self.page_sides(w).is_some(),
            _ => false,
        };
        there.then(|| crate::look::layers(cx.theme()).desk)
    }

    /// Where a text's page begins and ends across the sheet, where that is not
    /// all of it.
    fn page_sides(&self, w: f32) -> Option<(f32, f32)> {
        let page = crate::page();
        let words = !self.looked && (self.plain_page() || !self.raw && matches!(self.view.as_ref()?.body, FileBody::Markdown(_) | FileBody::Notebook(_)));
        if !words || page.ground.is_some() {
            return None;
        }
        let column = self.column(w);
        let left = crate::size::left(w, self.beside, column).max(page.sides).round();
        let (from, to) = (left - crate::size::GUTTER, left + column + crate::size::GUTTER);
        (from >= crate::size::SIDE && to <= w - crate::size::SIDE).then_some((from, to))
    }

    /// The code editor of the file's text, with its menu and its keys.
    fn written_editor(&self, sides: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        self.editor.as_ref().map(|ed| {
            let (state, readonly) = (&ed.state, ed.saved.is_none() || self.reading_only);
            let menu = {
                let (this, state) = (cx.entity().downgrade(), state.clone());
                move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                    let (this, state) = (this.clone(), state.clone());
                    // Asked from inside the editor's own update.
                    window.defer(cx, move |_, cx| {
                        // The press has selected the word under it, as in
                        // every field (`select_for_menu`, `UPSTREAM.md`).
                        let selection = !state.read(cx).selected_range().is_empty();
                        let focus = gpui::Focusable::focus_handle(state.read(cx), cx);
                        let _ = this.update(cx, |this, cx| {
                            // A marked word's corrections and nothing
                            // else, as in the composer.
                            let mut items: Vec<(&'static str, MenuDo)> = this.corrections(at, cx);
                            if items.is_empty() {
                                use crate::menu::EditDo;
                                if selection {
                                    items.push((t("Cut"), MenuDo::Edit(EditDo::Cut, focus.clone())));
                                    items.push((t("Copy"), MenuDo::Edit(EditDo::Copy, focus.clone())));
                                }
                                if cx.read_from_clipboard().is_some() {
                                    items.push((t("Paste"), MenuDo::Edit(EditDo::Paste, focus.clone())));
                                }
                                if !items.is_empty() {
                                    items.push(("", MenuDo::Rule));
                                }
                                items.push((t("Select All"), MenuDo::Edit(EditDo::SelectAll, focus)));
                                items.extend(this.choices_here());
                            }
                            // The text's own, as the composer's are, and no
                            // more: what is asked of the file is on its
                            // row's menu.
                            this.open_menu(at, items, cx);
                        });
                    });
                }
            };
            let editor = gpui_component::input::Editor::new(state).readonly(readonly).appearance(false).bordered(false).h_full().font_family(theme.mono_font_family.clone()).text_size(px(self.cfg.editor)).line_height(px((self.cfg.editor * CODE_LINE).round())).on_secondary_click(menu);
            let editor = if self.plain_page() { self.plain_set(editor, ed.lined_up, sides, cx) } else { editor };
            self.sublime_wrap(editor.into_any_element(), cx)
        })
    }

    /// The code editor's own fades: it keeps its offset itself, and its right
    /// edge is the strip its scrollbar and marks stand in.
    fn written_fades(&self, ground: Hsla, page: Option<(f32, f32)>, w: f32) -> Vec<Div> {
        let Some(ed) = self.editor.as_ref() else { return Vec::new() };
        [true, false]
            .map(|top| {
                let state = ed.state.downgrade();
                let fade = crate::look::edge_fade_by(move |cx| state.upgrade().map_or((px(0.), px(0.)), |s| s.read(cx).scroll_room()), ground, top, px(0.));
                // Of a page it is the page that fades, and not the desk beside it.
                match page {
                    Some((from, to)) => fade.left(px(from + 1.)).right(px(w - to + 1.)),
                    None => fade.right(px(EDITOR_RULER)),
                }
            })
            .into()
    }

    /// The file as its kind is shown, filling the sheet it stands on: its
    /// find over it where one is open, a workbook's sheets by name, what
    /// stands beside a PDF's pages, and the page. `w` is the sheet's width.
    pub(crate) fn draw(&self, w: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Some(v) = self.view.as_ref() else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let open_too = v.path.clone();
        // A table's grid runs to the pane's edges.
        let sheet = self.grid().cloned();
        let grid = sheet.is_some();
        // Words stand in one column, as wide as a line reads well, in the
        // middle of the sheet; pages and pictures have the sheet.
        let prose = self.plain_page() || !self.raw && matches!(v.body, FileBody::Markdown(_) | FileBody::Notebook(_));
        let page = crate::page();
        let pad_y = if grid { 0. } else if prose { page.top } else { FILE_PAD.1 };
        let pad_x = if grid || prose { 0. } else { FILE_PAD.0.min(f32::from(w) * 0.04) };
        // Under the tools, clear of the panel beside it (`size.rs`).
        let column = self.column(f32::from(w));
        let left = crate::size::left(f32::from(w), self.beside, column).max(page.sides).round();
        let (pad_l, pad_r) = if prose { (left, (f32::from(w) - left - column).max(0.)) } else { (pad_x, pad_x) };
        let room = (f32::from(w) - pad_l - pad_r - 1.).max(120.).round();
        let sides = self.page_sides(f32::from(w));
        let under = sides.map(|(from, to)| div().absolute().top_0().bottom_0().left(px(from)).w(px(to - from)).bg(self.stands_on(cx)).border_x_1().border_color(theme.border));
        let quiet = |words: String| div().text_size(px(12.)).text_color(theme.muted_foreground).child(words);
        let wide = false;
        let markdown = matches!(v.body, FileBody::Markdown(_));
        let body: AnyElement = match &v.body {
            // Code, and markdown as it is written, are the editor's.
            FileBody::Markdown(_) if self.raw => div().into_any_element(),
            // Written in as it reads: the whole file one editor
            // (`pane/doc.rs`).
            FileBody::Markdown(_) | FileBody::Notebook(_) if self.doc_editable() => match self.doc_canvas.as_ref().filter(|c| c.path == v.path) {
                // A film or a sound that is only looked at stands in the middle of
                // the page, as a picture does.
                Some(c) => {
                    let alone = self.looked && file_core::kinds::is_media(&self.path);
                    let tall = (self.room.1 - page.top - page.foot).max(0.);
                    v_flex().w_full().when(alone, |d| d.min_h(px(tall)).justify_center()).children(self.over_now.borrow_mut().take()).child(div().w_full().child(c.editor.clone())).into_any_element()
                }
                None => div().into_any_element(),
            },
            FileBody::Code(..) => div().into_any_element(),
            FileBody::Markdown(text) => {
                let shown = DocShown {
                    quarto: reads_as_quarto(&v.path),
                    find: self.read_finds().then(|| (self.text_find.query(), self.text_find.case_sensitive(), self.text_find.current())),
                    size: self.cfg.preview,
                    face: Some(crate::fonts::words_family(cx)),
                    pad: (FILE_PAD.0, pad_y),
                    look: (theme.mode.is_dark(), theme.primary, theme.background, theme.foreground),
                };
                let kept = self.reading_view.borrow().clone().filter(|d| d.read(cx).path == v.path);
                let doc = kept.unwrap_or_else(|| {
                    let doc = cx.new(|_| FileDoc { path: v.path.clone(), text: "".into(), shown: None, find: self.text_find.clone(), spots: self.heads_spots.clone(), kept: Default::default(), states: [None, None], height: Rc::new(std::cell::Cell::new(px(0.))), fade: (u64::MAX, std::time::Instant::now()) });
                    *self.reading_view.borrow_mut() = Some(doc.clone());
                    doc
                });
                let serial = self.serial;
                let (changed, height, fading) = doc.update(cx, |d, _| {
                    let mut changed = d.shown.as_ref() != Some(&shown);
                    if changed {
                        d.shown = Some(shown);
                    }
                    if !Arc::ptr_eq(&d.text, text) && d.text != *text {
                        d.text = text.clone();
                        changed = true;
                    }
                    if d.fade.0 != serial {
                        d.fade = (serial, std::time::Instant::now());
                    }
                    (changed, d.height.get(), d.fading())
                });
                if !changed && !fading {
                    // Nothing in a view drawn from the cache paints, so
                    // its text is kept in the window's selection here.
                    let kept = doc.read(cx).kept.clone();
                    div().w_full().relative().child(AnyView::from(doc).cached(StyleRefinement::default().w_full().h(height))).child(canvas(move |_, window, cx| kept.keep(window, cx), |_, _, _, _| {}).absolute().size_0()).into_any_element()
                } else {
                    doc.into_any_element()
                }
            }
            FileBody::Notebook(text) => div().text_size(px(self.cfg.preview)).line_height(relative(1.6)).child(crate::prose::md_view_find(format!("file-{}", v.path.display()), text.to_string(), self.read_finds().then(|| self.text_find.clone()), None, self.read_views.clone(), crate::fonts::code_px(self.cfg.preview), cx)).into_any_element(),
            // The web view stands over the pane's room; nothing of the
            // page is drawn under it.
            FileBody::Html(_) if self.html_web.is_some() => div().into_any_element(),
            FileBody::Html(text) => {
                self.html_want.set(room);
                match self.html_shot.as_ref().filter(|(key, _)| key.0 == v.path) {
                    // The page as drawn: its strips one under another
                    // with nothing between, and over them a place a
                    // link, which goes where a link out of the app goes.
                    Some((_, shot)) => {
                        let by = room / shot.css_w.max(1.);
                        let strips = shot.strips.iter().map(|(image, rows)| img(self.pane_picture(ImageSource::Image(image.clone()))).w(px(room)).h(px(room * *rows as f32 / shot.px_w.max(1) as f32)).flex_shrink_0());
                        let links = shot.links.iter().enumerate().filter(|(_, (href, _))| ["http://", "https://", "mailto:"].iter().any(|s| href.starts_with(s))).map(|(ix, (href, at))| {
                            let href = href.clone();
                            div().id(("html-link", ix)).absolute().left(px(at[0] * by)).top(px(at[1] * by)).w(px(at[2] * by)).h(px(at[3] * by)).cursor_pointer().on_click(move |_, window, cx| {
                                swallow_click(window, cx);
                                cx.open_url(&href)
                            })
                        });
                        v_flex()
                            .gap(px(10.))
                            .child(v_flex().relative().w(px(room)).bg(gpui::white()).border_1().border_color(theme.border).overflow_hidden().children(strips).children(links))
                            .when(shot.more, |d| d.child(quiet(t("The page goes on past here.").into())))
                            .into_any_element()
                    }
                    // Until it is drawn, its words as the toolkit reads
                    // them.
                    None => div().text_size(px(self.cfg.preview)).line_height(relative(1.6)).child(gpui_component::text::TextView::html(SharedString::from(format!("file-html-{}-{}", v.path.display(), self.serial)), text.clone()).selectable(true)).into_any_element(),
                }
            }
            // A PDF's reader has the sheet whole and scrolls itself.
            FileBody::Pdf => {
                if let Some(reader) = &self.reader {
                    crate::reader::Reader::name(reader, &self.scrollers, cx);
                }
                return div().size_full().children(self.reader.clone()).into_any_element();
            }
            // The document's own pane stands in the body's place.
            FileBody::Word if self.word.is_some() => div().into_any_element(),
            FileBody::Deck if self.deck().is_some() => div().into_any_element(),
            FileBody::Word | FileBody::Deck => v_flex().py(px(60.)).items_center().child(quiet(t("Opening the document…").into())).into_any_element(),
            FileBody::Reading => div().into_any_element(),
            FileBody::Picture(own, from) => return self.draw_picture(*own, from, f32::from(w), cx),
            FileBody::Grid(_) => div().into_any_element(),
            FileBody::Locked(wrong) => self.draw_locked(*wrong, &theme),
            FileBody::None(why) => v_flex()
                .py(px(60.))
                .gap(px(12.))
                .items_center()
                .text_color(theme.muted_foreground)
                .child(icons::icon("scenes/unopened.svg", px(72.)))
                .child(div().text_size(px(13.)).text_center().child(why.clone()))
                .child(choice_pill("file-open-default", "icons/external-link.svg", t("Open with default app"), Press::Quiet, false, &theme).on_click(move |_, _, _| {
                    if let Some(host) = crate::host() {
                        host.open_elsewhere(&open_too);
                    }
                }))
                .into_any_element(),
        };
        // Code, and markdown or a table as it is written: the toolkit's
        // editor, with line numbers and the language's colors. It
        // finds (⌘F), selects and copies by itself, and a file the pane
        // holds whole can be changed in it and saved (⌘S, `save_file`).
        // What shows two ways, as it reads and as it is written: markdown
        // and HTML, and a table or an SVG the pane holds whole.
        let two_ways = shows_two_ways(v);
        let code = matches!(v.body, FileBody::Code(..)) || (two_ways && self.raw);
        let editor = if code { self.written_editor((pad_l, pad_r), cx) } else { None };
        let editor_fades = editor.is_some().then(|| self.written_fades(self.stands_on(cx), sides, f32::from(w)));
        let editor_fades = editor_fades.into_iter().flatten();
        let word = self.word.as_ref().filter(|w| matches!(v.body, FileBody::Word) && w.read(cx).path == v.path).map(|w| {
            w.clone().into_any_element()
        });
        let word = word.or_else(|| {
            self.deck().map(|d| {
                d.read(cx).name_scrollers(&self.scrollers);
                d.clone().into_any_element()
            })
        });
        let cut = match &v.body {
            FileBody::Code(_, _, dropped) if *dropped > 0 => Some(div().flex_shrink_0().px(px(pad_x)).py(px(8.)).border_t_1().border_color(theme.border).child(quiet(tf("Only the first {n} lines are shown. Open the file for the rest.", &[("n", &PREVIEW_LINES)])))),
            // Read only, and why: written back, those bytes would be lost.
            FileBody::Code(..) | FileBody::Markdown(_) | FileBody::Html(_) if v.source.is_none() => Some(div().flex_shrink_0().px(px(FILE_PAD.0)).py(px(8.)).border_t_1().border_color(theme.border).child(quiet(t("Some of this file is not text, so it is read only: saved, that part would be lost.").into()))),
            _ => None,
        };
        // Markdown as it reads fades by itself (`FileDoc`).
        let body = if markdown && !self.raw { div().child(body) } else { self.came_in(div().child(body)) }.into_any_element();
        // Its find, over the page (`pane/find.rs`), and the line gone to.
        let cards = [self.draw_find(f32::from(w), cx), self.line_card(cx)];
        let hangs = self.find_hangs();
        let [find, line] = cards;
        let (above, over) = if hangs { (None, find) } else { (find, None) };
        let scroller = v_flex().id("file-body").flex_1().min_h_0().pl(px(pad_l)).pr(px(pad_r)).pt(px(pad_y)).pb(px(if prose { page.foot } else { pad_y })).track_scroll(&self.scroll)
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.body_menu(e.position, window, cx)))
            // A press under the file's last line puts the caret at its end
            // (`pane/doc.rs`).
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.doc_pane_pressed(e.position, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                let under = this.doc_under(e.position, cx).is_some();
                if std::mem::replace(&mut this.under_words, under) != under {
                    cx.notify();
                }
            }))
            .when(self.under_words, |d| cursors::Pointer::pointer(d, cursors::Cursor::Text));
        if let Some(sheet) = &sheet {
            let (at, wheel) = sheet.update(cx, |s, cx| s.scroller(cx));
            self.scrollers.name_own_zoom(at, wheel);
            if let Some(list) = sheet.read(cx).side_scroll() {
                self.scrollers.name(&list);
            }
        } else if matches!(v.body, FileBody::Word) || editor.is_none() {
            self.name_scrollers(cx);
        } else if let Some(ed) = &self.editor {
            // The code editor scrolls by its own count: the router is told
            // where it is and what moves it.
            let state = ed.state.downgrade();
            let zoom = self.words_wheel(cx);
            let wheel = move |e: &ScrollEvent, window: &mut Window, cx: &mut App| {
                if crate::scroll::command(&e.modifiers) {
                    return zoom(e, window, cx);
                }
                let _ = state.update(cx, |s, cx| s.scroll_wheel(e, window, cx));
            };
            let at = self.editor_at.clone();
            self.scrollers.name_own_zoom(at, Rc::new(wheel));
        }
        let context = if self.runs_cells() { format!("{PANE_CONTEXT} {}", running::CONTEXT) } else { PANE_CONTEXT.to_string() };
        self.offers_keys(v_flex().key_context(context.as_str()).size_full(), cx)
            .id("file-pane")
            // In words these keys are the editor's own.
            .on_action(cx.listener(|this, _: &running::RunCell, window, cx| if !this.run_here(false, window, cx) { cx.propagate() }))
            .on_action(cx.listener(|this, _: &running::RunCellOn, window, cx| if !this.run_here(true, window, cx) { cx.propagate() }))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                // ⌘A with the keyboard in the pane: the whole file as it
                // reads, selected to write over (`pane/doc.rs`).
                if e.keystroke.key == "a" && e.keystroke.modifiers.secondary(cx) && !e.keystroke.modifiers.shift && this.focus.is_focused(window) && (this.doc_select_all(window, cx) || this.read_select_all(cx)) {
                    cx.stop_propagation();
                }
                if this.read_key(&e.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.words_pinched(e, cx)))
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| crate::ask_host(crate::Asked::Pressed { file: this.path.clone() }, cx)))
            // What is only read, whole: from ⌘A with no press in it first,
            // and from its menu.
            .on_action(cx.listener(|this, _: &gpui_component::input::SelectAll, _, cx| {
                if !this.read_select_all(cx) {
                    cx.propagate();
                }
            }))
            // A picture or files on the clipboard, in a text of words.
            .capture_action(cx.listener(|this, _: &gpui_component::input::Paste, window, cx| {
                if this.paste_files(window, cx) {
                    cx.stop_propagation();
                }
            }))
            // ⌥⌘F in a file written in as it reads: its find with the
            // replace row, as in the raw editor (`pane/doc.rs`).
            .on_action(cx.listener(|this, _: &gpui_component::input::Replace, window, cx| {
                if !this.find_here() {
                    cx.propagate();
                } else {
                    this.find_key(true, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FindClose, window, cx| {
                if this.line_out() {
                    this.line_shut(false, window, cx);
                } else if this.text_card_out() {
                    this.text_find_close(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &FindNextHere, _, cx| this.find_step(true, cx)))
            .on_action(cx.listener(|this, _: &FindPreviousHere, _, cx| this.find_step(false, cx)))
            .on_action(cx.listener(|this, _: &CheckSpelling, window, cx| this.check_spelling(window, cx)))
            .children(above)
            .child(self.spell.card.clone())
            .on_action(cx.listener(|this, _: &crate::sublime::GoToLine, window, cx| this.line_turn(window, cx)))
            .child(
                h_flex().flex_1().min_h_0().items_stretch().child(
                    v_flex()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .children(under)
                        // The web view is put over this room as the room
                        // is laid out, so it moves in the frame the pane
                        // does.
                        .when_some(self.html_web.as_ref().filter(|_| matches!(v.body, FileBody::Html(_)) && !self.raw).map(|web| (web.placer(), web.still(), web.under())), |d, (place, still, page)| {
                            d.child(canvas(move |bounds, _, _| place(bounds), |_, _, _, _| {}).absolute().inset_0())
                                // With something of the window's over it the page hears no pointer.
                                .children(page.map(|page| div().absolute().inset_0().child(page).when(self.covered, |d| d.child(div().absolute().inset_0().occlude()))))
                                // The page's picture, under it until it goes.
                                .when_some(still, |d, (still, at)| d.child(img(still).absolute().left(at.origin.x).top(at.origin.y).w(at.size.width).h(at.size.height).object_fit(gpui::ObjectFit::Fill)))
                        })
                        .map(|d| match (word.or(sheet.map(|s| s.into_any_element())), editor) {
                            // The document's pane scrolls itself too.
                            (Some(word), _) => d.child(div().flex_1().min_h_0().child(word)),
                            // The editor scrolls itself; the wrapper only
                            // says where the pane's body is.
                            // Its lines fade at an edge with more past
                            // it, by its own offset, up to the strip its
                            // scrollbar and marks stand in.
                            (None, Some(editor)) => d.child(div().id("file-body").relative().flex_1().min_h_0().track_scroll(&self.scroll).when(!prose, |d| d.pt(px(8.))).child({ let at = self.editor_at.clone(); canvas(move |b, _, _| at.set(b), |_, _, _, _| ()).absolute().inset_0() }).font_family(theme.mono_font_family.clone()).text_size(px(12.5)).child(div().relative().size_full().child(editor).children(editor_fades).children(self.grammar_pill(cx)))).children(cut),
                            // What is wider than the pane keeps its own
                            // width: stretched across the scroller, as a
                            // column's child is, it was as wide as the
                            // pane to the scroller and never scrolled
                            // sideways.
                            // What is cut says so: the file fades into the pane at
                            // an edge with more past it.
                            (None, None) => d
                                    .child(if wide { scroller.items_start().overflow_scroll().child(body) } else { scroller.relative().top(self.scrollers.stretches.of(&self.scroll)).overflow_y_scroll().child(body) })
                                    .when(self.scrollers.stretches.moving(), |d| d.child(crate::widgets::next_frame()))
                                    .children([true, false].map(|top| {
                                        let fade = crate::look::edge_fade_in(&self.scroll, self.stands_on(cx), top, page.corners);
                                        // It is the page that fades: the desk beside it is as it is.
                                        match sides {
                                            Some((from, to)) => fade.left(px(from + 1.)).right(px(f32::from(w) - to + 1.)),
                                            None => fade,
                                        }
                                    }))
                                    .child(div().absolute().left_0().right_0().top(px(page.bar)).bottom(px(page.bar)).vertical_scrollbar(&self.scroll))
                                    .children(cut),
                        })
                        .children(over)
                        .children(line)
                        .children(self.draw_held(pad_l, column, cx)),
                ),
            )
            .into_any_element()
    }
}
