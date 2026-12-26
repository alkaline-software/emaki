//! Charts: title, plot area with axes and gridlines, series marks, legend.

use deckcraft_color::{ColorTransform, Rgba, SchemeSlot};
use deckcraft_model::Shape;
use deckcraft_model::chart::{Chart, ChartType};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::{ColorRef, Fill};
use deckcraft_model::text::{Align, Anchor, Bullet, TextBody};
use gridcraft_chart::{ChartKind, HAlign, LegendPos, Prim, VAlign};
use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use crate::canvas::RenderContext;

use crate::color;

const SLOTS: [SchemeSlot; 6] =
    [SchemeSlot::Accent1, SchemeSlot::Accent2, SchemeSlot::Accent3, SchemeSlot::Accent4, SchemeSlot::Accent5, SchemeSlot::Accent6];

/// Colour of series/point `i`: accents, then darker and lighter rounds.
pub fn series_color(ctx: &Ctx, c: &Chart, i: usize) -> Rgba {
    let slot = SLOTS.get(i % 6).copied().unwrap_or(SchemeSlot::Accent1);
    let base = ctx.color(&ColorRef::scheme(slot), None);
    let mono = c.palette.starts_with("monochrome");
    let base = if mono { ctx.color(&ColorRef::scheme(SchemeSlot::Accent1), None) } else { base };
    let round = if mono { i } else { i / 6 };
    match round {
        0 => base,
        1 => deckcraft_color::apply(base, &[ColorTransform::Shade(60000)]),
        2 => deckcraft_color::apply(base, &[ColorTransform::Tint(60000)]),
        n => deckcraft_color::apply(base, &[ColorTransform::LumMod(100000 - (n as i32 % 5) * 12000)]),
    }
}

fn series_fill(ctx: &Ctx, c: &Chart, i: usize, s: Option<&deckcraft_model::chart::Series>) -> Rgba {
    match s.and_then(|s| s.fill.as_ref()) {
        Some(Fill::Solid { color: cc }) => ctx.color(cc, None),
        _ => series_color(ctx, c, i),
    }
}

/// A chart's words, as a slide's.
fn words(text: &str, size: f64, align: Align, anchor: Anchor, col: Rgba, bold: bool) -> TextBody {
    let mut body = TextBody::from_text(text);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.anchor = Some(anchor);
    body.body.wrap = Some(false);
    for p in &mut body.paragraphs {
        p.props.align = Some(align);
        p.props.bullet = Some(Bullet::None);
        p.props.margin_left = Some(0.0);
        p.props.indent = Some(0.0);
        for run in &mut p.runs {
            run.props.size = Some(size);
            run.props.bold = Some(bold);
            run.props.fill = Some(Fill::solid(ColorRef::rgb(col)));
        }
    }
    body
}

/// A PowerPoint chart's words are a third larger than Excel's, whose measures the drawing has: 12 and 18.6 points for its 9 and 14.
const BY: f64 = 4.0 / 3.0;

/// How much larger than Excel's own a chart's words are: by the size its axes, its legend or the chart itself name.
fn size_by(c: &Chart) -> f64 {
    let Some(raw) = &c.raw else { return BY };
    let named = |part: &str| -> Option<f64> {
        let at = raw.find(part)?;
        let end = raw.get(at..)?.find(part.replacen('<', "</", 1).as_str()).map(|e| at + e)?;
        let words = raw.get(at..end)?;
        let words = words.get(words.rfind("<c:txPr>")?..)?;
        let size = words.split_once("sz=\"")?.1.split_once('"')?.0;
        size.parse::<f64>().ok().filter(|v| (100.0..=40_000.0).contains(v)).map(|v| v / 900.0)
    };
    let whole = || {
        let tail = raw.get(raw.rfind("</c:chart>")?..)?;
        tail.get(tail.find("<c:txPr>")?..)?.split_once("sz=\"")?.1.split_once('"')?.0.parse::<f64>().ok().filter(|v| (100.0..=40_000.0).contains(v)).map(|v| v / 900.0)
    };
    // One that names none has 10 points, as PowerPoint draws it.
    named("<c:catAx>").or_else(|| named("<c:valAx>")).or_else(|| named("<c:legend>")).or_else(whole).unwrap_or(10.0 / 9.0)
}

/// The kind the drawing has for a deck's.
fn kind_of(k: ChartType) -> ChartKind {
    match k {
        ChartType::Column | ChartType::Pareto => ChartKind::ColumnClustered,
        ChartType::StackedColumn => ChartKind::ColumnStacked,
        ChartType::PercentColumn => ChartKind::ColumnStacked100,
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
        ChartType::Scatter => ChartKind::Scatter,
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
    }
}

/// How wide words are in the deck's own face.
struct Set<'a>(&'a Ctx<'a>);

impl gridcraft_chart::Measure for Set<'_> {
    fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let body = words(text, size as f64, Align::Left, Anchor::Top, Rgba::BLACK, bold);
        let shape = Shape { text: Some(body.clone()), ..Default::default() };
        let l = deckcraft_text::layout(
            self.0,
            &shape,
            &body,
            &deckcraft_text::Opts { rect: Rect::new(0.0, 0.0, 1e5, 1e3), fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: true },
        );
        l.lines.iter().map(|l| l.edges.iter().map(|e| e.1).fold(0.0, f64::max)).fold(0.0, f64::max) as f32
    }
}

/// A chart as the sheets' own drawing has it: one drawing for both, so a chart looks the same in a workbook and on a slide. (Studio addition: upstream had a second, plainer one here.)
pub fn draw(ctx: &mut RenderContext, rctx: &Ctx, c: &Chart, m: Affine, w: f64, h: f64) {
    let whole = Rect::new(0.0, 0.0, w, h);
    if let Some(f) = &c.chart_fill {
        crate::paint::fill_path(ctx, rctx, f, None, &whole.to_path(0.1), whole, m, deckcraft_geom::preset::FillMode::Norm, 1.0, rctx.pres);
    }
    let bytes = |c: Rgba| [c.r, c.g, c.b, c.a];
    let ink = c.text_color.as_ref().map(|t| bytes(rctx.color(t, None)));
    let kind = match kind_of(c.kind) {
        // A file's points are joined unless it says they have no line.
        ChartKind::Scatter if c.raw.is_some() && !c.series.iter().any(|s| matches!(s.line.as_ref().and_then(|l| l.fill.as_ref()), Some(Fill::None))) => ChartKind::ScatterLines,
        k => k,
    };
    let first = c.series.first();
    let round = matches!(c.kind, ChartType::Pie | ChartType::Doughnut | ChartType::Treemap | ChartType::Sunburst);
    let points: Vec<[u8; 4]> = if round {
        (0..c.categories.len().max(first.map_or(0, |s| s.values.len())).min(1_000))
            .map(|i| {
                let own = first.and_then(|s| s.point_fills.iter().find(|(k, _)| *k == i));
                bytes(match own {
                    Some((_, Fill::Solid { color: cc })) => rctx.color(cc, None),
                    _ => series_color(rctx, c, i),
                })
            })
            .collect()
    } else {
        vec![]
    };
    let data = gridcraft_chart::ChartData {
        categories: c.categories.clone(),
        series: c
            .series
            .iter()
            .enumerate()
            .map(|(i, s)| {
                // A line's color is its line's.
                let line = match s.line.as_ref().and_then(|l| l.fill.as_ref()) {
                    Some(Fill::Solid { color: cc }) if !s.kind.unwrap_or(c.kind).is_bar_like() && s.fill.is_none() => Some(rctx.color(cc, None)),
                    _ => None,
                };
                gridcraft_chart::SeriesData {
                    name: s.name.clone(),
                    values: s.values.clone(),
                    x: (!s.x_values.is_empty()).then(|| s.x_values.clone()),
                    sizes: (!s.sizes.is_empty()).then(|| s.sizes.clone()),
                    color: bytes(line.unwrap_or_else(|| series_fill(rctx, c, i, Some(s)))),
                    kind: s.kind.map(kind_of).unwrap_or(kind),
                    secondary: s.secondary_axis,
                    smooth: s.smooth,
                    trendlines: vec![],
                    number_format: "General".into(),
                }
            })
            .collect(),
        ways: gridcraft_chart::Ways {
            own: Vec::new(),
            points,
            gap: Some(c.gap_width as f32),
            overlap: c.overlap as f32,
            low: c.y_min,
            high: c.y_max,
            hole: Some(c.hole_size as f32),
            edge: matches!(c.kind, ChartType::Area | ChartType::StackedArea),
            filled: c.kind == ChartType::FilledRadar,
            marked: c.kind == ChartType::Radar && first.is_some_and(|s| s.marker.is_some()),
        },
    };
    let chart = gridcraft_chart::Chart {
        more: Default::default(),
        id: 0,
        kind,
        anchor: Default::default(),
        // One with no title says so, or a single series would lend it its name.
        title: Some(c.title.clone().unwrap_or_default()),
        series: vec![],
        legend: match c.legend.as_deref() {
            None => LegendPos::None,
            Some("t") => LegendPos::Top,
            Some("l") => LegendPos::Left,
            Some("b") => LegendPos::Bottom,
            Some(_) => LegendPos::Right,
        },
        data_labels: c.data_labels,
        gridlines: c.gridlines,
        style: c.style,
        x_title: c.axis_titles.0.clone(),
        y_title: c.axis_titles.1.clone(),
        source: None,
        by_rows: false,
        pivot: None,
    };
    let by = size_by(c);
    let prims = gridcraft_chart::render(&chart, &data, (w / by) as f32, (h / by) as f32, &Set(rctx));
    // The first is the ground Excel's stand on, which a slide's has only when it says so.
    let m = m * Affine::scale(by);
    for prim in prims.iter().skip(1) {
        paint(ctx, rctx, prim, m, ink);
    }
}

fn paint(ctx: &mut RenderContext, rctx: &Ctx, prim: &Prim, m: Affine, ink: Option<[u8; 4]>) {
    let col = |c: [u8; 4]| color(Rgba { r: c[0], g: c[1], b: c[2], a: c[3] }, 1.0);
    let path = |pts: &[[f32; 2]], closed: bool| {
        let mut p = BezPath::new();
        for (i, q) in pts.iter().enumerate() {
            let q = Point::new(q[0] as f64, q[1] as f64);
            if i == 0 { p.move_to(q) } else { p.line_to(q) }
        }
        if closed {
            p.close_path();
        }
        p
    };
    let mut shape = |p: &BezPath, fill: Option<[u8; 4]>, stroke: Option<([u8; 4], f32)>, dash: bool| {
        ctx.set_transform(m);
        if let Some(f) = fill {
            ctx.set_paint(col(f));
            ctx.fill_path(p);
        }
        if let Some((c, w)) = stroke {
            ctx.set_paint(col(c));
            let mut s = kurbo::Stroke::new(w as f64).with_join(kurbo::Join::Round).with_caps(if dash { kurbo::Cap::Butt } else { kurbo::Cap::Round });
            if dash {
                s = s.with_dashes(0.0, [w as f64 * 3.0, w as f64 * 2.0]);
            }
            ctx.set_stroke(s);
            ctx.stroke_path(p);
        }
    };
    match prim {
        Prim::Rect { x, y, w, h, fill, stroke, radius } => {
            let r = Rect::new(*x as f64, *y as f64, (*x + *w) as f64, (*y + *h) as f64);
            shape(&r.to_rounded_rect(*radius as f64).to_path(0.1), *fill, *stroke, false);
        }
        Prim::Line { pts, color, width, dash } => shape(&path(pts, false), None, Some((*color, *width)), *dash),
        Prim::Polygon { pts, fill, stroke } => shape(&path(pts, true), Some(*fill), *stroke, false),
        Prim::Wedge { cx, cy, r_outer, r_inner, a0, a1, fill, stroke } => {
            let c = Point::new(*cx as f64, *cy as f64);
            // Its angles begin at the top.
            let (from, sweep) = (*a0 as f64 - std::f64::consts::FRAC_PI_2, (*a1 - *a0) as f64);
            let (ro, ri) = (*r_outer as f64, *r_inner as f64);
            let on = |r: f64, a: f64| Point::new(c.x + r * a.cos(), c.y + r * a.sin());
            let mut p = BezPath::new();
            p.move_to(on(ro, from));
            p.extend(kurbo::Arc::new(c, (ro, ro), from, sweep, 0.0).append_iter(0.05));
            if ri > 0.0 {
                p.line_to(on(ri, from + sweep));
                p.extend(kurbo::Arc::new(c, (ri, ri), from + sweep, -sweep, 0.0).append_iter(0.05));
            } else {
                p.line_to(c);
            }
            p.close_path();
            shape(&p, Some(*fill), *stroke, false);
        }
        Prim::Circle { cx, cy, r, fill, stroke } => shape(&kurbo::Circle::new((*cx as f64, *cy as f64), *r as f64).to_path(0.05), *fill, *stroke, false),
        Prim::Text { x, y, text, size, color: c, bold, align, valign, rotation } => {
            let gray = c[0] == c[1] && c[1] == c[2] && c[0] < 0xF0;
            let c = ink.filter(|_| gray).unwrap_or(*c);
            let c = Rgba { r: c[0], g: c[1], b: c[2], a: c[3] };
            let (wide, tall) = (4_000.0, *size as f64 * 1.2 * text.lines().count().max(1) as f64);
            let x0 = match align {
                HAlign::Left => 0.0,
                HAlign::Center => -wide / 2.0,
                HAlign::Right => -wide,
            };
            let y0 = match valign {
                VAlign::Top => 0.0,
                VAlign::Middle => -tall / 2.0,
                VAlign::Bottom => -tall,
            };
            let align = match align {
                HAlign::Left => Align::Left,
                HAlign::Center => Align::Center,
                HAlign::Right => Align::Right,
            };
            let body = words(text, *size as f64, align, Anchor::Top, c, *bold);
            let shape = Shape { text: Some(body.clone()), ..Default::default() };
            let at = m * Affine::translate((*x as f64, *y as f64)) * Affine::rotate(*rotation as f64);
            crate::draw_text(ctx, rctx, &shape, &body, Rect::new(x0, y0, x0 + wide, y0 + tall), at, &deckcraft_text::NoFields, None);
        }
    }
}
