//! The slide in the middle of the sheet: its picture, what is drawn over
//! it (the outline and the handles of what is chosen, the guides it snaps
//! to, the words selected, the caret), and the pointer, which the engine's
//! tools take in the slide's own points.

use deckcraft_engine::geom::{Point as At2, Rect, Xfrm};
use deckcraft_engine::tools::{box_handles, Hit};
use deckcraft_engine::{PointerEvent, PointerKind, ToolKind};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{Icon, Sizable as _};

use super::*;
use crate::widgets::Lights as _;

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

/// A straight line as a box as thick as this.
fn line_box(ends: &[At2], wide: f64) -> Vec<At2> {
    let (a, b, w) = (ends[0], ends[1], wide / 2.);
    if a.y == b.y { vec![At2::new(a.x, a.y - w), At2::new(b.x, a.y - w), At2::new(b.x, a.y + w), At2::new(a.x, a.y + w)] } else { vec![At2::new(a.x - w, a.y), At2::new(a.x + w, a.y), At2::new(a.x + w, b.y), At2::new(a.x - w, b.y)] }
}

/// How far a view that is `room` long and scrolled to `at`, of all there is `most` past it, goes to have a stretch in sight: no farther than it must, and by nothing where the stretch is longer than the room and some of it shows.
fn step(from: f32, to: f32, at: f32, room: f32, most: f32) -> f32 {
    let pad = 18f32.min(room / 4.);
    let go = if to - from > room - 2. * pad {
        if crate::sight::seen(from as f64, to as f64, at as f64, room as f64) { at } else { from - pad }
    } else if from - pad < at {
        from - pad
    } else if to + pad > at + room {
        to + pad - room
    } else {
        at
    };
    go.clamp(0., most.max(0.))
}

/// A shape sized as another was, each by its own box: as many times as wide and as tall, from the same side of its own.
fn sized(of: &Xfrm, was: &Xfrm, now: &Xfrm) -> Xfrm {
    let by = |now: f64, was: f64| if was > 1e-6 { now / was } else { 1. };
    let (kx, ky) = (by(now.w, was.w), by(now.h, was.h));
    Xfrm { x: of.x + (now.x - was.x) * by(of.w, was.w), y: of.y + (now.y - was.y) * by(of.h, was.h), w: of.w * kx, h: of.h * ky, ..*of }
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

/// The gallery's Arrow is a straight connector, as in PowerPoint, and its head
/// is put on as it is drawn, in one step with it.
fn headed(s: &mut Session) {
    let steps = s.active().map_or(0, |d| d.history.undo.len());
    let _ = s.execute("shape.line", &json!({"tail": "triangle"}));
    if let Some(st) = s.active_mut() {
        st.history.undo.truncate(steps);
    }
}

impl DeckPane {
    /// How large the slide is drawn in a room, and how large the room it
    /// scrolls in is.
    pub(super) fn notes_tall(&self) -> f32 {
        // A layout has no notes.
        if self.mastering() { 0. } else { self.notes_h.min((self.room.1 * 0.5).max(NOTES.0)) * more::notes_shown() }
    }

    /// The slide's room: the sheet's, less the panel's and the notes'.
    pub(super) fn stage_room(&self) -> (f32, f32) {
        (self.room.0 - self.beside.takes() - self.moves_take(), (self.room.1 - self.notes_tall()).max(60.))
    }

    /// How large the slide would be in a room so wide.
    pub(super) fn percent_of(&self, wide: f32) -> f32 {
        self.fitted((wide, (self.room.1 - self.notes_tall()).max(60.))).0 / FULL
    }

    /// How large the slide is, 1 at 100%. By sum: read off the slide as it
    /// was last drawn, the strip said the size before the last zoom's.
    pub(super) fn percent(&self) -> f32 {
        self.fitted(self.stage_room()).0 / FULL
    }

    pub(super) fn slide_size(&self) -> (f32, f32) {
        self.deck().map(|d| (d.slide_size.width as f32, d.slide_size.height as f32)).unwrap_or((960., 540.))
    }

    /// How many of the window's points one of a slide's is at a size. One
    /// slide shows at a time and is looked at, so by itself it is as large as
    /// its room lets it be whole, as in PowerPoint.
    fn scale_of(&self, fit: Fit, (w, h): (f32, f32)) -> f32 {
        let slide = self.slide_size();
        let wide = size::wide(w) / slide.0.max(1.);
        let whole = wide.min((h - 2. * size::SIDE) / slide.1.max(1.)).max(0.02);
        match fit {
            Fit::Page | Fit::Whole => whole,
            Fit::Width => wide,
            Fit::At(z) => z * FULL,
        }
    }

    fn fitted(&self, (w, h): (f32, f32)) -> (f32, (f32, f32)) {
        let (slide, scale) = (self.slide_size(), self.scale_of(self.fit, (w, h)));
        (scale, ((slide.0 * scale + 2. * size::SIDE).max(w), (slide.1 * scale + 2. * size::SIDE).max(h)))
    }

    /// Where the slide stands in what its room scrolls, by sum: its left, its top, and how many of the window's points one of its is. What was last drawn may be another slide at another size.
    pub(super) fn stands(&self) -> (f32, f32, f32) {
        let room = self.stage_room();
        let (scale, (_, tall)) = self.fitted(room);
        let (w, h) = self.slide_size();
        (size::left(room.0, 0., w * scale).round(), ((tall - h * scale) / 2.).round(), scale)
    }

    /// How far the middle of the slide's room is from the window's, for the
    /// tools. A slide fills that room one way or the other, so it stands in its
    /// middle and nowhere else: in the window's, one made small by its notes
    /// was at the panel's edge with half the room empty beside it.
    pub(crate) fn aside_in(&mut self, wide: f32) -> f32 {
        self.room.0 = wide;
        self.beside.step(wide);
        self.beside.takes() / 2.
    }

    /// A pinch, or ⌘ and the wheel: through every size, held at the slide
    /// whole in its room, as wide as it, and at 100% (`magnet.rs`).
    fn zoom_by(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let of = |size| self.scale_of(size, self.stage_room()) / FULL;
        let notches = size::notches(of(Fit::Page), None, of(Fit::Width));
        let to = size::turned(self.magnet.turn(self.percent(), by, &notches.iter().map(|n| n.1).collect::<Vec<_>>(), ENDS), &notches);
        self.zoom_to(to, Some(at), cx);
    }

    /// Larger, smaller, or with none as the file opened.
    pub fn zoom(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let to = closer.map_or(Fit::Page, |closer| Fit::At(size::step(self.percent(), closer, ENDS)));
        self.zoom_to(to, None, cx);
    }

    pub(crate) fn zoom_to(&mut self, to: Fit, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if to == self.fit {
            return;
        }
        // What is under the pointer stays there: with no pointer the caret or what is chosen, where it is in sight, or the middle.
        let room = self.stage_at.get();
        let (left, top, scale) = self.stands();
        let off = self.stage_scroll.offset();
        let chosen = self.chosen_box().map(|b| {
            let c = b.center();
            point(px(left + c.x as f32 * scale) + off.x, px(top + c.y as f32 * scale) + off.y)
        });
        let within = |p: &Point<Pixels>| p.x >= px(0.) && p.y >= px(0.) && p.x <= room.size.width && p.y <= room.size.height;
        let at = at.map(|at| at - room.origin).or(chosen.filter(within)).unwrap_or(room.center() - room.origin);
        let on = point(f32::from(at.x - off.x) - left, f32::from(at.y - off.y) - top).map(|v| v / scale);
        self.fit = to;
        let (left, top, scale) = self.stands();
        let (w, h) = self.stage_room();
        let (_, (wide, tall)) = self.fitted((w, h));
        let keep = |on: f32, lead: f32, at: Pixels, most: f32| px((f32::from(at) - lead - on * scale).clamp(-most.max(0.), 0.));
        self.stage_scroll.set_offset(point(keep(on.x, left, at.x, wide - w), keep(on.y, top, at.y, tall - h)));
        cx.notify();
    }

    /// Where a part of the slide is in the window.
    pub(super) fn in_window(&self, b: Rect) -> Bounds<Pixels> {
        let ((left, top, scale), off, room) = (self.stands(), self.stage_scroll.offset(), self.stage_at.get());
        let on = |x: f64, y: f64| room.origin + off + point(px(left + x as f32 * scale), px(top + y as f32 * scale));
        Bounds::from_corners(on(b.x0, b.y0), on(b.x1, b.y1))
    }

    /// The line a place in the words being written is on, at that place, in the slide's points.
    fn line_box(&self, at: At) -> Option<Rect> {
        let (st, t) = self.state().zip(self.writing())?;
        let (layout, by) = place::words(st, t)?;
        let up = at == t.caret && self.line_side.as_ref() == Some(t);
        let (x, top, bottom) = layout.caret_at(place::pos(at), place::side(up))?;
        Some(Rect::from_points(by * At2::new(x, top), by * At2::new(x, bottom)))
    }

    /// The caret, or the box round the shapes chosen.
    pub(super) fn chosen_box(&self) -> Option<Rect> {
        if let Some(t) = self.writing() {
            return self.line_box(t.caret);
        }
        let st = self.state()?;
        st.selected_shapes()
            .into_iter()
            .map(|s| {
                let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, s);
                let by = place::affine(st, s);
                let [a, b, c, d] = [(0., 0.), (x.w, 0.), (x.w, x.h), (0., x.h)].map(|(a, b)| by * At2::new(a, b));
                Rect::from_points(a, c).union(Rect::from_points(b, d))
            })
            .reduce(|a, b| a.union(b))
    }

    /// The view brought to a part of the slide where the slide is larger than its room: no farther than it must, or, jumped to, where every kind of file has such a place (`sight.rs`).
    fn bring(&mut self, b: Rect, jump: bool) {
        let ((w, h), (left, top, scale)) = (self.stage_room(), self.stands());
        let (_, (wide, tall)) = self.fitted((w, h));
        let off = self.stage_scroll.offset();
        let (x, y) = (-f32::from(off.x), -f32::from(off.y));
        let on = |v: f64, lead: f32| lead + v as f32 * scale;
        let (from, to) = (on(b.y0, top), on(b.y1, top));
        let y = if jump { crate::sight::jump(from as f64, to as f64, y as f64, h as f64).map_or(y, |to| (to as f32).min((tall - h).max(0.))) } else { step(from, to, y, h, tall - h) };
        let x = step(on(b.x0, left), on(b.x1, left), x, w, wide - w);
        self.stage_scroll.set_offset(point(px(-x), px(-y)));
    }

    /// The caret, or what is chosen, brought into view.
    pub(super) fn caret_in_view(&mut self) {
        if let Some(b) = self.chosen_box() {
            self.bring(b, false);
        }
    }

    /// The view at what was jumped to, which is what is chosen.
    pub(super) fn place_in_view(&mut self) {
        let ends = self.writing().map(|t| t.ordered());
        let b = match ends {
            Some((from, to)) => self.line_box(from).map(|a| match self.line_box(to) {
                // On one line, all of it is to be seen.
                Some(z) if from.0 == to.0 && (z.y0 - a.y0).abs() < 1. => a.union(z),
                _ => a,
            }),
            None => self.chosen_box(),
        };
        if let Some(b) = b {
            self.bring(b, true);
        }
    }

    /// The view after a step undone or done again: as it is while any of what is chosen is in sight, or at it.
    pub(super) fn back_in_view(&mut self) {
        let b = match self.writing().map(|t| t.ordered()) {
            Some((from, to)) => self.line_box(from).zip(self.line_box(to)).map(|(a, b)| a.union(b)),
            None => self.chosen_box(),
        };
        let Some(b) = b else { return };
        let ((_, top, scale), y) = (self.stands(), -f32::from(self.stage_scroll.offset().y) as f64);
        let on = |v: f64| top as f64 + v * scale as f64;
        if !crate::sight::seen(on(b.y0), on(b.y1), y, self.stage_room().1 as f64) {
            self.place_in_view();
        }
    }

    pub(super) fn on_slide(&self, at: Point<Pixels>) -> At2 {
        let (origin, scale) = self.slide_at.get();
        self.under_gray(At2::new((f32::from(at.x - origin.x) / scale) as f64, (f32::from(at.y - origin.y) / scale) as f64))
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
        self.side_at(At2::new(e.x, e.y));
        cx.notify();
    }

    /// The caret put by the pointer at the end of a line that runs on is seen at that end.
    fn side_at(&mut self, p: At2) {
        let Some((st, t)) = self.state().zip(self.writing()) else { return };
        let up = place::words(st, t).is_some_and(|(layout, by)| {
            let (at, side) = layout.hit_affinity(by.inverse() * p);
            side == place::side(true) && (at.para, at.ch) == t.caret && place::splits(&layout, t.caret)
        });
        self.line_side = up.then(|| t.clone());
    }

    /// The deck as it is now is what a drag that begins can be taken back to, and one step to undo.
    fn begin(&mut self, label: &str) {
        if let Some(st) = self.session.active_mut().filter(|st| st.interaction.is_none()) {
            st.interaction = Some(deckcraft_engine::Interaction { label: label.into(), doc: st.doc.clone(), selection: st.selection.clone() });
        }
    }

    /// What was begun is over: a step to undo where the deck has changed.
    fn end(&mut self) {
        let Some(st) = self.session.active_mut() else { return };
        let Some(was) = st.interaction.take().filter(|was| !Arc::ptr_eq(&was.doc, &st.doc)) else { return };
        st.history.undo.push(HistoryEntry { label: was.label, doc: was.doc, selection: was.selection });
        if st.history.undo.len() > st.history.limit.max(1) {
            st.history.undo.remove(0);
        }
        st.history.redo.clear();
    }

    /// What was begun came to nothing: the deck is the one there was, with what is chosen now.
    fn undone(&mut self) {
        if let Some(st) = self.session.active_mut() {
            if let Some(was) = st.interaction.take() {
                st.doc = was.doc;
                st.revision += 1;
            }
        }
    }

    /// The groups round a shape given the slide's points, as a part of what was begun.
    fn bake(&mut self, id: ShapeId) {
        if self.state().and_then(|st| within::on_slide(st, id)).is_some() {
            let _ = self.session.edit(|deck, sel| Ok(within::bake(deck, sel, id)));
        }
    }

    /// The handle of the shape of a group chosen that is under a point.
    fn member_handle(&self, p: At2, tol: f64) -> Option<Hit> {
        let st = self.state()?;
        let (_, id) = within::chosen(st)?;
        let (shape, x) = (st.shape(id)?, within::on_slide(st, id)?);
        let near = |q: At2, by: f64| (q - p).hypot() <= tol * by;
        if shape.is_line() {
            return [At2::new(0., 0.), At2::new(x.w, x.h)].into_iter().position(|q| near(x.affine() * q, 1.6)).map(|end| Hit::LineEnd { id, end: end as u8 });
        }
        if let Some(h) = deckcraft_render::shape_geometry(shape, x.w, x.h).handles.iter().find(|h| near(x.affine() * h.pos, 1.6)) {
            return Some(Hit::Adjust { id, index: h.index });
        }
        let (all, turn) = box_handles(&x);
        if near(turn, 1.8) {
            return Some(Hit::Rotate { id });
        }
        all.into_iter().position(|q| near(q, 1.6)).map(|n| Hit::Resize { id, handle: n as u8 })
    }

    /// A press while a group, or a shape of one, is chosen. Whether it was a shape's of the group to take.
    fn press_member(&mut self, e: &MouseDownEvent, p: At2, tol: f64, cx: &mut Context<Self>) -> bool {
        self.member_press = None;
        let Some(st) = self.state() else { return false };
        let one = within::chosen(st);
        let toggles = e.modifiers.shift || crate::scroll::command(&e.modifiers);
        if toggles {
            // Several are chosen among the slide's own.
            if let Some((group, _)) = one {
                let _ = self.session.select(|_, sel| sel.shapes = vec![group]);
            }
            return false;
        }
        let deck = st.doc.clone();
        let Some((group, id)) = one else {
            let [group] = st.selection.shapes[..] else { return false };
            if st.selection.text.is_none() && st.shape(group).is_some_and(|s| s.is_group()) && !self.smart(group) {
                self.member_press = within::under(st, group, p, tol).map(|id| (id, e.position, deck));
            }
            return false;
        };
        if self.member_handle(p, tol).is_some() {
            self.begin("Size");
            self.bake(id);
            self.fitting = Some((id, self.state().and_then(|st| st.shape(id)?.xfrm)));
            self.pointer(self.event(PointerKind::Down, e.position, &e.modifiers), cx);
            return true;
        }
        let Some(on) = within::under(st, group, p, tol) else { return false };
        if on == id {
            self.member_press = Some((id, e.position, deck));
        } else {
            let _ = self.session.select(|_, sel| (sel.shapes, sel.text, sel.cells) = (vec![on], None, None));
        }
        if self.state().and_then(|st| within::on_slide(st, on)).is_some() {
            self.begin("Move");
            self.bake(on);
            if let Some(was) = self.state().and_then(|st| st.shape(on)?.xfrm) {
                self.own = Some(Held::Member { id: on, from: p, was });
            }
        }
        self.after(cx);
        true
    }

    /// What is held is carried to a point of the slide.
    fn carry(&mut self, p: At2, m: &Modifiers, cx: &mut Context<Self>) {
        match &self.own {
            Some(Held::Member { id, from, was }) => {
                let (id, was, mut by) = (*id, *was, p - *from);
                let now = self.state().and_then(|st| st.shape(id)?.xfrm);
                if now == Some(was) && by.hypot() < NEAR / self.slide_at.get().1 as f64 {
                    return;
                }
                if m.shift {
                    if by.x.abs() > by.y.abs() { by.y = 0. } else { by.x = 0. }
                }
                let _ = self.session.edit(|deck, sel| {
                    if let Some(s) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)) {
                        s.xfrm = Some(Xfrm { x: was.x + by.x, y: was.y + by.y, ..was });
                    }
                    Ok(())
                });
            }
            Some(Held::Crop { id, mark, from, was: (x, crop) }) => {
                let own = x.affine().inverse();
                let by = own * p - own * *from;
                let now = match mark {
                    Some(mark) => crop::framed(x, *crop, crop::pulled(x, *crop, *mark, by)),
                    None => (*x, crop::carried(x, *crop, by)),
                };
                crop::put(&mut self.session, *id, now);
            }
            Some(Held::Guide { n }) => {
                let n = *n;
                self.guide_carry(n, p);
            }
            None => {}
        }
        cx.notify();
    }

    /// What was held is let go: a step to undo, or a press in one place.
    fn let_own_go(&mut self, own: Held, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Held::Guide { n } = own {
            self.guide_let_go(n);
        }
        let Held::Member { id, was, .. } = own else {
            self.end();
            return self.after(cx);
        };
        let pressed = self.member_press.take();
        if self.state().and_then(|st| st.shape(id)?.xfrm) != Some(was) {
            self.fit_groups(id);
            self.end();
        } else {
            self.undone();
            // One chosen already is written in, as a shape of the slide's own is.
            let words = pressed.filter(|(_, from, _)| crate::links::stayed(*from, at)).and_then(|(id, ..)| {
                let st = self.state()?;
                (matches!(st.shape(id)?.kind, ShapeKind::Shape) && !place::body(st, &TextSel { shape: id, ..Default::default() })?.is_empty()).then_some(id)
            });
            if let Some(id) = words {
                self.into_words(TextSel { shape: id, ..Default::default() }, self.on_slide(at), false, cx);
                self.words_drag = false;
            }
        }
        self.after(cx);
    }

    fn fit_groups(&mut self, id: ShapeId) {
        let _ = self.session.edit(|deck, sel| {
            within::fit_round(deck, sel, id);
            Ok(())
        });
    }

    /// Escape while something is held with the pointer: it is back as it stood, as if the press had not been. The engine's own way out leaves it where it was carried, with no step to undo.
    pub(super) fn drop_drag(&mut self) {
        if let Some(st) = self.session.active_mut() {
            if let Some(was) = st.interaction.take() {
                (st.doc, st.selection) = (was.doc, was.selection);
                st.revision += 1;
            }
        }
        self.session.set_tool(ToolKind::Select);
        let tool = &mut self.session.tool;
        (tool.glue, tool.path_closing) = (None, false);
        tool.guides.clear();
        tool.sites.clear();
        tool.path_preview.clear();
        self.edge.stop();
        (self.sizing, self.own, self.fitting, self.member_press) = (None, None, None, None);
    }

    /// Several shapes chosen and one taken by a handle: the others are sized with it.
    fn size_with(&mut self, e: &MouseDownEvent) {
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        let Some(Hit::Resize { id, .. }) = self.session.hit_test(p, tol) else { return };
        let Some(st) = self.state().filter(|st| st.selection.shapes.len() > 1 && st.selection.shapes.contains(&id)) else { return };
        // A table is as wide as its columns.
        let all = st.selected_shapes().into_iter().filter(|s| s.id == id || !matches!(s.kind, ShapeKind::Table(_))).map(|s| (s.id, deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, s))).collect();
        self.sizing = Some((id, all));
    }

    fn size_others(&mut self) {
        let Some((id, all)) = &self.sizing else { return };
        let (Some(was), Some(now)) = (all.iter().find(|(x, _)| x == id).map(|(_, x)| *x), self.state().and_then(|st| st.shape(*id)?.xfrm)) else { return };
        if now == was || self.state().is_none_or(|st| st.interaction.is_none()) {
            return;
        }
        let next: Vec<(ShapeId, Xfrm)> = all.iter().filter(|(x, _)| x != id).map(|(x, of)| (*x, sized(of, &was, &now))).collect();
        let _ = self.session.edit(|deck, sel| {
            let Some(list) = deckcraft_engine::shapes_mut(deck, sel) else { return Ok(()) };
            for (id, x) in &next {
                if let Some(s) = deckcraft_model::find_shape_mut(list, *id) {
                    s.xfrm = Some(*x);
                }
            }
            Ok(())
        });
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
        self.side_at(p);
        self.words_drag = true;
        self.cells_from = t.cell.map(|cell| (t.shape, cell, at));
    }

    /// Pressed on, the slide showing is the one chosen: what is done on it is done to it alone, whichever others were chosen in the list.
    fn this_slide(&mut self) {
        if self.state().is_some_and(|d| d.selection.slides.len() > 1) {
            let _ = self.session.select(|deck, sel| sel.slides = deck.slides.get(sel.slide).map(|s| vec![s.id]).unwrap_or_default());
        }
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.close_picker(window, cx);
        self.take_side(Side::Stage, window, cx);
        self.settle_composing();
        (self.typing, self.nudge, self.sizing) = (None, None, None);
        self.pending.clear();
        self.blink.moved();
        self.this_slide();
        if self.deck().is_none_or(|d| d.slides.is_empty()) {
            self.run("slide.new", json!({"layout": "title"}), cx);
            return;
        }
        if self.preview.take().is_some() {
            return cx.notify();
        }
        if self.drawing_path.is_some() {
            self.path_draw(self.on_slide(e.position));
            return cx.notify();
        }
        if self.picking {
            return self.pick_color(self.on_slide(e.position), cx);
        }
        if self.pen.hand.is_some() {
            return self.pen_down(self.on_slide(e.position), cx);
        }
        let tool = self.session.tool.kind != ToolKind::Select;
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        if !tool && (self.title_pressed(p, e, window, cx) || self.thing_pressed(p, e.click_count, window, cx)) {
            return;
        }
        if let Some(n) = self.guide_under(p, tol).filter(|_| !tool && e.click_count == 1) {
            self.run("edit.deselect", json!({}), cx);
            self.begin("Guides");
            self.own = Some(Held::Guide { n });
            return cx.notify();
        }
        if !tool && self.cropping.is_some() {
            if let (Some(mark), Some((id, x, crop))) = (self.crop_under(p, tol), self.cropped()) {
                self.begin("Crop");
                self.own = Some(Held::Crop { id, mark, from: p, was: (x, crop) });
                return cx.notify();
            }
            self.cropping = None;
        }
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
                    if self.press_member(e, p, tol, cx) {
                        return;
                    }
                    self.size_with(e);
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
                crate::sys::go(url.trim(), cx);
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
        self.drag_to(e.position, e.modifiers, cx);
        // Held past an edge of the room, the slide comes along for as long as it is.
        self.held = e.modifiers;
        self.edge.last_drag_position = Some(e.position);
        let (x, y) = self.edge_pull(e.position);
        let pulls = x != px(0.) || y != px(0.);
        self.edge.set(pulls.then_some(px(1.)), cx, |_, this: &mut Self, cx| {
            let (Some(at), true) = (this.edge.last_drag_position, this.session.tool.dragging() || this.words_drag || this.own.is_some()) else { return this.edge.stop() };
            let (x, y) = this.edge_pull(at);
            if x == px(0.) && y == px(0.) {
                return this.edge.stop();
            }
            this.stage_scroll.set_offset(this.stage_scroll.offset() - point(x, y));
            // The slide is where it now is once it is drawn there.
            let (origin, scale) = this.slide_at.get();
            this.slide_at.set((origin - point(x, y), scale));
            this.drag_to(at, this.held, cx);
        });
    }

    /// How far the slide goes at once for a pointer past an edge of its room, held to what there is to scroll.
    fn edge_pull(&self, at: Point<Pixels>) -> (Pixels, Pixels) {
        let (room, off, most) = (self.stage_at.get(), self.stage_scroll.offset(), self.stage_scroll.max_offset());
        let by = |at: Pixels, from: Pixels, long: Pixels, off: Pixels, most: Pixels| {
            let by = gpui_component::scroll::AutoScroll::compute_delta(at, Bounds::new(point(px(0.), from), size(px(1.), long))).unwrap_or(px(0.)) / 2.;
            let to = (-off + by).clamp(px(0.), most.max(px(0.)));
            to + off
        };
        (by(at.x, room.left(), room.size.width, off.x, most.x), by(at.y, room.top(), room.size.height, off.y, most.y))
    }

    fn drag_to(&mut self, at: Point<Pixels>, m: Modifiers, cx: &mut Context<Self>) {
        if self.drawing_path.is_some() {
            self.path_draw(self.on_slide(at));
            return cx.notify();
        }
        if self.pen.way.is_some() {
            return self.pen_to(self.on_slide(at), cx);
        }
        if self.own.is_some() {
            return self.carry(self.on_slide(at), &m, cx);
        }
        if self.words_drag {
            let p = self.on_slide(at);
            if self.drag_cells(p, cx) {
                return;
            }
            let Some(t) = self.writing().cloned() else { return };
            if let Some(at) = self.state().and_then(|st| place::words(st, &t)).map(|w| place::hit(&w, p)).filter(|at| *at != t.caret) {
                self.run("text.select", json!({"anchor": [t.anchor.0, t.anchor.1], "caret": [at.0, at.1]}), cx);
                self.side_at(p);
            }
            return;
        }
        self.blink.moved();
        self.pointer(self.event(PointerKind::Drag, at, &m), cx);
        self.guide_snap(6. / self.slide_at.get().1 as f64);
        self.size_others();
    }

    fn lift(&mut self, at: Point<Pixels>, m: &Modifiers, cx: &mut Context<Self>) {
        self.cells_from = None;
        self.edge.stop();
        if self.drawing_path.as_ref().is_some_and(|w| !w.is_empty()) {
            return self.path_end(cx);
        }
        if self.pen.way.is_some() {
            self.pen_to(self.on_slide(at), cx);
            return self.pen_up(cx);
        }
        if let Some((action, _)) = self.link_down.take() {
            return self.follow_link(&action, cx);
        }
        if let Some(own) = self.own.take() {
            return self.let_own_go(own, at, cx);
        }
        if std::mem::take(&mut self.words_drag) || !self.session.tool.dragging() {
            return;
        }
        let made = matches!(&self.session.tool.kind, ToolKind::Shape { preset } if !deckcraft_engine::geom::preset::is_line_like(preset));
        // Taken by a handle and let go where it was, a shape of a group has changed nothing.
        let fitted = self.fitting.take();
        if fitted.is_some_and(|(id, was)| self.state().is_some_and(|st| st.shape(id).is_some_and(|s| s.xfrm == was))) && !matches!(self.session.tool.hover, Some(Hit::Adjust { .. })) {
            self.undone();
        }
        let arrow = matches!(&self.session.tool.kind, ToolKind::Shape { preset } if preset == "straightConnector1");
        self.pointer(self.event(PointerKind::Up, at, m), cx);
        if made {
            middle(&mut self.session);
        }
        if arrow {
            headed(&mut self.session);
        }
        if let Some((id, _)) = fitted {
            self.fit_groups(id);
        }
        // A second press on a group, let go in its place, is for the shape of it that is there.
        if let Some((id, from, deck)) = self.member_press.take() {
            if crate::links::stayed(from, at) && self.deck().is_some_and(|now| Arc::ptr_eq(now, &deck)) {
                let _ = self.session.select(|_, sel| (sel.shapes, sel.text, sel.cells) = (vec![id], None, None));
            }
        }
        // A box as tall as its words is that at its new width.
        for (id, _) in self.sizing.take().map(|(_, all)| all).unwrap_or_default() {
            let _ = deckcraft_engine::cmd::text::fit_text_box(&mut self.session, id);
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
        // Files carried over the slide from another app are let go where the pointer is.
        self.carried = (cx.has_active_drag() && e.pressed_button.is_some()).then_some(e.position);
        if self.session.tool.dragging() || self.words_drag || self.own.is_some() || e.pressed_button.is_some() {
            return;
        }
        let was = self.cursor();
        self.alt = e.modifiers.alt;
        let _ = self.session.pointer(self.event(PointerKind::Move, e.position, &e.modifiers));
        // The engine looks for a shape's handles by the slide's points, and one in a group has others.
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        if let Some((group, _)) = self.state().filter(|st| st.selection.text.is_none()).and_then(within::chosen) {
            let on = self.member_handle(p, tol).or_else(|| Some(Hit::Shape { id: within::under(self.state()?, group, p, tol)?, text: false }));
            self.session.tool.hover = on.or(self.session.tool.hover.take().filter(|h| matches!(h, Hit::Shape { .. })));
        }
        self.guide_over = self.guide_under(p, tol).and_then(|n| Some(super::view::guides(self.deck()?).get(n)?.across));
        self.crop_over = self.cropping.as_ref().and_then(|_| self.crop_under(p, tol));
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
        if let Some(over) = self.crop_over.filter(|_| self.cropping.is_some()) {
            return match over {
                Some(0 | 4) => Cursor::CornerDown,
                Some(2 | 6) => Cursor::CornerUp,
                Some(1 | 5) => Cursor::Height,
                Some(_) => Cursor::Width,
                None => Cursor::Move,
            };
        }
        if self.link_over.is_some() && !matches!(self.session.tool.hover, Some(Hit::Resize { .. } | Hit::Rotate { .. } | Hit::Adjust { .. } | Hit::LineEnd { .. })) {
            return Cursor::Press;
        }
        if self.drawing_path.is_some() || self.picking || self.pen.hand.is_some() {
            return Cursor::Draw;
        }
        if let Some(across) = self.guide_over.filter(|_| self.session.tool.kind == ToolKind::Select) {
            return if across { Cursor::Height } else { Cursor::Width };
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
            self.run(id, json!({}), cx);
        }
    }

    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.close_picker(window, cx);
        self.take_side(Side::Stage, window, cx);
        let (p, tol) = (self.on_slide(e.position), NEAR / self.slide_at.get().1 as f64);
        self.settle_composing();
        self.this_slide();
        self.word_for_menu(p, tol, cx);
        let Some(st) = self.state() else { return };
        let writing = self.writing().map(|t| t.shape);
        let on = match self.session.hit_test(p, tol) {
            Some(Hit::Shape { id, .. } | Hit::Resize { id, .. } | Hit::Rotate { id } | Hit::Adjust { id, .. } | Hit::LineEnd { id, .. }) => Some(id),
            None => None,
        };
        // A shape of a group that is chosen is what the menu is about, pressed on.
        let on = match within::chosen(st) {
            Some((group, id)) if on == Some(group) && within::under(st, group, p, tol) == Some(id) => Some(id),
            _ => on,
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

    /// The marks of a picture being cropped, and the edge of all of it.
    fn crop_marks(&self, scale: f64) -> Vec<Mark> {
        let Some((_, x, crop)) = self.cropped() else { return Vec::new() };
        let (by, all) = (x.affine(), crop::whole(&x, crop));
        let ring = |r: Rect| [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(a, b)| by * At2::new(a, b)).to_vec();
        let mut out = vec![Mark::Line { points: ring(all), closed: true, dashed: true, wide: 1., ink: INK }, Mark::Line { points: ring(Rect::new(0., 0., x.w, x.h)), closed: true, dashed: false, wide: 1., ink: INK }];
        for n in 0..8 {
            let points: Vec<At2> = crop::lines(&x, n, 18. / scale).into_iter().map(|p| by * p).collect();
            // Dark on a light picture, with a light edge on a dark one.
            out.extend([(6., 0xFFFFFF), (3.5, 0x1C1C1E)].map(|(wide, ink)| Mark::Line { points: points.clone(), closed: false, dashed: false, wide, ink }));
        }
        out
    }

    /// What is drawn over the slide now.
    fn marks(&self, blink: Option<&crate::ambient::Blink>, words: Option<&(deckcraft_text::TextLayout, deckcraft_engine::geom::Affine)>) -> Vec<Mark> {
        let mut out = Vec::new();
        let Some(st) = self.state() else { return out };
        let scale = self.slide_at.get().1.max(0.01) as f64;
        let (h, size) = (super::view::helps(), st.doc.slide_size);
        if h.grid {
            // As fine as can be told apart, from the slide's middle.
            let mut step = h.step;
            while step * scale < 14. {
                step *= 2.;
            }
            for (long, across) in [(size.width, false), (size.height, true)] {
                let half = (long / 2. / step).floor() as i32;
                for k in -half..=half {
                    let at = long / 2. + k as f64 * step;
                    let points = if across { vec![At2::new(0., at), At2::new(size.width, at)] } else { vec![At2::new(at, 0.), At2::new(at, size.height)] };
                    out.push(Mark::Fill { points: line_box(&points, 0.5 / scale), ink: 0x7F7F7F48 });
                }
            }
        }
        if h.guides {
            for g in super::view::guides(&st.doc) {
                let points = if g.across { vec![At2::new(0., g.at), At2::new(size.width, g.at)] } else { vec![At2::new(g.at, 0.), At2::new(g.at, size.height)] };
                out.push(Mark::Line { points, closed: false, dashed: true, wide: 1., ink: GUIDE });
            }
        }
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
            if self.cropping.as_ref().is_some_and(|c| c.id == *id) {
                out.extend(self.crop_marks(scale));
                continue;
            }
            out.push(Mark::Line { points: corners, closed: true, dashed: here, wide: 1.25, ink: INK });
            // A shape of a group stands within its group's box, and has its handles where the group is not turned.
            let x = if grouped {
                if let Some(group) = place::group_of(st, *id).and_then(|(g, _)| st.shape(g)) {
                    let (gx, by) = (deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, group), place::affine(st, group));
                    let round = [(0., 0.), (gx.w, 0.), (gx.w, gx.h), (0., gx.h)].map(|(a, b)| by * At2::new(a, b)).to_vec();
                    out.push(Mark::Line { points: round, closed: true, dashed: true, wide: 1., ink: INK });
                }
                match within::on_slide(st, *id).filter(|_| !here) {
                    Some(x) => x,
                    None => continue,
                }
            } else {
                x
            };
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
                out.push(Mark::Dot { at: x.affine() * h.pos, r: 4.5, ink: 0x8A6A00, ground: 0xFFD23F });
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
            if t.is_range() && self.find_here().is_some() {
                // The find's own color is on them.
            } else if t.is_range() {
                for r in layout.selection_rects(place::pos(a), place::pos(b)) {
                    out.push(Mark::Fill { points: [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(x, y)| by * At2::new(x, y)).to_vec(), ink: 0x2F7CF650 });
                }
            } else if let Some(((x, top, bottom), blink)) = place::caret(layout, t.caret, self.line_side.as_ref() == Some(t)).zip(blink) {
                out.push(Mark::Caret { top: by * At2::new(x, top), bottom: by * At2::new(x, bottom), blink: blink.clone() });
            }
        }
        for (way, on) in self.path_marks() {
            let (Some(from), Some(to)) = (way.first().copied(), way.last().copied()) else { continue };
            out.push(Mark::Line { points: way, closed: false, dashed: true, wide: if on { 1.75 } else { 1.25 }, ink: if on { INK } else { 0x7F8794 } });
            out.push(Mark::Dot { at: from, r: 4., ink: 0x3F9142, ground: 0x3F9142 });
            out.push(Mark::Dot { at: to, r: 4., ink: 0xC8372D, ground: 0xC8372D });
        }
        if let Some(way) = self.drawing_path.as_ref().filter(|w| w.len() > 1) {
            out.push(Mark::Line { points: way.clone(), closed: false, dashed: false, wide: 1.75, ink: INK });
        }
        if let Some((a, b)) = self.pen.way {
            let bare = self.pen.hand == Some(pen::Hand::Pen) && !self.pen_on_table(a);
            let points = if bare { vec![a, At2::new(b.x, a.y), b, At2::new(a.x, b.y)] } else { vec![a, b] };
            out.push(Mark::Line { points, closed: bare, dashed: self.pen.hand == Some(pen::Hand::Eraser), wide: 1.5, ink: INK });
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
        let (_, (inner_w, inner_h)) = self.fitted((w, h));
        let focused = self.focus.is_focused(window);
        if !focused {
            self.gray_gone();
        }
        let off = self.stage_scroll.offset();
        self.gray_viewed([f32::from(off.x), f32::from(off.y)], self.percent());
        // As it is seen: with the words nobody took on it.
        let seen = self.seen();
        let bare = self.bare_deck(cx);
        let Some(deck) = seen.as_ref().map(|s| s.deck.clone()).or(bare).or(self.deck().cloned()).map(|d| self.titled(self.drawn(d), cx)) else { return div().into_any_element() };
        let at = self.slide();
        let (left, top, scale) = self.stands();
        let (sw, sh) = (deck.slide_size.width as f32 * scale, deck.slide_size.height as f32 * scale);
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
        let idle = !self.session.tool.dragging() && self.own.is_none();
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
        let mut marks: Vec<Mark> = self.waves().into_iter().map(|(kind, w)| Mark::Wave { from: self.over_gray(w.from), to: self.over_gray(w.to), ink: crate::proof::ink(kind, cx) }).collect();
        // The words written in, laid out once a draw for all that asks.
        let words = self.state().zip(self.writing()).and_then(|(st, t)| place::words(st, t));
        let here = self.find_here();
        marks.extend(self.find_lit().iter().map(|(n, q)| Mark::Fill { points: q.iter().map(|p| self.over_gray(*p)).collect(), ink: if Some(*n) == here { crate::sight::HERE } else { crate::sight::FOUND } }));
        let mut own = self.marks(blink.as_ref(), words.as_ref());
        if seen.is_some() {
            for mark in &mut own {
                match mark {
                    Mark::Line { points, .. } => points.iter_mut().for_each(|p| *p = self.frame_gray(*p)),
                    Mark::Dot { at, .. } => *at = self.frame_gray(*at),
                    _ => {}
                }
            }
        }
        marks.extend(own);
        // Where an input method's list goes: the caret, or the shape that
        // typing would write in.
        let spot = self.state().and_then(|st| {
            if let Some(t) = self.writing() {
                let (layout, by) = words.as_ref()?;
                let (by, (x, top, bottom)) = (*by, place::caret(layout, t.caret, self.line_side.as_ref() == Some(t))?);
                return Some((by * At2::new(x, top), by * At2::new(x, bottom)));
            }
            let id = match st.selection.shapes[..] {
                [id] => id,
                _ => self.first_holder()?,
            };
            let shape = st.shape(id).filter(|s| matches!(s.kind, ShapeKind::Shape) && !s.is_line())?;
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
            Some((At2::new(x.x, x.y), At2::new(x.x, x.y + x.h.min(40.))))
        });
        let (entity, focus, slide_at) = (cx.entity(), self.focus.clone(), self.slide_at.clone());
        let dragging = self.session.tool.dragging() || self.words_drag || self.own.is_some() || self.pen.way.is_some() || self.drawing_path.as_ref().is_some_and(|w| !w.is_empty());
        let preview = self.preview_over((sw, sh), dense, cx);
        if preview.is_some() {
            marks.clear();
        }
        let over = canvas(
            move |b, _, _| slide_at.set((b.origin, scale)),
            move |b, _, window, cx| {
                let to = |p: At2| b.origin + point(px(p.x as f32 * scale), px(p.y as f32 * scale));
                for m in &marks {
                    m.paint(&to, window, cx);
                }
                entity.update(cx, |this, cx| this.paint_title(b.origin, scale, window, cx));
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
        let said: Vec<AnyElement> = slide.map(|s| &s.comments[..]).unwrap_or_default().iter().enumerate().map(|(i, c)| {
            // One that is of the whole slide has no place of its own, and they stand beside each other.
            let beside = if c.x == 0. && c.y == 0. { i as f32 * 26. } else { 0. };
            self.said_mark(i, (c.x as f32 * scale + beside).clamp(0., sw - 24.), (c.y as f32 * scale).clamp(0., sh - 24.), &theme, cx)
        }).collect();
        let paper = div().absolute().left(px(left)).top(px(top)).w(px(sw)).h(px(sh)).bg(white()).shadow_sm().children(picture.map(|p| img(ImageSource::Render(p)).absolute().inset_0().size_full())).children(near).children(self.crop_pale(scale)).children(preview).child(div().absolute().inset_0().border_1().border_color(theme.border)).child(over.absolute().inset_0().size_full())
            .children(self.render_title(scale, cx))
            .children(self.link_over.as_ref().filter(|(_, words)| !words.is_empty()).map(|(r, words)| {
                let at = |v: f64| px(v as f32 * scale);
                crate::links::label(SharedString::from(format!("deck-link-{}-{}", r.x0, r.y0)), Bounds::from_corners(point(at(r.x0), at(r.y0)), point(at(r.x1), at(r.y1))), words.clone())
            }))
            .children(self.clip_over(scale, (sw, sh), &theme, cx))
            .children(self.things_over(scale, cx))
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
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, window, cx| {
                this.lift(e.position, &e.modifiers, cx);
                this.title_let_go(e.position, window, cx);
            }))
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
                    .child(div().relative().w(px(inner_w)).h(px(inner_h)).when(slide.is_some(), |d| d.child(paper))))
            .when(self.inking(), |d| d.child(crate::ink::layer(self, window, cx)))
            .children(self.diagram_beside(cx),
            )
            .children(self.ruler(&theme))
            .when(inner_h > h + 1., |d| d.vertical_scrollbar(&self.stage_scroll))
            .when(inner_w > w + 1., |d| d.horizontal_scrollbar(&self.stage_scroll))
            .into_any_element()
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

#[cfg(test)]
mod tests {
    use super::{sized, step, Xfrm};

    #[test]
    fn the_view_goes_no_farther_than_it_must() {
        // In sight, over and under, held to the ends.
        assert_eq!((step(500., 520., 300., 600., 2000.), step(100., 120., 300., 600., 2000.), step(1000., 1020., 300., 600., 2000.)), (300., 82., 438.));
        assert_eq!((step(5., 20., 300., 600., 2000.), step(2590., 2600., 300., 600., 2000.)), (0., 2000.));
        // Longer than the room: by nothing while any of it shows.
        assert_eq!((step(0., 3000., 700., 600., 2400.), step(2000., 2900., 700., 600., 2400.)), (700., 1982.));
        assert_eq!(step(0., 10., 0., 600., -50.), 0.);
    }

    #[test]
    fn shapes_are_sized_together_each_from_its_own_side() {
        let (was, of) = (Xfrm::new(100., 100., 100., 50.), Xfrm::new(300., 200., 40., 20.));
        let x = sized(&of, &was, &Xfrm::new(100., 100., 200., 50.));
        assert_eq!((x.x, x.y, x.w, x.h), (300., 200., 80., 20.));
        // By its left side, the right one stays.
        let x = sized(&of, &was, &Xfrm::new(50., 100., 150., 100.));
        assert_eq!((x.x + x.w, x.w, x.h), (340., 60., 40.));
    }
}
