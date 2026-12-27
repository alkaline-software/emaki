//! DrawingML charts (`xl/charts/chartN.xml`): reading the common 2-D/3-D chart groups into the
//! model, and writing model charts (with cached series values) from scratch.

use std::fmt::Write as _;

use gridcraft_core::Value;
use gridcraft_formula::{Expr, SheetSel};
use gridcraft_model::{Chart, ChartEye, ChartKind, ChartLabels, ChartMore, Color, ColumnShape, LegendPos, LineDash, PieSecond, Series, SeriesMore, Trendline, TrendlineKind, Workbook};

use crate::drawing::{dml_color, srgb};
use crate::xml::{El, esc, num};

// ---------------------------------------------------------------- reading

fn group_kind(g: &El) -> Option<ChartKind> {
    let grouping = g.child_val("grouping").unwrap_or("standard");
    let stacked = grouping == "stacked";
    let pct = grouping == "percentStacked";
    let unmarked = || g.kids("ser").all(|s| s.path(&["marker", "symbol"]).and_then(|m| m.attr("val")) == Some("none"));
    Some(match g.name.as_str() {
        "barChart" | "bar3DChart" => {
            let bar = g.child_val("barDir") == Some("bar");
            match (bar, stacked, pct) {
                (false, true, _) => ChartKind::ColumnStacked,
                (false, _, true) => ChartKind::ColumnStacked100,
                (false, _, _) => ChartKind::ColumnClustered,
                (true, true, _) => ChartKind::BarStacked,
                (true, _, true) => ChartKind::BarStacked100,
                (true, _, _) => ChartKind::BarClustered,
            }
        }
        "lineChart" | "line3DChart" => {
            if pct {
                ChartKind::LineStacked100
            } else if stacked {
                ChartKind::LineStacked
            } else {
                let group_markers = g.child_val("marker").is_none_or(|v| v == "1" || v == "true");
                let all_none = g.kids("ser").all(|s| s.path(&["marker", "symbol"]).and_then(|m| m.attr("val")) == Some("none"));
                if !group_markers || (all_none && g.kids("ser").next().is_some()) { ChartKind::Line } else { ChartKind::LineMarkers }
            }
        }
        "pieChart" | "pie3DChart" | "ofPieChart" => ChartKind::Pie,
        "doughnutChart" => ChartKind::Doughnut,
        "areaChart" | "area3DChart" => {
            if pct {
                ChartKind::AreaStacked100
            } else if stacked {
                ChartKind::AreaStacked
            } else {
                ChartKind::Area
            }
        }
        "scatterChart" => {
            let no_lines = g.kids("ser").all(|s| s.path(&["spPr", "ln"]).is_some_and(|l| l.child("noFill").is_some()));
            if g.child_val("scatterStyle") == Some("marker") || (no_lines && g.kids("ser").next().is_some()) {
                ChartKind::Scatter
            } else if unmarked() {
                ChartKind::ScatterLines
            } else {
                ChartKind::ScatterLinesMarkers
            }
        }
        "bubbleChart" => ChartKind::Bubble,
        "radarChart" if g.child_val("radarStyle") == Some("filled") => ChartKind::RadarFilled,
        "radarChart" if g.child_val("radarStyle") == Some("marker") && !unmarked() => ChartKind::RadarMarkers,
        "radarChart" => ChartKind::Radar,
        "stockChart" => ChartKind::Stock,
        // Seen from above it is told by its turn (`read_chart`). (Studio addition.)
        "surfaceChart" => if bool_val(g, "wireframe") { ChartKind::ContourWire } else { ChartKind::Contour },
        "surface3DChart" => if bool_val(g, "wireframe") { ChartKind::SurfaceWire } else { ChartKind::Surface },
        _ => return None,
    })
}

fn data_ref(e: Option<&El>) -> Option<String> {
    let e = e?;
    for k in ["numRef", "strRef", "multiLvlStrRef"] {
        if let Some(f) = e.child(k).and_then(|r| r.child("f")) {
            let t = f.text.trim();
            return Some(t.strip_prefix('=').unwrap_or(t).to_string());
        }
    }
    // Literal values become an array constant.
    for k in ["numLit", "strLit"] {
        if let Some(l) = e.child(k) {
            let pts: Vec<String> = l
                .kids("pt")
                .filter_map(|p| p.child("v"))
                .map(|v| if k == "numLit" { v.text.trim().to_string() } else { format!("\"{}\"", v.text.replace('"', "\"\"")) })
                .collect();
            return Some(format!("{{{}}}", pts.join(",")));
        }
    }
    None
}

/// `lines`: the series is a line, whose color is its line's. The line round a bar or a pie's part is an edge, and white in most pies. (Studio change: upstream took it for the color of those too.)
fn read_series(s: &El, lines: bool) -> Series {
    let name = s.child("tx").and_then(|tx| {
        if let Some(f) = tx.path(&["strRef", "f"]) {
            let t = f.text.trim();
            Some(t.strip_prefix('=').unwrap_or(t).to_string())
        } else {
            tx.child("v").map(|v| v.text.clone())
        }
    });
    let sp = s.child("spPr");
    let color = sp
        .and_then(|p| p.child("solidFill"))
        .and_then(dml_color)
        .or_else(|| sp.filter(|_| lines).and_then(|p| p.path(&["ln", "solidFill"])).and_then(dml_color))
        .or_else(|| s.path(&["marker", "spPr", "solidFill"]).and_then(dml_color));
    Series {
        name,
        categories: data_ref(s.child("cat")).or_else(|| data_ref(s.child("xVal"))),
        values: data_ref(s.child("val")).or_else(|| data_ref(s.child("yVal"))).unwrap_or_default(),
        bubble_sizes: data_ref(s.child("bubbleSize")),
        color,
        secondary: false,
        kind: None,
        smooth: s.child("smooth").and_then(|e| e.attr("val")).and_then(|v| v.parse::<u8>().ok()).is_some_and(|v| v != 0),
        trendlines: s.kids("trendline").filter_map(read_trendline).collect(),
        more: SeriesMore {
            place: s.child_val("idx").and_then(|v| v.parse().ok()),
            points: s
                .kids("dPt")
                .filter_map(|p| Some((p.child_val("idx")?.parse().ok()?, p.path(&["spPr", "solidFill"]).and_then(dml_color), p.child_val("explosion").or_else(|| s.child_val("explosion")).and_then(|v| v.parse().ok()).unwrap_or(0))))
                .filter(|p: &(u32, Option<Color>, u16)| p.1.is_some() || p.2 > 0)
                .take(1_000)
                .collect(),
            labels: s.child("dLbls").and_then(read_labels),
            shape: s.child_val("shape").and_then(ColumnShape::of),
        },
    }
}

/// What labels say, where they say anything. (Studio addition.)
fn read_labels(d: &El) -> Option<ChartLabels> {
    let on = |k: &str| d.child_val(k).is_some_and(|v| v == "1" || v == "true");
    let format = d.child("numFmt").filter(|n| !n.flag("sourceLinked", false)).and_then(|n| n.attr("formatCode")).unwrap_or("").to_string();
    let l = ChartLabels { series: on("showSerName"), category: on("showCatName"), value: on("showVal"), percent: on("showPercent"), format, between: d.child("separator").map(|s| s.text.clone()).unwrap_or_default() };
    (l.series || l.category || l.value || l.percent).then_some(l)
}

const DASHES: [(LineDash, &str); 11] = [
    (LineDash::Solid, "solid"),
    (LineDash::Dot, "dot"),
    (LineDash::Dash, "dash"),
    (LineDash::LgDash, "lgDash"),
    (LineDash::DashDot, "dashDot"),
    (LineDash::LgDashDot, "lgDashDot"),
    (LineDash::LgDashDotDot, "lgDashDotDot"),
    (LineDash::SysDash, "sysDash"),
    (LineDash::SysDot, "sysDot"),
    (LineDash::SysDashDot, "sysDashDot"),
    (LineDash::SysDashDotDot, "sysDashDotDot"),
];

const EMU_PER_PT: f64 = 12_700.0;

/// A `CT_Boolean` child (`val` defaults to true).
fn bool_val(e: &El, tag: &str) -> bool {
    e.child(tag).is_some_and(|c| c.flag("val", true))
}

fn f64_val(e: &El, tag: &str) -> Option<f64> {
    e.child(tag).and_then(|c| c.attr_f64("val"))
}

/// `<c:trendline>` (ECMA-376 Part 1, 21.2.2.211). Unknown types are dropped.
fn read_trendline(t: &El) -> Option<Trendline> {
    let kind = match t.child_val("trendlineType").unwrap_or("linear") {
        "linear" => TrendlineKind::Linear,
        "exp" => TrendlineKind::Exponential,
        "log" => TrendlineKind::Logarithmic,
        "power" => TrendlineKind::Power,
        "poly" => TrendlineKind::Polynomial(t.child_val("order").and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(2).clamp(2, 6)),
        "movingAvg" => TrendlineKind::MovingAverage(t.child_val("period").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(2).clamp(2, 255)),
        _ => return None,
    };
    let ln = t.path(&["spPr", "ln"]);
    Some(Trendline {
        kind,
        name: t.child("name").map(|n| n.text.clone()),
        forward: f64_val(t, "forward").unwrap_or(0.0).max(0.0),
        backward: f64_val(t, "backward").unwrap_or(0.0).max(0.0),
        intercept: f64_val(t, "intercept"),
        display_equation: bool_val(t, "dispEq"),
        display_r_squared: bool_val(t, "dispRSqr"),
        color: ln.and_then(|l| l.child("solidFill")).and_then(dml_color),
        width: ln.and_then(|l| l.attr_f64("w")).map(|w| (w / EMU_PER_PT) as f32).filter(|w| w.is_finite() && *w >= 0.0),
        dash: ln.and_then(|l| l.child("prstDash")).and_then(|d| d.attr("val")).and_then(|v| DASHES.iter().find(|(_, n)| *n == v).map(|(d, _)| *d)),
    })
}

fn rich_title(t: &El) -> Option<String> {
    let tx = t.child("tx")?;
    if let Some(rich) = tx.child("rich") {
        let paras: Vec<String> =
            rich.kids("p").map(|p| p.kids("r").filter_map(|r| r.child("t")).map(|t| t.text.as_str()).collect::<String>()).collect();
        let s = paras.join("\n");
        return if s.is_empty() { None } else { Some(s) };
    }
    if let Some(sr) = tx.child("strRef") {
        if let Some(v) = sr.path(&["strCache", "pt", "v"]) {
            return Some(v.text.clone());
        }
        return sr.child("f").map(|f| f.text.trim().to_string());
    }
    None
}

fn axis_ids(g: &El) -> Vec<String> {
    g.kids("axId").filter_map(|a| a.attr("val")).map(str::to_string).collect()
}

pub fn read_chart(root: &El) -> Option<Chart> {
    let chart = root.child("chart")?;
    let plot = chart.child("plotArea")?;
    let groups: Vec<(&El, ChartKind)> = plot.children.iter().filter_map(|g| group_kind(g).map(|k| (g, k))).collect();
    let (first, first_kind) = *groups.first()?;
    // The first axis there is belongs to the first pair, whichever kind of series the file has before the others. (Studio change: upstream took the first kind's.)
    let _ = first;
    let first_axis = plot.children.iter().find(|a| matches!(a.name.as_str(), "catAx" | "dateAx" | "valAx" | "serAx")).and_then(|a| a.child_val("axId")).map(str::to_string);
    let on_first = |g: &El| first_axis.as_ref().is_none_or(|a| axis_ids(g).contains(a)) || groups.iter().all(|(g, _)| !axis_ids(g).iter().any(|x| Some(x) == first_axis.as_ref()));
    let mut series = vec![];
    for (gi, (g, k)) in groups.iter().enumerate() {
        for s in g.kids("ser") {
            let mut ser = read_series(s, matches!(g.name.as_str(), "lineChart" | "line3DChart" | "scatterChart" | "radarChart" | "stockChart"));
            // The theme's own color for its place is what one with none is given. (Studio addition.)
            if ser.color == own_accent(ser.more.place.map_or(series.len(), |p| p as usize)) {
                ser.color = None;
            }
            if groups.len() > 1 {
                ser.kind = Some(*k);
                ser.secondary = !on_first(g);
            }
            let _ = gi;
            series.push(ser);
        }
    }
    let kind = if groups.len() > 1 { ChartKind::Combo } else { first_kind };
    let labels = groups.iter().find_map(|(g, _)| read_labels(g.child("dLbls")?)).or_else(|| series.iter().find_map(|s: &Series| s.more.labels.clone()));
    let data_labels = labels.is_some();
    let deep = groups[0].0.name.contains("3D") && !groups[0].0.name.starts_with("surface");
    let turn = |k: &str| chart.path(&["view3D", k]).and_then(|e| e.attr_i64("val"));
    let more = ChartMore {
        deep: deep.then(|| (turn("rotX").unwrap_or(15).clamp(-90, 90) as i16, turn("rotY").unwrap_or(20).clamp(0, 360) as u16)),
        view: chart.child("view3D").filter(|_| groups[0].0.name.contains("3D")).map(|v| {
            let usual = ChartEye::default();
            let of = |k: &str| v.child_val(k).and_then(|n| n.trim_end_matches('%').parse::<i64>().ok());
            ChartEye {
                up: turn("rotX").unwrap_or(15).clamp(-90, 90) as i16,
                around: turn("rotY").unwrap_or(20).clamp(0, 360) as u16,
                straight: v.child("rAngAx").is_some_and(|e| e.flag("val", true)),
                lens: of("perspective").map_or(usual.lens, |n| n.clamp(0, 240) as u8),
                deep: of("depthPercent").map_or(usual.deep, |n| n.clamp(20, 2000) as u16),
                high: of("hPercent").map(|n| n.clamp(5, 500) as u16),
            }
        }),
        shape: groups.iter().filter(|(g, _)| g.name == "bar3DChart").find_map(|(g, _)| ColumnShape::of(g.child_val("shape")?)).unwrap_or_default(),
        ranks: groups[0].0.name == "bar3DChart" && groups[0].0.child_val("grouping") == Some("standard"),
        second: groups.iter().find(|(g, _)| g.name == "ofPieChart").map(|(g, _)| PieSecond {
            bar: g.child_val("ofPieType") == Some("bar"),
            size: g.child_val("secondPieSize").and_then(|v| v.trim_end_matches('%').parse().ok()).unwrap_or(75).clamp(5, 200),
            last: g.child_val("splitPos").and_then(|v| v.parse::<f64>().ok()).filter(|_| matches!(g.child_val("splitType"), None | Some("pos" | "auto"))).map_or(3, |n| n.clamp(1., 1000.) as u32),
        }),
        // One value alone is what a label says anyway.
        labels: labels.filter(|l| *l != ChartLabels { value: true, ..Default::default() }),
    };
    let val_axes: Vec<&El> = plot.kids("valAx").collect();
    let cat_ax = plot.child("catAx").or_else(|| plot.child("dateAx"));
    let scatter = matches!(first_kind, ChartKind::Scatter | ChartKind::ScatterLines | ChartKind::ScatterLinesMarkers | ChartKind::Bubble);
    let (x_ax, y_ax) = if scatter {
        let x = val_axes.iter().find(|a| matches!(a.child_val("axPos"), Some("b") | Some("t"))).copied();
        let y = val_axes.iter().find(|a| matches!(a.child_val("axPos"), Some("l") | Some("r"))).copied();
        (x, y)
    } else {
        (cat_ax, val_axes.first().copied())
    };
    let legend = match chart.child("legend") {
        None => LegendPos::None,
        Some(l) => match l.child_val("legendPos").unwrap_or("r") {
            "b" => LegendPos::Bottom,
            "t" => LegendPos::Top,
            "l" => LegendPos::Left,
            _ => LegendPos::Right,
        },
    };
    Some(Chart {
        id: 0,
        kind,
        anchor: Default::default(),
        title: chart.child("title").and_then(rich_title),
        series,
        legend,
        data_labels,
        gridlines: val_axes.iter().any(|a| a.child("majorGridlines").is_some()),
        style: root.child_val("style").and_then(|v| v.parse().ok()).unwrap_or(2),
        x_title: x_ax.and_then(|a| a.child("title")).and_then(rich_title),
        y_title: y_ax.and_then(|a| a.child("title")).and_then(rich_title),
        source: None,
        by_rows: false,
        pivot: root.path(&["pivotSource", "name"]).map(|n| n.text.trim().to_string()).filter(|n| !n.is_empty()),
        more,
    })
}

/// The most of a chart's own file that is kept.
const MOST_KEPT: usize = 4 * 1024 * 1024;

pub(crate) fn slot(id: u32) -> String {
    format!("chart:{id}")
}

/// Keeps a chart as its file has it. The model holds a part of what Excel can say of one, and a chart written from it alone would lose its formats, its axes' ends and its dashes. What it refers to (its style, a picture in it, another workbook) is kept with it. (Studio addition.)
pub(crate) fn keep(cx: &mut crate::read::Ctx<'_>, part: &str, id: u32, sheet: &mut gridcraft_model::Sheet) {
    let Ok(Some(raw)) = cx.pkg.read_limited(part, MOST_KEPT as u64) else { return };
    let Ok(xml) = String::from_utf8(raw) else { return };
    // `r:id`, `r:embed`, `r:link`, `r:pict`.
    let refers = ["r:id=", "r:embed=", "r:link=", "r:pict="].iter().any(|a| xml.contains(a));
    if xml.contains("purl.oclc.org") {
        return;
    }
    if let Err(why) = crate::kept::chart_rels(cx, part, sheet, slot(id)) {
        if refers {
            return cx.lost(format!("a chart's own files: {why}"));
        }
    }
    let kept = std::sync::Arc::make_mut(sheet.preserved.get_or_insert_default());
    kept.elements.push(gridcraft_model::PreservedXml { slot: slot(id), xml });
}

/// A chart's own file where nothing but its cells' places has changed since it was read: with rows put in above them, its formulas say the new ones. (Studio addition.)
pub(crate) fn kept(sheet: &gridcraft_model::Sheet, ch: &Chart, theme: &gridcraft_model::Theme) -> Option<String> {
    let name = slot(ch.id);
    let raw = &sheet.preserved.as_ref()?.elements.iter().find(|e| e.slot == name)?.xml;
    let mut was = read_chart(&crate::xml::parse(raw.as_bytes()).ok()?)?;
    (was.id, was.anchor, was.source, was.by_rows) = (ch.id, ch.anchor, ch.source.clone(), ch.by_rows);
    if was.series.len() != ch.series.len() {
        return None;
    }
    let mut moved: std::collections::HashMap<String, String> = Default::default();
    for (a, b) in was.series.iter_mut().zip(&ch.series) {
        let of = |s: &Series| [s.name.clone(), s.categories.clone(), Some(s.values.clone()), s.bubble_sizes.clone()];
        for (old, new) in of(a).into_iter().zip(of(b)) {
            match (old, new) {
                (None, None) => {}
                (Some(old), Some(new)) => {
                    if old != new && !(is_ref(&old) && is_ref(&new)) {
                        return None;
                    }
                    if moved.insert(old, new.clone()).is_some_and(|other| other != new) {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        (a.name, a.categories, a.values, a.bubble_sizes) = (b.name.clone(), b.categories.clone(), b.values.clone(), b.bubble_sizes.clone());
    }
    // What else is changed of it goes into it, where it is one of the things a chart is asked for by itself.
    let change = |xml: String| if was == *ch { Some(xml) } else { patched(&xml, &was, ch, theme) };
    if moved.iter().all(|(old, new)| old == new) {
        return change(raw.clone());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw.as_str();
    if !rest.contains("<c:f>") {
        return None;
    }
    while let Some(at) = rest.find("<c:f>") {
        let from = at + 5;
        let to = from + rest[from..].find("</c:f>")?;
        let said = rest[from..to].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let said = said.trim().trim_start_matches('=').to_string();
        out.push_str(&rest[..from]);
        // One the model does not know (an error bar's, a label's) would point at the wrong cells.
        out.push_str(&esc(moved.get(&said)?));
        rest = &rest[to..];
    }
    out.push_str(rest);
    change(out)
}

/// A chart's own file with its title, its legend, its labels, its lines or the color of a series changed, and all else as it was. None where more than that is. (Studio addition.)
fn patched(raw: &str, was: &Chart, now: &Chart, theme: &gridcraft_model::Theme) -> Option<String> {
    use crate::patch::put;
    let mut near = was.clone();
    (near.title, near.legend, near.data_labels, near.gridlines, near.x_title, near.y_title) = (now.title.clone(), now.legend, now.data_labels, now.gridlines, now.x_title.clone(), now.y_title.clone());
    near.series.iter_mut().zip(&now.series).for_each(|(a, b)| (a.color, a.more.shape) = (b.color, b.more.shape));
    (near.more.deep, near.more.view, near.more.shape) = (now.more.deep, now.more.view, now.more.shape);
    if near != *now || crate::chartex::is_chartex(now.kind) || was.in_room() != now.in_room() {
        return None;
    }
    // Its own words are after what the file begins with.
    let root = raw.find("<c:chartSpace")?;
    let (front, mut xml) = (raw[..root].to_string(), raw[root..].to_string());
    let words = |t: &Option<String>, size: u32| t.as_ref().filter(|t| !t.is_empty()).map(|t| title_xml(t, size)).unwrap_or_default();
    if was.title != now.title {
        put(&mut xml, &["chart"], &["title"], &[], &words(&now.title, 1400))?;
        put(&mut xml, &["chart"], &["autoTitleDeleted"], &["title"], &format!("<c:autoTitleDeleted val=\"{}\"/>", u8::from(now.title.is_none())))?;
    }
    if now.in_room() && was.eye() != now.eye() {
        put(&mut xml, &["chart"], &["view3D"], &["title", "autoTitleDeleted", "pivotFmts"], &view_xml(&now.eye()))?;
    }
    if was.legend != now.legend {
        let at = match now.legend {
            LegendPos::None => None,
            LegendPos::Bottom => Some("b"),
            LegendPos::Top => Some("t"),
            LegendPos::Left => Some("l"),
            LegendPos::Right => Some("r"),
        };
        match (at, crate::patch::at(&xml, &["chart", "legend"])) {
            (Some(at), Some(_)) => put(&mut xml, &["chart", "legend"], &["legendPos"], &[], &format!("<c:legendPos val=\"{at}\"/>"))?,
            (Some(at), None) => put(&mut xml, &["chart"], &["legend"], &["title", "autoTitleDeleted", "pivotFmts", "view3D", "floor", "sideWall", "backWall", "plotArea"], &format!("<c:legend><c:legendPos val=\"{at}\"/><c:overlay val=\"0\"/></c:legend>"))?,
            (None, _) => put(&mut xml, &["chart"], &["legend"], &[], "")?,
        }
    }
    let groups: Vec<String> = {
        let (a, z) = crate::patch::at(&xml, &["chart", "plotArea"])?;
        crate::kept::spans(&xml[a..z])?.into_iter().map(|s| s.0).filter(|n| n.ends_with("Chart")).collect()
    };
    let scatter = groups.iter().any(|g| matches!(g.as_str(), "scatterChart" | "bubbleChart"));
    // Two of a kind cannot be told apart by their names.
    let once = |n: &String| groups.iter().filter(|g| *g == n).count() == 1;
    if (was.x_title != now.x_title || was.y_title != now.y_title || was.gridlines != now.gridlines) && scatter {
        return None;
    }
    const BEFORE: [&str; 7] = ["axId", "scaling", "delete", "axPos", "majorGridlines", "minorGridlines", "title"];
    for (axis, a, b) in [("catAx", &was.x_title, &now.x_title), ("valAx", &was.y_title, &now.y_title)] {
        if a != b {
            put(&mut xml, &["chart", "plotArea", axis], &["title"], &BEFORE[..6], &words(b, 1000))?;
        }
    }
    if was.gridlines != now.gridlines {
        put(&mut xml, &["chart", "plotArea", "valAx"], &["majorGridlines"], &BEFORE[..4], &if now.gridlines { format!("<c:majorGridlines>{HAIRLINE}</c:majorGridlines>") } else { String::new() })?;
    }
    if was.data_labels != now.data_labels {
        if xml.matches("<c:dLbls>").count() > groups.len() || !groups.iter().all(once) {
            return None;
        }
        for g in &groups {
            put(&mut xml, &["chart", "plotArea", g], &["dLbls"], &["barDir", "grouping", "varyColors", "scatterStyle", "radarStyle", "wireframe", "ofPieType", "ser"], &dlbls(now.data_labels, now.more.labels.as_ref()))?;
        }
    }
    if was.more.shape != now.more.shape {
        if !groups.iter().any(|g| g == "bar3DChart") || !groups.iter().all(once) {
            return None;
        }
        put(&mut xml, &["chart", "plotArea", "bar3DChart"], &["shape"], &["barDir", "grouping", "varyColors", "ser", "dLbls", "gapWidth", "gapDepth"], &shape_xml(now.more.shape))?;
    }
    let mut nth = 0;
    for g in &groups {
        let (a, z) = crate::patch::at(&xml, &["chart", "plotArea", g]).filter(|_| once(g))?;
        let mut group = xml[a..z].to_string();
        let sers: Vec<(usize, usize)> = crate::kept::spans(&group)?.into_iter().filter(|s| s.0 == "ser").map(|s| (s.1, s.2)).collect();
        let first = nth;
        nth += sers.len();
        for (i, (x, y)) in sers.into_iter().enumerate().rev() {
            let (Some(old), Some(new)) = (was.series.get(first + i), now.series.get(first + i)) else { return None };
            if old.more.shape != new.more.shape {
                let mut ser = format!("<x>{}</x>", &group[x..y]);
                put(&mut ser, &["ser"], &["shape"], &["idx", "order", "tx", "spPr", "invertIfNegative", "pictureOptions", "dPt", "dLbls", "trendline", "errBars", "cat", "val"], &new.more.shape.map(shape_xml).unwrap_or_default())?;
                group.replace_range(x..y, &ser[3..ser.len() - 4]);
            }
            if old.color == new.color {
                continue;
            }
            // Its shape may have moved its end.
            let y = crate::kept::spans(&group)?.into_iter().find(|s| s.1 == x)?.2;
            let ink = new.color.as_ref().and_then(|c| srgb(c, theme)).or_else(|| (first + i < 6).then(|| format!("<a:schemeClr val=\"accent{}\"/>", first + i + 1)))?;
            let fill = format!("<a:solidFill>{ink}</a:solidFill>");
            let mut ser = format!("<x>{}</x>", &group[x..y]);
            const FILLS: [&str; 5] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill"];
            if crate::patch::at(&ser, &["ser", "spPr"]).is_none() {
                put(&mut ser, &["ser"], &["spPr"], &["idx", "order", "tx"], "<c:spPr></c:spPr>")?;
            }
            if matches!(g.as_str(), "lineChart" | "scatterChart" | "radarChart" | "stockChart") {
                if crate::patch::at(&ser, &["ser", "spPr", "ln"]).is_none() {
                    put(&mut ser, &["ser", "spPr"], &["ln"], &[], "<a:ln w=\"28575\"></a:ln>")?;
                }
                put(&mut ser, &["ser", "spPr", "ln"], &FILLS, &[], &fill)?;
            } else {
                put(&mut ser, &["ser", "spPr"], &FILLS, &["xfrm", "custGeom", "prstGeom"], &fill)?;
            }
            group.replace_range(x..y, &ser[3..ser.len() - 4]);
        }
        xml.replace_range(a..z, &group);
    }
    Some(front + &xml)
}

// ---------------------------------------------------------------- writing

#[derive(Clone, Copy, PartialEq)]
enum G {
    Bar { bar: bool, grouping: &'static str },
    /// How they are put together, by the file's word. (Studio change: upstream knew two ways.)
    Line { stacked: &'static str, markers: bool },
    Pie,
    Doughnut,
    Area { stacked: &'static str },
    Scatter { lines: bool, marked: bool },
    Bubble,
    Radar { filled: bool, marked: bool },
    Stock,
    Surface { above: bool, wire: bool },
}

fn group_for(k: ChartKind) -> G {
    match k {
        ChartKind::Surface => G::Surface { above: false, wire: false },
        ChartKind::SurfaceWire => G::Surface { above: false, wire: true },
        ChartKind::Contour => G::Surface { above: true, wire: false },
        ChartKind::ContourWire => G::Surface { above: true, wire: true },
        ChartKind::ColumnStacked => G::Bar { bar: false, grouping: "stacked" },
        ChartKind::ColumnStacked100 => G::Bar { bar: false, grouping: "percentStacked" },
        ChartKind::BarClustered => G::Bar { bar: true, grouping: "clustered" },
        ChartKind::BarStacked => G::Bar { bar: true, grouping: "stacked" },
        ChartKind::BarStacked100 => G::Bar { bar: true, grouping: "percentStacked" },
        ChartKind::Line => G::Line { stacked: "standard", markers: false },
        ChartKind::LineMarkers => G::Line { stacked: "standard", markers: true },
        ChartKind::LineStacked => G::Line { stacked: "stacked", markers: false },
        ChartKind::LineStacked100 => G::Line { stacked: "percentStacked", markers: false },
        ChartKind::AreaStacked100 => G::Area { stacked: "percentStacked" },
        ChartKind::RadarFilled => G::Radar { filled: true, marked: false },
        ChartKind::RadarMarkers => G::Radar { filled: false, marked: true },
        ChartKind::ScatterLinesMarkers => G::Scatter { lines: true, marked: true },
        ChartKind::Pie => G::Pie,
        ChartKind::Doughnut => G::Doughnut,
        ChartKind::Area => G::Area { stacked: "standard" },
        ChartKind::AreaStacked => G::Area { stacked: "stacked" },
        ChartKind::Scatter => G::Scatter { lines: false, marked: true },
        ChartKind::ScatterLines => G::Scatter { lines: true, marked: false },
        ChartKind::Bubble => G::Bubble,
        ChartKind::Radar => G::Radar { filled: false, marked: false },
        ChartKind::Stock => G::Stock,
        // Combo charts start from clustered columns; chartex kinds have their own part.
        _ => G::Bar { bar: false, grouping: "clustered" },
    }
}

const MAX_CACHE: u64 = 100_000;

/// Values of a same-workbook reference (`Sheet1!$B$2:$B$9`), row-major.
pub(crate) fn ref_values(wb: &Workbook, sheet_idx: usize, f: &str) -> Option<Vec<Value>> {
    let e = gridcraft_formula::parse(f).ok()?;
    let Expr::Ref(r) = e else { return None };
    let si = match &r.sheet {
        SheetSel::Current => sheet_idx,
        SheetSel::Named(n) => wb.sheet_index(n)?,
        SheetSel::Span(..) => return None,
    };
    let sheet = wb.sheet(si)?;
    let mut range = r.range();
    // Whole columns/rows: limit to the used range.
    if let Some(u) = sheet.used_range() {
        range = range.intersection(&u)?;
    }
    if range.count() > MAX_CACHE {
        return None;
    }
    Some(range.iter().map(|c| sheet.value(c)).collect())
}

fn is_ref(f: &str) -> bool {
    matches!(gridcraft_formula::parse(f), Ok(Expr::Ref(_)))
}

fn num_data(tag: &str, f: Option<&str>, wb: &Workbook, si: usize) -> String {
    let f = f.unwrap_or("").trim();
    if f.is_empty() {
        return format!("<c:{tag}><c:numLit><c:ptCount val=\"0\"/></c:numLit></c:{tag}>");
    }
    if f.starts_with('{') {
        let vals: Vec<&str> = f.trim_matches(|c| c == '{' || c == '}').split([',', ';']).collect();
        let mut s = format!("<c:{tag}><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>", vals.len());
        for (i, v) in vals.iter().enumerate() {
            if let Ok(n) = v.trim().parse::<f64>() {
                let _ = write!(s, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", num(n));
            }
        }
        let _ = write!(s, "</c:numLit></c:{tag}>");
        return s;
    }
    let mut s = format!("<c:{tag}><c:numRef><c:f>{}</c:f>", esc(&crate::fmla::text_to_file(f)));
    if let Some(vals) = ref_values(wb, si, f) {
        let _ = write!(s, "<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>", vals.len());
        for (i, v) in vals.iter().enumerate() {
            if let Value::Number(n) = v {
                let _ = write!(s, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", num(*n));
            }
        }
        s.push_str("</c:numCache>");
    }
    let _ = write!(s, "</c:numRef></c:{tag}>");
    s
}

fn str_data(tag: &str, f: &str, wb: &Workbook, si: usize) -> String {
    let f = f.trim();
    if f.starts_with('{') {
        let vals: Vec<String> = f.trim_matches(|c| c == '{' || c == '}').split([',', ';']).map(|v| v.trim().trim_matches('"').to_string()).collect();
        let mut s = format!("<c:{tag}><c:strLit><c:ptCount val=\"{}\"/>", vals.len());
        for (i, v) in vals.iter().enumerate() {
            let _ = write!(s, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(v));
        }
        let _ = write!(s, "</c:strLit></c:{tag}>");
        return s;
    }
    let mut s = format!("<c:{tag}><c:strRef><c:f>{}</c:f>", esc(&crate::fmla::text_to_file(f)));
    if let Some(vals) = ref_values(wb, si, f) {
        let _ = write!(s, "<c:strCache><c:ptCount val=\"{}\"/>", vals.len());
        for (i, v) in vals.iter().enumerate() {
            if !v.is_empty() {
                let _ = write!(s, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(&v.display()));
            }
        }
        s.push_str("</c:strCache>");
    }
    let _ = write!(s, "</c:strRef></c:{tag}>");
    s
}

/// The theme's color for a series by its place, for the first six. (Studio addition.)
fn own_accent(idx: usize) -> Option<Color> {
    (idx < 6).then(|| Color::Theme(4 + idx as u8, 0))
}

/// The grays of a chart in Excel since 2013: its words, its lines and the line at its foot. (Studio addition.)
const WORDS: &str = "<a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"65000\"/><a:lumOff val=\"35000\"/></a:schemeClr></a:solidFill>";
const HAIRLINE: &str = "<c:spPr><a:ln w=\"9525\" cap=\"flat\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"15000\"/><a:lumOff val=\"85000\"/></a:schemeClr></a:solidFill><a:round/></a:ln></c:spPr>";
const NO_LINE: &str = "<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>";

fn series_xml(s: &Series, idx: usize, g: G, wb: &Workbook, si: usize) -> String {
    let own = s.more.place.map_or(idx, |p| p as usize);
    let mut x = format!("<c:ser><c:idx val=\"{own}\"/><c:order val=\"{idx}\"/>");
    let idx = own;
    if let Some(n) = &s.name {
        if is_ref(n) {
            x.push_str(&str_data("tx", n, wb, si));
        } else {
            let lit = n.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(n);
            let _ = write!(x, "<c:tx><c:v>{}</c:v></c:tx>", esc(lit));
        }
    }
    // One with no color of its own is given the theme's: with none Excel falls back on a style of 2007, in grays. (Studio addition.)
    let color = s.color.as_ref().and_then(|c: &Color| srgb(c, &wb.theme)).or_else(|| (idx < 6).then(|| format!("<a:schemeClr val=\"accent{}\"/>", idx + 1)));
    let line_like = matches!(g, G::Line { .. } | G::Radar { filled: false, .. } | G::Scatter { lines: true, .. });
    match (&color, line_like) {
        // A surface's color goes by its heights (`bandFmts`). (Studio addition.)
        _ if matches!(g, G::Surface { .. }) => {}
        (Some(c), true) => {
            let _ = write!(x, "<c:spPr><a:ln w=\"28575\" cap=\"rnd\"><a:solidFill>{c}</a:solidFill><a:round/></a:ln></c:spPr>");
        }
        (Some(c), false) if matches!(g, G::Scatter { lines: false, .. }) => {
            let _ = write!(
                x,
                "<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/><c:spPr><a:solidFill>{c}</a:solidFill></c:spPr></c:marker>"
            );
        }
        // A pie's parts are each of a color, with white between them.
        (_, false) if matches!(g, G::Pie | G::Doughnut) && s.color.is_none() => x.push_str("<c:spPr><a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"lt1\"/></a:solidFill></a:ln></c:spPr>"),
        (_, false) if g == G::Stock => x.push_str("<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr>"),
        (Some(c), false) => {
            let _ = write!(x, "<c:spPr><a:solidFill>{c}</a:solidFill></c:spPr>");
        }
        (None, _) if matches!(g, G::Scatter { lines: false, .. }) || g == G::Stock => x.push_str("<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr>"),
        _ => {}
    }
    match g {
        G::Bar { .. } => x.push_str("<c:invertIfNegative val=\"0\"/>"),
        G::Line { markers: false, .. } | G::Scatter { lines: true, marked: false } | G::Radar { filled: false, marked: false } | G::Stock => x.push_str("<c:marker><c:symbol val=\"none\"/></c:marker>"),
        G::Bubble => x.push_str("<c:invertIfNegative val=\"0\"/>"),
        G::Line { markers: true, .. } | G::Radar { filled: false, marked: true } | G::Scatter { lines: true, marked: true } => {
            if let Some(c) = &color {
                let _ = write!(x, "<c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/><c:spPr><a:solidFill>{c}</a:solidFill><a:ln w=\"9525\"><a:solidFill>{c}</a:solidFill></a:ln></c:spPr></c:marker>");
            }
        }
        _ => {}
    }
    // Points with a look of their own, before the labels. (Studio addition.)
    if !matches!(g, G::Stock | G::Surface { .. } | G::Area { .. }) {
        for (n, color, apart) in &s.more.points {
            let fill = color.as_ref().and_then(|c| srgb(c, &wb.theme)).map(|c| format!("<c:spPr><a:solidFill>{c}</a:solidFill></c:spPr>")).unwrap_or_default();
            let apart = if *apart > 0 && matches!(g, G::Pie | G::Doughnut) { format!("<c:explosion val=\"{apart}\"/>") } else { String::new() };
            let _ = write!(x, "<c:dPt><c:idx val=\"{n}\"/>{}<c:bubble3D val=\"0\"/>{apart}{fill}</c:dPt>", if matches!(g, G::Bar { .. } | G::Bubble) { "<c:invertIfNegative val=\"0\"/>" } else { "" });
        }
    }
    if let Some(l) = &s.more.labels {
        x.push_str(&dlbls(true, Some(l)));
    }
    // Trendlines sit between dLbls and the data in CT_LineSer, CT_BarSer, CT_AreaSer,
    // CT_ScatterSer and CT_BubbleSer; pie and radar series have none.
    if !matches!(g, G::Pie | G::Doughnut | G::Radar { .. } | G::Surface { .. }) {
        for t in &s.trendlines {
            x.push_str(&trendline_xml(t, wb));
        }
    }
    match g {
        G::Scatter { .. } | G::Bubble => {
            if let Some(c) = &s.categories {
                x.push_str(&num_data("xVal", Some(c), wb, si));
            }
            x.push_str(&num_data("yVal", Some(&s.values), wb, si));
            if g == G::Bubble {
                x.push_str(&num_data("bubbleSize", s.bubble_sizes.as_deref().or(Some(&s.values)), wb, si));
                x.push_str("<c:bubble3D val=\"0\"/>");
            } else {
                let _ = write!(x, "<c:smooth val=\"{}\"/>", s.smooth as u8);
            }
        }
        _ => {
            if let Some(c) = &s.categories {
                x.push_str(&str_data("cat", c, wb, si));
            }
            x.push_str(&num_data("val", Some(&s.values), wb, si));
            if matches!(g, G::Line { .. }) {
                let _ = write!(x, "<c:smooth val=\"{}\"/>", s.smooth as u8);
            }
            if let (G::Bar { .. }, Some(shape)) = (g, s.more.shape) {
                x.push_str(&shape_xml(shape));
            }
        }
    }
    x.push_str("</c:ser>");
    x
}

/// `<c:trendline>` with children in schema order: name, spPr, trendlineType, order, period,
/// forward, backward, intercept, dispRSqr, dispEq, trendlineLbl.
fn trendline_xml(t: &Trendline, wb: &Workbook) -> String {
    let mut x = String::from("<c:trendline>");
    if let Some(n) = &t.name {
        let _ = write!(x, "<c:name>{}</c:name>", esc(n));
    }
    let color = t.color.as_ref().and_then(|c| srgb(c, &wb.theme));
    if color.is_some() || t.width.is_some() || t.dash.is_some() {
        x.push_str("<c:spPr><a:ln");
        if let Some(w) = t.width.filter(|w| w.is_finite()) {
            // ST_LineWidth: 0..=20116800 EMU.
            let _ = write!(x, " w=\"{}\"", (f64::from(w) * EMU_PER_PT).round().clamp(0.0, 20_116_800.0) as i64);
        }
        x.push_str(" cap=\"rnd\">");
        if let Some(c) = &color {
            let _ = write!(x, "<a:solidFill>{c}</a:solidFill>");
        }
        if let Some(d) = t.dash.and_then(|d| DASHES.iter().find(|(k, _)| *k == d)) {
            let _ = write!(x, "<a:prstDash val=\"{}\"/>", d.1);
        }
        x.push_str("</a:ln></c:spPr>");
    }
    let ty = match t.kind {
        TrendlineKind::Linear => "linear",
        TrendlineKind::Exponential => "exp",
        TrendlineKind::Logarithmic => "log",
        TrendlineKind::Polynomial(_) => "poly",
        TrendlineKind::Power => "power",
        TrendlineKind::MovingAverage(_) => "movingAvg",
    };
    let _ = write!(x, "<c:trendlineType val=\"{ty}\"/>");
    match t.kind {
        TrendlineKind::Polynomial(o) => {
            let _ = write!(x, "<c:order val=\"{}\"/>", o.clamp(2, 6));
        }
        TrendlineKind::MovingAverage(p) => {
            let _ = write!(x, "<c:period val=\"{}\"/>", p.clamp(2, 255));
        }
        _ => {}
    }
    for (tag, v) in [("forward", t.forward), ("backward", t.backward)] {
        if v.is_finite() && v > 0.0 {
            let _ = write!(x, "<c:{tag} val=\"{}\"/>", num(v));
        }
    }
    if let Some(i) = t.intercept.filter(|i| i.is_finite()) {
        let _ = write!(x, "<c:intercept val=\"{}\"/>", num(i));
    }
    let _ = write!(x, "<c:dispRSqr val=\"{}\"/><c:dispEq val=\"{}\"/>", t.display_r_squared as u8, t.display_equation as u8);
    if t.display_r_squared || t.display_equation {
        x.push_str("<c:trendlineLbl><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/></c:trendlineLbl>");
    }
    x.push_str("</c:trendline>");
    x
}

fn dlbls(show: bool, says: Option<&ChartLabels>) -> String {
    let usual = ChartLabels { value: true, ..Default::default() };
    let l = if show { says.unwrap_or(&usual).clone() } else { ChartLabels::default() };
    let format = if l.format.is_empty() { String::new() } else { format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", crate::xml::esc_attr(&l.format)) };
    let between = if l.between.is_empty() { String::new() } else { format!("<c:separator>{}</c:separator>", esc(&l.between)) };
    let on = |b: bool| u8::from(b);
    format!(
        "<c:dLbls>{format}<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"{}\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/>{between}</c:dLbls>",
        on(l.value), on(l.category), on(l.series), on(l.percent)
    )
}

/// (Studio addition.)
fn shape_xml(shape: ColumnShape) -> String {
    format!("<c:shape val=\"{}\"/>", shape.name())
}

fn group_xml(g: G, series: &[(usize, &Series)], ch: &Chart, axes: (u32, u32), wb: &Workbook, si: usize) -> String {
    let sers: String = series.iter().map(|(i, s)| series_xml(s, *i, g, wb, si)).collect();
    let dl = dlbls(ch.data_labels, ch.more.labels.as_ref());
    let ax = format!("<c:axId val=\"{}\"/><c:axId val=\"{}\"/>", axes.0, axes.1);
    // In three dimensions, and a pie with a second one beside it. (Studio addition.)
    if ch.more.deep.is_some() {
        let shape = shape_xml(ch.more.shape);
        match g {
            G::Bar { bar, .. } if ch.more.ranks => return format!("<c:bar3DChart><c:barDir val=\"{}\"/><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{sers}{dl}<c:gapWidth val=\"150\"/>{shape}{ax}<c:axId val=\"5\"/></c:bar3DChart>", if bar { "bar" } else { "col" }),
            G::Bar { bar, grouping } => return format!("<c:bar3DChart><c:barDir val=\"{}\"/><c:grouping val=\"{grouping}\"/><c:varyColors val=\"0\"/>{sers}{dl}<c:gapWidth val=\"150\"/>{shape}{ax}<c:axId val=\"0\"/></c:bar3DChart>", if bar { "bar" } else { "col" }),
            G::Line { stacked, .. } => return format!("<c:line3DChart><c:grouping val=\"{stacked}\"/><c:varyColors val=\"0\"/>{sers}{dl}{ax}<c:axId val=\"5\"/></c:line3DChart>"),
            G::Area { stacked } => return format!("<c:area3DChart><c:grouping val=\"{stacked}\"/><c:varyColors val=\"0\"/>{sers}{dl}{ax}<c:axId val=\"{}\"/></c:area3DChart>", if stacked == "standard" { 5 } else { 0 }),
            G::Pie => return format!("<c:pie3DChart><c:varyColors val=\"1\"/>{sers}{dl}</c:pie3DChart>"),
            _ => {}
        }
    }
    if let (G::Pie, Some(p)) = (g, ch.more.second) {
        return format!("<c:ofPieChart><c:ofPieType val=\"{}\"/><c:varyColors val=\"1\"/>{sers}{dl}<c:gapWidth val=\"100\"/><c:splitType val=\"pos\"/><c:splitPos val=\"{}\"/><c:secondPieSize val=\"{}\"/><c:serLines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"35000\"/><a:lumOff val=\"65000\"/></a:schemeClr></a:solidFill></a:ln></c:spPr></c:serLines></c:ofPieChart>", if p.bar { "bar" } else { "pie" }, p.last, p.size);
    }
    match g {
        G::Surface { above, wire } => {
            let name = if above { "surfaceChart" } else { "surface3DChart" };
            // Each height in the theme's colors, darker or lighter past the sixth.
            let parts: String = (0..15)
                .map(|i| {
                    let ink = format!("<a:solidFill><a:schemeClr val=\"accent{}\">{}</a:schemeClr></a:solidFill>", i % 6 + 1, ["", "<a:lumMod val=\"60000\"/><a:lumOff val=\"40000\"/>", "<a:lumMod val=\"75000\"/>"][i / 6]);
                    format!("<c:bandFmt><c:idx val=\"{i}\"/><c:spPr>{}</c:spPr></c:bandFmt>", if wire { format!("<a:ln w=\"9525\" cap=\"rnd\">{ink}<a:round/></a:ln>") } else { ink })
                })
                .collect();
            format!("<c:{name}><c:wireframe val=\"{}\"/>{sers}<c:bandFmts>{parts}</c:bandFmts>{ax}<c:axId val=\"5\"/></c:{name}>", u8::from(wire))
        }
        G::Bar { bar, grouping } => {
            let overlap = if grouping == "clustered" { String::new() } else { "<c:overlap val=\"100\"/>".into() };
            format!(
                "<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"{grouping}\"/><c:varyColors val=\"0\"/>{sers}{dl}<c:gapWidth val=\"150\"/>{overlap}{ax}</c:barChart>",
                if bar { "bar" } else { "col" }
            )
        }
        G::Line { stacked, .. } => format!(
            "<c:lineChart><c:grouping val=\"{stacked}\"/><c:varyColors val=\"0\"/>{sers}{dl}<c:marker val=\"1\"/>{ax}</c:lineChart>"
        ),
        G::Pie => format!("<c:pieChart><c:varyColors val=\"1\"/>{sers}{dl}<c:firstSliceAng val=\"0\"/></c:pieChart>"),
        G::Doughnut => {
            format!("<c:doughnutChart><c:varyColors val=\"1\"/>{sers}{dl}<c:firstSliceAng val=\"0\"/><c:holeSize val=\"50\"/></c:doughnutChart>")
        }
        G::Area { stacked } => format!(
            "<c:areaChart><c:grouping val=\"{stacked}\"/><c:varyColors val=\"0\"/>{sers}{dl}{ax}</c:areaChart>"
        ),
        G::Scatter { .. } => format!("<c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"0\"/>{sers}{dl}{ax}</c:scatterChart>"),
        G::Bubble => {
            format!("<c:bubbleChart><c:varyColors val=\"0\"/>{sers}{dl}<c:bubbleScale val=\"100\"/><c:showNegBubbles val=\"0\"/>{ax}</c:bubbleChart>")
        }
        G::Radar { filled, .. } => format!("<c:radarChart><c:radarStyle val=\"{}\"/><c:varyColors val=\"0\"/>{sers}{dl}{ax}</c:radarChart>", if filled { "filled" } else { "marker" }),
        // The line from high to low, and what tells opening from closing: a bar with both, a dash with the closing alone. (Studio addition: upstream wrote the line.)
        G::Stock => {
            let dark = "<a:schemeClr val=\"tx1\"><a:lumMod val=\"75000\"/><a:lumOff val=\"25000\"/></a:schemeClr>";
            let line = format!("<a:ln w=\"12700\"><a:solidFill>{dark}</a:solidFill></a:ln>");
            const NONE: &str = "<c:marker><c:symbol val=\"none\"/></c:marker>";
            let mut sers = sers;
            if let Some(at) = sers.rfind(NONE).filter(|_| series.len() == 3) {
                sers.replace_range(at..at + NONE.len(), &format!("<c:marker><c:symbol val=\"dash\"/><c:size val=\"8\"/><c:spPr><a:solidFill>{dark}</a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:marker>"));
            }
            let bars = if series.len() > 3 { format!("<c:upDownBars><c:gapWidth val=\"100\"/><c:upBars><c:spPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>{line}</c:spPr></c:upBars><c:downBars><c:spPr><a:solidFill>{dark}</a:solidFill>{line}</c:spPr></c:downBars></c:upDownBars>") } else { String::new() };
            format!("<c:stockChart>{sers}{dl}<c:hiLowLines><c:spPr>{line}</c:spPr></c:hiLowLines>{bars}{ax}</c:stockChart>")
        }
    }
}

fn title_xml(t: &str, size: u32) -> String {
    let mut s = String::from("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/>");
    for line in t.split('\n') {
        let _ = write!(s, "<a:p><a:pPr><a:defRPr sz=\"{size}\" b=\"0\">{WORDS}</a:defRPr></a:pPr><a:r><a:rPr sz=\"{size}\" b=\"0\">{WORDS}</a:rPr><a:t>{}</a:t></a:r></a:p>", esc(line));
    }
    s.push_str("</c:rich></c:tx><c:overlay val=\"0\"/></c:title>");
    s
}

struct Ax<'a> {
    cat: bool,
    id: u32,
    cross: u32,
    pos: &'a str,
    delete: bool,
    grid: bool,
    title: Option<&'a str>,
    crosses_max: bool,
}

fn axis_xml(a: &Ax<'_>) -> String {
    let mut s = format!(
        "<c:{0}><c:axId val=\"{1}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"{2}\"/><c:axPos val=\"{3}\"/>",
        if a.cat { "catAx" } else { "valAx" },
        a.id,
        a.delete as u8,
        a.pos
    );
    if a.grid {
        let _ = write!(s, "<c:majorGridlines>{HAIRLINE}</c:majorGridlines>");
    }
    if let Some(t) = a.title {
        s.push_str(&title_xml(t, 1000));
    }
    let _ = write!(
        s,
        "<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/>{}<c:crossAx val=\"{}\"/><c:crosses val=\"{}\"/>",
        if a.cat { HAIRLINE } else { NO_LINE },
        a.cross,
        if a.crosses_max { "max" } else { "autoZero" }
    );
    if a.cat {
        s.push_str("<c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx>");
    } else {
        s.push_str("<c:crossBetween val=\"between\"/></c:valAx>");
    }
    s
}

/// How a chart in three dimensions is seen, what is as ever left out. (Studio addition.)
fn view_xml(v: &ChartEye) -> String {
    let usual = ChartEye::default();
    let high = v.high.map(|h| format!("<c:hPercent val=\"{h}\"/>")).unwrap_or_default();
    let deep = if v.deep == usual.deep { String::new() } else { format!("<c:depthPercent val=\"{}\"/>", v.deep) };
    let lens = if v.lens == usual.lens { String::new() } else { format!("<c:perspective val=\"{}\"/>", v.lens) };
    format!("<c:view3D><c:rotX val=\"{}\"/>{high}<c:rotY val=\"{}\"/>{deep}<c:rAngAx val=\"{}\"/>{lens}</c:view3D>", v.up, v.around, u8::from(v.straight))
}

/// Chart part XML for a model chart on sheet `si`.
pub fn write_chart(wb: &Workbook, si: usize, ch: &Chart) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/>",
    );
    if (1..=48).contains(&ch.style) {
        // The first style is all in grays, and the second in the theme's colors. (Studio addition.)
        let _ = write!(s, "<c:style val=\"{}\"/>", ch.style.max(2));
    }
    // A PivotChart names its PivotTable (`Sheet2!PivotTable1`).
    if let Some(link) = ch.pivot.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        let _ = write!(s, "<c:pivotSource><c:name>{}</c:name><c:fmtId val=\"0\"/></c:pivotSource>", esc(link));
    }
    s.push_str("<c:chart>");
    match &ch.title {
        Some(t) if !t.is_empty() => {
            s.push_str(&title_xml(t, 1400));
            s.push_str("<c:autoTitleDeleted val=\"0\"/>");
        }
        _ => s.push_str("<c:autoTitleDeleted val=\"1\"/>"),
    }
    let g = group_for(ch.kind);
    let turned = match g {
        G::Surface { above: true, .. } => Some(ChartEye { up: 90, around: 0, straight: false, lens: 0, ..Default::default() }),
        G::Surface { .. } => Some(ch.eye()),
        // A new pie has no angles to keep right.
        G::Pie if ch.more.deep.is_some() => Some(ChartEye { straight: ch.more.view.is_some_and(|v| v.straight), ..ch.eye() }),
        _ => ch.more.deep.map(|_| ch.eye()),
    };
    if let Some(v) = turned {
        s.push_str(&view_xml(&v));
        s.push_str("<c:floor><c:thickness val=\"0\"/></c:floor><c:sideWall><c:thickness val=\"0\"/></c:sideWall><c:backWall><c:thickness val=\"0\"/></c:backWall>");
    }
    s.push_str("<c:plotArea><c:layout/>");
    let all: Vec<(usize, &Series)> = ch.series.iter().enumerate().collect();
    let primary_g;
    let mut secondary: Option<G> = None;
    if ch.kind == ChartKind::Combo {
        // Series without a kind of their own: the first is a column, the others lines (as drawn).
        let kind = |i: usize, x: &Series| x.kind.filter(|k| *k != ChartKind::Combo).or((i > 0).then_some(ChartKind::Line));
        primary_g = G::Bar { bar: false, grouping: "clustered" };
        // A group for each kind on each axis: the areas under the columns, and the lines over them. (Studio change: upstream had one of columns and one of lines.)
        let mut groups: Vec<(G, bool, Vec<(usize, &Series)>)> = vec![];
        for (i, x) in &all {
            let g = match kind(*i, x).map(group_for) {
                Some(g @ (G::Line { .. } | G::Area { .. } | G::Bar { bar: false, .. })) => g,
                Some(G::Radar { .. } | G::Scatter { .. }) => G::Line { stacked: "standard", markers: false },
                _ => primary_g,
            };
            match groups.iter_mut().find(|(h, sec, _)| *h == g && *sec == x.secondary) {
                Some(e) => e.2.push((*i, x)),
                None => groups.push((g, x.secondary, vec![(*i, x)])),
            }
        }
        if groups.iter().all(|g| g.1) {
            groups.iter_mut().for_each(|g| g.1 = false);
        }
        groups.sort_by_key(|(g, sec, _)| (*sec, match g { G::Area { .. } => 0, G::Bar { .. } => 1, _ => 2 }));
        for (g, sec, some) in &groups {
            s.push_str(&group_xml(*g, some, ch, if *sec { (3, 4) } else { (1, 2) }, wb, si));
            if *sec {
                secondary = Some(*g);
            }
        }
    } else {
        primary_g = match group_for(ch.kind) {
            // A stock chart has 3 or 4 series (high-low-close, open-high-low-close).
            G::Stock if !(3..=4).contains(&ch.series.len()) => G::Line { stacked: "standard", markers: false },
            g => g,
        };
        s.push_str(&group_xml(primary_g, &all, ch, (1, 2), wb, si));
    }
    match primary_g {
        G::Pie | G::Doughnut => {}
        G::Scatter { .. } | G::Bubble => {
            s.push_str(&axis_xml(&Ax {
                cat: false,
                id: 1,
                cross: 2,
                pos: "b",
                delete: false,
                grid: false,
                title: ch.x_title.as_deref(),
                crosses_max: false,
            }));
            s.push_str(&axis_xml(&Ax {
                cat: false,
                id: 2,
                cross: 1,
                pos: "l",
                delete: false,
                grid: ch.gridlines,
                title: ch.y_title.as_deref(),
                crosses_max: false,
            }));
        }
        G::Bar { bar: true, .. } => {
            s.push_str(&axis_xml(&Ax {
                cat: true,
                id: 1,
                cross: 2,
                pos: "l",
                delete: false,
                grid: false,
                title: ch.x_title.as_deref(),
                crosses_max: false,
            }));
            s.push_str(&axis_xml(&Ax {
                cat: false,
                id: 2,
                cross: 1,
                pos: "b",
                delete: false,
                grid: ch.gridlines,
                title: ch.y_title.as_deref(),
                crosses_max: false,
            }));
        }
        _ => {
            s.push_str(&axis_xml(&Ax {
                cat: true,
                id: 1,
                cross: 2,
                pos: "b",
                delete: false,
                grid: false,
                title: ch.x_title.as_deref(),
                crosses_max: false,
            }));
            s.push_str(&axis_xml(&Ax {
                cat: false,
                id: 2,
                cross: 1,
                pos: "l",
                delete: matches!(primary_g, G::Surface { above: true, .. }),
                grid: ch.gridlines,
                title: ch.y_title.as_deref(),
                crosses_max: false,
            }));
        }
    }
    // The axis the series stand along, one behind the other. (Studio addition.)
    if matches!(primary_g, G::Surface { .. }) || ch.more.deep.is_some() && (ch.more.ranks || matches!(primary_g, G::Line { .. } | G::Area { stacked: "standard" })) {
        s.push_str(&format!("<c:serAx><c:axId val=\"5\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/>{HAIRLINE}<c:crossAx val=\"1\"/><c:crosses val=\"autoZero\"/></c:serAx>"));
    }
    if secondary.is_some() {
        s.push_str(&axis_xml(&Ax { cat: true, id: 3, cross: 4, pos: "b", delete: true, grid: false, title: None, crosses_max: false }));
        s.push_str(&axis_xml(&Ax { cat: false, id: 4, cross: 3, pos: "r", delete: false, grid: false, title: None, crosses_max: true }));
    }
    s.push_str("</c:plotArea>");
    let pos = match ch.legend {
        LegendPos::None => None,
        LegendPos::Bottom => Some("b"),
        LegendPos::Top => Some("t"),
        LegendPos::Left => Some("l"),
        LegendPos::Right => Some("r"),
    };
    if let Some(p) = pos {
        let _ = write!(s, "<c:legend><c:legendPos val=\"{p}\"/><c:overlay val=\"0\"/></c:legend>");
    }
    s.push_str("<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart>");
    let _ = write!(
        s,
        "<c:spPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"15000\"/><a:lumOff val=\"85000\"/></a:schemeClr></a:solidFill></a:ln></c:spPr><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"900\">{WORDS}</a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr></c:chartSpace>"
    );
    s
}

#[cfg(test)]
mod eye_tests {
    use super::*;

    fn read(group: &str, view: &str) -> Chart {
        let raw = format!("<c:chartSpace xmlns:c=\"c\" xmlns:a=\"a\"><c:chart>{view}<c:plotArea>{group}</c:plotArea></c:chart></c:chartSpace>");
        read_chart(&crate::xml::parse(raw.as_bytes()).unwrap()).unwrap()
    }

    /// How a file has a chart in three dimensions seen is read, and written as it was. (Studio addition.)
    #[test]
    fn a_chart_is_seen_as_its_file_says() {
        let ser = "<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:val><c:numRef><c:f>S!$A$1:$A$3</c:f></c:numRef></c:val></c:ser>";
        let bars = format!("<c:bar3DChart><c:barDir val=\"col\"/><c:grouping val=\"standard\"/>{ser}<c:axId val=\"1\"/><c:axId val=\"2\"/><c:axId val=\"3\"/></c:bar3DChart>");
        let view = "<c:view3D><c:rotX val=\"25\"/><c:hPercent val=\"60\"/><c:rotY val=\"130\"/><c:depthPercent val=\"200\"/><c:rAngAx val=\"0\"/><c:perspective val=\"45\"/></c:view3D>";
        let mut ch = read(&bars, view);
        let eye = ChartEye { up: 25, around: 130, straight: false, lens: 45, deep: 200, high: Some(60) };
        assert!(ch.more.ranks && ch.eye() == eye, "{:?}", ch.more);
        let out = write_chart(&Workbook::default(), 0, &ch);
        assert!(out.contains(view) && out.contains("<c:grouping val=\"standard\"/>") && out.contains("<c:serAx>"), "{out}");
        // Turned by another hand since, what else the file said is of the chart before.
        ch.more.deep = Some((15, 20));
        assert_eq!(ch.eye(), ChartEye::default());
        // A land of values has an eye too, and is no chart of columns in three dimensions.
        let land = read(&format!("<c:surface3DChart>{ser}</c:surface3DChart>"), "<c:view3D><c:rotX val=\"40\"/><c:rotY val=\"60\"/><c:perspective val=\"30\"/></c:view3D>");
        assert!(land.more.deep.is_none() && land.eye() == ChartEye { up: 40, around: 60, straight: false, ..Default::default() });
        // Turned by a hand, its own file says so, and nothing else of it is touched.
        let (raw, was) = (format!("<c:chartSpace xmlns:c=\"c\" xmlns:a=\"a\"><c:chart><c:title/>{view}<c:plotArea><c:layout/>{bars}<c:keep/></c:plotArea></c:chart></c:chartSpace>"), read(&bars, view));
        let mut now = was.clone();
        now.see(ChartEye { up: 40, around: 300, ..now.eye() });
        now.more.shape = ColumnShape::Cylinder;
        now.series[0].more.shape = Some(ColumnShape::ConeToMax);
        let out = patched(&raw, &was, &now, &Default::default()).unwrap();
        let again = read_chart(&crate::xml::parse(out.as_bytes()).unwrap()).unwrap();
        assert!(again.eye() == now.eye() && again.shape_of(0) == ColumnShape::ConeToMax && again.more.shape == ColumnShape::Cylinder && out.contains("<c:keep/>"), "{out}");
        let (series, all) = (out.find("coneToMax").unwrap(), out.find("cylinder").unwrap());
        assert!(series < out.find("</c:ser>").unwrap() && all > series && all < out.find("<c:axId").unwrap(), "{out}");
        assert!(out.find("<c:title/>").unwrap() < out.find("<c:view3D").unwrap() && out.matches("view3D").count() == 2, "{out}");
        // Written anew it has them in their places too.
        let out = write_chart(&Workbook::default(), 0, &now);
        assert!(out.contains("<c:shape val=\"coneToMax\"/></c:ser>") && out.contains("<c:gapWidth val=\"150\"/><c:shape val=\"cylinder\"/><c:axId"), "{out}");
        // New columns are drawn with right angles.
        let new = Chart { more: ChartMore { deep: Some((15, 20)), ..Default::default() }, ..ch };
        assert!(write_chart(&Workbook::default(), 0, &new).contains("<c:view3D><c:rotX val=\"15\"/><c:rotY val=\"20\"/><c:rAngAx val=\"1\"/></c:view3D>"));
    }
}
