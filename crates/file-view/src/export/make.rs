//! What a file is, taken as it stands with what was typed in it, and made into
//! another off the main thread. Every kind comes to the same two things: the
//! file that is written, and pages to look at, which are read back from that
//! file wherever it can be read, so a preview shows what was made of it and
//! what was lost.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use file_core::export::{self as core, Look, Options, Pages, Text};
use file_core::math::Dialect;
use file_core::pdf_marks::Protect;
use gpui_component::highlighter::HighlightTheme;
use serde::{Deserialize, Serialize};

use super::{code, web, Form};
use crate::i18n::{t, tf};
use crate::pane::Office;
use crate::sheet::on_paper;

/// What a file is, as far as what it is made into goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Markdown, and what is read here as markdown.
    Text,
    Notebook,
    Typst,
    Code,
    Word,
    Book,
    Table,
    Deck,
    Pdf,
    Web,
}

/// How a deck is put on paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckHow {
    /// `slides`, `notes`, or how many slides are on a page: `2` to `9`.
    pub layout: String,
    pub hidden: bool,
}

impl Default for DeckHow {
    fn default() -> Self {
        DeckHow { layout: "slides".into(), hidden: false }
    }
}

/// Everything a sheet asks, of every kind of file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct How {
    pub text: Options,
    pub code: code::How,
    pub book: on_paper::How,
    pub deck: DeckHow,
    /// Word's changes as they are marked, and its comments beside the page.
    pub marked: bool,
    pub said: bool,
    /// How fine a picture of a page is, in dots to the inch.
    pub dots: u32,
    /// The pages chosen, as they were typed; empty for all.
    pub pages: String,
    /// The face the words are set in, where it is not the file's own.
    pub face: String,
}

/// A file as it stands. Taken on the main thread, so nothing slow is done to
/// take it.
pub(crate) enum Source {
    Text { text: ropey::Rope, path: PathBuf, kind: Kind },
    Code { text: ropey::Rope, lang: &'static str },
    Word { doc: Box<wordcraft_doc::Document>, layout: Arc<wordcraft_layout::DocLayout>, marked: bool, whole: Arc<Office> },
    Book { wb: Arc<gridcraft_model::Workbook>, typed: Option<crate::sheet::data::Typed>, chosen: gridcraft_core::RangeRef, path: PathBuf, whole: Arc<Office> },
    Table { shown: Box<on_paper::Shown>, path: PathBuf },
    Deck { deck: Arc<deckcraft_model::Presentation>, whole: Arc<Office> },
    /// `unsaved` is the file with the marks and the changes that wait to be saved.
    /// `now` is what its pages are made of and what was done to them, once that is read.
    Pdf { doc: Arc<crate::reader::Doc>, path: PathBuf, unsaved: Option<Arc<crate::pane::Office>>, now: Option<(Arc<file_core::pdf_marks::Base>, file_core::pdf_marks::Edits)> },
    Web { text: ropey::Rope, path: PathBuf },
}

/// What the look is made with besides how it is asked for.
pub(crate) struct Dress {
    pub look: Look,
    pub inks: Arc<HighlightTheme>,
    pub links: Arc<dyn core::Links + Send + Sync>,
    pub title: String,
    /// The paper this machine's region prints on.
    pub region: &'static str,
}

/// Pages to look at.
pub(crate) enum Shown {
    Made(Pages),
    /// Pages of a PDF that is open, those chosen of it.
    Open(Arc<crate::reader::Doc>, Vec<usize>),
}

impl Shown {
    pub fn len(&self) -> usize {
        match self {
            Shown::Made(pages) => pages.len(),
            Shown::Open(_, which) => which.len(),
        }
    }

    pub fn size(&self, page: usize) -> Option<(f32, f32)> {
        match self {
            Shown::Made(pages) => pages.size(page),
            Shown::Open(doc, which) => doc.sizes.get(*which.get(page)?).copied(),
        }
    }

    pub fn draw(&self, page: usize, pixels: f32) -> Option<core::Picture> {
        match self {
            Shown::Made(pages) => pages.draw(page, pixels),
            Shown::Open(doc, which) => core::pages::draw(&doc.pdf, *which.get(page)?, pixels, [255; 4], &crate::reader::settings()),
        }
    }
}

/// The file a sheet makes.
pub(crate) enum File {
    /// The very PDF that is shown.
    Pages,
    Bytes(Arc<Vec<u8>>),
    /// Markdown with its pictures written into it, which go into a folder
    /// beside it (`core::pictures_out`).
    Markdown(Arc<String>),
    /// A picture of each page, so many dots to the inch.
    Pictures(u32),
}

pub(crate) struct Made {
    pub shown: Shown,
    pub file: File,
    /// The pages are one as long as the file.
    pub long: bool,
}

/// How much of a long page is one picture, in points: some forty sheets of
/// paper, which every program opens. What is longer goes on in the next.
const PART: f32 = 28_800.;

impl Made {
    fn sizes(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        (0..self.shown.len()).filter_map(|p| self.shown.size(p))
    }

    /// How many pages there are to turn to. A long one is one, or more where
    /// it is longer than a picture may be, however its PDF is cut.
    pub fn len(&self) -> usize {
        if !self.long {
            return self.shown.len();
        }
        (self.sizes().map(|s| s.1).sum::<f32>() / PART).ceil().max(1.) as usize
    }

    pub fn size(&self, page: usize) -> Option<(f32, f32)> {
        if !self.long {
            return self.shown.size(page);
        }
        let all: f32 = self.sizes().map(|s| s.1).sum();
        let tall = (all - page as f32 * PART).min(PART);
        (tall > 0.).then(|| (self.sizes().fold(0f32, |w, s| w.max(s.0)), tall))
    }

    /// A page at so many pixels a point.
    pub fn draw(&self, page: usize, pixels: f32) -> Option<core::Picture> {
        let Shown::Made(pages) = &self.shown else { return self.shown.draw(page, pixels) };
        if !self.long {
            return pages.draw(page, pixels);
        }
        let (wide, tall) = self.size(page)?;
        let k = core::pages::most(wide, tall, pixels);
        let (from, to) = (page as f32 * PART, page as f32 * PART + tall);
        let (mut whole, mut top) = (None::<core::Picture>, 0.);
        for (n, (_, h)) in self.sizes().enumerate() {
            let (a, b) = (from.max(top), to.min(top + h));
            if b - a > 0.5 {
                let part = pages.band(n, a - top, b - a, k)?;
                match &mut whole {
                    None => whole = Some(part),
                    Some(whole) => {
                        let row = whole.width as usize * 4;
                        for line in part.rgba.chunks_exact(part.width as usize * 4) {
                            whole.rgba.extend(line.iter().copied().chain(std::iter::repeat(255)).take(row));
                        }
                        whole.height += part.height;
                    }
                }
            }
            top += h;
        }
        whole
    }
}

/// How far the making came: done, or left for the system's web view, which
/// only the main thread may ask.
pub(crate) enum Step {
    Made(Made),
    Page { page: web::Page, paper: Option<(f32, f32, f32)>, file: Option<Vec<u8>>, dots: Option<u32> },
}

/// Asked as the work goes on, with how far it is: false where it is to end.
pub(crate) type GoOn = Arc<dyn Fn(f32) -> bool + Send + Sync>;

/// The pages named by what was typed, counted from none, of so many: `1-3, 7`.
/// All of them where nothing was, or nothing that names one.
pub(crate) fn chosen(typed: &str, all: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for part in typed.split([',', ';', '，', '、', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, z) = part.split_once(['-', '–', '~']).unwrap_or((part, part));
        let read = |s: &str, none: usize| if s.trim().is_empty() { Some(none) } else { s.trim().parse::<usize>().ok() };
        if let (Some(a), Some(z)) = (read(a, 1), read(z, all)) {
            out.extend((a.min(z).max(1)..=a.max(z).min(all)).map(|p| p - 1));
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(*p));
    if out.is_empty() { (0..all).collect() } else { out }
}

fn paper(how: &How, dress: &Dress) -> (f32, f32) {
    let name = if how.text.paper.is_empty() { dress.region } else { &how.text.paper };
    let (w, h) = core::paper(name, how.text.landscape);
    (w as f32, h as f32)
}

fn margin(how: &How) -> f32 {
    core::margin(&how.text.margins) as f32
}

/// Whether a document has changes marked in it, and whether it has comments.
pub(crate) fn marks(doc: &wordcraft_doc::Document) -> (bool, bool) {
    (!doc.revisions.is_empty(), !doc.comments.is_empty())
}

/// Pages that show a file of plain words as it is written.
fn as_written(text: &str, lang: &str, title: &str, how: &How, dress: &Dress) -> Result<Pages, String> {
    // What is looked at of a long one is its start.
    const SHOWN: usize = 200_000;
    let mut cut = text.len().min(SHOWN);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let of = code::Code { text: &text[..cut], lang, title, inks: &dress.inks, mono: &dress.look.code[0] };
    let plain = code::How { lines: false, name: false, size: 9., color: true };
    Pages::made(code::pdf(&of, &plain, paper(how, dress), 40., false, &|_, _| true)?)
}

/// A file written as words, and its pages to look at.
fn written(text: String, lang: &str, how: &How, dress: &Dress) -> Result<Step, String> {
    let shown = Shown::Made(as_written(&text, lang, &dress.title, how, dress)?);
    Ok(Step::Made(Made { shown, file: File::Bytes(Arc::new(text.into_bytes())), long: false }))
}

/// Markdown, its pictures in a folder beside it.
fn markdown(text: String, how: &How, dress: &Dress) -> Result<Step, String> {
    let shown = Shown::Made(as_written(&core::pictures_out(&text, &folder(&dress.title)).0, "markdown", &dress.title, how, dress)?);
    Ok(Step::Made(Made { shown, file: File::Markdown(Arc::new(text)), long: false }))
}

/// The folder of a text's pictures, as Quarto names one.
fn folder(name: &str) -> String {
    format!("{name}_files")
}

/// A page of the web, to be drawn by the web view where there is one.
fn page(html: String, how: &How, dress: &Dress) -> Result<Step, String> {
    if web::HERE {
        return Ok(Step::Page { page: web::Page::Whole(html.clone()), paper: None, file: Some(html.into_bytes()), dots: None });
    }
    written(html, "html", how, dress)
}

/// A document's bytes read again and laid out: what another program will
/// find in them.
fn read_again(bytes: Vec<u8>, ext: &str) -> Result<Step, String> {
    let doc = wordcraft_engine::io::open_bytes(&format!("a.{ext}"), &bytes)?;
    let made = wordcraft_pdf::export(&doc, &wordcraft_pdf::PdfOptions::default()).map_err(|e| e.to_string())?;
    Ok(Step::Made(Made { shown: Shown::Made(Pages::made(made)?), file: File::Bytes(Arc::new(bytes)), long: false }))
}

fn pages(bytes: Vec<u8>, form: Form, how: &How, long: bool) -> Result<Step, String> {
    let file = if form == Form::Picture { File::Pictures(how.dots) } else { File::Pages };
    Ok(Step::Made(Made { shown: Shown::Made(Pages::made(bytes)?), file, long }))
}

/// The file made into `form`. The engines are other people's, and a panic off
/// the main thread would take the app with it.
pub(crate) fn begin(source: &Source, form: Form, how: &How, dress: &Dress, go_on: &GoOn) -> Result<Step, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(source, form, how, dress, go_on))).unwrap_or_else(|_| Err(t("This could not be done.").into()))
}

fn make(source: &Source, form: Form, how: &How, dress: &Dress, go_on: &GoOn) -> Result<Step, String> {
    let along = {
        let go_on = go_on.clone();
        move |n: usize, all: usize| go_on(n as f32 / all.max(1) as f32)
    };
    match source {
        Source::Text { text, path, kind } => of_text(&text.to_string(), path, *kind, form, how, dress),
        Source::Code { text, lang } => {
            let text = text.to_string();
            let of = code::Code { text: &text, lang, title: &dress.title, inks: &dress.inks, mono: &dress.look.code[0] };
            match form {
                Form::Web => page(code::html(&of, &how.code), how, dress),
                _ => pages(code::pdf(&of, &how.code, paper(how, dress), margin(how), how.text.numbers, &along)?, form, how, false),
            }
        }
        Source::Word { doc, layout, marked, whole } => {
            let ext = form.ext();
            match form {
                Form::Pdf | Form::Picture => {
                    let show = how.marked;
                    // The very layout that is on the screen, where it is asked for as it is there.
                    let said = how.said && !doc.comments.is_empty();
                    let lay = if show == *marked && !said { layout.clone() } else { Arc::new(wordcraft_layout::layout(doc, &mut wordcraft_layout::LayoutCache::new(), &wordcraft_layout::LayoutOptions { hide_deleted: !show, comment_balloons: said, ..Default::default() })) };
                    let which = chosen(&how.pages, lay.pages.len());
                    let n = which.len();
                    let opts = wordcraft_pdf::PdfOptions {
                        pages: Some(which),
                        include_markup: show || said,
                        comments: said,
                        creator: Some(crate::app().into()),
                        title: doc.core.title.trim().is_empty().then(|| dress.title.clone()),
                        go_on: Some(Arc::new(move |i| along(i, n))),
                        ..Default::default()
                    };
                    pages(wordcraft_pdf::export_layout(doc, &lay, &opts).map_err(|e| e.to_string())?, form, how, false)
                }
                Form::Word => read_again(whole.bytes()?, "docx"),
                Form::Rtf | Form::Odt => read_again(wordcraft_engine::io::save_bytes(&format!("a.{ext}"), doc)?, ext),
                _ => {
                    let bytes = wordcraft_engine::io::save_bytes(&format!("a.{ext}"), doc)?;
                    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
                    match form {
                        Form::Web => page(text, how, dress),
                        Form::Markdown => markdown(text, how, dress),
                        _ => written(text, "text", how, dress),
                    }
                }
            }
        }
        Source::Book { wb, typed, chosen, path, whole } => {
            let wb = typed.as_ref().map_or_else(|| wb.clone(), |typed| crate::sheet::data::with_words(wb, typed));
            match form {
                Form::Excel => {
                    let bytes = whole.bytes()?;
                    let (again, _) = gridcraft_engine::io::open_bytes("a.xlsx", &bytes).map_err(|e| e.to_string())?;
                    let shown = Pages::made(on_paper::pdf(&again, &how.book, None, &dress.title, path, &along)?)?;
                    Ok(Step::Made(Made { shown: Shown::Made(shown), file: File::Bytes(Arc::new(bytes)), long: false }))
                }
                Form::Pdf | Form::Picture => pages(on_paper::pdf(&wb, &how.book, Some(*chosen), &dress.title, path, &along)?, form, how, false),
                _ => {
                    let ix = wb.active_sheet;
                    let used = wb.sheet(ix).and_then(|s| s.used_range()).map_or((0, 0), |u| (u.end.row + 1, u.end.col + 1));
                    let cells = crate::sheet::data::BookCells(wb.clone(), ix, used.0, used.1);
                    let (rows, cols): (Vec<u32>, Vec<usize>) = if how.book.which == "chosen" {
                        ((chosen.start.row..=chosen.end.row.min(used.0.saturating_sub(1))).collect(), (chosen.start.col as usize..=(chosen.end.col.min(used.1.saturating_sub(1))) as usize).collect())
                    } else {
                        ((0..used.0).collect(), (0..used.1 as usize).collect())
                    };
                    as_cells(&cells, &rows, &cols, true, form, how, dress)
                }
            }
        }
        Source::Table { shown, path } => match form {
            Form::Excel => {
                let wb = crate::sheet::data::as_book(&shown.table, shown.head, &path.to_string_lossy())?;
                let bytes = gridcraft_engine::io::save_bytes(&wb, "a.xlsx").map_err(|e| e.to_string())?;
                let seen = Pages::made(on_paper::pdf(&on_paper::of_table(shown), &how.book, None, &dress.title, path, &along)?)?;
                Ok(Step::Made(Made { shown: Shown::Made(seen), file: File::Bytes(Arc::new(bytes)), long: false }))
            }
            Form::Pdf | Form::Picture => pages(on_paper::pdf(&on_paper::of_table(shown), &how.book, None, &dress.title, path, &along)?, form, how, false),
            _ => as_cells(&shown.table, &shown.rows(), &(0..shown.table.cols()).collect::<Vec<_>>(), shown.head > 0, form, how, dress),
        },
        Source::Deck { deck, whole } => match form {
            Form::PowerPoint => {
                let bytes = whole.bytes()?;
                let opts = deckcraft_pdf::PdfOptions { include_hidden: true, ..Default::default() };
                let shown = Pages::made(deckcraft_pdf::export(deck, &opts).map_err(|e| e.to_string())?)?;
                Ok(Step::Made(Made { shown: Shown::Made(shown), file: File::Bytes(Arc::new(bytes)), long: false }))
            }
            _ => {
                let layout = match how.deck.layout.as_str() {
                    _ if form == Form::Picture => deckcraft_pdf::PageLayout::Slides,
                    "notes" => deckcraft_pdf::PageLayout::Notes,
                    n => n.parse().map_or(deckcraft_pdf::PageLayout::Slides, |per_page| deckcraft_pdf::PageLayout::Handouts { per_page }),
                };
                let which: Vec<usize> = chosen(&how.pages, deck.slides.len()).into_iter().filter(|i| how.deck.hidden || !deck.slides[*i].hidden).collect();
                if which.is_empty() {
                    return Err(t("There is nothing in it to export.").into());
                }
                let (w, h) = paper(how, dress);
                let n = which.len();
                let opts = deckcraft_pdf::PdfOptions {
                    layout,
                    slides: Some(which),
                    title: deck.props.title.trim().is_empty().then(|| dress.title.clone()),
                    paper: (w.min(h) as f64, w.max(h) as f64),
                    numbers: how.text.numbers,
                    creator: Some(crate::app().into()),
                    go_on: Some(Arc::new(move |i| along(i, n))),
                    ..Default::default()
                };
                pages(deckcraft_pdf::export(deck, &opts).map_err(|e| e.to_string())?, form, how, false)
            }
        },
        Source::Pdf { doc, now, .. } => {
            let which = chosen(&how.pages, doc.len());
            if form == Form::Pdf {
                let (base, edits) = now.as_ref().ok_or(t("This PDF cannot be written."))?;
                let made = Arc::new(crate::reader::owner::apart(base, edits, &which)?);
                return Ok(Step::Made(Made { shown: Shown::Made(Pages::open(made, crate::reader::settings())?), file: File::Pages, long: false }));
            }
            if form == Form::Picture {
                return Ok(Step::Made(Made { shown: Shown::Open(doc.clone(), which), file: File::Pictures(how.dots), long: false }));
            }
            let mut text = String::new();
            let n = which.len();
            for (i, page) in which.into_iter().enumerate() {
                if !along(i, n) {
                    return Err(String::new());
                }
                let words = doc.words(page);
                if i > 0 {
                    text.push_str("\n\n");
                }
                text.push_str(words.text(0..words.len()).trim_end());
            }
            if text.trim().is_empty() {
                return Err(t("There are no words in it: its pages are pictures.").into());
            }
            text.push('\n');
            written(text, "text", how, dress)
        }
        Source::Web { text, path } => {
            let root = path.parent().unwrap_or(Path::new("/")).to_path_buf();
            let (w, h) = paper(how, dress);
            let paper = (form == Form::Pdf).then(|| (w, h, margin(how)));
            Ok(Step::Page { page: web::Page::File { path: path.clone(), text: text.to_string().into(), root }, paper, file: None, dots: (form == Form::Picture).then_some(how.dots) })
        }
    }
}

fn as_cells(cells: &dyn file_core::table::query::Cells, rows: &[u32], cols: &[usize], head: bool, form: Form, how: &How, dress: &Dress) -> Result<Step, String> {
    use file_core::table::export::{write, As};
    let table = |as_: As| write(cells, rows, cols, head, as_);
    match form {
        Form::Csv => written(table(As::Csv), "text", how, dress),
        Form::Json => written(table(As::Json), "json", how, dress),
        Form::Markdown => written(table(As::Markdown), "markdown", how, dress),
        // A page that opens by itself, with the table in it.
        _ => page(
            format!(
                "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\n:root {{ color-scheme: light; }}\nbody {{ margin: 2em; background: #fff; color: #1F1E1D; font: 13px/1.45 -apple-system, system-ui, \"Segoe UI\", sans-serif; }}\ntable {{ border-collapse: collapse; }}\nth, td {{ padding: 0.45em 0.7em; border: 1px solid #DFDFDC; text-align: left; vertical-align: top; }}\nth {{ background: #F4F3F1; font-weight: 600; }}\n</style>\n</head>\n<body>\n{}</body>\n</html>\n",
                file_core::table::export::html(&dress.title),
                table(As::Html)
            ),
            how,
            dress,
        ),
    }
}

/// A text read as markdown: a note, Quarto, LaTeX, Typst, a notebook.
fn of_text(raw: &str, path: &Path, kind: Kind, form: Form, how: &How, dress: &Dress) -> Result<Step, String> {
    if form == Form::Plain {
        return written(raw.to_string(), "text", how, dress);
    }
    if kind == Kind::Notebook && form == Form::Script {
        let (text, lang) = script(raw).ok_or(t("This document could not be read."))?;
        return written(text, lang, how, dress);
    }
    // A Typst file's own pages are Typst's to set.
    if kind == Kind::Typst && matches!(form, Form::Pdf | Form::Picture) {
        // Typst says the line first, by its number.
        let made = core::typst_file::set(raw, path).map_err(|said| match said.split_once(": ") {
            Some((line, why)) if line.parse::<usize>().is_ok() => tf("line {n}: {why}", &[("n", &line), ("why", &why)]),
            _ => said,
        })?;
        let file = if form == Form::Picture { File::Pictures(how.dots) } else { File::Pages };
        return Ok(Step::Made(Made { shown: Shown::Made(made), file, long: false }));
    }
    let as_ = crate::pane::written_as(path);
    let quarto = crate::pane::reads_as_quarto(path);
    let text = match (kind, as_) {
        (Kind::Notebook, _) => core::notebook(raw).ok_or(t("This document could not be read."))?,
        (_, Some(crate::pane::Written::Latex)) => file_core::latex::to_markdown(raw, path),
        (_, Some(crate::pane::Written::Typst)) => file_core::typst_doc::to_markdown(raw, path),
        _ => raw.to_string(),
    };
    let text = if quarto.is_some() { file_core::quarto::expand(&text, path) } else { text };
    if form == Form::Markdown {
        return markdown(text, how, dress);
    }
    let text = if as_.is_some() { file_core::quarto::bare_headings(&text) } else { text };
    let of = Text { text: &text, title: &dress.title, path, links: &*dress.links, quarto: quarto.is_some(), math: quarto.unwrap_or(Dialect::Tex) };
    let look = Look { words: if how.face.is_empty() { dress.look.words.clone() } else { std::iter::once(how.face.clone()).chain(dress.look.words.iter().skip(1).cloned()).collect() }, ..dress.look.clone() };
    let mut options = how.text.clone();
    if options.paper.is_empty() {
        options.paper = dress.region.into();
    }
    match form {
        Form::Word => read_again(core::docx::write(&of, &look, &options)?, "docx"),
        Form::Web => page(core::web::write(&of, &look, &options)?, how, dress),
        _ => {
            options.long = form == Form::Picture;
            let made = core::set::lay_out(&of, &look, &options, &options.paper)?;
            let file = if options.long { File::Pictures(how.dots) } else { File::Pages };
            Ok(Step::Made(Made { shown: Shown::Made(made), file, long: options.long }))
        }
    }
}

/// A notebook as the script its cells of code are, its words as remarks, and
/// the language it is in.
fn script(raw: &str) -> Option<(String, &'static str)> {
    let read: serde_json::Value = serde_json::from_str(raw).ok()?;
    let lang = script_lang(&read);
    let mut out = String::new();
    for cell in read.get("cells")?.as_array()? {
        let source = match cell.get("source") {
            Some(serde_json::Value::Array(lines)) => lines.iter().filter_map(|l| l.as_str()).collect::<String>(),
            Some(serde_json::Value::String(s)) => s.clone(),
            _ => continue,
        };
        if source.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        // As Jupyter's own export and VS Code's cells mark them.
        if cell.get("cell_type").and_then(|t| t.as_str()) == Some("code") {
            out.push_str("# %%\n");
            for line in source.trim_end().lines() {
                // What is Jupyter's own and no code of the language.
                if line.trim_start().starts_with(['%', '!']) && lang.0 == "python" {
                    out.push_str("# ");
                }
                out.push_str(line);
                out.push('\n');
            }
        } else {
            out.push_str("# %% [markdown]\n");
            for line in source.trim_end().lines() {
                out.push_str(format!("# {line}").trim_end());
                out.push('\n');
            }
        }
    }
    Some((out, lang.0))
}

/// The language a notebook's cells are in, and how its files end.
pub(crate) fn script_lang(read: &serde_json::Value) -> (&'static str, &'static str) {
    let named = ["/metadata/language_info/name", "/metadata/kernelspec/language"].iter().find_map(|at| read.pointer(at)?.as_str()).unwrap_or("python").to_ascii_lowercase();
    match named.as_str() {
        "r" => ("r", "R"),
        "julia" => ("julia", "jl"),
        _ => ("python", "py"),
    }
}

/// Writes what was made where it was asked for: a file, or a folder of
/// pictures where there is more than one. Where it is written. A PDF is
/// locked with `lock` as it is written, so a password typed makes nothing
/// anew.
pub(crate) fn put(made: &Made, form: Form, to: &Path, lock: &Protect, go_on: &GoOn) -> Result<PathBuf, String> {
    let write = |path: &Path, bytes: &[u8]| file_core::paths::write_atomic(path, bytes).map_err(|e| said(&e));
    match &made.file {
        File::Bytes(bytes) => write(to, bytes).map(|_| to.to_path_buf()),
        File::Markdown(text) => {
            let name = folder(&to.file_stem().unwrap_or_default().to_string_lossy());
            // One that is there is another file's, or a person's.
            let beside = (1..).map(|n| to.with_file_name(if n == 1 { name.clone() } else { format!("{name}_{n}") })).find(|p| !p.exists()).ok_or(t("This could not be done."))?;
            let (text, files) = core::pictures_out(text, &beside.file_name().unwrap_or_default().to_string_lossy());
            if !files.is_empty() {
                std::fs::create_dir_all(&beside).map_err(|e| said(&e))?;
                if let Err(e) = files.iter().try_for_each(|(name, bytes)| std::fs::write(beside.join(name), bytes)) {
                    let _ = std::fs::remove_dir_all(&beside);
                    return Err(said(&e));
                }
            }
            write(to, text.as_bytes()).map(|_| to.to_path_buf())
        }
        File::Pages => match &made.shown {
            Shown::Made(pages) if form == Form::Pdf && lock.locks() => {
                let bytes = file_core::pdf_marks::locked(pages.bytes().to_vec(), lock).map_err(|_| t("This PDF cannot be written.").to_string())?;
                write(to, &bytes).map(|_| to.to_path_buf())
            }
            Shown::Made(pages) => write(to, pages.bytes()).map(|_| to.to_path_buf()),
            Shown::Open(..) => Err(t("This could not be done.").into()),
        },
        File::Pictures(dots) => {
            let picture = |page: usize| -> Result<Vec<u8>, String> {
                let failed = || t("This could not be done.").to_string();
                let drawn = made.draw(page, *dots as f32 / 72.).ok_or_else(failed)?;
                let (wide, _) = made.size(page).ok_or_else(failed)?;
                core::png(drawn.width, drawn.height, &drawn.rgba, drawn.width as f32 / wide * 72.)
            };
            if made.len() == 1 {
                return write(to, &picture(0)?).map(|_| to.to_path_buf());
            }
            // Made whole beside its place and then put there, so a work that
            // ends early leaves nothing.
            let name = to.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let folder = (0..).map(|n| to.with_file_name(if n == 0 { name.clone() } else { format!("{name} {n}") })).find(|p| !p.exists()).ok_or(t("This could not be done."))?;
            let part = to.with_file_name(format!(".{name}.tmp{}", std::process::id()));
            std::fs::create_dir_all(&part).map_err(|e| said(&e))?;
            let all = made.len();
            let digits = all.to_string().len();
            let done = (0..all).try_for_each(|page| {
                if !go_on(page as f32 / all as f32) {
                    return Err(String::new());
                }
                std::fs::write(part.join(format!("{name} {:0digits$}.{}", page + 1, form.ext())), picture(page)?).map_err(|e| said(&e))
            });
            let done = done.and_then(|_| std::fs::rename(&part, &folder).map_err(|e| said(&e)));
            if let Err(e) = done {
                let _ = std::fs::remove_dir_all(&part);
                return Err(e);
            }
            Ok(folder)
        }
    }
}

/// Why a file could not be written, in the window's words.
fn said(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => t("nothing can be written in this folder").into(),
        std::io::ErrorKind::StorageFull => t("the disk is full").into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_named_as_they_are_typed() {
        assert_eq!(chosen("", 3), [0, 1, 2]);
        assert_eq!(chosen("2", 3), [1]);
        assert_eq!(chosen("1-2, 5-", 6), [0, 1, 4, 5]);
        assert_eq!(chosen("3-1，2", 3), [0, 1, 2]);
        assert_eq!(chosen("-2 9", 3), [0, 1]);
        // What names no page there is stands for all.
        assert_eq!(chosen("9", 3), [0, 1, 2]);
        assert_eq!(chosen("x", 2), [0, 1]);
    }

    #[test]
    fn a_picture_in_markdown_is_a_file_beside_it() {
        let dir = std::env::temp_dir().join(format!("md-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = code::pdf(&code::Code { text: "a", lang: "text", title: "a", inks: &HighlightTheme::default_light(), mono: "Menlo" }, &Default::default(), (200., 200.), 20., false, &|_, _| true).unwrap();
        let made = Made { shown: Shown::Made(Pages::made(pdf).unwrap()), file: File::Markdown(Arc::new("a ![x](data:image/png;base64,AAEC) b".into())), long: false };
        let go: GoOn = Arc::new(|_| true);
        let to = dir.join("my notes.md");
        put(&made, Form::Markdown, &to, &Protect::default(), &go).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "a ![x](my%20notes_files/1.png) b");
        assert_eq!(std::fs::read(dir.join("my notes_files/1.png")).unwrap(), [0, 1, 2]);
        // A second time takes no file that is there.
        put(&made, Form::Markdown, &to, &Protect::default(), &go).unwrap();
        assert!(dir.join("my notes_files_2/1.png").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pdf_is_locked_as_it_is_written() {
        let dir = std::env::temp_dir().join(format!("pdf-locked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = code::pdf(&code::Code { text: "a", lang: "text", title: "a", inks: &HighlightTheme::default_light(), mono: "Menlo" }, &Default::default(), (200., 200.), 20., false, &|_, _| true).unwrap();
        let made = Made { shown: Shown::Made(Pages::made(pdf).unwrap()), file: File::Pages, long: false };
        let go: GoOn = Arc::new(|_| true);
        let to = put(&made, Form::Pdf, &dir.join("a.pdf"), &Protect { open: "word".into(), ..Default::default() }, &go).unwrap();
        let open = |word: &str| crate::reader::Doc::opens_with(&to, word);
        assert!(!open("") && !open("other") && open("word"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_long_page_is_in_as_many_pictures_as_it_takes() {
        // A page of the web a browser cut in two, and one longer than a picture may be.
        let made = |sizes: &[(f32, f32)]| {
            let mut paper = super::super::paper::Paper::new("a");
            for size in sizes {
                paper.page(*size, |leaf| leaf.fill([0., 0., size.0, 10.], [255, 0, 0], 1., 0.));
            }
            Made { shown: Shown::Made(Pages::made(paper.done().unwrap()).unwrap()), file: File::Pages, long: true }
        };
        let two = made(&[(100., 1000.), (100., 500.)]);
        assert_eq!((two.len(), two.size(0)), (1, Some((100., 1500.))));
        let drawn = two.draw(0, 1.).unwrap();
        assert_eq!((drawn.width, drawn.height, drawn.rgba.len()), (100, 1500, 600_000));
        let red = |p: &core::Picture, y: usize| p.rgba[y * 400 + 200..][..3] == [255, 0, 0];
        assert!(red(&drawn, 5) && !red(&drawn, 500) && red(&drawn, 1005));
        let long = made(&[(100., 14_000.), (100., 14_000.), (100., 14_000.)]);
        assert_eq!((long.len(), long.size(1), long.size(2)), (2, Some((100., 13_200.)), None));
        assert!(!red(&long.draw(1, 1.).unwrap(), 5));
    }

    #[test]
    fn a_notebook_is_its_script() {
        let raw = r##"{"cells":[{"cell_type":"markdown","source":["# Head\n","words"]},{"cell_type":"code","source":"%matplotlib inline\nx = 1"}],"metadata":{"kernelspec":{"language":"python"}}}"##;
        let (text, lang) = script(raw).unwrap();
        assert_eq!((text.as_str(), lang), ("# %% [markdown]\n# # Head\n# words\n\n# %%\n# %matplotlib inline\nx = 1\n", "python"));
        assert_eq!(script_lang(&serde_json::json!({"metadata": {"language_info": {"name": "R"}}})), ("r", "R"));
    }

    #[test]
    fn a_folder_nothing_can_be_written_in_is_said() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(said(&e), "nothing can be written in this folder");
    }
}
