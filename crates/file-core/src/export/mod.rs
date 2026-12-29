//! A file made into another: what is read here as markdown (a note, Quarto,
//! LaTeX, Typst, a notebook) set as a PDF by Typst compiled in (`set.rs`), as
//! a Word document (`docx.rs`) and as one web page (`web.rs`), and a `.typ`
//! file set by Typst itself (`typst_file.rs`). A PDF's pages are drawn by
//! `pages.rs`, whoever made it, so a preview is of the very bytes that are
//! written.
//!
//! Nothing here writes the file it reads, and nothing asks the network.
//! `docs/export.md` of `file-view` has the whole of it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::math::Dialect;

pub(crate) mod attach;
pub mod clip;
mod divs;
pub mod docx;
pub(crate) mod html;
pub(crate) mod marks;
pub(crate) mod measures;
pub mod pages;
pub(crate) mod read;
pub mod set;
pub mod typst_file;
pub mod web;

pub use pages::{Pages, Picture};
pub use set::{carry, forget, Laid};

/// How a text is set, as an export sheet last left it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    /// `a3`, `a4`, `a5`, `letter`, `legal` or `tabloid`; empty, what the
    /// person's region prints on (`paper_of_locale`).
    pub paper: String,
    pub landscape: bool,
    /// `small`, `normal` or `large`.
    pub margins: String,
    /// The words' size in points. Code goes with it.
    pub size: f32,
    /// `tight`, `normal` or `loose`.
    pub spacing: String,
    /// The file's name over its words.
    pub name: bool,
    pub numbers: bool,
    pub contents: bool,
    /// Off, the page is ink on paper alone, for a printer with no color.
    pub color: bool,
    /// Each top heading starts a page.
    pub breaks: bool,
    /// The files the text embeds or links to, after its words, each with a
    /// way there and back (`attach`).
    pub attached: bool,
    /// Set on one page as long as the text, with no paper's height: a
    /// picture of it, and the web's page.
    pub long: bool,
}

impl Options {
    pub const LEAST_SIZE: f32 = 8.;
    pub const MOST_SIZE: f32 = 16.;
}

impl Default for Options {
    fn default() -> Self {
        Self { paper: String::new(), landscape: false, margins: "normal".into(), size: 10.5, spacing: "normal".into(), name: true, numbers: true, contents: false, color: true, breaks: false, attached: false, long: false }
    }
}

/// The text to set, as its editor holds it, changes and all.
pub struct Text<'a> {
    pub text: &'a str,
    pub title: &'a str,
    pub path: &'a Path,
    /// How a file it names is found and read.
    pub links: &'a dyn Links,
    /// Whether Quarto's syntax is read in it, and whose math it writes.
    pub quarto: bool,
    pub math: Dialect,
}

/// What a file set after a text reads as.
pub enum Reads {
    /// A note, by its own name, which may stand over it.
    Note { title: String, text: String },
    /// Any other file, as markdown.
    File(String),
}

/// What a document's YAML header says of it, for the top of its first page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Front {
    pub title: String,
    pub subtitle: String,
    pub by: String,
    pub date: String,
    pub summary: String,
}

impl Front {
    /// The lines under its title.
    pub(crate) fn lines(&self) -> Vec<&str> {
        [&self.subtitle, &self.by, &self.date].into_iter().map(String::as_str).filter(|l| !l.is_empty()).collect()
    }
}

/// What a text's front matter says over its words; none where it has no title.
pub(crate) fn front(text: &Text) -> Option<Front> {
    let (fields, _) = crate::files::front_matter(text.text)?;
    let of = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    // Its writers may be a list of names, or of what there is to say of each.
    let author = Some(of("author")).filter(|a| !a.is_empty()).unwrap_or_else(|| of("authors"));
    let named = |l: &&str| l.trim_start_matches(['-', ' ']).strip_prefix("name:").map(|n| n.trim().trim_matches(['"', '\'']).to_string());
    // A name at the first depth is a person's; one under it, a place's.
    let depth = author.lines().filter(|l| named(l).is_some()).map(|l| l.len() - l.trim_start_matches(['-', ' ']).len()).min().unwrap_or(0);
    let people: Vec<String> = author.lines().filter(|l| l.len() - l.trim_start_matches(['-', ' ']).len() == depth).filter_map(|l| named(&l)).collect();
    let by = if people.is_empty() { author.lines().map(str::trim).collect::<Vec<_>>().join(", ") } else { people.join(", ") };
    let front = Front { title: of("title"), subtitle: of("subtitle"), by, date: of("date"), summary: of("abstract") };
    (!front.title.is_empty()).then_some(front)
}

/// A text as the writers walk it: a card as the file it shows, embedded
/// (`attach`), and a document's summary, which its header holds, as its first
/// words.
pub(crate) fn walked(text: &Text, name: bool) -> String {
    let own = attach::cards_as_embeds(text.text);
    let summary = front(text).map(|f| f.summary).filter(|s| name && !s.is_empty());
    match (summary, crate::files::front_matter(&own)) {
        (Some(summary), Some((_, rest))) => format!("{}\n::: {{.abstract}}\n{summary}\n:::\n\n{rest}", &own[..own.len() - rest.len()]),
        _ => own.into_owned(),
    }
}

/// Markdown with the pictures written into it (`written_in`) named as files
/// of a folder, and those files: what a person can read and change.
pub fn pictures_out(text: &str, folder: &str) -> (String, Vec<(String, Vec<u8>)>) {
    let (mut out, mut files, mut rest) = (String::with_capacity(text.len().min(1 << 20)), Vec::new(), text);
    while let Some(at) = rest.find("](data:image/") {
        let from = at + 2;
        let end = rest[from..].find(')').map_or(rest.len(), |e| from + e);
        out.push_str(&rest[..from]);
        match written_in(&rest[from..end]) {
            Some((ext, bytes)) => {
                let name = format!("{}.{ext}", files.len() + 1);
                out.push_str(&format!("{}/{name}", folder.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29")));
                files.push((name, bytes));
            }
            None => out.push_str(&rest[from..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    (out, files)
}

/// How a product finds and reads what a text names. `Beside` is the plain
/// answer: a path from the text's own folder. A product with a library of
/// notes looks through it.
pub trait Links: Sync {
    fn find(&self, from: &Path, name: &str) -> Option<PathBuf>;

    fn read(&self, path: &Path) -> Option<Reads>;
}

pub struct Beside;

impl Links for Beside {
    fn find(&self, from: &Path, name: &str) -> Option<PathBuf> {
        let plain = name.strip_prefix("file://").unwrap_or(name);
        if plain.contains("://") {
            return None;
        }
        let cut = plain.find(['#', '?', '|']).unwrap_or(plain.len());
        let folder = from.parent()?;
        let tried = [plain, &plain[..cut]].map(decoded);
        let as_written = tried.iter().filter(|n| !n.is_empty()).map(|n| folder.join(n)).find(|p| p.is_file());
        // A wikilink names a note by its name alone.
        as_written.or_else(|| (!tried[1].is_empty()).then(|| ["md", "qmd", "markdown"].iter().map(|e| folder.join(format!("{}.{e}", tried[1]))).find(|p| p.is_file())).flatten())
    }

    fn read(&self, path: &Path) -> Option<Reads> {
        read_plain(path)
    }
}

/// A text file as it is set after another: markdown as itself, a document
/// written in another language as the markdown it reads as, a small table as
/// one, and any other text as a block of code. None for what is no text.
pub fn read_plain(path: &Path) -> Option<Reads> {
    /// The most of a file set after another.
    const MOST: u64 = 2 << 20;
    if std::fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let (_, text) = crate::coding::read(std::fs::read(path).ok()?)?;
    let name = path.file_name()?.to_string_lossy().to_string();
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let title = path.file_stem()?.to_string_lossy().to_string();
    Some(match ext.as_str() {
        "md" | "markdown" | "mdown" | "mkd" => Reads::Note { title, text },
        "qmd" | "rmd" => Reads::Note { title, text: crate::quarto::expand(&text, path) },
        "tex" | "latex" | "ltx" => Reads::File(crate::quarto::expand(&crate::latex::to_markdown(&text, path), path)),
        "ipynb" => Reads::File(crate::files::notebook_markdown(&text)?),
        "csv" | "tsv" | "tab" => {
            let table = crate::table::Table::new(std::sync::Arc::<str>::from(text.as_str()), crate::table::sniff(&text, &ext));
            let cols: Vec<usize> = (0..table.cols()).collect();
            let rows: Vec<u32> = (0..table.rows().min(500) as u32).collect();
            Reads::File(crate::table::export::write(&table, &rows, &cols, true, crate::table::export::As::Markdown))
        }
        _ => {
            let lang = crate::files::lang_for_path(&name);
            let fence = crate::files::fence_for(&text);
            Reads::File(format!("{fence}{lang}\n{}\n{fence}\n", text.trim_end()))
        }
    })
}

/// The product's part of the look: faces by family, in the order they are
/// tried, the system's faces for what those lack, and the accent's shades.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub words: Vec<String>,
    pub code: Vec<String>,
    pub fallbacks: Vec<String>,
    pub accent: String,
    pub link: String,
}

/// The papers on offer, each with its width and height in points.
pub const PAPERS: &[(&str, f64, f64)] = &[("a3", 841.89, 1190.55), ("a4", 595.28, 841.89), ("a5", 419.53, 595.28), ("letter", 612., 792.), ("legal", 612., 1008.), ("tabloid", 792., 1224.)];

/// Where Letter is what a printer holds.
const LETTER_REGIONS: &[&str] = &["US", "CA", "MX", "PR", "PH", "CL", "CO", "CR", "DO", "GT", "PA", "PE", "SV", "VE"];

/// The paper a locale (`en-US`, `zh-Hans-CN`) prints on.
pub fn paper_of_locale(locale: &str) -> &'static str {
    let letter = locale.split(['-', '_']).skip(1).any(|part| LETTER_REGIONS.iter().any(|r| r.eq_ignore_ascii_case(part)));
    if letter { "letter" } else { "a4" }
}

/// A paper's size in points, turned when it is landscape. An unknown one is
/// A4.
pub fn paper(name: &str, landscape: bool) -> (f64, f64) {
    let (_, w, h) = PAPERS.iter().find(|p| p.0 == name).copied().unwrap_or(PAPERS[1]);
    if landscape { (h, w) } else { (w, h) }
}

/// A margin's size in points.
pub fn margin(name: &str) -> f64 {
    let mm = match name {
        "small" => 14.,
        "large" => 34.,
        _ => 24.,
    };
    mm * 72. / 25.4
}

/// `chosen` ending in `.ext`; a name finished here, not where it was asked,
/// gets a number rather than land on a file it never asked about.
pub fn finished(chosen: &Path, ext: &str) -> PathBuf {
    if chosen.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        return chosen.to_path_buf();
    }
    let name = chosen.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    (0..)
        .map(|n| chosen.with_file_name(if n == 0 { format!("{name}.{ext}") } else { format!("{name} {n}.{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| chosen.with_extension(ext))
}

/// What a link writes for a letter it may not hold (`%20`), read.
pub fn decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// The language a page's rules go by, from what most of its words are in.
pub(crate) fn language(text: &str) -> &'static str {
    let (mut latin, mut han, mut kana, mut hangul) = (0usize, 0usize, 0usize, 0usize);
    for c in text.chars() {
        match c as u32 {
            0x41..=0x5A | 0x61..=0x7A => latin += 1,
            0x3040..=0x30FF => kana += 1,
            0xAC00..=0xD7A3 => hangul += 1,
            0x3400..=0x9FFF => han += 1,
            _ => {}
        }
    }
    if han + kana + hangul <= latin / 2 {
        "en"
    } else if kana > 0 {
        "ja"
    } else if hangul > han {
        "ko"
    } else {
        "zh"
    }
}

/// A notebook as markdown with the pictures it holds written into it.
pub fn notebook(raw: &str) -> Option<String> {
    crate::files::notebook_with(raw, &|held| {
        let of = |kind: &str| match held.get(kind)? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Array(lines) => Some(lines.iter().filter_map(|l| l.as_str()).collect()),
            _ => None,
        };
        if let Some((kind, data)) = ["image/png", "image/jpeg"].iter().find_map(|k| Some((k, of(k)?))) {
            return format!("![](data:{kind};base64,{})", data.split_whitespace().collect::<String>());
        }
        match of("image/svg+xml") {
            Some(svg) => format!("![](data:image/svg+xml;base64,{})", read::base64(svg.as_bytes())),
            None => String::new(),
        }
    })
}

/// A picture written into the text itself (`data:image/png;base64,…`): how
/// its file would end, and what would be in it.
pub(crate) fn written_in(src: &str) -> Option<(&'static str, Vec<u8>)> {
    let (kind, data) = src.strip_prefix("data:image/")?.split_once(";base64,")?;
    let ext = match kind {
        "png" => "png",
        "jpeg" | "jpg" => "jpeg",
        "gif" => "gif",
        "webp" => "webp",
        "svg+xml" => "svg",
        _ => return None,
    };
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for b in data.bytes() {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        held = held << 6 | six as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some((ext, out))
}

/// Whether a file is a picture a page can show.
pub(crate) fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tif", "tiff"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

/// A picture's width and height as it is shown: the two change places where
/// its camera says it stands on its side.
pub(crate) fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    use image::metadata::Orientation as O;
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    match decoder.orientation() {
        Ok(O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH) => Some((h, w)),
        _ => Some((w, h)),
    }
}

/// A JPEG turned as its camera says, for what shows a file's pixels as they
/// are kept (Word). None when it stands upright already.
pub(crate) fn upright(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = decoder.orientation().ok().filter(|o| *o != image::metadata::Orientation::NoTransforms)?;
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turn);
    let mut out = Vec::new();
    picture.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)).ok()?;
    Some(out)
}

/// An SVG drawn, so many pixels to one of its own, as a PNG.
pub(crate) fn drawn_svg(svg: &[u8], pixels: f32) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let (w, h) = ((tree.size().width() * pixels).ceil() as u32, (tree.size().height() * pixels).ceil() as u32);
    let mut out = tiny_skia::Pixmap::new(w.clamp(1, 8192), h.clamp(1, 8192))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(pixels, pixels), &mut out.as_mut());
    out.encode_png().ok()
}

/// Whether a file's name says it is Quarto's.
pub(crate) fn is_quarto(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["qmd", "rmd"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

/// Pixels as a PNG, at the dots an inch that make it the size it is on paper.
pub fn png(width: u32, height: u32, rgba: &[u8], dpi: f32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let per_meter = (dpi / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: per_meter, yppu: per_meter, unit: png::Unit::Meter }));
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plain UTF-8 was taken for no text, and no text a note links to was ever
    /// set after it.
    #[test]
    fn a_linked_text_is_read_whatever_it_is_written_in() {
        let dir = tempfile::tempdir().unwrap();
        let read = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            read_plain(&path)
        };
        assert!(matches!(read("a.md", b"# A\r\n\r\nWords"), Some(Reads::Note { title, text }) if title == "a" && text == "# A\n\nWords"));
        assert!(matches!(read("b.md", b"\xff\xfeA\0"), Some(Reads::Note { text, .. }) if text == "A"));
        assert!(matches!(read("c.py", b"x = 1"), Some(Reads::File(text)) if text.starts_with("```")));
        assert!(read("d.bin", b"a\0b").is_none());
    }

    #[test]
    fn a_region_prints_on_its_own_paper() {
        assert_eq!(paper_of_locale("en-US"), "letter");
        assert_eq!(paper_of_locale("zh-Hans-CN"), "a4");
        assert_eq!(paper_of_locale("en_AU"), "a4");
        assert_eq!(paper_of_locale("es-MX"), "letter");
        assert_eq!(paper_of_locale("en"), "a4");
    }

    #[test]
    fn a_header_says_who_wrote_it() {
        let text = "---\ntitle: \"A b\"\nauthor:\n  - name: Åsa L\n    affiliations:\n      - name: An Institute\n  - name: 张伟\ndate: 2026-11-30\n---\nx";
        let of = |text| front(&Text { text, title: "", path: Path::new("a.qmd"), links: &Beside, quarto: true, math: Dialect::Tex });
        let read = of(text).unwrap();
        assert_eq!((read.title.as_str(), read.by.as_str(), read.date.as_str()), ("A b", "Åsa L, 张伟", "2026-11-30"));
        assert_eq!(of("---\ntitle: T\nauthor: [A, B]\n---\n").unwrap().by, "A, B");
        assert_eq!(of("---\nformat: html\n---\n"), None);
    }

    #[test]
    fn a_picture_written_in_is_read() {
        for bytes in [&b"abc"[..], b"ab", b"a", b"abcd\xff"] {
            let src = format!("data:image/png;base64,{}", read::base64(bytes));
            assert_eq!(written_in(&src), Some(("png", bytes.to_vec())));
        }
        let raw = r#"{"cells":[{"cell_type":"code","source":"p","outputs":[{"output_type":"display_data","data":{"image/png":"QUJD\n","text/plain":"<fig>"}}]}]}"#;
        assert!(notebook(raw).unwrap().contains("![](data:image/png;base64,QUJD)"));
    }

    #[test]
    fn a_name_never_asked_about_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let asked = dir.path().join("a.pdf");
        std::fs::write(&asked, "x").unwrap();
        assert_eq!(finished(&asked, "pdf"), asked);
        assert_eq!(finished(&dir.path().join("a"), "pdf"), dir.path().join("a 1.pdf"));
        assert_eq!(finished(&dir.path().join("b.tar"), "pdf"), dir.path().join("b.tar.pdf"));
    }

    #[test]
    fn a_file_beside_a_text_is_found_as_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.md");
        for name in ["b c.png", "Plan.md", "x#1.png"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        let find = |n: &str| Beside.find(&from, n).map(|p| p.file_name().unwrap().to_string_lossy().to_string());
        assert_eq!(find("b%20c.png").as_deref(), Some("b c.png"));
        assert_eq!(find("Plan").as_deref(), Some("Plan.md"));
        assert_eq!(find("Plan.md#part").as_deref(), Some("Plan.md"));
        assert_eq!(find("x#1.png").as_deref(), Some("x#1.png"));
        assert_eq!(find(&format!("file://{}", dir.path().join("Plan.md").display())).as_deref(), Some("Plan.md"));
        assert_eq!(find("https://a.b/Plan.md"), None);
    }
}
