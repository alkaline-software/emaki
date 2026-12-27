//! A markdown file written in where it reads: the text side of it, with
//! no window.
//!
//! The pane draws a file from a text that is not always the file's own
//! (`Map`): a picture's path is made whole, a Quarto document has its
//! includes pasted in and its variables filled. A block of what is drawn
//! is found in the file through the stretches the two share, and a block
//! that is not the file's own words (an include's) is found nowhere, so
//! it is not written in.

use std::ops::Range;
use std::time::Duration;

/// How many bytes two texts have in common from their starts. Read by the block,
/// since it is asked of a whole file several times a key.
pub fn alike(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 256;
    let whole = a.chunks_exact(BLOCK).zip(b.chunks_exact(BLOCK)).take_while(|(a, b)| a == b).count() * BLOCK;
    whole + a[whole..].iter().zip(&b[whole..]).take_while(|(a, b)| a == b).count()
}

/// The same from their ends.
pub fn alike_back(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 256;
    let whole = a.rchunks_exact(BLOCK).zip(b.rchunks_exact(BLOCK)).take_while(|(a, b)| a == b).count() * BLOCK;
    whole + a[..a.len() - whole].iter().rev().zip(b[..b.len() - whole].iter().rev()).take_while(|(a, b)| a == b).count()
}

/// A stretch the file and the shown text share: where it begins in each,
/// and how long it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    source: usize,
    shown: usize,
    len: usize,
}

/// Where the shown text's bytes are in the file, and the file's in the
/// shown text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    runs: Vec<Run>,
}

impl Map {
    pub fn new(source: &str, shown: &str) -> Self {
        if source == shown {
            return Self { runs: vec![Run { source: 0, shown: 0, len: source.len() }] };
        }
        let diff = similar::TextDiff::configure().timeout(Duration::from_millis(300)).diff_lines(source, shown);
        let starts = |lines: &[&str]| {
            let mut at = 0;
            let mut out = Vec::with_capacity(lines.len() + 1);
            for l in lines {
                out.push(at);
                at += l.len();
            }
            out.push(at);
            out
        };
        let (old, new) = (diff.old_slices(), diff.new_slices());
        let (old_at, new_at) = (starts(old), starts(new));
        let mut runs = Vec::new();
        for op in diff.ops() {
            match *op {
                similar::DiffOp::Equal { old_index, new_index, len } => runs.push(Run { source: old_at[old_index], shown: new_at[new_index], len: old_at[old_index + len] - old_at[old_index] }),
                // Lines changed one for one: each keeps what it opens
                // and closes with (a picture's path made whole is the
                // middle of its line).
                similar::DiffOp::Replace { old_index, old_len, new_index, new_len } if old_len == new_len => {
                    for i in 0..old_len {
                        let (a, b) = (old[old_index + i], new[new_index + i]);
                        let head = a.char_indices().zip(b.chars()).find(|((_, x), y)| x != y).map_or(a.len().min(b.len()), |((at, _), _)| at);
                        let head = (0..=head).rev().find(|n| a.is_char_boundary(*n) && b.is_char_boundary(*n)).unwrap_or(0);
                        if head > 0 {
                            runs.push(Run { source: old_at[old_index + i], shown: new_at[new_index + i], len: head });
                        }
                        let most = a.len().min(b.len()) - head;
                        let tail = a.bytes().rev().zip(b.bytes().rev()).take(most).take_while(|(x, y)| x == y).count();
                        let tail = (0..=tail).rev().find(|n| a.is_char_boundary(a.len() - n) && b.is_char_boundary(b.len() - n)).unwrap_or(0);
                        if tail > 0 {
                            runs.push(Run { source: old_at[old_index + i] + a.len() - tail, shown: new_at[new_index + i] + b.len() - tail, len: tail });
                        }
                    }
                }
                _ => {}
            }
        }
        Self { runs }
    }

    fn find(&self, at: usize, end: bool, key: impl Fn(&Run) -> usize, other: impl Fn(&Run) -> usize) -> Option<usize> {
        // The runs stand in order on both sides, so the one a byte is in,
        // and the one it closes, are found by halving: a rendered file
        // asks this of every piece it has, at every key.
        let inside = || self.runs.get(self.runs.partition_point(|r| key(r) + r.len <= at)).filter(|r| key(r) <= at && at < key(r) + r.len);
        let closes = || self.runs.get(self.runs.partition_point(|r| key(r) + r.len < at)).filter(|r| at == key(r) + r.len);
        let run = if end { closes().or_else(inside) } else { inside().or_else(closes) }?;
        Some(other(run) + (at - key(run)))
    }

    /// Where a byte of the shown text is in the file; `end` for the end
    /// of a stretch, which is taken as the close of what stands before
    /// it. None for a byte of words the file does not have.
    pub fn to_source(&self, shown: usize, end: bool) -> Option<usize> {
        self.find(shown, end, |r| r.shown, |r| r.source)
    }

    pub fn to_shown(&self, source: usize, end: bool) -> Option<usize> {
        self.find(source, end, |r| r.source, |r| r.shown)
    }

    /// A stretch of the shown text, in the file. None when either end is
    /// in words the file does not have.
    pub fn range_to_source(&self, shown: Range<usize>) -> Option<Range<usize>> {
        let start = self.to_source(shown.start, false)?;
        let end = self.to_source(shown.end, true)?;
        (start <= end).then_some(start..end)
    }

    pub fn range_to_shown(&self, source: Range<usize>) -> Option<Range<usize>> {
        let start = self.to_shown(source.start, false)?;
        let end = self.to_shown(source.end, true)?;
        (start <= end).then_some(start..end)
    }
}

/// How a find reads its query, as the raw editor's find does (the
/// vendored `SearchMatcher`): whatever the case unless asked, whole words
/// by the characters around a match, and the query a regular expression
/// or the words as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindOptions {
    pub case_insensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self { case_insensitive: true, whole_word: false, regex: false }
    }
}

/// A file's text as it reads: its bytes with the ones it does not draw
/// taken out (a span's marks, a heading's hashes, a fence, a tag), and
/// where each stretch of what is left came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub text: String,
    /// (start in `text`, start in the source, length), in order.
    runs: Vec<(usize, usize, usize)>,
    /// Where in `text` a line's end stands for what parts two cells of a table: a match ends at one.
    gaps: Vec<usize>,
}

impl Reading {
    /// `source` with `hidden` taken out. The ranges may overlap, come in
    /// any order and reach past the end; each end is held to a character's
    /// start.
    pub fn new(source: &str, hidden: &[Range<usize>]) -> Self {
        Self::parted(source, hidden, &[])
    }

    /// The same with the ranges of `apart` taken out too, each of which parts what is on its two sides: the bars between a table's cells. Read as one, a cell's last word was not whole.
    pub fn parted(source: &str, hidden: &[Range<usize>], apart: &[Range<usize>]) -> Self {
        let held = |at: usize| (0..=at.min(source.len())).rev().find(|n| source.is_char_boundary(*n)).unwrap_or(0);
        let all = hidden.iter().map(|r| (r, false)).chain(apart.iter().map(|r| (r, true)));
        let mut hidden: Vec<(Range<usize>, bool)> = all.map(|(r, parts)| (held(r.start)..held(r.end), parts)).filter(|(r, _)| r.start < r.end).collect();
        hidden.sort_by_key(|(r, _)| r.start);
        let mut out = Self::default();
        let mut at = 0;
        for (r, parts) in hidden.iter().chain(std::iter::once(&(source.len()..source.len(), false))) {
            if r.start > at {
                out.runs.push((out.text.len(), at, r.start - at));
                out.text.push_str(&source[at..r.start]);
            }
            if *parts {
                out.gaps.push(out.text.len());
                out.text.push('\n');
            }
            at = at.max(r.end);
        }
        out
    }

    /// The byte of the source the letter at `at` of the reading is.
    fn source_of(&self, at: usize) -> Option<usize> {
        let run = self.runs[..self.runs.partition_point(|r| r.0 <= at)].last()?;
        (at < run.0 + run.2).then(|| run.1 + (at - run.0))
    }

    /// A stretch of the reading in the source: from its first letter to
    /// the end of its last, the bytes hidden between them inside it.
    pub fn to_source(&self, read: Range<usize>) -> Option<Range<usize>> {
        if read.is_empty() {
            return None;
        }
        let start = self.source_of(read.start)?;
        let last = self.text[..read.end].chars().next_back()?;
        let end = self.source_of(read.end - last.len_utf8())? + last.len_utf8();
        Some(start..end)
    }

    /// The bytes hidden inside a stretch of the source, in order.
    pub fn hidden_in(&self, source: Range<usize>) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut at = source.start;
        for &(_, s, len) in &self.runs {
            if at >= source.end {
                break;
            }
            if s + len <= at {
                continue;
            }
            if s > at {
                out.push(at..s.min(source.end));
            }
            at = at.max(s + len);
        }
        if at < source.end {
            out.push(at..source.end);
        }
        out
    }
}

/// A match: where it stands in the file's text, and in what it reads as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub source: Range<usize>,
    pub read: Range<usize>,
}

/// A query read with its options, ready to find in a reading.
#[derive(Clone, Debug)]
pub struct Finder {
    query: Option<regex::Regex>,
    options: FindOptions,
    invalid: bool,
}

/// Whether a letter is of a script with no space between words: Thai, Lao,
/// Burmese, Khmer, kana and Han.
fn unspaced(c: char) -> bool {
    matches!(c, '\u{0E00}'..='\u{0EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}' | '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9F}' | '\u{20000}'..='\u{323AF}')
}

impl Finder {
    pub fn new(query: &str, options: FindOptions) -> Self {
        let pattern = if options.regex { query.to_string() } else { regex::escape(query) };
        let built = (!query.is_empty()).then(|| regex::RegexBuilder::new(&pattern).case_insensitive(options.case_insensitive).multi_line(true).build());
        Self { invalid: matches!(built, Some(Err(_))), query: built.and_then(Result::ok), options }
    }

    /// The query is a regular expression that does not parse.
    pub fn invalid(&self) -> bool {
        self.invalid
    }

    /// Every place the query is in what the text reads as, in order, and
    /// where each stands in the text. A match is never empty, and with
    /// whole words one that a word goes on past at either end is left out, as
    /// in the raw editor: Chinese and its like put no space between words, so
    /// there every place counts.
    pub fn find(&self, reading: &Reading) -> Vec<Found> {
        let Some(query) = &self.query else { return Vec::new() };
        let text = &reading.text;
        let on = |a: Option<char>, b: Option<char>| {
            let letter = |c: Option<char>| c.is_some_and(|c| (c.is_alphanumeric() || c == '_') && !unspaced(c));
            letter(a) && letter(b)
        };
        query
            .find_iter(text)
            .map(|m| m.range())
            .map(|r| r.start..reading.gaps.get(reading.gaps.partition_point(|g| *g < r.start)).map_or(r.end, |g| r.end.min(*g)))
            .filter(|r| !r.is_empty() && (!self.options.whole_word || (!on(text[..r.start].chars().next_back(), text[r.clone()].chars().next()) && !on(text[r.clone()].chars().next_back(), text[r.end..].chars().next()))))
            .filter_map(|read| Some(Found { source: reading.to_source(read.clone())?, read }))
            .collect()
    }

    /// What replaces a match: `with` as written, or for a regular
    /// expression with `$1` and `${name}` filled from the match.
    pub fn replacement(&self, reading: &Reading, found: &Found, with: &str) -> String {
        let Some(query) = self.query.as_ref().filter(|_| self.options.regex) else { return with.to_string() };
        match query.captures_at(&reading.text, found.read.start).filter(|c| c.get(0).is_some_and(|m| m.range() == found.read)) {
            Some(caps) => {
                let mut out = String::new();
                caps.expand(with, &mut out);
                out
            }
            None => with.to_string(),
        }
    }
}

/// The changes that write `with` over a match, as byte ranges of the text
/// and what goes in each. A match inside a span's words (`bold` in
/// `**bold**`, a link's words) is one change and the marks stay. A match
/// that takes a span's words whole and reaches past them takes the span,
/// marks and all (`spans` are each span's open and close marks), so no
/// mark is left without its partner. Any other mark the match crosses
/// stays where it is: the new words go in place of the match's first run
/// of letters, and its other runs go.
pub fn replace_edits(reading: &Reading, spans: &[(Range<usize>, Range<usize>)], found: &Found, with: &str) -> Vec<(Range<usize>, String)> {
    let (mut a, mut b) = (found.source.start, found.source.end);
    let mut gone: Vec<Range<usize>> = Vec::new();
    loop {
        let mut grew = false;
        for (open, close) in spans {
            if open.end >= close.start || gone.contains(open) {
                continue;
            }
            let covers = a <= open.end && close.start <= b;
            let past = a < open.start || b > close.end;
            if covers && past {
                (a, b) = (a.min(open.start), b.max(close.end));
                gone.push(open.clone());
                gone.push(close.clone());
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    // The hidden bytes inside that stay: those of no span taken whole.
    let mut kept: Vec<Range<usize>> = Vec::new();
    for h in reading.hidden_in(a..b) {
        let mut at = h.start;
        let mut cuts: Vec<&Range<usize>> = gone.iter().filter(|g| g.start < h.end && h.start < g.end).collect();
        cuts.sort_by_key(|g| g.start);
        for g in cuts {
            if g.start > at {
                kept.push(at..g.start);
            }
            at = at.max(g.end);
        }
        if at < h.end {
            kept.push(at..h.end);
        }
    }
    let mut out = Vec::new();
    let mut at = a;
    let mut first = true;
    for k in kept.iter().chain(std::iter::once(&(b..b))) {
        let words = at..k.start.max(at);
        if first {
            out.push((words, with.to_string()));
            first = false;
        } else if !words.is_empty() {
            out.push((words, String::new()));
        }
        at = at.max(k.end);
    }
    out
}

/// The tags and comments of a line of HTML, which it does not read as.
pub fn html_marks(line: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(lt) = line[i..].find('<').map(|n| n + i) {
        let rest = &line[lt..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map_or(line.len(), |e| lt + e + 3)
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            rest.find('>').map_or(line.len(), |e| lt + e + 1)
        } else {
            i = lt + 1;
            continue;
        };
        out.push(lt..end);
        i = end;
    }
    out
}

/// Where a press on drawn words falls in the markdown they were drawn
/// from: `run` is a run of words as the view drew them, `at` the byte of
/// it under the pointer, and `raw` the block's markdown. The drawn words
/// are the markdown with its marks taken out, so the place is the one in
/// `raw` whose letters before and after are most like those around `at`,
/// and of several the one as far along.
pub fn locate(raw: &str, run: &str, at: usize) -> usize {
    // The view sets inline code between spaces of its own, and a word
    // joiner in their margin at a line's edge and before a formula's room.
    let pad = |c: char| matches!(c, '\u{202f}' | '\u{2060}');
    let at = at.min(run.len());
    let before: Vec<char> = run[..(0..=at).rev().find(|n| run.is_char_boundary(*n)).unwrap_or(0)].chars().filter(|c| !pad(*c)).collect();
    let after: Vec<char> = run[(at..=run.len()).find(|n| run.is_char_boundary(*n)).unwrap_or(run.len())..].chars().filter(|c| !pad(*c)).collect();
    if after.iter().all(|c| c.is_whitespace()) {
        return raw.trim_end().len();
    }
    const MOST: usize = 24;
    let chars: Vec<(usize, char)> = raw.char_indices().collect();
    let along = before.len() as f32 / (before.len() + after.len()).max(1) as f32;
    let mut best = (0usize, f32::MAX, 0usize);
    for ix in 0..=chars.len() {
        let back = chars[..ix].iter().rev().zip(before.iter().rev()).take(MOST).take_while(|((_, a), b)| a == *b).count();
        let fore = chars[ix..].iter().zip(after.iter()).take(MOST).take_while(|((_, a), b)| a == *b).count();
        let score = back + fore;
        let far = (ix as f32 / chars.len().max(1) as f32 - along).abs();
        if score > best.0 || (score == best.0 && far < best.1) {
            best = (score, far, chars.get(ix).map_or(raw.len(), |(at, _)| *at));
        }
    }
    best.2
}

/// The lines of a file's YAML header, between its two fences and without
/// the line end before the closing one. None as `files::front_matter` has
/// none.
pub fn header_range(source: &str) -> Option<Range<usize>> {
    crate::files::front_matter(source)?;
    let lead = source.len() - source.strip_prefix('\u{feff}').unwrap_or(source).len();
    let body = &source[lead..];
    let first = body.split_inclusive('\n').next()?;
    let mut at = first.len();
    loop {
        let line = body[at..].split_inclusive('\n').next()?;
        if matches!(line.trim_end(), "---" | "...") {
            let start = lead + first.len();
            let end = lead + at;
            return Some(start..end.saturating_sub(1).max(start));
        }
        at += line.len();
    }
}

/// What stands on a block's own line before it, from the line's start:
/// an indent, a quote's marks, a list item's marker.
pub fn lead(source: &str, at: usize) -> (usize, &str) {
    let at = at.min(source.len());
    let start = source[..at].rfind('\n').map_or(0, |n| n + 1);
    (start, &source[start..at])
}

static MARKER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^((?:[ \t]*>)*[ \t]*)(?:([-*+])|(\d{1,9})([.)]))([ \t]+)(\[[ xX]\][ \t]+)?$").unwrap());

/// A list item's marker, when `lead` (what stands on a line before a
/// paragraph) is one: what stands before the marker, and what the next
/// item of the list opens with, its number one more and its box empty.
pub fn next_item(lead: &str) -> Option<(String, String)> {
    let c = MARKER.captures(lead)?;
    let before = c[1].to_string();
    let marker = match (c.get(2), c.get(3), c.get(4)) {
        (Some(bullet), _, _) => bullet.as_str().to_string(),
        (_, Some(n), Some(dot)) => format!("{}{}", n.as_str().parse::<u64>().ok()?.saturating_add(1), dot.as_str()),
        _ => return None,
    };
    let task = if c.get(6).is_some() { "[ ] " } else { "" };
    Some((before, format!("{marker} {task}")))
}

/// Where an item with nothing in it takes its words: the byte after its
/// marker and the space that follows (and its box), from `at`, where the
/// marker stands; and whether a space is still owed.
pub fn item_room(source: &str, at: usize) -> Option<(usize, bool)> {
    static OPEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(?:[-*+]|\d{1,9}[.)])([ \t]+\[[ xX]\])?([ \t]*)").unwrap());
    let c = OPEN.captures(source.get(at..)?)?;
    Some((at + c.get(0)?.end(), c.get(2).is_none_or(|s| s.is_empty())))
}

/// What goes before and after a new paragraph put at `at`, so that a
/// blank line stands between it and its neighbors and the file still
/// ends with a line end.
pub fn paragraph_room(source: &str, at: usize) -> (&'static str, &'static str) {
    let at = at.min(source.len());
    let (head, tail) = source.split_at(at);
    let before = match head.len() - head.trim_end_matches('\n').len() {
        _ if head.trim().is_empty() => "",
        0 => "\n\n",
        1 => "\n",
        _ => "",
    };
    let after = match tail.len() - tail.trim_start_matches('\n').len() {
        _ if tail.trim().is_empty() && tail.is_empty() => "\n",
        _ if tail.trim().is_empty() => "",
        0 => "\n\n",
        1 => "\n",
        _ => "",
    };
    (before, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_two_texts_share_is_counted_from_either_end() {
        let long = "word ".repeat(300);
        let other = format!("{}X{}", &long[..700], &long[701..]);
        assert_eq!((super::alike(long.as_bytes(), other.as_bytes()), super::alike_back(long.as_bytes(), other.as_bytes())), (700, 799));
        assert_eq!((super::alike(b"abc", b"ab"), super::alike_back(b"abc", b"bc"), super::alike(b"", b"a")), (2, 2, 0));
        assert_eq!(super::alike(long.as_bytes(), long.as_bytes()), long.len());
    }

    #[test]
    fn a_text_shown_as_it_is_maps_onto_itself() {
        let m = Map::new("# A\n\ntext\n", "# A\n\ntext\n");
        assert_eq!(m.range_to_source(5..9), Some(5..9));
        assert_eq!(m.to_shown(10, true), Some(10));
    }

    #[test]
    fn a_path_made_whole_moves_what_follows_it() {
        let source = "one\n\n![alt](a.png) tail\n\nlast words\n";
        let shown = "one\n\n![alt](file:///x/y/a.png) tail\n\nlast words\n";
        let m = Map::new(source, shown);
        let para = shown.find("last").unwrap()..shown.find("last").unwrap() + "last words".len();
        let back = m.range_to_source(para).unwrap();
        assert_eq!(&source[back], "last words");
        // The line holding the picture is found whole, by its ends.
        let line = shown.find("![alt]").unwrap()..shown.find(" tail").unwrap() + 5;
        assert_eq!(&source[m.range_to_source(line).unwrap()], "![alt](a.png) tail");
    }

    #[test]
    fn every_byte_is_found_where_a_walk_through_the_runs_finds_it() {
        let source = "one\n\n![a](a.png) tail\n\nmid\n\n![b](b.png)\nx ![c](c.png) y\n\n{{< include z.qmd >}}\n\nlast\n";
        let shown = "one\n\n![a](file:///p/a.png) tail\n\nmid\n\n![b](file:///p/b.png)\nx ![c](file:///p/c.png) y\n\npasted\nwords\n\nlast\n";
        let m = Map::new(source, shown);
        assert!(m.runs.len() > 4);
        let walk = |at: usize, end: bool, key: &dyn Fn(&Run) -> usize, other: &dyn Fn(&Run) -> usize| {
            let inside = |r: &&Run| key(r) <= at && at < key(r) + r.len;
            let closes = |r: &&Run| at == key(r) + r.len;
            let run = if end { m.runs.iter().find(closes).or_else(|| m.runs.iter().find(inside)) } else { m.runs.iter().find(inside).or_else(|| m.runs.iter().find(closes)) };
            run.map(|r| other(r) + (at - key(r)))
        };
        for end in [false, true] {
            for at in 0..=shown.len() {
                assert_eq!(m.to_source(at, end), walk(at, end, &|r| r.shown, &|r| r.source), "shown {at} {end}");
            }
            for at in 0..=source.len() {
                assert_eq!(m.to_shown(at, end), walk(at, end, &|r| r.source, &|r| r.shown), "source {at} {end}");
            }
        }
    }

    #[test]
    fn words_pasted_in_are_found_nowhere() {
        let source = "a\n\n{{< include x.qmd >}}\n\nb\n";
        let shown = "a\n\nfrom the other file\nmore of it\n\nb\n";
        let m = Map::new(source, shown);
        let pasted = shown.find("more").unwrap();
        assert_eq!(m.range_to_source(pasted..pasted + 4), None);
        let b = shown.rfind('b').unwrap();
        assert_eq!(&source[m.range_to_source(b..b + 1).unwrap()], "b");
    }

    #[test]
    fn a_press_on_drawn_words_is_found_past_the_marks() {
        let raw = "Some **bold** and a [link](https://and.example/a) and more";
        let run = "Some bold and a link and more";
        assert_eq!(&raw[locate(raw, run, 7)..][..2], "ld");
        // The second "and", not the one inside the address.
        let at = run.rfind("and").unwrap();
        assert_eq!(locate(raw, run, at), raw.rfind("and").unwrap());
        assert_eq!(locate(raw, run, run.len()), raw.len());
        assert_eq!(locate("## Title", "Title", 0), 3);
    }

    /// The marks of `**`, `*` and `[..](..)` spans in a line, as the
    /// editor reads them: each span's open and close.
    fn marks(text: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let mut out = Vec::new();
        for (open, close) in [("**", "**"), ("~~", "~~")] {
            let mut from = 0;
            while let Some(a) = text[from..].find(open).map(|n| n + from) {
                let Some(b) = text[a + open.len()..].find(close).map(|n| n + a + open.len()) else { break };
                out.push((a..a + open.len(), b..b + close.len()));
                from = b + close.len();
            }
        }
        let mut from = 0;
        while let Some(a) = text[from..].find('[').map(|n| n + from) {
            let Some(mid) = text[a..].find("](").map(|n| n + a) else { break };
            let end = text[mid..].find(')').map_or(text.len(), |n| n + mid + 1);
            out.push((a..a + 1, mid..end));
            from = end;
        }
        out
    }

    fn read(text: &str) -> (Reading, Vec<(Range<usize>, Range<usize>)>) {
        let spans = marks(text);
        let hidden: Vec<Range<usize>> = spans.iter().flat_map(|(o, c)| [o.clone(), c.clone()]).collect();
        (Reading::new(text, &hidden), spans)
    }

    fn find<'a>(text: &'a str, query: &str, options: FindOptions) -> Vec<&'a str> {
        let (reading, _) = read(text);
        Finder::new(query, options).find(&reading).into_iter().map(|f| &text[f.source]).collect()
    }

    fn replace(text: &str, query: &str, with: &str, nth: usize) -> String {
        let (reading, spans) = read(text);
        let found = Finder::new(query, FindOptions::default()).find(&reading).remove(nth);
        let mut out = text.to_string();
        for (r, w) in replace_edits(&reading, &spans, &found, with).into_iter().rev() {
            out.replace_range(r, &w);
        }
        out
    }

    #[test]
    fn a_find_reads_the_words_and_not_the_marks() {
        let text = "Some **bold** words and a [link](https://bold.example) here.";
        let (reading, _) = read(text);
        assert_eq!(reading.text, "Some bold words and a link here.");
        // Inside bold, and inside a link's words: the words alone.
        assert_eq!(find(text, "bold", FindOptions::default()), vec!["bold"]);
        assert_eq!(find(text, "link", FindOptions::default()), vec!["link"]);
        // The address is not read, so it is not found.
        assert!(find(text, "example", FindOptions::default()).is_empty());
        assert!(find(text, "**", FindOptions::default()).is_empty());
        // Across a hidden mark: from the first letter to the last.
        assert_eq!(find(text, "some bold", FindOptions::default()), vec!["Some **bold"]);
        assert_eq!(find(text, "bold words", FindOptions::default()), vec!["bold** words"]);
    }

    #[test]
    fn a_find_takes_case_and_words_as_the_raw_editor_does() {
        let text = "Cat **cat**alog CAT cat_x É é";
        let o = |case_insensitive, whole_word, regex| FindOptions { case_insensitive, whole_word, regex };
        assert_eq!(find(text, "cat", o(true, false, false)).len(), 4);
        assert_eq!(find(text, "cat", o(false, false, false)), vec!["cat", "cat"]);
        // "catalog" reads whole past its marks, so "cat" in it is no word.
        assert_eq!(find(text, "cat", o(true, true, false)), vec!["Cat", "CAT"]);
        assert_eq!(find(text, "é", o(true, false, false)).len(), 2);
        assert_eq!(find("世界很大 world**世界** 新世界 worlds", "世界", o(true, true, false)).len(), 3);
        assert_eq!(find("world世界 worlds", "world", o(true, true, false)).len(), 1);
        assert_eq!(find(text, "c.t", o(false, false, true)), vec!["cat", "cat"]);
        assert!(Finder::new("c(", o(true, false, true)).invalid());
        assert!(!Finder::new("c(", o(true, false, false)).invalid());
        assert!(find(text, "", FindOptions::default()).is_empty());
        // A regular expression that matches nothing finds no empty matches.
        assert!(find("abc", "x*", o(true, false, true)).is_empty());
    }

    #[test]
    fn a_regular_expression_fills_its_groups() {
        let text = "a **cat** sat";
        let (reading, _) = read(text);
        let finder = Finder::new("(c)at", FindOptions { regex: true, ..Default::default() });
        let found = finder.find(&reading);
        assert_eq!(finder.replacement(&reading, &found[0], "[$1]"), "[c]");
    }

    #[test]
    fn a_replace_keeps_the_marks_around_its_words() {
        assert_eq!(replace("Some **bold** words", "bold", "strong", 0), "Some **strong** words");
        assert_eq!(replace("a [link](https://x.example) b", "link", "page", 0), "a [page](https://x.example) b");
        assert_eq!(replace("Some **bold** words", "old", "OLD", 0), "Some **bOLD** words");
        // A span taken whole with more goes with its marks.
        assert_eq!(replace("Some **bold** words", "some bold", "One", 0), "One words");
        assert_eq!(replace("Some **bold** words", "bold words", "x", 0), "Some x");
        assert_eq!(replace("go [here](https://x.example) now", "here now", "there", 0), "go there");
        // A span the match only begins in keeps its marks and the rest of its words.
        assert_eq!(replace("Some **bold text** here", "some bold", "One", 0), "One** text** here");
        // Plain words, and the second of two.
        assert_eq!(replace("one two one", "one", "1", 1), "one two 1");
    }

    #[test]
    fn a_reading_maps_its_bytes_to_the_text() {
        let text = "## 標題 **粗**";
        let reading = Reading::new(text, &[0..3, 10..12, 15..17]);
        assert_eq!(reading.text, "標題 粗");
        let at = reading.text.find('粗').unwrap();
        assert_eq!(&text[reading.to_source(at..at + 3).unwrap()], "粗");
        assert_eq!(reading.hidden_in(0..text.len()), vec![0..3, 10..12, 15..17]);
        assert_eq!(reading.hidden_in(3..15), vec![10..12]);
        assert!(reading.to_source(0..0).is_none());
    }

    #[test]
    fn html_reads_as_its_words() {
        let line = r#"<p align="center"><b>Pingfan</b> 1 < 2 <!-- note --></p>"#;
        let marks = html_marks(line);
        let reading = Reading::new(line, &marks);
        assert_eq!(reading.text, "Pingfan 1 < 2 ");
    }

    #[test]
    fn the_header_is_its_lines_between_the_fences() {
        let source = "---\ntitle: A\nauthor: B\n---\n\ntext\n";
        assert_eq!(&source[header_range(source).unwrap()], "title: A\nauthor: B");
        assert_eq!(header_range("text\n"), None);
    }

    #[test]
    fn the_next_item_opens_as_this_one_does() {
        assert_eq!(next_item("- "), Some((String::new(), "- ".into())));
        assert_eq!(next_item("  3. "), Some(("  ".into(), "4. ".into())));
        assert_eq!(next_item("> * [x] "), Some(("> ".into(), "* [ ] ".into())));
        assert_eq!(next_item("text "), None);
        assert_eq!(item_room("- \nnext", 0), Some((2, false)));
        assert_eq!(item_room("-\n", 0), Some((1, true)));
    }

    #[test]
    fn a_new_paragraph_gets_a_blank_line_each_side() {
        assert_eq!(paragraph_room("a\n\nb\n", 3), ("", "\n\n"));
        assert_eq!(paragraph_room("a\n", 2), ("\n", "\n"));
        assert_eq!(paragraph_room("a", 1), ("\n\n", "\n"));
        assert_eq!(paragraph_room("", 0), ("", "\n"));
    }
}
