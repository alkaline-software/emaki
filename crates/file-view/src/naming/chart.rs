//! The titles a chart is drawn with, its own and its two axes', which of the chart's parts each is, and the chart as it stands while one of them is written over. One drawing has every chart, in a workbook as on a slide (`gridcraft-chart`), so both find them here.

use gridcraft_chart::{lies, render, Chart, ChartData, ChartKind, HAlign, Measure, Prim, VAlign};
use gpui::App;

use super::{Shown, Written};

/// One of the titles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Title {
    Chart,
    /// Along the axis that goes across, and beside the one that goes up.
    Across,
    Up,
}

pub(crate) const TITLES: [Title; 3] = [Title::Chart, Title::Across, Title::Up];

impl Title {
    /// By the word a menu has for it.
    pub fn of(key: &str) -> Option<Title> {
        Some(match key {
            "chart" => Title::Chart,
            "across" => Title::Across,
            "up" => Title::Up,
            _ => return None,
        })
    }

    /// An axis title is its categories' or its values': where the bars lie the categories go up the side.
    pub fn of_categories(self, kind: ChartKind) -> bool {
        (self == Title::Up) == lies(kind)
    }

    fn put(self, chart: &mut Chart, words: String) {
        *match self {
            Title::Chart => &mut chart.title,
            _ if self.of_categories(chart.kind) => &mut chart.x_title,
            _ => &mut chart.y_title,
        } = Some(words);
    }

    /// Its words as they are drawn: one that has none of its own may have its only row's name.
    pub fn words(self, chart: &Chart, data: &ChartData) -> String {
        let own = match self {
            Title::Chart => match (&chart.title, &data.series[..]) {
                (None, [one]) => Some(one.name.as_str()),
                (own, _) => own.as_deref(),
            },
            _ if self.of_categories(chart.kind) => chart.x_title.as_deref(),
            _ => chart.y_title.as_deref(),
        };
        own.unwrap_or_default().trim().to_string()
    }
}

/// Which part of the drawing one of the titles is, `words` being what it says.
pub(crate) fn find(prims: &[Prim], title: Title, words: &str) -> Option<usize> {
    if words.is_empty() {
        return None;
    }
    prims.iter().position(|p| match p {
        Prim::Text { text, align: HAlign::Center, valign, rotation, .. } => {
            let stands = match title {
                Title::Chart => *valign == VAlign::Top && *rotation == 0.,
                Title::Across => *valign == VAlign::Bottom && *rotation == 0.,
                Title::Up => *valign == VAlign::Top && *rotation < 0.,
            };
            stands && (text == words || text.strip_suffix('…').is_some_and(|t| words.starts_with(t)))
        }
        _ => false,
    })
}

/// The chart drawn with what is typed in the place of one of its titles, which of its parts that is, and what of the words is seen: as many as the drawing has room for.
pub(crate) fn written<K>(chart: &Chart, data: &ChartData, (w, h): (f32, f32), m: &dyn Measure, title: Title, over: &Written<K>, cx: &App) -> Option<(Vec<Prim>, usize, Shown)> {
    let mut chart = chart.clone();
    // The room is the drawing's to say: it cuts what is longer.
    let mut room = if title == Title::Up { h } else { w };
    for _ in 0..24 {
        let size = |prims: &[Prim]| prims.iter().find_map(|p| if let Prim::Text { size, .. } = p { Some(*size) } else { None });
        // The size its letters have, from the drawing itself.
        title.put(&mut chart, "M".into());
        let first = render(&chart, data, w, h, m);
        let of = find(&first, title, "M").and_then(|i| size(&first[i..]))?;
        let shown = over.shown(room, |s| m.text_width(s, of, false), cx);
        title.put(&mut chart, shown.words.clone());
        let prims = render(&chart, data, w, h, m);
        if let Some(i) = prims.iter().position(|p| matches!(p, Prim::Text { text, .. } if *text == shown.words)) {
            return Some((prims, i, shown));
        }
        room *= 0.93;
    }
    None
}

#[cfg(test)]
mod tests {
    use gridcraft_chart::{ApproxMeasure, SeriesData};

    use super::*;

    #[test]
    fn the_titles_are_found_in_the_drawing_of_every_kind() {
        let row = |name: &str| SeriesData { name: name.into(), values: vec![Some(3.), Some(5.), Some(4.)], ..Default::default() };
        let data = ChartData { categories: vec!["Sales".into(), "Quarter".into(), "c".into()], series: vec![row("Revenue"), row("Sales")], ..Default::default() };
        let chart = |kind, title: Option<&str>, x: Option<&str>, y: Option<&str>| Chart { kind, title: title.map(String::from), x_title: x.map(String::from), y_title: y.map(String::from), data_labels: true, more: Default::default(), id: 0, anchor: Default::default(), series: Vec::new(), legend: gridcraft_chart::LegendPos::Right, gridlines: true, style: 0, source: None, by_rows: false, pivot: None };
        for kind in [ChartKind::ColumnClustered, ChartKind::BarClustered, ChartKind::Line, ChartKind::Scatter, ChartKind::Area] {
            let chart = chart(kind, Some("Sales"), Some("Quarter"), Some("Revenue in thousands and far more words than there is any room for"));
            let prims = render(&chart, &data, 300., 200., &ApproxMeasure);
            let at = TITLES.map(|t| find(&prims, t, &t.words(&chart, &data)).unwrap());
            assert!(at[0] < at[1] && at[1] < at[2], "{kind:?} {at:?}");
            assert!(matches!(&prims[at[0]], Prim::Text { y, .. } if *y < 20.));
            assert!(matches!(&prims[at[1]], Prim::Text { y, .. } if *y > 180.));
            assert!(matches!(&prims[at[2]], Prim::Text { rotation, .. } if *rotation < 0.));
        }
        // A pie has no axes, whatever is said of them.
        let pie = chart(ChartKind::Pie, None, Some("Quarter"), None);
        assert_eq!(find(&render(&pie, &data, 300., 200., &ApproxMeasure), Title::Across, "Quarter"), None);
        // One with no title of its own has its only row's name.
        let one = ChartData { series: vec![row("Revenue")], ..data };
        assert_eq!(Title::Chart.words(&pie, &one), "Revenue");
        assert_eq!(Title::Chart.words(&chart(ChartKind::Pie, Some(""), None, None), &one), "");
    }
}
