//! A chart in three dimensions, turned where it stands by a round handle in its middle, as a model is (`parts/model3d`), or by figures in a card; and what its columns are: boxes, cylinders, cones or pyramids.

use gridcraft_model::{Chart, ChartEye, ChartKind, ColumnShape};
use gpui_component::Icon;
use serde_json::json;

use super::dialogs::{Then, Topic};
use super::form::{field, flag, key_of, line, switch, Held, Line, Part, Plan};
use super::objects::{Object, What};
use super::*;
use cursors::{Cursor, Pointer as _};
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::ribbon::row_on;
use crate::widgets::Lights as _;

/// The handle's side, and the least room a chart has for it.
const HANDLE: f32 = 34.;
const ROOM: f32 = 90.;
/// How far a point of the pointer's way turns it, in degrees.
const BY: f32 = 0.5;

/// One being turned: where it was taken hold of, how it was seen then, and how it is.
pub(super) struct Turning {
    of: Object,
    from: Point<Pixels>,
    was: ChartEye,
    now: ChartEye,
}

/// What a column can be, with what it is called and wears.
pub(super) const SHAPES: [(ColumnShape, &str, &str); 6] = [
    (ColumnShape::Box, phrase("Box|column"), "icons/cube.svg"),
    (ColumnShape::Cylinder, phrase("Cylinder"), "icons/cylinder.svg"),
    (ColumnShape::Cone, phrase("Full Cone"), "icons/cone-solid.svg"),
    (ColumnShape::ConeToMax, phrase("Partial Cone"), "icons/cone-solid.svg"),
    (ColumnShape::Pyramid, phrase("Full Pyramid"), "icons/pyramid.svg"),
    (ColumnShape::PyramidToMax, phrase("Partial Pyramid"), "icons/pyramid.svg"),
];

/// How an eye is after the pointer went so far: what is nearest goes with it.
fn turned(chart: &Chart, was: ChartEye, by: (f32, f32)) -> ChartEye {
    let mut c = chart.clone();
    let around = if was.straight { f32::from((i32::from(was.around) + 180).rem_euclid(360) as i16) - 180. } else { f32::from(was.around) };
    // With right angles it stops where nothing more of it would show.
    let around = around - by.0 * BY;
    let around = if was.straight { around.clamp(-90., 90.) } else { around };
    c.see(ChartEye { up: (f32::from(was.up) + by.1 * BY).round().clamp(-90., 90.) as i16, around: (around.round() as i32).rem_euclid(360) as u16, ..was });
    c.eye()
}

impl SheetPane {
    /// A chart as it is seen while it is turned.
    pub(super) fn chart_seen<'a>(&self, chart: &'a Chart) -> std::borrow::Cow<'a, Chart> {
        match self.turned_chart.as_ref().filter(|t| t.of == Object { what: What::Chart, id: chart.id }) {
            Some(t) => {
                let mut c = chart.clone();
                c.see(t.now);
                std::borrow::Cow::Owned(c)
            }
            None => std::borrow::Cow::Borrowed(chart),
        }
    }

    /// How a chart is seen while it is turned, by its number.
    pub(super) fn chart_turned(&self, id: u32) -> Option<ChartEye> {
        self.turned_chart.as_ref().filter(|t| t.of == Object { what: What::Chart, id }).map(|t| t.now)
    }

    /// The chart chosen, where it stands in a room that turns.
    fn deep_chart(&self) -> Option<(Object, &Chart)> {
        self.object.and_then(|o| Some((o, self.chart_of(o)?))).filter(|(_, c)| c.in_room())
    }

    pub(super) fn render_turn(&self, geo: &Geo, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (o, _) = self.deep_chart().filter(|_| self.also.is_empty() && self.titled.is_none())?;
        let b = self.object_box(geo, o)?;
        let (frame, half) = (self.frame.get(), px(HANDLE / 2.));
        let at = b.center();
        // Whole or not at all: it is over no head and past no edge.
        let held = self.turned_chart.is_some();
        let seen = at.x - half > px(geo.num_w) && at.y - half > px(geo.head_h) && at.x + half < frame.size.width && at.y + half < frame.size.height;
        if !held && (!seen || f32::from(b.size.width.min(b.size.height)) < ROOM || self.grab.is_some()) {
            return None;
        }
        let me = cx.entity();
        // Heard over the whole window while the button is held: a listener is put in as things are painted.
        let follow = held.then(|| {
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (on, off) = (me.clone(), me.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            cx.stop_propagation();
                            on.update(cx, |this, cx| if e.pressed_button == Some(MouseButton::Left) { this.turn_chart(e.position, cx) } else { this.turn_done(cx) });
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            off.update(cx, |this, cx| this.turn_done(cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        let handle = div()
            .id("sheet-chart-turn")
            .absolute()
            .left(at.x - half)
            .top(at.y - half)
            .size(px(HANDLE))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.popover.opacity(0.92))
            .border_1()
            .border_color(theme.border)
            .shadow(crate::widgets::float_shadow(theme))
            .occlude()
            .pointer(Cursor::Turn)
            .lights("sheet-chart-turn", theme.foreground.opacity(0.07))
            .child(Icon::default().path("icons/rotate.svg").with_size(px(18.)).text_color(theme.foreground))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        return this.form_at(Topic::of("chart-turn"), "sheet-chart-turn", e.position + point(px(HANDLE), px(-HANDLE / 2.)), window, cx);
                    }
                    let Some((of, c)) = this.deep_chart() else { return };
                    let eye = c.eye();
                    this.turned_chart = Some(Turning { of, from: e.position, was: eye, now: eye });
                    cx.notify();
                }),
            );
        Some(div().absolute().inset_0().children(follow).child(handle).into_any_element())
    }

    fn turn_chart(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(t) = self.turned_chart.as_ref() else { return };
        let Some(now) = self.chart_of(t.of).map(|c| turned(c, t.was, (f32::from(p.x - t.from.x), f32::from(p.y - t.from.y)))) else { return };
        if let Some(t) = self.turned_chart.as_mut().filter(|t| t.now != now) {
            t.now = now;
            cx.notify();
        }
    }

    fn turn_done(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.turned_chart.take() else { return };
        if t.now != t.was {
            self.run("chart.set", json!({"chart": t.of.id, "eye": {"up": t.now.up, "around": t.now.around}}), cx);
        }
        cx.notify();
    }

    /// What the columns of the chart chosen can be, for all its series.
    pub(super) fn shape_rows(&self, o: Object, c: &Chart) -> Vec<Entry> {
        let one = (1..c.series.len()).all(|i| c.shape_of(i) == c.shape_of(0)).then(|| c.shape_of(0));
        let mut rows: Vec<Entry> = SHAPES.iter().map(|(shape, words, icon)| row_on("chart.set", json!({"chart": o.id, "shape": shape.name()}), icon, t(words), one == Some(*shape))).collect();
        rows.extend([Entry::Rule, super::more::one("card:chart-series", "icons/adjustments-horizontal.svg", phrase("Format Data Series…"))]);
        rows
    }

    pub(super) fn plan_turn(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        match topic.kind {
            "chart-turn" => {
                let (_, c) = self.deep_chart()?;
                let (eye, pie) = (c.eye(), c.kind == ChartKind::Pie);
                let h = vec![
                    ("around", or("around", degrees(eye.around))),
                    ("up", or("up", degrees(eye.up))),
                    ("straight", or("straight", flag(eye.straight))),
                    // The file has twice the angle Excel shows.
                    ("lens", or("lens", degrees(super::strip::neat(f64::from(eye.lens) / 2.)))),
                    ("deep", or("deep", format!("{}%", eye.deep))),
                    ("own", or("own", flag(eye.high.is_none()))),
                    ("high", or("high", format!("{}%", eye.high.unwrap_or(100)))),
                ];
                let on = |key: &str| h.iter().any(|x| x.0 == key && !x.1.is_empty());
                let (straight, own) = (on("straight"), on("own"));
                let mut lines = vec![line(t("X Rotation"), vec![field("around")]), line(t("Y Rotation"), vec![field("up")])];
                if !pie {
                    let land = c.more.deep.is_none();
                    lines.extend((!land).then(|| line(t("Right Angle Axes"), vec![switch("straight")])));
                    lines.extend([
                        Line { off: straight, ..line(t("Perspective"), vec![field("lens")]) },
                        line(t("Depth (% of Base)"), vec![field("deep")]),
                        line(t("Autoscale"), vec![switch("own")]),
                        Line { off: own, ..line(t("Height (% of Base)"), vec![field("high")]) },
                    ]);
                }
                Some(Plan::new(phrase("Done"), h, lines).foot("usual", "icons/arrow-back-up.svg", phrase("Default Rotation")).wide(340., 150.))
            }
            "chart-series" => {
                let (_, c) = self.deep_chart().filter(|(_, c)| c.has_solids())?;
                let (mut h, mut lines) = (vec![], vec![]);
                for (i, s) in c.series.iter().enumerate().take(60) {
                    let k = key_of(format!("shape{i}"));
                    h.push((k, or(k, c.shape_of(i).name().into())));
                    lines.push(line(self.series_name(s, i), vec![Part::Choice { key: k, all: SHAPES.iter().map(|s| (SharedString::from(s.0.name()), t(s.1).into())).collect(), icon: "icons/chevron-down.svg" }]));
                }
                Some(Plan::new(phrase("Done"), h, lines).wide(380., 150.))
            }
            _ => None,
        }
    }

    pub(super) fn answer_turn(&mut self, topic: &Topic, act: &'static str, h: &Held, cx: &mut Context<Self>) -> Option<Then> {
        if !matches!(topic.kind, "chart-turn" | "chart-series") {
            return None;
        }
        let Some((o, c)) = self.deep_chart().map(|(o, c)| (o, c.clone())) else { return Some(Then::Close) };
        let said = |k: &str| h.get(k).map_or("", |s| s.as_str());
        if topic.kind == "chart-series" {
            self.mind();
            let ix = self.data.key().2;
            let shapes: Vec<ColumnShape> = (0..c.series.len()).map(|i| ColumnShape::of(said(key_of(format!("shape{i}")))).unwrap_or(c.shape_of(i))).collect();
            // All of them one shape is the chart's own.
            let one = shapes.first().copied().filter(|s| shapes.iter().all(|x| x == s));
            if let Some(b) = self.data.book_mut() {
                b.change("Format Data Series", |wb| {
                    let Some(c) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.charts.iter_mut().find(|c| c.id == o.id)) else { return false };
                    c.more.shape = one.unwrap_or(c.more.shape);
                    let all = c.more.shape;
                    c.series.iter_mut().zip(&shapes).for_each(|(s, shape)| s.more.shape = Some(*shape).filter(|s| *s != all));
                    true
                });
            }
            self.after(cx);
            return Some(Then::Close);
        }
        if act == "usual" {
            let eye = usual(&c);
            let held = [("around", degrees(eye.around)), ("up", degrees(eye.up)), ("straight", flag(eye.straight)), ("lens", degrees(super::strip::neat(f64::from(eye.lens) / 2.))), ("deep", format!("{}%", eye.deep)), ("own", flag(true)), ("high", "100%".into())];
            return Some(Then::Again(held.into_iter().collect()));
        }
        let number = |k: &str| crate::asking::number(said(k).trim().trim_end_matches(['°', '%'])).map(f64::from);
        let (Some(around), Some(up)) = (number("around"), number("up")) else { return Some(Then::Stay) };
        let mut eye = json!({"around": around, "up": up});
        if c.kind != ChartKind::Pie {
            let own = !said("own").is_empty();
            let (Some(lens), Some(deep), Some(high)) = (number("lens"), number("deep"), number("high").or(own.then_some(100.))) else { return Some(Then::Stay) };
            (eye["lens"], eye["deep"], eye["straight"]) = (json!(lens * 2.), json!(deep), json!(!said("straight").is_empty()));
            eye["high"] = if own { serde_json::Value::Null } else { json!(high) };
        }
        self.run("chart.set", json!({"chart": o.id, "eye": eye}), cx);
        Some(Then::Close)
    }
}

fn degrees(n: impl std::fmt::Display) -> String {
    format!("{n}°")
}

/// How Excel turns a new chart of its kind.
fn usual(c: &Chart) -> ChartEye {
    let land = c.more.deep.is_none();
    if c.kind == ChartKind::Pie {
        return ChartEye { up: 30, around: 0, straight: false, ..Default::default() };
    }
    ChartEye { straight: !land, ..Default::default() }
}

#[cfg(test)]
mod tests {
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_chart_goes_with_the_pointer_and_stops_at_its_ends() {
        let mut c = Chart { kind: ChartKind::ColumnClustered, ..Default::default() };
        c.more.deep = Some((15, 20));
        let was = c.eye();
        let to = turned(&c, was, (-40., 20.));
        assert_eq!((to.up, to.around, to.straight), (25, 40, true));
        // Past nothing, the other way, and no farther than its side.
        assert_eq!(turned(&c, was, (60., 0.)).around, 350);
        assert_eq!(turned(&c, was, (-900., 0.)).around, 90);
        assert_eq!(turned(&c, was, (900., 0.)).around, 270);
        // With no right angles it goes round and round.
        assert_eq!(turned(&c, ChartEye { straight: false, ..was }, (-700., 0.)).around, 10);
        // A pie lies between its side and its top.
        let mut pie = Chart { kind: ChartKind::Pie, ..Default::default() };
        pie.more.deep = Some((30, 0));
        assert_eq!((turned(&pie, pie.eye(), (0., 400.)).up, turned(&pie, pie.eye(), (20., 0.)).around), (80, 350));
    }
}
