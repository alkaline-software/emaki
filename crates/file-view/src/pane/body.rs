//! What a file is shown as: read off the disk into a `FileBody`, whole
//! where it can be, with its text kept exactly where it may be written.

use super::*;
use file_core::coding::Coding;

/// The most of a file a preview reads, and the most lines of code it sets.
pub(crate) const PREVIEW_BYTES: usize = 64_000_000;

pub(crate) const PREVIEW_LINES: usize = 2_000_000;

/// A file as it was read.
#[derive(Clone)]
pub(crate) struct FileView {
    pub path: PathBuf,
    pub(crate) mtime: Option<std::time::SystemTime>,
    pub(crate) body: FileBody,
    /// The file's text as its editors hold it, when the pane holds all of it
    /// and all of it is text: what may be changed and written back as
    /// `coding` says.
    /// A file cut for the preview, or one with bytes that are no text,
    /// has none and is read only.
    pub(crate) source: Option<Arc<str>>,
    /// How its words are written on the disk: what a save writes them as.
    pub(crate) coding: Coding,
}

#[derive(Clone)]
pub(crate) enum FileBody {
    /// Markdown, drawn as the conversation draws it.
    Markdown(Arc<str>),
    /// Anything else that is text: its lines, the language they are
    /// in, and how many lines were left out.
    Code(Arc<str>, &'static str, usize),
    /// A Jupyter notebook, as markdown made of its cells
    /// (`files::notebook_markdown`); the file itself is JSON.
    Notebook(Arc<str>),
    /// A page of HTML, drawn as far as the toolkit's text view reads
    /// it: its words, headings, lists, tables, links and pictures. No
    /// style sheet and no script is run.
    Html(Arc<str>),
    /// A PDF, read in its own pane (`reader.rs`).
    Pdf,
    /// A table, on a grid of its own (`sheet.rs`): a comma- or
    /// tab-separated file, a Parquet file or a workbook, as it was read
    /// until the grid has taken it (`pane/grid.rs`).
    Grid(GridRead),
    /// A Word document, written in by its own pane (`word.rs`).
    Word,
    /// A PowerPoint deck, written in by its own pane (`deck.rs`).
    Deck,
    /// A picture, as large as it is in points, only to be looked at
    /// (`pane/looked.rs`), and the file it is drawn from.
    Picture((f32, f32), Arc<Path>),
    /// A workbook that opens with a password; true once a wrong one was
    /// given.
    Locked(bool),
    /// Not something the window shows, or not readable: why.
    None(String),
    /// Still being read off the main thread (`show_file`): nothing yet.
    Reading,
}

pub fn is_picture(path: &Path) -> bool {
    crate::pictures::can_draw(&path.to_string_lossy())
}

/// `text` as its formatter writes it (`file_core::format`), on a thread
/// of its own. The formatters are other people's (Air, dprint), and a
/// panic in a task of gpui's aborts the app: one that panics is a file
/// left as typed, and said.
pub(crate) fn formatted(lang: &str, path: &Path, text: &str, on: &[String]) -> Result<Option<String>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| file_core::format::format(lang, path, text, on))).unwrap_or_else(|_| Err(t("its formatter could not read it").to_string()))
}

/// `read_file` off the main thread. The readers are other people's
/// (calamine, Parquet, the LaTeX and Typst converters, the markdown
/// parser), and a panic in a task of gpui's aborts the app, so a file
/// one of them cannot take is one that cannot be shown.
pub(crate) fn read_file_safe(path: &Path) -> FileView {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_file(path))).unwrap_or_else(|_| FileView {
        path: path.to_path_buf(),
        mtime: None,
        body: FileBody::None(t("This document could not be read.").into()),
        source: None,
        coding: Coding::default(),
    })
}

/// An Office file read from what the last run left of it, where it left
/// any, else from itself: with the copy that could not be read, where one
/// could not.
pub(crate) fn drafted<T>(copy: Option<PathBuf>, path: &Path, read: impl Fn(&Path) -> Result<T, String>) -> (Result<T, String>, Option<PathBuf>) {
    match copy.map(|copy| (read(&copy), copy)) {
        Some((Ok(got), _)) => (Ok(got), None),
        Some((Err(_), copy)) => (read(path), Some(unread(&copy))),
        None => (read(path), None),
    }
}

/// A file read for its pane, a workbook from what the last run left of it.
/// A Word document, a deck and a PDF are read after, by the pane itself.
pub(crate) fn read_drafted(path: &Path, copy: Option<PathBuf>, shaper: Option<crate::fonts::Shaper>) -> (FileView, Option<PathBuf>) {
    let view = read_file_safe(path);
    colors_ready(&view.body, shaper);
    let Some(copy) = copy.filter(|_| !matches!(view.body, FileBody::Word | FileBody::Deck | FileBody::Pdf)) else { return (view, None) };
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::sheet::read(&copy, None)));
    match read {
        Ok(Ok(crate::sheet::Read::Book(mut book, said))) => {
            book.path = Some(path.to_string_lossy().to_string());
            let (body, source, coding) = grid_body(crate::sheet::Read::Book(book, said));
            (FileView { body, source, coding, ..view }, None)
        }
        _ => (view, Some(unread(&copy))),
    }
}

/// The languages of the code a file holds made ready to color it, and the
/// face it is set in, on this thread, which is not the window's: the first frame that shows the file
/// colors it, and compiled a language's queries there (R's take 80 ms).
fn colors_ready(body: &FileBody, shaper: Option<crate::fonts::Shaper>) {
    let mut names: Vec<String> = Vec::new();
    match body {
        FileBody::Code(_, lang, _) => names.push(lang.to_string()),
        FileBody::Markdown(text) | FileBody::Notebook(text) => {
            for line in text.lines() {
                let line = line.trim_start_matches(['>', ' ', '\t']);
                let Some(said) = line.strip_prefix("```").or_else(|| line.strip_prefix("~~~")) else { continue };
                let said = said.trim_start_matches(['`', '~', ' ', '{', '.']);
                let name = said.split(|c: char| c.is_whitespace() || "`,}{:=".contains(c)).next().unwrap_or_default().to_ascii_lowercase();
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        _ => {}
    }
    // More kinds than this in one file is a list of them, not code.
    names.truncate(12);
    std::thread::scope(|all| {
        if let (Some(shaper), FileBody::Code(text, ..)) = (&shaper, body) {
            all.spawn(|| shaper.set(text));
        }
        for name in &names {
            all.spawn(|| gpui_component::highlighter::prepare(name));
        }
    });
}

pub(crate) fn read_file(path: &Path) -> FileView {
    use std::io::Read as _;
    let meta = std::fs::metadata(path).ok();
    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
    let mut ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // Two kinds of text took the older Office's extensions for a template:
    // a graph's (.dot) and a translation's (.pot). The bytes say which.
    if matches!(ext.as_str(), "dot" | "pot") && crate::ole::is_file(path) {
        ext = if ext == "dot" { "doc" } else { "ppt" }.into();
    }
    if crate::word::opens(&ext).is_some() {
        return FileView { path: path.to_path_buf(), mtime, body: FileBody::Word, source: None, coding: Coding::default() };
    }
    if crate::deck::opens(&ext).is_some() {
        return FileView { path: path.to_path_buf(), mtime, body: FileBody::Deck, source: None, coding: Coding::default() };
    }
    if ext == "pdf" {
        return FileView { path: path.to_path_buf(), mtime, body: FileBody::Pdf, source: None, coding: Coding::default() };
    }
    // A table is read whole for the grid that shows it (`sheet.rs`).
    if crate::sheet::opens(&ext).is_some() {
        let (body, source, coding) = match crate::sheet::read(path, None) {
            Ok(read) => grid_body(read),
            // It opens with a password, asked for where it would stand.
            Err(why) if why.contains(gridcraft_engine::io::PASSWORD_REQUIRED) => (FileBody::Locked(false), None, Coding::default()),
            Err(why) => (FileBody::None(tf("{app} cannot show this file: {why}.", &[("app", &crate::app()), ("why", &why.trim_end_matches('.'))])), None, Coding::default()),
        };
        return FileView { path: path.to_path_buf(), mtime, body, source, coding };
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(PREVIEW_BYTES as u64 + 1).read_to_end(&mut bytes));
    let mut coding = Coding::default();
    let (body, source) = match read {
        Err(e) => (FileBody::None(tf("Could not read it: {e}", &[("e", &e)])), None),
        Ok(_) => {
            // A file in another encoding is read into UTF-8 and written
            // back as it was.
            if bytes.len() <= PREVIEW_BYTES {
                if let Some((how, text)) = file_core::coding::decode(&bytes) {
                    (coding, bytes) = (how, text.into_bytes());
                }
                // Its line breaks as the editors have them. A table's are
                // left: a cell of one may hold breaks of another kind.
                if bytes.contains(&b'\r') && !bytes.iter().take(8192).any(|b| *b == 0) {
                    bytes = match String::from_utf8(bytes) {
                        Ok(text) => {
                            let (how, text) = coding.with_plain_ends(text);
                            coding = how;
                            text.into_bytes()
                        }
                        Err(not) => not.into_bytes(),
                    };
                }
            }
            body_of(path, bytes, coding)
        }
    };
    FileView { path: path.to_path_buf(), mtime, body, source, coding }
}

/// The view of a file `text` was just written to as `coding` writes it:
/// never read off the disk again, where a second guess at its encoding could
/// be another one, and the next save then wrote it so.
pub(crate) fn written_view(path: &Path, text: &str, coding: Coding) -> FileView {
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let (body, source) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body_of(path, text.as_bytes().to_vec(), coding))).unwrap_or_else(|_| (FileBody::None(t("This document could not be read.").into()), None));
    FileView { path: path.to_path_buf(), mtime, body, source, coding }
}

/// A table as the pane holds it, with its text where that can be shown as
/// it is written.
fn grid_body(read: crate::sheet::Read) -> (FileBody, Option<Arc<str>>, Coding) {
    let (source, coding) = match &read {
        crate::sheet::Read::Table(_, coding, _, text) => (text.clone().filter(|t| t.len() <= PREVIEW_BYTES), *coding),
        crate::sheet::Read::Book(..) => (None, Coding::default()),
    };
    (FileBody::Grid(Arc::new(std::sync::Mutex::new(Some(read)))), source, coding)
}

/// A path as a picture's address. Windows' own mark between two folders is
/// markdown's for a letter meant as it is, and `C:\d\_a.png` was looked for
/// without it.
fn address(path: &str, windows: bool) -> String {
    match windows {
        true => format!("file://{}", path.replace('\\', "/")),
        false => format!("file://{path}"),
    }
}

/// `text` with each picture it shows by a path relative to the file
/// given the whole path from `dir`, the file's folder, as GitHub reads a
/// README: the view reads a relative path from the app's own folder, and
/// found nothing. Pictures written as markdown (`![](docs/a.png)`) and as
/// HTML (`<img src="docs/a.png">`); a block of code is code, and keeps
/// its words. An address (`https://…`) is fetched as it is (`fetch.rs`).
pub(crate) fn pictures_from(text: &str, dir: &Path, root: Option<&Path>) -> String {
    use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
    static SRC: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?i)<img\b[^>]*?\ssrc\s*=\s*["']([^"']+)["']"#).unwrap());
    // A path from `/` is from the project's root where there is one
    // (Quarto's rule); elsewhere it is left alone.
    let relative = |url: &str| !url.is_empty() && !url.starts_with(['#', '\\']) && !url.contains("://") && !url.starts_with("data:") && !url.starts_with("mailto:") && (root.is_some() || !url.starts_with('/'));
    let whole = |url: &str| match (url.strip_prefix('/'), root) {
        (Some(rest), Some(root)) => address(&root.join(rest).to_string_lossy(), cfg!(windows)),
        _ => address(&dir.join(url).to_string_lossy(), cfg!(windows)),
    };
    // Only a picture's address or an `<img>`'s `src` is changed: a text
    // with neither is not read through the parser, a whole file's at every
    // key in the rendered editor.
    if !text.contains("![") && !text.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"<img")) {
        return text.to_string();
    }
    // The live editor's own parser: this runs at every key too, and the one
    // that builds a tree took most of a key's time in a long file.
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    // Inside a picture's alt text, where another is only words.
    let mut within = 0;
    for (event, span) in Parser::new_ext(text, opts).into_offset_iter() {
        // Raw HTML too: a block (```` ```{=html} ````) and a span
        // (`` `<img …>`{=html} ``), which the view draws as HTML.
        let html = match &event {
            Event::Start(Tag::Image { link_type, dest_url, .. }) => {
                within += 1;
                if within == 1 && *link_type == LinkType::Inline && relative(dest_url) {
                    // The address as written, the last of the picture's
                    // words: the words before it are its alt text.
                    if let Some(at) = text[span.clone()].rfind(&**dest_url) {
                        let at = span.start + at;
                        let bracketed = text[..at].ends_with('<');
                        let url = whole(dest_url);
                        let url = if url.contains(' ') && !bracketed { format!("<{url}>") } else { url };
                        edits.push((at..at + dest_url.len(), url));
                    }
                }
                false
            }
            Event::End(TagEnd::Image) => {
                within -= 1;
                false
            }
            _ if within > 0 => false,
            Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_) => true,
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => info.starts_with("{=html"),
            Event::Code(_) => text[span.end..].starts_with("{=html}"),
            _ => false,
        };
        if html {
            for cap in SRC.captures_iter(&text[span.clone()]) {
                let m = cap.get(1).unwrap();
                if relative(m.as_str()) {
                    edits.push((span.start + m.start()..span.start + m.end(), whole(m.as_str())));
                }
            }
        }
    }
    if edits.is_empty() {
        return text.to_string();
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = text.to_string();
    for (range, with) in edits {
        out.replace_range(range, &with);
    }
    out
}

/// What the pane shows for a file that holds `bytes`, and its source
/// when it can be edited. The bytes are the file's, or what its editor
/// holds when that is to be read before it is saved (`edited_body`).
pub(crate) fn body_of(path: &Path, mut bytes: Vec<u8>, coding: Coding) -> (FileBody, Option<Arc<str>>) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // All of the file, and all of it text: it can be edited.
    let whole = bytes.len() <= PREVIEW_BYTES && std::str::from_utf8(&bytes).is_ok();
    let mut source: Option<Arc<str>> = None;
    let body = match () {
        () if bytes.iter().take(8192).any(|b| *b == 0) => FileBody::None(tf("{app} cannot show this kind of file.", &[("app", &crate::app())]).into()),
        () if crate::sheet::opens(&ext).is_some() && !crate::sheet::data::is_book(&ext) => {
            let (body, text, _) = grid_body(crate::sheet::of_text(String::from_utf8_lossy(&bytes).into(), &ext, coding));
            source = text;
            body
        }
        () => {
            let cut = bytes.len() > PREVIEW_BYTES;
            bytes.truncate(PREVIEW_BYTES);
            let text = String::from_utf8_lossy(&bytes).to_string();
            let lang = file_core::files::lang_for_path(&path.to_string_lossy());
            let notebook = (ext == "ipynb" && whole).then(|| file_core::files::notebook_markdown(&text)).flatten();
            if let Some(cells) = notebook {
                source = Some(text.as_str().into());
                FileBody::Notebook(cells.into())
            } else if (lang == "markdown" || written_as(path).is_some()) && !cut {
                if whole {
                    source = Some(text.as_str().into());
                }
                // A Quarto document is read with its includes pasted in
                // and its variables filled (`file_core::quarto`), and a
                // path from `/` is from its project's root. A LaTeX or a
                // Typst document is first written as one.
                let text = match written_as(path) {
                    Some(Written::Latex) => file_core::latex::to_markdown(&text, path),
                    Some(Written::Typst) => file_core::typst_doc::to_markdown(&text, path),
                    None => text,
                };
                let quarto = reads_as_quarto(path).is_some();
                let (text, root) = if quarto { (file_core::quarto::expand(&text, path), file_core::quarto::project_root(path)) } else { (text, None) };
                // The ids the conversion gave its headings are not the
                // file's words.
                let text = if written_as(path).is_some() { file_core::quarto::bare_headings(&text) } else { text };
                FileBody::Markdown(
                    match path.parent() {
                        Some(dir) => pictures_from(&text, dir, root.as_deref()),
                        None => text,
                    }
                    .into(),
                )
            } else if ["html", "htm", "xhtml"].contains(&ext.as_str()) && !cut {
                if whole {
                    source = Some(text.as_str().into());
                }
                FileBody::Html(text.into())
            } else {
                let total = text.lines().count();
                if whole && total <= PREVIEW_LINES {
                    source = Some(text.as_str().into());
                }
                // The editor's own copy is the file's, where the pane holds all of it.
                let kept: Arc<str> = source.clone().unwrap_or_else(|| text.lines().take(PREVIEW_LINES).collect::<Vec<_>>().join("\n").into());
                // A file cut by size has more lines than were counted.
                let dropped = total.saturating_sub(PREVIEW_LINES) + usize::from(cut);
                FileBody::Code(kept, lang, dropped)
            }
        }
    };
    (body, source)
}

/// A document written in another language that the pane reads as Quarto
/// does, once it is written as Quarto's markdown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Written {
    Latex,
    Typst,
}

pub(crate) fn written_as(path: &Path) -> Option<Written> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "tex" | "latex" | "ltx" => Some(Written::Latex),
        "typ" => Some(Written::Typst),
        _ => None,
    }
}

/// Whether the file reads as Quarto's markdown, and whose math it writes:
/// a Quarto or R Markdown document, and a LaTeX or Typst one written as
/// one.
pub(crate) fn reads_as_quarto(path: &Path) -> Option<file_core::math::Dialect> {
    use file_core::math::Dialect;
    match written_as(path) {
        Some(Written::Latex) => Some(Dialect::Tex),
        Some(Written::Typst) => Some(Dialect::Typst),
        None => path.extension().and_then(|e| e.to_str()).filter(|e| ["qmd", "rmd"].contains(&e.to_ascii_lowercase().as_str())).map(|_| Dialect::Tex),
    }
}

/// The file as it would read with `text` in it: what the pane shows as
/// it reads while its editor holds changes not saved.
pub(crate) fn edited_body(path: &Path, text: &str) -> FileBody {
    body_of(path, text.as_bytes().to_vec(), Coding::default()).0
}

/// Whether a file shows two ways, as it reads and as it is written:
/// markdown and HTML, a notebook, and a table the pane holds whole.
pub(crate) fn shows_two_ways(v: &FileView) -> bool {
    matches!(v.body, FileBody::Markdown(_) | FileBody::Html(_) | FileBody::Notebook(_)) || (matches!(v.body, FileBody::Grid(_)) && v.source.is_some())
}

/// What an HTML file's pictures were drawn for: the file, its words (as
/// a hash), the width in points, and the screen's pixels to a point,
/// in hundredths.
pub(crate) type HtmlKey = (PathBuf, u64, u32, u32);

pub(crate) fn html_hash(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    // Named, or `#[test]` is gpui's.
    use super::{address, pictures_from};
    use std::path::Path;

    #[test]
    fn a_windows_path_is_an_address_with_no_backslash() {
        assert_eq!(address(r"C:\d\_a\b.png", true), "file://C:/d/_a/b.png");
        assert_eq!(address(r"/d/a\b.png", false), r"file:///d/a\b.png");
    }

    #[test]
    fn a_picture_is_found_from_the_files_folder() {
        let at = |text: &str| pictures_from(text, Path::new("/d"), None);
        assert_eq!(at("![a](p/a.png \"t\") and ![b](<b c.png>)"), "![a](file:///d/p/a.png \"t\") and ![b](<file:///d/b c.png>)");
        assert_eq!(at("x <img alt=\"a.png\" src='a.png'>"), "x <img alt=\"a.png\" src='file:///d/a.png'>");
        assert_eq!(at("<p>\n<img src=\"a.png\">\n</p>"), "<p>\n<img src=\"file:///d/a.png\">\n</p>");
        assert_eq!(at("`<img src=\"a.png\">`{=html}"), "`<img src=\"file:///d/a.png\">`{=html}");
        assert_eq!(at("```{=html}\n<img src=\"a.png\">\n```"), "```{=html}\n<img src=\"file:///d/a.png\">\n```");
        for same in ["```\n![a](a.png)\n<img src=\"a.png\">\n```", "`![a](a.png)`", "![a](https://x.org/a.png)", "![a](/a.png)", "![a][b]\n\n[b]: a.png", "<img src=\"data:x\">"] {
            assert_eq!(at(same), same);
        }
        assert_eq!(pictures_from("![a](/a.png)", Path::new("/d"), Some(Path::new("/r"))), "![a](file:///r/a.png)");
    }
}
