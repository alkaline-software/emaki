//! Ink on a document's pages (docs/ink.md): the Draw page's host. A drawing is a picture to the engine, with its ink kept beside it (`wordcraft_doc::drawn::Other`), so it is anchored, moved, turned, wrapped and undone as any picture is. The window draws the ink itself, over the page; the picture is for what else shows the document, and is made when it is wanted (`finished`).

use std::collections::HashMap;
use std::sync::Mutex;

use wordcraft_doc::drawn::Other;
use wordcraft_doc::graphic::{Embedded, EmbeddedRef};
use wordcraft_doc::para::{Anchor, Float, Wrap, OBJ};
use wordcraft_doc::{Document, InlineObject, Path as At, StoryRef};
use wordcraft_layout::Placed;

use super::*;
use crate::ink::{self, inkml, Change, Did, Drawing, Frame, Id, Ink, InkHost, Place, Sheet};

const WPI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingInk";
/// What the ink's parts are called, before their number.
const PART: &str = "word/ink/ink";

/// Each drawing read, by its part: read again only where its object is another size.
#[derive(Default)]
pub(super) struct Inks {
    read: HashMap<usize, (Drawing, wordcraft_geom::Rect)>,
    /// Where each drawing given last is.
    at: HashMap<Id, Pos>,
}

/// A number for an object, by its place in the document: one drawn beside it does not change it.
fn number(pos: &Pos) -> Id {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (format!("{:?}", pos.story), &pos.path.0, pos.off).hash(&mut h);
    h.finish().max(1)
}

fn part_of<'a>(doc: &'a Document, o: &InlineObject) -> Option<&'a Arc<Vec<u8>>> {
    let other = o.other().filter(|o| o.is_ink())?;
    doc.passthrough.get(&other.graphic.refs.iter().find(|r| !r.external)?.target)
}

fn put_part(doc: &mut Document, text: String) -> Arc<Embedded> {
    let n = (1..).find(|n| !doc.passthrough.contains_key(&format!("{PART}{n}.xml"))).unwrap_or(1);
    let name = format!("{PART}{n}.xml");
    let known = crate::parts::take::KEPT;
    let mut list = doc.passthrough.get(known).map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
    list.push_str(&format!("P\t{name}\t{}\n", ink::part::INK_TYPE));
    doc.passthrough.insert(known.into(), Arc::new(list.into_bytes()));
    doc.passthrough.insert(name.clone(), Arc::new(text.into_bytes()));
    let xml = format!("<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"><a:graphicData uri=\"{WPI}\"><w14:contentPart bwMode=\"auto\" r:id=\"rIdInk\"><w14:nvContentPartPr><w14:cNvContentPartPr/></w14:nvContentPartPr><w14:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1\" cy=\"1\"/></w14:xfrm></w14:contentPart></a:graphicData></a:graphic>");
    Arc::new(Embedded { xml, refs: vec![EmbeddedRef { id: "rIdInk".into(), kind: ink::part::INK_REL.into(), target: name, external: false }] })
}

/// The object for a drawing: as it was beside its ink where it was there, else in front of the words. Its picture has a name and is made later.
fn object(doc: &mut Document, d: &Drawing, was: Option<&InlineObject>) -> InlineObject {
    let text = inkml::write(d);
    let (f, shows) = (d.frame(), d.inked());
    let (cx, cy) = inkml::extent(&f);
    let (w, h) = (cx as f32 / 12700., cy as f32 / 12700.);
    let media = {
        use std::hash::{Hash as _, Hasher as _};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (&text, cx, cy).hash(&mut hash);
        format!("ink-{:016x}.png", hash.finish())
    };
    let new = put_part(doc, text);
    // What its markup says beside its part stays.
    let graphic = match was.and_then(InlineObject::other).map(|o| &o.graphic) {
        Some(old) if old.refs.len() == 1 => Arc::new(Embedded { xml: old.xml.clone(), refs: vec![EmbeddedRef { target: new.refs[0].target.clone(), ..old.refs[0].clone() }] }),
        _ => new,
    };
    let over = [f.x0 - shows.x0, f.y0 - shows.y0, shows.x1 - f.x1, shows.y1 - f.y1].map(|v| v.max(0.) as f32);
    let other = Other { requires: "wpi".into(), space: WPI.into(), graphic, over, whole: None };
    let (alt, mut float) = match was {
        Some(InlineObject::Image { alt, float, .. }) => (alt.clone(), float.clone()),
        _ => (String::new(), Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, dist: 9., ..Default::default() }),
    };
    (float.effect, float.other, float.kept) = (over.map(|v| v + 1.5), Some(Arc::new(other)), None);
    InlineObject::Image { media, w, h, alt, float, crop: [0.; 4], ole: None }
}

/// The pictures made, by name: a draft, a save and an export of one state ask for the same.
static MADE: Mutex<Vec<(String, Arc<Vec<u8>>)>> = Mutex::new(Vec::new());

/// The ink whose picture is not in the document yet: its picture's name, its part and its size.
fn wanted(doc: &Document) -> Vec<(String, Arc<Vec<u8>>, (f32, f32))> {
    let mut out: Vec<(String, Arc<Vec<u8>>, (f32, f32))> = Vec::new();
    if !doc.passthrough.keys().any(|k| k.starts_with(PART)) {
        return out;
    }
    doc.objects_in_reading_order_at(&mut |p, n| {
        if let Some(o @ InlineObject::Image { media, w, h, .. }) = p.objects.get(n) {
            if o.is_ink() && media.starts_with("ink-") && !doc.media.contains_key(media) && !out.iter().any(|w| w.0 == *media) {
                out.extend(part_of(doc, o).map(|part| (media.clone(), part.clone(), (*w, *h))));
            }
        }
        true
    });
    out
}

fn picture(name: &str, part: &[u8], (w, h): (f32, f32)) -> Option<Arc<Vec<u8>>> {
    if let Some(had) = MADE.lock().ok()?.iter().find(|m| m.0 == name) {
        return Some(had.1.clone());
    }
    let d = inkml::open(std::str::from_utf8(part).ok()?, Some(Frame::new(0., 0., w.into(), h.into())), 1, 0)?;
    let made = Arc::new(ink::part::written(&d)?.picture);
    let mut all = MADE.lock().ok()?;
    if all.len() > 64 {
        all.drain(..32);
    }
    all.push((name.into(), made.clone()));
    Some(made)
}

/// The document with a picture for every drawing: what is written, printed and shown small is this.
pub(super) fn finished(mut doc: Document) -> Document {
    for (name, part, size) in wanted(&doc) {
        if let Some(made) = picture(&name, &part, size) {
            doc.media.insert(name, made);
        }
    }
    doc
}

/// The line of a page nearest a height: its paragraph, and a place in it that is on that page.
fn nearest(layout: &DocLayout, page: usize, y: f32, doc: &Document) -> Option<Pos> {
    let page = layout.pages.get(page)?;
    let lines = page.items.iter().filter_map(|i| match i {
        Placed::Lines { story: StoryRef::Body, path, para, l0, l1, y, .. } => {
            let last = para.lines.get(l1.checked_sub(1)?)?;
            let foot = y + last.top + last.height - para.lines.get(*l0)?.top;
            Some((path, para, *l0, *l1, *y, foot))
        }
        _ => None,
    });
    // One of the text's own before one in a table.
    let away = |(path, .., top, foot): &(&At, _, usize, usize, f32, f32)| (path.depth() > 0, if y < *top { top - y } else { (y - foot).max(0.) });
    let (path, para, _, l1, ..) = lines.min_by(|a, b| { let (a, b) = (away(a), away(b)); a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)) })?;
    let own = doc.para(StoryRef::Body, path)?;
    let off = match para.lines.get(l1) {
        // It goes on on the next page: before its last line here.
        Some(_) => para.lines.get(l1 - 1).and_then(|l| para.clusters.get(l.c0)).map_or(0, |c| c.start),
        None => own.len(),
    };
    Some(Pos { story: StoryRef::Body, path: path.clone(), off })
}

fn object_mut<'a>(doc: &'a mut Document, pos: &Pos) -> Option<&'a mut InlineObject> {
    let p = doc.para_mut(pos.story, &pos.path).ok()?;
    p.touch();
    let n = p.object_offsets().into_iter().position(|o| o == pos.off)?;
    p.objects.get_mut(n)
}

/// A drawing put on its page: anchored in the paragraph nearest its top, by that paragraph's own place, so it goes where the words go.
fn put(s: &mut Session, d: &Drawing) -> Option<Pos> {
    let (page, f) = (d.place as usize, d.frame());
    let at = nearest(&s.layout(), page, f.y0 as f32, &s.doc)?;
    let made = object(&mut s.doc, d, None);
    s.doc.insert_object(&at, made, &Default::default()).ok()?;
    s.touch();
    let there = |s: &mut Session| s.layout().object(&at, page).filter(|o| o.page == page).map(|o| o.rect);
    let place = |s: &mut Session, dx: f32, dy: f32| {
        if let Some(InlineObject::Image { float, .. }) = object_mut(&mut s.doc, &at) {
            (float.x, float.y) = (float.x + dx, float.y + dy);
        }
        s.touch();
    };
    if there(s).is_none() {
        // Its paragraph begins on another page.
        if let Some(InlineObject::Image { float, .. }) = object_mut(&mut s.doc, &at) {
            (float.h_rel, float.v_rel) = (Anchor::Page, Anchor::Page);
        }
        s.touch();
    }
    let r = there(s)?;
    place(s, f.x0 as f32 - r.x, f.y0 as f32 - r.y);
    Some(at)
}

/// The parts of ink no object has any more, taken out of the document as it is now: a step back has its own.
fn swept(doc: &mut Document) {
    let mut used = std::collections::HashSet::new();
    doc.objects_in_reading_order_at(&mut |p, n| {
        if let Some(o) = p.objects.get(n).and_then(InlineObject::other) {
            used.extend(o.graphic.refs.iter().map(|r| r.target.clone()));
            used.extend(o.whole.iter().flat_map(|w| &w.0.refs).map(|r| r.target.clone()));
        }
        true
    });
    let gone: Vec<String> = doc.passthrough.keys().filter(|k| k.starts_with(PART) && !used.contains(*k)).cloned().collect();
    if gone.is_empty() {
        return;
    }
    gone.iter().for_each(|k| drop(doc.passthrough.remove(k)));
    let known = crate::parts::take::KEPT;
    if let Some(list) = doc.passthrough.get(known).map(|l| String::from_utf8_lossy(l).into_owned()) {
        let left: String = list.lines().filter(|l| !gone.iter().any(|g| l.split('\t').nth(1) == Some(g.as_str()))).map(|l| format!("{l}\n")).collect();
        doc.passthrough.insert(known.into(), Arc::new(left.into_bytes()));
    }
}

/// All the changes of a step made to a session, and where a drawing that was put is.
fn step(s: &mut Session, all: &[Change], at: &HashMap<Id, Pos>) -> Option<Pos> {
    // Those that are there keep their places while the rest go from the last on.
    for change in all {
        if let Change::Set(d) = change {
            let Some(pos) = at.get(&d.id) else { continue };
            let Some(was) = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned() else { continue };
            let rect = s.layout().object(pos, d.place as usize).map(|o| o.rect);
            let mut made = object(&mut s.doc, d, Some(&was));
            if let (Some(r), InlineObject::Image { float, .. }) = (rect, &mut made) {
                let f = d.frame();
                (float.x, float.y) = (float.x + f.x0 as f32 - r.x, float.y + f.y0 as f32 - r.y);
                (float.h_align, float.v_align) = (None, None);
            }
            if let Some(o) = object_mut(&mut s.doc, pos) {
                *o = made;
            }
        }
    }
    let mut gone: Vec<&Pos> = all.iter().filter_map(|c| match c { Change::Drop(_, id) => at.get(id), _ => None }).collect();
    gone.sort_by(|a, b| (&b.path, b.off).cmp(&(&a.path, a.off)));
    for pos in gone {
        if let Ok(p) = s.doc.para_mut(pos.story, &pos.path) {
            let _ = p.delete(pos.off, pos.off + OBJ.len_utf8());
            p.touch();
        }
    }
    s.touch();
    let put = all.iter().filter_map(|c| match c { Change::Put(d) => put(s, d), _ => None }).last();
    swept(&mut s.doc);
    s.clamp_selection();
    put
}

impl WordPane {
    pub(super) fn has_ink(&self) -> bool {
        self.session.doc.passthrough.keys().any(|k| k.starts_with("word/ink/"))
    }

    /// Whether ink is drawn over the pages: Review's Hide Ink puts it away.
    pub(super) fn turn_ink(&mut self, cx: &mut Context<Self>) {
        self.ink_hidden = !self.ink_hidden;
        ink::hand::put_down(self, cx);
        cx.notify();
    }

    /// The pictures of what was drawn, made while the hand rests, for the small pages and for what is copied.
    fn finish_ink(&mut self, cx: &mut Context<Self>) {
        self.inking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let Ok(doc) = this.update(cx, |this, _| this.session.doc.clone()) else { return };
            let made = cx.background_executor().spawn(async move { wanted(&doc).into_iter().filter_map(|(name, part, size)| Some((name.clone(), picture(&name, &part, size)?))).collect::<Vec<_>>() }).await;
            let _ = this.update(cx, |this, cx| {
                if !made.is_empty() {
                    this.session.doc.media.extend(made);
                    this.side.stale();
                    cx.notify();
                }
            });
        }));
    }

    fn sheets_in(&self, places: &[Bounds<Pixels>], room: Bounds<Pixels>, layout: &DocLayout) -> Vec<Sheet> {
        places.iter().enumerate().filter(|(ix, b)| *ix < layout.pages.len() && b.intersects(&room)).map(|(ix, b)| Sheet { place: ix as Place, corner: b.origin, scale: self.zoom_on(layout, ix), room: b.intersect(&room) }).collect()
    }
}

impl InkHost for WordPane {
    fn ink(&self) -> &Ink {
        &self.ink
    }

    fn ink_mut(&mut self) -> &mut Ink {
        &mut self.ink
    }

    fn ink_sheets(&self) -> Vec<Sheet> {
        let laid = self.laid.borrow();
        // A sheet's strips are no pages to draw on, as Word has it.
        let Some(layout) = laid.as_ref().filter(|_| !self.as_sheet() && !self.ink_hidden) else { return Vec::new() };
        let mut out = self.sheets_in(&self.places.borrow(), self.scroll.bounds(), layout);
        if let Some(split) = &self.split {
            out.extend(self.sheets_in(&split.places.borrow(), split.scroll.bounds(), layout));
        }
        out
    }

    fn ink_drawings(&self, place: Place) -> Vec<Drawing> {
        let laid = self.laid.borrow();
        let Some((layout, page)) = laid.as_ref().and_then(|l| Some((l, l.pages.get(place as usize)?))) else { return Vec::new() };
        let _ = layout;
        let doc = &self.session.doc;
        if !doc.passthrough.keys().any(|k| k.starts_with("word/ink/")) {
            return Vec::new();
        }
        let mut inks = self.inks.borrow_mut();
        let mut out = Vec::new();
        for item in page.header.iter().chain(&page.footer).chain(&page.items) {
            let Placed::Object { rect, story, path, off, .. } = item else { continue };
            let pos = Pos { story: *story, path: path.clone(), off: *off };
            let Some(o) = doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).filter(|o| o.is_ink()) else { continue };
            let Some(part) = part_of(doc, o) else { continue };
            let id = number(&pos);
            let key = Arc::as_ptr(part) as usize;
            let near = |a: &wordcraft_geom::Rect| (a.x - rect.x).abs() < 0.05 && (a.y - rect.y).abs() < 0.05 && (a.w - rect.w).abs() < 0.05 && (a.h - rect.h).abs() < 0.05;
            if !inks.read.get(&key).is_some_and(|(_, r)| near(r)) {
                let frame = Frame::new(rect.x.into(), rect.y.into(), (rect.x + rect.w).into(), (rect.y + rect.h).into());
                let Some(d) = std::str::from_utf8(part).ok().and_then(|t| inkml::open(t, Some(frame), id, place)) else { continue };
                inks.read.insert(key, (d, *rect));
            }
            let Some((d, _)) = inks.read.get(&key) else { continue };
            // One turned is drawn by the page, as the picture it is.
            let mut d = d.clone();
            (d.id, d.place) = (id, place);
            out.push(d);
            inks.at.insert(id, pos);
        }
        out
    }

    fn ink_step(&mut self, did: Did, all: Vec<Change>, _: &mut Window, cx: &mut Context<Self>) -> Id {
        self.settle_composing();
        self.session.close_typing();
        self.session.checkpoint(match did { Did::Drew => "Ink", Did::Erased => "Eraser", _ => "Move Ink" });
        let at = std::mem::take(&mut self.inks.borrow_mut().at);
        let keep = self.session.doc.clone();
        let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(&mut self.session, &all, &at)));
        let Ok(put) = put else {
            self.session.doc = keep;
            self.session.touch();
            return 0;
        };
        // The very strokes that were given are what is there: read again they would be others to the hand that holds them.
        let layout = self.session.layout();
        let id = put.as_ref().map_or(0, number);
        for change in &all {
            let (d, pos) = match change {
                Change::Put(d) => (d, put.as_ref()),
                Change::Set(d) => (d, at.get(&d.id)),
                _ => continue,
            };
            let Some(pos) = pos else { continue };
            let there = layout.object(pos, d.place as usize).map(|o| o.rect).zip(self.session.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).and_then(|o| part_of(&self.session.doc, o)).map(|p| Arc::as_ptr(p) as usize));
            if let Some((rect, key)) = there {
                self.inks.borrow_mut().read.insert(key, (d.clone(), rect));
            }
        }
        self.session.dirty = true;
        self.finish_ink(cx);
        self.after_with(View::Stays, cx);
        id
    }

    /// One turned, or under the words, is a picture of the page's.
    fn ink_shows(&self, _: Place, id: Id) -> bool {
        let inks = self.inks.borrow();
        let o = inks.at.get(&id).and_then(|pos| self.session.doc.para_at(pos)?.object_at(pos.off));
        o.and_then(|o| o.frame()).is_some_and(|(_, _, f)| f.wrap == Wrap::BehindText || !f.spin().is_identity())
    }

    fn ink_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.hold_pen(None, cx);
        if !self.session.sel.is_collapsed() {
            self.session.sel = wordcraft_engine::Selection::caret(self.session.sel.focus.clone());
            self.after_with(View::Stays, cx);
        }
    }

    fn ink_said(&mut self, words: SharedString, cx: &mut Context<Self>) {
        cx.emit(WordEvent::Said(words.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::own;
    use super::{finished, nearest, number, object, part_of, step};
    use crate::ink::{inkml, Brush, Change, Dot, Drawing, Effect, Frame, Kind, Stroke};
    use wordcraft_doc::{Document, InlineObject};

    fn stroke(kind: Kind, from: [f64; 2], to: [f64; 2]) -> Stroke {
        let dots = (0..=20).map(|i| { let k = f64::from(i) / 20.; Dot::new([from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k + (k * 9.).sin() * 6.], 0.5) }).collect();
        Stroke::new(Arc::new(Brush::new(kind, 0xC00000, 1.5, Effect::None)), dots)
    }

    /// Every drawing of a document, on the pages it is on.
    fn all(s: &mut wordcraft_engine::Session) -> Vec<(wordcraft_doc::Pos, Drawing)> {
        let layout = s.layout();
        let mut out = Vec::new();
        for (ix, page) in layout.pages.iter().enumerate() {
            for item in &page.items {
                if let wordcraft_layout::Placed::Object { rect, story, path, off, .. } = item {
                    let pos = wordcraft_doc::Pos { story: *story, path: path.clone(), off: *off };
                    let Some(o) = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).filter(|o| o.is_ink()) else { continue };
                    let text = String::from_utf8(part_of(&s.doc, o).unwrap().to_vec()).unwrap();
                    out.push((pos.clone(), inkml::open(&text, Some(Frame::new(rect.x.into(), rect.y.into(), (rect.x + rect.w).into(), (rect.y + rect.h).into())), number(&pos), ix as u64).unwrap()));
                }
            }
        }
        out
    }

    fn near(a: Frame, b: Frame) {
        assert!([a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1].iter().all(|d| d.abs() < 0.1), "{a:?} {b:?}");
    }

    /// Drawn on two pages it stands where it was drawn, is in the file as Word's ink with its picture, and is read from it at the same place; more drawn into it, half rubbed out and taken away it is the same.
    #[test]
    fn ink_is_put_where_it_is_drawn_and_kept() {
        let mut s = own::session(Document::from_text(&"A line of the text.\n".repeat(60)));
        let one = Drawing::new(0, vec![stroke(Kind::Pen, [120., 200.], [300., 260.])]);
        let two = Drawing::new(1, vec![stroke(Kind::Highlighter, [90., 400.], [350., 400.])]);
        for d in [&one, &two] {
            assert!(step(&mut s, &[Change::Put(d.clone())], &Default::default()).is_some());
        }
        let got = all(&mut s);
        assert_eq!(got.iter().map(|g| g.1.place).collect::<Vec<_>>(), [0, 1]);
        near(got[0].1.frame(), one.frame());
        near(got[1].1.frame(), two.frame());
        // Another stroke in the first, and the second gone.
        let mut more = got[0].1.clone();
        more.strokes.push(stroke(Kind::Pen, [80., 150.], [200., 170.]));
        let at = got.iter().map(|(p, d)| (d.id, p.clone())).collect();
        step(&mut s, &[Change::Set(more.clone()), Change::Drop(1, got[1].1.id)], &at);
        let got = all(&mut s);
        assert_eq!((got.len(), got[0].1.strokes.len()), (1, 2));
        near(got[0].1.frame(), more.frame());
        assert_eq!(s.doc.passthrough.keys().filter(|k| k.starts_with("word/ink/")).count(), 1);
        step(&mut s, &[Change::Put(two)], &Default::default());
        let doc = finished(s.doc.clone());
        assert_eq!(doc.media.len(), 2);
        let bytes = wordcraft_docx::write(&doc).unwrap();
        crate::office_faces::leave("ink here", "docx", &bytes);
        let xml = { use std::io::Read as _; let mut t = String::new(); zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut t).unwrap(); t };
        assert_eq!((crate::ink::part::held(&xml).len(), xml.matches("<mc:Fallback>").count()), (2, 2));
        let mut back = own::session(wordcraft_docx::read(&bytes).unwrap());
        let again = all(&mut back);
        assert_eq!(again.len(), 2);
        near(again[0].1.frame(), more.frame());
        assert!(again[0].1.strokes.len() == 2 && again[1].1.strokes[0].brush.kind() == Kind::Highlighter);
        assert_eq!(back.doc.media.len(), 2);
        // Nobody touched it: letter for letter.
        let twice = wordcraft_docx::write(&back.doc).unwrap();
        let parts = |b: &[u8]| { let mut z = zip::ZipArchive::new(std::io::Cursor::new(b.to_vec())).unwrap(); (0..z.len()).filter_map(|i| { use std::io::Read as _; let mut f = z.by_index(i).unwrap(); let n = f.name().to_string(); n.starts_with("word/ink/").then(|| { let mut t = String::new(); f.read_to_string(&mut t).unwrap(); t }) }).collect::<std::collections::BTreeSet<_>>() };
        assert_eq!(parts(&twice), parts(&bytes));
    }

    /// Files with ink that Office takes in are read with all of it, and one drawing changed leaves the rest as they were.
    #[test]
    fn a_file_with_ink_keeps_it() {
        let Ok(bytes) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/ink/page.docx")) else { panic!("the file with ink") };
        let mut s = own::session(wordcraft_docx::read(&bytes).unwrap());
        let got = all(&mut s);
        assert_eq!(got.len(), 7);
        let out = wordcraft_docx::write(&s.doc).unwrap();
        assert_eq!(all(&mut own::session(wordcraft_docx::read(&out).unwrap())).len(), 7);
        let at = got.iter().map(|(p, d)| (d.id, p.clone())).collect();
        let mut d = got[2].1.clone();
        d.strokes.push(stroke(Kind::Pen, [100., 100.], [200., 100.]));
        step(&mut s, &[Change::Set(d.clone())], &at);
        let mut back = own::session(wordcraft_docx::read(&wordcraft_docx::write(&finished(s.doc.clone())).unwrap()).unwrap());
        let now = all(&mut back);
        assert_eq!(now.len(), 7);
        near(now[2].1.frame(), d.frame());
        near(now[3].1.frame(), got[3].1.frame());
    }

    #[test]
    fn a_page_in_a_long_paragraph_has_a_place_for_it() {
        let mut s = own::session(Document::from_text(&"word ".repeat(2500)));
        let layout = s.layout();
        assert!(layout.pages.len() > 2);
        let at = nearest(&layout, 1, 300., &s.doc).unwrap();
        assert!(at.off > 0);
        let d = Drawing::new(1, vec![stroke(Kind::Pen, [100., 300.], [200., 300.])]);
        step(&mut s, &[Change::Put(d.clone())], &Default::default());
        let got = all(&mut s);
        assert_eq!(got[0].1.place, 1);
        near(got[0].1.frame(), d.frame());
        assert!(matches!(object(&mut s.doc, &d, None), InlineObject::Image { .. }));
    }
}
