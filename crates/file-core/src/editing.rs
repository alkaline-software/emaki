//! What a code editor does for a language beyond coloring it: one step of indent, where the line Enter starts begins, the pairs an open closes and goes around a selection, a comment put on and taken off, and the text put in its formatter's form when it is saved. Every language the grammars know has it, from the table `editing/langs.rs` the standards write (`docs/grammars.md`, Editing).
//!
//! - Where a new line starts is read from the language's indent query over the tree the editor already has, where the text around the caret parses, and from the words of the line where it does not or the language has no query: a keystroke never waits on a parser.
//! - A formatter is a program, run with the text on its standard input and a time limit. A file is saved as typed when the program is not on the machine or fails, and the reason is given.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tree_sitter::{Language, Node, Query, QueryCursor, QueryPredicateArg, StreamingIterator, Tree};

mod langs;

pub use langs::HELIX;

/// A language's editing as Helix names it: its key (the grammars' key), one step of indent and the columns a tab is, the marks a line comment starts with and the pairs a block comment is between, the pairs an open closes, the formatter Helix names (a program and its arguments), and its indent query (empty where it has none).
pub struct Lang {
    pub key: &'static str,
    pub unit: Option<&'static str>,
    pub tab_width: usize,
    pub comments: &'static [&'static str],
    pub blocks: &'static [(&'static str, &'static str)],
    pub pairs: &'static [(char, char)],
    pub formatter: Option<(&'static str, &'static [&'static str])>,
    pub indents: &'static str,
}

/// The pairs of a language Helix names none for, and of a key that is no language.
const HELIX_PAIRS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"'), ('`', '`')];

/// Languages of prose, where a quote is mostly an apostrophe and a backtick starts a fence: an open of these closes no quote, and a selection takes their marks of emphasis around it too.
const PROSE: &[&str] = &["markdown", "markdown-rustdoc", "quarto", "rmarkdown", "djot", "rst", "org", "markdoc", "typst", "latex", "mail", "git-commit", "gemini", "jjdescription", "todotxt"];

/// The language a key names.
pub fn lang(key: &str) -> Option<&'static Lang> {
    langs::LANGS.iter().find(|l| l.key == key)
}

// One step of indent.

/// One step of indent for a file: the file's own when it has one (a tab when more of its lines start with one than with spaces, else the fewest spaces past one any line starts with), else the language's, else a tab, Helix's default.
pub fn unit(key: &str, text: &str) -> String {
    let (mut tabs, mut spaced, mut least) = (0usize, 0usize, usize::MAX);
    for line in text.lines().take(2000) {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
        } else {
            let n = line.len() - line.trim_start_matches(' ').len();
            // One space is an alignment or a comment's, never a step.
            if (2..=8).contains(&n) {
                spaced += 1;
                least = least.min(n);
            }
        }
    }
    if tabs > spaced {
        return "\t".into();
    }
    if spaced > 0 {
        return " ".repeat(least);
    }
    lang(key).and_then(|l| l.unit).unwrap_or("\t").into()
}

fn tab_width(key: &str) -> usize {
    lang(key).map_or(4, |l| l.tab_width.max(1))
}

/// The columns a run of indent takes.
fn columns(indent: &str, tab: usize) -> usize {
    indent.chars().fold(0, |n, c| if c == '\t' { n + tab - n % tab } else { n + 1 })
}

fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

// Enter.

/// What Enter puts after the caret: the new line's indent, and, where the caret was between an open and its close, the indent of the line the close is moved down to (the new line is then a step deeper than it).
#[derive(Debug, PartialEq, Eq)]
pub struct Enter {
    pub indent: String,
    pub close: Option<String>,
}

/// What Enter at byte `at` of `text` starts. `tree` is the editor's tree of `text` as it is, with the language's compiled indent query, when it has both; `unit` is one step of indent (`unit`).
pub fn enter(key: &str, text: &str, at: usize, tree: Option<(&Tree, &IndentQuery)>, unit: &str) -> Enter {
    let at = at.min(text.len());
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..at];
    let after = &text[at..text[at..].find('\n').map_or(text.len(), |i| at + i)];
    let prev = before.trim_end().chars().last();
    let next = after.trim_start().chars().next();
    let between = matches!((prev, next), (Some(o), Some(c)) if o != c && pairs(key).contains(&(o, c)));
    let by_tree = tree.and_then(|(tree, query)| query.indent(tree, text, at, unit, tab_width(key)));
    match (by_tree, between) {
        (Some(close), true) => Enter { indent: format!("{close}{unit}"), close: Some(close) },
        (Some(indent), false) => Enter { indent, close: None },
        (None, true) => {
            let base = leading(before).to_string();
            Enter { indent: format!("{base}{unit}"), close: Some(base) }
        }
        (None, false) => {
            let above = text[..line_start].lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
            Enter { indent: by_words(key, before, above, unit), close: None }
        }
    }
}

/// The indent of the line Enter starts, by the words of the line alone: the caret is at the end of `before` (its line up to the caret), `above` is the last line with words over it. A step deeper after an open bracket, and after a `:` in the languages whose blocks it opens; a step back after a line that ends a block in those; R's line left open by an operator goes on a step in.
pub fn by_words(key: &str, before: &str, above: &str, unit: &str) -> String {
    let base = leading(before).to_string();
    let code = code_of(key, before);
    let deeper = || format!("{base}{unit}");
    if code.is_empty() {
        return base;
    }
    if code.chars().last().is_some_and(|c| pairs(key).iter().any(|&(o, cl)| o == c && o != cl)) {
        return deeper();
    }
    match key {
        "python" | "mojo" | "starlark" | "gdscript" | "nim" | "snakemake" => {
            if code.ends_with(':') {
                return deeper();
            }
            let first = code.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
            if matches!(first, "return" | "pass" | "break" | "continue" | "raise") {
                return base.strip_suffix(unit).unwrap_or(&base).to_string();
            }
        }
        "yaml" if code.ends_with(':') => return deeper(),
        "r" | "rmarkdown" | "quarto" if continues(code) => return if continues(code_of(key, above)) { base } else { deeper() },
        _ => {}
    }
    base
}

/// Whether a line of R is left open at its end by an operator (`%>%` and its kind end in `%`).
fn continues(code: &str) -> bool {
    ["|>", "<-", "+", "-", "*", "/", "=", ",", "&", "|", "~"].iter().any(|op| code.ends_with(op)) || code.ends_with('%')
}

/// A line without its indent and a comment at its end, when the line has no quote before the comment to hide it in.
fn code_of<'a>(key: &str, line: &'a str) -> &'a str {
    let line = line.trim();
    let marks = lang(key).map_or(&[][..], |l| l.comments);
    let cut = marks.iter().filter_map(|m| line.find(m)).min();
    match cut {
        Some(at) if !line[..at].contains(['"', '\'', '`']) => line[..at].trim_end(),
        _ => line,
    }
}

/// A language's indent query, compiled for its grammar: the captures and the rules Helix's indent queries are written in (`@indent`, `@outdent` and their `.always`, `@align` with `@anchor`, `@extend` and `@extend.prevent-once`; the scopes `tail` and `all`; `#not-kind-eq?`, `#same-line?`, `#one-line?` and their negations), read as Helix's guide to them says.
pub struct IndentQuery {
    query: Query,
    scopes: Vec<Option<Scope>>,
    checks: Vec<Vec<Check>>,
    caps: [Option<u32>; 8],
}

#[derive(Clone, Copy)]
enum Scope {
    All,
    Tail,
}

enum Check {
    NotKind(u32, String),
    SameLine(u32, u32, bool),
    OneLine(u32, bool),
}

const CAPS: [&str; 8] = ["indent", "indent.always", "outdent", "outdent.always", "align", "anchor", "extend", "extend.prevent-once"];
const INDENT: usize = 0;
const INDENT_ALWAYS: usize = 1;
const OUTDENT: usize = 2;
const OUTDENT_ALWAYS: usize = 3;
const ALIGN: usize = 4;
const ANCHOR: usize = 5;
const EXTEND: usize = 6;
const PREVENT: usize = 7;

/// What one capture adds to a line.
#[derive(Clone)]
enum Add {
    Indent,
    IndentAlways,
    Outdent,
    OutdentAlways,
    Align(String),
}

/// The indent a line gets, or the indents of several lines added up.
#[derive(Clone, Default, PartialEq)]
struct Levels {
    indent: usize,
    indent_always: usize,
    outdent: usize,
    outdent_always: usize,
    align: Option<String>,
}

impl Levels {
    /// One capture more on the same line: indents on one line count once, unless one is `.always`.
    fn add(&mut self, add: Add) {
        match add {
            Add::Indent if self.indent_always == 0 => self.indent = 1,
            Add::IndentAlways => {
                self.indent_always += 1;
                self.indent = 0;
            }
            Add::Outdent if self.outdent_always == 0 => self.outdent = 1,
            Add::OutdentAlways => {
                self.outdent_always += 1;
                self.outdent = 0;
            }
            Add::Align(to) if self.align.is_none() => self.align = Some(to),
            _ => {}
        }
    }

    /// The next line out added on: an alignment holds for everything outside it.
    fn add_line(&mut self, line: Levels) {
        if self.align.is_some() {
            return;
        }
        if line.align.is_some() {
            self.align = line.align;
            return;
        }
        self.indent += line.indent;
        self.indent_always += line.indent_always;
        self.outdent += line.outdent;
        self.outdent_always += line.outdent_always;
    }

    fn net(&self) -> isize {
        (self.indent + self.indent_always) as isize - (self.outdent + self.outdent_always) as isize
    }
}

/// `base` a number of steps deeper, or shallower when `steps` is below zero.
fn stepped(base: &str, steps: isize, unit: &str, tab: usize) -> String {
    if steps >= 0 {
        return format!("{base}{}", unit.repeat(steps as usize));
    }
    let want = columns(base, tab).saturating_sub(steps.unsigned_abs() * columns(unit, tab));
    let mut out = String::new();
    for c in base.chars() {
        if columns(&format!("{out}{c}"), tab) > want {
            break;
        }
        out.push(c);
    }
    out
}

/// `source` compiled for `language`, each pattern that names what the grammar does not have taken out until the rest compiles: the one element of an alternation (`[..]`) where it is one, else the whole pattern at the top that holds it.
fn compile_leaving_out(language: &Language, source: &str) -> Result<Query, String> {
    use tree_sitter::QueryErrorKind;
    let mut text = source.to_string();
    for _ in 0..256 {
        match Query::new(language, &text) {
            Ok(query) => return Ok(query),
            Err(e) if matches!(e.kind, QueryErrorKind::NodeType | QueryErrorKind::Field | QueryErrorKind::Structure) => {
                let Some(cut) = pattern_at(&text, e.offset) else { return Err(e.to_string()) };
                text.replace_range(cut, "");
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("the query names too much its grammar does not have".into())
}

/// The span of the pattern that holds byte `at` of a query: the token in quotes there or the parenthesized element around it, with the captures after it, when an alternation's `[` holds it, else the whole top-level pattern with its captures.
fn pattern_at(text: &str, mut at: usize) -> Option<std::ops::Range<usize>> {
    // The brackets open at `at`, strings and comments read past; `at` inside a token in quotes is moved to its first quote.
    let bytes = text.as_bytes();
    let mut opens: Vec<(usize, u8)> = Vec::new();
    let mut i = 0;
    let mut held: Option<Vec<(usize, u8)>> = None;
    while i < bytes.len() {
        if i == at {
            held = Some(opens.clone());
        }
        match bytes[i] {
            b';' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if (start..=i).contains(&at) {
                    at = start;
                    held = Some(opens.clone());
                }
            }
            b'(' | b'[' => opens.push((i, bytes[i])),
            b')' | b']' => {
                opens.pop();
            }
            _ => {}
        }
        i += 1;
    }
    let opens = held?;
    let close_of = |start: usize| -> Option<usize> {
        let mut depth = 0i32;
        let mut j = start;
        while j < bytes.len() {
            match bytes[j] {
                b';' => {
                    while j < bytes.len() && bytes[j] != b'\n' {
                        j += 1;
                    }
                    continue;
                }
                b'"' => {
                    j += 1;
                    while j < bytes.len() && bytes[j] != b'"' {
                        j += if bytes[j] == b'\\' { 2 } else { 1 };
                    }
                }
                b'(' | b'[' => depth += 1,
                b')' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j + 1);
                    }
                }
                _ => {}
            }
            j += 1;
        }
        None
    };
    // What follows a pattern and is its: quantifiers and captures.
    let tail = |mut end: usize| -> usize {
        loop {
            let rest = &text[end..];
            let ws = rest.len() - rest.trim_start().len();
            let after = &rest[ws..];
            if after.starts_with(['?', '*', '+']) {
                end += ws + 1;
            } else if let Some(cap) = after.strip_prefix('@') {
                let name = cap.find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))).unwrap_or(cap.len());
                end += ws + 1 + name;
            } else {
                return end;
            }
        }
    };
    // A token in quotes the grammar does not have, in an alternation: that token alone.
    if bytes.get(at) == Some(&b'"') && opens.last().is_some_and(|o| o.1 == b'[') {
        let len = text[at + 1..].find('"').map(|i| i + 2)?;
        return Some(at..tail(at + len));
    }
    // The innermost parenthesized element whose parent is an alternation.
    for k in (0..opens.len()).rev() {
        let (start, kind) = opens[k];
        if kind == b'(' && k > 0 && opens[k - 1].1 == b'[' {
            return Some(start..tail(close_of(start)?));
        }
    }
    let (start, _) = *opens.first()?;
    Some(start..tail(close_of(start)?))
}

impl IndentQuery {
    /// A language's indent query (`Lang::indents`) compiled for its grammar. A pattern that names a node or a field the grammar does not have is left out and the rest kept: a grammar a product carries from its crate is often of another commit than the one Helix wrote the query for. An error says what in the query cannot be read at all.
    pub fn new(language: &Language, source: &str) -> Result<Self, String> {
        let query = compile_leaving_out(language, source)?;
        let mut scopes = Vec::new();
        let mut checks = Vec::new();
        for i in 0..query.pattern_count() {
            scopes.push(query.property_settings(i).iter().find(|p| &*p.key == "scope").and_then(|p| match p.value.as_deref() {
                Some("all") => Some(Scope::All),
                Some("tail") => Some(Scope::Tail),
                _ => None,
            }));
            let mut these = Vec::new();
            for p in query.general_predicates(i) {
                let cap = |n: usize| match p.args.get(n) {
                    Some(QueryPredicateArg::Capture(c)) => Some(*c),
                    _ => None,
                };
                let word = |n: usize| match p.args.get(n) {
                    Some(QueryPredicateArg::String(s)) => Some(s.to_string()),
                    _ => None,
                };
                let check = match &*p.operator {
                    "not-kind-eq?" => cap(0).zip(word(1)).map(|(c, w)| Check::NotKind(c, w)),
                    "same-line?" | "not-same-line?" => cap(0).zip(cap(1)).map(|(a, b)| Check::SameLine(a, b, &*p.operator == "not-same-line?")),
                    "one-line?" | "not-one-line?" => cap(0).map(|c| Check::OneLine(c, &*p.operator == "not-one-line?")),
                    _ => None,
                };
                these.extend(check);
            }
            checks.push(these);
        }
        let caps = CAPS.map(|name| query.capture_index_for_name(name));
        Ok(Self { query, scopes, checks, caps })
    }

    /// The indent of the line Enter at `at` starts, by the tree, or nothing where the text around the caret does not parse. Taken against the indent the tree gives one of the four lines with words above it and that line's own, so a file indented its own way, or a query that misses a case, is followed (Helix's `hybrid`).
    fn indent(&self, tree: &Tree, text: &str, at: usize, unit: &str, tab: usize) -> Option<String> {
        // A tree of a longer text is of another text: the words, then.
        let root = tree.root_node();
        if root.end_byte() > text.len() || !text.is_char_boundary(at) {
            return None;
        }
        let node = root.descendant_for_byte_range(at.saturating_sub(1), at)?;
        let mut up = Some(node);
        while let Some(n) = up {
            if n.is_error() || n.is_missing() {
                return None;
            }
            up = n.parent();
        }
        let line = text.as_bytes()[..at].iter().filter(|&&b| b == b'\n').count();
        let new = self.levels(tree, text, line, at, true, unit, tab)?;
        let mut tried = 0;
        let mut end = at;
        let mut row = line;
        loop {
            let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
            let this = &text[start..text[start..].find('\n').map_or(text.len(), |i| start + i)];
            let ws = leading(this);
            if ws.len() < this.len() {
                if let Some(old) = self.levels(tree, text, row, start + ws.len(), false, unit, tab) {
                    if old.align == new.align {
                        return Some(stepped(ws, new.net() - old.net(), unit, tab));
                    }
                }
                tried += 1;
            }
            if tried == 4 || start == 0 {
                break;
            }
            end = start - 1;
            row -= 1;
        }
        let align = new.align.clone().unwrap_or_default();
        Some(stepped(&align, new.net().max(0), unit, tab))
    }

    /// The levels the tree gives the line at byte `pos`, which is on line `line`; with `new_line`, the line Enter at `pos` would start.
    #[allow(clippy::too_many_arguments)]
    fn levels(&self, tree: &Tree, text: &str, line: usize, pos: usize, new_line: bool, unit: &str, tab: usize) -> Option<Levels> {
        let nl = new_line.then_some(pos);
        let start_line = |n: &Node| n.start_position().row + usize::from(nl.is_some_and(|p| n.start_byte() >= p));
        let end_line = |n: &Node| n.end_position().row + usize::from(nl.is_some_and(|p| n.end_byte() > p));
        let mut node = tree.root_node().descendant_for_byte_range(pos, pos)?;

        // The deepest node that ends before the caret, which an `@extend` may stretch over it.
        let mut deepest = None;
        let mut walk = node.walk();
        for child in node.children(&mut walk) {
            if child.end_byte() <= pos {
                deepest = Some(child);
            }
        }
        let deepest = deepest.map(|mut n| {
            while n.child_count() > 0 {
                n = n.child(n.child_count() as u32 - 1).unwrap_or(n);
            }
            n
        });
        let range = deepest.map_or(pos..pos + 1, |d| d.end_byte().saturating_sub(1)..pos + 1);

        let mut adds: std::collections::HashMap<usize, Vec<(Add, Scope)>> = Default::default();
        let mut extends: std::collections::HashMap<usize, Vec<bool>> = Default::default();
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(range);
        let mut matches = cursor.matches(&self.query, tree.root_node(), text.as_bytes());
        while let Some(m) = matches.next() {
            let first = |c: u32| m.captures.iter().find(|x| x.index == c).map(|x| x.node);
            let holds = self.checks[m.pattern_index].iter().all(|check| match check {
                Check::NotKind(c, kind) => first(*c).is_none_or(|n| n.kind() != kind),
                Check::SameLine(a, b, not) => first(*a).zip(first(*b)).is_some_and(|(a, b)| (start_line(&a) == start_line(&b)) != *not),
                Check::OneLine(c, not) => first(*c).is_some_and(|n| (start_line(&n) == end_line(&n)) != *not),
            });
            if !holds {
                continue;
            }
            let anchor = self.caps[ANCHOR].and_then(first);
            for cap in m.captures {
                let which = self.caps.iter().position(|c| *c == Some(cap.index));
                let add = match which {
                    Some(INDENT) => Add::Indent,
                    Some(INDENT_ALWAYS) => Add::IndentAlways,
                    Some(OUTDENT) => Add::Outdent,
                    Some(OUTDENT_ALWAYS) => Add::OutdentAlways,
                    Some(ALIGN) => {
                        let Some(a) = anchor else { continue };
                        let from = a.start_byte() - a.start_position().column;
                        Add::Align(text.get(from..a.start_byte()).unwrap_or("").chars().map(|c| if c == '\t' { '\t' } else { ' ' }).collect())
                    }
                    Some(EXTEND) | Some(PREVENT) => {
                        extends.entry(cap.node.id()).or_default().push(which == Some(EXTEND));
                        continue;
                    }
                    _ => continue,
                };
                let scope = self.scopes[m.pattern_index].unwrap_or(match add {
                    Add::Indent | Add::IndentAlways => Scope::Tail,
                    _ => Scope::All,
                });
                adds.entry(cap.node.id()).or_default().push((add, scope));
            }
        }

        // An `@extend` node takes in the caret's line when the line is its last or is indented past the node's first.
        if let Some(mut d) = deepest {
            let step = columns(unit, tab).max(1);
            let line_start = text[..pos].rfind('\n').map_or(0, |i| i + 1);
            let caret_level = columns(leading(&text[line_start..]), tab) / step;
            let mut stop = false;
            while d != node {
                let (mut extend, mut captured) = (false, false);
                for &is_extend in extends.get(&d.id()).map_or(&[][..], |v| v) {
                    if !is_extend {
                        stop = true;
                        continue;
                    }
                    captured = true;
                    let from = d.start_byte() - d.start_position().column;
                    if d.end_position().row == line || columns(leading(text.get(from..).unwrap_or("")), tab) / step < caret_level {
                        extend = true;
                    }
                }
                if captured && stop {
                    stop = false;
                } else if extend && !stop {
                    node = d;
                    break;
                }
                match d.parent() {
                    Some(p) => d = p,
                    None => break,
                }
            }
        }

        // Up the tree from that node, each node's captures counted for its own line or the line below it, the lines added up.
        let first_on_line = |n: &Node| {
            let mut from = n.start_byte() - n.start_position().column;
            if let Some(p) = nl {
                if from < p && p <= n.start_byte() {
                    from = p;
                }
            }
            text.get(from..n.start_byte()).is_some_and(|s| s.chars().all(char::is_whitespace))
        };
        let mut total = Levels::default();
        let mut this_line = Levels::default();
        let mut below = Levels::default();
        loop {
            let first = first_on_line(&node);
            for (add, scope) in adds.remove(&node.id()).unwrap_or_default() {
                match scope {
                    Scope::All if first => this_line.add(add),
                    _ => below.add(add),
                }
            }
            let Some(parent) = node.parent() else {
                let row = node.start_position().row;
                if row < line || (new_line && row == line && node.start_byte() < pos) {
                    total.add_line(below);
                }
                total.add_line(this_line);
                break;
            };
            let (row, parent_row) = (start_line(&node), start_line(&parent));
            if row != parent_row {
                if row < line + usize::from(new_line) {
                    total.add_line(std::mem::take(&mut below));
                }
                if row == parent_row + 1 {
                    below = std::mem::take(&mut this_line);
                } else {
                    total.add_line(std::mem::take(&mut this_line));
                    below = Levels::default();
                }
            }
            node = parent;
        }
        Some(total)
    }
}

// Pairs.

/// The pairs an open typed closes: Helix's for the language, less the quotes and the backtick in prose.
pub fn pairs(key: &str) -> Vec<(char, char)> {
    let all = lang(key).map_or(HELIX_PAIRS, |l| l.pairs);
    let prose = PROSE.contains(&key);
    all.iter().copied().filter(|&(o, c)| !(prose && o == c && matches!(o, '\'' | '"' | '`'))).collect()
}

/// The pairs an open typed over a selection puts around it: the language's pairs, the quotes of prose among them, and prose's marks of emphasis.
pub fn surround_pairs(key: &str) -> Vec<(char, char)> {
    let mut all: Vec<(char, char)> = lang(key).map_or(HELIX_PAIRS, |l| l.pairs).to_vec();
    if PROSE.contains(&key) {
        for p in [('\'', '\''), ('"', '"'), ('`', '`'), ('*', '*'), ('_', '_'), ('~', '~')] {
            if !all.contains(&p) {
                all.push(p);
            }
        }
    }
    all
}

/// The pair `ch` typed over a selection goes around it with, if it opens one.
pub fn surround(key: &str, ch: char) -> Option<(char, char)> {
    surround_pairs(key).into_iter().find(|&(o, _)| o == ch)
}

/// What a character typed with no selection does, beside the characters before and after the caret.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    /// It goes in alone.
    Plain,
    /// It goes in with its close after the caret.
    Close(char),
    /// The caret steps over the same character after it, and nothing goes in.
    StepOver,
}

/// What `ch` typed between `prev` and `next` does: a close steps over the same close after the caret; an open closes when no letter or digit follows, and a quote also when none comes before it, so an apostrophe in a word stays one.
pub fn typed(key: &str, ch: char, prev: Option<char>, next: Option<char>) -> Typed {
    let pairs = pairs(key);
    if next == Some(ch) && pairs.iter().any(|&(_, c)| c == ch) {
        return Typed::StepOver;
    }
    let Some(&(open, close)) = pairs.iter().find(|&&(o, _)| o == ch) else { return Typed::Plain };
    let free = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    if free(next) && (open != close || free(prev)) {
        Typed::Close(close)
    } else {
        Typed::Plain
    }
}

/// Whether Backspace between `prev` and `next` takes both: an open and its close with nothing between.
pub fn deletes_pair(key: &str, prev: char, next: char) -> bool {
    pairs(key).contains(&(prev, next))
}

// Comments.

/// The language's line comment, and the pair a block comment is between.
pub fn comment_marks(key: &str) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
    lang(key).map_or((None, None), |l| (l.comments.first().copied(), l.blocks.first().copied()))
}

/// Whole lines with a comment put on, or taken off where every line with words has one: a line comment at the shallowest indent of the lines, or a block comment around them in a language with no line comment. Blank lines are left as they are.
pub fn toggle_comment(key: &str, lines: &str) -> String {
    match comment_marks(key) {
        (Some(mark), _) => {
            let worded: Vec<&str> = lines.lines().filter(|l| !l.trim().is_empty()).collect();
            if worded.is_empty() {
                return lines.to_string();
            }
            let off = worded.iter().all(|l| l.trim_start().starts_with(mark));
            let least = worded.iter().map(|l| leading(l).len()).min().unwrap_or(0);
            let mut out: Vec<String> = Vec::new();
            for l in lines.split('\n') {
                if l.trim().is_empty() {
                    out.push(l.to_string());
                } else if off {
                    let ws = leading(l);
                    let rest = &l[ws.len() + mark.len()..];
                    out.push(format!("{ws}{}", rest.strip_prefix(' ').unwrap_or(rest)));
                } else {
                    out.push(format!("{}{mark} {}", &l[..least], &l[least..]));
                }
            }
            out.join("\n")
        }
        (None, Some((open, close))) => {
            let body = lines.trim_end_matches('\n');
            let tail = &lines[body.len()..];
            let ws = leading(body);
            let inner = body[ws.len()..].trim_end();
            match inner.strip_prefix(open).and_then(|s| s.strip_suffix(close)) {
                Some(s) => format!("{ws}{}{tail}", s.strip_prefix(' ').unwrap_or(s).strip_suffix(' ').unwrap_or(s.strip_prefix(' ').unwrap_or(s))),
                None => format!("{ws}{open} {inner} {close}{tail}"),
            }
        }
        _ => lines.to_string(),
    }
}

// Format on save.

/// A formatter the studio chose: the languages it formats, its name as Settings shows it ("R by Air"), and the program with its arguments, where `{path}` is the file's path. Each reads the text on its standard input and writes the formatted text out.
pub struct Formatter {
    pub langs: &'static [&'static str],
    pub by: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

/// The studio's formatters, each the language's own or the one its people use, at its defaults: what it does to spacing and line breaks is its to decide. A language with none here takes the one Helix names.
pub const FORMATTERS: &[Formatter] = &[
    Formatter { langs: &["r"], by: "Air", program: "air", args: &["format", "--stdin-file-path", "{path}"] },
    Formatter { langs: &["python"], by: "Ruff", program: "ruff", args: &["format", "--stdin-filename", "{path}", "-"] },
    Formatter { langs: &["rust"], by: "rustfmt", program: "rustfmt", args: &["--edition", "2021", "--emit", "stdout"] },
    Formatter { langs: &["go"], by: "gofmt", program: "gofmt", args: &[] },
    Formatter { langs: &["c", "cpp"], by: "clang-format", program: "clang-format", args: &["--assume-filename={path}"] },
    Formatter {
        langs: &["javascript", "jsx", "typescript", "tsx", "json", "jsonc", "json5", "css", "scss", "html", "vue", "graphql", "markdown", "yaml"],
        by: "Prettier",
        program: "prettier",
        args: &["--stdin-filepath", "{path}"],
    },
    Formatter { langs: &["toml"], by: "Taplo", program: "taplo", args: &["fmt", "-"] },
    Formatter { langs: &["bash"], by: "shfmt", program: "shfmt", args: &["--filename", "{path}"] },
    Formatter { langs: &["lua"], by: "StyLua", program: "stylua", args: &["--stdin-filepath", "{path}", "-"] },
];

/// A language's formatter: the studio's, else the one Helix names (by its program's name).
pub fn formatter(key: &str) -> Option<Formatter> {
    if let Some(f) = FORMATTERS.iter().find(|f| f.langs.contains(&key)) {
        return Some(Formatter { langs: f.langs, by: f.by, program: f.program, args: f.args });
    }
    let (program, args) = lang(key)?.formatter?;
    Some(Formatter { langs: &[], by: program, program, args })
}

/// Where a program may be: the path the app was given, and the folders a person's tools are put in, which an app opened from the Finder or the Start menu is not told of.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let home = crate::paths::home();
    for d in [".cargo/bin", ".local/bin", "go/bin", ".bun/bin", ".deno/bin", ".volta/bin", ".npm-global/bin", "Library/pnpm", "AppData/Roaming/npm"] {
        dirs.push(home.join(d));
    }
    for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/local/go/bin", "/opt/local/bin", "/home/linuxbrew/.linuxbrew/bin"] {
        dirs.push(PathBuf::from(d));
    }
    // Node's versions under nvm, each with its own folder of tools.
    if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
    }
    dirs
}

/// A program's file, found where `search_dirs` looks, then the copy the studio fetched (`formatters::here`): the person's own comes first.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ""] } else { &[""] };
    search_dirs().iter().find_map(|dir| suffixes.iter().map(|s| dir.join(format!("{name}{s}"))).find(|p| p.is_file())).or_else(|| crate::formatters::here(name))
}

/// The program a language's formatter is, when this machine does not have it: what a product says once of a language it cannot format here.
pub fn missing(key: &str) -> Option<&'static str> {
    let f = formatter(key)?;
    find_program(f.program).is_none().then_some(f.program)
}

/// What format on save made of a file's text.
#[derive(Debug, PartialEq, Eq)]
pub enum Formatted {
    /// The formatted text, which differs from the text given.
    Changed(String),
    /// The text was in its formatter's form already.
    Same,
    /// The language has no formatter.
    None,
    /// The formatter is a program this machine does not have; the file is saved as typed.
    Missing(&'static str),
    /// The formatter could not format it, with its reason (most often the text does not parse); the file is saved as typed.
    Failed(String),
}

/// How long a formatter may take over one file.
const FORMAT_TIME: Duration = Duration::from_secs(10);

/// `text`, the text of the file at `path` in language `key`, as its formatter writes it. The program runs in the file's folder, where it finds the project's settings. Run off the main thread: it waits on the program.
pub fn format(key: &str, path: &Path, text: &str) -> Formatted {
    let Some(f) = formatter(key) else { return Formatted::None };
    let Some(bin) = find_program(f.program) else { return Formatted::Missing(f.program) };
    let shown = path.to_string_lossy();
    let args: Vec<String> = f.args.iter().map(|a| a.replace("{path}", &shown)).collect();
    let dir = path.parent().filter(|d| d.is_dir());
    match run(&bin, &args, dir, text, FORMAT_TIME) {
        Ok(out) if out == text => Formatted::Same,
        Ok(out) => Formatted::Changed(out),
        Err(why) => Formatted::Failed(if why.is_empty() { format!("{} could not format it", f.program) } else { why }),
    }
}

/// A reason as its first line with words.
fn first_line(why: &str) -> String {
    why.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(160).collect()
}

/// Run a program with `text` on its standard input and answer what it wrote. One that fails says why on its standard error, and the first line of that is the reason. Nothing written for a text with words is a failure too: the file is never saved empty by a formatter.
fn run(bin: &Path, args: &[String], dir: Option<&Path>, text: &str, limit: Duration) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut cmd = crate::process::command(bin);
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or_else(String::new)?;
    let given = text.to_string();
    // Written and read on threads: a program that writes before it has read everything would stand still with its pipe full.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(given.as_bytes());
    });
    let reader = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    };
    let out = reader(Box::new(child.stdout.take().ok_or_else(String::new)?));
    let err = reader(Box::new(child.stderr.take().ok_or_else(String::new)?));
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let _ = writer.join();
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    match status {
        Some(s) if s.success() => match String::from_utf8(out) {
            Ok(t) if !t.trim().is_empty() || text.trim().is_empty() => Ok(t),
            Ok(_) => Err(String::new()),
            Err(_) => Err("it wrote what is not text".into()),
        },
        Some(_) => Err(first_line(&String::from_utf8_lossy(&err))),
        None => Err("its formatter took too long".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(language: Language, text: &str) -> Tree {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&language).unwrap();
        parser.parse(text, None).unwrap()
    }

    /// Enter at the `|` of `marked`, by the tree of the crate's grammar and Helix's query.
    fn enter_in(key: &str, language: Language, marked: &str) -> Enter {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let query = IndentQuery::new(&language, lang(key).unwrap().indents).unwrap();
        let tree = parsed(language, &text);
        enter(key, &text, at, Some((&tree, &query)), &unit(key, &text))
    }

    fn at(indent: &str) -> Enter {
        Enter { indent: indent.into(), close: None }
    }

    #[test]
    fn every_language_is_named_once_with_its_pairs() {
        for (i, l) in langs::LANGS.iter().enumerate() {
            assert!(langs::LANGS[..i].iter().all(|m| m.key != l.key), "{} twice", l.key);
            assert!(l.pairs.iter().all(|&(o, c)| o != '\\' && c != '\\'), "{}", l.key);
        }
        assert_eq!(lang("rust").unwrap().comments[0], "//");
        assert_eq!(lang("python").unwrap().unit, Some("    "));
    }

    #[test]
    fn a_file_keeps_its_own_step_of_indent() {
        assert_eq!(unit("python", "def f():\n  return 1\n"), "  ");
        assert_eq!(unit("python", "x = 1\n"), "    ");
        assert_eq!(unit("rust", "fn f() {\n\tg();\n}\n"), "\t");
        assert_eq!(unit("javascript", "/**\n * a\n */\nf();\n"), "  ");
        assert_eq!(unit("no-such-language", ""), "\t");
    }

    #[test]
    fn the_words_of_a_line_indent_where_there_is_no_tree() {
        assert_eq!(by_words("python", "    if x:  # why", "", "    "), "        ");
        assert_eq!(by_words("python", "        return x", "", "    "), "    ");
        assert_eq!(by_words("rust", "    let v = vec![", "", "    "), "        ");
        assert_eq!(by_words("rust", "    let v = 1; // {", "", "    "), "    ");
        assert_eq!(by_words("yaml", "a:", "", "  "), "  ");
        assert_eq!(by_words("r", "df |>", "", "  "), "  ");
        assert_eq!(by_words("r", "  filter(x) |>", "df |>", "  "), "  ");
        assert_eq!(by_words("markdown", "  - item", "", "  "), "  ");
    }

    #[test]
    fn rust_indents_by_its_query() {
        let rust = || tree_sitter_rust::LANGUAGE.into();
        assert_eq!(enter_in("rust", rust(), "fn main() {\n    let x = 1;|\n}\n"), at("    "));
        assert_eq!(enter_in("rust", rust(), "fn main() {\n    if x {\n        y();|\n    }\n}\n"), at("        "));
        assert_eq!(enter_in("rust", rust(), "fn main() {\n    let v = f(|);\n}\n"), Enter { indent: "        ".into(), close: Some("    ".into()) });
        assert_eq!(enter_in("rust", rust(), "fn main() {|}\n"), Enter { indent: "    ".into(), close: Some("".into()) });
        assert_eq!(enter_in("rust", rust(), "fn main() {\n    g();\n}|\n"), at(""));
    }

    #[test]
    fn a_file_indented_its_own_way_is_followed() {
        let rust = tree_sitter_rust::LANGUAGE.into();
        assert_eq!(enter_in("rust", rust, "fn main() {\n  if x {\n    y();|\n  }\n}\n"), at("    "));
    }

    #[test]
    fn python_indents_by_its_query() {
        let py = || tree_sitter_python::LANGUAGE.into();
        assert_eq!(enter_in("python", py(), "class A:\n    def f(self):\n        x = 1|\n"), at("        "));
        assert_eq!(enter_in("python", py(), "def f(x):\n    if x:\n        return x|\n"), at("    "));
        assert_eq!(enter_in("python", py(), "x = [\n    1,|\n]\n"), at("    "));
        // Arguments go on under the first, which the words of the line cannot see.
        assert_eq!(enter_in("python", py(), "x = foo(a,|\n        b)\n"), at("        "));
    }

    #[test]
    fn javascript_and_yaml_indent_by_their_queries() {
        let js = tree_sitter_javascript::LANGUAGE.into();
        assert_eq!(enter_in("javascript", js, "function f() {\n  if (x) {|}\n}\n"), Enter { indent: "    ".into(), close: Some("  ".into()) });
        let yaml = || tree_sitter_yaml::LANGUAGE.into();
        assert_eq!(enter_in("yaml", yaml(), "a:\n  b: 1|\n"), at("  "));
        // A map in a list item: its next key goes under its first.
        assert_eq!(enter_in("yaml", yaml(), "a:\n  - b: 1|\n"), at("    "));
    }

    #[test]
    fn text_that_does_not_parse_falls_back_to_its_words() {
        let rust = tree_sitter_rust::LANGUAGE.into();
        assert_eq!(enter_in("rust", rust, "fn main() {\n    if x {|\n"), at("        "));
        let py = tree_sitter_python::LANGUAGE.into();
        assert_eq!(enter_in("python", py, "def f(x):|"), at("    "));
        // No tree at all.
        assert_eq!(enter("python", "for x in y:", 11, None, "    "), at("    "));
    }

    #[test]
    fn a_query_keeps_what_its_grammar_has() {
        let rust: Language = tree_sitter_rust::LANGUAGE.into();
        // An element of an alternation, a quoted token and a whole pattern the grammar does not have.
        let source = "[\n  (block)\n  (no_such_node)\n  (arguments)\n] @indent\n\n[\n  \"}\"\n  \"no-such-token\"\n] @outdent\n\n(no_such_parent (block) @indent)\n";
        let query = IndentQuery::new(&rust, source).unwrap();
        assert_eq!(query.query.pattern_count(), 2);
        assert_eq!(enter_in("rust", rust.clone(), "fn main() {\n    let x = 1;|\n}\n"), at("    "));
        // Every language the template's tests carry takes its whole query.
        for (key, language) in [("rust", rust), ("python", tree_sitter_python::LANGUAGE.into()), ("yaml", tree_sitter_yaml::LANGUAGE.into())] {
            let source = lang(key).unwrap().indents;
            assert_eq!(IndentQuery::new(&language, source).unwrap().query.pattern_count(), Query::new(&language, source).unwrap().pattern_count(), "{key}");
        }
    }

    #[test]
    fn a_stale_tree_is_not_read() {
        let rust: Language = tree_sitter_rust::LANGUAGE.into();
        let query = IndentQuery::new(&rust, lang("rust").unwrap().indents).unwrap();
        let tree = parsed(rust, "fn main() {\n    g();\n}\n// a comment longer than the text\n");
        let text = "fn main() {\n    g();";
        assert_eq!(enter("rust", text, 20, Some((&tree, &query)), "    "), at("    "));
    }

    #[test]
    fn an_open_closes_where_nothing_follows_it() {
        assert_eq!(typed("rust", '(', Some('f'), None), Typed::Close(')'));
        assert_eq!(typed("rust", '(', None, Some('x')), Typed::Plain);
        assert_eq!(typed("rust", ')', Some('('), Some(')')), Typed::StepOver);
        assert_eq!(typed("rust", '"', Some(' '), Some(')')), Typed::Close('"'));
        assert_eq!(typed("rust", '"', None, Some('"')), Typed::StepOver);
        assert_eq!(typed("python", '\'', Some('n'), None), Typed::Plain);
        assert_eq!(typed("markdown", '\'', Some(' '), None), Typed::Plain);
        assert_eq!(typed("markdown", '[', Some(' '), None), Typed::Close(']'));
        assert_eq!(typed("rust", 'a', None, None), Typed::Plain);
        assert!(deletes_pair("rust", '{', '}'));
        assert!(!deletes_pair("rust", '{', ')'));
    }

    #[test]
    fn a_selection_is_surrounded_by_the_pair_typed() {
        assert_eq!(surround("rust", '['), Some(('[', ']')));
        assert_eq!(surround("markdown", '*'), Some(('*', '*')));
        assert_eq!(surround("markdown", '"'), Some(('"', '"')));
        assert_eq!(surround("rust", '*'), None);
        assert_eq!(surround("lean", '⟨'), Some(('⟨', '⟩')));
    }

    #[test]
    fn a_comment_goes_on_and_comes_off() {
        let on = toggle_comment("python", "    a = 1\n\n      b = 2");
        assert_eq!(on, "    # a = 1\n\n    #   b = 2");
        assert_eq!(toggle_comment("python", &on), "    a = 1\n\n      b = 2");
        assert_eq!(toggle_comment("rust", "// x\ny"), "// // x\n// y");
        let html = toggle_comment("html", "  <p>hi</p>\n");
        assert_eq!(html, "  <!-- <p>hi</p> -->\n");
        assert_eq!(toggle_comment("html", &html), "  <p>hi</p>\n");
    }

    #[test]
    fn every_listed_language_finds_its_formatter() {
        assert_eq!(formatter("r").unwrap().by, "Air");
        assert_eq!(formatter("cpp").unwrap().program, "clang-format");
        assert_eq!(formatter("zig").unwrap().program, "zig");
        assert!(formatter("markdown-inline").is_none());
        assert_eq!(format("markdown-inline", Path::new("a.md"), "x"), Formatted::None);
        for f in FORMATTERS {
            for key in f.langs {
                assert!(lang(key).is_some(), "{key} is no language");
            }
        }
    }

    #[test]
    fn a_missing_formatter_leaves_the_text() {
        // `fish_indent` is Helix's for fish; a machine without it says so.
        if find_program("fish_indent").is_none() {
            assert_eq!(missing("fish"), Some("fish_indent"));
            assert_eq!(format("fish", Path::new("a.fish"), "echo  hi\n"), Formatted::Missing("fish_indent"));
        }
    }

    #[test]
    fn the_formatters_on_this_machine_format_and_refuse_what_does_not_parse() {
        let dir = tempfile::tempdir().unwrap();
        let cases = [("python", "a.py", "x=1\n", "x = 1\n"), ("rust", "a.rs", "fn main(){}\n", "fn main() {}\n"), ("go", "a.go", "package a\nfunc f(){}\n", "package a\n\nfunc f() {}\n"), ("c", "a.c", "int main(){return 0;}\n", "int main() { return 0; }\n")];
        for (key, name, given, want) in cases {
            if missing(key).is_some() {
                continue;
            }
            let path = dir.path().join(name);
            // rustup's own `rustfmt` is there with no formatter behind it.
            if matches!(format(key, &path, given), Formatted::Failed(why) if why.contains("is not installed for the toolchain")) {
                continue;
            }
            assert_eq!(format(key, &path, given), Formatted::Changed(want.into()), "{key}");
            assert_eq!(format(key, &path, want), Formatted::Same, "{key}");
        }
        if missing("python").is_none() {
            assert!(matches!(format("python", &dir.path().join("a.py"), "def (:\n"), Formatted::Failed(why) if !why.is_empty()));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_formats_from_its_input_and_fails_with_its_reason() {
        // Helix's formatter for todo.txt is `sort`.
        assert_eq!(format("todotxt", Path::new("/tmp/todo.txt"), "b\na\n"), Formatted::Changed("a\nb\n".into()));
        assert_eq!(format("todotxt", Path::new("/tmp/todo.txt"), "a\nb\n"), Formatted::Same);
        let sh = find_program("sh").unwrap();
        let fails = ["-c".to_string(), "cat >/dev/null; echo 'line 3: no parse' >&2; exit 2".to_string()];
        assert_eq!(run(&sh, &fails, None, "x", FORMAT_TIME), Err("line 3: no parse".into()));
        let empty = ["-c".to_string(), "cat >/dev/null".to_string()];
        assert!(run(&sh, &empty, None, "x", FORMAT_TIME).is_err());
        let slow = ["-c".to_string(), "sleep 5".to_string()];
        assert_eq!(run(&sh, &slow, None, "x", Duration::from_millis(200)), Err("its formatter took too long".into()));
    }
}
