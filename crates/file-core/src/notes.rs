//! What a note names and how it is found: a `[[wikilink]]` with its heading,
//! its block and its other words, the lines that are a picture or a card and
//! nothing else, the part of a note a frame shows, and what is offered as a
//! link is typed. A product with a library of notes answers `Notes`; without
//! one a name is looked for beside the file it is written in (`Beside`).

use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub use crate::export::html::{card_line, card_markup, entities, link_markup, parts, picture_line, picture_markup, Across, CardLine, CardSize, PictureLine, Width};
pub use crate::export::marks::{asked, asked_width};
pub use crate::export::attach::{card_meta, plain_start};

/// What stands between a link's brackets, `Note#Heading|words`, in its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Named<'a> {
    /// The note or the file, empty for the one the link is in.
    pub file: &'a str,
    /// A heading, one under another with `#` between them, or a block after
    /// a `^`.
    pub part: Option<&'a str>,
    /// The words that show in its place; of a picture, its width.
    pub words: Option<&'a str>,
}

/// A link's inside read. In a table the bar before the words is written `\|`.
pub fn named(inside: &str) -> Named<'_> {
    let (target, words) = match inside.split_once('|') {
        Some((t, w)) => (t.trim_end_matches('\\'), Some(w.trim())),
        None => (inside, None),
    };
    let (file, part) = match target.split_once('#') {
        Some((f, p)) => (f, Some(p.trim()).filter(|p| !p.is_empty())),
        None => (target, None),
    };
    Named { file: file.trim(), part, words }
}

/// How a link reads where it is given no words of its own: `Note › Heading`.
pub fn reads(inside: &str) -> String {
    let n = named(inside);
    if let Some(words) = n.words.filter(|w| !w.is_empty()) {
        return words.to_string();
    }
    let parts = n.part.into_iter().flat_map(|p| p.split('#')).map(|p| p.trim().trim_start_matches('^'));
    std::iter::once(n.file).chain(parts).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" › ")
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES
}

/// A heading of a text: its level, its words as they read, and the bytes of
/// its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub words: String,
    pub at: Range<usize>,
}

/// The headings of a text, those in code and in its YAML header left out.
pub fn headings(text: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut open: Option<Heading> = None;
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => open = Some(Heading { level: rank(level), words: String::new(), at: range }),
            Event::End(TagEnd::Heading(_)) => out.extend(open.take().map(|h| Heading { words: h.words.trim().to_string(), ..h })),
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) => {
                if let Some(h) = open.as_mut() {
                    h.words.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(h) = open.as_mut() {
                    h.words.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}

fn rank(level: HeadingLevel) -> usize {
    level as usize
}

/// A heading's words as a link to it is compared with them: a link cannot
/// hold a bracket, a bar, a `#` or a `^`, so those are not looked at, and
/// markdown's own address has a `-` for each space.
fn plain(words: &str) -> String {
    let kept: String = words.chars().map(|c| if matches!(c, '#' | '|' | '^' | '[' | ']' | '\\' | ':' | '%' | '-') { ' ' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A block's name at a line's end, `words ^name`, by the bytes of the name.
pub fn block_id(line: &str) -> Option<Range<usize>> {
    let end = line.trim_end().len();
    let at = line[..end].rfind('^')?;
    let name = &line[at + 1..end];
    let alone = at == 0 || line[..at].ends_with([' ', '\t']);
    (alone && !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(at + 1..end)
}

/// The blocks of a text that have a name: the name, the words it is of, and
/// the block's bytes.
pub fn blocks(text: &str) -> Vec<(String, String, Range<usize>)> {
    if !text.contains('^') {
        return Vec::new();
    }
    let all = block_ranges(text);
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(name) = block_id(line.trim_end_matches(['\n', '\r'])) {
            let here = at + name.start - 1;
            if let Some(ix) = all.iter().rposition(|(r, code)| r.start <= here && here < r.end && !code) {
                // A name on a line of its own is the block's over it.
                let own = text[all[ix].0.start..here].trim().is_empty();
                let of = if own { ix.checked_sub(1).unwrap_or(ix) } else { ix };
                let range = if own { all[of].0.start..at + name.end } else { all[of].0.clone() };
                out.push((line[name.clone()].to_string(), plain_start(text[all[of].0.clone()].trim_end().trim_end_matches(&line[name.start - 1..name.end]), 80), range));
            }
        }
        at += line.len();
    }
    out
}

/// The blocks a name can be of, in order: a paragraph, an item with what is
/// under it, a table, a quote, a block of code (which holds no name itself).
fn block_ranges(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        let code = match event {
            Event::Start(Tag::Paragraph | Tag::Item | Tag::Table(_) | Tag::BlockQuote(_) | Tag::Heading { .. }) => false,
            Event::Start(Tag::CodeBlock(_)) => true,
            _ => continue,
        };
        // A paragraph in an item is the item.
        if out.last().is_none_or(|(last, _)| last.start != range.start) {
            out.push((range, code));
        }
    }
    out
}

/// Which of a text's headings, in order and each with its level, a link by its
/// words means: `Heading`, or one under another, `Heading#Under`.
pub fn heading_of(all: &[(usize, &str)], part: &str) -> Option<usize> {
    let mut from = 0;
    let mut found: Option<usize> = None;
    for want in part.split('#').map(plain).filter(|w| !w.is_empty()) {
        let ix = (from..all.len()).find(|ix| plain(all[*ix].1) == want && found.is_none_or(|f| all[*ix].0 > all[f].0))?;
        found = Some(ix);
        from = ix + 1;
    }
    found
}

/// Where a part of a text begins and ends: a heading with all under it, down
/// to the next as high, or a block by its name. None where there is none.
pub fn part_of(text: &str, part: &str) -> Option<Range<usize>> {
    if let Some(name) = part.trim().strip_prefix('^') {
        return blocks(text).into_iter().find(|(n, ..)| n.eq_ignore_ascii_case(name.trim())).map(|(_, _, r)| r);
    }
    let all = headings(text);
    let ix = heading_of(&all.iter().map(|h| (h.level, h.words.as_str())).collect::<Vec<_>>(), part)?;
    let end = all[ix + 1..].iter().find(|h| h.level <= all[ix].level).map_or(text.len(), |h| h.at.start);
    Some(all[ix].at.start..end)
}

/// A note as it is shown in another: with its blocks' names taken off, which
/// say nothing to a reader.
pub fn shown(text: &str) -> String {
    if !text.contains('^') {
        return text.to_string();
    }
    let mut fence: Option<char> = None;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let mark = ['`', '~'].into_iter().find(|c| t.starts_with(&c.to_string().repeat(3)));
        match (fence, mark) {
            (None, Some(c)) => fence = Some(c),
            (Some(f), Some(c)) if f == c => fence = None,
            _ => {}
        }
        match block_id(line.trim_end_matches(['\n', '\r'])).filter(|_| fence.is_none()) {
            Some(name) => {
                out.push_str(line[..name.start - 1].trim_end());
                out.push_str(&line[name.end..]);
            }
            None => out.push_str(line),
        }
    }
    out
}

/// A picture, a file or a card alone on its line.
#[derive(Clone, Debug, PartialEq)]
pub struct Lone {
    /// Where it leads, as written: an address, a path or a name.
    pub src: String,
    /// The part of the file it shows (`![[Note#Heading]]`).
    pub part: Option<String>,
    /// Its words, as they read.
    pub words: String,
    pub width: Option<Width>,
    pub across: Option<Across>,
    /// How it is written, so it is written so again.
    pub written: Written,
    pub card: Option<CardSize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// `![words](src)`
    Markdown,
    /// `![[name]]`
    Wiki,
    /// `<img>`, `<embed>` or a card's `<a>`, in a `<p>` or not.
    Html,
}

/// The one picture, file or card a line holds, when it holds that and nothing
/// else. `wiki` is whether `![[name]]` is read.
pub fn lone(line: &str, wiki: bool) -> Option<Lone> {
    let t = line.trim();
    if line.starts_with(['\t']) || line.starts_with("    ") {
        return None;
    }
    if t.starts_with('<') {
        if let Some(c) = card_line(line) {
            return Some(Lone { words: entities(&line[c.words.clone()]), src: c.href, part: None, width: None, across: c.across, written: Written::Html, card: Some(c.size) });
        }
        let p = picture_line(line)?;
        return Some(Lone { words: entities(&line[p.alt.clone()]), src: p.src, part: None, width: p.width, across: p.across, written: Written::Html, card: None });
    }
    if let Some(inside) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
        if !wiki || inside.contains("]]") || inside.contains("[[") {
            return None;
        }
        let n = named(inside);
        let width = n.words.and_then(asked);
        let words = n.words.filter(|_| width.is_none()).unwrap_or("").to_string();
        return (!n.file.is_empty() || n.part.is_some()).then(|| Lone { src: n.file.to_string(), part: n.part.map(str::to_string), words, width, across: None, written: Written::Wiki, card: None });
    }
    if !t.starts_with("![") {
        return None;
    }
    let mut events = Parser::new_ext(t, Options::empty()).into_offset_iter();
    let mut found: Option<(String, String)> = None;
    let mut depth = 0;
    let mut said = String::new();
    for (event, range) in events.by_ref() {
        match event {
            Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {}
            Event::Start(Tag::Image { dest_url, .. }) if depth == 0 && range == (0..t.len()) => {
                found = Some((dest_url.to_string(), String::new()));
                depth = 1;
            }
            Event::End(TagEnd::Image) => depth -= 1,
            Event::Start(Tag::Image { .. }) => return None,
            Event::Text(words) | Event::Code(words) if depth > 0 => said.push_str(&words),
            _ if depth > 0 => {}
            _ => return None,
        }
    }
    let (src, _) = found?;
    let width = said.rsplit_once('|').and_then(|(_, w)| asked(w)).or_else(|| asked_width(&said).map(Width::Px));
    let words = match (width, said.rsplit_once('|')) {
        (Some(_), Some((w, _))) => w.trim_end_matches('\\').to_string(),
        (Some(_), None) => String::new(),
        (None, _) => said,
    };
    Some(Lone { src, part: None, words, width, across: None, written: Written::Markdown, card: None })
}

impl Lone {
    /// The part of its file it shows, said between the brackets or after the
    /// `#` of an address.
    pub fn part_shown(&self) -> Option<String> {
        self.part.clone().or_else(|| self.src.split_once('#').map(|(_, p)| crate::export::decoded(p)).filter(|p| !p.is_empty()))
    }

    /// The line as it is written once it is placed and sized: markdown, or the
    /// brackets it had, while it is at the left and its own size, else HTML
    /// any app reads. `embed` is a PDF's and any other file's that is no
    /// picture; `beside` is the file's address where a name alone led to it.
    pub fn line(&self, embed: bool, beside: Option<&str>) -> String {
        if let Some(size) = self.card {
            return card_markup(&self.src, &self.words, size, self.across.unwrap_or_default());
        }
        let across = if self.width == Some(Width::Share(100)) { Across::Start } else { self.across.unwrap_or_default() };
        if self.written == Written::Wiki && across == Across::Start {
            let part = self.part.as_ref().map(|p| format!("#{p}")).unwrap_or_default();
            let words = match self.width {
                Some(w) => format!("|{}", w.written()),
                None if self.words.is_empty() => String::new(),
                None => format!("|{}", self.words),
            };
            return format!("![[{}{part}{words}]]", self.src);
        }
        picture_markup(beside.unwrap_or(&self.src), &self.words, self.width, across, embed)
    }
}

/// A text's `[[name` still open at `at`, a byte of it: the bytes of what is
/// typed after the brackets up to `at`, whether it is a frame's, and how many
/// brackets close it right after: an editor may have put them in, or one.
pub fn typed(line: &str, at: usize) -> Option<(Range<usize>, bool, usize)> {
    let before = line.get(..at)?;
    let open = before.rfind("[[")?;
    let inside = &before[open + 2..];
    // In a code span, or past the words, which are a person's own.
    if inside.contains(['[', ']', '|']) || before[..open].matches('`').count() % 2 == 1 {
        return None;
    }
    let closes = line[at..].bytes().take_while(|b| *b == b']').count().min(2);
    Some((open + 2..at, before[..open].ends_with('!'), closes))
}

/// Something a link that is being typed may lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// What it is called, and where it is or what it says.
    pub name: String,
    pub detail: String,
    /// What is written between the brackets.
    pub write: String,
    /// The file its icon is of; none for a part of a note.
    pub file: Option<PathBuf>,
}

/// How well a name answers what was typed, the less the better: it begins
/// with it, a word of it does, it holds it, it has its letters in order. None
/// where it does not.
pub fn answers(name: &str, typed: &str) -> Option<usize> {
    let (name, typed) = (name.to_lowercase(), typed.trim().to_lowercase());
    if typed.is_empty() || name.starts_with(&typed) {
        return Some(usize::from(name != typed));
    }
    if let Some(at) = name.find(&typed) {
        return Some(if name[..at].ends_with(|c: char| !c.is_alphanumeric()) { 2 } else { 3 });
    }
    let mut rest = name.chars();
    typed.chars().filter(|c| !c.is_whitespace()).all(|c| rest.any(|n| n == c)).then_some(4)
}

/// The most a list of them has.
pub const OFFERS: usize = 40;

/// Those that answer what was typed, the best first and each as good in the
/// order it came.
pub fn ranked(all: impl IntoIterator<Item = Offer>, typed: &str) -> Vec<Offer> {
    let mut found: Vec<(usize, Offer)> = all.into_iter().filter_map(|o| Some((answers(&o.name, typed)?, o))).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().take(OFFERS).map(|(_, o)| o).collect()
}

/// The parts of a note there are links to: its headings, or its blocks with a
/// name after a `^`.
pub fn parts_offered(file: &str, text: &str, typed: &str) -> Vec<Offer> {
    match typed.strip_prefix('^') {
        Some(typed) => ranked(blocks(text).into_iter().map(|(name, words, _)| Offer { write: format!("{file}#^{name}"), name, detail: words, file: None }), typed),
        None => {
            let bare = |w: &str| w.chars().map(|c| if matches!(c, '#' | '|' | '^' | '[' | ']') { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            ranked(headings(text).into_iter().filter(|h| !h.words.is_empty()).map(|h| Offer { write: format!("{file}#{}", bare(&h.words)), name: h.words, detail: "#".repeat(h.level), file: None }), typed)
        }
    }
}

/// How the product's notes are found, named and made. Every one is asked off
/// the window's thread, but `library` and `makes`, which are asked as a note
/// is drawn.
pub trait Notes: Send + Sync {
    /// Whether `[[name]]` is always a link here, one that leads nowhere too.
    /// Without a library only one that leads to a file is, and any other
    /// stands as it is written: not every text means a link by it.
    fn library(&self) -> bool {
        false
    }

    /// Whether a press on a link that leads nowhere makes its note
    /// (`PaneEvent::Make`).
    fn makes(&self) -> bool {
        self.library()
    }

    /// The file a name leads to, from the file it is written in: a wikilink's,
    /// a picture's or a link's address, with no heading in it.
    fn find(&self, from: &Path, name: &str) -> Option<PathBuf> {
        beside(from, name)
    }

    /// What may be linked to, as a name is typed; for a frame (`![[`) the
    /// pictures and the files too. A heading's or a block's is not asked
    /// (`parts_offered`).
    fn offers(&self, from: &Path, typed: &str, frame: bool) -> Vec<Offer> {
        ranked(neighbors(from, frame), typed)
    }

    /// A picture pasted, or drawn, written where the product keeps such, and
    /// where that is.
    fn keep(&self, from: &Path, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        beside_as(from.parent().unwrap_or(Path::new("")), "image", ext, bytes).map_err(|e| e.to_string())
    }

    /// A file dropped or chosen for a note: brought to where the product keeps
    /// such, or left where it is.
    fn bring(&self, _from: &Path, file: &Path) -> Result<PathBuf, String> {
        Ok(file.to_path_buf())
    }

    /// How a file brought in is written in the note; none for the plain way,
    /// by its path from the note's folder.
    fn reference(&self, _from: &Path, _file: &Path) -> Option<String> {
        None
    }

    /// Whether a file's name may be changed where it stands in a note, which
    /// the product does with every link to it (`PaneEvent::Rename`).
    fn renames(&self, _file: &Path) -> bool {
        false
    }

    /// Whether a file may be read now. One on another machine that is not
    /// here yet is not waited for.
    fn at_hand(&self, _file: &Path) -> bool {
        true
    }
}

/// The plain answers, for a file on its own.
pub struct Beside;

impl Notes for Beside {}

/// The kinds a name with no extension may be of.
const NOTES: [&str; 5] = ["md", "markdown", "qmd", "Rmd", "rmd"];

/// A name looked for from the folder of the file it is written in: the path
/// as it is written, then a note of that name.
pub fn beside(from: &Path, name: &str) -> Option<PathBuf> {
    crate::export::Links::find(&crate::export::Beside, from, name)
}

fn neighbors(from: &Path, frame: bool) -> Vec<Offer> {
    let Some(folder) = from.parent() else { return Vec::new() };
    let mut found: Vec<(bool, String, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .take(4000)
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let note = path.extension().is_some_and(|x| NOTES.iter().any(|n| x.eq_ignore_ascii_case(n)));
            (!name.starts_with('.') && path != from && (note || frame) && path.is_file()).then_some((note, name, path))
        })
        .collect();
    found.sort_by_cached_key(|(note, name, _)| (!note, crate::files::name_order(name)));
    found
        .into_iter()
        .map(|(note, name, path)| {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            // Another kind of the same name takes the name whole.
            let plain = note && NOTES.iter().find(|e| folder.join(format!("{stem}.{e}")).is_file()).is_some_and(|e| name.ends_with(&format!(".{e}")));
            Offer { write: if plain { stem.clone() } else { name.clone() }, name: if plain { stem } else { name }, detail: String::new(), file: Some(path) }
        })
        .collect()
}

/// Bytes written in a folder under a name nothing there has: `stem.ext`,
/// `stem-1.ext`.
pub fn beside_as(dir: &Path, stem: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    let mut n = 0;
    loop {
        let path = dir.join(if n == 0 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|_| path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_read_in_its_parts() {
        let n = |s| {
            let n = named(s);
            (n.file, n.part, n.words)
        };
        assert_eq!(n("Plan"), ("Plan", None, None));
        assert_eq!(n("Plan#Next steps|there"), ("Plan", Some("Next steps"), Some("there")));
        assert_eq!(n("#^a1"), ("", Some("^a1"), None));
        assert_eq!(n("map.png\\|120"), ("map.png", None, Some("120")));
        assert_eq!((reads("Plan#One#Two"), reads("Plan|x"), reads("#Here")), ("Plan › One › Two".into(), "x".into(), "Here".into()));
    }

    const TEXT: &str = "---\ntitle: \"# no\"\n---\n# Top\n\nWords ^first\n\n## One: a [b]\n\n- item ^it\n  - under\n- next\n\n```\n# not one ^no\n```\n\n## Two\n\nend\n\n| a |\n|---|\n| 1 |\n\n^tab\n\n# Last\n";

    #[test]
    fn a_part_is_found_by_its_heading_or_its_name() {
        let of = |p| part_of(TEXT, p).map(|r| TEXT[r].trim_end().to_string());
        assert_eq!(headings(TEXT).iter().map(|h| (h.level, h.words.as_str())).collect::<Vec<_>>(), [(1, "Top"), (2, "One: a [b]"), (2, "Two"), (1, "Last")]);
        assert!(of("Top").unwrap().ends_with("^tab"));
        assert_eq!(of("top#two").unwrap(), "## Two\n\nend\n\n| a |\n|---|\n| 1 |\n\n^tab");
        assert!(of("One a b").unwrap().starts_with("## One"));
        assert_eq!(of("one-a-b"), of("One a b"));
        assert_eq!(lone("![x](Plan.md#next-steps)", true).unwrap().part_shown().as_deref(), Some("next-steps"));
        assert_eq!(of("Last#Two"), None);
        assert_eq!(of("^first").unwrap(), "Words ^first");
        assert_eq!(of("^it").unwrap(), "- item ^it\n  - under");
        assert_eq!(of("^tab").unwrap(), "| a |\n|---|\n| 1 |\n\n^tab");
        assert_eq!(of("^no"), None);
        assert_eq!(shown("Words ^first\n```\nx ^no\n```\n2^10"), "Words\n```\nx ^no\n```\n2^10");
    }

    #[test]
    fn a_line_that_is_one_thing_is_told() {
        let l = |s: &str| lone(s, true).unwrap();
        assert_eq!((l("![A cat](a%20b.png)").src, l("![A cat](a%20b.png)").words), ("a%20b.png".into(), "A cat".into()));
        assert_eq!(l("![cat|300](a.png)").width, Some(Width::Px(300)));
        assert_eq!(l("![|50%](a.png)").width, Some(Width::Share(50)));
        assert_eq!(l("![[a.png|120]]").width, Some(Width::Px(120)));
        assert_eq!(l("![[Plan#Next]]").part.as_deref(), Some("Next"));
        assert_eq!(l("<p align=\"center\"><img src=\"a.png\" width=\"40\"></p>").across, Some(Across::Center));
        assert_eq!(l("<a href=\"a.pdf\" data-card=\"small\">A</a>").card, Some(CardSize::Small));
        for no in ["words ![a](b)", "![a](b) words", "![a](b) ![c](d)", "[a](b)", "    ![a](b)", "![[a]] and ![[b]]", "![a]", ""] {
            assert_eq!(lone(no, true), None, "{no}");
        }
        assert_eq!(lone("![[a.png]]", false), None);
    }

    #[test]
    fn a_line_is_written_as_it_was_or_as_html() {
        let mut l = lone("![[a.png]]", true).unwrap();
        assert_eq!(l.line(false, None), "![[a.png]]");
        l.width = Some(Width::Px(200));
        assert_eq!(l.line(false, None), "![[a.png|200]]");
        l.across = Some(Across::Center);
        assert_eq!(l.line(false, Some("pics/a.png")), "<p align=\"center\"><img src=\"pics/a.png\" alt=\"\" width=\"200\"></p>");
        let mut m = lone("![A cat](a.png)", true).unwrap();
        m.width = Some(Width::Share(100));
        let html = m.line(false, None);
        assert_eq!(html, "<img src=\"a.png\" alt=\"A cat\" width=\"100%\">");
        let mut back = lone(&html, true).unwrap();
        back.width = None;
        assert_eq!(back.line(false, None), "![A cat](a.png)");
    }

    #[test]
    fn a_link_being_typed_is_seen() {
        let t = |s: &str| typed(&s.replace('^', ""), s.find('^').unwrap()).map(|(r, f, c)| (s.replace('^', "")[r].to_string(), f, c));
        assert_eq!(t("see [[Pl^"), Some(("Pl".into(), false, 0)));
        assert_eq!(t("see ![[Pl^]] on"), Some(("Pl".into(), true, 2)));
        assert_eq!(t("[[Pl^]"), Some(("Pl".into(), false, 1)));
        for no in ["see [[Plan]] on^", "a [b^", "[[a|b^]]", "`[[a^"] {
            assert_eq!(t(no), None, "{no}");
        }
    }

    #[test]
    fn the_best_answer_comes_first() {
        let offer = |n: &str| Offer { name: n.into(), detail: String::new(), write: n.into(), file: None };
        let names: Vec<String> = ranked(["Explain", "A plan", "Planet", "Plan", "Pal in"].map(offer), "plan").into_iter().map(|o| o.name).collect();
        assert_eq!(names, ["Plan", "Planet", "A plan", "Explain"]);
        assert_eq!(parts_offered("N", TEXT, "on")[0].write, "N#One: a b");
        assert_eq!(parts_offered("N", TEXT, "^")[0], Offer { name: "first".into(), detail: "Words".into(), write: "N#^first".into(), file: None });
    }

    #[test]
    fn beside_a_file_its_neighbors_are_offered() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["here.md", "Plan.md", "Plan.qmd", "a.png", ".hid.md"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        let from = dir.path().join("here.md");
        let names = |frame| Beside.offers(&from, "", frame).into_iter().map(|o| o.write).collect::<Vec<_>>();
        assert_eq!(names(false), ["Plan", "Plan.qmd"]);
        assert_eq!(names(true), ["Plan", "Plan.qmd", "a.png"]);
        assert_eq!(Beside.find(&from, "Plan"), Some(dir.path().join("Plan.md")));
        assert_eq!(Beside.find(&from, "Gone"), None);
    }
}
