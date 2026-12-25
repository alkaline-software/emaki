//! The slide in the middle of the sheet: its picture, what is drawn over
//! it (the outline and the handles of what is chosen, the guides it snaps
//! to, the words selected, the caret), and the pointer, which the engine's
//! tools take in the slide's own points.

use deckcraft_engine::geom::Point as At2;
use deckcraft_engine::tools::{box_handles, Hit};
use deckcraft_engine::{PointerEvent, PointerKind, ToolKind};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::{Icon, IconName, Sizable as _};

use super::*;
use crate::widgets::Lights as _;
use crate::widgets::swallow_click;

/// How many of the window's points one of a slide's is at 100%.
const FULL: f32 = 4. / 3.;
/// The least and the most a zoom goes to.
const ENDS: (f32, f32) = (0.1, 8.);
/// How near a press is to a handle to be on it.
const NEAR: f64 = 4.;
/// The outline and the handles, the same on any slide in both appearances.
const INK: u32 = 0x2F7CF6;
const GUIDE: u32 = 0xE8590C;

/// One thing drawn over the slide, in the slide's points.
enum Mark {
    Line { points: Vec<At2>, closed: bool, dashed: bool, wide: f32, ink: u32 },
    Fill { points: Vec<At2>, ink: u32 },
    /// A handle: round, white, with an edge; the last is its ground.
    Dot { at: At2, r: f32, ink: u32, ground: u32 },
    Caret { top: At2, bottom: At2, blink: crate::ambient::Blink },
    /// Under what the check marks.
    Wave { from: At2, to: At2, ink: Hsla },
}

fn path(points: &[Point<Pixels>], mut b: PathBuilder, closed: bool) -> Option<gpui::Path> {
    let (first, rest) = points.split_first()?;
    b.move_to(*first);
    rest.iter().for_each(|p| b.line_to(*p));
    if closed {
        b.close();
    }
    b.build().ok()
}

impl Mark {
    fn paint(&self, to: &dyn Fn(At2) -> Point<Pixels>, window: &mut Window, cx: &mut App) {
        match self {
            Mark::Line { points, closed, dashed, wide, ink } => {
                let points: Vec<_> = points.iter().map(|p| to(*p)).collect();
                let mut b = PathBuilder::stroke(px(*wide));
                if *dashed {
                    b = b.dash_array(&[px(4.), px(3.)]);
                }
                if let Some(p) = path(&points, b, *closed) {
                    window.paint_path(p, rgb(*ink));
                }
            }
            Mark::Fill { points, ink } => {
                let points: Vec<_> = points.iter().map(|p| to(*p)).collect();
                if let Some(p) = path(&points, PathBuilder::fill(), true) {
                    window.paint_path(p, rgba(*ink));
                }
            }
            Mark::Dot { at, r, ink, ground } => {
                let at = to(*at);
                let b = Bounds::new(at - point(px(*r), px(*r)), size(px(r * 2.), px(r * 2.)));
                window.paint_quad(quad(b, px(*r), rgb(*ground), px(1.25), rgb(*ink), BorderStyle::Solid));
            }
            Mark::Wave { from, to: end, ink } => crate::proof::wave(to(*from), to(*end), *ink, window),
            Mark::Caret { top, bottom, blink } => {
                let (a, b) = (to(*top), to(*bottom));
                if (a.x - b.x).abs() < px(0.5) {
                    let spot = Bounds::new(point(a.x - px(0.5), a.y), size(px(1.), b.y - a.y));
                    blink.paint(black(), window, cx, move |ink, window| window.paint_quad(fill(spot, ink)));
                } else if let Some(p) = path(&[a, b], PathBuilder::stroke(px(1.)), false) {
                    blink.paint(black(), window, cx, move |ink, window| window.paint_path(p.clone(), ink));
                }
            }
        }
    }
}

/// Words written in a shape just drawn stand in its middle, as Office has
/// them; the engine leaves them at its corner. It is one step with the
/// shape.
fn middle(s: &mut Session) {
    let steps = s.active().map_or(0, |d| d.history.undo.len());
    let _ = s.execute("format.align", &json!({"align": "center"}));
    let _ = s.execute("format.anchor", &json!({"anchor": "middle"}));
    if let Some(st) = s.active_mut() {
        st.history.undo.truncate(steps);
    }
}

impl DeckPane {
    /// How large the slide is drawn in a room, and how large the room it
    /// scrolls in is.
    pub(super) fn notes_tall(&self) -> f32 {
        self.notes_h.min((self.room.1 * 0.5).max(NOTES.0)) * more::notes_shown()
    }

    /// The slide's room: the sheet's, less the panel's and the notes'.
    pub(super) fn stage_room(&self) -> (f32, f32) {
        (self.room.0 - self.beside.takes(), (self.room.1 - self.notes_tall()).max(60.))
    }

    /// How large the slide is, 1 at 100%. By sum: read off the slide as it
    /// was last drawn, the strip said the size before the last zoom's.
    pub(super) fn percent(&self) -> f32 {
        self.fitted(self.stage_room()).0 / FULL
    }

    fn slide_size(&self) -> (f32, f32) {
        self.deck().map(|d| (d.slide_size.width as f32, d.slide_size.height as f32)).unwrap_or((960., 540.))
    }

    /// How many of the window's points one of a slide's is at a size. One
    /// slide shows at a time, so by itself it is whole in its room too.
    fn scale_of(&self, fit: Fit, (w, h): (f32, f32)) -> f32 {
        let slide = self.slide_size();
        let wide = size::wide(w) / slide.0.max(1.);
        let whole = wide.min((h - 2. * size::SIDE) / slide.1.max(1.)).max(0.02);
        match fit {
            Fit::Page => whole.min(size::PAGE / slide.0.max(1.)),
            Fit::Width => wide,
            Fit::Whole => whole,
            Fit::At(z) => z * FULL,
        }
    }

    fn fitted(&self, (w, h): (f32, f32)) -> (f32, (f32, f32)) {
        let (slide, scale) = (self.slide_size(), self.scale_of(self.fit, (w, h)));
        (scale, ((slide.0 * scale + 2. * size::SIDE).max(w), (slide.1 * scale + 2. * size::SIDE).max(h)))
    }

    /// How far the slide's middle is from the window's, for the tools.
    pub(crate) fn aside_in(&mut self, wide: f32) -> f32 {
        self.room.0 = wide;
        self.beside.step(wide);
        let room = self.stage_room();
        size::aside(room.0, self.beside.takes(), self.slide_size().0 * self.fitted(room).0)
    }

    /// A pinch, or ⌘ and the wheel: through every size, held at the slide by
    /// itself, whole in its room, as wide as it, and at 100% (`magnet.rs`).
    fn zoom_by(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let of = |size| self.scale_of(size, self.stage_room()) / FULL;
        let notches = size::notches(of(Fit::Page), Some(of(Fit::Whole)), of(Fit::Width));
        let to = size::turned(self.magnet.turn(self.percent(), by, &notches.iter().map(|n| n.1).collect::<Vec<_>>(), ENDS), &notches);
        self.zoom_to(to, Some(at), cx);
    }

    /// Larger, smaller, or with none as the file opened.
    pub fn zoom(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let to = closer.map_or(Fit::Page, |closer| Fit::At(size::step(self.percent(), closer, ENDS)));
        self.zoom_to(to, None, cx);
    }

    pub(super) fn zoom_to(&mut self, to: Fit, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if to == self.fit {
            return;
        }
        let by = self.scale_of(to, self.stage_room()) / self.scale_of(self.fit, self.stage_room());
        // What is under the pointer, or in the middle, stays there.
        let room = self.stage_at.get();
        let at = at.unwrap_or(room.center()) - room.origin;
        let off = self.stage_scroll.offset();
        self.fit = to;
        let keep = |off: Pixels, at: Pixels| (off - at) * by + at;
        self.stage_scroll.set_offset(point(keep(off.x, at.x).min(px(0.)), keep(off.y, at.y).min(px(0.))));
        cx.notify();
    }

    /// The caret brought into view where the slide is larger than its room.
    pub(super) fn caret_in_view(&mut self) {
        let Some((st, t)) = self.state().zip(self.writing()) else { return };
        let Some((layout, by)) = place::words(st, t) else { return };
        let Some((x, top, bottom)) = layout.caret(place::pos(t.caret)) else { return };
        let (origin, scale) = self.slide_at.get();
        let on = |p: At2| origin + point(px(p.x as f32 * scale), px(p.y as f32 * scale));
        let (a, b) = (on(by * At2::new(x, top)), on(by * At2::new(x, bottom)));
        let (room, most, mut off) = (self.stage_at.get(), self.stage_scroll.max_offset(), self.stage_scroll.offset());
        if most.x <= px(0.) && most.y <= px(0.) {
            return;
        }
        let pad = px(18.);
        let shift = |lo: Pixels, hi: Pixels, from: Pixels, to: Pixels| if lo < from + pad { from + pad - lo } else if hi > to - pad { to - pad - hi } else { px(0.) };
        off.x = (off.x + shift(a.x.min(b.x), a.x.max(b.x), room.left(), room.right())).clamp(-most.x, px(0.));
        off.y = (off.y + shift(a.y.min(b.y), a.y.max(b.y), room.top(), room.bottom())).clamp(-most.y, px(0.));
        self.stage_scroll.set_offset(off);
    }

    pub(super) fn on_slide(&self, at: Point<Pixels>) -> At2 {
        let (origin, scale) = self.slide_at.get();
        At2::new((f32::from(at.x - origin.x) / scale) as f64, (f32::from(at.y - origin.y) / scale) as f64)
    }

    fn event(&self, kind: PointerKind, at: Point<Pixels>, m: &Modifiers) -> PointerEvent {
        let p = self.on_slide(at);
        PointerEvent { kind, x: p.x, y: p.y, mods: Mods { shift: m.shift, alt: m.alt, cmd: crate::scroll::command(m) }, tol: NEAR / self.slide_at.get().1 as f64 }
    }

    fn pointer(&mut self, e: PointerEvent, cx: &mut Context<Self>) {
        // The tools run outside the engine's commands, and so outside its
        // guard: one that panics does nothing.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.session.pointer(e).is_ok()));
        self.session.ui_requests.clear();
        cx.notify();
    }

    /// The table or the group under a point that its words are written in
    /// through here, and where in them the point is.
    fn own_words(&self, p: At2, tol: f64) -> Option<TextSel> {
        let st = self.state()?;
        // The words being written in a group, while the press is on them.
        if let Some(t) = self.writing() {
            if t.cell.is_none() && place::group_of(st, t.shape).is_some() {
                let shape = st.shape(t.shape)?;
                let q = place::affine(st, shape).inverse() * p;
                let x = shape.xfrm?;
                return (q.x >= 0. && q.y >= 0. && q.x <= x.w && q.y <= x.h).then(|| TextSel { shape: t.shape, ..Default::default() });
            }
        }
        let Some(Hit::Shape { id, .. }) = self.session.hit_test(p, tol) else { return None };
        let shape = st.shape(id)?;
        let ShapeKind::Table(table) = &shape.kind else { return None };
        // A table is chosen by the first press on it, as anything is.
        if !st.selection.shapes.contains(&id) {
            return None;
        }
        // Its edge is where it is held to be moved.
        let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
        let q = x.affine().inverse() * p;
        if q.x < tol || q.y < tol || q.x > x.w - tol || q.y > x.h - tol {
            return None;
        }
        Some(TextSel { shape: id, cell: Some(place::cell_at(st, table, q)), ..Default::default() })
    }

    /// The caret put among the words of a cell or of a shape in a group.
    fn into_words(&mut self, t: TextSel, p: At2, extend: bool, cx: &mut Context<Self>) {
        let was = self.writing().filter(|w| w.shape == t.shape && w.cell == t.cell).map(|w| w.anchor);
        if let Some(cell) = t.cell.filter(|_| extend && was.is_none()) {
            if self.reach_cell(t.shape, cell, cx) {
                return;
            }
        }
        let Some(at) = self.state().and_then(|st| place::words(st, &t)).map(|w| place::hit(&w, p)) else {
            // A shape with no words yet is given some by the command.
            self.run("text.edit", json!({"id": t.shape.0}), cx);
            return;
        };
        let mut params = json!({"id": t.shape.0, "at": [at.0, at.1]});
        if let Some((r, c)) = t.cell {
            params["cell"] = json!([r, c]);
        }
        self.run("text.edit", params, cx);
        if let (true, Some(from)) = (extend, was) {
            self.run("text.select", json!({"anchor": [from.0, from.1], "caret": [at.0, at.1]}), cx);
        }
        self.words_drag = true;
        self.cells_from = t.cell.map(|cell| (t.shape, cell, at));
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.close_picker(window, cx);
        self.take_side(Side::Stage, window, cx);
        self.settle_composing();
        self.typing = None;
        self.pending.clear();
        self.blink.moved();
        if self.deck().is_none_or(|d| d.slides.is_empty()) {
            self.run("slide.new", json!({"layout": "title"}), cx);
            return;
        }
        let tool = self.session.tool.kind != ToolKind::Select;
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        if !tool && e.click_count == 1 && self.link_down.is_none() {
            if let Some(action) = self.link_to_press(p, &e.modifiers) {
                self.link_down = Some((action, e.clone()));
                return;
            }
        }
        self.link_down = None;
        match e.click_count {
            1 => {
                if !tool {
                    if let Some(t) = self.own_words(p, tol) {
                        return self.into_words(t, p, e.modifiers.shift, cx);
                    }
                    self.let_words_go(p, tol, cx);
                }
                self.pointer(self.event(PointerKind::Down, e.position, &e.modifiers), cx);
            }
            2 if !tool => {
                if let Some(t) = self.own_words(p, tol) {
                    // The first of the two presses may have chosen the table
                    // alone: the caret goes in before its word is taken.
                    self.into_words(t, p, false, cx);
                    self.take_word(p, cx);
                    return;
                }
                // Into a group, and straight to the words pressed on.
                let inside = self.state().and_then(|st| match self.session.hit_test(p, tol) {
                    Some(Hit::Shape { id, .. }) if st.shape(id).is_some_and(|s| s.is_group()) => Some((st.current_slide()?.id, id, place::in_group(st, id, p)?)),
                    _ => None,
                });
                if let Some((slide, group, id)) = inside {
                    if matches!(&self.kept, Kept::File(b) if b.smart.contains(&(slide, group))) {
                        cx.emit(DeckEvent::Said(t("SmartArt is shown and moved here, and its words are changed in PowerPoint.").into()));
                        return;
                    }
                    self.into_words(TextSel { shape: id, ..Default::default() }, p, false, cx);
                    self.take_word(p, cx);
                    return;
                }
                self.pointer(self.event(PointerKind::DoubleClick, e.position, &e.modifiers), cx);
                self.take_word(p, cx);
            }
            n if n >= 3 && self.writing().is_some() => {
                self.run("text.selectParagraph", json!({}), cx);
            }
            _ => {}
        }
    }

    /// The link a press at a point follows: the one its words have, unless
    /// the caret is in that link already; with ⌘, a shape's own too, which a
    /// plain press chooses.
    fn link_to_press(&self, p: At2, m: &Modifiers) -> Option<deckcraft_model::text::Action> {
        self.link_spot(p, m).map(|(_, l)| l.action)
    }

    fn link_spot(&self, p: At2, m: &Modifiers) -> Option<(deckcraft_engine::geom::Rect, deckcraft_model::text::Hyperlink)> {
        if (m.modified() && !crate::scroll::command(m)) || self.session.painter.is_some() {
            return None;
        }
        let deck = self.deck()?.clone();
        let slide = self.state()?.selection.slide;
        let mut kept = self.link_places.borrow_mut();
        if kept.as_ref().is_none_or(|(d, n, _)| !Arc::ptr_eq(d, &deck) || *n != slide) {
            let links = Rc::new(deckcraft_render::place_slide(&deck, slide).links);
            *kept = Some((deck, slide, links));
        }
        let links = kept.as_ref()?.2.clone();
        let link = links.iter().rev().find(|l| (l.words || crate::scroll::command(m)) && l.rect.contains(p))?;
        let writing = self.state().zip(self.writing()).and_then(|(st, w)| place::link_at(place::body(st, w)?, w.ordered().0));
        (crate::scroll::command(m) || writing.is_none_or(|(_, _, l)| l != link.link)).then(|| (link.rect, link.link.clone()))
    }

    /// Where a link goes, in words: an address, or a slide by its number.
    fn link_said(&self, action: &deckcraft_model::text::Action) -> Option<SharedString> {
        use deckcraft_model::text::Action;
        match action {
            Action::Url { url } => Some(crate::links::said(url)),
            other => self.slide_of(other).map(|n| tf("Slide {n}", &[("n", &(n + 1))]).into()),
        }
    }

    /// The slide a link goes to, where it goes to one there is.
    fn slide_of(&self, action: &deckcraft_model::text::Action) -> Option<usize> {
        use deckcraft_model::text::Action;
        let (deck, now) = (self.deck()?, self.state()?.selection.slide);
        let n = deck.slides.len();
        match action {
            Action::Slide { slide } => deck.slides.iter().position(|s| s.id == *slide),
            Action::NextSlide => Some(now + 1),
            Action::PreviousSlide => now.checked_sub(1),
            Action::FirstSlide => Some(0),
            Action::LastSlide => n.checked_sub(1),
            _ => None,
        }
        .filter(|to| *to < n)
    }

    /// Where a link goes from the slide being made: another slide, or an
    /// address of the web or of mail.
    pub(super) fn follow_link(&mut self, action: &deckcraft_model::text::Action, cx: &mut Context<Self>) {
        use deckcraft_model::text::Action;
        if let Action::Url { url } = action {
            if wordcraft_doc::link::is_web_or_mail_link(url.trim()) {
                cx.open_url(url.trim());
            }
        } else if let Some(to) = self.slide_of(action) {
            self.go(to, cx);
        }
    }

    /// The word under a point, among the words being written, selected.
    /// Whether there was one there.
    fn take_word(&mut self, p: At2, cx: &mut Context<Self>) -> bool {
        let word = self.state().zip(self.writing()).and_then(|(st, t)| place::word_under(place::body(st, t)?, &place::words(st, t)?, p));
        if let Some((from, to)) = word {
            self.run("text.select", json!({"anchor": [from.0, from.1], "caret": [to.0, to.1]}), cx);
        }
        word.is_some()
    }

    /// The words of a shape, of a cell or of a shape in a group that have a
    /// letter under a point: what a right click there goes into.
    fn words_under(&self, p: At2, tol: f64) -> Option<TextSel> {
        let st = self.state()?;
        let Some(Hit::Shape { id, .. }) = self.session.hit_test(p, tol) else { return None };
        let shape = st.shape(id)?;
        let t = match &shape.kind {
            // SmartArt's words are PowerPoint's to change.
            ShapeKind::Group { .. } if matches!(&self.kept, Kept::File(b) if b.smart.contains(&(st.current_slide()?.id, id))) => return None,
            ShapeKind::Group { .. } => TextSel { shape: place::in_group(st, id, p)?, ..Default::default() },
            ShapeKind::Table(table) => {
                let q = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape).affine().inverse() * p;
                TextSel { shape: id, cell: Some(place::cell_at(st, table, q)), ..Default::default() }
            }
            _ => TextSel { shape: id, ..Default::default() },
        };
        place::word_under(place::body(st, &t)?, &place::words(st, &t)?, p).map(|_| t)
    }

    /// A right click on words: the word under it is selected, as a double
    /// click there does, so its menu has something to cut and copy. On what
    /// is selected, words or shapes, it changes nothing: that is what it is
    /// about.
    fn word_for_menu(&mut self, p: At2, tol: f64, cx: &mut Context<Self>) {
        let Some(st) = self.state() else { return };
        let Some(t) = self.words_under(p, tol) else { return };
        match self.writing().cloned() {
            Some(now) if now.shape == t.shape && now.cell == t.cell => {
                let (from, to) = now.ordered();
                let on = place::words(st, &now).zip(place::body(st, &now)).and_then(|(words, body)| place::word_under(body, &words, p).map(|_| place::hit(&words, p)));
                if from != to && on.is_some_and(|at| from <= at && at <= to) {
                    return;
                }
            }
            None if st.selection.shapes.contains(&t.shape) || place::group_of(st, t.shape).is_some_and(|(g, _)| st.selection.shapes.contains(&g)) => return,
            _ => {}
        }
        self.typing = None;
        self.pending.clear();
        self.into_words(t, p, false, cx);
        self.words_drag = false;
        self.take_word(p, cx);
    }

    /// A press off the words being written in a group ends them, with the
    /// group chosen; one on the edge of a box takes hold of the box, as its
    /// edge does in PowerPoint.
    fn let_words_go(&mut self, p: At2, tol: f64, cx: &mut Context<Self>) {
        let Some((st, t)) = self.state().zip(self.writing()) else { return };
        if place::group_of(st, t.shape).is_some() {
            return self.leave_words(cx);
        }
        let Some(shape) = st.shape(t.shape).filter(|_| t.cell.is_none()) else { return };
        let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
        let q = x.affine().inverse() * p;
        let within = |m: f64| q.x >= -m && q.y >= -m && q.x <= x.w + m && q.y <= x.h + m;
        let inner = q.x > tol && q.y > tol && q.x < x.w - tol && q.y < x.h - tol;
        if within(tol) && !inner && !matches!(self.session.hit_test(p, tol), Some(Hit::Resize { .. } | Hit::Rotate { .. } | Hit::Adjust { .. })) {
            self.leave_words(cx);
        }
    }

    fn drag(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            return self.lift(e.position, &e.modifiers, cx);
        }
        if self.words_drag {
            let p = self.on_slide(e.position);
            if self.drag_cells(p, cx) {
                return;
            }
            let Some(t) = self.writing().cloned() else { return };
            if let Some(at) = self.state().and_then(|st| place::words(st, &t)).map(|w| place::hit(&w, p)).filter(|at| *at != t.caret) {
                self.run("text.select", json!({"anchor": [t.anchor.0, t.anchor.1], "caret": [at.0, at.1]}), cx);
            }
            return;
        }
        self.blink.moved();
        self.pointer(self.event(PointerKind::Drag, e.position, &e.modifiers), cx);
    }

    fn lift(&mut self, at: Point<Pixels>, m: &Modifiers, cx: &mut Context<Self>) {
        self.cells_from = None;
        if let Some((action, _)) = self.link_down.take() {
            return self.follow_link(&action, cx);
        }
        if std::mem::take(&mut self.words_drag) || !self.session.tool.dragging() {
            return;
        }
        let made = matches!(&self.session.tool.kind, ToolKind::Shape { preset } if !deckcraft_engine::geom::preset::is_line_like(preset));
        self.pointer(self.event(PointerKind::Up, at, m), cx);
        if made {
            middle(&mut self.session);
        }
        self.after(cx);
    }

    fn hover(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Carried off a link, a press is what it is anywhere else.
        if let Some((_, down)) = self.link_down.as_ref().filter(|(_, down)| !crate::links::stayed(down.position, e.position)) {
            let down = down.clone();
            self.press(&down, window, cx);
            return;
        }
        if self.session.tool.dragging() || self.words_drag || e.pressed_button.is_some() {
            return;
        }
        let was = self.cursor();
        self.alt = e.modifiers.alt;
        let _ = self.session.pointer(self.event(PointerKind::Move, e.position, &e.modifiers));
        let spot = if self.session.tool.kind == ToolKind::Select { self.link_spot(self.on_slide(e.position), &e.modifiers) } else { None };
        let over = spot.map(|(at, l)| (at, self.link_said(&l.action).unwrap_or_default()));
        let moved = over != self.link_over;
        self.link_over = over;
        if moved || self.cursor() != was {
            cx.notify();
        }
    }

    /// What a press where the pointer is does, by the tool in hand and what is
    /// under it.
    fn cursor(&self) -> Cursor {
        let writing = self.writing();
        if self.link_over.is_some() && !matches!(self.session.tool.hover, Some(Hit::Resize { .. } | Hit::Rotate { .. } | Hit::Adjust { .. } | Hit::LineEnd { .. })) {
            return Cursor::Press;
        }
        match (&self.session.tool.kind, &self.session.tool.hover) {
            (ToolKind::Select, Some(hit)) => match hit {
                Hit::Resize { id, handle } => {
                    // By where the handle is on a turned shape.
                    let turned = self.state().and_then(|st| st.shape(*id)?.xfrm).map_or(0., |x| x.rot);
                    match (*handle as i32 + (turned / 45.).round() as i32).rem_euclid(4) {
                        0 => Cursor::CornerDown,
                        1 => Cursor::Height,
                        2 => Cursor::CornerUp,
                        _ => Cursor::Width,
                    }
                }
                Hit::Rotate { .. } => Cursor::Turn,
                Hit::Adjust { .. } | Hit::LineEnd { .. } => Cursor::Adjust,
                Hit::Shape { id, text: true } if writing.is_some_and(|t| t.shape == *id) => if self.words_down(*id) { Cursor::TextDown } else { Cursor::Text },
                Hit::Shape { .. } if self.session.painter.is_some() => Cursor::PaintCell,
                // Held, ⌥ leaves the first where it was.
                Hit::Shape { .. } => if self.alt { Cursor::Copy } else { Cursor::Move },
            },
            (ToolKind::Select, None) => Cursor::Arrow,
            (ToolKind::TextBox, _) => Cursor::DrawText,
            _ => Cursor::Draw,
        }
    }

    /// Whether a shape's words go down the page.
    fn words_down(&self, id: deckcraft_model::ShapeId) -> bool {
        self.state().and_then(|st| st.shape(id)?.text.as_ref()?.body.vert).is_some_and(|v| v != deckcraft_model::text::TextDir::Horizontal)
    }

    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = e.delta.pixel_delta(px(20.));
        if e.modifiers.secondary(cx) {
            self.zoom_by(crate::magnet::by_wheel(e), e.position, cx);
            cx.stop_propagation();
            return;
        }
        cx.notify();
        if self.stage_scroll.max_offset().y > px(1.) || self.session.tool.dragging() {
            return;
        }
        // A slide that has nothing to scroll is turned to the next, one at
        // a time however long a flick goes on.
        let now = Instant::now();
        let (sum, since) = &mut self.turned;
        if since.is_some_and(|at| now.duration_since(at) < Duration::from_millis(350)) {
            *sum = 0.;
            return;
        }
        *sum += f32::from(delta.y);
        if sum.abs() > 60. {
            let id = if *sum < 0. { "slide.next" } else { "slide.previous" };
            self.turned = (0., Some(now));
            let at = self.slide();
            self.run(id, json!({}), cx);
            if self.slide() != at {
                self.list_in_view();
            }
        }
    }

    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.close_picker(window, cx);
        self.take_side(Side::Stage, window, cx);
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        self.settle_composing();
        self.word_for_menu(p, tol, cx);
        let Some(st) = self.state() else { return };
        let writing = self.writing().map(|t| t.shape);
        let on = match self.session.hit_test(p, tol) {
            Some(Hit::Shape { id, .. } | Hit::Resize { id, .. } | Hit::Rotate { id } | Hit::Adjust { id, .. } | Hit::LineEnd { id, .. }) => Some(id),
            None => None,
        };
        let block = self.cells_chosen().filter(|b| Some(b.0) == on);
        let cell = block.is_some() || self.writing().is_some_and(|t| t.cell.is_some());
        if let Some(id) = on.filter(|id| !st.selection.shapes.contains(id) && writing != Some(*id)) {
            self.run("edit.select", json!({"ids": [id.0]}), cx);
        }
        let marked = self.mark_under(p);
        let Some(st) = self.state() else { return };
        let chosen = st.selected_shapes();
        let mut items = if (self.writing().is_some() || block.is_some()) && on.is_some() {
            if block.is_some() {
                menu_of(&["cut", "copy", "paste", "", "table.merge", "", "table.insertRowAbove", "table.insertRowBelow", "table.insertColumnLeft", "table.insertColumnRight", "", "table.deleteRow", "table.deleteColumn"])
            } else if cell {
                menu_of(&["cut", "copy", "paste", "", "table.insertRowAbove", "table.insertRowBelow", "table.insertColumnLeft", "table.insertColumnRight", "", "table.deleteRow", "table.deleteColumn"])
            } else {
                // The words' box is a shape as well, and its place among the
                // others is asked for here too, as in PowerPoint.
                menu_of(&["cut", "copy", "paste", "", "arrange.bringToFront", "arrange.bringForward", "arrange.sendBackward", "arrange.sendToBack"])
            }
        } else if on.is_some() {
            let mut ids = vec!["cut", "copy", "paste", "edit.duplicate", "", "arrange.bringToFront", "arrange.bringForward", "arrange.sendBackward", "arrange.sendToBack"];
            let smart = |s: &&Shape| matches!((&self.kept, st.current_slide()), (Kept::File(b), Some(slide)) if b.smart.contains(&(slide.id, s.id)));
            if chosen.len() > 1 {
                ids.extend(["", "arrange.group"]);
            } else if chosen.iter().any(|s| s.is_group() && !smart(s)) {
                ids.extend(["", "arrange.ungroup"]);
            }
            ids.extend(["", "edit.delete"]);
            menu_of(&ids)
        } else {
            menu_of(&["paste", "", "slide.new", "slide.reset", "", "present"])
        };
        // A mark's corrections stand before what else there is to do there.
        if !marked.is_empty() {
            items = marked.into_iter().chain([("", MenuDo::Rule)]).chain(items).collect();
        }
        cx.emit(DeckEvent::Menu(e.position, items));
        cx.notify();
    }

    /// What is drawn over the slide now.
    fn marks(&self, blink: Option<&crate::ambient::Blink>, words: Option<&(deckcraft_text::TextLayout, deckcraft_engine::geom::Affine)>) -> Vec<Mark> {
        let mut out = Vec::new();
        let Some(st) = self.state() else { return out };
        let scale = self.slide_at.get().1.max(0.01) as f64;
        let writing = self.writing();
        for id in &st.selection.shapes {
            let Some(shape) = st.shape(*id) else { continue };
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
            let by = place::affine(st, shape);
            let grouped = !st.shapes().iter().any(|s| s.id == *id);
            let block = cells::chosen(st).filter(|b| b.0 == *id);
            let here = writing.is_some_and(|t| t.shape == *id) || block.is_some();
            if let (Some((_, from, to)), ShapeKind::Table(table)) = (block, &shape.kind) {
                for at in cells::within(table, from, to) {
                    let b = place::cell_box(st, table, at);
                    out.push(Mark::Fill { points: [(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1)].map(|(x, y)| by * At2::new(x, y)).to_vec(), ink: 0x2F7CF650 });
                }
            }
            if shape.is_line() {
                let glued = match shape.kind {
                    ShapeKind::Connector { start, end } => [start.is_some(), end.is_some()],
                    _ => [false; 2],
                };
                for (at, on) in [by * At2::new(0., 0.), by * At2::new(x.w, x.h)].into_iter().zip(glued) {
                    out.push(Mark::Dot { at, r: 4.5, ink: INK, ground: if on { INK } else { 0xFFFFFF } });
                }
                continue;
            }
            let corners = [(0., 0.), (x.w, 0.), (x.w, x.h), (0., x.h)].map(|(a, b)| by * At2::new(a, b)).to_vec();
            out.push(Mark::Line { points: corners, closed: true, dashed: here, wide: 1.25, ink: INK });
            if grouped {
                continue;
            }
            let (handles, turn) = box_handles(&x);
            // Too small a box has its corners alone.
            let small = x.w.min(x.h) * scale < 28.;
            if !here {
                out.push(Mark::Line { points: vec![handles[1], turn], closed: false, dashed: false, wide: 1.25, ink: INK });
                out.push(Mark::Dot { at: turn, r: 5., ink: INK, ground: 0xFFFFFF });
            }
            for (n, at) in handles.into_iter().enumerate().filter(|(n, _)| !small || n % 2 == 0) {
                let _ = n;
                out.push(Mark::Dot { at, r: 4.5, ink: INK, ground: 0xFFFFFF });
            }
            for h in deckcraft_render::shape_geometry(shape, x.w, x.h).handles {
                out.push(Mark::Dot { at: by * h.pos, r: 4.5, ink: 0x8A6A00, ground: 0xFFD23F });
            }
        }
        if let Some((t, (layout, by))) = writing.zip(words) {
            let by = *by;
            if let (Some(at), Some(shape)) = (t.cell, st.shape(t.shape)) {
                if let ShapeKind::Table(table) = &shape.kind {
                    let b = place::cell_box(st, table, at);
                    let own = place::affine(st, shape);
                    out.push(Mark::Line { points: [(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1)].map(|(x, y)| own * At2::new(x, y)).to_vec(), closed: true, dashed: false, wide: 2., ink: INK });
                }
            }
            // What an input method has not decided on yet, underlined.
            if let Some(n) = self.composing.as_ref().map(|c| c.text.chars().count()).filter(|n| *n <= t.caret.1) {
                for r in layout.selection_rects(place::pos((t.caret.0, t.caret.1 - n)), place::pos(t.caret)) {
                    out.push(Mark::Line { points: vec![by * At2::new(r.x0, r.y1), by * At2::new(r.x1, r.y1)], closed: false, dashed: false, wide: 1.5, ink: INK });
                }
            }
            let (a, b) = t.ordered();
            if t.is_range() {
                for r in layout.selection_rects(place::pos(a), place::pos(b)) {
                    out.push(Mark::Fill { points: [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(x, y)| by * At2::new(x, y)).to_vec(), ink: 0x2F7CF650 });
                }
            } else if let Some(((x, top, bottom), blink)) = place::caret(layout, t.caret).zip(blink) {
                out.push(Mark::Caret { top: by * At2::new(x, top), bottom: by * At2::new(x, bottom), blink: blink.clone() });
            }
        }
        let tool = &self.session.tool;
        for g in &tool.guides {
            let points = if g.vertical { vec![At2::new(g.pos, g.from), At2::new(g.pos, g.to)] } else { vec![At2::new(g.from, g.pos), At2::new(g.to, g.pos)] };
            out.push(Mark::Line { points, closed: false, dashed: true, wide: 1., ink: GUIDE });
        }
        if let Some(m) = tool.marquee.filter(|m| m.width() > 0. || m.height() > 0.) {
            let points = vec![At2::new(m.x0, m.y0), At2::new(m.x1, m.y0), At2::new(m.x1, m.y1), At2::new(m.x0, m.y1)];
            out.push(Mark::Fill { points: points.clone(), ink: 0x2F7CF622 });
            out.push(Mark::Line { points, closed: true, dashed: false, wide: 1., ink: INK });
        }
        if let Some(x) = tool.preview {
            let by = x.affine();
            match &tool.kind {
                ToolKind::Shape { preset } if deckcraft_engine::geom::preset::is_line_like(preset) => out.push(Mark::Line { points: vec![by * At2::new(0., 0.), by * At2::new(x.w, x.h)], closed: false, dashed: false, wide: 1.5, ink: INK }),
                kind => {
                    let name = if let ToolKind::Shape { preset } = kind { preset.as_str() } else { "rect" };
                    for points in strip::outline(name, x.w, x.h) {
                        let points: Vec<At2> = points.into_iter().map(|p| by * p).collect();
                        out.push(Mark::Fill { points: points.clone(), ink: 0x2F7CF622 });
                        out.push(Mark::Line { points, closed: true, dashed: false, wide: 1.25, ink: INK });
                    }
                }
            }
        }
        for at in &tool.sites {
            out.push(Mark::Dot { at: *at, r: 3.5, ink: INK, ground: 0xFFFFFF });
        }
        if let Some(at) = tool.glue {
            out.push(Mark::Dot { at, r: 5., ink: INK, ground: INK });
        }
        out
    }

    /// Where something is said about the slide: what it says is under it.
    fn said_mark(&self, i: usize, x: f32, y: f32, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let spot: Rc<Cell<Option<Bounds<Pixels>>>> = Default::default();
        let at = spot.clone();
        div()
            .id(("deck-said", i))
            .absolute()
            .left(px(x))
            .top(px(y))
            .size(px(24.))
            .rounded(px(7.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_sm()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .lights(format!("deck-said-{i}"), theme.foreground.opacity(0.08))
            .child(canvas(move |b, _, _| at.set(Some(b)), |_, _, _, _| ()).absolute().inset_0())
            .child(Icon::default().path("icons/message.svg").with_size(px(14.)).text_color(theme.link))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(b) = spot.get() {
                    this.take_side(Side::Stage, window, cx);
                    let rows = this.comment_rows(Some(i));
                    this.menus.show_under("deck-said", b, rows);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub(super) fn render_stage(&mut self, (w, h): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (scale, (inner_w, inner_h)) = self.fitted((w, h));
        let focused = self.focus.is_focused(window);
        let Some(deck) = self.deck().cloned() else { return div().into_any_element() };
        let at = self.slide();
        let (sw, sh) = (deck.slide_size.width as f32 * scale, deck.slide_size.height as f32 * scale);
        let left = size::left(w, self.beside.takes(), sw).round();
        let top = ((inner_h - sh) / 2.).round();
        let dense = window.scale_factor();

        // The slide whole, at its own pixels or at the most drawn, then what
        // of a nearer one is in view, then the slides beside it.
        let wide = (sw * dense).round() as u32;
        let quiet = self.writing().filter(|t| t.cell.is_none()).map(|t| t.shape).filter(|id| self.state().and_then(|st| st.shape(*id)).is_some_and(|s| s.text.as_ref().is_some_and(|t| t.is_empty())));
        let of = |wide| draw::Of::new(&deck, at, wide, true).map(|of| of.hushed(quiet));
        let whole = of(wide.min(draw::WHOLE));
        let off = self.stage_scroll.offset();
        let part = whole.clone().filter(|_| wide > draw::WHOLE).and_then(|_| {
            let mut of = of(wide)?;
            // In steps, so a slide moved a little has its picture still.
            const STEP: f32 = 256.;
            let from = |off: Pixels, lead: f32| (((-f32::from(off) - lead).max(0.) * dense / STEP).floor() - 1.).max(0.) * STEP;
            let (x, y) = (from(off.x, left), from(off.y, top));
            let most = |from: f32, room: f32, all: f32| ((room * dense / STEP).ceil() * STEP + STEP * 3.).min(all * dense - from).max(1.);
            of.part = Some([x as i32, y as i32, most(x, w, sw) as i32, most(y, h, sh) as i32]);
            Some(of)
        });
        let idle = !self.session.tool.dragging();
        let mut wants: Vec<draw::Of> = part.clone().into_iter().chain(whole.clone()).collect();
        if idle && part.is_none() {
            wants.extend([at + 1, at.wrapping_sub(1)].into_iter().filter_map(|n| draw::Of::new(&deck, n, wide.min(draw::WHOLE), true)));
        }
        draw::want_stage(self, &deck, wants, cx);

        let slide = deck.slides.get(at);
        let picture = slide.and_then(|s| self.shots.on_stage(s.id)).map(|s| s.image.clone());
        let near = part.as_ref().and_then(|of| self.shots.near(of)).and_then(|s| {
            let [x, y, w, h] = s.of.part?;
            let k = sw / s.of.wide as f32;
            Some(img(ImageSource::Render(s.image.clone())).absolute().left(px(x as f32 * k)).top(px(y as f32 * k)).w(px(w as f32 * k)).h(px(h as f32 * k)))
        });

        let blink = self.blink.caret(focused && self.writing().is_some(), window);
        let mut marks: Vec<Mark> = self.waves().into_iter().map(|(kind, w)| Mark::Wave { from: w.from, to: w.to, ink: crate::proof::ink(kind, cx) }).collect();
        // The words written in, laid out once a draw for all that asks.
        let words = self.state().zip(self.writing()).and_then(|(st, t)| place::words(st, t));
        marks.extend(self.marks(blink.as_ref(), words.as_ref()));
        // Where an input method's list goes: the caret, or the shape that
        // typing would write in.
        let spot = self.state().and_then(|st| {
            if let Some(t) = self.writing() {
                let (layout, by) = words.as_ref()?;
                let (by, (x, top, bottom)) = (*by, place::caret(layout, t.caret)?);
                return Some((by * At2::new(x, top), by * At2::new(x, bottom)));
            }
            let [id] = st.selection.shapes[..] else { return None };
            let shape = st.shape(id).filter(|s| matches!(s.kind, ShapeKind::Shape) && !s.is_line())?;
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
            Some((At2::new(x.x, x.y), At2::new(x.x, x.y + x.h.min(40.))))
        });
        let (entity, focus, slide_at) = (cx.entity(), self.focus.clone(), self.slide_at.clone());
        let dragging = self.session.tool.dragging() || self.words_drag;
        let over = canvas(
            move |b, _, _| slide_at.set((b.origin, scale)),
            move |b, _, window, cx| {
                let to = |p: At2| b.origin + point(px(p.x as f32 * scale), px(p.y as f32 * scale));
                for m in &marks {
                    m.paint(&to, window, cx);
                }
                if let Some((a, z)) = spot {
                    let (a, z) = (to(a), to(z));
                    window.handle_input(&focus, ElementInputHandler::new(Bounds::new(a, size(px(1.5), (z.y - a.y).max(px(8.)))), entity.clone()), cx);
                }
                if dragging {
                    // To the end of the drag, wherever the pointer goes.
                    let mover = entity;
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            mover.update(cx, |this, cx| this.drag(e, cx));
                        }
                    });
                }
            },
        );
        let stage_at = self.stage_at.clone();
        let said: Vec<AnyElement> = slide.map(|s| &s.comments[..]).unwrap_or_default().iter().enumerate().map(|(i, c)| self.said_mark(i, (c.x as f32 * scale).clamp(0., sw - 24.), (c.y as f32 * scale).clamp(0., sh - 24.), &theme, cx)).collect();
        let paper = div().absolute().left(px(left)).top(px(top)).w(px(sw)).h(px(sh)).bg(white()).shadow_sm().children(picture.map(|p| img(ImageSource::Render(p)).absolute().inset_0().size_full())).children(near).child(div().absolute().inset_0().border_1().border_color(theme.border)).child(over.absolute().inset_0().size_full())
            .children(self.link_over.as_ref().filter(|(_, words)| !words.is_empty()).map(|(r, words)| {
                let at = |v: f64| px(v as f32 * scale);
                crate::links::label(SharedString::from(format!("deck-link-{}-{}", r.x0, r.y0)), Bounds::from_corners(point(at(r.x0), at(r.y0)), point(at(r.x1), at(r.y1))), words.clone())
            }))
            .children(said);
        div()
            .id("deck-stage")
            .key_context(STAGE_CONTEXT)
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .pointer(self.cursor())
            .on_key_down(cx.listener(Self::stage_key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.press(e, window, cx)
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::menu))
            // Heard here and not while a drag is drawn alone: a quick press
            // is let go before there is a frame with it.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, _, cx| this.lift(e.position, &e.modifiers, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, _, cx| this.lift(e.position, &e.modifiers, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| this.hover(e, window, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.zoom_by(crate::magnet::by_pinch(e.delta), e.position, cx)))
            .child(canvas(move |b, _, _| stage_at.set(b), |_, _, _, _| ()).absolute().inset_0())
            .child(
                div()
                    .id("deck-stage-room")
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&self.stage_scroll)
                    .child(div().relative().w(px(inner_w)).h(px(inner_h)).when(slide.is_some(), |d| d.child(paper))),
            )
            .when(inner_h > h + 1., |d| d.vertical_scrollbar(&self.stage_scroll))
            .when(inner_w > w + 1., |d| d.horizontal_scrollbar(&self.stage_scroll))
            .into_any_element()
    }

    /// The find's card, over the slide at its top right, so nothing moves
    /// for it.
    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let moving = self.motion.amount("deck-find", self.find_open, cx);
        let k = moving.unwrap_or(if self.find_open { 1. } else { 0. });
        if k <= 0. {
            return None;
        }
        let theme = cx.theme().clone();
        let (n, at) = self.find.as_ref().map_or((0, 0), |f| (f.found.len(), f.at));
        let typed = !self.find_input.read(cx).value().is_empty();
        let count = if !typed { String::new() } else if n == 0 { t("no matches").into() } else { tf("{n} of {total}", &[("n", &(at + 1)), ("total", &n)]) };
        let hover = theme.foreground.opacity(0.07);
        let tool = |id: &'static str, icon: IconName, words: &'static str, able: bool| {
            div()
                .id(id)
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .when(able, |d| d.cursor_pointer().lights(id, hover))
                .managed_tooltip(move |window, cx| crate::widgets::tip(words, window, cx))
                .child(Icon::new(icon).with_size(px(14.)).text_color(if able { theme.muted_foreground } else { theme.muted_foreground.opacity(0.45) }))
        };
        Some(
            h_flex()
                .id("deck-find")
                .absolute()
                .top(px(10. - 5. * (1. - k)))
                .right(px(12.))
                .w(px(310.))
                .max_w(relative(0.92))
                .occlude()
                .opacity(k)
                .h(px(40.))
                .px(px(6.))
                .gap(px(4.))
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow(crate::widgets::float_shadow(&theme))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(64.))
                        .h(px(28.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(gpui_component::input::ground(&theme))
                        .text_size(px(12.5))
                        .child(gpui_component::input::Input::new(&self.find_input).appearance(false).bordered(false).px(px(0.))),
                )
                .when(!count.is_empty(), |d| d.child(div().flex_shrink_0().px(px(2.)).text_size(px(11.5)).text_color(if n == 0 { theme.danger } else { theme.muted_foreground }).child(count)))
                .child(tool("deck-find-prev", IconName::ChevronUp, t("Previous (⇧↩)"), n > 0).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.find_step(-1, window, cx)
                })))
                .child(tool("deck-find-next", IconName::ChevronDown, t("Next (↩)"), n > 0).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.find_step(1, window, cx)
                })))
                .child(tool("deck-find-close", IconName::Close, t("Close (esc)"), true).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.find_close(window, cx)
                })))
                .when(moving.is_some(), |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }
}

impl EntityInputHandler for DeckPane {
    fn text_for_range(&mut self, range: std::ops::Range<usize>, _: &mut Option<std::ops::Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let units: Vec<u16> = self.composing.as_ref().map(|b| b.text.encode_utf16().collect()).unwrap_or_default();
        Some(String::from_utf16_lossy(units.get(range.start.min(units.len())..range.end.min(units.len())).unwrap_or(&[])))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let at = self.composing.as_ref().map_or(0, |b| b.text.encode_utf16().count());
        Some(UTF16Selection { range: at..at, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.composing.as_ref().map(|b| 0..b.text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = None;
    }

    fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(text, false, cx);
        self.caret_in_view();
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: Option<std::ops::Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(text, true, cx);
        self.caret_in_view();
    }

    fn bounds_for_range(&mut self, _: std::ops::Range<usize>, spot: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(spot)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
