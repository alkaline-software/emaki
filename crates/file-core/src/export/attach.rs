//! The files a text embeds or links to, set after its words when it is made
//! into another file: a PDF by its pages, a note as it reads, any other file
//! as the markdown it reads as (`Links::read`). Each comes once, in the order
//! the text first names it, and the place that names it leads there and back.
//!
//! - Only the text's own references are followed: a note set after it brings
//!   none of its own, though one of its links that names a file already set
//!   here leads there.
//! - A picture is shown in the words already, and a video or a sound has
//!   nothing to set on paper; neither comes after.
//! - Nothing is read for a text that names no file. A PDF is read once for
//!   every layout of the export sheet (`forget` lets it go when the sheet
//!   closes), as Typst's own bytes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use pulldown_cmark::{Event, LinkType, Tag};
use typst::foundations::Bytes;

use super::{html, Pages, Reads, Text};

/// The most bytes of a PDF set after a text.
pub const PDF_BYTES: u64 = 120_000_000;

/// A file set after the text.
#[derive(Clone)]
pub struct Attached {
    /// Where it is, as `resolve` finds it.
    pub path: PathBuf,
    /// Its file's name, with its extension.
    pub name: String,
    /// What the way back and the place in the words call it: a note by its
    /// name, any other file by its file's name.
    pub title: String,
    pub body: Body,
}

#[derive(Clone)]
pub enum Body {
    /// A PDF's bytes and how many pages it has.
    Pdf { bytes: Bytes, pages: usize },
    /// A note's text.
    Note(String),
    /// What another file reads as, in markdown.
    File(String),
}

impl Attached {
    /// The text set as a note is, for a note or a file the preview reads.
    pub fn text(&self) -> Option<&str> {
        match &self.body {
            Body::Note(t) | Body::File(t) => Some(t),
            Body::Pdf { .. } => None,
        }
    }
}

/// Every place the note names a file, in order: what it names and
/// whether it is embedded (`![..](x)`, `![[x]]`, `<embed>`, `<img>`)
/// rather than linked.
fn references(text: &str, out: &mut Vec<(String, bool)>) {
    // In parts, as the note is read: a line under a picture is markdown
    // (`html::parts`).
    for ev in super::divs::events(text, false) {
        match ev {
            Event::Start(Tag::Image { dest_url, .. }) => out.push((dest_url.to_string(), true)),
            Event::Start(Tag::Link { link_type, dest_url, .. }) if !matches!(link_type, LinkType::Email) => out.push((dest_url.to_string(), false)),
            Event::InlineHtml(s) => match html::read_tag(&s) {
                html::Tag::Image { src, .. } => out.push((html::entities(&src), true)),
                // `<a href>`, a card's among them.
                html::Tag::Open { style: html::Style::Link(href), .. } => out.push((href, false)),
                _ => {}
            },
            Event::Html(s) => {
                // A block of HTML reads as the markdown it becomes, as it
                // is set; its lines come one at a time and are read whole.
                if let html::Tag::Image { src, .. } = html::read_tag(s.trim()) {
                    out.push((html::entities(&src), true));
                    continue;
                }
                let reads = html::to_markdown(&s);
                if !reads.markdown.is_empty() {
                    references(&reads.markdown, out);
                }
            }
            _ => {}
        }
    }
}

/// A note's text as the writers read it: a card's line (`html::card_line`)
/// is the file it shows embedded there, `![words](href)`, which each writer
/// sets as a card of its own; a card of a page of the web, its link.
pub fn cards_as_embeds(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("data-card") {
        return std::borrow::Cow::Borrowed(text);
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| match html::card_line(line) {
            Some(c) => {
                let lead = &line[..line.len() - line.trim_start().len()];
                let words = html::entities(&line[c.words]);
                let link = html::link_markup(&c.href, &words);
                if is_web(&c.href) { format!("{lead}{link}") } else { format!("{lead}!{link}") }
            }
            None => line.to_string(),
        })
        .collect();
    std::borrow::Cow::Owned(lines.join("\n"))
}

fn is_web(link: &str) -> bool {
    let l = link.trim_start().to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://")
}

/// What a card says of a file under its name: its kind and its size,
/// `PDF · 2.4 MB`, as the editor's cards say it.
pub fn card_meta(path: &Path) -> String {
    let kind = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
    [kind, size_words(bytes)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// A file's size as a person reads it.
pub fn size_words(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0 => String::new(),
        n if n < 1024 => format!("{n} B"),
        n if n < 1024 * 1024 => format!("{:.0} KB", b / 1024.),
        n if n < 1024 * 1024 * 1024 => format!("{:.1} MB", b / 1024. / 1024.),
        _ => format!("{:.1} GB", b / 1024. / 1024. / 1024.),
    }
}

/// The start of a document's words, as a card shows them: its marks and
/// its front matter left out, up to `most` characters.
pub fn plain_start(text: &str, most: usize) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut out = String::new();
    let mut head = false;
    // More is not read than can be shown, whatever marks are in it.
    let cut = text.char_indices().nth(most * 8 + 4000).map_or(text.len(), |(i, _)| i);
    for event in Parser::new_ext(&text[..cut], Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS) {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => head = true,
            Event::End(TagEnd::MetadataBlock(_)) => head = false,
            Event::Text(t) | Event::Code(t) if !head => t.chars().for_each(|c| {
                if !c.is_whitespace() {
                    out.push(c);
                } else if !out.ends_with(' ') {
                    out.push(' ');
                }
            }),
            Event::Start(Tag::List(_)) | Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell) => {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            _ => {}
        }
        if out.chars().count() > most * 2 {
            break;
        }
    }
    named_as_read(out.trim()).chars().take(most).collect()
}

/// `[[links]]` in words as they read, and a block's `^name` gone.
fn named_as_read(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find("[[") {
        let Some(end) = rest[at..].find("]]").map(|e| at + e) else { break };
        out.push_str(rest[..at].trim_end_matches('!'));
        out.push_str(&crate::notes::reads(&rest[at + 2..end]));
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    let named = |w: &&str| !(w.len() > 1 && w.starts_with('^') && w[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    out.split(' ').filter(named).collect::<Vec<_>>().join(" ")
}

impl Attached {
    /// A few of its words for its card: a note's or a document's start;
    /// none for a PDF, whose first page stands beside them.
    pub fn card_words(&self) -> Option<String> {
        self.text().map(|t| plain_start(t, 240)).filter(|s| !s.is_empty())
    }
}

/// The file a reference names, as the product finds one. The path is the
/// file's own, so two ways of naming it are one file.
pub fn resolve(note: &Text, dest: &str) -> Option<PathBuf> {
    if !dest.starts_with("file:") && super::read::live_address(dest) {
        return None;
    }
    let found = note.links.find(note.path, dest)?;
    Some(found.canonicalize().unwrap_or(found))
}

/// Every file the note embeds or links to that can be set after it, once
/// each, in the order it is first named.
pub fn gather(note: &Text) -> Vec<Attached> {
    let mut refs = Vec::new();
    references(note.text, &mut refs);
    if refs.is_empty() {
        return Vec::new();
    }
    let own = note.path.canonicalize().unwrap_or_else(|_| note.path.to_path_buf());
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for (dest, _) in refs {
        let Some(path) = resolve(note, &dest) else { continue };
        if path == own || seen.contains(&path) {
            continue;
        }
        seen.push(path.clone());
        if let Some(a) = read(note, &path) {
            out.push(a);
        }
    }
    out
}

/// A file as it is set after the text; none when it is a picture, a video or
/// a sound, or reads as nothing.
fn read(note: &Text, path: &Path) -> Option<Attached> {
    if !path.is_file() || super::is_picture(path) || crate::kinds::is_media(path) {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();
    let (title, body) = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        let (bytes, pages) = pdf_bytes(path)?;
        (name.clone(), Body::Pdf { bytes, pages })
    } else {
        match note.links.read(path)? {
            Reads::Note { title, text } => (title, Body::Note(text)),
            Reads::File(text) => (name.clone(), Body::File(text)),
        }
    };
    Some(Attached { path: path.to_path_buf(), name, title, body })
}

type Held = HashMap<PathBuf, (Option<SystemTime>, u64, Bytes, usize)>;

/// The PDFs read, by path, with the time and size they were read at.
static READ: LazyLock<Mutex<Held>> = LazyLock::new(Default::default);

/// A PDF's bytes and its page count; none when it is too large, locked,
/// or has no page.
fn pdf_bytes(path: &Path) -> Option<(Bytes, usize)> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > PDF_BYTES {
        return None;
    }
    let when = meta.modified().ok();
    let mut held = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, len, bytes, pages)) = held.get(path) {
        if *t == when && *len == meta.len() {
            return Some((bytes.clone(), *pages));
        }
    }
    let bytes = Bytes::new(std::fs::read(path).ok()?);
    let pages = Pages::made(bytes.to_vec()).ok()?.len();
    held.insert(path.to_path_buf(), (when, meta.len(), bytes.clone(), pages));
    Some((bytes, pages))
}

/// The PDFs read let go, as the export sheet closes.
pub fn forget() {
    READ.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// A PDF's pages as PNG pictures `width` pixels wide, for the writers
/// that cannot hold a PDF's page (Word and the web page): each with its
/// size in pixels. Read once for all its pages. A page that cannot be
/// drawn is left out.
pub fn pages_as_pictures(bytes: &Bytes, width: u32) -> Vec<(Vec<u8>, (u32, u32))> {
    pages_drawn(bytes, width, usize::MAX)
}

/// A PDF's first page as a PNG picture, for its card.
pub fn first_page(bytes: &Bytes, width: u32) -> Option<(Vec<u8>, (u32, u32))> {
    pages_drawn(bytes, width, 1).into_iter().next()
}

/// A PDF's first page as its card shows it: the top of the page, `width`
/// pixels wide and two thirds as tall, as a PNG. Cut here rather than by
/// the card's edge: Typst sets what overflows a box in its middle.
pub fn card_picture(bytes: &Bytes, width: u32) -> Option<(Vec<u8>, (u32, u32))> {
    let (png, (w, h)) = first_page(bytes, width)?;
    let page = image::load_from_memory(&png).ok()?;
    let tall = (w * 2 / 3).clamp(1, h);
    let top = page.crop_imm(0, 0, w, tall);
    let mut out = Vec::new();
    top.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some((out, (w, tall)))
}

fn pages_drawn(bytes: &Bytes, width: u32, most: usize) -> Vec<(Vec<u8>, (u32, u32))> {
    let Ok(pages) = Pages::made(bytes.to_vec()) else { return Vec::new() };
    let mut out = Vec::new();
    for page in 0..pages.len().min(most) {
        let Some((w, _)) = pages.size(page) else { continue };
        let Some(drawn) = pages.draw(page, width.clamp(1, 4096) as f32 / w) else { continue };
        let size = (drawn.width, drawn.height);
        if let Ok(png) = super::png(size.0, size.1, &drawn.rgba, 144.) {
            out.push((png, size));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_come_in_order_with_their_kind() {
        let mut out = Vec::new();
        references("A [[Other]] and ![](a.pdf).\n\n<p align=\"center\"><embed src=\"b.pdf\" title=\"B\"></p>\n\n[c](c.py) <img src=\"d.png\">\n", &mut out);
        let got: Vec<(&str, bool)> = out.iter().map(|(d, e)| (d.as_str(), *e)).collect();
        assert_eq!(got, vec![("Other", false), ("a.pdf", true), ("b.pdf", true), ("c.py", false), ("d.png", true)]);
        // A line under a picture is markdown, and a card names its file.
        let mut out = Vec::new();
        references("<img src=\"a.png\">\n![x](x.pdf)\n<a href=\"y.pdf\" data-card=\"small\">y</a>\n", &mut out);
        let got: Vec<&str> = out.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(got, vec!["a.png", "x.pdf", "y.pdf"]);
    }

    #[test]
    fn a_card_is_set_as_its_file_embedded() {
        let text = "Before\n  <a href=\"x y.pdf\" data-card=\"large\">Plan</a>\n<a href=\"https://a.b\" data-card=\"small\">Site</a>\n";
        assert_eq!(cards_as_embeds(text), "Before\n  ![Plan](<x y.pdf>)\n[Site](https://a.b)\n");
        assert_eq!(plain_start("---\nt: x\n---\n# Head\n\n- [ ] **one** [[Plan#Next|two]] ^why\n\n```py\nx - y\n", 100), "Head one two x - y");
        assert_eq!(size_words(2_500_000), "2.4 MB");
    }
}
