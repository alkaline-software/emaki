//! A file as it stands in a frame in a note: read off the window's thread and
//! shown as it reads, with nothing in it to change. Words (a note, or the part
//! of one a link names, a text, code) and tables are a text set as the note is;
//! a PDF is its pages, and a Word document and a deck are the pages they would
//! be printed on, by the writer Export has.

use file_core::notes;

use super::*;

/// What a file is shown as in a frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Frames {
    Words,
    Table,
    Pages,
}

/// The rows and columns of a table a frame shows.
const TABLE_MOST: (usize, usize) = (200, 40);
/// The most of a text a frame reads.
const TEXT_MOST: u64 = 2 << 20;
/// Pages made of a document and not asked for again in this long are let go.
const PAGES_KEPT: Duration = Duration::from_secs(30 * 24 * 3600);

pub(super) fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Whether a file of this name can stand in a frame, and as what.
pub(crate) fn frames(path: &Path) -> Option<Frames> {
    let ext = ext_of(path);
    if ext == "pdf" || crate::word::opens(&ext).is_some() || crate::deck::opens(&ext).is_some() {
        return Some(Frames::Pages);
    }
    if crate::sheet::opens(&ext).is_some() {
        return Some(Frames::Table);
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    (!is_picture(path) && !file_core::kinds::is_media(path) && file_core::kinds::opens_name(&name)).then_some(Frames::Words)
}

/// What was read of a file for its frame.
pub(crate) struct Read {
    pub(super) view: FileView,
    /// Of pages, the first one's size in points.
    pub first: Option<(f32, f32)>,
}

impl Read {
    /// How tall its words may come out, near enough that little moves once they
    /// are laid out: a longer text fills its frame.
    pub fn guess(&self) -> f32 {
        let text = self.view.source.as_deref().unwrap_or("");
        text.lines().take(60).map(|l| 26. * (1 + l.chars().count() / 95) as f32).sum::<f32>().max(26.)
    }
}

/// `part` is of a note alone: a heading's words, or a named block's.
pub(crate) fn read(path: &Path, part: Option<&str>) -> Result<Read, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_as(path, part))).unwrap_or_else(|_| Err(t("This document could not be read.").into()))
}

fn read_as(path: &Path, part: Option<&str>) -> Result<Read, String> {
    let meta = std::fs::metadata(path).map_err(|e| tf("Could not read it: {e}", &[("e", &e)]))?;
    let mtime = meta.modified().ok();
    let cannot = || tf("{app} cannot show this kind of file.", &[("app", &crate::app())]);
    match frames(path).ok_or_else(cannot)? {
        Frames::Pages => {
            let shown = if ext_of(path) == "pdf" { path.to_path_buf() } else { as_pages(path, &meta)? };
            let first = std::fs::read(&shown).ok().and_then(|bytes| file_core::export::Pages::made(bytes).ok()).and_then(|p| p.size(0));
            Ok(Read { view: FileView { path: shown, mtime, body: FileBody::Pdf, source: None, coding: Default::default() }, first })
        }
        Frames::Table => Ok(words(path, mtime, as_table(path, TABLE_MOST)?)),
        Frames::Words => {
            if meta.len() > TEXT_MOST {
                return Err(t("This file is too long to show here.").into());
            }
            let ext = ext_of(path);
            if !["md", "markdown", "mdown", "mkd", "qmd", "rmd"].contains(&ext.as_str()) {
                let text = match (ext.as_str(), file_core::export::read_plain(path).ok_or_else(cannot)?) {
                    ("typ", _) => file_core::typst_doc::to_markdown(&std::fs::read_to_string(path).map_err(|e| e.to_string())?, path),
                    (_, file_core::export::Reads::Note { text, .. } | file_core::export::Reads::File(text)) => text,
                };
                return Ok(words(path, mtime, text));
            }
            let (_, text) = file_core::coding::read(std::fs::read(path).map_err(|e| e.to_string())?).ok_or_else(cannot)?;
            let text = match part {
                Some(part) => notes::part_of(&text, part).map(|r| text[r].trim_end().to_string()).ok_or_else(|| tf("There is no {part} in it.", &[("part", &part.trim_start_matches('^'))]))?,
                // The header says something of the note to the program that
                // reads it, and nothing in another note.
                None => file_core::files::front_matter(&text).map_or(text.as_str(), |(_, rest)| rest).trim_start_matches('\n').to_string(),
            };
            let text: Arc<str> = notes::shown(text.trim_end()).into();
            Ok(Read { view: FileView { path: path.to_path_buf(), mtime, body: edited_body(path, &text), source: Some(text), coding: Default::default() }, first: None })
        }
    }
}

/// Markdown made of a file that is none, read from the file's own folder.
pub(super) fn words(path: &Path, mtime: Option<std::time::SystemTime>, text: String) -> Read {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".md");
    let path = path.with_file_name(name);
    let text: Arc<str> = text.trim_end().into();
    Read { view: FileView { body: edited_body(&path, &text), path, mtime, source: Some(text), coding: Default::default() }, first: None }
}

/// A table's first rows, or a workbook's sheets one under another by name.
pub(super) fn as_table(path: &Path, most: (usize, usize)) -> Result<String, String> {
    use file_core::table::export::{write, As};
    use file_core::table::query::Cells;
    let of = |cells: &dyn Cells, rows: usize, cols: usize| {
        let (r, c): (Vec<u32>, Vec<usize>) = ((0..rows.min(most.0) as u32).collect(), (0..cols.min(most.1)).collect());
        write(cells, &r, &c, true, As::Markdown)
    };
    match crate::sheet::read(path, None)? {
        crate::sheet::Read::Table(table, ..) => Ok(of(&table, table.rows(), table.cols())),
        crate::sheet::Read::Book(doc, _) => {
            let wb = doc.wb.clone();
            let shown: Vec<usize> = (0..wb.sheets.len()).filter(|ix| wb.sheet(*ix).is_some_and(|s| s.used_range().is_some() && s.visibility == gridcraft_model::Visibility::Visible)).collect();
            let mut out = String::new();
            for ix in &shown {
                let Some(sheet) = wb.sheet(*ix) else { continue };
                let used = sheet.used_range().map_or((0, 0), |u| (u.end.row + 1, u.end.col + 1));
                if shown.len() > 1 {
                    out.push_str(&format!("**{}**\n\n", sheet.name));
                }
                out.push_str(&of(&crate::sheet::data::BookCells(wb.clone(), *ix, used.0, used.1), used.0 as usize, used.1 as usize));
                out.push('\n');
            }
            Ok(out)
        }
    }
}

/// A document's or a deck's pages as a PDF, made once and kept for as long as
/// the file is the one it was made of.
fn as_pages(path: &Path, meta: &std::fs::Metadata) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let dir = file_core::paths::cache_dir().join("frames");
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        for file in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if file.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > PAGES_KEPT)) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    });
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok(), env!("CARGO_PKG_VERSION")).hash(&mut h);
    let to = dir.join(format!("{:016x}.pdf", h.finish()));
    if to.is_file() {
        return Ok(to);
    }
    let bytes = if crate::deck::opens(&ext_of(path)).is_some() {
        let deck = crate::deck::read(path)?;
        deckcraft_pdf::export(deck.shown(), &deckcraft_pdf::PdfOptions::default()).map_err(|e| e.to_string())?
    } else {
        let doc = crate::word::read(path)?;
        let lay = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
        wordcraft_pdf::export_layout(&doc, &lay, &wordcraft_pdf::PdfOptions { include_markup: true, ..Default::default() }).map_err(|e| e.to_string())?
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    file_core::paths::write_atomic(&to, &bytes).map_err(|e| e.to_string())?;
    Ok(to)
}

impl Pane {
    /// A pane for a frame, with what was read of its file. It has no tools and
    /// keeps nothing: what of it shows is drawn by its frame (`figure.rs`).
    pub(crate) fn framed(path: &Path, read: Read, follows: Follows, scrollers: Rc<Scrollers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut me = Self::new(path, scrollers, window, cx);
        me.framed = Some(follows);
        me.raw = false;
        me.focus_due = false;
        me.left = Default::default();
        me.view = Some(read.view);
        me
    }

    /// Another reading of the file in the frame.
    pub(crate) fn frame_again(&mut self, read: Read, cx: &mut Context<Self>) {
        self.view = Some(read.view);
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.look_again(cx));
        }
        cx.notify();
    }

    /// Brought up to date in a room of the frame's. Words are the rendered
    /// editor, read only, and pages the reader.
    pub(crate) fn frame_sync(&mut self, room: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Option<Framed> {
        self.room = room;
        self.ui_scale = window.scale_factor();
        self.sync_editor(window, cx);
        self.sync_reader(window, cx);
        self.focus_due = false;
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, _| r.only_read());
            return Some(Framed::Pages(reader));
        }
        let editor = self.canvas()?;
        editor.update(cx, |e, cx| e.set_mode(crate::live::Mode::Reading, cx));
        Some(Framed::Words(editor, self.scroll.clone()))
    }
}

/// Where a link pressed in a frame goes.
pub(crate) type Follows = Rc<dyn Fn(&str, &mut App)>;

/// What a frame draws.
pub(crate) enum Framed {
    Words(Entity<crate::live::Editor>, ScrollHandle),
    Pages(Entity<crate::reader::Reader>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn text_of(read: Read) -> String {
        read.view.source.unwrap().to_string()
    }

    #[test]
    fn a_deck_from_before_2007_has_its_pages() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/layout-check-powerpoint97.ppt");
        assert_eq!(frames(&path), Some(Frames::Pages));
        let deck = crate::deck::read(&path).unwrap();
        let bytes = deckcraft_pdf::export(deck.shown(), &Default::default()).unwrap();
        assert!(file_core::export::Pages::made(bytes).unwrap().size(0).is_some());
    }

    #[test]
    fn a_frame_shows_a_note_its_part_or_a_table() {
        let dir = std::env::temp_dir().join(format!("framed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "---\ntitle: x\n---\n\n# One\n\nWords ^w\n\n## Two\n\nMore\n").unwrap();
        std::fs::write(dir.join("t.csv"), "a,b\n1,2\n").unwrap();
        std::fs::write(dir.join("c.py"), "x = 1\n").unwrap();
        let of = |name: &str, part| read(&dir.join(name), part).map(text_of);
        assert_eq!(of("a.md", None).unwrap(), "# One\n\nWords\n\n## Two\n\nMore");
        assert_eq!(of("a.md", Some("Two")).unwrap(), "## Two\n\nMore");
        assert_eq!(of("a.md", Some("^w")).unwrap(), "Words");
        assert!(of("a.md", Some("Three")).is_err());
        assert!(of("t.csv", None).unwrap().starts_with("| a"));
        assert_eq!(of("c.py", None).unwrap(), "```python\nx = 1\n```");
        assert_eq!((frames(Path::new("a.pdf")), frames(Path::new("a.png")), frames(Path::new("a.mp4")), frames(Path::new("a.xlsx"))), (Some(Frames::Pages), None, None, Some(Frames::Table)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
