//! What a key or a paste does by what it falls on: a mark typed over a
//! selection goes round it, an address pasted on words is their link, a
//! sheet's cells are a table, a tab in a block of code is its indent. And the
//! blocks as things to move: lines, items and paragraphs trading places, and
//! what is selected carried to another place by the pointer. Pure text where
//! it can be, and tested there.

use std::ops::Range;

use gpui::{Context, Pixels, Point};

use super::super::dialect::Dialect;
use super::super::lines::{list_line, quote_line, Doc, Pos, Sel};
use super::super::markdown::{Analysis, LineKind};
use super::{blocks, CellAt, Editor};
use crate::sublime::{self, Edit};

/// What closes a mark typed over a selection, in the text's language, and in a
/// line of code: none where the mark takes the place of the words.
fn surrounds(c: char, dialect: Option<Dialect>, code: bool) -> Option<&'static str> {
    let close = match c {
        '(' => ")",
        '[' => "]",
        '{' => "}",
        '"' => "\"",
        '\'' if dialect.is_none() || code => "'",
        '`' if dialect != Some(Dialect::Latex) || code => "`",
        _ if code => return None,
        '<' if dialect.is_none() => ">",
        '$' => "$",
        '*' if dialect != Some(Dialect::Latex) => "*",
        '_' if dialect != Some(Dialect::Latex) => "_",
        '~' if dialect.is_none() => "~",
        _ => return None,
    };
    Some(close)
}

/// Whether a mark is one of a span's, which reaches over one block's words
/// alone.
fn spans(c: char) -> bool {
    matches!(c, '*' | '_' | '~' | '`' | '$')
}

/// The one address a text is, with nothing round it.
pub(crate) fn address(text: &str) -> Option<&str> {
    let text = text.trim();
    let rest = ["https://", "http://", "mailto:"].iter().find_map(|s| text.strip_prefix(s))?;
    (!rest.is_empty() && !text.contains(char::is_whitespace) && !text.contains(['<', '>', '"'])).then_some(text)
}

/// Words as a link to an address, in a text's language. None for words that are
/// an address themselves, or that a link cannot hold.
fn linked(words: &str, url: &str, dialect: Option<Dialect>) -> Option<String> {
    if words.trim().is_empty() || words.contains('\n') || address(words).is_some() || (dialect.is_none() && words.contains(['[', ']'])) {
        return None;
    }
    Some(match dialect {
        None if url.contains(['(', ')']) => format!("[{words}](<{url}>)"),
        None => format!("[{words}]({url})"),
        Some(Dialect::Typst) => format!("#link(\"{url}\")[{words}]"),
        Some(Dialect::Latex) => format!("\\href{{{}}}{{{words}}}", url.replace('%', "\\%").replace('#', "\\#")),
    })
}

/// A sheet's cells, copied as lines of words with tabs between, as a table of
/// markdown. None for any other words: a line with no tab, one that begins
/// with one (code set in by tabs), lines of unlike lengths.
fn table_of(text: &str) -> Option<String> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let rows: Vec<Vec<&str>> = text.split('\n').map(|l| l.split('\t').collect()).collect();
    let columns = rows.first()?.len();
    if rows.len() < 2 || columns < 2 || rows.iter().any(|r| r.len() != columns) || rows.iter().all(|r| r[0].is_empty()) {
        return None;
    }
    let row = |cells: &[&str]| {
        let mut line = String::from("|");
        for c in cells {
            line.push_str(&format!(" {} |", c.trim().replace('\\', "\\\\").replace('|', "\\|")));
        }
        line
    };
    let mut out = vec![row(&rows[0]), format!("|{}", " --- |".repeat(columns))];
    out.extend(rows[1..].iter().map(|r| row(r)));
    Some(out.join("\n"))
}

/// The lines of the thing a line is in, to be moved as one: an item with what
/// is under it, a block of code or a table whole, a paragraph. None on an
/// empty line and in the file's header.
fn whole_at(doc: &Doc, a: &Analysis, line: usize) -> Option<Range<usize>> {
    let blank = |l: usize| doc.line(l).trim().is_empty();
    let info = a.lines.get(line)?;
    if let Some(b) = a.code_block_at(line) {
        return Some(b.first..b.last + 1 + usize::from(blocks::printed_under(doc, b.last)));
    }
    if file_core::notebook::output_of(doc.line(line)).is_some() && line > 0 {
        return whole_at(doc, a, line - 1);
    }
    if let Some(t) = a.table_at(line) {
        return Some(t.first..t.last + 1);
    }
    if let Some(b) = a.html_block_at(line) {
        return Some(b.first..b.last + 1);
    }
    if blank(line) || matches!(info.kind, LineKind::FrontMatter | LineKind::FrontMatterEdge) {
        return None;
    }
    if info.list.is_none() {
        if let Some(whole) = environment(doc, line) {
            return Some(whole);
        }
    }
    if info.list.is_some() || info.list_depth > 0 {
        let first = (0..=line).rev().find(|l| a.lines[*l].list.is_some())?;
        let depth = a.lines[first].list.as_ref()?.depth;
        let own = |l: &usize| match (&a.lines[*l].list, blank(*l)) {
            (Some(m), _) => m.depth > depth,
            (None, true) => false,
            (None, false) => a.lines[*l].list_depth > depth,
        };
        let last = (first + 1..doc.line_count()).take_while(own).last().unwrap_or(first);
        return Some(first..last + 1);
    }
    if matches!(info.kind, LineKind::Heading(_) | LineKind::Rule) {
        return Some(line..line + 1);
    }
    // An environment's own two lines are no words of the paragraph beside them.
    let mark = |l: usize| doc.line(l).trim_start().starts_with("\\begin{") || doc.line(l).trim_start().starts_with("\\end{");
    let one = |l: &usize| !blank(*l) && !mark(*l) && matches!(a.lines[*l].kind, LineKind::Text | LineKind::Source) && a.lines[*l].list_depth == 0 && a.lines[*l].quote_depth.min(1) == info.quote_depth.min(1);
    let first = (0..line).rev().take_while(one).last().unwrap_or(line);
    let last = (line + 1..doc.line_count()).take_while(one).last().unwrap_or(line);
    Some(first..last + 1)
}

/// The outermost of LaTeX's environments a line is in, from its `\\begin` to its
/// `\\end`, but the document's own.
fn environment(doc: &Doc, line: usize) -> Option<Range<usize>> {
    let turn = |l: usize| {
        let t = doc.line(l).trim_start();
        let of = |mark: &str| i32::from(t.starts_with(mark) && !t[mark.len()..].starts_with("document}"));
        of("\\begin{") - of("\\end{")
    };
    let (mut depth, mut first) = (0, 0);
    for l in 0..doc.line_count() {
        let by = turn(l);
        if by > 0 && depth == 0 {
            first = l;
        }
        depth = (depth + by).max(0);
        if by < 0 && depth == 0 && l >= line {
            return (first <= line).then_some(first..l + 1);
        }
        if l >= line && depth == 0 {
            return None;
        }
    }
    None
}

/// What is selected and the block over it, or under it, in each other's place,
/// the room between them as it was. An item trades with one of its own level.
/// None where there is nothing that way.
fn traded(doc: &Doc, a: &Analysis, sel: Range<Pos>, up: bool) -> Option<Edit> {
    let last = if sel.end.col == 0 && sel.end.line > sel.start.line { sel.end.line - 1 } else { sel.end.line };
    // Within one block of code its lines are what moves, and stay inside it.
    let lines = match (a.code_block_at(sel.start.line), a.code_block_at(last)) {
        (Some(x), Some(y)) if x.first == y.first && sel.start.line > x.first && (last < x.last || !x.closed) => {
            let to = if up { sel.start.line.checked_sub(1).filter(|l| *l > x.first)? } else { Some(last + 1).filter(|l| *l < x.last || (!x.closed && *l == x.last))? };
            Some((sel.start.line..last + 1, to..to + 1))
        }
        // Nor is a line of a paragraph written over several any more than itself.
        (None, None) => {
            let part = whole_at(doc, a, sel.start.line).filter(|p| {
                let info = &a.lines[p.start];
                p.contains(&last) && p.len() > last + 1 - sel.start.line && info.list.is_none() && info.list_depth == 0 && matches!(info.kind, LineKind::Text | LineKind::Source)
            });
            let other = if up { sel.start.line.checked_sub(1) } else { Some(last + 1).filter(|l| *l < doc.line_count()) };
            part.and(other).map(|l| (sel.start.line..last + 1, l..l + 1))
        }
        _ => None,
    };
    let (own, other) = match lines {
        Some(both) => both,
        None => {
            let (first, end) = (whole_at(doc, a, sel.start.line)?, whole_at(doc, a, last)?);
            let own = first.start.min(end.start)..first.end.max(end.end);
            let depth = a.lines[own.start].list.as_ref().map(|m| m.depth);
            let over = |l: &usize| !doc.line(*l).trim().is_empty();
            let mut at = if up { (0..own.start).rev().find(over)? } else { (own.end..doc.line_count()).find(over)? };
            if let Some(depth) = depth.filter(|_| up) {
                // Past what is under the item over it.
                while a.lines[at].list_depth > depth && a.lines[at].list.as_ref().is_none_or(|m| m.depth > depth) {
                    at = at.checked_sub(1)?;
                }
            }
            let other = whole_at(doc, a, at)?;
            if a.lines[other.start].list.as_ref().map(|m| m.depth) != depth && depth.is_some_and(|d| d > 0) {
                return None;
            }
            // A paragraph passes the whole of a list, and never into it.
            let other = if depth.is_none() && a.lines[other.start].list.is_some() {
                let one = |l: &usize| !doc.line(*l).trim().is_empty() && (a.lines[*l].list.is_some() || a.lines[*l].list_depth > 0);
                let first = (0..other.start).rev().take_while(one).last().unwrap_or(other.start);
                let end = (other.end..doc.line_count()).take_while(one).last().map_or(other.end, |l| l + 1);
                first..end
            } else {
                other
            };
            (own, other)
        }
    };
    let (upper, lower) = if up { (other, own.clone()) } else { (own.clone(), other) };
    if upper.end > lower.start {
        return None;
    }
    let text = |r: Range<usize>| r.map(|l| doc.line(l)).collect::<Vec<_>>().join("\n");
    let byte = |p: Pos| doc.offset_of(p);
    let range = byte(Pos::new(upper.start, 0))..byte(Pos::new(lower.end - 1, doc.line(lower.end - 1).len()));
    let gap = if upper.end < lower.start { format!("\n{}\n", text(upper.end..lower.start)) } else { "\n".to_string() };
    let (mut low, mut high) = (text(lower.clone()), text(upper.clone()));
    // Two numbered items trade their places in the count and not their numbers.
    let mut grew = 0;
    if let (Some((n, up_at)), Some((m, low_at))) = (blocks::number_of(doc, a, upper.start), blocks::number_of(doc, a, lower.start)) {
        let mine = if up { low_at.len() } else { up_at.len() } as isize;
        low.replace_range(low_at, &n.to_string());
        high.replace_range(up_at, &m.to_string());
        grew = if up { n } else { m }.to_string().len() as isize - mine;
    }
    let was = byte(Pos::new(own.start, 0));
    let now = if up { range.start } else { range.start + low.len() + gap.len() };
    // A selection that takes the block's own line end keeps to its words.
    let end = byte(Pos::new(own.end - 1, doc.line(own.end - 1).len()));
    let floor = a.lines[own.start].list.as_ref().map_or(0, |m| m.marker.end);
    let at = |p: Pos| {
        let past = if p.line == own.start && p.col < floor { 0 } else { grew };
        ((byte(p).clamp(was, end) - was + now) as isize + past) as usize
    };
    let select = at(sel.start)..at(sel.end);
    Some(Edit { range, with: format!("{low}{gap}{high}"), select })
}

/// The words selected taken to `to`, or a copy of them there, and where they
/// stand then. None where they are already.
fn carried(sel: Range<usize>, to: usize, copy: bool) -> Option<Range<usize>> {
    if to >= sel.start && to <= sel.end {
        return None;
    }
    let at = if !copy && to > sel.end { to - sel.len() } else { to };
    Some(at..at + sel.len())
}

/// What is selected, held by the pointer: where the press was, and once it has
/// gone from there the place it would go.
pub(super) struct Carry {
    pub from: Point<Pixels>,
    pub to: Option<Pos>,
}

/// The language key of a block of code's word, as the editing table has it.
fn code_key(word: &str) -> String {
    let word = word.trim().trim_start_matches('{').trim_end_matches('}').split([',', ' ']).next().unwrap_or("").to_ascii_lowercase();
    if file_core::editing::lang(&word).is_some() {
        return word;
    }
    crate::editing::key(file_core::files::lang_for_path(&format!("a.{word}"))).to_string()
}

impl Editor {
    // -- LaTeX ----------------------------------------------------------------

    /// The section whose words the caret is in: its rank and those words.
    pub(super) fn tex_section(&self, at: Pos) -> Option<(usize, Range<usize>)> {
        let (rank, _, words) = (self.dialect == Some(Dialect::Latex)).then(|| super::making::section_of(self.doc.line(at.line))).flatten()?;
        (words.start <= at.col && at.col <= words.end).then_some((rank, words))
    }

    /// ↩ in LaTeX's own: after an item another, out of the list from an empty
    /// one that ends it, and from a section's words to the line under it, the
    /// words after the caret with it. In the braces it cut the command in two.
    pub(super) fn tex_enter(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dialect != Some(Dialect::Latex) {
            return false;
        }
        let at = self.sel.head;
        let text = self.doc.line(at.line).to_string();
        if let Some((_, words)) = self.tex_section(at) {
            let (own, rest) = (text[..at.col].to_string() + &text[words.end..], &text[at.col..words.end]);
            let (own, rest) = (own, rest.trim_start().to_string());
            self.tex_line(at.line, format!("{own}\n{rest}"), Pos::new(at.line + 1, 0), cx);
            return true;
        }
        let Some(marker) = self.analysis.lines.get(at.line).and_then(|i| i.list.as_ref()).map(|m| m.marker.clone()).filter(|m| at.col >= m.end) else { return false };
        let indent = &text[..text.len() - text.trim_start().len()];
        if !text[marker.end..].trim().is_empty() {
            let item = format!("\n{indent}\\item ");
            self.insert(&item, cx);
            self.doc.end_step();
            return true;
        }
        let under = (at.line + 1..self.doc.line_count()).find(|l| !self.doc.line(*l).trim().is_empty());
        match under.filter(|l| self.doc.line(*l).trim_start().starts_with("\\end{")) {
            // The item goes, and the caret stands under the list.
            // Of several carets, the item alone goes.
            _ if self.many.among => self.tex_line(at.line, String::new(), Pos::new(at.line, 0), cx),
            Some(end) => {
                let before = self.sel;
                let foot = Pos::new(end, self.doc.line(end).len());
                self.doc.end_step();
                self.doc.replace_many(vec![(Pos::new(at.line, 0), Pos::new(at.line + 1, 0), String::new()), (foot, foot, "\n".into())], before, before);
                self.sel = Sel::caret(Pos::new(end, 0));
                self.doc.end_with(self.sel);
                self.after_edit(cx);
                self.doc.end_step();
            }
            None => self.tex_line(at.line, String::new(), Pos::new(at.line, 0), cx),
        }
        true
    }

    /// ⌫ where an item's words begin, or a section's: the command goes whole.
    /// The first item of a list keeps its own, since a list begins with one.
    pub(super) fn tex_erase(&mut self, cx: &mut Context<Self>) -> bool {
        let at = self.sel.head;
        if let Some((_, words)) = self.tex_section(at).filter(|(_, words)| words.start == at.col) {
            let text = self.doc.line(at.line);
            let plain = format!("{}{}", &text[words.clone()], &text[words.end + 1..]);
            self.tex_line(at.line, plain, Pos::new(at.line, 0), cx);
            return true;
        }
        let latex = self.dialect == Some(Dialect::Latex);
        let Some(mark) = self.analysis.lines.get(at.line).filter(|_| latex).and_then(|i| i.list.as_ref()).filter(|m| at.col == m.marker.end) else { return false };
        let (from, first) = (mark.marker.start, !self.analysis.lists.iter().any(|l| l.items.iter().position(|i| *i == at.line).is_some_and(|n| n > 0)));
        let over = (0..at.line).rev().find(|l| !self.doc.line(*l).trim().is_empty());
        let first = first && over.is_none_or(|l| self.doc.line(l).trim_start().starts_with("\\begin{"));
        if !first {
            self.replace_range(Pos::new(at.line, from), at, "", cx);
            self.doc.end_step();
        }
        true
    }

    /// A line written anew, one step of undo.
    fn tex_line(&mut self, line: usize, with: String, caret: Pos, cx: &mut Context<Self>) {
        let before = self.sel;
        let whole = (Pos::new(line, 0), Pos::new(line, self.doc.line(line).len()));
        let under = if caret.line > line { with.find('\n').map_or(0, |n| n + 1) } else { 0 };
        let to = self.doc.offset_of(whole.0) + under + caret.col;
        if self.asks_at(&[(whole.0, whole.1, with.clone())], Some((to..to, false))) {
            return;
        }
        self.doc.end_step();
        self.doc.replace_many(vec![(whole.0, whole.1, with)], before, Sel::caret(caret));
        self.sel = Sel::caret(caret);
        self.after_edit(cx);
        self.doc.end_step();
    }

    /// Whether a line is one of code, with where its own words begin: past what
    /// the blocks round it take of its start.
    pub(super) fn code_line(&self, line: usize) -> Option<usize> {
        let info = self.analysis.lines.get(line).filter(|i| i.kind == LineKind::Code)?;
        let text = self.doc.line(line);
        Some(info.lead.end.max(quote_line(text).filter(|_| info.quote_depth > 0).map_or(0, |(_, body)| body)).min(text.len()))
    }

    /// The code of the block a line is in, up to that line's end, and one step
    /// of its indent.
    fn code_over(&self, line: usize) -> Option<(String, String, String)> {
        let block = self.analysis.code_block_at(line)?;
        let key = code_key(&block.lang);
        let own = |l: usize| &self.doc.line(l)[self.code_line(l).unwrap_or(0)..];
        let end = if block.closed { block.last } else { block.last + 1 };
        let whole = (block.first + 1..end).map(own).collect::<Vec<_>>().join("\n");
        let unit = file_core::editing::unit(&key, &whole);
        let to = (block.first + 1..=line).map(own).collect::<Vec<_>>().join("\n");
        Some((key, to, unit))
    }

    /// ↩ in a line of code: the next begins where its language says.
    pub(super) fn code_enter(&mut self, cx: &mut Context<Self>) -> bool {
        let at = self.sel.head;
        let (Some(from), Some((key, text, unit))) = (self.code_line(at.line), self.code_over(at.line)) else { return false };
        let on = self.doc.line(at.line).len() - at.col;
        let next = file_core::editing::enter(&key, &text, text.len() - on.min(text.len()), None, &unit);
        let prefix = blocks::prefix(&self.doc, &self.analysis, at.line);
        // From within the indent the line goes down as it stands.
        let indent = if at.col <= from { "" } else { next.indent.as_str() };
        let line = format!("\n{prefix}{indent}");
        match next.close.filter(|_| at.col > from) {
            Some(close) => {
                let to = self.doc.offset_of(at) + line.len();
                self.insert(&format!("{line}\n{prefix}{close}"), cx);
                if self.asks(Vec::new(), Some((to..to, false))) {
                    return true;
                }
                self.sel = Sel::caret(Pos::new(at.line + 1, line.len() - 1));
                self.doc.end_with(self.sel);
            }
            None => self.insert(&line, cx),
        }
        self.doc.end_step();
        true
    }

    /// ⇥ and ⇧⇥ among lines of code: the lines selected a step in or out, or
    /// at a caret the room to the next step. False on any other line.
    pub(super) fn code_tab(&mut self, further: bool, cx: &mut Context<Self>) -> bool {
        let lines = self.selected_lines();
        let Some((_, _, unit)) = self.code_line(lines.start).and_then(|_| self.code_over(lines.start)) else { return false };
        if self.sel.is_caret() && further {
            let at = self.sel.head;
            let from = self.code_line(at.line).unwrap_or(0).min(at.col);
            let step = unit.chars().count().max(1);
            let put = if unit == "\t" { unit } else { " ".repeat(step - self.doc.line(at.line)[from..at.col].chars().count() % step) };
            self.insert(&put, cx);
            return true;
        }
        let mut changes = Vec::new();
        for l in lines {
            let Some(from) = self.code_line(l) else { continue };
            let own = &self.doc.line(l)[from..];
            if further {
                if !own.trim().is_empty() {
                    changes.push((Pos::new(l, from), Pos::new(l, from), unit.clone()));
                }
            } else {
                let cut = if own.starts_with('\t') { 1 } else { (own.len() - own.trim_start_matches(' ').len()).min(if unit == "\t" { 4 } else { unit.len() }) };
                if cut > 0 {
                    changes.push((Pos::new(l, from), Pos::new(l, from + cut), String::new()));
                }
            }
        }
        self.change(changes, cx);
        self.doc.end_step();
        true
    }

    /// A mark typed over a selection goes round it and leaves the words
    /// selected: round each block's own words for a span's mark, round the
    /// whole for a bracket or a quote. False where it takes their place.
    pub(super) fn surround(&mut self, typed: &str, cx: &mut Context<Self>) -> bool {
        let mut chars = typed.chars();
        let (Some(c), None, false) = (chars.next(), chars.next(), self.sel.is_caret()) else { return false };
        let (a, b) = self.sel.range();
        let code = self.code_line(a.line).is_some();
        let Some(close) = surrounds(c, self.dialect, code) else { return false };
        let runs = if spans(c) && !code { blocks::runs(&self.doc, &self.analysis, a, b, self.dialect.is_some()) } else { vec![self.doc.offset_of(a)..self.doc.offset_of(b)] };
        let (Some(first), Some(last)) = (runs.first(), runs.last()) else { return false };
        let (from, to) = (first.start + typed.len(), last.end + runs.len() * typed.len() + (runs.len() - 1) * close.len());
        let changes = runs.iter().flat_map(|r| [(r.start, typed), (r.end, close)]).map(|(at, put)| (self.doc.pos_of(at), self.doc.pos_of(at), put.to_string())).collect::<Vec<_>>();
        let before = self.sel;
        if self.asks_at(&changes, Some((from..to, before.head < before.anchor))) {
            return true;
        }
        self.doc.end_step();
        self.doc.replace_many(changes, before, before);
        let (from, to) = (self.doc.pos_of(from), self.doc.pos_of(to));
        self.sel = if before.head < before.anchor { Sel { anchor: to, head: from } } else { Sel { anchor: from, head: to } };
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        true
    }

    /// A paste that is more than its words where it falls: a sheet's cells are a
    /// table.
    pub(super) fn paste_as(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (a, b) = self.sel.range();
        if self.plain || self.code_line(a.line).is_some() {
            return false;
        }
        match table_of(text).filter(|_| a == b && self.dialect.is_none() && self.cell_of(a).is_none() && self.analysis.html_block_at(a.line).is_none()) {
            Some(table) => {
                self.put_block(&table, cx);
                true
            }
            None => false,
        }
    }

    /// An address pasted on words selected is their link.
    pub(super) fn link_pasted(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        !self.plain && self.link_to(text, cx)
    }

    /// The words selected made a link to the address `text` is, where it is one
    /// and they can be.
    pub fn link_to(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let (a, b) = self.sel.range();
        let Some(url) = address(text).filter(|_| a != b && a.line == b.line && self.code_line(a.line).is_none() && !self.in_link(a, b)) else { return false };
        let Some(link) = linked(&self.doc.slice(a, b), url, self.dialect) else { return false };
        self.doc.end_step();
        self.insert(&link, cx);
        self.doc.end_step();
        true
    }

    /// Whether any of what is from `a` to `b` is a link's already.
    fn in_link(&self, a: Pos, b: Pos) -> bool {
        use super::super::markdown::SpanKind;
        let (from, to) = (self.doc.offset_of(a), self.doc.offset_of(b));
        self.analysis.spans.iter().any(|s| matches!(s.kind, SpanKind::Link(_) | SpanKind::Image(_)) && s.range.start < to && from < s.range.end)
    }

    // -- lines --------------------------------------------------------------

    /// A command of lines (`sublime.rs`) on the text as it reads, one step of
    /// undo.
    pub fn lines_do(&mut self, make: impl FnOnce(&str, Range<usize>) -> Option<Edit>, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let text = self.doc.text();
        if let Some(edit) = make(&text, self.selection_bytes()) {
            self.put_edit(edit, cx);
        }
    }

    fn put_edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        if self.many.among {
            self.asks(vec![(edit.range, edit.with)], Some((edit.select, self.sel.head < self.sel.anchor)));
            return;
        }
        let before = self.sel;
        let (from, to) = (self.doc.pos_of(edit.range.start), self.doc.pos_of(edit.range.end));
        self.doc.end_step();
        self.doc.replace_many(vec![(from, to, edit.with)], before, before);
        self.sel = Sel { anchor: self.doc.pos_of(edit.select.start), head: self.doc.pos_of(edit.select.end) };
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        self.doc.end_step();
    }

    /// What is selected, or what the caret is in, up or down past the block
    /// beside it; in a table, the row.
    pub fn move_block(&mut self, up: bool, cx: &mut Context<Self>) {
        if self.locked() || self.row_do(if up { "row-up" } else { "row-down" }, cx) {
            return;
        }
        let (a, b) = self.sel.range();
        // A notebook's code goes by its lines, and past its first or its last
        // the whole cell does, with what it printed.
        let whole = self.notebook.is_some() && self.analysis.code_block_at(a.line).is_some_and(|c| b.line <= c.last && (a.line <= c.first + 1 && up || b.line + 1 >= c.last && !up));
        if whole {
            if let Some((text, line)) = file_core::notebook::moved(&self.doc.text(), a.line, up) {
                let whole = 0..self.doc.offset_of(self.doc.end());
                let at = text.split_inclusive('\n').take(line).map(str::len).sum::<usize>() + a.col;
                self.put_edit(Edit { range: whole, with: text, select: at..at }, cx);
            }
            return;
        }
        if let Some(edit) = traded(&self.doc, &self.analysis, a..b, up) {
            self.put_edit(edit, cx);
        }
    }

    pub fn duplicate_line(&mut self, cx: &mut Context<Self>) {
        if !self.row_do("row-duplicate", cx) {
            self.lines_do(|t, s| Some(sublime::duplicate(t, s)), cx);
        }
    }

    pub fn delete_line(&mut self, cx: &mut Context<Self>) {
        if !self.row_do("row-delete", cx) {
            self.lines_do(sublime::delete_line, cx);
        }
    }

    /// The same of the row the caret is in: whether it is in one.
    fn row_do(&mut self, what: &str, cx: &mut Context<Self>) -> bool {
        let Some(cell) = self.cell_of(self.sel.head).filter(|_| self.in_cell()) else { return false };
        // A table is one thing: a caret of several leaves its rows alone.
        if self.many.among {
            return true;
        }
        let rows = self.table_facts(cell).map_or(0, |f| f.rows);
        let CellAt { row, .. } = cell;
        // The head has its place, and nothing goes over it.
        let may = match what {
            "row-up" => row > 1,
            "row-down" => row > 0 && row + 1 < rows,
            "row-delete" => row > 0,
            _ => true,
        };
        if may && !self.locked() {
            self.table_do(what, cell, cx);
        }
        true
    }

    // -- the selection carried ----------------------------------------------

    /// A press on what is selected takes hold of it. False anywhere else.
    pub(super) fn take_up(&mut self, x: f32, y: f32, at: Point<Pixels>) -> bool {
        if self.sel.is_caret() || self.is_many() || self.locked() || !self.on_selection(x, y) {
            return false;
        }
        self.carry = Some(Carry { from: at, to: None });
        true
    }

    /// Whether a point is on words that are selected.
    pub(super) fn on_selection(&self, x: f32, y: f32) -> bool {
        let cache = self.cache.borrow();
        let Some(p) = self.pos_at(x, y, &cache) else { return false };
        let (a, b) = self.sel.range();
        // On the letters, and not in the room past the line's last one.
        let end = self.caret_at(Pos::new(p.line, self.doc.line(p.line).len()));
        a != b && a <= p && p <= b && end.is_some_and(|e| x <= e.x + 4. || y < e.y) && self.caret_at(p).is_some_and(|c| p != a || x >= c.x - 4.)
    }

    /// Where what is held would go, as the pointer moves.
    pub(super) fn carry_to(&mut self, p: Pos, cx: &mut Context<Self>) {
        let to = self.settled(p, false);
        if let Some(carry) = self.carry.as_mut().filter(|c| c.to != Some(to)) {
            carry.to = Some(to);
            cx.notify();
        }
    }

    /// Let go: the words where the pointer is, a copy of them with `copy`; a
    /// press that went nowhere puts the caret there. Whether anything was held.
    pub(super) fn put_carried(&mut self, at: Point<Pixels>, copy: bool, cx: &mut Context<Self>) -> bool {
        let Some(carry) = self.carry.take() else { return false };
        cx.notify();
        let Some(to) = carry.to else {
            let (x, y) = (f32::from(at.x - self.origin.x), f32::from(at.y - self.origin.y));
            let place = self.pos_at(x, y, &self.cache.borrow());
            if let Some(p) = place.map(|p| self.past_marker(p)) {
                self.sel = Sel::caret(p);
                self.preferred_x = None;
                self.kick_blink(cx);
            }
            return true;
        };
        let (a, b) = self.sel.range();
        let words = self.doc.slice(a, b);
        // A cell holds one line, and no more than its own column's.
        if self.cell_of(to).is_some() && words.contains(['\n', '|']) {
            return true;
        }
        let (from, put) = (self.doc.offset_of(a)..self.doc.offset_of(b), self.doc.offset_of(to));
        let Some(now) = carried(from, put, copy) else { return true };
        let mut changes = vec![(to, to, words)];
        if !copy {
            changes.push((a, b, String::new()));
        }
        let before = self.sel;
        self.doc.end_step();
        self.doc.replace_many(changes, before, before);
        self.sel = Sel { anchor: self.doc.pos_of(now.start), head: self.doc.pos_of(now.end) };
        self.doc.end_with(self.sel);
        self.after_edit(cx);
        self.doc.end_step();
        true
    }

    /// Whether ↩, ⇥ or ⇧⇥ at the caret is a list's or a quote's, for the text
    /// as it is written, whose editor knows of neither;
    /// `lists` for a list's alone.
    pub fn in_item(&self, lists: bool) -> bool {
        self.selections_bytes().into_iter().any(|(sel, _)| self.item_at(sel, lists))
    }

    fn item_at(&self, sel: Range<usize>, lists: bool) -> bool {
        let (a, b) = (self.doc.pos_of(sel.start), self.doc.pos_of(sel.end));
        let lines = a.line..if b.col == 0 && b.line > a.line { b.line } else { b.line + 1 };
        if self.cell_of(a).is_some_and(|cell| self.cell_of(b) == Some(cell)) || self.code_line(lines.start).is_some() {
            return false;
        }
        lines.into_iter().any(|l| {
            let text = self.doc.line(l);
            let quote = quote_line(text);
            quote.is_some_and(|_| self.dialect.is_none() && !lists) || list_line(&text[quote.map_or(0, |(_, at)| at)..]).is_some() && self.analysis.lines.get(l).is_some_and(|i| i.list.is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::markdown::analyze;
    use super::*;

    #[test]
    fn a_sheets_cells_are_a_table() {
        assert_eq!(table_of("a\tb\n1\tx|y\n").unwrap(), "| a | b |\n| --- | --- |\n| 1 | x\\|y |");
        // One line, words with no tab, code set in by tabs, unlike rows.
        for no in ["a\tb", "a\nb", "\tx\n\ty", "a\tb\nc"] {
            assert!(table_of(no).is_none(), "{no}");
        }
    }

    #[test]
    fn an_address_on_words_is_their_link() {
        assert_eq!(address(" https://x.org/a?b=1 \n"), Some("https://x.org/a?b=1"));
        assert!(address("see https://x.org").is_none() && address("https://").is_none());
        let link = |words, url| linked(words, url, None);
        assert_eq!(link("the page", "https://x.org").unwrap(), "[the page](https://x.org)");
        assert_eq!(link("page", "https://x.org/a_(b)").unwrap(), "[page](<https://x.org/a_(b)>)");
        assert_eq!(linked("page", "https://x.org", Some(Dialect::Typst)).unwrap(), "#link(\"https://x.org\")[page]");
        assert_eq!(linked("page", "https://x.org/#a", Some(Dialect::Latex)).unwrap(), "\\href{https://x.org/\\#a}{page}");
        // An address in the place of another is a paste.
        assert!(link("https://y.org", "https://x.org").is_none() && link("[a](b)", "https://x.org").is_none());
    }

    #[test]
    fn what_is_carried_lands_where_the_pointer_is() {
        assert_eq!(carried(2..5, 8, false), Some(5..8));
        assert_eq!(carried(2..5, 8, true), Some(8..11));
        assert_eq!(carried(4..6, 1, false), Some(1..3));
        assert!(carried(2..5, 5, false).is_none() && carried(2..5, 3, true).is_none());
    }

    /// The text after its line `line` went up or down, the caret as a bar.
    fn moved(text: &str, line: usize, up: bool) -> String {
        let (doc, a) = (Doc::from_text(text), analyze(text));
        let at = Pos::new(line, 1);
        let Some(e) = traded(&doc, &a, at..at, up) else { return "still".into() };
        let mut out = text.to_string();
        out.replace_range(e.range, &e.with);
        out.insert(e.select.start, '|');
        out
    }

    #[test]
    fn an_environment_is_one_block() {
        let text = "\\begin{document}\nOne.\n\n\\begin{figure}\n\\begin{center}\nx\n\n\\end{center}\n\\end{figure}\n\\end{document}";
        let doc = Doc::from_text(text);
        assert_eq!(environment(&doc, 5), Some(3..9));
        assert_eq!(environment(&doc, 3), Some(3..9));
        assert_eq!(environment(&doc, 1), None);
        assert_eq!(environment(&doc, 9), None);
        assert_eq!(moved(text, 1, false), "\\begin{document}\n\\begin{figure}\n\\begin{center}\nx\n\n\\end{center}\n\\end{figure}\n\nO|ne.\n\\end{document}");
    }

    #[test]
    fn a_block_goes_past_the_one_beside_it() {
        // Paragraphs keep the empty line between them; a line of one written
        // over several goes past its neighbor.
        assert_eq!(moved("one\n\ntwo\nmore\n\nend\n", 0, false), "two\nmore\n\no|ne\n\nend\n");
        assert_eq!(moved("one\n\ntwo\nmore\n", 3, true), "one\n\nm|ore\ntwo\n");
        assert_eq!(moved("one\n\ntwo\n", 2, true), "t|wo\n\none\n");
        assert_eq!(moved("one\n", 0, true), "still");
        // An item with what is under it, past one of its own level.
        assert_eq!(moved("- a\n    - b\n- c\n", 0, false), "- c\n-| a\n    - b\n");
        assert_eq!(moved("- a\n    - b\n- c\n", 2, true), "-| c\n- a\n    - b\n");
        // Numbers stay in order, whichever item has them.
        assert_eq!(moved("9. a\n10. b\n", 0, false), "9. b\n1|0. a\n");
        // The last item under another stays under it.
        assert_eq!(moved("- a\n    - b\n- c\n", 1, false), "still");
        // A paragraph passes a list whole.
        assert_eq!(moved("one\n\n- a\n- b\n\nend\n", 0, false), "- a\n- b\n\no|ne\n\nend\n");
        // A line of code within its fences.
        assert_eq!(moved("```\nab\ncd\n```\n", 1, false), "```\ncd\na|b\n```\n");
        assert_eq!(moved("```\nab\ncd\n```\n", 2, false), "still");
        assert_eq!(moved("```\nab\ncd\n```\n", 1, true), "still");
    }
}
