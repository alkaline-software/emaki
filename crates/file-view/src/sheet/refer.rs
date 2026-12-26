//! A cell's address in a card, given by pressing or dragging on the sheet: while a field that takes one has the keyboard, the grid and the sheets' names beside it are not behind the card, and a press there writes what was pressed in the field. The cells have a marching edge, as Excel draws it, and those of another sheet are named with it; the card does what it does from the sheet it was opened on.

use std::ops::Range;
use std::time::Duration;

use super::data::a1;
use super::tools::Asked;
use super::*;

/// What a field takes of the cells pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Takes {
    /// Several, a comma between them.
    list: bool,
    /// Written as a formula: `=$A$1`, and among others in one.
    formula: bool,
    /// Written where the caret is, whatever is about it.
    free: bool,
    /// Another sheet's too.
    sheets: bool,
    /// The sheet is named even where it is the card's own.
    named: bool,
    /// Whole rows alone, or whole columns.
    lines: Option<Lines>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lines {
    Rows,
    Cols,
}

const ONE: Takes = Takes { list: false, formula: false, free: false, sheets: false, named: false, lines: None };
const MANY: Takes = Takes { list: true, ..ONE };
const ANY: Takes = Takes { sheets: true, ..ONE };
const RULE: Takes = Takes { formula: true, sheets: true, ..ONE };

/// A field of one of the two kinds of card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Field {
    Form(&'static str),
    Asked(usize),
}

/// What is being given to a field, and where the card was opened.
#[derive(Default)]
pub(super) struct Refer {
    /// The field of the card out that had the keyboard last, where it takes cells.
    field: Option<(Field, Takes)>,
    /// What was last pressed: the bytes it is in the field as, its sheet, and its corners.
    given: Option<(Range<usize>, usize, (u32, u32), (u32, u32))>,
    /// The sheet the card is about, once another is turned to.
    home: Option<usize>,
}

/// What a line of a card of options takes, by the card and its key.
fn of_form(kind: &str, held: &super::form::Held, key: &str) -> Option<Takes> {
    let is = |k: &str, v: &str| held.get(k).is_some_and(|w| w == v);
    Some(match (kind, key) {
        ("solver", "goal") => ONE,
        ("solver", "by") => MANY,
        ("solver", "with") => Takes { free: true, ..ONE },
        ("allow", "f1" | "f2") => RULE,
        ("control", "link" | "source") => ANY,
        ("name", "to") => Takes { named: true, ..RULE },
        ("scenario", "cells") | ("scenario-sum", "cells") => MANY,
        ("what-if", "range" | "row" | "col") => ONE,
        ("gather", "of") => Takes { list: true, ..ANY },
        ("gather", "to") | ("cut", "to") | ("study", "out") => ONE,
        ("study", key) if key.starts_with("input") || key.starts_with("range") => ONE,
        ("page", "area") => MANY,
        ("page", "rows") => Takes { lines: Some(Lines::Rows), ..ONE },
        ("page", "cols") => Takes { lines: Some(Lines::Cols), ..ONE },
        ("edit-ranges", "to") => MANY,
        ("rule", "cells") => MANY,
        ("rule", "a" | "b") if is("kind", "value") || is("kind", "formula") => RULE,
        _ => return None,
    })
}

/// The same for a card of fields, by what is asked and which of them it is.
fn of_asked(what: &Asked, n: usize) -> Option<Takes> {
    Some(match (what, n) {
        (Asked::Name, 1) | (Asked::Goal, 0 | 2) | (Asked::TableCells, 0) | (Asked::Forecast, 0 | 1) => ONE,
        (Asked::Spark(_), 0) | (Asked::ChartData | Asked::PivotSource, 0) | (Asked::Terms, 0 | 1) => ANY,
        (Asked::Spark(_), 1) => ONE,
        (Asked::Offers, 0) | (Asked::Between(_), _) => RULE,
        (Asked::Stand(kind), _) if *kind != "contains" => RULE,
        _ => return None,
    })
}

/// A block as a field says it.
fn told(g: Rg, takes: Takes, sheet: Option<&str>) -> String {
    let g = match takes.lines {
        Some(Lines::Rows) => Rg { c0: 0, c1: ALL, ..g },
        Some(Lines::Cols) => Rg { r0: 0, r1: ALL, ..g },
        None => g,
    };
    let block = a1(g);
    format!("{}{}", sheet.unwrap_or_default(), if takes.formula { super::tools::pinned(&block) } else { block })
}

/// What a field holds once a block is given to it, and which bytes of it are the block. `given` is what the last press put there, whose place this takes while the pointer is held; `more` has a list go on.
fn put(text: &str, chosen: Range<usize>, given: Option<Range<usize>>, block: &str, takes: Takes, more: bool) -> (String, Range<usize>) {
    let at = |r: Range<usize>, before: &str| {
        let from = r.start + before.len();
        (format!("{}{before}{block}{}", &text[..r.start], &text[r.end..]), from..from + block.len())
    };
    if let Some(r) = given.filter(|r| text.get(r.clone()).is_some()) {
        return at(r, "");
    }
    let end = text.trim_end().len();
    let open = text[..end].ends_with([',', ';']);
    if takes.list && end > 0 && (open || more) {
        return at(end..text.len(), if open { " " } else { ", " });
    }
    if takes.free {
        return at(chosen, "");
    }
    if takes.formula {
        // In a formula that waits for one it goes where the caret is, and in the place of what is chosen in it.
        let before = text.get(..chosen.start).map(str::trim_end).unwrap_or_default();
        if text.starts_with('=') && before.len() > 1 && before.ends_with(['=', '+', '-', '*', '/', '^', '&', '(', ',', ':', '<', '>', ';']) {
            return at(chosen, "");
        }
        return at(0..text.len(), "=");
    }
    at(0..text.len(), "")
}

impl SheetPane {
    /// The field of the card out that has the keyboard, or had it before a press beside it, and what it takes.
    fn refer_field(&self) -> Option<(Field, Takes)> {
        self.refer.field.filter(|(f, _)| match f {
            Field::Form(key) => self.form.as_ref().is_some_and(|x| x.fields.contains_key(key)),
            Field::Asked(n) => self.asked.as_ref().is_some_and(|c| c.fields.len() > *n),
        })
    }

    fn refer_input(&self, field: Field) -> Option<Entity<InputState>> {
        match field {
            Field::Form(key) => self.form.as_ref()?.fields.get(key).cloned(),
            Field::Asked(n) => self.asked.as_ref()?.fields.get(n).map(|(_, f)| f.clone()),
        }
    }

    /// Which field takes cells now, told at every draw. A field typed in since has its press let go of.
    pub(super) fn refer_sync(&mut self, window: &Window, cx: &App) {
        if self.form.is_none() && self.asked.is_none() {
            self.refer = Refer::default();
            return;
        }
        let on = |f: &Entity<InputState>| f.read(cx).focus_handle(cx).is_focused(window);
        let mut now = None;
        let mut other = false;
        if self.data.book().is_some() {
            if let Some(f) = &self.form {
                let held = &f.held;
                if let Some((key, _)) = f.fields.iter().find(|(_, x)| on(x)) {
                    now = of_form(f.topic.kind, held, key).map(|t| (Field::Form(key), t));
                    other = now.is_none();
                }
            } else if let Some(c) = &self.asked {
                if let Some(n) = c.fields.iter().position(|(_, x)| on(x)) {
                    now = of_asked(&c.what, n).map(|t| (Field::Asked(n), t));
                    other = now.is_none();
                }
            }
        }
        if other {
            (self.refer.field, self.refer.given) = (None, None);
        } else if now.is_some() && now != self.refer.field {
            (self.refer.field, self.refer.given) = (now, None);
        }
        // What was pressed is no longer what it says.
        if let (Some((field, takes)), Some((r, ix, from, to))) = (self.refer.field, self.refer.given.clone()) {
            let says = self.refer_input(field).map(|f| f.read(cx).value().to_string()).unwrap_or_default();
            let block = told(Rg::of(from, to), takes, None);
            if !says.get(r).is_some_and(|w| w.ends_with(&block)) {
                self.refer.given = None;
            }
            let _ = ix;
        }
    }

    pub(super) fn refers(&self) -> bool {
        self.refer_field().is_some()
    }

    /// What of the window is not behind the card: the grid, and under it the sheets' names where another sheet's cells will do.
    pub(super) fn refer_room(&self, window: &Window) -> Option<Bounds<Pixels>> {
        let (_, takes) = self.refer_field()?;
        let grid = self.frame.get();
        let several = self.data.book().is_some_and(|b| b.wb().sheets.len() > 1);
        let foot = if takes.sheets && several { window.viewport_size().height } else { grid.bottom() };
        Some(Bounds::from_corners(grid.origin, point(grid.right(), foot)))
    }

    /// A press on the grid while a field waits for cells. Whether it was given to one.
    pub(super) fn refer_press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, takes)) = self.refer_field() else { return false };
        let (r, c) = self.nearest(e.position);
        let (from, to) = match self.hit_at(e.position) {
            Hit::Col(c) => ((0, c), (ALL, c)),
            Hit::Row(r) => ((r, 0), (r, ALL)),
            Hit::None | Hit::Bars(..) | Hit::Gutter => return true,
            _ => ((r, c), (r, c)),
        };
        let from = match &self.refer.given {
            Some((_, ix, first, _)) if e.modifiers.shift && *ix == self.data.key().2 => *first,
            _ => from,
        };
        if !e.modifiers.shift {
            self.refer.given = None;
        }
        self.refer_to(from, to, takes.list && e.modifiers.secondary(cx), window, cx);
        self.grab = (to.0 != ALL && to.1 != ALL).then_some(Grab::Refer(from.0, from.1));
        true
    }

    /// The block from one cell to another written in the field.
    pub(super) fn refer_to(&mut self, from: (u32, u32), to: (u32, u32), more: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, takes)) = self.refer_field() else { return };
        let Some(input) = self.refer_input(field) else { return };
        let ix = self.data.key().2;
        let Some(b) = self.data.book() else { return };
        let mut g = Rg::of(from, to);
        // Merged cells are one, named by the first of them.
        if from == to {
            if let Some(m) = b.sheet().merge_at(gridcraft_core::CellRef::new(from.0, from.1)) {
                g = Rg::of((m.start.row, m.start.col), (m.start.row, m.start.col));
            }
        }
        let away = self.refer.home.is_some_and(|h| h != ix);
        let sheet = (takes.named || away).then(|| super::names::sheet(&b.sheet().name));
        let block = told(g, takes, sheet.as_deref());
        let given = self.refer.given.as_ref().map(|(r, ..)| r.clone());
        let (text, chosen) = (input.read(cx).value().to_string(), input.read(cx).selected_range());
        let (text, at) = put(&text, chosen, given, &block, takes, more);
        let end = at.end;
        input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        self.refer.given = Some((at, ix, (g.r0, g.c0), (g.r1, g.c1)));
        cx.notify();
    }

    /// Another sheet turned to with a card out: the field keeps the keyboard, and the card its own sheet.
    pub(super) fn refer_away(&mut self, was: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = self.refer_field() else { return };
        self.refer.home.get_or_insert(was);
        if let Some(input) = self.refer_input(field) {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    /// The card's own sheet again, before it does what it does or goes.
    pub(super) fn refer_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refer.given = None;
        if let Some(home) = self.refer.home.take().filter(|h| self.data.key().2 != *h) {
            self.refer.field = None;
            self.show_sheet(home, window, cx);
        }
    }

    /// The marching edge of what was last pressed, over the grid.
    pub(super) fn refer_edge(&self, geo: &Geo, theme: &gpui_component::Theme) -> Option<AnyElement> {
        let (_, ix, from, to) = self.refer.given.as_ref().filter(|_| self.refers())?;
        if *ix != self.data.key().2 {
            return None;
        }
        let n = self.data.dims();
        let end = |v: u32, n: u32| if v == ALL { n.saturating_sub(1) } else { v };
        let (a, z) = (self.cell_box(geo, from.0, from.1), self.cell_box(geo, end(to.0, n.0), end(to.1, n.1)));
        let b = a.union(&z);
        let (ink, ground) = (theme.primary, theme.background);
        Some(
            div()
                .absolute()
                .top(px(geo.head_h))
                .left(px(geo.num_w))
                .right_0()
                .bottom_0()
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |at, _, window, cx| {
                            let clip = window.content_mask();
                            crate::ambient::paint_live(window, cx, move |window, _| {
                                let phase = crate::ambient::phase(Duration::from_millis(600));
                                window.with_content_mask(Some(clip.clone()), |window| marching(at, phase, ink, ground, window));
                            })
                        },
                    )
                    .absolute()
                    .left(b.left() - px(geo.num_w))
                    .top(b.top() - px(geo.head_h))
                    .w(b.size.width)
                    .h(b.size.height),
                )
                .into_any_element(),
        )
    }
}

/// Dashes that go round a box, `phase` of one of them on: a light edge under them, so they are seen on any ground.
fn marching(b: Bounds<Pixels>, phase: f32, ink: Hsla, ground: Hsla, window: &mut Window) {
    const ON: f32 = 5.;
    const OFF: f32 = 4.;
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    window.paint_quad(outline(b, ground, BorderStyle::Solid).border_widths(px(2.)));
    let mut quad = |x: f32, y: f32, w: f32, h: f32| window.paint_quad(fill(Bounds::new(b.origin + point(px(x), px(y)), size(px(w), px(h))), ink));
    // Along the top, down the right, back along the foot and up the left, as one line.
    let sides = [(w, 0), (h, 1), (w, 2), (h, 3)];
    let mut gone = -(1. - phase) * (ON + OFF);
    for (long, side) in sides {
        let mut at = gone;
        while at < long {
            let (from, to) = (at.max(0.), (at + ON).min(long));
            if to > from {
                match side {
                    0 => quad(from, 0., to - from, 2.),
                    1 => quad(w - 2., from, 2., to - from),
                    2 => quad(w - to, h - 2., to - from, 2.),
                    _ => quad(0., h - to, 2., to - from),
                }
            }
            at += ON + OFF;
        }
        gone = at - (ON + OFF) - long;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn cells_go_where_the_field_wants_them() {
        let cell = |r, c| Rg::of((r, c), (r, c));
        assert_eq!(told(Rg::of((0, 0), (4, 1)), ONE, None), "A1:B5");
        assert_eq!(told(cell(1, 1), RULE, Some("Data!")), "Data!$B$2");
        assert_eq!(told(cell(2, 1), Takes { lines: Some(Lines::Rows), ..ONE }, None), "3:3");
        // One field, one address, whatever it held.
        assert_eq!(put("B2", 2..2, None, "C3", ONE, false), ("C3".into(), 0..2));
        assert_eq!(put("", 0..0, None, "$A$1:$A$5", RULE, false), ("=$A$1:$A$5".into(), 1..10));
        // A list goes on after a comma, or with ⌘.
        assert_eq!(put("A1:A3,", 6..6, None, "C1", MANY, false), ("A1:A3, C1".into(), 7..9));
        assert_eq!(put("A1:A3", 5..5, None, "C1", MANY, true), ("A1:A3, C1".into(), 7..9));
        assert_eq!(put("A1:A3", 5..5, None, "C1", MANY, false), ("C1".into(), 0..2));
        // A drag has the place of its own press.
        assert_eq!(put("A1:A3, C1", 9..9, Some(7..9), "C1:D4", MANY, true), ("A1:A3, C1:D4".into(), 7..12));
        // Among others in a formula, and in the place of one that waits for nothing.
        assert_eq!(put("=SUM(", 5..5, None, "$B$2", RULE, false), ("=SUM($B$2".into(), 5..9));
        assert_eq!(put("=$A$1", 5..5, None, "$B$2", RULE, false), ("=$B$2".into(), 1..5));
        assert_eq!(put(" <= 5", 0..0, None, "B2", Takes { free: true, ..ONE }, false), ("B2 <= 5".into(), 0..2));
    }
}
