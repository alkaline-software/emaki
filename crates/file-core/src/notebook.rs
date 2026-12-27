//! A Jupyter notebook as a text to write in: its cells one under another, a
//! code cell fenced with its language in braces and what it printed on one line
//! under it, by a name; and that text put back in the notebook's own JSON, where
//! a cell nothing was done to keeps its every byte.
//!
//! ```text
//! Words of a markdown cell.
//!
//! <!-- cell -->
//!
//! Another right under it, which has to say it begins.
//!
//! ```{python}
//! 1 + 1
//! ```
//! <!-- output a1f0c0de -->
//! ```

use std::collections::{HashMap, HashSet};
use std::hash::Hasher as _;
use std::ops::Range;
use std::sync::Arc;

use serde_json::Value;

/// What says a markdown cell begins, where another ends right over it.
pub const CELL: &str = "<!-- cell -->";
const OUTPUT: &str = "<!-- output ";

/// The largest notebook written in as it reads: it is read through at each key.
pub const MOST: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Words,
    Code,
    Raw,
}

/// A cell of the text: its lines, its own words, and the name what it printed
/// goes by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: Kind,
    pub source: String,
    pub output: Option<String>,
    pub lines: Range<usize>,
}

/// The cells with something printed, or a number they ran by, as they are
/// written in the notebook, by the name their line in the text has. Kept for as
/// long as the text is, so one taken out and put back has it again.
pub type Kept = HashMap<String, Arc<str>>;

/// The line under a cell's code that stands for what it printed.
pub fn output_line(name: &str) -> String {
    format!("{OUTPUT}{name} -->")
}

/// The name on an output's line.
pub fn output_of(line: &str) -> Option<&str> {
    line.trim().strip_prefix(OUTPUT)?.strip_suffix("-->").map(str::trim)
}

// -- the text -----------------------------------------------------------------

/// The cells of a text.
pub fn cells(text: &str) -> Vec<Cell> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    // The words being gathered, from the line they or their mark begin on.
    let (mut from, mut told) = (0, false);
    let flush = |out: &mut Vec<Cell>, from: usize, to: usize, told: bool| {
        let source = lines[(from + usize::from(told)).min(to)..to].join("\n").trim_matches('\n').to_string();
        if told || !source.trim().is_empty() {
            let blank = |l: &usize| lines[*l].trim().is_empty();
            let (first, last) = ((from..to).find(|l| !blank(l)).unwrap_or(from), (from..to).rev().find(|l| !blank(l)).map_or(to, |l| l + 1));
            out.push(Cell { kind: Kind::Words, source, output: None, lines: first..last });
        }
    };
    let ticks = |line: &str| line.bytes().take_while(|b| *b == b'`').count();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at].trim_end();
        let n = ticks(line);
        let close = |from: usize| (from..lines.len()).find(|l| ticks(lines[*l]) >= n && lines[*l].trim_end().bytes().all(|b| b == b'`'));
        if line == CELL {
            flush(&mut out, from, at, told);
            (from, told) = (at, true);
        } else if n >= 3 && line[n..].starts_with('{') && line.ends_with('}') {
            flush(&mut out, from, at, told);
            let end = close(at + 1).unwrap_or(lines.len());
            let kind = if line[n + 1..].starts_with("raw") { Kind::Raw } else { Kind::Code };
            let output = lines.get(end + 1).and_then(|l| output_of(l)).map(str::to_string);
            let last = (end + 1 + usize::from(output.is_some())).min(lines.len());
            out.push(Cell { kind, source: lines[at + 1..end].join("\n"), output, lines: at..last });
            (from, told, at) = (last, false, last);
            continue;
        } else if n >= 3 {
            // A block of code among the words is theirs, whatever is in it.
            at = close(at + 1).unwrap_or(lines.len());
        } else if output_of(line).is_some() {
            // Its code is gone.
            flush(&mut out, from, at, told);
            (from, told) = (at + 1, false);
        }
        at += 1;
    }
    flush(&mut out, from.min(lines.len()), lines.len(), told);
    out
}

/// Cells as a text.
fn text_of(cells: &[Cell], lang: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut words = false;
    for c in cells {
        match c.kind {
            Kind::Words => {
                let bare = c.source.trim().is_empty();
                match (words || bare, bare) {
                    (true, true) => out.push(CELL.to_string()),
                    (true, false) => out.push(format!("{CELL}\n\n{}", c.source)),
                    _ => out.push(c.source.clone()),
                }
            }
            kind => {
                let fence = crate::files::fence_for(&c.source);
                let name = if kind == Kind::Raw { "raw" } else { lang };
                // An empty one has a line too, to write on.
                let body = format!("{}\n", c.source);
                let printed = c.output.as_ref().map(|o| format!("\n{OUTPUT}{o} -->")).unwrap_or_default();
                out.push(format!("{fence}{{{name}}}\n{body}{fence}{printed}"));
            }
        }
        words = c.kind == Kind::Words;
    }
    out.join("\n\n") + "\n"
}

/// The language of a text's code cells, by the first there is.
fn lang_in(text: &str) -> Option<String> {
    text.lines().filter_map(|l| l.trim_start_matches('`').strip_prefix('{').filter(|_| l.starts_with("```"))).filter_map(|l| l.strip_suffix('}')).find(|l| *l != "raw").map(str::to_string)
}

/// The cell a line is in, past the one over it or under it, with where that line
/// is then. None at either end of the notebook.
pub fn moved(text: &str, line: usize, up: bool) -> Option<(String, usize)> {
    let mut all = cells(text);
    let at = all.iter().position(|c| c.lines.contains(&line))?;
    let to = if up { at.checked_sub(1)? } else { Some(at + 1).filter(|n| *n < all.len())? };
    let down = line - all[at].lines.start - usize::from(all[at].kind == Kind::Words && text.split('\n').nth(all[at].lines.start) == Some(CELL)) * 2;
    all.swap(at, to);
    let out = text_of(&all, &lang_in(text).unwrap_or_else(|| "python".into()));
    let own = cells(&out).get(to).map(|c| c.lines.start + usize::from(c.kind == Kind::Words && out.split('\n').nth(c.lines.start) == Some(CELL)) * 2)?;
    Some((out, own + down))
}

// -- the JSON, by the places of its parts ----------------------------------------

fn space(b: &[u8], mut at: usize) -> usize {
    while b.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// Where the value that begins at `at` ends.
fn end_of(b: &[u8], at: usize) -> Option<usize> {
    let string = |mut i: usize| {
        i += 1;
        // A picture is one string of megabytes: gone over many letters at a time.
        loop {
            i += memchr::memchr2(b'"', b'\\', b.get(i..)?)?;
            match b[i] {
                b'"' => return Some(i + 1),
                _ => i += 2,
            }
        }
    };
    match b.get(at)? {
        b'"' => string(at),
        b'{' | b'[' => {
            let (mut i, mut depth) = (at, 0usize);
            loop {
                match b.get(i)? {
                    b'"' => {
                        i = string(i)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
        _ => Some((at..b.len()).find(|i| matches!(b[*i], b',' | b'}' | b']') || b[*i].is_ascii_whitespace()).unwrap_or(b.len())),
    }
}

/// An object's members by name, or an array's by place (no name), each value's
/// place in the text.
fn parts(json: &str, at: usize) -> Option<Vec<(String, Range<usize>)>> {
    let b = json.as_bytes();
    let close = match b.get(at)? {
        b'{' => b'}',
        b'[' => b']',
        _ => return None,
    };
    let mut out = Vec::new();
    let mut i = space(b, at + 1);
    while *b.get(i)? != close {
        let mut name = String::new();
        if close == b'}' {
            let end = end_of(b, i)?;
            name = serde_json::from_str(json.get(i..end)?).ok()?;
            i = space(b, end);
            (b.get(i) == Some(&b':')).then_some(())?;
            i = space(b, i + 1);
        }
        let end = end_of(b, i)?;
        out.push((name, i..end));
        i = space(b, end);
        if b.get(i) == Some(&b',') {
            i = space(b, i + 1);
        }
    }
    Some(out)
}

/// A cell of the notebook: where it is written, and what of it the text has.
struct Old {
    raw: Range<usize>,
    kind: Kind,
    source: String,
    /// The name of its output's line, where it has one.
    label: Option<String>,
    id: Option<String>,
}

fn joined(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(lines)) => lines.iter().filter_map(|l| l.as_str()).collect(),
        _ => String::new(),
    }
}

/// A cell's words as the text has them.
fn plain(source: &str, kind: Kind) -> String {
    let s = source.replace("\r\n", "\n").replace('\r', "\n");
    match kind {
        Kind::Words => s.trim_matches('\n').to_string(),
        // The line end a cell may close with is the fence's.
        _ => s.strip_suffix('\n').map_or(s.clone(), str::to_string),
    }
}

fn hash_of(of: impl std::hash::Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

fn olds(json: &str) -> Option<(Range<usize>, Vec<Old>)> {
    let list = parts(json, space(json.as_bytes(), 0))?.into_iter().find(|(name, _)| name == "cells")?.1;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, raw) in parts(json, list.start)? {
        // What it printed is gone over and not read: a picture in it is most of a notebook.
        let members = parts(json, raw.start)?;
        let part = |name: &str| members.iter().rfind(|(n, _)| n == name).map(|(_, r)| &json[r.clone()]);
        let kind = match serde_json::from_str::<String>(part("cell_type")?).ok()?.as_str() {
            "markdown" => Kind::Words,
            "code" => Kind::Code,
            _ => Kind::Raw,
        };
        let id = part("id").and_then(|id| serde_json::from_str::<String>(id).ok());
        let printed = part("execution_count").is_some_and(|n| n != "null") || part("outputs").is_some_and(|o| o.starts_with('[') && o.as_bytes().get(space(o.as_bytes(), 1)) != Some(&b']'));
        let label = (kind == Kind::Code && printed).then(|| {
            let id = id.as_deref().filter(|id| fit(id));
            let mut name = id.map_or_else(|| format!("{:08x}", hash_of(&json[raw.clone()]) as u32), str::to_string);
            while !seen.insert(name.clone()) {
                name.push('x');
            }
            name
        });
        let source: Option<Value> = part("source").map(serde_json::from_str).transpose().ok()?;
        out.push(Old { source: plain(&joined(source.as_ref()), kind), raw, kind, label, id });
    }
    Some((list, out))
}

/// What a notebook says of itself, and none of its cells read for it.
fn metadata(json: &str) -> Option<Value> {
    let (_, at) = parts(json, space(json.as_bytes(), 0))?.into_iter().rfind(|(n, _)| n == "metadata")?;
    serde_json::from_str(&json[at]).ok()
}

/// The name a person knows its kernel by.
pub fn kernel_title(json: &str) -> Option<String> {
    metadata(json)?.pointer("/kernelspec/display_name")?.as_str().map(str::to_string)
}

/// The language a notebook's code is in.
pub fn lang_of(json: &str) -> String {
    let v = metadata(json);
    let lang = v.as_ref().and_then(|v| v.pointer("/kernelspec/language").or_else(|| v.pointer("/language_info/name"))).and_then(|l| l.as_str()).unwrap_or("python").to_lowercase();
    if lang.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'#' | b'-' | b'_')) && !lang.is_empty() && lang != "raw" { lang } else { "python".into() }
}

/// A notebook as a text to write in, and what its cells printed. None for one
/// that is no notebook, or whose cells would not all be found again in it.
pub fn read(json: &str) -> Option<(String, Kept)> {
    // JSON to its end, what no part of this looks into too.
    serde_json::from_str::<serde::de::IgnoredAny>(json).ok()?;
    let (_, olds) = olds(json)?;
    let mut kept = Kept::new();
    let cells_in: Vec<Cell> = olds
        .iter()
        .map(|o| {
            if let Some(label) = &o.label {
                kept.insert(label.clone(), json[o.raw.clone()].into());
            }
            Cell { kind: o.kind, source: o.source.clone(), output: o.label.clone(), lines: 0..0 }
        })
        .collect();
    let text = text_of(&cells_in, &lang_of(json));
    let back = cells(&text);
    let same = back.len() == cells_in.len() && back.iter().zip(&cells_in).all(|(a, b)| a.kind == b.kind && a.source == b.source && a.output == b.output);
    (same || cells_in.is_empty()).then_some((text, kept))
}

/// How a notebook is laid out: the space before each cell, one step of it, and
/// whether letters past ASCII are written as numbers.
struct Style {
    lines: bool,
    cell: String,
    step: String,
    ascii: bool,
}

impl Style {
    /// `first` is where the first cell begins.
    fn of(json: &str, list: &Range<usize>, first: Option<usize>) -> Style {
        let after = |from: usize, to: usize| json.get(from..to).and_then(|s| s.rsplit_once('\n')).map(|(_, s)| s.to_string());
        let step = after(json.find('{').map_or(0, |i| i + 1), space(json.as_bytes(), json.find('{').map_or(0, |i| i + 1)));
        let cell = first.and_then(|first| after(list.start, first)).or_else(|| step.as_ref().map(|s| s.repeat(2)));
        Style { lines: step.is_some(), step: step.unwrap_or_default(), cell: cell.unwrap_or_default(), ascii: json.is_ascii() && json.contains("\\u") }
    }

    fn word(&self, s: &str) -> String {
        let out = serde_json::to_string(s).unwrap_or_default();
        if !self.ascii {
            return out;
        }
        let mut units = [0u16; 2];
        out.chars().map(|c| if c.is_ascii() { c.to_string() } else { c.encode_utf16(&mut units).iter().map(|u| format!("\\u{u:04x}")).collect() }).collect()
    }

    /// `items` in an array or an object, whose own line is `deep` steps in from
    /// the cell's.
    fn list(&self, open: char, close: char, items: &[String], deep: usize) -> String {
        if items.is_empty() {
            return format!("{open}{close}");
        }
        if !self.lines {
            return format!("{open}{}{close}", items.join(", "));
        }
        let own = format!("{}{}", self.cell, self.step.repeat(deep));
        format!("{open}\n{own}{}{}\n{own}{close}", self.step, items.join(&format!(",\n{own}{}", self.step)))
    }

    /// A cell's words, as lines or as one string.
    fn source(&self, s: &str, whole: bool) -> String {
        if whole {
            return self.word(s);
        }
        let lines: Vec<String> = s.split_inclusive('\n').map(|l| self.word(l)).collect();
        self.list('[', ']', &lines, 1)
    }
}

/// A text written in put back in the notebook it is of. What the cells printed
/// is found by its name among `kept`; one whose line is gone has printed
/// nothing. None where the JSON does not read.
pub fn write(json: &str, text: &str, kept: &Kept) -> Option<String> {
    let (list, olds) = olds(json)?;
    let news = cells(text);
    let style = Style::of(json, &list, olds.first().map(|o| o.raw.start));
    // Which cell of the notebook each is: by its output's name, by its words,
    // and one whose words changed by standing between the same two.
    let mut of: Vec<Option<usize>> = vec![None; news.len()];
    let mut used = vec![false; olds.len()];
    let mut take = |of: &mut Vec<Option<usize>>, new: usize, old: Option<usize>| {
        if let Some(old) = old {
            (of[new], used[old]) = (Some(old), true);
        }
        used.clone()
    };
    let mut free = vec![false; olds.len()];
    for (n, c) in news.iter().enumerate().filter(|(_, c)| c.output.is_some()) {
        free = take(&mut of, n, (0..olds.len()).find(|o| !free[*o] && olds[*o].label == c.output));
    }
    let mut last = 0;
    for (n, c) in news.iter().enumerate() {
        if of[n].is_none() && c.output.is_none() {
            let same = |o: &usize| !free[*o] && olds[*o].kind == c.kind && olds[*o].source == c.source;
            let found = (last..olds.len()).find(same).or_else(|| (0..last).find(same));
            free = take(&mut of, n, found);
        }
        last = of[n].map_or(last, |o| o + 1);
    }
    for n in 0..news.len() {
        if of[n].is_none() && news[n].output.is_none() {
            let from = of[..n].iter().rev().flatten().next().map_or(0, |o| o + 1);
            let to = of[n + 1..].iter().flatten().next().copied().unwrap_or(olds.len());
            let found = (from..to.max(from)).find(|o| !free[*o] && olds[*o].kind == news[n].kind);
            free = take(&mut of, n, found);
        }
    }
    let ids = {
        let members = parts(json, space(json.as_bytes(), 0))?;
        let n = |at: &str| members.iter().rfind(|(n, _)| n == at).and_then(|(_, r)| json[r.clone()].parse::<u64>().ok()).unwrap_or(0);
        (n("nbformat"), n("nbformat_minor")) >= (4, 5)
    };
    let mut names: HashSet<String> = olds.iter().filter_map(|o| o.id.clone()).collect();
    let mut fresh = |seed: usize| {
        let mut n = hash_of((seed, json.len(), text.len()));
        loop {
            let id = format!("{:08x}", n as u32);
            if names.insert(id.clone()) {
                return id;
            }
            n = n.wrapping_add(1);
        }
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (n, c) in news.iter().enumerate() {
        // From the notebook, or, taken out and back, from what is kept.
        let raw = of[n].map(|o| json[olds[o].raw.clone()].to_string()).or_else(|| c.output.as_ref().and_then(|name| kept.get(name).map(|raw| raw.to_string())));
        let Some(mut raw) = raw else {
            let mut items = vec![format!("\"cell_type\": {}", style.word(match c.kind { Kind::Words => "markdown", Kind::Code => "code", Kind::Raw => "raw" }))];
            if c.kind == Kind::Code {
                items.push("\"execution_count\": null".into());
            }
            if ids {
                items.push(format!("\"id\": \"{}\"", fresh(n)));
            }
            items.push("\"metadata\": {}".into());
            if c.kind == Kind::Code {
                items.push("\"outputs\": []".into());
            }
            items.push(format!("\"source\": {}", style.source(&c.source, false)));
            out.push(style.list('{', '}', &items, 0));
            continue;
        };
        let members = parts(&raw, 0)?;
        let place = |name: &str| members.iter().find(|(n, _)| n == name).map(|(_, r)| r.clone());
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        if let Some(at) = place("source") {
            let was: Value = serde_json::from_str(&raw[at.clone()]).ok()?;
            if plain(&joined(Some(&was)), c.kind) != c.source {
                edits.push((at, style.source(&c.source, was.is_string())));
            }
        }
        // Its line taken out, what it printed goes, and the number it ran by.
        if c.kind == Kind::Code && c.output.is_none() {
            edits.extend(place("outputs").filter(|r| parts(&raw, r.start).is_some_and(|p| !p.is_empty())).map(|r| (r, "[]".to_string())));
            edits.extend(place("execution_count").filter(|r| &raw[r.clone()] != "null").map(|r| (r, "null".to_string())));
        }
        // The same cell twice, a copy pasted: a name of its own.
        if let Some(at) = place("id") {
            if !seen.insert(raw[at.clone()].to_string()) {
                edits.push((at, format!("\"{}\"", fresh(n))));
            }
        }
        edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        for (r, with) in edits {
            raw.replace_range(r, &with);
        }
        out.push(raw);
    }
    let same = out.len() == olds.len() && out.iter().zip(&olds).all(|(new, old)| *new == json[old.raw.clone()]);
    if same {
        return Some(json.to_string());
    }
    let cells = if out.is_empty() {
        "[]".to_string()
    } else if style.lines {
        let end = style.cell.strip_suffix(&style.step).unwrap_or("").to_string();
        format!("[\n{0}{1}\n{end}]", style.cell, out.join(&format!(",\n{}", style.cell)))
    } else {
        format!("[{}]", out.join(", "))
    };
    Some(format!("{}{cells}{}", &json[..list.start], &json[list.end..]))
}

// -- a cell run ------------------------------------------------------------------

/// A value written as Jupyter writes one: a line a member, its names in order. `deep` is as in `Style::list`.
fn laid(style: &Style, v: &Value, deep: usize) -> String {
    match v {
        Value::String(s) => style.word(s),
        Value::Array(items) => style.list('[', ']', &items.iter().map(|i| laid(style, i, deep + 1)).collect::<Vec<_>>(), deep),
        Value::Object(map) => {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort();
            style.list('{', '}', &names.into_iter().map(|n| format!("{}: {}", style.word(n), laid(style, &map[n], deep + 1))).collect::<Vec<_>>(), deep)
        }
        other => other.to_string(),
    }
}

/// Words as a notebook keeps them, a string a line.
fn in_lines(v: &mut Value) {
    if let Value::String(s) = v {
        *v = s.split_inclusive('\n').map(Value::from).collect();
    }
}

/// Something printed, as a notebook keeps it: its words by their lines, and nothing of what was the kernel's alone.
fn kept_of(output: &Value) -> Value {
    let mut out = output.clone();
    if let Some(map) = out.as_object_mut() {
        map.remove("transient");
        if let Some(text) = map.get_mut("text") {
            in_lines(text);
        }
        for (kind, held) in map.get_mut("data").and_then(Value::as_object_mut).into_iter().flatten() {
            if kind.starts_with("text/") || kind == "application/javascript" || kind == "image/svg+xml" {
                in_lines(held);
            }
        }
    }
    out
}

/// A cell written as it is once it has run: the number it ran by and what it printed.
fn with_printed(raw: &str, style: &Style, count: Option<u64>, outputs: &[Value]) -> Option<String> {
    let members = parts(raw, 0)?;
    let news = [("execution_count", count.map_or("null".into(), |n| n.to_string())), ("outputs", laid(style, &outputs.iter().map(kept_of).collect(), 1))];
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (name, with) in news {
        match members.iter().find(|(n, _)| n == name) {
            Some((_, at)) => edits.push((at.clone(), with)),
            // Every cell of code is to have both; one without is given them before its first.
            None => {
                let first = space(raw.as_bytes(), 1);
                edits.push((first..first, format!("\"{name}\": {with},{}", if style.lines { format!("\n{}{}", style.cell, style.step) } else { " ".into() })));
            }
        }
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut raw = raw.to_string();
    for (r, with) in edits {
        raw.replace_range(r, &with);
    }
    Some(raw)
}

/// A notebook whose cell of this place has run: the whole of it, and that cell. None where the place is no cell of code with this source.
pub fn ran(json: &str, place: usize, source: &str, count: Option<u64>, outputs: &[Value]) -> Option<(String, String)> {
    // The places of the cells are found and this one alone is read: a notebook run through does this once a cell.
    let list = parts(json, space(json.as_bytes(), 0))?.into_iter().find(|(name, _)| name == "cells")?.1;
    let places = parts(json, list.start)?;
    let old = places.get(place)?.1.clone();
    let cell: Value = serde_json::from_str(&json[old.clone()]).ok()?;
    if cell.get("cell_type").and_then(Value::as_str) != Some("code") || plain(&joined(cell.get("source")), Kind::Code) != source {
        return None;
    }
    let raw = with_printed(&json[old.clone()], &Style::of(json, &list, places.first().map(|(_, r)| r.start)), count, outputs)?;
    Some((format!("{}{raw}{}", &json[..old.start], &json[old.end..]), raw))
}

/// The cells of these places as they are written, each with the name its output's line is to have: its own id, or one made for it. None for one that is no code.
pub fn named(json: &str, places: &[usize], taken: &Kept) -> Vec<Option<(String, String)>> {
    let Some((_, olds)) = olds(json) else { return vec![None; places.len()] };
    let mut used: HashSet<String> = olds.iter().filter_map(|o| o.label.clone()).collect();
    let mut one = |place: usize| {
        let raw = &json[olds.get(place).filter(|o| o.kind == Kind::Code)?.raw.clone()];
        let id = serde_json::from_str::<Value>(raw).ok().and_then(|c| c.get("id")?.as_str().filter(|id| fit(id)).map(str::to_string));
        let own = id.is_some();
        let mut name = id.unwrap_or_else(|| format!("{:08x}", hash_of((raw, place)) as u32));
        while used.contains(&name) || !own && taken.contains_key(&name) {
            name.push('x');
        }
        used.insert(name.clone());
        Some((raw.to_string(), name))
    };
    places.iter().map(|p| one(*p)).collect()
}

/// Whether an id can stand in an output's line.
fn fit(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) && !id.contains("--")
}

/// The kernel a notebook says it is run in.
pub fn kernel_of(json: &str) -> Option<String> {
    metadata(json)?.pointer("/kernelspec/name")?.as_str().map(str::to_string)
}

/// A notebook with the kernel it is run in written down as Jupyter writes it, and what that kernel says of its language.
pub fn in_kernel(json: &str, name: &str, title: &str, language: &str, about: Option<&Value>) -> Option<String> {
    let (list, all) = olds(json)?;
    let style = Style { cell: String::new(), ..Style::of(json, &list, all.first().map(|o| o.raw.start)) };
    let top = space(json.as_bytes(), 0);
    let at = parts(json, top)?.into_iter().find(|(n, _)| n == "metadata").map(|(_, r)| r);
    let mut held: serde_json::Map<String, Value> = at.as_ref().and_then(|r| serde_json::from_str(&json[r.clone()]).ok()).unwrap_or_default();
    let was = held.clone();
    held.insert("kernelspec".into(), serde_json::json!({"display_name": title, "language": language, "name": name}));
    match about.filter(|a| a.is_object()) {
        Some(about) => drop(held.insert("language_info".into(), about.clone())),
        // Another language's is not this kernel's.
        None if held.get("language_info").and_then(|l| l.get("name")).and_then(Value::as_str).is_some_and(|n| !n.eq_ignore_ascii_case(language)) => drop(held.remove("language_info")),
        None => {}
    }
    if held == was {
        return Some(json.to_string());
    }
    let with = laid(&style, &Value::Object(held), 1);
    Some(match at {
        Some(r) => format!("{}{with}{}", &json[..r.start], &json[r.end..]),
        None => format!("{}, \"metadata\": {with}{}", &json[..list.end], &json[list.end..]),
    })
}

/// The most words one cell keeps: a loop that never ends prints till it is stopped.
pub const MOST_PRINTED: usize = 1 << 20;

/// Something more a cell printed, after what it has: words that come a piece at a time are one text, in which a line begun again (`\r`) is written over.
pub fn printed_on(outputs: &mut Vec<Value>, new: Value) {
    let text = |v: &Value| (v.get("output_type").and_then(Value::as_str) == Some("stream")).then(|| (v.get("name").cloned(), joined(v.get("text"))));
    let Some((name, more)) = text(&new) else { return outputs.push(new) };
    let had: usize = outputs.iter().filter_map(|o| o.get("text")).map(|t| t.as_str().map_or(0, str::len)).sum();
    if had > MOST_PRINTED {
        return;
    }
    // Kept whole while it runs, and by its lines once it is written.
    if let Some(Value::String(was)) = outputs.last_mut().filter(|o| o.get("output_type").and_then(Value::as_str) == Some("stream") && o.get("name") == name.as_ref()).and_then(|o| o.get_mut("text")) {
        // Only the line that is still open can change.
        let open = was.rfind('\n').map_or(0, |at| at + 1);
        let line = was.split_off(open);
        was.push_str(&written_over(&(line + more.as_str())));
    } else {
        let mut new = new;
        new["text"] = written_over(&more).into();
        outputs.push(new);
    }
    if had + more.len() > MOST_PRINTED {
        if let Some(Value::String(text)) = outputs.last_mut().and_then(|o| o.get_mut("text")) {
            text.push_str("\n…\n");
        }
    }
}

/// Lines as a terminal shows them where one is begun again. An end still open keeps its `\r`: what comes next begins the line again.
fn written_over(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (line, end) = line.strip_suffix("\r\n").or_else(|| line.strip_suffix('\n')).map_or((line, ""), |l| (l, "\n"));
        let (line, end) = line.strip_suffix('\r').filter(|_| end.is_empty()).map_or((line, end), |l| (l, "\r"));
        let mut shown: Vec<char> = Vec::new();
        for again in line.split('\r') {
            let new: Vec<char> = again.chars().collect();
            // Codes for colors take no room, so such a line goes whole.
            let rest = if new.contains(&'\u{1b}') || shown.contains(&'\u{1b}') { Vec::new() } else { shown.split_off(new.len().min(shown.len())) };
            shown = if new.is_empty() { shown.into_iter().chain(rest).collect() } else { new.into_iter().chain(rest).collect() };
        }
        out.extend(shown);
        out.push_str(end);
    }
    out
}

// -- what a cell printed ---------------------------------------------------------

/// One thing a cell printed.
#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Printed {
    Words(String),
    /// Words with a terminal's colors in them, a line at a time.
    Inked(Vec<Vec<(String, Ink)>>),
    /// An error's name and what it says, where that is all there is of it.
    Error(String),
    /// A picture's kind (`png`, `jpeg`, `gif`, `svg`) and its bytes.
    Picture(&'static str, Vec<u8>),
}

/// The number a cell ran by and what it printed.
pub fn printed(raw: &str) -> (Option<u64>, Vec<Printed>) {
    let Ok(cell) = serde_json::from_str::<Value>(raw) else { return (None, Vec::new()) };
    let outputs = cell.get("outputs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    (cell.get("execution_count").and_then(Value::as_u64), shown(outputs))
}

/// What is drawn of what a cell printed.
pub fn shown(outputs: &[Value]) -> Vec<Printed> {
    let mut out: Vec<Printed> = Vec::new();
    // The text that came last, for what goes on with it: what goes wrong is said by itself.
    let (mut open, mut of) = (String::new(), None);
    for o in outputs {
        let data = o.get("data");
        let kind = o.get("output_type").and_then(Value::as_str);
        let words = match kind {
            Some("stream") => joined(o.get("text")),
            Some("error") => {
                let part = |name: &str| o.get(name).and_then(Value::as_str).unwrap_or("");
                let lines: Vec<&str> = o.get("traceback").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                open.clear();
                out.push(match lines.is_empty() {
                    true => Printed::Error(format!("{}: {}", part("ename"), part("evalue"))),
                    false => Printed::Inked(inked(lines.join("\n").trim_end())),
                });
                continue;
            }
            _ => {
                let picture = [("image/png", "png"), ("image/jpeg", "jpeg"), ("image/gif", "gif")].into_iter().find_map(|(mime, kind)| Some(Printed::Picture(kind, from_base64(&joined(Some(data?.get(mime)?)))?)));
                let drawn = picture.or_else(|| Some(Printed::Picture("svg", joined(Some(data?.get("image/svg+xml")?)).into_bytes())));
                if let Some(picture) = drawn {
                    open.clear();
                    out.push(picture);
                    continue;
                }
                joined(data.and_then(|d| d.get("text/plain")))
            }
        };
        // Codes alone are nothing to show; a long text is told from its first letter.
        if words.trim_start().is_empty() || words.trim_start().starts_with('\u{1b}') && bare(&words).trim().is_empty() {
            continue;
        }
        // What came out a piece at a time is one text.
        let name = o.get("name").and_then(Value::as_str);
        if kind == Some("stream") && !open.is_empty() && of == name {
            open.push_str(&words);
            out.pop();
        } else {
            (open, of) = (words, name);
        }
        let text = written_over(&open);
        out.push(if text.contains('\u{1b}') { Printed::Inked(inked(text.trim_end())) } else { Printed::Words(text) });
        if kind != Some("stream") {
            open.clear();
        }
    }
    out
}

/// A terminal's color, as near as the window has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hue {
    #[default]
    Plain,
    Quiet,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
}

/// How letters are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ink {
    pub hue: Hue,
    pub ground: Hue,
    pub bold: bool,
}

/// Words with a terminal's codes for colors (`ESC [ … m`), a line at a time, each stretch with its ink. Any other code is left out.
fn inked(text: &str) -> Vec<Vec<(String, Ink)>> {
    static CODES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new("\u{1b}(?:\\[([0-9;:?]*)([A-Za-z])|\\][^\u{7}\u{1b}]*(?:\u{7}|\u{1b}\\\\)?)").unwrap());
    let mut lines: Vec<Vec<(String, Ink)>> = vec![Vec::new()];
    let mut ink = Ink::default();
    let mut put = |text: &str, ink: Ink| {
        for (n, part) in text.split('\n').enumerate() {
            if n > 0 {
                lines.push(Vec::new());
            }
            let line = lines.last_mut().expect("a line is there");
            match line.last_mut() {
                _ if part.is_empty() => {}
                Some((was, with)) if *with == ink => was.push_str(part),
                _ => line.push((part.to_string(), ink)),
            }
        }
    };
    let mut at = 0;
    for code in CODES.captures_iter(text) {
        let whole = code.get(0).expect("the whole match");
        put(&text[at..whole.start()], ink);
        at = whole.end();
        if code.get(2).is_some_and(|c| c.as_str() == "m") {
            let numbers: Vec<u32> = code[1].split([';', ':']).map(|n| n.parse().unwrap_or(0)).collect();
            ink = after(ink, &numbers);
        }
    }
    put(&text[at..], ink);
    lines
}

fn after(mut ink: Ink, numbers: &[u32]) -> Ink {
    let base = |n: u32| [Hue::Plain, Hue::Red, Hue::Green, Hue::Yellow, Hue::Blue, Hue::Magenta, Hue::Cyan, Hue::Plain][n as usize % 8];
    let mut rest = numbers.iter().copied();
    while let Some(n) = rest.next() {
        match n {
            0 => ink = Ink::default(),
            1 => ink.bold = true,
            22 => ink.bold = false,
            2 => ink.hue = Hue::Quiet,
            30..=37 => ink.hue = base(n - 30),
            39 => ink.hue = Hue::Plain,
            40..=47 => ink.ground = base(n - 40),
            49 => ink.ground = Hue::Plain,
            90 => ink.hue = Hue::Quiet,
            91..=97 => ink.hue = base(n - 90),
            100..=107 => ink.ground = base(n - 100),
            38 | 48 => {
                let hue = match rest.next() {
                    Some(5) => rest.next().map(|n| match n {
                        0..=7 => base(n),
                        8 => Hue::Quiet,
                        9..=15 => base(n - 8),
                        16..=231 => {
                            let level = |n: u32| if n == 0 { 0 } else { 55 + 40 * n };
                            nearest(level((n - 16) / 36), level((n - 16) / 6 % 6), level((n - 16) % 6))
                        }
                        n => nearest(8 + 10 * (n - 232), 8 + 10 * (n - 232), 8 + 10 * (n - 232)),
                    }),
                    Some(2) => match (rest.next(), rest.next(), rest.next()) {
                        (Some(r), Some(g), Some(b)) => Some(nearest(r, g, b)),
                        _ => None,
                    },
                    _ => None,
                };
                if n == 38 { ink.hue = hue.unwrap_or_default() } else { ink.ground = hue.unwrap_or_default() }
            }
            _ => {}
        }
    }
    ink
}

/// The hue a color is nearest to. The window's own inks are read on its ground, and a color meant for a black terminal is not.
fn nearest(r: u32, g: u32, b: u32) -> Hue {
    let (r, g, b) = (r.min(255) as i32, g.min(255) as i32, b.min(255) as i32);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if most - least < 40 {
        return if (70..=190).contains(&most) { Hue::Quiet } else { Hue::Plain };
    }
    let span = (most - least) as f32;
    let turn = if most == r { ((g - b) as f32 / span).rem_euclid(6.) } else if most == g { (b - r) as f32 / span + 2. } else { (r - g) as f32 / span + 4. };
    match (turn * 60.) as i32 {
        0..=19 | 340.. => Hue::Red,
        20..=75 => Hue::Yellow,
        76..=160 => Hue::Green,
        161..=200 => Hue::Cyan,
        201..=265 => Hue::Blue,
        _ => Hue::Magenta,
    }
}

/// Words without a terminal's codes for colors.
fn bare(s: &str) -> String {
    static CODES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new("\u{1b}\\[[0-9;?]*[A-Za-z]").unwrap());
    CODES.replace_all(s, "").into_owned()
}

fn from_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for b in s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOK: &str = r##"{
 "cells": [
  {
   "cell_type": "markdown",
   "id": "aa",
   "metadata": {},
   "source": [
    "# Title\n",
    "\n",
    "Words."
   ]
  },
  {
   "cell_type": "markdown",
   "id": "ab",
   "metadata": {"tags": [1e-05]},
   "source": "More \u00e9 words."
  },
  {
   "cell_type": "code",
   "execution_count": 7,
   "id": "ac",
   "metadata": {},
   "outputs": [
    {"name": "stdout", "output_type": "stream", "text": ["two\n"]}
   ],
   "source": [
    "x = 1\n",
    "print(x)"
   ]
  },
  {
   "cell_type": "code",
   "execution_count": null,
   "id": "ad",
   "metadata": {},
   "outputs": [],
   "source": []
  }
 ],
 "metadata": {"kernelspec": {"language": "python"}},
 "nbformat": 4,
 "nbformat_minor": 5
}
"##;

    const TEXT: &str = "# Title\n\nWords.\n\n<!-- cell -->\n\nMore é words.\n\n```{python}\nx = 1\nprint(x)\n```\n<!-- output ac -->\n\n```{python}\n\n```\n";

    fn put(text: &str) -> String {
        let (_, kept) = read(BOOK).unwrap();
        write(BOOK, text, &kept).unwrap()
    }

    fn sources(json: &str) -> Vec<(String, String, Value)> {
        let v: Value = serde_json::from_str(json).unwrap();
        v["cells"].as_array().unwrap().iter().map(|c| (c["id"].as_str().unwrap_or("").to_string(), joined(c.get("source")), c.get("execution_count").cloned().unwrap_or(Value::Null))).collect()
    }

    #[test]
    fn a_notebook_reads_as_a_text_and_back_to_the_byte() {
        assert_eq!(read(BOOK).unwrap().0, TEXT);
        assert_eq!(put(TEXT), BOOK);
        // Written on one line, and with nothing in it.
        for json in [r#"{"cells": [{"cell_type": "markdown", "metadata": {}, "source": ["a"]}], "nbformat": 4, "nbformat_minor": 2}"#, "{\n \"cells\": [],\n \"nbformat\": 4\n}"] {
            let (text, kept) = read(json).unwrap();
            assert_eq!(write(json, &text, &kept).unwrap(), json);
        }
    }

    #[test]
    fn a_change_touches_its_own_cell() {
        let now = put(&TEXT.replace("print(x)", "print(x + 1)"));
        assert_eq!(now, BOOK.replace("print(x)", "print(x + 1)"));
        // A source written as one string stays one, its letters as they were.
        let now = put(&TEXT.replace("More é", "More é and ü"));
        assert_eq!(now, BOOK.replace("More \\u00e9", "More \\u00e9 and \\u00fc"));
        let now = put(&TEXT.replace("Words.\n\n<", "Words.\nMore\n\n<"));
        assert_eq!(now, BOOK.replace("    \"Words.\"\n", "    \"Words.\\n\",\n    \"More\"\n"));
    }

    #[test]
    fn cells_come_go_and_trade_places_with_what_they_printed() {
        // One put in between.
        let now = put(&TEXT.replace("```{python}\nx = 1", "```{python}\nnew()\n```\n\n```{python}\nx = 1"));
        let all = sources(&now);
        assert_eq!(all.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["# Title\n\nWords.", "More é words.", "new()", "x = 1\nprint(x)", ""]);
        assert_eq!((all[2].0.len(), all[2].2.clone(), all[3].0.as_str(), all[3].2.clone()), (8, Value::Null, "ac", Value::from(7)));
        assert!(now.contains("  {\n   \"cell_type\": \"code\",\n   \"execution_count\": null,\n   \"id\": \""));
        // The code cell over the words above it.
        let (text, line) = moved(TEXT, 9, true).unwrap();
        assert_eq!(text, "# Title\n\nWords.\n\n```{python}\nx = 1\nprint(x)\n```\n<!-- output ac -->\n\nMore é words.\n\n```{python}\n\n```\n");
        assert_eq!(line, 5);
        let all = sources(&put(&text));
        assert_eq!(all.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["aa", "ac", "ab", "ad"]);
        assert_eq!(all[1].2, Value::from(7));
        // Two cells of words that come together stay two.
        let (text, _) = moved(TEXT, 9, false).unwrap();
        assert!(moved(&text, 9, true).is_some() && moved(TEXT, 0, true).is_none());
        // Its line taken out, a cell has printed nothing; put back, it has.
        let gone = put(&TEXT.replace("<!-- output ac -->\n", ""));
        assert_eq!(sources(&gone)[2].2, Value::Null);
        let kept = read(BOOK).unwrap().1;
        assert_eq!(sources(&write(&gone, TEXT, &kept).unwrap())[2].2, Value::from(7));
        // The cell itself, out and back.
        let out = put("# Title\n\nWords.\n");
        assert_eq!(sources(&write(&out, TEXT, &kept).unwrap())[2].2, Value::from(7));
    }

    #[test]
    fn code_among_the_words_is_theirs() {
        let text = "Like so:\n\n```python\n```{python}\nx\n```\n\nand on\n";
        assert_eq!(cells(text).len(), 1);
        assert_eq!(cells("a\n\n```{r}\nx\n")[1].source, "x\n");
    }

    #[test]
    fn what_was_printed_is_read() {
        let raw = r#"{"execution_count": 3, "outputs": [{"output_type": "stream", "text": ["a\n"]}, {"output_type": "stream", "text": "\u001b[31mb\u001b[0m\n"}, {"output_type": "display_data", "data": {"image/png": "aGk=\n", "text/plain": "x"}}, {"output_type": "error", "ename": "E", "evalue": "no"}]}"#;
        assert_eq!(printed(raw), (Some(3), vec![Printed::Inked(vec![vec![("a".into(), Ink::default())], vec![("b".into(), Ink { hue: Hue::Red, ..Default::default() })]]), Printed::Picture("png", b"hi".to_vec()), Printed::Error("E: no".into())]));
    }

    #[test]
    fn a_cell_that_ran_is_written_as_jupyter_writes_it() {
        let outputs = vec![serde_json::json!({"output_type": "stream", "name": "stdout", "text": "one\ntwo"}), serde_json::json!({"output_type": "display_data", "data": {"text/plain": "é", "image/png": "aGk="}, "metadata": {}, "transient": {"display_id": "x"}})];
        let (now, raw) = ran(BOOK, 3, "", Some(8), &outputs).unwrap();
        // Letters past ASCII are written as this notebook writes them.
        let want = "   \"execution_count\": 8,\n   \"id\": \"ad\",\n   \"metadata\": {},\n   \"outputs\": [\n    {\n     \"name\": \"stdout\",\n     \"output_type\": \"stream\",\n     \"text\": [\n      \"one\\n\",\n      \"two\"\n     ]\n    },\n    {\n     \"data\": {\n      \"image/png\": \"aGk=\",\n      \"text/plain\": [\n       \"\\u00e9\"\n      ]\n     },\n     \"metadata\": {},\n     \"output_type\": \"display_data\"\n    }\n   ],\n   \"source\": []\n  }\n ],";
        assert!(now.contains(want), "{now}");
        assert!(now.contains(&raw) && now.starts_with(&BOOK[..BOOK.find("\"id\": \"ad\"").unwrap() - 60]));
        // The text of it has its line, by the name it was to have.
        assert_eq!(named(BOOK, &[3, 0], &Kept::new()).into_iter().map(|n| n.map(|n| n.1)).collect::<Vec<_>>(), [Some("ad".into()), None]);
        assert!(read(&now).unwrap().0.ends_with("```\n<!-- output ad -->\n"));
        // Run again it prints nothing, and the other cells are as they were.
        let (again, _) = ran(&now, 3, "", None, &[]).unwrap();
        assert_eq!(again, BOOK);
        assert!(ran(BOOK, 0, "x", None, &[]).is_none() && ran(BOOK, 3, "other", None, &[]).is_none() && ran(BOOK, 9, "", None, &[]).is_none());
        // On one line, and with neither member there.
        let one = r#"{"cells": [{"cell_type": "code", "metadata": {}, "source": ["a"]}], "nbformat": 4, "nbformat_minor": 2}"#;
        let (now, _) = ran(one, 0, "a", Some(1), &outputs[..1]).unwrap();
        let v: Value = serde_json::from_str(&now).unwrap();
        assert_eq!((v["cells"][0]["execution_count"].as_u64(), v["cells"][0]["outputs"][0]["text"][1].as_str()), (Some(1), Some("two")));
        assert!(!now.contains('\n'));
    }

    #[test]
    fn the_kernel_is_written_down() {
        let info = serde_json::json!({"name": "R", "version": "4.5"});
        let now = in_kernel(BOOK, "ir", "R", "R", Some(&info)).unwrap();
        assert!(now.contains(" \"metadata\": {\n  \"kernelspec\": {\n   \"display_name\": \"R\",\n   \"language\": \"R\",\n   \"name\": \"ir\"\n  },\n  \"language_info\": {\n   \"name\": \"R\",\n   \"version\": \"4.5\"\n  }\n },\n"), "{now}");
        assert_eq!((kernel_of(&now).as_deref(), kernel_of(BOOK), lang_of(&now).as_str()), (Some("ir"), None, "r"));
        assert_eq!(in_kernel(&now, "ir", "R", "R", None).unwrap(), now);
        assert!(!in_kernel(&now, "python3", "Python 3", "python", None).unwrap().contains("4.5"));
    }

    #[test]
    fn what_comes_a_piece_at_a_time_is_one_text() {
        let piece = |name: &str, text: &str| serde_json::json!({"output_type": "stream", "name": name, "text": text});
        let mut out = Vec::new();
        for text in ["10%\r", "20%", "\r100% ", "done\nnext"] {
            printed_on(&mut out, piece("stderr", text));
        }
        printed_on(&mut out, piece("stdout", "a"));
        assert_eq!(out, [piece("stderr", "100% done\nnext"), piece("stdout", "a")]);
        assert_eq!(written_over("abcdef\rxy\r\nz"), "xycdef\nz");
        // One that never ends is kept to its first part.
        let mut out = Vec::new();
        for _ in 0..40 {
            printed_on(&mut out, piece("stdout", &"x".repeat(100_000)));
        }
        let long = out[0]["text"].as_str().unwrap().len();
        assert!(out.len() == 1 && long > MOST_PRINTED && long < MOST_PRINTED + 200_000 && out[0]["text"].as_str().unwrap().ends_with("…\n"));
    }

    #[test]
    fn a_terminals_colors_are_the_windows() {
        let lines = inked("\u{1b}[31mE\u{1b}[39m: \u{1b}[1;38;5;28mno\u{1b}[0m\n\u{1b}[48;5;227mx\u{1b}[0m\u{1b}[2Ky\u{1b}[38;2;240;240;240mz");
        assert_eq!(lines[0], [("E".into(), Ink { hue: Hue::Red, ..Default::default() }), (": ".into(), Ink::default()), ("no".into(), Ink { hue: Hue::Green, bold: true, ..Default::default() })]);
        assert_eq!(lines[1], [("x".into(), Ink { ground: Hue::Yellow, ..Default::default() }), ("yz".into(), Ink::default())]);
        // Codes cut short, and numbers of no meaning.
        for odd in ["\u{1b}[38m", "\u{1b}[38;5m", "\u{1b}[38;2;1mx", "\u{1b}[999999999999m", "\u{1b}[", "\u{1b}]0;title\u{7}"] {
            inked(odd);
        }
    }
}
