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
pub type Kept = HashMap<String, String>;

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
        loop {
            match b.get(i)? {
                b'\\' => i += 2,
                b'"' => return Some(i + 1),
                _ => i += 1,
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
        let cell: Value = serde_json::from_str(json.get(raw.clone())?).ok()?;
        let kind = match cell.get("cell_type")?.as_str()? {
            "markdown" => Kind::Words,
            "code" => Kind::Code,
            _ => Kind::Raw,
        };
        let printed = cell.get("execution_count").is_some_and(|n| !n.is_null()) || cell.get("outputs").and_then(Value::as_array).is_some_and(|o| !o.is_empty());
        let label = (kind == Kind::Code && printed).then(|| {
            let id = cell.get("id").and_then(Value::as_str).filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) && !id.contains("--"));
            let mut name = id.map_or_else(|| format!("{:08x}", hash_of(&json[raw.clone()]) as u32), str::to_string);
            while !seen.insert(name.clone()) {
                name.push('x');
            }
            name
        });
        out.push(Old { source: plain(&joined(cell.get("source")), kind), raw, kind, label });
    }
    Some((list, out))
}

/// The language a notebook's code is in.
pub fn lang_of(json: &str) -> String {
    let v: Option<Value> = serde_json::from_str(json).ok();
    let lang = v.as_ref().and_then(|v| v.pointer("/metadata/kernelspec/language").or_else(|| v.pointer("/metadata/language_info/name"))).and_then(|l| l.as_str()).unwrap_or("python").to_lowercase();
    if lang.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'#' | b'-' | b'_')) && !lang.is_empty() && lang != "raw" { lang } else { "python".into() }
}

/// A notebook as a text to write in, and what its cells printed. None for one
/// that is no notebook, or whose cells would not all be found again in it.
pub fn read(json: &str) -> Option<(String, Kept)> {
    let (_, olds) = olds(json)?;
    let mut kept = Kept::new();
    let cells_in: Vec<Cell> = olds
        .iter()
        .map(|o| {
            if let Some(label) = &o.label {
                kept.insert(label.clone(), json[o.raw.clone()].to_string());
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
    fn of(json: &str, list: &Range<usize>, first: Option<&Old>) -> Style {
        let after = |from: usize, to: usize| json.get(from..to).and_then(|s| s.rsplit_once('\n')).map(|(_, s)| s.to_string());
        let step = after(json.find('{').map_or(0, |i| i + 1), space(json.as_bytes(), json.find('{').map_or(0, |i| i + 1)));
        let cell = first.and_then(|o| after(list.start, o.raw.start)).or_else(|| step.as_ref().map(|s| s.repeat(2)));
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
    let style = Style::of(json, &list, olds.first());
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
        let v: Option<Value> = serde_json::from_str(json).ok();
        let n = |at: &str| v.as_ref().and_then(|v| v.get(at)).and_then(Value::as_u64).unwrap_or(0);
        (n("nbformat"), n("nbformat_minor")) >= (4, 5)
    };
    let mut names: HashSet<String> = olds.iter().filter_map(|o| serde_json::from_str::<Value>(&json[o.raw.clone()]).ok()?.get("id")?.as_str().map(str::to_string)).collect();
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
        let raw = of[n].map(|o| json[olds[o].raw.clone()].to_string()).or_else(|| c.output.as_ref().and_then(|name| kept.get(name).cloned()));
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

// -- what a cell printed ---------------------------------------------------------

/// One thing a cell printed.
#[derive(Clone, Debug, PartialEq)]
pub enum Printed {
    Words(String),
    /// An error's name and what it says.
    Error(String),
    /// A picture's kind (`png`, `jpeg`, `gif`, `svg`) and its bytes.
    Picture(&'static str, Vec<u8>),
}

/// The number a cell ran by and what it printed.
pub fn printed(raw: &str) -> (Option<u64>, Vec<Printed>) {
    let Ok(cell) = serde_json::from_str::<Value>(raw) else { return (None, Vec::new()) };
    let mut out: Vec<Printed> = Vec::new();
    for o in cell.get("outputs").and_then(Value::as_array).into_iter().flatten() {
        let data = o.get("data");
        let words = match o.get("output_type").and_then(Value::as_str) {
            Some("stream") => joined(o.get("text")),
            Some("error") => {
                let part = |name: &str| o.get(name).and_then(Value::as_str).unwrap_or("");
                out.push(Printed::Error(format!("{}: {}", part("ename"), part("evalue"))));
                continue;
            }
            _ => {
                let picture = [("image/png", "png"), ("image/jpeg", "jpeg"), ("image/gif", "gif")].into_iter().find_map(|(mime, kind)| Some(Printed::Picture(kind, from_base64(&joined(Some(data?.get(mime)?)))?)));
                let drawn = picture.or_else(|| Some(Printed::Picture("svg", joined(Some(data?.get("image/svg+xml")?)).into_bytes())));
                if let Some(picture) = drawn {
                    out.push(picture);
                    continue;
                }
                joined(data.and_then(|d| d.get("text/plain")))
            }
        };
        let words = bare(&words);
        if words.trim().is_empty() {
            continue;
        }
        // What came out a piece at a time is one text.
        match out.last_mut() {
            Some(Printed::Words(was)) if o.get("output_type").and_then(Value::as_str) == Some("stream") => was.push_str(&words),
            _ => out.push(Printed::Words(words)),
        }
    }
    (cell.get("execution_count").and_then(Value::as_u64), out)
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
        assert_eq!(printed(raw), (Some(3), vec![Printed::Words("a\nb\n".into()), Printed::Picture("png", b"hi".to_vec()), Printed::Error("E: no".into())]));
    }
}
