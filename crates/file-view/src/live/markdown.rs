//! A text's markdown read for the live preview: what each line is (a
//! heading, a list item, a line of a fence, a row of a table), and every
//! inline span with where its marks stand, so the editor can hide the
//! marks of a span the caret is not in and draw the words styled.
//!
//! The reading is pulldown-cmark's, with offsets, over the whole text;
//! what is kept is by the line, since the editor draws by the line.
//! Nothing here knows the caret: the editor decides what to hide.
//!
//! A `[[wikilink]]` is read where the view around the editor says which lead
//! somewhere (`Wiki`), and stands as the words it is written with otherwise. A
//! block of HTML is told by its lines and nothing more.

use std::ops::Range;

use super::html::{self, Rgb, Style};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::lines::{list_line, quote_line, ListKind};

/// What a line is, by its block.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum LineKind {
    #[default]
    Text,
    Blank,
    Heading(u8),
    /// A setext heading's underline (`===` or `---`), under its words.
    SetextUnderline,
    /// The opening fence of a code block, with its language.
    FenceOpen(String),
    FenceClose,
    /// A line of code, in a fence or indented.
    Code,
    /// The `---` lines around a YAML header.
    FrontMatterEdge,
    FrontMatter,
    Rule,
    /// The first line of a table; the table is drawn here.
    TableFirst(usize),
    /// Any other line of a table, drawn as part of the first.
    TableRow(usize),
    Html,
    /// A line of a document's own code in Typst or LaTeX (`dialect.rs`):
    /// `#set`, a preamble, `\begin`, a comment. As it is written, quiet.
    Source,
}

/// A list item's mark on its first line, replaced by a widget: a disc, a
/// number, a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListMark {
    /// The marker as written, with its trailing space (`- `, `1. `, `- [ ] `).
    pub marker: Range<usize>,
    pub kind: ListKind,
    /// How deep the item is nested, from 0.
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LineInfo {
    pub kind: LineKind,
    /// Block syntax on the line, shown muted when the caret is on it and
    /// hidden otherwise: a heading's `#`s, a quote's `>`s.
    pub marks: Vec<Range<usize>>,
    pub quote_depth: usize,
    /// For each of those quotes, the outer first, how many list levels
    /// stand outside it: a quote in a list's item is drawn where the
    /// item's words are.
    pub quote_in: Vec<usize>,
    pub list: Option<ListMark>,
    /// How many list levels the line stands inside, for indent guides:
    /// a nested item's line, or a continuation line of one.
    pub list_depth: usize,
    /// Where a task line's words begin, for striking a done task through.
    pub task_done: bool,
    /// The bytes of the line's indent that belong to the blocks around
    /// it, as markdown reads them: a list item's, up to the column its
    /// words start at, and a fence's own indent, which its code is set
    /// in from. They are never drawn, so a line in an item stands at the
    /// item's words and a fenced block's every line starts at its edge.
    pub lead: Range<usize>,
    /// A GitHub alert's color, on every line of its quote.
    pub alert: Option<Rgb>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Strong,
    Em,
    Strike,
    Code,
    Link(String),
    /// A picture: its source. It is not drawn: its marks always show.
    Image(String),
    Highlight,
    Math,
    Footnote,
    Underline,
    Sub,
    Sup,
    Small,
    /// A tag's ink, its wash, or both.
    Color(Option<Rgb>, Option<Rgb>),
    /// `<br>`: the words after it stand on a line of their own.
    Break,
    /// Code among words in Typst or LaTeX (`#h(4pt)`, `\cite{x}`): as it
    /// is written, quiet, in the mono face; nothing of it hides.
    Source,
    /// A tag with no look of its own, or left unpaired; a comment; a
    /// backslash before a mark. Each is hidden and nothing else.
    Quiet,
}

/// An inline span in the whole text: its range, what it is, and its
/// opening and closing marks, which are hidden when the caret is away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: SpanKind,
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Span {
    /// The words between the marks.
    pub fn inner(&self) -> Range<usize> {
        self.open.end..self.close.start
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// A table, read from its lines: the header row first, the separator
/// left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub first: usize,
    pub last: usize,
    pub aligns: Vec<Align>,
    pub rows: Vec<Vec<String>>,
    /// Each row's cells, as bytes of their line: the words between the
    /// bars, or an empty range where a cell holds none.
    pub cells: Vec<Vec<Range<usize>>>,
    /// Each column's share of the room in hundredths, when a person has
    /// set them (`tables::widths_of`).
    pub shares: Option<Vec<f32>>,
}

impl Table {
    /// The line a row is written on: the separator stands after the head.
    pub fn line_of(&self, row: usize) -> usize {
        if row == 0 { self.first } else { self.first + 1 + row }
    }

    /// The row written on a line; the separator is none.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        match line.checked_sub(self.first)? {
            0 => Some(0),
            1 => None,
            below => Some(below - 1),
        }
    }

    pub fn columns(&self) -> usize {
        self.aligns.len().max(1)
    }
}

/// A block of HTML: its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlBlock {
    pub first: usize,
    pub last: usize,
}

/// A fenced block of code: its fence lines and its language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeBlock {
    pub first: usize,
    pub last: usize,
    pub lang: String,
    /// Whether the closing fence is there; without it the block runs to the end.
    pub closed: bool,
    /// A raw block of Typst or LaTeX in a Quarto document, read as its
    /// markup (`dialect.rs`) and drawn as it reads, with no plate.
    pub markup: Option<super::dialect::Dialect>,
}

/// A list as the parser found it: whether it is numbered, and the first
/// line of each of its items, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRange {
    pub ordered: bool,
    pub items: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub lines: Vec<LineInfo>,
    pub lists: Vec<ListRange>,
    /// Every span, in order of its start, the outer before the inner.
    pub spans: Vec<Span>,
    /// For each line, the spans that touch it, as indices into `spans`.
    pub line_spans: Vec<Vec<usize>>,
    pub tables: Vec<Table>,
    pub code_blocks: Vec<CodeBlock>,
    pub html_blocks: Vec<HtmlBlock>,
    pub line_starts: Vec<usize>,
    /// The files the text's `[[wikilinks]]` name, each once.
    pub names: Vec<String>,
    /// The text's definitions, a link's address or a footnote, by the line each is on: what says how a mark anywhere reads (`again.rs`).
    pub defs: Vec<(usize, String)>,
    /// One of them goes over several lines, and the text is only read whole.
    pub apart: bool,
    /// The reading failed, and every line is taken for words.
    pub unread: bool,
}

impl LineInfo {
    /// Whether a line is code, HTML or a header's: no sentence is in it.
    pub fn is_code(&self) -> bool {
        matches!(self.kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::Html | LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Source)
    }
}

impl Analysis {
    /// The line a byte of the whole text is on.
    #[allow(dead_code)]
    pub fn line_of(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        }
    }

    /// The code block a line is in, fences included.
    pub fn code_block_at(&self, line: usize) -> Option<&CodeBlock> {
        self.code_blocks.iter().find(|b| b.first <= line && line <= b.last)
    }

    /// The block of HTML a line is in.
    pub fn html_block_at(&self, line: usize) -> Option<&HtmlBlock> {
        self.html_blocks.iter().find(|b| b.first <= line && line <= b.last)
    }

    /// The table a line is in, by the line's kind.
    pub fn table_at(&self, line: usize) -> Option<&Table> {
        match self.lines.get(line)?.kind {
            LineKind::TableFirst(t) | LineKind::TableRow(t) => self.tables.get(t),
            _ => None,
        }
    }
}

/// The text read whole. The parser is a third party's and what is made
/// of its places slices the text by them, so the reading runs where a
/// panic is caught: a text that cannot be read is shown as plain lines.
/// The code span `a..b` stands in, as the editor reads `text`: its opening
/// backticks and its closing ones, the innermost where one holds another.
pub fn code_around(text: &str, a: usize, b: usize) -> Option<(Range<usize>, Range<usize>)> {
    analyze(text).spans.into_iter().filter(|s| s.kind == SpanKind::Code && s.range.start <= a && b <= s.range.end).min_by_key(|s| s.range.len()).map(|s| (s.open, s.close))
}

pub fn analyze(text: &str) -> Analysis {
    analyze_with(text, false)
}

/// `analyze`, with `header` reading lines of dashes at the very top as a
/// YAML header, as a markdown file has one; a message has none.
pub fn analyze_with(text: &str, header: bool) -> Analysis {
    analyze_among(text, header, None)
}

/// `analyze_with`, with the `[[wikilinks]]` that are links where the text is.
pub fn analyze_among(text: &str, header: bool, wiki: Option<&Wiki>) -> Analysis {
    let mut a = std::panic::catch_unwind(|| read(text, header)).unwrap_or_else(|_| Analysis { unread: true, ..plain(text) });
    if let Some(wiki) = wiki.filter(|_| text.contains("[[")) {
        wiki_links(text, &mut a, wiki);
    }
    if wiki.is_some_and(|w| w.all) && text.contains('^') {
        block_names(text, &mut a);
    }
    a
}

/// Which `[[names]]` are links.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wiki {
    /// All of them: the text is in a library of notes, and one that leads
    /// nowhere is a note still to be made. Else one that leads to a file.
    pub all: bool,
    /// Whether each name asked about leads to a file.
    pub found: std::collections::HashMap<String, bool>,
}

/// The address a wikilink's span has: what stands between the brackets less
/// the words shown for it, in brackets of its own so it is told from any
/// other (`wiki_of`), with a mark before one that leads nowhere.
fn wiki_address(target: &str, leads: bool) -> String {
    format!("[[{}{target}]]", if leads { "" } else { "?" })
}

/// What a wikilink's address names, its heading with it, and whether it leads
/// anywhere. None for any other address.
pub fn wiki_of(url: &str) -> Option<(&str, bool)> {
    let inside = url.strip_prefix("[[")?.strip_suffix("]]")?;
    Some(inside.strip_prefix('?').map_or((inside, true), |rest| (rest, false)))
}

/// A block's name at its end, `words ^name`, by which another note links to it:
/// a mark, hidden while the caret is elsewhere.
fn block_names(text: &str, a: &mut Analysis) {
    let mut more = Vec::new();
    for (line, info) in a.lines.iter().enumerate() {
        if !matches!(info.kind, LineKind::Text | LineKind::Heading(_)) {
            continue;
        }
        let start = a.line_starts[line];
        let words = &text[start..a.line_starts.get(line + 1).map_or(text.len(), |e| e - 1)];
        if let Some(name) = file_core::notes::block_id(words).filter(|n| n.start > 1) {
            let mark = start + words[..name.start - 1].trim_end().len()..start + name.end;
            more.push(Span { range: mark.clone(), kind: SpanKind::Quiet, open: mark.clone(), close: mark.end..mark.end });
        }
    }
    if !more.is_empty() {
        a.spans.extend(more);
        index_spans(a);
    }
}

/// The wikilinks of a text put among its spans, and the names it links to by
/// one (`Analysis::names`). Found line by line in what the parser left as
/// words: with an option of its own on, `[[1]](address)` was no longer the
/// link it is.
fn wiki_links(text: &str, a: &mut Analysis, wiki: &Wiki) {
    let mut more = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for line in 0..a.lines.len() {
        if matches!(a.lines[line].kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Html | LineKind::Source | LineKind::Blank) {
            continue;
        }
        let start = a.line_starts[line];
        let end = a.line_starts.get(line + 1).map_or(text.len(), |e| e - 1);
        let words = &text[start..end];
        let mut at = 0;
        while let Some(open) = words[at..].find("[[").map(|i| i + at) {
            // Of three brackets the last two open.
            let open = open + words[open + 2..].bytes().take_while(|b| *b == b'[').count();
            let Some(close) = words[open + 2..].find("]]").map(|i| i + open + 2) else { break };
            let inside = &words[open + 2..close];
            at = close + 2;
            if inside.trim().is_empty() || inside.contains(['[', ']']) || words[..open].ends_with('\\') {
                continue;
            }
            let frame = words[..open].ends_with('!');
            let range = start + open - usize::from(frame)..start + close + 2;
            // Code, a formula and an address of its own keep what is in them.
            let taken = a.line_spans[line].iter().map(|&ix| &a.spans[ix]).any(|s| matches!(s.kind, SpanKind::Code | SpanKind::Math | SpanKind::Link(_) | SpanKind::Image(_) | SpanKind::Footnote | SpanKind::Source) && s.range.start < range.end && range.start < s.range.end);
            if taken {
                continue;
            }
            let n = file_core::notes::named(inside);
            let known = if n.file.is_empty() { Some(true) } else { wiki.found.get(n.file).copied() };
            if !n.file.is_empty() && !names.iter().any(|m| m == n.file) {
                names.push(n.file.to_string());
            }
            if !wiki.all && known != Some(true) {
                continue;
            }
            let shown = match (inside.find('|'), n.words) {
                (Some(bar), Some(words)) if !words.is_empty() && !frame => bar + 1..inside.len(),
                (Some(bar), _) => 0..inside[..bar].trim_end_matches('\\').len(),
                _ => 0..inside.len(),
            };
            let from = start + open + 2;
            let target = inside.split('|').next().unwrap_or(inside).trim_end_matches('\\').trim();
            // A picture or a frame among words is a link to it by its name.
            let kind = SpanKind::Link(wiki_address(target, known != Some(false)));
            more.push(Span { open: range.start..from + shown.start, close: from + shown.end..range.end, kind, range });
        }
    }
    a.names = names;
    if !more.is_empty() {
        // A mark the parser found in a name is the name's.
        a.spans.retain(|s| !more.iter().any(|m| (m.open.start <= s.range.start && s.range.end <= m.open.end) || (m.close.start <= s.range.start && s.range.end <= m.close.end && !s.range.is_empty())));
        a.spans.extend(more);
        index_spans(a);
    }
}

/// Every line as words or as blank, with nothing else known of it.
pub fn plain(text: &str) -> Analysis {
    let line_starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let n = line_starts.len();
    let blank = |i: usize| {
        let end = line_starts.get(i + 1).map_or(text.len(), |e| e - 1);
        text.get(line_starts[i]..end).is_none_or(|l| l.trim().is_empty())
    };
    let lines = (0..n).map(|i| LineInfo { kind: if blank(i) { LineKind::Blank } else { LineKind::Text }, ..Default::default() }).collect();
    Analysis { lines, line_spans: vec![Vec::new(); n], line_starts, ..Default::default() }
}

/// How many columns an indent takes, a tab to the next stop of four.
/// A setext underline that is a list being started: one or two dashes
/// under a line are what typing "- " under it shows before the item's
/// words, and drawing the line above as a heading until then flashed it
/// large. Three or more are an underline meant as one.
fn starts_list(under: &str) -> bool {
    !under.is_empty() && under.len() < 3 && under.chars().all(|c| c == '-')
}

fn indent_columns(indent: &str) -> usize {
    indent.bytes().fold(0, |c, b| if b == b'\t' { (c / 4 + 1) * 4 } else { c + 1 })
}

/// Where a line's text begins past the first `depth` quotes it is in.
fn past_quotes(t: &str, depth: usize) -> usize {
    let bytes = t.as_bytes();
    let mut at = 0;
    for _ in 0..depth {
        let mark = at + bytes[at..].iter().take_while(|b| **b == b' ').count();
        if bytes.get(mark) != Some(&b'>') {
            break;
        }
        at = mark + 1 + usize::from(bytes.get(mark + 1) == Some(&b' '));
    }
    at
}

/// How many bytes of a line's indent stand before `column`: what a block
/// around the line takes off it.
fn indent_within(body: &str, column: usize) -> usize {
    let mut c = 0;
    body.bytes()
        .take_while(|&b| {
            let go = c < column && (b == b' ' || b == b'\t');
            c = if b == b'\t' { (c / 4 + 1) * 4 } else { c + 1 };
            go
        })
        .count()
}

/// The column a list item's words start at, from its first line, as
/// markdown counts it: past its marker and the spaces after it, or one
/// space past the marker when the line has no words or five spaces or
/// more follow it (the item then starts with indented code).
fn content_column(body: &str) -> Option<usize> {
    let item = list_line(body)?;
    let rest = &body[item.indent.len()..];
    let core = match item.kind {
        ListKind::Ordered(_) => rest.bytes().take_while(u8::is_ascii_digit).count() + 1,
        _ => 1,
    };
    let after = rest.get(core..)?;
    let spaces = after.len() - after.trim_start_matches(' ').len();
    let spaces = if after.trim().is_empty() || spaces > 4 { 1 } else { spaces };
    Some(indent_columns(&item.indent) + core + spaces)
}

/// A list's mark alone on its line with no space after it ("-", "*",
/// "1.") is not an item yet: it reads as the words typed, and the space
/// typed after it makes it one, so the bullet comes with the space. Read
/// as markdown reads it, a bare "-" is an empty item, and under a line of
/// words it makes those words a heading: the bullet, or the heading, came
/// at the dash, and the space after it changed nothing. The mark is masked
/// for the parser alone, at its own length, so every offset holds.
///
/// A number with words after it opens a list right under a paragraph
/// whatever number it is, as the person who wrote it means it to. Markdown
/// opens one there at 1 alone, so any other of up to three digits is
/// handed to the parser as a 1 of its own length (`012.` as `001.`); one
/// of more digits is a year at the start of a wrapped line. What an item
/// is numbered is read from the text.
fn mask_bare_marks(text: &str) -> std::borrow::Cow<'_, str> {
    let mut out: Option<String> = None;
    let mut start = 0;
    let mut under = false;
    for line in text.split('\n') {
        let at = quote_line(line).map_or(0, |(_, at)| at);
        let body = &line[at..];
        let mark = body.trim_start_matches([' ', '\t']);
        let lead = body.len() - mark.len();
        let number = mark.len() >= 2 && mark.len() <= 10 && mark.ends_with(['.', ')']) && mark[..mark.len() - 1].bytes().all(|b| b.is_ascii_digit());
        if lead < 4 && (matches!(mark, "-" | "*" | "+") || number) {
            let from = start + at + lead;
            out.get_or_insert_with(|| text.to_string()).replace_range(from..from + mark.len(), &"x".repeat(mark.len()));
        }
        let digits = mark.bytes().take_while(u8::is_ascii_digit).count();
        if under && (1..=3).contains(&digits) && mark[digits..].starts_with(['.', ')']) && mark[digits + 1..].starts_with(' ') {
            let from = start + at + lead;
            out.get_or_insert_with(|| text.to_string()).replace_range(from..from + digits, &format!("{:0>digits$}", 1));
        }
        under = !body.trim().is_empty();
        start += line.len() + 1;
    }
    out.map_or(std::borrow::Cow::Borrowed(text), std::borrow::Cow::Owned)
}

/// The lines that are a picture or a card alone, written as HTML, right over
/// other words. Markdown's rule runs a block that opens with a tag alone on its
/// line to the next blank line, so a heading under a picture was read as HTML,
/// and Export has it as a heading (`html::parts`). For the parser alone each is
/// a rule across the page, of its own length, which ends what is over it.
fn lone_tags<'a>(text: &'a str, masked: std::borrow::Cow<'a, str>, starts: &[usize]) -> (std::borrow::Cow<'a, str>, Vec<usize>) {
    use file_core::notes::{card_line, picture_line};
    if !text.contains("\n<") && !text.starts_with('<') {
        return (masked, Vec::new());
    }
    let mut lines = text.split('\n').enumerate().peekable();
    let mut alone = Vec::new();
    while let Some((n, line)) = lines.next() {
        if line.starts_with('<') && lines.peek().is_some_and(|(_, l)| !l.trim().is_empty()) && (picture_line(line).is_some() || card_line(line).is_some()) {
            alone.push((n, starts[n]..starts[n] + line.len()));
        }
    }
    if alone.is_empty() {
        return (masked, Vec::new());
    }
    let mut masked = masked.into_owned();
    for (_, r) in &alone {
        masked.replace_range(r.clone(), &format!("***{}", " ".repeat(r.len() - 3)));
    }
    (masked.into(), alone.into_iter().map(|(n, _)| n).collect())
}

/// Whether what the parser took for `$…$` at `r` is math as Pandoc reads
/// it, and so as Quarto renders it: no space just inside either dollar,
/// no digit right after the last, and no other dollar between the two.
/// "A$275K to A$395K" is two amounts; `$a + b$` is math.
fn is_math(text: &str, r: &Range<usize>) -> bool {
    let inner = &text[r.start + 1..r.end - 1];
    let dollar = inner.bytes().enumerate().any(|(i, b)| b == b'$' && (i == 0 || inner.as_bytes()[i - 1] != b'\\'));
    !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace) && !dollar && !text[r.end..].starts_with(|c: char| c.is_ascii_digit())
}

fn read(text: &str, header: bool) -> Analysis {
    let line_starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let n = line_starts.len();
    let line_text = |i: usize| -> &str {
        let start = line_starts[i];
        let end = line_starts.get(i + 1).map_or(text.len(), |e| e - 1);
        &text[start..end]
    };
    let mut lines: Vec<LineInfo> = (0..n).map(|i| LineInfo { kind: if line_text(i).trim().is_empty() { LineKind::Blank } else { LineKind::Text }, ..Default::default() }).collect();
    let mut a = Analysis { line_starts: line_starts.clone(), ..Default::default() };
    let line_of = |offset: usize| match line_starts.binary_search(&offset) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    // The line a block begins on. In an item the parser takes a tab that is
    // part the item's indent and part the block's for as many bytes as
    // columns, and the block then began on the line before.
    let first_line_of = |r: &Range<usize>| line_of(r.start + text.get(r.clone()).map_or(0, |t| t.len() - t.trim_start_matches([' ', '\t', '\n']).len()));
    // The last line a range touches: its end is past the range's last byte.
    let last_line_of = |r: &Range<usize>| if r.end > r.start { line_of(r.end - 1) } else { line_of(r.start) };

    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_MATH | Options::ENABLE_FOOTNOTES);
    if header {
        opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    }
    // The first dollar of each pair that is no math (`is_math`) is masked
    // for the parser alone, and what is left read again until every pair
    // is: the parser reads nothing between two dollars, so the words there
    // had lost their own marks, and the second dollar of a wrong pair may
    // begin a right one ("$5 and $x$"). The last reading is the one used,
    // so a text with no wrong pair in it is read once.
    let (mut masked, alone) = lone_tags(text, mask_bare_marks(text), &line_starts);
    let events = loop {
        let parser = Parser::new_ext(&masked, opts);
        a.defs = parser.reference_definitions().iter().map(|(_, d)| (line_of(d.span.start), text.get(d.span.clone()).unwrap_or("").trim_end().to_string())).collect();
        let events: Vec<(Event, Range<usize>)> = parser.into_offset_iter().collect();
        let wrong: Vec<usize> = events.iter().filter(|(e, r)| matches!(e, Event::InlineMath(_)) && !is_math(&masked, r)).map(|(_, r)| r.start).collect();
        // Lines of dashes are a header at the text's top alone. The parser takes
        // two of them for one anywhere, and all between them was no words.
        let rules: Vec<usize> = events.iter().filter(|(e, r)| matches!(e, Event::Start(Tag::MetadataBlock(_))) && r.start > 0).map(|(_, r)| r.start).collect();
        if wrong.is_empty() && rules.is_empty() {
            break events;
        }
        drop(events);
        let mut text = masked.into_owned();
        rules.iter().for_each(|&at| text.replace_range(at..at + 3, "___"));
        // Punctuation as the dollar is, and a mark of nothing.
        wrong.iter().for_each(|&at| text.replace_range(at..at + 1, "%"));
        masked = text.into();
    };

    // The lists open around the parser's place, as indices into `a.lists`.
    let mut lists: Vec<usize> = Vec::new();
    // A link or a picture open: its range, where its words have got to.
    struct OpenLink {
        range: Range<usize>,
        words_end: usize,
        kind: SpanKind,
        open_len: usize,
    }
    let mut links: Vec<OpenLink> = Vec::new();
    let mut breaks: Vec<usize> = Vec::new();
    let mut item_line: Option<usize> = None;
    // Tags among the words waiting for their closing one.
    let mut tags: Vec<(String, Style, Range<usize>)> = Vec::new();
    // The run of words the parser has handed over in pieces, outside any
    // link and any code, read for addresses written bare once it ends.
    let mut words: Option<Range<usize>> = None;

    for (ev, r) in events {
        let bare = matches!(ev, Event::Text(_))
            && links.is_empty()
            && !tags.iter().any(|(_, style, _)| matches!(style, Style::Link(_)))
            && !matches!(lines[line_of(r.start)].kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::Html | LineKind::Source | LineKind::FrontMatter | LineKind::FrontMatterEdge);
        match words.as_mut() {
            Some(run) if bare && run.end == r.start => run.end = r.end,
            _ => {
                if let Some(run) = words.take() {
                    a.spans.extend(bare_links(text, run));
                }
                words = bare.then(|| r.clone());
            }
        }
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                let line = first_line_of(&r);
                let t = line_text(line);
                let lead = t.len() - t.trim_start().len();
                let hashes = t[lead..].chars().take_while(|c| *c == '#').count();
                if hashes > 0 && hashes <= 6 && t[lead + hashes..].starts_with([' ', '\t']) || t[lead..].trim_end() == "#".repeat(hashes) {
                    let mut end = lead + hashes;
                    while t[end..].starts_with(' ') {
                        end += 1;
                    }
                    let mut marks = vec![lead..end];
                    // A closing run of `#`s, which markdown drops.
                    let trimmed = t.trim_end();
                    let tail = trimmed.len() - trimmed.trim_end_matches('#').len();
                    if tail > 0 && trimmed[..trimmed.len() - tail].ends_with(' ') && trimmed.len() - tail > end {
                        let from = trimmed[..trimmed.len() - tail].trim_end().len();
                        marks.push(from..t.len());
                    }
                    lines[line].kind = LineKind::Heading(level as u8);
                    lines[line].marks = marks;
                } else if !starts_list(line_text(last_line_of(&r)).trim()) {
                    lines[line].kind = LineKind::Heading(level as u8);
                    let under = last_line_of(&r);
                    if under > line && under < n {
                        lines[under].kind = LineKind::SetextUnderline;
                        lines[under].marks = vec![0..line_text(under).len()];
                    }
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                for line in first_line_of(&r)..=last_line_of(&r).min(n - 1) {
                    lines[line].quote_depth += 1;
                    lines[line].quote_in.push(lists.len());
                }
            }
            Event::Start(Tag::List(start)) => {
                lists.push(a.lists.len());
                a.lists.push(ListRange { ordered: start.is_some(), items: Vec::new() });
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                let line = first_line_of(&r);
                let depth = lists.len().saturating_sub(1);
                let t = line_text(line);
                let body_start = quote_line(t).map_or(0, |(_, at)| at);
                if let Some(item) = list_line(&t[body_start..]) {
                    let from = body_start + item.indent.len();
                    // An item's number is the one it is written with.
                    lines[line].list = Some(ListMark { marker: from..from + item.marker.len(), kind: item.kind, depth });
                    lines[line].task_done = matches!(item.kind, ListKind::Task(true));
                }
                // Under its first line, the indent up to the column the
                // item's words start at is the item's, not the line's.
                let column = content_column(&t[body_start..]);
                // The item's own line and the lines written in under it.
                // A line after it written at the margin (markdown's lazy
                // line, or a line left empty) stands at the margin as it
                // is written: drawn at the item's indent, the caret stood
                // there on a list just ended and the words typed came out
                // at the margin.
                // A quote in the item is indented to it as its words are, so
                // the indent is looked for past the quotes around the item
                // alone.
                let around = lines[line].quote_depth;
                for l in line..=last_line_of(&r).min(n - 1) {
                    let t = line_text(l);
                    let at = past_quotes(t, around);
                    let body = &t[at..];
                    if l == line || body.starts_with([' ', '\t']) {
                        lines[l].list_depth = lines[l].list_depth.max(depth + 1);
                    }
                    if let (true, Some(column)) = (l > line, column) {
                        lines[l].lead = at..at + indent_within(body, column);
                    }
                }
                if let Some(&ix) = lists.last() {
                    a.lists[ix].items.push(line);
                }
                item_line = Some(line);
            }
            Event::TaskListMarker(done) => {
                if let Some(line) = item_line {
                    if let Some(m) = lines[line].list.as_mut() {
                        m.kind = ListKind::Task(done);
                        let t = line_text(line);
                        let mut end = r.end - line_starts[line];
                        if t[end..].starts_with(' ') {
                            end += 1;
                        }
                        m.marker.end = end;
                        lines[line].task_done = done;
                    }
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let first = first_line_of(&r);
                let last = last_line_of(&r).min(n - 1);
                // Every line of the block stands where its first does, a
                // blank one inside it too.
                let depth = lines[first].list_depth;
                for l in first..=last {
                    lines[l].list_depth = depth;
                }
                if let CodeBlockKind::Fenced(_) = &kind {
                    // The fences' indent goes whole; the code's as far as
                    // the opening fence's reaches, as markdown takes it off.
                    let body = |l: usize| {
                        let t = line_text(l);
                        let at = quote_line(t).map_or(0, |(_, at)| at);
                        (at, &t[at..])
                    };
                    let blank_lead = |t: &str| t.len() - t.trim_start_matches([' ', '\t']).len();
                    let (_, fence) = body(first);
                    let column = indent_columns(&fence[..blank_lead(fence)]);
                    let closed = last > first && ["```", "~~~"].iter().any(|f| body(last).1.trim_start().starts_with(f));
                    for l in first..=last {
                        let (at, t) = body(l);
                        let fence_line = l == first || (closed && l == last);
                        let k = if fence_line { blank_lead(t) } else { indent_within(t, column) };
                        // An item's own indent is taken off whatever the
                        // fence's is (a fence on the item's first line).
                        let item = lines[l].lead.len();
                        lines[l].lead = at..at + k.max(item);
                    }
                }
                match kind {
                    CodeBlockKind::Fenced(lang) => {
                        let fence_of = |t: &str| t.trim_start().starts_with("```") || t.trim_start().starts_with("~~~");
                        let closed = last > first && fence_of(line_text(last));
                        lines[first].kind = LineKind::FenceOpen(lang.trim().to_string());
                        let body_end = if closed { last } else { last + 1 };
                        for l in first + 1..body_end.min(n) {
                            lines[l].kind = LineKind::Code;
                        }
                        if closed {
                            lines[last].kind = LineKind::FenceClose;
                        }
                        let markup = super::dialect::Dialect::of_raw(&lang);
                        if markup.is_some() {
                            for l in first + 1..body_end.min(n) {
                                lines[l].kind = LineKind::Text;
                            }
                        }
                        a.code_blocks.push(CodeBlock { first, last, lang: lang.trim().to_string(), closed, markup });
                    }
                    CodeBlockKind::Indented => {
                        for l in first..=last {
                            lines[l].kind = LineKind::Code;
                        }
                    }
                }
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                let first = first_line_of(&r);
                let last = last_line_of(&r).min(n - 1);
                for l in first..=last {
                    lines[l].kind = if l == first || l == last { LineKind::FrontMatterEdge } else { LineKind::FrontMatter };
                }
            }
            Event::Start(Tag::HtmlBlock) => {
                let (first, last) = (first_line_of(&r), last_line_of(&r).min(n - 1));
                for l in first..=last {
                    if lines[l].kind == LineKind::Text {
                        lines[l].kind = LineKind::Html;
                    }
                }
                a.html_blocks.push(HtmlBlock { first, last });
            }
            Event::Rule => {
                let line = line_of(r.start);
                if alone.binary_search(&line).is_ok() {
                    lines[line].kind = LineKind::Html;
                    a.html_blocks.push(HtmlBlock { first: line, last: line });
                    continue;
                }
                lines[first_line_of(&r)].kind = LineKind::Rule;
            }
            Event::Start(Tag::Table(aligns)) => {
                let first = first_line_of(&r);
                let mut last = last_line_of(&r).min(n - 1);
                // The parser's range may end at the row's newline; a row
                // is a line that starts with a bar.
                while last + 1 < n && line_text(last + 1).trim_start().starts_with('|') {
                    last += 1;
                }
                while last > first && line_text(last).trim().is_empty() {
                    last -= 1;
                }
                let ix = a.tables.len();
                let mut rows = Vec::new();
                let mut spots = Vec::new();
                for l in first..=last {
                    if l != first + 1 {
                        let t = line_text(l);
                        let from = super::tables::body_start(t);
                        rows.push(cells(&t[from..]));
                        let mut row = cell_ranges(t, from);
                        row.truncate(aligns.len().max(1));
                        spots.push(row);
                    }
                    lines[l].kind = if l == first { LineKind::TableFirst(ix) } else { LineKind::TableRow(ix) };
                }
                let others: Vec<&str> = (first..=last).filter(|l| *l != first + 1).map(line_text).collect();
                let shares = (first < last).then(|| super::tables::widths_of(line_text(first + 1), &others)).flatten();
                let aligns = aligns
                    .iter()
                    .map(|al| match al {
                        pulldown_cmark::Alignment::Left => Align::Left,
                        pulldown_cmark::Alignment::Center => Align::Center,
                        pulldown_cmark::Alignment::Right => Align::Right,
                        pulldown_cmark::Alignment::None => Align::None,
                    })
                    .collect();
                a.tables.push(Table { first, last, aligns, rows, cells: spots, shares });
            }
            Event::Start(Tag::Emphasis) => a.spans.push(Span { range: r.clone(), kind: SpanKind::Em, open: r.start..r.start + 1, close: r.end - 1..r.end }),
            Event::Start(Tag::Strong) => a.spans.push(Span { range: r.clone(), kind: SpanKind::Strong, open: r.start..r.start + 2, close: r.end - 2..r.end }),
            Event::Start(Tag::Strikethrough) => {
                let m = if text[r.start..].starts_with("~~") { 2 } else { 1 };
                a.spans.push(Span { range: r.clone(), kind: SpanKind::Strike, open: r.start..r.start + m, close: r.end - m..r.end });
            }
            Event::Code(_) => {
                let m = text[r.start..].chars().take_while(|c| *c == '`').count();
                a.spans.push(Span { range: r.clone(), kind: SpanKind::Code, open: r.start..r.start + m, close: r.end - m..r.end });
            }
            Event::InlineMath(_) => a.spans.push(Span { range: r.clone(), kind: SpanKind::Math, open: r.start..r.start + 1, close: r.end - 1..r.end }),
            Event::DisplayMath(_) => {
                let m = 2.min(r.len() / 2);
                a.spans.push(Span { range: r.clone(), kind: SpanKind::Math, open: r.start..r.start + m, close: r.end - m..r.end });
            }
            Event::FootnoteReference(_) => a.spans.push(Span { range: r.clone(), kind: SpanKind::Footnote, open: r.start + 1..r.start + 2, close: r.end..r.end }),
            // Its note begins with the same mark.
            Event::Start(Tag::FootnoteDefinition(label)) => {
                a.defs.push((line_of(r.start), format!("[^{label}]: x")));
                if let Some(end) = text[r.clone()].find("]:").map(|i| r.start + i + 1) {
                    a.spans.push(Span { range: r.start..end, kind: SpanKind::Footnote, open: r.start + 1..r.start + 2, close: end..end });
                }
            }
            Event::InlineHtml(tag) => match html::read_tag(&tag) {
                // A comment, and a tag that is no style of ours, are
                // words of the message: a prompt's `<task>` is not put
                // out of sight.
                html::Tag::Comment => {}
                html::Tag::Break => a.spans.push(Span { range: r.clone(), kind: SpanKind::Break, open: r.clone(), close: r.end..r.end }),
                html::Tag::Image { src, alt } => {
                    let words = if alt.is_empty() { r.end..r.end } else { r.start + alt.start..r.start + alt.end };
                    a.spans.push(Span { range: r.clone(), kind: SpanKind::Image(src), open: r.start..words.start, close: words.end..r.end });
                }
                html::Tag::Open { name, style } => tags.push((name, style, r.clone())),
                html::Tag::Close { name } => match tags.iter().rposition(|(n, _, _)| *n == name) {
                    Some(at) => {
                        tags.truncate(at + 1);
                        if let Some((_, style, open)) = tags.pop().filter(|(_, style, _)| !matches!(style, Style::Plain)) {
                            a.spans.push(Span { range: open.start..r.end, kind: span_of(style), open, close: r.clone() });
                        }
                    }
                    None => {}
                },
                html::Tag::Not => {}
            },
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell | TagEnd::Item) => {
                tags.clear();
                if let Some(l) = links.last_mut() {
                    l.words_end = l.words_end.max(r.end.min(l.range.end));
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                links.push(OpenLink { range: r.clone(), words_end: r.start + 1, kind: SpanKind::Link(dest_url.to_string()), open_len: 1 });
            }
            // `![words](src)` opens with two marks.
            Event::Start(Tag::Image { dest_url, .. }) => {
                links.push(OpenLink { range: r.clone(), words_end: r.start + 2, kind: SpanKind::Image(dest_url.to_string()), open_len: 2 });
            }
            Event::End(TagEnd::Link) | Event::End(TagEnd::Image) => {
                if let Some(l) = links.pop() {
                    let words_end = l.words_end.max(l.range.start + l.open_len).min(l.range.end);
                    let open = l.range.start..l.range.start + l.open_len;
                    let words_end = words_end.max(open.end);
                    a.spans.push(Span { range: l.range.clone(), kind: l.kind, open, close: words_end..l.range.end });
                }
            }
            Event::Text(_) => {
                if let Some(l) = links.last_mut() {
                    l.words_end = r.end;
                }
                // A backslash before a mark is hidden as the mark is.
                let slashes = text[..r.start].bytes().rev().take_while(|b| *b == b'\\').count();
                if slashes % 2 == 1 && text[r.start..].starts_with(|c: char| c.is_ascii_punctuation()) && lines[line_of(r.start)].kind != LineKind::Code {
                    let at = r.start - 1;
                    a.spans.push(Span { range: at..r.start, kind: SpanKind::Quiet, open: at..r.start, close: r.start..r.start });
                }
                // `==words==`, which the parser does not know.
                for h in highlights(&text[r.clone()]) {
                    let (from, to) = (r.start + h.start, r.start + h.end);
                    a.spans.push(Span { range: from..to, kind: SpanKind::Highlight, open: from..from + 2, close: to - 2..to });
                }
            }
            Event::Start(_) | Event::End(_) | Event::Html(_) | Event::SoftBreak | Event::HardBreak => {
                if let (Some(l), Event::End(_)) = (links.last_mut(), &ev) {
                    l.words_end = l.words_end.max(r.end.min(l.range.end));
                }
                if let Some(l) = links.last_mut() {
                    if matches!(ev, Event::SoftBreak | Event::HardBreak) {
                        l.words_end = r.end;
                    }
                }
                if matches!(ev, Event::HardBreak) && text[r.start..].starts_with('\\') {
                    breaks.push(r.start);
                }
            }
        }
    }
    if let Some(run) = words.take() {
        a.spans.extend(bare_links(text, run));
    }
    // `16*0.9 … 15*0.9` is two products, not words in italics.
    a.spans.retain(|s| !times_signs(text, s));
    // A raw block of Typst or LaTeX, read as its markup.
    for b in a.code_blocks.iter().filter(|b| b.markup.is_some()) {
        let body_last = if b.closed { b.last } else { b.last + 1 }.min(n);
        if b.first + 1 >= body_last {
            continue;
        }
        let from = line_starts[b.first + 1];
        let to = line_starts.get(body_last).map_or(text.len(), |e| e - 1).max(from);
        let (read, spans) = super::dialect::read(&text[from..to], b.markup.unwrap_or(super::dialect::Dialect::Typst));
        for (k, info) in read.into_iter().enumerate() {
            if let Some(line) = lines.get_mut(b.first + 1 + k).filter(|_| b.first + 1 + k < body_last) {
                *line = LineInfo { quote_depth: line.quote_depth, quote_in: std::mem::take(&mut line.quote_in), ..info };
            }
        }
        a.spans.extend(spans.into_iter().map(|s| Span { range: s.range.start + from..s.range.end + from, open: s.open.start + from..s.open.end + from, close: s.close.start + from..s.close.end + from, kind: s.kind }));
    }

    // A quote's marks on each of its lines, by the depth the parser gave it.
    for (i, info) in lines.iter_mut().enumerate() {
        if info.quote_depth > 0 {
            let t = line_text(i);
            let mut at = 0;
            let mut seen = 0;
            let bytes = t.as_bytes();
            while seen < info.quote_depth && at < bytes.len() {
                let mark_start = at;
                while at < bytes.len() && bytes[at] == b' ' {
                    at += 1;
                }
                if at < bytes.len() && bytes[at] == b'>' {
                    at += 1;
                    if at < bytes.len() && bytes[at] == b' ' {
                        at += 1;
                    }
                    info.marks.push(mark_start..at);
                    seen += 1;
                } else {
                    break;
                }
            }
        }
    }

    // The backslash that breaks a line at its end is a mark, after those the
    // line opens with.
    for at in breaks {
        let line = line_of(at);
        let col = at - line_starts[line];
        lines[line].marks.push(col..col + 1);
    }

    // A GitHub alert: a quote whose first line is `[!NOTE]` or one of
    // its kin. Its bar and its title are in the kind's color, the title's
    // brackets hidden as a span's marks are.
    for i in 0..n {
        if lines[i].quote_depth == 0 || (i > 0 && lines[i - 1].quote_depth > 0) {
            continue;
        }
        let t = line_text(i);
        let at = quote_line(t).map_or(0, |(_, at)| at);
        let lead = t[at..].len() - t[at..].trim_start().len();
        let body = t[at..].trim();
        let Some(color) = alert_color(body) else { continue };
        let from = line_starts[i] + at + lead;
        let to = from + body.len();
        // With a title of its own the mark goes whole and the title is read;
        // else the kind's name is the title.
        let (open, close) = match alert_title(body) {
            "" => (from..from + 2, from + body.find(']').unwrap_or(body.len() - 1)..to),
            title => (from..to - title.len(), to..to),
        };
        for kind in [SpanKind::Strong, SpanKind::Color(Some(color), None)] {
            a.spans.push(Span { range: from..to, kind, open: open.clone(), close: close.clone() });
        }
        for line in lines[i..].iter_mut().take_while(|l| l.quote_depth > 0) {
            line.alert = Some(color);
        }
    }

    // A mark and its space with nothing after it, under a line of words,
    // is an item too: markdown lets an empty item go on the paragraph
    // over it, so the bullet came only with the first word typed after
    // it, and the space that is to make it one changed nothing.
    for l in 1..n {
        if lines[l].kind != LineKind::Text || lines[l].list.is_some() || lines[l - 1].kind != LineKind::Text {
            continue;
        }
        let t = line_text(l);
        let at = quote_line(t).map_or(0, |(_, at)| at);
        let Some(item) = list_line(&t[at..]).filter(|i| i.body.trim().is_empty() && i.marker.ends_with(' ')) else { continue };
        let from = at + item.indent.len();
        let depth = (indent_columns(&item.indent) / 2).min(lines[l - 1].list_depth);
        lines[l].list = Some(ListMark { marker: from..from + item.marker.len(), kind: item.kind, depth });
        lines[l].list_depth = lines[l].list_depth.max(depth + 1);
    }

    a.defs.sort();
    a.apart = a.defs.iter().any(|(_, text)| text.contains('\n'));
    a.lines = lines;
    index_spans(&mut a);
    a
}

/// The color of a GitHub alert by the first line of its quote, as GitHub
/// gives each kind. A title of its own may follow the mark, as Obsidian
/// writes one, and the sign of a fold before it.
pub fn alert_color(first: &str) -> Option<Rgb> {
    let (kind, after) = first.strip_prefix("[!")?.split_once(']')?;
    if !after.trim_start_matches(['-', '+']).is_empty() && !after.trim_start_matches(['-', '+']).starts_with(' ') {
        return None;
    }
    Some(match kind.to_ascii_uppercase().as_str() {
        "NOTE" => Rgb(0x2f, 0x7f, 0xe0),
        "TIP" => Rgb(0x2d, 0xa4, 0x4e),
        "IMPORTANT" => Rgb(0x89, 0x57, 0xe5),
        "WARNING" => Rgb(0xbf, 0x87, 0x00),
        "CAUTION" => Rgb(0xe5, 0x53, 0x4b),
        _ => return None,
    })
}

/// The title an alert's first line gives after its mark, none where empty.
pub fn alert_title(first: &str) -> &str {
    first.split_once(']').map_or("", |(_, after)| after.trim_start_matches(['-', '+']).trim())
}

/// Whether words are a GitHub alert's mark.
pub fn is_alert(first: &str) -> bool {
    alert_color(first).is_some()
}

/// The spans put in order, the outer before the inner, and each line's
/// list of those that touch it.
pub fn index_spans(a: &mut Analysis) {
    let n = a.line_starts.len();
    let line_starts = &a.line_starts;
    let line_of = |offset: usize| match line_starts.binary_search(&offset) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    let last_line_of = |r: &Range<usize>| if r.end > r.start { line_of(r.end - 1) } else { line_of(r.start) };
    a.spans.sort_by(|x, y| x.range.start.cmp(&y.range.start).then(y.range.end.cmp(&x.range.end)));
    a.line_spans = vec![Vec::new(); n];
    for (ix, s) in a.spans.iter().enumerate() {
        let first = line_of(s.range.start);
        let last = last_line_of(&s.range).min(n - 1);
        for l in first..=last {
            a.line_spans[l].push(ix);
        }
    }
}

/// Whether an emphasis is made of `*`s that stand between two digits, at
/// its opening or its closing: `16*0.9` is a product, so its stars stay
/// as they are written. Markdown reads them as marks, since a `*` may
/// open emphasis inside a word; a letter on both sides still may, as
/// Chinese words around bold ones have no spaces between them.
fn times_signs(text: &str, s: &Span) -> bool {
    let digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
    matches!(s.kind, SpanKind::Em | SpanKind::Strong)
        && [&s.open, &s.close].into_iter().any(|m| {
            !m.is_empty() && text.as_bytes().get(m.clone()).is_some_and(|b| b.iter().all(|c| *c == b'*')) && digit(m.start.checked_sub(1).and_then(|i| text.as_bytes().get(i))) && digit(text.as_bytes().get(m.end))
        })
}

/// The addresses written bare in a run of words, as GitHub reads them
/// (`https://…`, `http://…`, `www.…`): each a link with no marks, which
/// pulldown-cmark does not find. One starts a word or follows `*`, `_`,
/// `~` or `(`, and runs to a space or a `<`; the punctuation that ends a
/// sentence is not part of it, nor a `)` it does not open.
fn bare_links(text: &str, run: Range<usize>) -> Vec<Span> {
    let s = &text[run.clone()];
    let mut out = Vec::new();
    // Most runs have none, and are told by two marks no word has.
    if !["ww.", "WW.", "://"].iter().any(|m| s.contains(m)) {
        return out;
    }
    let mut at = 0;
    // Letter by letter only where one could begin: this reads every run of
    // a file at every key.
    while let Some(next) = s.as_bytes()[at..].iter().position(|b| matches!(b, b'h' | b'H' | b'w' | b'W')) {
        at += next;
        let rest = &s[at..];
        let lead = s[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '('));
        let scheme = ["https://", "http://", "www."].into_iter().find(|p| rest.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)));
        let Some(scheme) = scheme.filter(|_| lead) else {
            at += 1;
            continue;
        };
        let mut end = rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
        loop {
            let url = &rest[..end];
            let Some(last) = url.chars().next_back() else { break };
            let unopened = last == ')' && url.matches(')').count() > url.matches('(').count();
            if matches!(last, '?' | '!' | '.' | ',' | ':' | ';' | '*' | '_' | '~' | '\'' | '"') || unopened {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        let url = &rest[..end];
        // Something past the scheme, and a domain with a dot after `www.`.
        if url.len() > scheme.len() && (scheme != "www." || url[scheme.len()..].contains('.')) {
            let from = run.start + at;
            let to = from + end;
            let dest = if scheme == "www." { format!("http://{url}") } else { url.to_string() };
            out.push(Span { range: from..to, kind: SpanKind::Link(dest), open: from..from, close: to..to });
            at += end;
        } else {
            at += scheme.len();
        }
    }
    out
}

/// Where `==words==` stands in a run of text: each from its opening pair
/// to its closing one. A pair with a space inside it against either mark
/// is not one.
fn highlights(s: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = s[from..].find("==").map(|i| i + from) {
        let after = open + 2;
        let Some(close) = s[after..].find("==").map(|i| i + after) else { break };
        if close > after && !s[after..close].starts_with(' ') && !s[after..close].ends_with(' ') {
            out.push(open..close + 2);
        }
        from = close + 2;
    }
    out
}

/// What a tag does to its words, as a span of the kind the text's own
/// marks make, so a tag and its markdown read alike.
fn span_of(style: Style) -> SpanKind {
    match style {
        Style::Strong => SpanKind::Strong,
        Style::Em => SpanKind::Em,
        Style::Underline => SpanKind::Underline,
        Style::Strike => SpanKind::Strike,
        Style::Mark => SpanKind::Highlight,
        Style::Code => SpanKind::Code,
        Style::Sub => SpanKind::Sub,
        Style::Sup => SpanKind::Sup,
        Style::Small => SpanKind::Small,
        Style::Link(url) => SpanKind::Link(url),
        Style::Color { ink, wash } => SpanKind::Color(ink, wash),
        Style::Plain => SpanKind::Quiet,
    }
}

/// A run of a text's prose, for a check: where it starts in the text,
/// its words with everything that is not prose blanked, byte for byte,
/// and whether it is a paragraph, which has sentences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prose {
    pub start: usize,
    pub text: String,
    pub sentences: bool,
}

/// What of a text is prose: the whole text with what is not blanked,
/// byte for byte, and its runs, one to a block, so a check reads a list's
/// items or a table's cells apart and a change costs only its own block.
pub fn prose(text: &str, a: &Analysis) -> (String, Vec<Prose>) {
    let mut mask = text.as_bytes().to_vec();
    let blank = |mask: &mut Vec<u8>, r: Range<usize>| {
        for b in mask.iter_mut().take(r.end.min(text.len())).skip(r.start.min(text.len())) {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let line_range = |i: usize| a.line_starts[i]..a.line_starts.get(i + 1).map_or(text.len(), |e| e - 1);
    for s in &a.spans {
        match &s.kind {
            SpanKind::Code | SpanKind::Math | SpanKind::Footnote | SpanKind::Image(_) | SpanKind::Quiet | SpanKind::Break | SpanKind::Source => blank(&mut mask, s.range.clone()),
            _ => {
                blank(&mut mask, s.open.clone());
                blank(&mut mask, s.close.clone());
            }
        }
    }
    for (i, info) in a.lines.iter().enumerate() {
        let from = a.line_starts[i];
        for m in &info.marks {
            blank(&mut mask, from + m.start..from + m.end);
        }
        if let Some(m) = &info.list {
            blank(&mut mask, from..from + m.marker.end);
        }
        if matches!(info.kind, LineKind::Code | LineKind::FenceOpen(_) | LineKind::FenceClose | LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Html | LineKind::Source | LineKind::Rule | LineKind::SetextUnderline) {
            blank(&mut mask, line_range(i));
        }
    }
    for t in &a.tables {
        for l in t.first..=t.last {
            let range = line_range(l);
            let keep: Vec<Range<usize>> = t.row_of(l).and_then(|r| t.cells.get(r)).cloned().unwrap_or_default();
            let mut at = range.start;
            for c in &keep {
                blank(&mut mask, at..range.start + c.start);
                at = range.start + c.end;
            }
            blank(&mut mask, at..range.end);
        }
    }
    for b in &a.html_blocks {
        blank(&mut mask, a.line_starts[b.first]..line_range(b.last).end);
    }
    let whole = String::from_utf8(mask).unwrap_or_else(|_| " ".repeat(text.len()));
    let mut runs = Vec::new();
    let mut push = |range: Range<usize>, sentences: bool| {
        if let Some(words) = whole.get(range.clone()) {
            if !words.trim().is_empty() {
                runs.push(Prose { start: range.start, text: words.to_string(), sentences });
            }
        }
    };
    let n = a.lines.len();
    let mut i = 0;
    while i < n {
        let info = &a.lines[i];
        match info.kind {
            LineKind::Heading(_) => push(line_range(i), false),
            LineKind::TableFirst(t) => {
                let table = &a.tables[t];
                for (r, cells) in table.cells.iter().enumerate() {
                    let from = a.line_starts[table.line_of(r)];
                    for c in cells {
                        push(from + c.start..from + c.end, false);
                    }
                }
                i = table.last;
            }
            LineKind::Text => {
                let sentences = info.list.is_none();
                let start = i;
                while i + 1 < n && a.lines[i + 1].kind == LineKind::Text && a.lines[i + 1].list.is_none() && a.lines[i + 1].quote_depth == info.quote_depth {
                    i += 1;
                }
                push(a.line_starts[start]..line_range(i).end, sentences);
            }
            _ => {}
        }
        i += 1;
    }
    (whole, runs)
}

/// Where each cell of a row stands in its line, the words between the
/// bars, from `from`, where the row begins. A cell of no words is an
/// empty range past the first space after its bar.
pub fn cell_ranges(line: &str, from: usize) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let end = line.trim_end().len();
    let mut at = from;
    if bytes.get(at) == Some(&b'|') {
        at += 1;
    }
    let mut out = Vec::new();
    let mut cell = at;
    let mut i = at;
    let mut push = |a: usize, b: usize| {
        let part = &line[a..b];
        let trimmed = part.trim();
        out.push(if trimmed.is_empty() {
            let spot = (a + 1).min(b);
            spot..spot
        } else {
            let lead = part.len() - part.trim_start().len();
            a + lead..a + lead + trimmed.len()
        });
    };
    while i < end {
        match bytes[i] {
            b'\\' => i += 2,
            b'|' => {
                push(cell, i);
                cell = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    if cell < end {
        push(cell, end);
    }
    out
}

/// A table row's cells, as written between its bars, trimmed. A bar
/// escaped with a backslash is part of its cell.
pub fn cells(row: &str) -> Vec<String> {
    let t = row.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let mut out = Vec::new();
    let mut cell = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cell.push('|');
            chars.next();
        } else if c == '|' {
            out.push(cell.trim().to_string());
            cell.clear();
        } else {
            cell.push(c);
        }
    }
    out.push(cell.trim().to_string());
    out
}

/// A line shown with some of its bytes hidden: the words that show, and
/// for each shown piece where it came from, so a place in the words maps
/// back to the text and the other way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// (start in `text`, start in the source, length in the source,
    /// length in `text`), in order. The two lengths differ only for a
    /// character drawn as another (`Shown::with`).
    pub pieces: Vec<(usize, usize, usize, usize)>,
}

impl Shown {
    /// `source` with `hidden` taken out. The ranges are in the line's bytes,
    /// in any order, and may overlap.
    pub fn new(source: &str, hidden: &[Range<usize>]) -> Shown {
        Self::with(source, hidden, &[])
    }

    /// As `new`, with some bytes drawn as other words: `²` for the `2` in
    /// `<sup>2</sup>`. `swaps` are in order and hold no hidden byte.
    pub fn with(source: &str, hidden: &[Range<usize>], swaps: &[(Range<usize>, String)]) -> Shown {
        let mut hidden: Vec<Range<usize>> = hidden.iter().filter(|r| r.end > r.start).cloned().collect();
        hidden.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for r in hidden {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        let mut shown = Shown::default();
        let mut at = 0;
        for r in merged.iter().chain(std::iter::once(&(source.len()..source.len()))) {
            let start = r.start.min(source.len());
            let mut from = at;
            for (swap, with) in swaps {
                if swap.start < from || swap.end > start {
                    continue;
                }
                if swap.start > from {
                    shown.push_same(source, from, swap.start);
                }
                shown.pieces.push((shown.text.len(), swap.start, swap.len(), with.len()));
                shown.text.push_str(with);
                from = swap.end;
            }
            if start > from {
                shown.push_same(source, from, start);
            }
            at = at.max(r.end.min(source.len()));
        }
        shown
    }

    fn push_same(&mut self, source: &str, from: usize, to: usize) {
        self.pieces.push((self.text.len(), from, to - from, to - from));
        self.text.push_str(&source[from..to]);
    }

    /// Where a byte of the source stands in the words; a hidden byte
    /// stands where its hidden run begins.
    pub fn to_shown(&self, source_col: usize) -> usize {
        for &(d, s, len, out) in &self.pieces {
            if source_col < s {
                return d;
            }
            if source_col <= s + len {
                return if len == out { d + (source_col - s) } else if source_col == s { d } else { d + out };
            }
        }
        self.text.len()
    }

    /// The byte of the source a place in the words stands for. At the
    /// seam between two pieces it is the earlier piece's end, before the
    /// hidden bytes: a caret put at a span's left edge stands before the
    /// whole span, and the editor snaps one at the right edge past it.
    pub fn to_source(&self, shown_col: usize, source_len: usize) -> usize {
        for &(d, s, len, out) in &self.pieces {
            if shown_col <= d + out {
                return if len == out { s + shown_col.saturating_sub(d) } else if shown_col <= d { s } else { s + len };
            }
        }
        source_len
    }

    /// Whether a byte of the source is among the hidden.
    pub fn is_hidden(&self, source_col: usize) -> bool {
        !self.pieces.iter().any(|&(_, s, len, _)| source_col >= s && source_col < s + len)
    }
}

/// The part of a line from `from` to `to` with the hidden ranges taken
/// out. The ranges may overlap and come in any order, and may reach past
/// either end.
pub fn visible_part(text: &str, from: usize, to: usize, hidden: &[Range<usize>]) -> String {
    let mut ranges: Vec<&Range<usize>> = hidden.iter().collect();
    ranges.sort_by_key(|r| r.start);
    let mut out = String::new();
    let mut at = from;
    for r in ranges {
        if r.start >= to {
            break;
        }
        if r.start > at {
            out.push_str(&text[at..r.start]);
        }
        at = at.max(r.end);
    }
    if at < to {
        out.push_str(&text[at..to]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_in_html_ends_its_block() {
        let kinds = |t: &str| analyze(t).lines.into_iter().map(|l| l.kind).collect::<Vec<_>>();
        assert_eq!(kinds("Words\n<img src=\"a.png\">\n## Head\n- [ ] a"), [LineKind::Text, LineKind::Html, LineKind::Heading(2), LineKind::Text]);
        assert_eq!(kinds("<p align=\"center\"><a href=\"a.pdf\" data-card=\"small\">A</a></p>\n**b**"), [LineKind::Html, LineKind::Text]);
        // In a block of its own kind it is that block's, and any other tag runs on.
        assert_eq!(kinds("<div>\n<img src=\"a.png\">\n</div>"), [LineKind::Html, LineKind::Html, LineKind::Html]);
        assert_eq!(kinds("```\n<img src=\"a.png\">\nb\n```")[1], LineKind::Code);
        assert_eq!(kinds("<div>\n# a")[1], LineKind::Html);
    }

    #[test]
    fn a_mark_is_an_item_once_its_space_is_typed() {
        // The dash alone is the words typed: no bullet, and the line over
        // it no heading.
        for text in ["-", "*", "1.", "> -"] {
            assert!(analyze(text).lines[0].list.is_none(), "{text:?}");
        }
        let a = analyze("A\n-");
        assert_eq!((&a.lines[0].kind, &a.lines[1].kind), (&LineKind::Text, &LineKind::Text));
        // The space makes it an item, under words too.
        assert_eq!(analyze("- ").lines[0].list.as_ref().map(|m| m.kind), Some(ListKind::Bullet));
        assert_eq!(analyze("A\n- ").lines[1].list.as_ref().map(|m| m.kind), Some(ListKind::Bullet));
        assert_eq!(analyze("1. ").lines[0].list.as_ref().map(|m| m.kind), Some(ListKind::Ordered(1)));
        assert!(analyze("- a").lines[0].list.is_some());
        // A rule and a heading's underline of more than one are kept.
        assert_eq!(analyze("---").lines[0].kind, LineKind::Rule);
    }

    #[test]
    fn a_fenced_block_in_an_item_loses_the_items_indent_and_the_fences() {
        // At four spaces after a blank line, and at three right under the
        // item's words: both blocks are the items', every line at their
        // depth, and what is taken off is the item's column (3) and then
        // as much as the fence stands in past it.
        let text = "1. **Clean**: delete it:\n\n    ```bash\n    rm -rf a b\n      kept\n\n    ```\n\n\n2. **Install**: run:\n   ```r\n   devtools::install(force = TRUE)\n   ```\n";
        let a = analyze(text);
        let leads: Vec<Range<usize>> = a.lines.iter().map(|l| l.lead.clone()).collect();
        assert_eq!(a.lines[2].kind, LineKind::FenceOpen("bash".into()));
        assert_eq!(leads[2..7], [0..4, 0..4, 0..4, 0..0, 0..4]);
        assert_eq!(a.lines[10].kind, LineKind::FenceOpen("r".into()));
        assert_eq!(leads[10..13], [0..3, 0..3, 0..3]);
        // The blank line inside the block stands with the block.
        assert!(a.lines[2..7].iter().chain(&a.lines[10..13]).all(|l| l.list_depth == 1));
        assert_eq!(a.code_blocks.len(), 2);
        // An item's first line keeps its own indent: the marker hides it.
        assert_eq!(a.lines[0].lead, 0..0);
    }

    #[test]
    fn a_backslash_at_a_lines_end_is_a_mark() {
        let a = analyze("one\\\ntwo\n\n> three\\\n> four\n\nC:\\");
        assert_eq!((&a.lines[0].marks[..], &a.lines[1].marks[..]), (&[3..4][..], &[][..]));
        assert_eq!(a.lines[3].marks, vec![0..2, 7..8]);
        assert!(a.lines[6].marks.is_empty(), "with no line after it, it is a letter");
    }

    #[test]
    fn a_github_alert_is_its_kinds_color_and_a_plain_quote_is_not() {
        let text = "> [!WARNING]\n> Mind the step.\n\n> [!nope]\n> A quote.\n";
        let a = analyze(text);
        let amber = Some(Rgb(0xbf, 0x87, 0x00));
        assert_eq!((a.lines[0].alert, a.lines[1].alert), (amber, amber));
        assert_eq!((a.lines[3].alert, a.lines[4].alert), (None, None));
        let title = a.spans.iter().find(|s| s.kind == SpanKind::Color(amber, None)).expect("the title is colored");
        assert_eq!((&text[title.inner()], &text[title.open.clone()], &text[title.close.clone()]), ("WARNING", "[!", "]"));
        // One with a title of its own reads as the title.
        for (text, open) in [("> [!note] Mind the step\n> Words.\n", "[!note] "), ("> [!note]- Mind the step\n> Words.\n", "[!note]- ")] {
            let a = analyze(text);
            assert_eq!(a.lines[1].alert, alert_color("[!NOTE]"));
            let title = a.spans.iter().find(|s| matches!(s.kind, SpanKind::Color(Some(_), None))).expect("the title is colored");
            assert_eq!((&text[title.inner()], &text[title.open.clone()]), ("Mind the step", open));
        }
        assert_eq!(alert_color("[!note](a.md)"), None, "a link is a link");
    }

    #[test]
    fn an_items_indent_is_its_words_column() {
        // A continuation line: the item's three, and no more.
        let a = analyze("1. one\n\n     two\n- a\n  b\n\n10.  c\n     d\n");
        assert_eq!(a.lines[2].lead, 0..3);
        assert_eq!(a.lines[4].lead, 0..2);
        // Two spaces after the marker: the words start one further in.
        assert_eq!(a.lines[7].lead, 0..5);
        // A fence at the margin keeps its code as written; one in by two
        // spaces takes up to two off each line.
        let a = analyze("  ```\n    x\n y\n  ```\n");
        assert_eq!(a.lines.iter().map(|l| l.lead.clone()).collect::<Vec<_>>()[..4], [0..2, 0..2, 0..1, 0..2]);
        assert_eq!(analyze("```\n  x\n```\n").lines[1].lead, 0..0);
    }

    #[test]
    fn a_line_at_the_margin_after_an_item_stands_at_the_margin() {
        // A list ended by ↩ on an empty item: the line left, and what is
        // typed on it, are at the margin, empty or not.
        for text in ["1. one\n2. two\n", "1. one\n2. two\nNext", "1. one\n2. two\n\n\nPlease"] {
            assert_eq!(analyze(text).lines[2].list_depth, 0, "{text:?}");
        }
        // A dash typed under a line starts a list: the line stays words.
        for text in ["Things to know:\n-", "Things to know:\n- ", "Things to know:\n--"] {
            let a = analyze(text);
            assert_eq!((&a.lines[0].kind, &a.lines[1].kind), (&LineKind::Text, &LineKind::Text), "{text:?}");
        }
        assert_eq!(analyze("Title\n---").lines[0].kind, LineKind::Heading(2));
        // Lines written in under an item are the item's.
        let a = analyze("- one\n  more\n  - two\n    deeper\n");
        assert_eq!(a.lines.iter().map(|l| l.list_depth).collect::<Vec<_>>()[..4], [1, 1, 2, 2]);
    }

    #[test]
    fn blocks_are_told_by_the_line() {
        let text = "intro\n\n\n# Title ##\n\n> quoted\n> > deep\n\n- one\n  - [x] two\n3. three\n\n```rust\nlet a = 1;\n```\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n\n***\nSetext\n======\n";
        let a = analyze(text);
        let kinds: Vec<&LineKind> = a.lines.iter().map(|l| &l.kind).collect();
        // A message is no file: lines of dashes at its top are a rule,
        // not a header's edges.
        assert_eq!(analyze("---\ntitle: x\n---\n").lines[0].kind, LineKind::Rule);
        assert_eq!(kinds[3], &LineKind::Heading(1));
        assert_eq!(a.lines[3].marks, vec![0..2, 7..10]);
        assert_eq!(kinds[4], &LineKind::Blank);
        assert_eq!(a.lines[5].quote_depth, 1);
        assert_eq!(a.lines[5].marks, vec![0..2]);
        assert_eq!(a.lines[6].quote_depth, 2);
        assert_eq!(a.lines[6].marks, vec![0..2, 2..4]);
        let one = a.lines[8].list.clone().unwrap();
        assert_eq!((one.marker, one.kind, one.depth), (0..2, ListKind::Bullet, 0));
        let two = a.lines[9].list.clone().unwrap();
        assert_eq!((two.marker, two.kind, two.depth), (2..8, ListKind::Task(true), 1));
        assert!(a.lines[9].task_done);
        assert_eq!(a.lines[9].list_depth, 2);
        let three = a.lines[10].list.clone().unwrap();
        assert_eq!((three.marker, three.kind), (0..3, ListKind::Ordered(3)));
        assert_eq!(kinds[12], &LineKind::FenceOpen("rust".into()));
        assert_eq!(kinds[13], &LineKind::Code);
        assert_eq!(kinds[14], &LineKind::FenceClose);
        assert_eq!(a.code_blocks[0], CodeBlock { first: 12, last: 14, lang: "rust".into(), closed: true, markup: None });
        assert_eq!(kinds[16], &LineKind::TableFirst(0));
        assert_eq!(kinds[17], &LineKind::TableRow(0));
        assert_eq!(kinds[18], &LineKind::TableRow(0));
        assert_eq!(a.tables[0].rows, vec![vec!["a".to_string(), "b".to_string()], vec!["1".to_string(), "2".to_string()]]);
        assert_eq!(a.tables[0].aligns, vec![Align::None, Align::Center]);
        assert_eq!(kinds[20], &LineKind::Rule);
        assert_eq!(kinds[21], &LineKind::Heading(1));
        assert_eq!(kinds[22], &LineKind::SetextUnderline);
    }

    #[test]
    fn lists_know_their_items() {
        let a = analyze("1. a\n3. b\n   - x\n   - y\n9. c\n\n- z");
        assert_eq!(a.lists.len(), 3);
        assert_eq!(a.lists[0], ListRange { ordered: true, items: vec![0, 1, 4] });
        assert_eq!(a.lists[1], ListRange { ordered: false, items: vec![2, 3] });
        assert_eq!(a.lists[2], ListRange { ordered: false, items: vec![6] });
    }

    #[test]
    fn an_open_fence_runs_to_the_end() {
        let a = analyze("```\ncode\nmore");
        assert_eq!(a.lines[0].kind, LineKind::FenceOpen(String::new()));
        assert_eq!(a.lines[1].kind, LineKind::Code);
        assert_eq!(a.lines[2].kind, LineKind::Code);
        assert!(!a.code_blocks[0].closed);
    }

    #[test]
    fn spans_have_their_marks() {
        let text = "a **bold** and *em* and ~~gone~~ and `code` and [link](http://x) and [[Note|alias]] and ![pic](p.png) and ==hi== and $x^2$ and [[Plain]]";
        // A wikilink is words: nothing of it is a span.
        assert!(analyze("[[Note|alias]] and [[Plain]]").spans.is_empty());
        let a = analyze(text);
        let find = |k: &SpanKind| a.spans.iter().find(|s| &s.kind == k).unwrap().clone();
        let s = find(&SpanKind::Strong);
        assert_eq!((&text[s.open.clone()], &text[s.inner()], &text[s.close.clone()]), ("**", "bold", "**"));
        let s = find(&SpanKind::Em);
        assert_eq!(&text[s.inner()], "em");
        let s = find(&SpanKind::Strike);
        assert_eq!((&text[s.open.clone()], &text[s.inner()]), ("~~", "gone"));
        let s = find(&SpanKind::Code);
        assert_eq!(&text[s.inner()], "code");
        let s = find(&SpanKind::Link("http://x".into()));
        assert_eq!((&text[s.open.clone()], &text[s.inner()], &text[s.close.clone()]), ("[", "link", "](http://x)"));
        let s = find(&SpanKind::Image("p.png".into()));
        assert_eq!((&text[s.open.clone()], &text[s.inner()], &text[s.close.clone()]), ("![", "pic", "](p.png)"));
        let s = find(&SpanKind::Highlight);
        assert_eq!(&text[s.inner()], "hi");
        let s = find(&SpanKind::Math);
        assert_eq!(&text[s.inner()], "x^2");
    }

    #[test]
    fn a_wikilink_is_a_link_where_it_leads_somewhere() {
        let read = |text: &str, all: bool| {
            let wiki = Wiki { all, found: [("Plan".to_string(), true), ("Gone".to_string(), false), ("map.png".to_string(), true)].into() };
            let a = analyze_among(text, false, Some(&wiki));
            let said = |s: &Span| match &s.kind {
                SpanKind::Link(url) => Some((text[s.inner()].to_string(), url.clone())),
                _ => None,
            };
            (a.spans.iter().filter_map(said).collect::<Vec<_>>(), a.names)
        };
        let one = |text: &str, all| read(text, all).0.into_iter().next();
        let link = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(one("see [[Plan]] on", false), link("Plan", "[[Plan]]"));
        assert_eq!(one("see [[Plan#Next|the next]] on", false), link("the next", "[[Plan#Next]]"));
        assert_eq!(one("[[#Here]]", false), link("#Here", "[[#Here]]"));
        assert_eq!((one("[[Gone]]", false), one("[[Gone]]", true)), (None, link("Gone", "[[?Gone]]")));
        assert_eq!((one("[[1]]", false), one("[[New]]", true)), (None, link("New", "[[New]]")));
        assert_eq!(one("a ![[map.png|40]] b", false), link("map.png", "[[map.png]]"));
        assert_eq!(one("| a |\n|---|\n| [[Plan\\|p]] |\n", false), link("p", "[[Plan]]"));
        // What is no wikilink stays what it is.
        assert_eq!(one("[[1]](https://a.b)", true), link("[1]", "https://a.b"));
        for no in ["`[[Plan]]`", "```\n[[Plan]]\n```", "$[[Plan]]$", "\\[[Plan]]", "[[ ]]", "[[Plan"] {
            assert_eq!(one(no, true), None, "{no}");
        }
        assert_eq!(read("[[Plan]] [[New]] [[Plan#a]]", false).1, ["Plan", "New"]);
        let named = |all| analyze_among("Words here ^why\nx^2\n`a ^b`", false, Some(&Wiki { all, ..Default::default() })).spans.into_iter().filter(|s| s.kind == SpanKind::Quiet).map(|s| s.range).collect::<Vec<_>>();
        assert_eq!((named(true), named(false)), (vec![10..15], vec![]));
        assert_eq!(wiki_of("[[?Gone]]"), Some(("Gone", false)));
        assert_eq!(wiki_of("a.md"), None);
    }

    #[test]
    fn dollars_are_math_as_pandoc_reads_them() {
        let math = |text: &str| analyze(text).spans.iter().filter(|s| s.kind == SpanKind::Math).map(|s| text[s.range.clone()].to_string()).collect::<Vec<_>>();
        for text in ["$2$", "$x^2$", "$\\alpha_{i}$", "$2 3$", "$a + b$", "$E = mc^2$", "$x \\$ y$"] {
            assert_eq!(math(&format!("so {text} is")), [text], "{text}");
        }
        for text in ["- **Level and pay:** A$275K to A$395K plus equity", "$5 and $10", "$5-$10", "from $5", "a $ b$", "a $b $", "a $\u{a0}b$", "\\$x$"] {
            assert!(math(text).is_empty(), "{text}: {:?}", math(text));
        }
        // An amount before math takes nothing from it.
        assert_eq!(math("costs $5 and $x$ more"), ["$x$"]);
        assert_eq!(math("A$275K to A$395K, or $x + 1$ and $y$"), ["$x + 1$", "$y$"]);
        assert_eq!(math("A$5 to $x$ then $y$"), ["$x$", "$y$"]);
        // A formula on two dollars is as it was.
        assert_eq!(math("$$a + b$$"), ["$$a + b$$"]);
        // Words no longer taken for math are words: their marks are read.
        assert!(analyze("A$5 for **two** to A$9").spans.iter().any(|s| s.kind == SpanKind::Strong));
    }

    #[test]
    fn nested_emphasis_keeps_each_layers_marks() {
        let text = "***both*** and **a *b* c**";
        let a = analyze(text);
        let em = a.spans.iter().filter(|s| s.kind == SpanKind::Em).count();
        let strong = a.spans.iter().filter(|s| s.kind == SpanKind::Strong).count();
        assert_eq!((em, strong), (2, 2));
        let outer = &a.spans[0];
        assert_eq!(&text[outer.range.clone()], "***both***");
        assert_eq!(a.line_spans[0].len(), 4);
    }

    #[test]
    fn an_address_written_bare_is_a_link() {
        let links = |text: &str| -> Vec<(String, String)> {
            analyze(text).spans.into_iter().filter_map(|s| match s.kind {
                SpanKind::Link(url) => Some((text[s.range].to_string(), url)),
                _ => None,
            }).collect()
        };
        let url = "https://au.linkedin.com/jobs/view/ai-engineering-lead-at-mcmillan-shakespeare-mmsg-4483253805";
        assert_eq!(links(&format!("- **Link:** {url}")), vec![(url.to_string(), url.to_string())]);
        // Its words are its own: nothing hides, and the caret steps through.
        let a = analyze(&format!("see {url} now"));
        let s = a.spans.iter().find(|s| matches!(s.kind, SpanKind::Link(_))).unwrap();
        assert!(s.open.is_empty() && s.close.is_empty() && s.inner() == s.range);
        // Underscores the parser hands over in pieces.
        assert_eq!(links("at https://a.com/x_y_z."), vec![("https://a.com/x_y_z".into(), "https://a.com/x_y_z".into())]);
        assert_eq!(links("(see https://en.wikipedia.org/wiki/Rust_(language))"), vec![("https://en.wikipedia.org/wiki/Rust_(language)".into(), "https://en.wikipedia.org/wiki/Rust_(language)".into())]);
        assert_eq!(links("go to www.example.com, then"), vec![("www.example.com".into(), "http://www.example.com".into())]);
        // A link written as one, code, and a word that only holds one are not.
        assert_eq!(links("[words](https://a.com)"), vec![("[words](https://a.com)".into(), "https://a.com".into())]);
        assert!(links("`https://a.com` and\n\n```\nhttps://b.com\n```").is_empty());
        assert!(links("xhttps://a.com and www. and https://").is_empty());
    }

    #[test]
    fn a_raw_block_of_typst_reads_as_its_markup() {
        let text = "Words.\n\n```{=typst}\n// a comment\n#v(6pt)\nYours *sincerely*,\n```\n";
        let a = analyze(text);
        assert_eq!(a.code_blocks[0].markup, Some(super::super::dialect::Dialect::Typst));
        assert_eq!(a.lines[3].kind, LineKind::Source);
        assert_eq!(a.lines[4].kind, LineKind::Source);
        assert_eq!(a.lines[5].kind, LineKind::Text);
        let strong = a.line_spans[5].iter().map(|&i| &a.spans[i]).find(|s| s.kind == SpanKind::Strong).unwrap();
        assert_eq!(&text[strong.inner()], "sincerely");
        assert_eq!(a.lines[2].kind, LineKind::FenceOpen("{=typst}".into()));
    }

    #[test]
    fn a_star_between_digits_is_a_times_sign() {
        let styled = |text: &str| analyze(text).spans.iter().filter(|s| matches!(s.kind, SpanKind::Em | SpanKind::Strong)).count();
        assert_eq!(styled("so 16*0.9=14.4, and 15*0.9=13.5 here"), 0);
        assert_eq!(styled("2**3 and 4**2"), 0);
        assert_eq!(styled("an *italic* word, x*y*z and **bold**"), 3);
        assert_eq!(styled("这是**重点**内容"), 1);
    }

    #[test]
    fn spans_crossing_lines_are_on_each() {
        let a = analyze("some **bold\nwords** here\nplain");
        assert_eq!(a.line_spans[0].len(), 1);
        assert_eq!(a.line_spans[1].len(), 1);
        assert!(a.line_spans[2].is_empty());
    }

    #[test]
    fn shown_text_maps_both_ways() {
        let src = "**bold** and `x`";
        let s = Shown::new(src, &[0..2, 6..8, 13..14, 15..16]);
        assert_eq!(s.text, "bold and x");
        assert_eq!(s.to_shown(2), 0);
        assert_eq!(s.to_shown(1), 0);
        assert_eq!(s.to_shown(6), 4);
        assert_eq!(s.to_shown(9), 5);
        assert_eq!(s.to_shown(16), 10);
        assert_eq!(s.to_source(0, src.len()), 2);
        assert_eq!(s.to_source(4, src.len()), 6);
        assert_eq!(s.to_source(9, src.len()), 13);
        assert_eq!(s.to_source(10, src.len()), 15);
        assert!(s.is_hidden(0));
        assert!(!s.is_hidden(3));
        let none = Shown::new("abc", &[]);
        assert_eq!(none.text, "abc");
        assert_eq!(none.to_source(3, 3), 3);
    }

    #[test]
    fn a_character_drawn_as_another_maps_both_ways() {
        // x<sup>2</sup>y with the tags hidden and the 2 drawn raised.
        let src = "x<sup>2</sup>y";
        let s = Shown::with(src, &[1..6, 7..13], &[(6..7, "²".to_string())]);
        assert_eq!(s.text, "x²y");
        assert_eq!(s.to_shown(6), 1);
        assert_eq!(s.to_shown(7), 3);
        assert_eq!(s.to_shown(13), 3);
        assert_eq!(s.to_source(1, src.len()), 1);
        assert_eq!(s.to_source(3, src.len()), 7);
        assert_eq!(s.to_source(4, src.len()), 14);
    }

    #[test]
    fn table_cells_are_split_on_unescaped_bars() {
        assert_eq!(cells("| a \\| b | c |"), vec!["a | b", "c"]);
        assert_eq!(cells("x|y"), vec!["x", "y"]);
    }

    #[test]
    fn a_cell_knows_where_it_stands() {
        let line = "| ab | 费城 |  | c\\|d |";
        let cells = cell_ranges(line, 0);
        assert_eq!(cells.iter().map(|c| &line[c.clone()]).collect::<Vec<_>>(), vec!["ab", "费城", "", "c\\|d"]);
        assert!(cells[2].is_empty());
        assert_eq!(cell_ranges("a | b", 0).iter().map(|c| &"a | b"[c.clone()]).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(cell_ranges("> | a |", 2).len(), 1);
        assert_eq!(cell_ranges("||", 0), vec![1..1]);
    }

    #[test]
    fn a_table_reads_its_words_as_any_line_does() {
        let text = "| [a](http://x) | **b** |\n|---|---|\n| c<br>d | e\\|f |";
        let a = analyze(text);
        let t = &a.tables[0];
        assert_eq!((t.line_of(0), t.line_of(1), t.row_of(1), t.row_of(2)), (0, 2, None, Some(1)));
        assert!(a.line_spans[0].iter().any(|&s| matches!(a.spans[s].kind, SpanKind::Link(_))));
        assert!(a.line_spans[2].iter().any(|&s| a.spans[s].kind == SpanKind::Break));
        assert!(a.line_spans[2].iter().any(|&s| a.spans[s].kind == SpanKind::Quiet), "the backslash before a bar is hidden");
    }

    #[test]
    fn tags_among_the_words_read_as_marks_do() {
        let text = "a <u>under</u> <b>bold</b> <span style=\"color: red\">red</span> <mark>hi</mark> <!-- no --> <x>y</x> <i>open";
        let a = analyze(text);
        let find = |k: &SpanKind| a.spans.iter().find(|s| &s.kind == k).unwrap().clone();
        let s = find(&SpanKind::Underline);
        assert_eq!((&text[s.open.clone()], &text[s.inner()], &text[s.close.clone()]), ("<u>", "under", "</u>"));
        assert_eq!(&text[find(&SpanKind::Strong).inner()], "bold");
        assert_eq!(&text[find(&SpanKind::Highlight).inner()], "hi");
        assert_eq!(&text[find(&SpanKind::Color(Some(Rgb(255, 0, 0)), None)).inner()], "red");
        // The comment, `<x>`, `</x>` and the `<i>` left open are words
        // of the message, and stay in sight.
        assert!(!a.spans.iter().any(|s| s.kind == SpanKind::Quiet));
    }

    #[test]
    fn prose_is_the_words_and_nothing_else() {
        let text = "# Heading **bold**\n\nOne `code` [word](http://x.y) and $m$\ntwo\n\n- item\n- more\n\n```\nfn x\n```\n\n| cell | two |\n|---|---|\n| three | four |\n\n<div>skip</div>\n";
        let a = analyze(text);
        let (whole, runs) = prose(text, &a);
        assert_eq!(whole.len(), text.len());
        let words: Vec<(String, bool)> = runs.iter().map(|r| (r.text.split_whitespace().collect::<Vec<_>>().join(" "), r.sentences)).collect();
        let want = [("Heading bold", false), ("One word and two", true), ("item", false), ("more", false), ("cell", false), ("two", false), ("three", false), ("four", false)];
        assert_eq!(words, want.iter().map(|(w, s)| (w.to_string(), *s)).collect::<Vec<_>>());
        for r in &runs {
            assert_eq!(whole.get(r.start..r.start + r.text.len()), Some(r.text.as_str()));
        }
    }

    #[test]
    fn a_line_reads_without_what_is_hidden() {
        let line = "Plain **bold** and [text](http://a.b).";
        let hidden = [6..8, 12..14, 19..20, 24..37];
        assert_eq!(visible_part(line, 0, line.len(), &hidden), "Plain bold and text.");
        // Out of order and overlapping.
        assert_eq!(visible_part(line, 0, line.len(), &[24..37, 19..20, 12..14, 6..8, 7..8]), "Plain bold and text.");
        // A selection that begins or ends inside a mark, or inside the words.
        assert_eq!(visible_part(line, 7, 10, &hidden), "bo");
        assert_eq!(visible_part(line, 10, 13, &hidden), "ld");
        assert_eq!(visible_part(line, 0, 0, &hidden), "");
        // Characters of many bytes.
        assert_eq!(visible_part("费城 **纽约**", 0, 17, &[7..9, 15..17]), "费城 纽约");
    }

    #[test]
    fn a_quote_in_an_item_is_the_items() {
        let a = analyze("1. item\n\n   > quoted\n   > more\n\n2. next\n\n> - in\n>   on");
        assert_eq!((a.lines[2].list_depth, a.lines[2].lead.clone(), a.lines[2].quote_in.as_slice()), (1, 0..3, &[1][..]));
        assert_eq!((a.lines[3].list_depth, a.lines[3].lead.clone()), (1, 0..3));
        assert_eq!((a.lines[8].list_depth, a.lines[8].lead.clone(), a.lines[8].quote_in.as_slice()), (1, 2..4, &[0][..]));
        assert_eq!(a.lists[0].items, vec![0, 5]);
    }

    #[test]
    fn an_item_has_the_number_it_is_written_with() {
        let numbers = |text: &str| -> Vec<Option<u64>> {
            let of = |m: &ListMark| match m.kind {
                ListKind::Ordered(n) => Some(n),
                _ => None,
            };
            analyze(text).lines.iter().map(|l| l.list.as_ref().and_then(of)).collect()
        };
        assert_eq!(numbers("4. a\n4. b\n9. c"), vec![Some(4), Some(4), Some(9)]);
        assert_eq!(numbers("1. a\n2. b\n1. c"), vec![Some(1), Some(2), Some(1)]);
        // Words between two items, each with the number it was given.
        assert_eq!(numbers("w:\n1. a\nw:\n1. b\nw:\n3. c"), vec![None, Some(1), None, Some(1), None, Some(3)]);
        // Right under words a list opens at any number, in a quote and in
        // an item too, and a year at a wrapped line's start opens none.
        assert_eq!(numbers("w:\n3. a\n4. b"), vec![None, Some(3), Some(4)]);
        assert_eq!(numbers("w:\n12) a\n13) b"), vec![None, Some(12), Some(13)]);
        assert_eq!(numbers("> w:\n> 3. a"), vec![None, Some(3)]);
        assert_eq!(numbers("- w:\n  3. a"), vec![None, Some(3)]);
        assert_eq!(numbers("in\n1984. It"), vec![None, None]);
        assert_eq!(numbers("```\nx\n3. a\n```"), vec![None; 4]);
        // The empty item under words, once its space is typed.
        assert_eq!(numbers("w:\n3."), vec![None, None]);
        assert_eq!(numbers("w:\n3. "), vec![None, Some(3)]);
    }

    #[test]
    fn a_block_indented_by_a_tab_is_on_its_own_line() {
        let a = analyze("- a\n\t- b\n\t- c\n- d\n\n\t```\n\tx\n\t```");
        let depths: Vec<_> = a.lines[..4].iter().map(|l| l.list.as_ref().map(|m| m.depth)).collect();
        assert_eq!(depths, vec![Some(0), Some(1), Some(1), Some(0)]);
        assert_eq!(a.lists.iter().map(|l| l.items.clone()).collect::<Vec<_>>(), vec![vec![0, 3], vec![1, 2]]);
        assert_eq!((a.code_blocks[0].first, a.code_blocks[0].last), (5, 7));
    }
}
