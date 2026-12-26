//! What comes next, in gray after the caret of a page and not in the document yet (`crate::suggest::Grays`). The page is laid out by the engine once more with the words in it, from a copy of the document whose blocks are shared, and drawn by the code that draws every page: they have the run's own face and size, wrap as the paragraph wraps, take a cell's room, and in a paragraph set from the left are there in ink, in the same places, once they are taken. What was typed stands where it stood (`held`): the line the caret is in keeps its letters, in a paragraph of any alignment, and only what is under it goes down where the words need more rows. Where that cannot be (a footer grows upwards, a cell stands by its foot), the words are cut to what the caret's line has room for.

use std::path::PathBuf;
use std::rc::Rc;

use wordcraft_doc::props::{Align, Rgb, TextColor};
use wordcraft_doc::{Document, PartKind, Path, StoryRef};
use wordcraft_geom::Rect;
use wordcraft_layout::para::{ClKind, ParaLayout};
use wordcraft_layout::Placed;

use super::*;
use crate::suggest::{one_line, Gray, Grays, Near, Sides};

/// The words, and the pages with them on.
#[derive(Default)]
pub(super) struct Ghost {
    gray: Gray<(Pos, u64)>,
    seen: Option<Rc<Seen>>,
    /// How many times pages were laid out with words in them, so a picture knows its own.
    turns: u64,
}

/// The document as it is seen with the words in it.
pub(super) struct Seen {
    words: String,
    of: (Pos, u64, usize),
    pub(super) doc: Document,
    pub(super) layout: Arc<DocLayout>,
    /// What a picture of a page is known by (`Drawn::rev`), which no revision of the document's own is.
    pub(super) rev: u64,
    put: Put,
}

/// What was put in a paragraph: the words at the caret, and a line's end among them or in what follows, counted from the caret.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Put {
    at: usize,
    words: usize,
    end: Option<usize>,
}

impl Put {
    /// A place of the paragraph's own as it is with the words in it. The caret's is after them.
    fn on(&self, off: usize) -> usize {
        if off < self.at {
            return off;
        }
        let to = off + self.words;
        to + usize::from(self.end.is_some_and(|end| self.at + end <= to))
    }

    fn back(&self, off: usize) -> usize {
        if off <= self.at {
            return off;
        }
        let off = off - usize::from(self.end.is_some_and(|end| self.at + end < off));
        off.saturating_sub(self.words).max(self.at)
    }
}

/// The line a place is in: its page, its paragraph as laid out, which of its lines, and where that paragraph's column and that line begin on the page.
struct Row {
    page: usize,
    para: Arc<ParaLayout>,
    li: usize,
    x: f32,
    y: f32,
}

fn row(layout: &DocLayout, pos: &Pos, hint: usize) -> Option<Row> {
    let page = layout.caret_on(pos, hint)?.page;
    let p = layout.pages.get(page)?;
    [&p.items, &p.header, &p.footer].into_iter().flatten().find_map(|it| match it {
        Placed::Lines { story, path, para, l0, l1, x, y, .. } if *story == pos.story && *path == pos.path => {
            let li = para.line_of(pos.off);
            let (first, line) = (para.lines.get(*l0)?, para.lines.get(li)?);
            (*l0..*l1).contains(&li).then(|| Row { page, para: para.clone(), li, x: *x, y: y + line.top - first.top })
        }
        _ => None,
    })
}

/// How much of what is laid out from `off` on goes in a line from `x` to its right edge, in bytes; none where all of its line does.
fn fits(para: &ParaLayout, li: usize, off: usize, mut x: f32) -> Option<usize> {
    let line = para.lines.get(li)?;
    let mut last = 0;
    for c in para.clusters.iter().skip_while(|c| c.start < off).take_while(|c| !matches!(c.kind, ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)) {
        x += c.adv;
        if x > line.right + 0.5 && c.kind != ClKind::Space {
            return Some(last);
        }
        if c.break_after {
            last = c.end - off;
        }
    }
    None
}

/// The letters of the caret's line that were there stand where they stood, and what is new goes on from the caret, no farther than the line's right edge. None where they already do.
fn held(layout: &DocLayout, now: &Row, was: &Row, off: usize) -> Option<DocLayout> {
    let (own, before) = (now.para.lines.get(now.li)?, was.para.lines.get(was.li)?);
    if !own.vis.is_empty() || !before.vis.is_empty() {
        return None;
    }
    let caret = |r: &Row| r.para.x_of(r.li, off);
    let (from, to) = (caret(now)?, caret(was)?);
    let typed = now.para.clusters[own.c0..own.c1].iter().take_while(|c| c.start < off).count();
    let stands = own.xs.iter().zip(&before.xs).take(typed).all(|(a, b)| (a - b).abs() < 0.05);
    if stands && (from - to).abs() < 0.05 {
        return None;
    }
    let mut para = (*now.para).clone();
    let line = &mut para.lines[now.li];
    let end = line.xs.last().copied().unwrap_or(from);
    let by = if end > from && to + end - from > line.right { ((line.right - to) / (end - from)).clamp(0.8, 1.) } else { 1. };
    for (i, x) in line.xs.iter_mut().enumerate() {
        *x = if i < typed { before.xs.get(i).copied().unwrap_or(*x) } else { to + (*x - from) * by };
    }
    let (para, mut out) = (Arc::new(para), layout.clone());
    for it in out.pages.iter_mut().flat_map(|p| p.items.iter_mut().chain(&mut p.header).chain(&mut p.footer)) {
        if let Placed::Lines { para: old, .. } = it {
            if Arc::ptr_eq(old, &now.para) {
                *old = para.clone();
            }
        }
    }
    Some(out)
}

/// The cells beside the caret's, and those joined to one of its row from over it, keep their words where they were: set by their middle or their foot, they would go down as the row grows. None where they do.
fn held_beside(layout: &DocLayout, real: &DocLayout, pos: &Pos) -> Option<DocLayout> {
    let own = pos.path.0.get(..pos.path.0.len().checked_sub(1)?).filter(|p| p.len() >= 3)?;
    let (table, row) = (&own[..own.len() - 2], own[own.len() - 2]);
    let beside = |it: &Placed| matches!(it, Placed::Lines { story, path, .. } if *story == pos.story && path.0.starts_with(table) && path.0.get(table.len()).is_some_and(|r| *r <= row) && !path.0.starts_with(own));
    let mut out = None;
    for (n, (page, was)) in layout.pages.iter().zip(&real.pages).enumerate() {
        for (i, it) in page.items.iter().enumerate().filter(|(_, it)| beside(it)) {
            let Placed::Lines { path, l0, y, .. } = it else { continue };
            let old = was.items.iter().find_map(|w| match w {
                Placed::Lines { path: p, l0: l, y: at, .. } if beside(w) && p == path && l == l0 => Some(*at),
                _ => None,
            });
            if let Some(old) = old.filter(|old| (old - y).abs() > 0.05) {
                if let Some(Placed::Lines { y, .. }) = out.get_or_insert_with(|| layout.clone()).pages[n].items.get_mut(i) {
                    *y = old;
                }
            }
        }
    }
    out
}

/// The tables a place is in kept at the widths they are drawn at: one whose columns follow its words would make room for words nobody took.
fn hold_columns(doc: &mut Document, layout: &DocLayout, pos: &Pos) {
    for depth in 1..=pos.path.0.len() / 3 {
        let path = Path(pos.path.0[..depth * 3 - 2].to_vec());
        let Some(t) = doc.table(pos.story, &path).filter(|t| !t.props.fixed) else { continue };
        let mut grid: Vec<Option<f32>> = vec![None; t.grid.len()];
        for it in layout.pages.iter().flat_map(|p| p.items.iter().chain(&p.header).chain(&p.footer)) {
            let Placed::Cell { rect, table, row, cell, story, .. } = it else { continue };
            let Some(r) = t.rows.get(*row).filter(|_| *story == pos.story && *table == path) else { continue };
            let from: usize = r.cells.iter().take(*cell).map(|c| c.props.span.max(1) as usize).sum::<usize>();
            if let (Some(g), Some(1)) = (grid.get_mut(from), r.cells.get(*cell).map(|c| c.props.span.max(1))) {
                *g = Some(rect.w);
            }
        }
        let Some(grid) = grid.into_iter().collect::<Option<Vec<f32>>>() else { continue };
        if let Ok(t) = doc.table_mut(pos.story, &path) {
            (t.grid, t.props.fixed, t.props.width, t.props.width_pct) = (grid, true, None, None);
        }
    }
}

/// What parts two paragraphs of a text: a tab between the cells of a row, else a line's end.
fn between(a: &Path, b: &Path) -> char {
    for (a, b) in a.0.chunks(3).zip(b.0.chunks(3)) {
        if a.len() < 3 || b.len() < 3 || a[..2] != b[..2] {
            break;
        }
        if a[2] != b[2] {
            return '\t';
        }
    }
    '\n'
}

/// Pale beside its own ink on its ground.
fn pale(ink: TextColor, ground: Rgb) -> Rgb {
    let light = |c: Rgb| 0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32;
    let ink = match ink {
        TextColor::Rgb(c) => c,
        TextColor::Auto if light(ground) < 128. => Rgb(255, 255, 255),
        TextColor::Auto => Rgb(0, 0, 0),
    };
    // Light ink on a dark ground is lost sooner.
    let part = if light(ink) > light(ground) { 0.6 } else { 0.42 };
    let mix = |a: u8, b: u8| (a as f32 * part + b as f32 * (1. - part)).round() as u8;
    Rgb(mix(ink.0, ground.0), mix(ink.1, ground.1), mix(ink.2, ground.2))
}

/// The color a place stands on: a cell's, a paragraph's, or the page's.
fn ground(doc: &Document, layout: &DocLayout, pos: &Pos, hint: usize) -> Rgb {
    let page = doc.settings.page_color.unwrap_or(Rgb(255, 255, 255));
    let Some((c, p)) = layout.caret_on(pos, hint).and_then(|c| Some((c, layout.pages.get(c.page)?))) else { return page };
    let on = |r: &Rect| c.x >= r.x - 0.5 && c.x <= r.x + r.w + 0.5 && c.top + c.height / 2. >= r.y && c.top + c.height / 2. <= r.y + r.h;
    p.items.iter().filter_map(|it| match it {
        Placed::Fill { rect, color } if on(rect) => Some(*color),
        Placed::Shape { rect, fill: Some(color), .. } if on(rect) => Some(*color),
        _ => None,
    }).last().unwrap_or(page)
}

/// Words, the document with them in, its pages and where they went.
type Found = (String, Document, Arc<DocLayout>, Put);

/// The caret's line as it is without the words, and what they are set as.
struct Stand {
    pos: Pos,
    hint: usize,
    /// The last letter of the line before the caret, or the caret where it begins the line: at a line's very end the caret itself may be on the next.
    on: usize,
    real: Arc<DocLayout>,
    was: Row,
    caret: f32,
    props: wordcraft_doc::props::CharProps,
    base: Document,
}

impl Stand {
    fn of(session: &mut Session) -> Option<Stand> {
        let (pos, hint) = (session.sel.focus.clone(), session.page_hint);
        let real = session.layout();
        let was = row(&real, &pos, hint)?;
        let caret = was.para.x_of(was.li, pos.off)?;
        let own = session.doc.para_at(&pos)?;
        let mut props = session.typing_props().formatting();
        // As the letter before it has it, a table's style and all, but for what was chosen with the caret there.
        let beside = was.para.clusters.iter().rfind(|c| c.start < pos.off).and_then(|c| was.para.styles.get(c.style as usize)).map(|s| s.rc.color);
        let ink = props.color.or(beside).unwrap_or_else(|| session.doc.styles.resolve_char(own.props.style.as_deref(), &props).color);
        props.color = Some(TextColor::Rgb(pale(ink, ground(&session.doc, &real, &pos, hint))));
        (props.highlight, props.text_effects, props.underline) = (None, None, None);
        let start = was.para.lines[was.li].start.min(pos.off);
        let on = own.text[start..pos.off].char_indices().next_back().map_or(pos.off, |(i, _)| start + i);
        let mut base = session.doc.clone();
        hold_columns(&mut base, &real, &pos);
        Some(Stand { pos, hint, on, real, was, caret, props, base })
    }

    /// Whether the caret's line begins where it did, on the same page, and none of it has gone to the next.
    fn stands(&self, now: &Row) -> bool {
        let line = |r: &Row| r.para.lines[r.li].clone();
        let (a, b) = (line(now), line(&self.was));
        // In a line with words from right to left what is put in may part them another way.
        let typed = now.para.clusters[a.c0..a.c1].iter().take_while(|c| c.start < self.pos.off).count();
        let same = a.vis.is_empty() == b.vis.is_empty() && a.vis.iter().zip(&b.vis).take(typed).all(|(a, b)| (a.x - b.x).abs() < 0.05);
        now.page == self.was.page && (now.y - self.was.y).abs() < 0.05 && (now.x - self.was.x).abs() < 0.05 && a.start == b.start && same
    }

    /// Whether the caret was moved to give the words room, by more than the little a line set to both sides is spread by, or they run on past the line, as after a tab that figures stand by.
    fn pushed(&self, now: &Row) -> bool {
        let line = &now.para.lines[now.li];
        let (Some(at), Some(end)) = (now.para.x_of(now.li, self.pos.off), line.xs.last()) else { return false };
        let spread = matches!(now.para.rp.align, Align::Justify | Align::Distribute) && self.caret + (end - at) * 0.9 <= line.right;
        (at - self.caret).abs() > 0.05 && !spread || line.vis.is_empty() && *end > line.right + 12. && self.caret < line.right
    }

    fn lay(&self, session: &mut Session, words: &str, end: Option<usize>) -> Option<(Document, Arc<DocLayout>, Row)> {
        let mut doc = self.base.clone();
        let para = doc.para_mut(self.pos.story, &self.pos.path).ok()?;
        para.insert_text(self.pos.off, words, &self.props).ok()?;
        if let Some(at) = end.map(|end| self.pos.off + end) {
            let own = para.props_at(at).clone();
            para.insert_text(at, "\n", &own).ok()?;
        }
        let layout = pages(session, &doc);
        let now = row(&layout, &Pos { off: self.on, ..self.pos.clone() }, self.hint)?;
        Some((doc, layout, now))
    }

    /// The words where they go, or, where the caret's line cannot stand with them under it, how many of them it has room for.
    fn seen(&self, session: &mut Session, words: &str) -> Result<Found, usize> {
        let first = self.lay(session, words, None).ok_or(0usize)?;
        let room = fits(&first.2.para, self.was.li, self.pos.off, self.caret);
        let end = if !self.stands(&first.2) {
            // The word being typed went on to the next line with what goes on from it: that begins there by itself.
            Some(0)
        } else if self.pushed(&first.2) {
            // A line that is not set from the left moves as it grows, and so do words after a tab from the right: it is broken where its room ends, and put back.
            room
        } else {
            None
        };
        let (doc, layout, now) = if end.is_some() { self.lay(session, words, end).ok_or(0usize)? } else { first };
        if !self.stands(&now) {
            return Err(room.unwrap_or(words.len()).min(words.len()));
        }
        let layout = held(&layout, &now, &self.was, self.pos.off).map_or(layout, Arc::new);
        let layout = held_beside(&layout, &self.real, &self.pos).map_or(layout, Arc::new);
        Ok((words.to_string(), doc, layout, Put { at: self.pos.off, words: words.len(), end }))
    }
}

/// The document laid out with words after the caret, and those of them there is room for: what was typed stands where it stood, or there are none.
fn seen(session: &mut Session, words: &str) -> Option<Found> {
    let stand = Stand::of(session)?;
    let found = stand.seen(session, words).or_else(|room| match words[..room].trim_end() {
        "" => Err(0),
        short => stand.seen(session, short),
    });
    turn(session);
    found.ok()
}

/// The engine's pages of another document than its own. It keeps the last it laid out by the document's count of changes and by how figures are shown: two of those ways are one to a reader (`turn`), so going from one to the other has it lay out anew with what it knows of every paragraph, and the count stays.
fn pages(session: &mut Session, doc: &Document) -> Arc<DocLayout> {
    let own = std::mem::replace(&mut session.doc, doc.clone());
    turn(session);
    let layout = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.layout()));
    session.doc = own;
    layout.unwrap_or_default()
}

fn turn(session: &mut Session) {
    use wordcraft_layout::NumeralMode::*;
    session.view.numeral = match session.view.numeral {
        Arabic => System,
        System => Arabic,
        other => other,
    };
}

impl Grays for WordPane {
    type At = (Pos, u64);

    fn gray(&self) -> &Gray<Self::At> {
        &self.ghost.gray
    }

    fn gray_mut(&mut self) -> &mut Gray<Self::At> {
        &mut self.ghost.gray
    }

    fn gray_place(&self) -> Option<Self::At> {
        let s = &self.session;
        let open = s.doc.settings.protection.as_deref().is_none_or(|p| p == "trackedChanges" || p == "none");
        (open && s.sel.is_collapsed() && s.math.is_none() && self.composing.is_none() && self.grab.is_none()).then(|| (s.sel.focus.clone(), s.rev()))
    }

    fn gray_file(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn gray_kept(&self, words: String) -> String {
        one_line(&words).to_string()
    }

    fn gray_near(&self) -> Option<Near> {
        let (doc, at) = (&self.session.doc, &self.session.sel.focus);
        let own = doc.para_at(at)?;
        let gone = own.deleted_ranges();
        let side = |from: usize, to: usize| {
            let mut out = String::new();
            let mut objects = own.objects.iter().skip(own.text[..from].chars().filter(|c| *c == wordcraft_doc::para::OBJ).count());
            for (i, c) in own.text[from..to].char_indices() {
                let object = (c == wordcraft_doc::para::OBJ).then(|| objects.next()).flatten();
                if gone.iter().any(|g| g.contains(&(from + i))) {
                    continue;
                }
                match object {
                    Some(o) => out.push_str(o.plain_text()),
                    None if c == wordcraft_doc::para::OBJ => {}
                    None => out.push(c),
                }
            }
            out
        };
        let mut sides = Sides::new(&side(0, at.off), &side(at.off, own.text.len()));
        let paths = doc.para_paths(at.story);
        let here = paths.binary_search(&at.path).ok()?;
        let words = |p: &Path| doc.para(at.story, p).map(|p| p.final_text()).unwrap_or_default();
        for i in (0..here).rev() {
            if !sides.over(&words(&paths[i]), between(&paths[i], &paths[i + 1])) {
                break;
            }
        }
        for i in here + 1..paths.len() {
            if !sides.under(&words(&paths[i]), between(&paths[i - 1], &paths[i])) {
                break;
            }
        }
        let kind = match at.story {
            StoryRef::Body => None,
            StoryRef::Part(id) => self.kind_of(StoryRef::Part(id)),
        };
        if let (StoryRef::Part(id), Some(PartKind::Footnote | PartKind::Endnote)) = (at.story, kind) {
            // The words it is a note to.
            if let Some(p) = self.note_mark(id).and_then(|m| doc.para_at(&m).map(|p| p.final_text())) {
                sides.over(&p, '\n');
            }
        }
        let level = doc.styles.resolve_para(&own.props).outline_level;
        let lang = match kind {
            Some(PartKind::Header) => "header of a Word document",
            Some(PartKind::Footer) => "footer of a Word document",
            Some(PartKind::Footnote | PartKind::Endnote) => "footnote in a Word document",
            Some(PartKind::TextBox) => "text box in a Word document",
            _ if at.path.0.len() > 1 => "table in a Word document",
            _ if level.is_some_and(|l| l < 9) => "heading in a Word document",
            _ => "Word document",
        };
        let bytes = paths.iter().filter_map(|p| doc.para(at.story, p)).map(|p| p.text.len()).sum();
        Some(Near { lang: Some(lang), bytes, before: sides.before, after: sides.after })
    }
}

/// How a place of the document's own pages is seen with the words on them.
impl Seen {
    /// The page a place is seen on, and how far it is moved.
    fn moved(&self, real: &DocLayout, page: usize, x: f32, y: f32) -> (usize, f32, f32) {
        let story = real.story_at(page, x, y).unwrap_or(StoryRef::Body);
        let Some(at) = real.hit(page, x, y, story) else { return (page, 0., 0.) };
        let off = if story == self.of.0.story && at.path == self.of.0.path { self.put.on(at.off) } else { at.off };
        match (real.caret_on(&at, page), self.layout.caret_on(&Pos { off, ..at.clone() }, page)) {
            (Some(a), Some(b)) => (b.page, b.x - a.x, b.top - a.top),
            _ => (page, 0., 0.),
        }
    }

    pub(super) fn boxes(&self, real: &DocLayout, boxes: &mut [(usize, Rect)]) {
        for (page, r) in boxes {
            let (to, dx, dy) = self.moved(real, *page, r.x + 0.1, r.y + r.h / 2.);
            (*page, r.x, r.y) = (to, r.x + dx, r.y + dy);
        }
    }

    /// A line under words, from one point to another.
    pub(super) fn line(&self, real: &DocLayout, page: &mut usize, from: &mut (f32, f32), to: &mut (f32, f32)) {
        let (on, dx, dy) = self.moved(real, *page, from.0 + 0.1, from.1 - 3.);
        (*page, *from, *to) = (on, (from.0 + dx, from.1 + dy), (to.0 + dx, to.1 + dy));
    }
}

impl WordPane {
    /// What a comment's field sends: the paragraphs it is on, the words it is about, and what is written of it. Nobody's name is in it, and no comment of another's.
    pub(super) fn near_comment(&self, text: &str, at: usize, _: &App) -> Option<(PathBuf, Near)> {
        let (doc, (from, to)) = (&self.session.doc, self.session.sel.ordered());
        let paths = doc.para_paths(from.story);
        let here = paths.binary_search(&from.path).ok()?;
        let words = paths[here.saturating_sub(3)..=here].iter().filter_map(|p| doc.para(from.story, p)).map(|p| p.final_text()).collect::<Vec<_>>().join("\n");
        let about = if from.path == to.path { doc.para_at(&from).and_then(|p| p.text.get(from.off..to.off)).unwrap_or("").replace(wordcraft_doc::para::OBJ, "") } else { String::new() };
        let about = if about.is_empty() { String::new() } else { format!(" on “{about}”") };
        Some((self.path.clone(), Near { lang: Some("comment on a Word document"), bytes: text.len(), before: format!("{words}\n\nComment{about}:\n{}", &text[..at]), after: text[at..].to_string() }))
    }

    /// The pages with the words on them, laid out where they are not yet; none, and the pages are the document's own.
    pub(super) fn seen(&mut self) -> Option<Rc<Seen>> {
        self.gray_settle();
        let Some(words) = self.gray_words().map(str::to_string) else {
            self.ghost.seen = None;
            return None;
        };
        let of = (self.session.sel.focus.clone(), self.session.rev(), crate::office_faces::arrivals());
        if let Some(seen) = self.ghost.seen.as_ref().filter(|s| s.words == words && s.of == of) {
            return Some(seen.clone());
        }
        let Some((words, doc, layout, put)) = seen(&mut self.session, &words) else {
            self.gray_gone();
            self.ghost.seen = None;
            return None;
        };
        // What is not seen is not taken.
        self.gray_stand(words.clone());
        self.ghost.turns += 1;
        let seen = Rc::new(Seen { words, of, doc, layout, rev: u64::MAX - self.ghost.turns, put });
        self.ghost.seen = Some(seen.clone());
        Some(seen)
    }

    /// The words as they were last drawn.
    fn drawn_seen(&self) -> Option<&Rc<Seen>> {
        self.ghost.seen.as_ref().filter(|s| self.gray_words() == Some(s.words.as_str()))
    }

    /// A point of a page as it is seen, as the document's own pages have it.
    pub(super) fn under_gray(&mut self, (page, x, y): (usize, f32, f32)) -> (usize, f32, f32) {
        let Some(seen) = self.drawn_seen().cloned() else { return (page, x, y) };
        let real = self.session.layout();
        let story = seen.layout.story_at(page, x, y).unwrap_or(StoryRef::Body);
        let Some(at) = seen.layout.hit(page, x, y, story) else { return (page.min(real.pages.len().saturating_sub(1)), x, y) };
        let off = if story == seen.of.0.story && at.path == seen.of.0.path { seen.put.back(at.off) } else { at.off };
        let own = Pos { off, ..at.clone() };
        match (seen.layout.caret_on(&at, page), real.caret_on(&own, page)) {
            // Between two lines and beyond a line's end a point is as far from its line as it was.
            (Some(a), Some(b)) => (b.page, if own.off == at.off { x } else { x + b.x - a.x }, y + b.top - a.top),
            _ => (page.min(real.pages.len().saturating_sub(1)), x, y),
        }
    }

    /// The words put in the document as if they were typed, all of them or the next one, one step of undo. False with none in sight, and the key is what it is without them.
    pub(super) fn take_gray(&mut self, whole: bool, cx: &mut Context<Self>) -> bool {
        if self.drawn_seen().is_none() || !self.caret_in_sight() {
            return false;
        }
        let Some((words, rest)) = self.gray_taken(whole) else { return false };
        self.gray_gone();
        self.session.close_typing();
        let done = self.session.run("text.insert", &json!({ "text": words, "raw": true })).is_ok();
        self.session.close_typing();
        self.after(cx);
        if done && !rest.is_empty() {
            self.gray_stand(rest);
        }
        true
    }

    /// The words put away by a key that is not theirs. Whether they were in sight.
    pub(super) fn drop_gray(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.gray_words().is_some();
        if self.gray_gone() {
            cx.notify();
        }
        was
    }

    fn caret_in_sight(&mut self) -> bool {
        let layout = self.session.layout();
        let at = self.session.sel.focus.clone();
        self.line_at(&layout, &at).is_some_and(|(top, foot)| crate::sight::seen(top, foot, -f32::from(self.scroll.offset().y) as f64, f32::from(self.scroll.bounds().size.height) as f64))
    }
}

#[cfg(test)]
mod tests {
    use super::{json, read, row, seen, Arc, DocLayout, Instant, Placed, Pos, Session, StoryRef};
    use wordcraft_engine::Selection;

    const LONG: &str = " and so the words go on for a good while longer than any line of any page has room for, with one more sentence after it. It ends here, some rows further down.";

    fn session(name: &str) -> Session {
        crate::office_faces::lend(Vec::new(), crate::office_faces::For::Word);
        Session::new(read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)).unwrap())
    }

    /// Every letter there is, by where it stands, on the line at `last` and over it. What comes after the caret may stand beside it, in the next column.
    fn over(layout: &DocLayout, page: usize, last: f32, at: &Pos) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for it in &layout.pages[page].items {
            let Placed::Lines { para, l0, l1, x, y, path, .. } = it else { continue };
            if path.0[..path.0.len().min(2)] > at.path.0[..at.path.0.len().min(2)] {
                continue;
            }
            for li in *l0..*l1 {
                let line = &para.lines[li];
                let top = y + line.top - para.lines[*l0].top;
                if top > last + 0.1 || path == &at.path && line.start > at.off {
                    continue;
                }
                let own = path == &at.path;
                let typed = para.clusters[line.c0..line.c1].iter().enumerate().take_while(|(_, c)| !own || c.start < at.off);
                out.extend(typed.map(|(i, _)| line.vis.get(i).map_or(line.xs[i], |v| v.x)).map(|at| (((x + at) * 10.).round() as i32, (top * 10.).round() as i32)));
            }
        }
        out
    }

    /// In paragraphs all through the samples, at their ends and part way: what was typed stands where it stood with the words after it, short ones and long, and they are all seen where they are said to be.
    #[test]
    fn what_was_typed_stands_where_it_stood() {
        let (mut whole, mut cut, mut none) = (0, 0, 0);
        for name in ["annual-report.docx", "business-letter.docx", "chinese-notice.docx", "resume-two-column.docx"] {
            let mut s = session(name);
            for align in ["left", "center", "right", "justify"] {
                for path in s.doc.para_paths(StoryRef::Body).into_iter().step_by(5) {
                    let text = s.doc.para(StoryRef::Body, &path).unwrap().text.clone();
                    let half = (text.len() / 2..=text.len()).find(|i| text.is_char_boundary(*i)).unwrap();
                    for (off, words) in [(text.len(), LONG), (text.len(), " few"), (half, " one more"), (text.len(), "我们接着写下去，一直写到这一行的末尾也写不完，再换一行。")] {
                        s.sel = Selection::caret(Pos { story: StoryRef::Body, path: path.clone(), off });
                        if align != "left" {
                            let _ = s.run("para.align", &json!({ "value": align }));
                        }
                        let (pos, hint) = (s.sel.focus.clone(), s.page_hint);
                        let real = s.layout();
                        let Some(was) = row(&real, &pos, hint) else { continue };
                        let found = seen(&mut s, words);
                        assert!(Arc::ptr_eq(&real, &s.layout()) || s.layout().pages.len() == real.pages.len());
                        let Some((shown, _, layout, put)) = found else {
                            none += 1;
                            continue;
                        };
                        assert!(words.starts_with(&shown));
                        if shown.len() == words.len() { whole += 1 } else { cut += 1 }
                        let (a, b) = (over(&real, was.page, was.y, &pos), over(&layout, was.page, was.y, &pos));
                        let gone: Vec<_> = a.iter().filter(|p| !b.iter().any(|q| (p.0 - q.0).abs() < 2 && (p.1 - q.1).abs() < 2)).collect();
                        assert!(gone.is_empty(), "{name} {align} {path:?} at {off}: {} of {} moved, {:?} {put:?}", gone.len(), a.len(), gone.first());
                        assert_eq!(put.back(put.on(off + 1)), off + 1);
                        // Nothing of the words is off the line but a mark that hangs past it.
                        let own = row(&layout, &Pos { off: put.on(pos.off), ..pos.clone() }, hint).unwrap();
                        let past = |p: &super::ParaLayout| p.lines.iter().filter_map(|l| Some(l.xs.last()? - l.right)).fold(0f32, f32::max);
                        assert!(past(&own.para) <= past(&was.para) + 40., "{name} {align} {path:?} at {off}: {} {} {put:?}", past(&own.para), past(&was.para));
                    }
                }
            }
        }
        eprintln!("{whole} whole, {cut} cut, {none} none");
        assert!(whole > 20 * (cut + none), "{whole} whole, {cut} cut, {none} none");
    }

    /// The words are seen and are nowhere else: the document, its count of changes and its undo are as they were. Taken, they are the person's, tracked where changes are.
    #[test]
    fn words_nobody_took_are_not_in_the_document() {
        let mut s = session("business-letter.docx");
        s.sel = Selection::caret(s.doc.end_of(StoryRef::Body));
        let (doc, rev, steps, dirty) = (s.doc.clone(), s.rev(), s.undo_depth(), s.dirty);
        let shown = seen(&mut s, " xyzzy").unwrap().1;
        assert!(shown.plain_text(StoryRef::Body).contains(" xyzzy") && !s.doc.plain_text(StoryRef::Body).contains(" xyzzy"));
        assert!(s.doc == doc && (s.rev(), s.undo_depth(), s.dirty) == (rev, steps, dirty));
        s.doc.settings.track_changes = true;
        s.run("text.insert", &json!({ "text": " few", "raw": true })).unwrap();
        let end = s.sel.focus.clone();
        assert!(s.doc.para_at(&end).unwrap().props_at(end.off).ins.is_some());
        assert_eq!(s.undo_depth(), steps + 1);
    }

    /// `FILE_VIEW_LONG=<a long .docx> cargo test -p file-view how_long -- --nocapture`
    #[test]
    fn how_long_it_takes() {
        let Some(path) = std::env::var_os("FILE_VIEW_LONG") else { return };
        let mut s = Session::new(read(std::path::Path::new(&path)).unwrap());
        let paths = s.doc.para_paths(StoryRef::Body);
        let path = paths[paths.len() / 3].clone();
        let off = s.doc.para(StoryRef::Body, &path).unwrap().text.len();
        s.sel = Selection::caret(Pos { story: StoryRef::Body, path, off });
        let first = Instant::now();
        let pages = s.layout().pages.len();
        eprintln!("{pages} pages, first {:?}", first.elapsed());
        for _ in 0..5 {
            let at = Instant::now();
            s.run("text.insert", &json!({"text": "a"})).unwrap();
            let run = at.elapsed();
            s.layout();
            let laid = at.elapsed() - run;
            let at = Instant::now();
            seen(&mut s, LONG).unwrap();
            let ghost = at.elapsed();
            let at = Instant::now();
            s.layout();
            eprintln!("a letter {run:?}, its pages {laid:?}, the words {ghost:?}, back {:?}", at.elapsed());
        }
    }
}
