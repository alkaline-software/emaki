//! What comes next, in gray after the caret of a slide and not on it yet (`crate::suggest::Grays`). The slide is drawn from a copy of the deck with the words in it (every slide but this one is shared), so they have the run's own face and size, wrap as the box wraps and turn as it turns. What was typed stands where it stood: the box keeps its size of letters and where its first line is, however it is anchored, and only what is under the caret's line goes down. Where that cannot be, the words are cut to what the line has room for.

use std::borrow::Cow;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use deckcraft_engine::geom::{Affine, Point as At2};
use deckcraft_engine::{DocState, TextSel};
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::{Align, Anchor, AutoFit, Bullet, RunProps, Spacing};
use deckcraft_model::{edit, find_shape_mut, PhType, Presentation, Shape, ShapeKind, SlideId};
use deckcraft_text::TextLayout;

use super::place::At;
use super::*;
use crate::suggest::{one_line, Gray, Grays, Near, Sides};

/// How strong the words are beside their own ink, on whatever they stand on: dark ink, and light, which is lost sooner.
const PALE: (f64, f64) = (0.42, 0.6);

#[derive(Default)]
pub(super) struct Ghost {
    gray: Gray<Place>,
    seen: Option<Rc<Seen>>,
}

type Place = (SlideId, TextSel, u64);

/// The slide as it is seen with the words on it.
pub(super) struct Seen {
    words: String,
    of: Place,
    pub(super) deck: Arc<Presentation>,
    put: Put,
    real: (TextLayout, Affine),
    now: (TextLayout, Affine),
    /// How much lower what is under a table's row is, where that row ends and how tall the table is.
    row: Option<(f64, f64, f64)>,
}

/// Where a paragraph is parted: its first part ends at the one and the next begins at the other, with the room between two words left out.
type Part = (usize, usize);

/// What was put in: the words at the caret, and the two places its paragraph was parted at, for a line to stand where it stood (counted with the words in).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Put {
    at: At,
    words: usize,
    parts: [Option<Part>; 2],
}

impl Put {
    fn parted(&self) -> usize {
        self.parts.iter().flatten().count()
    }

    /// A letter of the caret's paragraph, counted with the words in, where the parting put it.
    fn within(&self, ch: usize) -> At {
        let past = self.parts.iter().flatten().filter(|p| ch > p.0).count();
        let from = self.parts.iter().flatten().take(past).last().map_or(0, |p| p.1);
        (self.at.0 + past, ch.saturating_sub(from))
    }

    /// A place of the words' own as it is with these in. The caret's is after them.
    fn on(&self, (para, ch): At) -> At {
        match para.cmp(&self.at.0) {
            std::cmp::Ordering::Less => (para, ch),
            std::cmp::Ordering::Equal => self.within(if ch < self.at.1 { ch } else { ch + self.words }),
            std::cmp::Ordering::Greater => (para + self.parted(), ch),
        }
    }

    fn back(&self, (para, ch): At) -> At {
        if para < self.at.0 {
            return (para, ch);
        }
        if para > self.at.0 + self.parted() {
            return (para - self.parted(), ch);
        }
        let from = self.parts.iter().flatten().take(para - self.at.0).last().map_or(0, |p| p.1);
        let ch = from + ch;
        (self.at.0, if ch <= self.at.1 { ch } else { ch.saturating_sub(self.words).max(self.at.1) })
    }
}

/// The words being written as they are laid out, and the line of them the caret is in.
struct Stand<'a> {
    st: &'a DocState,
    t: &'a TextSel,
    /// What its words are set by: the shape itself, or a cell's words by themselves.
    by: Cow<'a, Shape>,
    real: (TextLayout, Affine),
    line: usize,
    align: Align,
    marked: bool,
    props: RunProps,
}

impl<'a> Stand<'a> {
    fn of(st: &'a DocState, t: &'a TextSel, mut props: RunProps) -> Option<Self> {
        let real = place::words(st, t)?;
        // At a line's end that runs on, the line the last letter is in.
        let line = real.0.lines.iter().position(|l| l.para == t.caret.0 && l.start <= t.caret.1 && t.caret.1 <= l.end)?;
        let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
        let body = place::body(st, t)?;
        let by = match st.shape(t.shape).filter(|_| t.cell.is_none()) {
            Some(shape) => Cow::Borrowed(shape),
            None => Cow::Owned(Shape { text: Some(body.clone()), ..Default::default() }),
        };
        let para = resolve::para(&ctx, &by, body.paragraphs.get(t.caret.0)?);
        // Its own ink, as the letter beside it has it.
        let near = |ch: usize| real.0.runs.iter().find(|r| r.para == t.caret.0 && !r.cells.is_empty() && (r.chars.0..r.chars.1).contains(&ch));
        if let Some(r) = t.caret.1.checked_sub(1).and_then(near).or_else(|| near(t.caret.1)) {
            // A cell's words with no ink of their own have its table's.
            let table = props.fill.is_none().then(|| match (t.cell, &st.shape(t.shape)?.kind) {
                (Some((r, c)), ShapeKind::Table(table)) => deckcraft_render::table_look(&ctx, table, r, c).text,
                _ => None,
            });
            let mut ink = table.flatten().unwrap_or(r.color);
            let light = ink.r as u32 * 3 + ink.g as u32 * 6 + ink.b as u32 > 1500;
            ink.a = (ink.a as f64 * r.alpha.clamp(0., 1.) * if light { PALE.1 } else { PALE.0 }).round() as u8;
            props.fill = Some(deckcraft_model::Fill::Solid { color: deckcraft_model::ColorRef::rgb(ink) });
        }
        (props.link, props.underline, props.highlight, props.shadow, props.glow, props.outline) = (None, None, None, None, None, None);
        let marked = !matches!(para.bullet, None | Some(Bullet::None));
        Some(Stand { st, t, by, line, align: para.align.unwrap_or(Align::Left), marked, props, real })
    }

    /// The deck with the words in it. The caret's paragraph is parted where `parts` says, and what is between the two parts begins at `left` of the box.
    fn with(&self, words: &str, parts: [Option<Part>; 2], left: Option<f64>) -> Option<DocState> {
        let (l, (para, ch)) = (&self.real.0, self.t.caret);
        let mut deck = (*self.st.doc).clone();
        let body = place::body_mut(&mut deck, &self.st.selection, self.t.shape, self.t.cell)?;
        edit::insert(body, (para, ch), words, Some(self.props.clone()));
        for (from, to) in parts.iter().flatten().rev() {
            edit::insert(body, (para, *to), "\n", None);
            edit::delete(body, (para, *from), (para, *to));
        }
        let n = parts.iter().flatten().count();
        for i in 0..=n {
            let p = body.paragraphs.get_mut(para + i)?;
            if i < n {
                p.props.space_after = Some(Spacing::Pts(0.));
            }
            if i > 0 {
                (p.props.space_before, p.props.bullet, p.props.indent) = (Some(Spacing::Pts(0.)), Some(Bullet::None), Some(0.));
            }
        }
        if let Some(left) = left {
            let p = body.paragraphs.get_mut(para + usize::from(parts[0].is_some()))?;
            (p.props.align, p.props.margin_left, p.props.indent) = (Some(Align::Left), Some(left), Some(0.));
        }
        // The first line stays where it is, and letters made smaller to fit are as small as they are now.
        let first = l.lines.first()?.top - l.inner.y0;
        let ctx = Ctx::for_slide(&self.st.doc, self.st.current_slide()?)?;
        if l.font_scale < 1. || l.line_reduction > 0. {
            for p in &mut body.paragraphs {
                p.props.line_spacing = Some(match resolve::para(&ctx, &self.by, p).line_spacing {
                    Some(Spacing::Pts(v)) => Spacing::Pts(v),
                    of => Spacing::Pct((if let Some(Spacing::Pct(v)) = of { v } else { 1. } - l.line_reduction).max(0.)),
                });
                let small = |own: &RunProps| {
                    let r = resolve::run(&ctx, &self.by, p, own);
                    let size = r.size.unwrap_or(18.) * l.font_scale;
                    (Some(if l.font_scale < 1. { size.round().max(1.) } else { size }), r.spacing.map(|v| v * l.font_scale))
                };
                let sizes: Vec<_> = p.runs.iter().map(|r| small(&r.props)).chain([small(&p.end_props)]).collect();
                for (r, size) in p.runs.iter_mut().map(|r| &mut r.props).chain([&mut p.end_props]).zip(sizes) {
                    (r.size, r.spacing) = size;
                }
            }
        }
        body.body.autofit = Some(AutoFit::None);
        let top = |inset: f64| inset + first;
        match self.t.cell {
            None => {
                let own = resolve::body(&ctx, &self.by);
                (body.body.anchor, body.body.inset_t) = (Some(Anchor::Top), Some(top(own.inset_t.unwrap_or(3.6))));
            }
            Some((r, c)) => {
                let shape = find_shape_mut(deckcraft_engine::shapes_mut(&mut deck, &self.st.selection)?, self.t.shape)?;
                let ShapeKind::Table(table) = &mut shape.kind else { return None };
                let cell = table.cell_mut(r, c)?;
                let [a, b, up, down] = cell.margins.unwrap_or([7.2, 7.2, 3.6, 3.6]);
                (cell.anchor, cell.margins) = (Some(Anchor::Top), Some([a, b, top(up), down]));
            }
        }
        let mut st = DocState::new(deck, None, String::new());
        st.selection = self.st.selection.clone();
        Some(st)
    }

    /// Whether all there was as far as the caret stands where it stood.
    fn stands(&self, now: &TextLayout) -> bool {
        let typed = self.t.caret.1;
        self.real.0.lines[..=self.line].iter().enumerate().all(|(i, a)| {
            let Some(b) = now.lines.get(i) else { return false };
            let n = if i == self.line { typed - a.start + 1 } else { a.caret_x.len() };
            (a.baseline - b.baseline).abs() < 0.1 && b.caret_x.len() >= n && a.caret_x.iter().take(n).zip(&b.caret_x).all(|(a, b)| (a - b).abs() < 0.1)
        })
    }

    /// The words where they go, or how many of their letters the caret's line has room for.
    fn seen(&self, words: &str) -> Result<(DocState, TextLayout, Affine, Put), usize> {
        let (at, count) = (self.t.caret, words.chars().count());
        let lay = |parts: [Option<Part>; 2], left: Option<f64>| {
            let st = self.with(words, parts, left)?;
            let (layout, by) = place::words(&st, self.t)?;
            Some((st, layout, by, Put { at, words: count, parts }))
        };
        // Where the caret's line ends and the next begins, in a paragraph that begins `from` letters on: at the caret, where the word being typed went on to the next with what goes on from it.
        let ends = |l: &TextLayout, from: usize| {
            let (own, next) = (l.lines.get(self.line)?, l.lines.get(self.line + 1).filter(|n| n.para == l.lines[self.line].para)?);
            Some(if own.end + from < at.1 { (at.1, at.1) } else { (own.end + from, next.start + from) })
        };
        let room = |part: Option<Part>| part.map_or(count, |p| p.0.saturating_sub(at.1).min(count));
        let first = lay([None; 2], None).ok_or(0usize)?;
        if self.stands(&first.1) {
            return Ok(first);
        }
        let part = ends(&first.1, 0);
        let l = &self.real.0;
        let start = l.lines[self.line].start;
        let (out, part) = if matches!(self.align, Align::Center | Align::Right) && (!self.marked || start > 0) {
            // The caret's line by itself, from where it begins now, and the rest under it as the paragraph is set.
            let over = (start > 0).then(|| (l.lines[self.line - 1].end, start));
            let left = Some(l.lines[self.line].extent.0 - l.inner.x0);
            let alone = lay([over, None], left).ok_or(room(part))?;
            let part = ends(&alone.1, start);
            (if part.is_some() { lay([over, part], left).ok_or(room(part))? } else { alone }, part)
        } else {
            // The word being typed went on, or the line was spread out: it ends where its room does.
            (lay([None, part], None).ok_or(room(part))?, part)
        };
        if self.stands(&out.1) { Ok(out) } else { Err(room(part)) }
    }
}

/// The words and the deck with them on, and those there is room for: what was typed stands where it stood, or there are none.
fn seen(st: &DocState, t: &TextSel, words: &str, props: RunProps) -> Option<(String, DocState, TextLayout, Affine, Put, (TextLayout, Affine))> {
    let stand = Stand::of(st, t, props)?;
    let mut words = words.to_string();
    let (mut now, mut layout, mut by, mut put) = loop {
        match stand.seen(&words) {
            Ok(found) => break found,
            // Letters made smaller to fit had room for more of them than there is.
            Err(room) => {
                let less: String = words.chars().take(room).collect::<String>().trim_end().to_string();
                if less.is_empty() || less.len() >= words.len() {
                    return None;
                }
                words = less;
            }
        }
    };
    // Rows of them over what stands under the box could not be read, nor could it: no more than the caret's line has room for.
    if covers(st, t, &stand.real, &(&layout, by)) {
        let (own, caret) = (&layout.lines[stand.line], put.within(put.at.1));
        let most = if own.para == caret.0 { own.end.saturating_sub(caret.1) } else { 0 };
        words = words.chars().take(most).collect::<String>().trim_end().to_string();
        if words.is_empty() {
            return None;
        }
        (now, layout, by, put) = stand.seen(&words).ok()?;
    }
    // A box that does not wrap runs on past the slide: no farther than its edge.
    let edge = st.doc.slide_size.width as f64 - 6.;
    let on = |ch: usize, layout: &TextLayout, by: &Affine| layout.caret_at(place::pos(put.within(put.at.1 + ch)), place::side(true)).map(|(x, y, _)| *by * At2::new(x, y)).is_none_or(|p| p.x <= edge);
    let count = words.chars().count();
    if !on(count, &layout, &by) {
        let most = (0..count).rev().find(|n| words.chars().nth(*n) == Some(' ') && on(*n, &layout, &by))?;
        words = words.chars().take(most).collect();
        (now, layout, by, put) = stand.seen(&words).ok()?;
    }
    Some((words, now, layout, by, put, stand.real))
}

/// Whether words laid out `now` reach over what another shape shows, where they did not before.
fn covers(st: &DocState, t: &TextSel, was: &(TextLayout, Affine), now: &(&TextLayout, Affine)) -> bool {
    use deckcraft_engine::geom::Rect;
    let reach = |l: &TextLayout, by: &Affine| {
        let (a, z) = (l.lines.first()?, l.lines.last()?);
        let (left, right) = l.lines.iter().fold((f64::MAX, f64::MIN), |(a, b), l| (a.min(l.extent.0), b.max(l.extent.1)));
        Some(by.transform_rect_bbox(Rect::new(left, a.top, right, z.bottom)))
    };
    let (Some(before), Some(after)) = (reach(&was.0, &was.1), reach(now.0, &now.1)) else { return false };
    if t.cell.is_some() || after.y1 <= before.y1 + 1. {
        return false;
    }
    let new = Rect::new(after.x0, before.y1, after.x1, after.y1);
    st.shapes().iter().filter(|s| s.id != t.shape && !s.hidden).any(|s| {
        // Of words what is written, and of all else its box; what the box itself stands on is no matter.
        let over = match s.kind {
            ShapeKind::Shape => place::words(st, &TextSel { shape: s.id, ..Default::default() }).filter(|_| s.text.as_ref().is_some_and(|t| !t.is_empty())).and_then(|(l, by)| reach(&l, &by)),
            _ => {
                let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, s);
                Some(x.affine().transform_rect_bbox(Rect::new(0., 0., x.w, x.h))).filter(|b| !b.contains_rect(before))
            }
        };
        over.is_some_and(|b| b.x0 < new.x1 && new.x0 < b.x1 && b.y0 + 2. < new.y1 && new.y0 + 2. < b.y1)
    })
}

/// The words of shapes in their order, a cell's by a tab.
fn told(shapes: &[Shape], but: ShapeId, before: &mut Vec<String>, after: &mut Vec<String>, past: &mut bool) {
    for s in shapes.iter().filter(|s| !s.hidden) {
        if s.id == but {
            *past = true;
            continue;
        }
        let words = match &s.kind {
            ShapeKind::Group { children, .. } => {
                told(children, but, before, after, past);
                continue;
            }
            ShapeKind::Table(t) => t.rows.iter().map(|r| r.cells.iter().map(|c| c.text.text().replace('\n', " ")).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n"),
            _ => s.text.as_ref().map(|t| t.text()).unwrap_or_default(),
        };
        if !words.trim().is_empty() {
            if *past { after.push(words) } else { before.push(words) }
        }
    }
}

fn slide_words(deck: &Presentation, n: usize) -> String {
    let (mut before, mut past) = (Vec::new(), false);
    if let Some(s) = deck.slides.get(n) {
        told(&s.shapes, ShapeId(u32::MAX as _), &mut before, &mut Vec::new(), &mut past);
    }
    before.join("\n").replace('\u{b}', " ")
}

impl Grays for DeckPane {
    type At = Place;

    fn gray(&self) -> &Gray<Place> {
        &self.ghost.gray
    }

    fn gray_mut(&mut self) -> &mut Gray<Place> {
        &mut self.ghost.gray
    }

    fn gray_place(&self) -> Option<Place> {
        let st = self.state()?;
        let t = st.selection.text.as_ref().filter(|t| !t.is_range() && !t.notes)?;
        let busy = self.composing.is_some() || self.own.is_some() || self.session.tool.dragging();
        (!busy).then_some((st.current_slide()?.id, t.clone(), st.revision))
    }

    fn gray_file(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn gray_kept(&self, words: String) -> String {
        one_line(&words).to_string()
    }

    fn gray_near(&self) -> Option<Near> {
        let st = self.state()?;
        let t = st.selection.text.as_ref()?;
        let body = place::body(st, t)?;
        let own = body.paragraphs.get(t.caret.0)?.text().replace('\u{b}', "\n");
        let at = own.char_indices().nth(t.caret.1).map_or(own.len(), |(i, _)| i);
        let mut sides = Sides::new(&own[..at], &own[at..]);
        for p in body.paragraphs[..t.caret.0].iter().rev() {
            sides.over(&p.text(), '\n');
        }
        for p in &body.paragraphs[t.caret.0 + 1..] {
            sides.under(&p.text(), '\n');
        }
        let shape = st.shape(t.shape)?;
        if let (Some((r, c)), ShapeKind::Table(table)) = (t.cell, &shape.kind) {
            let cells = table.rows.iter().enumerate().flat_map(|(y, row)| row.cells.iter().enumerate().map(move |(x, cell)| ((y, x), cell.text.text().replace('\n', " ")))).collect::<Vec<_>>();
            let n = cells.iter().position(|(at, _)| *at == (r, c))?;
            let mark = |a: At, b: At| if a.0 == b.0 { '\t' } else { '\n' };
            for i in (0..n).rev() {
                sides.over(&cells[i].1, mark(cells[i].0, cells[i + 1].0));
            }
            for i in n + 1..cells.len() {
                sides.under(&cells[i].1, mark(cells[i - 1].0, cells[i].0));
            }
        }
        let (mut before, mut after, mut past) = (Vec::new(), Vec::new(), false);
        told(&st.current_slide()?.shapes, t.shape, &mut before, &mut after, &mut past);
        for words in before.iter().rev() {
            sides.over(words, '\n');
        }
        for words in &after {
            sides.under(words, '\n');
        }
        // The slides before it, as much of them as is sent.
        let here = self.slide();
        for n in (0..here).rev() {
            sides.before.insert_str(0, "\n");
            if !sides.over(&slide_words(&st.doc, n), '\n') {
                break;
            }
        }
        let lang = match shape.ph_type() {
            _ if t.cell.is_some() => "table on a PowerPoint slide",
            Some(PhType::Title | PhType::CtrTitle) => "title of a PowerPoint slide",
            _ => "PowerPoint slide",
        };
        let bytes = sides.before.len() + sides.after.len();
        Some(Near { lang: Some(lang), bytes, before: sides.before, after: sides.after })
    }
}

impl DeckPane {
    /// What the notes' field sends: the slide they are to, and the notes as far as they are written.
    pub(super) fn near_notes(&self, text: &str, at: usize, _: &App) -> Option<(PathBuf, Near)> {
        let slide = slide_words(self.deck()?, self.slide());
        let before = format!("{slide}\n\nNotes for the speaker:\n{}", &text[..at]);
        Some((self.path.clone(), Near { lang: Some("speaker's notes of a PowerPoint slide"), bytes: text.len(), before, after: text[at..].to_string() }))
    }

    pub(super) fn near_comment(&self, text: &str, at: usize, _: &App) -> Option<(PathBuf, Near)> {
        let before = format!("{}\n\nComment on this slide:\n{}", slide_words(self.deck()?, self.slide()), &text[..at]);
        Some((self.path.clone(), Near { lang: Some("comment on a PowerPoint slide"), bytes: text.len(), before, after: text[at..].to_string() }))
    }

    /// The slide with the words on it; none, and it is the deck's own.
    pub(super) fn seen(&mut self) -> Option<Rc<Seen>> {
        self.gray_settle();
        let Some((words, of)) = self.gray_words().map(str::to_string).zip(self.gray_place()) else {
            self.ghost.seen = None;
            return None;
        };
        if let Some(seen) = self.ghost.seen.as_ref().filter(|s| s.words == words && s.of == of) {
            return Some(seen.clone());
        }
        let made = self.state().and_then(|st| {
            let t = &of.1;
            let props = self.pending_props(st, t)?;
            let (words, now, layout, by, put, real) = seen(st, t, &words, props)?;
            let foot = |st: &DocState| match &st.shape(t.shape)?.kind {
                ShapeKind::Table(table) => Some(place::cell_box(st, table, t.cell?).y1),
                _ => None,
            };
            let tall = st.shape(t.shape).map_or(0., |s| deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, s).h);
            let row = foot(st).zip(foot(&now)).map(|(a, b)| (b - a, a, tall));
            Some(Rc::new(Seen { words, of: of.clone(), deck: now.doc.clone(), put, real, now: (layout, by), row }))
        });
        match &made {
            // What is not seen is not taken.
            Some(seen) => self.gray_stand(seen.words.clone()),
            None => drop(self.gray_gone()),
        }
        self.ghost.seen = made.clone();
        made
    }

    /// What is typed at the caret has: the letters before it, and what was chosen for the next.
    fn pending_props(&self, st: &DocState, t: &TextSel) -> Option<RunProps> {
        let mut props = edit::props_at(place::body(st, t)?, t.caret);
        if self.pending.is_empty() {
            return Some(props);
        }
        // Each is one of the engine's commands, so it is asked of the engine, on a letter by itself.
        let mut deck = (*st.doc).clone();
        edit::insert(place::body_mut(&mut deck, &st.selection, t.shape, t.cell)?, t.caret, "x", Some(props.clone()));
        let mut s = Session::new();
        s.add_document(DocState::new(deck, None, String::new()));
        let mut sel = st.selection.clone();
        sel.text = Some(TextSel { anchor: t.caret, caret: (t.caret.0, t.caret.1 + 1), ..t.clone() });
        let _ = s.select(|_, was| *was = sel);
        for (id, params) in &self.pending {
            format(&mut s, id, params);
        }
        if let Some(body) = s.active().and_then(|st| place::body(st, t)) {
            props = edit::props_at(body, (t.caret.0, t.caret.1 + 1));
        }
        Some(props)
    }

    fn drawn_seen(&self) -> Option<&Rc<Seen>> {
        self.ghost.seen.as_ref().filter(|s| self.gray_words() == Some(s.words.as_str()))
    }

    /// A point of the slide as it is seen, as the slide itself has it.
    pub(super) fn under_gray(&self, p: At2) -> At2 {
        let Some(seen) = self.drawn_seen() else { return p };
        across(&seen.now, &seen.real, p, |at| seen.put.back(at)).unwrap_or_else(|| match seen.row {
            Some((by, foot, _)) if by > 0. && p.y > (seen.real.1 * At2::new(0., 0.)).y + foot + by => At2::new(p.x, p.y - by),
            _ => p,
        })
    }

    /// A point of the slide itself where it is seen.
    pub(super) fn over_gray(&self, p: At2) -> At2 {
        let Some(seen) = self.drawn_seen() else { return p };
        across(&seen.real, &seen.now, p, |at| seen.put.on(at)).unwrap_or(p)
    }

    /// A point of what frames the words being written: a table is as much taller as its row is.
    pub(super) fn frame_gray(&self, p: At2) -> At2 {
        let Some((seen, (by, foot, tall))) = self.drawn_seen().and_then(|s| Some((s, s.row?))) else { return p };
        let at = (seen.real.1.inverse() * p).y;
        // The marks at its two sides stand by its middle.
        let down = if at >= foot - 0.5 { by } else if (at - tall / 2.).abs() < 0.5 { by / 2. } else { 0. };
        seen.real.1 * (seen.real.1.inverse() * p + deckcraft_engine::geom::Vec2::new(0., down))
    }

    /// The words put on the slide as if they were typed, all of them or the next one, one step of undo. False with none in sight, and the key is what it is without them.
    pub(super) fn take_gray(&mut self, whole: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        let sight = self.chosen_box().is_some_and(|b| self.in_window(b).intersects(&self.stage_at.get()));
        if !sight || !self.focus.is_focused(window) || self.drawn_seen().is_none() {
            return false;
        }
        let Some((words, rest)) = self.gray_taken(whole) else { return false };
        self.gray_gone();
        self.typing = None;
        let done = self.put_words(&words);
        self.typing = None;
        self.after(cx);
        self.caret_in_view();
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
}

/// A point among words laid out one way, as far from its letter when they are laid out another; none off the words.
fn across(from: &(TextLayout, Affine), to: &(TextLayout, Affine), p: At2, place: impl Fn(At) -> At) -> Option<At2> {
    let q = from.1.inverse() * p;
    let l = &from.0;
    let (top, foot) = (l.lines.first()?.top, l.lines.last()?.bottom);
    if q.x < l.inner.x0 - 8. || q.x > l.inner.x1 + 8. || q.y < top || q.y > foot + 2. {
        return None;
    }
    let (at, side) = l.hit_affinity(q);
    let (ax, ay, _) = l.caret_at(at, side)?;
    let (bx, by, _) = to.0.caret_at(place::pos(place((at.para, at.ch))), side)?;
    Some(to.1 * At2::new(q.x + bx - ax, q.y + by - ay))
}

#[cfg(test)]
mod tests {
    use super::{place, seen, DocState, Put, RunProps, TextSel};
    use deckcraft_model::text::{Align, Anchor, AutoFit, Bullet, Paragraph, Run, TextBody};
    use deckcraft_model::ShapeKind;

    const LONG: &str = " and so the words go on for a good while longer than any line of any box has room for, with one more sentence after it. It ends here, some rows further down.";

    #[test]
    fn a_place_goes_past_the_words_and_back() {
        let put = Put { at: (1, 4), words: 10, parts: [Some((2, 3)), Some((9, 9))] };
        for (from, to) in [((0, 3), (0, 3)), ((1, 1), (1, 1)), ((1, 3), (2, 0)), ((1, 5), (3, 6)), ((2, 0), (4, 0))] {
            assert_eq!((put.on(from), put.back(to)), (to, from));
        }
    }

    /// In every shape with words of a deck, however it is set, anchored and fitted: what was typed stands where it stood with the words after it.
    #[test]
    fn what_was_typed_stands_where_it_stood() {
        let deck = super::super::fresh().unwrap();
        let mut st = DocState::new(deck, None, String::new());
        let id = st.shapes().iter().find(|s| matches!(s.kind, ShapeKind::Shape)).unwrap().id;
        let (mut whole, mut cut, mut none) = (0, 0, 0);
        for anchor in [Anchor::Top, Anchor::Middle, Anchor::Bottom] {
            for align in [Align::Left, Align::Center, Align::Right, Align::Justify] {
                for fit in [AutoFit::None, AutoFit::Shrink { font_scale: 1., line_reduction: 0. }, AutoFit::Shape] {
                    for bullet in [Bullet::None, Bullet::Char { char: "•".into() }].into_iter().take(if matches!(align, Align::Center | Align::Right) { 1 } else { 2 }) {
                        for text in ["One", "我们先写一行", "A first line of words that runs on past the end of its box and so has a second line, and then somewhat more of it"] {
                            let para = |text: &str| Paragraph { runs: vec![Run { text: text.into(), props: RunProps::default(), kind: deckcraft_model::text::RunKind::Text }], ..Default::default() };
                            let mut body = TextBody { paragraphs: vec![para("Over it"), para(text), para("Under it")], ..Default::default() };
                            (body.body.anchor, body.body.autofit) = (Some(anchor), Some(fit));
                            for p in &mut body.paragraphs {
                                (p.props.align, p.props.bullet) = (Some(align), Some(bullet.clone()));
                            }
                            let sel = st.selection.clone();
                            *place::body_mut(std::sync::Arc::make_mut(&mut st.doc), &sel, id, None).unwrap() = body;
                            let n = text.chars().count();
                            for (ch, words) in [(n, LONG), (n, " few"), (n / 2, " more"), (n, "我们接着写下去，一直写到这一行的末尾也写不完，再换一行。")] {
                                // Letters of another face make a line of another height, in ink as in gray.
                                if words.is_ascii() != text.is_ascii() {
                                    continue;
                                }
                                let t = TextSel { shape: id, anchor: (1, ch), caret: (1, ch), ..Default::default() };
                                let Some((shown, now, layout, by, put, real)) = seen(&st, &t, words, RunProps::default()) else {
                                    none += 1;
                                    continue;
                                };
                                if shown == words { whole += 1 } else { cut += 1 }
                                assert!(words.starts_with(&shown));
                                assert_eq!((by * super::At2::ZERO, now.doc.slides.len()), (real.1 * super::At2::ZERO, st.doc.slides.len()));
                                for at in (0..=7).map(|c| (0, c)).chain((0..=ch).map(|c| (1, c))) {
                                    let up = place::side(at.1 > 0);
                                    let (a, b) = (real.0.caret_at(place::pos(at), up).unwrap(), layout.caret_at(place::pos(if at.0 == 0 { at } else { put.within(at.1) }), up).unwrap());
                                    assert!((a.0 - b.0).abs() < 0.2 && (a.1 - b.1).abs() < 0.2, "{anchor:?} {align:?} {fit:?} {bullet:?} {at:?} of {ch}: {a:?} {b:?} {put:?} {shown:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("{whole} whole, {cut} cut, {none} none");
        assert!(whole > 9 * (cut + none), "{whole} whole, {cut} cut, {none} none");
    }
}
