//! The Draw page on a slide (`ink.rs`): the slide is its page, and each drawing on it an object of the slide with its ink in a part beside it, as PowerPoint has it.
//!
//! While the page is open the slide in the middle is drawn without its ink, and the ink is over it, where the hand can change it (`bare_of_ink`). The slides at the left, the show and the file have it in its place among the other shapes, as the picture every such object has.

use std::collections::HashMap;

use deckcraft_engine::ToolKind;
use deckcraft_model::text::AutoFit;
use deckcraft_model::{Line, MediaId, Slide};

use super::*;
use crate::ink::part::{self, Named, Written, INK_REL, INK_TYPE, PICTURE_REL};
use crate::ink::{inkml, Change, Did, Drawing, Frame, Ink, InkHost, Place, Sheet};

/// How many drawings are remembered as they were read, those an undo may bring back among them.
const KEPT: usize = 600;

/// What tells a drawing as it was read: its shape, the picture it shows, and its box.
type Told = (ShapeId, MediaId, [u64; 4]);

/// The drawings read of the slides, by what tells each, and the slide drawn without them.
#[derive(Default)]
pub(super) struct Inks {
    pub(super) ink: Ink,
    read: RefCell<HashMap<Told, Option<Drawing>>>,
    /// The ink the file has on a slide, by its shapes there: read once for as long as the file is the one it was.
    filed: RefCell<HashMap<SlideId, Rc<HashMap<ShapeId, keep::Inked>>>>,
    /// The slide showing, whether it is without its ink and which shapes it is without, and the one drawn for it so.
    bare: Option<(Arc<Slide>, (bool, Vec<ShapeId>), Arc<Slide>)>,
    /// Review's Hide Ink: no ink is drawn, in the window or in a show. The file has it as before.
    pub(super) hidden: bool,
    /// Each slide drawn without its ink, by the slide it was made of.
    less: RefCell<HashMap<SlideId, (Arc<Slide>, Arc<Slide>)>>,
}

impl Inks {
    /// The file is another, or was written again.
    pub(super) fn forget(&mut self) {
        self.read.borrow_mut().clear();
        self.filed.borrow_mut().clear();
        self.less.borrow_mut().clear();
        self.bare = None;
    }
}

fn told(s: &Shape) -> Option<Told> {
    let media = match &s.kind {
        ShapeKind::Opaque { xml, preview: Some(p), .. } if xml.contains("contentPart") => *p,
        ShapeKind::Picture { fill } => fill.media,
        _ => return None,
    };
    let x = s.xfrm?;
    Some((s.id, media, [x.x, x.y, x.w, x.h].map(f64::to_bits)))
}

/// The box of a shape's picture as a frame of the ink's.
fn frame_of(x: &deckcraft_engine::geom::Xfrm) -> Frame {
    Frame::new(x.x, x.y, x.x + x.w, x.y + x.h)
}

/// Where a box within another stands once that other is somewhere else: a drawing's points in the picture of its ink.
pub(super) fn within(own: Frame, was: Frame, now: Frame) -> Frame {
    let one = |v: f64, a: f64, long: f64, b: f64, to: f64| if long.abs() < 1e-9 { b + (v - a) } else { b + (v - a) / long * to };
    let x = |v| one(v, was.x0, was.wide(), now.x0, now.wide());
    let y = |v| one(v, was.y0, was.tall(), now.y0, now.tall());
    Frame::new(x(own.x0), y(own.y0), x(own.x1), y(own.y1))
}

/// Where the picture in an object's markup stands: its fallback's box.
pub(super) fn picture_box(xml: &str) -> Option<Frame> {
    let tail = xml.split("<mc:Fallback").nth(1)?;
    let of = |tag: &str, name: &str| tail.split(tag).nth(1)?.split('>').next()?.split(&format!("{name}=\"")).nth(1)?.split('"').next()?.parse::<f64>().ok().map(|v| v / 12700.);
    let (x, y, w, h) = (of("<a:off", "x")?, of("<a:off", "y")?, of("<a:ext ", "cx")?, of("<a:ext ", "cy")?);
    Some(Frame::new(x, y, x + w, y + h))
}

/// The ink of a shape, read from its markup and the part that names.
fn opened(place: Place, id: ShapeId, stands: Frame, xml: &str, ink: &dyn Fn(&str) -> Option<String>) -> Option<Drawing> {
    let held = part::held(xml).into_iter().next()?;
    let own = picture_box(xml).map_or(held.frame, |was| within(held.frame, was, stands));
    inkml::open(&ink(&held.ink)?, Some(own), u64::from(id.0), place)
}

/// The number of a file of the deck's in a name of ours (`studio:<number>:<kind>`).
fn numbered(name: &str) -> Option<MediaId> {
    Some(MediaId(name.strip_prefix("studio:")?.split_once(':')?.0.parse().ok()?))
}

/// The object's markup with its two parts named by their numbers in the deck.
fn tied(xml: String, ink: MediaId, picture: MediaId) -> String {
    let Some(held) = part::held(&xml).into_iter().next() else { return xml };
    let mut out = xml.replace(&format!("\"{}\"", held.ink), &format!("\"studio:{}:{INK_REL}\"", ink.0));
    if let Some(p) = held.picture {
        out = out.replace(&format!("\"{p}\""), &format!("\"studio:{}:{PICTURE_REL}\"", picture.0));
    }
    out
}

/// A shape for a drawing: in the place of the one it was, whose markup is `was`, or a new one.
fn shape_of(deck: &mut Presentation, id: ShapeId, name: &str, w: &Written, was: Option<(&str, Shape)>) -> Shape {
    let ink = deck.add_media("ink1.xml", INK_TYPE, w.inkml.clone().into_bytes());
    let picture = deck.add_media("image1.png", "image/png", w.picture.clone());
    let again = was.as_ref().and_then(|(xml, _)| part::refitted(xml, part::held(xml).first()?.frame, w));
    let xml = tied(again.unwrap_or_else(|| part::slide(w, Named { id: id.0, name, ink: "rIdInk", picture: "rIdPicture" })), ink, picture);
    let at = deckcraft_engine::geom::Xfrm::new(w.shows.x0, w.shows.y0, w.shows.wide(), w.shows.tall());
    let kind = ShapeKind::Opaque { xml, preview: Some(picture), label: "Ink".into() };
    match was {
        Some((_, shape)) => Shape { xfrm: Some(at), kind, ..shape },
        None => Shape { id, name: name.into(), xfrm: Some(at), kind, ..Default::default() },
    }
}

/// A shape of the deck's own, for ink that is one.
fn drawn(deck: &mut Presentation, s: &crate::ink::shape::Shaped) -> Shape {
    use crate::ink::shape::Shape as Of;
    let id = ShapeId(deck.alloc_id());
    let (flip_h, flip_v) = s.flips();
    let lined = matches!(s.shape, Of::Line | Of::Arrow);
    let mut x = deckcraft_engine::geom::Xfrm::new(s.frame.x0, s.frame.y0, s.frame.wide(), s.frame.tall());
    (x.rot, x.flip_h, x.flip_v) = if lined { (0., flip_h, flip_v) } else { (s.turn, false, false) };
    let mut line = Line::solid(deckcraft_model::ColorRef::rgb(rgb_of(s.brush.color)), s.brush.wide);
    if s.shape == Of::Arrow {
        line.tail = Some(deckcraft_model::style::LineEnd { kind: "triangle".into(), w: "med".into(), len: "med".into() });
    }
    let preset = if s.shape == Of::Arrow { "straightConnector1" } else { s.shape.preset() };
    let adj = if s.shape == Of::Triangle { vec![s.apex * 100_000.] } else { Vec::new() };
    Shape {
        id,
        name: format!("{} {}", if lined { "Straight Connector" } else { "Shape" }, id.0),
        xfrm: Some(x),
        geom: deckcraft_model::Geom::Preset { name: preset.into(), adj },
        kind: if lined { ShapeKind::Connector { start: None, end: None } } else { ShapeKind::Shape },
        fill: (!lined).then_some(Fill::None),
        line: Some(line),
        ..Default::default()
    }
}

fn rgb_of(c: u32) -> deckcraft_color::Rgba {
    deckcraft_color::Rgba::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// What was done with a pen, put into the slide as one step. The number of the drawing that was put.
pub(super) fn step(s: &mut Session, place: Place, all: Vec<Change>, own: &dyn Fn(ShapeId) -> Option<String>) -> u64 {
    let mut put = 0;
    let mut boxes: Vec<ShapeId> = Vec::new();
    let _ = s.edit(|deck, sel| {
        let Some(at) = deck.slides.iter().position(|x| u64::from(x.id.0) == place) else { return Ok(()) };
        for change in all {
            match change {
                Change::Put(d) => {
                    let Some(w) = part::written(&d) else { continue };
                    let id = ShapeId(deck.alloc_id());
                    let n = deck.slides[at].shapes.iter().filter(|x| matches!(&x.kind, ShapeKind::Opaque { label, .. } if label == "Ink") || x.name.starts_with("Ink ")).count() + 1;
                    let shape = shape_of(deck, id, &format!("Ink {n}"), &w, None);
                    Arc::make_mut(&mut deck.slides[at]).shapes.push(shape);
                    put = u64::from(id.0);
                }
                Change::Set(d) => {
                    let (id, Some(w)) = (ShapeId(d.id as u32), part::written(&d)) else { continue };
                    let Some(shape) = deck.slides[at].shape(id).cloned() else { continue };
                    let xml = match &shape.kind {
                        ShapeKind::Opaque { xml, .. } => Some(xml.clone()),
                        _ => own(id),
                    };
                    let name = shape.name.clone();
                    let new = shape_of(deck, id, &name, &w, xml.as_deref().map(|x| (x, shape.clone())));
                    if let Some(slot) = Arc::make_mut(&mut deck.slides[at]).shape_mut(id) {
                        *slot = new;
                    }
                }
                Change::Drop(_, id) => {
                    let id = ShapeId(id as u32);
                    let slide = Arc::make_mut(&mut deck.slides[at]);
                    slide.shapes.retain(|x| x.id != id);
                    slide.animations.retain(|a| a.shape != id);
                }
                Change::Shape(_, found) => {
                    let shape = drawn(deck, &found);
                    Arc::make_mut(&mut deck.slides[at]).shapes.push(shape);
                }
                Change::Words(_, w) => {
                    let id = ShapeId(deck.alloc_id());
                    let mut body = deckcraft_model::TextBody::from_text(&w.text);
                    (body.body.wrap, body.body.autofit) = (Some(false), Some(AutoFit::Shape));
                    for r in body.paragraphs.iter_mut().flat_map(|p| &mut p.runs) {
                        (r.props.size, r.props.fill) = (Some(w.size.round().clamp(8., 400.)), Some(Fill::solid(deckcraft_model::ColorRef::rgb(rgb_of(w.color)))));
                    }
                    // Its letters stand where the ink did: the box is wider by its own margins.
                    let x = deckcraft_engine::geom::Xfrm::new(w.frame.x0 - 7.2, w.frame.y0 - 3.6, w.frame.wide() + 14.4, w.frame.tall() + 7.2);
                    Arc::make_mut(&mut deck.slides[at]).shapes.push(Shape { id, name: format!("TextBox {}", id.0), xfrm: Some(x), text_box: true, text: Some(body), ..Default::default() });
                    boxes.push(id);
                }
            }
        }
        (sel.shapes, sel.text, sel.cells) = (Vec::new(), None, None);
        Ok(())
    });
    for id in boxes {
        let _ = deckcraft_engine::cmd::text::fit_text_box(s, id);
    }
    put
}

impl DeckPane {
    /// Every drawing on a slide, the lowest first, each read once.
    fn inks_on(&self, slide: &Slide) -> Vec<Drawing> {
        let place = u64::from(slide.id.0);
        let mut out = Vec::new();
        for s in &slide.shapes {
            let Some(key) = told(s) else { continue };
            if let Some(kept) = self.inks.read.borrow().get(&key) {
                out.extend(kept.clone());
                continue;
            }
            let stands = frame_of(&s.xfrm.unwrap_or_default());
            let read = match &s.kind {
                ShapeKind::Opaque { xml, .. } => {
                    let deck = self.deck();
                    opened(place, s.id, stands, xml, &|name| String::from_utf8(deck?.media(numbered(name)?)?.data.as_ref().clone()).ok())
                }
                _ => self.filed(slide.id).get(&s.id).and_then(|i| opened(place, s.id, stands, &i.xml, &|_| Some(i.ink.clone()))),
            };
            let mut all = self.inks.read.borrow_mut();
            if all.len() > KEPT {
                all.clear();
            }
            all.insert(key, read.clone());
            drop(all);
            out.extend(read);
        }
        out
    }

    /// The ink the file has on a slide.
    fn filed(&self, slide: SlideId) -> Rc<HashMap<ShapeId, keep::Inked>> {
        if let Some(all) = self.inks.filed.borrow().get(&slide) {
            return all.clone();
        }
        let all = Rc::new(match &self.kept {
            Kept::File(b) if !self.mastering() => b.inks(&self.born, slide),
            _ => HashMap::new(),
        });
        self.inks.filed.borrow_mut().insert(slide, all.clone());
        all
    }

    pub(super) fn has_ink(&self) -> bool {
        self.deck().is_some_and(|d| d.slides.iter().any(|s| s.shapes.iter().any(|x| self.is_ink_of(s.id, x))))
    }

    pub(super) fn turn_ink(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.inks.hidden = !self.inks.hidden;
        self.inks.bare = None;
        crate::ink::hand::put_down(self, cx);
        cx.notify();
    }

    /// A deck as it is drawn: without its ink while that is hidden.
    pub(super) fn drawn(&self, deck: Arc<Presentation>) -> Arc<Presentation> {
        if !self.inks.hidden || self.mastering() {
            return deck;
        }
        let mut less = self.inks.less.borrow_mut();
        let slides: Vec<Arc<Slide>> = deck
            .slides
            .iter()
            .map(|s| {
                if let Some((_, own)) = less.get(&s.id).filter(|(was, _)| Arc::ptr_eq(was, s)) {
                    return own.clone();
                }
                let own = if s.shapes.iter().any(|x| self.is_ink_of(s.id, x)) {
                    let mut own = (**s).clone();
                    own.shapes.retain(|x| !self.is_ink_of(s.id, x));
                    Arc::new(own)
                } else {
                    s.clone()
                };
                less.insert(s.id, (s.clone(), own.clone()));
                own
            })
            .collect();
        if slides.iter().zip(&deck.slides).all(|(a, b)| Arc::ptr_eq(a, b)) {
            return deck.clone();
        }
        Arc::new(Presentation { slides, ..(*deck).clone() })
    }

    fn is_ink_of(&self, slide: SlideId, s: &Shape) -> bool {
        match &s.kind {
            ShapeKind::Opaque { xml, .. } => xml.contains("contentPart"),
            ShapeKind::Picture { .. } => self.filed(slide).contains_key(&s.id),
            _ => false,
        }
    }

    /// Whether a shape is ink.
    pub(super) fn is_ink(&self, s: &Shape) -> bool {
        self.slide_now().is_some_and(|slide| self.is_ink_of(slide.id, s))
    }

    /// The deck the slide in the middle is drawn from while the Draw page is open, or while a view stands in the place of a shape: the ink and the view are over it.
    pub(super) fn bare_deck(&mut self, cx: &App) -> Option<Arc<Presentation>> {
        let drawing = self.pages.on == tools::Tab::Draw;
        let stood = self.stood_for(cx);
        if !drawing && stood.is_empty() {
            self.inks.bare = None;
            return None;
        }
        let deck = self.deck()?.clone();
        let at = self.slide();
        let slide = deck.slides.get(at)?.clone();
        let bare = match self.inks.bare.take() {
            Some((was, less, bare)) if Arc::ptr_eq(&was, &slide) && less == (drawing, stood.clone()) => bare,
            kept => {
                let mut ink: Vec<ShapeId> = if drawing { self.inks_on(&slide).iter().map(|d| ShapeId(d.id as u32)).collect() } else { Vec::new() };
                ink.extend(&stood);
                let mut own = (*slide).clone();
                own.shapes.retain(|s| !ink.contains(&s.id));
                // A stroke more leaves the slide under it the one it was, with its picture.
                match kept {
                    Some((_, _, bare)) if *bare == own => bare,
                    _ if ink.is_empty() => slide.clone(),
                    _ => Arc::new(own),
                }
            }
        };
        self.inks.bare = Some((slide.clone(), (drawing, stood), bare.clone()));
        if Arc::ptr_eq(&bare, &slide) {
            return None;
        }
        let mut out = (*deck).clone();
        out.slides[at] = bare;
        Some(Arc::new(out))
    }

    /// Whether the ink is to be over the slide: while it is drawn on, and after until its picture has the ink.
    pub(super) fn inking(&self) -> bool {
        !self.inks.hidden && (self.pages.on == tools::Tab::Draw || self.inks.bare.is_some() && !self.inks_shown())
    }

    fn inks_shown(&self) -> bool {
        let Some(slide) = self.slide_now() else { return true };
        let place = u64::from(slide.id.0);
        self.inks_on(slide).iter().all(|d| self.ink_shows(place, d.id))
    }

    /// The tool put down where its page is left.
    pub(super) fn ink_sync(&mut self, cx: &mut Context<Self>) {
        // A pen taken up shows what it draws, and what is not seen is not chosen.
        if self.inks.hidden {
            if self.inks.ink.tool().is_some() {
                self.inks.hidden = false;
            } else if self.state().is_some_and(|st| st.selection.shapes.iter().any(|id| st.shape(*id).is_some_and(|s| self.is_ink(s)))) {
                self.run("edit.deselect", json!({}), cx);
            }
        }
        if self.inks.ink.tool().is_some() && (self.pages.on != tools::Tab::Draw || self.way != view::Way::Slide) {
            crate::ink::hand::put_down(self, cx);
        }
    }
}

impl InkHost for DeckPane {
    fn ink(&self) -> &Ink {
        &self.inks.ink
    }

    fn ink_mut(&mut self) -> &mut Ink {
        &mut self.inks.ink
    }

    fn ink_sheets(&self) -> Vec<Sheet> {
        let Some(slide) = self.slide_now() else { return Vec::new() };
        let (left, top, scale) = self.stands();
        let (w, h) = self.slide_size();
        let stage = self.stage_at.get();
        let corner = stage.origin + self.stage_scroll.offset() + point(px(left), px(top));
        let room = Bounds::new(corner, size(px(w * scale), px(h * scale))).intersect(&stage);
        vec![Sheet { place: u64::from(slide.id.0), corner, scale, room }]
    }

    fn ink_drawings(&self, place: Place) -> Vec<Drawing> {
        if self.inks.hidden {
            return Vec::new();
        }
        self.deck().and_then(|d| d.slides.iter().find(|s| u64::from(s.id.0) == place)).map(|s| self.inks_on(s)).unwrap_or_default()
    }

    fn ink_step(&mut self, did: Did, all: Vec<Change>, _: &mut Window, cx: &mut Context<Self>) -> u64 {
        let Some(place) = self.slide_now().map(|s| u64::from(s.id.0)) else { return 0 };
        let label = match did {
            Did::Drew => "Ink",
            Did::Erased => "Eraser",
            Did::Moved => "Move",
            Did::Deleted => "Delete",
            Did::Shaped => "Ink to Shape",
            Did::Worded => "Ink to Text",
        };
        // What is put is known already as it would be read.
        let given: Vec<Drawing> = all.iter().filter_map(|c| if let Change::Put(d) | Change::Set(d) = c { Some(d.clone()) } else { None }).collect();
        let slide = SlideId(place as u32);
        let owns: HashMap<ShapeId, String> = self.filed(slide).iter().map(|(id, i)| (*id, i.xml.clone())).collect();
        let mut put = 0;
        self.as_one(label, |s| {
            put = step(s, place, all, &|id| owns.get(&id).cloned());
            true
        }, cx);
        if let Some(slide) = self.slide_now().cloned() {
            let mut read = self.inks.read.borrow_mut();
            for mut d in given {
                if d.id == 0 {
                    d.id = put;
                }
                if let Some(key) = slide.shape(ShapeId(d.id as u32)).and_then(told) {
                    read.insert(key, Some(d));
                }
            }
        }
        put
    }

    fn ink_shows(&self, place: Place, id: u64) -> bool {
        let (slide, shape) = (SlideId(place as u32), ShapeId(id as u32));
        let Some(now) = self.deck().and_then(|d| d.slide(slide)?.shape(shape)) else { return false };
        self.shots.on_stage(slide).and_then(|s| s.of.shape(shape)).is_some_and(|was| told(was) == told(now))
    }

    fn ink_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        self.session.set_tool(ToolKind::Select);
        self.run("edit.deselect", json!({}), cx);
        self.take_side(Side::Stage, window, cx);
    }

    fn ink_said(&mut self, words: SharedString, cx: &mut Context<Self>) {
        cx.emit(DeckEvent::Done(words.to_string()));
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::ink::{Brush, Dot, Effect, Kind, Stroke};
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    pub(crate) fn line(kind: Kind, color: u32, mm: f64, way: &[(f64, f64)]) -> Stroke {
        Stroke::new(Arc::new(Brush::new(kind, color, mm, Effect::default())), way.iter().map(|p| Dot::new([p.0, p.1], 0.5)).collect())
    }

    fn first(d: &Presentation, slide: usize) -> &Shape {
        d.slides[slide].shapes.last().unwrap()
    }

    #[test]
    fn what_was_just_drawn_is_on_the_slide() {
        let mut s = Session::with_new();
        let place = u64::from(s.doc().unwrap().doc.slides[0].id.0);
        let seen = |s: &Session| deckcraft_render::render_slide(&s.doc().unwrap().doc, 0, &deckcraft_render::RenderOpts::default()).pixels;
        let bare = seen(&s);
        step(&mut s, place, vec![Change::Put(Drawing::new(place, vec![line(Kind::Pen, 0xFF0000, 4., &[(100., 100.), (300., 300.)])]))], &|_| None);
        let now = seen(&s);
        assert!(now.chunks(4).any(|p| p[0] > 200 && p[1] < 60 && p[2] < 60) && now != bare);
        // What is of other programs, too.
        assert!(super::super::puts::put_object(&mut s, "a.txt", b"words".to_vec()));
        assert!(seen(&s) != now);
    }

    #[test]
    fn ink_goes_into_the_file_and_is_kept_there() {
        let mut s = Session::with_new();
        let bytes = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
        let read = deckcraft_pptx::import(&bytes).unwrap();
        let base = keep::Base::of(Arc::new(bytes), &read).unwrap();
        s = Session::new();
        s.add_document(DocState::new(read, None, "x".into()));
        let place = u64::from(s.doc().unwrap().doc.slides[0].id.0);
        let strokes = vec![line(Kind::Highlighter, 0xFFFF00, 6., &[(100., 100.), (300., 104.)]), line(Kind::Pen, 0xFF0000, 1., &[(120., 140.), (160., 180.), (260., 150.)])];
        let id = step(&mut s, place, vec![Change::Put(Drawing::new(place, strokes.clone()))], &|_| None);
        assert!(id > 0);
        let deck = s.doc().unwrap().doc.clone();
        let (out, next) = base.write(&deck, &Default::default(), "pptx").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        let again = keep::Base::of(Arc::new(out.clone()), &back).unwrap();
        let slide = back.slides[0].id;
        let inks = again.inks(&Default::default(), slide);
        let shape = first(&back, 0);
        let drawing = |inks: &HashMap<ShapeId, keep::Inked>, shape: &Shape| {
            let i = &inks[&shape.id];
            opened(1, shape.id, frame_of(&shape.xfrm.unwrap()), &i.xml, &|_| Some(i.ink.clone())).unwrap()
        };
        let d = drawing(&inks, shape);
        let near = |a: Frame, b: Frame| (a.x0 - b.x0).abs() + (a.y0 - b.y0).abs() + (a.x1 - b.x1).abs() + (a.y1 - b.y1).abs() < 0.5;
        assert_eq!(d.strokes.len(), 2);
        assert!(near(d.frame(), Drawing::new(0, strokes).frame()), "{:?}", d.frame());
        assert_eq!((d.strokes[0].brush.kind(), d.strokes[1].brush.color), (Kind::Highlighter, 0xFF0000));

        // Untouched, the file is the same; carried and made larger as a shape, its ink goes with its picture.
        assert!(again.write(&back, &Default::default(), "pptx").unwrap().0 == out);
        let mut s = Session::new();
        s.add_document(DocState::new(back.clone(), None, "x".into()));
        let moved = |s: &mut Session, base: &keep::Base| {
            let id = first(&s.doc().unwrap().doc, 0).id;
            s.edit(|deck, _| {
                let x = Arc::make_mut(&mut deck.slides[0]).shape_mut(id).unwrap().xfrm.as_mut().unwrap();
                (x.x, x.y, x.w, x.h) = (x.x + 50., x.y - 20., x.w * 2., x.h * 2.);
                Ok(())
            })
            .unwrap();
            let (out, _) = base.write(&s.doc().unwrap().doc, &Default::default(), "pptx").unwrap();
            let back = deckcraft_pptx::import(&out).unwrap();
            let base = keep::Base::of(Arc::new(out), &back).unwrap();
            let shape = first(&back, 0).clone();
            let i = &base.inks(&Default::default(), back.slides[0].id)[&shape.id];
            // The ink's own box says where it is, whatever its picture does.
            (crate::ink::part::held(&i.xml)[0].frame, shape.xfrm.unwrap(), drawing(&base.inks(&Default::default(), back.slides[0].id), &shape).frame())
        };
        for (s, base) in [(&mut s, &again), (&mut Session::new(), &next)] {
            if s.doc().is_err() {
                s.add_document(DocState::new((*deck).clone(), None, "x".into()));
            }
            let (own, picture, points) = moved(s, base);
            assert!(near(own, points), "{own:?} {points:?}");
            assert!((own.wide() - d.frame().wide() * 2.).abs() < 0.5 && own.x0 > picture.x && own.x1 < picture.x + picture.w, "{own:?} {picture:?}");
        }

        // One stroke rubbed out of the file's: the object is the one it was, with a new part.
        let mut s = Session::new();
        s.add_document(DocState::new(back.clone(), None, "x".into()));
        let mut less = d.clone();
        less.strokes.remove(0);
        less.place = u64::from(slide.0);
        step(&mut s, u64::from(slide.0), vec![Change::Set(less)], &|id| Some(inks[&id].xml.clone()));
        let (out, _) = again.write(&s.doc().unwrap().doc, &Default::default(), "pptx").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        let after = keep::Base::of(Arc::new(out), &back).unwrap();
        assert_eq!(back.slides[0].shapes.len(), deck.slides[0].shapes.len());
        let left = drawing(&after.inks(&Default::default(), slide), first(&back, 0));
        assert_eq!((left.strokes.len(), left.strokes[0].brush.color), (1, 0xFF0000));
    }
}
