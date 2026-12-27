//! A PDF in the file's pane, to read: its pages under one another or two by
//! two, sharp at any size, with a strip of what is done to them in the
//! tools' row and a list of pages or headings beside them.
//!
//! The pages are drawn by hayro on threads of their own (`reader/work.rs`),
//! small and whole first and then in sharp squares (`reader/tiles.rs`), and
//! laid out by counting alone (`reader/layout.rs`), so a book of thousands
//! opens as a letter does. `docs/pdf.md` has the rules and the traps.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use cursors::{Cursor, Pointer as _};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::ActiveTheme as _;

use crate::i18n::t;
use crate::menu::MenuDo;
use crate::widgets::Motion;

pub(crate) use layout::step as size_step;

mod area;
mod contact;
pub(crate) mod drops;
mod faces;
mod file;
mod find;
pub(crate) mod glass;
mod hand;
mod layout;
mod leaves;
mod list;
mod marks;
mod over;
pub(crate) mod owner;
mod picked;
pub(crate) mod places;
pub(crate) mod search;
mod side;
mod sign;
mod strip;
pub(crate) use strip::count_words;
mod tiles;
pub(crate) mod tools;
mod view;
mod words;
mod work;

pub(crate) use faces::settings;
pub(crate) use file::Doc;
use file::{Dest, Goes, Link, Shut};
use crate::magnet::Magnet;
use crate::size::{self, Fit};
use layout::Layout;
use places::{Beside, Place};
use tiles::{Look, Made, Part, Shelf, Task};
use words::Words;
use work::{Done, Tell};

actions!(reader, [NextPage, PreviousPage, GoToPage, GoBack, GoForward, FitPage, TurnLeft, TurnRight, TwoPages, DarkPages, MarkUp, HighlightWords, UnderlineWords, StrikeWords, NextField, PreviousField, MarkPage, ContactSheet]);

/// The key context of a PDF's pages, where the keys of its own are heard.
pub(crate) const READER_CONTEXT: &str = "Reader";

/// A size on its way to another stands still this long before the pages are
/// drawn sharp at it.
const STILL: Duration = Duration::from_millis(140);
/// A short way down the pages is gone over this long.
const GLIDE: Duration = Duration::from_millis(180);
/// A place is written down this long after the pages came to rest.
const REST: Duration = Duration::from_millis(900);
/// How many places Back has.
const TRAIL: usize = 100;
/// How tall a place a link leads to is taken to be, in the page's units: a
/// heading and the line under it.
const PLACE: f32 = 40.;
/// A page that takes longer than this to draw is drawn in larger blocks:
/// what takes the time is reading it, or a picture of a page decoded whole,
/// and each drawing does that again.
const SLOW: Duration = Duration::from_millis(12);
const VERY_SLOW: Duration = Duration::from_millis(40);

/// Said to the pane.
pub(crate) enum ReaderEvent {
    /// It did not open: why.
    Shut(String),
    Menu(Point<Pixels>, Vec<(&'static str, MenuDo)>),
    /// Something of it changed, or was saved.
    Changed,
    /// Something could not be done: why.
    Bad(String),
    /// The draft it was opened from could not be read: the file is, in its place.
    Lost(PathBuf),
}

/// What the reader's menus do.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadDo {
    Copy,
    SelectAll,
    Two,
    Turn,
    Night,
    /// The words chosen, marked so.
    Mark(file_core::pdf_marks::Kind),
    /// The highlight chosen in another color, by its key.
    Color(String),
    /// A shape taken in the hand.
    Take(hand::Hand),
    Note,
    Write,
    Delete,
    CopyMark,
    CutMark,
    /// The mark on the clipboard put at a point of the window.
    Paste(i32, i32),
    /// One of a form's list: the page's leaf, the field, the choice and what is shown of it.
    Pick(u32, usize, String, String),
    /// A page by its leaf: turned by quarters, taken out, a bare one or another file's after it.
    PageTurn(u32, u8),
    PageGone(u32),
    PageBlank(u32),
    PageFile(u32),
    /// A file of its own made of it.
    PageOut(u32),
    /// All of its paper again, where it was cropped.
    PageWhole(u32),
    PageCut(u32),
    PageCopy(u32),
    /// The pages on the clipboard after it.
    PagePaste(u32),
    PagePrint(u32),
    /// How the magnifier is.
    Lens(glass::Lens),
    /// How a text box's lines stand: 0 left, 1 in the middle, 2 right.
    Align(u8),
    /// The words chosen read aloud, or none any more.
    Speak(bool),
}

/// What a reader's tools are drawn from.
#[derive(Clone, Default)]
pub(crate) struct Now {
    pub(crate) live: bool,
    pub(crate) two: bool,
    pub(crate) night: bool,
    pub(crate) find: bool,
    pub(crate) fit: Fit,
    pub(crate) back: bool,
    pub(crate) forward: bool,
    /// The page read now is one marked to be found again.
    pub(crate) marked: bool,
    pub(crate) about: bool,
    /// The contact sheet is in the pages' place, and the magnifier is out.
    pub(crate) contact: bool,
    pub(crate) glass: bool,
    pub(crate) marks: tools::Marked,
}

/// Where the view is over the pages. The scrollbar moves it too, so it is
/// behind a cell; heights are `f64` (`reader/layout.rs`).
#[derive(Clone, Default)]
pub(crate) struct Roll(Rc<RollAt>);

#[derive(Default)]
struct RollAt {
    at: Cell<(f64, f64)>,
    /// The room over the first page for what hangs over the pages, the find's
    /// card: with it there the view goes that much past their top.
    over: Cell<f64>,
    size: Cell<(f64, f64)>,
    view: Rc<Cell<Bounds<Pixels>>>,
}

impl Roll {
    fn at(&self) -> (f64, f64) {
        self.0.at.get()
    }

    fn most(&self) -> (f64, f64) {
        let (size, view) = (self.0.size.get(), self.0.view.get().size);
        ((size.0 - f32::from(view.width) as f64).max(0.), (size.1 - f32::from(view.height) as f64).max(0.))
    }

    fn set(&self, (x, y): (f64, f64)) {
        let most = self.most();
        self.0.at.set((x.clamp(0., most.0), y.clamp(-self.0.over.get(), most.1)));
    }
}

impl gpui_component::scroll::ScrollbarHandle for Roll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.view.get()
    }
    fn offset(&self) -> Point<Pixels> {
        let (x, y) = self.at();
        point(px(-x as f32), px(-y as f32))
    }
    fn set_offset(&self, to: Point<Pixels>) {
        self.set((-f32::from(to.x) as f64, -f32::from(to.y) as f64));
    }
    fn content_size(&self) -> Size<Pixels> {
        let (w, h) = self.0.size.get();
        size(px(w as f32), px(h as f32))
    }
}

/// A place among the words: a page, and between which two of its letters.
type Spot = (usize, usize);

/// What a drag over the words takes at a time.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Letter,
    Word,
    Line,
}

enum Stage {
    Opening,
    /// It asks for a password; true once a wrong one was given.
    Locked(bool),
    Open(Arc<Doc>),
}

pub(crate) struct Reader {
    /// Its name to the workers.
    id: u64,
    pub(crate) path: PathBuf,
    mtime: Option<std::time::SystemTime>,
    pub(crate) focus: FocusHandle,
    stage: Stage,
    /// Counted on at each opening, so a slow one that comes late is dropped.
    opening: u64,
    password: String,
    password_input: Entity<InputState>,
    owner_input: Entity<InputState>,
    motion: Motion,

    // -- how it is laid out
    /// The pane's room, and the screen's pixels a point.
    room: (f32, f32),
    /// How tall the find's card stands now, over the pages.
    card: f32,
    scale: f32,
    fit: Fit,
    turn: u8,
    two: bool,
    night: bool,
    layout: Layout,
    /// What the layout was made for.
    made_for: Option<(u64, (Fit, f32), u8, bool, (f32, f32), f32, f32)>,
    loose: size::Loose,
    /// The sizes it was made of, held so that no others are taken for them.
    laid: Option<Arc<Vec<(f32, f32)>>>,
    roll: Roll,
    /// Where to stand once the pages are laid out: after opening, or after
    /// the file was written anew.
    due: Option<(usize, f32)>,
    /// A size on its way: when it last changed.
    moving: Option<Instant>,
    glide: Option<(f64, f64, Instant)>,
    back: Vec<(usize, f32)>,
    forward: Vec<(usize, f32)>,

    // -- what is drawn
    shelf: Shelf,
    /// The file as it was opened before, whose pictures stand in until this
    /// one's are drawn.
    before: HashMap<u32, u64>,
    links: HashMap<usize, Rc<Vec<Link>>>,
    took: HashMap<usize, Duration>,
    asked: Vec<Task>,
    tell: Tell,
    timed: u8,

    // -- what is done in it
    sel: Option<(Spot, Spot)>,
    drag: Option<((Spot, Spot), Unit)>,
    /// Where the pointer is in a drag carried past the edge, and when the
    /// pages last went along with it.
    pulled: Option<(Point<Pixels>, Instant)>,
    over_words: bool,
    /// What the pointer looks like over a mark or with a tool in the hand.
    pointer: Option<Cursor>,
    /// ⇧ is down in a drag.
    shift: bool,

    // -- what is done to it
    marking: marks::Marking,
    /// Where the file is read from while that is a draft of it.
    draft_at: Option<PathBuf>,
    /// When the file it is a draft of was written.
    draft_of: Option<std::time::SystemTime>,
    /// The file being opened is a draft, still to be saved.
    restores: bool,
    /// The leaf the view goes to once the pages stand in their new order.
    land: Option<u32>,
    /// The pages chosen among the small ones, and the sheet of all of them.
    picked: picked::Picked,
    contact: contact::Contact,
    magnifying: glass::Magnifying,
    /// The glasses over the pages as they were last put together.
    glass: Vec<glass::Seen>,
    /// The owner's password is asked for.
    asks: Option<owner::Asks>,
    list: list::Listed,
    picker: Entity<crate::office_ui::Picker>,
    signer: Entity<sign::Signer>,
    drops: Entity<drops::Drops>,
    page_words: Entity<TextareaState>,
    field_words: Entity<InputState>,
    card_words: Entity<TextareaState>,
    find: find::Finding,
    find_input: Entity<InputState>,

    // -- beside the pages
    side: crate::panel::Panel,
    /// In a frame in a note, where nothing is marked and no place is kept.
    framed: bool,
    /// Only looked at (`pane/looked.rs`): it takes no marks.
    unmarked: bool,
    /// What a note's find looks for in it (`find_for_note`).
    given: Option<String>,
    magnet: Magnet,
    /// The heading last pressed, and the height the view went to for it: lit
    /// until the view leaves, though it may be too near the end to stand
    /// where the one being read does.
    went: Option<(usize, f64)>,
    /// Whose headings it has: which file, and how many there were by then.
    side_of: Option<(u64, usize)>,
    /// The file's headings have been read, whether it has any.
    side_known: bool,
    /// The place last written down.
    kept: Place,
    keeping: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ReaderEvent> for Reader {}

impl Focusable for Reader {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.stage {
            Stage::Locked(_) => self.password_input.read(cx).focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

pub(crate) fn bind_keys(cx: &mut App) {
    // The keys that may change are `shortcuts::PAGES`; those every reader
    // has are in `Reader::key`.
    cx.bind_keys([KeyBinding::new("escape", crate::office_ui::PutAway, Some(drops::CONTEXT)), KeyBinding::new("escape", crate::pane::FindClose, Some(READER_CONTEXT)), KeyBinding::new("tab", NextField, Some("PdfField > Input")), KeyBinding::new("shift-tab", PreviousField, Some("PdfField > Input")), KeyBinding::new("secondary-g", crate::pane::FindNextHere, Some(READER_CONTEXT)), KeyBinding::new("secondary-shift-g", crate::pane::FindPreviousHere, Some(READER_CONTEXT))]);
}

/// Pictures let go of, once the frame they may still be in is over.
fn drop_images(gone: Vec<Arc<RenderImage>>, cx: &mut App) {
    if !gone.is_empty() {
        cx.defer(move |cx| {
            for image in gone {
                cx.drop_image(image, None);
            }
        });
    }
}

/// The room round a page.
pub(crate) const ROUND_PAGE: f32 = layout::GAP as f32;

impl Reader {
    pub(crate) fn new(path: &Path, draft: Option<(PathBuf, Option<std::time::SystemTime>)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let password_input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t("Password")));
        let owner_input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t("Owner Password")));
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter")));
        let picker = cx.new(|cx| crate::office_ui::Picker::new(window, cx));
        let signer = cx.new(sign::Signer::new);
        let drops = cx.new(drops::Drops::new);
        let page_words = cx.new(|cx| TextareaState::new(window, cx));
        let field_words = cx.new(|cx| InputState::new(window, cx));
        let card_words = cx.new(|cx| TextareaState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(&picker, window, |this, _, e: &crate::office_ui::Picked, _, cx| this.card_chose(e.what, &e.key, cx)),
            cx.observe(&picker, |_, _, cx| cx.notify()),
            cx.subscribe(&signer, |this, _, e: &sign::Signed, cx| this.sign(&e.0, cx)),
            cx.observe(&signer, |_, _, cx| cx.notify()),
            cx.subscribe(&drops, |this, _, e: &drops::Ruled, cx| this.rule(e, cx)),
            cx.observe(&drops, |_, _, cx| cx.notify()),
            cx.subscribe(&page_words, |this, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.words_typed(false, cx);
                }
            }),
            cx.subscribe_in(&field_words, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.words_typed(false, cx),
                InputEvent::PressEnter { .. } => this.put_down(window, cx),
                _ => {}
            }),
            cx.subscribe(&card_words, |this, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    this.words_typed(true, cx);
                }
            }),
            cx.subscribe_in(&find_input, window, |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => this.find_typed(cx),
                InputEvent::PressEnter { shift, .. } => this.find_step(!*shift, cx),
                _ => {}
            }),
            cx.subscribe_in(&password_input, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.unlock(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&owner_input, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.owners_word(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe(&filter_input, |_, _, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            }),
        ];
        let (tell, mut told) = futures::channel::mpsc::unbounded::<Done>();
        cx.spawn(async move |this, cx| {
            while let Some(first) = told.next().await {
                // What came together is put up together.
                let mut all = vec![first];
                while let Ok(more) = told.try_recv() {
                    all.push(more);
                }
                if this.update(cx, |this, cx| this.told(all, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.on_release(|this: &mut Self, cx| {
            this.keep_place(cx);
            crate::sys::speak("");
            work::forget(this.id);
            if let Some((_, base)) = &this.marking.base {
                picked::closed(base, cx);
            }
            drop_images(this.shelf.keep(|_| false).into_iter().chain(this.glass.drain(..).filter_map(|g| g.image)).collect(), cx);
        })
        .detach();
        let mut me = Reader {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            path: path.to_path_buf(),
            mtime: None,
            focus: cx.focus_handle(),
            stage: Stage::Opening,
            opening: 0,
            password: String::new(),
            password_input,
            owner_input,
            motion: Motion::default(),
            room: (0., 0.),
            card: 0.,
            scale: window.scale_factor(),
            fit: Fit::Page,
            turn: 0,
            two: false,
            night: false,
            layout: Layout::default(),
            made_for: None,
            loose: Default::default(),
            laid: None,
            roll: Roll::default(),
            due: None,
            moving: None,
            glide: None,
            back: Vec::new(),
            forward: Vec::new(),
            shelf: Shelf::default(),
            before: HashMap::new(),
            links: HashMap::new(),
            took: HashMap::new(),
            asked: Vec::new(),
            tell,
            timed: 0,
            sel: None,
            drag: None,
            pulled: None,
            over_words: false,
            pointer: None,
            shift: false,
            marking: Default::default(),
            restores: draft.is_some(),
            draft_of: draft.as_ref().and_then(|d| d.1),
            draft_at: draft.map(|d| d.0),
            land: None,
            picked: Default::default(),
            contact: Default::default(),
            magnifying: Default::default(),
            glass: Vec::new(),
            asks: None,
            list: Default::default(),
            picker,
            signer,
            drops,
            page_words,
            field_words,
            card_words,
            find: Default::default(),
            find_input,
            side: crate::panel::Panel::new(Some(filter_input)),
            went: None,
            side_of: None,
            side_known: false,
            framed: false,
            unmarked: false,
            given: None,
            magnet: Magnet::default(),
            kept: Place::default(),
            keeping: false,
            _subs: subs,
        };
        if let Some(place) = places::kept().of(path).cloned() {
            (me.turn, me.two) = (place.turn % 4, place.two);
            me.side.set(place.beside);
            me.due = Some((place.page, place.down));
            me.kept = place;
        }
        me.open(cx);
        me
    }

    /// It stands in a frame in a note from now on: as wide as the frame, read
    /// and not marked.
    pub(crate) fn only_read(&mut self) {
        if !self.framed {
            self.framed = true;
            self.fit = Fit::Width;
            // From the room over its first page.
            (self.turn, self.two, self.due) = (0, false, Some((0, -1.)));
            self.side.set(crate::panel::Beside::None);
        }
    }

    /// Only looked at: it takes no marks, and what lists its pages stands beside
    /// them in every product.
    pub(crate) fn only_looked_at(&mut self) {
        (self.unmarked, self.side.stays) = (true, true);
    }

    /// Whether it has anything left to scroll the way a gesture goes, for the
    /// page its frame is in (`scroll::Inner`).
    pub(crate) fn left_to_go(&self, by: Point<Pixels>) -> bool {
        let (at, most) = (self.roll.at(), self.roll.most());
        if by.x.abs() > by.y.abs() {
            return if by.x > px(0.) { at.0 > 0.5 } else { at.0 < most.0 - 0.5 };
        }
        if by.y > px(0.) { at.1 > 0.5 } else { at.1 < most.1 - 0.5 }
    }

    // -- the file ---------------------------------------------------------------

    /// Reads the file, off the main thread; one read in a frame's time is
    /// there in the tab's first frame.
    fn open(&mut self, cx: &mut Context<Self>) {
        self.opening += 1;
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        let (serial, path, password) = (self.opening, self.draft_at.clone().unwrap_or_else(|| self.path.clone()), self.password.clone());
        let task = cx.background_executor().spawn(async move { file::open(&path, &password) });
        match cx.foreground_executor().block_with_timeout(crate::pane::READ_WAIT, task) {
            Ok(got) => self.opened(got, 0, cx),
            Err(rest) => cx
                .spawn(async move |this, cx| {
                    let got = rest.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.opening == serial {
                            this.opened(got, 0, cx);
                            cx.notify();
                        }
                    });
                })
                .detach(),
        }
    }

    /// The file was written anew: read again, the pages staying as they are
    /// until it is open, and the place kept.
    pub(crate) fn look_again(&mut self, cx: &mut Context<Self>) {
        // What was done here stays, and a save asks before it goes over the other.
        if self.dirty() || self.restores {
            return;
        }
        let now = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        if now != self.mtime {
            self.draft_at = None;
            self.open(cx);
        }
    }

    fn opened(&mut self, got: Result<Doc, Shut>, tries: u32, cx: &mut Context<Self>) {
        match got {
            Ok(doc) => {
                let doc = Arc::new(doc);
                if self.doc().is_some() {
                    let (page, down) = self.standing();
                    self.due = Some((page.min(doc.len() - 1), down));
                    self.before = self.doc().map(|d| d.leaves.iter().copied().collect()).unwrap_or_default();
                }
                (self.sel, self.drag, self.went) = (None, None, None);
                (self.links, self.took, self.asked) = (HashMap::new(), HashMap::new(), Vec::new());
                self.stage = Stage::Open(doc.clone());
                self.marks_opened(&doc, cx);
                self.side_known = false;
                self.side_read(&doc);
                self.find_again(cx);
                // The headings are read once the pages show.
                cx.spawn(async move |this, cx| {
                    let of = doc.clone();
                    cx.background_executor().spawn(async move { of.headings().len() }).await;
                    let _ = this.update(cx, |this, cx| {
                        this.side_known = true;
                        this.side_read(&doc);
                        cx.notify();
                    });
                })
                .detach();
            }
            Err(Shut::Locked(wrong)) => {
                self.password.clear();
                self.stage = Stage::Locked(wrong);
            }
            // A file half written while its pages show: they stay, and it is
            // looked at again a few times over.
            Err(Shut::Why(_)) if self.doc().is_some() && tries < 8 => {
                let (serial, path, password) = (self.opening, self.path.clone(), self.password.clone());
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(400)).await;
                    let got = cx.background_executor().spawn(async move { file::open(&path, &password) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.opening == serial {
                            this.opened(got, tries + 1, cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Err(Shut::Why(_)) if self.restores => {
                self.restores = false;
                if let Some(copy) = self.draft_at.take() {
                    let this = cx.entity();
                    cx.defer(move |cx| this.update(cx, |_, cx| cx.emit(ReaderEvent::Lost(copy))));
                }
                self.open(cx);
            }
            // Said after the pane has it in hand.
            Err(Shut::Why(why)) => {
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |_, cx| cx.emit(ReaderEvent::Shut(why))));
            }
        }
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.password = self.password_input.read(cx).value().to_string();
        if self.password.is_empty() {
            return;
        }
        self.password_input.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        self.open(cx);
        cx.notify();
    }

    pub(crate) fn doc(&self) -> Option<&Arc<Doc>> {
        match &self.stage {
            Stage::Open(doc) => Some(doc),
            _ => None,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.doc().is_some()
    }

    /// The tab is left: the workers are let go, and most of the pictures.
    pub(crate) fn away(&mut self, cx: &mut Context<Self>) {
        work::forget(self.id);
        self.asked.clear();
        self.shelf.begin();
        let mut gone = Vec::new();
        self.shelf.trim(tiles::ROOM_AWAY, &mut gone);
        gone.extend(self.glass.drain(..).filter_map(|g| g.image));
        drop_images(gone, cx);
    }

    /// What the workers made, put on the shelf.
    fn told(&mut self, all: Vec<Done>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        let id = doc.id;
        // A page is drawn as it last changed, whichever change of the file was being shown.
        let place = |look: &Look| doc.place_of(look.page).filter(|n| doc.leaves[*n].1 == look.doc);
        let (mut gone, room) = (Vec::new(), tiles::room_for(self.view_room(), self.scale));
        for done in all {
            match done {
                Done::Drawn(look, parts, took) if place(&look).is_some() => {
                    if let (Some((Part::Whole, _)), Some(n)) = (parts.first(), place(&look)) {
                        self.took.insert(n, took);
                    }
                    for (part, made) in parts {
                        gone.extend(self.shelf.put((look, part), made, room));
                    }
                }
                Done::Read(doc, page, links) if doc == id => {
                    self.links.insert(page, Rc::new(links));
                }
                _ => {}
            }
        }
        drop_images(gone, cx);
        cx.notify();
    }

    // -- where it stands ----------------------------------------------------------

    /// The room the pages have, beside the list. The find's card hangs over
    /// them and takes none of it, so nothing moves as it comes and goes.
    fn view_room(&self) -> (f32, f32) {
        ((self.room.0 - self.side.takes()).max(80.), self.room.1.max(80.))
    }

    /// The pane's room as the window lays it out, said before each draw.
    pub(crate) fn set_room(&mut self, room: (f32, f32), scale: f32) {
        (self.room, self.scale) = (room, scale);
    }

    /// The pages laid out for the room, the size and the turn as they are
    /// now. Where they change, what was at the view's top stays there.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        let room = self.view_room();
        let beside = self.side.takes();
        let want = (Arc::as_ptr(&doc.sizes) as u64, (self.fit, self.loose.free), self.turn, self.two, room, beside, self.scale);
        self.roll.0.view.set(Bounds::new(self.roll.0.view.get().origin, size(px(room.0), px(room.1))));
        if self.made_for == Some(want) && self.due.is_none() {
            return;
        }
        let was = self.made_for;
        let stood = (self.layout.len() > 0).then(|| (self.standing(), self.roll.at().0 + room.0 as f64 / 2., self.layout.width));
        let zoom = (self.layout.usual, self.layout.row);
        self.layout = Layout::on_the_way(&doc.sizes, want.1, self.turn, self.two, room, beside, self.scale);
        self.made_for = Some(want);
        self.laid = Some(doc.sizes.clone());
        self.roll.0.size.set((self.layout.width, self.layout.height));
        // The window dragged wider: sharp once it stands still.
        if was.is_some_and(|w| w.0 == want.0 && w.1 == want.1 && w.4 != room) && zoom != (self.layout.usual, self.layout.row) {
            self.on_its_way(cx);
        }
        let (page, down) = match (self.due.take(), &stood) {
            (Some(due), _) => due,
            (None, Some((stood, ..))) => *stood,
            (None, None) => (0, 0.),
        };
        let page = page.min(self.layout.len() - 1);
        let [left, top, w, h] = self.layout.page(page);
        let x = match stood {
            // The same part across the pages is in the middle.
            Some((_, middle, width)) if width > 0. => middle / width * self.layout.width - room.0 as f64 / 2.,
            _ => left + w / 2. - room.0 as f64 / 2.,
        };
        self.roll.set((x, top + down as f64 * h));
        self.glide = None;
    }

    /// The page the view begins in, and how far down it of its height; less
    /// than nothing where the room over it shows.
    fn standing(&self) -> (usize, f32) {
        if self.layout.len() == 0 {
            return (0, 0.);
        }
        let y = self.roll.at().1;
        let page = self.layout.nearest(0., y);
        let [_, top, _, h] = self.layout.page(page);
        (page, ((y - top) / h) as f32)
    }

    /// The page read now: the one with the most of itself in view, the
    /// first of those with as much.
    pub(crate) fn page_now(&self) -> usize {
        let (y, h) = (self.roll.at().1, self.view_room().1 as f64);
        let mut best = (0, 0.);
        for ix in self.layout.between(y, y + h) {
            let [_, top, _, tall] = self.layout.page(ix);
            // Of what the room can show of it: a wide page is the lower one, and asked for by its number and whole in view it was the next.
            let shows = ((top + tall).min(y + h) - top.max(y)) / tall.min(h);
            if shows > best.1 + 0.001 {
                best = (ix, shows);
            }
        }
        best.0
    }

    /// The view moved to a height of the pages: over a moment where it is
    /// near, at once where it is far.
    fn glide_to(&mut self, y: f64, cx: &mut Context<Self>) {
        let (x, from) = self.roll.at();
        let to = y.clamp(-self.roll.0.over.get(), self.roll.most().1);
        if (to - from).abs() > self.view_room().1 as f64 * 1.5 {
            self.glide = None;
            self.roll.set((x, to));
        } else {
            self.glide = Some((from, to, Instant::now()));
        }
        cx.notify();
    }

    /// The height the view is at, or is on its way to.
    fn heading_for(&self) -> f64 {
        self.glide.map_or(self.roll.at().1, |g| g.1)
    }

    /// Where the view is now, for Back to come back to.
    fn leave(&mut self) {
        self.back.push(self.standing());
        if self.back.len() > TRAIL {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// To a place of the file: a page's top, or a height on it, which comes
    /// to the upper part of the view with what leads up to it on its own page
    /// (`sight.rs`). `far` is one jumped to, which Back comes back from.
    fn go(&mut self, (page, down): Dest, far: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        if page >= doc.len() || self.layout.len() == 0 {
            return;
        }
        let (w, h) = doc.sizes[page];
        let [left, top, wide, _] = self.layout.page(page);
        let first = top - layout::GAP.min(8.);
        let to = match down {
            Some(down) => {
                let down = down.clamp(0., h);
                let b = layout::turn_box([0., down, w, (down + PLACE).min(h)], (w, h), self.turn).map(|v| top + (v * self.layout.zoom(page)) as f64);
                self.jump_for(b[1], b[3]).map(|to| to.max(first))
            }
            None => Some(first),
        };
        if self.contact.on {
            return self.contact_go(page, cx);
        }
        if far && to.is_some() {
            self.leave();
        }
        // The other page of two, where the view is narrower than both.
        let (x, y) = self.roll.at();
        let room = self.view_room().0 as f64;
        if wide <= room && (left < x || left + wide > x + room) {
            self.roll.set((left + (wide - room) / 2., y));
        }
        if let Some(to) = to {
            self.glide_to(to, cx);
        }
        cx.notify();
    }

    /// Where the view goes to show what is between two heights of the pages,
    /// none while it is well in sight: under the find's card, where it is out.
    fn jump_for(&self, top: f64, bottom: f64) -> Option<f64> {
        let over = self.roll.0.over.get();
        crate::sight::jump(top + over, bottom + over, self.heading_for() + over, self.view_room().1 as f64).map(|to| to - over)
    }

    /// To the very beginning, or the very end.
    fn go_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let to = if last { self.roll.most().1 } else { 0. };
        if (to - self.heading_for()).abs() > 1. {
            self.leave();
            self.glide_to(to, cx);
        }
    }

    /// Back to where the last jump was from, or forward again.
    pub(crate) fn history(&mut self, back: bool, cx: &mut Context<Self>) {
        let here = self.standing();
        let (from, to) = if back { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let Some((page, down)) = from.pop() else { return };
        to.push(here);
        if page < self.layout.len() {
            let [_, top, _, h] = self.layout.page(page);
            self.glide_to(top + down as f64 * h, cx);
        }
    }

    /// To a page counted from 0, the first or the last where it is past them.
    pub(crate) fn go_page(&mut self, page: i64, far: bool, cx: &mut Context<Self>) {
        let last = self.layout.len().saturating_sub(1) as i64;
        self.go((page.clamp(0, last) as usize, None), far, cx);
    }

    /// The next page, or row of two, or the one before: the one the view is
    /// partly down, going up, is gone to its top first.
    fn turn_page(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.layout.len() == 0 {
            return;
        }
        // From where a glide under way is going.
        let y = self.heading_for() + layout::GAP;
        let row = self.layout.nearest(0., y);
        let [_, top, ..] = self.layout.page(row);
        let by = if self.two { 2 } else { 1 };
        let to = if on { row + by } else if y > top + layout::GAP + 4. { row } else { row.saturating_sub(by) };
        self.go_page(to as i64, false, cx);
    }

    /// A screen down, or up, with a little of it still there.
    fn screen(&mut self, down: bool, cx: &mut Context<Self>) {
        let by = (self.view_room().1 as f64 * 0.9).max(40.);
        let from = self.heading_for();
        self.glide_to(from + if down { by } else { -by }, cx);
    }

    fn step_by(&mut self, x: f64, y: f64, cx: &mut Context<Self>) {
        self.glide = None;
        let at = self.roll.at();
        self.roll.set((at.0 + x, at.1 + y));
        cx.notify();
    }

    // -- the size -------------------------------------------------------------------

    /// The size is changing under the hand: the sharp squares wait until it
    /// stands still, and a frame is drawn then.
    fn on_its_way(&mut self, cx: &mut Context<Self>) {
        self.moving = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STILL + Duration::from_millis(10)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The pages at another size, with what is under a point of the view
    /// staying under it.
    fn zoom_at(&mut self, to: Fit, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        // Where all are one size nothing wide is to be on its way.
        let varied = self.doc().is_some_and(|d| d.sizes.iter().any(|s| *s != d.sizes[0]));
        self.loose.turn(self.fit, to, at.filter(|_| varied));
        if self.layout.len() == 0 {
            self.fit = to;
            return;
        }
        self.resized(at, |this, cx| {
            this.fit = to;
            this.lay_out(cx);
        }, cx);
    }

    /// The pages made another size by `make`, and what was under a point of the window, or in the view's middle, there again.
    fn resized(&mut self, at: Option<Point<Pixels>>, make: impl FnOnce(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) {
        let room = self.view_room();
        let view = self.roll.0.view.get();
        let (vx, vy) = at.map_or((room.0 as f64 / 2., room.1 as f64 / 2.), |p| (f32::from(p.x - view.origin.x) as f64, f32::from(p.y - view.origin.y) as f64));
        let (x, y) = (self.roll.at().0 + vx, self.roll.at().1 + vy);
        let page = self.layout.nearest(x, y);
        let ([left, top, ..], z) = (self.layout.page(page), self.layout.zoom(page) as f64);
        let unit = ((x - left) / z, (y - top) / z);
        make(self, cx);
        let ([left, top, ..], z) = (self.layout.page(page), self.layout.zoom(page) as f64);
        self.roll.set((left + unit.0 * z - vx, top + unit.1 * z - vy));
        self.glide = None;
        cx.notify();
    }

    /// The wide pages a frame further on their way, between the room and the size of the rest, about the pointer. Whether they go on.
    fn loosen(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((at, on)) = self.loose.step(self.fit) else { return false };
        if self.layout.len() > 0 {
            self.resized(Some(at), Self::lay_out, cx);
        }
        if on { self.moving = Some(Instant::now()) } else { self.on_its_way(cx) }
        on
    }

    /// How far the pages' middle is from the window's, for the tools.
    pub(crate) fn aside_in(&mut self, wide: f32, cx: &mut Context<Self>) -> f32 {
        self.room.0 = wide;
        self.side.step(wide);
        self.lay_out(cx);
        if self.layout.len() == 0 { 0. } else { size::aside(self.view_room().0, self.side.takes(), self.layout.row as f32) }
    }

    /// A pinch, or ⌘ and the wheel: through every size, held at the page by
    /// itself, at 100% and at the room's width (`magnet.rs`).
    fn zoom_by(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let of = |how| Layout::usual_at(&doc.sizes, how, self.turn, self.two, self.view_room(), self.scale);
        let notches = size::notches(of(Fit::Page), None, of(Fit::Width));
        let to = size::turned(self.magnet.turn(self.layout.usual, by, &notches.iter().map(|n| n.1).collect::<Vec<_>>(), (layout::LEAST, layout::MOST)), &notches);
        if to != self.fit {
            self.on_its_way(cx);
            self.zoom_at(to, Some(at), cx);
        }
    }

    /// ⌘+ and ⌘-, and with none ⌘0: as the file opened.
    pub(crate) fn zoom_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        if self.contact.on {
            return self.contact_step(closer, cx);
        }
        let to = closer.map_or(Fit::Page, |closer| Fit::At(layout::step(self.layout.usual, closer)));
        self.zoom_at(to, None, cx);
    }

    pub(crate) fn turn_by(&mut self, quarters: u8, cx: &mut Context<Self>) {
        self.due = Some((self.page_now(), -0.01));
        self.turn = (self.turn + quarters) % 4;
        cx.notify();
    }

    pub(crate) fn two_turn(&mut self, cx: &mut Context<Self>) {
        self.set_two(!self.two, cx);
    }

    /// What the tools are drawn from.
    pub(crate) fn now(&self, cx: &App) -> Now {
        Now { live: self.is_open(), two: self.two, night: self.night, find: self.find.open, fit: self.fit, back: !self.back.is_empty(), forward: !self.forward.is_empty(), marked: self.kept.marks.contains(&self.page_now()), about: self.drops.read(cx).about(), contact: self.contact.on, glass: self.magnifying.on, marks: self.marked(cx) }
    }

    fn set_two(&mut self, two: bool, cx: &mut Context<Self>) {
        self.contact_away(None, cx);
        self.due = Some((self.page_now(), -0.01));
        self.two = two;
        cx.notify();
    }

    /// Dark pages on or off, kept apart for the light appearance and the
    /// dark.
    pub(crate) fn toggle_night(&mut self, cx: &mut Context<Self>) {
        {
            let mut kept = places::kept();
            let on = if cx.theme().mode.is_dark() { &mut kept.night } else { &mut kept.night_by_day };
            *on = !*on;
        }
        cx.background_executor().spawn(async { places::write() }).detach();
        cx.notify();
    }

    // -- the words ----------------------------------------------------------------------

    /// The page under a point of the window and the point on it, in the
    /// page's own units, before any turn of it here.
    fn on_page(&self, at: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let doc = self.doc()?;
        if self.layout.len() == 0 {
            return None;
        }
        let view = self.roll.0.view.get();
        let (x, y) = (self.roll.at().0 + f32::from(at.x - view.origin.x) as f64, self.roll.at().1 + f32::from(at.y - view.origin.y) as f64);
        let page = self.layout.nearest(x, y);
        let [left, top, ..] = self.layout.page(page);
        let z = self.layout.zoom(page) as f64;
        let (x, y) = layout::turn_back((((x - left) / z) as f32, ((y - top) / z) as f32), doc.sizes[page], self.turn);
        Some((page, x, y))
    }

    fn words_of(&self, page: usize) -> Option<Arc<Words>> {
        self.doc()?.words_now(page)
    }

    /// What a press at a point takes: the letter's edge, the word or the
    /// line there.
    fn taken(&self, at: Point<Pixels>, unit: Unit) -> Option<(Spot, Spot)> {
        let (page, x, y) = self.on_page(at)?;
        let words = self.words_of(page)?;
        let caret = words.caret(x, y)?;
        let of = |r: Range<usize>| ((page, r.start), (page, r.end));
        Some(match unit {
            Unit::Letter => ((page, caret), (page, caret)),
            Unit::Word => of(words.word(words.on(x, y).unwrap_or(caret.min(words.len().saturating_sub(1))))),
            Unit::Line => of(words.line(words.on(x, y).unwrap_or(caret.min(words.len().saturating_sub(1))))),
        })
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.glide = None;
        // What is chosen is chosen in one place: here from now on.
        self.picked.clear();
        if self.marks_press(e, window, cx) {
            return;
        }
        let unit = match e.click_count {
            0 | 1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let Some(here) = self.taken(e.position, unit) else {
            self.sel = None;
            cx.notify();
            return;
        };
        if let (true, Some((from, to))) = (e.modifiers.shift, self.sel) {
            // The end nearer the press moves, and the other holds.
            let hold = if here.0 < from { to } else { from };
            self.drag = Some(((hold, hold), Unit::Letter));
            self.sel = Some((hold.min(here.0), hold.max(here.1)));
        } else {
            self.drag = Some((here, unit));
            // A press alone selects nothing until the pointer moves.
            self.sel = (unit != Unit::Letter).then_some(here);
        }
        cx.notify();
    }

    fn dragged(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.marks_dragged(at, cx) {
            return;
        }
        let Some((hold, unit)) = self.drag else { return };
        let view = self.roll.0.view.get();
        // The last point of the screen is as far as the pointer goes in a
        // window that fills it.
        let past = |v: Pixels, a: Pixels, b: Pixels| v < a || v >= b - px(1.);
        let out = past(at.y, view.top(), view.bottom()) || self.roll.most().0 > 0.5 && past(at.x, view.left(), view.right());
        self.pulled = out.then(|| (at, self.pulled.map_or_else(Instant::now, |p| p.1)));
        if out {
            cx.notify();
        }
        let Some(here) = self.taken(at, unit) else { return };
        let sel = (hold.0.min(here.0), hold.1.max(here.1));
        let sel = (sel.0 != sel.1).then_some(sel);
        if sel != self.sel {
            self.sel = sel;
            cx.notify();
        }
    }

    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.drag, self.pulled) = (None, None);
        self.marks_released(window, cx);
    }

    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.sel = self.doc().map(|d| ((0, 0), (d.len() - 1, usize::MAX)));
        cx.notify();
    }

    /// What is selected to the clipboard. Pages not read yet are, off the
    /// main thread.
    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        if self.sel.is_none() || self.forbidden(owner::Forbid::Copy, cx) {
            return;
        }
        self.gathered(|text, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)), cx);
    }

    /// What is selected read aloud.
    fn speak(&mut self, cx: &mut Context<Self>) {
        self.gathered(|text, _| crate::sys::speak(&text), cx);
    }

    fn gathered(&mut self, does: impl FnOnce(String, &mut App) + 'static, cx: &mut Context<Self>) {
        let (Some((from, to)), Some(doc)) = (self.sel, self.doc().cloned()) else { return };
        let gather = move |doc: &Doc| {
            let mut out = String::new();
            for page in from.0..=to.0 {
                let words = doc.words(page);
                let range = if page == from.0 { from.1 } else { 0 }..if page == to.0 { to.1 } else { usize::MAX };
                let text = words.text(range.start.min(words.len())..range.end);
                if !out.is_empty() && !text.is_empty() {
                    out.push('\n');
                }
                out.push_str(&text);
            }
            out
        };
        if to.0 - from.0 < 4 {
            return does(gather(&doc), cx);
        }
        cx.spawn(async move |_, cx| {
            let text = cx.background_executor().spawn(async move { gather(&doc) }).await;
            cx.update(|cx| does(text, cx));
        })
        .detach();
    }

    /// Escape: the selection let go. Whether there was one.
    pub(crate) fn unselect(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if self.close_asks(window, cx) {
            return true;
        }
        if self.contact.on {
            if !self.picked.clear() {
                self.contact_away(None, cx);
            }
            return true;
        }
        if self.marking.writing.is_some() {
            self.put_down(window, cx);
            return true;
        }
        self.marking.card.take().is_some() || self.unmagnify() || self.marking.area.take().is_some() || self.marking.hand.take().is_some() || self.marking.chosen.take().is_some() || self.sel.take().is_some() || self.picked.clear()
    }

    /// A right click on a page: a word under it is selected where nothing
    /// there is, so the menu has something to copy.
    fn page_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.put_down(window, cx);
        self.marking.card = None;
        window.focus(&self.focus, cx);
        let spot = self.on_page(at).and_then(|(page, x, y)| Some((page, self.words_of(page)?.on(x, y)?)));
        // On a mark that lies on words the menu is the mark's.
        let marked = self.mark_at(at).is_some();
        if let Some((page, on)) = spot.filter(|_| !marked) {
            if !self.sel.is_some_and(|(from, to)| from <= (page, on) && (page, on) < to) {
                self.sel = self.taken(at, Unit::Word);
            }
        }
        let mut items = Vec::new();
        if let Some(Goes::Web(url)) = self.link_at(at) {
            items.push((t("Copy Link"), MenuDo::CopyAs("icons/link.svg", url)));
        }
        if self.sel.is_some() {
            items.push((t("Copy"), MenuDo::Read(ReadDo::Copy, false)));
        }
        items.push((t("Select All"), MenuDo::Read(ReadDo::SelectAll, false)));
        if cfg!(target_os = "macos") {
            if crate::sys::speaking() {
                items.push((t("Stop Speaking"), MenuDo::Read(ReadDo::Speak(false), false)));
            } else if self.sel.is_some() {
                items.push((t("Speak"), MenuDo::Read(ReadDo::Speak(true), false)));
            }
        }
        if !self.framed && !self.unmarked {
            self.marks_menu(at, &mut items, cx);
        }
        cx.emit(ReaderEvent::Menu(at, items));
        cx.notify();
    }

    fn link_at(&self, at: Point<Pixels>) -> Option<Goes> {
        let (page, x, y) = self.on_page(at)?;
        self.links.get(&page)?.iter().rev().find(|l| x >= l.at[0] && x <= l.at[2] && y >= l.at[1] && y <= l.at[3]).map(|l| l.goes.clone())
    }

    fn follow(&mut self, goes: &Goes, cx: &mut Context<Self>) {
        match goes {
            Goes::Place(to) => self.go(*to, true, cx),
            Goes::Web(url) => crate::sys::go(url, cx),
        }
    }

    pub(crate) fn do_it(&mut self, what: ReadDo, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            ReadDo::Copy => self.copy(cx),
            ReadDo::SelectAll => self.select_all(cx),
            ReadDo::Two => self.set_two(!self.two, cx),
            ReadDo::Turn => self.turn_by(1, cx),
            ReadDo::Night => self.toggle_night(cx),
            ReadDo::Speak(on) => if on { self.speak(cx) } else { crate::sys::speak("") },
            ReadDo::Lens(to) => self.lens(to, cx),
            what @ (ReadDo::PageTurn(..) | ReadDo::PageGone(_) | ReadDo::PageBlank(_) | ReadDo::PageFile(_) | ReadDo::PageWhole(_) | ReadDo::PageOut(_) | ReadDo::PageCut(_) | ReadDo::PageCopy(_) | ReadDo::PagePaste(_) | ReadDo::PagePrint(_)) => self.leaf_do(what, window, cx),
            what => self.marks_do(what, window, cx),
        }
    }

    pub(crate) fn set_size(&mut self, to: Fit, cx: &mut Context<Self>) {
        if self.contact.on {
            // A percent is the small pages' own; a fit is of the pages themselves.
            if let Fit::At(percent) = to {
                return self.contact_percent_to(percent, cx);
            }
            self.contact_turn(cx);
        }
        match to {
            Fit::Whole => self.whole_page(cx),
            to => self.zoom_at(to, None, cx),
        }
    }

    /// The whole page in the room, the one read now at its top.
    fn whole_page(&mut self, cx: &mut Context<Self>) {
        self.contact_away(None, cx);
        let page = self.page_now();
        self.loose.turn(self.fit, Fit::Whole, None);
        self.fit = Fit::Whole;
        self.due = Some((page, 0.));
        self.lay_out(cx);
        let [_, top, ..] = self.layout.page(page);
        let (x, _) = self.roll.at();
        self.roll.set((x, top - layout::GAP));
        cx.notify();
    }

    // -- the keys --------------------------------------------------------------------------

    /// The keys every reader has. Those that may change are actions.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() || !self.focus.is_focused(window) {
            return;
        }
        if self.marks_key(e, window, cx) {
            cx.stop_propagation();
            return;
        }
        let m = &e.keystroke.modifiers;
        let plain = !m.modified() || (m.shift && !m.secondary(cx) && !m.alt && !m.control);
        let wide = self.roll.most().0 > 0.5;
        match (e.keystroke.key.as_str(), plain, m.secondary(cx) && !m.alt && !m.shift) {
            ("space", true, _) => self.screen(!m.shift, cx),
            ("pagedown", true, _) => self.screen(true, cx),
            ("pageup", true, _) => self.screen(false, cx),
            ("home", true, _) | ("up", _, true) => self.go_end(false, cx),
            ("end", true, _) | ("down", _, true) => self.go_end(true, cx),
            ("down", true, _) => self.step_by(0., 48., cx),
            ("up", true, _) => self.step_by(0., -48., cx),
            ("right", true, _) if wide => self.step_by(48., 0., cx),
            ("left", true, _) if wide => self.step_by(-48., 0., cx),
            ("right", true, _) => self.turn_page(true, cx),
            ("left", true, _) => self.turn_page(false, cx),
            ("c", _, true) if self.sel.is_some() => self.copy(cx),
            ("a", _, true) => self.select_all(cx),
            // Preview's own key for it.
            ("`", true, _) if !self.framed => self.magnify(window, cx),
            ("[", true, _) if self.magnifying.on => drop(self.glass_sized(-0.18, cx)),
            ("]", true, _) if self.magnifying.on => drop(self.glass_sized(0.18, cx)),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A turn of the wheel: the pages moved, or with ⌘ held their size
    /// changed about the pointer.
    pub(crate) fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let by = e.delta.pixel_delta(px(40.));
        if e.modifiers.secondary(cx) {
            if !self.glass_zoomed(crate::magnet::by_wheel(e), cx) {
                self.zoom_by(crate::magnet::by_wheel(e), e.position, cx);
            }
        } else if e.modifiers.alt && self.glass_sized(crate::magnet::by_wheel(e), cx) {
            // The magnifier's own.
        } else {
            self.step_by(-f32::from(by.x) as f64, -f32::from(by.y) as f64, cx);
        }
    }

    // -- the place kept ----------------------------------------------------------------------

    fn place(&self) -> Place {
        let (page, down) = self.standing();
        Place { page, down, turn: self.turn, two: self.two, beside: self.side.what(), ..self.kept.clone() }
    }

    fn keep_place(&mut self, cx: &mut App) {
        if self.framed || self.layout.len() == 0 || !self.is_open() {
            return;
        }
        self.kept = self.place();
        if places::kept().put(&self.path, self.kept.clone()) {
            cx.background_executor().spawn(async { places::write() }).detach();
        }
    }

    /// The place written down once the pages have come to rest.
    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        if self.framed || self.keeping || self.place() == self.kept {
            return;
        }
        self.keeping = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                this.keeping = false;
                this.keep_place(cx);
            });
        })
        .detach();
    }
}

impl Reader {
    /// Its scrollers said to the window's router: the list beside the pages,
    /// and the pages, which scroll by a count of their own.
    pub(crate) fn name(this: &Entity<Self>, scrollers: &crate::scroll::Scrollers, cx: &App) {
        let reader = this.read(cx);
        if let Some(side) = reader.side.scroller() {
            scrollers.name(&side);
        }
        if reader.is_open() && reader.contact.on {
            let to = this.downgrade();
            let zoom = Rc::new(move |e: &ScrollEvent, _: &mut Window, cx: &mut App| {
                let _ = to.update(cx, |r, cx| r.contact_pinch(crate::magnet::by_wheel(e), cx));
            });
            scrollers.name_zoom(&reader.contact.scroll, zoom);
        } else if reader.is_open() {
            let to = this.downgrade();
            scrollers.name_own_zoom(
                reader.roll.0.view.clone(),
                Rc::new(move |e, _, cx| {
                    let _ = to.update(cx, |r, cx| r.wheel(e, cx));
                }),
            );
        }
    }
}
