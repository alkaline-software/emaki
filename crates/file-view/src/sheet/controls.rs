//! Form controls over the cells: boxes to tick, options, bars, lists and buttons. How one is made up is said once, in pieces the window and the paper both draw; what a press on a piece does goes into the cell the control is linked to.

use gridcraft_core::CellRef;
use gridcraft_model::{Control, ControlKind, Workbook};
use serde_json::json;

use super::*;
use crate::ribbon::row_on;

/// What of a control is pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Knob {
    Tick,
    Less,
    More,
    PageLess,
    PageMore,
    /// The part of a bar that is dragged.
    Thumb,
    /// A row of a list, from 1.
    Row(u32),
    Open,
    Push,
}

/// What a piece is drawn in: the sheet's own ground and ink, the ink pale, and the color of what is chosen with what is written on it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Tone {
    Ground,
    Ink,
    Line,
    Soft,
    Face,
    Shade,
    Accent,
    OnAccent,
}

/// A piece of a control, where it stands in the control's own frame, in points of the sheet.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Piece {
    Block { at: [f32; 4], round: f32, ground: Option<Tone>, edge: Option<Tone> },
    /// In the middle of its room, or from its left.
    Words { at: [f32; 4], text: String, middle: bool, tone: Tone },
    /// Points joined, filled or as a line this wide.
    Drawn { points: Vec<(f32, f32)>, wide: Option<f32>, tone: Tone },
}

/// What Excel for Mac writes a control's words in, where its file says nothing else, and the rows of a list.
pub(super) const FACE: &str = "Lucida Grande";
const SIZE: f32 = 13.;
const LIST: f32 = 12.;
const BOX: f32 = 13.;
/// How far past its frame the words beside a box may go before they are broken: Excel's do, whose frames are measured by other letters.
pub(super) const PAST: f32 = 10.;
/// How tall a line of words is, by their size.
pub(super) const TALL: f32 = 1.25;
/// How tall a row of a list is, and how wide the bar beside it.
const ROW: f32 = 16.;
const BAR: f32 = 12.;

/// How large a control's words are, in points of the sheet.
pub(super) fn letters(c: &Control) -> f32 {
    if super::forms::has_words(c.kind) { c.size.unwrap_or(SIZE) } else { LIST }
}

/// Where a control's words stand in its frame: beside its box, in the line of a group's, or over all of it.
pub(super) fn words_room(c: &Control, (w, h): (f32, f32)) -> [f32; 4] {
    match c.kind {
        ControlKind::Check | ControlKind::Option => {
            let from = BOX.min(h - 2.).max(6.) + 6.;
            [from, 0., (w - from).max(0.), h]
        }
        ControlKind::Group => [9., 0., (w - 18.).max(0.), (letters(c) * TALL).min(h)],
        ControlKind::Button => [4., 0., (w - 8.).max(0.), h],
        _ => [2., 0., (w - 4.).max(0.), h],
    }
}

/// The words of a control in lines no wider than `wide`, as many as `tall` has room for and one at least. `measure` is how wide words are drawn.
pub(super) fn in_lines(text: &str, wide: f32, tall: f32, high: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let room = ((high + 1.) / tall).floor().max(1.) as usize;
    let mut out: Vec<String> = vec![];
    for line in text.lines() {
        if out.len() >= room {
            break;
        }
        if measure(line) <= wide {
            out.push(line.to_string());
            continue;
        }
        // A word goes to the next line whole, and a letter of a script with no spaces by itself.
        let mut now = String::new();
        for word in line.split_inclusive(|c: char| c.is_whitespace() || c as u32 > 0x2E7F) {
            if !now.is_empty() && measure(format!("{now}{word}").trim_end()) > wide {
                out.push(std::mem::take(&mut now).trim_end().to_string());
            }
            now.push_str(word);
        }
        out.push(now.trim_end().to_string());
    }
    out.truncate(room);
    out
}

/// The pieces of a control, and what is pressed where. `rows` are a list's, of which `first` is the topmost shown.
pub(super) fn pieces(c: &Control, says: i64, rows: &[String], first: usize, (w, h): (f32, f32)) -> (Vec<Piece>, Vec<([f32; 4], Knob)>) {
    let (mut out, mut knobs) = (vec![], vec![]);
    let words = |at, text: &str, middle, tone| Piece::Words { at, text: text.to_string(), middle, tone };
    let block = |at, round, ground, edge| Piece::Block { at, round, ground, edge };
    // A pointer in the middle of a button: up, right, down, left.
    let arrow = |[x, y, w, h]: [f32; 4], way: u8| {
        let (cx, cy, s) = (x + w / 2., y + h / 2., (w.min(h) * 0.24).clamp(2., 4.));
        let (a, b) = (s * 0.55, s);
        let points = match way {
            0 => vec![(cx - b, cy + a), (cx, cy - a), (cx + b, cy + a)],
            1 => vec![(cx - a, cy - b), (cx + a, cy), (cx - a, cy + b)],
            2 => vec![(cx - b, cy - a), (cx, cy + a), (cx + b, cy - a)],
            _ => vec![(cx + a, cy - b), (cx - a, cy), (cx + a, cy + b)],
        };
        Piece::Drawn { points, wide: Some(1.3), tone: Tone::Ink }
    };
    let whole = [0., 0., w, h];
    // The shade of depth: the upper and left sides of what is let into the sheet, a second time and paler.
    let deep = |[x, y, w, h]: [f32; 4]| (!c.flat).then(|| Piece::Drawn { points: vec![(x + 1.5, y + h - 2.), (x + 1.5, y + 1.5), (x + w - 2., y + 1.5)], wide: Some(1.), tone: Tone::Shade });
    match c.kind {
        ControlKind::Check | ControlKind::Option => {
            let side = BOX.min(h - 2.).max(6.);
            let (x, y) = (2., (h - side) / 2.);
            let on = says != 0;
            let round = if c.kind == ControlKind::Option { side / 2. } else { 3. };
            out.push(block([x, y, side, side], round, Some(if on { Tone::Accent } else { Tone::Ground }), Some(if on { Tone::Accent } else { Tone::Line })));
            if !on && c.kind == ControlKind::Check {
                out.extend(deep([x, y, side, side]));
            }
            if c.kind == ControlKind::Option && on {
                let dot = side * 0.38;
                out.push(block([x + (side - dot) / 2., y + (side - dot) / 2., dot, dot], dot / 2., Some(Tone::OnAccent), None));
            } else if on {
                let points = if says == 2 { vec![(0.27, 0.5), (0.73, 0.5)] } else { vec![(0.25, 0.52), (0.43, 0.7), (0.76, 0.31)] };
                out.push(Piece::Drawn { points: points.into_iter().map(|(a, b)| (x + a * side, y + b * side)).collect(), wide: Some(1.6), tone: Tone::OnAccent });
            }
            out.push(words(words_room(c, (w, h)), &c.words, false, Tone::Ink));
            knobs.push((whole, Knob::Tick));
        }
        ControlKind::Spin => {
            out.push(block(whole, 3., Some(Tone::Face), Some(Tone::Line)));
            let (more, less) = ([0., 0., w, h / 2.], [0., h / 2., w, h / 2.]);
            out.push(block([0., h / 2. - 0.5, w, 1.], 0., Some(Tone::Line), None));
            out.extend([arrow(more, 0), arrow(less, 2)]);
            knobs.extend([(more, Knob::More), (less, Knob::Less)]);
        }
        ControlKind::Scroll => {
            // Along itself, whichever way it lies.
            let (long, thick) = if c.across { (w, h) } else { (h, w) };
            let turn = |a: f32, len: f32| if c.across { [a, 0., len, thick] } else { [0., a, thick, len] };
            let end = thick.min(long / 3.);
            out.push(block(whole, 3., Some(Tone::Soft), Some(Tone::Line)));
            let (less, more) = (turn(0., end), turn(long - end, end));
            out.extend([arrow(less, if c.across { 3 } else { 0 }), arrow(more, if c.across { 1 } else { 2 })]);
            let room = (long - 2. * end).max(0.);
            let thumb = (room * 0.18).clamp(8., 40.).min(room);
            let part = if c.max > c.min { ((says - c.min) as f32 / (c.max - c.min) as f32).clamp(0., 1.) } else { 0. };
            let at = end + (room - thumb) * part;
            knobs.extend([(less, Knob::Less), (more, Knob::More), (turn(end, at - end), Knob::PageLess), (turn(at + thumb, end + room - at - thumb), Knob::PageMore), (turn(at, thumb), Knob::Thumb)]);
            let [x, y, a, b] = turn(at, thumb);
            out.push(block([x + 1.5, y + 1.5, (a - 3.).max(1.), (b - 3.).max(1.)], 2.5, Some(Tone::Ground), Some(Tone::Line)));
        }
        ControlKind::List => {
            out.push(block(whole, 2., Some(Tone::Ground), Some(Tone::Line)));
            out.extend(deep(whole));
            let fits = shown_rows(h);
            let bar = if rows.len() > fits { BAR } else { 0. };
            for (i, row) in rows.iter().enumerate().skip(first).take(fits) {
                let at = [1., 1. + (i - first) as f32 * ROW, (w - 2. - bar).max(0.), ROW.min(h - 2.)];
                let on = if c.several { c.picked.contains(&(i as u32 + 1)) } else { says == i as i64 + 1 };
                if on {
                    out.push(block(at, 0., Some(Tone::Accent), None));
                }
                out.push(words([at[0] + 4., at[1], (at[2] - 6.).max(0.), at[3]], row, false, if on { Tone::OnAccent } else { Tone::Ink }));
                knobs.push((at, Knob::Row(i as u32 + 1)));
            }
            if bar > 0. {
                let part = fits as f32 / rows.len() as f32;
                let (long, most) = ((h - 6.) * part, (rows.len() - fits) as f32);
                out.push(block([w - 6., 3. + (h - 6. - long) * (first as f32 / most).min(1.), 3., long], 1.5, Some(Tone::Line), None));
            }
        }
        ControlKind::Drop => {
            out.push(block(whole, 3., Some(Tone::Ground), Some(Tone::Line)));
            out.extend(deep(whole));
            let button = [w - 18_f32.min(w), 0., 18_f32.min(w), h];
            if let Some(row) = usize::try_from(says - 1).ok().and_then(|i| rows.get(i)) {
                out.push(words([5., 0., (w - 24.).max(0.), h], row, false, Tone::Ink));
            }
            out.push(arrow(button, 2));
            knobs.push((whole, Knob::Open));
        }
        ControlKind::Button => {
            out.push(block(whole, 4., Some(Tone::Face), Some(Tone::Line)));
            out.push(words(words_room(c, (w, h)), &c.words, true, Tone::Ink));
            knobs.push((whole, Knob::Push));
        }
        ControlKind::Group => {
            // Its words stand in its upper side.
            let at = words_room(c, (w, h));
            let top = (at[3] / 2.).floor();
            out.push(block([0., top, w, (h - top).max(0.)], 4., None, Some(Tone::Line)));
            out.extend(deep([0., top, w, (h - top).max(0.)]));
            out.push(words(at, &c.words, false, Tone::Ink));
        }
        // From the top, as Excel has them.
        ControlKind::Label => out.push(words(words_room(c, (w, h)), &c.words, false, Tone::Ink)),
    }
    (out, knobs)
}

fn shown_rows(h: f32) -> usize {
    (((h - 2.) / ROW) as usize).max(1)
}

/// The rows a list offers: what the cells it is of show.
pub(super) fn rows_of(wb: &Workbook, sheet: usize, c: &Control) -> Vec<String> {
    let Some((at, r)) = c.source.as_deref().and_then(|s| wb.area_of(sheet, s)) else { return vec![] };
    let Some(s) = wb.sheet(at) else { return vec![] };
    let last = s.used_range().map_or(r.start.row, |u| u.end.row).min(r.end.row).min(r.start.row + 4_000);
    (r.start.row..=last).map(|row| gridcraft_engine::display::cell_text(wb, s, CellRef::new(row, r.start.col))).collect()
}

/// What is kept of the controls between two drawings.
#[derive(Default)]
pub(super) struct Controls {
    /// Where each part was drawn last.
    spots: RefCell<Vec<(u32, Knob, Bounds<Pixels>)>>,
    /// The row a list begins with.
    along: RefCell<HashMap<u32, usize>>,
    /// What is held down, and which press it is: a later one ends the going on of an earlier.
    held: Option<(u32, Knob)>,
    turn: usize,
    /// What the workbook was before it, with how far the bar dragged was.
    since: Option<(data::Mark, i64)>,
    /// The kind in the hand, to be drawn on the sheet, and where it is being drawn.
    pub(super) making: Option<ControlKind>,
    pub(super) drawing: Option<super::objects::Place4>,
    /// ⌘ is held, or it is a right press: what is under the pointer is chosen, not pressed.
    pub(super) reach: bool,
    /// The one of a group a right press was on.
    pub(super) within: Option<super::objects::Object>,
}

impl SheetPane {
    pub(super) fn controls_begin(&self) {
        self.controls.spots.borrow_mut().clear();
    }

    pub(super) fn control_at(&self, p: Point<Pixels>) -> Option<(u32, Knob)> {
        self.controls.spots.borrow().iter().rev().find(|s| s.2.contains(&p)).map(|s| (s.0, s.1))
    }

    fn control(&self, id: u32) -> Option<(&Control, i64)> {
        let b = self.data.book()?;
        let c = b.sheet().controls.iter().find(|c| c.id == id)?;
        Some((c, b.wb().control_says(b.ix(), c)))
    }

    /// A control given a value, one step with the others of the same press.
    fn control_set(&mut self, id: u32, with: serde_json::Value, cx: &mut Context<Self>) -> bool {
        let mut with = with;
        with["id"] = json!(id);
        self.run("control.set", with, cx).is_some()
    }

    pub(super) fn control_press(&mut self, id: u32, knob: Knob, p: Point<Pixels>, cx: &mut Context<Self>) -> Option<Grab> {
        let (c, says) = self.control(id).map(|(c, n)| (c.clone(), n))?;
        self.controls.turn += 1;
        self.controls.held = Some((id, knob));
        self.controls.since = self.data.book().map(|b| (b.mark(), says));
        cx.notify();
        match knob {
            Knob::Tick => {
                // An option pressed again stays chosen.
                let value = if c.kind == ControlKind::Option { 1 } else { i64::from(says == 0) };
                if value != says {
                    self.control_set(id, json!({ "value": value }), cx);
                }
            }
            Knob::Row(n) if c.several => {
                let mut picked = c.picked.clone();
                match picked.iter().position(|x| *x == n) {
                    Some(at) => drop(picked.remove(at)),
                    None => picked.push(n),
                }
                picked.sort_unstable();
                self.control_set(id, json!({ "picked": picked }), cx);
            }
            Knob::Row(n) => {
                self.control_set(id, json!({ "value": n }), cx);
            }
            Knob::Open => {
                let b = self.controls.spots.borrow().iter().find(|s| s.0 == id).map(|s| s.2)?;
                let rows = self.data.book().map(|b| rows_of(b.wb(), b.ix(), &c)).unwrap_or_default();
                let rows = rows.into_iter().enumerate().map(|(i, w)| row_on("control.set", json!({"id": id, "value": i + 1}), "icons/tag.svg", w, says == i as i64 + 1)).collect();
                self.menus.show_under("sheet", b, rows);
                self.menus.no_more_than(c.lines as usize);
                return None;
            }
            Knob::Less | Knob::More | Knob::PageLess | Knob::PageMore => {
                if self.control_step(id, knob, cx) {
                    self.control_goes_on(cx);
                }
            }
            Knob::Thumb | Knob::Push => {}
        }
        Some(Grab::Knob { id, from: (p.x.into(), p.y.into()) })
    }

    /// One step of a bar or a spinner. Whether it could go.
    fn control_step(&mut self, id: u32, knob: Knob, cx: &mut Context<Self>) -> bool {
        let Some((c, says)) = self.control(id) else { return false };
        let by = match knob {
            Knob::Less => -c.step,
            Knob::More => c.step,
            Knob::PageLess => -c.page,
            Knob::PageMore => c.page,
            _ => return false,
        };
        let to = (says + by).clamp(c.min, c.max.max(c.min));
        to != says && self.control_set(id, json!({ "value": to }), cx)
    }

    /// Held down it goes on by itself, while the pointer is on it.
    fn control_goes_on(&mut self, cx: &mut Context<Self>) {
        let turn = self.controls.turn;
        cx.spawn(async move |this, cx| {
            let mut wait = 380;
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
                wait = 60;
                let goes = this.update(cx, |this, cx| {
                    let Some((id, knob)) = this.controls.held.filter(|_| this.controls.turn == turn && matches!(this.grab, Some(Grab::Knob { .. }))) else { return false };
                    let on = this.pointer.is_none_or(|p| this.control_at(p) == Some((id, knob)));
                    !on || this.control_step(id, knob, cx)
                });
                if !goes.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The part of a bar dragged along it.
    pub(super) fn control_drag(&mut self, id: u32, from: (f32, f32), p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((_, Knob::Thumb)) = self.controls.held else { return };
        let Some(was) = self.controls.since.as_ref().map(|s| s.1) else { return };
        let Some((c, says)) = self.control(id).map(|(c, n)| (c.clone(), n)) else { return };
        let k = self.geo().k as f32;
        let (w, h) = (c.anchor.width * fit::DOT, c.anchor.height * fit::DOT);
        let (long, thick, by) = if c.across { (w, h, f32::from(p.x) - from.0) } else { (h, w, f32::from(p.y) - from.1) };
        let room = (long - 2. * thick.min(long / 3.)).max(1.);
        let free = (room - (room * 0.18).clamp(8., 40.).min(room)).max(1.);
        let to = (was + (by / k / free * (c.max - c.min) as f32).round() as i64).clamp(c.min, c.max.max(c.min));
        if to != says {
            self.control_set(id, json!({ "value": to }), cx);
        }
    }

    /// Let go of: all that one press did is one step.
    pub(super) fn control_done(&mut self) {
        self.controls.held = None;
        if let (Some((since, _)), Some(b)) = (self.controls.since.take(), self.data.book_mut()) {
            b.gather(since);
        }
    }

    /// A wheel over a list goes through its rows, where there are more than it shows. Whether it did.
    pub(super) fn control_wheel(&mut self, p: Point<Pixels>, dy: f32, cx: &mut Context<Self>) -> bool {
        let Some((id, Knob::Row(_))) = self.control_at(p) else { return false };
        let Some((c, _)) = self.control(id) else { return false };
        let rows = self.data.book().map_or(0, |b| rows_of(b.wb(), b.ix(), c).len());
        let most = rows.saturating_sub(shown_rows(c.anchor.height * fit::DOT));
        if most == 0 {
            return false;
        }
        let mut along = self.controls.along.borrow_mut();
        let now = along.entry(id).or_default();
        let by = if dy.abs() < 1. { 0 } else { (dy.abs() / 20.).ceil() as usize };
        *now = if dy < 0. { (*now + by).min(most) } else { now.saturating_sub(by) };
        drop(along);
        cx.notify();
        true
    }

    /// A control drawn in `p`, with what of it is pressed where.
    pub(super) fn paint_control(&self, c: &Control, p: Bounds<Pixels>, k: f32, theme: &gpui_component::Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let seen = window.content_mask().bounds;
        let pointer = window.mouse_position();
        let (w, h) = (f32::from(p.size.width) / k, f32::from(p.size.height) / k);
        if w < 1. || h < 1. {
            return;
        }
        let face = SharedString::from(c.face.clone().unwrap_or_else(|| FACE.into()));
        let family = crate::office_faces::family(&face, window).unwrap_or_else(|| theme.font_family.clone());
        let tone = |t: Tone| match t {
            Tone::Ground => theme.background,
            Tone::Ink => theme.foreground,
            Tone::Line => theme.foreground.opacity(0.38),
            Tone::Soft => theme.background.blend(theme.foreground.opacity(0.07)),
            Tone::Face => theme.background.blend(theme.foreground.opacity(0.05)),
            Tone::Shade => theme.foreground.opacity(0.16),
            Tone::Accent => theme.primary,
            Tone::OnAccent => theme.primary_foreground,
        };
        // One that is chosen is moved, and not pressed.
        let own = super::objects::Object { what: super::objects::What::Control, id: c.id };
        let still = self.controls.making.is_some() || self.chosen_objects().contains(&self.whole_of(own));
        // While its words are written they are painted as they are typed, and the caret among them.
        let written = self.inside.as_ref().filter(|w| w.of == own);
        let typed = written.map(|w| {
            w.anew();
            Control { words: w.typed(cx), ..c.clone() }
        });
        let c = typed.as_ref().unwrap_or(c);
        {
            let rows = if matches!(c.kind, ControlKind::List | ControlKind::Drop) { rows_of(b.wb(), b.ix(), c) } else { vec![] };
            let says = b.wb().control_says(b.ix(), c);
            let first = *self.controls.along.borrow_mut().entry(c.id).or_insert_with(|| (says.max(0) as usize).saturating_sub(shown_rows(h)));
            let first = first.min(rows.len().saturating_sub(shown_rows(h)));
            let (drawn, knobs) = pieces(c, says, &rows, first, (w, h));
            let room = |[x, y, w, h]: [f32; 4]| Bounds::new(point(p.left() + px(x * k), p.top() + px(y * k)), size(px(w * k), px(h * k)));
            let past = if matches!(c.kind, ControlKind::Check | ControlKind::Option) { PAST * k } else { 0. };
            let all = p.dilate(px(1.));
            window.with_content_mask(Some(ContentMask { bounds: Bounds::new(all.origin, size(all.size.width + px(past), all.size.height)) }), |window| {
                // The words of a frame stand in a gap of its line.
                let gap = |window: &mut Window, at: Bounds<Pixels>, wide: Pixels| {
                    window.paint_quad(fill(Bounds::new(point(at.left() - px(3. * k), at.top()), size(wide + px(6. * k), at.size.height)), theme.background));
                };
                let lit = |window: &mut Window| {
                    // What is under the pointer lights whole, and deeper while it is held.
                    let Some((at, knob)) = knobs.iter().map(|(at, knob)| (room(*at), *knob)).find(|(at, _)| at.contains(&pointer) && seen.contains(&pointer)) else { return };
                    let held = self.controls.held == Some((c.id, knob));
                    if !matches!(knob, Knob::Tick | Knob::PageLess | Knob::PageMore) && (self.grab.is_none() || held) {
                        window.paint_quad(fill(at, theme.foreground.opacity(if held { 0.14 } else { 0.06 })).corner_radii(px(3. * k)));
                    }
                };
                for piece in &drawn {
                    match piece {
                        Piece::Block { at, round, ground, edge } => {
                            let mut quad = fill(room(*at), ground.map_or(gpui::transparent_black(), tone)).corner_radii(px(round * k));
                            if let Some(edge) = edge {
                                quad = quad.border_widths(px(1.)).border_color(tone(*edge));
                            }
                            window.paint_quad(quad);
                        }
                        Piece::Words { at, text, middle, tone: ink } => {
                            let at = room(*at);
                            let size = letters(c) * k;
                            let tall = px(size * TALL);
                            let shape = |line: &str, window: &Window| {
                                let run = TextRun { len: line.len(), font: font(family.clone()), color: tone(*ink), background_color: None, underline: None, strikethrough: None };
                                window.text_system().shape_line(line.to_string().into(), px(size), &[run], None)
                            };
                            let lines = in_lines(text, f32::from(at.size.width) + past, tall.into(), at.size.height.into(), |line| shape(line, window).width().into());
                            let mut y = if c.kind == ControlKind::Label { at.top() } else { at.center().y - tall * lines.len() as f32 / 2. };
                            if let (Some(written), true) = (written, lines.is_empty()) {
                                let x = if *middle { at.center().x } else { at.left() };
                                written.put(crate::naming::Row::new(0, "", point(x, at.center().y - tall / 2.), 0., tall.into(), size, |_| 0.));
                            }
                            let mut from = 0;
                            for words in lines {
                                let line = shape(&words, window);
                                if c.kind == ControlKind::Group && line.width() > px(0.) {
                                    gap(window, at, line.width());
                                }
                                let x = if *middle { (at.center().x - line.width() / 2.).max(at.left()) } else { at.left() };
                                window.with_content_mask(Some(ContentMask { bounds: Bounds::new(at.origin, gpui::size(at.size.width + px(past), at.size.height)) }), |window| {
                                    let _ = line.paint(point(x, y), tall, TextAlign::Left, None, window, cx);
                                });
                                if let Some(written) = written {
                                    // With the spaces after it, which are typed and not drawn.
                                    from += c.words[from..].find(&words).unwrap_or(0);
                                    let end = from + words.len();
                                    let end = end + c.words[end..].chars().take_while(|c| *c == ' ').count();
                                    let whole = &c.words[from..end];
                                    written.put(crate::naming::Row::new(from, whole, point(x, y), 0., tall.into(), size, |i| shape(&whole[..i], window).width().into()));
                                    from = end + usize::from(c.words[end..].starts_with('\n'));
                                }
                                y += tall;
                            }
                        }
                        Piece::Drawn { points, wide, tone: ink } => {
                            let mut path = wide.map_or_else(PathBuilder::fill, |w| PathBuilder::stroke(px((w * k).max(1.))));
                            for (i, (x, y)) in points.iter().enumerate() {
                                let at = point(p.left() + px(x * k), p.top() + px(y * k));
                                if i == 0 { path.move_to(at) } else { path.line_to(at) }
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, tone(*ink));
                            }
                        }
                    }
                }
                if !still {
                    lit(window);
                }
                if let Some(written) = written {
                    written.paint(theme.foreground, window, cx);
                }
            });
            self.controls.spots.borrow_mut().extend(knobs.into_iter().map(|(at, knob)| (c.id, knob, room(at).intersect(&seen))));
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn control(kind: ControlKind) -> Control {
        Control { id: 1, kind, words: "Words".into(), min: 0, max: 100, step: 1, page: 10, ..Default::default() }
    }

    /// A workbook of Excel's with one of each kind: what is pressed goes into its cell and into the file, options are one choice, undo takes it back, rows put in carry them, and an untouched one is written as it was.
    #[test]
    fn the_controls_of_a_file_work_and_are_kept() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/sheet/controls.xlsx");
        let open = |bytes: &[u8]| gridcraft_engine::io::open_bytes("controls.xlsx", bytes).unwrap().0;
        let bytes = std::fs::read(file).unwrap();
        let mut s = gridcraft_engine::Session::default();
        s.add_document(gridcraft_engine::DocState::new(open(&bytes), None, "controls".into()));
        // By the numbers of their shapes in the file.
        let of = |wb: &Workbook, file: u32| wb.sheet(0).unwrap().controls.iter().find(|c| c.file == file).cloned().unwrap();
        let says = |wb: &Workbook, id| wb.control_says(0, &of(wb, id));
        let saved = |wb: &Workbook| gridcraft_xlsx::write_xlsx(wb).unwrap();
        let wb = s.active().unwrap().wb.clone();
        assert_eq!(wb.sheet(0).unwrap().controls.len(), 10);
        assert_eq!(of(&wb, 1025).words, "Tick me");
        assert_eq!(open(&saved(&wb)).sheet(0).unwrap().controls, wb.sheet(0).unwrap().controls);
        let mut run = |id: &str, with: serde_json::Value| {
            s.execute(id, with).unwrap();
            s.active().unwrap().wb.clone()
        };
        run("control.set", json!({"id": of(&wb, 1027).id, "value": 1}));
        run("control.set", json!({"id": of(&wb, 1025).id, "value": 0}));
        run("control.set", json!({"id": of(&wb, 1029).id, "value": 900}));
        let was = of(&wb, 1032).anchor.cell.row;
        let now = run("home.insertRows", json!({"rows": "1:2"}));
        for wb in [(*now).clone(), open(&saved(&now))] {
            assert_eq!((says(&wb, 1026), says(&wb, 1027), says(&wb, 1025), says(&wb, 1029)), (0, 1, 0, 50));
            assert_eq!((of(&wb, 1025).value, of(&wb, 1029).link.as_deref()), (0, Some("$H$6")));
            assert_eq!(of(&wb, 1032).anchor.cell.row, was + 2);
        }
        for _ in 0..4 {
            run("edit.undo", json!({}));
        }
        let back = run("control.set", json!({"id": of(&wb, 1030).id, "value": 3}));
        assert_eq!((says(&back, 1026), says(&back, 1025), says(&back, 1030)), (1, 1, 3));
        assert_eq!(rows_of(&back, 0, &of(&back, 1031)), ["Red", "Green", "Blue", "White"]);
    }

    /// What is pressed of a control stands inside it, and a bar's part that is dragged goes from its beginning to its end.
    #[test]
    fn what_is_pressed_stands_in_the_control() {
        let rows: Vec<String> = (0..20).map(|n| n.to_string()).collect();
        for kind in [ControlKind::Check, ControlKind::Option, ControlKind::Spin, ControlKind::Scroll, ControlKind::List, ControlKind::Drop, ControlKind::Button] {
            for frame in [(200., 20.), (20., 200.), (9., 9.), (60., 70.)] {
                for across in [true, false] {
                    let c = Control { across, ..control(kind) };
                    let (_, knobs) = pieces(&c, 50, &rows, 3, frame);
                    assert!(!knobs.is_empty());
                    for ([x, y, w, h], knob) in knobs {
                        assert!(x >= -0.01 && y >= -0.01 && w >= -0.01 && h >= -0.01 && x + w <= frame.0 + 0.01 && y + h <= frame.1 + 8., "{kind:?} {knob:?} {:?}", [x, y, w, h]);
                    }
                }
            }
        }
        let thumb = |says| pieces(&Control { across: true, ..control(ControlKind::Scroll) }, says, &[], 0, (200., 20.)).1.into_iter().find(|k| k.1 == Knob::Thumb).unwrap().0;
        assert_eq!(thumb(0)[0], 20.);
        assert!((thumb(100)[0] + thumb(100)[2] - 180.).abs() < 0.01);
    }
}
