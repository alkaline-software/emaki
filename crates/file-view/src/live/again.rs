//! A markdown text read again after a change of it, where only what is round the change is read and the rest of the last reading is kept.
//!
//! Markdown's blocks end at an empty line where the next one begins at the margin with words of its own: nothing over such a line says how what is under it reads, but a fence or a comment left open, and the text's definitions. So a stretch from one such line (`opens`) to another is read by itself, with the definitions put after it, and a word at the margin put after it says whether it ends as it ended (`SEEN`). Where anything is in doubt the text is read whole. `the_same_as_read_whole` holds the two alike over changes of every kind.

use std::ops::Range;

use super::markdown::{analyze_among, Analysis, LineKind, Wiki};

/// The word that is read as a paragraph of its own where a stretch ends well.
const SEEN: &str = "zq\n\n";

/// One stretch: its lines as they were, and its reading, whose places are its own.
struct Stretch {
    lines: Range<usize>,
    /// Its bytes in the text before and after.
    was: Range<usize>,
    now: Range<usize>,
    read: Analysis,
}

fn line_at<'a>(text: &'a str, a: &Analysis, line: usize) -> &'a str {
    let start = a.line_starts[line];
    text.get(start..a.line_starts.get(line + 1).map_or(text.len(), |e| e - 1)).unwrap_or("")
}

/// Whether a block begins on a line that nothing over it reaches into: an empty line is over it, it stands at the margin, and it goes on no list and no quote.
fn opens(text: &str, a: &Analysis, line: usize) -> bool {
    let Some((over, here)) = line.checked_sub(1).and_then(|o| Some((a.lines.get(o)?, a.lines.get(line)?))) else { return false };
    if over.kind != LineKind::Blank || here.list_depth > 0 || here.quote_depth > 0 || !matches!(here.kind, LineKind::Text | LineKind::Heading(_) | LineKind::FenceOpen(_) | LineKind::TableFirst(_) | LineKind::Html | LineKind::Rule) {
        return false;
    }
    let words = line_at(text, a, line);
    let own = words.starts_with(|c: char| !c.is_whitespace() && c != '>') && super::lines::list_line(words).is_none();
    let across = |first: usize, last: usize| first < line && line <= last;
    let html = a.html_blocks.get(a.html_blocks.partition_point(|b| b.last < line)).is_some_and(|b| across(b.first, b.last));
    let code = a.code_blocks.get(a.code_blocks.partition_point(|b| b.last < line)).is_some_and(|b| across(b.first, b.last));
    own && !html && !code
}

/// The reading of `now` from that of `was`, which became it by `edits`: stretches of `was`, in order and apart, with how long each is now. The reading handed in is handed back where the text has to be read whole.
pub fn read_again(mut a: Analysis, was: &str, now: &str, edits: &[(Range<usize>, usize)], header: bool, wiki: Option<&Wiki>) -> Result<Analysis, Analysis> {
    match stretches(&a, was, now, edits, header, wiki) {
        Some(parts) => {
            join(&mut a, parts);
            Ok(a)
        }
        None => Err(a),
    }
}

fn stretches(a: &Analysis, was: &str, now: &str, edits: &[(Range<usize>, usize)], header: bool, wiki: Option<&Wiki>) -> Option<Vec<Stretch>> {
    let n = a.lines.len();
    if edits.is_empty() || a.apart || a.line_starts.len() != n || n < 40 {
        return None;
    }
    // A header is one with the lines that end it, wherever they are.
    let first = a.line_of(edits[0].0.start);
    if header && (was.starts_with("---") || now.starts_with("---")) {
        let edges = a.lines.iter().take_while(|l| matches!(l.kind, LineKind::FrontMatterEdge | LineKind::FrontMatter)).count();
        if edges == 0 || first <= edges {
            return None;
        }
    }
    // The lines each stretch goes over, and how much longer the edits up to its end made the text.
    let mut spans: Vec<(Range<usize>, isize, isize)> = Vec::new();
    let mut by = 0isize;
    for (range, len) in edits {
        let (la, lb) = (a.line_of(range.start), a.line_of(range.end));
        let to = || (lb + 2..n).find(|&l| opens(was, a, l)).unwrap_or(n);
        let grew = *len as isize - range.len() as isize;
        match spans.last_mut().filter(|(lines, ..)| la <= lines.end) {
            Some((lines, _, after)) => {
                if lb + 2 > lines.end {
                    lines.end = to();
                }
                *after = by + grew;
            }
            None => {
                let floor = spans.last().map_or(0, |(lines, ..)| lines.end);
                let from = (floor + 1..la).rev().find(|&l| opens(was, a, l)).unwrap_or(floor);
                spans.push((from..to(), by, by + grew));
            }
        }
        by += grew;
    }
    // Most of it changed: whole is the shorter way.
    if spans.iter().map(|(lines, ..)| lines.len()).sum::<usize>() * 2 > n {
        return None;
    }
    let defs: String = a.defs.iter().map(|(_, text)| format!("{text}\n\n")).collect();
    let byte = |line: usize| a.line_starts.get(line).copied().unwrap_or(was.len());
    let mut out = Vec::with_capacity(spans.len());
    for (lines, before, after) in spans {
        let own = byte(lines.start)..byte(lines.end);
        let new = own.start.checked_add_signed(before)?..own.end.checked_add_signed(after)?;
        let words = now.get(new.clone())?;
        let end = lines.end == n;
        // What a name leads to is told by the whole text's, in order.
        if wiki.is_some() && (words.contains("[[") || was.get(own.clone())?.contains("[[")) || end && !defs.is_empty() {
            return None;
        }
        let top = header && lines.start == 0;
        let mut read = if end { analyze_among(words, top, wiki) } else { analyze_among(&format!("{words}{SEEN}{defs}"), top, wiki) };
        if read.unread || read.apart {
            return None;
        }
        if !end {
            let m = words.bytes().filter(|b| *b == b'\n').count();
            if !words.ends_with('\n') || !opens_plain(&read, m) {
                return None;
            }
            cut(&mut read, m, words.len());
        }
        let had = a.defs.iter().filter(|(l, _)| lines.contains(l)).map(|(_, text)| text);
        if !had.eq(read.defs.iter().map(|(_, text)| text)) {
            return None;
        }
        out.push(Stretch { lines, was: own, now: new, read });
    }
    Some(out)
}

/// Whether the word put after a stretch reads as words of their own.
fn opens_plain(read: &Analysis, line: usize) -> bool {
    let within = |first: usize, last: usize| first <= line && line <= last;
    read.lines.get(line).is_some_and(|l| l.kind == LineKind::Text && l.list_depth == 0 && l.quote_depth == 0 && l.list.is_none())
        && line.checked_sub(1).is_some_and(|l| read.lines[l].kind == LineKind::Blank)
        && !read.html_blocks.iter().any(|b| within(b.first, b.last))
        && !read.code_blocks.iter().any(|b| within(b.first, b.last))
}

/// A reading without what is on lines `m` and on, from byte `len`.
fn cut(read: &mut Analysis, m: usize, len: usize) {
    read.lines.truncate(m);
    read.line_starts.truncate(m);
    read.line_spans.truncate(m);
    read.spans.truncate(read.spans.partition_point(|s| s.range.start < len));
    read.tables.retain(|t| t.first < m);
    read.code_blocks.retain(|b| b.first < m);
    read.html_blocks.retain(|b| b.first < m);
    read.lists.retain(|l| l.items.first().is_some_and(|i| *i < m));
    read.defs.retain(|(l, _)| *l < m);
}

fn moved(r: &mut Range<usize>, by: isize) {
    r.start = r.start.wrapping_add_signed(by);
    r.end = r.end.wrapping_add_signed(by);
}

/// `own` with the stretches at `cuts` gone and what was read of each in its place. What is kept is handed to `kept` with how many stretches are over it, and what is new to `put` with which one it is of.
fn woven<T>(own: &mut Vec<T>, cuts: &[Range<usize>], new: Vec<Vec<T>>, mut kept: impl FnMut(&mut T, usize), mut put: impl FnMut(&mut T, usize)) {
    let mut at = cuts[0].start;
    let mut rest = own.split_off(at).into_iter();
    for (k, (cut, new)) in cuts.iter().zip(new).enumerate() {
        for mut t in rest.by_ref().take(cut.start - at) {
            kept(&mut t, k);
            own.push(t);
        }
        rest.by_ref().take(cut.len()).for_each(drop);
        for mut t in new {
            put(&mut t, k);
            own.push(t);
        }
        at = cut.end;
    }
    for mut t in rest {
        kept(&mut t, cuts.len());
        own.push(t);
    }
}

/// How far what is under each stretch has gone, `grew` by each, none first.
fn gone(grew: impl Iterator<Item = isize>) -> Vec<isize> {
    let mut at = 0;
    std::iter::once(0).chain(grew.map(|by| { at += by; at })).collect()
}

fn join(a: &mut Analysis, mut parts: Vec<Stretch>) {
    let lines: Vec<Range<usize>> = parts.iter().map(|p| p.lines.clone()).collect();
    // Where each vector's own of each stretch are, by the line or the byte they begin at.
    let by_line = |at: &dyn Fn(usize) -> usize| -> Vec<Range<usize>> { lines.iter().map(|l| at(l.start)..at(l.end)).collect() };
    let spans: Vec<Range<usize>> = parts.iter().map(|p| a.spans.partition_point(|s| s.range.start < p.was.start)..a.spans.partition_point(|s| s.range.start < p.was.end)).collect();
    let tables = by_line(&|l| a.tables.partition_point(|t| t.first < l));
    let codes = by_line(&|l| a.code_blocks.partition_point(|b| b.first < l));
    let htmls = by_line(&|l| a.html_blocks.partition_point(|b| b.first < l));
    let lists = by_line(&|l| a.lists.partition_point(|x| x.items.first().is_none_or(|i| *i < l)));
    let defs = by_line(&|l| a.defs.partition_point(|(d, _)| *d < l));
    let down = gone(parts.iter().map(|p| p.read.lines.len() as isize - p.lines.len() as isize));
    let on = gone(parts.iter().map(|p| p.now.len() as isize - p.was.len() as isize));
    let more_spans = gone(parts.iter().zip(&spans).map(|(p, own)| p.read.spans.len() as isize - own.len() as isize));
    let more_tables = gone(parts.iter().zip(&tables).map(|(p, own)| p.read.tables.len() as isize - own.len() as isize));
    // Where the first of each stretch's own stands now.
    let line_of = |k: usize| lines[k].start as isize + down[k];
    let byte_of: Vec<isize> = parts.iter().map(|p| p.now.start as isize).collect();
    let span_of = |k: usize| spans[k].start as isize + more_spans[k];
    let table_of = |k: usize| tables[k].start as isize + more_tables[k];
    macro_rules! taken {
        ($field:ident) => {
            parts.iter_mut().map(|p| std::mem::take(&mut p.read.$field)).collect::<Vec<_>>()
        };
    }
    let in_table = |line: &mut super::markdown::LineInfo, by: isize| {
        if let LineKind::TableFirst(t) | LineKind::TableRow(t) = &mut line.kind {
            *t = t.wrapping_add_signed(by);
        }
    };
    woven(&mut a.lines, &lines, taken!(lines), |l, k| in_table(l, more_tables[k]), |l, k| in_table(l, table_of(k)));
    woven(&mut a.line_starts, &lines, taken!(line_starts), |s, k| *s = s.wrapping_add_signed(on[k]), |s, k| *s = s.wrapping_add_signed(byte_of[k]));
    let indexed = |spans: &mut Vec<usize>, by: isize| spans.iter_mut().for_each(|s| *s = s.wrapping_add_signed(by));
    woven(&mut a.line_spans, &lines, taken!(line_spans), |s, k| indexed(s, more_spans[k]), |s, k| indexed(s, span_of(k)));
    let span = |s: &mut super::markdown::Span, by: isize| [&mut s.range, &mut s.open, &mut s.close].into_iter().for_each(|r| moved(r, by));
    woven(&mut a.spans, &spans, taken!(spans), |s, k| span(s, on[k]), |s, k| span(s, byte_of[k]));
    let both = |first: &mut usize, last: &mut usize, by: isize| (*first, *last) = (first.wrapping_add_signed(by), last.wrapping_add_signed(by));
    woven(&mut a.tables, &tables, taken!(tables), |t, k| both(&mut t.first, &mut t.last, down[k]), |t, k| both(&mut t.first, &mut t.last, line_of(k)));
    woven(&mut a.code_blocks, &codes, taken!(code_blocks), |b, k| both(&mut b.first, &mut b.last, down[k]), |b, k| both(&mut b.first, &mut b.last, line_of(k)));
    woven(&mut a.html_blocks, &htmls, taken!(html_blocks), |b, k| both(&mut b.first, &mut b.last, down[k]), |b, k| both(&mut b.first, &mut b.last, line_of(k)));
    let items = |l: &mut super::markdown::ListRange, by: isize| l.items.iter_mut().for_each(|i| *i = i.wrapping_add_signed(by));
    woven(&mut a.lists, &lists, taken!(lists), |l, k| items(l, down[k]), |l, k| items(l, line_of(k)));
    woven(&mut a.defs, &defs, taken!(defs), |d, k| d.0 = d.0.wrapping_add_signed(down[k]), |d, k| d.0 = d.0.wrapping_add_signed(line_of(k)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use super::super::trials::{texts, Dice, PUT};

    fn check(a: &Analysis, now: &str, header: bool, wiki: Option<&Wiki>, last: &str) {
        let whole = analyze_among(now, header, wiki);
        assert!(*a == whole, "read again is not as read whole after {last}:\n{now}\n== {:?} spans {:?}", a.lines.iter().zip(&whole.lines).enumerate().find(|(_, (x, y))| x != y).map(|(n, (x, y))| (n, x.clone(), y.clone())), a.spans.iter().zip(&whole.spans).find(|(x, y)| x != y));
    }

    #[test]
    fn the_same_as_read_whole() {
        let wiki = Wiki { all: true, ..Default::default() };
        let (mut again, mut whole) = (0, 0);
        for (t, text) in texts().into_iter().enumerate() {
            for round in 0..std::env::var("TRIALS").ok().and_then(|n| n.parse().ok()).unwrap_or(24u64) {
                let mut dice = Dice(0x9e37_79b9 + round * 7919 + t as u64 * 104_729 + 1);
                let (header, wiki) = (round % 2 == 0, (round % 3 == 0).then_some(&wiki));
                let mut was = text.clone();
                let mut a = analyze_among(&was, header, wiki);
                for _ in 0..40 {
                    // One change, or some at once as several carets make them.
                    let mut at: Vec<usize> = (0..if dice.up_to(4) == 0 { 1 + dice.up_to(5) } else { 1 }).map(|_| dice.up_to(was.len() + 1)).collect();
                    at.sort();
                    at.dedup();
                    let (mut now, mut edits, mut from) = (String::new(), Vec::new(), 0);
                    let put = PUT[dice.up_to(PUT.len())];
                    let erase = dice.up_to(3) == 0;
                    for at in at {
                        let start = (0..=at).rev().find(|i| was.is_char_boundary(*i)).unwrap().max(from);
                        let end = if erase { (start + dice.up_to(12)).min(was.len()) } else { start };
                        let end = (end..=was.len()).find(|i| was.is_char_boundary(*i)).unwrap();
                        let with = if erase { "" } else { put };
                        now.push_str(&was[from..start]);
                        now.push_str(with);
                        edits.push((start..end, with.len()));
                        from = end;
                    }
                    now.push_str(&was[from..]);
                    a = match read_again(a, &was, &now, &edits, header, wiki) {
                        Ok(a) => {
                            again += 1;
                            check(&a, &now, header, wiki, &format!("{put:?} erase {erase} at {edits:?}"));
                            a
                        }
                        Err(_) => {
                            whole += 1;
                            analyze_among(&now, header, wiki)
                        }
                    };
                    was = now;
                }
            }
        }
        // It is of use: most changes are read by themselves.
        assert!(again > whole, "{again} again, {whole} whole");
    }

    #[test]
    fn a_letter_in_a_long_text_reads_its_own_paragraph() {
        let was: String = (0..400).map(|i| format!("Para {i} with **bold**.\n\n")).collect();
        let now = was.replacen("Para 200 ", "Para 200 x", 1);
        let at = was.find("Para 200 ").unwrap() + 9;
        let parts = stretches(&analyze_among(&was, true, None), &was, &now, &[(at..at, 1)], true, None).unwrap();
        assert_eq!(parts.len(), 1);
        assert!(parts[0].lines.len() <= 4, "{:?}", parts[0].lines);
    }
}
