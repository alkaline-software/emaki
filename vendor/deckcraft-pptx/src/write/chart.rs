//! Chart parts: a `c:chartSpace` with cached categories and values (no embedded workbook).

use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::style::Fill;

use crate::opc::{NS_A, NS_C, NS_R};
use crate::xml::{A, W};

/// Column letter for a 0-based index (A, B, … Z, AA…).
fn col(i: usize) -> String {
    let mut n = i + 1;
    let mut s = String::new();
    while n > 0 && s.len() < 4 {
        let r = (n - 1) % 26;
        s.insert(0, (b'A' + r as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

fn simple_fill(w: &mut W, f: &Fill) {
    match f {
        Fill::None => w.empty0("a:noFill"),
        Fill::Solid { color } => super::dml::solid(w, color),
        Fill::Gradient(_) | Fill::Picture(_) | Fill::Pattern(_) | Fill::Group | Fill::Background => {
            if let Fill::Gradient(g) = f
                && let Some(s) = g.stops.first()
            {
                super::dml::solid(w, &s.color);
            }
        }
    }
}

fn sp_pr(w: &mut W, fill: Option<&Fill>, line: Option<&deckcraft_model::Line>) {
    if fill.is_none() && line.is_none() {
        return;
    }
    w.open0("c:spPr");
    if let Some(f) = fill {
        simple_fill(w, f);
    }
    if let Some(l) = line {
        w.open("a:ln", A::new().o("w", l.width.map(super::dml::emu_pos)));
        if let Some(f) = &l.fill {
            simple_fill(w, f);
        }
        w.close("a:ln");
    }
    w.close("c:spPr");
}

/// PowerPoint's own ink for a chart's words and for its lines. It draws one that says nothing in black, at 10 points, with dark lines. (Studio addition, as is every format said below that upstream left out.)
const WORDS: &str = "<a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"65000\"/><a:lumOff val=\"35000\"/></a:schemeClr></a:solidFill><a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/>";
const HAIRLINE: &str = "<c:spPr><a:noFill/><a:ln w=\"9525\" cap=\"flat\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"15000\"/><a:lumOff val=\"85000\"/></a:schemeClr></a:solidFill><a:round/></a:ln></c:spPr>";
const NO_LINE: &str = "<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>";
/// The sizes of a chart's words and of its title, in hundredths of a point.
const SIZE: u32 = 1197;
const TITLE: u32 = 1862;

/// The color a series or a pie's part has of the theme's, as it is drawn: the six accents, then rounds of them darker and lighter.
fn accent(c: &Chart, i: usize) -> String {
    let mono = c.palette.starts_with("monochrome");
    let (slot, round) = if mono { (1, i) } else { (i % 6 + 1, i / 6) };
    let change = match round {
        0 => String::new(),
        1 => "<a:shade val=\"60000\"/>".into(),
        2 => "<a:tint val=\"60000\"/>".into(),
        n => format!("<a:lumMod val=\"{}\"/>", 100_000 - (n % 5) * 12_000),
    };
    format!("<a:solidFill><a:schemeClr val=\"accent{slot}\">{change}</a:schemeClr></a:solidFill>")
}

fn words(w: &mut W, size: u32) {
    w.raw(&format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{size}\" b=\"0\">{WORDS}</a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>"));
}

fn rich(w: &mut W, text: &str, size: u32) {
    w.open0("c:tx");
    w.open0("c:rich");
    w.empty0("a:bodyPr");
    w.empty0("a:lstStyle");
    for line in text.split('\n') {
        w.open0("a:p");
        w.raw(&format!("<a:pPr><a:defRPr sz=\"{size}\" b=\"0\">{WORDS}</a:defRPr></a:pPr>"));
        w.open0("a:r");
        w.raw(&format!("<a:rPr lang=\"en-US\" sz=\"{size}\" b=\"0\">{WORDS}</a:rPr>"));
        w.elt("a:t", line);
        w.close("a:r");
        w.close("a:p");
    }
    w.close("c:rich");
    w.close("c:tx");
}

fn title(w: &mut W, text: &str, size: u32) {
    w.open0("c:title");
    rich(w, text, size);
    w.val("c:overlay", 0);
    w.close("c:title");
}

fn str_cache(w: &mut W, f: &str, vals: &[String]) {
    w.open0("c:strRef");
    w.elt("c:f", f);
    w.open0("c:strCache");
    w.val("c:ptCount", vals.len());
    for (i, v) in vals.iter().enumerate() {
        w.open("c:pt", A::new().a("idx", i));
        w.elt("c:v", v);
        w.close("c:pt");
    }
    w.close("c:strCache");
    w.close("c:strRef");
}

fn num_cache(w: &mut W, f: &str, vals: &[Option<f64>]) {
    w.open0("c:numRef");
    w.elt("c:f", f);
    w.open0("c:numCache");
    w.elt("c:formatCode", "General");
    w.val("c:ptCount", vals.len());
    for (i, v) in vals.iter().enumerate() {
        if let Some(v) = v.filter(|v| v.is_finite()) {
            w.open("c:pt", A::new().a("idx", i));
            w.elt("c:v", &fmt_num(v));
            w.close("c:pt");
        }
    }
    w.close("c:numCache");
    w.close("c:numRef");
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Bar,
    Line,
    Area,
    Pie,
    Doughnut,
    Scatter,
    Radar,
    Bubble,
}

fn group_of(k: ChartType) -> Group {
    match k {
        ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine | ChartType::Stock => Group::Line,
        ChartType::Area | ChartType::StackedArea | ChartType::Surface => Group::Area,
        ChartType::Pie => Group::Pie,
        ChartType::Doughnut | ChartType::Sunburst => Group::Doughnut,
        ChartType::Scatter => Group::Scatter,
        ChartType::Bubble => Group::Bubble,
        ChartType::Radar | ChartType::FilledRadar => Group::Radar,
        _ => Group::Bar,
    }
}

fn series(w: &mut W, c: &Chart, s: &Series, i: usize, kind: ChartType, g: Group) {
    w.open0("c:ser");
    w.val("c:idx", i);
    w.val("c:order", i);
    w.open0("c:tx");
    str_cache(w, &format!("Sheet1!${}$1", col(i + 1)), std::slice::from_ref(&s.name));
    w.close("c:tx");
    // A series that says neither its fill nor its line has the theme's color, by its kind.
    let own = s.fill.is_some() || s.line.is_some();
    // Its dots are in the color it says. (Studio addition.)
    let hue = match s.fill.as_ref().or(s.line.as_ref().and_then(|l| l.fill.as_ref())) {
        Some(f @ Fill::Solid { .. }) => {
            let mut own = W::frag();
            simple_fill(&mut own, f);
            own.s
        }
        _ => accent(c, i),
    };
    if g == Group::Scatter && s.line.is_none() && s.fill.is_some() {
        // Dots with no line between them. (Studio addition.)
        w.raw(&format!("<c:spPr>{hue}<a:ln w=\"25400\" cap=\"rnd\"><a:noFill/><a:round/></a:ln></c:spPr>"));
    } else if own {
        sp_pr(w, s.fill.as_ref(), s.line.as_ref());
    } else {
        match g {
            Group::Bar | Group::Area | Group::Bubble => w.raw(&format!("<c:spPr>{hue}<a:ln><a:noFill/></a:ln></c:spPr>")),
            Group::Radar if kind == ChartType::FilledRadar => w.raw(&format!("<c:spPr>{hue}<a:ln><a:noFill/></a:ln></c:spPr>")),
            Group::Line | Group::Radar => w.raw(&format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{hue}<a:round/></a:ln></c:spPr>")),
            Group::Scatter => w.raw("<c:spPr><a:ln w=\"25400\" cap=\"rnd\"><a:noFill/><a:round/></a:ln></c:spPr>"),
            Group::Pie | Group::Doughnut => {}
        }
    }
    if g == Group::Bar {
        w.val("c:invertIfNegative", 0);
    }
    if matches!(g, Group::Line | Group::Scatter | Group::Radar) {
        let sym = match (&s.marker, kind) {
            (Some(m), _) if !m.is_empty() => Some(m.as_str()),
            (_, ChartType::LineMarkers | ChartType::Scatter) => Some("circle"),
            _ => Some("none"),
        };
        if let Some(sym) = sym.filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric())) {
            w.open0("c:marker");
            w.val("c:symbol", sym);
            if sym != "none" {
                w.val("c:size", 5);
                if !own || hue.starts_with("<a:solidFill") {
                    w.raw(&format!("<c:spPr>{hue}<a:ln w=\"9525\">{hue}</a:ln></c:spPr>"));
                }
            }
            w.close("c:marker");
        }
    }
    if g == Group::Pie || g == Group::Doughnut || g == Group::Bar {
        let round = g != Group::Bar;
        // Each part of a pie says its color, and has a white edge.
        let mut parts: Vec<(usize, Option<&Fill>)> = s.point_fills.iter().take(1000).map(|(i, f)| (*i, Some(f))).collect();
        if round {
            let more: Vec<usize> = (0..s.values.len().min(1000)).filter(|j| !parts.iter().any(|(k, _)| k == j)).collect();
            parts.extend(more.into_iter().map(|j| (j, None)));
            parts.sort_by_key(|p| p.0);
        }
        for (idx, f) in parts {
            w.open0("c:dPt");
            w.val("c:idx", idx);
            if g == Group::Bar {
                w.val("c:invertIfNegative", 0);
            }
            if g != Group::Bar {
                w.val("c:bubble3D", 0);
            }
            if round {
                w.open0("c:spPr");
                match f {
                    Some(f) => simple_fill(w, f),
                    None => w.raw(&accent(c, idx)),
                }
                w.raw("<a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"lt1\"/></a:solidFill></a:ln>");
                w.close("c:spPr");
            } else {
                sp_pr(w, f, None);
            }
            w.close("c:dPt");
        }
    }
    if let Some(d) = s.data_labels {
        data_labels(w, d);
    }
    let n = c.categories.len().max(s.values.len());
    let last = n + 1;
    if matches!(g, Group::Scatter | Group::Bubble) {
        let xs: Vec<Option<f64>> = if s.x_values.is_empty() { (1..=s.values.len()).map(|v| Some(v as f64)).collect() } else { s.x_values.clone() };
        w.open0("c:xVal");
        num_cache(w, &format!("Sheet1!$A$2:$A${last}"), &xs);
        w.close("c:xVal");
        w.open0("c:yVal");
        num_cache(w, &format!("Sheet1!${0}$2:${0}${last}", col(i + 1)), &s.values);
        w.close("c:yVal");
        if g == Group::Bubble {
            let sizes: Vec<Option<f64>> = if s.sizes.is_empty() { s.values.iter().map(|_| Some(1.0)).collect() } else { s.sizes.clone() };
            w.open0("c:bubbleSize");
            num_cache(w, &format!("Sheet1!${0}$2:${0}${last}", col(i + 2)), &sizes);
            w.close("c:bubbleSize");
            w.val("c:bubble3D", 0);
        } else {
            w.val("c:smooth", if s.smooth { 1 } else { 0 });
        }
    } else {
        w.open0("c:cat");
        str_cache(w, &format!("Sheet1!$A$2:$A${last}"), &c.categories);
        w.close("c:cat");
        w.open0("c:val");
        num_cache(w, &format!("Sheet1!${0}$2:${0}${last}", col(i + 1)), &s.values);
        w.close("c:val");
        if g == Group::Line {
            w.val("c:smooth", if s.smooth { 1 } else { 0 });
        }
    }
    w.close("c:ser");
}

fn data_labels(w: &mut W, show: bool) {
    w.open0("c:dLbls");
    if show {
        w.raw(NO_LINE);
        words(w, SIZE);
    }
    for (n, v) in [
        ("c:showLegendKey", false),
        ("c:showVal", show),
        ("c:showCatName", false),
        ("c:showSerName", false),
        ("c:showPercent", false),
        ("c:showBubbleSize", false),
    ] {
        w.val(n, if v { 1 } else { 0 });
    }
    w.close("c:dLbls");
}

const AX_CAT: u32 = 50_001;
const AX_VAL: u32 = 50_002;

fn axes(w: &mut W, c: &Chart, g: Group) {
    let horizontal = c.kind.horizontal() && g == Group::Bar;
    let (cat_pos, val_pos) = if horizontal { ("l", "b") } else { ("b", "l") };
    if g == Group::Scatter || g == Group::Bubble {
        w.open0("c:valAx");
        w.val("c:axId", AX_CAT);
        w.open0("c:scaling");
        w.val("c:orientation", "minMax");
        w.close("c:scaling");
        w.val("c:delete", 0);
        w.val("c:axPos", "b");
        if let Some(t) = &c.axis_titles.0 {
            title(w, t, SIZE);
        }
        w.empty("c:numFmt", A::new().a("formatCode", "General").a("sourceLinked", 1));
        w.val("c:majorTickMark", "none");
        w.val("c:minorTickMark", "none");
        w.val("c:tickLblPos", "nextTo");
        w.raw(HAIRLINE);
        words(w, SIZE);
        w.val("c:crossAx", AX_VAL);
        w.val("c:crosses", "autoZero");
        w.val("c:crossBetween", "midCat");
        w.close("c:valAx");
    } else {
        w.open0("c:catAx");
        w.val("c:axId", AX_CAT);
        w.open0("c:scaling");
        w.val("c:orientation", "minMax");
        w.close("c:scaling");
        w.val("c:delete", 0);
        w.val("c:axPos", cat_pos);
        if let Some(t) = &c.axis_titles.0 {
            title(w, t, SIZE);
        }
        w.empty("c:numFmt", A::new().a("formatCode", "General").a("sourceLinked", 1));
        w.val("c:majorTickMark", "none");
        w.val("c:minorTickMark", "none");
        w.val("c:tickLblPos", "nextTo");
        w.raw(HAIRLINE);
        words(w, SIZE);
        w.val("c:crossAx", AX_VAL);
        w.val("c:crosses", "autoZero");
        w.val("c:auto", 1);
        w.val("c:lblAlgn", "ctr");
        w.val("c:lblOffset", 100);
        w.val("c:noMultiLvlLbl", 0);
        w.close("c:catAx");
    }
    w.open0("c:valAx");
    w.val("c:axId", AX_VAL);
    w.open0("c:scaling");
    w.val("c:orientation", "minMax");
    if let Some(m) = c.y_max.filter(|v| v.is_finite()) {
        w.val("c:max", fmt_num(m));
    }
    if let Some(m) = c.y_min.filter(|v| v.is_finite()) {
        w.val("c:min", fmt_num(m));
    }
    w.close("c:scaling");
    w.val("c:delete", 0);
    w.val("c:axPos", val_pos);
    if c.gridlines {
        w.open0("c:majorGridlines");
        w.raw(&HAIRLINE.replace("<a:noFill/>", ""));
        w.close("c:majorGridlines");
    }
    if let Some(t) = &c.axis_titles.1 {
        title(w, t, SIZE);
    }
    w.empty("c:numFmt", A::new().a("formatCode", if c.kind.percent() { "0%" } else { "General" }).a("sourceLinked", 1));
    w.val("c:majorTickMark", "none");
    w.val("c:minorTickMark", "none");
    w.val("c:tickLblPos", "nextTo");
    w.raw(if matches!(g, Group::Scatter | Group::Bubble) { HAIRLINE } else { NO_LINE });
    words(w, SIZE);
    w.val("c:crossAx", AX_CAT);
    w.val("c:crosses", "autoZero");
    w.val("c:crossBetween", if g == Group::Area || g == Group::Scatter { "midCat" } else { "between" });
    w.close("c:valAx");
}

fn plot_group(w: &mut W, c: &Chart, kind: ChartType, list: &[(usize, &Series)]) {
    let g = group_of(kind);
    let grouping = if kind.percent() {
        "percentStacked"
    } else if kind.stacked() {
        "stacked"
    } else if matches!(g, Group::Bar) {
        "clustered"
    } else {
        "standard"
    };
    let vary = if c.vary_colors { 1 } else { 0 };
    let tag = match g {
        Group::Bar => "c:barChart",
        Group::Line => "c:lineChart",
        Group::Area => "c:areaChart",
        Group::Pie => "c:pieChart",
        Group::Doughnut => "c:doughnutChart",
        Group::Scatter => "c:scatterChart",
        Group::Radar => "c:radarChart",
        Group::Bubble => "c:bubbleChart",
    };
    w.open0(tag);
    match g {
        Group::Bar => {
            w.val("c:barDir", if kind.horizontal() { "bar" } else { "col" });
            w.val("c:grouping", grouping);
        }
        Group::Line | Group::Area => w.val("c:grouping", grouping),
        Group::Scatter => w.val("c:scatterStyle", "lineMarker"),
        Group::Radar => w.val("c:radarStyle", if kind == ChartType::FilledRadar { "filled" } else { "marker" }),
        _ => {}
    }
    w.val("c:varyColors", vary);
    for (i, s) in list {
        series(w, c, s, *i, kind, g);
    }
    if c.data_labels {
        data_labels(w, true);
    }
    match g {
        Group::Bar => {
            w.val("c:gapWidth", (c.gap_width.clamp(0.0, 5.0) * 100.0).round() as i64);
            let ov = if kind.stacked() { 100 } else { (c.overlap.clamp(-1.0, 1.0) * 100.0).round() as i64 };
            if ov != 0 {
                w.val("c:overlap", ov);
            }
        }
        Group::Line => w.val("c:marker", 1),
        Group::Pie => w.val("c:firstSliceAng", 0),
        Group::Doughnut => {
            w.val("c:firstSliceAng", 0);
            w.val("c:holeSize", (c.hole_size.clamp(0.1, 0.9) * 100.0).round() as i64);
        }
        _ => {}
    }
    if !matches!(g, Group::Pie | Group::Doughnut) {
        w.val("c:axId", AX_CAT);
        w.val("c:axId", AX_VAL);
    }
    w.close(tag);
}

/// The chart part XML.
pub fn chart_xml(c: &Chart) -> Vec<u8> {
    // Reuse the kept part when the chart is unchanged since it was read.
    if let Some(raw) = &c.raw
        && let Ok(doc) = crate::xml::parse(raw.as_bytes())
        && doc.root.is("chartSpace")
    {
        let mut root = doc.root.clone();
        crate::read::resolve_mc(&mut root, 0);
        if let Some(back) = crate::read::chart_from_el(&root) {
            let mut me = c.clone();
            me.raw = None;
            if back == me {
                let mut keep = doc.root;
                keep.remove_all(&["externalData", "userShapes"]);
                let mut w = W::new();
                w.raw(&keep.to_xml());
                return w.finish();
            }
        }
    }
    let mut w = W::new();
    w.open("c:chartSpace", A::new().a("xmlns:c", NS_C).a("xmlns:a", NS_A).a("xmlns:r", NS_R));
    w.val("c:date1904", 0);
    w.val("c:roundedCorners", 0);
    w.val("c:style", c.style.clamp(1, 48));
    w.open0("c:chart");
    match &c.title {
        Some(t) => {
            title(&mut w, t, TITLE);
            w.val("c:autoTitleDeleted", 0);
        }
        None => w.val("c:autoTitleDeleted", 1),
    }
    w.open0("c:plotArea");
    w.empty0("c:layout");
    let indexed: Vec<(usize, &Series)> = c.series.iter().enumerate().collect();
    let main = match c.kind {
        ChartType::Combo => c.series.first().and_then(|s| s.kind).unwrap_or(ChartType::Column),
        k => k,
    };
    if c.kind == ChartType::Combo {
        // One plot group per series type, sharing the axes.
        let mut kinds: Vec<ChartType> = vec![];
        for s in &c.series {
            let k = s.kind.unwrap_or(main);
            let k = if matches!(group_of(k), Group::Pie | Group::Doughnut | Group::Scatter | Group::Bubble) { ChartType::Column } else { k };
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        for k in kinds {
            let list: Vec<(usize, &Series)> = indexed
                .iter()
                .filter(|(_, s)| {
                    let sk = s.kind.unwrap_or(main);
                    let sk =
                        if matches!(group_of(sk), Group::Pie | Group::Doughnut | Group::Scatter | Group::Bubble) { ChartType::Column } else { sk };
                    sk == k
                })
                .copied()
                .collect();
            plot_group(&mut w, c, k, &list);
        }
        axes(&mut w, c, Group::Bar);
    } else {
        if !matches!(
            c.kind,
            ChartType::Column
                | ChartType::StackedColumn
                | ChartType::PercentColumn
                | ChartType::Bar
                | ChartType::StackedBar
                | ChartType::PercentBar
                | ChartType::Line
                | ChartType::LineMarkers
                | ChartType::StackedLine
                | ChartType::Area
                | ChartType::StackedArea
                | ChartType::Pie
                | ChartType::Doughnut
                | ChartType::Scatter
                | ChartType::Bubble
                | ChartType::Radar
                | ChartType::FilledRadar
        ) {
            log::warn!("pptx: {} chart written as a column chart", c.kind.label());
        }
        plot_group(&mut w, c, main, &indexed);
        let g = group_of(main);
        if !matches!(g, Group::Pie | Group::Doughnut) {
            axes(&mut w, c, g);
        }
    }
    if let Some(f) = &c.plot_fill {
        sp_pr(&mut w, Some(f), None);
    }
    w.close("c:plotArea");
    if let Some(pos) = &c.legend {
        let p = match pos.as_str() {
            "b" | "t" | "l" | "r" | "tr" => pos.as_str(),
            _ => "r",
        };
        w.open0("c:legend");
        w.val("c:legendPos", p);
        w.val("c:overlay", 0);
        words(&mut w, SIZE);
        w.close("c:legend");
    }
    w.val("c:plotVisOnly", 1);
    w.val("c:dispBlanksAs", "gap");
    w.close("c:chart");
    if let Some(f) = &c.chart_fill {
        sp_pr(&mut w, Some(f), None);
    }
    w.close("c:chartSpace");
    w.finish()
}
