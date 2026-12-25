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
mod keys;
mod kept;
mod maths;
mod menus;
mod more;
mod parts;
mod patch;
mod proof;
mod ruler;
mod side;
mod strip;
mod tools;

actions!(word, [Bold, AlignLeft, AlignCenter, AlignRight, Leave, NextField, LastField]);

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

/// A document read from the disk, off the main thread.
pub fn read(path: &Path) -> Result<wordcraft_doc::Document, String> {
    let path = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let names = crate::office_faces::for_pages(&bytes);
        // A file that is no zip (an older .doc, an .rtf) is most often in the
        // first three; one that names no face at all is set in the last.
        let names = if names.is_empty() { ["Calibri", "Cambria", "SimSun", "Aptos"].map(String::from).to_vec() } else { names };
        crate::office_faces::bring(names, crate::office_faces::For::Word);
        // The older kind is told by its bytes, whatever its name says.
        let name = if crate::ole::is(&bytes) { "a.doc".into() } else { path.to_string_lossy() };
        let mut doc = wordcraft_engine::io::open_bytes(&name, &crate::ole::mended(&bytes))?;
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
        session.author = t("Author").into();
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
            asked: None,
            said: None,
            pages: crate::ribbon::Kept::new(tools::Tab::Home),
            was_here: None,
            counted: Cell::new(false),
            words: Cell::new(None),
            tally: Default::default(),
            body_at: None,
            grab: None,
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
        self.session.set_document(doc);
        self.session.dirty = false;
        (self.in_file, self.new_header) = (self.session.doc.clone(), None);
        self.composing = None;
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after(cx);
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
        if self.plain_kind() && kept::more_than_plain(&self.session.doc) {
            cx.emit(WordEvent::Said(t("Headers, drawings, equations and comments are kept in a .docx alone.").into()));
        }
        self.mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.after(cx);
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
        self.settle_composing();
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
        self.after(cx);
        done
    }

    /// After anything that may have moved the caret or changed the
    /// document: the caret is lit and in view.
    fn after(&mut self, cx: &mut Context<Self>) {
        self.blink.moved();
        self.caret_in_view();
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
    /// or the middle of the view.
    fn zoom_to(&mut self, to: Fit, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let layout = self.session.layout();
        let was = self.zoom(&layout);
        self.fit = to;
        let by = self.zoom(&layout) / was;
        let view = self.scroll.bounds();
        let p = about.map_or(view.center(), |p| p) - view.origin;
        let off = self.scroll.offset();
        self.scroll.set_offset(point(((off.x - p.x) * by + p.x).min(px(0.)), ((off.y - p.y) * by + p.y).min(px(0.))));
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

    fn caret_in_view(&mut self) {
        let layout = self.session.layout();
        let Some(caret) = layout.caret_on(&self.session.sel.focus, self.session.page_hint) else { return };
        let zoom = self.zoom(&layout);
        let Some(top) = Self::tops(&layout, zoom).get(caret.page).copied() else { return };
        let (y0, y1) = (top + caret.top * zoom, top + (caret.top + caret.height) * zoom);
        let view = f32::from(self.scroll.bounds().size.height);
        if view <= 0. {
            return;
        }
        let mut off = self.scroll.offset();
        let at = -f32::from(off.y);
        let margin = 24f32.min(view / 4.);
        if y0 - margin < at {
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
        match e.click_count {
            2 if self.cross(page, x, y, cx) => {}
            2 => {
                if !self.place(page, x, y, false, cx) {
                    return;
                }
                if !self.take_word(page, x, y) {
                    self.run("select.word", json!({}), cx);
                    self.trim_word();
                }
            }
            n if n >= 3 => {
                if self.session.math.is_none() && !self.here().is_some_and(tools::Here::drawn) {
                    self.run("select.paragraph", json!({}), cx);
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
        let cursor = self.cursor_at(e.position, e.modifiers);
        if cursor != self.cursor {
            self.cursor = cursor;
            cx.notify();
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
            let Some(pos) = self.session.layout().hit(page, x, y, self.session.sel.anchor.story) else { return };
            self.session.page_hint = page;
            self.run("caret.set", json!({"pos": pos, "extend": true}), cx);
        }
    }

    /// Held past the top or the foot, the pages go on that way.
    fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pointer.filter(|_| self.dragging) else { return };
        let view = self.scroll.bounds();
        let past = if p.y < view.top() { p.y - view.top() } else if p.y > view.bottom() { p.y - view.bottom() } else { return };
        let off = self.scroll.offset();
        let to = (off.y - past * 0.3).clamp(-self.scroll.max_offset().y, px(0.));
        if to != off.y {
            self.scroll.set_offset(point(off.x, to));
            self.drag_to(p, cx);
            window.request_animation_frame();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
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
        if cmd && k.key == "g" {
            self.find_step(!m.shift, cx);
            cx.stop_propagation();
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
            self.run(id, params, cx);
            cx.stop_propagation();
            return;
        }
        match (cmd, name) {
            (true, "c") => self.copy(false, cx),
            (true, "x") => self.copy(true, cx),
            (true, "v") if !m.shift && !m.alt => self.paste(cx),
            (true, "v") if m.shift => self.paste_plain(cx),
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
                self.run(id, params, cx);
            }
        }
        cx.stop_propagation();
    }

    /// Tab, which no `on_key_down` hears: the next place of an equation or
    /// the next cell, else a tab typed or a list's line further in.
    fn tab_key(&mut self, back: bool, cx: &mut Context<Self>) {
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
        // Given, and never measured off the last frame: the pages are as
        // wide as their room in the panel's every step.
        self.room.set((self.sheet.0 - self.side.panel.takes()).max(80.));
        let theme = cx.theme().clone();
        let layout = self.session.layout();
        *self.laid.borrow_mut() = Some(layout.clone());
        let zoom = self.zoom(&layout);
        self.draw_pages(&layout, zoom, window, cx);
        let focused = self.focus.is_focused(window);
        let blink = self.blink.caret(focused, window);
        let marks: Rc<Vec<(usize, wordcraft_geom::Rect)>> = Rc::new(if self.here().is_some_and(tools::Here::drawn) { Vec::new() } else { self.lit_rects(&layout) });
        // Every place the find has found, under what is selected.
        let found: Rc<Vec<(usize, wordcraft_geom::Rect)>> = Rc::new(if self.find.open {
            let hits = self.hits(cx);
            hits.iter().take(2000).flat_map(|(a, b)| layout.selection_rects(&self.session.doc, a, b, self.session.page_hint)).collect()
        } else {
            Vec::new()
        });
        let (over, caret) = self.over_pages(&layout);
        let mut wrong = self.proof_lines(&layout, self.in_view(&layout, zoom), cx);
        wrong.retain(|(page, from, to, _)| !over.composes(*page, *from, *to));
        let wrong = Rc::new(wrong);
        let blink = blink.filter(|_| over.frame.is_none());
        let line = self.ruler_line(&layout);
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
            let (places, marks, found, wrong, over, entity, focus) = (self.places.clone(), marks.clone(), found.clone(), wrong.clone(), over.clone(), entity.clone(), focus.clone());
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
                            for (_, r) in found.iter().filter(|(page, _)| *page == ix) {
                                window.paint_quad(fill(at(r), gpui::rgba(0xffd60066)).corner_radii(px(2.)));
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
            .on_action(cx.listener(|this, _: &NextField, _, cx| this.tab_key(false, cx)))
            .on_action(cx.listener(|this, _: &LastField, _, cx| this.tab_key(true, cx)))
            .on_action(cx.listener(|this, _: &Bold, _, cx| {
                this.run("format.bold", json!({}), cx);
            }))
            .on_action(cx.listener(|this, _: &AlignLeft, _, cx| {
                this.run("para.align", json!({"value": "left"}), cx);
            }))
            .on_action(cx.listener(|this, _: &AlignCenter, _, cx| {
                this.run("para.align", json!({"value": "center"}), cx);
            }))
            .on_action(cx.listener(|this, _: &AlignRight, _, cx| {
                this.run("para.align", json!({"value": "right"}), cx);
            }))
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
                .children(side_ruler)
                .scrollbar(&self.scroll, gpui_component::scroll::ScrollbarAxis::Both)
                .children(find),
            )
            .children(comment))
            // Its fields hear their own keys.
            .children(ask)
    }
}

impl EntityInputHandler for WordPane {
    fn text_for_range(&mut self, range: std::ops::Range<usize>, _: &mut Option<std::ops::Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let units: Vec<u16> = self.composing.as_ref().map(|(_, _, text)| text.encode_utf16().collect()).unwrap_or_default();
        Some(String::from_utf16_lossy(units.get(range.start.min(units.len())..range.end.min(units.len())).unwrap_or(&[])))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let at = self.composing.as_ref().map(|(_, _, text)| text.encode_utf16().count()).unwrap_or(0);
        Some(UTF16Selection { range: at..at, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.composing.as_ref().map(|(_, _, text)| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = None;
    }

    fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(text, false, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: Option<std::ops::Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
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
