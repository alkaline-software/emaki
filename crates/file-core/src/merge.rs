//! A text changed in two places at once, joined: what the window has
//! typed since the text was last written, and what another app, another
//! device or another person wrote to the file meanwhile. Each side's changes
//! are found line by line against the text both began from, and every one is
//! kept. Where both changed the same lines they are found word by word there,
//! since a paragraph is one line and two people may well be in one; and where
//! both wrote at the very same place, both are kept, one after the other.
//!
//! Two devices may join the same two texts at the same moment, each from its
//! own side, so the answer is the same whichever side is whose; and a text
//! joined already, joined again with either of the two it was made of, is
//! itself. That is what lets devices that write to one another come to rest.

use std::ops::Range;

use similar::{capture_diff_slices, Algorithm, DiffOp};

/// A stretch of the base, `from..to` in pieces, replaced by `with`.
struct Hunk<'a> {
    from: usize,
    to: usize,
    with: Vec<&'a str>,
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Letters that stand for a word each, in no need of a space between them.
fn alone(c: char) -> bool {
    matches!(u32::from(c), 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() && !alone(c)
}

/// A text cut into words, and each space and sign by itself. A letter that is
/// drawn with marks after it (an accent, a family's emoji) is not cut in two.
fn words(text: &str) -> Vec<&str> {
    let joins = |c: char| matches!(c, '\u{200D}' | '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}' | '\u{0300}'..='\u{036F}' | '\u{1F3FB}'..='\u{1F3FF}');
    let (mut out, mut from, mut last) = (Vec::new(), 0, None::<char>);
    for (at, c) in text.char_indices() {
        let whole = last.is_none_or(|l| (in_word(l) && in_word(c)) || joins(c) || l == '\u{200D}');
        if !whole {
            out.push(&text[from..at]);
            from = at;
        }
        // An accent is part of the letter before it.
        last = if joins(c) && last.is_some_and(in_word) { last } else { Some(c) };
    }
    if from < text.len() {
        out.push(&text[from..]);
    }
    out
}

/// What two rows of pieces have alike and where they differ, in order and with
/// nothing between: a stretch of each, and whether it is the same in both. The
/// places are counted here, since the ones the differ gives are now and then
/// those of before it moved a change along.
fn compared(a: &[&str], b: &[&str]) -> Vec<(Range<usize>, Range<usize>, bool)> {
    let (mut x, mut y) = (0, 0);
    capture_diff_slices(Algorithm::Myers, a, b)
        .into_iter()
        .map(|op| {
            let (old, new) = (x..x + op.old_range().len(), y..y + op.new_range().len());
            (x, y) = (old.end, new.end);
            (old, new, matches!(op, DiffOp::Equal { .. }))
        })
        .collect()
}

fn hunks<'a>(base: &[&'a str], other: &[&'a str]) -> Vec<Hunk<'a>> {
    let mut out: Vec<Hunk> = Vec::new();
    for (old, new, _) in compared(base, other).into_iter().filter(|c| !c.2) {
        match out.last_mut().filter(|h| h.to == old.start) {
            Some(h) => {
                h.to = old.end;
                h.with.extend_from_slice(&other[new]);
            }
            None => out.push(Hunk { from: old.start, to: old.end, with: other[new].to_vec() }),
        }
    }
    out
}

/// The base's pieces `from..to` with one side's hunks in that stretch put in.
fn side<'a>(base: &[&'a str], from: usize, to: usize, hunks: &[&Hunk<'a>]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut at = from;
    for h in hunks {
        out.extend_from_slice(&base[at..h.from]);
        out.extend_from_slice(&h.with);
        at = h.to;
    }
    out.extend_from_slice(&base[at..to]);
    out
}

/// Two texts grown from `base`, in pieces, put together: `clash` has the last
/// word of each stretch both changed. `by_lines` where the pieces are lines.
fn three<'a>(by_lines: bool, base: &[&'a str], a: &[&'a str], b: &[&'a str], clash: &mut dyn FnMut(&[&'a str], &[&'a str], &[&'a str], &mut String)) -> String {
    let (ah, bh) = (hunks(base, a), hunks(base, b));
    let (mut i, mut j, mut at) = (0, 0, 0);
    let mut out = String::new();
    while i < ah.len() || j < bh.len() {
        let start = match (ah.get(i), bh.get(j)) {
            (Some(a), Some(b)) => a.from.min(b.from),
            (Some(a), None) => a.from,
            (None, Some(b)) => b.from,
            (None, None) => break,
        };
        out.extend(base[at..start].iter().copied());
        // The hunks that touch one another, from either side, as a group.
        let (mut end, mut ga, mut gb) = (start, Vec::new(), Vec::new());
        loop {
            // With nothing but blanks between, which are like one another, two
            // changes may be one that each side found a line apart. Lines are
            // looked at together then; words only where both put in the same.
            let takes = |h: &Hunk, others: &[&Hunk]| {
                let near = h.from >= end && base[end..h.from].iter().all(|p| p.trim().is_empty());
                h.from < end || h.from == start || near && (by_lines || h.with.iter().any(|p| p.chars().any(char::is_alphanumeric) && others.iter().any(|o| o.with.contains(p))))
            };
            if let Some(h) = ah.get(i).filter(|h| takes(h, &gb)) {
                end = end.max(h.to);
                ga.push(h);
                i += 1;
            } else if let Some(h) = bh.get(j).filter(|h| takes(h, &ga)) {
                end = end.max(h.to);
                gb.push(h);
                j += 1;
            } else {
                break;
            }
        }
        let (sa, sb) = (side(base, start, end, &ga), side(base, start, end, &gb));
        match (ga.is_empty(), gb.is_empty()) {
            (false, true) => out.extend(sa),
            (true, false) => out.extend(sb),
            _ if sa == sb => out.extend(sa),
            _ => clash(&base[start..end], &sa, &sb, &mut out),
        }
        at = end;
    }
    out.extend(base[at..].iter().copied());
    out
}

/// How many words two texts have alike, and how many each has.
fn shared(a: &[&str], b: &[&str]) -> (usize, usize, usize) {
    let says = |w: &&&str| w.chars().any(char::is_alphanumeric);
    let same = compared(a, b).into_iter().filter(|c| c.2).map(|(old, ..)| a[old].iter().filter(says).count()).sum();
    (same, a.iter().filter(says).count(), b.iter().filter(says).count())
}

/// How much of two texts is the same, from 0 to 1, by their words.
fn like(a: &[&str], b: &[&str]) -> f32 {
    let (same, of_a, of_b) = shared(a, b);
    let all = of_a.max(of_b);
    if all == 0 { f32::from(u8::from(a == b)) } else { same as f32 / all as f32 }
}

/// Whether most of the shorter of two lines is in the other: each gone on with
/// apart, they have less than half alike and are one line still.
fn mostly_in(a: &[&str], b: &[&str]) -> bool {
    let (same, of_a, of_b) = shared(a, b);
    same >= 4 && same * 5 >= of_a.min(of_b) * 3
}

/// As alike as two forms of one line are; under it they are two lines.
const LIKE: f32 = 0.5;

/// Whether one is the other with more written: a line or a word is written
/// down while it is still being typed.
fn goes_on(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let short = short.trim_end();
    short.chars().any(char::is_alphanumeric) && long.starts_with(short)
}

/// The most two texts are compared word by word, by the letters of the one
/// times those of the other: a quarter of a second at the worst.
const MUCH: usize = 1 << 29;
/// The same of lines, for a caret carried over a change.
const LINES: usize = 1 << 28;

/// Which line of `b` each line of `a` is a form of, in the order of both; none
/// for one that is only in `a`. `one` says of two lines that they are forms of
/// one already, however little they have alike.
fn paired(a: &[&str], b: &[&str], one: &dyn Fn(usize, usize) -> bool) -> Vec<Option<usize>> {
    // Past so many, only the lines that are the same.
    const MANY: usize = 1600;
    let long = |lines: &[&str]| lines.iter().map(|l| l.len()).sum::<usize>();
    let near = a.len() * b.len() <= MANY && long(a).saturating_mul(long(b)) <= MUCH;
    let (aw, bw): (Vec<Vec<&str>>, Vec<Vec<&str>>) = if near { (a.iter().map(|l| words(l)).collect(), b.iter().map(|l| words(l)).collect()) } else { (Vec::new(), Vec::new()) };
    if !near {
        let mut out = vec![None; a.len()];
        for (old, new, _) in compared(a, b).into_iter().filter(|c| c.2) {
            old.zip(new).for_each(|(i, j)| out[i] = Some(j));
        }
        return out;
    }
    let says = |l: &str| l.chars().any(char::is_alphanumeric);
    let worth = |i: usize, j: usize| match a[i] == b[j] {
        // A blank line is worth little: it is like every other.
        true => if says(a[i]) { 1.01 } else { 0.01 },
        false => if says(a[i]) { Some(like(&aw[i], &bw[j]).max(if one(i, j) || goes_on(a[i], b[j]) || mostly_in(&aw[i], &bw[j]) { LIKE } else { 0. })).filter(|by| *by >= LIKE).unwrap_or(0.) } else { 0. },
    };
    let wide = b.len() + 1;
    let mut best = vec![0f32; (a.len() + 1) * wide];
    let mut of = vec![0f32; a.len() * b.len()];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let by = worth(i, j);
            of[i * b.len() + j] = by;
            let with = if by > 0. { by + best[(i + 1) * wide + j + 1] } else { 0. };
            best[i * wide + j] = with.max(best[(i + 1) * wide + j]).max(best[i * wide + j + 1]);
        }
    }
    let (mut out, mut i, mut j) = (vec![None; a.len()], 0, 0);
    while i < a.len() && j < b.len() {
        let by = of[i * b.len() + j];
        if by > 0. && by + best[(i + 1) * wide + j + 1] >= best[i * wide + j] {
            out[i] = Some(j);
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * wide + j] >= best[i * wide + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// What two rows of words have alike, less the few that are alike by chance
/// between words that are not: two sentences are not woven into one another by
/// the spaces and the small words any two have.
fn unwoven(a: &[&str], b: &[&str], mut both: Vec<(Range<usize>, Range<usize>, bool)>) -> Vec<(Range<usize>, Range<usize>, bool)> {
    let says = |of: &[&str]| of.iter().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    loop {
        let chance = (1..both.len().saturating_sub(1)).find(|n| {
            let [(x0, y0, false), (x, _, true), (x1, y1, false)] = &both[n - 1..=n + 1] else { return false };
            let (of_a, of_b) = ((says(&a[x0.clone()]), says(&a[x1.clone()])), (says(&b[y0.clone()]), says(&b[y1.clone()])));
            // Where one side alone has more, the other is all in it.
            let two = of_a.0 + of_a.1 > 0 && of_b.0 + of_b.1 > 0;
            two && says(&a[x.clone()]) * 2 <= of_a.0.max(of_b.0).min(of_a.1.max(of_b.1))
        });
        let Some(n) = chance else { break };
        let whole = (both[n - 1].0.start..both[n + 1].0.end, both[n - 1].1.start..both[n + 1].1.end, false);
        both.splice(n - 1..=n + 1, [whole]);
    }
    // The space each begins with and the stop each ends with are its own.
    let two = |(x, y, same): &(Range<usize>, Range<usize>, bool)| !same && says(&a[x.clone()]) > 0 && says(&b[y.clone()]) > 0;
    let bare = |(x, _, same): &(Range<usize>, Range<usize>, bool)| *same && says(&a[x.clone()]) == 0;
    if both.len() > 1 && bare(&both[0]) && two(&both[1]) {
        let (x, y, _) = both.remove(0);
        (both[0].0.start, both[0].1.start) = (x.start, y.start);
    }
    if both.len() > 1 && bare(&both[both.len() - 1]) && two(&both[both.len() - 2]) {
        let (x, y, _) = both.pop().unwrap();
        let last = both.len() - 1;
        (both[last].0.end, both[last].1.end) = (x.end, y.end);
    }
    both
}

/// Words both sides have in one place: those they share once, and what each
/// has of its own there one after the other, with a space where two would run
/// into one; or the longer alone, where the other is its beginning.
fn words_beside(a: &[&str], b: &[&str], out: &mut String) {
    if let (Some((&"\n", a)), Some((&"\n", b))) = (a.split_last(), b.split_last()) {
        words_beside(a, b, out);
        return out.push('\n');
    }
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let both = unwoven(a, b, compared(a, b));
    let (mut of_a, mut of_b) = (String::new(), String::new());
    let put = |of_a: &mut String, of_b: &mut String, out: &mut String| {
        let (first, then) = if of_a <= of_b { (&*of_a, &*of_b) } else { (&*of_b, &*of_a) };
        // One is the other further on.
        let first = if goes_on(first, then) { "" } else { first };
        out.push_str(first);
        if first.chars().next_back().is_some_and(|c| in_word(c) || ".,;:!?)".contains(c)) && then.chars().next().is_some_and(in_word) {
            out.push(' ');
        }
        out.push_str(then);
        of_a.clear();
        of_b.clear();
    };
    for (old, new, same) in both {
        if same {
            put(&mut of_a, &mut of_b, out);
            out.extend(a[old].iter().copied());
        } else {
            of_a.extend(a[old].iter().copied());
            of_b.extend(b[new].iter().copied());
        }
    }
    put(&mut of_a, &mut of_b, out);
}

/// Two rows of lines grown from `base`, or from nothing that is known. What
/// both have is there once, a line in two forms joined word by word; a line
/// only one has goes where the base had it as it is, since the other took it
/// out, and stays where it is new or was written in; and new lines both have
/// in one place follow one another, in an order that asks nothing of whose
/// they are. True where both had words of their own for one place.
fn lines_clash(base: &[&str], a: &[&str], b: &[&str], out: &mut String) -> bool {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    // Which line of the base each is a form of, and where that one is.
    let apart = |_: usize, _: usize| false;
    let (at_a, at_b) = (paired(base, a, &apart), paired(base, b, &apart));
    let of = |at: &[Option<usize>], many: usize| {
        let mut of = vec![None; many];
        at.iter().enumerate().for_each(|(n, to)| to.iter().for_each(|to| of[*to] = Some(n)));
        of
    };
    let (was_a, was_b) = (of(&at_a, a.len()), of(&at_b, b.len()));
    let pairs = paired(a, b, &|n, m| was_a[n].is_some() && was_a[n] == was_b[m]);
    let blank = |l: &str| l.trim().is_empty();
    // One that is as the base had it was taken out by the other side, where
    // that has it no more. A line that only stands elsewhere there is not gone:
    // it stays as `a` has it.
    let out_a: Vec<bool> = (0..a.len()).map(|n| was_a[n].is_some_and(|w: usize| base[w] == a[n] && (blank(a[n]) || at_b[w].is_none()))).collect();
    let out_b: Vec<bool> = (0..b.len()).map(|n| was_b[n].is_some_and(|w: usize| base[w] == b[n] && (blank(b[n]) || at_a[w].is_none_or(|n| pairs[n].is_none())))).collect();
    let mut twice = false;
    // The lines of one side alone that stay. A blank line goes with the one
    // under it, and one that stood over a line taken out is not there twice.
    let stay = |lines: &[&'_ str], taken: &[bool], from: usize, to: usize, after_blank: bool| {
        let mut out: Vec<usize> = Vec::new();
        let (mut gone, mut keeps) = (false, false);
        for n in (from..to).rev() {
            let new = !taken[n];
            if new || blank(lines[n]) && keeps {
                out.push(n);
            }
            keeps = if blank(lines[n]) { keeps && !new } else { new };
        }
        out.reverse();
        let mut over = after_blank;
        let mut next = from;
        out.retain(|n| {
            gone |= *n > next;
            next = *n + 1;
            let twice = gone && over && blank(lines[*n]);
            over = blank(lines[*n]);
            !twice
        });
        out
    };
    let alone = |i: usize, to_i: usize, j: usize, to_j: usize, out: &mut String| {
        let over = out.ends_with("\n\n") || out == "\n";
        let of_a: Vec<&str> = stay(a, &out_a, i, to_i, over).into_iter().map(|n| a[n]).collect();
        let of_b: Vec<&str> = stay(b, &out_b, j, to_j, over).into_iter().map(|n| b[n]).collect();
        let (first, then) = if of_a <= of_b { (&of_a, &of_b) } else { (&of_b, &of_a) };
        out.extend(first.iter().chain(then).copied());
        !of_a.is_empty() && !of_b.is_empty()
    };
    let (mut i, mut j) = (0, 0);
    for (n, of) in pairs.iter().enumerate() {
        let Some(m) = *of else { continue };
        twice |= alone(i, n, j, m, out);
        (i, j) = (n + 1, m + 1);
        let (x, y) = (a[n], b[m]);
        // Forms of two different lines of the base are not one written in.
        let was = was_a[n].or(was_b[m]).filter(|w| [was_a[n], was_b[m]].iter().flatten().all(|o| o == w)).map(|w| base[w]);
        match was {
            _ if x == y => out.push_str(x),
            Some(was) if x == was => out.push_str(y),
            Some(was) if y == was => out.push_str(x),
            Some(was) => out.push_str(&three(false, &words(was), &words(x), &words(y), &mut |_, a, b, out| {
                twice |= !a.is_empty() && !b.is_empty();
                words_beside(a, b, out);
            })),
            None => words_beside(&words(x), &words(y), out),
        }
    }
    twice | alone(i, a.len(), j, b.len(), out)
}

/// Each text ends with a line break while it is compared, so a line added
/// after a last line without one is not a change to that line.
fn close(t: &str) -> String {
    if t.ends_with('\n') || t.is_empty() { t.to_string() } else { format!("{t}\n") }
}

fn open(mut text: String, mine: &str, theirs: &str) -> String {
    if !mine.ends_with('\n') && !theirs.ends_with('\n') && text.ends_with('\n') {
        text.pop();
    }
    text
}

/// `mine` and `theirs`, both grown from `base`, as one text, and whether
/// both wrote words of their own at one place. The same whichever is which.
pub fn merge(base: &str, mine: &str, theirs: &str) -> (String, bool) {
    if mine == base || mine == theirs {
        return (theirs.to_string(), false);
    }
    if theirs == base {
        return (mine.to_string(), false);
    }
    // The one order for both sides.
    let (a, b) = if mine <= theirs { (mine, theirs) } else { (theirs, mine) };
    let (base, a_all, b_all) = (close(base), close(a), close(b));
    let mut twice = false;
    let text = three(true, &lines(&base), &lines(&a_all), &lines(&b_all), &mut |base, a, b, out| twice |= lines_clash(base, a, b, out));
    (open(text, mine, theirs), twice)
}

/// A step of one's own taken back, `with` it and `without`, in a text that has
/// grown since (`now`): word by word, so that a word of one's own goes from a
/// line somebody else wrote in too.
pub fn without(with: &str, without: &str, now: &str) -> String {
    three(false, &words(with), &words(without), &words(now), &mut |was, a, b, out| {
        // Both in one stretch: what is taken back goes, what it had taken out
        // is there again, and all of theirs stays.
        let mut goes = vec![false; was.len()];
        let mut comes: Vec<Vec<&str>> = vec![Vec::new(); was.len() + 1];
        for (old, new, same) in compared(was, a) {
            if !same {
                old.clone().for_each(|n| goes[n] = true);
                comes[old.end].extend_from_slice(&a[new]);
            }
        }
        for (old, new, same) in compared(was, b) {
            if !same {
                out.extend(b[new].iter().copied());
            }
            for n in old {
                if same && !goes[n] {
                    out.push_str(was[n]);
                }
                out.extend(comes[n + 1].drain(..));
            }
        }
        out.extend(comes[0].drain(..));
    })
}

/// Two texts of one note with no telling which text both began from: every
/// line of both, those they share once. What one of them took out is there
/// again; nothing either wrote is lost.
pub fn union(mine: &str, theirs: &str) -> String {
    if mine == theirs || theirs.is_empty() {
        return mine.to_string();
    }
    if mine.is_empty() {
        return theirs.to_string();
    }
    let (a, b) = if mine <= theirs { (mine, theirs) } else { (theirs, mine) };
    let (a, b) = (close(a), close(b));
    let mut text = String::new();
    lines_clash(&[], &lines(&a), &lines(&b), &mut text);
    open(text, mine, theirs)
}

/// What two texts have alike: joined against it, what only one of them has is
/// kept, where it cannot be told that the other took it out.
pub fn alike(a: &str, b: &str) -> String {
    let (a, b) = (close(a), close(b));
    let (al, bl) = (lines(&a), lines(&b));
    let mut out = String::new();
    for (old, new, same) in compared(&al, &bl) {
        if same {
            out.extend(al[old].iter().copied());
            continue;
        }
        for (n, m) in paired(&al[old.clone()], &bl[new.clone()], &|_, _| false).into_iter().enumerate().filter_map(|(n, m)| Some((n, m?))) {
            let (x, y) = (words(al[old.start + n]), words(bl[new.start + m]));
            out.extend(compared(&x, &y).into_iter().filter(|c| c.2).flat_map(|(o, ..)| x[o].to_vec()));
        }
    }
    out
}

/// How far apart two texts are: the letters of the lines only one of them
/// has.
pub fn apart(a: &str, b: &str) -> usize {
    if a == b {
        return 0;
    }
    let (a, b) = (close(a), close(b));
    let (al, bl) = (lines(&a), lines(&b));
    let mut n = 0;
    for (old, new, same) in compared(&al, &bl) {
        if !same {
            let (old, new) = (al[old].concat(), bl[new].concat());
            if old.len().saturating_mul(new.len()) > MUCH >> 4 {
                n += old.len() + new.len();
                continue;
            }
            let (ow, nw) = (words(&old), words(&new));
            n += compared(&ow, &nw).into_iter().filter(|c| !c.2).map(|(o, w, _)| ow[o].iter().chain(&nw[w]).map(|w| w.len()).sum::<usize>()).sum::<usize>();
        }
    }
    n
}

/// What makes `now` of `old`, change by change: each stretch of `old`, by its
/// bytes, and what goes in its place, in the text's order. Where a caret is
/// between two of them it can stay by its words.
pub fn edits(old: &str, now: &str) -> Vec<(Range<usize>, String)> {
    if old == now {
        return Vec::new();
    }
    let (ol, nl) = (lines(old), lines(now));
    // A long file written anew from end to end is one change.
    if ol.len().saturating_mul(nl.len()) > LINES {
        let head = ol.iter().zip(&nl).take_while(|(a, b)| a == b).count();
        let tail = ol[head..].iter().rev().zip(nl[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (was, is) = (&ol[head..ol.len() - tail], &nl[head..nl.len() - tail]);
        if was.len().saturating_mul(is.len()) > LINES {
            let from: usize = ol[..head].iter().map(|l| l.len()).sum();
            return vec![(from..from + was.iter().map(|l| l.len()).sum::<usize>(), is.concat())];
        }
    }
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut put = |r: Range<usize>, with: String| match out.last_mut() {
        Some((last, had)) if last.end == r.start => {
            last.end = r.end;
            had.push_str(&with);
        }
        _ => out.push((r, with)),
    };
    let long = |pieces: &[&str]| pieces.iter().map(|p| p.len()).sum::<usize>();
    let mut at = 0;
    for (old, new, same) in compared(&ol, &nl) {
        let (was, is) = (&ol[old], &nl[new]);
        let (from, to) = (at, at + long(was));
        at = to;
        if same {
            continue;
        }
        let (was, is) = (was.concat(), is.concat());
        let (ow, nw) = (words(&was), words(&is));
        // Within the lines, the words; lines rewritten go whole.
        if was.is_empty() || is.is_empty() || was.len().saturating_mul(is.len()) > MUCH || like(&ow, &nw) < LIKE {
            put(from..to, is);
            continue;
        }
        let mut at = from;
        for (old, new, same) in compared(&ow, &nw) {
            let to = at + long(&ow[old]);
            if !same {
                put(at..to, nw[new].concat());
            }
            at = to;
        }
    }
    out
}

/// Where a byte of the text as it was stands after `edits`: by the letter
/// before it, and at the end of what a change around it put in.
pub fn carried(at: usize, edits: &[(Range<usize>, String)]) -> usize {
    let mut by = 0isize;
    for (r, with) in edits {
        if r.start >= at {
            break;
        }
        if at < r.end {
            return (r.start as isize + by) as usize + with.len();
        }
        by += with.len() as isize - r.len() as isize;
    }
    (at as isize + by).max(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_stays_by_its_words_between_two_changes() {
        let (old, now) = ("one\ntwo words here\nthree\n", "zero\none\ntwo words, more, here\nthree!\n");
        let made = edits(old, now);
        let mut text = old.to_string();
        for (r, with) in made.iter().rev() {
            text.replace_range(r.clone(), with);
        }
        assert_eq!(text, now);
        for word in ["one", "words", "here", "three"] {
            assert_eq!(&now[carried(old.find(word).unwrap() + 1, &made)..][..word.len() - 1], &word[1..]);
        }
        // What is put in right at the caret goes after it.
        assert_eq!(carried(3, &[(3..3, "xy".into())]), 3);
        assert_eq!(carried(4, &[(3..6, "xy".into())]), 5);
    }

    #[test]
    fn changes_on_different_lines_are_both_kept() {
        let base = "one\ntwo\nthree\nfour\n";
        let mine = "one\ntwo, typed\nthree\nfour\n";
        let theirs = "one\ntwo\nthree\nfour, synced\nfive\n";
        assert_eq!(merge(base, mine, theirs), ("one\ntwo, typed\nthree\nfour, synced\nfive\n".to_string(), false));
    }

    #[test]
    fn one_line_changed_in_two_places_is_one_line() {
        let base = "a\nhello world\nz\n";
        assert_eq!(merge(base, "a\nhello brave world\nz\n", "a\nhello world!\nz\n"), ("a\nhello brave world!\nz\n".to_string(), false));
        assert_eq!(merge("今天天气很好。", "今天的天气很好。", "今天天气很好，去散步。").0, "今天的天气很好，去散步。");
    }

    /// A sentence of each at the end of one line, one gone on with after the
    /// two were joined.
    #[test]
    fn two_sentences_are_not_woven_together() {
        let (base, one, two) = ("Here.\n", "Here. The train leaves at nine, so we should be up by seven.\n", "Here. I booked the hotel near the station for two nights.\n");
        let joined = merge(base, one, two).0;
        assert_eq!(joined, "Here. I booked the hotel near the station for two nights. The train leaves at nine, so we should be up by seven.\n");
        let more = two.replace("nights.", "nights. Breakfast is included.");
        for text in [merge(base, &joined, &more).0, union(&joined, &more), merge(two, &joined, &more).0] {
            assert_eq!(text, "Here. I booked the hotel near the station for two nights. Breakfast is included. The train leaves at nine, so we should be up by seven.\n");
        }
    }

    /// Two people going on with one line at its end, a good while.
    #[test]
    fn a_line_both_wrote_much_more_in_is_still_one() {
        let base = "a\n\nFirst here.\n\nz\n";
        let (one, two) = ("a\n\nFirst here. One two three four five six.\n\nz\n", "a\n\nFirst here. Uno dos tres cuatro cinco seis.\n\nz\n");
        assert_eq!(merge(base, one, two).0, "a\n\nFirst here. One two three four five six. Uno dos tres cuatro cinco seis.\n\nz\n");
    }

    #[test]
    fn words_put_in_one_place_are_both_kept_in_one_order() {
        let base = "a list of\n";
        let (one, two) = ("a list of pears\n", "a list of apples\n");
        let (text, twice) = merge(base, one, two);
        assert_eq!((text.as_str(), twice), ("a list of apples pears\n", true));
        assert_eq!(merge(base, two, one).0, text);
        // Two lines with nothing in common are two lines.
        let (text, twice) = merge("x\n", "Buy the milk\n", "Call the bank\n");
        assert_eq!((text.as_str(), twice), ("Buy the milk\nCall the bank\n", true));
    }

    #[test]
    fn the_same_change_on_both_sides_is_kept_once() {
        let base = "a\nb\n";
        assert_eq!(merge(base, "a\nB\nc\n", "a\nB\n"), ("a\nB\nc\n".to_string(), false));
        assert_eq!(merge(base, "a\nB\n", "a\nB\n").0, "a\nB\n");
    }

    #[test]
    fn a_last_line_without_a_break_takes_lines_after_it() {
        let (text, _) = merge("title", "title\nmine", "title\n\ntheirs");
        assert!(text == "title\nmine\n\ntheirs" || text == "title\n\ntheirs\nmine", "{text:?}");
        assert!(!text.ends_with('\n'));
    }

    #[test]
    fn one_side_unchanged_gives_the_other() {
        assert_eq!(merge("x\n", "x\n", "y\n").0, "y\n");
        assert_eq!(merge("x\n", "y\n", "x\n").0, "y\n");
    }

    #[test]
    fn a_line_taken_out_stays_out_and_the_words_beside_it_stay() {
        assert_eq!(merge("a\nb\nc\n", "a\nc\n", "a\nb\nc, more\n").0, "a\nc, more\n");
        // One took the line out and the other wrote in it: the words stay.
        assert_eq!(merge("a\nb\nc\n", "a\nc\n", "a\nb, more\nc\n").0, "a\nb, more\nc\n");
    }

    #[test]
    fn two_texts_with_no_beginning_known_are_all_of_both() {
        assert_eq!(union("a\nb\n", "a\nb\nc\n"), "a\nb\nc\n");
        assert_eq!(union("# T\n\nhello world\n", "# T\n\nhello brave world!\n"), "# T\n\nhello brave world!\n");
        assert_eq!(union("a\nBuy milk\n", "a\nCall home\n"), "a\nBuy milk\nCall home\n");
        assert_eq!(union("", "x\n"), "x\n");
        // Written down in the middle of a word, and after it.
        assert_eq!(union("I we\n", "I went home today\n"), "I went home today\n");
        assert_eq!(union("a\nx y z\n", "b\nx y z\n"), union("b\nx y z\n", "a\nx y z\n"));
    }

    #[test]
    fn a_letter_is_not_cut() {
        assert_eq!(words("a👩‍👩‍👧 e\u{301}é中文x"), vec!["a", "👩‍👩‍👧", " ", "e\u{301}é", "中", "文", "x"]);
        assert_eq!(words("don't 3.5"), vec!["don", "'", "t", " ", "3", ".", "5"]);
    }

    /// A small stream of numbers, the same at every run.
    pub(crate) struct Dice(pub u64);
    impl Dice {
        pub fn roll(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as usize % n.max(1)
        }
    }

    /// Two people at one text, thousands of times over: whatever either wrote
    /// is there, whoever joins comes to the same text, and joining again adds
    /// nothing.
    #[test]
    fn joining_loses_nothing_and_comes_to_rest() {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
        let mut mark = 0;
        for round in 0..4000 {
            let few = ["the", "cat", "sat", "on", "a", "mat", "天", "气", "and", "ran"];
            let line = |dice: &mut Dice| (0..1 + dice.roll(9)).map(|_| few[dice.roll(few.len())]).collect::<Vec<_>>().join(" ");
            let base: Vec<String> = (0..1 + dice.roll(8)).map(|_| if dice.roll(5) == 0 { String::new() } else { line(&mut dice) }).collect();
            let mut wrote = Vec::new();
            let mut change = |dice: &mut Dice| {
                let mut out = base.clone();
                for _ in 0..1 + dice.roll(4) {
                    mark += 1;
                    let word = format!("w{mark}q");
                    let at = dice.roll(out.len());
                    match dice.roll(5) {
                        0 if out.len() > 1 => {
                            out.remove(at);
                            continue;
                        }
                        1 => out.insert(at, word.clone()),
                        2 => out.push(word.clone()),
                        3 => out[at] = format!("{word} {}", out[at]),
                        _ => {
                            let mut words: Vec<&str> = out[at].split(' ').collect();
                            let n = dice.roll(words.len() + 1);
                            words.insert(n, &word);
                            out[at] = words.join(" ");
                        }
                    }
                    wrote.push(word);
                }
                out.join("\n") + if dice.roll(2) == 0 { "\n" } else { "" }
            };
            let (a, b) = (change(&mut dice), change(&mut dice));
            let base = base.join("\n") + "\n";
            let wrote: Vec<&String> = wrote.iter().filter(|w| a.contains(*w) || b.contains(*w)).collect();
            for (how, joined, back) in [("merge", merge(&base, &a, &b).0, merge(&base, &b, &a).0), ("union", union(&a, &b), union(&b, &a))] {
                assert_eq!(joined, back, "{how} {round}: two orders\n{base}--\n{a}--\n{b}");
                for w in &wrote {
                    assert_eq!(joined.matches(*w).count(), 1, "{how} {round}: {w}\n{base}--\n{a}--\n{b}--\n{joined}");
                }
                // Joined again with either, and again: nothing is written twice.
                let mut text = a.clone();
                for (r, with) in edits(&a, &joined).iter().rev() {
                    text.replace_range(r.clone(), with);
                }
                assert_eq!(text, joined, "{how} {round}: change by change");
                let mut again = joined.clone();
                for with in [&a, &b, &a, &b] {
                    again = if how == "merge" { merge(&base, &again, with).0 } else { union(&again, with) };
                }
                for w in &wrote {
                    assert_eq!(again.matches(*w).count(), 1, "{how} {round}: {w} again\n{base}--\n{a}--\n{b}--\n{joined}--\n{again}");
                }
            }
        }
    }
}
