//! What the panel beside the slide has in it (`panel.rs`): the slides small,
//! the ones in view alone, chosen by a press, several with ⇧ and ⌘, dragged
//! into another order, and made, copied and taken out from their menu and
//! the keys; or their titles.

use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{Icon, Sizable as _};

use super::*;

/// Around a slide, and between two.
const PAD: f32 = 10.;
const GAP: f32 = 10.;
/// The room a slide's number has, before it.
const NUMBER: f32 = 20.;

/// Slides being dragged: which, from where, and where they would go.
pub struct Pull {
    from: Point<Pixels>,
    pub moved: bool,
    /// Before which slide they would be, in which section, and where the line that says so is.
    pub to: usize,
    pub into: Option<usize>,
    line: f32,
}

impl Paneled for DeckPane {
    fn panel(&mut self) -> &mut Panel {
        &mut self.beside
    }

    fn panel_room(&self) -> f32 {
        self.room.0
    }

    fn panel_head(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_picker(window, cx);
        self.go(ix, cx);
        self.from_slide = self.state().and_then(|d| d.current_slide()).map(|s| s.id);
        self.take_side(Side::List, window, cx);
    }

    fn panel_page(&mut self, _: usize, _: &mut Window, _: &mut Context<Self>) {}

    fn panel_turned(&mut self, cx: &mut Context<Self>) {
        self.outlined = false;
        self.list_in_view();
        self.keep_side(cx);
    }
}

impl DeckPane {
    pub(crate) fn side_out(&self) -> bool {
        self.beside.is_out()
    }

    /// The panel out or away, as it was when it was last out.
    pub(crate) fn toggle_side(&mut self, cx: &mut Context<Self>) {
        self.outlined = false;
        let to = if self.beside.is_out() { Beside::None } else { self.beside.shows(true, true) };
        self.beside.turn(to);
        self.keep_side(cx);
        cx.notify();
    }

    fn keep_side(&self, cx: &mut Context<Self>) {
        places::kept().deck = Some(self.beside.what());
        cx.background_executor().spawn(async { places::write() }).detach();
    }

    /// The panel as wide as it stands now.
    pub(super) fn render_beside(&mut self, h: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.beside.takes() <= 0. {
            return None;
        }
        self.draw_lists(h, window, cx)
    }

    /// The same in a place of the product's own (`Viewer::navigation`).
    pub(crate) fn navigation(&mut self, room: Option<(f32, f32)>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.beside.stand(room);
        self.draw_lists(room?.1, window, cx)
    }

    fn draw_lists(&mut self, h: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let what = self.beside.shows(true, true);
        let gone = self.beside.going(what).map(|gone| {
            self.beside.hold(true);
            let gone = self.beside_list(gone, h, window, cx);
            self.beside.hold(false);
            gone
        });
        let list = self.beside_list(what, h, window, cx);
        Some(self.beside.draw(true, what, list, gone, cx))
    }

    /// The slides small, or their titles.
    fn beside_list(&mut self, what: Beside, h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if what == Beside::Contents && self.outlined {
            return self.render_outline(cx);
        }
        if what == Beside::Contents {
            let deck = self.deck().cloned();
            let same = match (&self.titled, &deck) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if !same {
                self.beside.take_heads(heads_by_level(self.titles().into_iter().map(|t| (1, t))), None);
                self.titled = deck;
            }
            let now = Some(self.slide());
            let titles = self.beside.draw_heads(now, h, cx);
            div()
                .id("deck-titles")
                .key_context(LIST_CONTEXT)
                .size_full()
                .track_focus(&self.list_focus)
                .on_key_down(cx.listener(Self::list_key))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.slide_menu(None, e.position, window, cx)))
                .child(titles)
                .into_any_element()
        } else {
            self.render_list(h, window, cx)
        }
    }

    /// How wide the list is: the panel's width, less its line.
    fn list_w(&self) -> f32 {
        self.beside.wide() - 1.
    }

    fn thumb(&self, w: f32) -> (f32, f32) {
        let size = self.deck().map_or((16., 9.), |d| (d.slide_size.width as f32, d.slide_size.height as f32));
        let tw = w - PAD - NUMBER - 12.;
        (tw, (tw * size.1 / size.0.max(1.)).round().clamp(20., 400.))
    }

    /// The slide showing brought into view in the list.
    pub(super) fn list_in_view(&mut self) {
        self.sorter_in_view();
        if self.beside.shows(true, true) == Beside::Contents {
            return;
        }
        self.unfold_here();
        let row = self.thumb(self.list_w()).1 + GAP;
        let tall = f32::from(self.list_scroll.bounds().size.height);
        if tall <= row {
            return;
        }
        let top = self.list_rows(PAD, row, GAP).slides.get(self.slide()).copied().flatten().unwrap_or(PAD);
        let seen = -f32::from(self.list_scroll.offset().y);
        let to = if top - GAP < seen { top - GAP } else if top + row > seen + tall { top + row - tall } else { return };
        self.list_scroll.set_offset(point(px(0.), px(-to.max(0.))));
    }

    /// A section's head brought into the list's sight: one out of it is not drawn.
    pub(super) fn head_in_view(&mut self, n: usize) {
        let row = self.thumb(self.list_w()).1 + GAP;
        let Some(top) = self.list_rows(PAD, row, GAP).heads.get(n).copied() else { return };
        let (seen, tall) = (-f32::from(self.list_scroll.offset().y), f32::from(self.list_scroll.bounds().size.height));
        let foot = top + super::sections::HEAD;
        if top < seen || foot > seen + tall {
            self.list_scroll.set_offset(point(px(0.), px(-(if top < seen { top } else { foot - tall }).max(0.))));
        }
    }

    /// The slide showing where a place jumped to stands (`sight.rs`): it was gone to from another by the find, a number, a link or an undo. Where it is the one that showed, nothing moves.
    pub(super) fn list_jump(&mut self, from: usize) {
        if self.slide() == from {
            return;
        }
        self.unfold_here();
        let row = (self.thumb(self.list_w()).1 + GAP) as f64;
        let tall = f32::from(self.list_scroll.bounds().size.height) as f64;
        if self.beside.shows(true, true) == Beside::Contents || tall <= row {
            return;
        }
        let rows = self.list_rows(PAD, row as f32, GAP);
        let top = rows.slides.get(self.slide()).copied().flatten().unwrap_or(PAD) as f64;
        if let Some(to) = crate::sight::jump(top, top + row - GAP as f64, -f32::from(self.list_scroll.offset().y) as f64, tall) {
            let all = rows.tall as f64;
            self.list_scroll.set_offset(point(px(0.), px(-to.min((all - tall).max(0.)) as f32)));
        }
    }

    pub(super) fn press_slide(&mut self, n: usize, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        self.close_picker(window, cx);
        let Some(st) = self.state() else { return };
        let ids: Vec<SlideId> = st.doc.slides.iter().map(|s| s.id).collect();
        let Some(id) = ids.get(n).copied() else { return };
        let chosen = st.selection.slides.clone();
        let now = st.selection.slide;
        // A slide pressed on is in sight, and stays under the pointer.
        let off = self.list_scroll.offset();
        if e.modifiers.shift {
            let from = self.from_slide.and_then(|f| ids.iter().position(|x| *x == f)).unwrap_or(now);
            self.choose(from, n, cx);
        } else if e.modifiers.secondary(cx) {
            let mut next = chosen;
            match next.iter().position(|x| *x == id) {
                Some(at) if next.len() > 1 => {
                    next.remove(at);
                }
                Some(_) => {}
                None => next.push(id),
            }
            self.run("slide.selectSlides", json!({"ids": next.iter().map(|i| i.0).collect::<Vec<_>>()}), cx);
            self.from_slide = Some(id);
        } else {
            // One of several is pressed to drag them all; let go, it alone
            // is chosen.
            if !chosen.contains(&id) || chosen.len() < 2 {
                self.run("slide.go", json!({"index": n}), cx);
            }
            self.from_slide = Some(id);
            self.pull = Some(Pull { from: e.position, moved: false, to: n, into: None, line: 0. });
        }
        if self.way != super::view::Way::Sorter {
            self.list_scroll.set_offset(off);
        }
        self.take_side(Side::List, window, cx);
    }

    /// Every slide from one to another, the last the one showing.
    fn choose(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let all: Vec<usize> = if from <= to { (from..=to).collect() } else { (to..=from).rev().collect() };
        self.run("slide.selectSlides", json!({"indices": all}), cx);
    }

    fn pulled(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pull) = self.pull.as_mut() else { return };
        if !pull.moved && (at - pull.from).magnitude() < 4. {
            return;
        }
        pull.moved = true;
        if self.way == super::view::Way::Sorter {
            self.sorter_pull(at);
            return cx.notify();
        }
        self.pull_to(at);
        // Held near an end the list comes along for as long as it is.
        self.edge.last_drag_position = Some(at);
        let by = gpui_component::scroll::AutoScroll::compute_delta(at.y, self.list_scroll.bounds());
        self.edge.set(by, cx, |by, this: &mut Self, cx| {
            let (Some(at), true) = (this.edge.last_drag_position, this.pull.is_some()) else { return this.edge.stop() };
            let off = this.list_scroll.offset();
            this.list_scroll.set_offset(point(off.x, (off.y - by / 3.).clamp(-this.list_scroll.max_offset().y.max(px(0.)), px(0.))));
            this.pull_to(at);
            cx.notify();
        });
        cx.notify();
    }

    /// Before which slide the ones held would be, let go here.
    fn pull_to(&mut self, at: Point<Pixels>) {
        let row = self.thumb(self.list_w()).1 + GAP;
        let y = f32::from(at.y - self.list_scroll.bounds().top() - self.list_scroll.offset().y);
        let Some(place) = self.deck().map(|d| self.list_rows(PAD, row, GAP).gap(d, y, row, GAP)) else { return };
        if let Some(pull) = self.pull.as_mut() {
            (pull.to, pull.into, pull.line) = place;
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(pull) = self.pull.take() else { return };
        self.edge.stop();
        if !pull.moved {
            if self.state().is_some_and(|d| d.selection.slides.len() > 1) {
                let at = self.from_slide.and_then(|id| self.deck()?.slide_index(id)).unwrap_or(0);
                self.run("slide.go", json!({"index": at}), cx);
            }
            cx.notify();
            return;
        }
        self.move_chosen(pull.to, pull.into, cx);
    }

    /// The slides chosen put before the one at `to`, in their order, in the section said.
    pub(super) fn move_chosen(&mut self, to: usize, into: Option<usize>, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let chosen: Vec<SlideId> = st.doc.slides.iter().map(|s| s.id).filter(|id| st.selection.slides.contains(id)).collect();
        let order: Vec<SlideId> = st.doc.slides.iter().map(|s| s.id).collect();
        let next = moved(&order, &chosen, to);
        let of = self.deck().map(|d| super::sections::of_slides(d)).unwrap_or_default();
        let stays = into.is_none_or(|s| chosen.iter().filter_map(|id| order.iter().position(|o| o == id)).all(|n| of.get(n) == Some(&s)));
        if next == order && stays {
            cx.notify();
            return;
        }
        let steps = self.state().map_or(0, |st| st.history.undo.len());
        self.as_one(
            "Move Slide",
            |s| {
                for (at, id) in next.iter().enumerate() {
                    let from = s.doc().ok().and_then(|d| d.doc.slide_index(*id));
                    if let Some(from) = from.filter(|from| *from != at) {
                        let _ = s.execute("slide.move", &json!({"from": from, "to": at}));
                    }
                }
                let _ = s.edit(|_, _| Ok(()));
                s.execute("slide.selectSlides", &json!({"ids": chosen.iter().map(|i| i.0).collect::<Vec<_>>()})).is_ok()
            },
            cx,
        );
        if self.state().is_some_and(|st| st.history.undo.len() > steps) {
            self.moved_into(&chosen, into);
            self.after(cx);
        }
    }

    pub(super) fn list_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let cmd = m.secondary(cx);
        let (at, n) = (self.slide(), self.deck().map_or(0, |d| d.slides.len()));
        if n == 0 && !matches!(key, "enter" | "v" | "z") {
            return;
        }
        let step = |to: usize| to.min(n.saturating_sub(1));
        let to = match key {
            "up" | "down" if !cmd && self.way == super::view::Way::Sorter => self.sorter_step(key == "down").unwrap_or(at),
            "enter" if self.way == super::view::Way::Sorter => {
                self.way_turn(super::view::Way::Sorter, cx);
                self.take_side(Side::Stage, window, cx);
                return cx.stop_propagation();
            }
            "up" | "left" if !cmd => at.saturating_sub(1),
            "down" | "right" if !cmd => step(at + 1),
            "home" => 0,
            "end" => step(n),
            "pageup" => at.saturating_sub(5),
            "pagedown" => step(at + 5),
            "up" if cmd => {
                self.shift(true, cx);
                return cx.stop_propagation();
            }
            "down" if cmd => {
                self.shift(false, cx);
                return cx.stop_propagation();
            }
            _ => {
                match (key, cmd) {
                    ("backspace" | "delete", _) => self.run("slide.delete", json!({}), cx),
                    ("enter", false) => self.run("slide.new", json!({}), cx),
                    ("d", true) => self.run("slide.duplicate", json!({}), cx),
                    ("a", true) => {
                        // Chosen all, the one showing still shows, and nothing moves.
                        let _ = self.session.select(|deck, sel| (sel.slides, sel.shapes, sel.text, sel.cells) = (deck.slides.iter().map(|s| s.id).collect(), Vec::new(), None, None));
                        self.after(cx);
                        return cx.stop_propagation();
                    }
                    ("z", true) => {
                        self.run(if m.shift { "edit.redo" } else { "edit.undo" }, json!({}), cx);
                        // What it was done to on the slide is chosen there again, and the keys are that's.
                        if self.state().is_some_and(|d| d.selection.text.is_some() || !d.selection.shapes.is_empty()) {
                            self.take_side(Side::Stage, window, cx);
                        }
                        return cx.stop_propagation();
                    }
                    ("c", true) => {
                        self.copy(false, cx);
                        true
                    }
                    ("x", true) => {
                        self.copy(true, cx);
                        true
                    }
                    ("v", true) => {
                        self.paste(false, cx);
                        true
                    }
                    ("f2", _) => {
                        self.take_side(Side::Stage, window, cx);
                        true
                    }
                    _ => return,
                };
                self.list_in_view();
                return cx.stop_propagation();
            }
        };
        if m.shift {
            let from = self.from_slide.and_then(|id| self.deck()?.slide_index(id)).unwrap_or(at);
            self.choose(from, to, cx);
        } else {
            self.run("slide.go", json!({"index": to}), cx);
            self.from_slide = self.state().and_then(|d| d.current_slide()).map(|s| s.id);
        }
        self.list_in_view();
        cx.stop_propagation();
    }

    /// The slides chosen one place up or down.
    fn shift(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let at: Vec<usize> = st.doc.slides.iter().enumerate().filter(|(_, s)| st.selection.slides.contains(&s.id)).map(|(n, _)| n).collect();
        let (Some(first), Some(last)) = (at.first(), at.last()) else { return };
        let to = if up { first.saturating_sub(1) } else { last + 2 };
        self.move_chosen(to, None, cx);
        self.list_in_view();
    }

    pub(super) fn slide_menu(&mut self, n: Option<usize>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(st) = self.state() else { return };
        if let Some(n) = n.filter(|n| st.doc.slides.get(*n).is_some_and(|s| !st.selection.slides.contains(&s.id))) {
            self.run("slide.go", json!({"index": n}), cx);
        }
        self.take_side(Side::List, window, cx);
        let items = if self.mastering() { menu_of(&["slide.new", "slide.duplicate", "", "slide.delete"]) } else if n.is_some() { menu_of(&["cut", "copy", "paste", "", "slide.new", "slide.duplicate", "slide.hide", "slide.reset", "", "present", "", "slide.delete"]) } else { menu_of(&["paste", "", "slide.new"]) };
        cx.emit(DeckEvent::Menu(at, items));
    }

    fn render_list(&mut self, h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let w = self.list_w();
        let Some(deck) = self.deck().cloned().map(|d| self.drawn(d)) else { return div().into_any_element() };
        let (tw, th) = self.thumb(w);
        let row = th + GAP;
        let n = deck.slides.len();
        let seen = -f32::from(self.list_scroll.offset().y);
        let all = self.list_rows(PAD, row, GAP);
        let shows = |n: usize| all.slides[n].is_some_and(|top| top + row > seen && top < seen + h);
        let first = (0..n).find(|n| shows(*n)).unwrap_or(0);
        let last = (first..n).rfind(|n| shows(*n)).map_or(first, |n| n + 1);
        // Those in view first, then a page on each side.
        let wide = (tw * window.scale_factor()).round() as u32;
        let page = (last - first).max(4);
        let of = |n: usize| draw::Of::new(&deck, n, wide, self.mastering());
        if !self.session.tool.dragging() {
            let wants = (first..last).chain(last..(last + page).min(n)).chain(first.saturating_sub(page)..first).filter_map(of).collect();
            draw::want_small(self, &deck, wants, cx);
        }
        let Some(st) = self.state() else { return div().into_any_element() };
        let (now, chosen) = (st.selection.slide, st.selection.slides.clone());
        let held = self.side == Side::List && self.list_focus.is_focused(window);
        let heads: Vec<AnyElement> = all.heads.iter().enumerate().filter(|(_, top)| **top + super::sections::HEAD > seen && **top < seen + h).map(|(s, top)| self.section_head(s, *top, w, &theme, cx)).collect();
        let rows: Vec<AnyElement> = (first..last)
            .filter_map(|n| Some((n, all.slides[n]?)))
            .map(|(n, top)| {
                let slide = &deck.slides[n];
                let on = n == now || chosen.contains(&slide.id);
                let ring = if !on { theme.border } else if held { theme.primary } else { theme.primary.opacity(0.55) };
                let picture = self.shots.small(slide.id).map(|s| s.image.clone());
                div()
                    .id(("deck-slide", n))
                    .absolute()
                    .top(px(top))
                    .left_0()
                    .w(px(w))
                    .h(px(th))
                    .flex()
                    .pointer(if self.pull.as_ref().is_some_and(|p| p.moved) { Cursor::Grabbing } else { Cursor::Press })
                    .child(div().w(px(PAD + NUMBER - 5.)).flex_shrink_0().pt(px(1.)).text_right().text_size(px(10.5)).text_color(if n == now { theme.link } else { theme.muted_foreground }).when(n == now, |d| d.font_weight(FontWeight::SEMIBOLD)).child((n + 1).to_string()))
                    .child(
                        div()
                            .relative()
                            .ml(px(5.))
                            .w(px(tw))
                            .h(px(th))
                            .rounded(px(5.))
                            .bg(white())
                            .children(picture.map(|p| img(ImageSource::Render(p)).size_full().rounded(px(5.)).when(slide.hidden, |d| d.opacity(0.4))))
                            // The ring is drawn over the slide's edge, so
                            // choosing one moves nothing.
                            .child(div().absolute().inset_0().rounded(px(5.)).border_color(ring).map(|d| if on { d.border_2() } else { d.border_1() }))
                            .when(slide.hidden, |d| d.child(div().absolute().left(px(5.)).bottom(px(5.)).size(px(16.)).rounded(px(5.)).bg(theme.popover).flex().items_center().justify_center().child(Icon::default().path("icons/eye-off.svg").with_size(px(11.)).text_color(theme.muted_foreground)))),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.press_slide(n, e, window, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.slide_menu(Some(n), e.position, window, cx)))
                    .into_any_element()
            })
            .collect();
        let pulled = self.pull.as_ref().filter(|p| p.moved).map(|p| div().absolute().left(px(PAD + NUMBER)).w(px(tw)).h(px(2.)).rounded(px(1.)).bg(theme.primary).top(px(p.line - 1.)));
        let list = div().id("deck-slides").size_full().overflow_y_scroll().track_scroll(&self.list_scroll).child(div().relative().w_full().h(px(all.tall)).children(heads).children(rows).children(pulled));
        self.list_room("deck-list", list, cx).vertical_scrollbar(&self.list_scroll).into_any_element()
    }

    /// The room slides are chosen and carried in: its keys, its menu, and a drag to its end wherever the pointer goes.
    pub(super) fn list_room(&self, id: &'static str, inside: impl IntoElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let (pulling, this) = (self.pull.is_some(), cx.entity());
        div()
            .id(id)
            .key_context(LIST_CONTEXT)
            .relative()
            .size_full()
            .track_focus(&self.list_focus)
            .on_key_down(cx.listener(Self::list_key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_picker(window, cx);
                this.take_side(Side::List, window, cx);
            }))
            // A quick press is let go before there is a frame that listens for it: held on to, the next press anywhere went back to its slide.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_go(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.slide_menu(None, e.position, window, cx)))
            .child(inside)
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        if !pulling {
                            return;
                        }
                        let (mover, upper) = (this.clone(), this);
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                mover.update(cx, |this, cx| if e.pressed_button == Some(MouseButton::Left) { this.pulled(e.position, cx) } else { this.let_go(cx) });
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                upper.update(cx, |this, cx| this.let_go(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

/// An order with the chosen put before what was at `to`.
fn moved<T: Copy + PartialEq>(order: &[T], chosen: &[T], to: usize) -> Vec<T> {
    let is = |x: &T| chosen.contains(x);
    let (before, after) = order.split_at(to.min(order.len()));
    before.iter().filter(|x| !is(x)).chain(order.iter().filter(|x| is(x))).chain(after.iter().filter(|x| !is(x))).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn slides_dragged_go_together_and_stay_in_order() {
        let all = [1, 2, 3, 4, 5];
        assert_eq!(moved(&all, &[2, 4], 5), [1, 3, 5, 2, 4]);
        assert_eq!(moved(&all, &[4, 5], 0), [4, 5, 1, 2, 3]);
        assert_eq!(moved(&all, &[3], 2), all);
        assert_eq!(moved(&all, &[3], 3), all);
        assert_eq!(moved(&all, &[2], 99), [1, 3, 4, 5, 2]);
    }
}
