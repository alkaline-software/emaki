//! Form controls put on a sheet and set: the tool that has the nine of them, one drawn by a drag, its words written in place, its card (Format Control), and the groups that have one among them. How one is drawn and pressed is in `controls.rs`.

use gridcraft_core::CellRef;
use gridcraft_model::{AnchorMode, Control, ControlKind, Tie};
use serde_json::{json, Value};

use super::dialogs::{done, is, said, Then, Topic};
use super::form::{field, flag, line, pick, switch, Held, Plan};
use super::more::one;
use super::objects::{Object, Place4, What};
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::ribbon::{call, menu, named, Hue, Set, Tool};

/// The nine, as Excel for Mac has them on its Developer page: the engine's word, the icon and the name.
const KINDS: [(&str, ControlKind, &str, &str); 9] = [
    ("button", ControlKind::Button, "icons/form-button.svg", phrase("Button")),
    ("check", ControlKind::Check, "icons/checkbox.svg", phrase("Check Box")),
    ("option", ControlKind::Option, "icons/circle-dot.svg", phrase("Option Button")),
    ("group", ControlKind::Group, "icons/form-group.svg", phrase("Group Box")),
    ("label", ControlKind::Label, "icons/tag.svg", phrase("Label")),
    ("list", ControlKind::List, "icons/form-list.svg", phrase("List Box")),
    ("drop", ControlKind::Drop, "icons/form-drop.svg", phrase("Combo Box")),
    ("spin", ControlKind::Spin, "icons/form-spin.svg", phrase("Spinner|control")),
    ("scroll", ControlKind::Scroll, "icons/form-scroll.svg", phrase("Scroll Bar")),
];

const PICKS: [(&str, &str); 3] = [("single", phrase("Single|selection")), ("multi", phrase("Multi|selection")), ("extend", phrase("Extend|selection"))];
const STANDS: [(&str, &str); 3] = [("moveAndSize", phrase("Move and size with cells")), ("moveOnly", phrase("Move but don't size with cells")), ("absolute", phrase("Don't move or size with cells"))];

/// Less than this it was a press, and the control is as large as Excel makes one.
const DRAWN: f32 = 5.;

pub(super) fn has_words(kind: ControlKind) -> bool {
    matches!(kind, ControlKind::Button | ControlKind::Check | ControlKind::Option | ControlKind::Group | ControlKind::Label)
}

impl SheetPane {
    /// The tool with the nine kinds, on the page Insert. The kind in the hand is ticked, and chosen again it is put away.
    pub(super) fn forms_tool(&self) -> Tool<Self> {
        let rows = KINDS.iter().map(|(key, kind, icon, words)| Entry::Choice { id: format!("ctl-make={key}").into(), icon, label: t(words).into(), picture: false, chosen: self.controls.making == Some(*kind) }).collect();
        menu("sheet-forms", "icons/form.svg", phrase("Form Controls"), rows).lit(self.controls.making.is_some())
    }

    /// The choices of the menus, `ctl-` before each.
    pub(super) fn control_act(&mut self, act: &str, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(kind) = act.strip_prefix("make=").and_then(|key| KINDS.iter().find(|k| k.0 == key)).map(|k| k.1) {
            if self.held_still(cx) {
                return;
            }
            self.controls.making = (self.controls.making != Some(kind)).then_some(kind);
            self.choose_object(None, cx);
            window.focus(&self.focus_handle(cx), cx);
            return cx.notify();
        }
        if act == "format" {
            if let Some(o) = self.control_meant() {
                self.open_form(Topic::at("control", o.id as usize), under, window, cx);
            }
        }
    }

    /// Whether the sheet lets its objects be as they are and no other way, which is said.
    fn held_still(&self, cx: &mut Context<Self>) -> bool {
        let still = self.data.book().is_some_and(|b| b.sheet().is_protected() && !b.sheet().protection.as_ref().is_some_and(|p| p.objects));
        if still {
            self.say(t("This sheet is protected."), cx);
        }
        still
    }

    pub(super) fn control_of(&self, o: Object) -> Option<&Control> {
        self.data.book()?.sheet().controls.iter().find(|c| o.what == What::Control && c.id == o.id)
    }

    /// The control a menu or a key is about: the one chosen, or the one of a group that was pressed.
    fn control_meant(&self) -> Option<Object> {
        let o = self.object?;
        match o.what {
            What::Control => Some(o),
            What::Tie => self.controls.within.filter(|w| w.what == What::Control && self.tie_of(w.id).is_some_and(|t| t.id == o.id)),
            _ => None,
        }
    }

    // -- drawn by a drag

    /// A point of the window on the sheet, from the first cell's corner, in the sheet's points.
    fn on_sheet_at(&self, p: Point<Pixels>) -> (f32, f32) {
        let (geo, b) = (self.geo(), self.frame.get());
        let (x, y) = ((f32::from(p.x - b.left()) - geo.num_w) as f64, (f32::from(p.y - b.top()) - geo.head_h) as f64);
        ((self.place_under(&geo, true, x).0 / geo.k).max(0.) as f32, (self.place_under(&geo, false, y).0 / geo.k).max(0.) as f32)
    }

    pub(super) fn draw_begin(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) -> Option<Grab> {
        self.controls.making?;
        let (x, y) = self.on_sheet_at(p);
        self.controls.drawing = Some([x, y, 0., 0.]);
        cx.notify();
        Some(Grab::Draw { from: (x, y) })
    }

    pub(super) fn draw_to(&mut self, from: (f32, f32), p: Point<Pixels>, square: bool, cx: &mut Context<Self>) {
        let (x, y) = self.on_sheet_at(p);
        let (mut w, mut h) = ((x - from.0).abs(), (y - from.1).abs());
        if square {
            (w, h) = (w.max(h), w.max(h));
        }
        self.controls.drawing = Some([if x < from.0 { (from.0 - w).max(0.) } else { from.0 }, if y < from.1 { (from.1 - h).max(0.) } else { from.1 }, w, h]);
        cx.notify();
    }

    /// Let go: the control is made where it was drawn, and is the one chosen.
    pub(super) fn draw_done(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (Some(kind), Some(place)) = (self.controls.making.take(), self.controls.drawing.take()) else { return };
        cx.notify();
        let Some((key, _, _, words)) = KINDS.iter().find(|k| k.1 == kind) else { return };
        let mut with = self.anchor_said(place, true);
        if place[2].max(place[3]) < DRAWN {
            // A press alone: as large as one is made, and as wide as its words ask for.
            let (_, (wide, high), base) = gridcraft_engine::cmd::controls::fresh(kind);
            let mut wide = wide;
            if has_words(kind) {
                let words = format!("{} 00", t(words));
                let run = TextRun { len: words.len(), font: font(super::controls::FACE), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(words.into(), px(super::controls::letters(&base)), &[run], None);
                let beside = 200. - super::controls::words_room(&base, (200., high * super::fit::DOT))[2];
                wide = wide.max((f32::from(line.width()) + beside + 6.) / super::fit::DOT);
            }
            (with["width"], with["height"]) = (json!(wide), json!(high));
        }
        with["kind"] = json!(key);
        with["words"] = json!(t(words));
        if let Some(id) = self.run("control.make", with, cx).and_then(|v| v["id"].as_u64()) {
            self.choose_object(Some(Object { what: What::Control, id: id as u32 }), cx);
        }
    }

    /// The control in the hand put away. Whether there was one.
    pub(super) fn draw_off(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.controls.making.take().is_some();
        self.controls.drawing = None;
        if was {
            if matches!(self.grab, Some(Grab::Draw { .. })) {
                self.grab = None;
            }
            cx.notify();
        }
        was
    }

    /// One being drawn, as it will be.
    pub(super) fn drawn_so_far(&self) -> Option<(Control, Place4)> {
        let (kind, place) = (self.controls.making?, self.controls.drawing?);
        if place[2].max(place[3]) < DRAWN {
            return None;
        }
        let (_, _, base) = gridcraft_engine::cmd::controls::fresh(kind);
        let words = if has_words(kind) { KINDS.iter().find(|k| k.1 == kind).map(|k| t(k.3).to_string()).unwrap_or_default() } else { String::new() };
        Some((Control { words, across: kind == ControlKind::Scroll && place[2] > place[3], ..base }, place))
    }

    /// Where something stands, as the engine is told it. `moves`: it ends in the cell it ends in.
    pub(super) fn anchor_said(&self, [x, y, w, h]: Place4, moves: bool) -> Value {
        let geo = self.geo();
        let (col, row) = (geo.col_at(x as f64 * geo.k), geo.row_at(y as f64 * geo.k));
        let dot = super::fit::DOT;
        let at = geo.kept(x);
        let (dx, dy) = (at - geo.filed.as_ref().map_or(0., |f| f.start(col) as f32), (y - (geo.y(row) / geo.k) as f32) / dot);
        let (w, h) = (if moves { geo.kept(x + w) - at } else { w / dot }, h / dot);
        json!({"at": CellRef::new(row, col).a1(), "dx": dx, "dy": dy, "width": w, "height": h})
    }

    // -- a group with a control in it

    pub(super) fn tie(&self, o: Object) -> Option<&Tie> {
        self.data.book()?.sheet().ties.iter().find(|t| o.what == What::Tie && t.id == o.id)
    }

    /// The group an object is in.
    pub(super) fn tie_of(&self, id: u32) -> Option<&Tie> {
        self.data.book()?.sheet().ties.iter().find(|t| t.of.contains(&id))
    }

    /// The object, or the group it is in.
    pub(super) fn whole_of(&self, o: Object) -> Object {
        self.tie_of(o.id).map_or(o, |t| Object { what: What::Tie, id: t.id })
    }

    /// What a group is of; of anything else, itself.
    pub(super) fn parts_of(&self, o: Object) -> Vec<Object> {
        match self.tie(o) {
            Some(tie) => tie.of.iter().filter_map(|id| self.by_number(*id)).collect(),
            None => vec![o],
        }
    }

    pub(super) fn by_number(&self, id: u32) -> Option<Object> {
        let s = self.data.book()?.sheet();
        let what = if s.controls.iter().any(|x| x.id == id) {
            What::Control
        } else if s.shapes.iter().any(|x| x.id == id) {
            What::Shape
        } else if s.images.iter().any(|x| x.id == id) {
            What::Image
        } else if s.charts.iter().any(|x| x.id == id) {
            What::Chart
        } else if s.slicers.iter().any(|x| x.id == id) {
            What::Slicer
        } else {
            return None;
        };
        Some(Object { what, id })
    }

    // -- its page and its card

    pub(super) fn control_page(&self) -> Vec<Set<Self>> {
        let Some(o) = self.object else { return Vec::new() };
        let mut all = vec![];
        if let Some(c) = self.control_of(o) {
            all.push(named(
                Hue::Look,
                vec![
                    call("sheet-control-format", "icons/settings-2.svg", phrase("Format Control"), |this: &mut Self, w, cx| this.control_act("format", "sheet-control-format", w, cx)).short(phrase("Format|control")),
                    call("sheet-control-write", "icons/square-letter-a.svg", phrase("Edit Text"), |this: &mut Self, w, cx| this.object_act("write", w, cx)).live(has_words(c.kind)),
                ],
            ));
        }
        all.extend(self.arrange(o));
        all
    }

    /// The right press's rows that are a control's own.
    pub(super) fn control_rows(&self) -> Vec<Entry> {
        self.control_meant().map(|_| vec![one("ctl-format", "icons/settings-2.svg", phrase("Format Control…"))]).unwrap_or_default()
    }

    pub(super) fn plan_control(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        if topic.kind != "control" {
            return None;
        }
        let b = self.data.book()?;
        let c = b.sheet().controls.iter().find(|c| c.id as usize == topic.at)?;
        let says = b.wb().control_says(b.ix(), c);
        let mut had: Held = Held::new();
        let mut lines = vec![];
        let mut put = |key: &'static str, first: String| {
            had.insert(key, held.and_then(|h| h.get(key).cloned()).unwrap_or(first));
        };
        // The options of one choice have one cell.
        let link = c.link.clone().or_else(|| b.sheet().options_with(c.id).into_iter().find_map(|id| b.sheet().controls.iter().find(|x| x.id == id)?.link.clone()));
        let linked = |lines: &mut Vec<super::form::Line>| lines.push(line(t("Cell link"), vec![field("link")]));
        match c.kind {
            ControlKind::Check | ControlKind::Option => {
                put("value", says.to_string());
                put("link", link.unwrap_or_default());
                let all: &[(&str, &'static str)] = if c.kind == ControlKind::Check { &[("0", phrase("Unchecked")), ("1", phrase("Checked")), ("2", phrase("Mixed"))] } else { &[("0", phrase("Unchecked")), ("1", phrase("Checked"))] };
                lines.push(line(t("Value"), vec![pick("value", all)]));
                linked(&mut lines);
            }
            ControlKind::Spin | ControlKind::Scroll => {
                for (key, words, n) in [("value", phrase("Current value"), says), ("min", phrase("Minimum value"), c.min), ("max", phrase("Maximum value"), c.max), ("step", phrase("Incremental change"), c.step), ("page", phrase("Page change"), c.page)] {
                    // A spinner has no page to go by.
                    if key == "page" && c.kind == ControlKind::Spin {
                        continue;
                    }
                    put(key, n.to_string());
                    lines.push(line(t(words), vec![field(key)]));
                }
                put("link", link.unwrap_or_default());
                linked(&mut lines);
            }
            ControlKind::List | ControlKind::Drop => {
                put("source", c.source.clone().unwrap_or_default());
                put("link", link.unwrap_or_default());
                lines.push(line(t("Input range"), vec![field("source")]));
                linked(&mut lines);
                if c.kind == ControlKind::Drop {
                    put("lines", c.lines.to_string());
                    lines.push(line(t("Drop down lines"), vec![field("lines")]));
                } else {
                    put("pick", if !c.several { "single" } else if c.extend { "extend" } else { "multi" }.into());
                    lines.push(line(t("Selection type"), vec![pick("pick", &PICKS)]));
                }
            }
            ControlKind::Button | ControlKind::Label | ControlKind::Group => {}
        }
        if !matches!(c.kind, ControlKind::Button | ControlKind::Label) {
            put("deep", flag(!c.flat));
            lines.push(line(t("3-D shading"), vec![switch("deep")]));
        }
        put("stand", match c.anchor.mode { AnchorMode::MoveAndSize => "moveAndSize", AnchorMode::MoveOnly => "moveOnly", AnchorMode::Absolute => "absolute" }.into());
        put("prints", flag(!c.unprinted));
        lines.push(line(t("Object positioning"), vec![pick("stand", &STANDS)]));
        lines.push(line(t("Print object"), vec![switch("prints")]));
        let mut plan = Plan::new(phrase("Done"), vec![], lines).wide(510., 160.);
        plan.held = had;
        Some(plan)
    }

    pub(super) fn answer_control(&mut self, topic: &Topic, act: &'static str, h: &Held, cx: &mut Context<Self>) -> Option<Then> {
        if topic.kind != "control" {
            return None;
        }
        if act != "done" || self.held_still(cx) {
            return Some(Then::Close);
        }
        let b = self.data.book()?;
        let c = b.sheet().controls.iter().find(|c| c.id as usize == topic.at)?.clone();
        let says = b.wb().control_says(b.ix(), &c);
        let mut with = json!({"id": c.id, "prints": is(h, "prints"), "mode": said(h, "stand")});
        if h.contains_key("deep") {
            with["flat"] = json!(!is(h, "deep"));
        }
        for key in ["link", "source"] {
            if let Some(v) = h.get(key) {
                with[key] = json!(v);
            }
        }
        if let Some(v) = h.get("pick") {
            with["pick"] = json!(v);
        }
        for key in ["value", "min", "max", "step", "page", "lines"] {
            let Some(v) = h.get(key) else { continue };
            let Some(n) = v.trim().parse::<f64>().ok() else {
                self.say(t("Enter a whole number from 0 to 30,000."), cx);
                return Some(Then::Stay);
            };
            // A value nobody touched is the cell's to say.
            if key != "value" || n as i64 != says {
                with[key] = if n.fract() == 0. { json!(n as i64) } else { json!(n) };
            }
        }
        if with["value"].is_f64() {
            self.say(t("Enter a whole number from 0 to 30,000."), cx);
            return Some(Then::Stay);
        }
        Some(done(self.run("control.format", with, cx).is_some()))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    /// Every kind the tool offers is one the engine makes, under its own icon.
    #[test]
    fn every_kind_offered_is_made() {
        let mut s = gridcraft_engine::Session::new();
        s.new_workbook();
        for (key, kind, ..) in KINDS {
            let id = s.execute("control.make", json!({"kind": key, "words": "Words"})).unwrap()["id"].as_u64().unwrap();
            let c = s.active().unwrap().wb.sheets[0].controls.iter().find(|c| u64::from(c.id) == id).cloned().unwrap();
            assert_eq!((c.kind, c.words.starts_with("Words")), (kind, has_words(kind)));
        }
        let icons: std::collections::HashSet<&str> = KINDS.iter().map(|k| k.2).collect();
        assert_eq!(icons.len(), KINDS.len());
    }
}
