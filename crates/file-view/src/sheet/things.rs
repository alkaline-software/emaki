//! What Word, Excel and PowerPoint share, on a sheet (`parts`, `docs/parts.md`): icons, equations, diagrams, 3D models, a picture's background taken out, the thesaurus and the accessibility check.
//!
//! A thing is an object of the sheet whose own text says what it is (`take::sheet_xml`). One of a file is something the engine reads by its fallback, as a picture or as a box, or knows none of; one put here it knows by its place alone. Either way it is told by its text, drawn by its own module, and stays as it is until it is changed: then a new one stands in its place under the same number.

use std::collections::HashMap;

use gridcraft_model::{Anchor, AnchorMode, ShapeKind, Sheet as Leaf, Workbook};
use serde_json::Value;

use super::inks::hash;
use super::objects::{Object, Place4, What};
use super::tools::{Here, Tab};
use super::*;
use crate::i18n::phrase;
use crate::parts::access::{self, AccessPane, AccessPaneEvent};
use crate::parts::cutout::{self, Cutout, CutoutEvent, CutoutView};
use crate::parts::diagram::{self, Diagram, DiagramCard, DiagramPicked, Gallery, Picture, Source, TextPane, TextPaneEvent};
use crate::parts::equation::{self, Equation, EquationEvent, EquationView};
use crate::parts::icons::{self, IconsCard, IconsPicked};
use crate::parts::model3d::{self, Model, ModelEvent, ModelView};
use crate::parts::spell::Speller;
use crate::parts::translate::Translator;
use crate::parts::thesaurus::{self, ThesaurusCard, ThesaurusPicked};
use crate::parts::{self, draw, take, Frame, Home, Paint, Part, Piece, Theme};
use crate::ribbon::{call, named, Hue, Set};

#[derive(Clone)]
pub(super) enum Thing {
    Icon(String),
    Equation(Equation),
    Diagram(Diagram),
    Model(Model),
}

/// The empty edge in a box of words, at its sides and over them.
const EDGE: (f32, f32) = (7.2, 3.6);
/// How many things are remembered as they were read, those an undo may bring back among them.
const KEPT: usize = 400;

type Told = (u32, u64);

/// The parts' own views, and the things of the workbook as they were read.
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
    /// The equation written in, a new one with no object yet, and where its box begins; and the picture being cut out.
    writing: Option<(Option<Object>, (f32, f32))>,
    /// A press elsewhere ended the writing, and what that chose stays chosen.
    left: bool,
    cutting: Option<Object>,
    /// The thing the views were last shown, and what the page of tools says of it, which is made with no window.
    shown: Option<Told>,
    here: Cell<(usize, bool)>,
    cut: Cell<(bool, bool)>,
    /// How the workbook was as the accessibility pane was last told of it.
    looked: (u64, u64, usize),
}

/// Reads what an object is by its text and the files that names.
pub(super) fn read(sheet: &Leaf, id: u32) -> Option<Thing> {
    let xml = take::sheet_xml(sheet, id)?;
    if xml.contains("drawingml/2006/diagram") {
        return diagram_of(sheet, xml).map(Thing::Diagram);
    }
    if xml.contains("model3d") {
        return Model::read(xml, &|rel| take::sheet_bytes(sheet, rel)).map(Thing::Model);
    }
    if xml.contains("svgBlip") {
        return String::from_utf8(take::sheet_bytes(sheet, &icons::svg_of(xml)?)?).ok().map(Thing::Icon);
    }
    if xml.contains("a14:m") || xml.contains("oMath") {
        return match &equation::in_shape(xml)[..] {
            [one] => Some(Thing::Equation(one.clone())),
            _ => None,
        };
    }
    None
}

/// Whether an object the engine reads nothing of is drawn here.
pub(super) fn shows(sheet: &Leaf, id: u32) -> bool {
    take::sheet_xml(sheet, id).is_some_and(super::inks::is_ink) || read(sheet, id).is_some()
}

/// How large an equation's box is, with a little more room than its letters take: Excel's are a hair wider, and one that does not fit goes on in another line.
fn boxed(e: &Equation, wide: f32) -> (f32, f32) {
    let (w, h) = e.boxed(wide);
    ((w * 1.06 + 4.).round(), h)
}

/// The studio's own parts of a diagram set out, colored and styled as this one: none of them Office's.
fn own_parts(d: &Diagram, theme: &Theme) -> Vec<Part> {
    let mut own = Diagram::new(d.layout());
    own.set_colors(d.colors());
    own.set_style(d.style());
    let frame = Frame { home: Home::Sheet, id: 1, name: String::new(), alt: String::new(), at: (0., 0.), size: (100., 100.) };
    own.piece(&frame, theme).map(|p| p.parts).unwrap_or_default()
}

const DEFINED: [&str; 3] = ["/diagramLayout", "/diagramQuickStyle", "/diagramColors"];

/// A diagram for the file, without the studio's definitions of its layout, its style and its colors. Excel draws a diagram by the definition in the file and never by the drawing beside it, and has the real one of each by the name the data gives; it writes them in when it saves. What Excel wrote stays.
fn thin(d: &Diagram, frame: &Frame, theme: &Theme) -> Option<Piece> {
    let mut piece = d.piece(frame, theme)?;
    if d.known() {
        // One that says where its shapes stand is the studio's too.
        const DRAWN: &[u8] = b"As drawn";
        let own = own_parts(d, theme);
        let ours = |p: &Part| own.iter().any(|o| o.rel == p.rel && o.bytes == p.bytes) || p.bytes.windows(DRAWN.len()).any(|w| w == DRAWN);
        piece.parts.retain(|p| !DEFINED.iter().any(|end| p.rel.ends_with(end)) || !ours(p));
    }
    Some(piece)
}

/// The diagram of an object, a definition its file has none of being the studio's.
fn diagram_of(sheet: &Leaf, xml: &str) -> Option<Diagram> {
    let missing: Vec<(&str, &str)> = ["lo", "qs", "cs"].into_iter().zip(DEFINED).filter_map(|(a, end)| {
        let id = xml.split(&format!(":{a}=\"")).nth(1)?.split('"').next()?;
        take::sheet_part(sheet, id).is_none().then_some((id, end))
    }).collect();
    let read = |own: &[Part]| {
        let lent = |id: &str| Some(Part { id: id.into(), ..own.iter().find(|p| missing.iter().any(|(m, end)| *m == id && p.rel.ends_with(end)))?.clone() });
        Diagram::read(Source::of(xml, &|id| take::sheet_part(sheet, id).or_else(|| lent(id)))?)
    };
    if missing.is_empty() {
        return read(&[]);
    }
    // Which layout it is, is in its data.
    let theme = Theme::default();
    let first = read(&own_parts(&Diagram::new(&diagram::LAYOUTS[0]), &theme))?;
    read(&own_parts(&first, &theme))
}

/// The workbook's twelve colors and two faces, as the parts take them.
pub(super) fn theme_of(wb: &Workbook) -> Theme {
    let mut colors = wb.theme.colors;
    // Light first in the one, dark first in the other.
    colors.swap(0, 1);
    colors.swap(2, 3);
    Theme { colors, heads: wb.theme.major_font.clone(), words: wb.theme.minor_font.clone() }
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

    pub(super) fn piece(&self, frame: &Frame, theme: &Theme) -> Option<Piece> {
        match self {
            Thing::Icon(svg) => icons::piece_of(svg, frame),
            Thing::Equation(e) => e.piece(frame, theme),
            Thing::Diagram(d) => thin(d, frame, theme),
            Thing::Model(m) => m.piece(frame),
        }
    }

    /// It drawn for the window, in a box so large in points at so many pixels to one, and where in the box the picture stands. On a dark ground what would not be seen is light.
    fn drawn(&self, size: (f32, f32), theme: &Theme, scale: f32, dark: Option<u32>, hinted: bool) -> Option<(Arc<RenderImage>, Place4)> {
        let whole = [0., 0., size.0, size.1];
        let dots = |v: f32| ((v * scale).round() as u32).clamp(1, 4096);
        Some(match self {
            Thing::Icon(svg) => {
                let svg = dark.and_then(|ink| lightened(svg, theme, ink));
                let Thing::Icon(own) = self else { return None };
                (draw::svg_image(svg.as_ref().unwrap_or(own), dots(size.0))?, whole)
            }
            Thing::Equation(e) => {
                let d = e.drawn((size.0 - 2. * EDGE.0).max(20.), scale, dark.unwrap_or(theme.colors[0]))?;
                let place = [EDGE.0, EDGE.1, d.size.0, d.size.1];
                (draw::shown(d.picture)?, place)
            }
            Thing::Diagram(d) => (draw::shown(d.shot(size, theme, scale, hinted)?)?, whole),
            Thing::Model(m) => (draw::shown(m.picture((dots(size.0), dots(size.1)))?)?, whole),
        })
    }

    /// The same as a picture's file, for paper.
    pub(super) fn printed(&self, size: (f32, f32), theme: &Theme) -> Option<(Vec<u8>, Place4)> {
        let (shot, place) = self.drawn(size, theme, 4., None, false)?;
        let own = shot.size(0);
        let mut pixels = shot.as_bytes(0)?.to_vec();
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        Some((draw::png(own.width.0 as u32, own.height.0 as u32, pixels)?, place))
    }
}

/// An icon in the ink of the words where its own could not be told from a dark ground.
fn lightened(svg: &str, theme: &Theme, ink: u32) -> Option<String> {
    let dim = |p: Option<Paint>| {
        let c = match p? {
            Paint::Rgb(c) => c,
            Paint::Theme { slot, adds: 0, .. } => *theme.colors.get(usize::from(slot))?,
            _ => return None,
        };
        let of = |n: u32| (c >> n & 255) as f32;
        (0.3 * of(16) + 0.59 * of(8) + 0.11 * of(0) < 90.).then_some(Paint::Rgb(ink))
    };
    let now = icons::colors_of(svg);
    let (fill, line) = (dim(now.fill), dim(now.line));
    if fill.is_none() && line.is_none() {
        return None;
    }
    icons::recolored(svg, &icons::Colors { fill, line, ..Default::default() }, theme)
}

/// A thing put on a sheet, in the place of the object of this number where there is one.
pub(super) fn put(leaf: &mut Leaf, thing: &Thing, theme: &Theme, size: (f32, f32), anchor: Anchor, id: u32, n: usize) -> bool {
    let was = leaf.images.iter().find(|i| i.id == id).map(|i| i.alt.clone());
    let named = leaf.tags.get(&id).map(|t| t.name.clone()).filter(|n| !n.is_empty());
    let name = named.unwrap_or_else(|| format!("{} {n}", thing.label()));
    let alt = match thing {
        Thing::Equation(e) => e.said(),
        _ => was.or_else(|| said_of(leaf, id)).unwrap_or_default(),
    };
    let frame = Frame { home: Home::Sheet, id, name, alt, at: (0., 0.), size };
    let Some(piece) = thing.piece(&frame, theme) else { return false };
    take::sheet(leaf, piece, anchor, id);
    true
}

/// The words for who cannot see it that an object has in its own text.
pub(super) fn said_of(leaf: &Leaf, id: u32) -> Option<String> {
    let xml = take::sheet_xml(leaf, id)?;
    let own = xml.split("cNvPr ").nth(1)?.split('>').next()?;
    let words = own.split("descr=\"").nth(1)?.split('"').next()?;
    Some(words.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")).filter(|w| !w.is_empty())
}

fn anchor_of(leaf: &Leaf, o: Object) -> Option<&Anchor> {
    match o.what {
        What::Image => leaf.images.iter().find(|i| i.id == o.id).map(|i| &i.anchor),
        What::Shape => leaf.shapes.iter().find(|i| i.id == o.id).map(|i| &i.anchor),
        _ => None,
    }
}

impl Things {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SheetPane>, subs: &mut Vec<Subscription>) -> Self {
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
                CutoutEvent::Said(words) => this.say(words.to_string(), cx),
            }),
            cx.subscribe(&model, |this, _, ModelEvent::Turned(m): &ModelEvent, cx| {
                // Its middle stays where it was.
                let Some((o, [x, y, w, h])) = this.thing_box() else { return };
                let size = m.size();
                this.thing_is(Thing::Model(m.clone()), (x + (w - size.0) / 2., y + (h - size.1) / 2.), size, Some(o), "3D Model", cx);
            }),
            cx.subscribe_in(&words, window, |this, _, e: &ThesaurusPicked, window, cx| this.word_instead(&e.word, window, cx)),
            cx.subscribe_in(&access, window, |this, _, e: &AccessPaneEvent, window, cx| {
                if let AccessPaneEvent::Go(at) = e {
                    this.go_to_thing(at, window, cx);
                }
                cx.notify();
            }),
        ]);
        let writes = equation.read(cx).now();
        Things { icons, equation, writes, card, pane, cutout, model, words, spell: Speller::new(window, cx), turn: Translator::new(window, cx), access, read: Default::default(), writing: None, left: false, cutting: None, shown: None, here: Cell::new((0, false)), cut: Cell::new((true, false)), looked: Default::default() }
    }

    pub(super) fn forget(&mut self) {
        self.read.borrow_mut().clear();
        (self.shown, self.writing, self.cutting) = (None, None, None);
    }
}

impl SheetPane {
    // -- what is there ----------------------------------------------------------------

    fn mark_of(&self, o: Object) -> Option<Told> {
        if !matches!(o.what, What::Image | What::Shape) {
            return None;
        }
        take::sheet_xml(self.data.book()?.sheet(), o.id).map(|x| (o.id, hash(x)))
    }

    /// What an object is, of the things the parts know.
    pub(super) fn thing_of(&self, o: Object) -> Option<Thing> {
        let key = self.mark_of(o)?;
        if let Some(known) = self.things.read.borrow().get(&key) {
            return known.clone();
        }
        let found = read(self.data.book()?.sheet(), o.id);
        let mut all = self.things.read.borrow_mut();
        if all.len() > KEPT {
            all.clear();
        }
        all.insert(key, found.clone());
        found
    }

    /// Whether an object has its place in the drawing: one the engine knows, or one that is known here.
    pub(super) fn is_drawn(&self, o: Object) -> bool {
        self.thing_of(o).is_some() || self.ink_object(o)
    }

    pub(super) fn thing_now(&self) -> Option<Thing> {
        self.thing_of(self.object?)
    }

    fn thing_box(&self) -> Option<(Object, Place4)> {
        let o = self.object?;
        Some((o, self.stands(&self.geo(), o)?))
    }

    fn theme_now(&self) -> Theme {
        self.data.book().map(|b| theme_of(b.wb())).unwrap_or_default()
    }

    /// Which page of tools a thing has.
    pub(super) fn thing_here(&self) -> Option<Here> {
        if self.things.writing.is_some() {
            return Some(Here::Equation);
        }
        let o = self.object?;
        if self.ink_object(o) {
            return Some(Here::Ink);
        }
        Some(match self.thing_of(o)? {
            Thing::Icon(_) => Here::Graphic,
            Thing::Equation(_) => Here::Equation,
            Thing::Diagram(_) => Here::Diagram,
            Thing::Model(_) => Here::Model,
        })
    }

    /// Whether a view stands in the place of an object, which is then not drawn.
    fn stood_for(&self, o: Object, cx: &App) -> bool {
        self.things.writing.is_some_and(|w| w.0 == Some(o)) && self.things.equation.read(cx).is_out() || self.things.cutting == Some(o) && self.things.cutout.read(cx).is_out()
    }

    /// A thing drawn in its box. Whether the object was one.
    pub(super) fn paint_thing(&self, o: Object, p: Bounds<Pixels>, k: f32, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ink_object(o) {
            self.paint_ink(o.id, p, k, window, cx);
            return true;
        }
        if self.stood_for(o, cx) {
            return true;
        }
        let Some((thing, key)) = self.thing_of(o).zip(self.mark_of(o)) else { return false };
        // The one in hand is turned where it stands.
        if matches!(thing, Thing::Model(_)) && self.object == Some(o) && self.also.is_empty() && self.carried.is_none() {
            return true;
        }
        let size = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
        let dark = theme.mode.is_dark().then(|| {
            let c = Rgba::from(theme.foreground);
            let one = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
            one(c.r) << 16 | one(c.g) << 8 | one(c.b)
        });
        let scale = window.scale_factor() * k;
        // As it was drawn, while it is being pulled to another size.
        let pulled = self.carried.is_some_and(|c| c.0 == o);
        let mark = if pulled { None } else { Some(key.1 ^ u64::from(size.0.to_bits()) ^ u64::from(size.1.to_bits()).rotate_left(17) ^ u64::from(scale.to_bits()).rotate_left(31) ^ u64::from(dark.unwrap_or(0)).rotate_left(7)) };
        let own = self.theme_now();
        let mut place = [0., 0., size.0, size.1];
        if let Thing::Equation(e) = &thing {
            // Its letters stand in the box and are never stretched.
            let had = self.shot_size(o.id).unwrap_or_else(|| {
                let b = e.boxed(size.0.max(40.));
                (b.0 - 2. * EDGE.0, b.1 - 2. * EDGE.1)
            });
            place = [EDGE.0, EDGE.1, had.0, had.1];
        }
        let shot = match mark {
            None => self.shot_had(o.id),
            Some(mark) => {
                let mut stood = None;
                let shot = self.shot(o.id, mark, || {
                    let (shot, at) = thing.drawn(size, &own, scale, dark, true)?;
                    stood = Some(at);
                    Some(shot)
                }, window, cx);
                if let Some(at) = stood {
                    self.shot_sizes.borrow_mut().insert(o.id, (at[2], at[3]));
                    if matches!(thing, Thing::Equation(_)) {
                        place = at;
                    }
                }
                shot
            }
        };
        if let Some(shot) = shot {
            let [x, y, w, h] = place.map(|v| px(v * k));
            let of = Bounds::new(p.origin + point(x, y), size_of(w, h));
            window.with_content_mask(Some(ContentMask { bounds: p }), |window| {
                let _ = window.paint_image(of, of, Corners::default(), shot, 0, false);
            });
        }
        true
    }

    /// A thing is this now, or is put on the sheet. The object it is.
    fn thing_is(&mut self, thing: Thing, at: (f32, f32), size: (f32, f32), was: Option<Object>, label: &str, cx: &mut Context<Self>) -> Option<Object> {
        self.keep_words(cx);
        self.mind();
        let theme = self.theme_now();
        let b = self.data.book()?;
        if b.sheet().is_protected() && !b.sheet().protection.as_ref().is_some_and(|p| p.objects) {
            self.say(t("This sheet is protected."), cx);
            return None;
        }
        let mode = was.and_then(|o| anchor_of(b.sheet(), o)).map_or(AnchorMode::MoveAndSize, |a| a.mode);
        let anchor = self.anchored([at.0, at.1, size.0, size.1], mode);
        let b = self.data.book_mut()?;
        let (id, ix) = (was.map_or(b.wb().next_object_id(), |o| o.id), b.ix());
        let n = b.sheet().stack().len() + 1;
        if !b.change(label, |wb| wb.sheets.get_mut(ix).map(Arc::make_mut).is_some_and(|leaf| put(leaf, &thing, &theme, size, anchor, id, n))) {
            return None;
        }
        let o = Object { what: What::Shape, id };
        if let Some(key) = self.mark_of(o) {
            self.things.read.borrow_mut().insert(key, Some(thing));
        }
        self.after(cx);
        self.choose_object(Some(o), cx);
        self.follow();
        Some(o)
    }

    /// Where something so large goes: by the chosen cell, in sight.
    fn free_place(&self) -> (f32, f32) {
        let geo = self.geo();
        let (r, c) = self.sel.active;
        let mut at = ((geo.x(c + 1) / geo.k) as f32 + 6., (geo.y(r) / geo.k) as f32 + 6.);
        // One put in after another does not lie right on it.
        let taken: Vec<_> = self.objects().into_iter().filter_map(|o| self.stands(&geo, o)).collect();
        while taken.iter().any(|t| (t[0] - at.0).abs() < 6. && (t[1] - at.1).abs() < 6.) {
            at = (at.0 + 14., at.1 + 14.);
        }
        at
    }

    /// The views follow what is chosen.
    pub(super) fn things_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.things.here.set((self.things.pane.read(cx).here(), self.things.pane.read(cx).is_out()));
        let cut = self.things.cutout.read(cx);
        self.things.cut.set((cut.keeps(), cut.has_marks()));
        if self.things.cutting.is_some() && !cut.is_out() {
            self.things.cutting = None;
            self.follow();
        }
        // What is written in, or cut, is done with where something else is chosen.
        if self.things.writing.is_some_and(|w| self.object != w.0) {
            self.equation_shut(window, cx);
        }
        let now = self.object.filter(|_| self.also.is_empty()).and_then(|o| self.mark_of(o));
        if self.things.shown != now {
            self.things.shown = now;
            let thing = self.thing_now();
            let diagram = if let Some(Thing::Diagram(d)) = &thing { Some(d.clone()) } else { None };
            self.things.pane.clone().update(cx, |p, cx| p.show(diagram, window, cx));
            if let Some(Thing::Model(m)) = &thing {
                self.things.model.clone().update(cx, |v, cx| v.show(m, cx));
            }
        }
        let key = self.data.key();
        if self.things.looked != key && self.things.access.read(cx).is_out() {
            self.things.looked = key;
            if let Some(found) = self.data.book().map(|b| access::check(&Checked(b.wb()))) {
                self.things.access.clone().update(cx, |p, cx| p.set(found, cx));
            }
        }
    }

    /// A thing whose box was pulled to another size is made for that size, as the end of the same step.
    pub(super) fn refit(&mut self, o: Object, cx: &mut Context<Self>) {
        let (Some(thing), Some([x, y, w, h])) = (self.thing_of(o), self.stands(&self.geo(), o)) else { return };
        let (thing, size) = match thing {
            // An icon's picture is drawn large enough.
            Thing::Icon(_) => return,
            Thing::Diagram(d) => (Thing::Diagram(d), (w, h)),
            Thing::Model(m) => {
                let m = m.fitted((w, h));
                let size = m.size();
                (Thing::Model(m), size)
            }
            Thing::Equation(e) => {
                let size = e.boxed(w.max(40.));
                (Thing::Equation(e), (w, size.1))
            }
        };
        let chosen = (self.object, self.also.clone());
        self.thing_is(thing, (x + (w - size.0) / 2., y + (h - size.1) / 2.), size, Some(o), "Size", cx);
        // The one sized is a shape now, whatever it was read as.
        let now = |a: Object| if a.id == o.id { Object { what: What::Shape, id: o.id } } else { a };
        (self.object, self.also) = (chosen.0.map(now), chosen.1.into_iter().map(now).collect());
    }

    /// A thing copied, to be put down again.
    pub(super) fn thing_taken(&self, o: Object) -> Option<(Leaf, u32)> {
        if !self.is_drawn(o) {
            return None;
        }
        // The sheet is shared, not copied, and has the thing's files.
        let b = self.data.book()?;
        Some((b.sheet().clone(), o.id))
    }

    /// Another of a thing or of ink, from the sheet it was taken on, a little down and to the right.
    pub(super) fn thing_again(&mut self, from: &Leaf, id: u32, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let (new, ix) = (b.wb().next_object_id(), b.ix());
        let theme = theme_of(b.wb());
        let size_px = |a: &Anchor| (a.width * fit::DOT, a.height * fit::DOT);
        let did = b.change("Duplicate", |wb| {
            let Some(leaf) = wb.sheets.get_mut(ix).map(Arc::make_mut) else { return false };
            let one = [What::Image, What::Shape].into_iter().find_map(|what| anchor_of(from, Object { what, id }));
            let Some(mut anchor) = one.copied() else { return false };
            (anchor.dx, anchor.dy) = (anchor.dx + 12., anchor.dy + 12.);
            let n = leaf.stack().len() + 1;
            if let Some(thing) = read(from, id) {
                return put(leaf, &thing, &theme, size_px(&anchor), anchor, new, n);
            }
            super::inks::again(leaf, from, id, new, anchor)
        });
        if did {
            self.after(cx);
            self.choose_object(Some(Object { what: What::Shape, id: new }), cx);
        }
    }

    // -- icons --------------------------------------------------------------------------

    pub(super) fn drop_icons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(under) = self.anchors.borrow().get("sheet-icons").copied() {
            self.things.icons.clone().update(cx, |i, cx| i.open(under, window, cx));
        }
    }

    fn icons_put(&mut self, e: &IconsPicked, cx: &mut Context<Self>) {
        const SIZE: (f32, f32) = (72., 72.);
        let (x, y) = self.free_place();
        let mark = self.data.book().map(|b| b.mark());
        let mut all = Vec::new();
        for (n, (icon, look)) in e.icons.iter().enumerate() {
            let by = 18. * n as f32;
            all.extend(self.thing_is(Thing::Icon(icon.svg(*look)), (x + by, y + by), SIZE, None, "Icons", cx));
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
        if let Some((first, others)) = all.split_first() {
            self.choose_object(Some(*first), cx);
            self.also = others.to_vec();
        }
        cx.notify();
    }

    fn drop_icon_colors(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Thing::Icon(svg)) = self.thing_now() else { return };
        let now = icons::colors_of(&svg);
        let fill = what == "part-icon-fill";
        let none = Some(crate::office_ui::Row::new("none", if fill { t("No Fill") } else { t("No Outline") }));
        let card = crate::office_ui::Card::Colors(parts::palette(&self.theme_now(), if fill { now.fill } else { now.line }, none));
        let Some(under) = self.anchors.borrow().get(what).copied() else { return };
        self.picker.update(cx, |p, cx| p.open(what, under, card, window, cx));
    }

    /// A color for the graphics chosen. Whether it was for them.
    pub(super) fn thing_picked(&mut self, what: &str, key: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(what, "part-icon-fill" | "part-icon-line") {
            return false;
        }
        let (paint, none) = (parts::painted(key), key == "none");
        let colors = if what == "part-icon-fill" { icons::Colors { fill: paint, no_fill: none, ..Default::default() } } else { icons::Colors { line: paint, no_line: none, ..Default::default() } };
        let (theme, geo) = (self.theme_now(), self.geo());
        let mark = self.data.book().map(|b| b.mark());
        let all = self.chosen_objects();
        for o in &all {
            if let (Some(Thing::Icon(svg)), Some([x, y, w, h])) = (self.thing_of(*o), self.stands(&geo, *o)) {
                if let Some(svg) = icons::recolored(&svg, &colors, &theme) {
                    self.thing_is(Thing::Icon(svg), (x, y), (w, h), Some(*o), "Graphics Fill", cx);
                }
            }
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
        let now: Vec<Object> = all.into_iter().map(|o| if self.thing_of(o).is_some() { Object { what: What::Shape, ..o } } else { o }).collect();
        if let Some((first, others)) = now.split_first() {
            (self.object, self.also) = (Some(*first), others.to_vec());
        }
        true
    }

    // -- equations ----------------------------------------------------------------------

    pub(super) fn equation_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It is on the sheet once something is in it.
        self.choose_object(None, cx);
        self.write_equation(&Equation { size: 14., ..Default::default() }, None, self.free_place(), window, cx);
    }

    fn write_equation(&mut self, e: &Equation, o: Option<Object>, at: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let theme = cx.theme();
        let ink = e.color.unwrap_or_else(|| if theme.mode.is_dark() { 0xF0F0F0 } else { self.theme_now().colors[0] });
        self.things.writing = Some((o, at));
        self.things.equation.clone().update(cx, |v, cx| v.open(e, 700., ink, window, cx));
        self.follow();
        self.pages.follow(Tab::Here, Some(true));
        cx.notify();
    }

    /// What is being written in an equation is it.
    pub(super) fn equation_shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.things.equation.read(cx).is_out() {
            self.things.left = true;
            self.things.equation.clone().update(cx, |v, cx| v.close(window, cx));
        }
    }

    /// The equation chosen opened to be written in. Whether there was one.
    pub(super) fn equation_open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(Thing::Equation(e)), Some((o, [x, y, ..]))) = (self.thing_now(), self.thing_box()) else { return false };
        self.write_equation(&e, Some(o), (x, y), window, cx);
        true
    }

    fn equation_done(&mut self, e: Equation, cx: &mut Context<Self>) {
        let Some((o, at)) = self.things.writing.take() else { return };
        if e.is_empty() {
            self.things.left = false;
        }
        self.follow();
        let after = (self.object, self.also.clone());
        if e.is_empty() {
            match o {
                Some(o) => self.object_gone(o, "Equation", cx),
                None => cx.notify(),
            }
            return;
        }
        if matches!(o.and_then(|o| self.thing_of(o)), Some(Thing::Equation(was)) if equation::same(&was, &e)) {
            return cx.notify();
        }
        let size = boxed(&e, 714.4);
        self.thing_is(Thing::Equation(e), at, size, o, "Equation", cx);
        // What was chosen since stays chosen.
        if std::mem::take(&mut self.things.left) || after.0.map(|a| a.id) != o.map(|o| o.id) {
            self.choose_object(after.0, cx);
            self.also = after.1;
        }
        cx.notify();
    }

    // -- diagrams -----------------------------------------------------------------------

    pub(super) fn drop_layouts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("sheet-diagram").copied() else { return };
        let theme = self.theme_now();
        self.things.card.clone().update(cx, |c, cx| c.open(Gallery::Layouts, None, theme, under, window, cx));
    }

    fn diagram_picked(&mut self, e: &DiagramPicked, cx: &mut Context<Self>) {
        let Some(Thing::Diagram(mut d)) = self.thing_now() else {
            if let DiagramPicked::Layout(l) = e {
                self.thing_is(Thing::Diagram(Diagram::new(l)), self.free_place(), (480., 320.), None, "Diagram", cx);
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
        let Some((o, [x, y, w, h])) = self.thing_box() else { return };
        if let Some(o) = self.thing_is(Thing::Diagram(d), (x, y), (w, h), Some(o), "Diagram", cx) {
            // The pane it came from has it already.
            self.things.shown = self.mark_of(o);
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

    /// The diagram as shapes of the sheet's own, in a group.
    fn diagram_to_shapes(&mut self, cx: &mut Context<Self>) {
        let (Some(Thing::Diagram(d)), Some((o, [x, y, w, h]))) = (self.thing_now(), self.thing_box()) else { return };
        let theme = self.theme_now();
        let anchor = self.anchored([x, y, w, h], AnchorMode::MoveAndSize);
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let ix = b.ix();
        let did = b.change("Convert to Shapes", |wb| {
            let Some(leaf) = wb.sheets.get_mut(ix).map(Arc::make_mut) else { return false };
            let frame = Frame { home: Home::Sheet, id: o.id, name: format!("Group {}", o.id), alt: said_of(leaf, o.id).unwrap_or_default(), at: (0., 0.), size: (w, h) };
            let Some(piece) = d.to_shapes(&frame, &theme) else { return false };
            take::sheet(leaf, piece, anchor, o.id);
            gridcraft_xlsx::groups::adopt(leaf, o.id).is_some()
        });
        if did {
            self.after(cx);
            self.choose_object(Some(Object { what: What::Shape, id: o.id }), cx);
            self.follow();
        }
    }

    // -- models -------------------------------------------------------------------------

    pub(super) fn ask_model(&mut self, cx: &mut Context<Self>) {
        let ask = crate::ask::one("sheet-model", model3d::is_model, cx);
        cx.spawn(async move |this, cx| {
            let Some(file) = ask.await else { return };
            let _ = this.update(cx, |this, cx| this.model_in(file, cx));
        })
        .detach();
    }

    pub(super) fn model_in(&mut self, file: std::path::PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move { Model::open(&file).map(|m| m.fitted((300., 300.))) }).await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(m) => {
                    let size = m.size();
                    this.thing_is(Thing::Model(m), this.free_place(), size, None, "3D Model", cx);
                }
                Err(e) => this.say(e, cx),
            });
        })
        .detach();
    }

    // -- a picture's background ------------------------------------------------------------

    fn picture_bytes(&self) -> Option<(Object, &gridcraft_model::Image)> {
        let o = self.object.filter(|o| o.what == What::Image)?;
        Some((o, self.data.book()?.sheet().images.iter().find(|i| i.id == o.id)?))
    }

    fn cut_open(&mut self, cx: &mut Context<Self>) {
        let Some((o, bytes)) = self.picture_bytes().map(|(o, i)| (o, i.data.clone())) else { return };
        let Some(c) = Cutout::new(bytes) else { return self.say(t("This picture could not be read."), cx) };
        self.cutting = None;
        self.things.cutting = Some(o);
        self.things.cutout.clone().update(cx, |v, cx| v.open(c, cx));
        self.follow();
        cx.notify();
    }

    /// Whether the picture chosen had its background taken out here.
    pub(super) fn is_cut(&self) -> bool {
        self.picture_bytes().is_some_and(|(_, i)| Cutout::made_here(&i.data))
    }

    fn cut_done(&mut self, c: &Cutout, cx: &mut Context<Self>) {
        let Some(o) = self.things.cutting.take() else { return };
        if let Some(bytes) = c.bytes() {
            self.picture_is(o, bytes, cx);
        }
    }

    /// The first picture again, where its background was taken out here.
    pub(super) fn cut_back(&mut self, cx: &mut Context<Self>) {
        let Some((o, bytes)) = self.picture_bytes().filter(|(_, i)| Cutout::made_here(&i.data)).map(|(o, i)| (o, i.data.clone())) else { return };
        let Some(mut c) = Cutout::new(bytes) else { return };
        c.reset();
        if let Some(bytes) = c.bytes() {
            self.picture_is(o, bytes, cx);
        }
    }

    /// Another file in a picture's place, its crop and its looks as they are.
    fn picture_is(&mut self, o: Object, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let ix = b.ix();
        b.change("Remove Background", |wb| {
            let Some(i) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.images.iter_mut().find(|i| i.id == o.id)) else { return false };
            i.mime = if bytes.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "image/png" }.into();
            i.data = bytes;
            true
        });
        self.shots.borrow_mut().clear();
        self.after(cx);
        self.follow();
    }

    /// The page of a picture while its background is being taken out.
    pub(super) fn cut_page(&self) -> Option<Vec<Set<Self>>> {
        self.things.cutting?;
        let (keeps, marks) = self.things.cut.get();
        Some(cutout::page(keeps, marks))
    }

    // -- the thesaurus and who can read it ---------------------------------------------------

    pub(super) fn has_thesaurus(&self) -> bool {
        thesaurus::has("en") || thesaurus::has("zh")
    }

    /// The word looked for: the one at the caret or the one chosen where a cell is written in, and else what the chosen cell says.
    fn word_now(&self, cx: &App) -> String {
        if self.edit.is_some() {
            let field = self.field.read(cx);
            let words = field.value().to_string();
            return words.get(word_in(&words, field.selected_range())).unwrap_or_default().to_string();
        }
        let (r, c) = self.sel.active;
        let words = self.data.says(r, c);
        if self.data.holds(r, c).starts_with('=') || words.parse::<f64>().is_ok() { String::new() } else { words.trim().to_string() }
    }

    pub(super) fn drop_thesaurus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("sheet-thesaurus").copied() else { return };
        let word = self.word_now(cx);
        let language = thesaurus::language_of(&word);
        self.things.words.clone().update(cx, |c, cx| c.open(&word, language, under, window, cx));
    }

    fn word_instead(&mut self, word: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() {
            let word = word.to_string();
            self.field.update(cx, |f, cx| {
                let words = f.value().to_string();
                let of = word_in(&words, f.selected_range());
                f.set_selected_range(of, cx);
                f.replace(word, window, cx);
            });
            return;
        }
        if !self.word_now(cx).is_empty() {
            let (r, c) = self.sel.active;
            self.put(vec![(r, c, word.to_string())], cx);
        }
    }

    pub(super) fn turn_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.data.book().map(|b| access::check(&Checked(b.wb()))) else { return };
        self.things.looked = self.data.key();
        self.things.access.clone().update(cx, |p, cx| p.turn(found, window, cx));
        cx.notify();
    }

    pub(super) fn access_out(&self, cx: &App) -> bool {
        self.things.access.read(cx).is_out()
    }

    /// To a thing the check found: a sheet, a cell of it, or an object over it.
    fn go_to_thing(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = at.splitn(2, '/');
        let Some(ix) = at.next().and_then(|n| n.parse::<usize>().ok()) else { return };
        if self.data.book().is_some_and(|b| b.ix() != ix) {
            self.show_sheet(ix, window, cx);
        }
        let Some(what) = at.next() else { return };
        if let Some(id) = what.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
            if let Some(o) = self.objects().into_iter().find(|o| o.id == id) {
                if let Some(cell) = self.data.book().and_then(|b| anchor_cell(b.sheet(), o)) {
                    self.look_at((cell.row, cell.col));
                }
                self.choose_object(Some(o), cx);
            }
        } else if let Some(c) = gridcraft_core::CellRef::parse(what) {
            self.choose_object(None, cx);
            self.sel = Sel::at(c.row, c.col);
            self.look_at((c.row, c.col));
            cx.notify();
        }
    }

    // -- the tools and what is drawn --------------------------------------------------------

    /// The page of tools of a thing, with what every object has.
    pub(super) fn thing_page(&self, here: Here) -> Vec<Set<Self>> {
        if self.things.writing.is_some() {
            return equation::page(self.things.writes.get());
        }
        let Some(o) = self.object else { return Vec::new() };
        let mut all = match here {
            Here::Graphic => vec![named(Hue::Look, icons::tools(|this: &mut Self, w, cx| this.drop_icon_colors("part-icon-fill", w, cx), |this: &mut Self, w, cx| this.drop_icon_colors("part-icon-line", w, cx)))],

            Here::Equation => vec![named(Hue::Text, vec![call("sheet-equation-open", "icons/pencil.svg", phrase("Edit Equation"), |this: &mut Self, w, cx| {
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
            _ => Vec::new(),
        };
        all.extend(self.arrange(o));
        all
    }

    pub(super) fn equation_open_now(&self) -> bool {
        self.things.writing.is_some()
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
                let (pane, here) = (self.things.pane.clone(), self.here);
                cx.defer(move |cx| {
                    let _ = here.update(cx, |_, window, cx| {
                        pane.update(cx, |p, cx| {
                            p.show(Some(d), window, cx);
                            p.choose(at, window, cx);
                        })
                    });
                });
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// A press on the object chosen: on a diagram's item the pane has the caret at its words. A second one opens an equation.
    pub(super) fn thing_pressed(&mut self, o: Object, at: Point<Pixels>, times: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.thing_of(o) {
            Some(Thing::Equation(_)) if times == 2 => self.equation_open(window, cx),
            Some(Thing::Diagram(d)) => {
                let geo = self.geo();
                let Some(b) = self.object_box(&geo, o) else { return false };
                let k = geo.k as f32;
                let p = at - self.frame.get().origin - b.origin;
                if times == 2 && !self.things.pane.read(cx).is_out() {
                    self.things.pane.clone().update(cx, |p, cx| p.turn(window, cx));
                }
                if self.things.pane.read(cx).is_out() {
                    if let Some(item) = d.item_at((f32::from(p.x) / k, f32::from(p.y) / k), (f32::from(b.size.width) / k, f32::from(b.size.height) / k), &self.theme_now()) {
                        self.things.pane.clone().update(cx, |p, cx| p.choose(item, window, cx));
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// The views that stand over the cells, at the grid's scale: an equation written in, a model that is turned, a picture being cut out, and beside a diagram its words.
    pub(super) fn things_over(&mut self, geo: &Geo, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let k = geo.k as f32;
        let mut out: Vec<AnyElement> = Vec::new();
        // Cut to the part of the grid it stands in: the names of the columns, and panes held still, are over it.
        let corner = |cell: gridcraft_core::CellRef| {
            // The zone of the pane in hand, or the leaf, it stands in.
            let one = |col: bool, line: u32| {
                let off = self.off_of(geo, col, line);
                self.zones(geo, col, 0.).into_iter().find(|z| (z.off - off).abs() < 0.01).map_or((0., 0.), |z| z.clip)
            };
            (one(true, cell.col), one(false, cell.row))
        };
        let anchor = |me: &Self, o: Object| me.data.book().and_then(|b| anchor_cell(b.sheet(), o)).unwrap_or_default();
        let clipped = |cell: gridcraft_core::CellRef, child: Div| {
            let (x, y) = corner(cell);
            let (left, top) = (geo.num_w + x.0 as f32, geo.head_h + y.0 as f32);
            div().absolute().left(px(left)).top(px(top)).w(px((x.1 - x.0) as f32)).h(px((y.1 - y.0) as f32)).overflow_hidden().child(div().absolute().left(px(-left)).top(px(-top)).child(child))
        };
        let within = |me: &Self, o: Object, child: Div| clipped(anchor(me, o), child);
        if let Some((_, (x, y))) = self.things.writing.filter(|_| self.things.equation.read(cx).is_out()) {
            let cell = gridcraft_core::CellRef::new(geo.row_at(y as f64 * geo.k), geo.col_at(x as f64 * geo.k));
            let origin = point(px(geo.num_w + x * k - self.off_of(geo, true, cell.col) as f32), px(geo.head_h + y * k - self.off_of(geo, false, cell.row) as f32));
            let view = self.things.equation.clone();
            let (w, h) = view.update(cx, |v, _| {
                v.set_zoom(k);
                v.measured()
            });
            let theme = cx.theme();
            let (edge, ground) = (theme.primary.opacity(0.6), theme.background);
            let of = div()
                .absolute()
                .left(origin.x)
                .top(origin.y)
                .w(px((w + 2. * EDGE.0).max(40.) * k))
                .h(px((h + 2. * EDGE.1).max(20.) * k))
                .bg(ground)
                .border_1()
                .border_color(edge)
                .occlude()
                .child(div().absolute().left(px((EDGE.0 - 2.) * k)).top(px((EDGE.1 - 2.) * k)).child(view))
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                });
            out.push(clipped(cell, of).into_any_element());
        }
        let boxed = |b: Bounds<Pixels>| div().absolute().left(b.left()).top(b.top()).w(b.size.width).h(b.size.height);
        if let Some((o, b)) = self.things.cutting.filter(|_| self.things.cutout.read(cx).is_out()).and_then(|o| Some((o, self.object_box(geo, o)?))) {
            out.push(within(self, o, boxed(b).occlude().child(self.things.cutout.clone())).into_any_element());
        } else if let (Some(Thing::Model(m)), Some(o), true, None) = (self.thing_now(), self.object, self.also.is_empty(), self.carried) {
            if let Some(b) = self.object_box(geo, o) {
                self.things.model.clone().update(cx, |v, cx| v.show(&m, cx));
                out.push(within(self, o, boxed(b).child(self.things.model.clone())).into_any_element());
            }
        }
        if let (Some(Thing::Diagram(_)), Some(o), true, true) = (self.thing_now(), self.object, self.also.is_empty(), self.things.pane.read(cx).is_out()) {
            if let Some(b) = self.object_box(geo, o) {
                out.push(TextPane::placed(&self.things.pane, b, self.frame.get().size).into_any_element());
            }
        }
        out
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

    pub(super) fn thing_card_out(&self, cx: &App) -> bool {
        self.things.icons.read(cx).is_out() || self.things.card.read(cx).is_out() || self.things.words.read(cx).is_out()
    }

    /// An object taken off the sheet with the files it alone had.
    pub(super) fn object_gone(&mut self, o: Object, label: &str, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let ix = b.ix();
        b.change(label, |wb| {
            wb.sheets.get_mut(ix).map(Arc::make_mut).map(|leaf| take::sheet_drop(leaf, o.id)).is_some()
        });
        if self.object.is_some_and(|x| x.id == o.id) {
            self.choose_object(None, cx);
        }
        self.after(cx);
    }
}

fn size_of(w: Pixels, h: Pixels) -> Size<Pixels> {
    size(w, h)
}

fn anchor_cell(leaf: &Leaf, o: Object) -> Option<gridcraft_core::CellRef> {
    anchor_of(leaf, o).map(|a| a.cell).or_else(|| leaf.charts.iter().find(|c| c.id == o.id).map(|c| c.anchor.cell))
}

/// The word round a caret, or what is chosen, by its bytes.
fn word_in(words: &str, chosen: std::ops::Range<usize>) -> std::ops::Range<usize> {
    if !chosen.is_empty() {
        return chosen;
    }
    let at = chosen.start.min(words.len());
    let letter = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
    let from = words[..at].char_indices().rev().take_while(|(_, c)| letter(*c)).last().map_or(at, |(i, _)| i);
    let to = words[at..].char_indices().find(|(_, c)| !letter(*c)).map_or(words.len(), |(i, _)| at + i);
    from..to
}

impl equation::Writes for SheetPane {
    fn equation(&self) -> &Entity<EquationView> {
        &self.things.equation
    }
}

impl diagram::Draws for SheetPane {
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

impl cutout::Cuts for SheetPane {
    fn cutout(&self) -> &Entity<CutoutView> {
        &self.things.cutout
    }
}

impl model3d::Turns for SheetPane {
    fn model(&self) -> &Entity<ModelView> {
        &self.things.model
    }
}

/// The workbook, looked through for what who cannot see it well would miss.
struct Checked<'a>(&'a Workbook);

impl access::Checks for Checked<'_> {
    fn things(&self) -> Vec<access::Thing> {
        use access::{Kind, Thing};
        /// The most cells of a sheet looked at for pale words, and the most looks told of.
        const CELLS: usize = 200_000;
        let wb = self.0;
        let mut out = Vec::new();
        for (ix, s) in wb.sheets.iter().enumerate().filter(|(_, s)| s.visibility == gridcraft_model::Visibility::Visible) {
            let filled = s.used_range().is_some() || !s.stack().is_empty();
            // Its name says what is on it, where there is something.
            if filled {
                let own = ["Sheet", t("Sheet")].iter().any(|w| s.name.strip_prefix(w).is_some_and(|n| n.trim().chars().all(|c| c.is_ascii_digit())));
                out.push(Thing::new(ix.to_string(), Kind::Sheet { untouched: own }, s.name.clone()));
            }
            let named = |what: &str| format!("{}: {what}", s.name);
            for table in &s.tables {
                let joined = s.merges.iter().any(|m| m.intersects(&table.range));
                out.push(Thing::new(format!("{ix}/{}", table.range.start.a1()), Kind::Table { header: table.header_row, joined }, named(&table.name)));
            }
            for m in s.merges.iter().filter(|m| !s.tables.iter().any(|t| t.range.intersects(m))).take(100) {
                out.push(Thing::new(format!("{ix}/{}", m.start.a1()), Kind::Table { header: true, joined: true }, named(&m.a1())));
            }
            let mut picture = |id: u32, what: &str, alt: String, plain: bool| {
                let tag = s.tags.get(&id);
                if tag.is_some_and(|t| t.hidden) {
                    return;
                }
                let name = tag.map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{what} {id}"));
                out.push(Thing::new(format!("{ix}/#{id}"), Kind::Picture, named(&name)).alt(alt).decorative(plain));
            };
            let bare = |id: u32| take::sheet_xml(s, id).is_some_and(|x| x.contains("decorative") && x.contains("val=\"1\""));
            for i in &s.images {
                picture(i.id, t("Picture"), i.alt.clone(), bare(i.id));
            }
            for c in &s.charts {
                picture(c.id, t("Chart"), said_of(s, c.id).unwrap_or_default(), bare(c.id));
            }
            for x in s.shapes.iter().filter(|x| x.text.trim().is_empty() && !matches!(x.kind, ShapeKind::Line | ShapeKind::Arrow)) {
                picture(x.id, t("Shape"), said_of(s, x.id).unwrap_or_default(), bare(x.id));
            }
            for (at, link) in &s.hyperlinks {
                let words = s.value(*at).display();
                out.push(Thing::new(format!("{ix}/{}", at.a1()), Kind::Link, if words.is_empty() { link.target.clone() } else { words }));
            }
            let mut seen: Vec<(u32, u32)> = Vec::new();
            for (at, cell) in s.cells.iter().take(CELLS) {
                if matches!(cell.value, gridcraft_core::Value::Empty) {
                    continue;
                }
                let st = wb.styles.get(cell.style);
                let rgb = |c: &gridcraft_model::Color| c.resolve(&wb.theme).map(|[r, g, b]| u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b));
                let solid = st.fill.pattern != gridcraft_model::style::PatternType::None;
                let (ink, ground) = (rgb(&st.font.color).unwrap_or(0), if solid { rgb(&st.fill.fg).unwrap_or(0xFFFFFF) } else { 0xFFFFFF });
                if seen.contains(&(ink, ground)) {
                    continue;
                }
                seen.push((ink, ground));
                out.push(Thing::new(format!("{ix}/{}", at.a1()), Kind::Words { ink, ground, size: st.font.size, bold: st.font.bold }, named(&at.a1())));
            }
        }
        out
    }
}

/// A thing's or a drawing's picture for paper, and where in its box that stands, by its object. None for an object the paper draws itself.
pub(super) fn printed(leaf: &Leaf, wb: &Workbook, id: u32, size: (f32, f32)) -> Option<(Vec<u8>, Place4)> {
    if super::inks::is_ink(take::sheet_xml(leaf, id)?) {
        return super::inks::printed(leaf, id, size);
    }
    read(leaf, id)?.printed(size, &theme_of(wb))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;
    use crate::parts::diagram::Layout;

    fn anchor(row: u32) -> Anchor {
        Anchor { cell: gridcraft_core::CellRef::new(row, 2), dx: 4., dy: 2., width: 400., height: 266., mode: AnchorMode::MoveAndSize }
    }

    fn again(wb: &Workbook) -> Workbook {
        let (wb, said) = gridcraft_engine::io::open_bytes("x.xlsx", &gridcraft_engine::io::save_bytes(wb, "x.xlsx").unwrap()).unwrap();
        assert!(!said.iter().any(|w| w.starts_with("not kept")), "{said:?}");
        wb
    }

    /// A model of one corner.
    fn corner() -> Model {
        let file = std::env::temp_dir().join(format!("sheet-corner-{}-{:?}.obj", std::process::id(), std::thread::current().id()));
        std::fs::write(&file, "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 2 3\nf 1 3 4\nf 1 4 2\nf 2 4 3\n").unwrap();
        let model = Model::open(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        model
    }

    fn all() -> Vec<Thing> {
        let mut d = Diagram::new(Layout::of("process1").unwrap());
        d.set_text(0, "First");
        vec![Thing::Icon(icons::named("heart").unwrap().svg(Default::default())), Thing::Equation(Equation { size: 14., ..Equation::linear("a/b") }), Thing::Diagram(d), Thing::Model(corner())]
    }

    fn label(leaf: &Leaf, id: u32) -> &'static str {
        read(leaf, id).map_or("", |t| t.label())
    }

    /// Each thing is in the file, is told for what it is when it is read again, and changed it stands in its own place.
    #[test]
    fn things_go_into_the_file_and_come_back() {
        let mut wb = Workbook::new();
        let theme = theme_of(&wb);
        let s = Arc::make_mut(&mut wb.sheets[0]);
        for (n, thing) in all().iter().enumerate() {
            assert!(put(s, thing, &theme, (300., 200.), anchor(n as u32 * 20), 7 + n as u32, n + 1));
        }
        const NAMES: [&str; 4] = ["Graphic", "TextBox", "Diagram", "3D Model"];
        assert_eq!((7..11).map(|id| label(s, id)).collect::<Vec<_>>(), NAMES);
        let mut wb = again(&again(&wb));
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let ids = s.stack();
        assert_eq!(ids.iter().map(|id| label(s, *id)).collect::<Vec<_>>(), NAMES);
        // Every one of them can be drawn, on paper too.
        for id in &ids {
            assert!(printed(s, &Workbook::new(), *id, (300., 200.)).is_some(), "{id}");
        }
        let (many, parts) = (ids.len(), s.preserved.as_ref().unwrap().parts.len());
        // The picture beside its SVG was the engine's own image, and is a part once it is changed.
        let Some(Thing::Icon(svg)) = read(s, ids[0]) else { panic!() };
        let red = icons::recolored(&svg, &icons::Colors { line: Some(Paint::Rgb(0xD0021B)), ..Default::default() }, &theme).unwrap();
        assert!(put(s, &Thing::Icon(red), &theme, (72., 72.), anchor(0), ids[0], 1));
        assert_eq!((s.stack().len(), s.preserved.as_ref().unwrap().parts.len(), s.stack()), (many, parts + 1, ids.clone()));
        let wb = again(&wb);
        let s = &wb.sheets[0];
        assert!(matches!(read(s, s.stack()[0]), Some(Thing::Icon(svg)) if svg.to_lowercase().contains("d0021b")));
    }

    /// A diagram made shapes is a group the sheet knows, with its words, and in the file a group of shapes.
    #[test]
    fn a_diagram_becomes_shapes() {
        let mut wb = Workbook::new();
        let theme = theme_of(&wb);
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let Thing::Diagram(d) = all().remove(2) else { panic!() };
        assert!(put(s, &Thing::Diagram(d.clone()), &theme, (300., 200.), anchor(3), 7, 1));
        let frame = Frame { home: Home::Sheet, id: 7, name: "Group 7".into(), alt: String::new(), at: (0., 0.), size: (300., 200.) };
        take::sheet(s, d.to_shapes(&frame, &theme).unwrap(), anchor(3), 7);
        gridcraft_xlsx::groups::adopt(s, 7).unwrap();
        let words = |wb: &Workbook| -> Vec<String> {
            let s = &wb.sheets[0];
            s.shapes[0].format.group.iter().filter_map(|g| if let gridcraft_model::Member::Shape(s) = &g.what { Some(s.text.clone()) } else { None }).collect()
        };
        let was = words(&wb);
        assert!(was.iter().any(|w| w == "First"), "{was:?}");
        assert_eq!(words(&again(&wb)), was);
    }

    /// Excel lays a diagram out by the definition in the file, so each goes without the studio's, and is read again as the layout it is.
    #[test]
    fn a_diagram_goes_without_the_studios_definitions() {
        let theme = theme_of(&Workbook::new());
        for l in diagram::LAYOUTS.iter() {
            let mut wb = Workbook::new();
            let s = Arc::make_mut(&mut wb.sheets[0]);
            put(s, &Thing::Diagram(Diagram::new(l)), &theme, (300., 200.), anchor(3), 7, 1);
            let wb = again(&again(&wb));
            let s = &wb.sheets[0];
            let Some(Thing::Diagram(d)) = read(s, s.stack()[0]) else { panic!("{} is no diagram", l.id) };
            assert_eq!(d.layout().id, l.id);
            let kept = s.preserved.as_ref().unwrap();
            assert!(!kept.package_rels.iter().any(|r| DEFINED.iter().any(|end| r.rel_type.ends_with(end))), "{}", l.id);
        }
    }

    /// What the check finds in a workbook, and that a thing described is not among it.
    #[test]
    fn a_workbook_is_looked_through() {
        let mut wb = Workbook::new();
        let theme = theme_of(&wb);
        let pale = wb.styles.derive(gridcraft_model::StyleId::DEFAULT, |s| s.font.color = gridcraft_model::Color::Rgb(0xDDDDDD));
        let s = Arc::make_mut(&mut wb.sheets[0]);
        s.set_value(gridcraft_core::CellRef::new(0, 0), gridcraft_core::Value::Text("pale".into()));
        s.set_style(gridcraft_core::CellRef::new(0, 0), pale);
        put(s, &all()[0], &theme, (72., 72.), anchor(5), 9, 1);
        put(s, &all()[1], &theme, (72., 72.), anchor(9), 10, 2);
        let found = access::check(&Checked(&wb));
        let of = |rule| found.iter().find(|f| f.rule == rule).map(|f| f.things.iter().map(|t| t.0.clone()).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(of(access::Rule::Description), ["0/#9"]);
        assert_eq!(of(access::Rule::Contrast), ["0/A1"]);
        assert_eq!(of(access::Rule::SheetName), ["0"]);
    }

    #[test]
    fn the_word_at_the_caret() {
        assert_eq!(word_in("one two-fold three", 6..6), 4..12);
        assert_eq!(word_in("one", 3..3), 0..3);
        assert_eq!(word_in("one two", 0..2), 0..2);
    }
}
