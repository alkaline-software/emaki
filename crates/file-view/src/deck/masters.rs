//! The slide master and its layouts, edited where slides are. While they are, the pane has a deck of its own open over the person's (`Mastering`): its first slide is the master and each of the others a layout, so the list, the slide, its tools and its undo are what they are for any slide. What is done there is put into the person's deck as it is done (`mirror`), and the whole of it is one step to undo there.
//!
//! A layout's words are made of nothing but their looks: what is said of a line of a place for words there is said of its level, for every slide of the layout (`into_levels`).

use deckcraft_model::text::{LevelStyle, ListStyle, ParaProps, RunProps};
use deckcraft_model::{Layout, LayoutId, PhType, Placeholder, Slide};

use super::tools::Asked;
use super::*;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row, row_on, Hue, Set};

/// What is kept of the person's deck while its masters are edited.
pub(super) struct Mastering {
    /// Which of its masters, and the deck as it was.
    master: Which,
    was: Arc<Presentation>,
    /// The deck of its layouts as it was last put into the person's.
    seen: Arc<Presentation>,
    slide: usize,
}

/// Which master is edited: one of the slides', the one of their notes, or the one of the handouts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Which {
    Slides(usize),
    Notes,
    Handout,
}

/// The places on a sheet of notes, in PowerPoint's order. A handout has the ones that are no part of a slide.
const PAPER: [(&str, PhType, &str, &str); 6] = [
    ("header", PhType::Header, "icons/app-window.svg", phrase("Header")),
    ("date", PhType::Date, "icons/calendar.svg", phrase("Date")),
    ("image", PhType::SlideImage, "icons/presentation.svg", phrase("Slide Image")),
    ("body", PhType::Body, "icons/notes.svg", phrase("Body")),
    ("footer", PhType::Footer, "icons/panel-bottom.svg", phrase("Footer")),
    ("number", PhType::SlideNum, "icons/number-123.svg", phrase("Page Number")),
];

/// What each of them is called as a tool.
const PAPER_TOOLS: [&str; 6] = ["deck-paper-header", "deck-paper-date", "deck-paper-image", "deck-paper-body", "deck-paper-footer", "deck-paper-number"];

/// One of the places on a sheet, where PowerPoint puts it.
fn paper_place(kind: PhType, id: ShapeId, (w, h): (f64, f64)) -> Shape {
    let (idx, name, x, y, ww, hh) = match kind {
        PhType::Header => (0, "Header Placeholder", 0., 0., 0.4333, 0.05),
        PhType::Date => (1, "Date Placeholder", 0.5667, 0., 0.4333, 0.05),
        PhType::SlideImage => (2, "Slide Image Placeholder", 0.1, 0.125, 0.8, 0.3375),
        PhType::Body => (3, "Notes Placeholder", 0.1, 0.48, 0.8, 0.39375),
        PhType::Footer => (4, "Footer Placeholder", 0., 0.95, 0.4333, 0.05),
        _ => (5, "Slide Number Placeholder", 0.5667, 0.95, 0.4333, 0.05),
    };
    let words = |text: &str| Some(deckcraft_model::TextBody::from_text(text));
    let right = |mut t: deckcraft_model::TextBody| {
        t.paragraphs.iter_mut().for_each(|p| p.props.align = Some(deckcraft_model::text::Align::Right));
        t
    };
    let text = match kind {
        PhType::SlideImage => None,
        PhType::Body => Some(deckcraft_model::TextBody {
            paragraphs: [t("Click to edit Master text styles"), t("Second level"), t("Third level"), t("Fourth level"), t("Fifth level")].iter().enumerate().map(|(n, words)| deckcraft_model::Paragraph { level: n as u8, ..deckcraft_model::Paragraph::new(words) }).collect(),
            ..Default::default()
        }),
        PhType::Date | PhType::SlideNum => Some(right(Default::default())),
        _ => words(""),
    };
    let image = kind == PhType::SlideImage;
    Shape {
        id,
        name: format!("{name} {}", idx + 1),
        xfrm: Some(deckcraft_engine::geom::Xfrm::new(w * x, h * y, w * ww, h * hh)),
        ph: Some(Placeholder { kind, idx, size: (!image && kind != PhType::Header).then(|| "quarter".to_string()), ..Default::default() }),
        fill: image.then_some(deckcraft_model::Fill::None),
        line: image.then(|| deckcraft_model::Line::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::BLACK), 1.)),
        text,
        ..Default::default()
    }
}

/// The master of the notes or of the handouts as a deck of one sheet: the file's, or a plain one where it has none.
fn paper_opened(deck: &Presentation, which: Which) -> Option<Presentation> {
    let had = if which == Which::Notes { &deck.notes_master } else { &deck.handout_master };
    let mut out = Presentation { slides: vec![], masters: vec![], sections: vec![], custom_shows: vec![], show: Default::default(), raw_ext: None, slide_size: deck.notes_size, ..deck.clone() };
    let mut own = match had {
        Some(m) => (**m).clone(),
        None => {
            let id = deckcraft_model::MasterId(out.alloc_id());
            let shapes = PAPER.iter().filter(|p| which == Which::Notes || !matches!(p.1, PhType::SlideImage | PhType::Body)).map(|p| paper_place(p.1, ShapeId(out.alloc_id()), (deck.notes_size.width, deck.notes_size.height))).collect();
            Master { id, name: if which == Which::Notes { "Notes Master".into() } else { "Handout Master".into() }, theme: deck.masters.first()?.theme.clone(), shapes, ..Default::default() }
        }
    };
    own.layouts = vec![Layout { id: BARE, name: "bare".into(), show_master_shapes: true, ..Default::default() }];
    out.slides = vec![Arc::new(Slide { id: SlideId(own.id.0), layout: BARE, name: own.name.clone(), shapes: own.shapes.clone(), background: own.background.clone(), show_master_shapes: false, ..Default::default() })];
    out.masters = vec![Arc::new(own)];
    Some(out)
}

fn paper_closed(now: &Presentation) -> Option<Master> {
    let (own, first) = (now.masters.first()?, now.slides.first()?);
    Some(Master { layouts: Vec::new(), shapes: first.shapes.clone(), background: first.background.clone(), ..(**own).clone() })
}

/// The places a layout can be given, in PowerPoint's order.
const PLACES: [(&str, PhType, &str, &str); 7] = [
    ("content", PhType::Obj, "icons/layout-dashboard.svg", phrase("Content")),
    ("text", PhType::Body, "icons/typography.svg", phrase("Text")),
    ("picture", PhType::Picture, "icons/photo.svg", phrase("Picture")),
    ("chart", PhType::Chart, "icons/chart-pie.svg", phrase("Chart")),
    ("table", PhType::Table, "icons/insert-table.svg", phrase("Table")),
    ("smart", PhType::Diagram, "icons/sitemap.svg", phrase("Diagram")),
    ("media", PhType::Media, "icons/video.svg", phrase("Media")),
];

/// The layout every slide of the deck of layouts has: nothing on it, so each takes what it has not from the master alone.
const BARE: LayoutId = LayoutId(u32::MAX - 7);

/// A master and its layouts as a deck.
fn opened(deck: &Presentation, n: usize) -> Option<Presentation> {
    let master = deck.masters.get(n)?;
    let mut own = (**master).clone();
    own.layouts = vec![Layout { id: BARE, name: "bare".into(), show_master_shapes: true, ..Default::default() }];
    let first = Slide { id: SlideId(master.id.0), layout: BARE, name: master.name.clone(), shapes: master.shapes.clone(), background: master.background.clone(), show_master_shapes: false, ..Default::default() };
    let rest = master.layouts.iter().map(|l| Slide { id: SlideId(l.id.0), layout: BARE, name: l.name.clone(), shapes: l.shapes.clone(), background: l.background.clone(), show_master_shapes: l.show_master_shapes, ..Default::default() });
    let mut out = Presentation { slides: std::iter::once(first).chain(rest).map(Arc::new).collect(), masters: vec![Arc::new(own)], sections: vec![], custom_shows: vec![], show: Default::default(), ..deck.clone() };
    out.next_id = out.next_id.max(deck.next_id);
    Some(out)
}

/// The master and its layouts back from their deck, each layout with what it had that a slide has no place for.
fn closed(now: &Presentation, was: &Master) -> Option<Master> {
    let own = now.masters.first()?;
    let first = now.slides.first()?;
    let mut out = Master { layouts: Vec::new(), shapes: first.shapes.clone(), background: first.background.clone(), name: was.name.clone(), ..(**own).clone() };
    out.layouts = now
        .slides
        .iter()
        .skip(1)
        .map(|s| {
            let had = was.layouts.iter().find(|l| l.id.0 == s.id.0).cloned().unwrap_or_else(|| Layout { id: LayoutId(s.id.0), kind: LayoutType::Custom, preserve: true, ..Default::default() });
            Layout { name: s.name.clone(), shapes: s.shapes.clone(), background: s.background.clone(), show_master_shapes: s.show_master_shapes, ..had }
        })
        .collect();
    Some(out)
}

/// What the lines of a place for words say of themselves said of their levels, over what the levels had. Whether anything was.
fn into_levels(shape: &mut Shape, styles: Option<&mut ListStyle>) -> bool {
    let Some(body) = shape.text.as_mut().filter(|_| shape.ph.is_some()) else { return false };
    let mut said: Vec<(u8, LevelStyle)> = Vec::new();
    for p in &mut body.paragraphs {
        let mut run = RunProps::default();
        for r in p.runs.iter_mut() {
            let own = RunProps { lang: r.props.lang.clone(), ..Default::default() };
            let mut props = std::mem::replace(&mut r.props, own.clone());
            if props != own {
                props.lang = None;
                props.inherit(&run);
                run = props;
            }
        }
        let para = std::mem::take(&mut p.props);
        if run != RunProps::default() || para != ParaProps::default() {
            said.push((p.level, LevelStyle { para, run }));
        }
    }
    if said.is_empty() {
        return false;
    }
    let list = styles.unwrap_or(&mut body.list_style);
    for (level, mut new) in said {
        if let Some(old) = list.level(level) {
            new.para.inherit(&old.para);
            new.run.inherit(&old.run);
        }
        list.set(level, new);
    }
    true
}

/// Everything the deck of layouts is to be before it is looked at: looks said of levels, and the master the others stand on the one being made.
fn settled(deck: &mut Presentation) -> bool {
    let mut changed = false;
    let Some(mut master) = deck.masters.first().map(|m| (**m).clone()) else { return false };
    for n in 0..deck.slides.len() {
        let speaks = deck.slides[n].shapes.iter().any(|s| s.ph.is_some() && s.text.as_ref().is_some_and(|t| t.paragraphs.iter().any(|p| p.props != ParaProps::default() || p.runs.iter().any(|r| RunProps { lang: None, ..r.props.clone() } != RunProps::default()))));
        if !speaks {
            continue;
        }
        for shape in &mut Arc::make_mut(&mut deck.slides[n]).shapes {
            // A master's own title and words are the styles every slide begins from.
            let styles = match shape.ph_type() {
                Some(k) if n == 0 && k.is_title() => Some(&mut master.title_style),
                Some(PhType::Body | PhType::Obj) if n == 0 => Some(&mut master.body_style),
                _ => None,
            };
            changed |= into_levels(shape, styles);
        }
    }
    if let Some(first) = deck.slides.first() {
        if master.shapes != first.shapes || master.background != first.background {
            (master.shapes, master.background) = (first.shapes.clone(), first.background.clone());
        }
    }
    if deck.masters.first().is_some_and(|m| **m != master) {
        deck.masters[0] = Arc::new(master);
        changed = true;
    }
    changed
}

/// A master made for slides of one size on slides of another: everything stands where it did in the whole.
fn fitted_to(master: &mut Master, from: (f64, f64), to: (f64, f64)) {
    let (x, y) = (to.0 / from.0.max(1.), to.1 / from.1.max(1.));
    let lists = std::iter::once(&mut master.shapes).chain(master.layouts.iter_mut().map(|l| &mut l.shapes));
    for at in lists.flatten().filter_map(|s| s.xfrm.as_mut()) {
        (at.x, at.y, at.w, at.h) = (at.x * x, at.y * y, at.w * x, at.h * y);
    }
}

impl DeckPane {
    pub(super) fn mastering(&self) -> bool {
        self.mastering.is_some()
    }

    /// The person's deck, whatever is being edited.
    pub(super) fn whole(&self) -> Option<&DocState> {
        self.session.documents().first()
    }

    /// Into the master and its layouts, at the layout of the slide showing, or out of them.
    pub(super) fn master_turn(&mut self, cx: &mut Context<Self>) {
        if self.mastering() {
            return self.master_close(cx);
        }
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        let Some(st) = self.state() else { return };
        let layout = st.doc.slides.get(st.selection.slide).map(|s| s.layout);
        let n = layout.and_then(|l| st.doc.masters.iter().position(|m| m.layout(l).is_some())).unwrap_or(0);
        let at = layout.and_then(|l| st.doc.masters.get(n)?.layouts.iter().position(|x| x.id == l)).map_or(0, |n| n + 1);
        self.master_open(Which::Slides(n), at, cx);
    }

    /// Into one of the masters, out of it where it is the one open, or from one to the other.
    pub(super) fn master_to(&mut self, which: Which, cx: &mut Context<Self>) {
        let open = self.mastering.as_ref().map(|m| m.master);
        let same = |a: Which| a == which || matches!((a, which), (Which::Slides(_), Which::Slides(_)));
        if open.is_some_and(same) || (open.is_none() && matches!(which, Which::Slides(_))) {
            return self.master_turn(cx);
        }
        if open.is_some() {
            self.master_close(cx);
        }
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        if let Which::Slides(_) = which { self.master_turn(cx) } else { self.master_open(which, 0, cx) }
    }

    pub(super) fn mastering_of(&self, which: Which) -> bool {
        self.mastering.as_ref().is_some_and(|m| m.master == which)
    }

    /// What the page of tools of the master open is called.
    pub(super) fn master_said(&self) -> &'static str {
        match self.mastering.as_ref().map(|m| m.master) {
            Some(Which::Notes) => phrase("Notes Master"),
            Some(Which::Handout) => phrase("Handout Master"),
            _ => phrase("Slide Master"),
        }
    }

    /// Whether the master open is one of a sheet of paper.
    pub(super) fn on_paper(&self) -> bool {
        self.mastering.as_ref().is_some_and(|m| !matches!(m.master, Which::Slides(_)))
    }

    fn master_open(&mut self, n: Which, at: usize, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let (deck, slide) = (st.doc.clone(), st.selection.slide);
        let own = if let Which::Slides(n) = n { opened(&deck, n) } else { paper_opened(&deck, n) };
        let Some(own) = own else { return };
        self.played = None;
        self.session.add_document(DocState::new(own, None, String::new()));
        let _ = self.session.execute("slide.go", &json!({ "index": at }));
        let Some(seen) = self.state().map(|st| st.doc.clone()) else { return };
        self.mastering = Some(Mastering { master: n, was: deck, seen, slide });
        self.pages.follow(super::tools::Tab::Here, Some(true));
        self.after(cx);
        self.list_in_view();
    }

    pub(super) fn master_close(&mut self, cx: &mut Context<Self>) {
        self.mirror();
        let Some(m) = self.mastering.take() else { return };
        self.session.close_document(1);
        self.session.set_active(0);
        if let Some(st) = self.session.active_mut() {
            if !Arc::ptr_eq(&st.doc, &m.was) {
                st.history.undo.push(HistoryEntry { label: match m.master { Which::Slides(_) => "Slide Master", Which::Notes => "Notes Master", Which::Handout => "Handout Master" }.into(), doc: m.was, selection: st.selection.clone() });
                st.history.redo.clear();
            }
        }
        let _ = self.session.execute("slide.go", &json!({ "index": m.slide }));
        self.pages.follow(super::tools::Tab::Here, Some(false));
        self.after(cx);
        self.list_in_view();
    }

    /// What was done to the layouts put into the person's deck.
    pub(super) fn mirror(&mut self) {
        let Some(m) = self.mastering.as_ref() else { return };
        let (n, was) = (m.master, m.was.clone());
        let Some(st) = self.session.active_mut() else { return };
        if Arc::ptr_eq(&st.doc, &m.seen) || st.interaction.is_some() {
            return;
        }
        let mut now = (*st.doc).clone();
        // A sheet has no layouts whose words go by its levels.
        if matches!(n, Which::Slides(_)) && settled(&mut now) {
            st.doc = Arc::new(now);
        }
        let now = st.doc.clone();
        if let Some(m) = self.mastering.as_mut() {
            m.seen = now.clone();
        }
        // A deck whose layouts are as they were is the one it was.
        let (made, same) = match n {
            Which::Slides(n) => {
                let Some((master, own)) = was.masters.get(n).and_then(|own| Some((closed(&now, own)?, own))) else { return };
                let same = master == **own && now.slide_size == was.slide_size;
                (master, same)
            }
            paper => {
                let (Some(master), Some(plain)) = (paper_closed(&now), paper_opened(&was, paper).and_then(|p| paper_closed(&p))) else { return };
                // One only looked at is not put into a file that has none.
                let same = master.shapes == plain.shapes && master.background == plain.background && now.slide_size == was.notes_size;
                (master, same)
            }
        };
        if let Some(st) = self.session.documents().first().map(|d| d.doc.clone()) {
            let to = if same {
                was
            } else {
                let mut deck = (*was).clone();
                (deck.media, deck.next_id) = (now.media.clone(), now.next_id.max(deck.next_id));
                match n {
                    Which::Slides(n) => (deck.masters[n], deck.slide_size) = (Arc::new(made), now.slide_size),
                    Which::Notes => (deck.notes_master, deck.notes_size) = (Some(Arc::new(made)), now.slide_size),
                    Which::Handout => (deck.handout_master, deck.notes_size) = (Some(Arc::new(made)), now.slide_size),
                }
                Arc::new(deck)
            };
            if !Arc::ptr_eq(&to, &st) {
                self.session.set_active(0);
                if let Some(first) = self.session.active_mut() {
                    first.doc = to;
                    first.revision += 1;
                }
                self.session.set_active(1);
            }
        }
    }

    /// The tools of a sheet: which places it has, which way it lies, and out of it.
    fn paper_page(&self) -> Vec<Set<Self>> {
        let slide = self.slide_now();
        let has = |k: PhType| slide.is_some_and(|s| s.shapes.iter().any(|x| x.ph_type() == Some(k)));
        let notes = self.mastering.as_ref().is_some_and(|m| m.master == Which::Notes);
        let places = PAPER.iter().filter(|p| notes || !matches!(p.1, PhType::SlideImage | PhType::Body)).map(|(key, kind, icon, words)| does(PAPER_TOOLS[PAPER.iter().position(|p| p.0 == *key).unwrap_or(0)], icon, words, "master.paper", json!({ "kind": key })).lit(has(*kind))).collect();
        let lies = self.deck().is_some_and(|d| d.slide_size.width > d.slide_size.height);
        let way = |on: bool, icon: &'static str, words: &'static str| row_on("master.lies", json!({ "on": on }), icon, t(words), on == lies);
        vec![
            named(Hue::Lay, places),
            named(Hue::Look, vec![menu("deck-paper-way", "icons/rotate.svg", if notes { phrase("Notes Page Orientation") } else { phrase("Handout Orientation") }, vec![way(false, "icons/rectangle-vertical.svg", phrase("Portrait")), way(true, "icons/rectangle.svg", phrase("Landscape"))]).short(phrase("Orientation"))]),
            named(Hue::Plain, vec![call("deck-master-close", "icons/close.svg", phrase("Close Master View"), |this: &mut Self, _, cx| this.master_close(cx))]),
        ]
    }

    /// A place put on the sheet or taken off it.
    fn paper_turn(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(kind) = PAPER.iter().find(|p| p.0 == key).map(|p| p.1) else { return };
        self.as_one("Placeholder", |s| {
            s.edit(|deck, sel| {
                let (id, size) = (ShapeId(deck.alloc_id()), (deck.slide_size.width, deck.slide_size.height));
                let Some(slide) = deck.slides.first_mut().map(Arc::make_mut) else { return Ok(()) };
                let had = slide.shapes.len();
                slide.shapes.retain(|x| x.ph_type() != Some(kind));
                (sel.shapes, sel.text) = (Vec::new(), None);
                if slide.shapes.len() == had {
                    slide.shapes.push(paper_place(kind, id, size));
                    sel.shapes = vec![id];
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    /// The sheet on its side or upright, what is on it standing where it stood, by parts of it.
    fn paper_lies(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.deck().is_none_or(|d| (d.slide_size.width > d.slide_size.height) == on) {
            return;
        }
        self.as_one("Orientation", |s| {
            s.edit(|deck, _| {
                let was = (deck.slide_size.width, deck.slide_size.height);
                (deck.slide_size.width, deck.slide_size.height) = (was.1, was.0);
                let (x, y) = (was.1 / was.0, was.0 / was.1);
                let Some(slide) = deck.slides.first_mut().map(Arc::make_mut) else { return Ok(()) };
                for (kind, at) in slide.shapes.iter_mut().filter_map(|s| Some((s.ph_type(), s.xfrm.as_mut()?))) {
                    let mid = at.x + at.w / 2.;
                    (at.x, at.y, at.w, at.h) = (at.x * x, at.y * y, at.w * x, at.h * y);
                    // The slide's picture keeps its form.
                    if kind == Some(PhType::SlideImage) {
                        let form = (at.w / x) / (at.h / y);
                        at.w = at.h * form;
                        at.x = mid * x - at.w / 2.;
                    }
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    pub(super) fn master_page(&self) -> Vec<Set<Self>> {
        if self.on_paper() {
            return self.paper_page();
        }
        let first = self.slide() == 0;
        let slide = self.slide_now();
        let has = |k: PhType| slide.is_some_and(|s| s.shapes.iter().any(|x| x.ph_type().is_some_and(|p| p == k || (k == PhType::Title && p.is_title()))));
        let foot = has(PhType::Date) || has(PhType::Footer) || has(PhType::SlideNum);
        let used = slide.is_some_and(|s| self.whole().is_some_and(|d| d.doc.slides.iter().any(|x| x.layout.0 == s.id.0)));
        let many = self.deck().map_or(0, |d| d.slides.len()) > 2;
        let masters: Vec<Entry> = self.whole().map(|d| d.doc.masters.iter().enumerate().map(|(n, m)| row_on("master.go", json!({ "n": n }), "icons/layout-template.svg", if m.name.trim().is_empty() { m.theme.name.clone() } else { m.name.clone() }, self.mastering.as_ref().is_some_and(|x| x.master == Which::Slides(n)))).collect()).unwrap_or_default();
        let lone = masters.len() < 2;
        let stood_on = self.whole().zip(self.mastering.as_ref()).is_some_and(|(d, m)| matches!(m.master, Which::Slides(n) if d.doc.masters.get(n).is_some_and(|own| d.doc.slides.iter().any(|s| own.layout(s.layout).is_some()))));
        vec![
            named(Hue::Put, vec![
                call("deck-layout-new", "icons/slide-plus.svg", phrase("Insert Layout"), |this: &mut Self, _, cx| this.layout_new(cx)),
                call("deck-layout-name", "icons/pencil.svg", phrase("Rename Layout"), |this: &mut Self, w, cx| this.ask(Asked::LayoutName, "deck-layout-name", w, cx)).short(phrase("Rename")).live(!first),
                call("deck-master-new", "icons/layout-template.svg", phrase("Insert Slide Master"), |this: &mut Self, _, cx| this.master_new(cx)).short(phrase("Slide Master")),
                does("deck-layout-gone", "icons/trash.svg", phrase("Delete Layout"), "slide.delete", json!({})).short(phrase("Delete")).live(!first && !used && many),
            ]),
            named(Hue::Lay, vec![
                menu("deck-holder", "icons/square-dashed.svg", phrase("Insert Placeholder"), PLACES.iter().map(|(key, _, icon, words)| row("master.place", json!({ "kind": key }), icon, t(words))).collect()).live(!first),
                does("deck-holder-title", "icons/heading.svg", phrase("Title|placeholder"), "master.title", json!({})).lit(has(PhType::Title)),
                does("deck-holder-foot", "icons/panel-bottom.svg", phrase("Footers"), "master.foot", json!({})).lit(foot),
            ]),
            named(Hue::Look, vec![
                menu("deck-master-which", "icons/stack-2.svg", phrase("Slide Masters"), masters).live(!lone),
                call("deck-master-gone", "icons/trash.svg", phrase("Delete Master"), |this: &mut Self, _, cx| this.master_gone(cx)).live(!lone && !stood_on),
            ]),
            named(Hue::Plain, vec![call("deck-master-close", "icons/close.svg", phrase("Close Master View"), |this: &mut Self, _, cx| this.master_close(cx))]),
        ]
    }

    /// One of the commands of the masters. Whether it was one, or is none a layout has.
    pub(super) fn master_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        if !self.mastering() {
            return false;
        }
        match cmd {
            "master.paper" => self.paper_turn(with["kind"].as_str().unwrap_or_default(), cx),
            "master.lies" => self.paper_lies(with["on"] == true, cx),
            // A sheet of notes is one alone.
            "slide.new" | "slide.delete" | "slide.duplicate" | "design.slideSize" if self.on_paper() => {}
            "slide.new" => self.layout_new(cx),
            "slide.delete" if self.slide() == 0 || self.deck().is_some_and(|d| d.slides.len() < 3) => {}
            "slide.delete" => {
                let used = |id: SlideId| self.whole().is_some_and(|d| d.doc.slides.iter().any(|x| x.layout.0 == id.0));
                if self.state().is_some_and(|st| st.selection.slides.iter().chain(st.current_slide().map(|s| &s.id)).any(|id| used(*id))) {
                    cx.emit(DeckEvent::Said(t("A layout that slides have cannot be deleted.").into()));
                } else {
                    self.run("slide.delete", json!({}), cx);
                }
            }
            "master.place" => {
                let kind = PLACES.iter().find(|p| with["kind"] == p.0).map_or(PhType::Obj, |p| p.1);
                self.place_new(kind, cx);
            }
            "master.go" => {
                if let Some(n) = with["n"].as_u64() {
                    self.master_go(n as usize, cx);
                }
            }
            "master.title" => self.holders_turn(&[PhType::Title], cx),
            "master.foot" => self.holders_turn(&[PhType::Date, PhType::Footer, PhType::SlideNum], cx),
            // What a layout has none of.
            _ if ["transition.", "animation.", "section.", "comment.", "show.", "clip.", "record."].iter().any(|p| cmd.starts_with(p)) || matches!(cmd, "slide.layout" | "slide.hide" | "slide.reset" | "design.headerFooter") => {}
            _ => return false,
        }
        true
    }

    /// Another of the deck's masters opened in the place of this one.
    fn master_go(&mut self, n: usize, cx: &mut Context<Self>) {
        self.master_close(cx);
        self.master_open(Which::Slides(n), 0, cx);
    }

    /// A master of its own beside those there are, plain, and opened.
    fn master_new(&mut self, cx: &mut Context<Self>) {
        self.master_close(cx);
        self.as_one("Insert Slide Master", |s| {
            s.edit(|deck, _| {
                let Some(mut plain) = fresh() else { return Ok(()) };
                let (from, to) = ((plain.slide_size.width, plain.slide_size.height), (deck.slide_size.width, deck.slide_size.height));
                if let Some(master) = plain.masters.first_mut().map(Arc::make_mut) {
                    fitted_to(master, from, to);
                    let n = deck.masters.iter().filter(|m| m.name.ends_with(t("Custom Design"))).count();
                    master.name = if n == 0 { t("Custom Design").into() } else { format!("{} {}", n, t("Custom Design")) };
                    master.theme.name = master.name.clone();
                    super::design::bring(deck, master, &plain.media);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
        let n = self.deck().map_or(1, |d| d.masters.len()) - 1;
        self.master_open(Which::Slides(n), 0, cx);
    }

    /// The master showing taken out, where no slide stands on it.
    fn master_gone(&mut self, cx: &mut Context<Self>) {
        let Some(Which::Slides(n)) = self.mastering.as_ref().map(|m| m.master) else { return };
        self.master_close(cx);
        self.as_one("Delete Master", |s| {
            s.edit(|deck, _| {
                if deck.masters.len() > 1 && n < deck.masters.len() && !deck.slides.iter().any(|x| deck.masters[n].layout(x.layout).is_some()) {
                    deck.masters.remove(n);
                }
                Ok(())
            })
            .is_ok()
        }, cx);
        self.master_open(Which::Slides(0), 0, cx);
    }

    /// A layout with the master's title and its foot, after the one showing.
    fn layout_new(&mut self, cx: &mut Context<Self>) {
        let at = self.slide() + 1;
        self.as_one("Insert Layout", |s| {
            s.edit(|deck, sel| {
                let id = SlideId(deck.alloc_id());
                let own: Vec<Shape> = deck.slides.first().map(|m| m.shapes.iter().filter(|x| x.ph_type().is_some_and(|k| k.is_title() || k.is_footer_kind())).cloned().collect()).unwrap_or_default();
                let shapes = own.into_iter().map(|x| Shape { id: ShapeId(deck.alloc_id()), xfrm: None, fill: None, line: None, ..x }).collect();
                let at = at.min(deck.slides.len());
                deck.slides.insert(at, Arc::new(Slide { id, layout: BARE, name: t("Custom Layout").into(), shapes, ..Default::default() }));
                (sel.slide, sel.slides, sel.shapes, sel.text) = (at, vec![id], Vec::new(), None);
                Ok(())
            })
            .is_ok()
        }, cx);
        self.list_in_view();
    }

    /// A place of a kind put on the layout, with the words that say what goes there.
    fn place_new(&mut self, kind: PhType, cx: &mut Context<Self>) {
        self.as_one("Insert Placeholder", |s| {
            s.edit(|deck, sel| {
                let (id, size) = (ShapeId(deck.alloc_id()), deck.slide_size);
                let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Ok(()) };
                let idx = slide.shapes.iter().filter_map(|x| x.ph.as_ref().map(|p| p.idx)).filter(|n| *n < 1000).max().unwrap_or(0).max(9) + 1;
                let text = match kind {
                    PhType::Obj | PhType::Body => deckcraft_model::TextBody {
                        paragraphs: [t("Click to edit Master text styles"), t("Second level"), t("Third level"), t("Fourth level"), t("Fifth level")].iter().enumerate().map(|(n, words)| deckcraft_model::Paragraph { level: n as u8, ..deckcraft_model::Paragraph::new(words) }).collect(),
                        ..Default::default()
                    },
                    _ => Default::default(),
                };
                let n = slide.shapes.len() as f64 % 5. * 12.;
                let name = PLACES.iter().find(|p| p.1 == kind).map_or("", |p| p.3);
                slide.shapes.push(Shape {
                    id,
                    name: format!("{name} Placeholder {}", idx - 1),
                    xfrm: Some(deckcraft_engine::geom::Xfrm::new(size.width * 0.3 + n, size.height * 0.32 + n, size.width * 0.4, size.height * 0.4)),
                    ph: Some(Placeholder { kind, idx, size: Some("quarter".into()), ..Default::default() }),
                    text: Some(text),
                    ..Default::default()
                });
                (sel.shapes, sel.text) = (vec![id], None);
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    /// Places of these kinds taken away where the layout has any, and given it from the master where it has none.
    fn holders_turn(&mut self, kinds: &[PhType], cx: &mut Context<Self>) {
        let is = |x: &Shape| x.ph_type().is_some_and(|k| kinds.contains(&k) || (k.is_title() && kinds.contains(&PhType::Title)));
        let size = self.deck().map(|d| d.slide_size).unwrap_or_default();
        self.as_one("Placeholder", |s| {
            s.edit(|deck, sel| {
                let from: Vec<Shape> = deck.slides.first().map(|m| m.shapes.iter().filter(|x| is(x)).cloned().collect()).unwrap_or_default();
                let ids: Vec<ShapeId> = kinds.iter().map(|_| ShapeId(deck.alloc_id())).collect();
                let first = sel.slide == 0;
                let Some(slide) = deck.slides.get_mut(sel.slide).map(Arc::make_mut) else { return Ok(()) };
                if slide.shapes.iter().any(is) {
                    slide.shapes.retain(|x| !is(x));
                    (sel.shapes, sel.text) = (Vec::new(), None);
                    return Ok(());
                }
                for (n, (kind, id)) in kinds.iter().zip(ids).enumerate() {
                    let own = from.iter().find(|x| x.ph_type() == Some(*kind)).cloned();
                    let (w, h) = (size.width, size.height);
                    let place = if *kind == PhType::Title { (w * 0.07, h * 0.05, w * 0.86, h * 0.19) } else { (w * [0.07, 0.33, 0.7][n % 3], h * 0.93, w * [0.23, 0.34, 0.23][n % 3], h * 0.05) };
                    slide.shapes.push(Shape {
                        id,
                        name: format!("{} Placeholder {}", kind.prompt(), n + 1),
                        ph: Some(own.as_ref().and_then(|x| x.ph.clone()).unwrap_or(Placeholder { kind: *kind, idx: if *kind == PhType::Title { 0 } else { 10 + n as u32 }, ..Default::default() })),
                        // The master's own say where they stand; a layout's stand where those do.
                        xfrm: (first || own.is_none()).then(|| deckcraft_engine::geom::Xfrm::new(place.0, place.1, place.2, place.3)),
                        text: Some(own.and_then(|x| x.text).unwrap_or_else(|| deckcraft_model::TextBody::from_text(if *kind == PhType::Title { t("Click to edit Master title style") } else { "" }))),
                        ..Default::default()
                    });
                }
                Ok(())
            })
            .is_ok()
        }, cx);
    }

    pub(super) fn layout_named(&mut self, name: String, cx: &mut Context<Self>) {
        if name.is_empty() {
            return;
        }
        self.run("slide.rename", json!({ "name": name }), cx);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    /// The deck given a layout of its own, made as the tools make one, with a slide of it.
    pub(crate) fn with_a_layout(s: &mut Session) {
        let deck = s.doc().unwrap().doc.clone();
        let mut own = opened(&deck, 0).unwrap();
        let id = SlideId(own.alloc_id());
        let place = |own: &mut Presentation, kind: PhType, idx: u32, x: f64| Shape { id: ShapeId(own.alloc_id()), name: format!("Placeholder {idx}"), ph: Some(Placeholder { kind, idx, ..Default::default() }), xfrm: Some(deckcraft_engine::geom::Xfrm::new(x, 150., 360., 300.)), text: Some(if kind == PhType::Obj { deckcraft_model::TextBody::from_text("Click to edit Master text styles") } else { Default::default() }), ..Default::default() };
        let mut shapes: Vec<Shape> = own.slides[0].shapes.iter().filter(|x| x.ph_type().is_some_and(|k| k.is_title() || k.is_footer_kind())).cloned().collect();
        for x in &mut shapes {
            (x.id, x.xfrm) = (ShapeId(own.alloc_id()), None);
        }
        shapes.extend([place(&mut own, PhType::Obj, 13, 60.), place(&mut own, PhType::Picture, 14, 480.)]);
        own.slides.insert(1, Arc::new(Slide { id, layout: BARE, name: "Two Halves".into(), shapes, ..Default::default() }));
        settled(&mut own);
        let master = closed(&own, &deck.masters[0]).unwrap();
        s.edit(|d, _| {
            d.masters[0] = Arc::new(master);
            d.next_id = own.next_id;
            Ok(())
        })
        .unwrap();
        s.execute("slide.new", &json!({"layout": "Two Halves", "title": "A layout of its own"})).unwrap();
    }

    /// The master of the notes and the one of the handouts: made where a file has none, changed where it has one, and the rest of the file as it was.
    #[test]
    fn the_masters_of_paper_go_into_the_file() {
        let bytes = deckcraft_pptx::export(&deckcraft_model::defaults::blank_presentation(deckcraft_engine::geom::Size::new(960., 540.), Default::default(), true)).unwrap();
        let read = deckcraft_pptx::import(&bytes).unwrap();
        let base = keep::Base::of(Arc::new(bytes), &read).unwrap();
        assert!(read.notes_master.is_none() && read.handout_master.is_none());
        let mut deck = read.clone();
        for which in [Which::Notes, Which::Handout] {
            let mut own = paper_opened(&deck, which).unwrap();
            assert_eq!(own.slides[0].shapes.len(), if which == Which::Notes { 6 } else { 4 });
            let slide = Arc::make_mut(&mut own.slides[0]);
            slide.shapes[0].text = Some(deckcraft_model::TextBody::from_text("Our notes"));
            slide.shapes.retain(|s| s.ph_type() != Some(PhType::Footer));
            let made = Some(Arc::new(paper_closed(&own).unwrap()));
            deck.next_id = own.next_id;
            if which == Which::Notes { deck.notes_master = made } else { deck.handout_master = made }
        }
        deck.notes_size = deckcraft_engine::geom::Size::new(720., 540.);
        let (out, _) = base.write(&deck, &Default::default(), "pptx").unwrap();
        if let Some(dir) = std::env::var_os("FILE_VIEW_PIECES") {
            std::fs::write(std::path::Path::new(&dir).join("paper.pptx"), &out).unwrap();
        }
        let back = deckcraft_pptx::import(&out).unwrap();
        assert_eq!((back.notes_size.width, back.notes_size.height), (720., 540.));
        for (m, n) in [(&back.notes_master, 5), (&back.handout_master, 3)] {
            let m = m.as_ref().expect("a master in the file");
            assert_eq!((m.shapes.len(), m.shapes[0].text.as_ref().unwrap().text().as_str()), (n, "Our notes"));
        }
        // Changed again it is the same part, and what is not changed stays letter for letter.
        let kept = keep::Base::of(Arc::new(out.clone()), &back).unwrap();
        assert!(kept.write(&back, &Default::default(), "pptx").unwrap().0 == out);
        let mut again = back.clone();
        let at = Arc::make_mut(again.notes_master.as_mut().unwrap()).shapes[0].xfrm.as_mut().unwrap();
        at.x += 30.;
        let x = at.x;
        let (next, _) = kept.write(&again, &Default::default(), "pptx").unwrap();
        let (a, b) = (crate::parts::sample::read(&out), crate::parts::sample::read(&next));
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
        assert_eq!(a.iter().filter(|(k, v)| b[*k] != **v).map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["ppt/notesMasters/notesMaster1.xml"]);
        assert!((deckcraft_pptx::import(&next).unwrap().notes_master.unwrap().shapes[0].xfrm.unwrap().x - x).abs() < 0.01);
    }

    #[test]
    fn a_master_opened_and_closed_is_the_one_it_was() {
        let s = Session::with_new();
        let deck = s.doc().unwrap().doc.clone();
        let mut own = opened(&deck, 0).unwrap();
        assert_eq!(own.slides.len(), deck.masters[0].layouts.len() + 1);
        settled(&mut own);
        let back = closed(&own, &deck.masters[0]).unwrap();
        assert_eq!(back.layouts, deck.masters[0].layouts);
        assert_eq!((back.shapes.len(), &back.title_style, &back.theme), (deck.masters[0].shapes.len(), &deck.masters[0].title_style, &deck.masters[0].theme));
    }

    #[test]
    fn a_look_on_a_layout_is_every_slides_of_it() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "T", "body": "one"})).unwrap();
        let deck = s.doc().unwrap().doc.clone();
        let mut own = Session::new();
        own.add_document(DocState::new(opened(&deck, 0).unwrap(), None, String::new()));
        let size = |deck: &Presentation| {
            let slide = &deck.slides[1];
            let ctx = deckcraft_model::resolve::Ctx::for_slide(deck, slide).unwrap();
            let title = slide.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap();
            let p = &title.text.as_ref().unwrap().paragraphs[0];
            deckcraft_model::resolve::run(&ctx, title, p, &p.runs[0].props).size
        };
        for (n, want) in [(0, 61.), (2, 33.)] {
            own.execute("slide.go", &json!({ "index": n })).unwrap();
            let title = own.doc().unwrap().shapes().iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap().id.0;
            own.execute("text.edit", &json!({ "id": title })).unwrap();
            if own.doc().unwrap().shape(ShapeId(title)).unwrap().text.as_ref().is_none_or(|t| t.is_empty()) {
                own.execute("text.insert", &json!({"text": "Title"})).unwrap();
            }
            own.execute("text.selectAll", &json!({})).unwrap();
            own.execute("format.size", &json!({ "size": want })).unwrap();
            let mut now = (*own.doc().unwrap().doc).clone();
            assert!(settled(&mut now));
            own.edit(|d, _| {
                *d = now.clone();
                Ok(())
            })
            .unwrap();
            let mut all = (*deck).clone();
            all.masters[0] = Arc::new(closed(&now, &deck.masters[0]).unwrap());
            // The layout of the slide's own kind is the second after the master.
            assert_eq!(all.masters[0].layouts[1].id, all.slides[1].layout);
            assert_eq!(size(&all), Some(want));
        }
    }
}
