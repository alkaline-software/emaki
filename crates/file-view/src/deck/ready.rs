//! A chart's ready layouts, its colors, and the words along its axes. The colors are said on each series, as PowerPoint says them, so they are the chart's own in any program.

use deckcraft_color::{ColorTransform, SchemeSlot};
use deckcraft_model::chart::{Chart, ChartType};
use deckcraft_model::style::{ColorRef, Line};

use super::*;
use crate::menu::Entry;
use crate::ribbon::row_on;

const ACCENTS: [SchemeSlot; 6] = [SchemeSlot::Accent1, SchemeSlot::Accent2, SchemeSlot::Accent3, SchemeSlot::Accent4, SchemeSlot::Accent5, SchemeSlot::Accent6];

/// Whether a chart is of one round of parts, with no axes.
pub(super) fn round(kind: ChartType) -> bool {
    matches!(kind, ChartType::Pie | ChartType::Doughnut | ChartType::Sunburst | ChartType::Treemap | ChartType::Funnel)
}

/// The nth of `all` colors of a set: the six accents in turn, each round darker, or one accent from dark to light.
fn color(set: &str, n: usize, all: usize) -> ColorRef {
    if set == "colorful" {
        let c = ColorRef::scheme(ACCENTS[n % 6]);
        return match n / 6 {
            0 => c,
            1 => c.with(ColorTransform::LumMod(60000)),
            _ => c.with(ColorTransform::LumMod(80000)).with(ColorTransform::LumOff(20000)),
        };
    }
    let accent = set.strip_prefix("accent").and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).clamp(1, 6);
    let c = ColorRef::scheme(ACCENTS[accent - 1]);
    let at = (n as f64 + 0.5) / all.max(1) as f64;
    if all == 1 || (at - 0.5).abs() < 0.01 {
        c
    } else if at < 0.5 {
        c.with(ColorTransform::Shade((50000. + 100000. * at) as i32))
    } else {
        c.with(ColorTransform::Tint((100000. - 110000. * (at - 0.5)) as i32))
    }
}

/// A chart in a set of colors.
pub(super) fn colored(c: &mut Chart, set: &str) {
    if round(c.kind) && c.kind != ChartType::Funnel {
        for s in &mut c.series {
            let all = s.values.len();
            s.point_fills = (0..all).map(|n| (n, Fill::solid(color(set, n, all)))).collect();
        }
        return;
    }
    let all = c.series.len();
    for (n, s) in c.series.iter_mut().enumerate() {
        let ink = Fill::solid(color(set, n, all));
        let kind = s.kind.unwrap_or(c.kind);
        if matches!(kind, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine | ChartType::Stock | ChartType::Radar) {
            let was = s.line.clone().unwrap_or(Line { width: Some(2.25), ..Default::default() });
            s.line = Some(Line { fill: Some(ink), ..was });
        } else {
            s.fill = Some(ink);
            if let Some(line) = s.line.as_mut().filter(|l| matches!(l.fill, Some(Fill::Solid { .. }))) {
                line.fill = s.fill.clone();
            }
        }
    }
}

/// One of the ready layouts, by its number, the same as a sheet's chart has.
pub(super) fn laid(c: &mut Chart, n: u64, titles: (String, String)) {
    let axes = !round(c.kind);
    let (legend, labels, lines, named) = match n {
        1 => (Some("r"), false, true, false),
        2 => (Some("t"), true, false, false),
        3 => (Some("b"), false, true, false),
        4 => (Some("b"), true, false, false),
        5 => (None, false, true, true),
        _ => (Some("r"), false, true, true),
    };
    c.title.get_or_insert(titles.0);
    c.legend = legend.map(String::from);
    c.data_labels = labels;
    c.series.iter_mut().for_each(|s| s.data_labels = None);
    if axes {
        c.gridlines = lines;
        c.axis_titles = if named { (c.axis_titles.0.take().or(Some(titles.1.clone())), c.axis_titles.1.take().or(Some(titles.1))) } else { (None, None) };
    }
}

impl DeckPane {
    pub(super) fn layout_rows(&self) -> Vec<Entry> {
        let axes = self.chart_here().is_some_and(|c| !round(c.kind));
        [phrase("Legend at the Right"), phrase("Legend on Top, with Labels"), phrase("Legend Below, with Gridlines"), phrase("Legend Below, with Labels"), phrase("Axis Titles, No Legend"), phrase("Axis Titles and Legend")]
            .into_iter()
            .enumerate()
            .filter(|(n, _)| axes || *n < 4 && *n != 2)
            .map(|(n, words)| row_on("chart.ready", json!({ "layout": n + 1 }), "icons/layout-dashboard.svg", t(words), false))
            .collect()
    }

    pub(super) fn palette_rows() -> Vec<Entry> {
        let set = |key: &str, words: &'static str| row_on("chart.colors", json!({ "set": key }), "icons/palette.svg", t(words), false);
        vec![
            set("colorful", phrase("Colorful")),
            set("accent1", phrase("Monochromatic")),
            Entry::Rule,
            set("accent2", phrase("Accent 2")),
            set("accent3", phrase("Accent 3")),
            set("accent4", phrase("Accent 4")),
            set("accent5", phrase("Accent 5")),
            set("accent6", phrase("Accent 6")),
        ]
    }

    /// One of the chart's own commands. Whether it was one.
    pub(super) fn chart_command(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let Some(mut chart) = self.chart_here().cloned() else { return false };
        let label = match cmd {
            "chart.ready" => {
                laid(&mut chart, with["layout"].as_u64().unwrap_or(1), (t("Chart Title").into(), t("Axis Title").into()));
                "Quick Layout"
            }
            "chart.colors" => {
                colored(&mut chart, with["set"].as_str().unwrap_or("colorful"));
                "Change Colors"
            }
            "axes.said" => {
                let said = |i: usize| with["titles"][i].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
                chart.axis_titles = (said(0), said(1));
                "Axis Titles"
            }
            _ => return false,
        };
        let Some(id) = self.thing_shape().map(|s| s.id) else { return true };
        self.as_one(label, |s| put(s, id, chart), cx);
        true
    }
}

pub(super) fn put(s: &mut Session, id: ShapeId, mut chart: Chart) -> bool {
    s.edit(|deck, sel| {
        if let Some(ShapeKind::Chart(own)) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) {
            chart.raw = own.raw.as_ref().and_then(|raw| super::chart::patched(raw, own, &chart).or_else(|| Some(raw.clone())));
            **own = chart;
        }
        Ok(())
    })
    .is_ok()
}
