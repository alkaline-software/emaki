//! A PowerPoint deck in the file's pane, to read, write in and present:
//! the slides small at the left, the one chosen in the middle of the
//! sheet, its notes under it, and a strip of what is done to a slide most.
//!
//! What a deck is and what can be done to it is DeckCraft's
//! (storytold/deckcraft): its engine holds the deck, the selection and the
//! history, its tools take the pointer, its layout says where a caret is,
//! and its renderer draws a slide. Every change is one of its commands run
//! by its id. What is ours is the pane: what is drawn and when (`draw.rs`),
//! where words stand in a cell or a group (`place.rs`), the pointer and
//! what is drawn over a slide (`stage.rs`), the slides at the left
//! (`slides.rs`), the strip (`strip.rs`), the show (`show.rs`), and the
//! file, which is never the engine's to write (`keep.rs`).
//!
//! The traps of it are in `docs/deck.md`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use deckcraft_engine::{Clipboard, DocState, HistoryEntry, Mods, Selection, Session, TextSel};
use deckcraft_model::{edit, Background, Fill, LayoutType, Master, Presentation, Shape, ShapeId, ShapeKind, SlideId};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use cursors::{Cursor, Pointer as _};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};
use serde_json::{json, Value};

use crate::i18n::{phrase, t, tf};
use crate::panel::{heads_by_level, Beside, Panel, Paneled};
use crate::reader::places;
use crate::size::{self, Fit};
use crate::menu::MenuDo;
use crate::office_ui::{Picked, Picker};

mod cells;
mod chart;
mod draw;
mod faces;
mod keep;
mod more;
mod old;
mod place;
mod proof;
mod show;
mod slides;
mod stage;
mod strip;
mod tools;
mod xml;

use place::At;
pub use show::window as show_window;

actions!(deck, [Bold, AlignLeft, AlignCenter, AlignRight, Present, PresentHere, PresentBoth, FindNext, FindPrevious, Leave, NextThing, PreviousThing]);

/// The key context of a deck. The keys bound in it are the ones the window
/// binds to something else, and the show's, which the menu bar's own keys
/// would not reach.
pub const DECK_CONTEXT: &str = "DeckEdit";
/// The slide's own, and the slides' at the left: keys that are another
/// field's while the notes are written in.
const STAGE_CONTEXT: &str = "DeckStage";
const LIST_CONTEXT: &str = "DeckList";

pub fn bind_keys(cx: &mut App) {
    let (here, stage, list) = (Some(DECK_CONTEXT), Some(STAGE_CONTEXT), Some(LIST_CONTEXT));
    cx.bind_keys([
        KeyBinding::new("secondary-b", Bold, stage),
        KeyBinding::new("secondary-l", AlignLeft, stage),
        KeyBinding::new("secondary-e", AlignCenter, stage),
        KeyBinding::new("secondary-r", AlignRight, stage),
        // The window has both of these for itself.
        KeyBinding::new("escape", Leave, here),
        KeyBinding::new("tab", NextThing, stage),
        KeyBinding::new("shift-tab", PreviousThing, stage),
        KeyBinding::new("tab", NextThing, list),
        KeyBinding::new("f5", Present, here),
        KeyBinding::new("shift-f5", PresentHere, here),
        KeyBinding::new("secondary-alt-p", PresentHere, here),
        KeyBinding::new("alt-f5", PresentBoth, here),
        KeyBinding::new("secondary-g", FindNext, here),
        KeyBinding::new("secondary-shift-g", FindPrevious, here),
    ]);
    show::bind_keys(cx);
}

/// Whether a file of this extension (lowercase) opens here, and whether what
/// is changed in it is saved back: the kind before 2007 is read (`old.rs`)
/// and saved as a `.pptx`. A `.pot` is PowerPoint's when its bytes are, and a
/// translation's text otherwise (`pane/body.rs`).
pub fn opens(ext: &str) -> Option<bool> {
    match ext {
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => Some(true),
        "ppt" | "pps" => Some(false),
        _ => None,
    }
}

/// Said to the window the deck is in.
pub enum DeckEvent {
    /// It has changes to save, or no longer has.
    Dirty,
    Said(String),
    Menu(Point<Pixels>, Vec<(&'static str, MenuDo)>),
}

/// A deck as it was read off the disk, with the file it was read from.
pub struct Opened {
    deck: Presentation,
    /// Its masters as they were read, before they were given faces.
    masters: Vec<Arc<Master>>,
    base: Option<keep::Base>,
}

impl Opened {
    fn new(mut deck: Presentation, mut base: Option<keep::Base>) -> Self {
        let masters = deck.masters.clone();
        faces::dress(&mut deck);
        if let Some(base) = base.as_mut() {
            base.masters = deck.masters.clone();
        }
        Opened { deck, masters, base }
    }
}

/// A deck read from the disk, off the main thread.
pub fn read(path: &Path) -> Result<Opened, String> {
    let path = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let (name, bytes) = if crate::ole::is(&bytes) { ("a.pptx".into(), old::to_pptx(&bytes)?) } else { (path.to_string_lossy(), bytes) };
        crate::office_faces::bring(crate::office_faces::named_in(&bytes), crate::office_faces::For::Deck);
        let deck = deckcraft_engine::cmd::file::open_presentation(&name, &bytes).map_err(|e| e.to_string())?;
        let base = keep::Base::of(Arc::new(bytes), &deck);
        Ok(Opened::new(deck, base))
    })
    .unwrap_or_else(|_| Err(t("This document could not be read.").into()))
}

/// A new deck, in a face every machine with an Office has: the engine's own
/// is one it ships with.
fn fresh() -> Option<Presentation> {
    let mut session = Session::new();
    let _ = session.execute("file.new", &Value::Null);
    let mut deck = (*session.active()?.doc).clone();
    for master in &mut deck.masters {
        let fonts = &mut Arc::make_mut(master).theme.fonts;
        (fonts.major.latin, fonts.minor.latin) = ("Arial".into(), "Arial".into());
    }
    Some(deck)
}

/// A new deck as a file of this extension has it.
pub fn blank(ext: &str) -> Result<Vec<u8>, String> {
    let deck = fresh().ok_or(t("This document could not be read."))?;
    let bytes = deckcraft_pptx::export(&deck).map_err(|e| e.to_string())?;
    if ext == "pptx" {
        return Ok(bytes);
    }
    let base = keep::Base::of(Arc::new(bytes), &deck).ok_or(t("This document could not be read."))?;
    base.write(&deck, &Default::default(), ext).map(|(bytes, _)| bytes)
}

/// What a save writes over.
enum Kept {
    /// Nothing: a new deck, with no file yet.
    New,
    File(Box<keep::Base>),
    /// A file whose parts could not be told apart. What the engine does not
    /// know of it would be lost, so it is written only as another file.
    Apart,
}

impl Kept {
    /// Whether what is said about the slides can be written: PowerPoint's
    /// later kind of it is read and left as it is.
    fn takes_comments(&self) -> bool {
        !matches!(self, Kept::File(base) if base.modern_comments)
    }
}

/// What has the keyboard: the slides at the left, or the slide.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    List,
    Stage,
}

/// What an input method was composing over: the deck as it stood before
/// any of it went in.
struct Before {
    deck: Arc<Presentation>,
    selection: Selection,
    history: deckcraft_engine::History,
    text: String,
}

/// What was copied in any deck, for another deck to paste: the clipboard
/// carries its number, and this what the number stands for.
static COPIED: Mutex<Option<Copied>> = Mutex::new(None);

struct Copied {
    number: u64,
    /// The deck it is from.
    deck: u64,
    clip: Clipboard,
    /// The kind of layout each of its slides has there.
    layouts: Vec<LayoutType>,
}

type Written = Result<Option<keep::Base>, String>;

/// A save being written off the main thread. What it came to is left where
/// the main thread can wait for it: another save, a file of another name or
/// a window that closes comes after it.
struct Saving {
    serial: u64,
    /// The deck it writes, and where.
    deck: Arc<Presentation>,
    to: PathBuf,
    done: Arc<(Mutex<Option<Written>>, Condvar)>,
}

impl Saving {
    /// What it came to, waited for no longer than this.
    fn wait(&self, most: Duration) -> Option<Written> {
        let (slot, told) = &*self.done;
        let slot = slot.lock().unwrap_or_else(|p| p.into_inner());
        let (mut slot, _) = told.wait_timeout_while(slot, most, |s| s.is_none()).unwrap_or_else(|p| p.into_inner());
        slot.take()
    }
}

/// The longest a save is waited for where nothing goes on without it.
const TO_THE_END: Duration = Duration::from_secs(60);

struct Finding {
    found: Vec<place::Found>,
    at: usize,
    /// The deck the places are in.
    of: Arc<Presentation>,
}

pub struct DeckPane {
    pub path: PathBuf,
    /// The file's time when it was read or last saved here.
    pub mtime: Option<std::time::SystemTime>,
    session: Session,
    kept: Kept,
    /// The field a slide's number is typed in, while it is.
    slide_field: Option<Entity<gpui_component::input::InputState>>,
    /// The pages of tools (`tools.rs`), what was chosen when they were last
    /// turned, and the menu and the card of fields a tool dropped.
    pages: crate::ribbon::Kept<tools::Tab>,
    was_here: Option<tools::Here>,
    menus: crate::menu::Menus,
    asked: Option<crate::asking::Card<tools::Asked>>,
    /// The masters as the file has them (`faces.rs`).
    masters: Vec<Arc<Master>>,
    born: keep::Born,
    focus: FocusHandle,
    list_focus: FocusHandle,
    side: Side,
    /// The sheet's room, as the pane was last given it.
    pub room: (f32, f32),
    /// Over the slide as large as the room has it.
    fit: Fit,
    magnet: crate::magnet::Magnet,
    stage_scroll: ScrollHandle,
    /// The slides beside the one showing, small or by their titles.
    beside: Panel,
    /// The deck the panel's titles were read from.
    titled: Option<Arc<Presentation>>,
    /// The panel's own scroller.
    list_scroll: ScrollHandle,
    /// Where the slide's room is in the window, and where the slide is in
    /// it: its corner and how many of the window's points one of its is.
    stage_at: Rc<Cell<Bounds<Pixels>>>,
    slide_at: Rc<Cell<(Point<Pixels>, f32)>>,
    shots: draw::Shots,
    composing: Option<Before>,
    /// Where typing left the caret and when, so letters typed one after
    /// another are one step to undo.
    typing: Option<(SlideId, TextSel, Instant)>,
    /// What the next words typed are to have, chosen with the caret
    /// between words.
    pending: Vec<(&'static str, Value)>,
    /// A selection being dragged out over words the engine's own tools do
    /// not reach: a cell's, a group's.
    words_drag: bool,
    /// The link a press began on, and the press: let go of in the same place
    /// the link is followed, and carried off it is the press it would be.
    link_down: Option<(deckcraft_model::text::Action, MouseDownEvent)>,
    /// The links of the slide showing, for the deck they were read from.
    link_places: RefCell<Option<(Arc<Presentation>, usize, Rc<Vec<deckcraft_render::PlacedLink>>)>>,
    /// The box on the slide of the link under the pointer, and where it goes.
    link_over: Option<(deckcraft_engine::geom::Rect, SharedString)>,
    /// The faces there were when it was last drawn (`office_faces::arrivals`).
    faces: usize,
    /// How far the wheel has been turned toward another slide.
    turned: (f32, Option<Instant>),
    pull: Option<slides::Pull>,
    /// ⌥ held over the slide: a drag leaves the first where it was.
    alt: bool,
    /// The slide a run of chosen slides is counted from.
    from_slide: Option<SlideId>,
    notes: Entity<TextareaState>,
    /// The words the notes' field was last given or gave.
    notes_are: Option<(SlideId, String)>,
    notes_h: f32,
    notes_pull: Option<(Pixels, f32)>,
    notes_at: Rc<Cell<Bounds<Pixels>>>,
    anchors: crate::widgets::Anchors,
    pub(crate) picker: Entity<Picker>,
    fonts: Arc<Vec<String>>,
    /// The layouts' pictures in the list of them.
    layouts: Vec<(deckcraft_model::LayoutId, Arc<RenderImage>)>,
    layouts_of: Vec<Arc<Master>>,
    find: Option<Finding>,
    proofed: proof::Proofed,
    find_open: bool,
    find_input: Entity<InputState>,
    motion: crate::widgets::Motion,
    show: Option<Entity<show::Show>>,
    blink: crate::ambient::Blink,
    was_dirty: bool,
    /// The deck as last told of, and as last handed to the drafts.
    said: Option<Arc<Presentation>>,
    drafted: RefCell<Option<(Arc<Presentation>, Arc<crate::pane::Office>)>>,
    /// The save being written, and whether another is to follow it.
    saving: Option<Saving>,
    again: bool,
    saves: u64,
    /// The cell a selection is being dragged from, and the words in it.
    cells_from: Option<(ShapeId, At, At)>,
    _subs: Vec<Subscription>,
}

/// Letters typed with less than this between them are one step to undo.
const TYPED: Duration = Duration::from_secs(2);
const NOTES: (f32, f32, f32) = (36., 88., 320.);

impl EventEmitter<DeckEvent> for DeckPane {}

impl Focusable for DeckPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        match self.side {
            Side::List => self.list_focus.clone(),
            Side::Stage => self.focus.clone(),
        }
    }
}

impl draw::Draws for DeckPane {
    fn shots(&mut self) -> &mut draw::Shots {
        &mut self.shots
    }
}

fn mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

impl DeckPane {
    /// `opened` is none for a new deck: a title slide with nothing on it.
    pub fn new(path: &Path, opened: Option<Opened>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::office_faces::read_in(cx);
        if opened.is_none() {
            crate::office_faces::bring(["Calibri", "Calibri Light", "Aptos", "Aptos Display"], crate::office_faces::For::Deck);
        }
        cx.spawn(async move |this, cx| {
            let fonts = cx.background_executor().spawn(async {
                let mut all = deckcraft_fonts::FontDb::global().families();
                all.extend(crate::office_faces::families());
                all.sort_by_key(|f| f.to_lowercase());
                all.dedup_by_key(|f| f.to_lowercase());
                all
            }).await;
            let _ = this.update(cx, |this, _| this.fonts = Arc::new(fonts));
        })
        .detach();
        let notes = cx.new(|cx| TextareaState::new(window, cx).placeholder(t("Notes")));
        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let picker = cx.new(|cx| Picker::new(window, cx));
        let subs = vec![
            cx.subscribe(&notes, |this, _, e: &InputEvent, cx| {
                if let InputEvent::Change = e {
                    this.notes_typed(cx);
                }
            }),
            cx.subscribe_in(&find_input, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => this.find_run(true, window, cx),
                InputEvent::PressEnter { shift, .. } => this.find_step(if *shift { -1 } else { 1 }, window, cx),
                _ => {}
            }),
            cx.subscribe_in(&picker, window, |this, _, e: &Picked, window, cx| this.picked(e.what, &e.key, window, cx)),
            cx.observe(&picker, |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| this.shots.let_go(cx)),
        ];
        let mut session = Session::new();
        // What is typed is what is there: no dash, quote or word is put in
        // its place, and a thing dragged goes where it is let go but for
        // the guides.
        (session.prefs.autocorrect, session.prefs.smart_quotes, session.prefs.snap_to_grid) = (false, false, false);
        session.prefs.author = t("Author").into();
        let mut beside = Panel::new(None);
        // Listed apart it is never away: the slides, unless their titles were
        // chosen.
        beside.set(places::kept().deck.filter(|what| !crate::panel::is_apart() || *what != Beside::None).unwrap_or(Beside::Pages));
        let mut me = DeckPane {
            path: path.to_path_buf(),
            mtime: mtime(path),
            session,
            kept: Kept::New,
            slide_field: None,
            pages: crate::ribbon::Kept::new(tools::Tab::Home),
            was_here: None,
            menus: Default::default(),
            asked: None,
            masters: Vec::new(),
            born: Default::default(),
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            side: Side::Stage,
            alt: false,
            room: (0., 0.),
            fit: Fit::Page,
            magnet: Default::default(),
            stage_scroll: ScrollHandle::new(),
            list_scroll: beside.scroll.clone(),
            beside,
            titled: None,
            stage_at: Default::default(),
            slide_at: Rc::new(Cell::new((Point::default(), 1.))),
            shots: Default::default(),
            composing: None,
            typing: None,
            pending: Vec::new(),
            words_drag: false,
            link_down: None,
            link_places: Default::default(),
            link_over: None,
            faces: crate::office_faces::arrivals(),
            turned: (0., None),
            pull: None,
            from_slide: None,
            notes,
            notes_are: None,
            notes_h: NOTES.1,
            notes_pull: None,
            notes_at: Default::default(),
            anchors: Default::default(),
            picker,
            fonts: Default::default(),
            layouts: Vec::new(),
            layouts_of: Vec::new(),
            find: None,
            proofed: Default::default(),
            find_open: false,
            find_input,
            motion: Default::default(),
            show: None,
            blink: Default::default(),
            was_dirty: false,
            said: None,
            drafted: Default::default(),
            saving: None,
            again: false,
            saves: 0,
            cells_from: None,
            _subs: subs,
        };
        match opened {
            Some(opened) => me.put(opened),
            None => {
                if let Some(deck) = fresh() {
                    me.put(Opened::new(deck, None));
                    me.kept = Kept::New;
                }
            }
        }
        me
    }

    fn put(&mut self, opened: Opened) {
        let at = self.session.active().map_or(0, |d| d.selection.slide);
        if self.session.active_index().is_some() {
            self.session.close_document(0);
        }
        self.kept = opened.base.map_or(Kept::Apart, |b| Kept::File(Box::new(b)));
        self.born.clear();
        self.masters = opened.masters;
        self.session.add_document(DocState::new(opened.deck, Some(self.path.to_string_lossy().to_string()), String::new()));
        let _ = self.session.execute("slide.go", &json!({"index": at}));
        (self.composing, self.typing, self.notes_are, self.find) = (None, None, None, None);
        self.pending.clear();
    }

    /// The deck as the disk now has it, in place of the one here.
    pub fn reload(&mut self, opened: Opened, cx: &mut Context<Self>) {
        self.put(opened);
        self.mtime = mtime(&self.path);
        self.after(cx);
    }

    fn state(&self) -> Option<&DocState> {
        self.session.active()
    }

    fn deck(&self) -> Option<&Arc<Presentation>> {
        self.state().map(|d| &d.doc)
    }

    pub fn dirty(&self) -> bool {
        self.state().is_some_and(|d| d.is_dirty())
    }

    /// The deck as it stands, for the drafts: its slides are shared with this
    /// one, and it is one thing until the next change.
    pub(crate) fn draft(&self) -> Option<Arc<crate::pane::Office>> {
        let deck = self.deck()?;
        if let Some((of, kept)) = &*self.drafted.borrow() {
            if Arc::ptr_eq(of, deck) {
                return Some(kept.clone());
            }
        }
        let own = ext(&self.path);
        let own = if opens(&own) == Some(true) { own } else { "pptx".into() };
        let base = match &self.kept {
            Kept::File(base) => Some((**base).clone()),
            Kept::New | Kept::Apart => None,
        };
        let (what, born, masters, as_) = (deck.clone(), self.born.clone(), self.masters.clone(), own.clone());
        let kept = crate::pane::Office::new(&own, !matches!(self.kept, Kept::Apart), move || file_of(what.clone(), base.as_ref(), &born, &masters, &as_).map(|(bytes, _)| bytes));
        *self.drafted.borrow_mut() = Some((deck.clone(), kept.clone()));
        Some(kept)
    }

    /// What is here was read from a draft: it is still to be saved, over the
    /// file as it was at `base`. A file whose parts could not be told apart
    /// still cannot be written over: its draft has what the engine knows of
    /// it, and no more.
    pub(crate) fn restored(&mut self, base: Option<std::time::SystemTime>, apart: bool, cx: &mut Context<Self>) {
        if let Ok(st) = self.session.doc_mut() {
            st.saved_doc = Arc::new((*st.doc).clone());
        }
        if apart {
            self.kept = Kept::Apart;
        }
        self.mtime = base;
        self.after(cx);
    }

    // -- the file -----------------------------------------------------------------

    /// Written to its file, off the main thread. It is waited on for a
    /// moment, in which nearly every deck is written, or to its end where
    /// the window is about to close on it.
    pub fn save(&mut self, to_the_end: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let to = self.path.clone();
        self.write(&to, to_the_end, cx)
    }

    /// Written to another path, which is its file from now on.
    pub fn save_as(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        if opens(&ext(to)) != Some(true) {
            return Err(t("A deck is saved as .pptx, .pptm, .ppsx or .potx.").into());
        }
        if matches!(self.kept, Kept::Apart) && to == self.path {
            return Err(t("Parts of this file would be lost. Save it under another name.").into());
        }
        self.write(to, true, cx)
    }

    /// Whether a save is being written: the file on the disk may be newer
    /// than the one known here, and is still ours.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Ok is a deck written, or one whose writing goes on: what was done
    /// since is written after it. A file of another name, and one that is to
    /// be written to the end, are written before this answers.
    fn write(&mut self, to: &Path, to_the_end: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.settle_composing();
        if let Some(running) = &self.saving {
            if !to_the_end {
                self.again = true;
                return Ok(());
            }
            let Some(done) = running.wait(TO_THE_END) else { return Err(t("the save before it is not done yet").into()) };
            let again = std::mem::take(&mut self.again);
            // One that failed is tried again by this one.
            let _ = self.settle_saving(done, false, cx);
            // The one asked for meanwhile is the old file's, before another.
            if again && to != self.path && self.dirty() {
                let own = self.path.clone();
                self.write(&own, true, cx)?;
            }
        }
        let Some(deck) = self.deck().cloned() else { return Ok(()) };
        let here = to == self.path;
        let base = match &self.kept {
            Kept::File(base) => Some((**base).clone()),
            Kept::Apart if here => return Err(t("Parts of this file would be lost. Save it under another name.").into()),
            Kept::New | Kept::Apart => None,
        };
        let (born, path, what, masters) = (self.born.clone(), to.to_path_buf(), deck.clone(), self.masters.clone());
        self.saves += 1;
        let running = Saving { serial: self.saves, deck, to: to.to_path_buf(), done: Default::default() };
        let (serial, slot) = (running.serial, running.done.clone());
        let task = cx.background_executor().spawn(async move {
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (bytes, base) = file_of(what, base.as_ref(), &born, &masters, &ext(&path))?;
                put_file(&path, &bytes).map_err(|e| e.to_string())?;
                Ok(base)
            }))
            .unwrap_or_else(|_| Err(t("a part of it could not be read").to_string()));
            *slot.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(done);
            slot.1.notify_all();
        });
        self.saving = Some(running);
        let wait = if to_the_end { TO_THE_END } else { Duration::from_millis(60) };
        match cx.foreground_executor().block_with_timeout(wait, task) {
            Ok(()) => {
                let done = self.saving.as_ref().and_then(|s| s.wait(Duration::ZERO)).unwrap_or_else(|| Err(t("a part of it could not be read").into()));
                self.settle_saving(done, true, cx)
            }
            Err(rest) => {
                cx.spawn(async move |this, cx| {
                    rest.await;
                    let _ = this.update(cx, |this, cx| {
                        // One that was waited for is settled already.
                        let Some(done) = this.saving.as_ref().filter(|s| s.serial == serial).and_then(|s| s.wait(Duration::ZERO)) else { return };
                        let again = std::mem::take(&mut this.again);
                        let mut done = this.settle_saving(done, false, cx);
                        if done.is_ok() && again && this.dirty() {
                            let path = this.path.clone();
                            done = this.write(&path, false, cx);
                        }
                        if let Err(e) = done {
                            let name = this.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            cx.emit(DeckEvent::Said(tf("{name} could not be saved: {e}", &[("name", &name), ("e", &e)])))
                        }
                    });
                })
                .detach();
                if to_the_end { Err(t("it is taking long, and goes on").into()) } else { Ok(()) }
            }
        }
    }

    /// The save that was running came to this. One to another name that was
    /// answered for before it was done (`answered` is false) has left the
    /// deck with the name it had, and is a copy.
    fn settle_saving(&mut self, done: Written, answered: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(running) = self.saving.take() else { return done.map(|_| ()) };
        let base = done?;
        if !answered && running.to != self.path {
            return Ok(());
        }
        self.path = running.to;
        self.wrote(running.deck, base, cx);
        Ok(())
    }

    /// `deck` is what the file now has.
    fn wrote(&mut self, deck: Arc<Presentation>, base: Option<keep::Base>, cx: &mut Context<Self>) {
        self.kept = base.map_or(Kept::Apart, |mut b| {
            b.masters = deck.masters.clone();
            Kept::File(Box::new(b))
        });
        // Copies made since are still to be written.
        self.born.retain(|id, _| deck.slide(*id).is_none());
        if let Ok(st) = self.session.doc_mut() {
            st.saved_doc = deck;
        }
        self.mtime = mtime(&self.path);
        self.after(cx);
    }

    // -- what is done to the deck -----------------------------------------------------

    /// One of the engine's commands, by its id. A panic in one is an error
    /// there, with the deck as it was (`deckcraft_engine::guard`).
    fn run(&mut self, id: &str, params: Value, cx: &mut Context<Self>) -> bool {
        self.settle_composing();
        self.typing = None;
        if id.starts_with("format.") && id != "format.painter" {
            if let Some(block) = self.cells_chosen() {
                return self.as_one("Format", |s| cells::each(s, block, &mut |s| s.execute(id, &params).is_ok()), cx);
            }
        }
        let deck = self.deck().cloned();
        let mut failed = None;
        let done = if matches!(id, "slide.duplicate" | "edit.paste") || id.starts_with("chart.") {
            one_step(&mut self.session, "Edit", |s| tended(s, id, &params).map_err(|e| failed = Some(e)).is_ok())
        } else {
            self.session.execute(id, &params).map_err(|e| failed = Some(e.to_string())).is_ok()
        };
        self.session.ui_requests.clear();
        if let Some(e) = failed.filter(|_| crate::env("GO").is_some()) {
            eprintln!("files: {id}: {e}");
        }
        // Words are written in one cell: the cells chosen before are let go.
        if id == "text.edit" && done {
            let _ = self.session.select(|_, sel| sel.cells = None);
        }
        if id == "slide.duplicate" || id == "edit.paste" {
            if let Some(was) = deck {
                self.note_births(&was);
            }
        }
        self.after(cx);
        done
    }

    /// Slides in the deck now that are copies of slides in `was`: each is
    /// written from the file its slide was written from (`keep::Born`).
    fn note_births(&mut self, was: &Presentation) {
        let (Kept::File(base), Some(st)) = (&self.kept, self.session.active()) else { return };
        let new: Vec<usize> = st.doc.slides.iter().enumerate().filter(|(_, s)| was.slide(s.id).is_none()).map(|(n, _)| n).collect();
        for n in new {
            let slide = &st.doc.slides[n];
            // The nearest before it, where two are the same.
            let like = was.slides.iter().take(n).rev().chain(was.slides.iter().skip(n)).find(|old| alike(old, slide));
            if let Some(birth) = like.and_then(|old| base.birth(&self.born, old, slide)) {
                self.born.insert(slide.id, birth);
            }
        }
    }

    /// Many of the engine's commands as one step to undo.
    fn as_one(&mut self, label: &str, f: impl FnOnce(&mut Session) -> bool, cx: &mut Context<Self>) -> bool {
        self.settle_composing();
        self.typing = None;
        let done = one_step(&mut self.session, label, f);
        self.after(cx);
        done
    }

    /// After anything that may have moved the caret or changed the deck.
    fn after(&mut self, cx: &mut Context<Self>) {
        self.blink.moved();
        // Each change is told, for the drafts to follow.
        let same = matches!((&self.said, self.deck()), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if self.dirty() != self.was_dirty || (self.dirty() && !same) {
            (self.was_dirty, self.said) = (self.dirty(), self.deck().cloned());
            cx.emit(DeckEvent::Dirty);
        }
        if let Some(deck) = self.deck().cloned() {
            self.shots.sweep(&deck, cx);
            // The layouts' pictures are of the masters they were drawn from.
            if !self.layouts_of.iter().map(Arc::as_ptr).eq(deck.masters.iter().map(Arc::as_ptr)) {
                self.layouts_of = deck.masters.clone();
                self.layouts.clear();
            }
        }
        self.follow();
        cx.notify();
    }

    /// The words being written on the slide, if any are.
    fn writing(&self) -> Option<&TextSel> {
        self.state()?.selection.text.as_ref().filter(|t| !t.notes)
    }

    fn take_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.side = side;
        let focus = self.focus_handle(cx);
        window.focus(&focus, cx);
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.update(cx, |p, cx| p.close(window, cx));
    }

    /// Escape in the words of a shape in a group: the group is chosen, not
    /// the shape, which the engine would move by itself.
    fn leave_words(&mut self, cx: &mut Context<Self>) {
        let group = self.writing().map(|t| t.shape).zip(self.state()).and_then(|(id, st)| place::group_of(st, id)).map(|(g, _)| g);
        self.pending.clear();
        self.run("text.exit", json!({}), cx);
        if let Some(group) = group {
            let _ = self.session.select(|_, sel| sel.shapes = vec![group]);
        }
    }

    // -- typing ---------------------------------------------------------------------

    /// Words put in where the caret is. Letters one after another are one
    /// step to undo, and what was chosen between words is on the first.
    fn put_words(&mut self, text: &str) -> bool {
        let Some(st) = self.state() else { return false };
        let Some(before) = st.selection.text.clone() else { return false };
        let slide = st.current_slide().map(|s| s.id).unwrap_or_default();
        let goes_on = text != "\n" && self.pending.is_empty() && self.typing.as_ref().is_some_and(|(id, at, when)| *id == slide && *at == before && when.elapsed() < TYPED);
        let steps = st.history.undo.len();
        let pending = std::mem::take(&mut self.pending);
        let done = one_step(&mut self.session, "Typing", |s| {
            if s.execute("text.insert", &json!({"text": text})).is_err() {
                return false;
            }
            let after = s.active().and_then(|d| d.selection.text.clone());
            if let (false, Some(after)) = (pending.is_empty(), after) {
                let from = before.ordered().0;
                let _ = s.execute("text.select", &json!({"anchor": [from.0, from.1], "caret": [after.caret.0, after.caret.1]}));
                for (id, params) in &pending {
                    format(s, id, params);
                }
                let _ = s.execute("text.select", &json!({"anchor": [after.caret.0, after.caret.1], "caret": [after.caret.0, after.caret.1]}));
            }
            true
        });
        if let Some(st) = self.session.active_mut() {
            // The step that was there has the deck from before the first
            // letter, which is the one to go back to.
            if goes_on && steps > 0 && st.history.undo.len() == steps + 1 {
                st.history.undo.pop();
            }
            self.typing = st.selection.text.clone().map(|t| (slide, t, Instant::now()));
        }
        done
    }

    /// What an input method gives: its composing letters, which stand on
    /// the slide until it has decided, or the words it decided on. With a
    /// shape chosen and no caret, typing writes over its words.
    fn typed(&mut self, text: &str, composing: bool, cx: &mut Context<Self>) {
        self.take_back_composing();
        if text.is_empty() {
            self.after(cx);
            return;
        }
        if composing {
            if let Some(st) = self.state() {
                self.composing = Some(Before { deck: st.doc.clone(), selection: st.selection.clone(), history: st.history.clone(), text: text.to_string() });
            }
        }
        let pending = self.pending.clone();
        if self.writing().is_none() && !self.write_over() {
            self.composing = None;
            return;
        }
        self.put_words(text);
        if composing {
            // The words decided on are the ones to have it.
            self.pending = pending;
            self.typing = None;
        }
        self.after(cx);
    }

    /// The one shape chosen given a caret with its words selected.
    fn write_over(&mut self) -> bool {
        if let Some((id, at, _)) = self.cells_chosen() {
            let into = self.session.execute("text.edit", &json!({"id": id.0, "cell": [at.0, at.1]})).is_ok() && self.session.execute("text.selectAll", &json!({})).is_ok();
            let _ = self.session.select(|_, sel| sel.cells = None);
            return into;
        }
        let Some(st) = self.state() else { return false };
        let [id] = st.selection.shapes[..] else { return false };
        let Some(shape) = st.shape(id) else { return false };
        if !matches!(shape.kind, ShapeKind::Shape) || shape.is_line() {
            return false;
        }
        self.session.execute("text.edit", &json!({"id": id.0})).is_ok() && self.session.execute("text.selectAll", &json!({})).is_ok()
    }

    /// The deck as it was before what is being composed.
    fn take_back_composing(&mut self) {
        let Some(before) = self.composing.take() else { return };
        if let Some(st) = self.session.active_mut() {
            (st.doc, st.selection, st.history) = (before.deck, before.selection, before.history);
            st.revision += 1;
        }
    }

    /// What is being composed stays as it stands: something else is done.
    fn settle_composing(&mut self) {
        self.composing = None;
    }

    /// The notes' field was written in: what differs from the slide's own
    /// goes in there, so letters that were bold still are.
    fn notes_typed(&mut self, cx: &mut Context<Self>) {
        let now = self.notes.read(cx).value().to_string();
        let Some((id, was)) = self.notes_are.clone() else { return };
        if now == was {
            return;
        }
        let goes_on = self.typing.as_ref().is_some_and(|(slide, t, when)| t.notes && *slide == id && when.elapsed() < TYPED);
        let steps = self.state().map_or(0, |st| st.history.undo.len());
        one_step(&mut self.session, "Notes", |s| {
            s.edit(|doc, _| {
                if let Some(n) = doc.slide_index(id) {
                    rewrite(&mut Arc::make_mut(&mut doc.slides[n]).notes, &was, &now);
                }
                Ok(())
            })
            .is_ok()
        });
        if let Some(st) = self.session.active_mut().filter(|st| goes_on && steps > 0 && st.history.undo.len() == steps + 1) {
            st.history.undo.pop();
        }
        // The field takes back what was typed by itself, and then nothing is
        // left to save.
        if let Some(st) = self.session.active_mut().filter(|st| back_to_saved(st, id)) {
            st.doc = st.saved_doc.clone();
        }
        self.notes_are = Some((id, now));
        self.typing = Some((id, TextSel { notes: true, ..Default::default() }, Instant::now()));
        self.after(cx);
    }

    /// The notes' field has the words of the slide showing.
    fn sync_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slide) = self.state().and_then(|d| d.current_slide()) else { return };
        // A line broken in a paragraph is a line of the field.
        let now = (slide.id, slide.notes.text().replace('\u{b}', "\n"));
        if self.notes_are.as_ref() != Some(&now) {
            let text = now.1.clone();
            self.notes_are = Some(now);
            self.notes.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    // -- the clipboard ----------------------------------------------------------------

    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        let scope = if self.side == Side::List { json!({"scope": "slides"}) } else { json!({}) };
        let Some(st) = self.state() else { return };
        if self.side == Side::Stage && st.selection.shapes.is_empty() && st.selection.text.is_none() {
            return;
        }
        if self.side == Side::Stage && self.cells_chosen().is_some() {
            return self.copy_cells(cut, cx);
        }
        if st.selection.text.as_ref().is_some_and(|t| !t.is_range()) || !self.run("edit.copy", scope.clone(), cx) {
            return;
        }
        in_place(&mut self.session);
        if let Some(st) = self.session.active() {
            let looks: Vec<_> = self.session.clipboard.shapes.iter().map(|c| st.shape(c.id).and_then(|x| own_look(st, x))).collect();
            for (shape, look) in self.session.clipboard.shapes.iter_mut().zip(looks) {
                if look.is_some() {
                    shape.text = look;
                }
            }
        }
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let uid = self.state().map_or(0, |d| d.uid);
        let layouts = self.session.clipboard.slides.iter().map(|s| self.deck().and_then(|d| d.layout(s.layout)).map_or(LayoutType::TitleAndContent, |(_, l)| l.kind)).collect();
        *COPIED.lock().unwrap_or_else(|p| p.into_inner()) = Some(Copied { number: n, deck: uid, clip: self.session.clipboard.clone(), layouts });
        cx.write_to_clipboard(ClipboardItem::new_string_with_json_metadata(self.session.clipboard.plain.clone(), json!({"studio-deck": n, "pid": std::process::id()})));
        if cut {
            match self.side {
                Side::List => self.run("slide.delete", json!({}), cx),
                Side::Stage if self.writing().is_some() => self.run("text.delete", json!({}), cx),
                Side::Stage => self.run("edit.delete", json!({}), cx),
            };
        }
    }

    /// What the system holds is pasted: what was copied in a deck as it
    /// was, a picture as one, and words where the caret is or in a box of
    /// their own.
    fn paste(&mut self, plain: bool, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if self.cells_chosen().is_some() {
            self.write_over();
        }
        let mark = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::String(s) => s.metadata_json::<Value>(),
            _ => None,
        });
        let number = mark.filter(|m| m["pid"] == json!(std::process::id())).and_then(|m| m["studio-deck"].as_u64());
        let ours = COPIED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().filter(|c| Some(c.number) == number).map(|c| (c.deck, c.clip.clone(), c.layouts.clone()));
        if let Some((uid, clip, layouts)) = ours.filter(|_| !plain) {
            if self.state().is_some_and(|d| d.uid != uid) {
                if let Ok(st) = self.session.doc_mut() {
                    self.session.clipboard = moved_in(Arc::make_mut(&mut st.doc), clip, &layouts);
                }
            }
            self.run("edit.paste", json!({}), cx);
            return;
        }
        let picture = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::Image(i) => Some(i.clone()),
            _ => None,
        });
        match (picture, item.text()) {
            (Some(picture), None) => self.put_picture(&picture.bytes, "picture", cx),
            (Some(picture), Some(text)) if text.is_empty() => self.put_picture(&picture.bytes, "picture", cx),
            (_, Some(text)) if !text.is_empty() => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                self.run("edit.pasteText", json!({"text": text}), cx);
            }
            _ => {}
        }
    }

    /// A picture put on the slide, in its middle, no larger than it.
    fn put_picture(&mut self, bytes: &[u8], name: &str, cx: &mut Context<Self>) {
        let Some(size) = self.deck().map(|d| d.slide_size) else { return };
        let Some((w, h)) = crate::widgets::image_dims(bytes).or_else(|| image::load_from_memory(bytes).ok().map(|i| (i.width(), i.height()))) else {
            cx.emit(DeckEvent::Said(t("This picture could not be read.").into()));
            return;
        };
        // Three quarters of a point a pixel, as the screen has it.
        let (w, h) = (w as f64 * 0.75, h as f64 * 0.75);
        let by = (size.width * 0.8 / w).min(size.height * 0.8 / h).min(1.);
        let (w, h) = (w * by, h * by);
        let data = deckcraft_engine::cmd::base64_encode(bytes);
        self.run("insert.picture", json!({"data": data, "name": name, "rect": [(size.width - w) / 2., (size.height - h) / 2., w, h]}), cx);
    }

    /// Pictures let go on the slide, or chosen.
    pub fn put_files(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        for file in files {
            match std::fs::read(file) {
                Ok(bytes) => {
                    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.put_picture(&bytes, &name, cx)
                }
                Err(_) => cx.emit(DeckEvent::Said(t("This picture could not be read.").into())),
            }
        }
    }

    fn ask_picture(&mut self, cx: &mut Context<Self>) {
        let ask = crate::ask::pictures(true, cx);
        cx.spawn(async move |this, cx| {
            let Some(files) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.put_files(&files, cx));
        })
        .detach();
    }

    // -- the keys -----------------------------------------------------------------------

    /// A key on the slide. The engine's own keys are PowerPoint's, so what
    /// is here is what a Mac has its own way and what a press of a key
    /// would do to a slide nobody chose.
    fn stage_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let cmd = m.secondary(cx);
        let mac = cfg!(target_os = "macos");
        let named = key.chars().count() > 1 && key != "space";
        // A letter with nothing held, or with what makes another letter of
        // it, is the input method's to type. While it composes, so is
        // every key.
        if (!named && !cmd) || (self.composing.is_some() && !cmd) {
            return;
        }
        if self.cells_key(key, cmd, m.shift, cx) {
            self.caret_in_view();
            cx.stop_propagation();
            return;
        }
        let words = self.writing().is_some();
        let chosen = self.state().is_some_and(|d| !d.selection.shapes.is_empty());
        let go = |to: &str| Some(("text.move", json!({"to": to, "extend": m.shift})));
        let own: Option<(&str, Value)> = match (key, words) {
            ("left", true) if mac && cmd => self.line_end(true).map(|p| ("text.select", self.select_to(p, m.shift))).or_else(|| go("lineStart")),
            ("right", true) if mac && cmd => self.line_end(false).map(|p| ("text.select", self.select_to(p, m.shift))).or_else(|| go("lineEnd")),
            ("home", true) if !cmd => self.line_end(true).map(|p| ("text.select", self.select_to(p, m.shift))),
            ("end", true) if !cmd => self.line_end(false).map(|p| ("text.select", self.select_to(p, m.shift))),
            ("up", true) if mac && cmd => go("start"),
            ("down", true) if mac && cmd => go("end"),
            ("home", true) if cmd => go("start"),
            ("end", true) if cmd => go("end"),
            ("up" | "down", true) if !m.alt => self.line_by(key == "down").map(|p| ("text.select", self.select_to(p, m.shift))),
            ("backspace", true) if mac && cmd => {
                if self.writing().is_some_and(|t| !t.is_range()) {
                    if let Some(to) = self.line_end(true) {
                        let params = self.select_to(to, true);
                        self.run("text.select", params, cx);
                    }
                }
                Some(("text.delete", json!({"dir": "backward"})))
            }
            ("backspace" | "delete", true) if !cmd => {
                self.erase(key == "delete", m.alt || (!mac && m.control), cx);
                cx.stop_propagation();
                return;
            }
            ("enter", true) if !cmd => {
                self.put_words(if m.shift { "\u{b}" } else { "\n" });
                self.after(cx);
                cx.stop_propagation();
                return;
            }
            // With nothing chosen on the slide there is nothing to take
            // out, and the slide itself is the list's to take out.
            ("backspace" | "delete" | "enter", false) if !chosen => None,
            ("d", false) if cmd && chosen => {
                self.as_one("Duplicate", duplicate, cx);
                cx.stop_propagation();
                return;
            }
            ("a", false) if cmd => Some(("edit.selectAll", json!({}))),
            ("]", _) if cmd => Some((if m.alt { "arrange.bringToFront" } else { "arrange.bringForward" }, json!({}))),
            ("[", _) if cmd => Some((if m.alt { "arrange.sendToBack" } else { "arrange.sendBackward" }, json!({}))),
            ("z", _) if cmd => Some((if m.shift { "edit.redo" } else { "edit.undo" }, json!({}))),
            ("c", _) if cmd && !m.shift => {
                self.copy(false, cx);
                cx.stop_propagation();
                return;
            }
            ("x", _) if cmd && !m.shift => {
                self.copy(true, cx);
                cx.stop_propagation();
                return;
            }
            ("v", _) if cmd => {
                self.paste(m.shift || m.alt, cx);
                cx.stop_propagation();
                return;
            }
            ("i", _) if cmd => {
                self.toggle("format.italic", cx);
                cx.stop_propagation();
                return;
            }
            ("u", _) if cmd => {
                self.toggle("format.underline", cx);
                cx.stop_propagation();
                return;
            }
            ("x", _) if cmd && m.shift => {
                self.toggle("format.strikethrough", cx);
                cx.stop_propagation();
                return;
            }
            // Saving, finding and the window's own keys are the window's.
            (k, _) if cmd && !m.shift && !m.alt && matches!(k, "s" | "f" | "w" | "t" | "n" | "o" | "p" | "q" | "k" | "," | "m" | "h" | "0" | "-" | "=") => return,
            _ => {
                let name = match key {
                    "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "enter" | "tab" | "backspace" | "delete" | "escape" | "f2" => key,
                    k if cmd && k.len() == 1 => k,
                    _ => return,
                };
                if !words && !chosen && !cmd && name == "tab" && self.state().is_none_or(|d| d.shapes().is_empty()) {
                    return;
                }
                self.settle_composing();
                self.typing = None;
                let deck = self.deck().cloned();
                let _ = self.session.key(name, Mods { shift: m.shift, alt: m.alt, cmd });
                // A pane or a dialog of DeckCraft's own has nothing to open
                // here.
                self.session.ui_requests.clear();
                if let Some(deck) = deck.filter(|d| self.deck().is_some_and(|n| n.slides.len() > d.slides.len())) {
                    self.note_births(&deck);
                }
                self.after(cx);
                self.caret_in_view();
                cx.stop_propagation();
                return;
            }
        };
        if let Some((id, params)) = own {
            if id.starts_with("text.") {
                self.pending.clear();
            }
            self.run(id, params, cx);
            self.caret_in_view();
        }
        cx.stop_propagation();
    }

    /// Escape: out of the words, then of the shape, then of the find.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use deckcraft_engine::ToolKind;
        let typing = self.find_input.read(cx).focus_handle(cx).is_focused(window);
        if self.picker.read(cx).out().is_some() {
            self.close_picker(window, cx);
        } else if typing {
            self.find_close(window, cx);
        } else if self.notes.read(cx).focus_handle(cx).is_focused(window) {
            self.take_side(Side::Stage, window, cx);
        } else if self.session.tool.kind != ToolKind::Select || self.session.tool.dragging() {
            self.session.set_tool(ToolKind::Select);
        } else if self.composing.is_some() {
            self.take_back_composing();
        } else if self.writing().is_some() {
            self.leave_words(cx);
        } else if self.state().is_some_and(|d| !d.selection.shapes.is_empty()) {
            self.run("edit.deselect", json!({}), cx);
        } else if self.find_open {
            self.find_close(window, cx);
        }
        cx.notify();
    }

    /// Tab, which the window would take to the next of its controls.
    fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.side == Side::List {
            return self.take_side(Side::Stage, window, cx);
        }
        let keystroke = Keystroke { key: "tab".into(), modifiers: Modifiers { shift: back, ..Default::default() }, key_char: None };
        self.stage_key(&KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }, window, cx);
    }

    /// Letters taken out one after another are one step to undo.
    fn erase(&mut self, forward: bool, word: bool, cx: &mut Context<Self>) {
        self.settle_composing();
        let Some(st) = self.state() else { return };
        let (slide, before, steps) = (st.current_slide().map(|s| s.id).unwrap_or_default(), st.selection.text.clone(), st.history.undo.len());
        let goes_on = self.typing.as_ref().is_some_and(|(id, at, when)| *id == slide && Some(at) == before.as_ref() && when.elapsed() < TYPED);
        let dir = match (forward, word) {
            (false, false) => "backward",
            (false, true) => "wordBackward",
            (true, false) => "forward",
            (true, true) => "wordForward",
        };
        let _ = self.session.execute("text.delete", &json!({"dir": dir}));
        if let Some(st) = self.session.active_mut() {
            if goes_on && steps > 0 && st.history.undo.len() == steps + 1 {
                st.history.undo.pop();
            }
            self.typing = st.selection.text.clone().map(|t| (slide, t, Instant::now()));
        }
        self.after(cx);
        self.caret_in_view();
    }

    fn select_to(&self, to: At, extend: bool) -> Value {
        let from = self.writing().map_or(to, |t| if extend { t.anchor } else { to });
        json!({"anchor": [from.0, from.1], "caret": [to.0, to.1]})
    }

    /// An end of the line the caret is in, as the words are laid out.
    fn line_end(&self, start: bool) -> Option<At> {
        let t = self.writing()?;
        let (layout, _) = place::words(self.state()?, t)?;
        let (a, b) = layout.line_bounds(place::pos(t.caret));
        let to = if start { a } else { b };
        Some((to.para, to.ch))
    }

    /// The place a line up or down from the caret; from the first line the
    /// words' start, and from the last their end.
    fn line_by(&self, down: bool) -> Option<At> {
        let t = self.writing()?;
        let st = self.state()?;
        let (layout, _) = place::words(st, t)?;
        let at = place::pos(t.caret);
        let (x, top, _) = layout.caret(at)?;
        let to = layout.vertical(at, down, x);
        let moved = layout.caret(to).is_some_and(|(_, y, _)| (y - top).abs() > 0.5);
        Some(if moved {
            (to.para, to.ch)
        } else if down {
            edit::end(place::body(st, t)?)
        } else {
            (0, 0)
        })
    }

    // -- formatting ---------------------------------------------------------------------

    /// A change to the letters or the lines chosen. With the caret between
    /// words, one to the letters waits for the next words typed.
    fn format(&mut self, id: &'static str, params: Value, cx: &mut Context<Self>) {
        let letters = matches!(id, "format.bold" | "format.italic" | "format.underline" | "format.strikethrough" | "format.font" | "format.size" | "format.color");
        let waits = letters && self.state().zip(self.writing()).is_some_and(|(st, t)| !t.is_range() && place::body(st, t).is_some_and(|b| place::word_in(b, t.caret).is_none()));
        if waits {
            self.pending.retain(|(was, _)| *was != id);
            self.pending.push((id, params));
            cx.notify();
            return;
        }
        match self.cells_chosen() {
            Some(block) => self.as_one("Format", |s| cells::each(s, block, &mut |s| format(s, id, &params)), cx),
            None => self.as_one("Format", |s| format(s, id, &params), cx),
        };
    }

    fn toggle(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let look = strip::Look::of(self);
        let now = match id {
            "format.bold" => look.bold,
            "format.italic" => look.italic,
            "format.underline" => look.underline,
            _ => look.strike,
        };
        self.format(id, json!({"on": now != crate::office_ui::Lit::On}), cx);
    }

    // -- finding ------------------------------------------------------------------------

    pub fn find_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        // The words selected are the ones looked for.
        let words = self.state().zip(self.writing()).filter(|(_, t)| t.is_range()).and_then(|(st, t)| {
            let (a, b) = t.ordered();
            Some(edit::text_range(place::body(st, t)?, a, b)).filter(|w| !w.contains('\n'))
        });
        self.find_input.update(cx, |s, cx| {
            if let Some(words) = words {
                s.set_value(words, window, cx);
            }
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_run(false, window, cx);
    }

    /// A press on the Find button: the find out, or, out already, away.
    pub(crate) fn find_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open {
            self.find_close(window, cx);
        } else {
            self.find_open(window, cx);
        }
    }

    /// Whether the keyboard is in the find.
    pub(crate) fn find_held(&self, window: &Window, cx: &App) -> bool {
        self.find_input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(crate) fn finding(&self) -> bool {
        self.find_open
    }

    pub(crate) fn find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find = None;
        self.take_side(Side::Stage, window, cx);
        cx.notify();
    }

    /// The places of the words in the field, and the first at or after the
    /// slide showing, gone to where `go` says.
    fn find_run(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.find_input.read(cx).value().to_string();
        let Some(st) = self.state() else { return };
        let found = place::find(&st.doc, &words);
        let at = found.iter().position(|f| f.slide >= st.selection.slide).unwrap_or(0);
        self.find = Some(Finding { found, at, of: st.doc.clone() });
        if go {
            self.find_show(window, cx);
        }
        cx.notify();
    }

    fn find_step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        // Found again in a deck that has changed since.
        let stale = self.find.as_ref().is_none_or(|f| !self.deck().is_some_and(|d| Arc::ptr_eq(d, &f.of)));
        if stale {
            let at = self.find.as_ref().map(|f| f.at);
            self.find_run(false, window, cx);
            if let (Some(at), Some(f)) = (at, self.find.as_mut()) {
                f.at = at.min(f.found.len().saturating_sub(1));
            }
        }
        if let Some(f) = self.find.as_mut().filter(|f| !f.found.is_empty()) {
            f.at = (f.at as isize + by).rem_euclid(f.found.len() as isize) as usize;
        }
        self.find_show(window, cx);
    }

    /// The place the find is on: its slide, with its words selected. The
    /// keyboard stays in the field.
    fn find_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_ref().and_then(|f| f.found.get(f.at)).cloned() else { return };
        if self.state().is_some_and(|d| d.selection.slide != f.slide) {
            self.run("slide.go", json!({"index": f.slide}), cx);
        }
        self.list_in_view();
        match f.shape {
            Some(id) => {
                let mut params = json!({"id": id.0});
                if let Some((r, c)) = f.cell {
                    params["cell"] = json!([r, c]);
                }
                if self.state().is_some_and(|st| place::there(st, id)) && self.run("text.edit", params, cx) {
                    self.run("text.select", json!({"anchor": [f.from.0, f.from.1], "caret": [f.to.0, f.to.1]}), cx);
                }
            }
            // The notes' own field has no mark of ours: its words are
            // selected there.
            None => {
                self.sync_notes(window, cx);
                let text = self.notes.read(cx).value().to_string();
                let byte = |(line, ch): At| {
                    let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
                    start + text[start.min(text.len())..].chars().take(ch).map(char::len_utf8).sum::<usize>()
                };
                let range = byte(f.from)..byte(f.to);
                self.notes.update(cx, |s, cx| s.set_selected_range(range, cx));
            }
        }
        cx.notify();
    }

    // -- for the window -------------------------------------------------------------------

    /// The slides by their titles, for the contents.
    pub fn titles(&self) -> Vec<String> {
        self.deck().map(|d| d.slides.iter().enumerate().map(|(n, s)| match s.title().trim() {
            "" => tf("Slide {n}", &[("n", &(n + 1))]),
            words => words.split_whitespace().collect::<Vec<_>>().join(" "),
        }).collect()).unwrap_or_default()
    }

    pub fn slide(&self) -> usize {
        self.state().map_or(0, |d| d.selection.slide)
    }

    pub fn go(&mut self, n: usize, cx: &mut Context<Self>) {
        self.run("slide.go", json!({"index": n}), cx);
        self.list_in_view();
    }

    /// Words typed by a script, as an input method gives them.
    pub fn type_in(&mut self, words: &str, cx: &mut Context<Self>) {
        self.typed(words, false, cx);
    }

    /// What scrolls here and by what, for the window's router: the list by
    /// its handle, the slide and the notes by themselves.
    pub fn name_scrollers(&self, scrollers: &crate::scroll::Scrollers) {
        let nothing: crate::scroll::Wheel = Rc::new(|_, _, _| {});
        if let Some(list) = self.beside.scroller() {
            scrollers.name(&list);
        }
        scrollers.name_own_zoom(self.stage_at.clone(), nothing.clone());
        scrollers.name_own(self.notes_at.clone(), nothing);
    }

    /// A choice of one of the deck's own menus.
    pub fn menu_do(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "cut" => self.copy(true, cx),
            "copy" => self.copy(false, cx),
            "paste" => self.paste(false, cx),
            "present" => self.present(true, false, window, cx),
            "edit.duplicate" => {
                self.as_one("Duplicate", duplicate, cx);
            }
            "zoom-fit" => self.zoom_to(Fit::Page, None, cx),
            "zoom-width" => self.zoom_to(Fit::Width, None, cx),
            "zoom-whole" => self.zoom_to(Fit::Whole, None, cx),
            id if id.starts_with("zoom-") => {
                if let Ok(p) = id[5..].parse::<f32>() {
                    self.zoom_to(Fit::At(p / 100.), None, cx);
                }
            }
            "slide.hide" | "slide.duplicate" | "slide.delete" | "slide.new" | "slide.reset" => {
                self.run(what, json!({}), cx);
                self.list_in_view();
            }
            id if id.starts_with("table.") => crate::ribbon::Ribbon::command(self, id, json!({}), cx),
            id => {
                self.run(id, json!({}), cx);
            }
        }
    }
}

/// Whether one slide is the other with ids of its own.
fn alike(old: &deckcraft_model::Slide, new: &deckcraft_model::Slide) -> bool {
    fn same(a: &[Shape], b: &[Shape]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.name == y.name && x.xfrm == y.xfrm && x.text == y.text && same(x.children(), y.children()))
    }
    old.layout == new.layout && old.notes == new.notes && same(&old.shapes, &new.shapes)
}

/// What was copied in another deck, with its pictures and its layouts
/// this deck's: an id there is something else here. Nothing of the deck is
/// changed but the next id it gives.
fn moved_in(deck: &mut Presentation, mut clip: Clipboard, layouts: &[LayoutType]) -> Clipboard {
    let mut ids = HashMap::new();
    for item in &mut clip.media {
        let new = deckcraft_model::MediaId(deck.alloc_id());
        ids.insert(item.id, new);
        item.id = new;
    }
    let turn = |shapes: &mut Vec<Shape>| each_media(shapes, &mut |id| *id = ids.get(id).copied().unwrap_or(*id));
    turn(&mut clip.shapes);
    // The layout of the same kind here, or the one for a title and words.
    let own = |kind: LayoutType| deck.masters.first().and_then(|m| [kind, LayoutType::TitleAndContent].iter().find_map(|k| m.layouts.iter().find(|l| l.kind == *k)).or(m.layouts.first())).map(|l| l.id);
    for (n, slide) in clip.slides.iter_mut().enumerate() {
        turn(&mut slide.shapes);
        if let Some(Background::Fill { fill: Fill::Picture(p) }) = &mut slide.background {
            p.media = ids.get(&p.media).copied().unwrap_or(p.media);
        }
        slide.layout = own(layouts.get(n).copied().unwrap_or(LayoutType::TitleAndContent)).unwrap_or_default();
    }
    clip
}

/// A placeholder with the look and the place it takes from its layout as
/// its own: a copy of it is a plain shape, and looked like another thing.
fn own_look(st: &DocState, shape: &Shape) -> Option<deckcraft_model::TextBody> {
    use deckcraft_model::resolve::{self, Ctx};
    shape.ph.as_ref()?;
    let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
    let mut body = shape.text.clone()?;
    body.body = resolve::body(&ctx, shape);
    for p in &mut body.paragraphs {
        let was = p.clone();
        p.props = resolve::para(&ctx, shape, &was);
        for run in &mut p.runs {
            run.props = resolve::run(&ctx, shape, &was, &run.props);
        }
        p.end_props = resolve::run(&ctx, shape, &was, &was.end_props);
    }
    Some(body)
}

/// The shapes chosen copied beside themselves, each as it looks.
fn duplicate(s: &mut Session) -> bool {
    let Ok(st) = s.doc() else { return false };
    // The engine makes its copies in the order the shapes stand.
    let from: Vec<Shape> = st.shapes().iter().filter(|x| st.selection.shapes.contains(&x.id)).cloned().collect();
    let looks: Vec<_> = from.iter().map(|x| own_look(st, x)).collect();
    if s.execute("edit.duplicate", &json!({})).is_err() {
        return false;
    }
    let done = wear(s, &looks);
    tie_new(s, &from);
    done
}

/// The shapes chosen given the looks that are theirs, in order.
fn wear(s: &mut Session, looks: &[Option<deckcraft_model::TextBody>]) -> bool {
    s.edit(|doc, sel| {
        let ids = sel.shapes.clone();
        if let Some(list) = deckcraft_engine::shapes_mut(doc, sel) {
            for (id, look) in ids.iter().zip(looks) {
                if let (Some(look), Some(shape)) = (look, deckcraft_model::find_shape_mut(list, *id)) {
                    shape.text = Some(look.clone());
                }
            }
        }
        Ok(())
    })
    .is_ok()
}

/// What was copied put in the order it stands in the deck, whatever order it
/// was chosen in, with every picture it names beside it: the engine gathers
/// those of the shapes alone, and a slide's background and a cell have them
/// too.
fn in_place(s: &mut Session) {
    let mut clip = std::mem::take(&mut s.clipboard);
    if let Some(st) = s.active() {
        clip.slides.sort_by_key(|x| st.doc.slide_index(x.id));
        clip.shapes.sort_by_key(|x| st.shapes().iter().position(|s| s.id == x.id));
        let mut named = Vec::new();
        each_media(&mut clip.shapes, &mut |id| named.push(*id));
        for slide in &mut clip.slides {
            each_media(&mut slide.shapes, &mut |id| named.push(*id));
            if let Some(Background::Fill { fill: Fill::Picture(p) }) = &slide.background {
                named.push(p.media);
            }
        }
        clip.media = st.doc.media.iter().filter(|m| named.contains(&m.id)).cloned().collect();
    }
    s.clipboard = clip;
}

/// Shapes and their copies, one beside the other: which id became which.
fn became(old: &[Shape], new: &[Shape]) -> HashMap<ShapeId, ShapeId> {
    let ids = |list: &[Shape]| {
        let mut out = Vec::new();
        deckcraft_model::walk(list, &mut |s, _| out.push(s.id));
        out
    };
    ids(old).into_iter().zip(ids(new)).collect()
}

/// Copies of lines tied to shapes tied to the copies of those: the engine
/// ties them to the first ones, or to nothing where those are not on the
/// slide, and draws them there. `off` is how far shapes copied on their own
/// stand from the first ones; a line whose shape was not copied with it is
/// let go of then.
fn tie(new: &mut [Shape], old: &[Shape], now: &HashMap<ShapeId, ShapeId>, off: Option<(f64, f64)>) {
    for (s, was) in new.iter_mut().zip(old) {
        match (&mut s.kind, &was.kind) {
            (ShapeKind::Connector { start, end }, ShapeKind::Connector { start: a, end: b }) => {
                for (tied, was) in [(start, a), (end, b)] {
                    *tied = was.and_then(|(id, at)| match now.get(&id) {
                        Some(id) => Some((*id, at)),
                        None if off.is_some() => None,
                        None => Some((id, at)),
                    });
                }
                s.xfrm = was.xfrm.map(|mut x| {
                    let (dx, dy) = off.unwrap_or_default();
                    (x.x, x.y) = (x.x + dx, x.y + dy);
                    x
                });
            }
            (ShapeKind::Group { children, .. }, ShapeKind::Group { children: was, .. }) => tie(children, was, now, off.map(|_| (0., 0.))),
            _ => {}
        }
    }
}

/// One of the engine's commands with what it leaves undone. A copy has its
/// lines and its animations on its own shapes, and a chart that was changed
/// keeps the looks its file gives it.
fn tended(s: &mut Session, id: &str, params: &Value) -> Result<(), String> {
    let st = s.active().ok_or("no deck")?;
    let was = st.doc.clone();
    let charts: Vec<ShapeId> = if id.starts_with("chart.") { st.selection.text.as_ref().map(|t| vec![t.shape]).unwrap_or_else(|| st.selection.shapes.clone()) } else { Vec::new() };
    let (at, writing) = (st.selection.slide, st.selection.text.is_some());
    let mut copied: Vec<SlideId> = st.selection.slides.clone();
    if copied.is_empty() {
        copied.extend(st.current_slide().map(|s| s.id));
    }
    copied.sort_by_key(|id| was.slide_index(*id));
    let clip = (id == "edit.paste" && !writing).then(|| (s.clipboard.slides.clone(), s.clipboard.shapes.clone()));
    s.execute(id, params).map_err(|e| e.to_string())?;
    let Ok(st) = s.doc_mut() else { return Ok(()) };
    let new = st.selection.clone();
    let deck = Arc::make_mut(&mut st.doc);
    if !charts.is_empty() {
        let bare = params["dataLabels"] == json!(false);
        let Some(slide) = deck.slides.get_mut(at) else { return Ok(()) };
        for shape in charts {
            let old = was.slides.get(at).and_then(|s| deckcraft_model::find_shape(&s.shapes, shape)).map(|s| &s.kind);
            if let (Some(ShapeKind::Chart(old)), Some(ShapeKind::Chart(now))) = (old, deckcraft_model::find_shape_mut(&mut Arc::make_mut(slide).shapes, shape).map(|s| &mut s.kind)) {
                if bare {
                    now.series.iter_mut().filter(|s| s.data_labels == Some(true)).for_each(|s| s.data_labels = None);
                }
                now.raw = old.raw.as_ref().and_then(|raw| chart::patched(raw, old, now).or_else(|| Some(raw.clone())));
            }
        }
        return Ok(());
    }
    let from: Vec<Arc<deckcraft_model::Slide>> = match &clip {
        Some((slides, _)) => slides.iter().cloned().map(Arc::new).collect(),
        None if id == "slide.duplicate" => copied.iter().filter_map(|id| was.slides.iter().find(|s| s.id == *id).cloned()).collect(),
        None => Vec::new(),
    };
    for (old, id) in from.iter().zip(&new.slides) {
        let Some(slide) = deck.slides.iter_mut().find(|s| s.id == *id && was.slide(*id).is_none()) else { continue };
        let slide = Arc::make_mut(slide);
        let now = became(&old.shapes, &slide.shapes);
        tie(&mut slide.shapes, &old.shapes, &now, None);
        for a in &mut slide.animations {
            a.shape = now.get(&a.shape).copied().unwrap_or(a.shape);
            a.trigger = a.trigger.map(|t| now.get(&t).copied().unwrap_or(t));
        }
    }
    if let Some((_, shapes)) = clip.filter(|(slides, shapes)| slides.is_empty() && !shapes.is_empty()) {
        tie_new(s, &shapes);
    }
    Ok(())
}

/// The shapes chosen are copies of these: their lines are tied to one
/// another.
fn tie_new(s: &mut Session, from: &[Shape]) {
    let step = s.prefs.duplicate_offset;
    let _ = s.edit(|deck, sel| {
        let Some(list) = deckcraft_engine::shapes_mut(deck, sel) else { return Ok(()) };
        let at: Vec<usize> = sel.shapes.iter().filter_map(|id| list.iter().position(|s| s.id == *id)).collect();
        let mut new: Vec<Shape> = at.iter().map(|i| list[*i].clone()).collect();
        if new.len() != from.len() || !new.iter().any(|s| matches!(s.kind, ShapeKind::Connector { .. } | ShapeKind::Group { .. })) {
            return Ok(());
        }
        let off = new.iter().zip(from).filter(|(s, _)| !matches!(s.kind, ShapeKind::Connector { .. })).find_map(|(s, was)| Some((s.xfrm?.x - was.xfrm?.x, s.xfrm?.y - was.xfrm?.y))).unwrap_or((step, step));
        let now = became(from, &new);
        tie(&mut new, from, &now, Some(off));
        for (i, shape) in at.into_iter().zip(new) {
            list[i] = shape;
        }
        Ok(())
    });
}

/// Whether the deck is again what the file has, once one slide is.
fn back_to_saved(st: &DocState, id: SlideId) -> bool {
    let (a, b) = (&st.doc, &st.saved_doc);
    a.slides.len() == b.slides.len()
        && a.slides.iter().zip(&b.slides).all(|(x, y)| Arc::ptr_eq(x, y) || (x.id == id && x == y))
        && a.masters.len() == b.masters.len()
        && a.masters.iter().zip(&b.masters).all(|(x, y)| Arc::ptr_eq(x, y))
        && (a.slide_size, a.sections == b.sections, &a.show) == (b.slide_size, true, &b.show)
}

/// Every picture, video and sound shapes name.
fn each_media(shapes: &mut [Shape], f: &mut dyn FnMut(&mut deckcraft_model::MediaId)) {
    for s in shapes {
        match &mut s.kind {
            ShapeKind::Picture { fill } => f(&mut fill.media),
            ShapeKind::Media(m) => {
                f(&mut m.media);
                if let Some(p) = m.poster.as_mut() {
                    f(p);
                }
            }
            ShapeKind::Group { children, .. } => each_media(children, f),
            ShapeKind::Table(table) => {
                for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    if let Some(Fill::Picture(p)) = &mut cell.fill {
                        f(&mut p.media);
                    }
                }
            }
            _ => {}
        }
        if let Some(Fill::Picture(p)) = &mut s.fill {
            f(&mut p.media);
        }
    }
}

/// Runs `f` with everything it does to the deck one step to undo.
fn one_step(s: &mut Session, label: &str, f: impl FnOnce(&mut Session) -> bool) -> bool {
    let Ok(st) = s.doc() else { return false };
    let (deck, selection, history) = (st.doc.clone(), st.selection.clone(), st.history.clone());
    let done = f(s);
    if let Ok(st) = s.doc_mut() {
        let changed = !Arc::ptr_eq(&st.doc, &deck);
        st.history = history;
        if changed {
            st.history.undo.push(HistoryEntry { label: label.into(), doc: deck, selection });
            if st.history.undo.len() > st.history.limit.max(1) {
                st.history.undo.remove(0);
            }
            st.history.redo.clear();
        }
    }
    done
}

/// One change of formatting. A family with Chinese, Japanese or Korean
/// letters is those letters' too; the engine sets a run's Latin letters
/// alone.
fn format(s: &mut Session, id: &str, params: &Value) -> bool {
    if id != "format.font" {
        return s.execute(id, params).is_ok();
    }
    let Some(family) = params["family"].as_str().map(str::to_string) else { return false };
    let theirs = match family.strip_prefix('+') {
        Some(theme) => Some(format!("+{}-ea", theme.split('-').next().unwrap_or("mn"))),
        None => deckcraft_fonts::FontDb::global().face(&family, "Regular").covers('中').then(|| family.clone()),
    };
    place::format_letters(s, &move |r| {
        r.font = Some(family.clone());
        if let Some(theirs) = &theirs {
            r.font_ea = Some(theirs.clone());
        }
    })
}

/// The one stretch in which two texts differ, put right in a slide's
/// notes, with what was written there as it was.
fn rewrite(body: &mut deckcraft_model::TextBody, was: &str, now: &str) {
    let (a, b): (Vec<char>, Vec<char>) = (was.chars().collect(), now.chars().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    // A place in the field as one in the notes: a broken line there is a
    // letter of its paragraph.
    let own: Vec<char> = body.text().chars().collect();
    let at = |n: usize| {
        let before = &own[..n.min(own.len())];
        let line = before.iter().filter(|c| **c == '\n').count();
        (line, before.len() - before.iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1))
    };
    let from = edit::delete(body, at(head), at(a.len() - tail));
    let put: String = b[head..b.len() - tail].iter().collect();
    if !put.is_empty() {
        edit::insert(body, from, &put, None);
    }
}

/// A deck as a file of this extension has it: over the file it was read from,
/// whose parts the engine does not know stay, or whole where there is none.
fn file_of(mut deck: Arc<Presentation>, base: Option<&keep::Base>, born: &keep::Born, masters: &[Arc<Master>], ext: &str) -> Result<(Vec<u8>, Option<keep::Base>), String> {
    if let Some(base) = base {
        return base.write(&deck, born, ext).map(|(bytes, base)| (bytes, Some(base)));
    }
    let slides = deck.slides.iter().map(|s| Arc::new(keep::fitted(&deck, s, None))).collect();
    Arc::make_mut(&mut deck).slides = slides;
    let deck = undressed(&deck, masters);
    let bytes = deckcraft_pptx::export(&deck).map_err(|e| e.to_string())?;
    let base = keep::Base::of(Arc::new(bytes.clone()), &deck);
    Ok((bytes, base))
}

/// The deck with the scripts' faces its themes have in the file: the ones
/// it is drawn in (`faces.rs`) are this machine's.
fn undressed(deck: &Presentation, own: &[Arc<Master>]) -> Presentation {
    let mut deck = deck.clone();
    for (master, own) in deck.masters.iter_mut().zip(own) {
        let (fonts, own) = (&mut Arc::make_mut(master).theme.fonts, &own.theme.fonts);
        for (set, own) in [(&mut fonts.major, &own.major), (&mut fonts.minor, &own.minor)] {
            (set.scripts, set.ea) = (own.scripts.clone(), own.ea.clone());
        }
    }
    deck
}

/// A file's bytes written beside it and then put in its place, so a write
/// cut short leaves the one there was. Where nothing may be made beside
/// it, it is written over.
fn put_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let beside = path.with_file_name(format!(".{name}.{}.saving", std::process::id()));
    let wrote = std::fs::File::create(&beside).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    let put = wrote.and_then(|_| {
        // It keeps who may read it; a link keeps what it points at.
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        if let Ok(meta) = std::fs::metadata(path) {
            std::fs::set_permissions(&beside, meta.permissions())?;
        }
        std::fs::rename(&beside, path)
    });
    if put.is_err() {
        let _ = std::fs::remove_file(&beside);
        return std::fs::write(path, bytes);
    }
    Ok(())
}

impl Render for DeckPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Faces that came since are what its slides are drawn in now.
        if std::mem::replace(&mut self.faces, crate::office_faces::arrivals()) != crate::office_faces::arrivals() {
            self.shots.let_go(cx);
        }
        self.sync_notes(window, cx);
        self.proof_sync(cx);
        if self.focus.is_focused(window) {
            self.side = Side::Stage;
        } else if self.list_focus.is_focused(window) {
            self.side = Side::List;
        }
        let (w, h) = self.room;
        self.beside.step(w);
        let notes_h = self.notes_tall();
        let stage = self.stage_room();
        let list = self.render_beside(h, window, cx);
        let slide = self.render_stage(stage, window, cx);
        let find = self.render_find(cx);
        let shown = more::notes_shown();
        if shown > 0. && shown < 1. {
            window.request_animation_frame();
        }
        let notes = (shown > 0.).then(|| self.render_notes(notes_h, cx));
        h_flex()
            .id("deck-pane")
            .key_context(DECK_CONTEXT)
            .size_full()
            .items_start()
            .on_action(cx.listener(|this, _: &Bold, _, cx| this.toggle("format.bold", cx)))
            .on_action(cx.listener(|this, _: &AlignLeft, _, cx| this.format("format.alignLeft", json!({}), cx)))
            .on_action(cx.listener(|this, _: &AlignCenter, _, cx| this.format("format.alignCenter", json!({}), cx)))
            .on_action(cx.listener(|this, _: &AlignRight, _, cx| this.format("format.alignRight", json!({}), cx)))
            .on_action(cx.listener(|this, _: &Leave, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &NextThing, window, cx| this.tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousThing, window, cx| this.tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &Present, window, cx| this.present(false, false, window, cx)))
            .on_action(cx.listener(|this, _: &PresentHere, window, cx| this.present(true, false, window, cx)))
            .on_action(cx.listener(|this, _: &PresentBoth, window, cx| this.present(true, true, window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.find_step(1, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| this.find_step(-1, window, cx)))
            .children(list)
            .child(
                v_flex()
                    .w(px(stage.0))
                    .h(px(h))
                    .child(div().relative().w_full().h(px(stage.1)).child(slide).children(find))
                    .children(notes),
            )
    }
}

impl DeckPane {
    /// The slide's notes, in a field of their own whose edge is dragged.
    fn render_notes(&mut self, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (at, this) = (self.notes_at.clone(), cx.entity());
        let asked = {
            let me = cx.entity().downgrade();
            move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                let me = me.clone();
                // Asked from inside the field's own update.
                window.defer(cx, move |window, cx| {
                    let _ = me.update(cx, |this, cx| this.notes_menu(at, window, cx));
                });
            }
        };
        let pulling = self.notes_pull.is_some();
        div()
            .id("deck-notes")
            .relative()
            .w_full()
            .h(px(h))
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .child(
                canvas(
                    move |b, _, _| at.set(b),
                    move |_, _, window, _| {
                        if !pulling {
                            return;
                        }
                        let (mover, upper) = (this.clone(), this.clone());
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                mover.update(cx, |this, cx| {
                                    if let Some((from, was)) = this.notes_pull {
                                        this.notes_h = (was + f32::from(from - e.position.y)).clamp(NOTES.0, NOTES.2.min((this.room.1 * 0.5).max(NOTES.0)));
                                        cx.notify();
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                upper.update(cx, |this, cx| {
                                    this.notes_pull = None;
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(div().size_full().px(px(14.)).py(px(7.)).text_size(px(13.)).child(gpui_component::input::Textarea::new(&self.notes).appearance(false).bordered(false).h(relative(1.)).on_secondary_click(asked)))
            .child(
                div().id("deck-notes-edge").absolute().top(px(-3.)).left_0().right_0().h(px(7.)).pointer(Cursor::RowHeight).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.notes_pull = Some((e.position.y, this.notes_h));
                        cx.notify();
                    }),
                ),
            )
            .into_any_element()
    }

}

/// A `phrase` for each of the menus' words, so every one is in the list of
/// words.
pub(crate) const MENU_WORDS: &[(&str, &str, &str)] = &[
    ("cut", "icons/scissors.svg", phrase("Cut")),
    ("copy", "icons/copy.svg", phrase("Copy")),
    ("paste", "icons/clipboard.svg", phrase("Paste")),
    ("slide.new", "icons/slide-plus.svg", phrase("New Slide")),
    ("slide.duplicate", "icons/copy-plus.svg", phrase("Duplicate Slide")),
    ("slide.hide", "icons/eye-off.svg", phrase("Hide or Show Slide")),
    ("slide.reset", "icons/refresh.svg", phrase("Reset Slide")),
    ("slide.delete", "icons/trash.svg", phrase("Delete Slide")),
    ("present", "icons/player-skip-forward.svg", phrase("Present from This Slide")),
    ("edit.duplicate", "icons/copy-plus.svg", phrase("Duplicate")),
    ("arrange.bringToFront", "icons/bring-front.svg", phrase("Bring to Front")),
    ("arrange.bringForward", "icons/arrow-up.svg", phrase("Bring Forward")),
    ("arrange.sendBackward", "icons/arrow-down.svg", phrase("Send Backward")),
    ("arrange.sendToBack", "icons/send-back.svg", phrase("Send to Back")),
    ("arrange.group", "icons/group.svg", phrase("Group")),
    ("arrange.ungroup", "icons/ungroup.svg", phrase("Ungroup")),
    ("table.merge", "icons/merge-cells.svg", phrase("Merge Cells")),
    ("table.insertRowAbove", "icons/row-insert-top.svg", phrase("Insert Row Above")),
    ("table.insertRowBelow", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
    ("table.insertColumnLeft", "icons/column-insert-left.svg", phrase("Insert Column Left")),
    ("table.insertColumnRight", "icons/column-insert-right.svg", phrase("Insert Column Right")),
    ("table.deleteRow", "icons/row-remove.svg", phrase("Delete Row")),
    ("table.deleteColumn", "icons/column-remove.svg", phrase("Delete Column")),
    ("edit.delete", "icons/trash.svg", phrase("Delete")),
];

pub(crate) fn menu_icon(what: &str) -> &'static str {
    MENU_WORDS.iter().find(|(id, ..)| *id == what).map_or("", |(_, icon, _)| icon)
}

/// Lines of a menu by their commands, an empty one a rule.
fn menu_of(ids: &[&'static str]) -> Vec<(&'static str, MenuDo)> {
    ids.iter()
        .map(|id| match MENU_WORDS.iter().find(|(what, ..)| what == id) {
            Some((_, _, words)) => (t(words), MenuDo::Deck(id)),
            None => ("", MenuDo::Rule),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{back_to_saved, duplicate, edit, in_place, moved_in, one_step, put_file, rewrite, tended, Duration, Saving, Session};
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn notes_change_where_they_were_written_and_keep_the_rest() {
        let mut body = deckcraft_model::TextBody::from_text("one two\nthree");
        edit::format(&mut body, (0, 0), (0, 3), &|r| r.bold = Some(true));
        rewrite(&mut body, "one two\nthree", "one 2 two\nthree\nfour");
        assert_eq!(body.text(), "one 2 two\nthree\nfour");
        assert_eq!(edit::props_at(&body, (0, 2)).bold, Some(true));
        assert_ne!(edit::props_at(&body, (0, 7)).bold, Some(true));
        rewrite(&mut body, "one 2 two\nthree\nfour", "");
        assert_eq!(body.text(), "");
    }

    #[test]
    fn many_commands_are_one_step() {
        let mut s = Session::with_new();
        let was = s.doc().unwrap().doc.clone();
        assert!(one_step(&mut s, "x", |s| s.execute("slide.new", &json!({})).is_ok() && s.execute("slide.new", &json!({})).is_ok()));
        assert_eq!(s.doc().unwrap().doc.slides.len(), 3);
        s.execute("edit.undo", &json!({})).unwrap();
        assert!(Arc::ptr_eq(&s.doc().unwrap().doc, &was));
        one_step(&mut s, "x", |s| s.execute("slide.go", &json!({"index": 0})).is_ok());
        assert!(s.doc().unwrap().history.undo.is_empty() && !s.doc().unwrap().history.redo.is_empty());
    }

    #[test]
    fn a_copy_of_a_title_looks_as_the_title_does() {
        let mut s = Session::with_new();
        let id = s.doc().unwrap().doc.slides[0].shapes[0].id.0;
        s.execute("text.set", &json!({"id": id, "text": "标题"})).unwrap();
        s.execute("edit.select", &json!({"ids": [id]})).unwrap();
        let size = |s: &Session| super::strip::Look::at(s.doc().unwrap(), &[]);
        let was = size(&s);
        assert!(duplicate(&mut s));
        assert_ne!(s.doc().unwrap().selection.shapes[0].0, id);
        let now = size(&s);
        assert_eq!((now.size, now.align, now.font), (was.size, was.align, was.font));
        assert!(was.size.unwrap() > 30.);
    }

    #[test]
    fn a_picture_from_another_deck_is_not_taken_for_one_here() {
        let png = |c: u8| {
            let mut out = Vec::new();
            image::RgbaImage::from_pixel(2, 2, image::Rgba([c, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
            deckcraft_engine::cmd::base64_encode(&out)
        };
        let (mut a, mut b) = (Session::with_new(), Session::with_new());
        a.execute("insert.picture", &json!({"data": png(1)})).unwrap();
        b.execute("insert.picture", &json!({"data": png(2)})).unwrap();
        a.execute("edit.copy", &json!({})).unwrap();
        let clip = a.clipboard.clone();
        let data = clip.media[0].data.clone();
        b.clipboard = moved_in(Arc::make_mut(&mut b.doc_mut().unwrap().doc), clip, &[super::LayoutType::Title]);
        b.execute("edit.paste", &json!({})).unwrap();
        let st = b.doc().unwrap();
        let deckcraft_model::ShapeKind::Picture { fill } = &st.selected_shapes()[0].kind else { panic!() };
        assert_eq!(st.doc.media(fill.media).unwrap().data, data);
    }

    #[test]
    fn slides_and_shapes_are_copied_in_the_order_they_stand() {
        let mut s = Session::with_new();
        for t in ["b", "c"] {
            s.execute("slide.new", &json!({"title": t, "layout": "titleOnly"})).unwrap();
        }
        s.execute("slide.selectSlides", &json!({"indices": [2, 1, 0]})).unwrap();
        s.execute("edit.copy", &json!({"scope": "slides"})).unwrap();
        in_place(&mut s);
        assert_eq!(s.clipboard.slides.iter().map(|x| x.title()).collect::<Vec<_>>(), ["", "b", "c"]);
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        let ids: Vec<u64> = (0..3).map(|n| s.execute("shape.insert", &json!({"preset": "rect", "rect": [n * 10, 0, 50, 50]})).unwrap()["id"].as_u64().unwrap()).collect();
        s.execute("edit.select", &json!({"ids": [ids[2], ids[0], ids[1]]})).unwrap();
        s.execute("edit.copy", &json!({})).unwrap();
        in_place(&mut s);
        assert_eq!(s.clipboard.shapes.iter().map(|x| x.id.0 as u64).collect::<Vec<_>>(), ids);
    }

    #[test]
    fn a_background_goes_with_its_slide_to_another_deck() {
        let png = |c: u8| {
            let mut out = Vec::new();
            image::RgbaImage::from_pixel(2, 2, image::Rgba([c, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
            deckcraft_engine::cmd::base64_encode(&out)
        };
        let (mut a, mut b) = (Session::with_new(), Session::with_new());
        a.execute("design.background", &json!({"picture": png(1)})).unwrap();
        b.execute("insert.picture", &json!({"data": png(2)})).unwrap();
        a.execute("edit.copy", &json!({"scope": "slides"})).unwrap();
        in_place(&mut a);
        let clip = a.clipboard.clone();
        let data = clip.media[0].data.clone();
        b.clipboard = moved_in(Arc::make_mut(&mut b.doc_mut().unwrap().doc), clip, &[super::LayoutType::Title]);
        b.execute("edit.deselect", &json!({})).unwrap();
        tended(&mut b, "edit.paste", &json!({})).unwrap();
        let st = b.doc().unwrap();
        let Some(super::Background::Fill { fill: super::Fill::Picture(p) }) = &st.current_slide().unwrap().background else { panic!() };
        assert_eq!(st.doc.media(p.media).unwrap().data, data);
        assert_eq!(st.doc.layout(st.current_slide().unwrap().layout).unwrap().1.kind, super::LayoutType::Title);
    }

    #[test]
    fn a_copy_has_its_lines_and_its_animations_on_its_own_shapes() {
        let mut s = Session::with_new();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap();
        let a = run("shape.insert", json!({"preset": "rect", "rect": [10, 10, 50, 50]}))["id"].as_u64().unwrap() as u32;
        let b = run("shape.insert", json!({"preset": "rect", "rect": [200, 10, 50, 50]}))["id"].as_u64().unwrap() as u32;
        run("animation.set", json!({"effect": "fade", "class": "entr"}));
        let line = super::Shape {
            id: super::ShapeId(900),
            kind: super::ShapeKind::Connector { start: Some((super::ShapeId(a), 3)), end: Some((super::ShapeId(b), 1)) },
            xfrm: s.doc().unwrap().shape(super::ShapeId(a)).unwrap().xfrm,
            ..Default::default()
        };
        s.edit(|doc, sel| {
            deckcraft_engine::shapes_mut(doc, sel).unwrap().push(line.clone());
            Ok(())
        })
        .unwrap();
        // What each line of the slide showing is tied to, all of it on the
        // slide, as its animations are.
        let whole = |s: &Session| {
            let slide = s.doc().unwrap().current_slide().unwrap().clone();
            let here = |id: super::ShapeId| slide.shapes.iter().any(|x| x.id == id);
            let tied = slide.shapes.iter().filter_map(|x| if let super::ShapeKind::Connector { start, end } = &x.kind { Some((start.unwrap().0, end.unwrap().0)) } else { None }).collect::<Vec<_>>();
            assert!(tied.iter().all(|(a, b)| here(*a) && here(*b)));
            assert!( slide.animations.iter().all(|a| here(a.shape)) && !slide.animations.is_empty());
            tied
        };
        tended(&mut s, "slide.duplicate", &json!({})).unwrap();
        assert_ne!(whole(&s)[0], (super::ShapeId(a), super::ShapeId(b)));
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        s.execute("edit.copy", &json!({"scope": "slides"})).unwrap();
        tended(&mut s, "edit.paste", &json!({})).unwrap();
        assert_ne!(whole(&s)[0], (super::ShapeId(a), super::ShapeId(b)));
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        s.execute("edit.select", &json!({"ids": [a, b, 900]})).unwrap();
        s.execute("edit.copy", &json!({})).unwrap();
        assert!(duplicate(&mut s));
        let new = s.doc().unwrap().selection.shapes.clone();
        assert_eq!(whole(&s)[1], (new[0], new[1]));
        tended(&mut s, "edit.paste", &json!({})).unwrap();
        let new = s.doc().unwrap().selection.shapes.clone();
        assert_eq!(whole(&s)[2], (new[0], new[1]));
    }

    #[test]
    fn notes_typed_and_taken_back_leave_nothing_to_save() {
        let mut s = Session::with_new();
        s.execute("slide.notes", &json!({"text": "one two"})).unwrap();
        let id = s.doc().unwrap().doc.slides[0].id;
        let saved = s.doc().unwrap().doc.clone();
        s.doc_mut().unwrap().saved_doc = saved;
        let mut typed = |was: &str, now: &str| {
            s.edit(|doc, _| {
                rewrite(&mut Arc::make_mut(&mut doc.slides[0]).notes, was, now);
                Ok(())
            })
            .unwrap();
            back_to_saved(s.doc().unwrap(), id)
        };
        assert!(!typed("one two", "one twoxy"));
        assert!(typed("one twoxy", "one two"));
    }

    #[test]
    fn a_save_is_waited_for_and_no_longer_than_said() {
        let saving = Saving { serial: 1, deck: Arc::new(Session::with_new().doc().unwrap().doc.as_ref().clone()), to: "a.pptx".into(), done: Default::default() };
        assert!(saving.wait(Duration::from_millis(5)).is_none());
        let slot = saving.done.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            *slot.0.lock().unwrap() = Some(Err("full".into()));
            slot.1.notify_all();
        });
        assert_eq!(saving.wait(Duration::from_secs(20)).unwrap().err().as_deref(), Some("full"));
        writer.join().unwrap();
    }

    #[test]
    fn a_file_is_put_in_the_place_of_the_one_there() {
        let dir = std::env::temp_dir().join(format!("file-view-deck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.pptx");
        std::fs::write(&path, b"old").unwrap();
        put_file(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
