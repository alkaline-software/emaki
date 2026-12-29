//! A file made into another: a sheet with the pages it will have on one side
//! and what it is made into and how on the other, for every kind of file, and
//! printing. What is made is what the file holds now, changes and all; the
//! file itself is never written. A preview is read back from what was made
//! (`export/make.rs`), off the window's thread, and a newer asking ends an
//! older one. `docs/export.md`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use file_core::export::{self as core, Links, Options};
use file_core::pdf_marks::Protect;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use serde::{Deserialize, Serialize};

use crate::i18n::{phrase, t, tf};
use crate::menu::Entry;
use crate::pane::{FileBody, Pane};
use crate::reader::owner::Forbid;
use crate::viewer::{Export, Print, Viewer, ViewerEvent};
use crate::widgets::{anchor, chosen as lit_as, float_shadow, hover_layer, lit, mix, press_off, small_pill, swallow_click, Anchors, Motion, Press, SLIDE};

pub mod code;
mod make;
pub(crate) mod paper;
mod web;

pub use make::{DeckHow, Kind};
use make::{Dress, File, How, Made, Shown, Step};
pub(crate) use make::Source;

pub(crate) const CONTEXT: &str = "ExportSheet";

actions!(export, [ExportNow, PagePrev, PageNext, Leave]);

pub fn bind_keys(cx: &mut App) {
    let here = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", ExportNow, here),
        KeyBinding::new("left", PagePrev, Some("ExportSheet && !Input")),
        KeyBinding::new("right", PageNext, Some("ExportSheet && !Input")),
        KeyBinding::new("escape", Leave, here),
        // Bound where the keyboard is, or the window's own come first.
        KeyBinding::new("secondary-p", Print, here),
        KeyBinding::new("secondary-shift-e", Export, here),
    ]);
}

/// What a file is made into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Pdf,
    Picture,
    Word,
    Rtf,
    Odt,
    Excel,
    Csv,
    PowerPoint,
    Web,
    Markdown,
    Plain,
    Json,
    Script,
}

impl Form {
    const ALL: [Form; 13] = [Form::Pdf, Form::Picture, Form::Word, Form::Rtf, Form::Odt, Form::Excel, Form::Csv, Form::PowerPoint, Form::Web, Form::Markdown, Form::Plain, Form::Json, Form::Script];

    fn key(self) -> &'static str {
        match self {
            Form::Pdf => "pdf",
            Form::Picture => "picture",
            Form::Word => "word",
            Form::Rtf => "rtf",
            Form::Odt => "odt",
            Form::Excel => "excel",
            Form::Csv => "csv",
            Form::PowerPoint => "powerpoint",
            Form::Web => "web",
            Form::Markdown => "markdown",
            Form::Plain => "plain",
            Form::Json => "json",
            Form::Script => "script",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Form::Pdf => "PDF",
            Form::Picture => t("Image"),
            Form::Word => "Word",
            Form::Rtf => "RTF",
            Form::Odt => "ODT",
            Form::Excel => "Excel",
            Form::Csv => "CSV",
            Form::PowerPoint => "PowerPoint",
            Form::Web => t("Web Page"),
            Form::Markdown => "Markdown",
            Form::Plain => t("Plain Text"),
            Form::Json => "JSON",
            Form::Script => t("Script"),
        }
    }

    /// How its file's name ends; a script's goes by its notebook.
    pub(crate) fn ext(self) -> &'static str {
        match self {
            Form::Pdf => "pdf",
            Form::Picture => "png",
            Form::Word => "docx",
            Form::Rtf => "rtf",
            Form::Odt => "odt",
            Form::Excel => "xlsx",
            Form::Csv => "csv",
            Form::PowerPoint => "pptx",
            Form::Web => "html",
            Form::Markdown => "md",
            Form::Plain => "txt",
            Form::Json => "json",
            Form::Script => "py",
        }
    }
}

/// What each kind of file is made into, the most asked for first. What it is
/// already is left out: that is a save under another name.
pub fn forms(kind: Kind, ext: &str) -> Vec<Form> {
    use Form::*;
    let all: &[Form] = match kind {
        Kind::Text => &[Pdf, Picture, Word, Web, Markdown],
        Kind::Typst => &[Pdf, Picture, Word, Web, Markdown],
        Kind::Notebook => &[Pdf, Picture, Word, Web, Markdown, Script],
        Kind::Code => &[Pdf, Web],
        Kind::Word => &[Pdf, Picture, Word, Rtf, Odt, Web, Markdown, Plain],
        Kind::Book => &[Pdf, Picture, Excel, Csv, Web, Markdown, Json],
        Kind::Table => &[Pdf, Picture, Excel, Csv, Web, Markdown, Json],
        Kind::Deck => &[Pdf, Picture, PowerPoint],
        Kind::Pdf => &[Pdf, Picture, Plain],
        Kind::Web => &[Pdf, Picture],
    };
    let own = |f: &Form| match f {
        Word => matches!(ext, "docx" | "docm"),
        Rtf => ext == "rtf",
        Odt => ext == "odt",
        Excel => matches!(ext, "xlsx" | "xlsm"),
        Csv => ext == "csv",
        PowerPoint => matches!(ext, "pptx" | "pptm"),
        Markdown => matches!(ext, "md" | "markdown" | "mdown" | "mkd"),
        _ => false,
    };
    all.iter().copied().filter(|f| !own(f)).collect()
}

/// What the last file made leaves for the next: what each kind is made into,
/// and what it is printed on. How one file was laid out (a deck's notes, a
/// page on its side, a scale, some of its pages) was for that file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// What each kind was last made into.
    pub forms: BTreeMap<String, String>,
    /// The paper, none until one was chosen: the region's.
    pub paper: Option<String>,
    pub dots: Option<u32>,
    /// Where the last text with no file of its own was put. A file's is
    /// offered beside it.
    pub folder: Option<PathBuf>,
}

impl Kept {
    /// What a file made as this leaves.
    fn made(&mut self, kind: Kind, form: Form, how: &How) {
        self.forms.insert(format!("{kind:?}"), form.key().into());
        // A workbook's paper is its own.
        let paper = match kind {
            Kind::Book => "",
            Kind::Table => &how.book.paper,
            _ => how.text.paper.as_str(),
        };
        if !paper.is_empty() {
            self.paper = Some(paper.into());
        }
        if form == Form::Picture {
            self.dots = Some(how.dots);
        }
    }

    fn form(&self, kind: Kind, forms: &[Form]) -> Option<Form> {
        let last = self.forms.get(&format!("{kind:?}")).and_then(|k| forms.iter().find(|f| f.key() == k));
        last.or(forms.first()).copied()
    }
}

/// What a product asks of the sheet. The plain answer is a product whose files
/// stand by themselves.
#[derive(Clone)]
pub struct Wants {
    /// How a file named in a text is found and read.
    pub links: Arc<dyn Links + Send + Sync>,
    /// Whether what a text links to is set after it, until a person says.
    pub linked: bool,
    /// The faces a text may be set in besides its own, in groups: each by the
    /// name drawn and its family.
    pub faces: Vec<Vec<(SharedString, SharedString)>>,
}

impl Default for Wants {
    fn default() -> Self {
        Wants { links: Arc::new(core::Beside), linked: false, faces: Vec::new() }
    }
}

/// What a text links to, found as the product finds what a note names.
pub struct Named(pub Arc<dyn file_core::notes::Notes>);

impl Links for Named {
    fn find(&self, from: &std::path::Path, name: &str) -> Option<PathBuf> {
        if name.contains("://") && !name.starts_with("file://") {
            return None;
        }
        self.0.find(from, name).filter(|f| self.0.at_hand(f)).or_else(|| core::Beside.find(from, name))
    }

    fn read(&self, path: &std::path::Path) -> Option<core::Reads> {
        core::read_plain(path)
    }
}

/// A text with no file, in markdown: what a product has written of its own
/// (`Viewer::export_words`).
#[derive(Clone)]
pub struct Words {
    /// What it is called, and its file until another name is given.
    pub title: String,
    pub text: Arc<str>,
}

/// The face a table and a sheet's headings are set in where they name none:
/// the first of these the machine has.
pub(crate) fn sans() -> String {
    static KEPT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| ["Helvetica Neue", "Segoe UI", "Arial", "Noto Sans", "DejaVu Sans"].iter().find(|f| wordcraft_fonts::FontDb::global().has_family(f)).copied().unwrap_or("Carlito").into()).clone()
}

/// The sheet at its largest, and what is kept clear round it.
const SHEET: (f32, f32) = (960., 690.);
const CLEAR: f32 = 24.;
/// Clear of a Mac's three buttons, however small the window.
const TOP: f32 = 44.;
const SIDE: f32 = 372.;
/// A window narrower than this has the preview over the choices.
const NARROW: f32 = 640.;
/// The room round the page, and the row under it.
const PAD: f32 = 28.;
const PAGER: f32 = 44.;
/// Every control at the sheet's right is one width, so their edges line up
/// and a choice's words move nothing; the pager's words the same.
const CONTROL: f32 = 186.;
const PAGER_WORDS: f32 = 140.;
/// How tall a format's tile is, and how many stand in a row.
const TILE: f32 = 54.;
const TILES: usize = 4;
/// A run of presses is one making.
const SETTLE: Duration = Duration::from_millis(50);
/// How long work goes on with no sign of it.
const QUIET: Duration = Duration::from_millis(350);
/// How fine a picture of a page may be, in dots to the inch.
const DOTS: [(&str, u32); 3] = [("96", 96), ("150", 150), ("300", 300)];

const PAPERS: &[(&str, &str)] = &[("a4", "A4"), ("letter", phrase("Letter")), ("legal", phrase("Legal")), ("a5", "A5"), ("a3", "A3"), ("tabloid", phrase("Tabloid"))];
const LAYOUTS: &[(&str, &str)] = &[("slides", phrase("Slides")), ("notes", phrase("Slides and notes")), ("2", ""), ("3", ""), ("4", ""), ("6", ""), ("9", "")];

/// A part of a page's height, and how much of it: from where, how far.
struct Strip {
    image: Arc<RenderImage>,
    from: f32,
    tall: f32,
}

/// How many rows of pixels a strip has at most.
const STRIP: usize = 4096;

/// A page drawn, with its size in points.
struct Drawn {
    /// From its top down: a long one is in more than one, as the screen takes
    /// no picture past a size.
    strips: Vec<Strip>,
    size: (f32, f32),
    serial: u64,
}

pub(crate) struct ExportSheet {
    kind: Kind,
    source: Arc<Source>,
    dress: Arc<Dress>,
    forms: Vec<Form>,
    form: Form,
    how: How,
    folder: PathBuf,
    window: AnyWindowHandle,
    /// The latest making asked for; an answer to an older one is dropped, and
    /// the older one told to end.
    serial: u64,
    stop: Arc<AtomicBool>,
    made: Option<(u64, Arc<Made>)>,
    error: Option<String>,
    /// Since when it is being made, and how far it is.
    began: std::time::Instant,
    share: f32,
    page: usize,
    drawing: u64,
    shown: Option<Drawn>,
    under: Option<Drawn>,
    room: (f32, f32),
    scale: f32,
    scroll: ScrollHandle,
    page_scroll: ScrollHandle,
    pages: Entity<InputState>,
    /// What a PDF is locked with as it is written, and the two fields its passwords are typed in: never kept.
    lock: Protect,
    words: [Entity<InputState>; 2],
    focus: FocusHandle,
    anchors: Anchors,
    motion: Motion,
    _subs: Vec<Subscription>,
}

/// How large the sheet is in this window, and the room in it for the page.
fn sizes(window: &Window) -> ((f32, f32), (f32, f32), bool) {
    let view = window.viewport_size();
    let (w, h) = ((f32::from(view.width) - CLEAR * 2.).min(SHEET.0), (f32::from(view.height) - TOP - CLEAR).min(SHEET.1));
    if w < NARROW {
        let page = (h * 0.42 - PAD - PAGER).max(60.);
        return ((w, h), ((w - PAD * 2.).max(60.), page), true);
    }
    ((w, h), ((w - SIDE - PAD * 2.).max(80.), (h - PAD - PAGER).max(80.)), false)
}

/// How large a page stands in the room: whole, or one as long as its file as
/// wide as the room, the rest a scroll away.
fn fit((w, h): (f32, f32), room: (f32, f32), long: bool) -> f32 {
    if long { room.0 / w } else { (room.0 / w).min(room.1 / h) }
}

impl Viewer {
    /// Whether the file showing can be made into another.
    pub fn exports(&self, cx: &App) -> bool {
        self.words.is_some() || self.pane().is_some_and(|p| match p.read(cx).view.as_ref().map(|v| &v.body) {
            Some(FileBody::Word) => p.read(cx).word_here().is_some(),
            Some(FileBody::Deck) => p.read(cx).deck().is_some(),
            Some(FileBody::Grid(_)) => p.read(cx).grid().is_some(),
            Some(FileBody::Pdf) => p.read(cx).reader.as_ref().is_some_and(|r| r.read(cx).is_open()),
            Some(FileBody::Html(_)) => web::HERE,
            Some(FileBody::Markdown(_) | FileBody::Notebook(_) | FileBody::Code(..)) => true,
            _ => false,
        })
    }

    /// The sheet for a text of the product's own, in a viewer that shows no
    /// file, or away where it is out. It is offered as Markdown too, being no
    /// file yet.
    pub fn export_words(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.words = Some(words);
        self.export(window, cx);
    }

    /// Whether the sheet is out.
    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    /// The sheet over the file showing, or away where it is out.
    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export.is_some() {
            return self.close_export(window, cx);
        }
        // Anything made of it is a copy of it.
        if self.reader_forbids(Forbid::Copy, cx) {
            return;
        }
        let Some((source, dress, kind)) = self.taken(cx) else { return };
        // A text of the product's own is no file: nothing it is already, and no
        // folder it is in.
        let (ext, own) = match self.pane() {
            Some(pane) => {
                let p = pane.read(cx);
                (p.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase(), p.path.parent().filter(|_| p.untitled.is_none()).map(PathBuf::from))
            }
            None => Default::default(),
        };
        let kept = crate::kept().export.unwrap_or_default();
        let folder = own.or_else(|| kept.folder.clone()).filter(|f| f.is_dir()).unwrap_or_else(file_core::paths::home);
        let forms = forms(kind, &ext);
        let Some(form) = kept.form(kind, &forms) else { return };
        let mut how = Self::how(&source, &dress, &kept);
        let pages = cx.new(|cx| InputState::new(window, cx).placeholder(t("All")));
        // The pages chosen of a PDF are those asked for first.
        if kind == Kind::Pdf {
            how.pages = self.pane().and_then(|p| Some(p.read(cx).reader.as_ref()?.read(cx).picked_typed())).unwrap_or_default();
            pages.update(cx, |s, cx| s.set_value(how.pages.clone(), window, cx));
        }
        let words = [0, 1].map(|_| cx.new(|cx| InputState::new(window, cx).masked(true)));
        let mut subs = vec![cx.subscribe_in(&pages, window, |this, field, ev: &InputEvent, window, cx| {
            let typed = field.read(cx).value().to_string();
            match ev {
                InputEvent::Change if this.export.as_ref().is_some_and(|s| s.how.pages != typed) => this.set_export(|h| h.pages = typed, cx),
                InputEvent::PressEnter { .. } => this.export_now(window, cx),
                _ => {}
            }
        })];
        subs.extend(words.iter().enumerate().map(|(n, word)| {
            cx.subscribe_in(word, window, move |this, field, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let typed = field.read(cx).value().to_string();
                    if let Some(sheet) = this.export.as_mut() {
                        *(if n == 0 { &mut sheet.lock.open } else { &mut sheet.lock.owner }) = typed;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => this.export_now(window, cx),
                _ => {}
            })
        }));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.export = Some(Box::new(ExportSheet {
            kind,
            source: Arc::new(source),
            dress: Arc::new(dress),
            forms,
            form,
            how,
            folder,
            window: window.window_handle(),
            serial: 0,
            stop: Default::default(),
            made: None,
            error: None,
            began: std::time::Instant::now(),
            share: 0.,
            page: 0,
            drawing: 0,
            shown: None,
            under: None,
            room: sizes(window).1,
            scale: window.scale_factor(),
            scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            pages,
            lock: Protect::default(),
            words,
            focus,
            anchors: Default::default(),
            motion: Motion::default(),
            _subs: subs,
        }));
        self.make_export(cx);
        cx.notify();
    }

    /// The file showing as it stands, and what it is dressed in.
    fn taken(&self, cx: &mut Context<Self>) -> Option<(Source, Dress, Kind)> {
        if !self.exports(cx) {
            return None;
        }
        if let Some(words) = self.words.clone().filter(|_| self.pane().is_none()) {
            let source = Source::Text { text: ropey::Rope::from_str(&words.text), path: file_core::paths::home().join("words.md"), kind: Kind::Text };
            return Some((source, Self::dress(words.title, cx), Kind::Text));
        }
        let pane = self.pane()?.clone();
        let (path, name) = {
            let p = pane.read(cx);
            (p.path.clone(), p.name())
        };
        let text = |p: &Pane, cx: &App| {
            let held = p.editor.as_ref().filter(|ed| ed.path == p.path).map(|ed| ed.state.read(cx).text().clone());
            held.or_else(|| p.view.as_ref()?.source.as_ref().map(|s| ropey::Rope::from_str(s)))
        };
        let body = pane.read(cx).view.as_ref()?.body.clone();
        let mut titled = false;
        let (source, kind) = match body {
            FileBody::Word => (pane.read(cx).word_here()?.update(cx, |w, _| w.for_export()), Kind::Word),
            FileBody::Deck => (pane.read(cx).deck()?.read(cx).for_export()?, Kind::Deck),
            FileBody::Grid(_) => {
                let grid = pane.read(cx).grid()?.clone();
                let source = grid.read(cx).for_export(cx)?;
                let kind = if matches!(source, Source::Book { .. }) { Kind::Book } else { Kind::Table };
                (source, kind)
            }
            FileBody::Pdf => {
                let reader = pane.read(cx).reader.as_ref()?.read(cx);
                let unsaved = if reader.dirty() { reader.draft() } else { None };
                (Source::Pdf { doc: reader.doc()?.clone(), path: path.clone(), unsaved, now: reader.for_export() }, Kind::Pdf)
            }
            FileBody::Html(shown) => (Source::Web { text: text(pane.read(cx), cx).unwrap_or_else(|| ropey::Rope::from_str(&shown)), path: path.clone() }, Kind::Web),
            FileBody::Code(shown, lang, _) => {
                titled = true;
                (Source::Code { text: text(pane.read(cx), cx).unwrap_or_else(|| ropey::Rope::from_str(&shown)), lang }, Kind::Code)
            }
            FileBody::Notebook(_) => (Source::Text { text: text(pane.read(cx), cx)?, path: path.clone(), kind: Kind::Notebook }, Kind::Notebook),
            FileBody::Markdown(shown) => {
                let kind = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("typ")) { Kind::Typst } else { Kind::Text };
                (Source::Text { text: text(pane.read(cx), cx).unwrap_or_else(|| ropey::Rope::from_str(&shown)), path: path.clone(), kind }, kind)
            }
            _ => return None,
        };
        let stem = std::path::Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().to_string());
        Some((source, Self::dress(if titled { name } else { stem }, cx), kind))
    }

    /// The faces and the inks of the window now, for what is called `title`.
    fn dress(title: String, cx: &App) -> Dress {
        let theme = cx.theme().clone();
        let hex = |c: Hsla| {
            // On paper: a shade made for a dark page is brought down.
            let c = Rgba::from(Hsla { l: c.l.min(0.42), ..c });
            format!("#{:02x}{:02x}{:02x}", (c.r * 255.) as u8, (c.g * 255.) as u8, (c.b * 255.) as u8)
        };
        let behind: Vec<String> = crate::fonts::behind_words(cx).fallback_list().to_vec();
        let near = |family: SharedString| std::iter::once(family.to_string()).chain(behind.first().cloned()).collect::<Vec<_>>();
        let look = core::Look { words: near(crate::fonts::words_family(cx)), code: near(theme.mono_font_family.clone()), fallbacks: behind.iter().skip(1).cloned().collect(), accent: hex(theme.primary), link: hex(theme.link) };
        // Code's inks are the light appearance's, whichever the window has.
        let inks = Arc::new(gpui_component::highlighter::HighlightTheme { name: "paper".into(), appearance: gpui_component::ThemeMode::Light, style: theme.light_theme.highlight.clone().unwrap_or_default() });
        let wants = crate::host().map(|h| h.export()).unwrap_or_default();
        Dress { look, inks, links: wants.links, title, region: core::paper_of_locale(&crate::sys::locale()) }
    }

    /// How a file is made until something else is asked: plainly, on the
    /// person's paper, whatever the last one was, and a workbook as it says
    /// itself.
    fn how(source: &Source, dress: &Dress, kept: &Kept) -> How {
        let wants = crate::host().map(|h| h.export()).unwrap_or_default();
        let text = Options { attached: wants.linked, paper: kept.paper.clone().unwrap_or_default(), ..Default::default() };
        let book = match source {
            Source::Book { wb, .. } => wb.sheet(wb.active_sheet).map(|s| crate::sheet::on_paper::How::of(&s.print, dress.region)).unwrap_or_default(),
            _ => crate::sheet::on_paper::How { paper: kept.paper.clone().unwrap_or_else(|| dress.region.into()), margins: "normal".into(), fit: "width".into(), lines: true, numbers: true, ..Default::default() },
        };
        let marked = matches!(source, Source::Word { marked: true, .. });
        How { text, code: Default::default(), book, deck: Default::default(), marked, said: false, dots: kept.dots.unwrap_or(150), pages: String::new(), face: String::new() }
    }

    pub(crate) fn close_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.export.take() else { return };
        sheet.stop.store(true, Ordering::Relaxed);
        for strip in sheet.shown.into_iter().chain(sheet.under).flat_map(|d| d.strips) {
            cx.drop_image(strip.image, Some(window));
        }
        // What was made can be large, and Typst keeps what it set.
        let (made, source) = (sheet.made, sheet.source);
        cx.background_spawn(async move {
            drop((made, source));
            core::forget();
        })
        .detach();
        if let Some(pane) = self.pane() {
            pane.update(cx, |p, _| p.focus_due = true);
        }
        cx.notify();
    }

    /// Something asked otherwise, of this file: made anew.
    fn set_export(&mut self, change: impl FnOnce(&mut How), cx: &mut Context<Self>) {
        let Some(sheet) = self.export.as_mut() else { return };
        change(&mut sheet.how);
        self.make_export(cx);
        cx.notify();
    }

    fn set_form(&mut self, form: Form, cx: &mut Context<Self>) {
        let Some(sheet) = self.export.as_mut().filter(|s| s.form != form) else { return };
        sheet.form = form;
        sheet.page = 0;
        self.set_export(|_| {}, cx);
    }

    fn make_export(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.export.as_mut() else { return };
        sheet.stop.store(true, Ordering::Relaxed);
        sheet.stop = Default::default();
        sheet.serial += 1;
        sheet.share = 0.;
        sheet.began = std::time::Instant::now();
        let (serial, window) = (sheet.serial, sheet.window);
        let (source, form, how, dress, stop) = (sheet.source.clone(), sheet.form, sheet.how.clone(), sheet.dress.clone(), sheet.stop.clone());
        let (go_on, mut told) = going(stop.clone());
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(share) = told.next().await {
                let here = this.update(cx, |v, cx| {
                    let Some(sheet) = v.export.as_mut().filter(|s| s.serial == serial) else { return false };
                    sheet.share = share;
                    cx.notify();
                    true
                });
                if !here.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        // A sign of it, once it takes long enough to want one.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(QUIET + Duration::from_millis(20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let made = made(source, form, how, dress, go_on, window, cx).await;
            let _ = this.update(cx, |v, cx| {
                let Some(sheet) = v.export.as_mut().filter(|e| e.serial == serial) else { return };
                match made {
                    Ok(made) => {
                        sheet.page = sheet.page.min(made.len().saturating_sub(1));
                        sheet.made = Some((serial, Arc::new(made)));
                        sheet.error = None;
                        v.draw_export(cx);
                    }
                    Err(why) => sheet.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The page showing, drawn at the screen's own pixels.
    fn draw_export(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.export.as_mut() else { return };
        let Some((_, made)) = sheet.made.clone() else { return };
        let page = sheet.page;
        let Some(size) = made.size(page) else { return };
        sheet.drawing += 1;
        let drawing = sheet.drawing;
        let pixels = fit(size, sheet.room, made.long) * sheet.scale;
        cx.spawn(async move |this, cx| {
            let strips = cx
                .background_spawn(async move {
                    let mut drawn = made.draw(page, pixels)?;
                    crate::widgets::blue_first(&mut drawn.rgba);
                    let (row, all) = (drawn.width as usize * 4, drawn.height as f32);
                    let mut from = 0.;
                    let strips = drawn.rgba.chunks(row * STRIP).map(|part| {
                        let tall = (part.len() / row) as f32;
                        let buffer = image::RgbaImage::from_raw(drawn.width, tall as u32, part.to_vec())?;
                        let strip = Strip { image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])), from: from / all, tall: tall / all };
                        from += tall;
                        Some(strip)
                    });
                    strips.collect::<Option<Vec<_>>>()
                })
                .await;
            let Some(strips) = strips else { return };
            let _ = this.update(cx, |v, cx| {
                let Some(sheet) = v.export.as_mut().filter(|e| e.drawing == drawing) else {
                    strips.into_iter().for_each(|s| cx.drop_image(s.image, None));
                    return;
                };
                let old = sheet.under.take();
                sheet.under = sheet.shown.take();
                sheet.shown = Some(Drawn { strips, size, serial: drawing });
                if let Some(old) = old {
                    old.strips.into_iter().for_each(|s| cx.drop_image(s.image, None));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn turn_export(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(sheet) = self.export.as_mut() else { return };
        let Some((_, made)) = &sheet.made else { return };
        let to = sheet.page.saturating_add_signed(by).min(made.len().saturating_sub(1));
        if to != sheet.page {
            sheet.page = to;
            sheet.page_scroll.set_offset(Point::default());
            self.draw_export(cx);
            cx.notify();
        }
    }

    /// What was made, once it is what was last asked for.
    fn export_ready(&self) -> Option<Arc<Made>> {
        let sheet = self.export.as_ref()?;
        sheet.made.as_ref().filter(|(serial, _)| *serial == sheet.serial && sheet.error.is_none()).map(|(_, made)| made.clone())
    }

    /// Where to and under what name, from the file panel. Let be, the sheet is
    /// as it was.
    fn export_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(made) = self.export_ready() else { return };
        let Some(sheet) = self.export.as_ref() else { return };
        // A lock is its owner's to take off.
        if sheet.form == Form::Pdf && self.reader_forbids(Forbid::Unlock, cx) {
            return self.close_export(window, cx);
        }
        let Some(sheet) = self.export.as_ref() else { return };
        let ext = sheet.ext();
        let many = matches!(made.file, File::Pictures(_)) && made.len() > 1;
        // A text's own title may hold what no file's name does.
        let stem = if self.words.is_some() { sheet.dress.title.replace(['/', '\\', ':'], "-") } else { sheet.dress.title.clone() };
        // Pictures of many pages go in a folder of this name.
        let name = if many { stem } else { format!("{stem}.{ext}") };
        let icon = "icons/file-export.svg";
        let ask = file_browser::Ask::new("export", file_browser::Want::Save { name }, t("Export"), icon, t("Export")).start(Some(sheet.folder.clone())).takes(move |name| many || name.rsplit_once('.').is_none_or(|(_, e)| e.eq_ignore_ascii_case(ext)));
        let answer = file_browser::ask(ask, cx);
        cx.spawn_in(window, async move |this, cx| {
            let chosen = answer.await.ok().flatten().and_then(|a| a.files().into_iter().next());
            if let Some(path) = chosen {
                let _ = this.update_in(cx, |v, window, cx| v.export_to(path, window, cx));
            }
        })
        .detach();
    }

    /// What was made written where it was asked for, the sheet away.
    pub(crate) fn export_to(&mut self, chosen: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(made) = self.export_ready() else { return };
        let Some(sheet) = self.export.as_ref() else { return };
        let (kind, form, how, lock) = (sheet.kind, sheet.form, sheet.how.clone(), sheet.lock.clone());
        let many = matches!(made.file, File::Pictures(_)) && made.len() > 1;
        let to = if many { chosen.with_extension("") } else { core::finished(&chosen, sheet.ext()) };
        // Offered to the next text with no file of its own.
        let folder = to.parent().map(PathBuf::from).filter(|_| self.pane().is_none());
        self.close_export(window, cx);
        self.say_making(t("Exporting…"), cx);
        let wrote = cx.background_spawn(async move {
            let go_on: make::GoOn = Arc::new(|_| true);
            make::put(&made, form, &to, &lock, &go_on)
        });
        cx.spawn(async move |this, cx| {
            let wrote = wrote.await;
            let _ = this.update(cx, |v, cx| {
                v.making = None;
                match wrote {
                    Ok(file) => {
                        // Only now: one looked at and let be leaves nothing.
                        crate::on(|k| {
                            let kept = k.export.get_or_insert_default();
                            kept.made(kind, form, &how);
                            if let Some(folder) = folder {
                                kept.folder = Some(folder);
                            }
                        });
                        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        cx.emit(ViewerEvent::Made { words: tf("Exported {name}", &[("name", &name)]), file });
                    }
                    Err(why) => cx.emit(ViewerEvent::Bad(tf("The file was not made: {why}", &[("why", &why)]))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Work goes on with no sheet to show it: said once it has gone on for a
    /// while.
    fn say_making(&mut self, words: &'static str, cx: &mut Context<Self>) {
        self.making = Some((words, std::time::Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(QUIET + Duration::from_millis(20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The file through the system's printing: what the sheet shows where it
    /// is out and shows pages of paper, else as the sheet would open.
    pub fn print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making.is_some() || self.reader_forbids(Forbid::Print, cx) {
            return;
        }
        let handle = window.window_handle();
        let ready = self.export_ready().filter(|m| !m.long && matches!(m.shown, Shown::Made(_)));
        if let Some(made) = ready {
            let title = self.export.as_ref().map(|s| s.dress.title.clone()).unwrap_or_default();
            return self.to_printer(&made, title, window, cx);
        }
        let taken = match self.export.as_ref() {
            Some(sheet) => Some((sheet.source.clone(), sheet.dress.clone(), sheet.how.clone())),
            None => self.taken(cx).map(|(source, dress, _)| {
                let how = Self::how(&source, &dress, &crate::kept().export.unwrap_or_default());
                (Arc::new(source), Arc::new(dress), how)
            }),
        };
        let Some((source, dress, how)) = taken else { return };
        // A PDF is printed as it is, with what waits to be saved in it.
        if let Source::Pdf { path, unsaved, now, doc } = &*source {
            let (path, unsaved, title) = (path.clone(), unsaved.clone(), dress.title.clone());
            // The system's printing opens nothing that is locked.
            let locked = now.clone().filter(|(base, _)| base.locked()).map(|now| (now, doc.len()));
            let read = cx.background_spawn(async move {
                match locked {
                    Some(((base, edits), all)) => crate::reader::owner::apart(&base, &edits, &(0..all).collect::<Vec<_>>()),
                    None => unsaved.map_or_else(|| std::fs::read(path).map_err(|e| e.to_string()), |file| file.bytes()),
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                let read = read.await;
                let _ = this.update_in(cx, |_, window, cx| {
                    let went = read.map(|bytes| crate::sys::print_pdf(window, &bytes, &title, None));
                    match went {
                        Ok(true) => {}
                        Ok(false) => cx.emit(ViewerEvent::Bad(t("This file could not be printed.").into())),
                        Err(why) => cx.emit(ViewerEvent::Bad(tf("The file was not made: {why}", &[("why", &why)]))),
                    }
                });
            })
            .detach();
            return;
        }
        self.say_making(t("Preparing to print…"), cx);
        let title = dress.title.clone();
        let (go_on, _) = going(Default::default());
        cx.spawn_in(window, async move |this, cx| {
            let made = made(source, Form::Pdf, how, dress, go_on, handle, cx).await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.making = None;
                match made {
                    Ok(made) => v.to_printer(&made, title, window, cx),
                    Err(why) => cx.emit(ViewerEvent::Bad(tf("The file was not made: {why}", &[("why", &why)]))),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn to_printer(&mut self, made: &Made, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Shown::Made(pages) = &made.shown else { return };
        if !crate::sys::print_pdf(window, pages.bytes(), &title, pages.size(0)) {
            cx.emit(ViewerEvent::Bad(t("This file could not be printed.").into()));
        }
    }

    /// Whether the owner of the PDF showing forbids it, which is said over its pages.
    fn reader_forbids(&self, what: Forbid, cx: &mut Context<Self>) -> bool {
        let reader = self.pane().and_then(|p| p.read(cx).reader.clone());
        reader.is_some_and(|r| r.update(cx, |r, cx| r.forbidden(what, cx)))
    }

    /// A choice of a menu the sheet dropped.
    pub(crate) fn pick_export(&mut self, what: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_string();
        let book = self.export.as_ref().is_some_and(|s| matches!(s.kind, Kind::Book | Kind::Table));
        match what {
            "export-paper" if book => self.set_export(|h| h.book.paper = id, cx),
            "export-paper" => self.set_export(|h| h.text.paper = id, cx),
            "export-face" => self.set_export(|h| h.face = id, cx),
            "export-layout" => self.set_export(|h| h.deck.layout = id, cx),
            _ => {}
        }
        if let Some(sheet) = &self.export {
            window.focus(&sheet.focus, cx);
        }
    }

    /// One step of a script's: `form:pdf`, `paper:a5`, `to:<path>`.
    pub(crate) fn export_step(&mut self, with: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (key, value) = with.split_once(':').unwrap_or((with, ""));
        let on = value == "on";
        let value = value.to_string();
        let book = self.export.as_ref().is_some_and(|s| matches!(s.kind, Kind::Book | Kind::Table));
        match key {
            "" => self.export(window, cx),
            "print" => self.print(window, cx),
            "form" => {
                if let Some(form) = Form::ALL.into_iter().find(|f| f.key() == value) {
                    self.set_form(form, cx);
                }
            }
            "paper" | "face" | "layout" => self.pick_export(&format!("export-{key}"), &value, window, cx),
            "page" => {
                if let Some(sheet) = self.export.as_mut() {
                    sheet.page = 0;
                }
                self.turn_export(value.parse::<isize>().unwrap_or(1) - 1, cx);
            }
            "to" => self.export_to(value.into(), window, cx),
            // `password:word`, `owner:word`, `print:off`, `copy:off`, `change:off`.
            "password" | "owner" => {
                if let Some(field) = self.export.as_ref().map(|s| s.words[usize::from(key == "owner")].clone()) {
                    field.update(cx, |s, cx| s.set_value(value.clone(), window, cx));
                    if let Some(sheet) = self.export.as_mut() {
                        *(if key == "owner" { &mut sheet.lock.owner } else { &mut sheet.lock.open }) = value;
                    }
                }
            }
            "printing" | "copying" | "changing" => self.set_lock(|l| *(match key { "printing" => &mut l.print, "copying" => &mut l.copy, _ => &mut l.change }) = on, cx),
            "said" => match (&self.export, self.export_ready()) {
                (_, Some(made)) => eprintln!("export: {} pages, first {:?}", made.len(), made.size(0)),
                (Some(sheet), None) => eprintln!("export: not ready, {:?}, {:.2}", sheet.error, sheet.share),
                _ => eprintln!("export: no sheet"),
            },
            _ => self.set_export(
                |h| match key {
                    "landscape" if book => h.book.landscape = on,
                    "landscape" => h.text.landscape = on,
                    "margins" if book => h.book.margins = value,
                    "margins" => h.text.margins = value,
                    "size" => (h.text.size, h.code.size) = (value.parse().unwrap_or(h.text.size), value.parse().unwrap_or(h.code.size)),
                    "name" => (h.text.name, h.code.name) = (on, on),
                    "numbers" if book => h.book.numbers = on,
                    "numbers" => h.text.numbers = on,
                    "contents" => h.text.contents = on,
                    "linked" => h.text.attached = on,
                    "lines" if book => h.book.lines = on,
                    "lines" => h.code.lines = on,
                    "color" => h.code.color = on,
                    "heads" => h.book.heads = on,
                    "fit" => h.book.fit = value,
                    "which" => h.book.which = value,
                    "hidden" => h.deck.hidden = on,
                    "marked" => h.marked = on,
                    "comments" => h.said = on,
                    "pages" => h.pages = value,
                    "dots" => h.dots = value.parse().unwrap_or(h.dots),
                    _ => {}
                },
                cx,
            ),
        }
    }
}

/// What asks whether to go on, and hears how far the work is: told in whole
/// hundredths, so a thousand pages are not a thousand frames.
fn going(stop: Arc<AtomicBool>) -> (make::GoOn, futures::channel::mpsc::UnboundedReceiver<f32>) {
    let (tell, told) = futures::channel::mpsc::unbounded();
    let last = std::sync::atomic::AtomicU32::new(0);
    let go_on: make::GoOn = Arc::new(move |share: f32| {
        let now = (share * 100.) as u32;
        if last.swap(now, Ordering::Relaxed) != now {
            let _ = tell.unbounded_send(share);
        }
        !stop.load(Ordering::Relaxed)
    });
    (go_on, told)
}

/// The file made, the part of it that only the main thread can do with it.
#[allow(clippy::too_many_arguments)]
async fn made(source: Arc<Source>, form: Form, how: How, dress: Arc<Dress>, go_on: make::GoOn, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Made, String> {
    let step = cx.background_spawn(async move { make::begin(&source, form, &how, &dress, &go_on) }).await?;
    match step {
        Step::Made(made) => Ok(made),
        Step::Page { page, paper, file, dots } => {
            let long = paper.is_none();
            let bytes = web::pdf(page, paper, window, cx).await?;
            let shown = cx.background_spawn(async move { core::Pages::made(bytes) }).await?;
            let file = match (file, dots) {
                (Some(bytes), _) => File::Bytes(Arc::new(bytes)),
                (None, Some(dots)) => File::Pictures(dots),
                (None, None) => File::Pages,
            };
            Ok(Made { shown: Shown::Made(shown), file, long })
        }
    }
}

impl ExportSheet {
    fn ext(&self) -> &'static str {
        match (&*self.source, self.form) {
            (Source::Text { text, .. }, Form::Script) => serde_json::from_str(&text.to_string()).map_or("py", |read| make::script_lang(&read).1),
            _ => self.form.ext(),
        }
    }

    /// Whether it has been at it long enough to say so.
    fn working(&self) -> bool {
        self.error.is_none() && self.made.as_ref().is_none_or(|(serial, _)| *serial != self.serial) && self.began.elapsed() >= QUIET
    }

    /// The first paper's size, for the blank sheet before there is a page.
    fn blank(&self) -> (f32, f32) {
        let (name, turned) = match self.kind {
            Kind::Book | Kind::Table => (&self.how.book.paper, self.how.book.landscape),
            Kind::Deck => return (720., 405.),
            _ => (&self.how.text.paper, self.how.text.landscape),
        };
        let (w, h) = core::paper(if name.is_empty() { self.dress.region } else { name }, turned);
        (w as f32, h as f32)
    }
}

// -- the sheet, drawn ---------------------------------------------------------

type Set<T> = fn(&mut How, T);

impl Viewer {
    fn face_name(&self, family: &str) -> SharedString {
        let wants = crate::host().map(|h| h.export()).unwrap_or_default();
        wants.faces.iter().flatten().find(|(_, f)| f == family).map_or_else(|| t("As in the file").into(), |(name, _)| name.clone())
    }

    /// A line of the sheet: what it is at the left, its control at the right.
    fn export_row(&self, name: &'static str, control: AnyElement, applies: bool, last: bool, theme: &gpui_component::Theme) -> AnyElement {
        let row = h_flex().w_full().h(px(38.)).justify_between().items_center().gap(px(12.)).when(!last, |d| d.border_b_1().border_color(theme.border.opacity(0.6))).child(div().text_size(px(13.)).flex_1().min_w_0().truncate().child(name)).child(control);
        // One that does not apply is dimmed where it is, so nothing moves.
        crate::widgets::dimmed(row, !applies)
    }

    /// A pill that drops a menu under it.
    fn export_pill(&self, id: &'static str, words: SharedString, entries: Vec<Entry>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(sheet) = &self.export else { return div().into_any_element() };
        let anchors = sheet.anchors.clone();
        let light = format!("pill-{id}");
        h_flex()
            .id(id)
            .relative()
            .h(px(28.))
            .w(px(CONTROL))
            .justify_between()
            .px(px(12.))
            .gap(px(7.))
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(theme.foreground.opacity(0.16))
            .bg(theme.foreground.opacity(0.06 * lit(&light)))
            .text_size(px(12.5))
            .cursor_pointer()
            .child(anchor(&sheet.anchors, id))
            .child(hover_layer(light))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                // A second press closes what the first opened.
                if this.menus.open.as_ref().is_some_and(|m| m.what == id) {
                    this.menus.close(cx);
                } else if let Some(at) = anchors.borrow().get(id).copied() {
                    this.menus.show_under(id, at, entries.clone());
                }
                cx.notify();
            }))
            .child(div().truncate().child(words))
            .child(Icon::default().path("icons/chevron-down.svg").with_size(px(12.)).text_color(theme.muted_foreground))
            .into_any_element()
    }

    fn export_switch(&self, id: &'static str, on: bool, set: Set<bool>, cx: &mut Context<Self>) -> AnyElement {
        let Some(sheet) = &self.export else { return div().into_any_element() };
        sheet.motion.switch(id, on, Rc::new(move |this: &mut Self, on, _, cx| this.set_export(|h| set(h, on), cx)), cx)
    }

    /// Something of the lock said otherwise: it is put on as the file is written, so nothing is made anew.
    fn set_lock(&mut self, change: impl FnOnce(&mut Protect), cx: &mut Context<Self>) {
        if let Some(sheet) = self.export.as_mut() {
            change(&mut sheet.lock);
            cx.notify();
        }
    }

    /// The rows of a PDF's lock, last among the choices of whatever makes one.
    fn export_lock(&self, cx: &mut Context<Self>) -> Vec<(&'static str, AnyElement, bool)> {
        let Some(sheet) = &self.export else { return Vec::new() };
        let theme = cx.theme().clone();
        let field = |n: usize| {
            let word = &sheet.words[n];
            div().w(px(CONTROL)).h(px(28.)).pl(px(6.)).pr(px(2.)).flex().items_center().rounded_full().border_1().border_color(theme.foreground.opacity(0.16)).child(Input::new(word).appearance(false).small().w_full().when(!word.read(cx).value().is_empty(), |i| i.mask_toggle())).into_any_element()
        };
        let live = sheet.form == Form::Pdf;
        // Only an owner's password holds anyone to these.
        let owned = live && !sheet.lock.owner.is_empty();
        let switch = |id: &'static str, on: bool, set: fn(&mut Protect, bool), cx: &mut Context<Self>| sheet.motion.switch(id, on, Rc::new(move |this: &mut Self, on, _, cx| this.set_lock(|l| set(l, on), cx)), cx);
        vec![
            (t("Password"), field(0), live),
            (t("Owner Password"), field(1), live),
            (t("Printing"), switch("export-may-print", sheet.lock.print, |l, on| l.print = on, cx), owned),
            (t("Copying"), switch("export-may-copy", sheet.lock.copy, |l, on| l.copy = on, cx), owned),
            (t("Changes|allowed"), switch("export-may-change", sheet.lock.change, |l, on| l.change = on, cx), owned),
        ]
    }

    fn export_choice(&self, id: &'static str, choices: Vec<(&'static str, SharedString)>, now: &str, set: Set<&'static str>, cx: &mut Context<Self>) -> AnyElement {
        let Some(sheet) = &self.export else { return div().into_any_element() };
        let current = choices.iter().find(|c| c.0 == now).map_or(choices[0].0, |c| c.0);
        let choices = choices.into_iter().map(|(key, words)| (key, "", words)).collect();
        div().w(px(CONTROL)).child(sheet.motion.segments_of(id, choices, current, true, px(4.), Rc::new(move |this: &mut Self, key, _, cx| this.set_export(|h| set(h, key), cx)), cx)).into_any_element()
    }

    /// The words' size in points, a half at a time.
    fn export_size(&self, value: f32, (least, most): (f32, f32), set: Set<f32>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let (track, plate) = if dark { (theme.tab_bar_segmented, theme.secondary_active) } else { (theme.muted, theme.popover) };
        let step = |id: &'static str, icon: &'static str, to: f32, cx: &mut Context<Self>| {
            let able = to != value;
            div()
                .id(id)
                .relative()
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .when(able, |d| {
                    d.cursor_pointer().child(div().absolute().inset_0().rounded(px(6.)).bg(plate).shadow_sm().opacity(lit(id))).child(hover_layer(id)).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.set_export(|h| set(h, to), cx);
                    }))
                })
                .child(Icon::default().path(icon).with_size(px(13.)).text_color(if able { theme.foreground } else { theme.muted_foreground.opacity(0.5) }))
        };
        let down = step("export-smaller", "icons/minus.svg", (value - 0.5).max(least), cx);
        let up = step("export-larger", "icons/plus.svg", (value + 0.5).min(most), cx);
        let said = if value.fract() == 0. { format!("{value:.0} pt") } else { format!("{value:.1} pt") };
        h_flex().w(px(CONTROL)).h(px(28.)).p(px(3.)).rounded(px(8.)).bg(track).items_center().child(down).child(div().flex_1().text_center().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(said)).child(up).into_any_element()
    }

    /// The choices, in groups. Every one a kind has is there for whatever it
    /// is made into, so choosing a format moves no row.
    fn export_groups(&self, cx: &mut Context<Self>) -> Vec<(&'static str, Vec<AnyElement>)> {
        let Some(sheet) = &self.export else { return Vec::new() };
        let theme = cx.theme().clone();
        let (kind, form, how) = (sheet.kind, sheet.form, sheet.how.clone());
        let region = sheet.dress.region;
        let row = |name: &'static str, control: AnyElement, applies: bool| (name, control, applies);
        let papers = |now: &str| {
            let now = if now.is_empty() { region } else { now };
            let entries = PAPERS.iter().map(|(key, name)| Entry::Choice { id: (*key).into(), icon: "icons/file.svg", label: t(name).into(), picture: false, chosen: *key == now }).collect::<Vec<_>>();
            (SharedString::from(t(PAPERS.iter().find(|p| p.0 == now).map_or("A4", |p| p.1))), entries)
        };
        let ways = || vec![("portrait", t("Portrait").into()), ("landscape", t("Landscape").into())];
        let turned = |on: bool| if on { "landscape" } else { "portrait" };
        let sizes = || vec![("small", t("Small").into()), ("normal", t("Normal").into()), ("large", t("Large").into())];
        let mut groups: Vec<(&'static str, Vec<(&'static str, AnyElement, bool)>)> = Vec::new();
        let picture = form == Form::Picture;
        let dots = |this: &Self, cx: &mut Context<Self>| {
            let now = DOTS.iter().find(|d| d.1 == how.dots).map_or("150", |d| d.0);
            this.export_choice("export-dots", DOTS.iter().map(|(key, _)| (*key, SharedString::from(format!("{key} dpi")))).collect(), now, |h, k| h.dots = k.parse().unwrap_or(150), cx)
        };
        let which = |this: &Self, cx: &mut Context<Self>| {
            let field = this.export.as_ref().map(|s| s.pages.clone());
            let theme = cx.theme().clone();
            div().w(px(CONTROL)).h(px(28.)).px(px(6.)).flex().items_center().rounded_full().border_1().border_color(theme.foreground.opacity(0.16)).children(field.map(|f| Input::new(&f).appearance(false).small().w_full())).into_any_element()
        };
        match kind {
            Kind::Text | Kind::Notebook | Kind::Typst => {
                // A Typst file's pages are as it says.
                let own = kind == Kind::Typst && matches!(form, Form::Pdf | Form::Picture);
                let set = matches!(form, Form::Pdf | Form::Picture | Form::Word | Form::Web) && !own;
                let sheets = matches!(form, Form::Pdf | Form::Word) && !own;
                let on_paper = set && form != Form::Web;
                let (paper, entries) = papers(&how.text.paper);
                groups.push((
                    t("Page"),
                    vec![
                        row(t("Page Size"), self.export_pill("export-paper", paper, entries, cx), on_paper),
                        row(t("Orientation"), self.export_choice("export-turn", ways(), turned(how.text.landscape), |h, k| h.text.landscape = k == "landscape", cx), on_paper),
                        row(t("Margins"), self.export_choice("export-margins", sizes(), &how.text.margins, |h, k| h.text.margins = k.into(), cx), on_paper),
                    ],
                ));
                let wants = crate::host().map(|h| h.export()).unwrap_or_default();
                let mut words = Vec::new();
                if !wants.faces.is_empty() {
                    let mut entries = vec![Entry::Choice { id: "".into(), icon: "icons/file-text.svg", label: t("As in the file").into(), picture: false, chosen: how.face.is_empty() }];
                    for group in wants.faces.iter().filter(|g| !g.is_empty()) {
                        entries.push(Entry::Rule);
                        entries.extend(group.iter().map(|(name, family)| Entry::Choice { id: family.clone(), icon: "icons/typography.svg", label: name.clone(), picture: false, chosen: *family == how.face }));
                    }
                    words.push(row(t("Font"), self.export_pill("export-face", self.face_name(&how.face), entries, cx), set));
                }
                words.push(row(t("Font Size"), self.export_size(how.text.size, (Options::LEAST_SIZE, Options::MOST_SIZE), |h, v| h.text.size = v, cx), set));
                groups.push((t("Text"), words));
                groups.push((
                    t("Include"),
                    vec![
                        row(t("Title"), self.export_switch("export-name", how.text.name, |h, on| h.text.name = on, cx), set),
                        row(t("Page Numbers"), self.export_switch("export-numbers", how.text.numbers, |h, on| h.text.numbers = on, cx), sheets),
                        row(t("Contents"), self.export_switch("export-contents", how.text.contents, |h, on| h.text.contents = on, cx), set),
                        row(t("Linked Files"), self.export_switch("export-linked", how.text.attached, |h, on| h.text.attached = on, cx), set),
                    ],
                ));
            }
            Kind::Code => {
                let sheets = form == Form::Pdf;
                let (paper, entries) = papers(&how.text.paper);
                groups.push((
                    t("Page"),
                    vec![
                        row(t("Page Size"), self.export_pill("export-paper", paper, entries, cx), sheets),
                        row(t("Orientation"), self.export_choice("export-turn", ways(), turned(how.text.landscape), |h, k| h.text.landscape = k == "landscape", cx), sheets),
                        row(t("Margins"), self.export_choice("export-margins", sizes(), &how.text.margins, |h, k| h.text.margins = k.into(), cx), sheets),
                    ],
                ));
                groups.push((t("Text"), vec![row(t("Font Size"), self.export_size(how.code.size, (6., 14.), |h, v| h.code.size = v, cx), true)]));
                groups.push((
                    t("Include"),
                    vec![
                        row(t("Line Numbers"), self.export_switch("export-lines", how.code.lines, |h, on| h.code.lines = on, cx), true),
                        row(t("Colors"), self.export_switch("export-color", how.code.color, |h, on| h.code.color = on, cx), true),
                        row(t("File Name"), self.export_switch("export-name", how.code.name, |h, on| h.code.name = on, cx), true),
                        row(t("Page Numbers"), self.export_switch("export-numbers", how.text.numbers, |h, on| h.text.numbers = on, cx), sheets),
                    ],
                ));
            }
            Kind::Word => {
                let drawn = matches!(form, Form::Pdf | Form::Picture);
                let (changes, comments) = match &*sheet.source {
                    Source::Word { doc, .. } => make::marks(doc),
                    _ => (false, false),
                };
                groups.push((
                    t("Page"),
                    vec![row(t("Pages"), which(self, cx), drawn), row(t("Resolution"), dots(self, cx), picture)],
                ));
                groups.push((
                    t("Include"),
                    vec![
                        row(t("Changes"), self.export_switch("export-marked", how.marked, |h, on| h.marked = on, cx), drawn && changes),
                        row(t("Comments"), self.export_switch("export-comments", how.said, |h, on| h.said = on, cx), drawn && comments),
                    ],
                ));
            }
            Kind::Book | Kind::Table => {
                let drawn = matches!(form, Form::Pdf | Form::Picture | Form::Excel);
                let cells = matches!(form, Form::Csv | Form::Web | Form::Markdown | Form::Json);
                let (paper, entries) = papers(&how.book.paper);
                if kind == Kind::Book {
                    let mut choices = vec![("sheet", t("This Sheet").into()), ("all", t("All").into())];
                    // A block of cells chosen can be made alone.
                    if matches!(&*sheet.source, Source::Book { chosen, .. } if !chosen.is_single()) {
                        choices.push(("chosen", t("Selection").into()));
                    }
                    let now = if cells && how.book.which == "all" { "sheet" } else { how.book.which.as_str() };
                    groups.push((t("Workbook"), vec![row(t("Sheets"), self.export_choice("export-which", choices, now, |h, k| h.book.which = k.into(), cx), form != Form::Excel)]));
                }
                let pages = drawn && form != Form::Excel;
                groups.push((
                    t("Page"),
                    vec![
                        row(t("Page Size"), self.export_pill("export-paper", paper, entries, cx), pages),
                        row(t("Orientation"), self.export_choice("export-turn", ways(), turned(how.book.landscape), |h, k| h.book.landscape = k == "landscape", cx), pages),
                        row(t("Scale"), self.export_choice("export-fit", vec![("", "100%".into()), ("width", t("Fit Width").into()), ("page", t("One Page").into())], &how.book.fit, |h, k| h.book.fit = k.into(), cx), pages),
                        row(t("Resolution"), dots(self, cx), picture),
                    ],
                ));
                groups.push((
                    t("Include"),
                    vec![
                        row(t("Gridlines"), self.export_switch("export-lines", how.book.lines, |h, on| h.book.lines = on, cx), pages),
                        row(t("Headings"), self.export_switch("export-heads", how.book.heads, |h, on| h.book.heads = on, cx), pages),
                        row(t("Page Numbers"), self.export_switch("export-numbers", how.book.numbers, |h, on| h.book.numbers = on, cx), pages),
                    ],
                ));
            }
            Kind::Deck => {
                let sheets = form == Form::Pdf && how.deck.layout != "slides";
                let (paper, entries) = papers(&how.text.paper);
                let named = |(key, name): &(&'static str, &'static str)| if name.is_empty() { tf("{n} on a page", &[("n", key)]) } else { t(name).to_string() };
                let layouts = LAYOUTS.iter().map(|l @ (key, _)| Entry::Choice { id: (*key).into(), icon: match *key {
                    "slides" => "icons/device-desktop.svg",
                    "notes" => "icons/file-text.svg",
                    _ => "icons/layout-dashboard.svg",
                }, label: named(l).into(), picture: false, chosen: *key == how.deck.layout }).collect();
                let layout = named(LAYOUTS.iter().find(|l| l.0 == how.deck.layout).unwrap_or(&LAYOUTS[0]));
                groups.push((
                    t("Page"),
                    vec![
                        row(t("Layout"), self.export_pill("export-layout", layout.into(), layouts, cx), form == Form::Pdf),
                        row(t("Page Size"), self.export_pill("export-paper", paper, entries, cx), sheets),
                        row(t("Slides"), which(self, cx), form != Form::PowerPoint),
                        row(t("Resolution"), dots(self, cx), picture),
                    ],
                ));
                groups.push((
                    t("Include"),
                    vec![
                        row(t("Hidden Slides"), self.export_switch("export-hidden", how.deck.hidden, |h, on| h.deck.hidden = on, cx), form != Form::PowerPoint),
                        row(t("Page Numbers"), self.export_switch("export-numbers", how.text.numbers, |h, on| h.text.numbers = on, cx), sheets),
                    ],
                ));
            }
            Kind::Pdf => groups.push((t("Page"), vec![row(t("Pages"), which(self, cx), true), row(t("Resolution"), dots(self, cx), picture)])),
            Kind::Web => {
                let (paper, entries) = papers(&how.text.paper);
                groups.push((
                    t("Page"),
                    vec![
                        row(t("Page Size"), self.export_pill("export-paper", paper, entries, cx), !picture),
                        row(t("Orientation"), self.export_choice("export-turn", ways(), turned(how.text.landscape), |h, k| h.text.landscape = k == "landscape", cx), !picture),
                        row(t("Margins"), self.export_choice("export-margins", sizes(), &how.text.margins, |h, k| h.text.margins = k.into(), cx), !picture),
                        row(t("Resolution"), dots(self, cx), picture),
                    ],
                ));
            }
        }
        if sheet.forms.contains(&Form::Pdf) {
            groups.push((t("Security"), self.export_lock(cx)));
        }
        groups
            .into_iter()
            .map(|(name, rows)| {
                let last = rows.len().saturating_sub(1);
                (name, rows.into_iter().enumerate().map(|(i, (name, control, applies))| self.export_row(name, control, applies, i == last, &theme)).collect())
            })
            .collect()
    }

    /// What it is made into: a tile each, the kind's own icon over its name.
    fn export_forms(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(sheet) = &self.export else { return div().into_any_element() };
        let dark = theme.mode.is_dark();
        let tile = |form: Form, cx: &mut Context<Self>| {
            let light = format!("export-form-{}", form.key());
            let on = lit_as(&light, sheet.form == form);
            let by = lit(&light);
            let ground = mix(theme.foreground.opacity(0.06 * by), theme.primary.opacity(if dark { 0.24 } else { 0.13 }), on);
            v_flex()
                .id(SharedString::from(light.clone()))
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(TILE))
                .gap(px(4.))
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .bg(ground)
                .cursor_pointer()
                .child(hover_layer(light))
                .child(icons::icon(icons::files::path(&format!("a.{}", form.ext()), dark), px(20.)))
                .child(div().max_w_full().px(px(3.)).truncate().text_size(px(11.5)).text_color(mix(theme.muted_foreground, theme.foreground, by.max(on))).child(form.name()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    this.set_form(form, cx);
                }))
                .into_any_element()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for row in sheet.forms.chunks(TILES) {
            let mut tiles: Vec<AnyElement> = row.iter().map(|f| tile(*f, cx)).collect();
            tiles.extend((row.len()..TILES).map(|_| div().flex_1().min_w_0().into_any_element()));
            rows.push(h_flex().w_full().gap(px(4.)).children(tiles).into_any_element());
        }
        v_flex().px(px(16.)).pb(px(6.)).gap(px(4.)).children(rows).into_any_element()
    }

    /// The page, or the blank paper it will be. A new page fades in over the
    /// last one, and the two go to its size together.
    fn export_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(sheet) = &self.export else { return div().into_any_element() };
        let long = sheet.made.as_ref().is_some_and(|(_, m)| m.long);
        let room = sheet.room;
        let size = |s: (f32, f32), long: bool| {
            let k = fit(s, room, long);
            (s.0 * k, s.1 * k)
        };
        let to = sheet.shown.as_ref().map_or_else(|| sheet.blank(), |d| d.size);
        let (w1, h1) = size(to, long && sheet.shown.is_some());
        let (w0, h0) = sheet.under.as_ref().map_or((w1, h1), |d| size(d.size, long));
        let paper = div().relative().w(px(w1)).h(px(h1)).bg(white()).overflow_hidden().rounded(px(2.)).shadow(float_shadow(&theme));
        let picture = |d: &Drawn| div().absolute().inset_0().children(d.strips.iter().map(|s| img(s.image.clone()).absolute().left_0().top(relative(s.from)).w_full().h(relative(s.tall)).object_fit(ObjectFit::Fill)));
        let Some(top) = sheet.shown.as_ref() else { return paper.into_any_element() };
        let serial = top.serial;
        let new = div().absolute().inset_0().child(picture(top)).with_animation(ElementId::NamedInteger("export-page".into(), serial), Animation::new(SLIDE).with_easing(ease_out_quint()), |d, t| d.opacity(t));
        paper
            .children(sheet.under.as_ref().map(picture))
            .child(new)
            .with_animation(ElementId::NamedInteger("export-paper".into(), serial), Animation::new(SLIDE).with_easing(ease_out_quint()), move |d, t| d.w(px(w0 + (w1 - w0) * t)).h(px(h0 + (h1 - h0) * t)))
            .into_any_element()
    }

    /// Which page shows, with a press each way; how far the work is; or why
    /// there is none.
    fn export_pager(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(sheet) = &self.export else { return div().into_any_element() };
        let line = h_flex().relative().w_full().h(px(PAGER)).flex_shrink_0().gap(px(8.)).items_center().justify_center();
        if let Some(why) = &sheet.error {
            return line.px(px(16.)).child(div().max_w_full().text_size(px(12.)).text_center().line_clamp(2).text_ellipsis().text_color(theme.danger).child(tf("The file was not made: {why}", &[("why", why)]))).into_any_element();
        }
        // A thin line that fills, where the page's number would be.
        if sheet.working() {
            const LONG: f32 = 120.;
            let share = crate::widgets::strength("export-share", sheet.share);
            let track = div().w(px(LONG)).h(px(3.)).rounded_full().bg(theme.foreground.opacity(0.1));
            let filled = if sheet.share > 0. {
                div().h_full().w(px(LONG * share.clamp(0.02, 1.))).rounded_full().bg(theme.primary).into_any_element()
            } else {
                let ink = theme.primary;
                crate::ambient::live(move |_, _| {
                    let at = crate::ambient::phase(Duration::from_millis(1400));
                    let (from, to) = (((at * 1.3 - 0.3) * LONG).max(0.), (at * 1.3 * LONG).min(LONG));
                    div().relative().w(px(LONG)).h(px(3.)).child(div().absolute().left(px(from)).w(px((to - from).max(0.))).h_full().rounded_full().bg(ink))
                })
                .into_any_element()
            };
            return line.child(track.child(filled)).into_any_element();
        }
        let pages = sheet.made.as_ref().map_or(1, |(_, m)| m.len());
        if sheet.made.as_ref().is_some_and(|(_, m)| m.long && pages == 1) {
            return line.into_any_element();
        }
        let turn = |id: &'static str, icon: &'static str, by: isize, able: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .relative()
                .size(px(26.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .when(able, |d| {
                    d.bg(theme.foreground.opacity(0.06 * lit(id))).cursor_pointer().child(hover_layer(id)).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        this.turn_export(by, cx);
                    }))
                })
                .child(Icon::default().path(icon).with_size(px(15.)).text_color(if able { theme.foreground } else { theme.muted_foreground.opacity(0.4) }))
        };
        line.child(turn("export-prev", "icons/chevron-left.svg", -1, sheet.page > 0, cx))
            .child(div().w(px(PAGER_WORDS)).flex_shrink_0().text_center().text_size(px(12.5)).text_color(theme.muted_foreground).child(tf("Page {page} of {pages}", &[("page", &(sheet.page + 1)), ("pages", &crate::i18n::thousands(pages))])))
            .child(turn("export-next", "icons/chevron-right.svg", 1, sheet.page + 1 < pages, cx))
            .into_any_element()
    }

    /// The sheet over the window, and the word that a print is on its way.
    pub(crate) fn render_export(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let mut all = Vec::new();
        if let Some((said, _)) = self.making.filter(|(_, since)| self.export.is_none() && since.elapsed() >= QUIET) {
            let words = div().px(px(14.)).py(px(8.)).rounded_full().bg(theme.popover).border_1().border_color(theme.border).shadow(float_shadow(&theme)).text_size(px(12.5)).child(said);
            all.push(crate::widgets::fade_in("export-making", div().absolute().bottom(px(28.)).left_0().right_0().flex().justify_center().child(words)).into_any_element());
        }
        let ((w, h), room, narrow) = sizes(window);
        let scale = window.scale_factor();
        let Some(sheet) = self.export.as_mut() else { return all };
        // The room follows the window; the page is drawn again when it would
        // show too soft.
        let grown = room.0 > sheet.room.0 * 1.15 || room.1 > sheet.room.1 * 1.15 || scale != sheet.scale;
        (sheet.room, sheet.scale) = (room, scale);
        if grown {
            self.draw_export(cx);
        }
        let ready = self.export_ready().is_some();
        let Some(sheet) = self.export.as_ref() else { return all };
        let (title, scroll, page_scroll, focus) = (sheet.dress.title.clone(), sheet.scroll.clone(), sheet.page_scroll.clone(), sheet.focus.clone());
        let long = sheet.made.as_ref().is_some_and(|(_, m)| m.long);
        self.scrollers.name_over(&scroll);
        if long {
            self.scrollers.name_over(&page_scroll);
        }
        let ground = theme.popover;
        let groups = self.export_groups(cx).into_iter().map(|(name, rows)| v_flex().w_full().child(div().pb(px(2.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.muted_foreground).child(name)).children(rows).into_any_element()).collect::<Vec<_>>();
        let options = v_flex().id("export-options").size_full().overflow_y_scroll().track_scroll(&scroll).child(v_flex().px(px(20.)).pt(px(10.)).pb(px(16.)).gap(px(16.)).children(groups));
        // The key's cap goes where a language's words want its room.
        let keyed = [t("Cancel"), t("Print…"), t("Export…")].iter().map(|w| w.chars().count()).sum::<usize>() < 24;
        let foot = h_flex()
            .flex_shrink_0()
            .px(px(16.))
            .pt(px(10.))
            .pb(px(14.))
            .gap(px(8.))
            .items_center()
            .justify_end()
            .border_t_1()
            .border_color(theme.border)
            .child(small_pill("export-cancel", "icons/close.svg", t("Cancel"), Press::Quiet, false, &theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.close_export(window, cx)
            })))
            .child(small_pill("export-print", "icons/printer.svg", t("Print…"), Press::Quiet, !ready, &theme).when(ready, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.print(window, cx);
                }))
            }))
            .child(small_pill("export-go", "icons/file-export.svg", t("Export…"), Press::Primary, !ready, &theme).when(keyed, |d| d.child(crate::widgets::key_text("↩").opacity(0.75))).when(ready, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.export_now(window, cx);
                }))
            }));
        let side = v_flex()
            .when(narrow, |d| d.w_full().flex_1().min_h_0().border_t_1())
            .when(!narrow, |d| d.w(px(SIDE)).flex_shrink_0().h_full().border_l_1())
            .border_color(theme.border)
            .child(v_flex().flex_shrink_0().px(px(20.)).pt(px(if narrow { 10. } else { 18. })).pb(px(10.)).gap(px(2.)).child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Export"))).child(div().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(title)))
            .child(self.export_forms(cx))
            .child(div().relative().flex_1().min_h_0().child(options).child(crate::look::edge_fade(&scroll, ground, true)).child(crate::look::edge_fade(&scroll, ground, false)).vertical_scrollbar(&scroll))
            .child(foot);
        let page = self.export_page(cx);
        let holder = if long {
            div().relative().flex_1().min_h_0().w_full().child(div().id("export-long").size_full().overflow_y_scroll().track_scroll(&page_scroll).pt(px(PAD)).px(px(PAD)).child(div().flex().justify_center().child(page))).vertical_scrollbar(&page_scroll).into_any_element()
        } else {
            div().flex_1().min_h_0().w_full().pt(px(PAD)).px(px(PAD)).flex().items_center().justify_center().child(page).into_any_element()
        };
        // The sheet's round corners are the stage's own where it reaches them.
        const ROUND: f32 = 17.;
        let tint = theme.background.blend(theme.muted.opacity(0.55));
        let stage = v_flex()
            .bg(tint)
            .when(narrow, |d| d.w_full().h(px(room.1 + PAD + PAGER)).flex_shrink_0().rounded_t(px(ROUND)))
            .when(!narrow, |d| d.flex_1().min_w_0().h_full().rounded_l(px(ROUND)))
            .child(holder)
            .child(self.export_pager(cx));
        let top = ((f32::from(window.viewport_size().height) - h) / 2.).max(TOP);
        let card = div()
            .id("export-card")
            .flex()
            .when(narrow, |d| d.flex_col())
            .occlude()
            .key_context(CONTEXT)
            .track_focus(&focus)
            .on_action(cx.listener(|this, _: &Leave, window, cx| {
                // A list dropped from the sheet goes first.
                if this.menus.open.is_some() {
                    this.menus.close(cx);
                    cx.notify();
                } else {
                    this.close_export(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExportNow, window, cx| this.export_now(window, cx)))
            .on_action(cx.listener(|this, _: &PagePrev, _, cx| this.turn_export(-1, cx)))
            .on_action(cx.listener(|this, _: &PageNext, _, cx| this.turn_export(1, cx)))
            .on_action(cx.listener(|this, _: &Print, window, cx| this.print(window, cx)))
            .on_action(cx.listener(|this, _: &Export, window, cx| this.export(window, cx)))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .w(px(w))
            .h(px(h))
            .rounded(px(18.))
            .overflow_hidden()
            .bg(ground)
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .child(stage)
            .child(side);
        let scrim = press_off(div().id("export-scrim"), cx.listener(|this, _, window, cx| this.close_export(window, cx))).absolute().inset_0().occlude().bg(theme.overlay).flex().flex_col().items_center().pt(px(top)).child(card);
        all.push(crate::widgets::fade_in("export-sheet", scrim).into_any_element());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::{fit, forms, make::Dress, make::How, Form, Kept, Kind, Source, Viewer};
    use std::sync::Arc;

    /// A file made on its side, with its notes, some of its pages and another
    /// face leaves the next one plain, with the form, the paper and the
    /// fineness the person chose. One only looked at leaves nothing.
    #[test]
    fn a_file_made_leaves_the_next_one_plain() {
        let dress = Dress { look: super::core::Look { words: Vec::new(), code: Vec::new(), fallbacks: Vec::new(), accent: String::new(), link: String::new() }, inks: Arc::new(gpui_component::highlighter::HighlightTheme { name: String::new(), appearance: gpui_component::ThemeMode::Light, style: Default::default() }), links: Arc::new(super::core::Beside), title: String::new(), region: "letter" };
        let source = Source::Text { text: "words".into(), path: "/a.md".into(), kind: Kind::Text };
        let mut kept = Kept::default();
        let mut how: How = Viewer::how(&source, &dress, &kept);
        (how.text.paper, how.text.landscape, how.deck.layout, how.pages, how.face, how.dots) = ("a5".into(), true, "notes".into(), "1-3".into(), "Optima".into(), 300);
        assert_eq!(kept.form(Kind::Text, &forms(Kind::Text, "md")), Some(Form::Pdf));
        kept.made(Kind::Text, Form::Picture, &how);
        let next = Viewer::how(&source, &dress, &kept);
        assert_eq!((next.text.paper.as_str(), next.text.landscape, next.deck.layout.as_str(), next.pages.as_str(), next.face.as_str(), next.dots), ("a5", false, "slides", "", "", 300));
        assert_eq!(kept.form(Kind::Text, &forms(Kind::Text, "md")), Some(Form::Picture));
        // One that is written as this kind already has no such form.
        kept.made(Kind::Deck, Form::PowerPoint, &how);
        assert_eq!(kept.form(Kind::Deck, &forms(Kind::Deck, "pptx")), Some(Form::Pdf));
        // What an earlier version kept is read, and no more made of it.
        let old: Kept = serde_json::from_str(r#"{"forms":{"Deck":"picture"},"deck":{"layout":"notes","hidden":true},"text":{"paper":"a4","landscape":true},"face":"Optima","dots":96,"folder":"/x"}"#).unwrap();
        assert_eq!((old.dots, Viewer::how(&source, &dress, &old).deck.layout.as_str()), (Some(96), "slides"));
    }

    #[test]
    fn what_a_file_is_already_is_not_offered() {
        assert!(!forms(Kind::Word, "docx").contains(&Form::Word));
        assert!(forms(Kind::Word, "doc").contains(&Form::Word));
        assert!(!forms(Kind::Book, "xlsx").contains(&Form::Excel) && forms(Kind::Book, "xls").contains(&Form::Excel));
        assert!(!forms(Kind::Table, "csv").contains(&Form::Csv) && forms(Kind::Table, "tsv").contains(&Form::Csv));
        assert!(!forms(Kind::Deck, "pptx").contains(&Form::PowerPoint) && forms(Kind::Deck, "ppt").contains(&Form::PowerPoint));
        assert!(!forms(Kind::Text, "md").contains(&Form::Markdown) && forms(Kind::Text, "qmd").contains(&Form::Markdown));
        for form in Form::ALL {
            assert_eq!(Form::ALL.into_iter().filter(|f| f.key() == form.key()).count(), 1);
        }
    }

    #[test]
    fn a_page_is_whole_in_its_room_and_a_long_one_as_wide() {
        assert_eq!(fit((600., 800.), (300., 200.), false), 0.25);
        assert_eq!(fit((600., 8000.), (300., 200.), true), 0.5);
    }
}
