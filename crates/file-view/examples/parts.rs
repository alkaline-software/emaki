//! What Word, Excel and PowerPoint share (`src/parts/`), each by itself: a
//! page things are put on, with the tools of each and no document behind it.
//! It is what a host writes to take them in (`docs/parts.md`), and no more.
//!
//!     cargo run --locked -p file-view --example parts
//!
//! For a script, `PARTS_GO` has steps, one after another
//! (`wait=500;icons;icons.find=heart;icons.pick=heart;icons.done;shot=/tmp/a.png;quit`),
//! and `PARTS_WRITE=<a folder>` writes a deck, a workbook and a document
//! with one of each in it, for Office to open, and ends.

use std::rc::Rc;
use std::time::Duration;

use file_view::i18n::phrase;
use file_view::menu::{Entry, Menus};
use file_view::office_ui::{Lit, Picked, Picker};
use file_view::parts::access::{self, AccessPane, AccessPaneEvent};
use file_view::parts::cutout::{self, CutoutEvent, CutoutView};
use file_view::parts::diagram::{self, Diagram, DiagramCard, DiagramPicked, Gallery, Layout, TextPane, TextPaneEvent, LAYOUTS};
use file_view::parts::equation::{self, Equation, EquationEvent, EquationView};
use file_view::parts::icons::{self, IconsCard, IconsPicked, Look};
use file_view::parts::model3d::{self, Model, ModelEvent, ModelView};
use file_view::parts::thesaurus::{ThesaurusCard, ThesaurusPicked};
use file_view::parts::{draw, sample, Frame, Home, Paint, Piece, Theme};
use file_view::ribbon::{self, call, does, menu, named, row, set, Hue, Kept, Ribbon, Set};
use file_view::scroll::{router, Scrollers};
use file_view::widgets::Anchors;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{ActiveTheme as _, Root};
use serde_json::{json, Value};

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(file_view::load(path).or_else(|| ::icons::load(path)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(::icons::list(path).into_iter().map(Into::into).collect())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Insert,
    Review,
    Here,
}

/// A thing on the page.
#[derive(Clone)]
enum Thing {
    Icon { svg: String },
    Equation(Equation),
    Diagram(Diagram),
    Picture(cutout::Cutout),
    Model(Model),
}

struct Put {
    thing: Thing,
    /// Its box on the page, in points.
    at: (f32, f32),
    size: (f32, f32),
    picture: Option<std::sync::Arc<RenderImage>>,
}

struct Board {
    pages: Kept<Tab>,
    anchors: Anchors,
    menus: Menus,
    picker: Entity<Picker>,
    scrollers: Rc<Scrollers>,
    focus: FocusHandle,
    puts: Vec<Put>,
    chosen: Option<usize>,
    /// The box the equation is written in: a press outside lets go of it before the equation is given.
    writing: Option<usize>,
    icons: Entity<IconsCard>,
    equation: Entity<EquationView>,
    now: Rc<std::cell::Cell<equation::Now>>,
    card: Entity<DiagramCard>,
    pane: Entity<TextPane>,
    cutout: Entity<CutoutView>,
    model: Entity<ModelView>,
    words: Entity<ThesaurusCard>,
    access: Entity<AccessPane>,
    said: SharedString,
}

const PAGE: (f32, f32) = (900., 560.);

fn theme() -> Theme {
    Theme::default()
}

fn frame(home: Home, id: u32, put: &Put) -> Frame {
    let (name, alt) = match &put.thing {
        Thing::Icon { .. } => ("Graphic", "An icon".to_string()),
        Thing::Equation(e) => ("TextBox", e.said()),
        Thing::Diagram(_) => ("Diagram", "A diagram".into()),
        Thing::Picture(_) => ("Picture", "A picture".into()),
        Thing::Model(_) => ("3D Model", "A model".into()),
    };
    Frame { home, id, name: format!("{name} {id}"), alt, at: put.at, size: put.size }
}

fn piece(home: Home, id: u32, put: &Put) -> Option<Piece> {
    let frame = frame(home, id, put);
    match &put.thing {
        Thing::Icon { svg } => icons::piece_of(svg, &frame),
        Thing::Equation(e) => e.piece(&frame, &theme()),
        Thing::Diagram(d) => d.piece(&frame, &theme()),
        Thing::Picture(c) => c.piece(&frame),
        Thing::Model(m) => m.piece(&frame),
    }
}

impl Board {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let icons = cx.new(|cx| IconsCard::new(window, cx));
        let equation = cx.new(|cx| EquationView::new(window, cx));
        let card = cx.new(|cx| DiagramCard::new(window, cx));
        let pane = cx.new(|cx| TextPane::new(window, cx));
        let cutout = cx.new(|cx| CutoutView::new(window, cx));
        let model = cx.new(|cx| ModelView::new(window, cx));
        let words = cx.new(|cx| ThesaurusCard::new(window, cx));
        let access = cx.new(|cx| AccessPane::new(window, cx));
        let picker = cx.new(|cx| Picker::new(window, cx));
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        cx.observe(&equation, |_, _, cx| cx.notify()).detach();
        cx.observe(&card, |_, _, cx| cx.notify()).detach();
        cx.observe(&pane, |_, _, cx| cx.notify()).detach();
        cx.observe(&cutout, |_, _, cx| cx.notify()).detach();
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.observe(&access, |_, _, cx| cx.notify()).detach();
        cx.observe(&picker, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&icons, window, |this, _, e: &IconsPicked, window, cx| {
            for (n, (icon, look)) in e.icons.iter().enumerate() {
                this.put(Thing::Icon { svg: icon.svg(*look) }, (96. + 90. * n as f32, 96.), (72., 72.), window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&equation, window, |this, view, e: &EquationEvent, window, cx| match e {
            EquationEvent::Changed => {
                let size = view.update(cx, |v, _| v.measured());
                if let Some(put) = this.writing.and_then(|c| this.puts.get_mut(c)) {
                    put.size = (size.0 + 14.4, size.1 + 7.2);
                }
                cx.notify();
            }
            EquationEvent::Done(e) => {
                let Some(n) = this.writing.take().filter(|n| *n < this.puts.len()) else { return };
                let after = this.chosen;
                if e.is_empty() {
                    this.puts.remove(n);
                    return this.choose(after.filter(|c| *c != n).map(|c| c - usize::from(c > n)), window, cx);
                }
                this.chosen = Some(n);
                this.change(Thing::Equation(e.clone()), window, cx);
                this.choose(after, window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&card, window, |this, _, e: &DiagramPicked, window, cx| {
            let Some(mut d) = this.diagram_here() else {
                if let DiagramPicked::Layout(l) = e {
                    this.put(Thing::Diagram(Diagram::new(l)), (290., 90.), (480., 320.), window, cx);
                }
                return;
            };
            match e {
                DiagramPicked::Layout(l) => d.set_layout(l),
                DiagramPicked::Colors(id) => d.set_colors(id),
                DiagramPicked::Style(id) => d.set_style(id),
            }
            this.change(Thing::Diagram(d), window, cx);
        })
        .detach();
        cx.subscribe_in(&pane, window, |this, _, e: &TextPaneEvent, window, cx| match e {
            TextPaneEvent::Changed(d) => this.change(Thing::Diagram(d.clone()), window, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&cutout, window, |this, _, e: &CutoutEvent, window, cx| match e {
            CutoutEvent::Changed => cx.notify(),
            CutoutEvent::Done(c) => this.change(Thing::Picture(c.clone()), window, cx),
            CutoutEvent::Said(words) => {
                this.said = words.clone();
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&model, window, |this, _, e: &ModelEvent, window, cx| match e {
            ModelEvent::Turned(m) => {
                // Its middle stays where it was.
                if let Some(put) = this.chosen.and_then(|c| this.puts.get_mut(c)) {
                    let size = m.size();
                    put.at = (put.at.0 + (put.size.0 - size.0) / 2., put.at.1 + (put.size.1 - size.1) / 2.);
                    put.size = size;
                }
                this.change(Thing::Model(m.clone()), window, cx)
            }
        })
        .detach();
        cx.subscribe(&words, |this, _, e: &ThesaurusPicked, cx| {
            this.said = e.word.clone();
            cx.notify();
        })
        .detach();
        cx.subscribe(&access, |this, _, e: &AccessPaneEvent, cx| {
            if let AccessPaneEvent::Go(at) = e {
                this.said = format!("go to {at}").into();
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&picker, window, |this, _, e: &Picked, window, cx| this.colored(e.what, &e.key, window, cx)).detach();
        let now = equation.read(cx).now();
        Board { pages: Kept::new(Tab::Insert), anchors: Default::default(), menus: Default::default(), picker, scrollers: Default::default(), focus: cx.focus_handle(), puts: Vec::new(), chosen: None, writing: None, icons, equation, now, card, pane, cutout, model, words, access, said: "".into() }
    }

    fn draw(put: &Put, scale: f32) -> Option<std::sync::Arc<RenderImage>> {
        match &put.thing {
            Thing::Icon { svg } => draw::svg_image(svg, (put.size.0 * scale) as u32),
            Thing::Equation(e) => e.drawn(put.size.0.max(400.), scale, 0).and_then(|d| draw::shown(d.picture)),
            Thing::Diagram(d) => d.shot(put.size, &theme(), scale, true).and_then(draw::shown),
            Thing::Picture(c) => c.shown().and_then(draw::shown),
            Thing::Model(m) => m.picture(((put.size.0 * scale) as u32, (put.size.1 * scale) as u32)).and_then(draw::shown),
        }
    }

    fn put(&mut self, thing: Thing, at: (f32, f32), size: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let mut put = Put { thing, at, size, picture: None };
        put.picture = Self::draw(&put, window.scale_factor());
        self.puts.push(put);
        self.choose(Some(self.puts.len() - 1), window, cx);
    }

    /// The thing chosen is this now.
    fn change(&mut self, thing: Thing, window: &mut Window, cx: &mut Context<Self>) {
        let Some(put) = self.chosen.and_then(|c| self.puts.get_mut(c)) else { return };
        put.thing = thing;
        put.picture = Self::draw(put, window.scale_factor());
        if let Thing::Equation(e) = &put.thing {
            put.size = e.boxed(700.);
        }
        self.choose(self.chosen, window, cx);
    }

    fn choose(&mut self, chosen: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = chosen;
        let diagram = self.diagram_here();
        self.pane.update(cx, |p, cx| p.show(diagram, window, cx));
        self.pages.follow(Tab::Here, Some(chosen.is_some()));
        cx.notify();
    }

    fn here(&self) -> Option<&Put> {
        self.puts.get(self.chosen?)
    }

    fn diagram_here(&self) -> Option<Diagram> {
        match &self.here()?.thing {
            Thing::Diagram(d) => Some(d.clone()),
            _ => None,
        }
    }

    fn under(&self, tool: &str) -> Bounds<Pixels> {
        self.anchors.borrow().get(tool).copied().unwrap_or_default()
    }

    fn write_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Thing::Equation(e)) = self.here().map(|p| p.thing.clone()) {
            self.writing = self.chosen;
            self.equation.update(cx, |v, cx| v.open(&e, 700., 0, window, cx));
        }
    }

    /// A palette under a tool, for an icon's fill or its outline.
    fn palette(&mut self, tool: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        use file_view::office_ui::Card;
        let Some(Thing::Icon { svg }) = self.here().map(|p| &p.thing) else { return };
        let now = icons::colors_of(svg);
        let under = self.under(tool);
        let card = Card::Colors(file_view::parts::palette(&theme(), if tool == "part-icon-fill" { now.fill } else { now.line }, None));
        self.picker.update(cx, |p, cx| p.open(tool, under, card, window, cx));
    }

    fn colored(&mut self, what: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Thing::Icon { svg }) = self.here().map(|p| p.thing.clone()) else { return };
        let paint = file_view::parts::painted(key);
        let colors = if what == "part-icon-fill" { icons::Colors { fill: paint, ..Default::default() } } else { icons::Colors { line: paint, ..Default::default() } };
        if let Some(svg) = icons::recolored(&svg, &colors, &theme()) {
            self.change(Thing::Icon { svg }, window, cx);
        }
    }

    fn step(&mut self, what: &str, with: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what.split_once('.') {
            Some(("icons", what)) => drop(self.icons.clone().update(cx, |i, cx| i.step(what, with, window, cx))),
            Some(("card", what)) => drop(self.card.clone().update(cx, |i, cx| i.step(what, with, window, cx))),
            Some(("cutout", what)) => drop(self.cutout.clone().update(cx, |i, cx| i.step(what, with, window, cx))),
            Some(("model", what)) => drop(self.model.clone().update(cx, |i, cx| i.step(what, with, window, cx))),
            Some(("eq", cmd)) => {
                let with = serde_json::from_str(with).unwrap_or(json!({}));
                self.equation.clone().update(cx, |e, cx| e.run(&format!("equation.{cmd}"), &with, cx));
            }
            _ => match what {
                "tool" => match with.strip_prefix("page:").and_then(|p| p.parse::<usize>().ok()) {
                    Some(p) => {
                        self.pages.turn([Tab::Insert, Tab::Review, Tab::Here][p.min(2)]);
                        cx.notify();
                    }
                    None => self.press_tool(with, window, cx),
                },
                "does" => {
                    let (cmd, with) = with.split_once(' ').unwrap_or((with, "{}"));
                    self.command(cmd, serde_json::from_str(with).unwrap_or(json!({})), cx);
                }
                "diagram" => {
                    if let Some(l) = Layout::of(with) {
                        self.put(Thing::Diagram(Diagram::new(l)), (290., 90.), (480., 320.), window, cx);
                    }
                }
                "text" => {
                    if let Some(mut d) = self.diagram_here() {
                        d.set_outline(&with.split('/').map(|l| (l.trim_start_matches('>').to_string(), l.chars().take_while(|c| *c == '>').count() as u8)).collect::<Vec<_>>());
                        self.change(Thing::Diagram(d), window, cx);
                    }
                }
                "equation" => {
                    let e = Equation { size: 28., ..Equation::linear(with) };
                    let size = e.boxed(700.);
                    self.put(Thing::Equation(e), (120., 220.), size, window, cx);
                }
                "write" => self.write_in(window, cx),
                "picture" => self.open_picture(with, window, cx),
                "model" => self.open_model(with, window, cx),
                "choose" => self.choose(with.parse().ok(), window, cx),
                _ => {}
            },
        }
    }

    fn open_picture(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = std::fs::read(path).ok().and_then(cutout::Cutout::new) {
            let (w, h) = c.size();
            let by = 400. / w.max(h) as f32;
            self.put(Thing::Picture(c), (240., 90.), (w as f32 * by, h as f32 * by), window, cx);
        }
    }

    fn open_model(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        match Model::open(std::path::Path::new(path)) {
            Ok(m) => {
                let m = m.fitted((360., 360.));
                let size = m.size();
                self.put(Thing::Model(m), (290., 90.), size, window, cx)
            }
            Err(e) => {
                self.said = e.into();
                cx.notify();
            }
        }
    }

    fn go(steps: String, window: &Window, cx: &mut Context<Self>) {
        file_view::sys::keep_on_top(window);
        cx.spawn_in(window, async move |this, cx| {
            for step in steps.split(';').map(str::to_string) {
                let (what, with) = step.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((step, String::new()));
                if what == "wait" {
                    cx.background_executor().timer(Duration::from_millis(with.parse().unwrap_or(200))).await;
                    continue;
                }
                let this = this.clone();
                let _ = cx.update(move |window, cx| {
                    let handle = window.window_handle();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| match what.as_str() {
                            "quit" => cx.quit(),
                            "shot" => {
                                if let Err(e) = file_view::sys::shoot_window(window, with.as_ref()) {
                                    eprintln!("{e}");
                                }
                            }
                            "size" => {
                                let of: Vec<f32> = with.split(',').filter_map(|v| v.parse().ok()).collect();
                                if let [w, h] = of[..] {
                                    window.resize(size(px(w), px(h)));
                                }
                            }
                            "type" => {
                                for c in with.chars() {
                                    window.dispatch_keystroke(Keystroke { modifiers: Default::default(), key: c.to_string(), key_char: Some(c.to_string()) }, cx);
                                }
                            }
                            "key" => {
                                let os = cx.platform_info().os;
                                for stroke in with.split(' ').filter_map(|k| Keystroke::parse_with_os(k, os).ok()) {
                                    window.dispatch_keystroke(stroke, cx);
                                }
                            }
                            "click" | "double" | "move" | "press" | "release" | "drag" | "hover" | "wheel" => file_view::press(&what, &with.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<f32>>(), window, cx),
                            _ => {
                                let _ = this.update(cx, |this, cx| this.step(&what, &with, window, cx));
                            }
                        });
                    });
                });
            }
        })
        .detach();
    }
}

impl equation::Writes for Board {
    fn equation(&self) -> &Entity<EquationView> {
        &self.equation
    }
}

impl diagram::Draws for Board {
    fn diagram_card(&self) -> &Entity<DiagramCard> {
        &self.card
    }
    fn text_pane(&self) -> &Entity<TextPane> {
        &self.pane
    }
    fn diagram(&self, _: &App) -> Option<(Diagram, Theme)> {
        Some((self.diagram_here()?, theme()))
    }
}

impl cutout::Cuts for Board {
    fn cutout(&self) -> &Entity<CutoutView> {
        &self.cutout
    }
}

impl model3d::Turns for Board {
    fn model(&self) -> &Entity<ModelView> {
        &self.model
    }
}

impl Ribbon for Board {
    type Page = Tab;
    const PAGES: &'static [(Tab, &'static str, &'static str)] = &[(Tab::Insert, "icons/insert.svg", phrase("Insert")), (Tab::Review, "icons/message.svg", phrase("Review"))];
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Equation"), phrase("Diagram"), phrase("Picture"), icons::PAGE.1, model3d::PAGE.1];
    const MORE: &'static str = "ex-more";

    fn kept(&self) -> &Kept<Tab> {
        &self.pages
    }
    fn kept_mut(&mut self) -> &mut Kept<Tab> {
        &mut self.pages
    }
    fn thing(&self) -> Option<(&'static str, &'static str)> {
        Some(match self.here()?.thing {
            Thing::Icon { .. } => icons::PAGE,
            Thing::Equation(_) => ("icons/equation.svg", phrase("Equation")),
            Thing::Diagram(_) => ("icons/sitemap.svg", phrase("Diagram")),
            Thing::Picture(_) => ("icons/photo.svg", phrase("Picture")),
            Thing::Model(_) => model3d::PAGE,
        })
    }
    fn sets(&self, page: Tab) -> Vec<Set<Self>> {
        match page {
            Tab::Insert => vec![named(
                Hue::Put,
                vec![
                    call("ex-icons", icons::INSERT.0, icons::INSERT.1, |this: &mut Self, window, cx| {
                        let under = this.under("ex-icons");
                        this.icons.clone().update(cx, |i, cx| i.open(under, window, cx));
                    }),
                    call("ex-diagram", "icons/sitemap.svg", phrase("Diagram"), |this: &mut Self, window, cx| {
                        let under = this.under("ex-diagram");
                        this.choose(None, window, cx);
                        this.card.clone().update(cx, |c, cx| c.open(Gallery::Layouts, None, theme(), under, window, cx));
                    }),
                    call("ex-equation", "icons/equation.svg", phrase("Equation"), |this: &mut Self, window, cx| {
                        this.put(Thing::Equation(Equation { size: 28., ..Default::default() }), (120., 220.), (200., 48.), window, cx);
                        this.write_in(window, cx);
                    }),
                ],
            )],
            Tab::Review => vec![named(
                Hue::Text,
                vec![
                    call("ex-words", file_view::parts::thesaurus::REVIEW.0, file_view::parts::thesaurus::REVIEW.1, |this: &mut Self, window, cx| {
                        let under = this.under("ex-words");
                        this.words.clone().update(cx, |c, cx| c.open("quick", "en", under, window, cx));
                    }),
                    call("ex-access", "icons/accessibility.svg", phrase("Check Accessibility"), |this: &mut Self, window, cx| {
                        let found = access::check(&Checked);
                        this.access.clone().update(cx, |p, cx| p.turn(found, window, cx));
                    }),
                ],
            )],
            Tab::Here => match self.here().map(|p| &p.thing) {
                Some(Thing::Equation(_)) => equation::page(self.now.get()),
                Some(Thing::Diagram(d)) => {
                    diagram::page(diagram::Now::of(d, HERE.with(|h| h.get()).0, HERE.with(|h| h.get()).1))
                }
                Some(Thing::Icon { .. }) => vec![named(Hue::Look, icons::tools(|this: &mut Self, w, cx| this.palette("part-icon-fill", w, cx), |this: &mut Self, w, cx| this.palette("part-icon-line", w, cx)))],
                Some(Thing::Picture(c)) => {
                    let (out, keeps, marks) = CUTTING.with(|c| c.get());
                    if out { cutout::page(keeps, marks) } else { vec![named(Hue::Look, cutout::tools(c.is_cut()))] }
                }
                Some(Thing::Model(_)) => model3d::page(),
                None => Vec::new(),
            },
        }
    }
    fn breaks(&self, _: Tab) -> &'static [&'static str] {
        &[]
    }
    fn history(&self) -> Set<Self> {
        set(Hue::Plain, Vec::new())
    }
    fn anchors(&self) -> &Anchors {
        &self.anchors
    }
    fn writes(&self) -> bool {
        true
    }
    fn ready(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>) {
        if equation::owns(cmd) {
            self.equation.clone().update(cx, |e, cx| e.run(cmd, &with, cx));
        } else if cmd == "cutout.open" || cmd == "cutout.reset" {
            let Some(put) = self.chosen.and_then(|c| self.puts.get_mut(c)) else { return };
            let Thing::Picture(c) = &mut put.thing else { return };
            if cmd == "cutout.open" {
                let c = c.clone();
                self.cutout.clone().update(cx, |v, cx| v.open(c, cx));
            } else {
                c.reset();
                put.picture = Self::draw(put, 2.);
            }
        } else if cutout::owns(cmd) {
            self.cutout.clone().update(cx, |c, cx| c.run(cmd, &with, cx));
        } else if model3d::owns(cmd) {
            self.model.clone().update(cx, |m, cx| m.run(cmd, &with, cx));
        } else if diagram::owns(cmd) {
            let at = self.pane.read(cx).here();
            let Some(mut d) = self.diagram_here() else { return };
            if let Some(at) = diagram::run(&mut d, at, cmd, &with) {
                let Some(put) = self.chosen.and_then(|c| self.puts.get_mut(c)) else { return };
                put.thing = Thing::Diagram(d.clone());
                put.picture = Self::draw(put, 2.);
                let pane = self.pane.clone();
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
        }
        cx.notify();
    }
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.menus.show_under(id, under, rows);
        cx.notify();
    }
}

thread_local! {
    /// The item in hand and whether the pane is out, for the page of tools, which is made with no window.
    static HERE: std::cell::Cell<(usize, bool)> = const { std::cell::Cell::new((0, false)) };
    /// The same of a background being taken out: whether it is, which line comes next, and whether there is one to take back.
    static CUTTING: std::cell::Cell<(bool, bool, bool)> = const { std::cell::Cell::new((false, true, false)) };
}

/// A document made up, with something of each kind wrong.
struct Checked;

impl access::Checks for Checked {
    fn things(&self) -> Vec<access::Thing> {
        use access::{Kind, Thing};
        vec![
            Thing::new("1", Kind::Heading(1), "Results"),
            Thing::new("2", Kind::Picture, "Picture 4").alt(""),
            Thing::new("3", Kind::Heading(3), "Of the first year"),
            Thing::new("4", Kind::Table { header: false, joined: true }, "Table 1"),
            Thing::new("5", Kind::Words { ink: 0xBBBBBB, ground: 0xFFFFFF, size: 11., bold: false }, "pale words on white"),
            Thing::new("6", Kind::Slide { title: None }, "Slide 3"),
            Thing::new("7", Kind::Link, "https://example.org/a/very/long/address"),
        ]
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        file_view::widgets::drawing(window, cx);
        self.scrollers.begin();
        HERE.with(|h| h.set((self.pane.read(cx).here(), self.pane.read(cx).is_out())));
        let cutting = self.cutout.read(cx);
        CUTTING.with(|c| c.set((cutting.is_out(), cutting.keeps(), cutting.has_marks())));
        self.icons.read(cx).name(&self.scrollers);
        self.card.read(cx).name(&self.scrollers);
        self.pane.read(cx).name(&self.scrollers);
        self.equation.read(cx).name(&self.scrollers, cx);
        self.words.read(cx).name(&self.scrollers);
        self.access.read(cx).name(&self.scrollers);
        let room = window.viewport_size();
        let whole = f32::from(room.width) - 24.;
        let theme = cx.theme().clone();
        let names = ribbon::names(self, whole, 0., (0., 0.), ribbon::Dress::Tight, cx);
        let tools = ribbon::tools(self, whole, 0., cx);
        let zoom = ((f32::from(room.width) - 48.) / PAGE.0).min(1.2);
        let left = (f32::from(room.width) - PAGE.0 * zoom) / 2.;
        let written = self.equation.read(cx).is_out().then_some(self.writing).flatten();
        let cutting = self.cutout.read(cx).is_out().then_some(self.chosen).flatten();
        let turning = matches!(self.here().map(|p| &p.thing), Some(Thing::Model(_))).then_some(self.chosen).flatten();
        self.equation.update(cx, |e, _| e.set_zoom(zoom));
        let mut paper = div().id("paper").relative().w(px(PAGE.0 * zoom)).h(px(PAGE.1 * zoom)).bg(gpui::white()).border_1().border_color(theme.border).on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
            this.equation.clone().update(cx, |e, cx| e.close(window, cx));
            this.choose(None, window, cx)
        }));
        for (n, put) in self.puts.iter().enumerate() {
            let (x, y, w, h) = (put.at.0 * zoom, put.at.1 * zoom, put.size.0 * zoom, put.size.1 * zoom);
            let here = self.chosen == Some(n);
            let mut spot = div().id(("put", n)).absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).when(here && cutting != Some(n), |d| d.border_1().border_color(theme.primary)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.choose(Some(n), window, cx);
                    if e.click_count == 2 {
                        this.write_in(window, cx);
                    }
                }),
            );
            if written == Some(n) {
                spot = spot.child(div().absolute().left(px(7.2 * zoom - 2. * zoom)).top(px(3.6 * zoom - 2. * zoom)).child(self.equation.clone()));
            } else if cutting == Some(n) {
                spot = spot.child(self.cutout.clone());
            } else if turning == Some(n) {
                if let Thing::Model(m) = &put.thing {
                    let m = m.clone();
                    self.model.update(cx, |v, cx| v.show(&m, cx));
                }
                spot = spot.child(self.model.clone());
            } else if let Some(picture) = put.picture.clone() {
                spot = match &put.thing {
                    Thing::Equation(e) => {
                        let size = e.drawn(700., 1., 0).map_or((1., 1.), |d| d.size);
                        spot.child(img(ImageSource::Render(picture)).absolute().left(px(5.2 * zoom)).top(px(1.6 * zoom)).w(px(size.0 * zoom)).h(px(size.1 * zoom)))
                    }
                    _ => spot.child(img(ImageSource::Render(picture)).size_full()),
                };
            }
            paper = paper.child(spot);
        }
        let beside = self.here().filter(|p| matches!(p.thing, Thing::Diagram(_))).map(|p| Bounds::new(point(px(left + p.at.0 * zoom), px(100. + p.at.1 * zoom)), size(px(p.size.0 * zoom), px(p.size.1 * zoom))));
        let this = cx.entity();
        let menus = self.menus.render(
            Rc::new(|this: &mut Self, _, id: SharedString, _, cx| {
                this.menus.close(cx);
                if let Some((cmd, with)) = ribbon::command(&id) {
                    let cmd = cmd.to_string();
                    this.command(&cmd, with, cx);
                }
                cx.notify();
            }),
            Rc::new(|this: &mut Self, cx| {
                this.menus.close(cx);
                cx.notify();
            }),
            cx,
        );
        div()
            .id("board")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(router(&self.scrollers, this.entity_id()))
            .child(div().relative().h(px(ribbon::names_h())).mx(px(12.)).child(names))
            .child(div().relative().mx(px(12.)).child(tools))
            .child(div().absolute().left(px(left)).top(px(100.)).child(paper))
            .child(div().absolute().left(px(16.)).bottom(px(10.)).text_size(px(12.)).text_color(theme.muted_foreground).child(self.said.clone()))
            .children(beside.map(|of| TextPane::placed(&self.pane, of, room)))
            .child(div().absolute().right(px(12.)).top(px(100.)).child(self.access.clone()))
            .child(self.icons.clone())
            .child(self.card.clone())
            .child(self.words.clone())
            .child(div().absolute().inset_0().child(self.picker.clone()))
            .children(menus)
    }
}

/// The three kinds of document with one of each thing in them.
fn write_all(to: &std::path::Path) {
    std::fs::create_dir_all(to).expect("no folder");
    let theme = theme();
    let png = |c: Option<cutout::Cutout>| c;
    let mut puts = vec![
        ("icon", Put { thing: Thing::Icon { svg: icons::recolored(&icons::named("heart").unwrap().svg(Look::Lines), &icons::Colors { line: Some(Paint::slot(5)), ..Default::default() }, &theme).unwrap() }, at: (72., 72.), size: (96., 96.), picture: None }),
        ("equation", {
            let e = Equation { size: 28., ..Equation::linear("x=(-b±√(b^2-4ac))/2a") };
            let size = e.boxed(600.);
            Put { thing: Thing::Equation(e), at: (72., 200.), size, picture: None }
        }),
    ];
    if let Some(c) = std::env::var("PARTS_PICTURE").ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| png(cutout::Cutout::new(b))) {
        let mut c = c;
        if let Err(e) = c.cut() {
            eprintln!("{e}");
        }
        let (w, h) = c.size();
        let by = 300. / w.max(h) as f32;
        puts.push(("picture", Put { thing: Thing::Picture(c), at: (72., 72.), size: (w as f32 * by, h as f32 * by), picture: None }));
    }
    if let Some(m) = std::env::var("PARTS_MODEL").ok().and_then(|p| Model::open(std::path::Path::new(&p)).map_err(|e| eprintln!("{e}")).ok()) {
        let m = m.viewed("above-front-left").fitted((300., 300.));
        let size = m.size();
        puts.push(("model", Put { thing: Thing::Model(m), at: (300., 72.), size, picture: None }));
    }
    let words = ["Plan", "Design the work", "Build", "Test it", "Ship", "Learn", "计划"];
    let filled = |l: &'static Layout| {
        let mut d = Diagram::new(l);
        for at in 0..d.items().len() {
            d.set_text(at, words[at % words.len()]);
        }
        d
    };
    let mut slides: Vec<Vec<Piece>> = puts.iter().map(|(_, p)| piece(Home::Slide, 4, p).into_iter().collect()).collect();
    for l in LAYOUTS {
        let put = Put { thing: Thing::Diagram(filled(l)), at: (240., 110.), size: (480., 320.), picture: None };
        slides.push(piece(Home::Slide, 4, &put).into_iter().collect());
    }
    for (id, _) in diagram::COLORS.iter().step_by(4) {
        let mut d = filled(&LAYOUTS[0]);
        d.set_colors(id);
        d.set_style(diagram::STYLES[slides.len() % 5].0);
        slides.push(piece(Home::Slide, 4, &Put { thing: Thing::Diagram(d), at: (240., 110.), size: (480., 320.), picture: None }).into_iter().collect());
    }
    std::fs::write(to.join("parts.pptx"), sample::deck(&theme, (960., 540.), &slides)).unwrap();
    puts.push(("diagram", Put { thing: Thing::Diagram(filled(Layout::of("process1").unwrap())), at: (72., 420.), size: (480., 200.), picture: None }));
    puts.push(("chart", Put { thing: Thing::Diagram(filled(Layout::of("orgChart1").unwrap())), at: (72., 660.), size: (400., 240.), picture: None }));
    let mut at = 40.;
    let mut places = Vec::new();
    let pieces: Vec<Piece> = puts
        .iter_mut()
        .enumerate()
        .filter_map(|(n, (_, p))| {
            p.at = (60., at);
            at += p.size.1 + 24.;
            let made = piece(Home::Sheet, n as u32 + 2, p)?;
            places.push(p.at);
            Some(made)
        })
        .collect();
    std::fs::write(to.join("parts.xlsx"), sample::sheet(&theme, &pieces, &places)).unwrap();
    // Word has equations of its own, in its text.
    let pages: Vec<(Piece, String)> = puts.iter().enumerate().filter(|(_, (what, _))| *what != "equation").filter_map(|(n, (what, p))| Some((piece(Home::Page, n as u32 + 2, p)?, what.to_string()))).collect();
    std::fs::write(to.join("parts.docx"), sample::page(&theme, &pages)).unwrap();
    println!("{}", to.display());
}

fn home() -> std::path::PathBuf {
    std::env::temp_dir().join("parts-example")
}

fn main() {
    file_core::install(file_core::Product { name: "Parts", version: "0", root: home });
    if let Ok(to) = std::env::var("PARTS_WRITE") {
        return write_all(to.as_ref());
    }
    cursors::install();
    gpui_platform::application().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        file_view::i18n::set(&std::env::var("PARTS_LANG").unwrap_or_default());
        if std::env::var("PARTS_DARK").is_ok() {
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        }
        file_view::office_ui::bind_keys(cx);
        cx.bind_keys(file_view::parts::key_bindings());
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1160.), px(780.)), cx))), ..Default::default() };
        let opened = cx.open_window_sync(options, |window, cx| {
            let view = cx.new(|cx| Board::new(window, cx));
            if let Ok(steps) = std::env::var("PARTS_GO") {
                view.update(cx, |_, cx| Board::go(steps, window, cx));
            }
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("the window did not open: {e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
    let _ = (Lit::Off, menu::<Board> as fn(_, _, _, _) -> _, does::<Board> as fn(_, _, _, _, _) -> _, row as fn(_, _, _, SharedString) -> _);
}
