//! Words written over where they are painted: a chart's title, the words of a shape on a sheet, the header of a printed page. They are painted by whatever paints them when they are only read, with what is typed in the place of what was, so no letter can move as the writing begins; what is chosen of them and the caret are painted beside them, by where each line was put (`Row`). A field that is not seen has the keyboard, the clipboard, the undoing and the input methods, and the presses are found among the letters that are.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::*;
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp, TextareaState};
use gpui_base::actions::{SelectDown, SelectUp};
use gpui_component::ActiveTheme as _;

use super::{lines, Done, Over};
use crate::ambient::Blink;

/// A line of the words as it is painted.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// What it has of them, in bytes.
    pub span: Range<usize>,
    /// Each place among its letters: how many bytes into it, and how far along.
    xs: Vec<(usize, f32)>,
    /// Its upper left corner, and how it is turned about it, with the clock, in radians.
    at: Point<Pixels>,
    turn: f32,
    /// How tall it is, and how large its letters are.
    tall: f32,
    size: f32,
    /// Where its letters are not of one size: where each stretch ends, the middle of its letters down the line, and how large they are.
    parts: Vec<(usize, f32, f32)>,
}

/// What a caret is of its letters' size, as in any field.
const CARET: f32 = 1.2;
const CHOSEN: f32 = 1.32;

impl Row {
    /// `words` from the `from`th byte of all there are, at a corner. `x` is how far along the line a place of it is.
    pub fn new(from: usize, words: &str, at: Point<Pixels>, turn: f32, tall: f32, size: f32, x: impl Fn(usize) -> f32) -> Row {
        let xs = words.char_indices().map(|(i, _)| i).chain([words.len()]).map(|i| (i, x(i))).collect();
        Row { span: from..from + words.len(), xs, at, turn, tall, size, parts: Vec::new() }
    }

    /// The same where how far along each place is is known: `xs` has every letter's beginning and the end of the last.
    pub fn along(from: usize, long: usize, at: Point<Pixels>, tall: f32, size: f32, xs: Vec<(usize, f32)>) -> Row {
        Row { span: from..from + long, xs, at, turn: 0., tall, size, parts: Vec::new() }
    }

    /// The same of letters of several sizes, each stretch by where it ends in the line, the middle of its letters down it and their size.
    pub fn uneven(mut self, parts: Vec<(usize, f32, f32)>) -> Row {
        self.parts = parts;
        self
    }

    /// The middle and the size of the letters before a place.
    fn letters(&self, at: usize) -> (f32, f32) {
        let at = at.saturating_sub(self.span.start);
        self.parts.iter().find(|p| at <= p.0).or(self.parts.last()).map_or((self.tall / 2., self.size), |p| (p.1, p.2))
    }

    fn x(&self, at: usize) -> f32 {
        let at = at.clamp(self.span.start, self.span.end) - self.span.start;
        self.xs.iter().rev().find(|(i, _)| *i <= at).map_or(0., |(_, x)| *x)
    }

    fn on(&self, x: f32, y: f32) -> Point<Pixels> {
        let (sin, cos) = self.turn.sin_cos();
        point(self.at.x + px(x * cos - y * sin), self.at.y + px(x * sin + y * cos))
    }

    /// A point of the window by the line's own corner and way.
    fn within(&self, p: Point<Pixels>) -> (f32, f32) {
        let (sin, cos) = self.turn.sin_cos();
        let (x, y) = (f32::from(p.x - self.at.x), f32::from(p.y - self.at.y));
        (x * cos + y * sin, y * cos - x * sin)
    }

    /// A stretch of it, as tall as so many times its letters, with corners in their order.
    fn stretch(&self, a: f32, z: f32, by: f32) -> [Point<Pixels>; 4] {
        // One choice over letters of several sizes is one block.
        let tall = if self.parts.is_empty() { (self.size * by).min(self.tall.max(self.size)) } else { self.tall };
        self.block(a, z, (self.tall - tall) / 2., tall)
    }

    fn block(&self, a: f32, z: f32, top: f32, tall: f32) -> [Point<Pixels>; 4] {
        [self.on(a, top), self.on(z, top), self.on(z, top + tall), self.on(a, top + tall)]
    }
}

/// The row a place is in: at the end of one that goes on it is in the next.
fn row_of(rows: &[Row], at: usize) -> Option<usize> {
    rows.iter().rposition(|r| r.span.start <= at && at <= r.span.end).or(rows.len().checked_sub(1))
}

/// The place nearest a point.
pub(crate) fn hit(rows: &[Row], p: Point<Pixels>) -> usize {
    let far = |r: &Row| {
        let y = r.within(p).1;
        (-y).max(y - r.tall).max(0.)
    };
    let Some(row) = rows.iter().min_by(|a, b| far(a).total_cmp(&far(b))) else { return 0 };
    let x = row.within(p).0;
    row.span.start + row.xs.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |i| i.0)
}

/// The letter under a point, by the byte it begins at.
fn letter(rows: &[Row], p: Point<Pixels>) -> usize {
    let at = hit(rows, p);
    let Some(row) = row_of(rows, at) else { return at };
    let row = &rows[row];
    let x = row.within(p).0;
    row.span.start + row.xs.iter().rev().find(|i| i.1 <= x).map_or(0, |i| i.0)
}

/// The place over or under another, where there is a line there.
fn beside(rows: &[Row], at: usize, down: bool) -> Option<usize> {
    let n = row_of(rows, at)?;
    let x = rows[n].x(at);
    let to = rows.get(if down { n + 1 } else { n.checked_sub(1)? })?;
    Some(to.span.start + to.xs.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |i| i.0))
}

/// Of words longer than their room, as many as go into it with the caret among them, and from which byte on; and nothing at all as a mark with no width, for the room of a title that is being written anew.
fn seen(all: &str, caret: usize, room: f32, wide: &dyn Fn(&str) -> f32) -> (usize, usize) {
    if wide(all) <= room {
        return (0, all.len());
    }
    let places: Vec<usize> = all.char_indices().map(|(i, _)| i).chain([all.len()]).collect();
    let caret = places.iter().rposition(|i| *i <= caret).unwrap_or(0);
    let from = places[..=caret].partition_point(|i| wide(&all[*i..places[caret]]) > room * 0.9);
    let to = from + places[from..].partition_point(|i| wide(&all[places[from]..*i]) <= room);
    (places[from], places[to.saturating_sub(1).max(from)])
}

/// Nothing, that is still something to whoever trims it.
const NONE: &str = "\u{200b}";

/// What is painted of the words being written, and where among them it begins.
pub(crate) struct Shown {
    pub words: String,
    from: usize,
    /// How much was put before them.
    lead: usize,
    len: usize,
}

impl Shown {
    /// Its row, as it was painted at a corner.
    pub fn row(&self, at: Point<Pixels>, turn: f32, tall: f32, size: f32, x: impl Fn(usize) -> f32) -> Row {
        Row::new(self.from, &self.words[self.lead..self.lead + self.len], at, turn, tall, size, |i| x(self.lead + i))
    }
}

/// The field nobody sees.
#[derive(Clone)]
pub(crate) enum Field {
    One(Entity<InputState>),
    Many(Entity<TextareaState>),
}

impl Field {
    pub fn value(&self, cx: &App) -> String {
        match self {
            Field::One(f) => f.read(cx).value().to_string(),
            Field::Many(f) => f.read(cx).value().to_string(),
        }
    }

    fn range(&self, cx: &App) -> (Range<usize>, usize) {
        match self {
            Field::One(f) => (f.read(cx).selected_range(), f.read(cx).cursor()),
            Field::Many(f) => (f.read(cx).selected_range(), f.read(cx).cursor()),
        }
    }

    /// From one place to another, the caret at the second.
    fn choose(&self, from: usize, to: usize, cx: &mut App) {
        let (range, back) = (from.min(to)..from.max(to), to < from);
        match self {
            Field::One(f) => f.update(cx, |s, cx| s.set_selected_range_with_direction(range, back, cx)),
            Field::Many(f) => f.update(cx, |s, cx| s.set_selected_range_with_direction(range, back, cx)),
        }
    }

    /// What an input method has not decided on yet, in bytes.
    fn composed(&self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        let marked = match self {
            Field::One(f) => f.update(cx, |s, cx| EntityInputHandler::marked_text_range(s, window, cx)),
            Field::Many(f) => f.update(cx, |s, cx| EntityInputHandler::marked_text_range(s, window, cx)),
        }?;
        let all = self.value(cx);
        let at = |n: usize| {
            let mut units = 0;
            all.char_indices().find(|(_, c)| { let here = units >= n; units += c.len_utf16(); here }).map_or(all.len(), |(i, _)| i)
        };
        Some(at(marked.start)..at(marked.end)).filter(|r| !r.is_empty())
    }
}

pub(crate) struct Written<K> {
    /// What has the words.
    pub of: K,
    pub field: Field,
    rows: Rc<RefCell<Vec<Row>>>,
    blink: Blink,
    /// Where a drag among them began.
    held: Rc<Cell<Option<usize>>>,
    _subs: Vec<Subscription>,
}

impl<K> Written<K> {
    /// The keyboard in a line of words, all of them chosen. Return is done with them.
    pub fn line<V: 'static>(of: K, words: &str, done: Done<V>, window: &mut Window, cx: &mut Context<V>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(words.to_string(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&field, window, move |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => done(this, Over::Done, window, cx),
            // A window put behind another's keeps what is being written in it.
            InputEvent::Blur if window.is_window_active() => done(this, Over::Left, window, cx),
            _ => cx.notify(),
        });
        let blink = Blink::default();
        let subs = vec![sub, Self::seen_by(&field, &blink, cx)];
        Written { of, field: Field::One(field), rows: Rc::default(), blink, held: Rc::default(), _subs: subs }
    }

    /// The same in words of several lines, where Return is one more of them.
    pub fn lines<V: 'static>(of: K, words: &str, whole: bool, done: Done<V>, window: &mut Window, cx: &mut Context<V>) -> Self {
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 40));
        field.update(cx, |s, cx| {
            let end = words.len();
            s.set_value(words.to_string(), window, cx);
            s.focus(window, cx);
            s.set_selected_range(if whole { 0 } else { end }..end, cx);
        });
        let sub = cx.subscribe_in(&field, window, move |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Blur if window.is_window_active() => done(this, Over::Left, window, cx),
            _ => cx.notify(),
        });
        let blink = Blink::default();
        let subs = vec![sub, Self::seen_by(&field, &blink, cx)];
        Written { of, field: Field::Many(field), rows: Rc::default(), blink, held: Rc::default(), _subs: subs }
    }

    /// Words a field of the view's own is being written in, which hears what it says itself.
    pub fn over<V: 'static>(of: K, field: Entity<TextareaState>, cx: &mut Context<V>) -> Self {
        let blink = Blink::default();
        let subs = vec![Self::seen_by(&field, &blink, cx)];
        Written { of, field: Field::Many(field), rows: Rc::default(), blink, held: Rc::default(), _subs: subs }
    }

    /// The place among the letters nearest a point.
    pub fn at(&self, p: Point<Pixels>) -> usize {
        hit(&self.rows.borrow(), p)
    }

    /// Whatever changes in the field is painted by the view.
    fn seen_by<V: 'static, S: 'static>(field: &Entity<S>, blink: &Blink, cx: &mut Context<V>) -> Subscription {
        let blink = blink.clone();
        cx.observe(field, move |_, _, cx| {
            blink.moved();
            cx.notify();
        })
    }

    pub fn typed(&self, cx: &App) -> String {
        self.field.value(cx)
    }

    /// The words as a line `room` wide has them. `wide` is how wide words are there.
    pub fn shown(&self, room: f32, wide: impl Fn(&str) -> f32, cx: &App) -> Shown {
        let all = self.field.value(cx);
        let (from, to) = seen(&all, self.field.range(cx).1, room, &wide);
        let part = &all[from..to];
        let lead = if part.is_empty() || part.starts_with(char::is_whitespace) { NONE } else { "" };
        let tail = if part.ends_with(char::is_whitespace) { NONE } else { "" };
        Shown { words: format!("{lead}{part}{tail}"), from, lead: lead.len(), len: part.len() }
    }

    /// The words are about to be painted: where each line of them is comes anew (`put`).
    pub fn anew(&self) {
        self.rows.borrow_mut().clear();
    }

    pub fn put(&self, row: Row) {
        self.rows.borrow_mut().push(row);
    }

    /// What is chosen lit over the words, whose letters show through it, and the caret in their ink.
    pub fn paint(&self, ink: Hsla, window: &mut Window, cx: &mut App) {
        // Light letters stand on a dark ground, where the theme's own light for this would not be seen.
        let light = ink.l > 0.85 && !cx.theme().mode.is_dark();
        self.paint_chosen(if light { ink.opacity(0.35) } else { cx.theme().selection }, window, cx);
        self.paint_caret(ink, window, cx);
    }

    fn paint_chosen(&self, ink: Hsla, window: &mut Window, cx: &mut App) {
        let (chosen, _) = self.field.range(cx);
        for r in self.rows.borrow().iter() {
            let (a, z) = (chosen.start.max(r.span.start), chosen.end.min(r.span.end));
            if a < z {
                block(r.stretch(r.x(a), r.x(z), CHOSEN), ink, window);
            }
        }
        if let Some(marked) = self.field.composed(window, cx) {
            for r in self.rows.borrow().iter() {
                let (a, z) = (marked.start.max(r.span.start), marked.end.min(r.span.end));
                if a < z {
                    let [_, _, end, start] = r.stretch(r.x(a), r.x(z), CARET);
                    let mut line = PathBuilder::stroke(px(1.));
                    line.move_to(start);
                    line.line_to(end);
                    if let Ok(line) = line.build() {
                        window.paint_path(line, cx.theme().foreground);
                    }
                }
            }
        }
    }

    fn paint_caret(&self, ink: Hsla, window: &mut Window, cx: &mut App) {
        let (chosen, caret) = self.field.range(cx);
        if !chosen.is_empty() {
            return;
        }
        let caret = self.field.composed(window, cx).map_or(caret, |r| r.end);
        let rows = self.rows.borrow();
        let Some(row) = row_of(&rows, caret).map(|n| &rows[n]) else { return };
        let x = row.x(caret);
        let (middle, size) = row.letters(caret);
        let tall = (size * CARET).min(row.tall.max(size));
        let at = row.block(x - 0.25, x + 1.25, middle - tall / 2., tall);
        if let Some(blink) = self.blink.caret(true, window) {
            blink.paint(ink, window, cx, move |ink, window| block(at, ink, window));
        }
    }

    /// What takes the presses and the keys, over the words: `area` of the view it is a child of, whose corner in the window is `origin`. `size` and `line` are the words', for the menu and the input methods to stand by them.
    #[allow(clippy::too_many_arguments)]
    pub fn layer<V: 'static>(&self, area: Bounds<Pixels>, size: Pixels, line: Pixels, done: Done<V>, cx: &mut Context<V>) -> AnyElement {
        let field = match &self.field {
            Field::One(f) => Input::new(f).in_place().text_center().into_any_element(),
            Field::Many(f) => lines(f, size, line.round().max(px(1.)), cx.theme().foreground).into_any_element(),
        };
        let one = matches!(self.field, Field::One(_));
        let step = |field: &Field, rows: &Rc<RefCell<Vec<Row>>>, down: bool, more: bool| {
            let (field, rows) = (field.clone(), rows.clone());
            move |cx: &mut App| {
                let (chosen, caret) = field.range(cx);
                let to = beside(&rows.borrow(), caret, down).unwrap_or(if down { field.value(cx).len() } else { 0 });
                let from = if !more { to } else if caret == chosen.start { chosen.end } else { chosen.start };
                field.choose(from, to, cx);
                cx.stop_propagation();
            }
        };
        let (up, down) = (step(&self.field, &self.rows, false, false), step(&self.field, &self.rows, true, false));
        let (more_up, more_down) = (step(&self.field, &self.rows, false, true), step(&self.field, &self.rows, true, true));
        let press = {
            let (field, rows, held) = (self.field.clone(), self.rows.clone(), self.held.clone());
            move |e: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let (at, all) = (hit(&rows.borrow(), e.position), field.value(cx));
                match e.click_count {
                    1 => {
                        let (chosen, caret) = field.range(cx);
                        let from = if !e.modifiers.shift { at } else if caret == chosen.start { chosen.end } else { chosen.start };
                        held.set(Some(from));
                        field.choose(from, at, cx);
                    }
                    2 => {
                        let word = crate::words::of_letter(&all, letter(&rows.borrow(), e.position));
                        field.choose(word.start, word.end, cx);
                    }
                    _ => field.choose(0, all.len(), cx),
                }
            }
        };
        let drag = {
            let (field, rows, held) = (self.field.clone(), self.rows.clone(), self.held.clone());
            canvas(|_, _, _| (), move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    let Some(from) = held.get().filter(|_| phase == DispatchPhase::Capture) else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        return held.set(None);
                    }
                    let to = hit(&rows.borrow(), e.position);
                    field.choose(from, to, cx);
                });
            })
        };
        let up_ = { let held = self.held.clone(); move |_: &MouseUpEvent, _: &mut Window, _: &mut App| held.set(None) };
        let mut whole = div().id("written-over").absolute().left(area.left()).top(area.top()).w(area.size.width).h(area.size.height).cursor_text().occlude();
        whole = whole.on_action(cx.listener(move |this, _: &Escape, window, cx| done(this, Over::Undone, window, cx)));
        if one {
            // Return ends with it, and is nothing to what is under it.
            whole = whole.on_action(|_: &Enter, _, _| {});
        } else {
            whole = whole.capture_action(move |_: &MoveUp, _, cx| up(cx)).capture_action(move |_: &MoveDown, _, cx| down(cx)).capture_action(move |_: &SelectUp, _, cx| more_up(cx)).capture_action(move |_: &SelectDown, _, cx| more_down(cx));
        }
        whole
            .text_size(size)
            .line_height(line)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(div().size_full().flex().flex_col().justify_center().overflow_hidden().opacity(0.).child(field))
            .child(drag.absolute().inset_0())
            .child(div().id("written-press").absolute().inset_0().cursor_text().on_mouse_down(MouseButton::Left, press).on_mouse_up(MouseButton::Left, up_))
            .into_any_element()
    }
}

fn block([a, b, c, d]: [Point<Pixels>; 4], ink: Hsla, window: &mut Window) {
    if a.y == b.y {
        return window.paint_quad(fill(Bounds::from_corners(a, c), ink));
    }
    let mut path = PathBuilder::fill();
    path.move_to(a);
    for p in [b, c, d] {
        path.line_to(p);
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

#[cfg(test)]
mod tests {
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    use super::*;

    fn rows(turn: f32) -> Vec<Row> {
        // Ten points a letter, two lines, the first going on into the second.
        let row = |from: usize, words: &str, y: f32| {
            let (sin, cos) = turn.sin_cos();
            Row::new(from, words, point(px(100. - y * sin), px(100. + y * cos)), turn, 20., 12., |i| i as f32 * 10.)
        };
        vec![row(0, "one two ", 0.), row(8, "three", 20.)]
    }

    #[test]
    fn a_press_finds_its_letter_whichever_way_the_words_go() {
        assert_eq!(hit(&rows(0.), point(px(131.), px(105.))), 3);
        assert_eq!(hit(&rows(0.), point(px(500.), px(130.))), 13);
        assert_eq!(hit(&rows(0.), point(px(0.), px(0.))), 0);
        // An axis' title goes up: along it is less of y.
        let up = rows(-std::f32::consts::FRAC_PI_2);
        assert_eq!(hit(&up, point(px(105.), px(69.))), 3);
        assert_eq!(hit(&up, point(px(130.), px(69.))), 11);
    }

    #[test]
    fn an_arrow_goes_to_the_line_beside() {
        let rows = rows(0.);
        assert_eq!((beside(&rows, 2, true), beside(&rows, 7, true), beside(&rows, 10, false)), (Some(10), Some(13), Some(2)));
        assert_eq!((beside(&rows, 2, false), beside(&rows, 10, true)), (None, None));
        // The end of a line that goes on is the next one's beginning.
        assert_eq!(row_of(&rows, 8), Some(1));
    }

    #[test]
    fn long_words_are_seen_round_the_caret() {
        let wide = |s: &str| s.chars().count() as f32 * 10.;
        let all = "a title far longer than its chart";
        assert_eq!(seen(all, 0, 100., &wide), (0, 10));
        assert_eq!(seen(all, 0, 1000., &wide), (0, all.len()));
        let (from, to) = seen(all, all.len(), 100., &wide);
        assert_eq!((from, to), (all.len() - 9, all.len()));
        let (from, to) = seen("每个季度的销售额都在这里", 18, 60., &wide);
        assert!(from <= 18 && 18 <= to && to - from <= 18, "{from} {to}");
    }

    #[test]
    fn a_caret_is_as_tall_as_the_letters_before_it() {
        let row = rows(0.)[0].clone().uneven(vec![(3, 14., 8.), (8, 10., 16.)]);
        assert_eq!((row.letters(0), row.letters(3), row.letters(4), row.letters(8)), ((14., 8.), (14., 8.), (10., 16.), (10., 16.)));
        let [a, _, c, _] = row.stretch(0., 30., CHOSEN);
        assert_eq!((a.y, c.y), (px(100.), px(120.)));
    }

    #[test]
    fn what_is_chosen_is_no_taller_than_its_letters() {
        let row = &rows(0.)[0];
        let [a, _, c, _] = row.stretch(0., 30., CHOSEN);
        assert!(c.y - a.y <= px(12. * CHOSEN) && a.y >= px(100.) && c.y <= px(120.));
    }
}
