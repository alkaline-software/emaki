//! What stands over a workbook's cells: its charts, pictures and shapes.
//! How they are drawn, and how one is chosen, moved, made larger, written
//! in and taken away. A place is in the grid's points, from its first cell.

use gridcraft_core::CellRef;
use gridcraft_model::{Anchor, AnchorMode, Chart, Color, Shape, ShapeKind, ShapeTextAlign, ShapeTextAnchor, Workbook};
use serde_json::{json, Value};

use super::letters::Turned;
use super::paint::{light, readable, rgb};
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::ribbon::row;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum What {
    Chart,
    Image,
    Shape,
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
        }
    }
}

/// One copied, to be put down again.
#[derive(Clone)]
pub(super) enum Taken {
    Chart(Box<Chart>),
    Image(Box<gridcraft_model::Image>),
    Shape(Box<Shape>),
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

impl SheetPane {
    pub(super) fn objects(&self) -> Vec<Object> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let s = b.sheet();
        let of = |what| move |id| Object { what, id };
        s.images.iter().map(|x| x.id).map(of(What::Image)).chain(s.charts.iter().map(|x| x.id).map(of(What::Chart))).chain(s.shapes.iter().filter(|x| !gridcraft_xlsx::is_stranger(x)).map(|x| x.id).map(of(What::Shape))).collect()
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
        if let Some((_, place)) = self.carried.filter(|(at, _)| *at == o) {
            return Some(place);
        }
        let b = self.data.book()?;
        let a = o.anchor(b.wb(), b.ix())?;
        let dot = super::fit::DOT;
        let at = geo.filed.as_ref().map_or(0., |f| f.start(a.cell.col) as f32) + a.dx;
        let x = geo.shown(at);
        // What moves with its cells ends in the same cell as in its file.
        let w = if a.mode == AnchorMode::MoveAndSize { geo.shown(at + a.width) - x } else { a.width * dot };
        Some([x, (geo.y(a.cell.row) / geo.k) as f32 + a.dy * dot, w, a.height * dot])
    }

    /// The same in the drawing, from its top left.
    pub(super) fn object_box(&self, geo: &Geo, o: Object) -> Option<Bounds<Pixels>> {
        let b = self.data.book()?;
        let a = o.anchor(b.wb(), b.ix())?;
        self.object_in(geo, o, (a.cell.col < geo.held.1, a.cell.row < geo.held.0))
    }

    /// Where it is drawn in one of the grid's four parts: with the columns
    /// that stay in view or those that scroll, and the rows.
    fn object_in(&self, geo: &Geo, o: Object, (left, top): (bool, bool)) -> Option<Bounds<Pixels>> {
        let [x, y, w, h] = self.place_of(geo, o)?;
        let (at, k) = (self.at.get(), geo.k as f32);
        let x = geo.num_w + x * k - if left { 0. } else { at.0 as f32 };
        let y = geo.head_h + y * k - if top { 0. } else { at.1 as f32 };
        Some(Bounds::new(point(px(x), px(y)), size(px(w * k), px(h * k))))
    }

    /// What of theirs is under a point of the drawing.
    pub(super) fn object_at(&self, geo: &Geo, p: Point<Pixels>) -> Option<Hit> {
        self.data.book()?;
        let near = px(HAND / 2. + 3.);
        // An object is drawn in each part of the grid, cut to it: what is
        // under the pointer is what its own part shows there.
        let held = geo.held_px();
        let part = ((f32::from(p.x) - geo.num_w) < held.0 as f32, (f32::from(p.y) - geo.head_h) < held.1 as f32);
        if let Some((o, b)) = self.object.and_then(|o| Some((o, self.object_in(geo, o, part)?))) {
            for (i, (fx, fy)) in hands(self.is_line(o)).iter().enumerate() {
                let at = point(b.left() + b.size.width * *fx, b.top() + b.size.height * *fy);
                if (p.x - at.x).abs() <= near && (p.y - at.y).abs() <= near {
                    return Some(Hit::Hand(i as u8));
                }
            }
        }
        let under = |o: &Object| {
            let Some(b) = self.object_in(geo, *o, part) else { return false };
            if !self.is_line(*o) {
                return b.contains(&p);
            }
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let (x, y) = (f32::from(p.x - b.left()), f32::from(p.y - b.top()));
            let along = ((x * w + y * h) / (w * w + h * h).max(1.)).clamp(0., 1.);
            (x - w * along).hypot(y - h * along) <= 6.
        };
        self.objects().into_iter().rev().find(under).map(Hit::Object)
    }

    pub(super) fn hand_cursor(&self, hand: u8) -> Cursor {
        let line = self.object.is_some_and(|o| self.is_line(o));
        match hands(line).get(hand as usize) {
            Some((x, _)) if *x == 0.5 => Cursor::Height,
            Some((_, y)) if *y == 0.5 => Cursor::Width,
            Some((x, y)) if x == y => Cursor::CornerDown,
            _ => Cursor::CornerUp,
        }
    }

    pub(super) fn choose_object(&mut self, o: Option<Object>, cx: &mut Context<Self>) {
        if self.object != o {
            self.object = o;
            self.follow();
            cx.notify();
        }
    }

    /// Dragged: carried, or made larger by a hand. A picture keeps its
    /// shape by a corner, and with Shift does not; the others the other
    /// way round.
    pub(super) fn carry(&mut self, o: Object, was: Place4, by: (f32, f32), hand: Option<u8>, shift: bool, cx: &mut Context<Self>) {
        let line = self.is_line(o);
        let place = match hand.and_then(|h| hands(line).get(h as usize)) {
            Some(at) => resized(was, *at, by, if line { 0. } else { 8. }, shift != (o.what == What::Image)),
            None => [(was[0] + by.0).max(0.), (was[1] + by.1).max(0.), was[2], was[3]],
        };
        self.carried = Some((o, place));
        cx.notify();
    }

    /// Let go where it was carried.
    pub(super) fn put_down(&mut self, cx: &mut Context<Self>) {
        if let Some((o, place)) = self.carried.take() {
            self.set_place(o, place, cx);
        }
    }

    pub(super) fn set_place(&mut self, o: Object, [x, y, w, h]: Place4, cx: &mut Context<Self>) {
        let (x, y) = (x.max(0.), y.max(0.));
        let geo = self.geo();
        let (col, row) = (geo.col_at(x as f64 * geo.k), geo.row_at(y as f64 * geo.k));
        let dot = super::fit::DOT;
        let moves = self.data.book().and_then(|b| o.anchor(b.wb(), b.ix())).is_none_or(|a| a.mode == AnchorMode::MoveAndSize);
        let at = geo.kept(x);
        let (dx, dy) = (at - geo.filed.as_ref().map_or(0., |f| f.start(col) as f32), (y - (geo.y(row) / geo.k) as f32) / dot);
        let (w, h) = (if moves { geo.kept(x + w) - at } else { w / dot }, h / dot);
        self.run("object.move", o.with(json!({"at": CellRef::new(row, col).a1(), "dx": dx, "dy": dy, "width": w, "height": h})), cx);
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
                if let Some([x, y, w, h]) = self.place_of(&geo, o) {
                    let (dx, dy) = match k.key.as_str() {
                        "up" => (0., -by),
                        "down" => (0., by),
                        "left" => (-by, 0.),
                        _ => (by, 0.),
                    };
                    self.set_place(o, [x + dx, y + dy, w, h], cx);
                }
            }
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
            "out" => {
                self.run("object.delete", o.with(json!({})), cx);
                self.choose_object(None, cx);
            }
            "copy" | "cut" => {
                static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                let Some(taken) = self.take_up(o) else { return };
                let n = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + ((std::process::id() as u64) << 32);
                let of = cx.entity_id();
                cx.set_global(Held { n, of, what: taken });
                cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(self.shape_of(o).map(|s| s.text.clone()).unwrap_or_default(), format!("{COPIED}:{n}")));
                if what == "cut" {
                    self.object_act("out", window, cx);
                }
            }
            "twice" => {
                if let Some(taken) = self.take_up(o) {
                    self.put_again(taken, cx);
                }
            }
            "write" => self.write_in(o, window, cx),
            _ => {}
        }
    }

    fn take_up(&self, o: Object) -> Option<Taken> {
        let s = self.data.book()?.sheet();
        match o.what {
            What::Chart => s.charts.iter().find(|x| x.id == o.id).map(|x| Taken::Chart(Box::new(x.clone()))),
            What::Image => s.images.iter().find(|x| x.id == o.id).map(|x| Taken::Image(Box::new(x.clone()))),
            What::Shape => s.shapes.iter().find(|x| x.id == o.id).map(|x| Taken::Shape(Box::new(x.clone()))),
        }
    }

    /// The object copied last, where that is what the clipboard has.
    pub(super) fn put_copied(&mut self, cx: &mut Context<Self>) -> bool {
        let said = cx.read_from_clipboard().and_then(|i| i.metadata()?.strip_prefix(COPIED)?.strip_prefix(':')?.parse::<u64>().ok());
        let Some(held) = cx.try_global::<Held>().filter(|h| Some(h.n) == said) else { return false };
        // A chart's figures are in the workbook it was copied from.
        if matches!(held.what, Taken::Chart(_)) && held.of != cx.entity_id() {
            self.say(t("This could not be done."), cx);
            return true;
        }
        let taken = held.what.clone();
        self.put_again(taken, cx);
        true
    }

    /// Another of it, a little down and to the right of the first.
    fn put_again(&mut self, taken: Taken, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        if b.sheet().is_protected() {
            return self.say(t("This sheet is protected."), cx);
        }
        let (id, ix) = (b.wb().next_object_id(), b.ix());
        let what = match &taken {
            Taken::Chart(_) => What::Chart,
            Taken::Image(_) => What::Image,
            Taken::Shape(_) => What::Shape,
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
        let Some(shape) = self.shape_of(o).filter(|s| !matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Icon | ShapeKind::Ink)) else { return };
        let words = shape.text.clone();
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 40));
        field.update(cx, |s, cx| {
            let end = words.len();
            s.set_value(words, window, cx);
            s.focus(window, cx);
            s.set_selected_range(0..end, cx);
        });
        let sub = cx.subscribe_in(&field, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Blur) && window.is_window_active() {
                this.words_done(false, window, cx);
            }
        });
        self.inside = Some((o, field, sub));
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
        let Some((o, field, _)) = self.inside.take() else { return };
        let words = field.read(cx).value().to_string();
        if self.shape_of(o).is_some_and(|s| s.text != words) {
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

    pub(super) fn render_inside(&self, geo: &Geo, theme: &gpui_component::Theme) -> Option<AnyElement> {
        let (o, field, _) = self.inside.as_ref()?;
        let b = self.object_box(geo, *o)?;
        let words = self.shape_of(*o)?.format.font_size.unwrap_or(11.) * geo.k as f32;
        Some(
            div()
                .id("sheet-words")
                .absolute()
                .left(b.left())
                .top(b.top())
                .w(b.size.width)
                .min_h(b.size.height)
                .occlude()
                .bg(theme.background)
                .border_2()
                .border_color(theme.primary)
                .rounded(px(3.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(Textarea::new(field).with_size(gpui_component::Size::Size(px(words / 0.875))).appearance(false).bordered(false))
                .into_any_element(),
        )
    }

    pub(super) fn object_menu(&self) -> Vec<Entry> {
        let Some(o) = self.object else { return Vec::new() };
        let one = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(id, icon, t(words));
        let mut out = vec![one("object-cut", "icons/scissors.svg", phrase("Cut")), one("object-copy", "icons/copy.svg", phrase("Copy")), one("object-twice", "icons/copy-plus.svg", phrase("Duplicate")), Entry::Rule];
        if o.what == What::Shape && !self.is_line(o) {
            out.push(one("object-write", "icons/square-letter-a.svg", phrase("Edit Text")));
            out.push(Entry::Rule);
        }
        out.push(row("arrange.bringForward", o.with(json!({"toFront": true})), "icons/bring-front.svg", t("Bring to Front")));
        out.push(row("arrange.sendBackward", o.with(json!({"toBack": true})), "icons/send-back.svg", t("Send to Back")));
        out.push(Entry::Rule);
        out.push(one("object-out", "icons/trash.svg", phrase("Delete")));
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
        for image in &s.images {
            let p = place(Object { what: What::Image, id: image.id });
            if !p.intersects(&seen) {
                continue;
            }
            if let Some(shot) = self.shot(image.id, 0, || decoded(&image.data), window, cx) {
                let _ = window.paint_image(p, p, Corners::default(), shot, 0, false);
            }
        }
        for chart in &s.charts {
            let p = place(Object { what: What::Chart, id: chart.id });
            if p.intersects(&seen) {
                window.paint_quad(fill(p, theme.background).corner_radii(px(6.)).border_widths(px(1.)).border_color(theme.border));
                self.paint_chart(b, chart, p, k, theme, window, cx);
            }
        }
        for shape in &s.shapes {
            let of = Object { what: What::Shape, id: shape.id };
            let p = place(of);
            if p.dilate(px(12.)).intersects(&seen) {
                self.paint_shape(shape, p, k, &b.wb().theme, self.inside.as_ref().is_some_and(|i| i.0 == of), theme, window, cx);
            }
        }
        if let Some(of) = self.object.filter(|of| of.anchor(b.wb(), b.ix()).is_some()) {
            let p = place(of);
            let line = self.is_line(of);
            if !line {
                window.paint_quad(outline(p, theme.primary, gpui::BorderStyle::Solid).border_widths(px(1.)));
            }
            for (fx, fy) in hands(line) {
                let at = point(p.left() + p.size.width * *fx, p.top() + p.size.height * *fy);
                let hand = Bounds::centered_at(at, size(px(HAND), px(HAND)));
                window.paint_quad(fill(hand, theme.background).corner_radii(px(HAND / 2.)).border_widths(px(1.5)).border_color(theme.primary));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_shape(&self, shape: &Shape, p: Bounds<Pixels>, k: f32, book: &gridcraft_model::Theme, written: bool, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let color = |c: &Color| c.resolve(book).map(rgb);
        let ground = color(&shape.fill);
        let line = color(&shape.line).filter(|_| !shape.format.no_line);
        let wide = px(k.max(1.));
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
        let closed = |pts: &[Point<Pixels>], window: &mut Window| {
            if let Some(g) = ground {
                draw(pts, true, None, g, window);
            }
            if let Some(l) = line {
                draw(pts, true, Some(wide), l, window);
            }
        };
        match shape.kind {
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle | ShapeKind::TextBox => {
                let round = if shape.kind == ShapeKind::RoundedRectangle { p.size.width.min(p.size.height) / 6. } else { px(0.) };
                let mut q = fill(p, ground.unwrap_or(gpui::transparent_black())).corner_radii(round);
                if let Some(l) = line {
                    q = q.border_widths(wide).border_color(l);
                }
                window.paint_quad(q);
            }
            ShapeKind::Ellipse => {
                let c = p.center();
                let pts: Vec<_> = (0..72).map(|i| (i as f32 / 72. * std::f32::consts::TAU).sin_cos()).map(|(sin, cos)| point(c.x + p.size.width / 2. * cos, c.y + p.size.height / 2. * sin)).collect();
                closed(&pts, window);
            }
            ShapeKind::Triangle => closed(&[point(p.center().x, p.top()), p.bottom_right(), p.bottom_left()], window),
            ShapeKind::Line | ShapeKind::Arrow => {
                let ink = readable(line.or(ground).unwrap_or(theme.foreground), theme.background);
                let (from, to) = (p.origin, p.bottom_right());
                let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
                let long = dx.hypot(dy).max(1.);
                let (ux, uy) = (dx / long, dy / long);
                let head = if shape.kind == ShapeKind::Arrow { (8. * k).min(long) } else { 0. };
                let neck = point(to.x - px(ux * head), to.y - px(uy * head));
                draw(&[from, neck], false, Some(px((1.5 * k).max(1.))), ink, window);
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
        }
        if written || shape.text.is_empty() || matches!(shape.kind, ShapeKind::Line | ShapeKind::Arrow | ShapeKind::Ink) {
            return;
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
        let pad = px(5. * k);
        let room = (p.size.width - pad * 2.).max(px(4.));
        let text = SharedString::from(shape.text.replace('\r', ""));
        let run = TextRun { len: text.len(), font: face, color: ink, background_color: None, underline: None, strikethrough: None };
        let Ok(lines) = window.text_system().shape_text(text, words, &[run], Some(room), None) else { return };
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
            for l in lines {
                let h = l.size(tall).height;
                let _ = l.paint(at, tall, align, Some(Bounds::new(at, size(room, h))), window, cx);
                at.y += h;
            }
        });
    }

    /// A picture kept for as long as what it was made from is the same.
    fn shot(&self, id: u32, rev: u64, make: impl FnOnce() -> Option<Arc<RenderImage>>, window: &mut Window, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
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
        use gridcraft_chart::Prim;
        struct Set<'a>(&'a Window, SharedString);
        impl gridcraft_chart::Measure for Set<'_> {
            fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
                let mut f = font(self.1.clone());
                f.weight = if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let run = TextRun { len: text.len(), font: f, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                self.0.text_system().shape_line(text.to_string().replace('\n', " ").into(), px(size), &[run], None).width().into()
            }
        }
        let wb = b.wb();
        let data = gridcraft_chart::resolve(wb, b.ix(), chart);
        let (wide, tall) = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
        // Its words are in the workbook's own face, as Excel's are.
        let family = crate::office_faces::family(&SharedString::from(wb.theme.minor_font.clone()), window).unwrap_or_else(|| theme.font_family.clone());
        let prims = gridcraft_chart::render(chart, &data, wide, tall, &Set(window, family.clone()));
        // The ground it stands on is the card's.
        let prims: Vec<Prim> = prims.into_iter().filter(|p| !matches!(p, Prim::Rect { w, h, .. } if *w >= wide - 1. && *h >= tall - 1.)).collect();
        self.paint_prims(&prims, p, k, &family, theme, window, cx);
    }

    /// A chart's parts, in a frame of the drawing.
    pub(super) fn paint_prims(&self, prims: &[gridcraft_chart::Prim], p: Bounds<Pixels>, k: f32, family: &SharedString, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        use gridcraft_chart::{HAlign as H, Prim, VAlign as V};
        let dark = theme.mode.is_dark();
        // A chart's grays and blacks are the appearance's; its colors are
        // its own.
        let ink = |c: gridcraft_chart::Rgba| {
            let h: Hsla = rgb([c[0], c[1], c[2]]);
            let h = if dark && h.s < 0.12 { hsla(h.h, h.s, 1. - h.l * 0.8, 1.) } else { h };
            h.opacity(c[3] as f32 / 255.)
        };
        let at = |x: f32, y: f32| point(p.left() + px(x * k), p.top() + px(y * k));
        let shape = |pts: &[[f32; 2]], closed: bool, width: Option<f32>, color: Hsla, dash: bool, window: &mut Window| {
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
                window.paint_path(path, color);
            }
        };
        let round = |cx_: f32, cy: f32, r: f32| -> Vec<[f32; 2]> { (0..32).map(|i| { let a = i as f32 / 32. * std::f32::consts::TAU; [cx_ + r * a.cos(), cy + r * a.sin()] }).collect() };
        window.with_content_mask(Some(ContentMask { bounds: p }), |window| {
            for prim in prims {
                match prim {
                    Prim::Rect { x, y, w, h, fill: f, stroke, radius } => {
                        let r = Bounds::new(at(*x, *y), size(px(w * k), px(h * k)));
                        if let Some(f) = f {
                            window.paint_quad(fill(r, ink(*f)).corner_radii(px(radius * k)));
                        }
                        if let Some((c, w)) = stroke {
                            window.paint_quad(outline(r, ink(*c), gpui::BorderStyle::Solid).border_widths(px((w * k).max(1.))).corner_radii(px(radius * k)));
                        }
                    }
                    Prim::Line { pts, color, width, dash } => shape(pts, false, Some(*width), ink(*color), *dash, window),
                    Prim::Polygon { pts, fill: f, stroke } => {
                        shape(pts, true, None, ink(*f), false, window);
                        if let Some((c, w)) = stroke {
                            shape(pts, true, Some(*w), ink(*c), false, window);
                        }
                    }
                    Prim::Wedge { cx: wx, cy, r_outer, r_inner, a0, a1, fill: f, stroke } => {
                        let n = (((a1 - a0).abs() / 0.06).ceil() as usize).clamp(2, 128);
                        let on = |r: f32, i: usize| { let a = a0 + (a1 - a0) * i as f32 / n as f32; [wx + r * a.sin(), cy - r * a.cos()] };
                        let mut pts: Vec<[f32; 2]> = (0..=n).map(|i| on(*r_outer, i)).collect();
                        if *r_inner > 0. { pts.extend((0..=n).rev().map(|i| on(*r_inner, i))) } else { pts.push([*wx, *cy]) }
                        shape(&pts, true, None, ink(*f), false, window);
                        if let Some((c, w)) = stroke {
                            let ground = if dark { theme.background } else { ink(*c) };
                            shape(&pts, true, Some(*w), ground, false, window);
                        }
                    }
                    Prim::Circle { cx: ox, cy, r, fill: f, stroke } => {
                        let pts = round(*ox, *cy, *r);
                        if let Some(f) = f {
                            shape(&pts, true, None, ink(*f), false, window);
                        }
                        if let Some((c, w)) = stroke {
                            shape(&pts, true, Some(*w), ink(*c), false, window);
                        }
                    }
                    Prim::Text { x, y, text, size: s, color, bold, align: h, valign: v, rotation } => {
                        if rotation.abs() > 0.01 {
                            let words = text.replace('\n', " ");
                            let turned = Turned { text: &words, family, size: s * k, bold: *bold, italic: false, ink: ink(*color), turn: *rotation };
                            // It hangs from its point by one end, or is
                            // about it, along the way it is turned.
                            let (room, (sin, cos)) = (turned.long(), rotation.sin_cos());
                            let along = match h { H::Left => room / 2., H::Center => 0., H::Right => -room / 2. };
                            let across = match v { V::Top => s * k * 0.6, V::Middle => 0., V::Bottom => -s * k * 0.6 };
                            let o = at(*x, *y);
                            turned.paint(point(o.x + px(along * cos - across * sin), o.y + px(along * sin + across * cos)), window);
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
                    }
                }
            }
        });
    }
}

/// A picture of the workbook's, as the window draws one.
fn decoded(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut picture = std::panic::catch_unwind(|| image::load_from_memory(bytes).ok()).ok().flatten()?.into_rgba8();
    crate::widgets::blue_first(&mut picture);
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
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
