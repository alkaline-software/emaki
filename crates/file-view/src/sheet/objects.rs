//! What stands over a workbook's cells: its charts, pictures and shapes.
//! How they are drawn, and how one is chosen, moved, made larger, written
//! in and taken away. A place is in the grid's points, from its first cell.

use gridcraft_model::{Anchor, AnchorMode, Chart, Color, ControlKind, Shape, ShapeKind, ShapeTextAlign, ShapeTextAnchor, Workbook};
use serde_json::{json, Value};

use super::letters::Turned;
use super::paint::{light, readable, rgb};
use super::*;
use crate::i18n::phrase;
use crate::naming::chart::{Title, TITLES};
use crate::menu::Entry;
use crate::ribbon::row;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum What {
    Chart,
    Image,
    Shape,
    Slicer,
    /// A form control, and a group with one in it.
    Control,
    Tie,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Object {
    pub what: What,
    pub id: u32,
}

impl Object {
    fn kind(self) -> &'static str {
        match self.what {
            What::Chart => "chart",
            What::Image => "image",
            What::Shape => "shape",
            What::Slicer => "slicer",
            What::Control => "control",
            What::Tie => "tie",
        }
    }

    /// It, as the engine's commands name it, with what else they take.
    pub fn with(self, more: Value) -> Value {
        let mut all = json!({"kind": self.kind(), "id": self.id});
        if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
            all.extend(more);
        }
        all
    }

    fn anchor(self, wb: &Workbook, ix: usize) -> Option<&Anchor> {
        let s = wb.sheet(ix)?;
        match self.what {
            What::Chart => s.charts.iter().find(|x| x.id == self.id).map(|x| &x.anchor),
            What::Image => s.images.iter().find(|x| x.id == self.id).map(|x| &x.anchor),
            What::Shape => s.shapes.iter().find(|x| x.id == self.id).map(|x| &x.anchor),
            What::Slicer => s.slicers.iter().find(|x| x.id == self.id).map(|x| &x.anchor),
            What::Control => s.controls.iter().find(|x| x.id == self.id).map(|x| &x.anchor),
            // It stands where those in it do (`SheetPane::stands`).
            What::Tie => None,
        }
    }
}

/// One copied, to be put down again.
#[derive(Clone)]
pub(super) enum Taken {
    Chart(Box<Chart>),
    Image(Box<gridcraft_model::Image>),
    Shape(Box<Shape>),
    /// One of the parts', or ink, by the sheet it was on and its number there.
    Thing(Box<gridcraft_model::Sheet>, u32),
    Control(Box<gridcraft_model::Control>),
    /// Several at once, and those of them that are one group.
    Many(Vec<Taken>),
    Tie(Vec<Taken>),
}

impl Taken {
    fn has_chart(&self) -> bool {
        match self {
            Taken::Chart(_) => true,
            Taken::Many(all) | Taken::Tie(all) => all.iter().any(Taken::has_chart),
            _ => false,
        }
    }
}

/// The one copied last, whichever workbook it is of, with the number the
/// clipboard says beside `COPIED`.
struct Held {
    n: u64,
    of: EntityId,
    what: Taken,
}

impl Global for Held {}

/// Left, top, width and height.
pub(super) type Place4 = [f32; 4];

/// The clipboard's word that what was copied last is an object of a sheet.
const COPIED: &str = "studio-sheet-object";
/// How large a corner that is dragged is.
const HAND: f32 = 8.;
/// How far over a frame the hand that turns it stands, and its number among the hands.
const TURN: f32 = 20.;
const TURNS: u8 = 8;

/// The corners and sides of a frame, from its top left around with the
/// clock, as parts of its width and height. A line has its two ends.
fn hands(line: bool) -> &'static [(f32, f32)] {
    const ALL: [(f32, f32); 8] = [(0., 0.), (0.5, 0.), (1., 0.), (1., 0.5), (1., 1.), (0.5, 1.), (0., 1.), (0., 0.5)];
    const ENDS: [(f32, f32); 2] = [(0., 0.), (1., 1.)];
    if line { &ENDS } else { &ALL }
}

/// A frame dragged by one of its hands. With `keep` a corner keeps the
/// frame's shape.
fn resized(was: Place4, hand: (f32, f32), by: (f32, f32), least: f32, keep: bool) -> Place4 {
    let [x, y, w, h] = was;
    let grown = |side: f32, len: f32, by: f32| if side == 0. { len - by } else if side == 1. { len + by } else { len };
    let (mut nw, mut nh) = (grown(hand.0, w, by.0).max(least), grown(hand.1, h, by.1).max(least));
    if keep && hand.0 != 0.5 && hand.1 != 0.5 && w > 0. && h > 0. {
        let k = (nw / w).max(nh / h);
        (nw, nh) = (w * k, h * k);
    }
    [if hand.0 == 0. { x + w - nw } else { x }, if hand.1 == 0. { y + h - nh } else { y }, nw, nh]
}

/// A place in one frame, as far along in another.
fn within([x, y, w, h]: Place4, from: Place4, to: Place4) -> Place4 {
    let k = |a: f32, b: f32| if a.abs() < 0.01 { 1. } else { b / a };
    let (kx, ky) = (k(from[2], to[2]), k(from[3], to[3]));
    [to[0] + (x - from[0]) * kx, to[1] + (y - from[1]) * ky, w * kx, h * ky]
}

impl SheetPane {
    pub(super) fn objects(&self) -> Vec<Object> {
        self.all_objects().into_iter().filter(|o| self.shows(*o)).collect()
    }

    fn shows(&self, o: Object) -> bool {
        self.data.book().is_some_and(|b| !b.sheet().tags.get(&o.id).is_some_and(|t| t.hidden)) && !self.is_hidden_ink(o)
    }

    /// The same with those that are hidden. A group is one, where the highest of those in it lies.
    pub(super) fn all_objects(&self) -> Vec<Object> {
        let all = self.every_object();
        let whole: Vec<Object> = all.iter().map(|o| self.whole_of(*o)).collect();
        whole.iter().enumerate().filter(|(i, o)| !whole[i + 1..].contains(o)).map(|(_, o)| *o).collect()
    }

    /// Those that are drawn, each of a group by itself, the lowest first.
    fn seen_objects(&self) -> Vec<Object> {
        self.every_object().into_iter().filter(|o| self.shows(*o) && self.shows(self.whole_of(*o))).collect()
    }

    fn every_object(&self) -> Vec<Object> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let s = b.sheet();
        let of = |what| move |id| Object { what, id };
        let mut all: Vec<Object> = s.images.iter().map(|x| x.id).map(of(What::Image)).chain(s.charts.iter().map(|x| x.id).map(of(What::Chart))).chain(s.shapes.iter().filter(|x| !gridcraft_xlsx::is_stranger(x) || self.is_drawn(Object { what: What::Shape, id: x.id })).map(|x| x.id).map(of(What::Shape))).chain(s.slicers.iter().map(|x| x.id).map(of(What::Slicer))).chain(s.controls.iter().map(|x| x.id).map(of(What::Control))).collect();
        let stack = s.stack();
        all.sort_by_key(|o| stack.iter().position(|id| *id == o.id));
        all
    }

    /// How it is turned, as it is being turned.
    pub(super) fn turn_of(&self, o: Object) -> gridcraft_model::Turned {
        let mut place = match o.what {
            What::Shape => self.shape_of(o).map(|s| s.format.place),
            What::Image => self.data.book().and_then(|b| b.sheet().images.iter().find(|i| i.id == o.id)).map(|i| i.look.place),
            _ => None,
        }
        .unwrap_or_default();
        if let Some((_, angle)) = self.turning.filter(|t| t.0 == o) {
            place.angle = angle;
        }
        place
    }

    fn turns(&self, o: Object) -> bool {
        matches!(o.what, What::Shape | What::Image) && !self.is_line(o) && !self.is_drawn(o)
    }

    pub(super) fn shape_of(&self, o: Object) -> Option<&Shape> {
        self.data.book()?.sheet().shapes.iter().find(|x| o.what == What::Shape && x.id == o.id)
    }

    pub(super) fn chart_of(&self, o: Object) -> Option<&Chart> {
        self.data.book()?.sheet().charts.iter().find(|x| o.what == What::Chart && x.id == o.id)
    }

    pub(super) fn is_line(&self, o: Object) -> bool {
        self.shape_of(o).is_some_and(|s| matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow))
    }

    /// Where it stands: where it is being carried to, while it is.
    pub(super) fn place_of(&self, geo: &Geo, o: Object) -> Option<Place4> {
        if let Some((at, place)) = self.carried {
            if at == o {
                return Some(place);
            }
            // One of a group goes with it, and is sized with it.
            if o.what != What::Tie {
                let whole = self.whole_of(o);
                if whole != o && (whole == at || self.also.contains(&whole)) {
                    return Some(within(self.stands(geo, o)?, self.stands(geo, whole)?, self.place_of(geo, whole)?));
                }
            }
            // Those chosen with it go along.
            if self.also.contains(&o) {
                let (mine, its) = (self.stands(geo, o)?, self.stands(geo, at)?);
                if (its[2] - place[2]).abs() < 0.1 && (its[3] - place[3]).abs() < 0.1 {
                    return Some([mine[0] + place[0] - its[0], mine[1] + place[1] - its[1], mine[2], mine[3]]);
                }
            }
        }
        self.stands(geo, o)
    }

    /// Where it stands in the sheet.
    pub(super) fn stands(&self, geo: &Geo, o: Object) -> Option<Place4> {
        let b = self.data.book()?;
        if o.what == What::Tie {
            return self.parts_of(o).into_iter().filter_map(|o| self.stands(geo, o)).reduce(|[x, y, w, h], [a, b, c, d]| {
                let (l, t) = (x.min(a), y.min(b));
                [l, t, (x + w).max(a + c) - l, (y + h).max(b + d) - t]
            });
        }
        let a = o.anchor(b.wb(), b.ix())?;
        Some(self.anchored_at(geo, &a, a.mode == AnchorMode::MoveAndSize || o.what == What::Control || self.ink_object(o)))
    }

    /// The same of an anchor. `cells`: what moves with its cells ends in the same cell as in its file.
    pub(super) fn anchored_at(&self, geo: &Geo, a: &gridcraft_model::Anchor, cells: bool) -> Place4 {
        let dot = super::fit::DOT;
        let at = geo.filed.as_ref().map_or(0., |f| f.start(a.cell.col) as f32) + a.dx;
        let x = geo.shown(at);
        let w = if cells { geo.shown(at + a.width) - x } else { a.width * dot };
        [x, (geo.y(a.cell.row) / geo.k) as f32 + a.dy * dot, w, a.height * dot]
    }

    /// The same in the drawing, from its top left.
    pub(super) fn object_box(&self, geo: &Geo, o: Object) -> Option<Bounds<Pixels>> {
        let b = self.data.book()?;
        let first = self.parts_of(o).into_iter().next()?;
        let a = first.anchor(b.wb(), b.ix())?;
        self.object_in(geo, o, (self.off_of(geo, true, a.cell.col), self.off_of(geo, false, a.cell.row)))
    }

    /// Where it is drawn in one of the grid's parts, by how far the columns and the rows of that are moved.
    fn object_in(&self, geo: &Geo, o: Object, off: (f64, f64)) -> Option<Bounds<Pixels>> {
        let [x, y, w, h] = self.place_of(geo, o)?;
        let k = geo.k as f32;
        let x = geo.num_w + x * k - off.0 as f32;
        let y = geo.head_h + y * k - off.1 as f32;
        Some(Bounds::new(point(px(x), px(y)), size(px(w * k), px(h * k))))
    }

    /// What of theirs is under a point of the drawing.
    pub(super) fn object_at(&self, geo: &Geo, p: Point<Pixels>) -> Option<Hit> {
        self.data.book()?;
        let near = px(HAND / 2. + 3.);
        // An object is drawn in each part of the grid, cut to it: what is
        // under the pointer is what its own part shows there.
        // It comes here as the pane in hand has it.
        let (x, y) = ((f32::from(p.x) - geo.num_w) as f64, (f32::from(p.y) - geo.head_h) as f64);
        let part = if self.parted() { self.at.get() } else { (self.place_under(geo, true, x).1, self.place_under(geo, false, y).1) };
        if let Some((o, b)) = self.object.and_then(|o| Some((o, self.object_in(geo, o, part)?))) {
            // The hands are turned with it.
            let p = super::art::about(p, b.center(), -self.turn_of(o).angle);
            if self.turns(o) && self.cutting != Some(o) {
                let at = point(b.center().x, b.top() - px(TURN));
                if (p.x - at.x).abs() <= near && (p.y - at.y).abs() <= near {
                    return Some(Hit::Hand(TURNS));
                }
            }
            for (i, (fx, fy)) in hands(self.is_line(o)).iter().enumerate() {
                let at = point(b.left() + b.size.width * *fx, b.top() + b.size.height * *fy);
                if (p.x - at.x).abs() <= near && (p.y - at.y).abs() <= near {
                    return Some(Hit::Hand(i as u8));
                }
            }
        }
        let under = |o: &Object| {
            let Some(b) = self.object_in(geo, *o, part) else { return false };
            let place = self.turn_of(*o);
            let p = super::art::about(p, b.center(), -place.angle);
            if !self.is_line(*o) {
                return b.contains(&p);
            }
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let (mut x, mut y) = (f32::from(p.x - b.left()), f32::from(p.y - b.top()));
            if place.flip_h {
                x = w - x;
            }
            if place.flip_v {
                y = h - y;
            }
            let along = ((x * w + y * h) / (w * w + h * h).max(1.)).clamp(0., 1.);
            (x - w * along).hypot(y - h * along) <= 6.
        };
        // A form control is worked by a press, and chosen by a right one or with ⌘: there a group box gives way to what stands in it.
        let kind = |o: &Object| self.control_of(*o).map(|c| c.kind);
        let found: Vec<Object> = self.seen_objects().into_iter().rev().filter(under).collect();
        let chosen = |o: &Object| self.chosen_objects().contains(&self.whole_of(*o));
        if self.controls.reach {
            let boxed = |o: &&Object| kind(o) == Some(ControlKind::Group);
            return found.iter().find(|o| !boxed(o)).or_else(|| found.first()).map(|o| Hit::Object(self.whole_of(*o)));
        }
        for o in &found {
            match kind(o) {
                Some(kind) if !chosen(o) => {
                    if let Some((id, knob)) = self.control_at(p + self.frame.get().origin).filter(|k| k.0 == o.id) {
                        return Some(Hit::Knob(id, knob));
                    }
                    // Words and a frame are nothing to press: it is for what is under them.
                    if !matches!(kind, ControlKind::Label | ControlKind::Group) {
                        return Some(Hit::None);
                    }
                }
                _ => return Some(Hit::Object(self.whole_of(*o))),
            }
        }
        None
    }

    /// The one of a group under a point of the window, for what is done to it alone.
    pub(super) fn part_at(&self, whole: Object, p: Point<Pixels>) -> Option<Object> {
        let geo = self.geo();
        let q = p - self.frame.get().origin;
        let parts = self.parts_of(whole);
        let under = |o: &&Object| self.object_box(&geo, **o).is_some_and(|b| b.contains(&q));
        let boxed = |o: &&Object| self.control_of(**o).is_some_and(|c| c.kind == ControlKind::Group);
        parts.iter().rev().filter(|o| !boxed(o)).find(under).or_else(|| parts.iter().rev().find(under)).copied()
    }

    pub(super) fn hand_cursor(&self, hand: u8) -> Cursor {
        let line = self.object.is_some_and(|o| self.is_line(o));
        if hand == TURNS {
            return Cursor::Grab;
        }
        match hands(line).get(hand as usize) {
            Some((x, _)) if *x == 0.5 => Cursor::Height,
            Some((_, y)) if *y == 0.5 => Cursor::Width,
            Some((x, y)) if x == y => Cursor::CornerDown,
            _ => Cursor::CornerUp,
        }
    }

    pub(super) fn choose_object(&mut self, o: Option<Object>, cx: &mut Context<Self>) {
        if self.object != o || !self.also.is_empty() {
            self.object = o;
            self.also.clear();
            self.cutting = self.cutting.filter(|c| Some(*c) == o);
            self.follow();
            cx.notify();
        }
    }

    /// Dragged: carried, or made larger by a hand. A picture keeps its
    /// shape by a corner, and with Shift does not; the others the other
    /// way round.
    pub(super) fn carry(&mut self, o: Object, was: Place4, by: (f32, f32), hand: Option<u8>, shift: bool, cx: &mut Context<Self>) {
        let line = self.is_line(o);
        let angle = self.turn_of(o).angle;
        let middle = (was[0] + was[2] / 2., was[1] + was[3] / 2.);
        if hand == Some(TURNS) {
            // From where the hand stood over its middle to where the pointer is.
            let (sin, cos) = self.turn_from.to_radians().sin_cos();
            let far = was[3] / 2. + TURN;
            let (x, y) = (by.0 + far * sin, by.1 - far * cos);
            let mut now = x.atan2(-y).to_degrees().rem_euclid(360.).round();
            if shift {
                now = (now / 15.).round() * 15. % 360.;
            }
            self.turning = Some((o, now));
            return cx.notify();
        }
        let place = match hand.and_then(|h| hands(line).get(h as usize)) {
            Some(at) => {
                // Along its own sides, with the corner across from the hand left where it is.
                let (sin, cos) = angle.to_radians().sin_cos();
                let own = (by.0 * cos + by.1 * sin, -by.0 * sin + by.1 * cos);
                let [x, y, w, h] = resized(was, *at, own, if line { 0. } else { 8. }, shift != (o.what == What::Image && self.cutting != Some(o)));
                let (dx, dy) = (x + w / 2. - middle.0, y + h / 2. - middle.1);
                let c = (middle.0 + dx * cos - dy * sin, middle.1 + dx * sin + dy * cos);
                [c.0 - w / 2., c.1 - h / 2., w, h]
            }
            None => [(was[0] + by.0).max(0.), (was[1] + by.1).max(0.), was[2], was[3]],
        };
        self.carried = Some((o, place));
        cx.notify();
    }

    /// Let go where it was carried.
    pub(super) fn put_down(&mut self, cx: &mut Context<Self>) {
        if let Some((o, angle)) = self.turning.take() {
            return self.set_turn(|p| p.angle = angle, Some(o), cx);
        }
        let Some((o, place)) = self.carried.take() else { return };
        if self.cutting == Some(o) {
            return self.cut_to(o, place, cx);
        }
        let geo = self.geo();
        let was = self.stands(&geo, o);
        let others: Vec<Object> = self.also.clone();
        let mark = self.data.book().map(|b| b.mark());
        self.set_place(o, place, cx);
        // Those chosen with it go as far as it went.
        if let Some(was) = was.filter(|w| !others.is_empty() && (w[2] - place[2]).abs() < 0.1 && (w[3] - place[3]).abs() < 0.1) {
            for o in others {
                if let Some([x, y, w, h]) = self.stands(&geo, o) {
                    self.set_place(o, [x + place[0] - was[0], y + place[1] - was[1], w, h], cx);
                }
            }
            if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                b.gather(mark);
            }
        }
    }

    pub(super) fn set_place(&mut self, o: Object, [x, y, w, h]: Place4, cx: &mut Context<Self>) {
        let (x, y) = (x.max(0.), y.max(0.));
        let geo = self.geo();
        if o.what == What::Tie {
            let Some(was) = self.stands(&geo, o) else { return };
            let mark = self.data.book().map(|b| b.mark());
            let to: Vec<_> = self.parts_of(o).into_iter().filter_map(|p| Some((p, within(self.stands(&geo, p)?, was, [x, y, w, h])))).collect();
            to.into_iter().for_each(|(p, place)| self.set_place(p, place, cx));
            if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                b.gather(mark);
            }
            return;
        }
        let moves = o.what == What::Control || self.ink_object(o) || self.data.book().and_then(|b| o.anchor(b.wb(), b.ix())).is_none_or(|a| a.mode == AnchorMode::MoveAndSize);
        let sized = self.stands(&geo, o).is_some_and(|[.., was_w, was_h]| (was_w - w).abs() > 0.5 || (was_h - h).abs() > 0.5);
        let mark = self.data.book().map(|b| b.mark());
        self.run("object.move", o.with(self.anchor_said([x, y, w, h], moves)), cx);
        if sized && self.thing_of(o).is_some() {
            self.refit(o, cx);
            if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                b.gather(mark);
            }
        }
    }

    /// A key while one is chosen. Whether it was for it.
    pub(super) fn object_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(o) = self.object else { return false };
        let m = k.modifiers;
        match k.key.as_str() {
            "escape" => self.choose_object(None, cx),
            "backspace" | "delete" => self.object_act("out", window, cx),
            "up" | "down" | "left" | "right" if !m.secondary(cx) && !m.control => {
                let by = if m.shift { 10. } else { 1. };
                let geo = self.geo();
                let (dx, dy) = match k.key.as_str() {
                    "up" => (0., -by),
                    "down" => (0., by),
                    "left" => (-by, 0.),
                    _ => (by, 0.),
                };
                // Those chosen with it go along, one step together.
                let all: Vec<(Object, Place4)> = self.chosen_objects().into_iter().filter_map(|o| Some((o, self.place_of(&geo, o)?))).collect();
                let mark = self.data.book().map(|b| b.mark());
                for (o, [x, y, w, h]) in all {
                    self.set_place(o, [x + dx, y + dy, w, h], cx);
                }
                if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                    b.gather(mark);
                }
            }
            "enter" if !m.modified() && self.thing_of(o).is_some() => {
                self.equation_open(window, cx);
            }
            // One with no words is set.
            "enter" if !m.modified() && self.control_of(o).is_some_and(|c| !super::forms::has_words(c.kind)) => self.control_act("format", "sheet-control-format", window, cx),
            "enter" if !m.modified() => self.write_in(o, window, cx),
            "d" if m.secondary(cx) && !m.shift => self.object_act("twice", window, cx),
            "c" if m.secondary(cx) && !m.shift => self.object_act("copy", window, cx),
            "x" if m.secondary(cx) && !m.shift => self.object_act("cut", window, cx),
            // What else is typed is the cell's again.
            _ => {
                if !m.modified() {
                    self.choose_object(None, cx);
                }
                return false;
            }
        }
        true
    }

    /// Something done to the one chosen.
    pub(super) fn object_act(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.object else { return };
        match what {
            "out" if !self.also.is_empty() || o.what == What::Tie => {
                let (known, own): (Vec<Object>, Vec<Object>) = self.chosen_objects().into_iter().flat_map(|o| self.parts_of(o)).partition(|o| !self.is_drawn(*o));
                let mark = self.data.book().map(|b| b.mark());
                own.into_iter().for_each(|o| self.object_gone(o, "Delete", cx));
                let all: Vec<_> = known.into_iter().map(|o| if o.what == What::Slicer { ("slicer.delete", json!({"slicer": o.id})) } else { ("object.delete", o.with(json!({}))) }).collect();
                self.run_all(all, cx);
                if let Some((b, mark)) = self.data.book_mut().zip(mark) {
                    b.gather(mark);
                }
                self.choose_object(None, cx);
            }
            "out" if self.is_drawn(o) => self.object_gone(o, "Delete", cx),
            "out" => {
                if o.what == What::Slicer {
                    self.run("slicer.delete", json!({"slicer": o.id}), cx);
                } else {
                    self.run("object.delete", o.with(json!({})), cx);
                }
                self.choose_object(None, cx);
            }
            "copy" | "cut" => {
                static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                let Some(taken) = self.take_all() else { return };
                let n = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + ((std::process::id() as u64) << 32);
                let of = cx.entity_id();
                cx.set_global(Held { n, of, what: taken });
                cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(self.shape_of(o).map(|s| s.text.clone()).unwrap_or_default(), format!("{COPIED}:{n}")));
                if what == "cut" {
                    self.object_act("out", window, cx);
                }
            }
            "twice" => {
                if let Some(taken) = self.take_all() {
                    self.put_down_again(taken, cx);
                }
            }
            "write" => self.write_in(self.controls.within.filter(|w| self.whole_of(*w) == o).unwrap_or(o), window, cx),
            _ => {}
        }
    }

    /// Those chosen, to be put down again.
    fn take_all(&self) -> Option<Taken> {
        let mut all: Vec<Taken> = self.all_objects().into_iter().filter(|o| self.chosen_objects().contains(o)).filter_map(|o| self.take_up(o)).collect();
        if all.len() > 1 { Some(Taken::Many(all)) } else { all.pop() }
    }

    fn take_up(&self, o: Object) -> Option<Taken> {
        if o.what == What::Tie {
            return Some(Taken::Tie(self.parts_of(o).into_iter().filter_map(|o| self.take_up(o)).collect()));
        }
        if let Some((leaf, id)) = self.thing_taken(o) {
            return Some(Taken::Thing(Box::new(leaf), id));
        }
        let s = self.data.book()?.sheet();
        match o.what {
            What::Chart => s.charts.iter().find(|x| x.id == o.id).map(|x| Taken::Chart(Box::new(x.clone()))),
            What::Image => s.images.iter().find(|x| x.id == o.id).map(|x| Taken::Image(Box::new(x.clone()))),
            What::Shape => s.shapes.iter().find(|x| x.id == o.id).map(|x| Taken::Shape(Box::new(x.clone()))),
            What::Control => s.controls.iter().find(|x| x.id == o.id).map(|x| Taken::Control(Box::new(x.clone()))),
            // One column has one filter: another slicer of it is made by its tool.
            What::Slicer | What::Tie => None,
        }
    }

    /// The object copied last, where that is what the clipboard has.
    pub(super) fn put_copied(&mut self, cx: &mut Context<Self>) -> bool {
        let said = cx.read_from_clipboard().and_then(|i| i.metadata()?.strip_prefix(COPIED)?.strip_prefix(':')?.parse::<u64>().ok());
        let Some(held) = cx.try_global::<Held>().filter(|h| Some(h.n) == said) else { return false };
        // A chart's figures are in the workbook it was copied from.
        if held.what.has_chart() && held.of != cx.entity_id() {
            self.say(t("This could not be done."), cx);
            return true;
        }
        let taken = held.what.clone();
        self.put_down_again(taken, cx);
        true
    }

    /// Another of each, one step, and those are the ones chosen.
    fn put_down_again(&mut self, taken: Taken, cx: &mut Context<Self>) {
        let mark = self.data.book().map(|b| b.mark());
        let mut new = vec![];
        let all = if let Taken::Many(all) = taken { all } else { vec![taken] };
        for one in all {
            let (tied, parts) = if let Taken::Tie(parts) = one { (true, parts) } else { (false, vec![one]) };
            let mut made = vec![];
            for part in parts {
                self.choose_object(None, cx);
                self.put_again(part, cx);
                made.extend(self.object);
            }
            if tied && made.len() > 1 {
                made = self.tie_up(&made, cx).into_iter().collect();
            }
            new.extend(made);
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
        if let Some((first, others)) = new.split_first() {
            self.choose_object(Some(*first), cx);
            self.also = others.to_vec();
        }
        cx.notify();
    }

    /// Another of it, a little down and to the right of the first.
    fn put_again(&mut self, taken: Taken, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        if b.sheet().is_protected() {
            return self.say(t("This sheet is protected."), cx);
        }
        if let Taken::Thing(leaf, id) = &taken {
            return self.thing_again(leaf, *id, cx);
        }
        let (id, ix) = (b.wb().next_object_id(), b.ix());
        let what = match &taken {
            Taken::Chart(_) => What::Chart,
            Taken::Image(_) => What::Image,
            Taken::Control(_) => What::Control,
            Taken::Shape(_) | Taken::Thing(..) | Taken::Many(_) | Taken::Tie(_) => What::Shape,
        };
        fn off(a: &mut Anchor) {
            a.dx += 12.;
            a.dy += 12.;
        }
        b.change("Duplicate", |wb| {
            let Some(s) = wb.sheets.get_mut(ix).map(Arc::make_mut) else { return false };
            match taken {
                Taken::Chart(mut x) => {
                    x.id = id;
                    off(&mut x.anchor);
                    s.charts.push(*x);
                }
                Taken::Image(mut x) => {
                    x.id = id;
                    off(&mut x.anchor);
                    s.images.push(*x);
                }
                Taken::Shape(mut x) => {
                    x.id = id;
                    off(&mut x.anchor);
                    s.shapes.push(*x);
                }
                Taken::Control(x) => gridcraft_engine::cmd::controls::again(s, *x, id),
                Taken::Thing(..) | Taken::Many(_) | Taken::Tie(_) => return false,
            }
            true
        });
        self.after(cx);
        self.choose_object(Some(Object { what, id }), cx);
    }

    /// A shape changed in a way the engine has no command for.
    pub(super) fn reshape(&mut self, o: Object, how: impl FnOnce(&mut Shape) -> bool, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        if b.sheet().is_protected() {
            return self.say(t("This sheet is protected."), cx);
        }
        let ix = b.ix();
        b.change("Shape", |wb| wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.shapes.iter_mut().find(|x| x.id == o.id)).is_some_and(how));
        self.after(cx);
    }

    // -- the words in a shape

    pub(super) fn write_in(&mut self, o: Object, window: &mut Window, cx: &mut Context<Self>) {
        let shape = self.shape_of(o).filter(|s| !matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Icon | ShapeKind::Ink)).map(|s| s.text.clone());
        let Some(words) = shape.or_else(|| self.control_of(o).filter(|c| super::forms::has_words(c.kind)).map(|c| c.words.clone())) else { return };
        let done: crate::naming::Done<Self> = |this, over, window, cx| this.words_done(over != crate::naming::Over::Left, window, cx);
        self.inside = Some(crate::naming::Written::lines(o, &words.replace('\r', ""), true, done, window, cx));
        cx.notify();
    }

    /// The words written are the shape's. With `back` the keyboard is the
    /// grid's again.
    pub(super) fn words_done(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.inside.is_some() && back {
            window.focus(&self.focus_handle(cx), cx);
        }
        self.keep_words(cx);
    }

    /// What was being written in a shape is its own.
    pub(super) fn keep_words(&mut self, cx: &mut Context<Self>) {
        let Some(written) = self.inside.take() else { return };
        let (o, words) = (written.of, written.typed(cx));
        if self.control_of(o).is_some_and(|c| c.words != words) {
            self.run("control.format", json!({"id": o.id, "words": words}), cx);
        }
        if self.shape_of(o).is_some_and(|s| s.text.replace('\r', "") != words) {
            self.reshape(
                o,
                |s| {
                    s.text = words;
                    true
                },
                cx,
            );
        }
        cx.notify();
    }

    /// What takes the presses and the keys while the words of a shape are written: they are painted by it (`paint_shape`, `paint_control`).
    pub(super) fn render_inside(&self, geo: &Geo, cx: &mut Context<Self>) -> Option<AnyElement> {
        let written = self.inside.as_ref()?;
        let b = self.object_box(geo, written.of)?;
        let words = match self.control_of(written.of) {
            Some(c) => super::controls::letters(c),
            None => self.shape_of(written.of)?.format.font_size.unwrap_or(11.),
        } * geo.k as f32;
        let done: crate::naming::Done<Self> = |this, over, window, cx| this.words_done(over != crate::naming::Over::Left, window, cx);
        Some(written.layer(b, px(words), px(words * 1.25), done, cx))
    }

    // -- a chart's titles

    /// The chart as it is drawn, and which part of it is the title being written, with what is seen of it.
    fn chart_drawn(&self, b: &data::BookData, chart: &Chart, (wide, tall): (f32, f32), family: &SharedString, window: &Window, cx: &App) -> (Rc<[gridcraft_chart::Prim]>, Option<(usize, crate::naming::Shown)>) {
        struct Set<'a>(&'a Window, SharedString);
        impl gridcraft_chart::Measure for Set<'_> {
            fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
                let mut f = font(self.1.clone());
                f.weight = if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let run = TextRun { len: text.len(), font: f, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                self.0.text_system().shape_line(text.to_string().replace('\n', " ").into(), px(size), &[run], None).width().into()
            }
        }
        let set = Set(window, family.clone());
        if let Some(w) = self.titled.as_ref().filter(|w| w.of.0 == Object { what: What::Chart, id: chart.id }) {
            let data = gridcraft_chart::resolve(b.wb(), b.ix(), chart);
            if let Some((prims, n, shown)) = crate::naming::chart::written(chart, &data, (wide, tall), &set, w.of.1, w, cx) {
                return (prims.into(), Some((n, shown)));
            }
        }
        let of = ChartOf { data: self.data.key(), size: (wide.to_bits(), tall.to_bits()), family: family.clone(), faces: crate::office_faces::arrivals(), eye: self.chart_turned(chart.id) };
        let mut kept = self.charted.borrow_mut();
        if let Some(had) = kept.get(&chart.id).filter(|c| c.of == of) {
            return (had.prims.clone(), None);
        }
        let prims: Rc<[gridcraft_chart::Prim]> = gridcraft_chart::render(chart, &gridcraft_chart::resolve(b.wb(), b.ix(), chart), wide, tall, &set).into();
        kept.insert(chart.id, Charted { of, prims: prims.clone(), laid: None, seen: true });
        (prims, None)
    }

    /// The workbook's own face, which a chart's words are in, as Excel's are.
    fn chart_face(&self, b: &data::BookData, theme: &gpui_component::Theme, window: &Window) -> SharedString {
        crate::office_faces::family(&SharedString::from(b.wb().theme.minor_font.clone()), window).unwrap_or_else(|| theme.font_family.clone())
    }

    /// Where a chart's titles are, in the window.
    fn titles_of(&self, o: Object, window: &Window, cx: &App) -> Vec<(Title, Bounds<Pixels>)> {
        let (Some(b), Some(chart)) = (self.data.book(), self.chart_of(o)) else { return Vec::new() };
        let geo = self.geo();
        let Some(place) = self.object_box(&geo, o) else { return Vec::new() };
        let (k, corner) = (geo.k as f32, self.frame.get().origin + place.origin);
        let family = self.chart_face(b, cx.theme(), window);
        let data = gridcraft_chart::resolve(b.wb(), b.ix(), chart);
        let (prims, over) = self.chart_drawn(b, chart, (f32::from(place.size.width) / k, f32::from(place.size.height) / k), &family, window, cx);
        TITLES
            .into_iter()
            .filter_map(|title| {
                let written = self.titled.as_ref().is_some_and(|w| w.of == (o, title));
                let n = over.as_ref().filter(|_| written).map(|(n, _)| *n).or_else(|| crate::naming::chart::find(&prims, title, &title.words(chart, &data)))?;
                let gridcraft_chart::Prim::Text { x, y, text, size: s, .. } = &prims[n] else { return None };
                let run = TextRun { len: text.len(), font: font(family.clone()), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                // No narrower than a hand can press, and as long as there is room for while it is written.
                let long = f32::from(window.text_system().shape_line(text.clone().into(), px(*s), &[run], None).width()).max(24.) + 8.;
                let (long, tall) = (if written { long + 60. } else { long }, s * 1.6);
                let [left, top, w, h] = match title {
                    Title::Chart => [x - long / 2., y - s * 0.2, long, tall],
                    Title::Across => [x - long / 2., y - s * 1.4, long, tall],
                    Title::Up => [x - s * 0.2, y - long / 2., tall, long],
                };
                Some((title, Bounds::new(corner + point(px(left * k), px(top * k)), size(px(w * k), px(h * k)))))
            })
            .collect()
    }

    pub(super) fn title_at(&self, o: Object, at: Point<Pixels>, window: &Window, cx: &App) -> Option<Title> {
        self.titles_of(o, window, cx).into_iter().find(|(_, b)| b.contains(&at)).map(|(title, _)| title)
    }

    /// One of a chart's titles written over where it is, and made where there is none.
    pub(super) fn write_title(&mut self, o: Object, title: Title, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(b), Some(chart)) = (self.data.book(), self.chart_of(o)) else { return };
        if b.sheet().is_protected() {
            return self.say(t("This sheet is protected."), cx);
        }
        let now = title.words(chart, &gridcraft_chart::resolve(b.wb(), b.ix(), chart));
        let words = if now.is_empty() { t(if title == Title::Chart { "Chart Title" } else { "Axis Title" }).to_string() } else { now };
        self.titled = Some(crate::naming::Written::line((o, title), &words, Self::title_done, window, cx));
        cx.notify();
    }

    fn title_done(&mut self, over: crate::naming::Over, window: &mut Window, cx: &mut Context<Self>) {
        if over != crate::naming::Over::Undone {
            self.keep_title(cx);
        }
        if self.titled.take().is_some() && over != crate::naming::Over::Left {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Whether a title being written says something else than the chart does.
    pub(super) fn title_new(&self, cx: &App) -> bool {
        let Some((w, b)) = self.titled.as_ref().zip(self.data.book()) else { return false };
        self.chart_of(w.of.0).is_some_and(|c| w.of.1.words(c, &gridcraft_chart::resolve(b.wb(), b.ix(), c)) != w.typed(cx).trim())
    }

    /// What is written so far is the chart's, and goes on being written.
    pub(super) fn keep_title(&mut self, cx: &mut Context<Self>) {
        // One with its only row's name for a title keeps it by that until another is written.
        let Some(written) = self.titled.as_ref().filter(|_| self.title_new(cx)) else { return };
        let ((o, title), words) = (written.of, written.typed(cx).trim().to_string());
        if title == Title::Chart {
            return drop(self.run("chart.set", json!({"chart": o.id, "title": words}), cx));
        }
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let ix = b.ix();
        b.change("Axis Titles", |wb| {
            let Some(c) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.charts.iter_mut().find(|c| c.id == o.id)) else { return false };
            *(if title.of_categories(c.kind) { &mut c.x_title } else { &mut c.y_title }) = Some(words).filter(|w| !w.is_empty());
            true
        });
        self.after(cx);
    }

    pub(super) fn render_title(&self, geo: &Geo, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let written = self.titled.as_ref()?;
        let (_, b) = self.titles_of(written.of.0, window, cx).into_iter().find(|(title, _)| *title == written.of.1)?;
        let words = if written.of.1 == Title::Chart { 14. } else { 10. } * geo.k as f32;
        Some(written.layer(Bounds::new(b.origin - self.frame.get().origin, b.size), px(words), px(words * 1.25), Self::title_done, cx))
    }

    pub(super) fn object_menu(&self) -> Vec<Entry> {
        let Some(o) = self.object else { return Vec::new() };
        let one = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(id, icon, t(words));
        if o.what == What::Slicer {
            return vec![row("slicer.clear", json!({"slicer": o.id}), "icons/filter-off.svg", t("Clear Filter")), Entry::Rule, one("object-out", "icons/trash.svg", phrase("Delete"))];
        }
        let mut out = vec![one("object-cut", "icons/scissors.svg", phrase("Cut")), one("object-copy", "icons/copy.svg", phrase("Copy")), one("object-twice", "icons/copy-plus.svg", phrase("Duplicate")), Entry::Rule];
        let written = self.controls.within.filter(|w| self.whole_of(*w) == o).unwrap_or(o);
        if o.what == What::Shape && !self.is_line(o) && !self.is_drawn(o) || self.control_of(written).is_some_and(|c| super::forms::has_words(c.kind)) {
            out.push(one("object-write", "icons/square-letter-a.svg", phrase("Edit Text")));
            out.push(Entry::Rule);
        }
        out.extend([one("arr-top", "icons/bring-front.svg", phrase("Bring to Front")), one("arr-under", "icons/send-back.svg", phrase("Send to Back")), one("arr-up", "icons/arrow-up.svg", phrase("Bring Forward")), one("arr-down", "icons/arrow-down.svg", phrase("Send Backward"))]);
        out.push(Entry::Rule);
        if self.groups() {
            out.extend([one("arr-group", "icons/group.svg", phrase("Group|objects")), Entry::Rule]);
        }
        if self.shape_of(o).is_some_and(|s| !s.format.group.is_empty()) || o.what == What::Tie {
            out.extend([one("arr-apart", "icons/ungroup.svg", phrase("Ungroup")), Entry::Rule]);
        }
        out.push(one("object-out", "icons/trash.svg", phrase("Delete")));
        let own = self.control_rows();
        if !own.is_empty() {
            out.push(Entry::Rule);
            out.extend(own);
        }
        out
    }

    // -- the drawing

    pub(super) fn paint_objects(&self, o: Point<Pixels>, geo: &Geo, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let s = b.sheet();
        let k = geo.k as f32;
        let seen = window.content_mask().bounds;
        let place = |of: Object| {
            let [x, y, w, h] = self.place_of(geo, of).unwrap_or_default();
            Bounds::new(point(o.x + px(x * k), o.y + px(y * k)), size(px(w * k), px(h * k)))
        };
        let ghost = self.drawn_so_far();
        for of in self.seen_objects() {
            let p = place(of);
            let turn = self.turn_of(of);
            if !super::art::round(p, turn.angle).dilate(px(12.)).intersects(&seen) {
                continue;
            }
            if matches!(of.what, What::Image | What::Shape) && self.paint_thing(of, p, k, theme, window, cx) {
                continue;
            }
            match of.what {
                What::Image if self.cutting == Some(of) => {
                    if let Some(image) = s.images.iter().find(|x| x.id == of.id) {
                        // All of it pale, and what is left of it over that.
                        let mut image = image.clone();
                        image.look.crop = self.cut_look(of).unwrap_or(image.look.crop);
                        let [l, t, r, b_] = image.look.crop;
                        let (w, h) = (p.size.width / (1. - l - r).max(0.01), p.size.height / (1. - t - b_).max(0.01));
                        let (l, t) = (if turn.flip_h { r } else { l }, if turn.flip_v { b_ } else { t });
                        let middle = point(p.left() - w * l + w / 2., p.top() - h * t + h / 2.);
                        let whole = Bounds::centered_at(super::art::about(middle, p.center(), turn.angle), size(w, h));
                        let mut pale = image.clone();
                        (pale.look.crop, pale.look.clear, pale.look.line) = ([0.; 4], 70, None);
                        self.paint_picture(&pale, image.id | 0x4000_0000, turn, whole, k, &b.wb().theme, window, cx);
                        self.paint_picture(&image, image.id, turn, p, k, &b.wb().theme, window, cx);
                    }
                }
                What::Image => {
                    if let Some(image) = s.images.iter().find(|x| x.id == of.id) {
                        self.paint_picture(image, image.id, turn, p, k, &b.wb().theme, window, cx);
                    }
                }
                What::Chart => {
                    if let Some(chart) = s.charts.iter().find(|x| x.id == of.id).map(|c| self.chart_seen(c)) {
                        window.paint_quad(fill(p, theme.background).corner_radii(px(6.)).border_widths(px(1.)).border_color(theme.border));
                        self.paint_chart(b, &chart, p, k, theme, window, cx);
                    }
                }
                What::Shape => {
                    if let Some(shape) = s.shapes.iter().find(|x| x.id == of.id) {
                        self.paint_shape(shape, turn, p, k, &b.wb().theme, self.inside.as_ref().filter(|w| w.of == of), theme, window, cx);
                    }
                }
                What::Slicer => {
                    if let Some(slicer) = s.slicers.iter().find(|x| x.id == of.id) {
                        self.paint_slicer(slicer, p, k, theme, window, cx);
                    }
                }
                What::Control => {
                    if let Some(c) = self.control_of(of) {
                        self.paint_control(c, p, k, theme, window, cx);
                    }
                }
                What::Tie => {}
            }
        }
        if let Some((c, [x, y, w, h])) = ghost {
            self.paint_control(&c, Bounds::new(point(o.x + px(x * k), o.y + px(y * k)), size(px(w * k), px(h * k))), k, theme, window, cx);
        }
        let frame = |p: Bounds<Pixels>, angle: f32, window: &mut Window| {
            let corners = [p.origin, p.top_right(), p.bottom_right(), p.bottom_left()].map(|q| super::art::about(q, p.center(), angle));
            let mut path = PathBuilder::stroke(px(1.));
            path.move_to(corners[0]);
            corners[1..].iter().for_each(|q| path.line_to(*q));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, theme.primary);
            }
        };
        for of in self.also.iter().filter(|of| self.stands(geo, **of).is_some()) {
            frame(place(*of), self.turn_of(*of).angle, window);
        }
        if let Some(of) = self.object.filter(|of| self.stands(geo, *of).is_some()) {
            let p = place(of);
            let line = self.is_line(of);
            let turn = self.turn_of(of);
            let at = |x: f32, y: f32| super::art::about(point(p.left() + p.size.width * x, p.top() + p.size.height * y), p.center(), turn.angle);
            if !line {
                frame(p, turn.angle, window);
            }
            let hand = |at: Point<Pixels>, square: bool, window: &mut Window| window.paint_quad(fill(Bounds::centered_at(at, size(px(HAND), px(HAND))), if square { theme.foreground } else { theme.background }).corner_radii(px(if square { 1. } else { HAND / 2. })).border_widths(px(1.5)).border_color(if square { theme.background } else { theme.primary }));
            let cutting = self.cutting == Some(of);
            if self.turns(of) && !cutting && self.also.is_empty() {
                let top = super::art::about(point(p.center().x, p.top() - px(TURN)), p.center(), turn.angle);
                let mut path = PathBuilder::stroke(px(1.));
                path.move_to(at(0.5, 0.));
                path.line_to(top);
                if let Ok(path) = path.build() {
                    window.paint_path(path, theme.primary);
                }
                hand(top, false, window);
            }
            for (fx, fy) in hands(line) {
                let (fx, fy) = if line { (if turn.flip_h { 1. - fx } else { *fx }, if turn.flip_v { 1. - fy } else { *fy }) } else { (*fx, *fy) };
                hand(at(fx, fy), cutting, window);
            }
        }
    }

    pub(super) fn choose_beside(&mut self, o: Object, cx: &mut Context<Self>) {
        if self.object == Some(o) {
            self.object = if self.also.is_empty() { None } else { Some(self.also.remove(0)) };
        } else if let Some(i) = self.also.iter().position(|x| *x == o) {
            self.also.remove(i);
        } else {
            self.also.push(o);
        }
        self.cutting = None;
        self.follow();
        cx.notify();
    }

    /// Whether those chosen can be one group: pictures and shapes, and no thing of the parts, which the file has in its own way.
    pub(super) fn groups(&self) -> bool {
        let all = self.chosen_objects();
        all.len() > 1 && all.iter().all(|o| matches!(o.what, What::Image | What::Shape | What::Control | What::Tie) && !self.is_drawn(*o))
    }

    /// The object chosen with those chosen beside it.
    pub(super) fn chosen_objects(&self) -> Vec<Object> {
        self.object.into_iter().chain(self.also.iter().copied()).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_picture(&self, image: &gridcraft_model::Image, key: u32, turn: gridcraft_model::Turned, p: Bounds<Pixels>, k: f32, book: &gridcraft_model::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let look = gridcraft_model::PictureLook { place: turn, ..image.look.clone() };
        let frame = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
        let shot = if super::art::plain(&look) {
            self.shot(key, 0, || decoded(&image.data), window, cx)
        } else {
            self.shot(key, super::art::mark(&look, &image.data, frame), || super::art::made(&image.data, &look, book, frame).map(shown), window, cx)
        };
        let whole = if turn.angle == 0. { p } else { super::art::round(p, turn.angle).dilate(px(super::art::MARGIN * k)) };
        if let Some(shot) = shot {
            let _ = window.paint_image(whole, whole, Corners::default(), shot, 0, false);
        }
        if let Some((c, w)) = look.line.and_then(|(c, w)| Some((super::art::ink(&c, book)?, w))) {
            let corners = [p.origin, p.top_right(), p.bottom_right(), p.bottom_left()].map(|q| super::art::about(q, p.center(), turn.angle));
            let mut path = PathBuilder::stroke(px((w * k).max(0.75)));
            path.move_to(corners[0]);
            corners[1..].iter().for_each(|q| path.line_to(*q));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, c);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_shape(&self, shape: &Shape, turn: gridcraft_model::Turned, p: Bounds<Pixels>, k: f32, book: &gridcraft_model::Theme, written: Option<&crate::naming::Written<Object>>, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        if !shape.format.group.is_empty() {
            let whole = Shape { format: gridcraft_model::ShapeFormat { place: turn, ..shape.format.clone() }, ..shape.clone() };
            for (n, (p, turn, what)) in super::art::members(&whole, p).enumerate() {
                match what {
                    // A picture in a group is kept under a number of its own.
                    gridcraft_model::Member::Picture(i) => self.paint_picture(i, (shape.id << 12) ^ (n as u32 + 1) ^ 0x8000_0000, turn, p, k, book, window, cx),
                    gridcraft_model::Member::Shape(s) => self.paint_shape(s, turn, p, k, book, None, theme, window, cx),
                }
            }
            return;
        }
        let color = |c: &Color| c.resolve(book).map(rgb);
        let ground = color(&shape.fill);
        let line = color(&shape.line).filter(|_| !shape.format.no_line);
        let pen = shape.format.line_width.map_or(k.max(1.), |w| (w * k).max(0.75));
        let wide = px(pen);
        let dashed: Option<Vec<Pixels>> = super::art::dashes(shape.format.dash.as_deref()).map(|d| d.iter().map(|x| px(x * pen)).collect());
        let draw = |pts: &[Point<Pixels>], closed: bool, stroke: Option<Pixels>, ink: Hsla, window: &mut Window| {
            let Some(first) = pts.first() else { return };
            let mut path = stroke.map_or_else(PathBuilder::fill, PathBuilder::stroke);
            path.move_to(*first);
            pts[1..].iter().for_each(|q| path.line_to(*q));
            if closed {
                path.close();
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        };
        let lines = matches!(shape.kind, ShapeKind::Line | ShapeKind::Arrow) && !matches!(shape.format.geom.as_deref(), Some("rightArrow"));
        match shape.kind {
            ShapeKind::Rectangle | ShapeKind::TextBox if turn == Default::default() && shape.format.geom.is_none() && dashed.is_none() => {
                let mut q = fill(p, ground.unwrap_or(gpui::transparent_black()));
                if let Some(l) = line {
                    q = q.border_widths(wide).border_color(l);
                }
                window.paint_quad(q);
            }
            ShapeKind::Line | ShapeKind::Arrow if lines => {
                let ink = readable(line.or(ground).unwrap_or(theme.foreground), theme.background);
                let mut ends = [p.origin, p.bottom_right()];
                for q in &mut ends {
                    if turn.flip_h {
                        q.x = p.left() + p.right() - q.x;
                    }
                    if turn.flip_v {
                        q.y = p.top() + p.bottom() - q.y;
                    }
                    *q = super::art::about(*q, p.center(), turn.angle);
                }
                let [from, to] = ends;
                let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
                let long = dx.hypot(dy).max(1.);
                let (ux, uy) = (dx / long, dy / long);
                let head = if shape.kind == ShapeKind::Arrow { (8. * k).max(pen * 4.).min(long) } else { 0. };
                let neck = point(to.x - px(ux * head), to.y - px(uy * head));
                let pen = shape.format.line_width.map_or(px((1.5 * k).max(1.)), |_| wide);
                match &dashed {
                    Some(d) => {
                        let mut path = PathBuilder::stroke(pen).dash_array(d);
                        path.move_to(from);
                        path.line_to(neck);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, ink);
                        }
                    }
                    None => draw(&[from, neck], false, Some(pen), ink, window),
                }
                if head > 0. {
                    let half = head * 0.45;
                    draw(&[to, point(neck.x - px(uy * half), neck.y + px(ux * half)), point(neck.x + px(uy * half), neck.y - px(ux * half))], true, None, ink, window);
                }
            }
            ShapeKind::Ink => {
                let ink = readable(line.unwrap_or(theme.foreground), theme.background);
                let pts: Vec<_> = gridcraft_engine::cmd::draw::ink_points(shape).iter().map(|[x, y]| point(p.left() + p.size.width * (x / shape.anchor.width.max(1.)), p.top() + p.size.height * (y / shape.anchor.height.max(1.)))).collect();
                draw(&pts, false, Some(px((gridcraft_engine::cmd::draw::ink_width(shape) * k).max(1.))), ink, window);
            }
            // The engine's own pictures, which only its program puts in.
            ShapeKind::Icon => return,
            _ => {
                let name = super::art::outline_of(shape);
                for part in super::art::parts(name, &shape.format.adjust, turn, p, k) {
                    if let Some((g, by)) = ground.zip(part.fill) {
                        let mut path = PathBuilder::fill();
                        for (pts, _) in &part.runs {
                            path.move_to(pts[0]);
                            pts[1..].iter().for_each(|q| path.line_to(*q));
                            path.close();
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, if by == 0. { g } else { super::art::toward(g, by) });
                        }
                    }
                    if let Some(l) = line.filter(|_| part.stroke) {
                        for (pts, shut) in &part.runs {
                            let mut path = PathBuilder::stroke(wide);
                            if let Some(d) = &dashed {
                                path = path.dash_array(d);
                            }
                            path.move_to(pts[0]);
                            pts[1..].iter().for_each(|q| path.line_to(*q));
                            if *shut {
                                path.close();
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, l);
                            }
                        }
                    }
                }
            }
        }
        // Words being written are painted as those that are read, and the caret among them.
        let text = written.map_or_else(|| shape.text.replace('\r', ""), |w| w.typed(cx));
        if (written.is_none() && text.is_empty()) || lines || shape.kind == ShapeKind::Ink {
            return;
        }
        if let Some(written) = written {
            written.anew();
        }
        let (f, boxed) = (&shape.format, shape.kind == ShapeKind::TextBox);
        let words = px(f.font_size.unwrap_or(11.) * k);
        let family = Some(SharedString::from(f.font.clone().unwrap_or_else(|| book.minor_font.clone()))).and_then(|f| crate::office_faces::family(&f, window));
        let mut face = font(family.unwrap_or_else(|| theme.font_family.clone()));
        face.weight = if f.bold { FontWeight::BOLD } else { FontWeight::NORMAL };
        face.style = if f.italic { FontStyle::Italic } else { FontStyle::Normal };
        let under = ground.unwrap_or(theme.background);
        let ink = match f.text_color.as_ref().and_then(color) {
            Some(own) => readable(own, under),
            None if ground.is_none() => theme.foreground,
            None if boxed => if light(under) > 0.5 { gpui::black() } else { gpui::white() },
            None => gpui::white(),
        };
        let middle = p.center();
        // Where the outline has its words.
        let p = shape.format.geom.as_deref().and_then(|name| deckcraft_engine::geom::preset::build(name, (f32::from(p.size.width) / k) as f64, (f32::from(p.size.height) / k) as f64, &shape.format.adjust)).map_or(p, |g| {
            let r = g.text_rect;
            Bounds::new(p.origin + point(px(r.x0 as f32 * k), px(r.y0 as f32 * k)), size(px((r.x1 - r.x0) as f32 * k), px((r.y1 - r.y0) as f32 * k)))
        });
        if turn.angle != 0. {
            return self.paint_turned_words(shape, &text, written, turn.angle, (p, middle), k, ink, &face.family, window, cx);
        }
        let pad = px(5. * k);
        let room = (p.size.width - pad * 2.).max(px(4.));
        let text = SharedString::from(text);
        let run = TextRun { len: text.len(), font: face, color: ink, background_color: None, underline: None, strikethrough: None };
        let Ok(lines) = window.text_system().shape_text(text.clone(), words, &[run], Some(room), None) else { return };
        let tall = words * 1.25;
        let h: Pixels = lines.iter().map(|l| l.size(tall).height).fold(px(0.), |a, b| a + b);
        let top = match f.anchor.unwrap_or(if boxed { ShapeTextAnchor::Top } else { ShapeTextAnchor::Middle }) {
            ShapeTextAnchor::Top => p.top() + pad,
            ShapeTextAnchor::Middle => p.top() + (p.size.height - h) / 2.,
            ShapeTextAnchor::Bottom => p.bottom() - pad - h,
        };
        let align = match f.align.unwrap_or(if boxed { ShapeTextAlign::Left } else { ShapeTextAlign::Center }) {
            ShapeTextAlign::Left => TextAlign::Left,
            ShapeTextAlign::Center => TextAlign::Center,
            ShapeTextAlign::Right => TextAlign::Right,
        };
        let mut at = point(p.left() + pad, top);
        window.with_content_mask(Some(ContentMask { bounds: p }), |window| {
            let mut from = 0;
            for l in lines {
                let h = l.size(tall).height;
                let _ = l.paint(at, tall, align, Some(Bounds::new(at, size(room, h))), window, cx);
                if let Some(written) = written {
                    rows_of(&l, &text, from, at, room, align, tall, words).into_iter().for_each(|r| written.put(r));
                }
                (from, at.y) = (from + l.len() + 1, at.y + h);
            }
            if let Some(written) = written {
                written.paint(ink, window, cx);
            }
        });
    }

    /// The words of a shape that is turned, a line at a time.
    #[allow(clippy::too_many_arguments)]
    fn paint_turned_words(&self, shape: &Shape, text: &str, written: Option<&crate::naming::Written<Object>>, angle: f32, (p, middle): (Bounds<Pixels>, Point<Pixels>), k: f32, ink: Hsla, family: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let f = &shape.format;
        let size = f.font_size.unwrap_or(11.) * k;
        let set = |text: &str| Turned { text: "", family, size, bold: f.bold, italic: f.italic, ink, turn: angle.to_radians() }.of(text);
        let (pad, room) = (5. * k, f32::from(p.size.width) - 10. * k);
        // Broken at the spaces, as wide as there is room for.
        let mut lines: Vec<String> = vec![];
        for part in text.split('\n') {
            let mut line = String::new();
            for word in part.split_inclusive(' ') {
                let longer = format!("{line}{word}");
                if !line.is_empty() && set(longer.trim_end()) > room {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_string();
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        let boxed = shape.kind == ShapeKind::TextBox;
        let (tall, whole) = (size * 1.25, size * 1.25 * lines.len() as f32);
        let top = match f.anchor.unwrap_or(if boxed { ShapeTextAnchor::Top } else { ShapeTextAnchor::Middle }) {
            ShapeTextAnchor::Top => f32::from(p.top()) + pad,
            ShapeTextAnchor::Middle => f32::from(p.center().y) - whole / 2.,
            ShapeTextAnchor::Bottom => f32::from(p.bottom()) - pad - whole,
        };
        let mut from = 0;
        for (i, whole) in lines.iter().enumerate() {
            let line = whole.trim_end();
            let long = set(line);
            let x = match f.align.unwrap_or(if boxed { ShapeTextAlign::Left } else { ShapeTextAlign::Center }) {
                ShapeTextAlign::Left => f32::from(p.left()) + pad + long / 2.,
                ShapeTextAlign::Center => p.center().x.into(),
                ShapeTextAlign::Right => f32::from(p.right()) - pad - long / 2.,
            };
            let at = super::art::about(point(px(x), px(top + tall * (i as f32 + 0.5))), middle, angle);
            let turned = Turned { text: line, family, size, bold: f.bold, italic: f.italic, ink, turn: angle.to_radians() };
            turned.paint(at, window);
            if let Some(written) = written {
                written.put(crate::naming::Row::new(from, whole, turned.corner(at), turned.turn, turned.tall(), size, |i| set(&whole[..i])));
                from += whole.len();
                // Past the break between two of them.
                from += usize::from(text[from..].starts_with('\n'));
            }
        }
        if let Some(written) = written {
            written.paint(ink, window, cx);
        }
    }

    /// The picture behind a sheet, over and over from its corner.
    pub(super) fn paint_ground(&self, o: Point<Pixels>, clip: Bounds<Pixels>, k: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let Some(data) = gridcraft_xlsx::asides::background(b.sheet()) else { return };
        // No object is called by this; the sheet and the picture say which it is.
        let Some(shot) = self.shot(u32::MAX, b.ix() as u64 ^ (data.as_ptr() as u64), || decoded(&data), window, cx) else { return };
        let one = shot.size(0);
        let one = size(px(i32::from(one.width) as f32 * k), px(i32::from(one.height) as f32 * k));
        if one.width < px(4.) || one.height < px(4.) {
            return;
        }
        let first = |clip: Pixels, o: Pixels, one: Pixels| o + one * ((clip - o) / one).floor();
        let mut y = first(clip.top(), o.y, one.height);
        while y < clip.bottom() {
            let mut x = first(clip.left(), o.x, one.width);
            while x < clip.right() {
                let at = Bounds::new(point(x, y), one);
                let _ = window.paint_image(at, at, Corners::default(), shot.clone(), 0, false);
                x += one.width;
            }
            y += one.height;
        }
        // The words over it are light in the dark, and it is dimmed for them.
        if cx.theme().mode.is_dark() {
            window.paint_quad(fill(clip, cx.theme().background.opacity(0.7)));
        }
    }

    /// The picture an object has now, whatever it was made from, and how large it stands.
    pub(super) fn shot_had(&self, id: u32) -> Option<Arc<RenderImage>> {
        self.shots.borrow().get(&id).map(|s| s.1.clone())
    }

    pub(super) fn shot_size(&self, id: u32) -> Option<(f32, f32)> {
        self.shot_sizes.borrow().get(&id).copied()
    }

    /// A picture kept for as long as what it was made from is the same.
    pub(super) fn shot(&self, id: u32, rev: u64, make: impl FnOnce() -> Option<Arc<RenderImage>>, window: &mut Window, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some((r, shot)) = self.shots.borrow().get(&id) {
            if *r == rev {
                return Some(shot.clone());
            }
        }
        let made = make()?;
        if let Some((_, old)) = self.shots.borrow_mut().insert(id, (rev, made.clone())) {
            cx.drop_image(old, Some(window));
        }
        Some(made)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_chart(&self, b: &data::BookData, chart: &gridcraft_model::Chart, p: Bounds<Pixels>, k: f32, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let (wide, tall) = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
        let family = self.chart_face(b, theme, window);
        let (prims, over) = self.chart_drawn(b, chart, (wide, tall), &family, window, cx);
        let scale = window.scale_factor();
        if over.is_some() {
            let parts = self.lay_prims(&prims, true, p, k, scale, theme);
            return self.paint_laid(&prims, &parts, over.as_ref(), p, k, &family, theme, window, cx);
        }
        // Its lines and areas stand as they were laid, or that far from there.
        let dress = ((k.to_bits(), scale.to_bits()), theme.mode.is_dark(), theme.background);
        let had = self.charted.borrow().get(&chart.id).and_then(|c| c.laid.clone()).filter(|l| l.dress == dress);
        let laid = match had {
            Some(l) if l.at == p.origin => l,
            Some(l) => l.moved(p.origin),
            None => Laid { dress, at: p.origin, parts: self.lay_prims(&prims, true, p, k, scale, theme).into() },
        };
        self.paint_laid(&prims, &laid.parts, None, p, k, &family, theme, window, cx);
        if let Some(c) = self.charted.borrow_mut().get_mut(&chart.id) {
            (c.laid, c.seen) = (Some(laid).filter(|l| l.parts.len() <= KEPT), true);
        }
    }

    /// A small chart's parts, in its cell.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_prims(&self, prims: &[gridcraft_chart::Prim], p: Bounds<Pixels>, k: f32, family: &SharedString, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let parts = self.lay_prims(prims, false, p, k, window.scale_factor(), theme);
        self.paint_laid(prims, &parts, None, p, k, family, theme, window, cx);
    }

    /// A chart's parts in a frame of the drawing made ready: all but the words, which the window keeps itself, and with `card` but the ground it stands on, which is the card's.
    fn lay_prims(&self, prims: &[gridcraft_chart::Prim], card: bool, p: Bounds<Pixels>, k: f32, scale: f32, theme: &gpui_component::Theme) -> Vec<Part> {
        let (dark, ground) = (theme.mode.is_dark(), theme.background);
        let hands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(6);
        if prims.len() < MANY || hands < 2 {
            return lay(prims, 0, card, p, k, scale, dark, ground);
        }
        // A land of thousands of pieces turned by a hand is laid anew at every frame.
        let each = prims.len().div_ceil(hands);
        std::thread::scope(|all| {
            let hands: Vec<_> = prims.chunks(each).enumerate().map(|(n, some)| all.spawn(move || lay(some, n * each, card, p, k, scale, dark, ground))).collect();
            hands.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        })
    }

    /// Those painted. `over` is the title being written, by its place among them.
    #[allow(clippy::too_many_arguments)]
    fn paint_laid(&self, prims: &[gridcraft_chart::Prim], parts: &[Part], over: Option<&(usize, crate::naming::Shown)>, p: Bounds<Pixels>, k: f32, family: &SharedString, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        use gridcraft_chart::{HAlign as H, Prim, VAlign as V};
        let ink = |c| chart_ink(c, theme.mode.is_dark());
        let at = |x: f32, y: f32| point(p.left() + px(x * k), p.top() + px(y * k));
        window.with_content_mask(Some(ContentMask { bounds: p }), |window| {
            let kind = |a: &Part, b: &Part| matches!((a, b), (Part::Path(..), Part::Path(..)));
            for run in parts.chunk_by(kind) {
                let n = match &run[0] {
                    // Paths one after another lie as they come, and are not each looked up among all that is drawn.
                    Part::Path(..) => {
                        window.paint_layer(|window| for part in run {
                            if let Part::Path(path, color) = part {
                                window.paint_ready_path(path, *color);
                            }
                        });
                        continue;
                    }
                    Part::Quad(quad) => {
                        window.paint_quad(quad.clone());
                        continue;
                    }
                    Part::Words(n) => *n,
                };
                let Some(Prim::Text { x, y, text, size: s, color, bold, align: h, valign: v, rotation }) = prims.get(n) else { continue };
                let over = over.filter(|o| o.0 == n).and_then(|o| Some((&o.1, self.titled.as_ref()?)));
                if rotation.abs() > 0.01 {
                    let words = text.replace('\n', " ");
                    let turned = Turned { text: &words, family, size: s * k, bold: *bold, italic: false, ink: ink(*color), turn: *rotation };
                    // It hangs from its point by one end, or is
                    // about it, along the way it is turned.
                    let (room, (sin, cos)) = (turned.long(), rotation.sin_cos());
                    let along = match h { H::Left => room / 2., H::Center => 0., H::Right => -room / 2. };
                    let across = match v { V::Top => s * k * 0.6, V::Middle => 0., V::Bottom => -s * k * 0.6 };
                    let o = at(*x, *y);
                    let middle = point(o.x + px(along * cos - across * sin), o.y + px(along * sin + across * cos));
                    turned.paint(middle, window);
                    if let Some((shown, written)) = over {
                        written.anew();
                        written.put(shown.row(turned.corner(middle), *rotation, turned.tall(), s * k, |i| turned.of(&words[..i])));
                        written.paint(ink(*color), window, cx);
                    }
                    continue;
                }
                let mut f = font(family.clone());
                f.weight = if *bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let run = TextRun { len: text.len(), font: f, color: ink(*color), background_color: None, underline: None, strikethrough: None };
                let words = px(s * k);
                let line = window.text_system().shape_line(text.replace('\n', " ").into(), words, &[run], None);
                let o = at(*x, *y);
                let tall = words * 1.25;
                let x = match h { H::Left => o.x, H::Center => o.x - line.width() / 2., H::Right => o.x - line.width() };
                let y = match v { V::Top => o.y, V::Middle => o.y - tall / 2., V::Bottom => o.y - tall };
                let _ = line.paint(point(x, y), tall, TextAlign::Left, None, window, cx);
                if let Some((shown, written)) = over {
                    written.anew();
                    written.put(shown.row(point(x, y), 0., tall.into(), words.into(), |i| line.x_for_index(i).into()));
                    written.paint(ink(*color), window, cx);
                }
            }
        });
    }
}

/// More of a chart's pieces than this are laid by several threads.
const MANY: usize = 2000;
/// No more of them than this are held from one frame to the next: each weighs some kilobytes, and a land of sixty rows by sixty has eighty thousand.
const KEPT: usize = 6000;

/// Pieces of a chart made ready, the first of them its `first`.
#[allow(clippy::too_many_arguments)]
fn lay(prims: &[gridcraft_chart::Prim], first: usize, card: bool, p: Bounds<Pixels>, k: f32, scale: f32, dark: bool, ground: Hsla) -> Vec<Part> {
    use gridcraft_chart::Prim;
    let (wide, tall) = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
    let ink = |c| chart_ink(c, dark);
    let at = |x: f32, y: f32| point(p.left() + px(x * k), p.top() + px(y * k));
    let mut out = Vec::with_capacity(prims.len());
    let shape = |pts: &[[f32; 2]], closed: bool, width: Option<f32>, color: Hsla, dash: bool, out: &mut Vec<Part>| {
        let Some(first) = pts.first() else { return };
        let mut path = match width {
            Some(w) => PathBuilder::stroke(px((w * k).max(1.))),
            None => PathBuilder::fill(),
        };
        if dash {
            path = path.dash_array(&[px(4.), px(3.)]);
        }
        path.move_to(at(first[0], first[1]));
        for q in &pts[1..] {
            path.line_to(at(q[0], q[1]));
        }
        if closed {
            path.close();
        }
        if let Ok(path) = path.build() {
            out.push(Part::Path(path.ready(scale), color));
        }
    };
    let round = |cx_: f32, cy: f32, r: f32| -> Vec<[f32; 2]> { (0..32).map(|i| { let a = i as f32 / 32. * std::f32::consts::TAU; [cx_ + r * a.cos(), cy + r * a.sin()] }).collect() };
    for (n, prim) in prims.iter().enumerate() {
        match prim {
            Prim::Rect { w, h, .. } if card && *w >= wide - 1. && *h >= tall - 1. => {}
            Prim::Rect { x, y, w, h, fill: f, stroke, radius } => {
                let r = Bounds::new(at(*x, *y), size(px(w * k), px(h * k)));
                if let Some(f) = f {
                    out.push(Part::Quad(fill(r, ink(*f)).corner_radii(px(radius * k))));
                }
                if let Some((c, w)) = stroke {
                    out.push(Part::Quad(outline(r, ink(*c), gpui::BorderStyle::Solid).border_widths(px((w * k).max(1.))).corner_radii(px(radius * k))));
                }
            }
            Prim::Line { pts, color, width, dash } => shape(pts, false, Some(*width), ink(*color), *dash, &mut out),
            Prim::Polygon { pts, fill: f, stroke } => {
                shape(pts, true, None, ink(*f), false, &mut out);
                if let Some((c, w)) = stroke {
                    shape(pts, true, Some(*w), ink(*c), false, &mut out);
                }
            }
            Prim::Wedge { cx: wx, cy, r_outer, r_inner, a0, a1, fill: f, stroke } => {
                let n = (((a1 - a0).abs() / 0.06).ceil() as usize).clamp(2, 128);
                let on = |r: f32, i: usize| { let a = a0 + (a1 - a0) * i as f32 / n as f32; [wx + r * a.sin(), cy - r * a.cos()] };
                let mut pts: Vec<[f32; 2]> = (0..=n).map(|i| on(*r_outer, i)).collect();
                if *r_inner > 0. { pts.extend((0..=n).rev().map(|i| on(*r_inner, i))) } else { pts.push([*wx, *cy]) }
                shape(&pts, true, None, ink(*f), false, &mut out);
                if let Some((c, w)) = stroke {
                    let ground = if dark { ground } else { ink(*c) };
                    shape(&pts, true, Some(*w), ground, false, &mut out);
                }
            }
            Prim::Circle { cx: ox, cy, r, fill: f, stroke } => {
                let pts = round(*ox, *cy, *r);
                if let Some(f) = f {
                    shape(&pts, true, None, ink(*f), false, &mut out);
                }
                if let Some((c, w)) = stroke {
                    shape(&pts, true, Some(*w), ink(*c), false, &mut out);
                }
            }
            Prim::Text { .. } => out.push(Part::Words(first + n)),
        }
    }
    out
}

/// A chart's grays and blacks are the appearance's; its colors are its own.
fn chart_ink(c: gridcraft_chart::Rgba, dark: bool) -> Hsla {
    let h: Hsla = rgb([c[0], c[1], c[2]]);
    let h = if dark && h.s < 0.12 { hsla(h.h, h.s, 1. - h.l * 0.8, 1.) } else { h };
    h.opacity(c[3] as f32 / 255.)
}

/// What a chart's drawing was made of.
#[derive(PartialEq)]
struct ChartOf {
    data: (u64, u64, usize),
    size: (u32, u32),
    family: SharedString,
    faces: usize,
    eye: Option<gridcraft_model::ChartEye>,
}

/// A chart as it was drawn last, kept while it is in view.
pub(super) struct Charted {
    of: ChartOf,
    prims: Rc<[gridcraft_chart::Prim]>,
    laid: Option<Laid>,
    /// It was drawn since they were last gone through.
    seen: bool,
}

impl Charted {
    /// Whether it was drawn since it was asked last.
    pub(super) fn go_on(&mut self) -> bool {
        std::mem::take(&mut self.seen)
    }
}

/// Its lines and areas ready to be painted: at which size, on which screen and in which appearance, and where they stand.
#[derive(Clone)]
struct Laid {
    dress: ((u32, u32), bool, Hsla),
    at: Point<Pixels>,
    parts: Rc<[Part]>,
}

impl Laid {
    fn moved(&self, to: Point<Pixels>) -> Laid {
        let by = to - self.at;
        let moved = |p: &Part| match p {
            Part::Path(path, color) => Part::Path(path.moved(by), *color),
            Part::Quad(quad) => Part::Quad(PaintQuad { bounds: quad.bounds + by, ..quad.clone() }),
            Part::Words(n) => Part::Words(*n),
        };
        Laid { at: to, parts: self.parts.iter().map(moved).collect(), ..self.clone() }
    }
}

enum Part {
    Path(gpui::ReadyPath, Hsla),
    Quad(PaintQuad),
    /// Words, by their place among what the chart has.
    Words(usize),
}

/// Where the lines of words are that the window broke by itself, `from` the byte they begin at.
#[allow(clippy::too_many_arguments)]
pub(super) fn rows_of(l: &gpui::WrappedLine, text: &str, from: usize, at: Point<Pixels>, room: Pixels, align: TextAlign, tall: Pixels, words: Pixels) -> Vec<crate::naming::Row> {
    let set = &l.unwrapped_layout;
    let mut ends: Vec<usize> = l.wrap_boundaries().iter().map(|b| set.runs[b.run_ix].glyphs[b.glyph_ix].index).collect();
    ends.push(l.len());
    let (mut out, mut a) = (Vec::new(), 0);
    for (n, z) in ends.into_iter().enumerate() {
        let (first, last) = (set.x_for_index(a), set.x_for_index(z));
        let left = match align {
            TextAlign::Left => px(0.),
            TextAlign::Center => (room - (last - first)) / 2.,
            TextAlign::Right => room - (last - first),
        };
        out.push(crate::naming::Row::new(from + a, &text[from + a..from + z], at + point(left, tall * n as f32), 0., tall.into(), words.into(), |i| (set.x_for_index(a + i) - first).into()));
        a = z;
    }
    out
}

/// A picture of the workbook's, as the window draws one.
fn decoded(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    Some(shown(std::panic::catch_unwind(|| image::load_from_memory(bytes).ok()).ok().flatten()?.into_rgba8()))
}

pub(super) fn shown(mut picture: image::RgbaImage) -> Arc<RenderImage> {
    crate::widgets::blue_first(&mut picture);
    Arc::new(RenderImage::new(vec![image::Frame::new(picture)]))
}

#[cfg(test)]
mod tests {
    use super::resized;

    #[test]
    fn a_corner_dragged_leaves_the_one_across_from_it() {
        let was = [10., 10., 100., 50.];
        assert_eq!(resized(was, (1., 1.), (20., 10.), 8., false), [10., 10., 120., 60.]);
        assert_eq!(resized(was, (0., 0.), (20., 10.), 8., false), [30., 20., 80., 40.]);
        assert_eq!(resized(was, (0., 0.), (500., 500.), 8., false), [102., 52., 8., 8.]);
        assert_eq!(resized(was, (0.5, 1.), (20., 10.), 8., true), [10., 10., 100., 60.]);
        assert_eq!(resized(was, (1., 1.), (100., 0.), 8., true), [10., 10., 200., 100.]);
    }
}
