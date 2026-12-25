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
use crate::proof::{self, Block, Fielded, Marked, Marks};

/// A paragraph of the slide in one language: its shape, its cell and its
/// place there.
pub(super) type Key = (SlideId, ShapeId, Option<(usize, usize)>, usize, &'static str);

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
    let mut at = 0;
    for run in &p.runs {
        let r = at..at + run.text.len();
        at = r.end;
        let how = resolve::run(ctx, shape, p, &run.props);
        if !matches!(run.kind, RunKind::Text) || how.no_proof == Some(true) || how.link.is_some() || crate::office_faces::monospaced(&resolve::font_family(ctx, &how)) {
            continue;
        }
        if let Some(language) = proof::spoken(how.lang.as_deref(), own) {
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
            Some(Block::of(line, own?)).filter(|_| mono.get(n) != Some(&true))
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
