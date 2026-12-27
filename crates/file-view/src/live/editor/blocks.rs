//! What a key changes at the start and the ends of a text's blocks: a
//! list's items a level in or out and numbered again, two lines joined,
//! marks put round the words of several blocks, a block put on lines of
//! its own. Pure text and its reading, so it is tested with no window; the
//! editor makes each one step of undo.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use super::super::lines::{list_line, quote_line, Doc, ListKind, Pos};
use super::super::markdown::{Analysis, LineKind, ListMark, Span, SpanKind};

/// Changes of a text, each from a place to a place, in the text as it is.
pub(super) type Changes = Vec<(Pos, Pos, String)>;

// -- numbers ----------------------------------------------------------------

/// The number an item is written with, and where it stands in its line.
pub(super) fn number_of(doc: &Doc, a: &Analysis, line: usize) -> Option<(u64, Range<usize>)> {
    number_in(doc.line(line), a, line)
}

fn number_in(text: &str, a: &Analysis, line: usize) -> Option<(u64, Range<usize>)> {
    let mark = a.lines.get(line)?.list.as_ref()?;
    let written = text.get(mark.marker.clone())?;
    let digits = written.bytes().take_while(u8::is_ascii_digit).count();
    Some((written[..digits].parse().ok()?, mark.marker.start..mark.marker.start + digits))
}

/// Whether the list an item is in has one number on every item, as many
/// write one (`1.` each time) for a page to count. The next has it too. Two
/// items say nothing yet: the second may be a count begun again.
pub(super) fn one_number(doc: &Doc, a: &Analysis, line: usize) -> bool {
    let Some(list) = a.lists.iter().find(|l| l.ordered && l.items.contains(&line)) else { return false };
    let first = list.items.first().and_then(|l| number_of(doc, a, *l)).map(|n| n.0);
    list.items.len() > 2 && list.items.iter().all(|l| number_of(doc, a, *l).map(|n| n.0) == first)
}

/// An item's number as a text had it, and which one it counts on from.
#[derive(Clone, Copy, Debug)]
struct Numbered {
    n: u64,
    depth: usize,
    /// The item before it in its list.
    before: Option<usize>,
    /// Its number is the next after that one's. An item for which it is not
    /// begins a count of its own, at the number it was given.
    goes_on: bool,
}

/// The numbered items of a text, by their lines, and the text's lines.
#[derive(Clone, Debug, Default)]
pub(super) struct Numbers {
    items: BTreeMap<usize, Numbered>,
    lines: usize,
}

impl Numbers {
    /// Those of `text`, which `a` is the reading of.
    pub fn of(text: &str, a: &Analysis) -> Self {
        let mut items = BTreeMap::new();
        let line = |l: usize| -> &str {
            let from = a.line_starts.get(l).copied().unwrap_or(0);
            let to = a.line_starts.get(l + 1).map_or(text.len(), |e| e - 1);
            text.get(from..to).unwrap_or("")
        };
        for list in a.lists.iter().filter(|l| l.ordered) {
            let mut before: Option<(usize, u64)> = None;
            for &l in &list.items {
                let Some((n, _)) = number_in(line(l), a, l) else { continue };
                let depth = a.lines[l].list.as_ref().map_or(0, |m| m.depth);
                items.insert(l, Numbered { n, depth, before: before.map(|b| b.0), goes_on: before.is_some_and(|b| b.1 + 1 == n) });
                before = Some((l, n));
            }
        }
        Self { items, lines: a.line_starts.len() }
    }

    /// Whether they are of a text of as many lines.
    pub fn as_long_as(&self, doc: &Doc) -> bool {
        self.lines == doc.line_count()
    }
}

/// The lines a change is in, of the text before it and of the text after:
/// those that are not the same from either end. From the foot first: of two
/// empty items one of which ↩ just made, the new one is the upper.
pub(super) fn lines_changed(was: &str, now: &str) -> (Range<usize>, Range<usize>) {
    let (was, now): (Vec<&str>, Vec<&str>) = (was.split('\n').collect(), now.split('\n').collect());
    let foot = was.iter().rev().zip(now.iter().rev()).take_while(|(a, b)| a == b).count();
    let head = was[..was.len() - foot].iter().zip(&now[..now.len() - foot]).take_while(|(a, b)| a == b).count();
    (head..was.len() - foot, head..now.len() - foot)
}

/// The same for changes made at several carets at once, each by itself: the
/// stretches of the text before it, in order, with how long each is now, and
/// where that text's lines began.
pub(super) fn lines_changed_at(was: &str, now: &str, starts: &[usize], made: &[(Range<usize>, usize)]) -> Vec<Changed> {
    let line = |at: usize| starts.partition_point(|s| *s <= at).saturating_sub(1);
    let mut out: Vec<Changed> = Vec::new();
    let (mut by, mut down) = (0isize, 0isize);
    for (range, len) in made {
        let at = range.start.saturating_add_signed(by);
        let put = now.get(at..at + len).map_or(0, |put| put.matches('\n').count());
        let (a, b) = (line(range.start), line(range.end));
        let from = a.saturating_add_signed(down);
        match out.last_mut().filter(|(old, _)| a < old.end) {
            Some((old, new)) => (old.end, new.end) = (b + 1, from + put + 1),
            None => out.push((a..b + 1, from..from + put + 1)),
        }
        by += *len as isize - range.len() as isize;
        down += put as isize - (b - a) as isize;
    }
    let (was, now): (Vec<&str>, Vec<&str>) = (was.split('\n').collect(), now.split('\n').collect());
    for (old, new) in &mut out {
        let (Some(a), Some(b)) = (was.get(old.clone()), now.get(new.clone())) else { continue };
        let (from, to) = lines_changed(&a.join("\n"), &b.join("\n"));
        (*old, *new) = (old.start + from.start..old.start + from.end, new.start + to.start..new.start + to.end);
    }
    out
}

/// The lines a change is in, before it and after it.
pub(super) type Changed = (Range<usize>, Range<usize>);

/// A number half taken out or half typed (". words"): its line is an item
/// yet, and those under it wait.
fn half_marked(text: &str) -> bool {
    let at = quote_line(text).map_or(0, |(_, at)| at);
    let t = text[at..].trim_start_matches([' ', '\t']);
    let t = t.trim_start_matches(|c: char| c.is_ascii_digit());
    t.starts_with(['.', ')'])
}

/// The numbers of a text's lists put right after a change of it. A number is
/// the file's as it is written, and one a person typed is let be: the items
/// under it that counted on from the one before go on from the new number.
/// So an item put in, taken out or moved leaves a count that has no gap, a
/// count begun again in the middle of a list stays so, and a list the
/// change did not reach is not touched.
///
/// `was` is the text before, `changed` the lines the change is in, before and
/// after, one for each place it was made at. `moved` for items taken a level in or out, which join
/// the count they come to.
pub(super) fn renumbered(was: &Numbers, doc: &Doc, a: &Analysis, changed: &[Changed], moved: bool) -> Changes {
    // A line's place after the change; none for one that is gone. Where as
    // many lines were changed as there were, each is the one it was; else
    // the first is the one the change began in.
    let after = |l: usize| -> Option<usize> {
        let n = changed.partition_point(|(old, _)| old.start <= l);
        let Some((old, new)) = n.checked_sub(1).map(|n| &changed[n]) else { return Some(l) };
        match () {
            _ if l >= old.end => Some(l - old.end + new.end),
            _ if old.len() == new.len() || (l == old.start && !new.is_empty()) => Some(l - old.start + new.start),
            _ => None,
        }
    };
    let before: HashMap<usize, usize> = was.items.keys().filter_map(|&l| Some((after(l)?, l))).collect();
    // The numbers as they come out, by line.
    let mut is: HashMap<usize, u64> = HashMap::new();
    let mut out = Vec::new();
    for list in a.lists.iter().filter(|l| l.ordered) {
        let mut above: Option<usize> = None;
        for &line in &list.items {
            let Some((n, at)) = number_of(doc, a, line) else { continue };
            // An item the change left alone: its line, or its number.
            let kept = before.get(&line).map(|l| was.items[l]).filter(|w| !changed.iter().any(|(_, new)| new.contains(&line)) || w.n == n);
            let next = above.map(|l| is[&l] + 1);
            let want = match kept {
                // One of several made at once goes on from the item over it, whose
                // own number another put on.
                None if changed.len() > 1 && above.and_then(|l| before.get(&l)).is_some_and(|l| was.items[l].n + 1 == n) => next.unwrap_or(n),
                // Made, or its number typed.
                None => n,
                Some(w) if !w.goes_on => match next {
                    Some(next) if moved && w.before.is_none() => next,
                    _ => w.n,
                },
                Some(w) => {
                    // What it counted on from: still an item at its level, a
                    // line whose number is being typed, or gone.
                    let stands = |l: usize| {
                        let to = after(l)?;
                        let depth = a.lines.get(to)?.list.as_ref().filter(|m| matches!(m.kind, ListKind::Ordered(_))).map(|m| m.depth);
                        match depth {
                            Some(d) => (d == was.items[&l].depth).then_some(true),
                            None => half_marked(doc.line(to)).then_some(false),
                        }
                    };
                    let mut from = w.before;
                    let mut head = None;
                    let mut found = None;
                    while let Some(l) = from {
                        found = stands(l);
                        if found.is_some() {
                            break;
                        }
                        let gone = was.items[&l];
                        if !gone.goes_on {
                            head = Some(gone.n);
                            break;
                        }
                        from = gone.before;
                    }
                    match (found, head) {
                        (Some(false), _) => w.n,
                        // The whole of the count over it is gone: it is the
                        // count's first now, at the number that had.
                        (_, Some(first)) if !moved || next.is_none() => first,
                        _ => next.unwrap_or(w.n),
                    }
                }
            };
            is.insert(line, want);
            if want != n {
                out.push((Pos::new(line, at.start), Pos::new(line, at.end), want.to_string()));
            }
            above = Some(line);
        }
    }
    out
}

/// Whether a change may have made, moved or taken an item of a list: `was`
/// is the text before it, `start`, `old_end` and `new_end` where the two
/// differ. Not one among one line's own words.
pub(super) fn reshaped(was: &str, doc: &Doc, start: usize, old_end: usize, new_end: usize) -> bool {
    let (from, to) = (doc.pos_of(start), doc.pos_of(new_end));
    if from.line == to.line && !was[start..old_end].contains('\n') {
        let line_start = was[..start].rfind('\n').map_or(0, |i| i + 1);
        let old = was[line_start..].split('\n').next().unwrap_or("");
        let words = |text: &str| {
            let at = quote_line(text).map_or(0, |(_, at)| at);
            list_line(&text[at..]).map(|i| at + i.indent.len() + i.marker.len())
        };
        let (old, new) = (words(old), words(doc.line(from.line)));
        if old == new && old.is_none_or(|at| from.col >= at) {
            return false;
        }
    }
    true
}

// -- a level in, a level out --------------------------------------------------

/// The item above `line` in its own list, and the item it is under.
fn above(a: &Analysis, line: usize, depth: usize) -> (Option<usize>, Option<usize>) {
    for l in (0..line).rev() {
        let info = &a.lines[l];
        match &info.list {
            Some(m) if m.depth == depth => return (Some(l), None),
            Some(m) if m.depth < depth => return (None, Some(l)),
            Some(_) => {}
            None if info.list_depth > 0 || info.kind == LineKind::Blank => {}
            None => return (None, None),
        }
    }
    (None, None)
}

/// A list's items a level in (`further`) or out, those of `lines`. An item
/// goes in under the one above it in its list, as deep as what is already
/// there: with none above it there is nothing to be under, and an indent
/// would make code of it. Out, it stands where the item it was under
/// stands. A number is the next of the list it comes to.
pub(super) fn shifted(doc: &Doc, a: &Analysis, lines: Range<usize>, further: bool) -> Changes {
    let mark = |l: usize| -> Option<&ListMark> { a.lines.get(l)?.list.as_ref() };
    let body = |l: usize| quote_line(doc.line(l)).map_or(0, |(_, at)| at);
    let indent = |l: usize| {
        let text = &doc.line(l)[body(l)..];
        text[..text.len() - text.trim_start_matches([' ', '\t']).len()].to_string()
    };
    let columns = |s: &str| s.bytes().fold(0usize, |c, b| if b == b'\t' { (c / 4 + 1) * 4 } else { c + 1 });
    let mut out: Changes = Vec::new();
    // The items moved, each with what its line's start took: an item under
    // one that moved moves with it, by the same.
    let mut moved: Vec<(usize, usize, Result<String, usize>)> = Vec::new();
    for l in lines {
        let Some(m) = mark(l) else { continue };
        let (over, under) = above(a, l, m.depth);
        let with = moved.iter().rev().find(|(at, depth, _)| Some(*at) == under || (Some(*at) == over && *depth == m.depth)).map(|(_, _, by)| by.clone());
        // Where the list it comes to goes on from: the item before it there.
        let mut before = None;
        let own = indent(l);
        let by = if further {
            if with.is_none() && over.is_none() {
                continue;
            }
            // The last of the items the one above has already.
            let child = over.and_then(|o| (o + 1..l).rev().find(|c| mark(*c).is_some_and(|c| c.depth == m.depth + 1)));
            before = child;
            with.unwrap_or_else(|| {
                Ok(match child.map(indent) {
                    Some(there) if there.ends_with(&own) && there.len() > own.len() => there[..there.len() - own.len()].to_string(),
                    Some(there) if columns(&there) > columns(&own) => " ".repeat(columns(&there) - columns(&own)),
                    _ => "\t".to_string(),
                })
            })
        } else {
            before = before.or(under);
            let cut = match under.map(indent) {
                Some(there) if own.starts_with(&there) => own.len() - there.len(),
                _ if own.starts_with('\t') => 1,
                _ => (own.len() - own.trim_start_matches(' ').len()).min(4),
            };
            if cut == 0 {
                continue;
            }
            match with {
                Some(Err(n)) => Err(n.min(own.len())),
                _ => Err(cut),
            }
        };
        // Items moved together go on from one another, which the numbering
        // after the change sees to; the first says where from. A list that
        // opens under words has to open at 1, or it is more of those words.
        let first = !moved.iter().any(|(_, depth, _)| *depth == m.depth);
        if let (true, Some((n, digits))) = (first, number_of(doc, a, l)) {
            let next = match before.and_then(|b| Some((b, number_of(doc, a, b)?.0))) {
                Some((b, n)) if one_number(doc, a, b) => n,
                Some((_, n)) => n + 1,
                None if further => 1,
                None => n,
            };
            if next != n {
                out.push((Pos::new(l, digits.start), Pos::new(l, digits.end), next.to_string()));
            }
        }
        // After the number, which it may begin at the same place as.
        let at = body(l);
        match &by {
            Ok(put) => out.push((Pos::new(l, at), Pos::new(l, at), put.clone())),
            Err(cut) => out.push((Pos::new(l, at), Pos::new(l, at + cut), String::new())),
        }
        moved.push((l, m.depth, by));
    }
    out
}

// -- lines joined -------------------------------------------------------------

/// Where ⌦ at `at`, a line's end, stops in the line after it: where that
/// line's own words begin, so the marker, the indent or the marks it began
/// with do not come among the words over it. To an empty line the one after
/// comes up as it is.
pub(super) fn joined(doc: &Doc, a: &Analysis, at: Pos) -> Pos {
    let next = Pos::new(at.line + 1, 0);
    let (Some(here), Some(info)) = (a.lines.get(at.line), a.lines.get(at.line + 1)) else { return next };
    if !matches!(here.kind, LineKind::Text | LineKind::Heading(_)) || !matches!(info.kind, LineKind::Text | LineKind::Heading(_)) {
        return next;
    }
    Pos::new(next.line, words_of(doc, a, next.line).start)
}

/// What ⌫ takes where a line's words begin, or before its quote's marks: a
/// heading's marks, which leave the words a paragraph, or a quote's, with the
/// line's end over them where the line over it is in the quote too. None
/// elsewhere.
pub(super) fn marks_gone(doc: &Doc, a: &Analysis, at: Pos) -> Option<(Pos, Pos)> {
    let text = doc.line(at.line);
    let info = a.lines.get(at.line)?;
    let (depth, body) = quote_line(text).filter(|_| info.quote_depth > 0).unwrap_or((0, 0));
    if let LineKind::Heading(_) = info.kind {
        let (rest, body) = quote_line(text).map_or((text, 0), |(_, at)| (&text[at..], at));
        let words = rest.trim_start_matches(['#', '=']);
        let end = text.len() - words.trim_start_matches(' ').len();
        return (words.len() < rest.len() && words.starts_with(' ') && at.col == end).then(|| (Pos::new(at.line, body), Pos::new(at.line, end)));
    }
    if depth == 0 || (at.col != body && at.col != 0) || !info.lead.is_empty() {
        return None;
    }
    let over = at.line.checked_sub(1).filter(|l| quote_line(doc.line(*l)).is_some_and(|(d, _)| d == depth) && a.lines[*l].quote_depth > 0);
    match over {
        Some(l) => Some((Pos::new(l, doc.line(l).len()), Pos::new(at.line, body))),
        None if at.col == 0 => None,
        None => Some((Pos::new(at.line, 0), Pos::new(at.line, body))),
    }
}

/// Where a line's own words are: past the marks it opens with (a quote's, a
/// heading's, a list's marker, an indent) and before those it closes with.
fn words_of(doc: &Doc, a: &Analysis, line: usize) -> Range<usize> {
    let (info, len) = (&a.lines[line], doc.line(line).len());
    let mut from = info.list.as_ref().map_or(0, |m| m.marker.end).max(info.lead.end);
    let mut to = len;
    for m in &info.marks {
        if m.start <= from {
            from = from.max(m.end);
        } else {
            to = m.start;
            break;
        }
    }
    from.min(len)..to.max(from.min(len))
}

// -- marks round words --------------------------------------------------------

/// The words from `a` to `b` that marks go round, a run for each block they
/// are in, as bytes of the text: marks do not reach from one paragraph, one
/// item or one cell to the next. A paragraph written over several lines is
/// one run, but in Typst and LaTeX (`by_line`), whose marks this editor
/// reads a line at a time. Code, a header and what is no words have none.
pub(super) fn runs(doc: &Doc, an: &Analysis, a: Pos, b: Pos, by_line: bool) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    // Whether the run before ends with its line, a paragraph's that goes on.
    let mut goes_on = false;
    for line in a.line..=b.line {
        let Some(info) = an.lines.get(line) else { break };
        let text = doc.line(line);
        let start = doc.offset_of(Pos::new(line, 0));
        let (from, to) = (if line == a.line { a.col } else { 0 }, if line == b.line { b.col } else { text.len() });
        let mut push = |r: Range<usize>, joins: bool| {
            let (r0, r1) = (r.start.max(from), r.end.min(to));
            let Some(words) = text.get(r0..r1.max(r0)).filter(|w| !w.trim().is_empty()) else { return false };
            let r0 = r0 + words.len() - words.trim_start().len();
            let r1 = r0 + words.trim().len();
            match out.last_mut().filter(|_| joins) {
                Some(last) => last.end = start + r1,
                None => out.push(start + r0..start + r1),
            }
            true
        };
        goes_on = match &info.kind {
            LineKind::Text | LineKind::Heading(_) => {
                let plain = info.kind == LineKind::Text && info.quote_depth == 0 && info.lead.is_empty() && !by_line;
                let joins = goes_on && plain && info.list.is_none();
                push(words_of(doc, an, line), joins) && plain
            }
            LineKind::TableFirst(t) | LineKind::TableRow(t) => {
                for cell in an.tables.get(*t).and_then(|t| t.cells.get(t.row_of(line)?)).into_iter().flatten() {
                    push(cell.clone(), false);
                }
                false
            }
            _ => false,
        };
    }
    out
}

/// The changes that put `marks` round each run, or take them off when every
/// run has them already, and where the words stand after. A span of the
/// kind inside a run or reaching into it becomes part of the one round it.
pub(super) fn marked(doc: &Doc, spans: &[Span], runs: &[Range<usize>], kind: &SpanKind, marks: (&str, &str)) -> (Changes, Range<usize>) {
    let around = |r: &Range<usize>| spans.iter().filter(|s| s.kind == *kind && s.range.start <= r.start && r.end <= s.range.end).min_by_key(|s| s.range.len());
    let mut edits: Vec<(Range<usize>, &str)> = Vec::new();
    let off = runs.iter().all(|r| around(r).is_some());
    let mut ends = runs.first().map_or(0, |r| r.start)..runs.last().map_or(0, |r| r.end);
    for run in runs {
        match around(run) {
            Some(s) if off => {
                for m in [&s.open, &s.close] {
                    if !edits.iter().any(|(r, _)| r == m) {
                        edits.push((m.clone(), ""));
                    }
                }
            }
            Some(_) => {}
            None => {
                let mut run = run.clone();
                let mut inner: Vec<&Span> = Vec::new();
                while let Some(s) = spans.iter().find(|s| s.kind == *kind && s.range.start < run.end && run.start < s.range.end && !inner.iter().any(|i| i.range == s.range)) {
                    run = run.start.min(s.range.start)..run.end.max(s.range.end);
                    inner.push(s);
                }
                // What is taken out at a place before what goes in there.
                edits.extend(inner.iter().flat_map(|s| [(s.open.clone(), ""), (s.close.clone(), "")]));
                edits.push((run.start..run.start, marks.0));
                edits.push((run.end..run.end, marks.1));
                ends = ends.start.min(run.start)..ends.end.max(run.end);
            }
        }
    }
    // Where a byte stands after the changes; one at which something is put
    // in stands after it when `past`.
    let after = |at: usize, past: bool| {
        let mut shift = 0isize;
        for (r, put) in &edits {
            if r.end < at || (r.end == at && (past || !r.is_empty())) {
                shift += put.len() as isize - r.len() as isize;
            } else if r.start < at {
                shift -= (at - r.start) as isize;
            }
        }
        (at as isize + shift).max(0) as usize
    };
    let stands = after(ends.start, true)..after(ends.end, false);
    (edits.into_iter().map(|(r, put)| (doc.pos_of(r.start), doc.pos_of(r.end), put.to_string())).collect(), stands)
}

// -- a block on lines of its own ----------------------------------------------

/// Whether what a notebook's code printed stands right under the line it ends
/// on, and is the code's.
pub(super) fn printed_under(doc: &Doc, last: usize) -> bool {
    file_core::notebook::output_of(doc.line(last + 1)).is_some()
}

/// A block put in at a selection's end: in place of the empty line it is
/// on, else under its line, whose words stay whole, and after the whole of
/// a table, a block of code or of HTML, or the file's header. What the change reaches, what goes there and
/// the line the block begins on. Words right under it have a blank line
/// between, since a table would take them for one more row, and so has the
/// block and the words over it.
pub(super) fn put_block(doc: &Doc, a: &Analysis, at: Pos, text: &str) -> (Pos, Pos, String, usize) {
    let blank = |l: usize| doc.line(l).trim().is_empty();
    let header = |l: usize| a.lines.get(l).is_some_and(|i| matches!(i.kind, LineKind::FrontMatter | LineKind::FrontMatterEdge));
    let last = a
        .table_at(at.line)
        .map(|t| t.last)
        .or_else(|| a.code_block_at(at.line).map(|c| c.last + usize::from(printed_under(doc, c.last))))
        .or_else(|| a.html_block_at(at.line).map(|h| h.last))
        .or_else(|| header(at.line).then(|| (at.line..a.lines.len()).take_while(|l| header(*l)).last()).flatten())
        .unwrap_or(at.line);
    let foot = Pos::new(last, doc.line(last).len());
    let from = if blank(last) { Pos::new(last, 0) } else { foot };
    // Pandoc, and so Quarto, reads a table only with a blank line over it.
    let lead = match blank(last) {
        true if last == 0 || blank(last - 1) => "",
        true => "\n",
        false => "\n\n",
    };
    let trail = match last + 1 >= doc.line_count() {
        true => "\n",
        false if !blank(last + 1) => "\n",
        false => "",
    };
    let first = from.line + lead.len();
    (from, foot, format!("{lead}{text}{trail}"), first)
}

/// Whether words put in at `at` would be one more row of the table right
/// over it: on the empty line under one, which is where a person goes to
/// write on after it. They take a line's end before them.
pub(super) fn under_table(doc: &Doc, a: &Analysis, at: Pos, words: &str) -> bool {
    at.line > 0 && a.table_at(at.line - 1).is_some() && doc.line(at.line).trim().is_empty() && !words.trim().is_empty() && !words.starts_with(['|', '\n'])
}

/// What a new line of the same block begins with: a quote's marks, and the
/// indent of a list's item or a fence. Empty for one that has none.
pub(super) fn prefix(doc: &Doc, a: &Analysis, line: usize) -> String {
    let text = doc.line(line);
    let lead = a.lines.get(line).map_or(0, |i| i.lead.end);
    match quote_line(text) {
        Some((depth, _)) => {
            let indent = text.len() - text.trim_start_matches(' ').len();
            // An indent past the marks is an item's in the quote.
            let own = text.get(..lead).filter(|own| own.contains('>')).map(str::to_string);
            own.unwrap_or_else(|| format!("{}{}", &text[..indent], "> ".repeat(depth)))
        }
        None => text.get(..lead).unwrap_or("").to_string(),
    }
}

/// Whether an item's own marker says it is a task, and where its box's one
/// letter stands in the line.
pub(super) fn task_box(doc: &Doc, a: &Analysis, line: usize) -> Option<(bool, Range<usize>)> {
    let mark = a.lines.get(line)?.list.as_ref()?;
    let ListKind::Task(done) = mark.kind else { return None };
    let open = doc.line(line).get(mark.marker.clone())?.rfind('[')?;
    let at = mark.marker.start + open + 1;
    Some((done, at..at + 1))
}

#[cfg(test)]
mod tests {
    use super::super::super::lines::Sel;
    use super::super::super::markdown::analyze;
    use super::*;

    fn done(text: &str, changes: Changes) -> String {
        let mut doc = Doc::from_text(text);
        doc.replace_many(changes, Sel::default(), Sel::default());
        doc.text()
    }

    /// The text once a change from `was` to `now` had its lists numbered.
    fn numbered(was: &str, now: &str) -> String {
        settled(was, now, false)
    }

    fn settled(was: &str, now: &str, moved: bool) -> String {
        let (start, old_end, new_end) = super::super::changed(was, now);
        let (doc, a) = (Doc::from_text(now), analyze(now));
        if !reshaped(was, &doc, start, old_end, new_end) {
            return now.to_string();
        }
        done(now, renumbered(&Numbers::of(was, &analyze(was)), &doc, &a, &[lines_changed(was, now)], moved))
    }

    /// The text once these were put in at several places of `was` at once.
    fn put_at(was: &str, puts: &[(&str, &str)]) -> String {
        let (mut now, mut made) = (String::new(), Vec::new());
        let mut from = 0;
        for (after, put) in puts {
            let at = was.find(after).unwrap() + after.len();
            now.push_str(&was[from..at]);
            now.push_str(put);
            made.push((at..at, put.len()));
            from = at;
        }
        now.push_str(&was[from..]);
        let (before, doc, a) = (analyze(was), Doc::from_text(&now), analyze(&now));
        done(&now, renumbered(&Numbers::of(was, &before), &doc, &a, &lines_changed_at(was, &now, &before.line_starts, &made), false))
    }

    #[test]
    fn a_count_goes_on_past_items_put_in_at_several_carets() {
        assert_eq!(put_at("1. a\n2. b\n3. c\n\nw\n\n1. x\n2. y", &[(" a", "\n2. "), (" x", "\n2. ")]), "1. a\n2. \n3. b\n4. c\n\nw\n\n1. x\n2. \n3. y");
        // One under the other, and a letter elsewhere that moves none.
        assert_eq!(put_at("1. a\n2. b\n3. c\n7. d", &[(" a", "\n2. "), (" b", "\n3. "), (" d", "e")]), "1. a\n2. \n3. b\n4. \n5. c\n7. de");
    }

    #[test]
    fn a_number_is_the_one_that_was_typed() {
        // A count begun again in a list, and what is under it goes on.
        assert_eq!(numbered("1. a\n2. b\n3. c\n", "1. a\n2. b\n3. c\n1. "), "1. a\n2. b\n3. c\n1. ");
        assert_eq!(numbered("1. a\n2. b\n3. c\n4. d", "1. a\n2. b\n1. c\n4. d"), "1. a\n2. b\n1. c\n2. d");
        assert_eq!(numbered("1. a\n2. b", "5. a\n2. b"), "5. a\n6. b");
        // Any number, whatever is over it.
        assert_eq!(numbered("w:\n1. a\nw:\n2. b\nw:\n1.", "w:\n1. a\nw:\n2. b\nw:\n1. "), "w:\n1. a\nw:\n2. b\nw:\n1. ");
        assert_eq!(numbered("w:\n7.", "w:\n7. "), "w:\n7. ");
        // A count begun again stays one when the list over it changes.
        assert_eq!(numbered("1. a\n2. b\n1. c\n2. d", "1. a\n2. \n2. b\n1. c\n2. d"), "1. a\n2. \n3. b\n1. c\n2. d");
        assert_eq!(numbered("1. a\n2. b\n1. c\n2. d", "1. a\n1. c\n2. d"), "1. a\n1. c\n2. d");
        // Pasted as it is, and the list goes on after it.
        assert_eq!(numbered("1. a\n2. b", "1. a\n5. x\n6. y\n2. b"), "1. a\n5. x\n6. y\n7. b");
    }

    #[test]
    fn a_count_has_no_gap_after_a_change() {
        // Its first gone, the next is the first, in the middle of a list too.
        assert_eq!(numbered("1. a\n2. b\n3. c", "2. b\n3. c"), "1. b\n2. c");
        assert_eq!(numbered("1. a\n1. x\n2. y\n3. z", "1. a\n2. y\n3. z"), "1. a\n1. y\n2. z");
        // Two gone at once; one split, one joined to the line over it.
        assert_eq!(numbered("1. a\n2. b\n3. c\n4. d", "1. a\n4. d"), "1. a\n2. d");
        assert_eq!(numbered("1. ab\n2. c", "1. a\n2. b\n2. c"), "1. a\n2. b\n3. c");
        assert_eq!(numbered("1. a\n2. b\n3. c", "1. ab\n3. c"), "1. ab\n2. c");
        // ↩ on an empty item ends it.
        assert_eq!(numbered("1. a\n2. \n3. c", "1. a\n\n3. c"), "1. a\n\n2. c");
        // Of empty items the upper is the new one.
        assert_eq!(numbered("1. \n2. ", "1. \n2. \n2. "), "1. \n2. \n3. ");
        // The number half out: what is under it waits.
        assert_eq!(numbered("1. a\n2. b\n3. c", "1. a\n. b\n3. c"), "1. a\n. b\n3. c");
        // Words put between two items part the list and move no number.
        assert_eq!(numbered("1. a\n2. b", "1. a\n\nw\n\n2. b"), "1. a\n\nw\n\n2. b");
    }

    #[test]
    fn items_moved_join_the_count_they_come_to() {
        assert_eq!(settled("1. a\n2. b\n\t1. c\n3. d", "1. a\n\t1. b\n\t1. c\n3. d", true), "1. a\n\t1. b\n\t2. c\n2. d");
        assert_eq!(settled("1. a\n\t1. b\n\t2. c\n2. d", "1. a\n2. b\n\t2. c\n2. d", true), "1. a\n2. b\n\t1. c\n3. d");
        assert_eq!(settled("1. a\n2. b\n3. c\n4. d", "1. a\n\t1. b\n\t3. c\n4. d", true), "1. a\n\t1. b\n\t2. c\n2. d");
    }

    #[test]
    fn only_a_list_a_change_reached_is_numbered_again() {
        // A letter typed elsewhere, or among an item's words, moves no number.
        assert_eq!(numbered("A\n\n3. x\n7. y", "Ab\n\n3. x\n7. y"), "Ab\n\n3. x\n7. y");
        assert_eq!(numbered("3. x\n7. y", "3. xx\n7. y"), "3. xx\n7. y");
        // An item more, one less, one gone in.
        assert_eq!(numbered("1. a\n2. b\n\nw\n\n5. x\n5. y\n9. z", "1. a\n2. \n2. b\n\nw\n\n5. x\n5. y\n9. z"), "1. a\n2. \n3. b\n\nw\n\n5. x\n5. y\n9. z");
        assert_eq!(numbered("1. a\n2. b\n3. c", "1. a\n3. c"), "1. a\n2. c");
        assert_eq!(numbered("1. a\n2. b\n3. c", "1. a\n\t1. b\n3. c"), "1. a\n\t1. b\n2. c");
        // One number on every item stays.
        assert_eq!(numbered("1. a\n1. b", "1. a\n1. \n1. b"), "1. a\n1. \n1. b");
        let same = |text: &str| one_number(&Doc::from_text(text), &analyze(text), 0);
        assert!(same("1. a\n1. b\n1. c") && !same("1. a\n1. b") && !same("1. a\n2. b\n3. c"));
    }

    fn shift(text: &str, lines: Range<usize>, further: bool) -> String {
        done(text, shifted(&Doc::from_text(text), &analyze(text), lines, further))
    }

    #[test]
    fn an_item_goes_in_under_the_one_above_it() {
        assert_eq!(shift("- a\n- b", 1..2, true), "- a\n\t- b");
        // The first has nothing to go under; the second goes under it.
        assert_eq!(shift("- a\n- b", 0..1, true), "- a\n- b");
        assert_eq!(shift("Top.\n\n- a\n- b", 2..4, true), "Top.\n\n- a\n\t- b");
        // A numbered list opens at 1, and goes on where there is one.
        assert_eq!(shift("1. a\n2. b", 1..2, true), "1. a\n\t1. b");
        assert_eq!(shift("1. a\n   1. x\n2. b", 2..3, true), "1. a\n   1. x\n   2. b");
        // As deep as what is there: a tab under two spaces was a level too far.
        assert_eq!(shift("- a\n  - b\n- c", 2..3, true), "- a\n  - b\n  - c");
        // What is under it goes along.
        assert_eq!(shift("- a\n- b\n  - c", 1..3, true), "- a\n\t- b\n\t  - c");
        assert_eq!(shift("> - a\n> - b", 1..2, true), "> - a\n> \t- b");
        // Code that begins as an item is code.
        assert_eq!(shift("```\n- a\n- b\n```", 2..3, true), "```\n- a\n- b\n```");
    }

    #[test]
    fn an_item_goes_out_to_the_one_it_is_under() {
        assert_eq!(shift("- a\n  - b\n    - c", 2..3, false), "- a\n  - b\n  - c");
        assert_eq!(shift("- a\n\t- b", 1..2, false), "- a\n- b");
        assert_eq!(shift("1. a\n\t1. b", 1..2, false), "1. a\n2. b");
        assert_eq!(shift("- a", 0..1, false), "- a");
        assert_eq!(shift("- a\n  - b\n    - c", 1..3, false), "- a\n- b\n  - c");
    }

    #[test]
    fn erasing_at_a_lines_words_takes_its_marks() {
        let gone = |text: &str, line: usize, col: usize| {
            let (doc, a) = (Doc::from_text(text), analyze(text));
            marks_gone(&doc, &a, Pos::new(line, col)).map(|(from, to)| done(text, vec![(from, to, String::new())]))
        };
        assert_eq!(gone("## Head", 0, 3).as_deref(), Some("Head"));
        assert_eq!(gone("> # Head", 0, 4).as_deref(), Some("> Head"));
        // A quote's line goes on from the one over it, from either side of
        // its marks; the first leaves the quote.
        assert_eq!(gone("> a\n> b", 1, 2).as_deref(), Some("> ab"));
        assert_eq!(gone("> a\n> b", 1, 0).as_deref(), Some("> ab"));
        assert_eq!(gone("> a\n> b", 0, 2).as_deref(), Some("a\n> b"));
        assert_eq!(gone("## Head", 0, 5), None);
        assert_eq!(gone("## Head", 0, 0), None);
        assert_eq!(gone("words", 0, 0), None);
    }

    #[test]
    fn a_line_joined_leaves_its_marks() {
        let to = |text: &str, col: usize| {
            let doc = Doc::from_text(text);
            joined(&doc, &analyze(text), Pos::new(0, col)).col
        };
        assert_eq!(to("- one\n- two", 5), 2);
        assert_eq!(to("one\n## Two", 3), 3);
        assert_eq!(to("> a\n> b", 3), 2);
        assert_eq!(to("one\ntwo", 3), 0);
        assert_eq!(to("\n- two", 0), 0);
        assert_eq!(to("- \n- two", 2), 2);
    }

    fn bold(text: &str, a: (usize, usize), b: (usize, usize)) -> (String, String) {
        let (doc, an) = (Doc::from_text(text), analyze(text));
        let runs = runs(&doc, &an, Pos::new(a.0, a.1), Pos::new(b.0, b.1), false);
        let (changes, stands) = marked(&doc, &an.spans, &runs, &SpanKind::Strong, ("**", "**"));
        let after = done(text, changes);
        let words = after[stands].to_string();
        (after, words)
    }

    #[test]
    fn marks_go_round_each_blocks_words() {
        assert_eq!(bold("- one\n- two", (0, 0), (1, 5)).0, "- **one**\n- **two**");
        assert_eq!(bold("# T\n\np one\np two\n\n```\nx\n```\n\n| a | b |\n|---|---|\n| c |  |", (0, 0), (11, 10)).0, "# **T**\n\n**p one\np two**\n\n```\nx\n```\n\n| **a** | **b** |\n|---|---|\n| **c** |  |");
        // Again, and they are off.
        assert_eq!(bold("- **one**\n- **two**", (0, 0), (1, 9)).0, "- one\n- two");
        // Some of it bold already becomes one, whole or in part.
        assert_eq!(bold("a **b** c", (0, 0), (0, 9)), ("**a b c**".into(), "a b c".into()));
        assert_eq!(bold("a **bcd** e", (0, 5), (0, 11)), ("a **bcd e**".into(), "bcd e".into()));
        assert_eq!(bold("a b c", (0, 2), (0, 3)), ("a **b** c".into(), "b".into()));
        assert_eq!(bold("a **b** c", (0, 4), (0, 5)), ("a b c".into(), "b".into()));
    }

    fn block(text: &str, line: usize, col: usize) -> String {
        let mut doc = Doc::from_text(text);
        let a = analyze(text);
        let (from, to, put, first) = put_block(&doc, &a, Pos::new(line, col), "|  |\n|---|");
        doc.replace(from, to, &put, Sel::default());
        assert_eq!(doc.line(first), "|  |", "{text:?}");
        assert!(analyze(&doc.text()).tables.iter().any(|t| t.first == first && t.last == first + 1), "{:?}", doc.text());
        doc.text()
    }

    #[test]
    fn a_table_comes_under_the_line_and_never_in_it() {
        assert_eq!(block("one two\n\nend", 0, 3), "one two\n\n|  |\n|---|\n\nend");
        assert_eq!(block("one\n\nend", 1, 0), "one\n\n|  |\n|---|\n\nend");
        assert_eq!(block("", 0, 0), "|  |\n|---|\n");
        assert_eq!(block("a\nb", 0, 0).split("|---|").nth(1), Some("\n\nb"));
        let text = "---\ntitle: a\n---\n\nwords";
        let header = super::super::super::markdown::analyze_with(text, true);
        let (from, _, put, _) = put_block(&Doc::from_text(text), &header, Pos::default(), "|  |\n|---|");
        assert_eq!((from, put.as_str()), (Pos::new(2, 3), "\n\n|  |\n|---|"));
        assert_eq!(block("```\nx\n```\nb", 1, 0).split('|').next(), Some("```\nx\n```\n\n"));
    }

    #[test]
    fn words_under_a_table_are_no_row_of_it() {
        let under = |text: &str, line: usize, words: &str| under_table(&Doc::from_text(text), &analyze(text), Pos::new(line, 0), words);
        let t = "| a |\n|---|\n| 1 |\n\nend";
        assert!(under(t, 3, "x"));
        assert!(!under(t, 3, "| 2 |") && !under(t, 3, "\n") && !under(t, 4, "x") && !under(t, 2, "x"));
    }

    #[test]
    fn a_line_goes_on_in_its_block() {
        let p = |text: &str, line: usize| prefix(&Doc::from_text(text), &analyze(text), line);
        assert_eq!(p("> a", 0), "> ");
        assert_eq!(p("1. a\n\n   > b", 2), "   > ");
        assert_eq!(p("- a\n\n  ```\n  x\n  ```", 3), "  ");
        assert_eq!(p("words", 0), "");
    }

    #[test]
    fn a_box_is_where_the_parser_found_it() {
        let b = |text: &str| task_box(&Doc::from_text(text), &analyze(text), 0);
        assert_eq!(b("1. [ ] a"), Some((false, 4..5)));
        assert_eq!(b("-  [x] a"), Some((true, 4..5)));
        assert_eq!(b("> - [ ] a"), Some((false, 5..6)));
        assert_eq!(b("- a"), None);
    }
}
