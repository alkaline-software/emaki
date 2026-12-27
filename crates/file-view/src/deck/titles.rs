//! A chart's titles written over where they are on the slide: the chart's own, and its axes'. The slide is drawn with what is typed in their place, by what draws it when it is only read, and the caret is painted among the letters it has there.

use std::cell::RefCell;

use deckcraft_engine::geom::{Affine, Point as At2, Rect};
use deckcraft_model::chart::{Chart, ChartType};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{ColorRef, Fill};
use deckcraft_model::text::{Align, Anchor as Stand, Bullet, TextBody};
use deckcraft_text::{NoFields, Opts, TextLayout};
use gridcraft_chart::{ChartData, ChartKind, HAlign, LegendPos, Measure, Prim, SeriesData, VAlign};

use super::*;
use crate::naming::chart::{find, written, Title, TITLES};
use crate::naming::{Over, Row, Shown, Written};

/// The deck with a title as it is typed, by the deck and the words it was made of.
type Typed = RefCell<Option<(Arc<Presentation>, String, Arc<Presentation>)>>;

#[derive(Default)]
pub(super) struct Titles {
    pub(super) over: Option<Written<(ShapeId, Title)>>,
    /// Pressed on in a chart that was chosen: let go where it was, it is the title's words that are meant.
    down: Option<(ShapeId, Title, Point<Pixels>)>,
    typed: Typed,
    /// Whether what is written is something else than the chart says.
    pub(super) new: std::cell::Cell<bool>,
}

/// Words as the drawing of a chart sets them (`deckcraft-render`'s own `chart.rs`).
fn words(text: &str, size: f64, align: Align) -> TextBody {
    let mut body = TextBody::from_text(text);
    (body.body.inset_l, body.body.inset_r, body.body.inset_t, body.body.inset_b) = (Some(0.), Some(0.), Some(0.), Some(0.));
    (body.body.anchor, body.body.wrap) = (Some(Stand::Top), Some(false));
    for p in &mut body.paragraphs {
        (p.props.align, p.props.bullet, p.props.margin_left, p.props.indent) = (Some(align), Some(Bullet::None), Some(0.), Some(0.));
        for run in &mut p.runs {
            (run.props.size, run.props.bold) = (Some(size), Some(false));
            run.props.fill = Some(Fill::solid(ColorRef::rgb(deckcraft_color::Rgba::BLACK)));
        }
    }
    body
}

fn laid(ctx: &Ctx, text: &str, size: f64, align: Align, rect: Rect) -> TextLayout {
    let body = words(text, size, align);
    let shape = Shape { text: Some(body.clone()), ..Default::default() };
    deckcraft_text::layout(ctx, &shape, &body, &Opts { rect, fields: &NoFields, prompt_color: None, no_shrink: true })
}

struct Set<'a>(&'a Ctx<'a>);

impl Measure for Set<'_> {
    fn text_width(&self, text: &str, size: f32, _: bool) -> f32 {
        let l = laid(self.0, text, size as f64, Align::Left, Rect::new(0., 0., 1e5, 1e3));
        l.lines.iter().map(|l| l.edges.iter().map(|e| e.1).fold(0., f64::max)).fold(0., f64::max) as f32
    }
}

/// How much larger than a workbook's a chart's words are on a slide, by the size its parts name.
fn size_by(c: &Chart) -> f64 {
    let Some(raw) = &c.raw else { return 4. / 3. };
    let named = |words: &str| words.split_once("sz=\"")?.1.split_once('"')?.0.parse::<f64>().ok().filter(|v| (100.0..=40_000.).contains(v)).map(|v| v / 900.);
    let part = |part: &str| {
        let at = raw.find(part)?;
        let end = raw.get(at..)?.find(part.replacen('<', "</", 1).as_str()).map(|e| at + e)?;
        let words = raw.get(at..end)?;
        named(words.get(words.rfind("<c:txPr>")?..)?)
    };
    let whole = || {
        let tail = raw.get(raw.rfind("</c:chart>")?..)?;
        named(tail.get(tail.find("<c:txPr>")?..)?)
    };
    part("<c:catAx>").or_else(|| part("<c:valAx>")).or_else(|| part("<c:legend>")).or_else(whole).unwrap_or(10. / 9.)
}

fn kind_of(k: ChartType) -> ChartKind {
    match k {
        ChartType::Bar => ChartKind::BarClustered,
        ChartType::StackedBar => ChartKind::BarStacked,
        ChartType::PercentBar => ChartKind::BarStacked100,
        ChartType::Line => ChartKind::Line,
        ChartType::LineMarkers => ChartKind::LineMarkers,
        ChartType::StackedLine => ChartKind::LineStacked,
        ChartType::Area | ChartType::Surface => ChartKind::Area,
        ChartType::StackedArea => ChartKind::AreaStacked,
        ChartType::Pie => ChartKind::Pie,
        ChartType::Doughnut => ChartKind::Doughnut,
        ChartType::Scatter => ChartKind::ScatterLines,
        ChartType::Bubble => ChartKind::Bubble,
        ChartType::Radar | ChartType::FilledRadar => ChartKind::Radar,
        ChartType::Stock => ChartKind::Stock,
        ChartType::Histogram => ChartKind::Histogram,
        ChartType::BoxWhisker => ChartKind::BoxWhisker,
        ChartType::Waterfall => ChartKind::Waterfall,
        ChartType::Funnel => ChartKind::Funnel,
        ChartType::Treemap => ChartKind::Treemap,
        ChartType::Sunburst => ChartKind::Sunburst,
        ChartType::Combo => ChartKind::Combo,
        _ => ChartKind::ColumnClustered,
    }
}

/// A chart as its drawing has it, but for the looks its titles do not stand by.
fn drawing(c: &Chart) -> (gridcraft_chart::Chart, ChartData) {
    let bare = c.series.iter().any(|s| matches!(s.line.as_ref().and_then(|l| l.fill.as_ref()), Some(Fill::None)));
    let kind = if c.kind == ChartType::Scatter && (c.raw.is_none() || bare) { ChartKind::Scatter } else { kind_of(c.kind) };
    let series = c.series.iter().map(|s| SeriesData { name: s.name.clone(), values: s.values.clone(), x: (!s.x_values.is_empty()).then(|| s.x_values.clone()), sizes: (!s.sizes.is_empty()).then(|| s.sizes.clone()), kind: s.kind.map(kind_of).unwrap_or(kind), secondary: s.secondary_axis, ..Default::default() }).collect();
    let legend = match c.legend.as_deref() {
        None => LegendPos::None,
        Some("t") => LegendPos::Top,
        Some("l") => LegendPos::Left,
        Some("b") => LegendPos::Bottom,
        Some(_) => LegendPos::Right,
    };
    let chart = gridcraft_chart::Chart { kind, title: Some(c.title.clone().unwrap_or_default()), legend, data_labels: c.data_labels, gridlines: c.gridlines, x_title: c.axis_titles.0.clone(), y_title: c.axis_titles.1.clone(), more: Default::default(), id: 0, anchor: Default::default(), series: Vec::new(), style: c.style, source: None, by_rows: false, pivot: None };
    (chart, ChartData { categories: c.categories.clone(), series, ..Default::default() })
}

/// Where a title is: its line as it is laid out, by what on the slide, and how large its letters are there.
struct Place {
    layout: TextLayout,
    by: Affine,
    size: f64,
}

impl Place {
    /// `m` has the chart's own points on the slide.
    fn of(ctx: &Ctx, prim: &Prim, m: Affine) -> Option<Place> {
        let Prim::Text { x, y, text, size, align, valign, rotation, .. } = prim else { return None };
        let (wide, tall) = (4_000., *size as f64 * 1.2);
        let (x0, align) = match align {
            HAlign::Left => (0., Align::Left),
            HAlign::Center => (-wide / 2., Align::Center),
            HAlign::Right => (-wide, Align::Right),
        };
        let y0 = match valign {
            VAlign::Top => 0.,
            VAlign::Middle => -tall / 2.,
            VAlign::Bottom => -tall,
        };
        let rect = Rect::new(x0, y0, x0 + wide, y0 + tall);
        let layout = laid(ctx, text, *size as f64, align, rect);
        let by = deckcraft_render::text_transform(m * Affine::translate((*x as f64, *y as f64)) * Affine::rotate(*rotation as f64), rect, layout.rotation);
        let k = by.determinant().abs().sqrt();
        Some(Place { layout, by, size: *size as f64 * k })
    }

    /// The four corners of a stretch of it on the slide.
    fn round(&self, more: (f64, f64)) -> Option<[At2; 4]> {
        let line = self.layout.lines.first()?;
        let (a, z) = (*line.caret_x.first()?, *line.caret_x.last()?);
        let mid = (a + z) / 2.;
        let half = ((z - a) / 2.).max(12.) + more.0;
        let (top, foot) = (line.top - more.1, line.bottom + more.1);
        Some([(mid - half, top), (mid + half, top), (mid + half, foot), (mid - half, foot)].map(|(x, y)| self.by * At2::new(x, y)))
    }
}

/// A chart's titles on its slide. While one is written, `over` has it.
fn places(st: &DocState, id: ShapeId, over: Option<(&Written<(ShapeId, Title)>, &App)>) -> Vec<(Title, Place, Option<Shown>)> {
    let found = || {
        let shape = st.shape(id)?;
        let ShapeKind::Chart(c) = &shape.kind else { return None };
        let ctx = Ctx::for_slide(&st.doc, st.current_slide()?)?;
        let (chart, data) = drawing(c);
        let (x, k) = (deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape), size_by(c));
        let (w, h) = ((x.w / k) as f32, (x.h / k) as f32);
        let m = place::affine(st, shape) * Affine::scale(k);
        let set = Set(&ctx);
        let typed = over.and_then(|(w_, cx)| Some((w_.of.1, written(&chart, &data, (w, h), &set, w_.of.1, w_, cx)?)));
        if let Some((title, (prims, n, shown))) = typed {
            return Some(vec![(title, Place::of(&ctx, &prims[n], m)?, Some(shown))]);
        }
        let prims = gridcraft_chart::render(&chart, &data, w, h, &set);
        Some(TITLES.into_iter().filter_map(|t| Some((t, Place::of(&ctx, &prims[find(&prims, t, &t.words(&chart, &data))?], m)?, None))).collect())
    };
    found().unwrap_or_default()
}

fn put(c: &mut Chart, title: Title, words: Option<String>) {
    *match title {
        Title::Chart => &mut c.title,
        _ if title.of_categories(kind_of(c.kind)) => &mut c.axis_titles.0,
        _ => &mut c.axis_titles.1,
    } = words;
}

impl DeckPane {
    /// The title of the chart chosen that is under a point of the slide.
    fn title_at(&self, p: At2) -> Option<(ShapeId, Title)> {
        let st = self.state().filter(|st| st.selection.shapes.len() == 1 && self.titles.over.is_none())?;
        let id = st.selection.shapes[0];
        if !matches!(self.session.hit_test(p, 0.), Some(deckcraft_engine::tools::Hit::Shape { id: at, .. }) if at == id) && place::group_of(st, id).is_none() {
            return None;
        }
        places(st, id, None).into_iter().find_map(|(title, at, _)| {
            let line = at.layout.lines.first()?;
            let (a, z) = (*line.caret_x.first()?, *line.caret_x.last()?);
            let q = at.by.inverse() * p;
            let half = ((z - a) / 2.).max(12.) + 4.;
            ((q.x - (a + z) / 2.).abs() <= half && q.y >= line.top - 2. && q.y <= line.bottom + 2.).then_some((id, title))
        })
    }

    /// A press on the slide, before it does anything. Whether it was a title's: two of them write in it, and one does where its chart was chosen already, once it is let go.
    pub(super) fn title_pressed(&mut self, p: At2, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.titles.down = None;
        let Some((id, title)) = self.title_at(p).filter(|_| !e.modifiers.modified()) else { return false };
        if e.click_count == 2 {
            self.write_title(id, title, window, cx);
            return true;
        }
        self.titles.down = (e.click_count == 1).then_some((id, title, e.position));
        false
    }

    pub(super) fn title_let_go(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, title, _)) = self.titles.down.take().filter(|(.., from)| crate::links::stayed(*from, at)) {
            self.write_title(id, title, window, cx);
        }
    }

    /// One of the titles of the chart chosen, by its tool.
    pub(super) fn title_tool(&mut self, title: Title, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.thing_shape().map(|s| s.id) {
            self.write_title(id, title, window, cx);
        }
    }

    /// Written over where it is, and made where there is none.
    fn write_title(&mut self, id: ShapeId, title: Title, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ShapeKind::Chart(c)) = self.state().and_then(|st| st.shape(id)).map(|s| &s.kind) else { return };
        let (chart, data) = drawing(c);
        let now = title.words(&chart, &data);
        let words = if now.is_empty() { t(if title == Title::Chart { "Chart Title" } else { "Axis Title" }).to_string() } else { now };
        self.titles.over = Some(Written::line((id, title), &words, Self::title_done, window, cx));
        cx.notify();
    }

    fn title_done(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        if over != Over::Undone {
            self.keep_title(cx);
        }
        if self.titles.over.take().is_some() && over != Over::Left {
            window.focus(&self.focus, cx);
        }
        *self.titles.typed.borrow_mut() = None;
        self.titles.new.set(false);
        cx.notify();
    }

    /// What is written so far is the chart's, and goes on being written.
    pub(super) fn keep_title(&mut self, cx: &mut Context<Self>) {
        let Some(written) = self.titles.over.as_ref() else { return };
        let ((id, title), words) = (written.of, written.typed(cx).trim().to_string());
        let Some(ShapeKind::Chart(c)) = self.state().and_then(|st| st.shape(id)).map(|s| &s.kind) else { return };
        let (chart, data) = drawing(c);
        if title.words(&chart, &data) == words {
            return;
        }
        let mut now = (**c).clone();
        put(&mut now, title, Some(words).filter(|w| !w.is_empty()));
        self.as_one(if title == Title::Chart { "Chart Title" } else { "Axis Titles" }, |s| ready::put(s, id, now), cx);
    }

    /// The deck as it is drawn while a title of it is written.
    pub(super) fn titled(&self, deck: Arc<Presentation>, cx: &App) -> Arc<Presentation> {
        let Some((w, st)) = self.titles.over.as_ref().zip(self.state()) else { return deck };
        let Some(shown) = places(st, w.of.0, Some((w, cx))).pop().and_then(|p| p.2) else { return deck };
        if let Some(ShapeKind::Chart(c)) = st.shape(w.of.0).map(|s| &s.kind) {
            let (chart, data) = drawing(c);
            self.titles.new.set(w.of.1.words(&chart, &data) != w.typed(cx).trim());
        }
        let mut typed = self.titles.typed.borrow_mut();
        if let Some((_, _, now)) = typed.as_ref().filter(|(was, words, _)| Arc::ptr_eq(was, &deck) && *words == shown.words) {
            return now.clone();
        }
        let mut now = (*deck).clone();
        if let Some(ShapeKind::Chart(c)) = deckcraft_engine::shapes_mut(&mut now, &st.selection).and_then(|all| deckcraft_model::find_shape_mut(all, w.of.0)).map(|s| &mut s.kind) {
            put(c, w.of.1, Some(shown.words.clone()));
        }
        let now = Arc::new(now);
        *typed = Some((deck, shown.words, now.clone()));
        now
    }

    /// The caret among a title's letters, `scale` of the window's points one of the slide's, whose corner is at `origin`.
    pub(super) fn paint_title(&self, origin: Point<Pixels>, scale: f32, window: &mut Window, cx: &mut App) {
        let Some((w, st)) = self.titles.over.as_ref().zip(self.state()) else { return };
        let Some((_, at, Some(shown))) = places(st, w.of.0, Some((w, cx))).pop() else { return };
        let Some(line) = at.layout.lines.first() else { return };
        let k = at.by.determinant().abs().sqrt() * scale as f64;
        let (from, along) = (at.by * At2::new(line.caret_x.first().copied().unwrap_or(0.), line.top), at.by * At2::new(line.caret_x.first().copied().unwrap_or(0.) + 1., line.top));
        let turn = (along.y - from.y).atan2(along.x - from.x) as f32;
        let corner = origin + point(px(from.x as f32 * scale), px(from.y as f32 * scale));
        let x = |i: usize| {
            let n = shown.words[..i].chars().count().min(line.caret_x.len().saturating_sub(1));
            ((line.caret_x.get(n).copied().unwrap_or(0.) - line.caret_x.first().copied().unwrap_or(0.)) * k) as f32
        };
        let row: Row = shown.row(corner, turn, ((line.bottom - line.top) * k) as f32, (at.size * scale as f64) as f32, x);
        w.anew();
        w.put(row);
        w.paint(black(), window, cx);
    }

    /// What takes the presses and the keys while a title is written, over the slide.
    pub(super) fn render_title(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (w, st) = self.titles.over.as_ref().zip(self.state())?;
        let (_, at, _) = places(st, w.of.0, Some((w, cx))).pop()?;
        let round = at.round((30., 2.))?;
        let (mut a, mut z) = (round[0], round[0]);
        for p in round {
            (a, z) = (At2::new(a.x.min(p.x), a.y.min(p.y)), At2::new(z.x.max(p.x), z.y.max(p.y)));
        }
        let to = |p: At2| point(px(p.x as f32 * scale), px(p.y as f32 * scale));
        let words = px(at.size as f32 * scale);
        Some(w.layer(Bounds::from_corners(to(a), to(z)), words, words * 1.2, Self::title_done, cx))
    }
}

#[cfg(test)]
mod tests {
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    use deckcraft_engine::Session;
    use serde_json::json;

    use super::*;

    /// Where a title is said to be is where the slide has its ink, on a chart of every way of standing.
    #[test]
    fn a_title_is_found_where_it_is_drawn() {
        for (kind, legend) in [("column", "r"), ("bar", "l"), ("line", "t"), ("area", "b"), ("pie", "r")] {
            let mut s = Session::new();
            s.execute("file.new", &json!({})).unwrap();
            s.execute("insert.chart", &json!({ "type": kind })).unwrap();
            s.execute("chart.options", &json!({"title": "", "legend": legend})).unwrap();
            let id = s.active().unwrap().selection.shapes[0];
            let bare = s.active().unwrap().doc.clone();
            for title in TITLES.into_iter().filter(|t| kind != "pie" || *t == Title::Chart) {
                let ShapeKind::Chart(c) = &s.active().unwrap().shape(id).unwrap().kind else { panic!() };
                let mut c = (**c).clone();
                // The room is there in both, and the ink in one.
                put(&mut c, title, Some("\u{200b}".into()));
                let mut st = s.active().unwrap().clone();
                let picture = |st: &mut DocState, c: &Chart| {
                    let mut deck = (*bare).clone();
                    if let Some(shape) = deckcraft_engine::shapes_mut(&mut deck, &st.selection).and_then(|all| deckcraft_model::find_shape_mut(all, id)) {
                        shape.kind = ShapeKind::Chart(Box::new(c.clone()));
                    }
                    st.doc = Arc::new(deck);
                    deckcraft_render::render_slide(&st.doc, 0, &deckcraft_render::RenderOpts { scale: 1.5, ..Default::default() })
                };
                let blank = c.clone();
                put(&mut c, title, Some("HHHHHH".into()));
                // The engine's faces are one store for every test, and another
                // may bring one between two pictures: both are of the same then.
                let (without, with) = (0..20)
                    .find_map(|_| {
                        let (one, with) = (picture(&mut st, &blank), picture(&mut st, &c));
                        let same = picture(&mut st, &blank).pixels == one.pixels && picture(&mut st, &c).pixels == with.pixels;
                        same.then_some((one, with))
                    })
                    .expect("faces keep coming");
                let (_, at, _) = places(&st, id, None).into_iter().find(|p| p.0 == title).unwrap();
                let k = with.width as f64 / st.doc.slide_size.width;
                let round = at.round((0., 0.)).unwrap();
                let (a, z) = (At2::new(round.iter().map(|p| p.x).fold(f64::MAX, f64::min) * k, round.iter().map(|p| p.y).fold(f64::MAX, f64::min) * k), At2::new(round.iter().map(|p| p.x).fold(0., f64::max) * k, round.iter().map(|p| p.y).fold(0., f64::max) * k));
                let (mut from, mut to) = ((f64::MAX, f64::MAX), (0f64, 0f64));
                for y in 0..with.height {
                    for x in 0..with.width {
                        if with.pixel(x, y) != without.pixel(x, y) {
                            (from, to) = ((from.0.min(x as f64), from.1.min(y as f64)), (to.0.max(x as f64 + 1.), to.1.max(y as f64 + 1.)));
                        }
                    }
                }
                assert!(to.0 > 0., "{kind} {title:?}: nothing drawn");
                let near = |a: f64, b: f64| (a - b).abs() < 5.;
                assert!(from.0 >= a.x - 2. && from.1 >= a.y - 2. && to.0 <= z.x + 2. && to.1 <= z.y + 2., "{kind} {title:?}: {from:?} {to:?} in {a:?} {z:?}");
                // Its letters fill it from end to end along the way it goes.
                assert!(if title == Title::Up { near(from.1, a.y) && near(to.1, z.y) } else { near(from.0, a.x) && near(to.0, z.x) }, "{kind} {title:?}: {from:?} {to:?} in {a:?} {z:?}");
            }
        }
    }
}
