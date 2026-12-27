//! What a PDF is drawn as: the pages in view, each its small picture with
//! the sharp squares over it, and what is selected and found laid over
//! those; its links; and, for a locked file, a place for its password.

use super::*;

use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{h_flex, v_flex};

use crate::widgets::Lights as _;
use crate::pane::{FindClose, FindNextHere, FindPreviousHere};
use crate::widgets::{choice_pill, swallow_click, Press};

/// How many links of the pages in view answer the pointer.
const LINKS: usize = 600;

/// A page of the view, put together before it is painted: places from the
/// view's corner.
struct Paper {
    at: Bounds<Pixels>,
    ground: Rgba,
    layers: Vec<(Bounds<Pixels>, Made)>,
    marks: Vec<(Bounds<Pixels>, Rgba)>,
}

pub(super) fn color([r, g, b, a]: [u8; 4]) -> Rgba {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: a as f32 / 255. }
}

/// How many squares of a page are drawn at a time, by how long it takes to read.
fn block_for(took: Option<&Duration>) -> u16 {
    match took {
        Some(t) if *t > VERY_SLOW => 4,
        Some(t) if *t > SLOW => 2,
        _ => 1,
    }
}

impl Reader {
    pub(super) fn block_of(&self, page: usize) -> u16 {
        block_for(self.took.get(&page))
    }

    /// What moves by itself: a glide, and a drag carried past the edge,
    /// which pulls the pages along. Whether either does.
    fn move_on(&mut self, cx: &mut Context<Self>) -> bool {
        let mut moves = self.loosen(cx);
        if let Some((from, to, at)) = self.glide {
            let (t, on) = crate::widgets::run(at, GLIDE);
            self.roll.set((self.roll.at().0, from + (to - from) * t as f64));
            moves = on;
            if !on {
                self.glide = None;
            }
        }
        if let Some((at, last)) = self.pulled.filter(|_| self.drag.is_some()) {
            // By the clock: a screen of more frames a second is no faster.
            let took = last.elapsed().as_secs_f32().min(0.05);
            let view = self.roll.0.view.get();
            let by = |v: Pixels, a: Pixels, b: Pixels| {
                let over = if v < a { f32::from(v - a).min(-4.) } else if v >= b - px(1.) { f32::from(v - b).max(4.) } else { 0. };
                ((over * 18.).clamp(-2400., 2400.) * took) as f64
            };
            let (x, y) = self.roll.at();
            self.roll.set((x + by(at.x, view.left(), view.right()), y + by(at.y, view.top(), view.bottom())));
            self.pulled = Some((at, Instant::now()));
            self.dragged(at, cx);
            moves = true;
        }
        moves
    }

    /// The pages in view put together from what is on the shelf, and the
    /// rest asked for.
    fn put_together(&mut self, cx: &mut Context<Self>) -> Vec<Paper> {
        let Some(doc) = self.doc().cloned() else { return Vec::new() };
        if self.layout.len() == 0 {
            return Vec::new();
        }
        self.shelf.begin();
        let scale = self.scale;
        let still = self.moving.is_none_or(|at| at.elapsed() >= STILL);
        if still {
            self.moving = None;
        }
        let look = Look { doc: 0, page: 0, turn: self.turn, night: self.night, scale: tiles::steps(self.layout.usual * scale) };
        let room = self.view_room();
        let at = self.roll.at();
        let plan = {
            let (shelf, took) = (&self.shelf, &self.took);
            let block = |page: usize| block_for(took.get(&page));
            tiles::plan(look, &|page| doc.leaves[page], &doc.sizes, &self.layout, at, room, scale, still, &|key| shelf.has(key), &block)
        };
        let snap = |v: f64| ((v * scale as f64).round() / scale as f64) as f32;
        let (hits, sel) = (self.marks_found(&plan.seen), self.sel);
        let mut whole = true;
        let mut papers = Vec::new();
        for (page, squares) in &plan.seen {
            let page = *page;
            let (leaf, drawn) = doc.leaves[page];
            let zoom = self.layout.zoom(page);
            let look = Look { page: leaf, doc: drawn, scale: tiles::steps(zoom * scale), ..look };
            let before = self.before.get(&leaf).copied();
            let size_of = doc.sizes[page];
            let [left, top, w, h] = self.layout.page(page);
            let corner = point(px(snap(left - at.0)), px(snap(top - at.1)));
            let mut layers = Vec::new();
            // A part of the page at a size of its own, where it stands at
            // this one.
            let place = |look: &Look, part: Part, made: &Made| {
                let k = zoom / look.pixels();
                let (pw, ph) = layout::turned(size_of, look.turn);
                let (pw, ph) = ((pw * look.pixels()).ceil(), (ph * look.pixels()).ceil());
                match part {
                    Part::Whole => Bounds::new(corner, size(px(w as f32), px(h as f32))),
                    Part::Tile(c, r) => {
                        let (x, y) = (c as f32 * tiles::TILE as f32, r as f32 * tiles::TILE as f32);
                        let (tw, th) = match made {
                            Made::Image(image, _) => (image.size(0).width.0 as f32, image.size(0).height.0 as f32),
                            Made::Flat(_) => ((pw - x).clamp(0., tiles::TILE as f32), (ph - y).clamp(0., tiles::TILE as f32)),
                        };
                        Bounds::new(corner + point(px(x * k), px(y * k)), size(px(tw * k), px(th * k)))
                    }
                }
            };
            let exact: Vec<((Look, Part), Option<Made>)> = squares.iter().map(|(c, r)| (look, Part::Tile(*c, *r))).map(|key| (key, self.shelf.get(&key))).collect();
            let sharp = exact.iter().all(|(_, made)| made.is_some());
            whole &= sharp;
            let small = Look { scale: tiles::whole_scale(size_of), ..look };
            match self.shelf.get(&(small, Part::Whole)) {
                Some(made) => layers.push((place(&small, Part::Whole, &made), made)),
                None => {
                    if let Some((was, made)) = before.map(|doc| Look { doc, ..small }).and_then(|was| Some((was, self.shelf.get(&(was, Part::Whole))?))) {
                        layers.push((place(&was, Part::Whole, &made), made));
                    }
                }
            }
            if !sharp {
                // Until its own squares are in, those of the size it was at
                // and of the file before it was written anew.
                for ((was, part), made) in self.shelf.others(&look) {
                    layers.push((place(&was, part, &made), made));
                }
                if let Some(doc) = before {
                    let was = Look { doc, ..look };
                    for (key, _) in exact.iter().filter(|(_, made)| made.is_none()) {
                        if let Some(made) = self.shelf.get(&(was, key.1)) {
                            layers.push((place(&was, key.1, &made), made));
                        }
                    }
                }
            }
            layers.extend(exact.into_iter().filter_map(|((look, part), made)| made.map(|made| (place(&look, part, &made), made))));
            let box_of = |b: [f32; 4]| {
                let [x0, y0, x1, y1] = layout::turn_box(b, size_of, self.turn);
                Bounds::new(corner + point(px(x0 * zoom), px(y0 * zoom)), size(px((x1 - x0) * zoom), px((y1 - y0) * zoom)))
            };
            let mut marks: Vec<(Bounds<Pixels>, Rgba)> = hits.iter().filter(|(p, ..)| *p == page).map(|(_, b, on)| (box_of(*b), if *on { rgba(crate::sight::HERE) } else { rgba(crate::sight::FOUND) })).collect();
            if let Some((from, to)) = sel.filter(|(from, to)| from.0 <= page && page <= to.0) {
                if let Some(words) = doc.words_now(page) {
                    let range = if page == from.0 { from.1 } else { 0 }..if page == to.0 { to.1 } else { words.len() };
                    marks.extend(words.marks(range.start.min(words.len())..range.end).into_iter().map(|b| (box_of(b), rgba(0x2f7cf655))));
                }
            }
            let ground = if self.night { color(hayro::NIGHT_PAPER) } else { color([255; 4]) };
            papers.push(Paper { at: Bounds::new(corner, size(px(w as f32), px(h as f32))), ground, layers, marks });
        }
        if whole {
            self.marks_drawn();
        }
        if whole && !self.before.is_empty() {
            self.before.clear();
            let now: HashMap<u32, u64> = doc.leaves.iter().copied().collect();
            let gone = self.shelf.keep(|(look, _)| now.get(&look.page) == Some(&look.doc));
            drop_images(gone, cx);
        }
        drop_images(self.shelf.off_the_card(), cx);
        if whole && self.timed < 2 && !papers.is_empty() {
            self.timed = 2;
            timed("sharp");
        } else if self.timed == 0 && papers.iter().any(|p| !p.layers.is_empty()) {
            self.timed = 1;
            timed("drawn");
        }
        let mut tasks: Vec<Task> = plan.tasks.into_iter().filter(|t| !matches!(t, Task::Words(_, page) if self.links.contains_key(&(*page as usize)) && doc.words_now(*page as usize).is_some())).collect();
        self.side_tasks(&doc, &mut tasks);
        let washes: Vec<(Bounds<Pixels>, Rgba)> = papers.iter().flat_map(|p| p.marks.iter().copied()).collect();
        self.glasses(&washes, still, &mut tasks, cx);
        if tasks != self.asked {
            work::want(self.id, &doc, tasks.clone(), &self.tell);
            self.asked = tasks;
        }
        self.marks_read(plan.seen.iter().map(|s| s.0), cx);
        papers
    }

    /// The links of the pages in view: a hand over each, its address or its
    /// page in a label, and a press follows it.
    fn draw_links(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(doc) = self.doc() else { return Vec::new() };
        let (x, y) = self.roll.at();
        let room = self.view_room();
        let mut out = Vec::new();
        for page in self.layout.between(y, y + room.1 as f64) {
            let Some(links) = self.links.get(&page) else { continue };
            let [left, top, ..] = self.layout.page(page);
            for (ix, link) in links.iter().enumerate() {
                let b = layout::turn_box(link.at, doc.sizes[page], self.turn).map(|v| v * self.layout.zoom(page));
                let at = ((left - x) as f32 + b[0], (top - y) as f32 + b[1]);
                if at.1 > room.1 || at.1 + b[3] - b[1] < 0. || out.len() >= LINKS {
                    continue;
                }
                let words: SharedString = match &link.goes {
                    Goes::Web(url) => crate::links::said(url),
                    Goes::Place((page, _)) => crate::i18n::tf("Page {n}", &[("n", &(page + 1))]).into(),
                };
                let goes = link.goes.clone();
                out.push(
                    div()
                        .id(("pdf-link", page * 4096 + ix))
                        .absolute()
                        .left(px(at.0))
                        .top(px(at.1))
                        .w(px(b[2] - b[0]))
                        .h(px(b[3] - b[1]))
                        .rounded(px(2.))
                        .cursor_pointer()
                        .lights(format!("pdf-link-{}-{page}-{ix}", cx.entity_id()), cx.theme().primary.opacity(0.12))
                        .managed_tooltip(move |window, cx| crate::widgets::tip(words.clone(), window, cx))
                        // The words under it are not picked up by the press.
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus, cx);
                            cx.stop_propagation();
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            swallow_click(window, cx);
                            this.follow(&goes, cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn draw_pages(&mut self, moves: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let papers = self.put_together(cx);
        let edge = theme.border;
        let (view, this) = (self.roll.0.clone(), cx.entity().downgrade());
        let dragging = self.drag.is_some() || self.marking.grip.is_some();
        // With a tool in the hand a press is the tool's, on a link too.
        let links = if self.marking.hand.is_some() { Vec::new() } else { self.draw_links(cx) };
        let fields = self.draw_fields(cx);
        let writing = self.draw_writing(cx);
        let card = self.draw_card(cx);
        let area = self.draw_area(cx);
        let glasses = self.draw_glasses(cx);
        let pages: Vec<usize> = self.layout.between(self.roll.at().1, self.roll.at().1 + self.view_room().1 as f64).collect();
        let drawn = self.marks_over(&pages);
        let accent = theme.primary;
        let held = self.marking.grip.is_some();
        let over = self.pointer.unwrap_or(if self.over_words { Cursor::Text } else { Cursor::Arrow });
        let sideways = self.roll.most().0 > 0.5;
        div()
            .id("pdf-pages")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .pointer(over)
            .child(
                canvas(
                    move |b, _, _| {
                        view.view.set(b);
                        b.origin
                    },
                    move |b, origin, window, cx| {
                        window.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |window| {
                            for paper in papers {
                                let at = Bounds::new(paper.at.origin + origin, paper.at.size);
                                window.paint_quad(quad(at.dilate(px(1.)), px(0.), edge, px(0.), edge, BorderStyle::default()));
                                window.paint_quad(fill(at, paper.ground));
                                for (place, made) in paper.layers {
                                    let place = Bounds::new(place.origin + origin, place.size);
                                    match made {
                                        Made::Flat(c) => window.paint_quad(fill(place, color(c))),
                                        Made::Image(image, _) => {
                                            let _ = window.paint_image(place, place, Corners::default(), image, 0, false);
                                        }
                                    }
                                }
                                for (place, ink) in paper.marks {
                                    window.paint_quad(fill(Bounds::new(place.origin + origin, place.size), ink));
                                }
                            }
                            for one in drawn {
                                over::paint(one, origin, accent, window);
                            }
                        });
                        if dragging {
                            // Heard wherever the pointer is carried.
                            let on = this.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ = on.update(cx, |this, cx| {
                                        this.shift = e.modifiers.shift;
                                        if e.pressed_button == Some(MouseButton::Left) { this.dragged(e.position, cx) } else { this.released(window, cx) }
                                    });
                                }
                            });
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ = this.update(cx, |this, cx| {
                                        this.released(window, cx);
                                        cx.notify();
                                    });
                                }
                            });
                        }
                        let _ = cx;
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.press(e, window, cx);
                    swallow_click(window, cx);
                }),
            )
            // A press let go before a frame was drawn between: nothing follows
            // the pointer yet (`dragging`).
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.marking.grip.is_some() || this.drag.is_some() {
                        this.released(window, cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.page_menu(e.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                let over = this.drag.is_some() || this.on_page(e.position).is_some_and(|(page, x, y)| this.words_of(page).is_some_and(|w| w.on(x, y).is_some()));
                let pointer = this.marks_cursor(e.position);
                if this.magnifying.on {
                    this.magnifying.at = Some(e.position);
                    cx.notify();
                }
                if over != this.over_words || pointer != this.pointer {
                    (this.over_words, this.pointer) = (over, pointer);
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                this.wheel(e, cx);
            }))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                cx.stop_propagation();
                if !this.glass_zoomed(crate::magnet::by_pinch(e.delta), cx) {
                    this.zoom_by(crate::magnet::by_pinch(e.delta), e.position, cx);
                }
            }))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                // Off the pages there is nothing for it to show.
                if !over && this.magnifying.at.take().is_some() {
                    cx.notify();
                }
            }))
            .children(links)
            .children(fields)
            .children(writing)
            .children(card)
            .children(area)
            .children(glasses)
            .when(held, |d| d.child(div().absolute().inset_0().pointer(over)))
            .when(moves, |d| d.child(crate::widgets::next_frame()))
            .vertical_scrollbar(&self.roll)
            .when(sideways, |d| d.horizontal_scrollbar(&self.roll))
            .into_any_element()
    }

    /// A locked file: a lock, a field for its password, and under it, in
    /// room that is there before, what was wrong with the last.
    fn draw_lock(&self, wrong: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let input = self.password_input.read(cx);
        let (focus, empty) = (input.focus_handle(cx), input.value().is_empty());
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(icons::icon("scenes/locked.svg", px(72.)))
            .child(div().text_size(px(13.)).text_color(theme.muted_foreground).child(t("This PDF is locked.")))
            .child(
                // The field gives way in a narrow pane, which cut it and the button.
                h_flex()
                    .w_full()
                    .px(px(16.))
                    .justify_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("pdf-password")
                            .track_focus(&focus)
                            .w(px(220.))
                            .min_w_0()
                            .h(px(28.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(7.))
                            .bg(gpui_component::input::ground(&theme))
                            .text_size(px(12.5))
                            .child(gpui_component::input::Input::new(&self.password_input).appearance(false).bordered(false).px(px(0.))),
                    )
                    .child(choice_pill("pdf-unlock", "icons/arrow-right.svg", t("Open"), Press::Primary, empty, &theme).when(!empty, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| {
                            swallow_click(window, cx);
                            this.unlock(window, cx);
                        }))
                    })),
            )
            .child(div().h(px(18.)).text_size(px(12.)).text_color(theme.danger).when(wrong && empty, |d| d.child(t("That is not its password."))))
            .into_any_element()
    }
}

/// With `<NAME>_TIMING` set, how long after the process began the first
/// pages were there.
fn timed(what: &str) {
    if crate::env("TIMING").is_some() {
        eprintln!("files: pages {what} at {} ms", crate::BEGAN.get().map_or(0, |b| b.elapsed().as_millis()));
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().mode.is_dark();
        self.night = {
            let kept = places::kept();
            if dark { kept.night } else { kept.night_by_day }
        };
        if let Stage::Locked(_) = self.stage {
            if self.focus.is_focused(window) {
                let field = self.password_input.read(cx).focus_handle(cx);
                window.focus(&field, cx);
            }
        }
        self.side.step(self.room.0);
        self.card = crate::pane::FIND_CARD_H * self.find_out(cx);
        let over = if self.find.open && !self.framed { crate::pane::FIND_CARD_H as f64 } else { 0. };
        if self.roll.0.over.replace(over) > over {
            // At the pages' top the room it stood over goes with it.
            let y = self.heading_for();
            if y < 0. {
                self.glide_to(0., cx);
            }
        }
        self.lay_out(cx);
        let moves = self.move_on(cx);
        let body = match &self.stage {
            Stage::Opening => div().into_any_element(),
            Stage::Locked(wrong) => self.draw_lock(*wrong, cx),
            Stage::Open(_) => {
                let pages = if self.contact.on { self.draw_contact(cx) } else { self.draw_pages(moves, cx) };
                self.keep_soon(cx);
                h_flex().size_full().items_stretch().children(self.draw_side(cx)).child(pages).into_any_element()
            }
        };
        let find = self.find_card(cx);
        let asks = self.draw_asks(window, cx);
        v_flex()
            .id("reader")
            .key_context(READER_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(Self::key))
            .on_click(|_, window, cx| swallow_click(window, cx))
            .on_action(cx.listener(|this, _: &NextPage, _, cx| this.turn_page(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousPage, _, cx| this.turn_page(false, cx)))
            .on_action(|_: &GoToPage, window, cx| crate::viewer::ask_page(window, cx))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.history(true, cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.history(false, cx)))
            .on_action(cx.listener(|this, _: &FitPage, _, cx| this.whole_page(cx)))
            .on_action(cx.listener(|this, _: &TurnLeft, _, cx| this.turn_key(3, cx)))
            .on_action(cx.listener(|this, _: &TurnRight, _, cx| this.turn_key(1, cx)))
            .on_action(cx.listener(|this, _: &ContactSheet, _, cx| this.contact_turn(cx)))
            .on_action(cx.listener(|this, _: &TwoPages, _, cx| this.set_two(!this.two, cx)))
            .on_action(cx.listener(|this, _: &MarkPage, _, cx| this.bookmark(this.page_now(), cx)))
            .on_action(cx.listener(|this, _: &DarkPages, _, cx| this.toggle_night(cx)))
            .on_action(cx.listener(|this, _: &MarkUp, window, cx| this.marks_turn(window, cx)))
            .on_action(cx.listener(|this, _: &HighlightWords, window, cx| this.take(hand::Hand::Highlight, window, cx)))
            .on_action(cx.listener(|this, _: &UnderlineWords, window, cx| this.take(hand::Hand::Underline, window, cx)))
            .on_action(cx.listener(|this, _: &StrikeWords, window, cx| this.take(hand::Hand::Strike, window, cx)))
            .on_action(cx.listener(|this, _: &FindNextHere, _, cx| this.find_key(true, cx)))
            .on_action(cx.listener(|this, _: &FindPreviousHere, _, cx| this.find_key(false, cx)))
            .on_action(cx.listener(|this, _: &FindClose, window, cx| {
                if !this.find_close(window, cx) {
                    cx.propagate();
                }
            }))
            .child(div().relative().flex_1().min_h_0().w_full().child(body).children(find.map(|find| div().absolute().top_0().left(px(self.side.takes())).right_0().child(find))).children(asks))
    }
}
