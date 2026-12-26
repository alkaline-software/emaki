//! What Word, Excel and PowerPoint share (docs/parts.md), in a document: icons, diagrams, 3D models, a picture's background taken out, other words for one, and what is hard for some to read.
//!
//! What one of them makes is written in a document of its own and read from it (`object`), so what stands in this one is what a file opened again has, parts and all.

use std::collections::HashMap;

use wordcraft_doc::drawn::Other;
use wordcraft_doc::graphic::{Embedded, GraphicKind};
use wordcraft_doc::{Document, InlineObject};
use wordcraft_engine::cmd::objects;
use wordcraft_engine::Selection;

use super::*;
use crate::ask;
use crate::office_ui::Card;
use crate::parts::access::{self, AccessMend, AccessPane, AccessPaneEvent, Rule};
use crate::parts::cutout::{self, Cutout, CutoutEvent, CutoutView};
use crate::parts::diagram::{self, Diagram, DiagramCard, DiagramPicked, Gallery, Source, TextPane, TextPaneEvent};
use crate::parts::icons::{self, IconsCard, IconsPicked};
use crate::parts::model3d::{self, Model, ModelEvent, ModelView};
use crate::parts::spell::Speller;
use crate::parts::translate::Translator;
use crate::parts::thesaurus::{self, ThesaurusCard, ThesaurusPicked};
use crate::parts::{take, Frame, Home, Part, Piece, Theme};
use crate::ribbon::Tool;

/// The shared parts of this view, and what each is about.
pub(super) struct Things {
    icons: Entity<IconsCard>,
    card: Entity<DiagramCard>,
    pane: Entity<TextPane>,
    cutout: Entity<CutoutView>,
    model: Entity<ModelView>,
    words: Entity<ThesaurusCard>,
    pub(super) spell: Speller<super::proof::Key>,
    pub(super) turn: Translator<super::turned::Place>,
    access: Entity<AccessPane>,
    /// The diagrams and models read, by their markup's own place in memory: undone and done again they are the same ones.
    diagrams: RefCell<HashMap<usize, Option<Diagram>>>,
    models: RefCell<HashMap<usize, Option<Model>>>,
    /// The picture whose background is being taken out.
    cutting: Option<Pos>,
    /// What the pages of tools say of them, which are made with no window: the item of the diagram in hand and whether its pane is out; whether a background is worked on, which line comes next, and whether there is one to take back.
    now: Cell<(usize, bool)>,
    cut: Cell<(bool, bool, bool)>,
    /// An item to go to once there is a window to do it in.
    go: Cell<Option<usize>>,
    /// Which change the check last saw.
    checked: u64,
    /// Where what stands over the pages is measured from.
    corner: Rc<Cell<Point<Pixels>>>,
}

impl Things {
    pub(super) fn new(window: &mut Window, cx: &mut Context<WordPane>) -> Self {
        let icons = cx.new(|cx| IconsCard::new(window, cx));
        let card = cx.new(|cx| DiagramCard::new(window, cx));
        let pane = cx.new(|cx| TextPane::new(window, cx));
        let cutout = cx.new(|cx| CutoutView::new(window, cx));
        let model = cx.new(|cx| ModelView::new(window, cx));
        let words = cx.new(|cx| ThesaurusCard::new(window, cx));
        let access = cx.new(|cx| AccessPane::new(window, cx));
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        cx.observe(&card, |_, _, cx| cx.notify()).detach();
        // The tools are drawn before the pages: what they show is told as it changes.
        cx.observe(&pane, |this, _, cx| this.told(cx)).detach();
        cx.observe(&cutout, |this, _, cx| this.told(cx)).detach();
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.observe(&access, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&icons, window, |this, _, e: &IconsPicked, _, cx| this.put_icons(e, cx)).detach();
        cx.subscribe_in(&card, window, |this, _, e: &DiagramPicked, _, cx| this.diagram_picked(e, cx)).detach();
        cx.subscribe_in(&pane, window, |this, _, e: &TextPaneEvent, window, cx| match e {
            TextPaneEvent::Changed(d) => this.diagram_is(d.clone(), "Type", cx),
            TextPaneEvent::Picture(at) => this.ask_item_picture(*at, window, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&cutout, window, |this, _, e: &CutoutEvent, _, cx| match e {
            CutoutEvent::Changed => cx.notify(),
            CutoutEvent::Done(c) => this.cut_out(c.bytes(), cx),
            CutoutEvent::Said(words) => cx.emit(WordEvent::Said(words.to_string())),
        })
        .detach();
        cx.subscribe_in(&model, window, |this, _, e: &ModelEvent, _, cx| match e {
            ModelEvent::Turned(m) => this.model_is(m, cx),
        })
        .detach();
        cx.subscribe_in(&words, window, |this, _, e: &ThesaurusPicked, window, cx| {
            window.focus(&this.focus, cx);
            this.word_is(&e.word, cx);
        })
        .detach();
        cx.subscribe_in(&access, window, |this, _, e: &AccessPaneEvent, _, cx| {
            if let AccessPaneEvent::Go(id) = e {
                this.found_at(id, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&access, window, |this, _, e: &AccessMend, window, cx| this.mend(e.rule, &e.id, window, cx)).detach();
        Things { icons, card, pane, cutout, model, words, spell: Speller::new(window, cx), turn: Translator::new(window, cx), access, diagrams: Default::default(), models: Default::default(), cutting: None, now: Default::default(), cut: Default::default(), go: Default::default(), checked: 0, corner: Default::default() }
    }
}

fn frame(name: &str, alt: &str, size: (f32, f32)) -> Frame {
    Frame { home: Home::Page, id: 1, name: name.into(), alt: alt.into(), at: (0., 0.), size }
}

/// A piece as an object of a document, its parts in the document's own package.
pub(super) fn object(doc: &mut Document, mut piece: Piece, alt: &str) -> Option<InlineObject> {
    let other = piece.fallback.take().is_some();
    // It is read by itself, and the words of a group's shapes are the document's own kind.
    if piece.xml.contains("<w:") && !piece.xml.contains("xmlns:w=") {
        piece.xml = piece.xml.replacen("<a:graphic", "<a:graphic xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"", 1);
    }
    let mut apart = Document::new();
    let mut made = take::page(&mut apart, piece, alt)?;
    if other {
        // A model is a picture here, and the model beside it.
        let InlineObject::Graphic { w, h, graphic, .. } = &made else { return None };
        let media = graphic.items.iter().find_map(|i| match i { wordcraft_doc::graphic::GraphicItem::Image { media, .. } => Some(media.clone()), _ => None })?;
        let own = Other { requires: "am3d".into(), space: "http://schemas.microsoft.com/office/drawing/2017/model3d".into(), graphic: graphic.source.clone()?, over: [0.; 4], whole: None };
        made = InlineObject::Image { media, w: *w, h: *h, alt: alt.into(), float: wordcraft_doc::para::Float { other: Some(Arc::new(own)), ..Default::default() }, crop: [0.; 4], ole: None };
    }
    let start = apart.start_of(wordcraft_doc::StoryRef::Body);
    apart.insert_object(&start, made, &Default::default()).ok()?;
    let read = wordcraft_docx::read(&wordcraft_docx::write(&apart).ok()?).ok()?;
    let blocks = both::taken(doc, &read);
    let mut object = blocks.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).next()?.clone();
    // Its number and its name are the writer's to give.
    if let Some(f) = object.float_mut() {
        f.name.clear();
    }
    Some(object)
}

/// The studio's own parts of a diagram set out, colored and styled as this one: none of them Office's.
fn own_parts(d: &Diagram, theme: &Theme) -> Vec<Part> {
    let mut own = Diagram::new(d.layout());
    own.set_colors(d.colors());
    own.set_style(d.style());
    own.piece(&frame("", "", (100., 100.)), theme).map(|p| p.parts).unwrap_or_default()
}

/// A diagram for a document, without the studio's definitions of its layout, its style and its colors. Word draws a diagram by the definition in the file and never by the drawing beside it, and has the real one of each by the name the data gives; it writes them in when it saves. What Office wrote stays.
fn thin(d: &Diagram, frame: &Frame, theme: &Theme) -> Option<Piece> {
    let mut piece = d.piece(frame, theme)?;
    if d.known() {
        let own = own_parts(d, theme);
        piece.parts.retain(|p| !DEFINED.iter().any(|end| p.rel.ends_with(end)) || !own.iter().any(|o| o.rel == p.rel && o.bytes == p.bytes));
    }
    Some(piece)
}

const DEFINED: [&str; 3] = ["/diagramLayout", "/diagramQuickStyle", "/diagramColors"];

/// The diagram of an object, a definition it has none of being the studio's.
fn diagram_of(doc: &Document, source: &Embedded, theme: &Theme) -> Option<Diagram> {
    let missing: Vec<(&str, &str)> = ["lo", "qs", "cs"].into_iter().zip(DEFINED).filter_map(|(a, end)| {
        let at = source.xml.find(&format!(":{a}=\""))? + a.len() + 3;
        let id = source.xml[at..].split('"').next()?;
        (!source.refs.iter().any(|r| r.id == id)).then_some((id, end))
    }).collect();
    let read = |own: &[Part]| {
        Diagram::read(Source::of(&source.xml, &|id| {
            let lent = || Some(Part { id: id.into(), ..own.iter().find(|p| missing.iter().any(|(m, end)| *m == id && p.rel.ends_with(end)))?.clone() });
            take::page_part(doc, source, id).or_else(lent)
        })?)
    };
    if missing.is_empty() {
        return read(&[]);
    }
    // Which layout it is, is in its data.
    let first = read(&own_parts(&Diagram::new(&diagram::LAYOUTS[0]), theme))?;
    read(&own_parts(&first, theme))
}

fn theme_of(doc: &Document) -> Theme {
    let s = &doc.settings;
    let mut theme = Theme { heads: s.major_font.clone(), words: s.minor_font.clone(), ..Theme::default() };
    for (to, c) in theme.colors.iter_mut().zip(&s.theme_colors) {
        *to = u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2);
    }
    theme
}

/// The part markup names by `rel`.
fn bytes_of(doc: &Document, of: &Embedded, rel: &str) -> Option<Vec<u8>> {
    let r = of.refs.iter().find(|r| r.id == rel && !r.external)?;
    doc.passthrough.get(&r.target).map(|b| b.to_vec())
}

/// The SVG of a picture that has one.
pub(super) fn svg_of(doc: &Document, o: &InlineObject) -> Option<String> {
    let InlineObject::Image { float, .. } = o else { return None };
    let fill = float.kept.as_ref()?.fill.as_ref()?;
    let bytes = bytes_of(doc, fill, &icons::svg_of(&fill.xml)?)?;
    String::from_utf8(bytes).ok()
}

/// The document for paper: the words that ask for a diagram's own are the window's alone, as in Word.
pub(super) fn unasked(mut doc: Document) -> Document {
    let asks = |o: &InlineObject| matches!(o, InlineObject::Graphic { graphic, .. } if graphic.kind == GraphicKind::Diagram && graphic.items.iter().any(asking));
    let stories: Vec<_> = std::iter::once(wordcraft_doc::StoryRef::Body).chain(doc.parts.keys().map(|k| wordcraft_doc::StoryRef::Part(*k))).collect();
    for story in stories {
        for path in doc.para_paths(story) {
            if !doc.para(story, &path).is_some_and(|p| p.objects.iter().any(asks)) {
                continue;
            }
            let Ok(p) = doc.para_mut(story, &path) else { continue };
            for o in &mut p.objects {
                if let InlineObject::Graphic { graphic, .. } = o {
                    if graphic.kind == GraphicKind::Diagram {
                        Arc::make_mut(graphic).items.retain(|i| !asking(i));
                    }
                }
            }
            p.touch();
        }
    }
    doc
}

fn asking(item: &wordcraft_doc::graphic::GraphicItem) -> bool {
    matches!(item, wordcraft_doc::graphic::GraphicItem::Text { text, .. } if text.trim() == "[Text]")
}

impl WordPane {
    fn drawing_at(&self) -> Option<(Pos, InlineObject)> {
        objects::object_selection(&self.session).map(|(p, o)| (p, o.clone()))
    }

    /// The object chosen, another now in its place, with how it stands and what was said of it.
    fn swap(&mut self, label: &str, make: impl FnOnce(&mut Document, &InlineObject) -> Option<InlineObject>, cx: &mut Context<Self>) -> bool {
        let Some((pos, was)) = self.drawing_at() else { return false };
        self.settle_composing();
        self.session.close_typing();
        self.session.checkpoint(label);
        let keep = self.session.doc.clone();
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&mut self.session.doc, &was))).ok().flatten();
        let done = made.and_then(|mut made| {
            if let (Some(to), Some((_, _, f))) = (made.float_mut(), was.frame()) {
                let own = (to.other.take(), to.kept.take(), to.effect);
                *to = f.clone();
                (to.other, to.kept, to.effect) = own;
            }
            if made.alt_text().is_empty() {
                made.set_alt_text(was.alt_text());
            }
            let p = self.session.doc.para_mut(pos.story, &pos.path).ok()?;
            let n = p.object_offsets().into_iter().position(|o| o == pos.off)?;
            *p.objects.get_mut(n)? = made;
            p.touch();
            Some(())
        });
        if done.is_none() {
            self.session.doc = keep;
        }
        self.session.touch();
        self.session.dirty = true;
        self.after_with(View::Stays, cx);
        done.is_some()
    }

    /// Something put in at the caret, and chosen.
    fn put_thing(&mut self, label: &str, make: impl FnOnce(&mut Document) -> Option<InlineObject>, cx: &mut Context<Self>) -> bool {
        self.settle_composing();
        self.session.close_typing();
        self.session.checkpoint(label);
        let keep = self.session.doc.clone();
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&mut self.session.doc))).ok().flatten();
        let put = made.and_then(|o| {
            let at = wordcraft_engine::cmd::delete_selection(&mut self.session).ok()?;
            let end = self.session.doc.insert_object(&at, o, &Default::default()).ok()?;
            self.session.sel = Selection { anchor: at, focus: end };
            Some(())
        });
        if put.is_none() {
            self.session.doc = keep;
        }
        self.session.touch();
        self.session.dirty = true;
        self.after_with(View::Seen, cx);
        put.is_some()
    }

    fn page_theme(&self) -> Theme {
        theme_of(&self.session.doc)
    }

    /// As wide as the text's column at the most.
    fn column(&self) -> f32 {
        self.section().map_or(450., |s| s.text_width()).max(60.)
    }

    // -- icons

    pub(super) fn drop_icons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("word-icons").copied() else { return };
        self.things.icons.clone().update(cx, |i, cx| i.open(under, window, cx));
    }

    fn put_icons(&mut self, picked: &IconsPicked, cx: &mut Context<Self>) {
        let theme = self.page_theme();
        for (n, (icon, look)) in picked.icons.iter().enumerate() {
            let (svg, alt) = (icon.svg(*look), icon.said());
            if n > 0 {
                self.session.sel = Selection::caret(self.session.sel.ordered().1);
                self.session.join_next_undo();
            }
            let _ = &theme;
            self.put_thing("Icons", |doc| object(doc, icons::piece_of(&svg, &frame("Graphic", &alt, (72., 72.)))?, &alt), cx);
        }
    }

    pub(super) fn is_icon(&self, o: &InlineObject) -> bool {
        svg_of(&self.session.doc, o).is_some()
    }

    /// A graphic's own tools, and those a picture has.
    pub(super) fn icon_tools(&self) -> Vec<Tool<Self>> {
        icons::tools(|this: &mut Self, w, cx| this.drop_icon_colors("part-icon-fill", w, cx), |this: &mut Self, w, cx| this.drop_icon_colors("part-icon-line", w, cx))
    }

    fn drop_icon_colors(&mut self, tool: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(svg) = self.drawing_at().and_then(|(_, o)| svg_of(&self.session.doc, &o)) else { return };
        let now = icons::colors_of(&svg);
        let fill = tool == "part-icon-fill";
        let none = crate::office_ui::Row::new("none", t(if fill { "No Fill" } else { "No Outline" }));
        self.drop(tool, Card::Colors(crate::parts::palette(&self.page_theme(), if fill { now.fill } else { now.line }, Some(none))), window, cx);
    }

    pub(super) fn icon_colored(&mut self, tool: &str, key: &str, cx: &mut Context<Self>) {
        let Some((_, was)) = self.drawing_at() else { return };
        let Some(svg) = svg_of(&self.session.doc, &was) else { return };
        let (fill, none) = (tool == "part-icon-fill", key == "none");
        let paint = crate::parts::painted(key).filter(|_| !none);
        let colors = if fill { icons::Colors { fill: paint, no_fill: none, ..Default::default() } } else { icons::Colors { line: paint, no_line: none, ..Default::default() } };
        let Some(svg) = icons::recolored(&svg, &colors, &self.page_theme()) else { return };
        let size = was.frame().map_or((72., 72.), |f| (f.0, f.1));
        self.swap("Graphics Fill", |doc, was| object(doc, icons::piece_of(&svg, &frame("Graphic", was.alt_text(), size))?, was.alt_text()), cx);
    }

    // -- diagrams

    fn source_here(&self) -> Option<(Arc<Embedded>, (f32, f32))> {
        match self.drawing_at()?.1 {
            InlineObject::Graphic { w, h, graphic, .. } if graphic.kind == GraphicKind::Diagram => Some((graphic.source.clone()?, (w, h))),
            _ => None,
        }
    }

    pub(super) fn diagram_here(&self) -> Option<Diagram> {
        let (source, _) = self.source_here()?;
        let key = Arc::as_ptr(&source) as usize;
        if let Some(had) = self.things.diagrams.borrow().get(&key) {
            return had.clone();
        }
        let doc = &self.session.doc;
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| diagram_of(doc, &source, &theme_of(doc)))).ok().flatten();
        self.things.diagrams.borrow_mut().insert(key, read.clone());
        // Kept with it, or another could come to stand at its place in memory.
        KEPT.with(|k| k.borrow_mut().push(source));
        read
    }

    pub(super) fn drop_diagrams(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get("word-diagram").copied() else { return };
        let theme = self.page_theme();
        self.things.card.clone().update(cx, |c, cx| c.open(Gallery::Layouts, None, theme, under, window, cx));
    }

    fn diagram_picked(&mut self, picked: &DiagramPicked, cx: &mut Context<Self>) {
        let Some(mut d) = self.diagram_here() else {
            if let DiagramPicked::Layout(l) = picked {
                let (d, theme) = (Diagram::new(l), self.page_theme());
                let wide = self.column().min(432.);
                let size = (wide, wide * 0.6);
                let mut made = None;
                self.put_thing("SmartArt", |doc| { let o = object(doc, thin(&d, &frame("Diagram", "", size), &theme)?, ""); made.clone_from(&o); o }, cx);
                self.remember(made, d);
            }
            return;
        };
        match picked {
            DiagramPicked::Layout(l) => d.set_layout(l),
            DiagramPicked::Colors(id) => d.set_colors(id),
            DiagramPicked::Style(id) => d.set_style(id),
        }
        self.diagram_is(d, "SmartArt", cx);
    }

    /// The diagram an object was made of: its parts are those it was given, and what it is need not be read from them.
    fn remember(&mut self, made: Option<InlineObject>, d: Diagram) {
        if let Some(InlineObject::Graphic { graphic, .. }) = made {
            if let Some(source) = &graphic.source {
                self.things.diagrams.borrow_mut().insert(Arc::as_ptr(source) as usize, Some(d));
                KEPT.with(|k| k.borrow_mut().push(source.clone()));
            }
        }
    }

    /// The diagram chosen is this now, at the size it has.
    fn diagram_is(&mut self, d: Diagram, label: &str, cx: &mut Context<Self>) {
        let Some((_, size)) = self.source_here() else { return };
        let theme = self.page_theme();
        let mut made = None;
        self.swap(label, |doc, was| { let o = object(doc, thin(&d, &frame("Diagram", was.alt_text(), size), &theme)?, was.alt_text()); made.clone_from(&o); o }, cx);
        self.remember(made, d);
    }

    /// Drawn another size it is laid out again, its words as large as fit. In the size's own step of undo.
    pub(super) fn relaid(&mut self, cx: &mut Context<Self>) {
        if let Some(mut d) = self.diagram_here().filter(Diagram::known) {
            // Turned about and back, it is one to write anew.
            d.reverse();
            d.reverse();
            self.session.join_next_undo();
            self.diagram_is(d, "Size", cx);
        } else if let Some(m) = self.model_here() {
            if let Some((_, InlineObject::Image { w, h, .. })) = self.drawing_at() {
                self.session.join_next_undo();
                self.model_put(&m.fitted((w, h)), cx);
            }
        }
    }

    fn ask_item_picture(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let ask = ask::pictures(false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = ask.await.and_then(|f| f.into_iter().next()) else { return };
            let Some(bytes) = cx.background_executor().spawn(async move { std::fs::read(&path).ok() }).await else { return };
            let _ = this.update(cx, |this, cx| {
                let ext = match bytes.get(..3) { Some([0xFF, 0xD8, 0xFF]) => "jpeg", Some(b"GIF") => "gif", _ => "png" };
                if let Some(mut d) = this.diagram_here() {
                    d.set_picture(at, Some(diagram::Picture { ext, bytes: Arc::new(bytes) }));
                    this.diagram_is(d, "Picture", cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn diagram_sets(&self) -> Vec<crate::ribbon::Set<Self>> {
        let (at, out) = self.things.now.get();
        self.diagram_here().map(|d| diagram::page(diagram::Now::of(&d, at.min(d.items().len().saturating_sub(1)), out))).unwrap_or_default()
    }

    // -- 3D models

    fn model_source(&self) -> Option<Arc<Embedded>> {
        self.drawing_at()?.1.other().filter(|o| o.requires == "am3d").map(|o| o.graphic.clone())
    }

    pub(super) fn model_here(&self) -> Option<Model> {
        let source = self.model_source()?;
        let key = Arc::as_ptr(&source) as usize;
        if let Some(had) = self.things.models.borrow().get(&key) {
            return had.clone();
        }
        let doc = &self.session.doc;
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Model::read(&source.xml, &|id| bytes_of(doc, &source, id)))).ok().flatten();
        self.things.models.borrow_mut().insert(key, read.clone());
        KEPT.with(|k| k.borrow_mut().push(source));
        read
    }

    pub(super) fn ask_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = ask::one("word-model", model3d::is_model, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = ask.await else { return };
            let read = cx.background_executor().spawn(async move { std::panic::catch_unwind(move || Model::open(&path)).unwrap_or_else(|_| Err(String::new())) }).await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(m) => this.put_model(m, cx),
                Err(why) => cx.emit(WordEvent::Said(why)),
            });
        })
        .detach();
    }

    pub(super) fn put_model(&mut self, m: Model, cx: &mut Context<Self>) {
        let most = self.column().min(288.);
        let m = m.fitted((most, most));
        let size = m.size();
        self.put_thing("3D Models", |doc| object(doc, m.piece(&frame("3D Model", "", size))?, ""), cx);
    }

    fn model_put(&mut self, m: &Model, cx: &mut Context<Self>) {
        let size = m.size();
        self.swap("3D Model", |doc, was| object(doc, m.piece(&frame("3D Model", was.alt_text(), size))?, was.alt_text()), cx);
        if let Some(source) = self.model_source() {
            self.things.models.borrow_mut().insert(Arc::as_ptr(&source) as usize, Some(m.clone()));
            KEPT.with(|k| k.borrow_mut().push(source));
        }
    }

    /// Turned: its middle stays where it was.
    fn model_is(&mut self, m: &Model, cx: &mut Context<Self>) {
        let was = self.drawing_at().and_then(|(_, o)| o.frame().map(|f| (f.0, f.1)));
        self.model_put(m, cx);
        let now = m.size();
        if let (Some(was), Some((pos, _))) = (was, self.drawing_at()) {
            if let Ok(p) = self.session.doc.para_mut(pos.story, &pos.path) {
                let n = p.object_offsets().into_iter().position(|o| o == pos.off);
                if let Some(f) = n.and_then(|n| p.objects.get_mut(n)).and_then(|o| o.float_mut()).filter(|f| f.wrap != wordcraft_doc::para::Wrap::Inline && f.h_align.is_none() && f.v_align.is_none()) {
                    (f.x, f.y) = (f.x + (was.0 - now.0) / 2., f.y + (was.1 - now.1) / 2.);
                }
                p.touch();
                self.session.touch();
            }
        }
        cx.notify();
    }

    // -- a picture's background

    pub(super) fn is_cutting(&self) -> bool {
        self.things.cut.get().0
    }

    pub(super) fn cut_sets(&self) -> Vec<crate::ribbon::Set<Self>> {
        let (_, keeps, marks) = self.things.cut.get();
        cutout::page(keeps, marks)
    }

    pub(super) fn is_cut_here(&self) -> bool {
        self.picture_bytes().is_some_and(|(_, b)| Cutout::made_here(&b))
    }

    fn picture_bytes(&self) -> Option<(Pos, Arc<Vec<u8>>)> {
        match self.drawing_at()? {
            (pos, InlineObject::Image { media, .. }) => Some((pos, self.session.doc.media.get(&media)?.clone())),
            _ => None,
        }
    }

    fn cut_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) {
        match cmd {
            "cutout.open" => {
                let Some((pos, bytes)) = self.picture_bytes() else { return };
                let Some(c) = Cutout::new(bytes.to_vec()) else {
                    return cx.emit(WordEvent::Said(t("This picture could not be read.").into()));
                };
                self.things.cutting = Some(pos);
                self.things.cutout.clone().update(cx, |v, cx| v.open(c, cx));
            }
            "cutout.reset" => {
                let Some((_, bytes)) = self.picture_bytes() else { return };
                if let Some(mut c) = Cutout::new(bytes.to_vec()) {
                    c.reset();
                    self.cut_out(c.bytes(), cx);
                }
            }
            _ => drop(self.things.cutout.clone().update(cx, |v, cx| v.run(cmd, with, cx))),
        }
        cx.notify();
    }

    /// The picture is this file now, its crop and its frame as they were.
    fn cut_out(&mut self, bytes: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let at = self.things.cutting.take();
        let Some(bytes) = bytes else { return };
        if let Some(at) = at.filter(|at| self.drawing_at().is_none_or(|d| d.0 != *at)) {
            // A press elsewhere ended it, and chose something else.
            let end = Pos { off: at.off + wordcraft_doc::para::OBJ.len_utf8(), ..at.clone() };
            self.session.sel = Selection { anchor: at, focus: end };
        }
        self.swap("Remove Background", |doc, was| {
            let mut now = was.clone();
            let InlineObject::Image { media, float, .. } = &mut now else { return None };
            *media = doc.add_media(bytes, "png");
            // What its filling said was of the picture it was.
            if let Some(mut kept) = float.kept.as_deref().cloned() {
                kept.fill = None;
                float.kept = Some(Arc::new(kept));
            }
            Some(now)
        }, cx);
    }

    // -- other words

    pub(super) fn drop_thesaurus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.word_now(cx).unwrap_or_default();
        let tool = self.anchors.borrow().get("word-thesaurus").copied();
        let under = tool.or_else(|| self.caret_spot()).unwrap_or_default();
        let language = thesaurus::language_of(&word);
        self.things.words.clone().update(cx, |c, cx| c.open(&word, language, under, window, cx));
    }

    /// The word written in the place of the one chosen, with its capitals.
    fn word_is(&mut self, word: &str, cx: &mut Context<Self>) {
        let Some(was) = self.word_now(cx) else { return };
        let word = thesaurus::written_as(word, &was);
        let from = self.session.sel.ordered().0;
        if self.run_to("text.insert", json!({ "text": word }), Some(View::Stays), cx) {
            self.session.close_typing();
            let to = Pos { off: from.off + word.len(), ..from.clone() };
            self.session.sel = Selection { anchor: from, focus: to };
            self.after_with(View::Stays, cx);
        }
    }

    // -- what is hard for some to read

    pub(super) fn turn_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.things.checked = self.session.rev();
        let found = access::check(self);
        self.things.access.clone().update(cx, |p, cx| p.turn(found, window, cx));
    }

    /// The place a thing found is at, as the check gave it.
    fn found_at(&mut self, id: &str, cx: &mut Context<Self>) {
        let Ok(v) = serde_json::from_str::<Value>(id) else { return };
        let place = |v: &Value| serde_json::from_value::<Pos>(v.clone()).ok();
        let sel = match (place(&v["select"]["anchor"]), place(&v["select"]["focus"])) {
            (Some(anchor), Some(focus)) => Selection { anchor, focus },
            _ => match place(&v["pos"]) {
                Some(pos) => Selection::caret(self.session.doc.clamp(&pos)),
                None => return,
            },
        };
        self.session.math = None;
        self.session.sel = sel;
        self.after_with(View::Place, cx);
    }

    fn mend(&mut self, rule: Rule, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if rule != Rule::Untitled {
            self.found_at(id, cx);
        }
        let table = serde_json::from_str::<Value>(id).is_ok_and(|v| v["rule"] == "tableAltText");
        match rule {
            Rule::Untitled => self.ask(super::ask::Asked::DocTitle, None, window, cx),
            Rule::Description if table => self.ask(super::ask::Asked::TableAlt, None, window, cx),
            Rule::Description => self.ask(super::ask::Asked::Alt, None, window, cx),
            Rule::Header => self.act("table.repeatHeader", json!({"value": true}), cx),
            Rule::Floating => self.act("arrange.wrap", json!({"wrap": "inline"}), cx),
            _ => {}
        }
    }

    // -- all of them

    /// What a command of one of them does. Whether it was one.
    pub(super) fn thing_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        if diagram::owns(cmd) {
            let Some(mut d) = self.diagram_here() else { return true };
            if cmd == "diagram.shapes" {
                let Some((_, size)) = self.source_here() else { return true };
                let theme = self.page_theme();
                self.swap("Convert to Shapes", |doc, was| object(doc, d.to_shapes(&frame("Diagram", was.alt_text(), size), &theme)?, was.alt_text()), cx);
                return true;
            }
            let at = self.things.now.get().0;
            if let Some(at) = diagram::run(&mut d, at, cmd, with) {
                self.diagram_is(d, "SmartArt", cx);
                self.things.go.set(Some(at));
            }
            return true;
        }
        if model3d::owns(cmd) {
            self.things.model.clone().update(cx, |m, cx| m.run(cmd, with, cx));
            return true;
        }
        if cutout::owns(cmd) {
            self.cut_command(cmd, with, cx);
            return true;
        }
        false
    }

    fn told(&mut self, cx: &mut Context<Self>) {
        let (pane, c) = (self.things.pane.read(cx), self.things.cutout.read(cx));
        self.things.now.set((pane.here(), pane.is_out()));
        self.things.cut.set((c.is_out(), c.keeps(), c.has_marks()));
        cx.notify();
    }

    /// Each is told what is chosen now, before the view is drawn.
    pub(super) fn sync_things(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = self.diagram_here();
        let go = self.things.go.take();
        self.things.pane.clone().update(cx, |p, cx| {
            p.show(d, window, cx);
            if let Some(at) = go {
                p.choose(at, window, cx);
            }
        });
        // The picture gone, or another chosen: what was marked is kept, as Word keeps it.
        if self.things.cutting.is_some() && self.things.cutout.read(cx).is_out() && self.drawing_at().is_none_or(|(p, _)| Some(&p) != self.things.cutting.as_ref()) {
            self.things.cutout.clone().update(cx, |v, cx| v.run("cutout.done", &json!({}), cx));
        }
        if self.things.access.read(cx).is_out() && self.things.checked != self.session.rev() {
            self.things.checked = self.session.rev();
            let found = access::check(self);
            self.things.access.clone().update(cx, |p, cx| p.set(found, cx));
        }
    }

    pub(super) fn name_things(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        let own = &self.things;
        own.icons.read(cx).name(scrollers);
        own.card.read(cx).name(scrollers);
        own.pane.read(cx).name(scrollers);
        own.words.read(cx).name(scrollers);
        own.turn.card.read(cx).name(scrollers);
        own.access.read(cx).name(scrollers);
        own.model.read(cx).name(scrollers, cx);
    }

    /// Whether the thing chosen is worked in by a view of its own, which has the presses on it.
    fn box_here(&self) -> Option<Bounds<Pixels>> {
        let laid = self.laid.borrow();
        let layout = laid.as_ref()?;
        let (pos, _) = self.drawing_at()?;
        let o = layout.object(&pos, self.session.page_hint)?;
        let place = *self.places.borrow().get(o.page)?;
        let zoom = self.zoom_on(layout, o.page);
        Some(Bounds::new(place.origin + point(px(o.rect.x * zoom), px(o.rect.y * zoom)) - self.things.corner.get(), size(px(o.rect.w * zoom), px(o.rect.h * zoom))))
    }

    /// What stands in the pages, over the thing it is about.
    pub(super) fn over_things(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let corner = self.things.corner.clone();
        let measure = canvas(move |b, _, _| corner.set(b.origin), |_, _, _, _| {}).absolute().size_full();
        let mut all = div().absolute().inset_0().overflow_hidden().child(measure);
        if let Some(b) = self.box_here() {
            let place = |e: AnyElement| div().absolute().left(b.left()).top(b.top()).w(b.size.width).h(b.size.height).child(e);
            if self.is_cutting() {
                all = all.child(place(self.things.cutout.clone().into_any_element()));
            } else if let Some(m) = self.model_here() {
                self.things.model.clone().update(cx, |v, cx| v.show(&m, cx));
                all = all.child(place(self.things.model.clone().into_any_element()));
            } else if self.things.now.get().1 && self.source_here().is_some() {
                let room = self.scroll.bounds().size;
                all = all.child(TextPane::placed(&self.things.pane, b, room));
            }
        }
        if !self.things.access.read(cx).is_out() {
            return all.into_any_element();
        }
        all.child(div().absolute().right(px(14.)).top(px(10.)).bottom(px(10.)).flex().flex_col().child(self.things.access.clone())).into_any_element()
    }

    /// The cards, over the whole of the pane.
    pub(super) fn thing_cards(&self) -> Vec<AnyElement> {
        vec![self.things.icons.clone().into_any_element(), self.things.card.clone().into_any_element(), self.things.words.clone().into_any_element(), self.things.spell.card.clone().into_any_element(), self.things.turn.card.clone().into_any_element()]
    }

    /// A press on the diagram chosen is on one of its shapes.
    pub(super) fn diagram_press(&mut self, page: usize, x: f32, y: f32, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((d, (pos, _))) = self.diagram_here().zip(self.drawing_at()) else { return };
        let Some(o) = self.session.layout().object(&pos, page).filter(|o| o.page == page && o.rect.contains(wordcraft_geom::Point::new(x, y))) else { return };
        // Pressed twice, its words are written in.
        if clicks == 2 && !self.things.pane.read(cx).is_out() {
            self.things.pane.clone().update(cx, |p, cx| p.turn(window, cx));
        }
        if let Some(at) = d.item_at((x - o.rect.x, y - o.rect.y), (o.rect.w, o.rect.h), &self.page_theme()) {
            self.things.go.set(Some(at));
        }
    }
}

thread_local! {
    /// The markup read here, held so none of it is let go while it is known by where it is.
    static KEPT: RefCell<Vec<Arc<Embedded>>> = const { RefCell::new(Vec::new()) };
}

impl diagram::Draws for WordPane {
    fn diagram_card(&self) -> &Entity<DiagramCard> {
        &self.things.card
    }
    fn text_pane(&self) -> &Entity<TextPane> {
        &self.things.pane
    }
    fn diagram(&self, _: &App) -> Option<(Diagram, Theme)> {
        Some((self.diagram_here()?, self.page_theme()))
    }
}

impl cutout::Cuts for WordPane {
    fn cutout(&self) -> &Entity<CutoutView> {
        &self.things.cutout
    }
}

impl model3d::Turns for WordPane {
    fn model(&self) -> &Entity<ModelView> {
        &self.things.model
    }
}

/// The rule of the shared check one of the engine's is, and what the thing is there.
fn known(rule: &str) -> Option<(Rule, access::Kind)> {
    use access::Kind;
    Some(match rule {
        "altText" | "tableAltText" => (Rule::Description, Kind::Picture),
        "tableHeader" => (Rule::Header, Kind::Table { header: false, joined: false }),
        "mergedCells" => (Rule::Joined, Kind::Table { header: true, joined: true }),
        "contrast" => (Rule::Contrast, Kind::Words { ink: 0xFFFFFF, ground: 0xFFFFFF, size: 11., bold: false }),
        "floating" => (Rule::Floating, Kind::Floating),
        "blankParagraphs" => (Rule::Blank, Kind::Blank),
        "blankRow" | "blankColumn" => (Rule::BlankCells, Kind::BlankCells),
        "linkText" => (Rule::LinkWords, Kind::Link),
        "docTitle" => (Rule::Untitled, Kind::Untitled),
        _ => return None,
    })
}

impl access::Checks for WordPane {
    /// What the engine's own check found, each a thing that does not keep the rule it is of: it knows the document's styles, its themes and its numbering. The headings are given as they are.
    fn things(&self) -> Vec<access::Thing> {
        use access::Thing;
        let found = wordcraft_engine::cmd::accessibility::check(&self.session.doc);
        let laid = self.laid.borrow();
        let drawn = super::several::everything(&self.session);
        let mut out: Vec<Thing> = Vec::new();
        for v in &found {
            let Some((rule, kind)) = known(v["rule"].as_str().unwrap_or("")) else { continue };
            let pos = serde_json::from_value::<Pos>(v["pos"].clone()).ok();
            // Which it is: a drawing's name, or the words there; and the page.
            let name = pos.as_ref().and_then(|p| {
                let nth = drawn.iter().position(|d| d == p)? + 1;
                Some(self.called(&super::several::at(&self.session, p)?, nth))
            });
            let words = name.unwrap_or_else(|| pos.as_ref().and_then(|p| self.session.doc.para_at(p)).map(|p| p.plain_text().trim().chars().take(40).collect::<String>()).unwrap_or_default());
            let page = pos.as_ref().filter(|_| !self.as_sheet()).and_then(|p| laid.as_ref()?.caret_on(p, 0)).map(|c| tf("Page {n}", &[("n", &(c.page + 1))]));
            let said = if rule == Rule::Untitled { t("Untitled|document").to_string() } else if rule == Rule::LinkWords { String::new() } else { [Some(words).filter(|w| !w.is_empty()), page].into_iter().flatten().collect::<Vec<_>>().join(" · ") };
            let shown = v["text"].as_str().or(v["name"].as_str()).unwrap_or("").to_string();
            out.push(Thing::new(v.to_string(), kind, if said.is_empty() { shown } else { said }));
        }
        out.extend(access_heads(&self.session.doc));
        out
    }

    fn mends(&self, rule: Rule) -> Option<(&'static str, &'static str)> {
        Some(match rule {
            Rule::Description => ("icons/accessibility.svg", phrase("Alt Text…")),
            Rule::Header => ("icons/box-align-top.svg", phrase("Repeat Header Rows")),
            Rule::Floating => ("icons/align-left.svg", phrase("In Line with Text")),
            Rule::Untitled => ("icons/heading.svg", phrase("Title")),
            _ => return None,
        })
    }
}

/// The document's headings, in its order.
fn access_heads(doc: &Document) -> Vec<access::Thing> {
    super::side::headings(doc).into_iter().map(|(level, title, pos)| access::Thing::new(json!({ "pos": pos }).to_string(), access::Kind::Heading(level as u8 + 1), title.chars().take(60).collect::<String>())).collect()
}

#[cfg(test)]
mod tests {
    use super::super::own;
    use super::{diagram_of, frame, known, object, svg_of, theme_of, thin};
    use crate::parts::diagram::{Diagram, LAYOUTS};
    use crate::parts::{icons, model3d};
    use wordcraft_doc::{Document, InlineObject, StoryRef};

    fn put(doc: &mut Document, o: InlineObject) {
        let at = doc.start_of(StoryRef::Body);
        doc.insert_object(&at, o, &Default::default()).unwrap();
    }

    fn first(doc: &Document) -> InlineObject {
        doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.clone()).next().expect("an object")
    }

    fn again(doc: &Document) -> Document {
        wordcraft_docx::read(&wordcraft_docx::write(doc).unwrap()).unwrap()
    }

    /// An icon is an SVG with its picture after two saves, in the colors it was given.
    #[test]
    fn an_icon_keeps_its_svg() {
        let mut doc = Document::new();
        let theme = theme_of(&doc);
        let svg = icons::recolored(&icons::named("heart").unwrap().svg(icons::Look::Lines), &icons::Colors { line: Some(crate::parts::Paint::slot(5)), ..Default::default() }, &theme).unwrap();
        let o = object(&mut doc, icons::piece_of(&svg, &frame("Graphic", "Heart", (72., 72.))).unwrap(), "Heart").unwrap();
        assert!(matches!(o, InlineObject::Image { w, h, .. } if (w, h) == (72., 72.)));
        put(&mut doc, o);
        crate::office_faces::leave("icon", "docx", &wordcraft_docx::write(&doc).unwrap());
        let mut now = again(&again(&doc));
        assert_eq!(svg_of(&now, &first(&now)).as_deref(), Some(svg.as_str()));
        // Larger, it is that still.
        if let Some(wordcraft_doc::Block::Para(p)) = now.body.first_mut().map(std::sync::Arc::make_mut) {
            if let InlineObject::Image { w, h, .. } = &mut p.objects[0] {
                (*w, *h) = (144., 144.);
            }
        }
        let now = again(&now);
        assert!(svg_of(&now, &first(&now)).is_some() && matches!(first(&now), InlineObject::Image { w, .. } if w == 144.));
    }

    /// Every layout goes into a document as Word's own parts, is drawn, is read back as itself, and is a group of shapes when it is made one.
    #[test]
    fn every_diagram_is_kept() {
        let mut shown = Document::new();
        for (n, l) in LAYOUTS.iter().enumerate() {
            let mut doc = Document::new();
            let theme = theme_of(&doc);
            let mut d = Diagram::new(l);
            d.set_text(0, "First");
            let o = object(&mut doc, thin(&d, &frame("Diagram", "", (432., 260.)), &theme).unwrap(), "A diagram").unwrap_or_else(|| panic!("{}", l.id));
            put(&mut doc, o);
            let doc = again(&doc);
            let InlineObject::Graphic { graphic, .. } = first(&doc) else { panic!("{}", l.id) };
            assert!(graphic.items.len() > 1, "{}: nothing is drawn", l.id);
            let source = graphic.source.clone().unwrap_or_else(|| panic!("{}: no parts", l.id));
            // Word has the definitions, and draws by its own only where the file has none.
            assert_eq!(source.refs.len(), 2, "{}: {:?}", l.id, source.refs);
            let got = diagram_of(&doc, &source, &theme).unwrap();
            // Said again with nothing changed, it is as thin.
            let kept: Vec<&str> = thin(&got, &frame("Diagram", "", (432., 260.)), &theme).unwrap().parts.iter().map(|p| p.rel.rsplit('/').next().unwrap()).collect();
            assert_eq!(kept, ["diagramData", "diagramDrawing"], "{}", l.id);
            assert_eq!((got.layout().id, got.items()[0].text.as_str()), (l.id, "First"));
            // On paper there is what was written and nothing else.
            let InlineObject::Graphic { graphic, .. } = first(&super::unasked(doc.clone())) else { panic!("{}", l.id) };
            let said: Vec<_> = graphic.items.iter().filter_map(|i| match i { wordcraft_doc::graphic::GraphicItem::Text { text, .. } => Some(text.trim()), _ => None }).filter(|t| t.chars().any(char::is_alphanumeric)).collect();
            assert!(said.iter().all(|t| *t == "First"), "{}: {said:?}", l.id);
            if n % 11 == 0 {
                let mut out = Document::new();
                let group = object(&mut out, d.to_shapes(&frame("Diagram", "", (432., 260.)), &theme).unwrap(), "").unwrap();
                assert!(matches!(&group, InlineObject::Group { children, .. } if children.len() > 1), "{}", l.id);
                crate::office_faces::leave(&format!("shapes{n}"), "docx", &{ let mut one = out.clone(); put(&mut one, group.clone()); wordcraft_docx::write(&one).unwrap() });
                assert!(out.parts.values().any(|p| p.blocks.iter().filter_map(|b| b.as_para()).any(|p| p.text == "First")), "{}: its words are gone", l.id);
                put(&mut out, group);
                assert!(matches!(first(&again(&out)), InlineObject::Group { .. }));
                let o = object(&mut shown, thin(&d, &frame("Diagram", "", (432., 260.)), &theme).unwrap(), "").unwrap();
                put(&mut shown, o);
            }
        }
        crate::office_faces::leave("diagrams", "docx", &wordcraft_docx::write(&shown).unwrap());
    }

    /// A model stands in a document as Word has one, a picture beside it, and is a model still after two saves.
    #[test]
    fn a_model_is_kept_with_its_picture() {
        let mut doc = Document::new();
        let path = std::env::temp_dir().join(format!("file-view-cube-{}.obj", std::process::id()));
        std::fs::write(&path, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nf 4 3 2 1\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n").unwrap();
        let m = model3d::Model::open(&path).unwrap().viewed("above-front-left").fitted((200., 200.));
        std::fs::remove_file(path).unwrap();
        let o = object(&mut doc, m.piece(&frame("3D Model", "A cube", m.size())).unwrap(), "A cube").unwrap();
        assert!(o.other().is_some_and(|o| o.requires == "am3d"));
        put(&mut doc, o);
        let bytes = wordcraft_docx::write(&doc).unwrap();
        crate::office_faces::leave("model", "docx", &bytes);
        let xml = { use std::io::Read as _; let mut t = String::new(); zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut t).unwrap(); t };
        assert!(xml.contains("Requires=\"am3d\"") && xml.contains("<am3d:model3d") && xml.contains("<mc:Fallback>"));
        let now = again(&again(&doc));
        let o = first(&now);
        let own = o.other().expect("a model").graphic.clone();
        let read = model3d::Model::read(&own.xml, &|id| super::bytes_of(&now, &own, id)).expect("its own part");
        assert_eq!(read.triangles(), m.triangles());
        assert!(matches!(&o, InlineObject::Image { media, .. } if now.media.contains_key(media)));
    }

    /// Every rule of the engine's check is one of the shared one's.
    #[test]
    fn every_rule_is_known() {
        let mut s = own::session(Document::new());
        s.run("insert.shape", &serde_json::json!({"kind": "star"})).unwrap();
        s.run("arrange.wrap", &serde_json::json!({"wrap": "square"})).unwrap();
        s.run("caret.docEnd", &serde_json::json!({})).unwrap();
        s.run("insert.table", &serde_json::json!({"rows": 2, "cols": 2})).unwrap();
        let rules: Vec<String> = wordcraft_engine::cmd::accessibility::check(&s.doc).iter().map(|v| v["rule"].as_str().unwrap().to_string()).collect();
        assert!(["altText", "floating", "docTitle"].iter().all(|r| rules.iter().any(|x| x == r)), "{rules:?}");
        assert!(rules.iter().all(|r| r == "headingOrder" || known(r).is_some()), "{rules:?}");
        for n in 0..14 {
            s.run("caret.docEnd", &serde_json::json!({})).unwrap();
            s.run("text.newParagraph", &serde_json::json!({})).unwrap();
            s.run("text.insert", &serde_json::json!({"text": format!("Eine sehr lange Überschrift mit vielen Wörtern darin, die Nummer {n}")})).unwrap();
            s.run("styles.apply", &serde_json::json!({"style": if n % 3 == 0 { "Heading1" } else { "Heading4" }})).unwrap();
            s.run("text.newParagraph", &serde_json::json!({})).unwrap();
            s.run("insert.shape", &serde_json::json!({"kind": "star"})).unwrap();
        }
        crate::office_faces::leave("many faults", "docx", &wordcraft_docx::write(&s.doc).unwrap());
    }
}
