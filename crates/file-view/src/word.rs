//! A Word document in the file's pane, to read and to write in: the
//! pages as Word lays them out, a caret, a selection, typing, and a strip
//! of what is done to text and paragraphs most.
//!
//! All of it is WordCraft's (storytold/wordcraft): its engine holds the
//! document, the selection and the undo history, and every change here
//! is one of the engine's commands run by its id, the same commands its
//! own window runs. Its layout says where the caret and the selection
//! are, and its renderer draws a page. What is ours is the pane: which
//! pages are drawn, the pointer and the keys, and the strip.
//!
//! A page is a picture, drawn on the main thread when it is in view and
//! the document or the width has changed, and handed to the toolkit as
//! pixels, so the page that was there shows until the new one does. The
//! caret and the selection are drawn over it and are not part of it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::*;
use cursors::{Cursor, Pointer as _};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use serde_json::{json, Value};
use hand::Unit;
use patch::Drawn;
use wordcraft_doc::Pos;
use wordcraft_engine::{EditSnapshot, Session};
use wordcraft_layout::DocLayout;

use crate::i18n::{phrase, t, tf};
use crate::magnet::Magnet;
use crate::menu::Menus;
use crate::office_ui::{Picked, Picker};
use crate::size::{self, Fit};

mod ask;
mod cells;
mod clip;
mod comments;
mod emoji;
mod find;
mod hand;
mod keys;
mod kept;
mod left;
mod maths;
mod menus;
mod more;
mod parts;
mod patch;
mod proof;
mod rich;
mod ruler;
mod side;
mod strip;
mod tools;

pub use rich::copied_elsewhere;

actions!(word, [Bold, AlignLeft, AlignCenter, AlignRight, Leave, NextField, LastField, FindNext, FindPrevious, PastePlain]);

/// The key context of a document being written in. The keys bound in it
/// are the ones the window binds to something else.
pub const WORD_CONTEXT: &str = "WordEdit";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-b", Bold, Some(WORD_CONTEXT)),
        KeyBinding::new("secondary-l", AlignLeft, Some(WORD_CONTEXT)),
        KeyBinding::new("secondary-e", AlignCenter, Some(WORD_CONTEXT)),
        KeyBinding::new("secondary-r", AlignRight, Some(WORD_CONTEXT)),
        // The window has Escape for itself, and a key that is bound
        // reaches no `on_key_down`.
        KeyBinding::new("escape", Leave, Some(WORD_CONTEXT)),
        // The toolkit has Tab for the next thing with the keyboard.
        KeyBinding::new("tab", NextField, Some(WORD_CONTEXT)),
        KeyBinding::new("shift-tab", LastField, Some(WORD_CONTEXT)),
        // The pane round this one has these two for its own find.
        KeyBinding::new("secondary-g", FindNext, Some(WORD_CONTEXT)),
        KeyBinding::new("secondary-shift-g", FindPrevious, Some(WORD_CONTEXT)),
        // The window has the first for a file's raw text, which a document has none of. The second is Word's own.
        KeyBinding::new("secondary-shift-v", PastePlain, Some(WORD_CONTEXT)),
        KeyBinding::new("secondary-alt-shift-v", PastePlain, Some(WORD_CONTEXT)),
        // As the page's box says it.
        KeyBinding::new("secondary-alt-g", crate::reader::GoToPage, Some(WORD_CONTEXT)),
    ]);
}

/// Whether a file of this extension (lowercase) opens here, and whether
/// what is written in it can be saved back: WordCraft reads the binary
/// `.doc` and does not write it, so that is saved as a `.docx`. A `.dot` is
/// Word's when its bytes are, and a drawing's text otherwise (`pane/body.rs`).
pub fn opens(ext: &str) -> Option<bool> {
    match ext {
        "docx" | "docm" | "rtf" | "odt" => Some(true),
        "doc" | "dotx" | "dotm" => Some(false),
        _ => None,
    }
}

/// Said to the window: the document has changes to save, or no longer
/// has; or something to tell the person.
pub enum WordEvent {
    Dirty,
    /// Something did not go.
    Said(String),
    /// Something was done that is not all in view.
    Done(String),
}

/// Room over the first page and under the last, and between two, in points
/// of the window.
const PAD: f32 = 18.;
const GAP: f32 = 12.;
/// A page is drawn again for a new width once the width has stood still
/// this long; until then the one there is stretched.
const STILL: Duration = Duration::from_millis(200);
/// A point of the page in the window's at 100%.
const FULL: f32 = 4. / 3.;
/// The least and the most a zoom goes to.
const ENDS: (f32, f32) = (0.25, 4.);

pub struct WordPane {
    pub path: PathBuf,
    /// The file's time when it was read or last saved here.
    pub mtime: Option<std::time::SystemTime>,
    session: Session,
    focus: FocusHandle,
    scroll: ScrollHandle,
    drawn: HashMap<usize, Drawn>,
    /// Where each page is in the window, as last laid out.
    places: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// The sheet's room, as the pane was last given it.
    pub sheet: (f32, f32),
    side: side::Side,
    magnet: Magnet,
    /// How wide the pages' room is.
    room: Cell<f32>,
    width_at: (f32, Instant),
    dragging: bool,
    /// The link a press began on, where, and what was selected before: let
    /// go of in the same place it is followed, and the selection put back.
    link_down: Option<(String, MouseDownEvent)>,
    /// The link under the pointer: its page, its words' box there and where it goes.
    link_over: Option<(usize, wordcraft_geom::Rect, SharedString)>,
    /// The faces there were when it was last laid out (`office_faces::arrivals`).
    faces: usize,
    /// What a press where the pointer is does.
    cursor: Cursor,
    ruler_cursor: Cursor,
    /// What an input method is still composing, and the document as it
    /// was before any of it went in.
    composing: Option<(EditSnapshot, Option<wordcraft_engine::MathEdit>, String)>,
    blink: crate::ambient::Blink,
    was_dirty: bool,
    left: crate::left::Left,
    /// The document as it is in its file, and the header made as one was
    /// gone into, till something is in it (`kept.rs`).
    in_file: wordcraft_doc::Document,
    new_header: Option<kept::NewHeader>,
    /// What the file has that was not read, so it is not written over.
    left_out: bool,
    /// The document as last told of, and as last handed to the drafts.
    told: u64,
    drafted: RefCell<Option<(u64, Arc<crate::pane::Office>)>>,
    fit: Fit,
    /// How tall the pages' room is.
    tall: Rc<Cell<f32>>,
    picker: Entity<Picker>,
    menus: Menus,
    find: find::FindBar,
    /// How large the pages were last drawn.
    zoomed: f32,
    /// What is being asked for in a card of fields.
    asked: Option<crate::asking::Card<ask::Asked>>,
    /// The comment whose words the caret is in.
    said: Option<comments::Said>,
    /// The pages of tools, and what the caret was in when they were last
    /// turned to it.
    pages: crate::ribbon::Kept<tools::Tab>,
    was_here: Option<tools::Here>,
    /// The strip's right end says how many words there are.
    counted: Cell<bool>,
    /// How many words there are, for the revision they were counted in.
    words: Cell<Option<(u64, usize)>>,
    tally: RefCell<strip::Tally>,
    /// The caret's place in the body while a header is written in.
    body_at: Option<Pos>,
    grab: Option<parts::Grab>,
    hand: hand::Hand,
    /// What is taken on a ruler, where the one over the pages is, and which
    /// kind of tab stop a press there puts down.
    taken: Option<ruler::Taken>,
    ruler_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    tab_kind: usize,
    proofed: proof::Proofed,
    /// The layout last drawn, for what is asked while the tools are.
    laid: RefCell<Option<Arc<DocLayout>>>,
    marked: RefCell<Option<(u64, Rc<(bool, Vec<(&'static str, String)>)>)>>,
    /// Equations drawn small, by what they are and in which ink.
    maths: HashMap<String, Option<Arc<RenderImage>>>,
    /// The page's number being typed.
    page_field: Option<Entity<gpui_component::input::InputState>>,
    /// The page the middle of the view is on, from one, for the strip.
    page_here: Cell<usize>,
    pointer: Option<Point<Pixels>>,
    /// Where the controls that drop a card stand in the window.
    anchors: crate::widgets::Anchors,
    _subs: Vec<Subscription>,
}

impl EventEmitter<WordEvent> for WordPane {}

impl Focusable for WordPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The engine's keys, made once.
fn keymap() -> &'static wordcraft_engine::keymap::KeyMap {
    static KEYS: std::sync::LazyLock<wordcraft_engine::keymap::KeyMap> = std::sync::LazyLock::new(Default::default);
    &KEYS
}

/// Where a place of the column of pages is once they are another size: the same point of the same page. The room between two pages has one size at any zoom, so on a document's last pages a sum that scaled the whole column was off by screens.
fn held(pages: &[wordcraft_layout::Page], (was, now): (f32, f32), left: impl Fn(f32) -> f32, (x, y): (f32, f32)) -> (f32, f32) {
    let (mut top, mut to) = (PAD, PAD);
    let mut on = None;
    for (i, p) in pages.iter().enumerate() {
        let (tall, next) = (p.h * was, p.h * now);
        if y < top + tall + GAP || i + 1 == pages.len() {
            on = Some((p, tall));
            break;
        }
        (top, to) = (top + tall + GAP, to + next + GAP);
    }
    let Some((p, tall)) = on else { return (x, y) };
    let down = (y - top).clamp(0., tall);
    (left(p.w * now) + (x - left(p.w * was)) / was * now, to + down / was * now + (y - top - down))
}

/// Where the view goes after something is done.
#[derive(Clone, Copy, PartialEq)]
enum View {
    /// Nowhere: everything was chosen, or what is chosen looks another way.
    Stays,
    /// No farther than shows the caret, with some room round it.
    Caret,
    /// No farther than shows the caret: a press on a line at the edge leaves the lines where they are.
    Seen,
    /// Sideways alone, under a hand that goes over words.
    Aside,
    /// To a place jumped to, which stands in the upper part.
    Place,
}

/// A document read from the disk, off the main thread.
pub fn read(path: &Path) -> Result<wordcraft_doc::Document, String> {
    let path = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        // The older kind is told by its bytes, whatever its name says.
        let name = if crate::ole::is(&bytes) { "a.doc".into() } else { path.to_string_lossy() };
        let mut doc = wordcraft_engine::io::open_bytes(&name, &crate::ole::mended(&bytes))?;
        // A file that is no .docx (an older .doc, an .rtf) is asked for its faces as the one it is saved as: given others, the same words had another page once they were saved and opened again. One that names none is set in these.
        let faces = |bytes: &[u8]| Some(crate::office_faces::for_pages(bytes)).filter(|n| !n.is_empty());
        let names = faces(&bytes).or_else(|| faces(&wordcraft_engine::io::save_bytes("a.docx", &doc).ok()?));
        crate::office_faces::lend(crate::embedded::faces(&bytes), crate::office_faces::For::Word);
        crate::office_faces::bring(names.unwrap_or_else(|| ["Calibri", "Cambria", "SimSun", "Aptos"].map(String::from).to_vec()), crate::office_faces::For::Word);
        if kept::left_out(&path, &bytes) {
            doc.passthrough.insert(kept::LEFT_OUT.into(), Default::default());
        }
        Ok(doc)
    }).unwrap_or_else(|_| Err(t("This document could not be read.").into()))
}

impl WordPane {
    pub fn new(path: &Path, mut doc: wordcraft_doc::Document, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::office_faces::read_in(cx);
        let left_out = doc.passthrough.remove(kept::LEFT_OUT).is_some();
        let mut session = Session::new(doc);
        session.path = Some(path.to_path_buf());
        session.dirty = false;
        session.author = crate::host::author();
        // The check is ours, and its marks are drawn over the page (`word/proof.rs`).
        session.view.proofing = false;
        let picker = cx.new(|cx| Picker::new(window, cx));
        let mut subs = vec![cx.subscribe_in(&picker, window, |this, _, e: &Picked, window, cx| this.chose(e.what, &e.key, window, cx)), cx.observe(&picker, |_, _, cx| cx.notify())];
        let find = find::FindBar::new(window, cx, &mut subs);
        let filter = cx.new(|cx| gpui_component::input::InputState::new(window, cx).placeholder(t("Filter")));
        subs.push(cx.observe(&filter, |_, _, cx| cx.notify()));
        // The pages' pictures go with the pane.
        subs.push(cx.on_release(|this, cx| {
            let maths = this.maths.drain().filter_map(|(_, image)| image).collect::<Vec<_>>();
            let pictures: Vec<_> = this.side.pictures().chain(this.drawn.drain().flat_map(|(_, d)| d.images())).chain(maths).collect();
            for image in pictures {
                cx.drop_image(image, None);
            }
        }));
        let mut me = WordPane {
            in_file: session.doc.clone(),
            new_header: None,
            left_out,
            path: path.to_path_buf(),
            mtime: std::fs::metadata(path).ok().and_then(|m| m.modified().ok()),
            session,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            fit: Fit::Page,
            tall: Rc::new(Cell::new(0.)),
            picker,
            menus: Menus::default(),
            find,
            zoomed: 0.,
            asked: None,
            said: None,
            pages: crate::ribbon::Kept::new(tools::Tab::Home),
            was_here: None,
            counted: Cell::new(false),
            words: Cell::new(None),
            tally: Default::default(),
            body_at: None,
            grab: None,
            hand: Default::default(),
            taken: None,
            ruler_at: Default::default(),
            tab_kind: 0,
            proofed: Default::default(),
            laid: Default::default(),
            marked: Default::default(),
            maths: HashMap::new(),
            page_field: None,
            page_here: Cell::new(1),
            pointer: None,
            anchors: Default::default(),
            _subs: subs,
            drawn: HashMap::new(),
            places: Default::default(),
            sheet: (0., 0.),
            side: side::Side::new(filter),
            magnet: Magnet::default(),
            room: Cell::new(0.),
            width_at: (0., Instant::now()),
            dragging: false,
            link_down: None,
            link_over: None,
            faces: crate::office_faces::arrivals(),
            cursor: Cursor::Text,
            ruler_cursor: Cursor::Arrow,
            composing: None,
            blink: Default::default(),
            was_dirty: false,
            left: crate::left::Left::of(path),
            told: 0,
            drafted: Default::default(),
        };
        if let Some(place) = crate::reader::places::kept().of(path) {
            me.side.panel.set(place.beside);
        }
        me
    }

    /// The document's file is at another path now.
    pub fn moved(&mut self, to: &Path) {
        self.path = to.to_path_buf();
        self.session.path = Some(to.to_path_buf());
    }

    pub fn dirty(&self) -> bool {
        self.session.dirty
    }

    /// Whether a save over the file would lose something: it has more in it
    /// than is shown here, or there is more here than its kind is written with.
    pub fn left_out(&self) -> bool {
        self.left_out || (self.plain_kind() && kept::more_than_plain(&self.session.doc))
    }

    fn plain_kind(&self) -> bool {
        self.path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "odt" | "rtf"))
    }

    /// The document as it stands, for the drafts: its paragraphs are shared
    /// with this one, and it is one thing until the next change.
    pub(crate) fn draft(&self) -> Arc<crate::pane::Office> {
        let rev = self.session.rev();
        if let Some((r, kept)) = &*self.drafted.borrow() {
            if *r == rev {
                return kept.clone();
            }
        }
        let ext = self.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        // The fullest of the kinds, whichever the file is.
        let ext = if matches!(ext.as_str(), "docm" | "dotm") { "docm" } else { "docx" };
        let doc = self.session.doc.clone();
        let kept = crate::pane::Office::new(ext, true, move || wordcraft_engine::io::save_bytes(&format!("a.{ext}"), &doc));
        *self.drafted.borrow_mut() = Some((rev, kept.clone()));
        kept
    }

    /// The document as it stands and as it is laid out, for its export.
    pub(crate) fn for_export(&mut self) -> crate::export::Source {
        let layout = self.session.layout();
        crate::export::Source::Word { doc: Box::new(self.session.doc.clone()), layout, marked: self.session.view.show_markup, whole: self.draft() }
    }

    /// What is here was read from a draft: it is still to be saved, over the
    /// file as it was at `base`.
    pub fn restored(&mut self, base: Option<std::time::SystemTime>, cx: &mut Context<Self>) {
        self.session.dirty = true;
        // Nothing here is what the file has, and a draft does not say what
        // the file has more.
        self.in_file = wordcraft_doc::Document::new();
        self.left_out = std::fs::read(&self.path).is_ok_and(|bytes| kept::left_out(&self.path, &bytes));
        self.mtime = base;
        self.after(cx);
    }

    /// The document as the disk now has it, in place of the one here.
    pub fn reload(&mut self, mut doc: wordcraft_doc::Document, cx: &mut Context<Self>) {
        self.left_out = doc.passthrough.remove(kept::LEFT_OUT).is_some();
        // The person goes on from where they were, as near as the file now has it.
        let was = self.session.sel.clone();
        self.session.set_document(doc);
        self.session.sel = was;
        self.session.clamp_selection();
        self.session.dirty = false;
        (self.in_file, self.new_header) = (self.session.doc.clone(), None);
        self.composing = None;
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after_with(View::Stays, cx);
    }

    /// Written to its file, which is of a kind that is written. What went
    /// wrong, when something did.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.left_out {
            return Err(t("Some of what is in this file is not shown here and would be lost.").into());
        }
        let open = self.without_new_header();
        let saved = self.session.run("file.save", &json!({})).map_err(|e| e.to_string());
        self.in_file = self.session.doc.clone();
        self.with_new_header(open);
        saved?;
        // Kept, and nothing on the pages is another: the view is where it was, wherever the caret is.
        if self.plain_kind() && kept::more_than_plain(&self.session.doc) {
            cx.emit(WordEvent::Said(t("Headers, drawings, equations and comments are kept in a .docx alone.").into()));
        }
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after_with(View::Stays, cx);
        Ok(())
    }

    /// Written to another path, which is its file from now on.
    pub fn save_as(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let ext = to.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if opens(&ext) != Some(true) {
            return Err(t("A Word document is saved as .docx, .docm, .rtf or .odt.").into());
        }
        // Over itself, what was not read would go all the same.
        if self.left_out && to == self.path {
            return Err(t("Some of what is in this file is not shown here and would be lost.").into());
        }
        let was = (std::mem::replace(&mut self.path, to.to_path_buf()), self.session.path.replace(to.to_path_buf()), std::mem::take(&mut self.left_out));
        let saved = self.save(cx);
        if saved.is_err() {
            (self.path, self.session.path, self.left_out) = was;
        }
        saved
    }

    /// One of the engine's commands, by its id.
    fn run(&mut self, id: &str, params: Value, cx: &mut Context<Self>) -> bool {
        self.run_to(id, params, None, cx)
    }

    /// The same, the view going where `to` says, or where the command has it go.
    fn run_to(&mut self, id: &str, params: Value, to: Option<View>, cx: &mut Context<Self>) -> bool {
        self.settle_composing();
        let was = self.session.sel.clone();
        // The engine runs here, on the main thread, where a panic aborts
        // the app: a command that panics does nothing.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(done) = self.run_in_cells(id, &params) {
                return done;
            }
            self.tell_cells();
            self.session.run(id, &params).is_ok()
        })).unwrap_or(false);
        // Taken back to what is in the file, there is nothing to save.
        if matches!(id, "edit.undo" | "edit.redo") && self.as_in_file() {
            self.session.dirty = false;
        }
        let back = matches!(id, "edit.undo" | "edit.redo");
        let to = to.unwrap_or(match id {
            _ if id.starts_with("select.") => View::Stays,
            "edit.goto" | "references.nextFootnote" | "review.nextChange" | "review.previousChange" => View::Place,
            // How what is chosen looks was changed, and the caret is where it was.
            _ if !back && self.session.sel == was => View::Stays,
            _ if back && self.chosen_in_view() => View::Stays,
            _ => View::Caret,
        });
        self.after_with(to, cx);
        // At the document's start the page's own top is in sight too.
        if id == "caret.docStart" && self.session.sel.focus.story == wordcraft_doc::StoryRef::Body {
            self.scroll.set_offset(point(self.scroll.offset().x, px(0.)));
        }
        done
    }

    /// After anything that may have moved the caret or changed the
    /// document: the caret is lit and in view.
    fn after(&mut self, cx: &mut Context<Self>) {
        self.after_with(View::Caret, cx);
    }

    /// `after`, the view going where `to` says (`sight.rs`).
    fn after_with(&mut self, to: View, cx: &mut Context<Self>) {
        self.blink.moved();
        match to {
            View::Stays => {}
            View::Caret => self.bring(&self.session.sel.focus.clone(), Some(24.)),
            View::Seen => self.bring(&self.session.sel.focus.clone(), Some(0.)),
            View::Aside => self.bring(&self.session.sel.focus.clone(), None),
            View::Place => {
                self.place_in_view();
                // Sideways, and where the page's end stopped the view short.
                self.bring(&self.session.sel.ordered().0, Some(24.));
            }
        }
        self.follow();
        self.show_comment();
        // Each change is told, for the drafts to follow.
        if self.session.dirty != self.was_dirty || (self.session.dirty && self.session.rev() != self.told) {
            (self.was_dirty, self.told) = (self.session.dirty, self.session.rev());
            cx.emit(WordEvent::Dirty);
        }
        cx.notify();
    }

    /// How many window points a point of the page is.
    fn zoom(&self, layout: &DocLayout) -> f32 {
        self.zoom_of(self.fit, layout)
    }

    fn zoom_of(&self, fit: Fit, layout: &DocLayout) -> f32 {
        // The width most pages have: a landscape section's few wider pages
        // move sideways and leave the rest as large as they fit.
        let mut widths: Vec<f32> = layout.pages.iter().map(|p| p.w).collect();
        widths.sort_by(f32::total_cmp);
        let usual = widths.get(widths.len() / 2).copied().unwrap_or(1.).max(1.);
        let wide = size::wide(self.room.get()) / usual;
        match fit {
            Fit::Page => size::page(self.room.get()) / usual,
            Fit::Width => wide.min(ENDS.1 * FULL),
            Fit::Whole => {
                let tallest = layout.pages.iter().map(|p| p.h).fold(1., f32::max);
                wide.min((self.tall.get() - 2. * PAD).max(120.) / tallest)
            }
            Fit::At(by) => by * FULL,
        }
    }

    /// Larger or smaller, the place under the pointer staying where it is,
    /// or the caret where it is in view, or the middle of the view.
    fn zoom_to(&mut self, to: Fit, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let layout = self.session.layout();
        let was = self.zoom(&layout);
        self.fit = to;
        let now = self.zoom(&layout);
        let view = self.scroll.bounds();
        let p = about.or_else(|| self.caret_spot().map(|c| c.origin).filter(|p| view.contains(p))).unwrap_or(view.center()) - view.origin;
        let off = self.scroll.offset();
        let (x, y) = held(&layout.pages, (was, now), |w| self.page_left(w), (f32::from(p.x - off.x), f32::from(p.y - off.y)));
        self.scroll.set_offset(point((p.x - px(x)).min(px(0.)), (p.y - px(y)).min(px(0.))));
        self.zoomed = now;
        self.width_at.1 = Instant::now();
        cx.notify();
        // The pages are drawn anew once it stands still.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STILL + Duration::from_millis(20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Keeps which page the middle of the view is on, for the strip, and
    /// has it drawn again when that changes.
    fn note_page(&self, layout: &DocLayout, zoom: f32, cx: &mut Context<Self>) {
        let middle = -f32::from(self.scroll.offset().y) + f32::from(self.scroll.bounds().size.height) / 2.;
        let here = Self::tops(layout, zoom).iter().rposition(|top| *top <= middle).map_or(1, |i| i + 1).min(layout.pages.len().max(1));
        if self.page_here.replace(here) != here {
            cx.notify();
        }
    }

    /// Where a page so wide begins in the pages' room (`size.rs`).
    fn page_left(&self, wide: f32) -> f32 {
        size::left(self.room.get(), self.side.panel.takes(), wide)
    }

    /// How far the pages' middle is from the window's, for the tools.
    pub(crate) fn aside_in(&mut self, wide: f32) -> f32 {
        self.sheet.0 = wide;
        self.side.panel.step(wide);
        self.room.set((wide - self.side.panel.takes()).max(80.));
        let layout = self.session.layout();
        size::aside(self.room.get(), self.side.panel.takes(), layout.pages.first().map_or(0., |p| p.w) * self.zoom(&layout))
    }

    /// A step of the zoom keys, or with none as the file opened.
    pub fn zoom_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let layout = self.session.layout();
        let now = self.zoom(&layout) / FULL;
        let to = closer.map_or(Fit::Page, |closer| Fit::At(size::step(now, closer, ENDS)));
        self.zoom_to(to, None, cx);
    }

    /// A pinch, or ⌘ and the wheel: through every size, held at the page by
    /// itself, at 100% and at the room's width (`magnet.rs`).
    fn zoom_by(&mut self, by: f32, about: Point<Pixels>, cx: &mut Context<Self>) {
        let layout = self.session.layout();
        let now = self.zoom(&layout) / FULL;
        let of = |size| self.zoom_of(size, &layout) / FULL;
        let notches = size::notches(of(Fit::Page), None, of(Fit::Width));
        let to = size::turned(self.magnet.turn(now, by, &notches.iter().map(|n| n.1).collect::<Vec<_>>(), ENDS), &notches);
        if to != self.fit {
            self.zoom_to(to, Some(about), cx);
        }
    }

    /// ⌘ and the wheel over the pages, which the window's router hears
    /// (`scroll.rs`).
    pub fn zoom_wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::magnet::by_wheel(e), e.position, cx);
    }

    /// Each page's top in the scrolled column.
    fn tops(layout: &DocLayout, zoom: f32) -> Vec<f32> {
        let mut y = PAD;
        layout
            .pages
            .iter()
            .map(|p| {
                let top = y;
                y += p.h * zoom + GAP;
                top
            })
            .collect()
    }

    /// The first and the last page that show.
    fn in_view(&self, layout: &DocLayout, zoom: f32) -> (usize, usize) {
        let (at, view) = (-f32::from(self.scroll.offset().y), f32::from(self.scroll.bounds().size.height).max(600.));
        let tops = Self::tops(layout, zoom);
        let first = tops.iter().rposition(|top| *top <= at).unwrap_or(0);
        (first, tops.iter().rposition(|top| *top < at + view).unwrap_or(0).max(first))
    }

    /// A place of the text in the scroller's points: its line's top and foot.
    fn line_at(&self, layout: &DocLayout, pos: &Pos) -> Option<(f64, f64)> {
        let caret = layout.caret_on(pos, self.session.page_hint)?;
        let zoom = self.zoom(layout);
        let top = *Self::tops(layout, zoom).get(caret.page)?;
        Some(((top + caret.top * zoom) as f64, (top + (caret.top + caret.height) * zoom) as f64))
    }

    /// Whether any of what is chosen is in sight. False with nothing chosen.
    fn chosen_in_view(&mut self) -> bool {
        let (from, to) = self.session.sel.ordered();
        let layout = self.session.layout();
        let (Some(a), Some(b), true) = (self.line_at(&layout, &from), self.line_at(&layout, &to), from != to) else { return false };
        crate::sight::seen(a.0, b.1, -f32::from(self.scroll.offset().y) as f64, f32::from(self.scroll.bounds().size.height) as f64)
    }

    /// The view at what was jumped to, which is what is chosen.
    fn place_in_view(&mut self) {
        let layout = self.session.layout();
        let Some((top, foot)) = self.line_at(&layout, &self.session.sel.ordered().0) else { return };
        let mut off = self.scroll.offset();
        if let Some(to) = crate::sight::jump(top, foot, -f32::from(off.y) as f64, f32::from(self.scroll.bounds().size.height) as f64) {
            off.y = px(-(to as f32).min(f32::from(self.scroll.max_offset().y)));
            self.scroll.set_offset(off);
        }
    }

    /// The view no farther than shows a place of the text, with so much room over and under it; sideways alone with none.
    fn bring(&mut self, at: &Pos, room: Option<f32>) {
        let layout = self.session.layout();
        let Some(caret) = layout.caret_on(at, self.session.page_hint) else { return };
        let zoom = self.zoom(&layout);
        let Some(top) = Self::tops(&layout, zoom).get(caret.page).copied() else { return };
        let (y0, y1) = (top + caret.top * zoom, top + (caret.top + caret.height) * zoom);
        let view = f32::from(self.scroll.bounds().size.height);
        if view <= 0. {
            return;
        }
        let mut off = self.scroll.offset();
        let at = -f32::from(off.y);
        let margin = room.unwrap_or(0.).min(view / 4.);
        if room.is_none() {
        } else if y0 - margin < at {
            off.y = px(-(y0 - margin).max(0.));
        } else if y1 + margin > at + view {
            off.y = px(-(y1 + margin - view));
        }
        // Sideways too, where the page is wider than its room.
        let wide = f32::from(self.scroll.bounds().size.width);
        let x = self.page_left(layout.pages[caret.page].w * zoom) + caret.x * zoom;
        let (left, aside) = (-f32::from(off.x), 48f32.min(wide / 4.));
        if x - aside < left {
            off.x = px(-(x - aside).max(0.));
        } else if x + aside > left + wide {
            off.x = px(-(x + aside - wide));
        }
        if off != self.scroll.offset() {
            self.scroll.set_offset(off);
        }
    }

    /// The page under a place in the window, or the nearest, and the
    /// place in the page's own points.
    fn page_at(&mut self, at: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let layout = self.session.layout();
        let zoom = self.zoom(&layout);
        let places = self.places.borrow();
        let (ix, b) = places.iter().enumerate().filter(|(_, b)| b.size.height > px(0.)).min_by(|(_, a), (_, b)| {
            let far = |b: &Bounds<Pixels>| if at.y < b.top() { f32::from(b.top() - at.y) } else if at.y > b.bottom() { f32::from(at.y - b.bottom()) } else { 0. };
            far(a).total_cmp(&far(b))
        })?;
        let page = layout.pages.get(ix)?;
        let x = (f32::from(at.x - b.left()) / zoom).clamp(0., page.w);
        let y = (f32::from(at.y - b.top()) / zoom).clamp(0., page.h);
        Some((ix, x, y))
    }

    /// Letters an input method had not decided on stay as they stand when
    /// something else is done: put back to before them, a press elsewhere or
    /// a tool's work went with them.
    pub(super) fn settle_composing(&mut self) {
        self.composing = None;
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.settle_composing();
        let Some((page, x, y)) = self.page_at(e.position) else { return };
        self.session.close_typing();
        // On a link the caret stays where it is until the press turns out to
        // be a selection's beginning (`drag`).
        if self.link_down.take().is_none() && e.click_count <= 1 && !e.modifiers.modified() && self.session.painter.is_none() {
            self.link_down = self.link_to_press(page, x, y).map(|link| (link, e.clone()));
            if self.link_down.is_some() {
                return;
            }
        }
        if e.modifiers.secondary(cx) {
            if let Some(link) = self.link_under(page, x, y) {
                return self.follow_link(&link, cx);
            }
        }
        self.hand = Default::default();
        match e.click_count {
            2 if self.cross(page, x, y, cx) => {}
            _ if !self.on_corner(page, x, y) && self.hand_press(page, x, y, e, cx) => {}
            2 => {
                if !self.place(page, x, y, false, cx) {
                    return;
                }
                if !self.take_word(page, x, y) {
                    self.run("select.word", json!({}), cx);
                    self.trim_word();
                }
                self.grow_by(Unit::Word);
            }
            n if n >= 3 => {
                if self.session.math.is_none() && !self.here().is_some_and(tools::Here::drawn) {
                    self.run("select.paragraph", json!({}), cx);
                    self.grow_by(Unit::Paragraph);
                }
            }
            _ => {
                // A corner of what is chosen, before what is under it.
                if self.take(page, x, y) {
                    return;
                }
                self.grab = None;
                self.dragging = self.place(page, x, y, e.modifiers.shift, cx);
                if !self.dragging {
                    self.take(page, x, y);
                    self.carry_thing(e, page);
                } else if e.modifiers.secondary(cx) && !e.modifiers.shift {
                    self.run("select.sentence", json!({}), cx);
                    self.grow_by(Unit::Sentence);
                }
            }
        }
    }

    /// The word whose letter is under a point of a page selected, once the
    /// caret has been put there; not on a space, nor off the words.
    /// The engine's own `select.word` takes the spaces after the word too.
    fn take_word(&mut self, page: usize, x: f32, y: f32) -> bool {
        let at = self.session.sel.focus.clone();
        let layout = self.session.layout();
        let Some(text) = self.session.doc.para_at(&at).map(|p| p.text.clone()) else { return false };
        let caret = |off: usize| layout.caret_on(&Pos { off, ..at.clone() }, page).filter(|c| c.page == page);
        // The caret's place is the letter's end past its middle.
        let on = |from: usize, letter: char| {
            let (a, b) = (caret(from)?, caret(from + letter.len_utf8()));
            // A line's last letter ends at the next line's start.
            let end = b.filter(|b| (b.top - a.top).abs() < a.height / 2.).map_or(a.x + a.height, |b| b.x);
            let air = a.height * 0.3;
            (x >= a.x.min(end) && x <= a.x.max(end) && y >= a.top - air && y <= a.top + a.height + air).then_some(from)
        };
        let before = text.get(..at.off).and_then(|t| t.chars().next_back()).and_then(|c| on(at.off - c.len_utf8(), c));
        let letter = before.or_else(|| text.get(at.off..).and_then(|t| t.chars().next()).and_then(|c| on(at.off, c)));
        let Some(word) = letter.map(|at| crate::words::of_letter(&text, at)).filter(|w| !text[w.clone()].trim().is_empty()) else { return false };
        self.session.sel = wordcraft_engine::Selection { anchor: Pos { off: word.start, ..at.clone() }, focus: Pos { off: word.end, ..at } };
        true
    }

    /// The spaces after a word the engine selected, let go.
    fn trim_word(&mut self) {
        let (from, to) = self.session.sel.ordered();
        let Some(words) = self.session.doc.para_at(&to).filter(|_| from.path == to.path).and_then(|p| p.text.get(from.off..to.off)) else { return };
        let end = from.off + words.trim_end_matches(' ').len();
        if end > from.off {
            self.session.sel = wordcraft_engine::Selection { anchor: from, focus: Pos { off: end, ..to } };
        }
    }

    /// The button let go of: what was taken is put down, and a brush that
    /// was taken paints what was gone over.
    fn lift(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((link, _)) = self.link_down.take().filter(|(_, down)| crate::links::stayed(down.position, at)) {
            self.follow_link(&link, cx);
            return cx.notify();
        }
        if self.hand_lift(cx) {
            return;
        }
        self.ruler_drop(cx);
        self.drop_thing(cx);
        if std::mem::take(&mut self.dragging) && self.session.painter.is_some() {
            self.run("edit.pasteFormat", json!({}), cx);
        }
    }

    fn drag(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Carried off a link, a press is what it is anywhere else.
        if e.pressed_button == Some(MouseButton::Left) {
            if let Some((_, down)) = self.link_down.as_ref().filter(|(_, down)| !crate::links::stayed(down.position, e.position)) {
                let down = down.clone();
                self.press(&down, window, cx);
            }
        } else {
            self.link_down = None;
        }
        let over = if e.pressed_button.is_none() { self.link_spot_at(e.position) } else { None };
        if over != self.link_over {
            self.link_over = over;
            cx.notify();
        }
        let moved = self.hand_move(e, cx);
        let cursor = self.cursor_at(e.position, e.modifiers);
        if cursor != self.cursor {
            self.cursor = cursor;
            cx.notify();
        }
        if moved {
            return;
        }
        if self.taken.is_some() {
            return self.ruler_pull(e, cx);
        }
        if self.grab.is_some() {
            if e.pressed_button == Some(MouseButton::Left) {
                self.pull(e.position, cx);
            } else {
                self.drop_thing(cx);
            }
            return;
        }
        if !self.dragging {
            return;
        }
        if e.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        self.pointer = Some(e.position);
        self.drag_to(e.position, cx);
    }

    fn drag_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((page, x, y)) = self.page_at(at) {
            if self.grow_to(page, x, y, cx) {
                return;
            }
            let Some(pos) = self.session.layout().hit(page, x, y, self.session.sel.anchor.story) else { return };
            self.session.page_hint = page;
            let pos = self.over_rows(pos);
            self.run_to("caret.set", json!({"pos": pos, "extend": true}), Some(View::Aside), cx);
        }
    }

    /// Held past the top or the foot, the pages go on that way. A window as tall as the screen has nothing past its foot, so its last few points are past it.
    fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pointer.filter(|_| self.dragging || self.carrying()) else { return };
        let view = self.scroll.bounds();
        let foot = view.bottom() - px(6.);
        let past = if p.y < view.top() { p.y - view.top() } else if p.y > foot { p.y - foot } else { return };
        let off = self.scroll.offset();
        let to = (off.y - past * 0.3).clamp(-self.scroll.max_offset().y, px(0.));
        if to != off.y {
            self.scroll.set_offset(point(off.x, to));
            if self.carrying() { self.carry_to(p, window.modifiers(), cx) } else { self.drag_to(p, cx) }
            window.request_animation_frame();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The find's card is in the pane, and a key its fields let by is not the document's: Return there wrote a paragraph over the match.
        if !self.focus.is_focused(window) {
            return;
        }
        let (k, m) = (&e.keystroke, e.keystroke.modifiers);
        let cmd = m.secondary(cx);
        // A key is the input method's while it is composing.
        if self.composing.is_some() && !cmd {
            return;
        }
        if self.equation_key(e, cx) {
            cx.stop_propagation();
            return;
        }
        let name = match k.key.as_str() {
            "left" => "Left",
            "right" => "Right",
            "up" => "Up",
            "down" => "Down",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            "enter" => "Enter",
            "tab" => "Tab",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "escape" => "Escape",
            other => other,
        };
        let named = name.len() > 1 && name != "space";
        // A letter with nothing held, or with what makes another letter
        // of it, is the input method's to type.
        if !named && !cmd && !(m.control && !cfg!(target_os = "macos")) {
            return;
        }
        // A word of a script with no spaces is not one the engine finds.
        let by_word = if cfg!(target_os = "macos") { m.alt && !cmd } else { cmd && !m.alt };
        let word = match name {
            "Left" | "Backspace" => Some(true),
            "Right" | "Delete" => Some(false),
            _ => None,
        };
        if let Some(back) = word.filter(|_| by_word) {
            if self.word_key(back, m.shift, matches!(name, "Backspace" | "Delete"), cx) {
                cx.stop_propagation();
                return;
            }
        }
        if matches!(name, "PageUp" | "PageDown") && !cmd && !m.alt && !m.control && self.session.math.is_none() && self.page_key(name == "PageDown", m.shift, cx) {
            cx.stop_propagation();
            return;
        }
        let extend = json!({"extend": m.shift});
        // A Mac moves by ⌘ to a line's ends and the document's, and by
        // ⌥ over words; the engine's own keys are Windows'.
        let mac: Option<(&str, Value)> = if !cfg!(target_os = "macos") {
            None
        } else {
            match (name, m.platform, m.alt) {
                ("Left", true, _) => Some(("caret.home", extend.clone())),
                ("Right", true, _) => Some(("caret.end", extend.clone())),
                ("Up", true, _) => Some(("caret.docStart", extend.clone())),
                ("Down", true, _) => Some(("caret.docEnd", extend.clone())),
                ("Left", _, true) => Some(("caret.wordLeft", extend.clone())),
                ("Right", _, true) => Some(("caret.wordRight", extend.clone())),
                ("Up", _, true) => Some(("caret.paraUp", extend.clone())),
                ("Down", _, true) => Some(("caret.paraDown", extend.clone())),
                ("Backspace", true, _) => {
                    if self.session.sel.is_collapsed() {
                        self.run("caret.home", json!({"extend": true}), cx);
                    }
                    Some(("text.backspace", json!({})))
                }
                _ => None,
            }
        };
        if let Some((id, params)) = mac {
            if !m.shift {
                self.set_out(id);
            }
            self.run(id, params, cx);
            cx.stop_propagation();
            return;
        }
        match (cmd, name) {
            (true, "c") => self.copy(false, cx),
            (true, "x") => self.copy(true, cx),
            (true, "v") if !m.shift && !m.alt => self.paste(cx),
            (true, "k") if !m.shift => self.ask_link(window, cx),
            // Saving, finding and the window's own keys are the window's.
            (true, "s" | "f" | "w" | "t" | "n" | "o" | "p" | "q" | "k" | "," | "=" | "-" | "0") => return,
            _ => {
                let mut key = String::new();
                for (on, word) in [(cmd, "Mod+"), (m.control && cfg!(target_os = "macos"), "Ctrl+"), (m.alt, "Alt+")] {
                    if on {
                        key.push_str(word);
                    }
                }
                let last = if named { name.to_string() } else { name.to_uppercase() };
                let keys = keymap();
                let reg = self.session.registry.clone();
                let whole = if m.shift { format!("{key}Shift+{last}") } else { format!("{key}{last}") };
                let found = keys.resolve(&reg, &whole).map(|spec| (spec.id, json!({}))).or_else(|| {
                    // A caret's key with ⇧ held is the same move, selecting.
                    keys.resolve(&reg, &format!("{key}{last}")).filter(|spec| m.shift && spec.id.starts_with("caret.")).map(|spec| (spec.id, extend.clone()))
                });
                let Some((id, params)) = found else { return };
                // What opens one of WordCraft's own dialogs has nothing
                // to open here.
                if id.ends_with("Dialog") || id.starts_with("file.") || id.starts_with("view.") || id.starts_with("window.") {
                    return;
                }
                if !m.shift {
                    self.set_out(id);
                }
                self.run(id, params, cx);
            }
        }
        cx.stop_propagation();
    }

    /// A command by a key bound in the whole pane, which is the document's while the document has the keyboard.
    fn key_runs(&mut self, id: &str, params: Value, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) {
            self.run(id, params, cx);
        } else {
            cx.propagate();
        }
    }

    /// Tab, which no `on_key_down` hears: the next place of an equation or
    /// the next cell, else a tab typed or a list's line further in.
    fn tab_key(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        // In the find's card it goes from one field to the other.
        if !self.focus.is_focused(window) {
            return self.find_tab(window, cx);
        }
        if self.session.math.is_some() {
            self.run("equation.move", json!({"dir": if back { "prev" } else { "next" }}), cx);
            return;
        }
        let reg = self.session.registry.clone();
        let keys = keymap();
        if let Some(id) = keys.resolve(&reg, if back { "Shift+Tab" } else { "Tab" }).map(|spec| spec.id) {
            self.run(id, json!({}), cx);
        }
    }

    /// What an input method gives: its composing letters, which stand in
    /// the document until it has decided, or the text it decided on.
    fn typed(&mut self, text: &str, composing: bool, cx: &mut Context<Self>) {
        if let Some((before, math, _)) = self.composing.take() {
            self.session.restore(before);
            self.session.math = math;
        }
        if !text.is_empty() {
            if composing {
                self.composing = Some((self.session.edit_snapshot(), self.session.math.clone(), text.to_string()));
                self.session.close_typing();
            }
            self.clear_cells();
            self.keep_mark();
            let into = if self.session.math.is_some() { "equation.type" } else { "text.insert" };
            let _ = self.session.run(into, &json!({"text": text}));
        }
        self.after(cx);
    }

    /// The pictures of the pages in view, drawn where the document or
    /// the width is no longer what they were drawn for.
    fn draw_pages(&mut self, layout: &DocLayout, zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        let room = self.room.get();
        if (room - self.width_at.0).abs() > 0.5 {
            self.width_at = (room, Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STILL + Duration::from_millis(20)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let still = self.width_at.1.elapsed() >= STILL;
        let rev = self.session.rev();
        let look = side::Look { body_pale: self.in_header(), margins_pale: !self.in_header(), changes: self.session.view.show_markup, marks: self.session.view.marks };
        let scale = window.scale_factor();
        let view = f32::from(self.scroll.bounds().size.height).max(600.);
        let at = -f32::from(self.scroll.offset().y);
        let tops = Self::tops(layout, zoom);
        // Those a screen and more away are let go: a page's picture is some
        // ten megabytes, and a long document read through kept every one.
        let near = |ix: usize, by: f32| tops.get(ix).is_some_and(|top| top + layout.pages[ix].h * zoom >= at - view * by && *top <= at + view * (1. + by));
        let gone: Vec<usize> = self.drawn.keys().filter(|ix| !near(**ix, 1.5)).copied().collect();
        for ix in gone {
            for old in self.drawn.remove(&ix).into_iter().flat_map(Drawn::images) {
                cx.drop_image(old, Some(window));
            }
        }
        for ix in (0..tops.len()).filter(|ix| near(*ix, 0.5)) {
            let page = &layout.pages[ix];
            let px_w = ((page.w * zoom * scale).round() as u32).clamp(64, 4096);
            let stale = match self.drawn.get(&ix) {
                None => true,
                // One out of sight waits until it is scrolled to: drawn at every key, the page above and the page below took as long as the page itself.
                Some(was) => (was.rev != rev && near(ix, 0.)) || was.look != look || (was.px_w != px_w && still),
            };
            if !stale {
                continue;
            }
            // Seen as it was, what was written is drawn and nothing else.
            if let Some(was) = self.drawn.get_mut(&ix).filter(|was| was.look == look && was.px_w == px_w) {
                let patch = match was.now(&self.session.doc, page) {
                    patch::Now::Same => Some(None),
                    patch::Now::Patch(patch) => Some(Some(patch)),
                    patch::Now::Whole => None,
                };
                if let Some(patch) = patch {
                    was.rev = rev;
                    if let Some(old) = std::mem::replace(&mut was.patch, patch) {
                        cx.drop_image(old.image, Some(window));
                    }
                    continue;
                }
            }
            let Some(drawn) = patch::whole(&self.session.doc, page, px_w, look, rev) else { continue };
            for old in self.drawn.insert(ix, drawn).into_iter().flat_map(Drawn::images) {
                cx.drop_image(old, Some(window));
            }
        }
    }
}

impl WordPane {
    /// The pages' scroller, the file pane's own while the document
    /// shows (`route_scroll`).
    pub fn pages_scroll(&self) -> ScrollHandle {
        self.scroll.clone()
    }
}

impl Render for WordPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Faces that came since are what it is laid out in now.
        if std::mem::replace(&mut self.faces, crate::office_faces::arrivals()) != crate::office_faces::arrivals() {
            self.session.relayout();
            // Their pictures are of the faces before. Each goes once the frame being painted is done with it.
            let old: Vec<_> = self.drawn.drain().flat_map(|(_, d)| d.images()).chain(self.side.pictures()).collect();
            cx.defer(move |cx| old.into_iter().for_each(|image| cx.drop_image(image, None)));
        }
        self.drag_on(window, cx);
        self.glide_on(window);
        self.sync_side(cx);
        crate::left::keep(self, window, cx);
        // Given, and never measured off the last frame: the pages are as
        // wide as their room in the panel's every step.
        self.room.set((self.sheet.0 - self.side.panel.takes()).max(80.));
        let theme = cx.theme().clone();
        let layout = self.session.layout();
        *self.laid.borrow_mut() = Some(layout.clone());
        let zoom = self.zoom(&layout);
        // The window's edge or the panel beside made the pages another size: what is at the view's top stays there.
        let was = std::mem::replace(&mut self.zoomed, zoom);
        if was > 0. && (was - zoom).abs() > 1e-4 {
            let off = self.scroll.offset();
            let (_, y) = held(&layout.pages, (was, zoom), |_| 0., (0., -f32::from(off.y)));
            self.scroll.set_offset(point(off.x, px(-y.max(0.))));
        }
        self.draw_pages(&layout, zoom, window, cx);
        let focused = self.focus.is_focused(window);
        let blink = self.blink.caret(focused, window);
        // Every place the find has found, and the one it stands on, which is the one looked for and has no choice's color over its own.
        let found = self.found_rects(&layout, self.in_view(&layout, zoom), cx);
        let stood: Rc<Vec<(usize, wordcraft_geom::Rect)>> = Rc::new(self.stands_on(cx).map(|(a, b)| layout.selection_rects(&self.session.doc, &a, &b, self.session.page_hint)).unwrap_or_default());
        let marks: Rc<Vec<(usize, wordcraft_geom::Rect)>> = Rc::new(if !stood.is_empty() || self.here().is_some_and(tools::Here::drawn) { Vec::new() } else { self.lit_in(&layout, self.in_view(&layout, zoom)) });
        let (over, caret) = self.over_pages(&layout);
        let mut wrong = self.proof_lines(&layout, self.in_view(&layout, zoom), cx);
        wrong.retain(|(page, from, to, _)| !over.composes(*page, *from, *to));
        let wrong = Rc::new(wrong);
        // Words chosen have no caret beside them, but for where they would go.
        let blink = blink.filter(|_| over.frame.is_none() && self.session.sel.is_collapsed() || self.carrying());
        let line = self.ruler_line(&layout).or_else(|| self.edge_line());
        let (over, accent) = (Rc::new(over), theme.primary);
        let (entity, focus) = (cx.entity(), self.focus.clone());
        // The pages in view and near it are made and no other, each at its
        // own place down the document; the caret's too, wherever it is,
        // since what is typed is heard through it.
        let tops = Self::tops(&layout, zoom);
        let whole = tops.last().zip(layout.pages.last()).map_or(0., |(top, p)| top + p.h * zoom) + PAD;
        let (first, last) = self.in_view(&layout, zoom);
        let made: Vec<usize> = (0..layout.pages.len()).filter(|ix| (first.saturating_sub(1)..=last + 1).contains(ix) || caret.is_some_and(|c| c.0 == *ix)).collect();
        {
            // Where every page is, made or not, by sum; one that is made
            // says it again as it is laid out.
            let from = self.scroll.bounds().origin + self.scroll.offset();
            let place = |(top, p): (&f32, &wordcraft_layout::Page)| Bounds::new(from + point(px(self.page_left(p.w * zoom)), px(*top)), size(px(p.w * zoom), px(p.h * zoom)));
            *self.places.borrow_mut() = tops.iter().zip(&layout.pages).map(place).collect();
        }
        let pages = made.into_iter().map(|ix| (ix, &layout.pages[ix])).map(|(ix, page)| {
            let (w, h) = (page.w * zoom, page.h * zoom);
            let (places, marks, found, wrong, over, entity, focus) = (self.places.clone(), marks.clone(), (found.clone(), stood.clone()), wrong.clone(), over.clone(), entity.clone(), focus.clone());
            let caret = caret.filter(|c| c.0 == ix).map(|(_, x, top, tall)| (x, top, tall, blink.clone()));
            div()
                .id(("word-page", ix))
                .absolute()
                .top(px(tops[ix]))
                // In the middle of the window, or from the room's left edge
                // where it is wider: a landscape page among portrait ones moves
                // sideways and the rest stay in view.
                .left(px(self.page_left(w)))
                .w(px(w))
                .h(px(h))
                .bg(gpui::white())
                .pointer(self.cursor)
                .children(self.drawn.get(&ix).map(|d| d.paint()))
                // Over the picture, which stands on its own pixels: in a
                // border it was pressed two of them narrower, and soft.
                .child(div().absolute().inset_0().border_1().border_color(theme.border))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            if let Some(place) = places.borrow_mut().get_mut(ix) {
                                *place = bounds;
                            }
                        },
                        move |bounds, _, window, cx| {
                            let at = |r: &wordcraft_geom::Rect| Bounds::new(bounds.origin + point(px(r.x * zoom), px(r.y * zoom)), size(px(r.w * zoom), px(r.h * zoom)));
                            // The PDF reader's two grounds, each in the least of a stronger color that gives it, since it lies over the letters.
                            for (_, r) in found.0.iter().filter(|(page, r)| *page == ix && !found.1.contains(&(*page, *r))) {
                                window.paint_quad(fill(at(r), gpui::rgba(crate::sight::FOUND)).corner_radii(px(2.)));
                            }
                            for (_, r) in found.1.iter().filter(|(page, _)| *page == ix) {
                                window.paint_quad(fill(at(r), gpui::rgba(crate::sight::HERE)).corner_radii(px(2.)));
                            }
                            for (_, r) in marks.iter().filter(|(page, _)| *page == ix) {
                                window.paint_quad(fill(at(r), gpui::rgba(0x2f7cf650)));
                            }
                            for (_, from, to, kind) in wrong.iter().filter(|w| w.0 == ix) {
                                let on = |(x, y): (f32, f32)| bounds.origin + point(px(x * zoom), px(y * zoom));
                                crate::proof::wave(on(*from), on(*to), crate::proof::ink(*kind, cx), window);
                            }
                            parts::paint_over(&over, ix, zoom, bounds, accent, window);
                            if let Some((_, at, down)) = line.filter(|l| l.0 == ix) {
                                let line = if down { Bounds::new(bounds.origin + point(px(at * zoom), px(0.)), size(px(1.), bounds.size.height)) } else { Bounds::new(bounds.origin + point(px(0.), px(at * zoom)), size(bounds.size.width, px(1.))) };
                                window.paint_quad(fill(line, accent.opacity(0.6)));
                            }
                            if let Some((x, top, tall, blink)) = &caret {
                                // A point wide at any zoom, and as tall as the letter before it, as Word's is.
                                let spot = Bounds::new(bounds.origin + point(px(x * zoom - 0.5), px(top * zoom)), size(px(1.), px(tall * zoom)));
                                // The input method's list goes where the caret is.
                                window.handle_input(&focus, ElementInputHandler::new(spot, entity.clone()), cx);
                                if let Some(blink) = blink {
                                    blink.paint(gpui::black(), window, cx, move |ink, window| window.paint_quad(fill(spot, ink)));
                                }
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .children(self.link_over.as_ref().filter(|l| l.0 == ix).map(|(_, r, words)| {
                    let at = Bounds::new(point(px(r.x * zoom), px(r.y * zoom)), size(px(r.w * zoom), px(r.h * zoom)));
                    crate::links::label(SharedString::from(format!("word-link-{}-{}", r.x, r.y)), at, words.clone())
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.press(e, window, cx)))
        });
        let pages: Vec<_> = pages.collect();
        let tall = self.tall.clone();
        // A hand past the window's edge is over nothing, and the drag goes on.
        let (pane, room) = (cx.entity(), self.scroll.clone());
        let beyond = canvas(|_, _, _| (), move |_, _, window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && e.pressed_button == Some(MouseButton::Left) && !room.bounds().contains(&e.position) {
                    pane.update(cx, |this, cx| {
                        if this.dragging || this.hand.holds() {
                            this.drag(e, window, cx);
                            cx.notify();
                        }
                    });
                }
            });
        });
        // Wider than its room, a page moves sideways.
        let wide = layout.pages.iter().map(|p| p.w).fold(1., f32::max) * zoom + 2. * size::SIDE;
        self.note_page(&layout, zoom, cx);
        let find = self.render_find(&theme, cx);
        let (ask, comment) = (crate::asking::render(self, window, cx), self.render_comment(window, cx));
        let side = self.draw_side(&layout, zoom, window, cx);
        let ruled = self.ruled();
        if ruled > 0. && ruled < 1. {
            window.request_animation_frame();
        }
        let (ruler, side_ruler) = (self.render_ruler(&layout, zoom, ruled, &theme, cx), self.render_side_ruler(&layout, zoom, ruled, &theme, cx));
        // The panel is beside what hears the document's keys and not in it:
        // a key typed in its field is the field's.
        h_flex().size_full().items_stretch().children(side).child(v_flex()
            .id("word-pane")
            .key_context(WORD_CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &Leave, window, cx| {
                if !this.escape(window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &NextField, window, cx| this.tab_key(false, window, cx)))
            .on_action(cx.listener(|this, _: &LastField, window, cx| this.tab_key(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.find_key(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| this.find_key(false, window, cx)))
            .on_action(cx.listener(|this, _: &crate::reader::GoToPage, window, cx| this.ask_page(this.page_here.get(), window, cx)))
            .on_action(cx.listener(|this, _: &PastePlain, window, cx| {
                if this.focus.is_focused(window) { this.paste_plain(cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(|this, _: &Bold, window, cx| this.key_runs("format.bold", json!({}), window, cx)))
            .on_action(cx.listener(|this, _: &AlignLeft, window, cx| this.key_runs("para.align", json!({"value": "left"}), window, cx)))
            .on_action(cx.listener(|this, _: &AlignCenter, window, cx| this.key_runs("para.align", json!({"value": "center"}), window, cx)))
            .on_action(cx.listener(|this, _: &AlignRight, window, cx| this.key_runs("para.align", json!({"value": "right"}), window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| this.drag(e, window, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, _, cx| this.lift(e.position, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, _, cx| this.lift(e.position, cx)))
            .children(ruler)
            .child(
                div().relative().flex_1().min_h_0().child(
                    div()
                        .id("word-pages")
                        .size_full()
                        .overflow_scroll()
                        .track_scroll(&self.scroll)
                        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                        .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.zoom_by(crate::magnet::by_pinch(e.delta), e.position, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(Self::right_press))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus, cx);
                        }))
                        .child(canvas(move |bounds, _, _| {
                            tall.set(f32::from(bounds.size.height));
                        }, |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                        .child(div().relative().w(px(wide)).min_w_full().h(px(whole)).children(pages)),
                )
                .child(beyond.absolute().size_0())
                .children(side_ruler)
                .scrollbar(&self.scroll, gpui_component::scroll::ScrollbarAxis::Both)
                .children(find),
            )
            .children(comment))
            // Its fields hear their own keys.
            .children(ask)
    }
}

/// The byte of a paragraph at so many UTF-16 units, and the units before a byte.
fn byte_of(text: &str, units: usize) -> usize {
    let mut n = 0;
    text.char_indices().find(|(_, c)| {
        let here = n >= units;
        n += c.len_utf16();
        here
    }).map_or(text.len(), |(i, _)| i)
}

fn unit_of(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(i, _)| *i < byte).map(|(_, c)| c.len_utf16()).sum()
}

impl WordPane {
    /// Letters the system names are the ones what it gives takes the place of. While something is composed they are what is composed, which `typed` takes back itself.
    fn take_named(&mut self, range: Option<std::ops::Range<usize>>) {
        let Some(range) = range.filter(|_| self.composing.is_none() && self.session.math.is_none()) else { return };
        let at = self.session.sel.focus.clone();
        let Some(text) = self.session.doc.para_at(&at).map(|p| p.text.clone()) else { return };
        let (from, to) = (byte_of(&text, range.start), byte_of(&text, range.end));
        let (a, b) = self.session.sel.ordered();
        // What is chosen over more than one paragraph is replaced whole.
        if from < to && a.path == b.path && (from, to) != (a.off, b.off) {
            self.session.sel = wordcraft_engine::Selection { anchor: Pos { off: from, ..at.clone() }, focus: Pos { off: to, ..at } };
        }
    }
}

impl EntityInputHandler for WordPane {
    // The system is told of the paragraph the caret is in, counted from its start: an accent chosen over a key held down, a dictated word put right and a word taken back to be written another way each name the letters they replace.

    fn text_for_range(&mut self, range: std::ops::Range<usize>, adjusted: &mut Option<std::ops::Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let text = &self.session.doc.para_at(&self.session.sel.focus)?.text;
        let (a, b) = (byte_of(text, range.start), byte_of(text, range.end));
        *adjusted = Some(unit_of(text, a)..unit_of(text, b));
        Some(text[a..b.max(a)].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let (mut from, mut to) = self.session.sel.ordered();
        let Some(text) = self.session.doc.para_at(&self.session.sel.focus).map(|p| &p.text).filter(|_| self.session.math.is_none()) else { return Some(UTF16Selection { range: 0..0, reversed: false }) };
        let reversed = self.session.sel.focus < self.session.sel.anchor;
        if from.path != to.path {
            (from, to) = (self.session.sel.focus.clone(), self.session.sel.focus.clone());
        }
        Some(UTF16Selection { range: unit_of(text, from.off)..unit_of(text, to.off), reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        let (_, math, marked) = self.composing.as_ref()?;
        let units = marked.encode_utf16().count();
        let at = &self.session.sel.focus;
        let end = self.session.doc.para_at(at).filter(|_| math.is_none()).map_or(units, |p| unit_of(&p.text, at.off));
        Some(end.saturating_sub(units)..end)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = None;
    }

    fn replace_text_in_range(&mut self, range: Option<std::ops::Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.take_named(range);
        self.typed(text, false, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<std::ops::Range<usize>>, text: &str, _: Option<std::ops::Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.take_named(range);
        self.typed(text, true, cx);
    }

    fn bounds_for_range(&mut self, _: std::ops::Range<usize>, spot: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(spot)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use wordcraft_doc::props::VertAlign;
    use wordcraft_doc::StoryRef;

    /// Turned to two kinds of header, the even pages' is empty till it is written.
    #[test]
    fn an_even_page_has_a_header_of_its_own() {
        let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::new());
        s.run("insert.pageBreak", &serde_json::json!({})).unwrap();
        s.run("insert.header", &serde_json::json!({"text": "Odd"})).unwrap();
        let shown = |s: &mut wordcraft_engine::Session| s.layout().pages.iter().map(|p| p.header_story.is_some()).collect::<Vec<_>>();
        assert_eq!(shown(&mut s), [true, true]);
        s.run("layout.differentOddEven", &serde_json::json!({})).unwrap();
        assert_eq!(shown(&mut s), [true, false]);
    }

    /// Wherever a page ends, no heading is left at its foot without its paragraph.
    #[test]
    fn a_heading_goes_with_the_paragraph_under_it() {
        for lines in 20..60 {
            let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::new());
            let words = "words enough for a second line of the page ".repeat(4);
            s.run("document.setText", &serde_json::json!({ "text": format!("{}Chapter\nPart\n{words}", "A line.\n".repeat(lines)) })).unwrap();
            for (at, style) in [(lines, "Heading1"), (lines + 1, "Heading2")] {
                s.sel = wordcraft_engine::Selection::caret(wordcraft_doc::Pos::body(at, 0));
                s.run("para.style", &serde_json::json!({ "style": style })).unwrap();
            }
            let layout = s.layout();
            let page = |at: usize| layout.caret_on(&wordcraft_doc::Pos::body(at, 0), 0).unwrap().page;
            assert_eq!((page(lines), page(lines + 1)), (page(lines + 2), page(lines + 2)), "{lines}");
        }
    }

    /// Places the system names are in its units: a letter past an emoji is two on.
    #[test]
    fn letters_are_named_in_the_systems_units() {
        let text = "a\u{1F600}中b";
        assert_eq!([0, 1, 3, 4, 5].map(|u| super::byte_of(text, u)), [0, 1, 5, 8, 9]);
        assert_eq!([0, 1, 5, 8, 9].map(|b| super::unit_of(text, b)), [0, 1, 3, 4, 5]);
    }

    /// Made larger, the same point of the three hundredth page is under the pointer.
    #[test]
    fn a_zoom_holds_a_far_page_where_it_is() {
        let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::new());
        for _ in 0..40 {
            s.run("insert.pageBreak", &serde_json::json!({})).unwrap();
        }
        let layout = s.layout();
        let tops = |zoom| super::WordPane::tops(&layout, zoom);
        let y = tops(1.)[30] + 200.;
        let (x, to) = super::held(&layout.pages, (1., 1.5), |w| (1000. - w).max(0.) / 2., (500., y));
        assert!((to - (tops(1.5)[30] + 300.)).abs() < 0.1 && (x - 500.).abs() < 0.1, "{x} {to}");
        // Between two pages, as far from the one over it.
        let gap = tops(1.)[31] - 4.;
        assert!((super::held(&layout.pages, (1., 0.5), |_| 0., (0., gap)).1 - (tops(0.5)[31] - 4.)).abs() < 0.1);
    }

    /// What nobody touched goes back in the file's own text, and one style
    /// changed is that one alone.
    #[test]
    fn a_letter_typed_changes_no_style_and_no_theme() {
        use std::io::Read as _;
        let part = |bytes: &[u8], name: &str| {
            let mut text = String::new();
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(name).unwrap().read_to_string(&mut text).unwrap();
            text
        };
        for name in ["annual-report.docx", "business-letter.docx", "chinese-notice.docx", "resume-two-column.docx"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name);
            let own = std::fs::read(&path).unwrap();
            let mut s = wordcraft_engine::Session::new(super::read(&path).unwrap());
            s.run("text.insert", &serde_json::json!({"text": "A"})).unwrap();
            let saved = wordcraft_engine::io::save_bytes("a.docx", &s.doc).unwrap();
            for kept in ["word/styles.xml", "word/theme/theme1.xml", "word/numbering.xml", "word/fontTable.xml", "word/webSettings.xml"] {
                assert!(part(&own, kept) == part(&saved, kept), "{name}: {kept}");
            }
            assert!(part(&saved, "word/settings.xml").contains("w:rsidRoot"), "{name}");
            s.run("styles.modify", &serde_json::json!({"style": "Heading 1", "chr": {"size": 31.0}})).unwrap();
            let changed = part(&wordcraft_engine::io::save_bytes("a.docx", &s.doc).unwrap(), "word/styles.xml");
            let themed = |t: &str| t.matches("w:themeColor").count();
            assert!(changed.contains("w:val=\"62\"") && themed(&changed) + 8 > themed(&part(&own, "word/styles.xml")), "{name}");
        }
    }

    /// The raised 2 of an older document's mc², which the file gives by name.
    #[test]
    fn an_older_document_keeps_its_raised_letters() {
        let doc = super::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/annual-report-word97.doc")).unwrap();
        let raised = doc.para_paths(StoryRef::Body).iter().filter_map(|p| doc.para(StoryRef::Body, p)).any(|p| p.run_ranges().any(|(r, props)| props.vert_align == Some(VertAlign::Superscript) && p.text[r].contains('2')));
        assert!(raised);
    }
}
