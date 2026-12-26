//! What Word, Excel and PowerPoint share, on a slide (`parts`, `docs/parts.md`): icons, equations, diagrams, 3D models, a picture's background taken out, the thesaurus and the accessibility check.
//!
//! A thing is a shape the engine knows none of: its own markup, with the files that names among the deck's, and a picture of it (`ShapeKind::Opaque`). One the file has is something the engine does read, as a picture or as a group, and what it is is told by its markup there (`Base::own`): it stays as it is until it is changed, and then a new one stands in its place.

use std::collections::HashMap;

use deckcraft_model::{MediaId, Slide};

use super::tools::{Here, Tab};
use super::*;
use crate::parts::access::{self, AccessPane, AccessPaneEvent};
use crate::parts::cutout::{self, Cutout, CutoutEvent, CutoutView};
use crate::parts::diagram::{self, Diagram, DiagramCard, DiagramPicked, Gallery, Picture, Source, TextPane, TextPaneEvent};
use crate::parts::equation::{self, Equation, EquationEvent, EquationView};
use crate::parts::icons::{self, IconsCard, IconsPicked};
use crate::parts::model3d::{self, Model, ModelEvent, ModelView};
use crate::parts::spell::Speller;
use crate::parts::translate::Translator;
use crate::parts::thesaurus::{self, ThesaurusCard, ThesaurusPicked};
use crate::parts::{self, take, Frame, Home, Piece, Theme};
use crate::ribbon::{named, Hue, Set};

#[derive(Clone)]
pub(super) enum Thing {
    Icon(String),
    Equation(Equation),
    Diagram(Diagram),
    Model(Model),
}

/// What tells a thing as it was read: its shape, and the picture of one made here.
type Told = (ShapeId, Option<MediaId>);

/// The parts' own views, and the things of the deck as they were read.
pub(super) struct Things {
    pub icons: Entity<IconsCard>,
    pub equation: Entity<EquationView>,
    writes: Rc<Cell<equation::Now>>,
    pub card: Entity<DiagramCard>,
    pub pane: Entity<TextPane>,
    pub cutout: Entity<CutoutView>,
    pub model: Entity<ModelView>,
    pub words: Entity<ThesaurusCard>,
    pub spell: Speller<super::proof::Told>,
    pub turn: Translator<super::proof::Stood>,
    pub access: Entity<AccessPane>,
    read: RefCell<HashMap<Told, Option<Thing>>>,
    /// The equation written in, the picture being cut out, each by its shape.
    writing: Option<ShapeId>,
    /// The one written in is new, and nothing of it is in the file yet.
    fresh: Option<ShapeId>,
    cutting: Option<ShapeId>,
    /// The words that become a diagram, once its layout is chosen.
    turns: Option<ShapeId>,
    /// The thing the views were last shown, and what the page of tools says of it, which is made with no window.
    shown: Option<Told>,
    here: Cell<(usize, bool)>,
    cut: Cell<(bool, bool)>,
}

fn told(s: &Shape) -> Told {
    (s.id, if let ShapeKind::Opaque { preview, .. } = &s.kind { *preview } else { None })
}

/// Reads what a shape is by its markup and the parts that names.
fn read(xml: &str, part: &dyn Fn(&str) -> Option<parts::Part>, bytes: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Thing> {
    if xml.contains("drawingml/2006/diagram") {
        return diagram_of(xml, part).map(Thing::Diagram);
    }
    if xml.contains("model3d") {
        return Model::read(xml, bytes).map(Thing::Model);
    }
    if xml.contains("svgBlip") {
        return String::from_utf8(bytes(&icons::svg_of(xml)?)?).ok().map(Thing::Icon);
    }
    if xml.contains("a14:m") || xml.contains("oMath") {
        return match &equation::in_shape(xml)[..] {
            [one] => Some(Thing::Equation(one.clone())),
            _ => None,
        };
    }
    None
}

/// What names the definitions of a diagram's layout, its style and its colors, by the way each is named in the frame.
const DEFINED: [(&str, &str); 3] = [("lo", "/diagramLayout"), ("qs", "/diagramQuickStyle"), ("cs", "/diagramColors")];

/// The studio's own definitions of a diagram set out, colored and styled as this one: none of them Office's.
fn own_parts(d: &Diagram, theme: &Theme) -> Vec<parts::Part> {
    let mut own = Diagram::new(d.layout());
    own.set_colors(d.colors());
    own.set_style(d.style());
    let frame = Frame { home: Home::Slide, id: 2, name: String::new(), alt: String::new(), at: (0., 0.), size: (100., 100.) };
    own.piece(&frame, theme).map(|p| p.parts).unwrap_or_default()
}

/// A diagram for a slide, without the studio's definitions. PowerPoint lays a diagram out by the definition in the file and never by the drawing beside it, and has the real one of each by the name the data gives; it writes them in when it saves. What Office wrote stays.
fn thin(d: &Diagram, frame: &Frame, theme: &Theme) -> Option<parts::Piece> {
    let mut piece = d.piece(frame, theme)?;
    if d.known() {
        // Those of a file with none were lent in the plain theme's colors.
        let own = [own_parts(d, theme), own_parts(d, &Theme::default())].concat();
        for (what, end) in DEFINED {
            let Some(at) = piece.parts.iter().position(|p| p.rel.ends_with(end) && own.iter().any(|o| o.rel == p.rel && o.bytes == p.bytes)) else { continue };
            let gone = piece.parts.remove(at);
            piece.xml = piece.xml.replace(&format!("\"{}\"", gone.id), &format!("\"rIdOwn-{what}\""));
        }
    }
    Some(piece)
}

/// The diagram of a frame, a definition it names and has none of being the studio's.
fn diagram_of(xml: &str, part: &dyn Fn(&str) -> Option<parts::Part>) -> Option<Diagram> {
    let missing: Vec<(&str, &str)> = DEFINED
        .iter()
        .filter_map(|(what, end)| {
            let at = xml.find(&format!(":{what}=\""))? + what.len() + 3;
            let id = xml[at..].split('"').next()?;
            part(id).is_none().then_some((id, *end))
        })
        .collect();
    let read = |own: &[parts::Part]| {
        Diagram::read(Source::of(xml, &|id| {
            let lent = || Some(parts::Part { id: id.into(), ..own.iter().find(|p| missing.iter().any(|(m, end)| *m == id && p.rel.ends_with(end)))?.clone() });
            part(id).or_else(lent)
        })?)
    };
    if missing.is_empty() {
        return read(&[]);
    }
    // Which layout it is, is in its data.
    let theme = Theme::default();
    let first = read(&own_parts(&Diagram::new(&diagram::LAYOUTS[0]), &theme))?;
    read(&own_parts(&first, &theme))
}

/// What a shape of a deck is: by the markup it has here, or by the file's.
fn found(deck: &Presentation, own: Option<(&keep::Base, &keep::Born, SlideId)>, s: &Shape) -> Option<Thing> {
    if let ShapeKind::Opaque { xml, .. } = &s.kind {
        let media = |n: u32| deck.media(MediaId(n)).map(|m| (m.name.clone(), m.data.clone()));
        let bytes = |rel: &str| media(rel.strip_prefix("studio:")?.split_once(':')?.0.parse().ok()?).map(|m| m.1.as_ref().clone());
        return read(xml, &|rel| take::slide_part(rel, &media), &bytes);
    }
    let (base, born, slide) = own?;
    let own = base.own(born, slide, s.id)?;
    read(&own.xml, &|rel| own.part(rel), &|rel| own.bytes(rel))
}

/// The equations of a deck just read, each a thing with its picture: the engine reads one as the letters in it, in a row.
pub(super) fn equations(deck: &mut Presentation, base: &mut keep::Base) {
    let born = keep::Born::new();
    for n in 0..deck.slides.len() {
        let slide = deck.slides[n].clone();
        if !base.has_math(slide.id) {
            continue;
        }
        let mut now = (*slide).clone();
        for at in 0..now.shapes.len() {
            let s = &now.shapes[at];
            let (ShapeKind::Shape, Some(x), None) = (&s.kind, s.xfrm, &s.ph) else {
                continue;
            };
            let Some(own) = base.own(&born, slide.id, s.id) else {
                continue;
            };
            let Some(Thing::Equation(e)) = read(&own.xml, &|_| None, &|_| None) else {
                continue;
            };
            let theme = theme_of(deck, Some(&slide));
            let frame = Frame { home: Home::Slide, id: s.id.0, name: s.name.clone(), alt: s.descr.clone(), at: (x.x as f32, x.y as f32), size: (x.w as f32, x.h as f32) };
            let (Some(piece), Some(kept)) = (e.piece(&frame, &theme), own.piece()) else {
                continue;
            };
            let xml = take::slide(&kept, &mut |name, kind, bytes| deck.add_media(name, kind, bytes).0);
            let preview = deck.add_media("preview.png", "image/png", piece.picture.to_vec());
            let s = &mut now.shapes[at];
            (s.text, s.kind) = (None, ShapeKind::Opaque { xml, preview: Some(preview), label: "TextBox".into() });
        }
        if now != *slide {
            let now = Arc::new(now);
            base.restand(&now);
            deck.slides[n] = now;
        }
    }
}

/// A graphic whose colors are the theme's by name, and where it is.
pub(super) type Themed = (SlideId, ShapeId, String);

/// What is a picture of the theme's colors drawn again in those it has now: a graphic (`themed_icons`), whose file is made anew, and an equation, of which the file has the letters alone.
pub(super) fn redrawn(deck: &mut Presentation, graphics: &[Themed]) {
    for (slide, id, svg) in graphics {
        let Some(n) = deck.slide_index(*slide) else { continue };
        let own = deck.slides[n].clone();
        let (theme, Some(old)) = (theme_of(deck, Some(&own)), own.shape(*id).cloned()) else { continue };
        let (Some(svg), Some(x)) = (icons::rethemed(svg, &theme), old.xfrm) else { continue };
        let frame = Frame { home: Home::Slide, id: id.0, name: old.name.clone(), alt: old.descr.clone(), at: (x.x as f32, x.y as f32), size: (x.w as f32, x.h as f32) };
        let Some(piece) = icons::piece_of(&svg, &frame) else { continue };
        let new = shaped(deck, &piece, "Graphic", &frame, Some(old));
        if let Some(slot) = deck.slides.get_mut(n).and_then(|s| Arc::make_mut(s).shape_mut(*id)) {
            *slot = new;
        }
    }
    for n in 0..deck.slides.len() {
        let slide = deck.slides[n].clone();
        let math = |s: &Shape| matches!(&s.kind, ShapeKind::Opaque { xml, .. } if xml.contains("oMath"));
        if !slide.shapes.iter().any(math) {
            continue;
        }
        let theme = theme_of(deck, Some(&slide));
        let mut now = (*slide).clone();
        for s in now.shapes.iter_mut().filter(|s| math(s)) {
            let (Some(Thing::Equation(e)), Some(x)) = (found(deck, None, s), s.xfrm) else { continue };
            let frame = Frame { home: Home::Slide, id: s.id.0, name: s.name.clone(), alt: s.descr.clone(), at: (x.x as f32, x.y as f32), size: (x.w as f32, x.h as f32) };
            let Some(piece) = e.piece(&frame, &theme) else { continue };
            let picture = deck.add_media("preview.png", "image/png", piece.picture.to_vec());
            if let ShapeKind::Opaque { preview, .. } = &mut s.kind {
                *preview = Some(picture);
            }
        }
        deck.slides[n] = Arc::new(now);
    }
}

/// Something of the parts as a shape of the deck, in the place of the one it was, or new.
fn shaped(deck: &mut Presentation, piece: &Piece, label: &str, frame: &Frame, was: Option<Shape>) -> Shape {
    let xml = take::slide(piece, &mut |name, kind, bytes| deck.add_media(name, kind, bytes).0);
    let preview = deck.add_media("preview.png", "image/png", piece.picture.to_vec());
    let old = was.unwrap_or_default();
    // Turned as it was; what it is made of has no other look of its own.
    let x = deckcraft_engine::geom::Xfrm { rot: old.xfrm.map_or(0., |x| x.rot), ..deckcraft_engine::geom::Xfrm::new(f64::from(frame.at.0), f64::from(frame.at.1), f64::from(piece.size.0), f64::from(piece.size.1)) };
    Shape { id: ShapeId(frame.id), name: frame.name.clone(), xfrm: Some(x), kind: ShapeKind::Opaque { xml, preview: Some(preview), label: label.into() }, descr: frame.alt.clone(), click: old.click, hover: old.hover, hidden: old.hidden, ..Default::default() }
}

impl Thing {
    fn label(&self) -> &'static str {
        match self {
            Thing::Icon(_) => "Graphic",
            Thing::Equation(_) => "TextBox",
            Thing::Diagram(_) => "Diagram",
            Thing::Model(_) => "3D Model",
        }
    }

    fn piece(&self, frame: &Frame, theme: &Theme) -> Option<Piece> {
        match self {
            Thing::Icon(svg) => icons::piece_of(svg, frame),
            Thing::Equation(e) => e.piece(frame, theme),
            Thing::Diagram(d) => thin(d, frame, theme),
            Thing::Model(m) => m.piece(frame),
        }
    }
}

/// A thing put on the slide showing, or in the place of a shape of it. The number of its shape.
pub(super) fn put(s: &mut Session, thing: &Thing, theme: &Theme, at: (f32, f32), size: (f32, f32), was: Option<ShapeId>) -> Option<ShapeId> {
    let mut out = None;
    s.edit(|deck, sel| {
        let old = was.and_then(|id| deck.slides.get(sel.slide)?.shape(id).cloned());
        let id = old.as_ref().map_or_else(|| ShapeId(deck.alloc_id()), |s| s.id);
        let name = old.as_ref().map(|s| s.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} {}", thing.label(), id.0));
        let alt = match thing {
            Thing::Equation(e) => e.said(),
            _ => old.as_ref().map(|s| s.descr.clone()).unwrap_or_default(),
        };
        let frame = Frame { home: Home::Slide, id: id.0, name, alt, at, size };
        let Some(piece) = thing.piece(&frame, theme) else { return Ok(()) };
        let shape = shaped(deck, &piece, thing.label(), &frame, old);
        let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Ok(()) };
        match slide.shape_mut(id) {
            Some(slot) => *slot = shape,
            None => slide.shapes.push(shape),
        }
        (sel.shapes, sel.text, sel.cells) = (vec![id], None, None);
        out = Some(id);
        Ok(())
    })
    .ok()?;
    out
}

/// A piece made of the engine's own shapes, read as a file of it would be: what a diagram becomes.
fn shapes_of(piece: Piece, theme: &Theme, size: (f32, f32)) -> Option<Presentation> {
    deckcraft_pptx::import(&parts::sample::deck(theme, size, &[vec![piece]])).ok()
}

/// The deck's twelve colors and two faces, as the parts take them.
pub(super) fn theme_of(deck: &Presentation, slide: Option<&Slide>) -> Theme {
    let Some(master) = slide.and_then(|s| deck.layout(s.layout)).map(|(m, _)| m).or(deck.first_master()) else { return Theme::default() };
    let mut colors = Theme::default().colors;
    for (to, c) in colors.iter_mut().zip(&master.theme.colors.colors) {
        *to = u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
    }
    // What the letters are and what they stand on, as the master has the four: on a dark one they are changed over.
    use deckcraft_color::SchemeSlot::{Bg1, Lt1, Tx1};
    if master.map_slot(Bg1) != Lt1 && master.map_slot(Tx1) == Lt1 {
        colors.swap(0, 1);
        colors.swap(2, 3);
    }
    let own = Theme::default();
    let face = |f: &str, was: String| if f.is_empty() { was } else { f.to_string() };
    Theme { colors, heads: face(&master.theme.fonts.major.latin, own.heads), words: face(&master.theme.fonts.minor.latin, own.words) }
}

impl Things {
    pub(super) fn new(window: &mut Window, cx: &mut Context<DeckPane>, subs: &mut Vec<Subscription>) -> Self {
        let icons = cx.new(|cx| IconsCard::new(window, cx));
        let equation = cx.new(|cx| EquationView::new(window, cx));
        let card = cx.new(|cx| DiagramCard::new(window, cx));
        let pane = cx.new(|cx| TextPane::new(window, cx));
        let cutout = cx.new(|cx| CutoutView::new(window, cx));
        let model = cx.new(|cx| ModelView::new(window, cx));
        let words = cx.new(|cx| ThesaurusCard::new(window, cx));
        let access = cx.new(|cx| AccessPane::new(window, cx));
        subs.extend([
            cx.observe(&icons, |_, _, cx| cx.notify()),
            cx.observe(&equation, |_, _, cx| cx.notify()),
            cx.observe(&card, |_, _, cx| cx.notify()),
            cx.observe(&pane, |_, _, cx| cx.notify()),
            cx.observe(&cutout, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&words, |_, _, cx| cx.notify()),
            cx.observe(&access, |_, _, cx| cx.notify()),
            cx.subscribe(&icons, |this, _, e: &IconsPicked, cx| this.icons_put(e, cx)),
            cx.subscribe_in(&equation, window, |this, _, e: &EquationEvent, _, cx| match e {
                EquationEvent::Changed => cx.notify(),
                EquationEvent::Done(e) => this.equation_done(e.clone(), cx),
            }),
            cx.subscribe(&card, |this, _, e: &DiagramPicked, cx| this.diagram_picked(e, cx)),
            cx.subscribe(&pane, |this, _, e: &TextPaneEvent, cx| match e {
                TextPaneEvent::Changed(d) => this.diagram_is(d.clone(), cx),
                TextPaneEvent::Picture(at) => this.ask_diagram_picture(*at, cx),
                _ => cx.notify(),
            }),
            cx.subscribe(&cutout, |this, _, e: &CutoutEvent, cx| match e {
                CutoutEvent::Changed => cx.notify(),
                CutoutEvent::Done(c) => this.cut_done(c, cx),
                CutoutEvent::Said(words) => cx.emit(DeckEvent::Said(words.to_string())),
            }),
            cx.subscribe(&model, |this, _, ModelEvent::Turned(m): &ModelEvent, cx| {
                // Its middle stays where it was.
                let Some((id, x)) = this.thing_box() else { return };
                let size = m.size();
                let at = ((x.x + x.w / 2.) as f32 - size.0 / 2., (x.y + x.h / 2.) as f32 - size.1 / 2.);
                this.thing_is(Thing::Model(m.clone()), at, size, Some(id), "3D Model", cx);
            }),
            cx.subscribe(&words, |this, _, e: &ThesaurusPicked, cx| this.word_instead(&e.word, cx)),
            cx.subscribe_in(&access, window, |this, _, e: &AccessPaneEvent, window, cx| {
                if let AccessPaneEvent::Go(at) = e {
                    this.go_to_thing(at, window, cx);
                }
                cx.notify();
            }),
        ]);
        let writes = equation.read(cx).now();
        Things { icons, equation, writes, card, pane, cutout, model, words, spell: Speller::new(window, cx), turn: Translator::new(window, cx), access, read: Default::default(), fresh: None,
            writing: None, cutting: None, turns: None, shown: None, here: Cell::new((0, false)), cut: Cell::new((true, false)) }
    }

    pub(super) fn forget(&mut self) {
        self.read.borrow_mut().clear();
        (self.shown, self.writing, self.cutting) = (None, None, None);
    }
}

impl DeckPane {
    // -- what is there ----------------------------------------------------------------

    /// What a shape of the slide showing is, of the things the parts know.
    pub(super) fn thing_of(&self, s: &Shape) -> Option<Thing> {
        if !matches!(s.kind, ShapeKind::Opaque { .. } | ShapeKind::Picture { .. } | ShapeKind::Group { .. } | ShapeKind::Shape) {
            return None;
        }
        // A shape with words of its own is a shape: an equation's box has none the engine reads.
        if matches!(s.kind, ShapeKind::Shape) && s.text.as_ref().is_some_and(|t| !t.is_empty()) {
            return None;
        }
        let key = told(s);
        if let Some(known) = self.things.read.borrow().get(&key) {
            return known.clone();
        }
        let own = match &self.kept {
                Kept::File(b) if !self.mastering() => self.slide_now().map(|slide| (&**b, &self.born, slide.id)),
                _ => None,
            };
        let found = self.deck().and_then(|deck| found(deck, own, s));
        self.things.read.borrow_mut().insert(key, found.clone());
        found
    }

    /// What a copy of a shape is, where the file has it as more than the engine read: its own markup, with the files it names given to `add`.
    pub(super) fn adopted(&self, s: &Shape, add: &mut dyn FnMut(&str, &str, Vec<u8>) -> u32) -> Option<ShapeKind> {
        if matches!(s.kind, ShapeKind::Opaque { .. }) {
            return None;
        }
        let (thing, ink) = (self.thing_of(s), self.is_ink(s));
        if thing.is_none() && !ink {
            return None;
        }
        let Kept::File(b) = &self.kept else {
            return None;
        };
        let piece = b.own(&self.born, self.slide_now()?.id, s.id)?.piece()?;
        let preview = match (&s.kind, thing) {
            (ShapeKind::Picture { fill }, _) => fill.media,
            (_, Some(Thing::Diagram(d))) => {
                let x = s.xfrm?;
                let frame = Frame { home: Home::Slide, id: s.id.0, name: s.name.clone(), alt: String::new(), at: (0., 0.), size: (x.w as f32, x.h as f32) };
                MediaId(add("preview.png", "image/png", d.piece(&frame, &self.theme_now())?.picture.to_vec()))
            }
            _ => return None,
        };
        Some(ShapeKind::Opaque { xml: take::slide(&piece, add), preview: Some(preview), label: if ink { "Ink".into() } else { s.name.clone() } })
    }

    pub(super) fn thing_now(&self) -> Option<Thing> {
        self.thing_of(self.thing_shape()?)
    }

    fn thing_box(&self) -> Option<(ShapeId, deckcraft_engine::geom::Xfrm)> {
        let (st, shape) = (self.state()?, self.thing_shape()?);
        Some((shape.id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape)))
    }

    /// The graphics of the deck that have colors of the theme's by name, as the file or the deck has them.
    pub(super) fn themed_icons(&self) -> Vec<Themed> {
        let Some(deck) = self.deck() else { return Vec::new() };
        let mut out = Vec::new();
        for slide in &deck.slides {
            let own = if let Kept::File(b) = &self.kept { Some((b, &self.born, slide.id)) } else { None };
            // Those in a group stay as they are: a graphic there is the group's to draw.
            for s in slide.shapes.iter().filter(|s| matches!(s.kind, ShapeKind::Opaque { .. } | ShapeKind::Picture { .. })) {
                if let Some(Thing::Icon(svg)) = found(deck, own.map(|(b, born, id)| (&**b, born, id)), s).filter(|t| matches!(t, Thing::Icon(svg) if svg.contains("MsftOfcThm_"))) {
                    out.push((slide.id, s.id, svg));
                }
            }
        }
        out
    }

    fn theme_now(&self) -> Theme {
        self.deck().map(|d| theme_of(d, self.slide_now())).unwrap_or_default()
    }

    /// Which page of tools a thing has.
    pub(super) fn thing_here(&self) -> Option<Here> {
        Some(match self.thing_now()? {
            Thing::Icon(_) => Here::Graphic,
            Thing::Equation(_) => Here::Equation,
            Thing::Diagram(_) => Here::Diagram,
            Thing::Model(_) => Here::Model,
        })
    }

    /// The shapes a view stands in the place of, which the slide in the middle is drawn without.
    pub(super) fn stood_for(&self, cx: &App) -> Vec<ShapeId> {
        let mut out = Vec::new();
        out.extend(self.things.writing.filter(|_| self.things.equation.read(cx).is_out()));
        out.extend(self.things.cutting.filter(|_| self.things.cutout.read(cx).is_out()));
        if let (Some(Thing::Model(_)), Some(s)) = (self.thing_now(), self.thing_shape()) {
            out.push(s.id);
        }
        out
    }

    /// A thing is this now, or is put on the slide.
    fn thing_is(&mut self, thing: Thing, at: (f32, f32), size: (f32, f32), was: Option<ShapeId>, label: &str, cx: &mut Context<Self>) -> Option<ShapeId> {
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        let theme = self.theme_now();
        let mut id = None;
        self.as_one(label, |s| {
            id = put(s, &thing, &theme, at, size, was);
            id.is_some()
        }, cx);
        if let Some(s) = id.and_then(|id| self.slide_now()?.shape(id)) {
            self.things.read.borrow_mut().insert(told(s), Some(thing));
        }
        cx.notify();
        id
    }

    /// The middle of the slide, for something as large as this.
    fn amid(&self, size: (f32, f32)) -> (f32, f32) {
        let all = self.deck().map(|d| d.slide_size).unwrap_or_default();
        ((all.width as f32 - size.0) / 2., (all.height as f32 - size.1) / 2.)
    }

    /// The views follow what is chosen. A thing sized by its handles is drawn anew at its size.
    pub(super) fn things_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.things.here.set((self.things.pane.read(cx).here(), self.things.pane.read(cx).is_out()));
        let cut = self.things.cutout.read(cx);
        self.things.cut.set((cut.keeps(), cut.has_marks()));
        if self.things.cutting.is_some() && !cut.is_out() {
            self.things.cutting = None;
        }
        // What is written in, or cut, is done with where something else is chosen.
        let chosen = self.thing_shape().map(|s| s.id);
        if self.things.writing.is_some_and(|id| chosen != Some(id)) && self.things.equation.read(cx).is_out() {
            self.things.equation.clone().update(cx, |v, cx| v.close(window, cx));
        }
        let now = self.thing_shape().map(told);
        if self.things.shown != now {
            self.things.shown = now;
            let thing = self.thing_now();
            let diagram = if let Some(Thing::Diagram(d)) = &thing { Some(d.clone()) } else { None };
            self.things.pane.clone().update(cx, |p, cx| p.show(diagram, window, cx));
            if let Some(Thing::Model(m)) = &thing {
                self.things.model.clone().update(cx, |v, cx| v.show(m, cx));
            }
        }
        let still = self.session.tool.dragging() || self.own.is_some();
        if let (false, Some((id, x)), Some(thing)) = (still, self.thing_box(), self.thing_now()) {
            self.refit(id, x, thing, cx);
        }
    }

    /// A thing made here whose box was pulled to another size: its picture and its markup are drawn for that. No step of its own, being the end of the one that sized it.
    fn refit(&mut self, id: ShapeId, x: deckcraft_engine::geom::Xfrm, thing: Thing, cx: &mut Context<Self>) {
        if self.things.writing == Some(id) {
            return;
        }
        let (w, h) = (x.w as f32, x.h as f32);
        let Some(ShapeKind::Opaque { xml, preview: Some(preview), .. }) = self.thing_shape().map(|s| &s.kind) else { return };
        let had = |tag: &str| xml.split("<a:ext ").skip(1).find_map(|t| t.split(&format!("{tag}=\"")).nth(1)?.split('"').next()?.parse::<f32>().ok()).map(|v| v / 12700.);
        let (Some(a), Some(b)) = (had("cx"), had("cy")) else { return };
        if (a - w).abs() < 1. && (b - h).abs() < 1. {
            return;
        }
        let (thing, size) = match thing {
            Thing::Diagram(d) => (Thing::Diagram(d), (w, h)),
            Thing::Model(m) => {
                let m = m.fitted((w, h));
                let size = m.size();
                (Thing::Model(m), size)
            }
            // An icon's picture is drawn large enough, and an equation is as large as its letters.
            Thing::Icon(_) => return,
            Thing::Equation(e) => {
                let size = e.boxed(w - 14.4);
                if (size.0 - a).abs() < 1. && (size.1 - b).abs() < 1. && (size.0 - w).abs() < 1. && (size.1 - h).abs() < 1. {
                    return;
                }
                (Thing::Equation(e), size)
            }
        };
        let _ = preview;
        let theme = self.theme_now();
        let at = (x.x as f32 + (w - size.0) / 2., x.y as f32 + (h - size.1) / 2.);
        let undo = self.state().map(|s| (s.history.clone(), s.selection.clone()));
        put(&mut self.session, &thing, &theme, at, size, Some(id));
        if let (Some((history, _)), Ok(st)) = (undo, self.session.doc_mut()) {
            st.history = history;
        }
        if let Some(s) = self.slide_now().and_then(|s| s.shape(id)) {
            self.things.read.borrow_mut().insert(told(s), Some(thing));
        }
        self.after(cx);
    }

    // -- icons --------------------------------------------------------------------------

    fn icons_put(&mut self, e: &IconsPicked, cx: &mut Context<Self>) {
        const SIZE: (f32, f32) = (72., 72.);
        let theme = self.theme_now();
        let (x, y) = self.amid(SIZE);
        let all: Vec<Thing> = e.icons.iter().map(|(icon, look)| Thing::Icon(icon.svg(*look))).collect();
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        self.as_one("Icons", |s| {
            let ids: Vec<ShapeId> = all.iter().enumerate().filter_map(|(n, thing)| put(s, thing, &theme, (x + 18. * n as f32, y + 18. * n as f32), SIZE, None)).collect();
            let _ = s.select(|_, sel| (sel.shapes, sel.text, sel.cells) = (ids.clone(), None, None));
            !ids.is_empty()
        }, cx);
    }

    pub(super) fn drop_icon_colors(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Thing::Icon(svg)) = self.thing_now() else { return };
        let now = icons::colors_of(&svg);
        let fill = what == "part-icon-fill";
        let none = Some(crate::office_ui::Row::new("none", if fill { t("No Fill") } else { t("No Outline") }));
        let card = crate::office_ui::Card::Colors(parts::palette(&self.theme_now(), if fill { now.fill } else { now.line }, none));
        self.drop(what, card, window, cx);
    }

    /// A color of a graphic, or a word of the parts' cards. Whether it was one.
    pub(super) fn thing_picked(&mut self, what: &str, key: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(what, "part-icon-fill" | "part-icon-line") {
            return false;
        }
        let (Some(Thing::Icon(svg)), Some((id, x))) = (self.thing_now(), self.thing_box()) else { return true };
        let (paint, none) = (parts::painted(key), key == "none");
        let colors = if what == "part-icon-fill" { icons::Colors { fill: paint, no_fill: none, ..Default::default() } } else { icons::Colors { line: paint, no_line: none, ..Default::default() } };
        if let Some(svg) = icons::recolored(&svg, &colors, &self.theme_now()) {
            self.thing_is(Thing::Icon(svg), (x.x as f32, x.y as f32), (x.w as f32, x.h as f32), Some(id), "Graphics Fill", cx);
        }
        true
    }

    // -- equations ----------------------------------------------------------------------

    pub(super) fn equation_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const SIZE: (f32, f32) = (200., 48.);
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        let (e, at) = (Equation { size: 28., ..Default::default() }, self.amid(SIZE));
        let mut id = None;
        // With nothing to be seen of it yet, a box that holds its room till there is.
        self.as_one("Equation", |s| s.edit(|deck, sel| {
            let new = ShapeId(deck.alloc_id());
            if let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) {
                let x = deckcraft_engine::geom::Xfrm::new(f64::from(at.0), f64::from(at.1), f64::from(SIZE.0), f64::from(SIZE.1));
                slide.shapes.push(Shape { id: new, xfrm: Some(x), kind: ShapeKind::Opaque { xml: String::new(), preview: None, label: "TextBox".into() }, ..Default::default() });
                (sel.shapes, sel.text, sel.cells) = (vec![new], None, None);
                id = Some(new);
            }
            Ok(())
        }).is_ok(), cx);
        if let Some(s) = id.and_then(|id| self.slide_now()?.shape(id)) {
            self.things.read.borrow_mut().insert(told(s), Some(Thing::Equation(e)));
            self.things.fresh = id;
            self.equation_open(window, cx);
        }
    }

    /// The equation chosen opened to be written in. Whether there was one.
    pub(super) fn equation_open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(Thing::Equation(e)), Some((id, x))) = (self.thing_now(), self.thing_box()) else { return false };
        let wide = self.deck().map_or(900., |d| d.slide_size.width) as f32 - x.x.max(0.) as f32 - 14.4;
        let ink = e.color.unwrap_or(self.theme_now().colors[0]);
        self.things.writing = Some(id);
        self.things.equation.clone().update(cx, |v, cx| v.open(&e, wide.max(200.), ink, window, cx));
        self.pages.follow(Tab::Here, Some(true));
        cx.notify();
        true
    }

    /// A press on the thing chosen: a second one opens an equation, and one on a diagram's item has the pane at its words. Whether that was all of it.
    pub(super) fn thing_pressed(&mut self, p: deckcraft_engine::geom::Point, times: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, x)) = self.thing_box() else {
            return false;
        };
        let q = x.affine().inverse() * p;
        if q.x < 0. || q.y < 0. || q.x > x.w || q.y > x.h {
            return false;
        }
        match self.thing_now() {
            Some(Thing::Equation(_)) if times == 2 => self.equation_open(window, cx),
            Some(Thing::Diagram(d)) if times == 2 || self.things.pane.read(cx).is_out() => {
                // Twice is to write in it.
                if !self.things.pane.read(cx).is_out() {
                    self.things.pane.clone().update(cx, |p, cx| p.turn(window, cx));
                }
                if let Some(at) = d.item_at((q.x as f32, q.y as f32), (x.w as f32, x.h as f32), &self.theme_now()) {
                    // Once the press is over, which has the keyboard on the slide, and the pane is drawn.
                    cx.on_next_frame(window, move |_, window, cx| {
                        cx.on_next_frame(window, move |this, window, cx| this.things.pane.clone().update(cx, |p, cx| p.choose(at, window, cx)));
                        cx.notify();
                    });
                    cx.notify();
                }
                times == 2
            }
            _ => false,
        }
    }

    fn equation_done(&mut self, e: Equation, cx: &mut Context<Self>) {
        let Some(id) = self.things.writing.take() else { return };
        let Some(x) = self.slide_now().and_then(|s| s.shape(id)).and_then(|s| s.xfrm) else { return };
        let after = self.state().map(|s| s.selection.clone());
        // A new one is one step, from nothing to what was written, and none where nothing was.
        if self.things.fresh.take() == Some(id) && self.session.execute("edit.undo", &json!({})).is_ok() {
            if let Ok(st) = self.session.doc_mut() {
                st.history.redo.clear();
            }
            if e.is_empty() {
                return self.after(cx);
            }
            let size = e.boxed(self.deck().map_or(900., |d| d.slide_size.width) as f32 - x.x.max(0.) as f32 - 14.4);
            let new = self.thing_is(Thing::Equation(e), (x.x as f32, x.y as f32), size, None, "Equation", cx);
            if let Some(sel) = after.filter(|s| new.is_some() && s.shapes != [id]) {
                let _ = self.session.select(|_, now| (now.shapes, now.text, now.cells) = (sel.shapes.clone(), sel.text.clone(), sel.cells));
                self.follow();
            }
            return;
        }
        if e.is_empty() {
            self.as_one("Equation", |s| {
                s.edit(|deck, sel| {
                    if let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) {
                        slide.shapes.retain(|x| x.id != id);
                    }
                    sel.shapes.retain(|x| *x != id);
                    Ok(())
                })
                .is_ok()
            }, cx);
            return;
        }
        let same = self.slide_now().and_then(|s| s.shape(id)).and_then(|s| self.thing_of(s));
        if matches!(same, Some(Thing::Equation(was)) if equation::same(&was, &e)) {
            return cx.notify();
        }
        let size = e.boxed(self.deck().map_or(900., |d| d.slide_size.width) as f32 - x.x.max(0.) as f32 - 14.4);
        self.thing_is(Thing::Equation(e), (x.x as f32, x.y as f32), size, Some(id), "Equation", cx);
        // What was chosen since stays chosen.
        if let Some(sel) = after.filter(|s| s.shapes != [id]) {
            let _ = self.session.select(|_, now| (now.shapes, now.text, now.cells) = (sel.shapes.clone(), sel.text.clone(), sel.cells));
            self.follow();
        }
    }

    // -- diagrams -----------------------------------------------------------------------

    /// The gallery of layouts, for a new diagram, or for words that are to be one.
    pub(super) fn drop_layouts_of(&mut self, tool: &'static str, turns: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(tool).copied() else { return };
        self.things.turns = turns.then(|| self.thing_shape().map(|s| s.id).or(self.writing().map(|t| t.shape))).flatten();
        let theme = self.theme_now();
        self.things.card.clone().update(cx, |c, cx| c.open(Gallery::Layouts, None, theme, under, window, cx));
    }

    /// Whether what is chosen has words a diagram could be made of.
    pub(super) fn turns_to_diagram(&self) -> bool {
        self.thing_shape().is_some_and(|s| matches!(s.kind, ShapeKind::Shape) && s.text.as_ref().is_some_and(|t| !t.is_empty()))
    }

    fn diagram_picked(&mut self, e: &DiagramPicked, cx: &mut Context<Self>) {
        if let (Some(id), DiagramPicked::Layout(l)) = (self.things.turns.take(), e) {
            let Some((words, x)) = self.state().and_then(|st| {
                let shape = st.shape(id)?;
                let words: Vec<(String, u8)> = shape.text.as_ref()?.paragraphs.iter().map(|p| (p.runs.iter().map(|r| r.text.as_str()).collect::<String>(), p.level)).filter(|p| !p.0.trim().is_empty()).collect();
                Some((words, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape)))
            }) else { return };
            // Its first item is at the first level, whatever the words began at.
            let least = words.iter().map(|w| w.1).min().unwrap_or(0);
            let d = Diagram::of(l, &words.into_iter().map(|(w, n)| (w, n - least)).collect::<Vec<_>>());
            self.thing_is(Thing::Diagram(d), (x.x as f32, x.y as f32), ((x.w as f32).max(200.), (x.h as f32).max(140.)), Some(id), "Convert to SmartArt", cx);
            return;
        }
        let Some(Thing::Diagram(mut d)) = self.thing_now() else {
            if let DiagramPicked::Layout(l) = e {
                const SIZE: (f32, f32) = (480., 320.);
                let at = self.amid(SIZE);
                self.thing_is(Thing::Diagram(Diagram::new(l)), at, SIZE, None, "Diagram", cx);
            }
            return;
        };
        match e {
            DiagramPicked::Layout(l) => d.set_layout(l),
            DiagramPicked::Colors(id) => d.set_colors(id),
            DiagramPicked::Style(id) => d.set_style(id),
        }
        self.diagram_is(d, cx);
    }

    fn diagram_is(&mut self, d: Diagram, cx: &mut Context<Self>) {
        let Some((id, x)) = self.thing_box() else { return };
        if self.thing_is(Thing::Diagram(d), (x.x as f32, x.y as f32), (x.w as f32, x.h as f32), Some(id), "Diagram", cx).is_some() {
            // The pane it came from has it already.
            self.things.shown = self.thing_shape().map(told);
        }
    }

    fn ask_diagram_picture(&mut self, at: usize, cx: &mut Context<Self>) {
        let (ask, svg) = (crate::ask::pictures(false, cx), cx.svg_renderer());
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await.and_then(|f| f.into_iter().next()) else { return };
            let bytes = cx.background_executor().spawn(async move { crate::bring::ready(std::fs::read(&file).ok()?, Some(&file), &svg) }).await;
            let _ = this.update(cx, |this, cx| {
                let (Some(bytes), Some(Thing::Diagram(mut d))) = (bytes, this.thing_now()) else { return };
                let ext = if bytes.starts_with(&[0xFF, 0xD8]) { "jpeg" } else { "png" };
                d.set_picture(at, Some(Picture { ext, bytes: Arc::new(bytes) }));
                this.diagram_is(d, cx);
            });
        })
        .detach();
    }

    /// The diagram as shapes of the slide's own, in a group.
    fn diagram_to_shapes(&mut self, cx: &mut Context<Self>) {
        let (Some(Thing::Diagram(d)), Some((id, x)), Some(all)) = (self.thing_now(), self.thing_box(), self.deck().map(|d| d.slide_size)) else { return };
        let theme = self.theme_now();
        let frame = Frame { home: Home::Slide, id: id.0, name: self.thing_shape().map(|s| s.name.clone()).unwrap_or_default(), alt: String::new(), at: (x.x as f32, x.y as f32), size: (x.w as f32, x.h as f32) };
        let Some(made) = d.to_shapes(&frame, &theme).and_then(|p| shapes_of(p, &theme, (all.width as f32, all.height as f32))) else { return };
        self.as_one("Convert to Shapes", |s| {
            s.edit(|deck, sel| {
                let mut shapes = made.slides.first().map(|s| s.shapes.clone()).unwrap_or_default();
                let mut own: HashMap<MediaId, MediaId> = HashMap::new();
                for m in &made.media {
                    own.insert(m.id, deck.add_media(&m.name, &m.content_type, m.data.as_ref().clone()));
                }
                each_media(&mut shapes, &mut |id| *id = own.get(id).copied().unwrap_or(*id));
                fn numbered(shapes: &mut [Shape], deck: &mut Presentation) {
                    for s in shapes {
                        s.id = ShapeId(deck.alloc_id());
                        if let ShapeKind::Group { children, .. } = &mut s.kind {
                            numbered(children, deck);
                        }
                    }
                }
                numbered(&mut shapes, deck);
                let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Ok(()) };
                let at = slide.shapes.iter().position(|s| s.id == id).unwrap_or(slide.shapes.len());
                slide.shapes.retain(|s| s.id != id);
                sel.shapes = shapes.iter().map(|s| s.id).collect();
                (sel.text, sel.cells) = (None, None);
                slide.shapes.splice(at..at, shapes);
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    // -- models -------------------------------------------------------------------------

    pub(super) fn ask_model(&mut self, cx: &mut Context<Self>) {
        let ask = crate::ask::one("deck-model", model3d::is_model, cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let read = cx.background_executor().spawn(async move { Model::open(&file).map(|m| m.fitted((360., 360.))) }).await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(m) => {
                    let size = m.size();
                    let at = this.amid(size);
                    this.thing_is(Thing::Model(m), at, size, None, "3D Model", cx);
                }
                Err(e) => cx.emit(DeckEvent::Said(e)),
            });
        })
        .detach();
    }

    // -- a picture's background ------------------------------------------------------------

    fn picture_bytes(&self) -> Option<(ShapeId, Arc<Vec<u8>>)> {
        let shape = self.thing_shape()?;
        match &shape.kind {
            ShapeKind::Picture { fill } => Some((shape.id, self.deck()?.media(fill.media)?.data.clone())),
            _ => None,
        }
    }

    fn cut_open(&mut self, cx: &mut Context<Self>) {
        let Some((id, bytes)) = self.picture_bytes() else { return };
        let Some(c) = Cutout::new(bytes.as_ref().clone()) else { return cx.emit(DeckEvent::Said(t("This picture could not be read.").into())) };
        self.things.cutting = Some(id);
        self.things.cutout.clone().update(cx, |v, cx| v.open(c, cx));
        cx.notify();
    }

    /// Whether the picture chosen had its background taken out here.
    pub(super) fn is_cut(&self) -> bool {
        self.picture_bytes().is_some_and(|(_, b)| Cutout::made_here(&b))
    }

    pub(super) fn cut_back(&mut self, cx: &mut Context<Self>) {
        let Some((id, bytes)) = self.picture_bytes().filter(|(_, b)| Cutout::made_here(b)) else { return };
        let Some(mut c) = Cutout::new(bytes.as_ref().clone()) else { return };
        c.reset();
        if let Some(bytes) = c.bytes() {
            self.picture_is(id, bytes, cx);
        }
    }

    fn cut_done(&mut self, c: &Cutout, cx: &mut Context<Self>) {
        let Some(id) = self.things.cutting.take() else { return };
        if let Some(bytes) = c.bytes() {
            self.picture_is(id, bytes, cx);
        }
    }

    /// Another file in a picture's place, its crop and its looks as they are.
    fn picture_is(&mut self, id: ShapeId, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.as_one("Remove Background", |s| {
            s.edit(|deck, sel| {
                let kind = if bytes.starts_with(&[0xFF, 0xD8]) { ("image.jpeg", "image/jpeg") } else { ("image.png", "image/png") };
                let new = deck.add_media(kind.0, kind.1, bytes);
                if let Some(ShapeKind::Picture { fill }) = deck.slides.get_mut(sel.slide).and_then(|s| Arc::make_mut(s).shape_mut(id)).map(|s| &mut s.kind) {
                    (fill.media, fill.baked) = (new, None);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
        // What was done to its looks is done to it as it is now.
        self.photo_adjust(json!({}), cx);
    }

    // -- the thesaurus and who can read it ---------------------------------------------------

    /// The word at the caret or the ones chosen, with the language they say they are in.
    fn word_now(&self) -> Option<(String, String)> {
        let (st, sel) = (self.state()?, self.writing()?);
        let body = place::body(st, sel)?;
        let (mut a, mut b) = sel.ordered();
        if a == b {
            (a, b) = place::word_in(body, a)?;
        }
        if a.0 != b.0 {
            return None;
        }
        let p = body.paragraphs.get(a.0)?;
        let word: String = p.runs.iter().map(|r| r.text.as_str()).collect::<String>().chars().skip(a.1).take(b.1 - a.1).collect();
        let lang = p.runs.first().and_then(|r| r.props.lang.clone());
        (!word.trim().is_empty()).then(|| {
            let own = thesaurus::language_of(&word).to_string();
            (word, lang.filter(|l| thesaurus::has(l) && own != "zh").unwrap_or(own))
        })
    }

    pub(super) fn has_thesaurus(&self) -> bool {
        thesaurus::has("en") || thesaurus::has("zh")
    }

    pub(super) fn drop_thesaurus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("deck-thesaurus").copied() else { return };
        let (word, language) = self.word_now().unwrap_or_else(|| (String::new(), "en".into()));
        self.things.words.clone().update(cx, |c, cx| c.open(&word, &language, under, window, cx));
    }

    fn word_instead(&mut self, word: &str, cx: &mut Context<Self>) {
        let Some((a, b)) = self.state().zip(self.writing()).and_then(|(st, sel)| {
            let (a, b) = sel.ordered();
            if a == b { place::word_in(place::body(st, sel)?, a) } else { Some((a, b)) }
        }) else { return };
        self.run("text.select", json!({"anchor": [a.0, a.1], "caret": [b.0, b.1]}), cx);
        self.typed(word, false, cx);
    }

    pub(super) fn turn_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.deck().cloned() else { return };
        self.things.access.clone().update(cx, |p, cx| p.turn(access::check(&Checked(&deck)), window, cx));
        cx.notify();
    }

    pub(super) fn access_out(&self, cx: &App) -> bool {
        self.things.access.read(cx).is_out()
    }

    /// The deck changed: what is wrong with it is looked for again while the pane is out.
    pub(super) fn access_again(&mut self, cx: &mut Context<Self>) {
        if self.access_out(cx) {
            if let Some(deck) = self.deck().cloned() {
                self.things.access.clone().update(cx, |p, cx| p.set(access::check(&Checked(&deck)), cx));
            }
        }
    }

    fn go_to_thing(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = at.split('/').filter_map(|n| n.parse::<u32>().ok());
        let Some(n) = at.next().and_then(|id| self.deck()?.slide_index(SlideId(id))) else { return };
        self.go(n, cx);
        if let Some(id) = at.next() {
            self.run("edit.select", json!({ "ids": [id] }), cx);
        }
        self.take_side(Side::Stage, window, cx);
    }

    // -- the tools and what is drawn --------------------------------------------------------

    /// The page of tools of a thing, with the ways every shape has of standing.
    pub(super) fn thing_page(&self, here: Here) -> Vec<Set<Self>> {
        let mut all = match here {
            Here::Graphic => vec![named(Hue::Look, icons::tools(|this: &mut Self, w, cx| this.drop_icon_colors("part-icon-fill", w, cx), |this: &mut Self, w, cx| this.drop_icon_colors("part-icon-line", w, cx)))],
            Here::Equation if self.things.writing.is_some() => return equation::page(self.things.writes.get()),
            Here::Equation => vec![named(Hue::Text, vec![crate::ribbon::call("deck-equation-open", "icons/pencil.svg", phrase("Edit Equation"), |this: &mut Self, w, cx| {
                this.equation_open(w, cx);
            })])],
            Here::Diagram => match self.thing_now() {
                Some(Thing::Diagram(d)) => {
                    let (at, out) = self.things.here.get();
                    diagram::page(diagram::Now::of(&d, at, out))
                }
                _ => Vec::new(),
            },
            Here::Model => model3d::page(),
            // Ink, a file of another program, a zoom: what it is made of is not this page's.
            _ => Vec::new(),
        };
        all.extend([self.arrange(), named(Hue::Put, self.measures())]);
        all
    }

    /// The page of a picture while its background is being taken out.
    pub(super) fn cut_page(&self) -> Option<Vec<Set<Self>>> {
        self.things.cutting?;
        let (keeps, marks) = self.things.cut.get();
        Some(cutout::page(keeps, marks))
    }

    /// One of the parts' own commands. Whether it was one.
    pub(super) fn thing_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        if equation::owns(cmd) {
            self.things.equation.clone().update(cx, |e, cx| e.run(cmd, with, cx));
        } else if cmd == "cutout.open" {
            self.cut_open(cx);
        } else if cutout::owns(cmd) {
            self.things.cutout.clone().update(cx, |c, cx| c.run(cmd, with, cx));
        } else if model3d::owns(cmd) {
            self.things.model.clone().update(cx, |m, cx| m.run(cmd, with, cx));
        } else if cmd == "diagram.shapes" {
            self.diagram_to_shapes(cx);
        } else if diagram::owns(cmd) {
            let at = self.things.pane.read(cx).here();
            let Some(Thing::Diagram(mut d)) = self.thing_now() else { return true };
            if let Some(at) = diagram::run(&mut d, at, cmd, with) {
                self.diagram_is(d.clone(), cx);
                let pane = self.things.pane.clone();
                cx.defer(move |cx| {
                    if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                        let _ = window.update(cx, |_, window, cx| {
                            pane.update(cx, |p, cx| {
                                p.show(Some(d), window, cx);
                                p.choose(at, window, cx);
                            })
                        });
                    }
                });
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// The views that stand on the slide, at its scale: an equation written in, a model that is turned, a picture being cut out, and beside a diagram its words.
    pub(super) fn things_over(&mut self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let at = |v: f64| px(v as f32 * scale);
        let boxed = |x: &deckcraft_engine::geom::Xfrm| div().absolute().left(at(x.x)).top(at(x.y)).w(at(x.w)).h(at(x.h));
        let stands = |me: &Self, id: ShapeId| me.slide_now()?.shape(id)?.xfrm;
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some(x) = self.things.writing.filter(|_| self.things.equation.read(cx).is_out()).and_then(|id| stands(self, id)) {
            let view = self.things.equation.clone();
            let (w, h) = view.update(cx, |v, _| {
                v.set_zoom(scale);
                v.measured()
            });
            let edge = cx.theme().primary.opacity(0.6);
            out.push(div().absolute().left(at(x.x)).top(at(x.y)).w(px((w + 14.4).max(40.) * scale)).h(px((h + 7.2).max(24.) * scale)).border_1().border_color(edge).child(div().absolute().left(px(5.2 * scale)).top(px(1.6 * scale)).child(view)).on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            }).into_any_element());
        }
        if let Some(x) = self.things.cutting.filter(|_| self.things.cutout.read(cx).is_out()).and_then(|id| stands(self, id)) {
            out.push(boxed(&x).child(self.things.cutout.clone()).into_any_element());
        } else if let (Some(Thing::Model(m)), Some((_, x))) = (self.thing_now(), self.thing_box()) {
            self.things.model.clone().update(cx, |v, cx| v.show(&m, cx));
            out.push(boxed(&x).child(self.things.model.clone()).into_any_element());
        }
        out
    }

    /// The words of the diagram chosen, beside it in the room the slide has.
    pub(super) fn diagram_beside(&self, cx: &App) -> Option<AnyElement> {
        let (_, x) = self.thing_box()?;
        if !matches!(self.thing_now(), Some(Thing::Diagram(_))) || !self.things.pane.read(cx).is_out() {
            return None;
        }
        let (left, top, scale) = self.stands();
        let off = self.stage_scroll.offset();
        let of = Bounds::new(point(px(left + x.x as f32 * scale) + off.x, px(top + x.y as f32 * scale) + off.y), size(px(x.w as f32 * scale), px(x.h as f32 * scale)));
        Some(TextPane::placed(&self.things.pane, of, self.stage_at.get().size).into_any_element())
    }

    /// The parts' cards, over the window with the pane's own.
    pub(super) fn thing_cards(&self) -> Vec<AnyElement> {
        vec![self.things.icons.clone().into_any_element(), self.things.card.clone().into_any_element(), self.things.words.clone().into_any_element(), self.things.spell.card.clone().into_any_element(), self.things.turn.card.clone().into_any_element()]
    }

    pub(super) fn things_name(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        self.things.icons.read(cx).name(scrollers);
        self.things.card.read(cx).name(scrollers);
        self.things.pane.read(cx).name(scrollers);
        self.things.equation.read(cx).name(scrollers, cx);
        self.things.model.read(cx).name(scrollers, cx);
        self.things.words.read(cx).name(scrollers);
        self.things.turn.card.read(cx).name(scrollers);
        self.things.access.read(cx).name(scrollers);
    }

    /// The models' card of views put away by Escape. Whether it was out.
    pub(super) fn thing_put_away(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.things.model.clone().update(cx, |m, cx| m.put_away(window, cx))
    }

    pub(super) fn thing_card_out(&self, cx: &App) -> bool {
        self.things.icons.read(cx).is_out() || self.things.card.read(cx).is_out() || self.things.words.read(cx).is_out() || self.things.spell.is_out(cx) || self.things.turn.is_out(cx)
    }

    pub(super) fn drop_icons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(under) = self.anchors.borrow().get("deck-icons").copied() {
            self.things.icons.clone().update(cx, |i, cx| i.open(under, window, cx));
        }
    }
}

impl equation::Writes for DeckPane {
    fn equation(&self) -> &Entity<EquationView> {
        &self.things.equation
    }
}

impl diagram::Draws for DeckPane {
    fn diagram_card(&self) -> &Entity<DiagramCard> {
        &self.things.card
    }
    fn text_pane(&self) -> &Entity<TextPane> {
        &self.things.pane
    }
    fn diagram(&self, _: &App) -> Option<(Diagram, Theme)> {
        match self.thing_now()? {
            Thing::Diagram(d) => Some((d, self.theme_now())),
            _ => None,
        }
    }
}

impl cutout::Cuts for DeckPane {
    fn cutout(&self) -> &Entity<CutoutView> {
        &self.things.cutout
    }
}

impl model3d::Turns for DeckPane {
    fn model(&self) -> &Entity<ModelView> {
        &self.things.model
    }
}

/// The deck, looked through for what who cannot see it well would miss.
struct Checked<'a>(&'a Presentation);

impl access::Checks for Checked<'_> {
    fn things(&self) -> Vec<access::Thing> {
        use access::{Kind, Thing};
        use deckcraft_model::resolve::{self, Ctx};
        let mut out = Vec::new();
        for (n, slide) in self.0.slides.iter().enumerate() {
            let place = tf("Slide {n}", &[("n", &(n + 1))]);
            let title = slide.shapes.iter().find(|s| s.ph_type().is_some_and(|k| k.is_title())).and_then(|s| s.text.as_ref()).map(|t| t.text()).filter(|t| !t.trim().is_empty());
            out.push(Thing::new(slide.id.0.to_string(), Kind::Slide { title }, place.clone()));
            let Some(ctx) = Ctx::for_slide(self.0, slide) else { continue };
            let color = |fill: Option<&Fill>, ph: Option<deckcraft_color::Rgba>| if let Some(Fill::Solid { color }) = fill { let c = ctx.color(color, ph); (c.a > 200).then_some(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)) } else { None };
            let (paper, ph) = resolve::background(&ctx, Some(slide));
            let ground = color(Some(&paper), ph);
            for s in &slide.shapes {
                let (id, name) = (format!("{}/{}", slide.id.0, s.id.0), format!("{place}: {}", s.name));
                let worded = s.text.as_ref().filter(|t| !t.is_empty());
                match &s.kind {
                    ShapeKind::Table(t) => out.push(Thing::new(id, Kind::Table { header: t.first_row, joined: t.rows.iter().flat_map(|r| &r.cells).any(|c| c.is_covered()) }, name)),
                    ShapeKind::Shape | ShapeKind::Connector { .. } if worded.is_none() => {
                        // An empty place and a bare line say nothing that is missed.
                        if s.ph.is_none() && !s.is_line() {
                            out.push(Thing::new(id, Kind::Picture, name).alt(&*s.descr).decorative(s.decorative));
                        }
                    }
                    ShapeKind::Shape => {
                        let Some(body) = worded else { continue };
                        let (own, ph) = resolve::fill(&ctx, s);
                        let on = match &own {
                            None | Some(Fill::None) => ground,
                            some => color(some.as_ref(), ph),
                        };
                        let mut seen: Vec<(u32, u32)> = Vec::new();
                        for p in &body.paragraphs {
                            for r in p.runs.iter().filter(|r| !r.text.trim().is_empty()) {
                                let how = resolve::run(&ctx, s, p, &r.props);
                                if r.props.link.is_some() {
                                    out.push(Thing::new(id.clone(), Kind::Link, r.text.trim()));
                                }
                                let (Some(ink), Some(on)) = (color(how.fill.as_ref(), None), on) else { continue };
                                if seen.contains(&(ink, on)) {
                                    continue;
                                }
                                seen.push((ink, on));
                                out.push(Thing::new(id.clone(), Kind::Words { ink, ground: on, size: how.size.unwrap_or(18.) as f32, bold: how.bold == Some(true) }, format!("{place}: {}", r.text.trim())));
                            }
                        }
                    }
                    _ => out.push(Thing::new(id, Kind::Picture, name).alt(&*s.descr).decorative(s.decorative)),
                }
            }
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    /// A box of one color: a model as small as one can be.
    fn model() -> Model {
        // A folder for each, or one test reads what another is writing.
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("sekai-model-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("box.obj");
        std::fs::write(&file, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nf 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n").unwrap();
        let made = Model::open(&file).unwrap().viewed("above-front-left").fitted((200., 200.));
        let _ = std::fs::remove_dir_all(dir);
        made
    }

    fn some() -> Vec<(&'static str, Thing, (f32, f32))> {
        let mut d = Diagram::new(diagram::Layout::of("process1").unwrap());
        ["First", "Second & more", "第三"].iter().enumerate().for_each(|(n, w)| d.set_text(n, w));
        let e = Equation { size: 28., ..Equation::linear("x=(-b±√(b^2-4ac))/2a") };
        let (es, m) = (e.boxed(600.), model());
        let ms = m.size();
        vec![("icon", Thing::Icon(icons::named("heart").unwrap().svg(icons::Look::Lines)), (72., 72.)), ("equation", Thing::Equation(e), es), ("diagram", Thing::Diagram(d), (480., 200.)), ("model", Thing::Model(m), ms)]
    }

    /// All of them on the slide showing.
    pub(crate) fn put_all(s: &mut Session) {
        let theme = theme_of(&s.doc().unwrap().doc, None);
        for (n, (_, thing, size)) in some().into_iter().enumerate() {
            put(s, &thing, &theme, (40. + 240. * (n % 2) as f32, 60. + 210. * (n / 2) as f32), size, None).unwrap();
        }
    }

    fn same(a: &Thing, b: &Thing) -> bool {
        match (a, b) {
            (Thing::Icon(a), Thing::Icon(b)) => a == b,
            (Thing::Equation(a), Thing::Equation(b)) => a.to_latex() == b.to_latex(),
            (Thing::Diagram(a), Thing::Diagram(b)) => a.items().iter().map(|i| &i.text).eq(b.items().iter().map(|i| &i.text)) && a.layout().id == b.layout().id,
            (Thing::Model(a), Thing::Model(b)) => a.triangles() == b.triangles() && (a.size().0 - b.size().0).abs() < 1.,
            _ => false,
        }
    }

    #[test]
    fn things_go_into_the_file_and_are_known_there() {
        let mut s = Session::with_new();
        let bytes = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
        let read = deckcraft_pptx::import(&bytes).unwrap();
        let base = keep::Base::of(Arc::new(bytes), &read).unwrap();
        for (name, thing, size) in some() {
            s = Session::new();
            s.add_document(DocState::new(read.clone(), None, "x".into()));
            let theme = theme_of(&read, None);
            let id = put(&mut s, &thing, &theme, (100., 80.), size, None).unwrap();
            let deck = s.doc().unwrap().doc.clone();
            // As it is here, before any file has it.
            assert!(same(&found(&deck, None, deck.slides[0].shape(id).unwrap()).unwrap(), &thing), "{name}");
            let (out, _) = base.write(&deck, &Default::default(), "pptx").unwrap();
            let back = deckcraft_pptx::import(&out).unwrap();
            let kept = keep::Base::of(Arc::new(out.clone()), &back).unwrap();
            let born = Default::default();
            let shape = back.slides[0].shapes.last().unwrap().clone();
            let own = |b: &keep::Base, d: &Presentation, s: &Shape| found(d, Some((b, &born, d.slides[0].id)), s);
            assert!(same(&own(&kept, &back, &shape).unwrap_or_else(|| panic!("{name} is not known in the file")), &thing), "{name}");
            // Untouched it stays letter for letter.
            assert!(kept.write(&back, &born, "pptx").unwrap().0 == out, "{name}");
            // Carried, it is what it was, elsewhere.
            let mut moved = back.clone();
            let x = Arc::make_mut(&mut moved.slides[0]).shape_mut(shape.id).unwrap().xfrm.as_mut().unwrap();
            (x.x, x.y) = (x.x + 40., x.y + 30.);
            let to = *x;
            let (out, _) = kept.write(&moved, &born, "pptx").unwrap();
            let again = deckcraft_pptx::import(&out).unwrap();
            let b = keep::Base::of(Arc::new(out), &again).unwrap();
            let there = again.slides[0].shapes.last().unwrap();
            assert!(there.xfrm.is_some_and(|x| (x.x - to.x).abs() < 0.1 && (x.y - to.y).abs() < 0.1), "{name}: {:?} {to:?}", there.xfrm);
            assert!(same(&own(&b, &again, there).unwrap(), &thing), "{name}");
            // Changed, another stands in the place of the file's.
            let mut s = Session::new();
            s.add_document(DocState::new(back.clone(), None, "x".into()));
            // What the file says of it, with what the studio lent it.
            let new = match own(&kept, &back, &shape).unwrap() {
                Thing::Icon(svg) => Thing::Icon(icons::recolored(&svg, &icons::Colors { line: Some(parts::Paint::slot(5)), ..Default::default() }, &theme).unwrap()),
                Thing::Equation(_) => Thing::Equation(Equation { size: 28., ..Equation::linear("a/b") }),
                Thing::Diagram(mut d) => {
                    d.set_text(1, "Changed");
                    Thing::Diagram(d)
                }
                Thing::Model(m) => Thing::Model(m.turned(90., 0.)),
            };
            put(&mut s, &new, &theme, (100., 80.), size, Some(shape.id)).unwrap();
            let (out, _) = kept.write(&s.doc().unwrap().doc, &born, "pptx").unwrap();
            // PowerPoint has its own definition of a diagram's layout, and the file names it alone.
            assert!(!parts::sample::read(&out).keys().any(|k| ["layout", "quickStyle", "colors"].iter().any(|w| k.contains(&format!("diagrams/{w}")))), "{name}");
            let again = deckcraft_pptx::import(&out).unwrap();
            assert_eq!(again.slides[0].shapes.len(), back.slides[0].shapes.len(), "{name}");
            let b = keep::Base::of(Arc::new(out), &again).unwrap();
            assert!(same(&own(&b, &again, again.slides[0].shapes.last().unwrap()).unwrap(), &new) || name == "model", "{name}");
        }
    }

    #[test]
    fn an_equation_of_the_files_is_seen_as_one() {
        let mut s = Session::with_new();
        let e = some().remove(1);
        put(&mut s, &e.1, &Theme::default(), (100., 80.), e.2, None).unwrap();
        let masters = s.doc().unwrap().doc.masters.clone();
        let (bytes, _) = file_of(s.doc().unwrap().doc.clone(), None, &Default::default(), &masters, "pptx").unwrap();
        let mut deck = deckcraft_pptx::import(&bytes).unwrap();
        let mut base = keep::Base::of(Arc::new(bytes.clone()), &deck).unwrap();
        assert!(deck.slides[0].shapes.last().unwrap().text.is_some());
        equations(&mut deck, &mut base);
        let shape = deck.slides[0].shapes.last().unwrap().clone();
        assert!(shape.text.is_none() && same(&found(&deck, None, &shape).unwrap(), &e.1));
        // Seen so, the file is what it was, and one carried keeps all of it.
        assert!(base.write(&deck, &Default::default(), "pptx").unwrap().0 == bytes);
        Arc::make_mut(&mut deck.slides[0]).shape_mut(shape.id).unwrap().xfrm.as_mut().unwrap().x += 60.;
        let (out, _) = base.write(&deck, &Default::default(), "pptx").unwrap();
        let mut back = deckcraft_pptx::import(&out).unwrap();
        let mut b = keep::Base::of(Arc::new(out), &back).unwrap();
        equations(&mut back, &mut b);
        let there = back.slides[0].shapes.last().unwrap();
        assert!(same(&found(&back, None, there).unwrap(), &e.1) && (there.xfrm.unwrap().x - shape.xfrm.unwrap().x - 60.).abs() < 0.1);
    }

    /// Every part's own sample, opened: `FILE_VIEW_PARTS=<parts.pptx>`.
    #[test]
    fn the_parts_of_a_file_are_known() {
        let Some(path) = std::env::var_os("FILE_VIEW_PARTS") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        let mut deck = deckcraft_pptx::import(&bytes).unwrap();
        let mut base = keep::Base::of(Arc::new(bytes.clone()), &deck).unwrap();
        equations(&mut deck, &mut base);
        let born = Default::default();
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        for slide in &deck.slides {
            for s in &slide.shapes {
                let thing = found(&deck, Some((&base, &born, slide.id)), s);
                *kinds.entry(thing.as_ref().map_or("none", |t| t.label())).or_default() += 1;
                if thing.is_some() && !matches!(s.kind, ShapeKind::Opaque { .. }) {
                    assert!(base.own(&born, slide.id, s.id).unwrap().piece().is_some(), "{} can be copied", s.name);
                }
            }
        }
        eprintln!("{kinds:?}");
        assert!(base.write(&deck, &born, "pptx").unwrap().0 == bytes);
    }

    /// Every layout on a slide of its own, for PowerPoint to lay out: `FILE_VIEW_PIECES=<a folder>`.
    #[test]
    fn every_layout_to_look_at() {
        let Some(dir) = std::env::var_os("FILE_VIEW_PIECES") else {
            return;
        };
        let words = ["Plan", "Design the work", "Build", "Test it", "Ship", "Learn", "计划"];
        let theme = Theme::default();
        let frame = |size: (f32, f32)| Frame { home: Home::Slide, id: 4, name: "Diagram 4".into(), alt: String::new(), at: ((960. - size.0) / 2., (540. - size.1) / 2.), size };
        for (name, size) in [("layouts", (720., 440.)), ("layouts-more", (720., 440.)), ("layouts-fewer", (560., 440.))] {
            let mut slides = Vec::new();
            for l in diagram::LAYOUTS {
                let mut d = Diagram::new(l);
                (0..d.items().len()).for_each(|n| d.set_text(n, words[n % words.len()]));
                let mut items: Vec<(String, u8)> = d.items().iter().map(|i| (i.text.clone(), i.level)).collect();
                match name {
                    "layouts-more" => items.extend([("One more".to_string(), 0), ("Under it".to_string(), 1)]),
                    "layouts-fewer" if items.len() > 2 => drop(items.pop()),
                    _ => {}
                }
                if name != "layouts" {
                    d = Diagram::of(l, &items);
                }
                slides.push(vec![thin(&d, &frame(size), &theme).unwrap()]);
            }
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.pptx")), parts::sample::deck(&theme, (960., 540.), &slides)).unwrap();
        }
    }

    #[test]
    fn a_deck_is_looked_through() {
        use access::Checks as _;
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        s.execute("shape.insert", &json!({"preset": "rect", "rect": [10, 10, 50, 50]})).unwrap();
        s.execute("insert.textBox", &json!({"text": "pale", "rect": [10, 100, 200, 40]})).unwrap();
        s.execute("edit.selectAll", &json!({})).unwrap();
        s.execute("format.color", &json!({"color": "#EEEEEE"})).unwrap();
        let deck = s.doc().unwrap().doc.clone();
        let found: Vec<_> = access::check(&Checked(&deck)).into_iter().map(|f| f.rule).collect();
        assert!(Checked(&deck).things().len() > 3);
        for rule in [access::Rule::Title, access::Rule::Description, access::Rule::Contrast] {
            assert!(found.contains(&rule), "{rule:?} in {found:?}");
        }
    }
}
