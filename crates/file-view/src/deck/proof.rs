//! The spelling and grammar of the slide showing and of its notes: each
//! paragraph of its shapes, its tables' cells and its groups' shapes, read
//! by the check every file has (`crate::proof`), with a wavy line over the
//! slide under what it marks. The list's small slides and the show have
//! none, as they are pictures of the slide.
//!
//! A run in a face whose letters are all one width is code and is not read,
//! nor is a link, a field, or one marked not to be checked.

use deckcraft_model::text::RunKind;
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::TextBody;
use file_core::check::Kind;

use super::*;
use crate::parts::spell::{Speller, Spells};
use crate::parts::translate::{stretches, Stretch, Translates, Translator};
use crate::proof::{self, stays_of, Block, Fielded, Marked, Marks, Stays};

/// A paragraph of the slide in one language: its shape, its cell and its
/// place there.
pub(super) type Key = (SlideId, ShapeId, Option<(usize, usize)>, usize, &'static str);

impl Stays for Key {
    fn stays(&self) -> u64 {
        stays_of((self.0 .0, self.1 .0, self.2, self.3))
    }
}

/// A paragraph of a deck: a shape's, a cell's, or, with no shape, one of its slide's notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    slide: SlideId,
    shape: Option<ShapeId>,
    cell: Option<(usize, usize)>,
    line: usize,
    language: &'static str,
}

impl Stays for Told {
    fn stays(&self) -> u64 {
        match self.shape {
            Some(shape) => (self.slide, shape, self.cell, self.line, self.language).stays(),
            None => 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Proofed {
    marks: Marks<Key>,
    notes: Fielded,
    /// The deck, the slide and the answers the marks were made for.
    of: Option<(u64, SlideId, u64)>,
    /// What each mark is drawn as, and where in the paragraph it ends.
    lines: Vec<(Key, Marked, Vec<Wave>)>,
    menu: Option<(Option<Key>, Marked)>,
}

/// A wavy line on the slide, from one point to another, in its own points.
#[derive(Clone, Copy)]
pub(super) struct Wave {
    pub from: At2,
    pub to: At2,
}

use deckcraft_engine::geom::Point as At2;

/// A paragraph as blocks, one for each language its runs are in.
fn blocks(ctx: &Ctx, shape: &Shape, body: &TextBody, n: usize, own: &'static str) -> Vec<Block> {
    let Some(p) = body.paragraphs.get(n) else { return Vec::new() };
    let text = p.text();
    let mut read: Vec<(std::ops::Range<usize>, &'static str)> = Vec::new();
    let mut runs = proof::Runs::new(&text, own);
    let mut at = 0;
    for run in &p.runs {
        let r = at..at + run.text.len();
        at = r.end;
        let how = resolve::run(ctx, shape, p, &run.props);
        if !matches!(run.kind, RunKind::Text) || how.no_proof == Some(true) || how.link.is_some() || crate::office_faces::monospaced(&resolve::font_family(ctx, &how)) {
            continue;
        }
        if let Some(language) = runs.of(how.lang.as_deref()) {
            read.push((r, language));
        }
    }
    // A paragraph whose text is not its runs' one after another has places
    // that are not known.
    if at != text.len() {
        return Vec::new();
    }
    let mut languages: Vec<&'static str> = read.iter().map(|(_, l)| *l).collect();
    languages.sort_unstable();
    languages.dedup();
    languages
        .into_iter()
        .map(|language| {
            let mut b = Block::of(text.as_str(), language);
            let mut at = 0;
            for (r, _) in read.iter().filter(|(_, l)| *l == language) {
                b.blank(at..r.start);
                at = r.end;
            }
            b.blank(at..text.len());
            b
        })
        .collect()
}

fn chars(text: &str, r: &std::ops::Range<usize>) -> (usize, usize) {
    let from = text[..r.start].chars().count();
    (from, from + text[r.clone()].chars().count())
}

impl DeckPane {
    /// The places on the slide that have words: every shape's, a group's
    /// shapes' and a table's cells'. SmartArt's are PowerPoint's to change.
    fn worded(&self) -> Vec<TextSel> {
        fn within(shapes: &[Shape], smart: &dyn Fn(ShapeId) -> bool, depth: usize, out: &mut Vec<TextSel>) {
            for s in shapes.iter().filter(|s| depth < 32 && !smart(s.id)) {
                match &s.kind {
                    ShapeKind::Group { children, .. } => within(children, smart, depth + 1, out),
                    ShapeKind::Table(table) => {
                        for r in 0..table.rows.len() {
                            for c in 0..table.cols.len() {
                                if table.cell(r, c).is_some_and(|k| !k.is_covered() && !k.text.is_empty()) {
                                    out.push(TextSel { shape: s.id, cell: Some((r, c)), ..Default::default() });
                                }
                            }
                        }
                    }
                    _ if s.text.as_ref().is_some_and(|t| !t.is_empty()) => out.push(TextSel { shape: s.id, ..Default::default() }),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        if let Some((st, slide)) = self.state().and_then(|st| Some((st, st.current_slide()?.id))) {
            let smart = |id: ShapeId| matches!(&self.kept, Kept::File(b) if b.smart.contains(&(slide, id)));
            within(st.shapes(), &smart, 0, &mut out);
        }
        out
    }

    /// The slide's marks brought up to date, and the notes'. Run at every
    /// draw; it reads the slide only when that is another.
    pub(super) fn proof_sync(&mut self, cx: &mut Context<Self>) {
        self.proof_notes(cx);
        let own = proof::language(cx).filter(|_| self.composing.is_none());
        let of = self.state().and_then(|st| Some((st.revision, st.current_slide()?.id, proof::rev(cx))));
        let (Some(own), Some(of)) = (own, of) else {
            if proof::language(cx).is_none() {
                self.proofed.lines.clear();
                self.proofed.of = None;
            }
            return;
        };
        if self.proofed.of == Some(of) {
            return;
        }
        let places = self.worded();
        let mut all: Vec<(Key, Block)> = Vec::new();
        if let Some((st, ctx)) = self.state().and_then(|st| Some((st, Ctx::for_slide(&st.doc, st.current_slide()?)?))) {
            for t in &places {
                let (Some(body), Some(shape)) = (place::body(st, t), st.shape(t.shape)) else { continue };
                for n in 0..body.paragraphs.len() {
                    all.extend(blocks(&ctx, shape, body, n, own).into_iter().map(|b| ((of.1, t.shape, t.cell, n, b.language), b)));
                }
            }
        }
        let keys: Vec<Key> = all.iter().map(|(k, _)| *k).collect();
        self.proofed.of = Some(of);
        self.proofed.marks.look(all, |this: &mut Self| &mut this.proofed.marks, cx);
        let mut lines = Vec::new();
        if let Some(st) = self.state() {
            for t in &places {
                let marked: Vec<(Key, Marked)> = keys.iter().filter(|k| k.1 == t.shape && k.2 == t.cell).flat_map(|k| self.proofed.marks.all(k).into_iter().map(|m| (*k, m))).collect();
                if marked.is_empty() {
                    continue;
                }
                let (Some(body), Some((layout, by))) = (place::body(st, t), place::words(st, t)) else { continue };
                for (k, m) in marked {
                    let Some(text) = body.paragraphs.get(k.3).map(|p| p.text()) else { continue };
                    let (a, b) = chars(&text, &m.issue.range);
                    let mut waves = Vec::new();
                    for l in layout.lines.iter().filter(|l| l.para == k.3 && l.start < b && l.end > a) {
                        // Past the middle of what hangs under the letters,
                        // as the editors draw theirs.
                        let foot = place::caret(&layout, (k.3, b.min(l.end)), false).map_or(l.bottom, |c| c.2).clamp(l.baseline, l.bottom.max(l.baseline));
                        let y = l.baseline + (foot - l.baseline) * 0.618;
                        waves.extend(l.spans(a, b).into_iter().filter(|(x0, x1)| x1 > x0).map(|(x0, x1)| Wave { from: by * At2::new(x0, y), to: by * At2::new(x1, y) }));
                    }
                    waves.retain(|w| !place::hidden(st, k.1, At2::new((w.from.x + w.to.x) / 2., (w.from.y + w.to.y) / 2.)));
                    lines.push((k, m, waves));
                }
            }
        }
        self.proofed.lines = lines;
    }

    /// What to draw now: a word being typed is not marked as it is typed.
    pub(super) fn waves(&self) -> Vec<(Kind, Wave)> {
        let caret = self.writing().filter(|t| !t.is_range()).cloned();
        let mut out = Vec::new();
        for (k, m, waves) in &self.proofed.lines {
            let here = caret.as_ref().filter(|t| t.shape == k.1 && t.cell == k.2 && t.caret.0 == k.3).and_then(|t| {
                let text = place::body(self.state()?, t)?.paragraphs.get(k.3)?.text();
                Some(text.char_indices().nth(t.caret.1).map_or(text.len(), |(i, _)| i))
            });
            if self.proofed.marks.drawn(k, here).any(|i| *i == m.issue) {
                out.extend(waves.iter().map(|w| (m.issue.kind, *w)));
            }
        }
        out
    }

    /// The menu of the mark under the letter at a place of the words being
    /// written, if there is one there.
    pub(super) fn mark_under(&mut self, p: At2) -> Vec<(&'static str, MenuDo)> {
        let found = self.state().zip(self.writing()).and_then(|(st, t)| {
            let at = place::hit(&place::words(st, t)?, p);
            let text = place::body(st, t)?.paragraphs.get(at.0)?.text();
            let byte = text.char_indices().nth(at.1).map_or(text.len(), |(i, _)| i);
            self.proofed.marks.at_any(byte, |k| k.1 == t.shape && k.2 == t.cell && k.3 == at.0)
        });
        let items = found.as_ref().map(|(_, m)| m.items()).unwrap_or_default();
        self.proofed.menu = found.map(|(k, m)| (Some(k), m));
        items
    }

    /// A correction where the marked words are, with their look, as one step
    /// of undo.
    pub fn fix(&mut self, with: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, marked)) = self.proofed.menu.take() else { return };
        let r = marked.issue.range.clone();
        let Some((_, shape, cell, n, _)) = key else {
            let notes = self.notes.clone();
            if notes.read(cx).value().get(r.clone()) == Some(marked.words.as_str()) {
                notes.update(cx, |s, cx| {
                    s.replace_bytes(r.clone(), with, r.start + with.len(), window, cx);
                    s.focus(window, cx);
                });
                self.notes_typed(cx);
            }
            return;
        };
        let t = TextSel { shape, cell, ..Default::default() };
        let Some(text) = self.state().and_then(|st| place::body(st, &t)).and_then(|b| b.paragraphs.get(n)).map(|p| p.text()) else { return };
        if text.get(r.clone()) != Some(marked.words.as_str()) {
            return;
        }
        let (a, b) = chars(&text, &r);
        self.pending.clear();
        self.take_side(Side::Stage, window, cx);
        let mut params = json!({"id": shape.0, "at": [n, a]});
        if let Some((r, c)) = cell {
            params["cell"] = json!([r, c]);
        }
        self.run("text.edit", params, cx);
        self.run("text.select", json!({"anchor": [n, a], "caret": [n, b]}), cx);
        self.typing = None;
        if with.is_empty() {
            self.run("edit.delete", json!({}), cx);
        } else {
            self.put_words(with);
        }
        self.typing = None;
        self.after(cx);
    }

    fn proof_notes(&mut self, cx: &mut Context<Self>) {
        let (field, own) = (self.notes.clone(), proof::language(cx));
        let mono: Vec<bool> = self.state().and_then(|st| st.current_slide()).map(|s| {
            // A line all in a code's face is code; the field shows no faces.
            s.notes.paragraphs.iter().flat_map(|p| {
                let code = !p.runs.is_empty() && p.runs.iter().all(|r| r.props.font.as_deref().is_some_and(crate::office_faces::monospaced));
                std::iter::repeat_n(code, p.text().matches('\u{b}').count() + 1)
            }).collect()
        }).unwrap_or_default();
        let text = field.read(cx).value().to_string();
        let how = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            (&mono, own).hash(&mut h);
            h.finish()
        };
        let block = |at: usize, line: &str| {
            let n = text[..at].matches('\n').count();
            Some(Block::of(line, proof::settled(own?, line)?)).filter(|_| mono.get(n) != Some(&true))
        };
        let mut notes = std::mem::take(&mut self.proofed.notes);
        notes.sync(&field, how, block, |this: &mut Self| &mut this.proofed.notes.marks, cx);
        self.proofed.notes = notes;
    }

    /// The menu of a right click in the notes: a mark's, or every field's.
    pub(super) fn notes_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.notes.clone();
        match self.proofed.notes.at(&field, at, cx) {
            Some(m) => {
                let items = m.items();
                self.proofed.menu = Some((None, m));
                cx.emit(DeckEvent::Menu(at, items));
            }
            None => proof::field_menu(&field, at, window, cx),
        }
    }
}

/// Every paragraph of a deck in the order the find reads it: a slide's shapes, its tables' cells, those of its groups, and its notes. SmartArt's words are PowerPoint's to change.
fn told(deck: &Presentation, smart: &dyn Fn(SlideId, ShapeId) -> bool, own: &'static str) -> Vec<(Told, Block)> {
    let mut out = Vec::new();
    for slide in &deck.slides {
        let Some(ctx) = Ctx::for_slide(deck, slide) else { continue };
        let mut take = |shape: Option<&Shape>, body: &TextBody, cell: Option<(usize, usize)>| {
            let none = Shape::default();
            for line in 0..body.paragraphs.len() {
                out.extend(blocks(&ctx, shape.unwrap_or(&none), body, line, own).into_iter().filter(|b| !b.is_blank()).map(|b| (Told { slide: slide.id, shape: shape.map(|s| s.id), cell, line, language: b.language }, b)));
            }
        };
        fn within(shapes: &[Shape], smart: &dyn Fn(ShapeId) -> bool, depth: usize, take: &mut dyn FnMut(Option<&Shape>, &TextBody, Option<(usize, usize)>)) {
            for s in shapes.iter().filter(|s| depth < 32 && !s.hidden && !smart(s.id)) {
                match &s.kind {
                    ShapeKind::Group { children, .. } => within(children, smart, depth + 1, take),
                    ShapeKind::Table(table) => {
                        for r in 0..table.rows.len() {
                            for c in 0..table.cols.len() {
                                if let Some(cell) = table.cell(r, c).filter(|k| !k.is_covered()) {
                                    take(Some(s), &cell.text, Some((r, c)));
                                }
                            }
                        }
                    }
                    _ => {
                        if let Some(text) = &s.text {
                            take(Some(s), text, None);
                        }
                    }
                }
            }
        }
        within(&slide.shapes, &|id| smart(slide.id, id), 0, &mut take);
        take(None, &slide.notes, None);
    }
    out
}

/// Words of a deck that are put into another language: a paragraph's, and which of them.
pub type Stood = (Told, std::ops::Range<usize>);

impl Translates for DeckPane {
    type Place = Stood;

    fn translator(&mut self) -> &mut Translator<Stood> {
        &mut self.things.turn
    }

    /// The words selected; those of the shapes chosen, or of the one written in; or the whole deck's.
    fn to_turn(&mut self, _: &Window, cx: &mut Context<Self>) -> (Vec<Stretch<Stood>>, bool) {
        let slide = self.slide_now().map(|s| s.id);
        let writing = self.writing().cloned();
        let shapes: Vec<ShapeId> = self.state().map(|st| st.selection.shapes.clone()).unwrap_or_default();
        let mut seen: Vec<(SlideId, Option<ShapeId>, Option<(usize, usize)>, usize)> = Vec::new();
        let Some(deck) = self.deck().cloned() else { return (Vec::new(), false) };
        let whole = writing.is_none() && shapes.is_empty();
        let mut out = Vec::new();
        for (at, b) in self.spell_blocks("en-US", cx) {
            // A paragraph with runs in two languages is one here.
            let place = (at.slide, at.shape, at.cell, at.line);
            if seen.contains(&place) {
                continue;
            }
            let mut within = 0..b.text.len();
            match &writing {
                Some(t) => {
                    if Some(at.slide) != slide || at.shape != Some(t.shape) || (t.cell.is_some() && at.cell != t.cell) {
                        continue;
                    }
                    if t.is_range() {
                        let (from, to) = t.ordered();
                        let byte = |ch: usize| b.text.char_indices().nth(ch).map_or(b.text.len(), |(i, _)| i);
                        if at.line < from.0 || at.line > to.0 {
                            continue;
                        }
                        within = if at.line == from.0 { byte(from.1) } else { 0 }..if at.line == to.0 { byte(to.1) } else { b.text.len() };
                    }
                }
                None if !shapes.is_empty() => {
                    let inside = |id: ShapeId| shapes.iter().any(|s| *s == id || self.state().and_then(|st| st.shape(*s)).is_some_and(|s| deckcraft_model::find_shape(std::slice::from_ref(s), id).is_some()));
                    if Some(at.slide) != slide || !at.shape.is_some_and(inside) {
                        continue;
                    }
                }
                None => {}
            }
            seen.push(place);
            out.extend(stretches(&b.text, within.start..within.end.max(within.start)).into_iter().map(|r| Stretch { words: b.text[r.clone()].to_string(), at: (at, r) }));
        }
        out.retain(|s| self.as_found(&deck, &s.at.0, s.at.1.clone()).is_some());
        (out, whole)
    }

    fn turned_put(&mut self, new: Vec<(Stretch<Stood>, String)>, into: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.deck().cloned() else { return };
        let all: Vec<(place::Found, String)> = new.into_iter().filter_map(|(s, words)| Some((self.as_found(&deck, &s.at.0, s.at.1)?, words))).collect();
        let was = self.writing().filter(|t| t.is_range()).cloned();
        let all_of: Vec<(&place::Found, &str)> = all.iter().map(|(f, w)| (f, w.as_str())).collect();
        self.as_one("Translate", |s| place::write_each(s, &all_of, Some(into)), cx);
        // What was selected is selected still, as it reads now.
        if let (Some(t), Some((first, _)), Some((last, words))) = (was, all.first(), all.last()) {
            let same: isize = all.iter().filter(|(f, _)| f.from.0 == last.from.0 && f.from.1 < last.from.1).map(|(f, w)| w.chars().count() as isize - (f.to.1 - f.from.1) as isize).sum();
            let end = (last.from.1 as isize + same).max(0) as usize + words.chars().count();
            let mut to = json!({"id": t.shape.0});
            if let Some((r, c)) = t.cell {
                to["cell"] = json!([r, c]);
            }
            self.run("text.edit", to, cx);
            self.run("text.select", json!({"anchor": [first.from.0, first.from.1], "caret": [last.from.0, end]}), cx);
        }
        self.sync_notes(window, cx);
        cx.notify();
    }

    fn turn_say(&mut self, words: String, cx: &mut Context<Self>) {
        cx.emit(DeckEvent::Said(words));
    }
}

impl DeckPane {
    fn as_found(&self, deck: &Presentation, at: &Told, words: std::ops::Range<usize>) -> Option<place::Found> {
        let n = deck.slide_index(at.slide)?;
        let slide = &deck.slides[n];
        let body = match at.shape {
            None => &slide.notes,
            Some(id) => {
                let shape = deckcraft_model::find_shape(&slide.shapes, id)?;
                match (at.cell, &shape.kind) {
                    (Some((r, c)), ShapeKind::Table(t)) => &t.cell(r, c)?.text,
                    _ => shape.text.as_ref()?,
                }
            }
        };
        let text = body.paragraphs.get(at.line)?.text();
        let (a, b) = text.get(words.clone()).map(|_| chars(&text, &words))?;
        Some(place::Found::new(deck, n, at.shape, at.cell, (at.line, a), (at.line, b)))
    }
}

impl Spells for DeckPane {
    type At = Told;

    fn speller(&mut self) -> &mut Speller<Told> {
        &mut self.things.spell
    }

    fn spell_blocks(&mut self, own: &'static str, _: &mut Context<Self>) -> Vec<(Told, Block)> {
        let Some(deck) = self.deck() else { return Vec::new() };
        let smart = |slide: SlideId, id: ShapeId| matches!(&self.kept, Kept::File(b) if b.smart.contains(&(slide, id)));
        told(deck, &smart, own)
    }

    fn spell_from(&self, blocks: &[(Told, Block)], window: &Window, cx: &App) -> (usize, usize) {
        let Some(slide) = self.slide_now() else { return (0, 0) };
        let first = blocks.iter().position(|(at, _)| at.slide == slide.id);
        // From the caret in a shape, from a shape chosen, and else from the slide's first words, or those after it.
        let shape = self.writing().map(|t| (t.shape, t.cell, t.ordered().0)).or_else(|| self.thing_shape().map(|s| (s.id, None, (0, 0))));
        if let Some((id, cell, (line, ch))) = shape {
            let there = blocks.iter().position(|(at, _)| at.slide == slide.id && at.shape == Some(id) && (at.cell == cell || cell.is_none()) && at.line >= line);
            if let Some(n) = there {
                let text = &blocks[n].1.text;
                return (n, if blocks[n].0.line == line { text.char_indices().nth(ch).map_or(text.len(), |(i, _)| i) } else { 0 });
            }
        }
        if self.notes.read(cx).focus_handle(cx).is_focused(window) {
            let (text, caret) = (self.notes.read(cx).value(), self.notes.read(cx).cursor());
            let line = text.get(..caret).unwrap_or_default().matches('\n').count();
            if let Some(n) = blocks.iter().position(|(at, _)| at.slide == slide.id && at.shape.is_none() && at.line >= line) {
                return (n, 0);
            }
        }
        let here = self.slide();
        let index = |id: SlideId| self.deck().and_then(|d| d.slide_index(id));
        (first.or_else(|| blocks.iter().position(|(at, _)| index(at.slide) > Some(here))).unwrap_or(0), 0)
    }

    fn spell_go(&mut self, at: &Told, words: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.deck().cloned() else { return };
        if let Some(f) = self.as_found(&deck, at, words) {
            self.go_to_found(&f, window, cx);
        }
    }

    fn spell_spot(&mut self, _: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        let Some((st, t)) = self.state().zip(self.writing()) else {
            let field = self.notes.read(cx);
            return field.range_to_bounds(&field.selected_range());
        };
        let (layout, by) = place::words(st, t)?;
        let (a, b) = t.ordered();
        let all = layout.selection_rects(place::pos(a), place::pos(b)).into_iter().map(|r| by.transform_rect_bbox(r)).reduce(|a, b| a.union(b))?;
        Some(self.in_window(all))
    }

    fn spell_change(&mut self, these: Vec<(Told, Marked)>, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(deck) = self.deck().cloned() else { return false };
        let found: Vec<place::Found> = these.iter().filter_map(|(at, m)| self.as_found(&deck, at, m.issue.range.clone())).collect();
        if found.is_empty() {
            return false;
        }
        let done = self.as_one("Spelling", |s| place::replace(s, &found, with), cx);
        self.sync_notes(window, cx);
        done
    }

    fn spell_say(&mut self, words: String, wrong: bool, cx: &mut Context<Self>) {
        cx.emit(if wrong { DeckEvent::Said(words) } else { DeckEvent::Done(words) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn a_run_of_code_on_a_slide_is_not_read() {
        let mut s = Session::with_new();
        let id = s.doc().unwrap().doc.slides[0].shapes[0].id;
        s.execute("text.set", &json!({"id": id.0, "text": "The nmupy call laods it"})).unwrap();
        Arc::make_mut(&mut Arc::make_mut(&mut s.active_mut().unwrap().doc).slides[0]).shapes[0].text.as_mut().map(|t| edit::format(t, (0, 4), (0, 9), &|r| r.font = Some("Consolas".into())));
        let st = s.doc().unwrap();
        let (ctx, shape) = (Ctx::for_slide(&st.doc, st.current_slide().unwrap()).unwrap(), st.shape(id).unwrap());
        let read = blocks(&ctx, shape, shape.text.as_ref().unwrap(), 0, "en-US");
        let marked: Vec<_> = read.iter().flat_map(|b| b.read_now().into_iter().map(|i| b.text[i.range].to_string())).collect();
        assert_eq!(marked, ["laods"]);
    }
}
