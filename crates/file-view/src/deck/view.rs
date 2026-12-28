//! The ways a deck is looked at while it is made: its slide, all of them at once in a sorter, or a page with the slide over its notes; and what helps a slide being made: a ruler along two sides of its room, a grid, and guides, which are the deck's own and are in its file as PowerPoint has them.

use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{Icon, Sizable as _};

use super::show::For;
use super::*;
use crate::menu::Entry;
use crate::ribbon::{call, does, menu, named, row, row_on, Do, Hue, Set};

/// How a deck's slides stand.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Way {
    #[default]
    Slide,
    Sorter,
    Page,
}

/// What a slide is made with the help of, in every deck. Which of the three are out is kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Helps {
    pub ruler: bool,
    pub grid: bool,
    pub guides: bool,
    /// The grid's step, in points.
    pub step: f64,
    pub snap: bool,
}

thread_local! {
    static HELPS: Cell<Option<Helps>> = const { Cell::new(None) };
}

pub(super) fn helps() -> Helps {
    HELPS.with(|h| {
        let now = h.get().unwrap_or_else(|| {
            let was = crate::kept();
            Helps { ruler: was.deck_ruler == Some(true), grid: was.deck_grid == Some(true), guides: was.deck_guides == Some(true), step: 5.669_291, snap: false }
        });
        h.set(Some(now));
        now
    })
}

fn help(f: impl FnOnce(&mut Helps)) {
    let was = helps();
    let mut now = was;
    f(&mut now);
    HELPS.with(|h| h.set(Some(now)));
    if (now.ruler, now.grid, now.guides) != (was.ruler, was.grid, was.guides) {
        crate::on(|k| (k.deck_ruler, k.deck_grid, k.deck_guides) = (Some(now.ruler), Some(now.grid), Some(now.guides)));
    }
}

const CM: f64 = 28.346_457;
/// The steps a grid can have, in centimeters.
const STEPS: [f64; 6] = [0.1, 0.2, 0.25, 0.5, 1., 2.];

/// How thick the ruler is: within the room there is round a slide.
pub(super) const RULER: f32 = 15.;

// -- guides ---------------------------------------------------------------------

/// A line across the slide, or down it, that shapes are laid against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guide {
    pub across: bool,
    /// In points, from the slide's top or left.
    pub at: f64,
}

/// What PowerPoint knows a deck's guides by, and how many of its counts a point is.
const GUIDES: &str = "{EFAFB233-063F-42B5-8137-9DF3F51BA10A}";
const COUNTS: f64 = 8.;

/// A file's own words for it stay with each that is not touched: a color, whether a person drew it.
fn listed(deck: &Presentation) -> Vec<xml::El> {
    let Some(raw) = deck.raw_ext.as_ref() else { return Vec::new() };
    let Some(doc) = xml::parse(format!("<x>{raw}</x>").as_bytes()) else { return Vec::new() };
    let own = doc.root.els().find(|e| e.attr("uri") == Some(GUIDES)).and_then(|e| e.child("sldGuideLst")).map(|l| l.els().filter(|e| e.is("guide")).cloned().collect());
    own.unwrap_or_default()
}

fn guide_of(e: &xml::El) -> Guide {
    Guide { across: e.attr("orient") == Some("horz"), at: e.attr("pos").and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.) / COUNTS }
}

pub(super) fn guides(deck: &Presentation) -> Vec<Guide> {
    listed(deck).iter().map(guide_of).collect()
}

/// The deck with these guides, each beside what the file said of the one in its place.
pub(super) fn put_guides(deck: &mut Presentation, all: &[Guide]) {
    let had = listed(deck);
    let list: Vec<xml::Node> = all
        .iter()
        .enumerate()
        .map(|(n, g)| {
            let mut e = had.get(n).filter(|e| guide_of(e).across == g.across).cloned().unwrap_or_else(|| {
                let color = xml::El { name: "p15:clr".into(), attrs: vec![], children: vec![xml::Node::El(xml::El::new("a:srgbClr").with("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main").with("val", "F26B43"))] };
                xml::El { children: vec![xml::Node::El(color)], ..xml::El::new("p15:guide").with("id", "0") }
            });
            e.set("id", (n + 1).to_string());
            e.attrs.retain(|(k, _)| k != "orient");
            if g.across {
                e.attrs.insert(1.min(e.attrs.len()), ("orient".into(), "horz".into()));
            }
            e.set("pos", format!("{}", (g.at * COUNTS).round() as i64));
            e.set("userDrawn", "1");
            xml::Node::El(e)
        })
        .collect();
    let rest = deck.raw_ext.as_ref().and_then(|raw| xml::parse(format!("<x>{raw}</x>").as_bytes())).map(|d| d.root).unwrap_or_else(|| xml::El::new("x"));
    let mut out = String::new();
    for e in rest.els().filter(|e| e.attr("uri") != Some(GUIDES)) {
        e.write(&mut out);
    }
    if !list.is_empty() {
        let list = xml::El { name: "p15:sldGuideLst".into(), attrs: vec![("xmlns:p15".into(), "http://schemas.microsoft.com/office/powerpoint/2012/main".into())], children: list };
        let ext = xml::El { name: "p:ext".into(), attrs: vec![("xmlns:p".into(), "http://schemas.openxmlformats.org/presentationml/2006/main".into()), ("uri".into(), GUIDES.into())], children: vec![xml::Node::El(list)] };
        ext.write(&mut out);
    }
    deck.raw_ext = (!out.is_empty()).then_some(out);
}

/// How far a box goes to lie at the nearest guide that is within reach, by its sides and its middle.
pub(super) fn drawn_to(b: deckcraft_engine::geom::Rect, all: &[Guide], near: f64) -> (f64, f64) {
    let one = |across: bool, sides: [f64; 3]| {
        all.iter().filter(|g| g.across == across).flat_map(|g| sides.map(|s| g.at - s)).filter(|d| d.abs() <= near).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.)
    };
    (one(false, [b.x0, (b.x0 + b.x1) / 2., b.x1]), one(true, [b.y0, (b.y0 + b.y1) / 2., b.y1]))
}

impl DeckPane {
    pub(super) fn view_page(&self) -> Vec<Set<Self>> {
        let mut all = self.view_first();
        let any = self.slide_now().is_some();
        let h = helps();
        let steps = STEPS.map(|cm| row_on("view.grid", json!({ "step": cm * CM }), "icons/grid-3x3.svg", tf("{n} cm", &[("n", &cm)]), (h.step - cm * CM).abs() < 0.01));
        let mut lines: Vec<Entry> = vec![row_on("view.snap", json!({}), "icons/focus-2.svg", t("Snap to Grid"), h.snap), Entry::Rule];
        lines.extend(steps);
        let has = self.deck().is_some_and(|d| !guides(d).is_empty());
        let mut own = vec![row("view.guide", json!({"across": false}), "icons/separator-vertical.svg", t("Add Vertical Guide")), row("view.guide", json!({"across": true}), "icons/separator-horizontal.svg", t("Add Horizontal Guide"))];
        if has {
            own.extend([Entry::Rule, row("view.noguides", json!({}), "icons/eraser.svg", t("Remove All Guides"))]);
        }
        own.extend([Entry::Rule, row_on("view.smart", json!({}), "icons/crosshair.svg", t("Smart Guides"), self.session.prefs.smart_guides)]);
        all.extend([
            named(Hue::Put, vec![
                self.outline_tool(any),
                call("deck-sorter", "icons/layout-grid.svg", phrase("Slide Sorter"), |this: &mut Self, _, cx| this.way_turn(Way::Sorter, cx)).lit(self.way == Way::Sorter).live(any),
                call("deck-notes-page", "icons/notepad.svg", phrase("Notes Page"), |this: &mut Self, _, cx| this.way_turn(Way::Page, cx)).lit(self.way == Way::Page).live(any && !self.mastering()),
                call("deck-reading", "icons/book-open.svg", phrase("Reading View"), |this: &mut Self, w, cx| this.present_as(true, false, true, For::Seeing, None, w, cx)).live(any && !self.mastering()),
                call("deck-master", "icons/layout-template.svg", phrase("Slide Master"), |this: &mut Self, _, cx| this.master_turn(cx)).lit(self.mastering()).live(any).kinds("deck-masters", phrase("Master Views"), Do::Menu(vec![
                    row_on("view.master", json!({ "of": "slides" }), "icons/layout-template.svg", t("Slide Master"), self.mastering() && !self.on_paper()),
                    row_on("view.master", json!({ "of": "handout" }), "icons/files.svg", t("Handout Master"), self.mastering_of(super::masters::Which::Handout)),
                    row_on("view.master", json!({ "of": "notes" }), "icons/notepad.svg", t("Notes Master"), self.mastering_of(super::masters::Which::Notes)),
                ])),
            ]),
            named(Hue::Plain, vec![
                does("deck-ruler", "icons/ruler-2.svg", phrase("Ruler"), "view.ruler", json!({})).lit(h.ruler),
                does("deck-grid", "icons/grid-3x3.svg", phrase("Gridlines|slide"), "view.lines", json!({})).lit(h.grid).kinds("deck-grid-kinds", phrase("Grid Settings"), Do::Menu(lines)),
                does("deck-guides", "icons/crosshair.svg", phrase("Guides"), "view.guides", json!({})).lit(h.guides).kinds("deck-guide-kinds", phrase("Guide Settings"), Do::Menu(own)),
            ]),
        ]);
        let _ = menu::<Self>;
        all
    }

    /// One of the commands of looking. Whether it was one.
    pub(super) fn view_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let Some(cmd) = cmd.strip_prefix("view.") else { return false };
        match cmd {
            "master" => {
                use super::masters::Which;
                let which = match with["of"].as_str() {
                    Some("handout") => Which::Handout,
                    Some("notes") => Which::Notes,
                    _ => Which::Slides(0),
                };
                self.master_to(which, cx);
            }
            "ruler" => help(|h| h.ruler = !h.ruler),
            "lines" => help(|h| h.grid = !h.grid),
            "snap" => help(|h| h.snap = !h.snap),
            "grid" => help(|h| (h.step, h.grid) = (with["step"].as_f64().unwrap_or(h.step), true)),
            "smart" => self.session.prefs.smart_guides = !self.session.prefs.smart_guides,
            "guides" => {
                let on = !helps().guides;
                help(|h| h.guides = on);
                // Shown with none there, a deck has the two through its middle, as PowerPoint begins.
                if on && self.deck().is_some_and(|d| guides(d).is_empty()) {
                    let size = self.deck().map(|d| d.slide_size).unwrap_or_default();
                    self.guides_put(vec![Guide { across: true, at: size.height / 2. }, Guide { across: false, at: size.width / 2. }], cx);
                }
            }
            "guide" => {
                let (across, Some(deck)) = (with["across"] == json!(true), self.deck()) else { return true };
                let (mut all, size) = (guides(deck), deck.slide_size);
                let long = if across { size.height } else { size.width };
                // A new one stands beside those in the middle.
                let mut at = long / 2.;
                while all.iter().any(|g| g.across == across && (g.at - at).abs() < 1.) && at < long - 20. {
                    at += 20.;
                }
                all.push(Guide { across, at });
                help(|h| h.guides = true);
                self.guides_put(all, cx);
            }
            "noguides" => self.guides_put(Vec::new(), cx),
            _ => return false,
        }
        self.helped();
        cx.notify();
        true
    }

    /// The engine lays what is carried on the grid where that is asked for.
    pub(super) fn helped(&mut self) {
        let h = helps();
        (self.session.prefs.snap_to_grid, self.session.prefs.grid_spacing) = (h.snap, h.step);
    }

    fn guides_put(&mut self, all: Vec<Guide>, cx: &mut Context<Self>) {
        self.as_one("Guides", |s| s.edit(|deck, _| {
            put_guides(deck, &all);
            Ok(())
        }).is_ok(), cx);
    }

    pub(super) fn way_turn(&mut self, to: Way, cx: &mut Context<Self>) {
        let to = if self.way == to { Way::Slide } else { to };
        if self.writing().is_some() {
            self.leave_words(cx);
        }
        self.played = None;
        self.way = to;
        self.after(cx);
        self.sorter_in_view();
    }

    /// The list at the left with every slide's words under its title, or the slides small again.
    pub(super) fn outline_turn(&mut self, cx: &mut Context<Self>) {
        if self.outlined && self.side_out() {
            self.outlined = false;
            self.beside.turn(Beside::Pages);
        } else {
            self.outlined = true;
            self.beside.turn(Beside::Contents);
        }
        cx.notify();
    }

    // -- the guides under the pointer ------------------------------------------------

    /// The guide under a point of the slide where nothing else is.
    pub(super) fn guide_under(&self, p: deckcraft_engine::geom::Point, tol: f64) -> Option<usize> {
        if !helps().guides || self.session.hit_test(p, tol).is_some() {
            return None;
        }
        guides(self.deck()?).iter().position(|g| (if g.across { p.y } else { p.x } - g.at).abs() <= tol)
    }

    /// A guide carried to a point. Past the slide's edge it is taken away when it is let go.
    pub(super) fn guide_carry(&mut self, n: usize, p: deckcraft_engine::geom::Point) {
        let step = helps();
        let _ = self.session.edit(|deck, _| {
            let mut all = guides(deck);
            if let Some(g) = all.get_mut(n) {
                let at = if g.across { p.y } else { p.x };
                g.at = if step.snap { (at / step.step).round() * step.step } else { at };
            }
            put_guides(deck, &all);
            Ok(())
        });
    }

    pub(super) fn guide_let_go(&mut self, n: usize) {
        let _ = self.session.edit(|deck, _| {
            let (mut all, size) = (guides(deck), deck.slide_size);
            if all.get(n).is_some_and(|g| g.at < 0. || g.at > if g.across { size.height } else { size.width }) {
                all.remove(n);
                put_guides(deck, &all);
            }
            Ok(())
        });
    }

    /// What is being carried laid against a guide it has come near.
    pub(super) fn guide_snap(&mut self, near: f64) {
        if !helps().guides || self.session.tool.kind != deckcraft_engine::ToolKind::Select {
            return;
        }
        let Some(st) = self.state().filter(|st| st.interaction.is_some() && st.selection.text.is_none()) else { return };
        let all = guides(&st.doc);
        let Some(b) = self.chosen_box().filter(|_| !all.is_empty()) else { return };
        let was = st.interaction.as_ref().and_then(|i| {
            let id = st.selection.shapes.first()?;
            i.doc.slides.get(st.selection.slide)?.shape(*id)?.xfrm
        });
        let now = st.selection.shapes.first().and_then(|id| st.shape(*id)?.xfrm);
        // Moved it is as large as it was; sized, it is its handle's to say.
        if !matches!((was, now), (Some(a), Some(b)) if (a.w - b.w).abs() < 0.01 && (a.h - b.h).abs() < 0.01 && a.rot == b.rot && (a.x, a.y) != (b.x, b.y)) {
            return;
        }
        let (dx, dy) = drawn_to(b, &all, near);
        if dx == 0. && dy == 0. {
            return;
        }
        let _ = self.session.edit(|deck, sel| {
            for id in sel.shapes.clone() {
                if let Some(x) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).and_then(|s| s.xfrm.as_mut()) {
                    (x.x, x.y) = (x.x + dx, x.y + dy);
                }
            }
            Ok(())
        });
    }

    /// The ruler along the top and the left of the slide's room, counted from the slide's middle as PowerPoint does. It stands in the room round the slide and moves nothing.
    pub(super) fn ruler(&self, theme: &gpui_component::Theme) -> Option<AnyElement> {
        if !helps().ruler {
            return None;
        }
        let (left, top, scale) = self.stands();
        let off = self.stage_scroll.offset();
        let size = self.deck()?.slide_size;
        let (x0, y0) = (left + f32::from(off.x), top + f32::from(off.y));
        let chosen = self.chosen_box();
        let (ground, ink, quiet, mark) = (theme.background, theme.foreground.opacity(0.55), theme.foreground.opacity(0.06), theme.primary);
        let paint = move |b: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let at = |x: f32, y: f32, w: f32, h: f32| Bounds::new(b.origin + point(px(x), px(y)), size_of(w, h));
            window.paint_quad(fill(at(0., 0., w, RULER), ground));
            window.paint_quad(fill(at(0., RULER, RULER, (h - RULER).max(0.)), ground));
            let long = [size.width as f32 * scale, size.height as f32 * scale];
            // The slide's own stretch, and what is chosen on it.
            let span = |from: f32, to: f32, most: f32| (from.clamp(RULER, most), to.clamp(RULER, most));
            for (n, (start, most)) in [(x0, w), (y0, h)].into_iter().enumerate() {
                let mut band = |from: f32, to: f32, ink: Hsla| {
                    let (a, z) = span(from, to, most);
                    let box_ = if n == 0 { at(a, 2., (z - a).max(0.), RULER - 4.) } else { at(2., a, RULER - 4., (z - a).max(0.)) };
                    window.paint_quad(fill(box_, ink).corner_radii(px(2.)));
                };
                band(start, start + long[n], quiet);
                if let Some(c) = chosen {
                    let (from, to) = if n == 0 { (c.x0, c.x1) } else { (c.y0, c.y1) };
                    band(start + from as f32 * scale, start + to as f32 * scale, mark.opacity(0.22));
                }
                let cm = CM as f32 * scale;
                let every = [1, 2, 5, 10].into_iter().find(|n| *n as f32 * cm > 26.).unwrap_or(20);
                let mid = start + long[n] / 2.;
                let half = (long[n] / 2. / cm * 2.).floor() as i32;
                for k in -half..=half {
                    let place = mid + k as f32 * cm / 2.;
                    if place < RULER || place > most {
                        continue;
                    }
                    let whole = k % 2 == 0;
                    if !whole && cm < 16. {
                        continue;
                    }
                    if whole && k / 2 % every == 0 {
                        let words: SharedString = (k / 2).abs().to_string().into();
                        let run = TextRun { len: words.len(), font: window.text_style().font(), color: ink, background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(words, px(8.5), &[run], None);
                        let wide = f32::from(line.width);
                        let spot = if n == 0 { point(px(place - wide / 2.), px(1.5)) } else { point(px((RULER - wide) / 2.), px(place - 6.)) };
                        let _ = line.paint(b.origin + spot, px(12.), TextAlign::Left, None, window, cx);
                    } else {
                        let tall = if whole { 5. } else { 3. };
                        let tick = if n == 0 { at(place, (RULER - tall) / 2., 1., tall) } else { at((RULER - tall) / 2., place, tall, 1.) };
                        window.paint_quad(fill(tick, ink.opacity(0.6)));
                    }
                }
            }
            window.paint_quad(fill(at(0., 0., RULER, RULER), ground));
        };
        Some(canvas(|_, _, _| (), paint).absolute().inset_0().into_any_element())
    }

    // -- all of the slides at once ---------------------------------------------------

    /// How the sorter lays its slides: how many beside one another, how large, and where each section and slide stands.
    fn sorted(&self, w: f32) -> Sorted {
        let size = self.deck().map_or((16., 9.), |d| (d.slide_size.width as f32, d.slide_size.height as f32));
        let of = self.deck().map(|d| super::sections::of_slides(d)).unwrap_or_default();
        Sorted::of(w, size.1 / size.0.max(1.), self.deck().map_or(0, |d| d.slides.len()), &of, self.deck().map_or(0, |d| d.sections.len()), &|n| self.is_folded(n))
    }

    pub(super) fn sorter_in_view(&mut self) {
        if self.way != Way::Sorter {
            return;
        }
        let s = self.sorted(self.room.0);
        let Some((_, y)) = s.slides.get(self.slide()).copied().flatten() else { return };
        let (seen, tall) = (-f32::from(self.sorter_scroll.offset().y), self.room.1);
        let to = if y - GAP < seen { y - GAP } else if y + s.tall_one + FOOT > seen + tall { y + s.tall_one + FOOT - tall } else { return };
        self.sorter_scroll.set_offset(point(px(0.), px(-to.max(0.))));
    }

    /// Up and down in the sorter: the slide over this one, or under it.
    pub(super) fn sorter_step(&self, down: bool) -> Option<usize> {
        if self.way != Way::Sorter {
            return None;
        }
        let s = self.sorted(self.room.0);
        let (x, y) = s.slides.get(self.slide()).copied().flatten()?;
        let on = |other: f32| if down { other > y + 1. } else { other < y - 1. };
        s.slides.iter().enumerate().filter_map(|(n, p)| (*p).filter(|p| on(p.1)).map(|p| (n, (p.1 - y).abs() * 100. + (p.0 - x).abs()))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
    }

    pub(super) fn sorter_pull(&mut self, at: Point<Pixels>) {
        let s = self.sorted(self.room.0);
        let b = self.sorter_scroll.bounds();
        let (x, y) = (f32::from(at.x - b.left()), f32::from(at.y - b.top() - self.sorter_scroll.offset().y));
        let of = self.deck().map(|d| super::sections::of_slides(d)).unwrap_or_default();
        let place = s.gap(x, y, &of);
        if let (Some(pull), Some((to, into, line))) = (self.pull.as_mut(), place) {
            (pull.to, pull.into) = (to, into);
            self.sorter_line = Some(line);
        }
    }

    pub(super) fn render_sorter(&mut self, (w, h): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(deck) = self.deck().cloned().map(|d| self.drawn(d)) else { return div().into_any_element() };
        let s = self.sorted(w);
        let seen = -f32::from(self.sorter_scroll.offset().y);
        let shows: Vec<(usize, (f32, f32))> = s.slides.iter().enumerate().filter_map(|(n, p)| Some((n, (*p)?))).filter(|(_, (_, y))| y + s.tall_one + FOOT > seen && *y < seen + h).collect();
        let wide = (s.wide_one * window.scale_factor()).round() as u32;
        draw::want_small(self, &deck, shows.iter().filter_map(|(n, _)| draw::Of::new(&deck, *n, wide, false)).collect(), cx);
        let Some(st) = self.state() else { return div().into_any_element() };
        let (now, chosen) = (st.selection.slide, st.selection.slides.clone());
        let heads: Vec<AnyElement> = s.heads.iter().enumerate().map(|(n, top)| self.section_head(n, *top, w - PAD, &theme, cx)).collect();
        let slides: Vec<AnyElement> = shows
            .into_iter()
            .map(|(n, (x, y))| {
                let slide = &deck.slides[n];
                let on = n == now || chosen.contains(&slide.id);
                let picture = self.shots.small(slide.id).map(|s| s.image.clone());
                let turn = slide.transition.as_ref();
                let sign = |icon: &'static str| Icon::default().path(icon).with_size(px(12.)).text_color(theme.muted_foreground);
                let foot = h_flex()
                    .h(px(FOOT - 8.))
                    .gap(px(5.))
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.muted_foreground)
                    .child(div().text_color(if n == now { theme.link } else { theme.muted_foreground }).when(n == now, |d| d.font_weight(FontWeight::SEMIBOLD)).child(if self.mastering() { slide.name.clone() } else { (n + 1).to_string() }))
                    .children(slide.hidden.then(|| sign("icons/eye-off.svg")))
                    .children(turn.filter(|t| t.kind != "none").map(|_| sign("icons/movie.svg")))
                    .children((!slide.animations.is_empty()).then(|| sign("icons/sparkles.svg")))
                    .child(div().flex_1())
                    .children(turn.and_then(|t| t.advance_after_ms).map(|ms| crate::media::said(ms as u64, false)));
                div()
                    .id(("deck-sorted", n))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(s.wide_one))
                    .pointer(if self.pull.as_ref().is_some_and(|p| p.moved) { Cursor::Grabbing } else { Cursor::Press })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(s.tall_one))
                            .rounded(px(6.))
                            .bg(white())
                            .children(picture.map(|p| img(ImageSource::Render(p)).size_full().rounded(px(6.)).when(slide.hidden, |d| d.opacity(0.4))))
                            .child(div().absolute().inset_0().rounded(px(6.)).border_color(if on { theme.primary } else { theme.border }).map(|d| if on { d.border_2() } else { d.border_1() })),
                    )
                    .child(foot)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        this.press_slide(n, e, window, cx);
                        if e.click_count == 2 {
                            this.pull = None;
                            this.way_turn(Way::Sorter, cx);
                            this.go(n, cx);
                            this.take_side(Side::Stage, window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.slide_menu(Some(n), e.position, window, cx)))
                    .into_any_element()
            })
            .collect();
        let line = self.sorter_line.filter(|_| self.pull.as_ref().is_some_and(|p| p.moved)).map(|(x, y)| div().absolute().left(px(x - 1.)).top(px(y)).w(px(2.)).h(px(s.tall_one)).rounded(px(1.)).bg(theme.primary));
        let list = div()
            .id("deck-sorter-room")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.sorter_scroll)
            .child(div().relative().w_full().h(px(s.tall)).children(heads).children(slides).children(line));
        self.list_room("deck-sorter-list", list, cx).vertical_scrollbar(&self.sorter_scroll).into_any_element()
    }

    /// PowerPoint's page of notes: the slide small at the head of a sheet, and its notes under it.
    pub(super) fn render_page(&mut self, (w, h): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(deck) = self.deck().cloned().map(|d| self.drawn(d)) else { return div().into_any_element() };
        let (pw, ph) = (deck.notes_size.width as f32, deck.notes_size.height as f32);
        let by = ((w - 2. * size::SIDE) / pw).min((h - 2. * size::SIDE) / ph).min(size::PAGE / pw).max(0.1);
        let (sw, sh) = (pw * by, ph * by);
        // Where the master of the notes has the slide and the words, or PowerPoint where the file has none.
        let place = |kind: deckcraft_model::PhType, plain: [f32; 4]| {
            let at = deck.notes_master.as_ref().and_then(|m| m.shapes.iter().find(|s| s.ph_type() == Some(kind))?.xfrm);
            at.map_or(plain, |x| [x.x as f32 / pw, x.y as f32 / ph, x.w as f32 / pw, x.h as f32 / ph]).map(|v| v.clamp(0., 1.))
        };
        let (image, words) = (place(deckcraft_model::PhType::SlideImage, [0.1, 0.125, 0.8, 0.3375]), place(deckcraft_model::PhType::Body, [0.1, 0.48, 0.8, 0.39375]));
        // The slide keeps its form in the room it is given.
        let form = (deck.slide_size.width / deck.slide_size.height.max(1.)) as f32;
        let (iw, ih) = (image[2] * sw, image[3] * sh);
        let (iw, ih) = if iw / ih.max(1.) > form { (ih * form, ih) } else { (iw, iw / form) };
        let (ix, iy) = (image[0] * sw + (image[2] * sw - iw) / 2., image[1] * sh + (image[3] * sh - ih) / 2.);
        let wide = (iw * window.scale_factor()).round() as u32;
        let at = self.slide();
        if let Some(of) = draw::Of::new(&deck, at, wide.min(draw::WHOLE), false) {
            draw::want_stage(self, &deck, vec![of], cx);
        }
        let picture = self.state().and_then(|d| d.current_slide()).and_then(|s| self.shots.on_stage(s.id)).map(|s| s.image.clone());
        let page = div()
            .id("deck-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .child(
                div().w_full().min_h_full().py(px(size::SIDE)).flex().justify_center().child(
                    v_flex()
                        .w(px(sw))
                        .h(px(sh))
                        .flex_shrink_0()
                        .relative()
                        .bg(white())
                        .border_1()
                        .border_color(theme.border)
                        .shadow_sm()
                        .child(div().absolute().left(px(ix)).top(px(iy)).w(px(iw)).h(px(ih)).border_1().border_color(rgb(0x7F7F7F)).children(picture.map(|p| img(ImageSource::Render(p)).size_full())))
                        .child(
                            // The sheet is white in both appearances, and so its words are dark.
                            div()
                                .absolute()
                                .left(px(words[0] * sw))
                                .top(px(words[1] * sh))
                                .w(px(words[2] * sw))
                                .h(px(words[3] * sh))
                                .text_color(rgb(0x1C1C1E))
                                .text_size(px(12. * by))
                                .child(gpui_component::input::Textarea::new(&self.notes).appearance(false).bordered(false).h(relative(1.))),
                        ),
                ),
            );
        div().relative().size_full().child(page).vertical_scrollbar(&self.page_scroll).into_any_element()
    }

    /// Every slide's title with its words under it: a press puts the caret there.
    pub(super) fn render_outline(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(deck) = self.deck().cloned() else { return div().into_any_element() };
        let now = self.slide();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (n, slide) in deck.slides.iter().enumerate() {
            let on = n == now;
            let title = if self.mastering() { slide.name.clone() } else { slide.title() };
            rows.push(
                h_flex()
                    .id(("deck-outline", n))
                    .items_start()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .mt(px(if n == 0 { 4. } else { 8. }))
                    .mx(px(4.))
                    .rounded(px(6.))
                    .when(on, |d| d.bg(theme.foreground.opacity(0.06)))
                    .cursor_pointer()
                    .child(div().w(px(20.)).flex_shrink_0().text_right().text_size(px(11.)).pt(px(1.)).text_color(if on { theme.link } else { theme.muted_foreground }).child((n + 1).to_string()))
                    .child(div().flex_1().min_w_0().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(if title.trim().is_empty() { tf("Slide {n}", &[("n", &(n + 1))]) } else { title.split_whitespace().collect::<Vec<_>>().join(" ") }))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.way = Way::Slide;
                        this.go(n, cx);
                        this.take_side(Side::List, window, cx);
                    }))
                    .into_any_element(),
            );
            for (shape, k, level, words) in lines_of(slide) {
                rows.push(
                    h_flex()
                        .id(ElementId::Name(format!("deck-line-{n}-{}-{k}", shape.0).into()))
                        .items_start()
                        .gap(px(6.))
                        .pl(px(38. + level as f32 * 13.))
                        .pr(px(10.))
                        .py(px(2.))
                        .text_size(px(12.5))
                        .text_color(theme.foreground.opacity(0.85))
                        .cursor_text()
                        .child(div().mt(px(7.)).size(px(3.5)).flex_shrink_0().rounded(px(2.)).bg(theme.muted_foreground))
                        .child(div().flex_1().min_w_0().child(words))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            this.way = Way::Slide;
                            if this.slide() != n {
                                this.go(n, cx);
                            }
                            this.run("text.edit", json!({"id": shape.0, "at": [k, usize::MAX >> 12]}), cx);
                            this.take_side(Side::Stage, window, cx);
                            this.caret_in_view();
                        }))
                        .into_any_element(),
                );
            }
        }
        div()
            .id("deck-outline-room")
            .key_context(LIST_CONTEXT)
            .size_full()
            .track_focus(&self.list_focus)
            .on_key_down(cx.listener(Self::list_key))
            .child(div().id("deck-outline-rows").size_full().overflow_y_scroll().track_scroll(&self.list_scroll).child(v_flex().pb(px(16.)).children(rows)))
            .vertical_scrollbar(&self.list_scroll)
            .into_any_element()
    }
}

fn size_of(w: f32, h: f32) -> gpui::Size<Pixels> {
    gpui::size(px(w), px(h))
}

/// The words of a slide's places but its title: which shape, which line of it, how deep, and the words.
fn lines_of(slide: &deckcraft_model::Slide) -> Vec<(ShapeId, usize, u8, String)> {
    let holds = |s: &&Shape| s.ph_type().is_some_and(|k| !k.is_title() && !k.is_footer_kind());
    slide.shapes.iter().filter(holds).filter_map(|s| Some((s.id, s.text.as_ref()?))).flat_map(|(id, t)| t.paragraphs.iter().enumerate().filter(|(_, p)| !p.text().trim().is_empty()).map(move |(k, p)| (id, k, p.level, p.text().replace('\u{b}', " ")))).collect()
}

/// Round the sorter's slides, between them, and under each for its number.
const PAD: f32 = 20.;
const GAP: f32 = 18.;
const FOOT: f32 = 28.;
/// About as wide as a slide of the sorter is.
const WIDE: f32 = 200.;

struct Sorted {
    wide_one: f32,
    tall_one: f32,
    heads: Vec<f32>,
    /// Where each slide stands that is not folded away.
    slides: Vec<Option<(f32, f32)>>,
    tall: f32,
}

impl Sorted {
    fn of(w: f32, by: f32, n: usize, of: &[usize], sections: usize, folded: &dyn Fn(usize) -> bool) -> Sorted {
        let room = w - 2. * PAD;
        let across = ((room + GAP) / (WIDE + GAP)).floor().max(1.);
        let wide = ((room - GAP * (across - 1.)) / across).min(WIDE * 1.5).floor();
        let tall = (wide * by).round();
        let across = across as usize;
        let (mut heads, mut slides, mut y) = (Vec::new(), Vec::new(), PAD);
        let mut lay = |count: usize, y: &mut f32| {
            for k in 0..count {
                slides.push(Some((PAD + (k % across) as f32 * (wide + GAP), *y + (k / across) as f32 * (tall + FOOT))));
            }
            *y += count.div_ceil(across) as f32 * (tall + FOOT);
        };
        if of.is_empty() {
            lay(n, &mut y);
        } else {
            let mut hidden: Vec<(usize, usize)> = Vec::new();
            let mut before = 0;
            for s in 0..sections {
                heads.push(y);
                y += super::sections::HEAD + 4.;
                let count = of.iter().filter(|x| **x == s).count();
                if folded(s) {
                    hidden.push((before, count));
                } else {
                    lay(count, &mut y);
                }
                before += count;
                y += 4.;
            }
            for (at, count) in hidden {
                slides.splice(at..at, vec![None; count]);
            }
        }
        Sorted { wide_one: wide, tall_one: tall, heads, slides, tall: y + PAD }
    }

    /// Before which slide something let go at a point would be, in which section, and where the line that says so stands.
    fn gap(&self, x: f32, y: f32, of: &[usize]) -> Option<(usize, Option<usize>, (f32, f32))> {
        let near = self.slides.iter().enumerate().filter_map(|(n, p)| Some((n, (*p)?))).min_by(|a, b| {
            let far = |p: (f32, f32)| (p.0 + self.wide_one / 2. - x).powi(2) + (2. * (p.1 + self.tall_one / 2. - y)).powi(2);
            far(a.1).total_cmp(&far(b.1))
        })?;
        let (n, (px, py)) = near;
        let after = x > px + self.wide_one / 2.;
        Some((n + usize::from(after), of.get(n).copied(), (if after { px + self.wide_one + GAP / 2. } else { px - GAP / 2. }, py)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;
    use deckcraft_engine::geom::Rect;

    #[test]
    fn guides_are_kept_as_powerpoint_keeps_them() {
        let mut deck = (*Session::with_new().doc().unwrap().doc).clone();
        deck.raw_ext = Some("<p:ext xmlns:p=\"p\" uri=\"{other}\"><x/></p:ext><p:ext xmlns:p=\"p\" uri=\"{EFAFB233-063F-42B5-8137-9DF3F51BA10A}\"><p15:sldGuideLst xmlns:p15=\"q\"><p15:guide id=\"1\" orient=\"horz\" pos=\"2160\"><p15:clr>c</p15:clr></p15:guide><p15:guide id=\"2\" pos=\"3840\"/></p15:sldGuideLst></p:ext>".into());
        let mut all = guides(&deck);
        assert_eq!(all, [Guide { across: true, at: 270. }, Guide { across: false, at: 480. }]);
        all[1].at = 100.5;
        all.push(Guide { across: true, at: 20. });
        put_guides(&mut deck, &all);
        assert_eq!(guides(&deck), all);
        let raw = deck.raw_ext.clone().unwrap();
        assert!(raw.contains("{other}") && raw.contains(">c<"), "{raw}");
        put_guides(&mut deck, &[]);
        assert!(guides(&deck).is_empty() && deck.raw_ext.unwrap().contains("{other}"));
    }

    #[test]
    fn what_is_carried_is_drawn_to_the_nearest_guide() {
        let all = [Guide { across: false, at: 100. }, Guide { across: true, at: 50. }];
        assert_eq!(drawn_to(Rect::new(97., 10., 147., 30.), &all, 5.), (3., 0.));
        assert_eq!(drawn_to(Rect::new(52., 26., 152., 72.), &all, 5.), (-2., 1.));
        assert_eq!(drawn_to(Rect::new(0., 0., 20., 20.), &all, 5.), (0., 0.));
    }

    #[test]
    fn the_sorter_lays_slides_in_rows_under_their_sections() {
        let s = Sorted::of(900., 0.5625, 5, &[], 0, &|_| false);
        assert!(s.slides[0].unwrap().1 == s.slides[1].unwrap().1 && s.slides[4].unwrap().1 > s.slides[0].unwrap().1);
        assert_eq!(s.gap(s.slides[1].unwrap().0 + 2., s.slides[1].unwrap().1 + 5., &[]).unwrap().0, 1);
        let s = Sorted::of(900., 0.5625, 5, &[0, 0, 1, 1, 1], 2, &|n| n == 0);
        assert_eq!((s.slides[0], s.slides.len(), s.heads.len()), (None, 5, 2));
        assert_eq!(s.gap(-50., s.slides[2].unwrap().1, &[0, 0, 1, 1, 1]).unwrap(), (2, Some(1), (PAD - GAP / 2., s.slides[2].unwrap().1)));
    }
}
