//! Where things stand on a slide: the words being written, whichever of
//! the slide's shapes they are in, and the caret among them. The engine
//! answers for a shape of the slide's own; a table's cell and a shape in a
//! group are answered for here, by the same layout it draws them with.

use std::sync::Arc;

use deckcraft_engine::cmd::{table_drawn_heights, xfrm_of};
use deckcraft_engine::geom::{Affine, Point, Rect};
use deckcraft_engine::{DocState, Selection, Session, TextSel};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::text::{RunProps, TextBody};
use deckcraft_model::{edit, find_shape, find_shape_mut, Presentation, Shape, ShapeId, ShapeKind, Table};
use deckcraft_text::{NoFields, Opts, Pos, TextLayout};

pub type At = (usize, usize);

/// The group of the slide's own a shape is in, and what its children's
/// points are by on the slide. A shape that is in none is by itself.
pub fn group_of(st: &DocState, id: ShapeId) -> Option<(ShapeId, Affine)> {
    fn within(shapes: &[Shape], id: ShapeId, by: Affine, depth: usize) -> Option<Affine> {
        if depth > 32 {
            return None;
        }
        shapes.iter().find_map(|s| {
            if s.id == id {
                return Some(by);
            }
            let ShapeKind::Group { children, child } = &s.kind else { return None };
            within(children, id, by * inner(s.xfrm?, child), depth + 1)
        })
    }
    st.shapes().iter().find_map(|s| {
        let ShapeKind::Group { children, child } = &s.kind else { return None };
        Some((s.id, within(children, id, inner(xfrm_of(&st.doc, &st.selection, s), child), 0)?))
    })
}

fn inner(group: deckcraft_engine::geom::Xfrm, child: &deckcraft_engine::geom::Xfrm) -> Affine {
    deckcraft_engine::geom::group_child_affine(&group, Rect::new(child.x, child.y, child.x + child.w, child.y + child.h))
}

/// A shape's own points as the slide's.
pub fn affine(st: &DocState, shape: &Shape) -> Affine {
    let own = xfrm_of(&st.doc, &st.selection, shape).affine();
    if st.shapes().iter().any(|s| s.id == shape.id) {
        return own;
    }
    group_of(st, shape.id).map_or(own, |(_, by)| by * own)
}

/// The shape with words in a group that is under a point of the slide.
pub fn in_group(st: &DocState, group: ShapeId, p: Point) -> Option<ShapeId> {
    fn under(shapes: &[Shape], by: Affine, p: Point, depth: usize) -> Option<ShapeId> {
        if depth > 32 {
            return None;
        }
        shapes.iter().rev().find_map(|s| {
            let x = s.xfrm?;
            match &s.kind {
                ShapeKind::Group { children, child } => under(children, by * inner(x, child), p, depth + 1),
                ShapeKind::Shape => {
                    let q = (by * x.affine()).inverse() * p;
                    (q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h).then_some(s.id)
                }
                _ => None,
            }
        })
    }
    let shape = st.shape(group)?;
    let ShapeKind::Group { children, child } = &shape.kind else { return None };
    under(children, inner(xfrm_of(&st.doc, &st.selection, shape), child), p, 0)
}

/// Whether a point of a shape is under another that lets nothing through: a
/// picture, or a box with a plain fill.
pub fn hidden(st: &DocState, id: ShapeId, p: Point) -> bool {
    let top = group_of(st, id).map_or(id, |(group, _)| group);
    let Some(ctx) = st.current_slide().and_then(|s| Ctx::for_slide(&st.doc, s)) else { return false };
    st.shapes().iter().skip_while(|s| s.id != top).skip(1).filter(|s| !s.hidden).any(|s| {
        let solid = match &s.kind {
            // A PNG says in its head whether a point of it may be clear.
            ShapeKind::Picture { fill } => fill.alpha.unwrap_or(1.) >= 1. && fill.adjust.clear_color.is_none() && st.doc.media(fill.media).is_some_and(|m| m.content_type == "image/jpeg" || (m.content_type == "image/png" && matches!(m.data.get(25), Some(0 | 2)))),
            ShapeKind::Shape => matches!(&s.geom, deckcraft_model::Geom::Preset { name, .. } if name == "rect" || name == "roundRect") && matches!(deckcraft_model::resolve::fill(&ctx, s), (Some(deckcraft_model::Fill::Solid { color }), ph) if ctx.color(&color, ph).a == 255),
            _ => false,
        };
        let x = xfrm_of(&st.doc, &st.selection, s);
        let q = x.affine().inverse() * p;
        solid && q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h
    })
}

/// The words a selection is in.
pub fn body<'a>(st: &'a DocState, t: &TextSel) -> Option<&'a TextBody> {
    deckcraft_engine::cmd::text::body_of(st, t)
}

pub fn body_mut<'a>(deck: &'a mut Presentation, sel: &Selection, shape: ShapeId, cell: Option<At>) -> Option<&'a mut TextBody> {
    let shape = find_shape_mut(deckcraft_engine::shapes_mut(deck, sel)?, shape)?;
    match (cell, &mut shape.kind) {
        (Some((r, c)), ShapeKind::Table(t)) => t.cell_mut(r, c).map(|c| &mut c.text),
        (Some(_), _) | (None, ShapeKind::Table(_)) => None,
        _ => Some(shape.text.get_or_insert_with(TextBody::default)),
    }
}

/// A cell's box in its table, merged cells and all.
pub fn cell_box(st: &DocState, t: &Table, (r, c): At) -> Rect {
    let heights = table_drawn_heights(&st.doc, &st.selection, t);
    let (right, down) = t.cell(r, c).map_or((1, 1), |cell| (cell.grid_span.max(1) as usize, cell.row_span.max(1) as usize));
    let sum = |list: &[f64], from: usize, n: usize| list.iter().skip(from).take(n).map(|v| v.max(0.)).sum::<f64>();
    let (x, y) = (sum(&t.cols, 0, c), sum(&heights, 0, r));
    Rect::new(x, y, x + sum(&t.cols, c, right), y + sum(&heights, r, down))
}

/// The cell under a point of the table's own, the one a merged one covers
/// being that one.
pub fn cell_at(st: &DocState, t: &Table, p: Point) -> At {
    let heights = table_drawn_heights(&st.doc, &st.selection, t);
    let find = |list: &[f64], at: f64| {
        let mut sum = 0.;
        list.iter().position(|v| {
            sum += v.max(0.);
            at < sum
        }).unwrap_or(list.len().saturating_sub(1))
    };
    let (r, c) = (find(&heights, p.y), find(&t.cols, p.x));
    (0..=r).rev().flat_map(|y| (0..=c).rev().map(move |x| (y, x))).find(|&(y, x)| t.cell(y, x).is_some_and(|k| !k.is_covered() && y + k.row_span.max(1) as usize > r && x + k.grid_span.max(1) as usize > c)).unwrap_or((r, c))
}

/// The words of a selection laid out as they are drawn, and what their
/// points are by on the slide. None for a slide's notes.
pub fn words(st: &DocState, t: &TextSel) -> Option<(TextLayout, Affine)> {
    if t.notes {
        return None;
    }
    let shape = st.shape(t.shape)?;
    let by = affine(st, shape);
    let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
    let lay = |shape: &Shape, body: &TextBody, rect: Rect| {
        let l = deckcraft_text::layout(&ctx, shape, body, &Opts { rect, fields: &NoFields, prompt_color: None, no_shrink: false });
        let m = deckcraft_render::text_transform(by, rect, l.rotation);
        (l, m)
    };
    let (Some(at), ShapeKind::Table(table)) = (t.cell, &shape.kind) else {
        let x = xfrm_of(&st.doc, &st.selection, shape);
        let rect = deckcraft_render::shape_geometry(shape, x.w, x.h).text_rect;
        return Some(lay(shape, shape.text.as_ref()?, rect));
    };
    let cell = table.cell(at.0, at.1)?;
    let mut body = cell.text.clone();
    let [left, right, top, bottom] = cell.margins.unwrap_or([7.2, 7.2, 3.6, 3.6]);
    (body.body.inset_l, body.body.inset_r, body.body.inset_t, body.body.inset_b) = (Some(left), Some(right), Some(top), Some(bottom));
    body.body.anchor = Some(cell.anchor.unwrap_or(deckcraft_model::text::Anchor::Top));
    if cell.vertical.is_some() {
        body.body.vert = cell.vertical;
    }
    if deckcraft_render::table_bold(table, at.0, at.1) {
        for run in body.paragraphs.iter_mut().flat_map(|p| &mut p.runs).filter(|r| r.props.bold.is_none()) {
            run.props.bold = Some(true);
        }
    }
    let alone = Shape { text: Some(body.clone()), ..Default::default() };
    Some(lay(&alone, &body, cell_box(st, table, at)))
}

pub fn pos(at: At) -> Pos {
    Pos { para: at.0, ch: at.1 }
}

/// The caret as it is drawn: as tall as the letter before it (or the one
/// after, at a line's beginning), whatever room its line has. The line's own
/// height is `layout.caret`.
///
/// `up` has it at the end of the line before, where that line runs on into the next (`splits`).
pub fn caret(layout: &TextLayout, at: At, up: bool) -> Option<(f64, f64, f64)> {
    let (x, top, bottom) = layout.caret_at(pos(at), side(up))?;
    let line = layout.lines.iter().find(|l| l.para == at.0 && l.top == top)?;
    let run = |ch: usize| layout.runs.iter().find(|r| r.para == at.0 && !r.cells.is_empty() && (r.chars.0..r.chars.1).contains(&ch));
    let letter = if at.1 > line.start { run(at.1 - 1) } else { run(at.1) };
    let Some(r) = letter else {
        return Some((x, top, bottom));
    };
    let (up, down) = r.face.vertical_metrics();
    let em = r.size / r.face.units_per_em().max(1.);
    Some((x, line.baseline - up * em, line.baseline + down * em))
}

pub fn side(up: bool) -> deckcraft_text::Affinity {
    if up { deckcraft_text::Affinity::Upstream } else { deckcraft_text::Affinity::Downstream }
}

/// Whether a place is the end of one line and the beginning of the next.
pub fn splits(layout: &TextLayout, at: At) -> bool {
    let top = |up| layout.caret_at(pos(at), side(up)).map(|(_, top, _)| top);
    top(true) != top(false)
}

/// The place among the words under a point of the slide.
pub fn hit(words: &(TextLayout, Affine), p: Point) -> At {
    let at = words.0.hit(words.1.inverse() * p);
    (at.para, at.ch)
}

/// The word whose letter is under a point of the slide, by the rule every
/// pane has (`words.rs`): the engine's own takes the space after it too.
/// None on a space or off the words.
pub fn word_under(body: &TextBody, words: &(TextLayout, Affine), p: Point) -> Option<(At, At)> {
    let q = words.1.inverse() * p;
    let (line, ch) = words.0.lines.iter().filter(|l| q.y >= l.top && q.y <= l.bottom).find_map(|l| {
        let n = l.edges.iter().position(|(from, to)| to > from && q.x >= *from && q.x <= *to)?;
        Some((l.para, l.start + n))
    })?;
    let text = body.paragraphs.get(line)?.text();
    let word = crate::words::of_char(&text, ch);
    let blank = text.chars().skip(word.start).take(word.len()).all(char::is_whitespace);
    (!blank).then_some(((line, word.start), (line, word.end)))
}

/// What a bare caret formats: the word it is in the middle of, or nothing,
/// and then what is typed next has it.
pub fn word_in(body: &TextBody, at: At) -> Option<(At, At)> {
    let (a, b) = edit::word_at(body, at);
    if !(a.1 < at.1 && at.1 < b.1) {
        return None;
    }
    let line: Vec<char> = body.paragraphs.get(at.0)?.text().chars().collect();
    let end = (a.1..=b.1).rev().find(|n| *n == a.1 || line.get(n - 1) != Some(&' '))?;
    (at.1 < end).then_some((a, (a.0, end)))
}

/// Changes the letters of the selection: the ones selected, the word the
/// caret is in, or every word of the shapes chosen.
pub fn format_letters(s: &mut Session, f: &dyn Fn(&mut RunProps)) -> bool {
    let Ok(st) = s.doc() else { return false };
    let (text, shapes) = (st.selection.text.clone().filter(|t| !t.notes), st.selection.shapes.clone());
    let range = text.as_ref().and_then(|t| {
        let (a, b) = t.ordered();
        if a == b { body(st, t).and_then(|w| word_in(w, a)) } else { Some((a, b)) }
    });
    let deck = st.doc.clone();
    s.edit(|doc, sel| {
        match &text {
            Some(t) => {
                if let (Some(body), Some((a, b))) = (body_mut(doc, sel, t.shape, t.cell), range) {
                    edit::format(body, a, b, f);
                }
            }
            None => {
                let Some(list) = deckcraft_engine::shapes_mut(doc, sel) else { return Ok(()) };
                for id in &shapes {
                    match find_shape_mut(list, *id).map(|s| (&mut s.kind, &mut s.text)) {
                        Some((ShapeKind::Table(t), _)) => t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| edit::format_all(&mut c.text, f)),
                        Some((_, Some(text))) => edit::format_all(text, f),
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    })
    .is_ok()
        && s.doc().is_ok_and(|st| !Arc::ptr_eq(&st.doc, &deck))
}

/// The link a place in the words is in: where it begins and ends, over all
/// the runs it is made of.
pub fn link_at(body: &TextBody, (line, at): At) -> Option<(At, At, deckcraft_model::text::Hyperlink)> {
    let mut best: Option<(usize, usize, deckcraft_model::text::Hyperlink)> = None;
    let mut from = 0;
    for run in &body.paragraphs.get(line)?.runs {
        let to = from + run.char_len();
        match (&mut best, &run.props.link) {
            (Some((_, end, was)), Some(link)) if *end == from && was == link => *end = to,
            (Some((a, b, _)), _) if *a <= at && at <= *b => break,
            (_, Some(link)) => best = Some((from, to, link.clone())),
            _ => {}
        }
        from = to;
    }
    best.filter(|(a, b, _)| *a <= at && at <= *b).map(|(a, b, link)| ((line, a), (line, b), link))
}

/// The link the caret is in, or that the shapes chosen have, taken away.
pub fn unlink(s: &mut Session) -> bool {
    let Ok(st) = s.doc() else { return false };
    let (text, shapes) = (st.selection.text.clone().filter(|t| !t.notes), st.selection.shapes.clone());
    let own = text.as_ref().and_then(|t| link_at(body(st, t)?, t.ordered().0));
    let deck = st.doc.clone();
    s.edit(|doc, sel| {
        match (&text, own) {
            (Some(t), Some((a, b, _))) => {
                if let Some(body) = body_mut(doc, sel, t.shape, t.cell) {
                    edit::format(body, a, b, &|r| r.link = None);
                }
            }
            (Some(_), None) => {}
            _ => {
                let Some(list) = deckcraft_engine::shapes_mut(doc, sel) else { return Ok(()) };
                for id in &shapes {
                    if let Some(shape) = find_shape_mut(list, *id) {
                        shape.click = None;
                    }
                }
            }
        }
        Ok(())
    })
    .is_ok()
        && s.doc().is_ok_and(|st| !Arc::ptr_eq(&st.doc, &deck))
}

/// Words put in the place of others, with the look of the first letter they stand for.
fn write_over(body: &mut TextBody, from: At, to: At, words: &str) -> At {
    let look = edit::props_at(body, (from.0, from.1 + 1));
    let at = edit::delete(body, from, to);
    if words.is_empty() { at } else { edit::insert(body, at, words, Some(look)) }
}

/// Words typed over the ones selected: they look as the first of those did, where the engine has them look as what stands before it.
pub fn type_over(s: &mut Session, words: &str) -> bool {
    let Some(t) = s.active().and_then(|st| st.selection.text.clone()).filter(|t| t.is_range() && !t.notes) else { return false };
    let (from, to) = t.ordered();
    let done = s.edit(|doc, sel| {
        if let Some(body) = body_mut(doc, sel, t.shape, t.cell) {
            let at = write_over(body, from, to, words);
            sel.text = Some(TextSel { anchor: at, caret: at, ..t.clone() });
        }
        Ok(())
    });
    if t.cell.is_none() {
        let _ = deckcraft_engine::cmd::text::fit_text_box(s, t.shape);
    }
    done.is_ok()
}

/// A place in a deck's words, in the order the find reads them: the slide, the shape's turn on it, the cell, and the letter.
pub type Place = (usize, usize, At, At);

/// A shape's turn among all of a slide's, those in groups too. The notes come after them all.
pub fn turn(shapes: &[Shape], id: ShapeId) -> usize {
    let (mut n, mut at) = (0, usize::MAX);
    deckcraft_model::walk(shapes, &mut |s, _| {
        if s.id == id {
            at = n;
        }
        n += 1;
    });
    at
}

/// Every stretch of words in a deck that has `what` in it, in its order:
/// the slide, the shape, the cell, the paragraph, and the characters.
/// `None` for a shape is the slide's notes.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub slide: usize,
    pub shape: Option<ShapeId>,
    pub cell: Option<At>,
    pub from: At,
    pub to: At,
    turn: usize,
}

impl Found {
    /// Words of a slide's shape, of a cell of its table, or of its notes.
    pub fn new(deck: &Presentation, slide: usize, shape: Option<ShapeId>, cell: Option<At>, from: At, to: At) -> Self {
        let turn = shape.zip(deck.slides.get(slide)).map_or(usize::MAX, |(id, s)| turn(&s.shapes, id));
        Found { slide, shape, cell, from, to, turn }
    }

    pub fn place(&self) -> Place {
        (self.slide, self.turn, self.cell.unwrap_or_default(), self.from)
    }
}

/// `case` tells large letters from small ones, and `whole` leaves out what is a part of a word.
pub fn find(deck: &Presentation, what: &str, case: bool, whole: bool) -> Vec<Found> {
    // A letter whose small form is two is one place still.
    let plain = |c: char| if case { c } else { c.to_lowercase().next().unwrap_or(c) };
    let want: Vec<char> = what.chars().map(plain).collect();
    let mut out = Vec::new();
    if want.is_empty() {
        return out;
    }
    let joins = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let mut look = |slide: usize, turn: usize, shape: Option<ShapeId>, cell: Option<At>, body: &TextBody| {
        for (n, p) in body.paragraphs.iter().enumerate() {
            let line: Vec<char> = p.text().chars().map(plain).collect();
            let mut at = 0;
            while at + want.len() <= line.len() {
                let end = at + want.len();
                if line[at..end] == want[..] && !(whole && (joins(line[..at].last()) || joins(line.get(end)))) {
                    out.push(Found { slide, turn, shape, cell, from: (n, at), to: (n, end) });
                    at = end;
                } else {
                    at += 1;
                }
            }
        }
    };
    for (n, slide) in deck.slides.iter().enumerate() {
        let mut turn = 0;
        deckcraft_model::walk(&slide.shapes, &mut |s, _| {
            turn += 1;
            if s.hidden {
                return;
            }
            match &s.kind {
                ShapeKind::Table(t) => {
                    for (r, row) in t.rows.iter().enumerate() {
                        for (c, cell) in row.cells.iter().enumerate().filter(|(_, c)| !c.is_covered()) {
                            look(n, turn - 1, Some(s.id), Some((r, c)), &cell.text);
                        }
                    }
                }
                _ => {
                    if let Some(text) = &s.text {
                        look(n, turn - 1, Some(s.id), None, text);
                    }
                }
            }
        });
        look(n, usize::MAX, None, None, &slide.notes);
    }
    out
}

/// Other words put in the places found. What is selected stays, held to what is there.
pub fn replace(s: &mut Session, all: &[Found], words: &str) -> bool {
    write_each(s, &all.iter().map(|f| (f, words)).collect::<Vec<_>>(), None)
}

/// The look most of the letters of a stretch have. A link stays one where all of it is the same.
fn look_of(body: &TextBody, from: At, to: At) -> RunProps {
    let mut all: Vec<(usize, &RunProps)> = Vec::new();
    let mut at = 0;
    for run in body.paragraphs.get(from.0).into_iter().flat_map(|p| &p.runs) {
        let end = at + run.char_len();
        let n = end.min(to.1).saturating_sub(at.max(from.1));
        at = end;
        if n > 0 {
            match all.iter_mut().find(|(_, had)| **had == run.props) {
                Some((m, _)) => *m += n,
                None => all.push((n, &run.props)),
            }
        }
    }
    let Some((_, most)) = all.iter().max_by_key(|(n, _)| *n) else { return edit::props_at(body, (from.0, from.1 + 1)) };
    let mut props = (*most).clone();
    if all.iter().any(|(_, other)| other.link != props.link) {
        props.link = None;
    }
    props
}

/// The same with words of its own for each place. In a language given they are put there whole, in the look most of the old ones had, and say which language they are in.
pub fn write_each(s: &mut Session, all: &[(&Found, &str)], into: Option<&str>) -> bool {
    let Some(was) = s.active().map(|st| st.selection.clone()) else { return false };
    let mut tall: Vec<(usize, ShapeId)> = Vec::new();
    let done = s.edit(|doc, _| {
        // From the last, so the places before it stand where they were found.
        for (f, words) in all.iter().rev() {
            let Some(slide) = doc.slides.get_mut(f.slide).map(Arc::make_mut) else { continue };
            let body = match f.shape {
                None => Some(&mut slide.notes),
                Some(id) => find_shape_mut(&mut slide.shapes, id).and_then(|shape| match (f.cell, &mut shape.kind) {
                    (Some((r, c)), ShapeKind::Table(t)) => t.cell_mut(r, c).map(|c| &mut c.text),
                    (Some(_), _) => None,
                    _ => shape.text.as_mut(),
                }),
            };
            match (body, into) {
                (Some(body), None) => {
                    write_over(body, f.from, f.to, words);
                }
                (Some(body), Some(into)) => {
                    let look = RunProps { lang: Some(into.into()), ..look_of(body, f.from, f.to) };
                    let at = edit::delete(body, f.from, f.to);
                    edit::insert(body, at, words, Some(look));
                }
                _ => {}
            }
            if let (Some(id), None) = (f.shape, f.cell) {
                tall.push((f.slide, id));
            }
        }
        Ok(())
    });
    // A box as tall as its words is that on every slide.
    tall.dedup();
    for (slide, id) in tall {
        let _ = s.select(|_, sel| (sel.slide, sel.text) = (slide, None));
        let _ = deckcraft_engine::cmd::text::fit_text_box(s, id);
    }
    if let Some(st) = s.active_mut() {
        st.selection = was;
        let end = |at: At, body: &TextBody| {
            let line = at.0.min(body.paragraphs.len().saturating_sub(1));
            (line, if line < at.0 { usize::MAX } else { at.1 }.min(body.paragraphs.get(line).map_or(0, |p| p.char_len())))
        };
        let held = st.selection.text.clone().and_then(|t| body(st, &t).map(|b| TextSel { anchor: end(t.anchor, b), caret: end(t.caret, b), ..t.clone() }));
        st.selection.text = held;
    }
    done.is_ok()
}

/// Whether a shape still stands where a find left it.
pub fn there(st: &DocState, id: ShapeId) -> bool {
    find_shape(st.shapes(), id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_word_is_found_in_a_shape_a_cell_and_the_notes() {
        let mut s = Session::with_new();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap();
        run("slide.new", json!({"layout": "titleAndContent", "title": "The Map", "body": "a map of maps"}));
        run("slide.notes", json!({"text": "地图 map"}));
        let table = run("insert.table", json!({"rows": 2, "cols": 2}))["id"].as_u64().unwrap();
        run("text.set", json!({"id": table, "cell": [1, 0], "text": "MAP"}));
        let deck = s.doc().unwrap().doc.clone();
        let all = find(&deck, "map", false, false);
        assert_eq!(all.len(), 5);
        assert!(all.iter().all(|f| f.slide == 1));
        assert_eq!(all.iter().filter(|f| f.cell == Some((1, 0))).count(), 1);
        assert_eq!(all.last().unwrap(), &Found { slide: 1, turn: usize::MAX, shape: None, cell: None, from: (0, 3), to: (0, 6) });
        assert_eq!(find(&deck, "地图", false, false).len(), 1);
        assert!(find(&deck, "", false, false).is_empty());
    }

    #[test]
    fn words_typed_over_others_look_as_those_did() {
        let mut s = Session::with_new();
        let id = s.doc().unwrap().shapes()[0].id.0;
        s.execute("text.set", &json!({"id": id, "text": "plain bold end"})).unwrap();
        s.execute("text.edit", &json!({"id": id})).unwrap();
        s.execute("text.select", &json!({"anchor": [0, 6], "caret": [0, 10]})).unwrap();
        s.execute("format.bold", &json!({"on": true})).unwrap();
        assert!(type_over(&mut s, "B"));
        let st = s.doc().unwrap();
        let body = body(st, st.selection.text.as_ref().unwrap()).unwrap();
        assert_eq!((body.text(), st.selection.text.as_ref().unwrap().caret), ("plain B end".into(), (0, 7)));
        assert!(edit::props_at(body, (0, 7)).bold == Some(true) && edit::props_at(body, (0, 6)).bold != Some(true) && edit::props_at(body, (0, 8)).bold != Some(true));
        assert!(!type_over(&mut s, "x"));
    }

    #[test]
    fn a_caret_in_a_word_formats_the_word_and_at_its_edge_nothing() {
        let body = TextBody::from_text("one two");
        assert_eq!(word_in(&body, (0, 1)), Some(((0, 0), (0, 3))));
        assert_eq!(word_in(&body, (0, 3)), None);
        assert_eq!(word_in(&body, (0, 7)), None);
    }

    #[test]
    fn the_caret_is_as_tall_as_its_letters_whatever_the_line() {
        let mut s = Session::with_new();
        let mut tall = |lines: f64| {
            s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
            s.execute("insert.textBox", &json!({"rect": [40, 40, 400, 40], "text": "kiln"})).unwrap();
            s.execute("format.size", &json!({"size": 32})).unwrap();
            s.execute("format.lineSpacing", &json!({"lines": lines})).unwrap();
            let st = s.doc().unwrap();
            let id = st.selection.shapes.first().copied().or_else(|| st.current_slide().unwrap().shapes.last().map(|s| s.id)).unwrap();
            s.execute("text.edit", &json!({"id": id, "end": true})).unwrap();
            let st = s.doc().unwrap();
            let t = st.selection.text.as_ref().unwrap();
            let (layout, _) = words(st, t).unwrap();
            let (_, top, bottom) = caret(&layout, t.caret, false).unwrap();
            bottom - top
        };
        // Another test may load a face between the two, and the letters come from it from then on: measured again.
        let same = (0..4).any(|_| {
            let one = tall(1.);
            assert!((32.0..45.0).contains(&one), "{one}");
            (tall(2.) - one).abs() < 0.01
        });
        assert!(same);
    }

    #[test]
    fn a_joined_cell_has_room_for_its_words() {
        let mut s = Session::with_new();
        let id = s.execute("insert.table", &json!({"rows": 3, "cols": 2, "rect": [100, 100, 400, 90]})).unwrap()["id"].as_u64().unwrap() as u32;
        s.execute("table.merge", &json!({"id": id, "from": [0, 0], "to": [1, 0]})).unwrap();
        s.execute("text.set", &json!({"id": id, "cell": [0, 0], "text": "a\nb\nc\nd\ne\nf"})).unwrap();
        let st = s.doc().unwrap();
        let ShapeKind::Table(t) = &st.shape(ShapeId(id)).unwrap().kind else { panic!() };
        let heights = table_drawn_heights(&st.doc, &st.selection, t);
        assert!(heights[0] + heights[1] > 120. && heights[0] < 40. && heights[2] < 40., "{heights:?}");
    }

    #[test]
    fn words_under_a_picture_or_a_filled_box_are_hidden() {
        let mut s = Session::with_new();
        let mut put = |kind: &str| s.execute("shape.insert", &json!({"preset": kind, "rect": [100, 100, 200, 100]})).unwrap()["id"].as_u64().unwrap() as u32;
        let (under, _over) = (put("rect"), put("rect"));
        let st = s.doc().unwrap();
        assert!(hidden(st, ShapeId(under), Point::new(150., 150.)) && !hidden(st, ShapeId(under), Point::new(50., 150.)));
        s.execute("shape.fill", &json!({"none": true})).unwrap();
        assert!(!hidden(s.doc().unwrap(), ShapeId(under), Point::new(150., 150.)));
    }

    #[test]
    fn the_caret_of_a_cell_is_in_the_cell() {
        let mut s = Session::with_new();
        let id = s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [100, 100, 400, 80]})).unwrap()["id"].as_u64().unwrap() as u32;
        s.execute("text.set", &json!({"id": id, "cell": [1, 1], "text": "hello"})).unwrap();
        s.execute("text.edit", &json!({"id": id, "cell": [1, 1]})).unwrap();
        let st = s.doc().unwrap();
        let t = st.selection.text.clone().unwrap();
        let (layout, by) = words(st, &t).unwrap();
        let (x, top, _) = layout.caret(pos(t.caret)).unwrap();
        let at = by * Point::new(x, top);
        assert!(at.x > 300. && at.x < 500. && at.y > 130. && at.y < 200., "{at:?}");
        assert_eq!(hit(&(layout, by), at), (0, 5));
    }
}
