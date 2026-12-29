//! What the tools' row ask of the rendered editor: headings, lists,
//! quotes, links and the marks around words, each one step of undo, in
//! markdown and, where the language has the thing, in Typst and LaTeX.

use std::ops::Range;

use gpui::{Context, FocusHandle};

use super::super::dialect::{closing, Dialect};
use super::super::lines::{list_line, quote_line, ListKind, Pos, Sel};
use super::super::markdown::SpanKind;
use super::Editor;

/// What the words at the caret have (`Editor::here`), which lights the
/// tools, and whether there is a change to take back or do again.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Here {
    pub heading: usize,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub list: Option<Listed>,
    pub quote: bool,
    pub highlight: bool,
    pub sub: bool,
    pub sup: bool,
    pub undo: bool,
    pub redo: bool,
    /// The caret is in a table's cell, or among code: a line there is no
    /// heading's and no list's.
    pub fixed: bool,
    /// Of the two, a table's cell.
    pub table: bool,
}

/// A kind of list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Listed {
    Bullets,
    Numbers,
    Tasks,
}

/// Something to make of the words at the caret.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Make {
    Undo,
    Redo,
    Heading(usize),
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Link,
    List(Listed),
    Quote,
    Outdent,
    Indent,
    Table,
    Highlight,
    Subscript,
    Superscript,
    Block(Block),
}

/// Something put in on lines of its own, the caret where it is written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    Code,
    Equation,
    Rule,
    /// A callout of a kind, by its name: as Quarto writes one, or GitHub.
    Callout(&'static str, bool),
    /// A mark where the caret is, and its note at the text's end.
    Footnote,
}

/// The number a new footnote has: one more than the most there is.
fn note_after(text: &str) -> usize {
    text.match_indices("[^").filter_map(|(at, _)| text[at + 2..].split(']').next()?.parse::<usize>().ok()).max().unwrap_or(0) + 1
}

/// What stands between a text's end and a new note, and after the note: an
/// empty line, unless a note is there already, and the text's last line end.
fn note_room(text: &str) -> (&'static str, &'static str) {
    let ends = text.ends_with('\n');
    let after_note = text.trim_end().rsplit('\n').next().is_some_and(|line| line.starts_with("[^"));
    let lead = match (after_note, ends) {
        (true, true) => "",
        (true, false) => "\n",
        (false, true) if text.ends_with("\n\n") || text.trim().is_empty() => "",
        (false, true) => "\n",
        (false, false) => "\n\n",
    };
    (lead, if ends { "\n" } else { "" })
}

/// Where a line's own words begin, past the quote it is in.
fn body_of(text: &str) -> usize {
    quote_line(text).map_or(0, |(_, body)| body)
}

/// How many marks make a line a heading, none when it is not one: `#` in
/// markdown, `=` in Typst.
fn heading_marks(text: &str, mark: u8) -> usize {
    let n = text.bytes().take_while(|b| *b == mark).count();
    if (1..=6).contains(&n) && (text.len() == n || text.as_bytes()[n] == b' ') { n } else { 0 }
}

/// LaTeX's headings, the largest first.
const SECTIONS: [&str; 3] = ["\\section", "\\subsection", "\\subsubsection"];

/// Which of them a line is, and where its command's name ends and its words
/// stand: past a star and a short title in brackets, in its own braces.
pub(super) fn section_of(text: &str) -> Option<(usize, usize, Range<usize>)> {
    let lead = text.len() - text.trim_start().len();
    let bytes = text.as_bytes();
    SECTIONS.iter().enumerate().find_map(|(rank, name)| {
        text[lead..].starts_with(name).then_some(())?;
        let named = lead + name.len();
        let mut at = named + usize::from(bytes.get(named) == Some(&b'*'));
        if bytes.get(at) == Some(&b'[') {
            at = closing(bytes, at, b'[', b']')? + 1;
        }
        (bytes.get(at) == Some(&b'{')).then_some(())?;
        Some((rank, named, at + 1..closing(bytes, at, b'{', b'}')?))
    })
}

/// A line made LaTeX's heading of a size, or plain when it is that one, and
/// where the caret goes: the end of its words.
fn section_change(text: &str, size: usize) -> (String, usize) {
    let want = SECTIONS.get(size.saturating_sub(1)).copied();
    match (section_of(text), want) {
        (Some((rank, _, words)), _) if rank + 1 == size => (format!("{}{}", &text[words.clone()], &text[words.end + 1..]), words.len()),
        (Some((_, named, words)), Some(name)) => (format!("{name}{}", &text[named..]), words.end + name.len() - named),
        (None, Some(name)) => {
            let words = text.trim();
            (format!("{name}{{{words}}}"), name.len() + 1 + words.len())
        }
        (_, None) => (text.to_string(), text.len()),
    }
}

/// The change that makes a line a heading of `size`, or with 0 plain, in a
/// quote too. A list's item made one leaves its list, whose marker would
/// stand among the heading's words.
fn heading_change(text: &str, size: usize, mark: u8) -> (Range<usize>, String) {
    let body = body_of(text);
    let rest = &text[body..];
    let marks = match heading_marks(rest, mark) {
        0 => 0,
        n => (n + 1).min(rest.len()),
    };
    let item = if size > 0 { list_line(rest).map_or(0, |i| i.indent.len() + i.marker.len()) } else { 0 };
    (body..body + marks.max(item), if size == 0 { String::new() } else { format!("{} ", (mark as char).to_string().repeat(size)) })
}

/// The change that makes a line an item of a list, the `nth` of its kind,
/// or takes its marker off. Another kind's marker gives way to it, and so
/// do a heading's marks, which would stand among the item's words.
fn list_change(text: &str, nth: usize, kind: Listed, off: bool, typst: bool) -> (Range<usize>, String) {
    let body = body_of(text);
    let item = list_line(&text[body..]);
    let indent = body + item.as_ref().map_or(text[body..].len() - text[body..].trim_start_matches([' ', '\t']).len(), |i| i.indent.len());
    let marker = match &item {
        Some(i) => i.marker.len(),
        None if typst && text[indent..].starts_with("+ ") => 2,
        None => match heading_marks(&text[indent..], if typst { b'=' } else { b'#' }) {
            0 => 0,
            n => (n + 1).min(text.len() - indent),
        },
    };
    let put = match kind {
        _ if off => String::new(),
        Listed::Bullets => "- ".to_string(),
        Listed::Numbers if typst => "+ ".to_string(),
        Listed::Numbers => format!("{}. ", nth + 1),
        Listed::Tasks => "- [ ] ".to_string(),
    };
    (indent..indent + marker, put)
}

fn listed(kind: ListKind) -> Listed {
    match kind {
        ListKind::Bullet => Listed::Bullets,
        ListKind::Ordered(_) => Listed::Numbers,
        ListKind::Task(_) => Listed::Tasks,
    }
}

impl Editor {
    /// Whether the language of the text has what is asked for.
    pub fn makes(&self, what: Make) -> bool {
        match (self.dialect, what) {
            (_, Make::Undo | Make::Redo | Make::Bold | Make::Italic | Make::Underline | Make::Strike | Make::Code | Make::Heading(_)) | (None, _) => true,
            (Some(_), Make::Block(Block::Code | Block::Equation)) => true,
            (Some(Dialect::Typst), Make::List(Listed::Bullets | Listed::Numbers) | Make::Indent | Make::Outdent | Make::Link) => true,
            (Some(Dialect::Latex), Make::Link) => true,
            _ => false,
        }
    }

    pub fn make(&mut self, what: Make, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        // One thing on its line has no words to be made bold or a heading.
        if self.picked().is_some() && !matches!(what, Make::Undo | Make::Redo | Make::Table | Make::Block(_)) {
            return;
        }
        match what {
            Make::Undo => self.history_back(cx),
            Make::Redo => self.history_on(cx),
            Make::Heading(n) => self.toggle_heading(n, cx),
            Make::Bold => self.wrap_here("**", "**", SpanKind::Strong, cx),
            Make::Italic => self.wrap_here("*", "*", SpanKind::Em, cx),
            Make::Underline => self.wrap_here("<u>", "</u>", SpanKind::Underline, cx),
            Make::Strike => self.wrap_here("~~", "~~", SpanKind::Strike, cx),
            Make::Code => self.wrap_here("`", "`", SpanKind::Code, cx),
            Make::Link => self.link_here(cx),
            Make::List(kind) => self.toggle_list(kind, cx),
            Make::Quote => self.toggle_quote(cx),
            Make::Outdent => self.change_each(false, |e, _, cx| e.shift_items(false, cx), cx),
            Make::Indent => self.change_each(false, |e, _, cx| e.shift_items(true, cx), cx),
            Make::Table => self.insert_table(cx),
            Make::Highlight => self.wrap_here("==", "==", SpanKind::Highlight, cx),
            Make::Subscript => self.wrap_here("<sub>", "</sub>", SpanKind::Sub, cx),
            Make::Superscript => self.wrap_here("<sup>", "</sup>", SpanKind::Sup, cx),
            Make::Block(block) if self.makes(what) => self.insert_block(block, cx),
            Make::Block(_) => {}
        }
    }

    /// A block of its kind, empty, on lines of its own, with the caret in it.
    fn insert_block(&mut self, block: Block, cx: &mut Context<Self>) {
        // The text, and where in it the caret goes: a line of it, a column.
        let (text, line, col) = match (block, self.dialect) {
            (Block::Code, Some(Dialect::Latex)) => ("\\begin{verbatim}\n\n\\end{verbatim}".to_string(), 1, 0),
            (Block::Code, _) => match &self.notebook {
                Some(lang) => (format!("```{{{lang}}}\n\n```"), 1, 0),
                None => ("```\n\n```".to_string(), 1, 0),
            },
            (Block::Equation, None) => ("$$\n\n$$".to_string(), 1, 0),
            (Block::Equation, Some(Dialect::Typst)) => ("$\n  \n$".to_string(), 1, 2),
            (Block::Equation, Some(Dialect::Latex)) => ("\\[\n\n\\]".to_string(), 1, 0),
            (Block::Rule, _) => ("---".to_string(), 1, 0),
            (Block::Callout(kind, true), _) => (format!("::: {{.callout-{kind}}}\n\n:::"), 1, 0),
            (Block::Callout(kind, false), _) => (format!("> [!{}]\n> ", kind.to_uppercase()), 1, 2),
            (Block::Footnote, _) => return self.insert_note(cx),
        };
        let first = self.put_block(&text, cx);
        self.sel = Sel::caret(self.doc.clamp(Pos::new(first + line, col)));
        self.after_move(cx);
    }

    /// A footnote: its mark after the word the caret is in, the next number
    /// there is, and its note after the text's last line, with the caret in
    /// it.
    fn insert_note(&mut self, cx: &mut Context<Self>) {
        let n = note_after(&self.doc.text());
        let mut at = self.sel.end();
        let word = self.doc.word_at(at);
        if word.start < at.col && at.col < word.end {
            at.col = word.end;
        }
        // Nor in the middle of what is one thing: another mark, a link.
        let byte = self.doc.offset_of(at);
        let whole = |kind: &SpanKind| matches!(kind, SpanKind::Footnote | SpanKind::Link(_) | SpanKind::Image(_) | SpanKind::Code | SpanKind::Math);
        if let Some(end) = self.analysis.spans.iter().filter(|s| whole(&s.kind) && s.range.start < byte && byte < s.range.end).map(|s| s.range.end).max() {
            at = self.doc.pos_of(end);
        }
        let last = self.doc.line_count() - 1;
        let foot = Pos::new(last, self.doc.line(last).len());
        let (mark, (lead, trail)) = (format!("[^{n}]"), note_room(&self.doc.text()));
        let changes = if at == foot { vec![(at, at, format!("{mark}\n\n{mark}: {trail}"))] } else { vec![(at, at, mark.clone()), (foot, foot, format!("{lead}{mark}: {trail}"))] };
        let before = self.sel;
        self.doc.replace_many(changes, before, before);
        let line = self.doc.line_count() - 1 - trail.len();
        self.sel = Sel::caret(Pos::new(line, self.doc.line(line).len()));
        self.doc.end_with(self.sel);
        self.after_edit(cx);
    }

    /// The marks put around the words selected, or taken off. With nothing
    /// selected it is the word the caret is in, and with no word there the
    /// marks alone, the caret between them.
    fn wrap_here(&mut self, open: &str, close: &str, kind: SpanKind, cx: &mut Context<Self>) {
        self.change_each(false, |e, _, cx| e.wrap_one(open, close, kind.clone(), cx), cx);
    }

    fn wrap_one(&mut self, open: &str, close: &str, kind: SpanKind, cx: &mut Context<Self>) {
        let caret = self.sel.head;
        if !self.sel.is_caret() {
            self.toggle_wrap(open, close, kind, cx);
            return;
        }
        let word = self.doc.word_at(caret);
        if !word.is_empty() && !self.doc.line(caret.line)[word.clone()].trim().is_empty() {
            self.sel = Sel { anchor: Pos::new(caret.line, word.start), head: Pos::new(caret.line, word.end) };
            let was = self.doc.line(caret.line).len();
            self.toggle_wrap(open, close, kind, cx);
            if let Some(words) = self.asked_selected() {
                let at = words.start + caret.col - word.start;
                self.asks(Vec::new(), Some((at..at, false)));
                return;
            }
            // The caret back where it was in the word.
            let grew = self.doc.line(caret.line).len() as isize - was as isize;
            let lead = if grew >= 0 { open_len(self.dialect, &kind_open(open), open) as isize } else { -(open_len(self.dialect, &kind_open(open), open) as isize) };
            let at = self.doc.clamp(Pos::new(caret.line, (caret.col as isize + lead).max(0) as usize));
            self.sel = Sel::caret(at);
            cx.notify();
            return;
        }
        let (open, close) = match self.dialect {
            Some(d) => match d.wrap(&kind) {
                Some(marks) => marks,
                None => return,
            },
            None => (open, close),
        };
        let before = self.sel;
        let at = Sel::caret(Pos::new(caret.line, caret.col + open.len()));
        let to = self.doc.offset_of(caret) + open.len();
        if self.asks_at(&[(caret, caret, format!("{open}{close}"))], Some((to..to, false))) {
            return;
        }
        self.doc.replace_many(vec![(caret, caret, format!("{open}{close}"))], before, at);
        self.sel = at;
        self.after_edit(cx);
    }

    /// What begins each line the selection touches is changed, as one step
    /// of undo: `lead` says, for a line and its place among them, the
    /// stretch at its start to take out and what goes in its place. The
    /// selection keeps its words.
    fn relead(&mut self, lead: impl Fn(usize, &str) -> Option<(Range<usize>, String)>, cx: &mut Context<Self>) {
        if self.in_cell() {
            return;
        }
        let before = self.sel;
        let mut after = before;
        let mut changes = Vec::new();
        let mut nth = 0;
        for l in self.selected_lines() {
            let Some((cut, put)) = lead(nth, self.doc.line(l)) else { continue };
            nth += 1;
            for p in [&mut after.anchor, &mut after.head] {
                if p.line == l {
                    p.col = if p.col >= cut.end { p.col + put.len() - cut.len() } else if p.col > cut.start { cut.start + put.len() } else { p.col };
                }
            }
            changes.push((Pos::new(l, cut.start), Pos::new(l, cut.end), put));
        }
        if changes.is_empty() {
            return;
        }
        self.doc.replace_many(changes, before, after);
        self.sel = after;
        self.after_edit(cx);
    }

    fn toggle_heading(&mut self, size: usize, cx: &mut Context<Self>) {
        if self.dialect == Some(Dialect::Latex) {
            return self.toggle_section(size, cx);
        }
        let mark = if self.dialect == Some(Dialect::Typst) { b'=' } else { b'#' };
        let first = self.doc.line(self.selected_lines().start);
        let size = if heading_marks(&first[body_of(first)..], mark) == size { 0 } else { size };
        let alone = self.selected_lines().len() == 1;
        self.relead(|_, text| (alone || !text[body_of(text)..].trim().is_empty()).then(|| heading_change(text, size, mark)), cx);
    }

    /// LaTeX's: the line's words in a section's braces, or out of them. A
    /// section's star, its short title and what follows its braces (a
    /// label, most often) stay as they are.
    fn toggle_section(&mut self, size: usize, cx: &mut Context<Self>) {
        let line = self.sel.head.line;
        let text = self.doc.line(line).to_string();
        let (new, caret) = section_change(&text, size);
        let before = self.sel;
        let caret = Sel::caret(Pos::new(line, caret));
        self.doc.replace_many(vec![(Pos::new(line, 0), Pos::new(line, text.len()), new)], before, caret);
        self.sel = caret;
        self.after_edit(cx);
    }

    /// The lines made a list's items, or plain again when the first is one
    /// of that kind already: bullets, numbers from 1, or tasks.
    fn toggle_list(&mut self, kind: Listed, cx: &mut Context<Self>) {
        let typst = self.dialect == Some(Dialect::Typst);
        let first = self.doc.line(self.selected_lines().start);
        let off = self.listed_as(&first[body_of(first)..]) == Some(kind);
        // Of several lines the empty ones are the room between the items.
        let alone = self.selected_lines().len() == 1;
        // Right under a numbered item they go on from its number.
        let level = |text: &str| list_line(&text[body_of(text)..]).map(|i| (body_of(text), i.indent.len(), i.kind));
        let line = self.selected_lines().start;
        let from = match line.checked_sub(1).and_then(|l| level(self.doc.line(l))) {
            Some((body, indent, ListKind::Ordered(n))) if body == body_of(first) && indent == first[body..].len() - first[body..].trim_start_matches([' ', '\t']).len() => n as usize,
            _ => 0,
        };
        self.relead(|nth, text| (alone || !text[body_of(text)..].trim().is_empty()).then(|| list_change(text, from + nth, kind, off, typst)), cx);
    }

    fn listed_as(&self, text: &str) -> Option<Listed> {
        if self.dialect == Some(Dialect::Typst) && text.trim_start().starts_with("+ ") {
            return Some(Listed::Numbers);
        }
        list_line(text).map(|item| listed(item.kind))
    }

    /// The lines made a quote, or taken a level out of one when the first
    /// is in one already.
    fn toggle_quote(&mut self, cx: &mut Context<Self>) {
        let off = quote_line(self.doc.line(self.selected_lines().start)).is_some();
        self.relead(
            |_, text| {
                if !off {
                    return Some((0..0, "> ".to_string()));
                }
                let at = text.find('>')?;
                quote_line(text)?;
                // The first mark and the space after it.
                Some((0..(at + 1 + usize::from(text.as_bytes().get(at + 1) == Some(&b' '))), String::new()))
            },
            cx,
        );
    }

    /// The selection, or the word the caret is in, becomes a link's words
    /// with the caret where its address goes; with neither, an empty one
    /// with the caret where its words go.
    fn link_here(&mut self, cx: &mut Context<Self>) {
        // Code has no links, and nor does what stands apart from the words.
        if self.code_line(self.sel.head.line).is_some() {
            return;
        }
        // In one already it is its address that is asked for.
        if let Some(at) = self.link_address() {
            if let Some(at) = at {
                self.sel = Sel { anchor: self.doc.pos_of(at.start), head: self.doc.pos_of(at.end) };
                self.after_move(cx);
            }
            return;
        }
        let (mut a, mut b) = self.sel.range();
        if a == b {
            let word = self.doc.word_at(a);
            (a, b) = (Pos::new(a.line, word.start), Pos::new(a.line, word.end));
        }
        if a.line != b.line {
            return;
        }
        let before = self.sel;
        let words = self.doc.slice(a, b);
        let (text, caret) = match self.dialect {
            None if words.is_empty() => ("[]()".to_string(), 1),
            None => (format!("[{words}]()"), words.len() + 3),
            Some(Dialect::Typst) => (format!("#link(\"\")[{words}]"), "#link(\"".len()),
            Some(Dialect::Latex) => (format!("\\href{{}}{{{words}}}"), "\\href{".len()),
        };
        let after = Sel::caret(Pos::new(a.line, a.col + caret));
        self.doc.replace_many(vec![(a, b, text)], before, after);
        self.sel = after;
        self.after_edit(cx);
    }

    /// What the words at the caret have, for the tools' row: a span
    /// around the whole selection, as a press would take off, and the
    /// first line's own kind.
    pub fn here(&self) -> Here {
        let (a, b) = self.sel.range();
        let (ga, gb) = (self.doc.offset_of(a), self.doc.offset_of(b));
        let mut here = Here { undo: self.doc.can_undo(), redo: self.doc.can_redo(), ..Default::default() };
        if self.picked().is_some() {
            return Here { fixed: true, ..here };
        }
        for s in self.analysis.line_spans.get(a.line).into_iter().flatten().map(|&ix| &self.analysis.spans[ix]).filter(|s| s.range.start <= ga && gb <= s.range.end) {
            match s.kind {
                SpanKind::Strong => here.bold = true,
                SpanKind::Em => here.italic = true,
                SpanKind::Underline => here.underline = true,
                SpanKind::Strike => here.strike = true,
                SpanKind::Code => here.code = true,
                SpanKind::Link(_) => here.link = true,
                SpanKind::Highlight => here.highlight = true,
                SpanKind::Sub => here.sub = true,
                SpanKind::Sup => here.sup = true,
                _ => {}
            }
        }
        if self.in_cell() || self.analysis.code_block_at(a.line).is_some() {
            (here.fixed, here.table) = (true, self.in_cell());
            return here;
        }
        let text = self.doc.line(a.line);
        let rest = &text[body_of(text)..];
        here.heading = match self.dialect {
            Some(Dialect::Latex) => section_of(text).map_or(0, |(rank, ..)| rank + 1),
            Some(Dialect::Typst) => heading_marks(rest, b'='),
            None => heading_marks(rest, b'#'),
        };
        here.quote = self.dialect.is_none() && quote_line(text).is_some();
        here.list = self.listed_as(rest);
        here
    }

    pub fn keyboard(&self) -> FocusHandle {
        self.focus.clone()
    }
}

/// The markdown mark a tool was asked with, as the span it makes.
fn kind_open(open: &str) -> SpanKind {
    match open {
        "**" => SpanKind::Strong,
        "*" => SpanKind::Em,
        "<u>" => SpanKind::Underline,
        "~~" => SpanKind::Strike,
        "==" => SpanKind::Highlight,
        "<sub>" => SpanKind::Sub,
        "<sup>" => SpanKind::Sup,
        _ => SpanKind::Code,
    }
}

/// How long the opening mark is in the text's language.
fn open_len(dialect: Option<Dialect>, kind: &SpanKind, open: &str) -> usize {
    match dialect {
        Some(d) => d.wrap(kind).map_or(0, |(o, _)| o.len()),
        None => open.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::{heading_change, list_change, note_after, note_room, section_change, Listed};

    #[test]
    fn a_note_goes_to_the_foot_with_the_next_number() {
        assert_eq!((note_after("a"), note_after("a[^1] b[^x] c[^7]\n\n[^7]: n")), (1, 8));
        assert_eq!((note_room("a"), note_room("a\n"), note_room("a\n\n")), (("\n\n", ""), ("\n", "\n"), ("", "\n")));
        assert_eq!((note_room("a[^1]\n\n[^1]: b"), note_room("a[^1]\n\n[^1]: b\n")), (("\n", ""), ("", "\n")));
    }

    #[test]
    fn a_sections_label_star_and_short_title_stay() {
        let to = |text: &str, size: usize| section_change(text, size);
        assert_eq!(to("\\section{One}\\label{sec:one}", 1), ("One\\label{sec:one}".into(), 3));
        assert_eq!(to("\\section{One}\\label{sec:one}", 2), ("\\subsection{One}\\label{sec:one}".into(), 15));
        assert_eq!(to("\\section*{Intro}", 2).0, "\\subsection*{Intro}");
        assert_eq!(to("\\section[Short]{A \\emph{b} c}", 3).0, "\\subsubsection[Short]{A \\emph{b} c}");
        assert_eq!(to("words", 1), ("\\section{words}".into(), 14));
        assert_eq!(to("\\subsection{a}", 2).0, "a");
    }

    fn put(text: &str, (range, with): (std::ops::Range<usize>, String)) -> String {
        format!("{}{with}{}", &text[..range.start], &text[range.end..])
    }

    #[test]
    fn headings_and_lists_take_each_others_place() {
        assert_eq!(put("words", heading_change("words", 2, b'#')), "## words");
        assert_eq!(put("# words", heading_change("# words", 3, b'#')), "### words");
        assert_eq!(put("## words", heading_change("## words", 0, b'#')), "words");
        assert_eq!(put("- item", heading_change("- item", 1, b'#')), "# item");
        assert_eq!(put("> words", heading_change("> words", 1, b'#')), "> # words");
        assert_eq!(put("words", heading_change("words", 1, b'=')), "= words");
        assert_eq!(put("# words", list_change("# words", 0, Listed::Bullets, false, false)), "- words");
        assert_eq!(put("- a", list_change("- a", 2, Listed::Numbers, false, false)), "3. a");
        assert_eq!(put("  - a", list_change("  - a", 0, Listed::Tasks, false, false)), "  - [ ] a");
        assert_eq!(put("1. a", list_change("1. a", 0, Listed::Numbers, true, false)), "a");
        assert_eq!(put("a", list_change("a", 4, Listed::Numbers, false, true)), "+ a");
    }
}
