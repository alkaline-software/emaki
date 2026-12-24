//! A comma- or tab-separated file as a table that is written in.
//!
//! The file's text is kept as it was read, and a row is only a place in
//! it. A row that is changed is written into a small text of its own and
//! points there instead, so every other row, its quotes, its spaces and
//! its line end, is saved byte for byte as it was. Within a changed row
//! the cells nobody touched keep the way they were written too. A file of
//! a million rows is one text and a list of places, a change costs what it
//! changed, and undoing one puts the old places back.
//!
//! A line with nothing on it is no row: it belongs to the row above it and
//! is saved after it.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use crate::files::{cell_value, cell_written};

pub mod export;
pub mod ops;
pub mod query;

/// Where a row is written: in which text, from where, how long its cells
/// are, and how long what ends it is (its line break, and any lines with
/// nothing on them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    from: u64,
    buf: u32,
    len: u32,
    end: u32,
}

/// One step back, or forward again.
#[derive(Clone)]
enum Step {
    /// These rows as they were.
    Rows(Vec<(u32, Row)>),
    /// `put` rows stand at `at` where these stood.
    Splice { at: usize, put: usize, out: Vec<Row> },
    /// Each place takes the row that stood at the place named.
    Order(Vec<u32>),
    /// All of them.
    All(Vec<Row>),
    /// Several, one after the other.
    Many(Vec<Step>),
}

#[derive(Clone)]
struct Change {
    step: Step,
    /// How many columns there were.
    cols: usize,
    /// The cell the change was made at, to look at again when it is undone.
    at: (usize, usize),
    /// How the rows stood before it, for what is saved (`dirty`).
    rev: u64,
    /// What stood before the first row, where that is another.
    lead: Option<Arc<str>>,
    /// Which of the file's columns each was.
    from: Arc<[Option<u32>]>,
}

#[derive(Clone)]
pub struct Table {
    bufs: Vec<Arc<str>>,
    rows: Vec<Row>,
    /// What stands before the first row: a byte order mark, empty lines.
    lead: Arc<str>,
    sep: u8,
    /// How a line ends where one has to be ended.
    line: &'static str,
    cols: usize,
    /// Which column of the file as it was read each one is, for a file
    /// whose columns have types of their own. One put in here is none of
    /// them, and one past the end of this neither.
    from: Arc<[Option<u32>]>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    rev: u64,
    next: u64,
    saved: u64,
    gathering: bool,
}

/// The most steps kept, and the most rows kept in them all together.
const STEPS: usize = 500;
const STEP_ROWS: usize = 24_000_000;

/// The separators a file may be written with.
pub const SEPARATORS: [char; 4] = [',', '\t', ';', '|'];

/// The rows of `text`, what stands before the first, the most cells in any
/// one of them, and whether its lines end as an old Mac's did, by a carriage
/// return alone: it reads as one row otherwise, with returns loose among its
/// cells.
fn index(text: &str, sep: u8, buf: u32, most: usize) -> (Vec<Row>, usize, usize, bool) {
    let (rows, lead, cols) = cut(text, sep, buf, most, b'\n');
    if let [row] = rows[..] {
        let row = &text[row.from as usize..row.from as usize + row.len as usize];
        if row.contains('\r') && spans(row, sep).into_iter().any(|s| !row[s.clone()].starts_with('"') && row[s].contains('\r')) {
            let (rows, lead, cols) = cut(text, sep, buf, most, b'\r');
            return (rows, lead, cols, true);
        }
    }
    (rows, lead, cols, false)
}

/// The same with what ends a line given.
fn cut(text: &str, sep: u8, buf: u32, most: usize, line: u8) -> (Vec<Row>, usize, usize) {
    let bytes = text.as_bytes();
    let lead = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut rows: Vec<Row> = Vec::new();
    let (mut from, mut at, mut quoted, mut cells, mut most_cells, mut first) = (lead, lead, false, 1usize, 0usize, lead);
    let mut shut = usize::MAX;
    loop {
        let found = if quoted { memchr::memchr(b'"', &bytes[at..]) } else { memchr::memchr3(sep, b'"', line, &bytes[at..]) }.map(|i| at + i);
        let Some(i) = found else {
            // The last line, with no line break after it.
            if from < bytes.len() {
                let end = if !quoted && bytes[bytes.len() - 1] == b'\r' { bytes.len() - 1 } else { bytes.len() };
                if end > from {
                    rows.push(Row { from: from as u64, buf, len: (end - from) as u32, end: (bytes.len() - end) as u32 });
                    most_cells = most_cells.max(cells);
                }
            }
            return (rows, first, most_cells);
        };
        at = i + 1;
        if quoted {
            quoted = false;
            shut = i;
        } else if bytes[i] == b'"' {
            // A quote opens a cell at its beginning; one right after the
            // quote that closed it is a doubled one, and opens it again. A
            // quote anywhere else is a letter.
            quoted = i == from || bytes[i - 1] == sep || i.checked_sub(1) == Some(shut);
        } else if bytes[i] == line {
            let end = if line == b'\n' && i > from && bytes[i - 1] == b'\r' { i - 1 } else { i };
            if end > from {
                rows.push(Row { from: from as u64, buf, len: (end - from) as u32, end: (i + 1 - end) as u32 });
                most_cells = most_cells.max(cells);
                if rows.len() >= most {
                    return (rows, first, most_cells);
                }
            } else if let Some(last) = rows.last_mut() {
                last.end += (i + 1 - from) as u32;
            } else {
                first = i + 1;
            }
            from = i + 1;
            cells = 1;
        } else {
            cells += 1;
        }
    }
}

/// How the lines of a text end, by the first.
fn line_of(text: &str, old: bool) -> &'static str {
    match memchr::memchr(b'\n', text.as_bytes()) {
        _ if old => "\r",
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

/// The cells of one row, as places in it.
fn spans(row: &str, sep: u8) -> Vec<Range<usize>> {
    let bytes = row.as_bytes();
    let (mut out, mut start, mut at, mut quoted, mut shut) = (Vec::new(), 0, 0, false, usize::MAX);
    while at < bytes.len() {
        match bytes[at] {
            b'"' if quoted => (quoted, shut) = (false, at),
            b'"' if at == start || at.checked_sub(1) == Some(shut) => quoted = true,
            b if b == sep && !quoted => {
                out.push(start..at);
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    out.push(start..bytes.len());
    out
}

/// What a written cell says.
fn said(written: &str) -> Cow<'_, str> {
    if written.starts_with('"') { Cow::Owned(cell_value(written)) } else { Cow::Borrowed(written) }
}

/// The separator `text` seems to be written with: the one that cuts its
/// first lines into the same number of cells, more than one.
pub fn sniff(text: &str, ext: &str) -> char {
    let usual = if ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("tab") { '\t' } else { ',' };
    let mut to = text.len().min(64 << 10);
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let head = &text[..to];
    let score = |sep: char| {
        let (rows, ..) = index(head, sep as u8, 0, 60);
        // The last row may be cut short where the look ends.
        let rows = if to < text.len() && rows.len() > 1 { &rows[..rows.len() - 1] } else { &rows[..] };
        let counts: Vec<usize> = rows.iter().map(|r| spans(&head[r.from as usize..(r.from as usize + r.len as usize)], sep as u8).len()).collect();
        let first = counts.first().copied().unwrap_or(1);
        if first < 2 {
            return 0.;
        }
        counts.iter().filter(|c| **c == first).count() as f64 / counts.len() as f64
    };
    let mut best = (usual, score(usual));
    for sep in SEPARATORS {
        let now = score(sep);
        if now > best.1 + 0.05 {
            best = (sep, now);
        }
    }
    best.0
}

impl Table {
    pub fn new(text: impl Into<Arc<str>>, sep: char) -> Table {
        let text = text.into();
        let (rows, lead, cols, old) = index(&text, sep as u8, 0, usize::MAX);
        let line = line_of(&text, old);
        let lead = text[..lead].into();
        Table { bufs: vec![text], rows, lead, sep: sep as u8, line, cols, from: (0..cols as u32).map(Some).collect(), undo: Vec::new(), redo: Vec::new(), rev: 0, next: 1, saved: 0, gathering: false }
    }

    /// A table made of `rows`, each cell quoted only where it must be.
    pub fn from_rows<S: AsRef<str>>(rows: impl IntoIterator<Item = Vec<S>>, sep: char) -> Table {
        let mut text = String::new();
        for row in rows {
            write_row(&mut text, row.iter().map(|c| cell_written(c.as_ref(), sep, false)), sep as u8);
            text.push('\n');
        }
        Table::new(text, sep)
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn sep(&self) -> char {
        self.sep as char
    }

    /// Which column of the file as it was read a column is.
    pub fn origin(&self, col: usize) -> Option<u32> {
        self.from.get(col).copied().flatten()
    }

    /// From here on its columns are the file's, as they stand: it was
    /// written as another kind of file.
    pub fn rooted(&mut self) {
        self.from = (0..self.cols as u32).map(Some).collect();
    }

    fn origins(&self) -> Vec<Option<u32>> {
        (0..self.cols).map(|c| self.origin(c)).collect()
    }

    /// How its lines end.
    pub fn line_end(&self) -> &'static str {
        self.line
    }

    /// Counts up at every change, and goes back with an undo.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn dirty(&self) -> bool {
        self.rev != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.rev;
    }

    fn written(&self, row: Row) -> &str {
        &self.bufs[row.buf as usize][row.from as usize..row.from as usize + row.len as usize]
    }

    /// A row as it is written in the file.
    pub fn row_text(&self, row: usize) -> &str {
        self.rows.get(row).map_or("", |r| self.written(*r))
    }

    /// Where a row begins in the text of the whole file, and the row that
    /// holds a byte of it.
    pub fn row_start(&self, row: usize) -> usize {
        self.lead.len() + self.rows.iter().take(row).map(|r| r.len as usize + r.end as usize).sum::<usize>()
    }

    pub fn row_at(&self, byte: usize) -> usize {
        let mut end = self.lead.len();
        let at = self.rows.iter().position(|r| {
            end += r.len as usize + r.end as usize;
            byte < end
        });
        at.unwrap_or(self.rows.len().saturating_sub(1))
    }

    /// What every cell of a row says, as many as the row has.
    pub fn row(&self, row: usize) -> Vec<Cow<'_, str>> {
        let text = self.row_text(row);
        if text.is_empty() {
            return Vec::new();
        }
        spans(text, self.sep).into_iter().map(|s| said(&text[s])).collect()
    }

    /// A row's cells, each with whether it is written in quotes: where a
    /// file has both, nothing at all is a missing value and `""` an empty
    /// text.
    pub fn row_quoted(&self, row: usize) -> Vec<(Cow<'_, str>, bool)> {
        let text = self.row_text(row);
        if text.is_empty() {
            return Vec::new();
        }
        spans(text, self.sep).into_iter().map(|s| (said(&text[s.clone()]), text[s].starts_with('"'))).collect()
    }

    /// What a cell says; nothing where its row ends before it.
    pub fn cell(&self, row: usize, col: usize) -> Cow<'_, str> {
        let text = self.row_text(row);
        let sep = self.sep;
        if !text.contains('"') {
            // Most rows: no quote to mind, so the cell is found by counting.
            return Cow::Borrowed(text.split(sep as char).nth(col).unwrap_or(""));
        }
        spans(text, sep).get(col).map_or(Cow::Borrowed(""), |s| said(&text[s.clone()]))
    }

    /// The whole file as it is now.
    pub fn text(&self) -> String {
        let mut out = String::with_capacity(self.len());
        self.write(|part| {
            out.push_str(part);
            Ok(())
        })
        .unwrap_or_default();
        out
    }

    /// About how many bytes the file is.
    pub fn len(&self) -> usize {
        self.lead.len() + self.rows.iter().map(|r| r.len as usize + r.end as usize).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The file given out in parts, in order. Rows that stand together in
    /// the text as it was read go out as one.
    pub fn write(&self, mut put: impl FnMut(&str) -> std::io::Result<()>) -> std::io::Result<()> {
        put(&self.lead)?;
        let mut run: Option<(u32, usize, usize)> = None;
        let last = self.rows.len().saturating_sub(1);
        for (ix, row) in self.rows.iter().enumerate() {
            let (from, to) = (row.from as usize, row.from as usize + (row.len + row.end) as usize);
            match run {
                Some((buf, a, b)) if buf == row.buf && b == from => run = Some((buf, a, to)),
                _ => {
                    if let Some((buf, a, b)) = run {
                        put(&self.bufs[buf as usize][a..b])?;
                    }
                    run = Some((row.buf, from, to));
                }
            }
            // A row that was the file's last, with no line break, and is
            // not the last any more.
            if row.end == 0 && ix < last {
                if let Some((buf, a, b)) = run.take() {
                    put(&self.bufs[buf as usize][a..b])?;
                }
                put(self.line)?;
            }
        }
        if let Some((buf, a, b)) = run {
            put(&self.bufs[buf as usize][a..b])?;
        }
        Ok(())
    }

    // -- changing

    fn push(&mut self, step: Step, cols: usize, at: (usize, usize)) {
        self.redo.clear();
        self.undo.push(Change { step, cols, at, rev: self.rev, lead: None, from: self.from.clone() });
        self.rev = self.next;
        self.next += 1;
        fn weigh(step: &Step) -> usize {
            match step {
                Step::Rows(r) => r.len(),
                Step::Splice { out, .. } => out.len(),
                Step::Order(o) => o.len() / 4,
                Step::All(r) => r.len(),
                Step::Many(all) => all.iter().map(weigh).sum(),
            }
        }
        // Inside `together` every step so far is still one that may be
        // gathered.
        if self.gathering {
            return;
        }
        let mut all: usize = self.undo.iter().map(|c| weigh(&c.step)).sum();
        while self.undo.len() > STEPS || (all > STEP_ROWS && self.undo.len() > 1) {
            all -= weigh(&self.undo.remove(0).step);
        }
    }

    /// What `work` changes, as one step.
    pub fn together<T>(&mut self, work: impl FnOnce(&mut Table) -> T) -> T {
        if std::mem::replace(&mut self.gathering, true) {
            return work(self);
        }
        let first = self.undo.len();
        let out = work(self);
        self.gathering = false;
        if self.undo.len() > first + 1 {
            let made: Vec<Change> = self.undo.drain(first..).collect();
            let (cols, at, rev) = (made[0].cols, made[0].at, made[0].rev);
            let lead = made.iter().find_map(|c| c.lead.clone());
            let from = made[0].from.clone();
            self.undo.push(Change { step: Step::Many(made.into_iter().rev().map(|c| c.step).collect()), cols, at, rev, lead, from });
        }
        out
    }

    /// The whole file given another text, as one step: what was written in
    /// it as plain text.
    pub fn retext(&mut self, text: impl Into<Arc<str>>) {
        let text: Arc<str> = text.into();
        let buf = self.bufs.len() as u32;
        let (rows, lead, cols, old) = index(&text, self.sep, buf, usize::MAX);
        // One written anew with other line ends goes on with them.
        if old != (self.line == "\r") {
            self.line = line_of(&text, old);
        }
        let names: Vec<String> = self.row(0).into_iter().map(|c| c.into_owned()).collect();
        let before = std::mem::replace(&mut self.lead, text[..lead].into());
        self.bufs.push(text);
        let was = self.cols;
        let back = self.turn(Step::All(rows));
        self.push(back, was, (0, 0));
        self.undo.last_mut().expect("just pushed").lead = Some(before);
        let now: Vec<String> = self.row(0).into_iter().map(|c| c.into_owned()).collect();
        self.from = realigned(&self.from, &names, &now).into();
        self.cols = cols;
    }

    /// Makes a step and answers the one that takes it back.
    fn turn(&mut self, step: Step) -> Step {
        match step {
            Step::Rows(rows) => Step::Rows(rows.into_iter().map(|(ix, row)| (ix, std::mem::replace(&mut self.rows[ix as usize], row))).collect()),
            Step::Splice { at, put, out } => {
                let n = out.len();
                let was: Vec<Row> = self.rows.splice(at..at + put, out).collect();
                Step::Splice { at, put: n, out: was }
            }
            Step::Order(order) => {
                let was = self.rows.clone();
                let mut back = vec![0u32; order.len()];
                for (to, from) in order.iter().enumerate() {
                    self.rows[to] = was[*from as usize];
                    back[*from as usize] = to as u32;
                }
                Step::Order(back)
            }
            Step::All(rows) => Step::All(std::mem::replace(&mut self.rows, rows)),
            Step::Many(all) => {
                let mut back: Vec<Step> = all.into_iter().map(|s| self.turn(s)).collect();
                back.reverse();
                Step::Many(back)
            }
        }
    }

    fn step(&mut self, forward: bool) -> Option<(usize, usize)> {
        let change = if forward { self.redo.pop() } else { self.undo.pop() }?;
        let (rev, cols, at) = (change.rev, change.cols, change.at);
        let step = self.turn(change.step);
        let lead = change.lead.map(|l| std::mem::replace(&mut self.lead, l));
        let back = Change { step, cols: std::mem::replace(&mut self.cols, cols), at, rev: std::mem::replace(&mut self.rev, rev), lead, from: std::mem::replace(&mut self.from, change.from) };
        if forward { self.undo.push(back) } else { self.redo.push(back) }
        Some(at)
    }

    /// Takes the last change back; the cell it was made at.
    pub fn undo(&mut self) -> Option<(usize, usize)> {
        self.step(false)
    }

    pub fn redo(&mut self) -> Option<(usize, usize)> {
        self.step(true)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// A text of rows, for `Row`s to point into.
    fn keep(&mut self, text: String) -> u32 {
        self.bufs.push(text.into());
        self.bufs.len() as u32 - 1
    }

    /// Rows written anew: each of `rows` with its cells as `with` writes
    /// them, given the row's number and its cells as they are written.
    /// None from `with` leaves the row as it is.
    fn rewritten(&mut self, rows: impl Iterator<Item = usize>, mut with: impl FnMut(usize, Vec<&str>) -> Option<Vec<String>>) -> Vec<(u32, Row)> {
        let mut text = String::new();
        let mut made: Vec<(u32, Row)> = Vec::new();
        let buf = self.bufs.len() as u32;
        for ix in rows {
            let Some(row) = self.rows.get(ix).copied() else { continue };
            let was = self.written(row);
            let cells = if was.is_empty() { Vec::new() } else { spans(was, self.sep).into_iter().map(|s| &was[s]).collect() };
            let Some(cells) = with(ix, cells) else { continue };
            let from = text.len();
            write_row(&mut text, cells.into_iter(), self.sep);
            let len = text.len() - from;
            // The row's own end goes with it.
            let tail = row.from as usize + row.len as usize;
            text.push_str(&self.bufs[row.buf as usize][tail..tail + row.end as usize]);
            made.push((ix as u32, Row { from: from as u64, buf, len: len as u32, end: row.end }));
        }
        if !made.is_empty() {
            self.keep(text);
        }
        made
    }

    /// Puts each value in its cell, as one step. A cell that says it
    /// already is left as it is written. Answers whether anything changed.
    pub fn set(&mut self, mut cells: Vec<(usize, usize, String)>) -> bool {
        // The last word on a cell said twice is the one kept.
        cells.sort_by_key(|(r, c, _)| (*r, *c));
        let first = cells.first().map(|(r, c, _)| (*r, *c)).unwrap_or_default();
        let (sep, cols) = (self.sep as char, self.cols);
        let mut groups: Vec<(usize, Range<usize>)> = Vec::new();
        for (ix, (row, _, _)) in cells.iter().enumerate() {
            match groups.last_mut() {
                Some((r, span)) if r == row => span.end = ix + 1,
                _ => groups.push((*row, ix..ix + 1)),
            }
        }
        let mut widest = 0;
        let mut at = 0;
        let made = self.rewritten(groups.iter().map(|(r, _)| *r), |row, was| {
            while groups[at].0 != row {
                at += 1;
            }
            let mut now: Vec<String> = was.iter().map(|c| c.to_string()).collect();
            let mut changed = false;
            for (_, col, value) in &cells[groups[at].1.clone()] {
                if *col >= now.len() {
                    if value.is_empty() {
                        continue;
                    }
                    now.resize(col + 1, String::new());
                }
                if said(&now[*col]) != value.as_str() {
                    now[*col] = cell_written(value, sep, now[*col].starts_with('"'));
                    changed = true;
                }
            }
            widest = widest.max(now.len());
            changed.then_some(now)
        });
        if made.is_empty() {
            return false;
        }
        let back = self.turn(Step::Rows(made));
        self.push(back, cols, first);
        self.cols = cols.max(widest);
        true
    }

    /// Rows put in before `at`, which may be one past the last.
    pub fn insert_rows<S: AsRef<str>>(&mut self, at: usize, rows: &[Vec<S>]) {
        let at = at.min(self.rows.len());
        let (sep, cols) = (self.sep as char, self.cols.max(1));
        let (mut text, mut made, mut widest) = (String::new(), Vec::new(), cols);
        let buf = self.bufs.len() as u32;
        // A file whose last line has no end goes on having none.
        let open = at == self.rows.len() && self.rows.last().is_some_and(|r| r.end == 0);
        for (ix, row) in rows.iter().enumerate() {
            let from = text.len();
            widest = widest.max(row.len());
            let cells = (0..cols.max(row.len())).map(|c| cell_written(row.get(c).map_or("", |v| v.as_ref()), sep, false));
            write_row(&mut text, cells, self.sep);
            let len = (text.len() - from) as u32;
            let end = if open && ix + 1 == rows.len() { "" } else { self.line };
            text.push_str(end);
            made.push(Row { from: from as u64, buf, len, end: end.len() as u32 });
        }
        self.keep(text);
        let put = made.len();
        let cols = self.cols;
        self.turn(Step::Splice { at, put: 0, out: made });
        self.push(Step::Splice { at, put, out: Vec::new() }, cols, (at, 0));
        self.cols = widest;
    }

    /// The rows of `gone` taken out, whatever their order.
    pub fn delete_rows(&mut self, gone: &[usize]) {
        let Some(first) = gone.iter().min().copied().filter(|r| *r < self.rows.len()) else { return };
        let cols = self.cols;
        let mut sorted: Vec<usize> = gone.iter().copied().filter(|r| *r < self.rows.len()).collect();
        sorted.sort_unstable();
        sorted.dedup();
        let back = if sorted[sorted.len() - 1] - first + 1 == sorted.len() {
            self.turn(Step::Splice { at: first, put: sorted.len(), out: Vec::new() })
        } else {
            let mut drop = sorted.iter().copied().peekable();
            let kept = self.rows.iter().enumerate().filter(|(ix, _)| drop.next_if_eq(ix).is_none()).map(|(_, r)| *r).collect();
            self.turn(Step::All(kept))
        };
        self.push(back, cols, (first.min(self.rows.len().saturating_sub(1)), 0));
    }

    /// Every row put where `order` says: the row at `order[i]` comes to
    /// stand at `i`. Not every row once is no order, and does nothing.
    pub fn reorder(&mut self, order: Vec<u32>, at: (usize, usize)) {
        let mut seen = vec![false; self.rows.len()];
        let whole = order.len() == seen.len() && order.iter().all(|i| seen.get_mut(*i as usize).is_some_and(|s| !std::mem::replace(s, true)));
        if !whole || order.iter().enumerate().all(|(a, b)| a == *b as usize) {
            return;
        }
        let cols = self.cols;
        let back = self.turn(Step::Order(order));
        self.push(back, cols, at);
    }

    /// The rows `from..to` moved so that they begin where `to_row` is now.
    pub fn move_rows(&mut self, rows: Range<usize>, to: usize) {
        if rows.is_empty() || rows.end > self.rows.len() || to > self.rows.len() || (rows.start..=rows.end).contains(&to) {
            return;
        }
        let mut order: Vec<u32> = (0..self.rows.len() as u32).collect();
        if to < rows.start { order[to..rows.end].rotate_right(rows.len()) } else { order[rows.start..to].rotate_left(rows.len()) }
        let at = if to < rows.start { to } else { to - rows.len() };
        self.reorder(order, (at, 0));
    }

    /// Every row's cells as they are written, made into others.
    fn columns(&mut self, at: (usize, usize), cols: usize, origins: Vec<Option<u32>>, mut with: impl FnMut(usize, Vec<&str>) -> Option<Vec<String>>) {
        let was = self.cols;
        let made = self.rewritten(0..self.rows.len(), |ix, cells| with(ix, cells));
        if made.is_empty() {
            return;
        }
        let back = self.turn(Step::Rows(made));
        self.push(back, was, at);
        self.cols = cols;
        self.from = origins.into();
    }

    /// Columns put in before `at`: `values` says what each row has in them,
    /// and how many there are is its first row's.
    pub fn insert_cols(&mut self, at: usize, count: usize, mut values: impl FnMut(usize) -> Vec<String>) {
        if count == 0 {
            return;
        }
        let (sep, cols) = (self.sep as char, self.cols);
        let mut origins = self.origins();
        origins.splice(at.min(cols)..at.min(cols), std::iter::repeat_n(None, count));
        self.columns((0, at), cols + count, origins, |ix, cells| {
            let mut now: Vec<String> = cells.iter().map(|c| c.to_string()).collect();
            // A row that ends before the column is made to reach it.
            now.resize(now.len().max(at), String::new());
            let mut put = values(ix);
            put.resize(count, String::new());
            now.splice(at..at, put.iter().map(|v| cell_written(v, sep, false)));
            Some(now)
        });
    }

    pub fn delete_cols(&mut self, gone: &[usize]) {
        let gone: std::collections::HashSet<usize> = gone.iter().copied().filter(|c| *c < self.cols).collect();
        if gone.is_empty() || gone.len() >= self.cols {
            return;
        }
        let first = gone.iter().min().copied().unwrap_or(0);
        let origins = self.origins().into_iter().enumerate().filter(|(c, _)| !gone.contains(c)).map(|(_, o)| o).collect();
        self.columns((0, first), self.cols - gone.len(), origins, |_, cells| cells.iter().enumerate().any(|(c, _)| gone.contains(&c)).then(|| cells.iter().enumerate().filter(|(c, _)| !gone.contains(c)).map(|(_, v)| v.to_string()).collect()));
    }

    /// The columns put where `order` says, as `reorder` puts rows.
    pub fn reorder_cols(&mut self, order: &[usize]) {
        let mut seen = vec![false; self.cols];
        if order.len() != self.cols || !order.iter().all(|i| seen.get_mut(*i).is_some_and(|s| !std::mem::replace(s, true))) {
            return;
        }
        let origins = order.iter().map(|c| self.origin(*c)).collect();
        self.columns((0, 0), self.cols, origins, |_, cells| {
            let mut now: Vec<String> = order.iter().map(|c| cells.get(*c).map(|v| v.to_string()).unwrap_or_default()).collect();
            // A short row stays no longer than it has to be.
            while now.len() > cells.len() && now.last().is_some_and(String::is_empty) {
                now.pop();
            }
            Some(now)
        });
    }

    /// The whole table made of other rows, as one step.
    pub fn replace_all<S: AsRef<str>>(&mut self, rows: &[Vec<S>]) {
        let was = self.cols;
        let (sep, mut text, mut made) = (self.sep as char, String::new(), Vec::new());
        let buf = self.bufs.len() as u32;
        for row in rows {
            let from = text.len();
            write_row(&mut text, row.iter().map(|c| cell_written(c.as_ref(), sep, false)), self.sep);
            let len = (text.len() - from) as u32;
            text.push_str(self.line);
            made.push(Row { from: from as u64, buf, len, end: self.line.len() as u32 });
        }
        self.keep(text);
        let back = self.turn(Step::All(made));
        self.push(back, was, (0, 0));
        self.cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        self.from = Arc::new([]);
    }

    /// The same cells written with another separator, as one step. The
    /// rows of steps before it are written with the old one, so there is no
    /// going back past it.
    pub fn set_sep(&mut self, sep: char) {
        if sep as u8 == self.sep || !sep.is_ascii() {
            return;
        }
        let cols = self.cols;
        let old = self.sep;
        let mut text = String::with_capacity(self.len());
        let mut made = Vec::with_capacity(self.rows.len());
        let buf = self.bufs.len() as u32;
        for row in &self.rows {
            let was = self.written(*row);
            let from = text.len();
            write_row(&mut text, spans(was, old).into_iter().map(|s| cell_written(&said(&was[s.clone()]), sep, was[s].starts_with('"'))), sep as u8);
            let len = text.len() - from;
            let tail = row.from as usize + row.len as usize;
            text.push_str(&self.bufs[row.buf as usize][tail..tail + row.end as usize]);
            made.push(Row { from: from as u64, buf, len: len as u32, end: row.end });
        }
        self.keep(text);
        self.rows = made;
        (self.sep, self.cols) = (sep as u8, cols);
        self.undo.clear();
        self.redo.clear();
        self.rev = self.next;
        self.next += 1;
    }

    /// The same text cut by another separator: for a file that was read
    /// with the wrong one. Nothing in the file changes.
    pub fn reread(&self, sep: char) -> Table {
        let mut again = Table::new(self.text(), sep);
        (again.rev, again.next, again.saved) = (self.rev, self.next, self.saved);
        again
    }
}

/// Which of the file's columns each is in a text written anew, by the
/// columns' names: `was` in the text before and `now` in this one. One
/// whose name is another, with as many columns as there were, is the one
/// that stood in its place.
fn realigned(from: &[Option<u32>], was: &[String], now: &[String]) -> Vec<Option<u32>> {
    let only = |all: &[String], name: &str| {
        let mut at = all.iter().enumerate().filter(|(_, n)| *n == name).map(|(c, _)| c);
        at.next().filter(|_| at.next().is_none())
    };
    (0..now.len())
        .map(|c| {
            let old = if was.get(c) == Some(&now[c]) {
                Some(c)
            } else {
                only(was, &now[c]).filter(|_| only(now, &now[c]).is_some()).or_else(|| (was.len() == now.len() && !now.contains(&was[c])).then_some(c))
            };
            old.and_then(|c| from.get(c).copied().flatten())
        })
        .collect()
}

fn write_row(out: &mut String, cells: impl Iterator<Item = String>, sep: u8) {
    let from = out.len();
    let mut any = false;
    for (ix, cell) in cells.enumerate() {
        if ix > 0 {
            out.push(sep as char);
        }
        any = true;
        out.push_str(&cell);
    }
    // One empty cell alone is written in quotes, or its row would be a line
    // with nothing on it.
    if any && out.len() == from {
        out.push_str("\"\"");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a, b ,\"c\"\r\n\"x,\"\"y\"\"\",2\r\n\r\n3,\"4\n5\",6";

    #[test]
    fn a_row_is_found_by_a_place_in_the_text() {
        let t = Table::new(TEXT, ',');
        for row in 0..t.rows() {
            let at = t.row_start(row);
            assert!(TEXT[at..].starts_with(t.row_text(row)));
            assert_eq!((t.row_at(at), t.row_at(at + t.row_text(row).len() - 1)), (row, row));
        }
        assert_eq!((t.row_at(TEXT.len()), Table::new("", ',').row_at(3)), (2, 0));
    }

    #[test]
    fn what_is_not_touched_is_saved_as_it_was() {
        for text in [TEXT, "\u{feff}a,b\n1,2\n", "\n\na\nb\n\n", "", "5\" pipe,x\n\"\"\"q\"\"\",y\n"] {
            assert_eq!(Table::new(text, ',').text(), text);
        }
        let mut t = Table::new(TEXT, ',');
        assert_eq!((t.rows(), t.cols()), (3, 3));
        assert_eq!(t.row(1), ["x,\"y\"", "2"]);
        assert_eq!(t.cell(2, 1), "4\n5");
        assert_eq!(t.cell(1, 2), "");
        assert!(t.set(vec![(1, 1, "two, too".into())]));
        assert_eq!(t.text(), "a, b ,\"c\"\r\n\"x,\"\"y\"\"\",\"two, too\"\r\n\r\n3,\"4\n5\",6");
        assert!(t.set(vec![(1, 2, "z".into()), (0, 2, "C".into())]));
        assert_eq!(t.text(), "a, b ,\"C\"\r\n\"x,\"\"y\"\"\",\"two, too\",z\r\n\r\n3,\"4\n5\",6");
        assert!(!t.set(vec![(0, 0, "a".into())]));
    }

    #[test]
    fn every_change_is_taken_back_and_made_again() {
        let mut t = Table::new(TEXT, ',');
        let mut states = vec![(t.text(), t.cols())];
        type Change = fn(&mut Table);
        let changes: &[Change] = &[
            |t| assert!(t.set(vec![(0, 4, "far".into())])),
            |t| t.insert_rows(1, &[vec!["n", "e\nw"], vec![]]),
            |t| t.delete_rows(&[0, 2]),
            |t| t.insert_rows(99, &[vec!["last"]]),
            |t| t.insert_cols(1, 2, |ix| vec![ix.to_string()]),
            |t| t.delete_cols(&[0, 3]),
            |t| t.reorder(vec![2, 0, 1, 3], (0, 0)),
            |t| t.move_rows(0..1, 4),
            |t| t.reorder_cols(&[4, 3, 2, 1, 0]),
            |t| t.delete_rows(&[1, 2]),
            |t| t.replace_all(&[vec!["only"]]),
            |t| t.together(|t| {
                t.insert_rows(1, &[vec!["p"], vec!["q"]]);
                t.insert_cols(1, 1, |_| vec!["k".into()]);
                t.delete_rows(&[0]);
            }),
            |t| t.retext("\n\nnew,text\n1,2"),
        ];
        for change in changes {
            change(&mut t);
            assert_ne!(t.text(), states.last().unwrap().0);
            // What it writes is read back as the same table.
            let again = Table::new(t.text(), ',');
            assert_eq!(again.rows(), t.rows());
            for r in 0..t.rows() {
                assert_eq!(again.row(r), t.row(r));
            }
            states.push((t.text(), t.cols()));
        }
        assert!(t.dirty());
        for was in states.iter().rev().skip(1) {
            t.undo().unwrap();
            assert_eq!((t.text(), t.cols()), *was);
        }
        assert!(!t.dirty() && !t.can_undo());
        for now in &states[1..] {
            t.redo().unwrap();
            assert_eq!((t.text(), t.cols()), *now);
        }
        assert!(!t.can_redo());
    }

    /// A column is known for the one it was in the file, however it was
    /// moved, and again once that is taken back.
    #[test]
    fn a_column_is_known_wherever_it_goes() {
        let from = |t: &Table| (0..t.cols()).map(|c| t.origin(c)).collect::<Vec<_>>();
        let mut t = Table::new("a,b,c\n1,2,3\n", ',');
        t.insert_cols(1, 1, |_| vec!["n".into()]);
        assert_eq!(from(&t), [Some(0), None, Some(1), Some(2)]);
        t.reorder_cols(&[3, 2, 1, 0]);
        t.delete_cols(&[1]);
        assert_eq!(from(&t), [Some(2), None, Some(0)]);
        t.set(vec![(0, 4, "far".into())]);
        assert_eq!(from(&t), [Some(2), None, Some(0), None, None]);
        t.retext("x,a,new\n1,2,3\n");
        assert_eq!(from(&t), [None, Some(0), None]);
        for _ in 0..5 {
            t.undo();
        }
        assert_eq!(from(&t), [Some(0), Some(1), Some(2)]);
        t.retext("a,renamed,c\n");
        assert_eq!(from(&t), [Some(0), Some(1), Some(2)]);
        t.retext("c,b,a\n");
        assert_eq!(from(&t), [Some(2), Some(1), Some(0)]);
    }

    /// Lines that end in a carriage return alone are lines, and stay so. One
    /// loose in a file of other lines, or in quotes, is a letter.
    #[test]
    fn an_old_macs_lines_are_rows() {
        let text = "sku,name\rA-1,\"Bolt, M6\"\rA-2,\"two\rlines\"\r";
        let mut t = Table::new(text, ',');
        assert_eq!((t.rows(), t.cols(), t.line_end()), (3, 2, "\r"));
        assert_eq!((t.row(1), t.cell(2, 1)), (vec!["A-1".into(), "Bolt, M6".into()], "two\rlines".into()));
        assert_eq!(t.text(), text);
        t.set(vec![(1, 0, "B-1".into())]);
        t.insert_rows(3, &[vec!["A-3"]]);
        assert_eq!(t.text(), "sku,name\rB-1,\"Bolt, M6\"\rA-2,\"two\rlines\"\rA-3,\r");
        assert_eq!(sniff("a;b\r1;2\r3;4\r", "csv"), ';');
        assert_eq!(Table::new("a,b\n1,2\r3,4\n", ',').rows(), 2);
        assert_eq!(Table::new("a,\"b\rc\"", ',').rows(), 1);
        assert_eq!(Table::new("a,b\r", ',').rows(), 1);
    }

    #[test]
    fn rows_move_both_ways() {
        let rows = |t: &Table| (0..t.rows()).map(|r| t.cell(r, 0).to_string()).collect::<String>();
        let mut t = Table::new("a\nb\nc\nd\ne", ',');
        t.move_rows(0..2, 4);
        assert_eq!(rows(&t), "cdabe");
        t.move_rows(3..5, 0);
        assert_eq!(rows(&t), "becda");
        assert_eq!(t.text(), "b\ne\nc\nd\na\n");
    }

    #[test]
    fn the_separator_is_found() {
        assert_eq!(sniff("a;b;c\n1,5;2;3\n", "csv"), ';');
        assert_eq!(sniff("a\tb\n1\t2\n", "csv"), '\t');
        assert_eq!(sniff("a,b\n1,2\n", "tsv"), ',');
        assert_eq!(sniff("name\nAda\n", "csv"), ',');
        assert_eq!(sniff("when|what\n1|\"a,b\"\n", "csv"), '|');
        let mut t = Table::new("a,\"b;c\"\n1,2\n", ',');
        t.set_sep(';');
        assert_eq!(t.text(), "a;\"b;c\"\n1;2\n");
    }
}
