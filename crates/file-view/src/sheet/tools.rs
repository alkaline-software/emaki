//! A workbook's tools, a page at a time: `ribbon.rs` draws them, and every
//! press comes to the engine's command (`SheetPane::run`), to a card
//! (`office_ui.rs`) or to something asked (`asking.rs`). A table that is a
//! text file has its own one row (`strip.rs`).

use gridcraft_core::CellRef;
use gridcraft_model::style::Underline;
use gridcraft_model::workbook::CalcMode;
use gridcraft_model::{ChartKind, Color, ColumnShape, HAlign, Shape, ShapeTextAlign, ShapeTextAnchor, Style, Table};
use serde_json::{json, Value};

use super::data::a1;
use super::dialogs::Topic;
use super::letters::Turned;
use super::more::{one, MONEY, STUDIES, TOTALS};
use super::objects::What;
use super::paint::rgb;
use super::side::Which;
use super::strip::neat;
use super::*;
use crate::asking::{self, number, Asks, Dress};
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Colors, Entry as Typed, Face as Drawn, List, Row, Swatch};
use crate::ribbon::{call, does, menu, row, row_on, set, named, Do, Face, Hue, Kept as KeptPages, Ribbon, Set, Tool};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Insert,
    Draw,
    Page,
    Formulas,
    Data,
    Review,
    View,
    /// What is chosen has its own.
    Here,
    /// A table that is a text has one page, with no name.
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Here {
    Chart,
    Picture,
    Shape,
    Slicer,
    Pivot,
    Table,
    Graphic,
    Equation,
    Diagram,
    Model,
    Ink,
    /// A form control, or a group with one in it.
    Control,
    /// What stands at the top or the foot of a leaf, being written.
    Ends,
}

/// What a card asks for.
#[derive(Clone, PartialEq, Debug)]
pub enum Asked {
    Link,
    Comment,
    Reply,
    Name,
    Goal,
    Format,
    /// The cells a small chart draws, and its kind.
    Spark(&'static str),
    /// A rule for the cells that stand out, with one value or two.
    Stand(&'static str),
    /// What may be typed: one of a list, or a value between two.
    Offers,
    Between(&'static str),
    Cut,
    RowSize,
    ColumnSize,
    Size,
    Alt,
    ChartData,
    /// Where the tool that says it is folded to its icon.
    TableName,
    TableCells,
    /// A note of the older kind, with nobody's answer under it.
    Note,
    UsualWidth,
    /// Numbers that go on by a step.
    Series,
    Margins,
    Terms,
    Forecast,
    /// The cells a report is made from, and a column of it worked out.
    PivotSource,
    PivotField,
}

pub(super) const FORMATS: [(&str, &str, &str); 11] = [
    (phrase("General"), "icons/number-123.svg", "General"),
    (phrase("Number"), "icons/number-123.svg", "Number"),
    (phrase("Currency"), "icons/currency-dollar.svg", "Currency"),
    (phrase("Accounting"), "icons/currency-dollar.svg", "Accounting"),
    (phrase("Percentage"), "icons/percentage.svg", "Percentage"),
    (phrase("Short Date"), "icons/calendar.svg", "Short Date"),
    (phrase("Long Date"), "icons/calendar.svg", "Long Date"),
    (phrase("Time"), "icons/stopwatch.svg", "Time"),
    (phrase("Fraction"), "icons/math-x-divide-y.svg", "Fraction"),
    (phrase("Scientific"), "icons/number-123.svg", "Scientific"),
    (phrase("Text"), "icons/typography.svg", "Text"),
];

/// Each by its words, the engine's type and its kind of that type.
pub(super) const CHARTS: [(&str, &str, &str, &str); 54] = [
    (phrase("Column"), "column", "clustered", "icons/chart-bar.svg"),
    (phrase("Stacked Column"), "column", "stacked", "icons/chart-column-stacked.svg"),
    (phrase("Bar"), "bar", "clustered", "icons/chart-bar-horizontal.svg"),
    (phrase("Stacked Bar"), "bar", "stacked", "icons/chart-bar-stacked.svg"),
    (phrase("Line"), "line", "", "icons/chart-line.svg"),
    (phrase("Line with Markers"), "line", "markers", "icons/chart-line-dots.svg"),
    (phrase("Area"), "area", "", "icons/chart-area.svg"),
    (phrase("Pie"), "pie", "", "icons/chart-pie.svg"),
    (phrase("Doughnut"), "doughnut", "", "icons/chart-donut.svg"),
    (phrase("Scatter"), "scatter", "", "icons/chart-dots.svg"),
    (phrase("100% Stacked Column"), "column", "stacked100", "icons/chart-column-stacked.svg"),
    (phrase("100% Stacked Bar"), "bar", "stacked100", "icons/chart-bar-stacked.svg"),
    (phrase("Stacked Line"), "line", "stacked", "icons/chart-line.svg"),
    (phrase("Stacked Area"), "area", "stacked", "icons/chart-area.svg"),
    (phrase("Bubble"), "bubble", "", "icons/chart-bubble.svg"),
    (phrase("Radar"), "radar", "", "icons/chart-radar.svg"),
    (phrase("Histogram"), "histogram", "", "icons/chart-histogram.svg"),
    (phrase("Box and Whisker"), "boxWhisker", "", "icons/chart-boxplot.svg"),
    (phrase("Waterfall"), "waterfall", "", "icons/chart-waterfall.svg"),
    (phrase("Funnel"), "funnel", "", "icons/chart-funnel.svg"),
    (phrase("Treemap"), "treemap", "", "icons/treemap.svg"),
    (phrase("Sunburst"), "sunburst", "", "icons/target.svg"),
    (phrase("100% Stacked Line"), "line", "stacked100", "icons/chart-line.svg"),
    (phrase("100% Stacked Area"), "area", "stacked100", "icons/chart-area.svg"),
    (phrase("Filled Radar"), "radar", "filled", "icons/chart-radar.svg"),
    (phrase("Scatter with Straight Lines"), "scatter", "lines", "icons/chart-dots.svg"),
    (phrase("Scatter with Straight Lines and Markers"), "scatter", "linesMarkers", "icons/chart-dots.svg"),
    (phrase("Scatter with Smooth Lines"), "scatter", "smooth", "icons/chart-dots.svg"),
    (phrase("Scatter with Smooth Lines and Markers"), "scatter", "smoothMarkers", "icons/chart-dots.svg"),
    (phrase("Radar with Markers"), "radar", "markers", "icons/chart-radar.svg"),
    (phrase("Stock"), "stock", "", "icons/chart-bar.svg"),
    (phrase("Pareto"), "pareto", "", "icons/chart-histogram.svg"),
    (phrase("Clustered Column - Line"), "combo", "", "icons/chart-column-stacked.svg"),
    (phrase("Clustered Column - Line on Secondary Axis"), "combo", "secondary", "icons/chart-column-stacked.svg"),
    (phrase("Pie of Pie"), "pie", "ofPie", "icons/chart-pie.svg"),
    (phrase("Bar of Pie"), "pie", "barOfPie", "icons/chart-pie.svg"),
    (phrase("3-D Clustered Column"), "column", "clustered3d", "icons/chart-bar.svg"),
    (phrase("3-D Stacked Column"), "column", "stacked3d", "icons/chart-column-stacked.svg"),
    (phrase("3-D 100% Stacked Column"), "column", "stacked1003d", "icons/chart-column-stacked.svg"),
    (phrase("3-D Column"), "column", "ranks3d", "icons/chart-bar.svg"),
    (phrase("Clustered Cylinder"), "column", "cylinder3d", "icons/cylinder.svg"),
    (phrase("Clustered Cone"), "column", "cone3d", "icons/cone-solid.svg"),
    (phrase("Clustered Pyramid"), "column", "pyramid3d", "icons/pyramid.svg"),
    (phrase("3-D Clustered Bar"), "bar", "clustered3d", "icons/chart-bar-horizontal.svg"),
    (phrase("3-D Stacked Bar"), "bar", "stacked3d", "icons/chart-bar-stacked.svg"),
    (phrase("3-D 100% Stacked Bar"), "bar", "stacked1003d", "icons/chart-bar-stacked.svg"),
    (phrase("3-D Line"), "line", "3d", "icons/chart-line.svg"),
    (phrase("3-D Stacked Area"), "area", "stacked3d", "icons/chart-area.svg"),
    (phrase("3-D 100% Stacked Area"), "area", "stacked1003d", "icons/chart-area.svg"),
    (phrase("3-D Pie"), "pie", "3d", "icons/chart-pie.svg"),
    (phrase("3-D Surface"), "surface", "", "icons/chart-area.svg"),
    (phrase("Wireframe 3-D Surface"), "surface", "wire", "icons/chart-area.svg"),
    (phrase("Contour"), "surface", "contour", "icons/chart-area.svg"),
    (phrase("Wireframe Contour"), "surface", "contourWire", "icons/chart-area.svg"),
];
/// How many of them a menu has at once, the rest in the one behind it, and from where those in three dimensions are, which have one of their own.
pub(super) const USUAL: usize = 10;
pub(super) const DEEP: usize = 36;

/// In Excel's order, a line between its groups.
pub(super) const BORDERS: [(&str, &str, &str); 13] = [
    (phrase("Bottom Border"), "bottom", "icons/border-bottom.svg"),
    (phrase("Top Border"), "top", "icons/border-top.svg"),
    (phrase("Left Border"), "left", "icons/border-left.svg"),
    (phrase("Right Border"), "right", "icons/border-right.svg"),
    (phrase("No Border"), "none", "icons/border-none.svg"),
    (phrase("All Borders"), "all", "icons/border-all.svg"),
    (phrase("Outside Borders"), "outside", "icons/border-outer.svg"),
    (phrase("Thick Outside Borders"), "thickOutside", "icons/border-outer-thick.svg"),
    (phrase("Inside Borders"), "inside", "icons/border-inner.svg"),
    (phrase("Double Bottom Border"), "doubleBottom", "icons/border-bottom-double.svg"),
    (phrase("Thick Bottom Border"), "thickBottom", "icons/border-bottom-thick.svg"),
    (phrase("Top and Bottom Border"), "topBottom", "icons/border-top-bottom.svg"),
    (phrase("Top and Double Bottom Border"), "topDoubleBottom", "icons/border-top-bottom-double.svg"),
];

fn borders() -> Vec<Entry> {
    let mut rows: Vec<Entry> = BORDERS.iter().map(|(words, preset, icon)| row("home.borders", json!({ "preset": preset }), icon, t(words))).collect();
    rows.insert(9, Entry::Rule);
    rows.insert(4, Entry::Rule);
    rows
}

/// What the engine calls one of the first.
fn engine_shape(name: &str) -> Option<&'static str> {
    Some(match name {
        "rect" => "rectangle",
        "roundRect" => "roundedRectangle",
        "ellipse" => "ellipse",
        "triangle" => "triangle",
        "line" => "line",
        "straightConnector1" => "arrow",
        _ => return None,
    })
}

/// The functions by what they are for: the tool, its words, and the
/// engine's names of the kinds in it.
const FUNCTIONS: [(&str, &str, &str, &[&str]); 11] = [
    ("sheet-fn-money", "icons/currency-dollar.svg", phrase("Financial"), &["financial"]),
    ("sheet-fn-logic", "icons/arrows-split.svg", phrase("Logical"), &["logical"]),
    ("sheet-fn-text", "icons/typography.svg", phrase("Text"), &["text"]),
    ("sheet-fn-date", "icons/calendar.svg", phrase("Date & Time"), &["datetime"]),
    ("sheet-fn-look", "icons/search.svg", phrase("Lookup & Reference"), &["lookup"]),
    ("sheet-fn-math", "icons/square-root-2.svg", phrase("Math & Trig"), &["mathtrig"]),
    ("sheet-fn-stat", "icons/chart-histogram.svg", phrase("Statistical"), &["statistical"]),
    ("sheet-fn-info", "icons/info.svg", phrase("Information"), &["information"]),
    ("sheet-fn-tech", "icons/ruler-2.svg", phrase("Engineering"), &["engineering"]),
    ("sheet-fn-base", "icons/database.svg", phrase("Database"), &["database"]),
    ("sheet-fn-old", "icons/history.svg", phrase("Compatibility"), &["compatibility"]),
];
/// How many of them have a tool of their own, the rest in one menu.
const FIRST: usize = 6;

/// What two of them are called beside their icons, in the languages whose
/// whole names would make a third row of the page.
const BRIEF: [(&str, &str); 2] = [("sheet-fn-look", phrase("Lookup & Reference|short")), ("sheet-fn-math", phrase("Math & Trig|short"))];

/// The looks a cell can be given by name.
const STYLES: [(&str, &str); 26] = [
    (phrase("Normal"), "Normal"),
    (phrase("Good"), "Good"),
    (phrase("Bad"), "Bad"),
    (phrase("Neutral"), "Neutral"),
    (phrase("Input"), "Input"),
    (phrase("Output"), "Output"),
    (phrase("Calculation"), "Calculation"),
    (phrase("Note"), "Note"),
    (phrase("Warning Text"), "Warning Text"),
    (phrase("Total"), "Total"),
    (phrase("Title"), "Title"),
    (phrase("Heading 1"), "Heading 1"),
    (phrase("Heading 2"), "Heading 2"),
    (phrase("Heading 3"), "Heading 3"),
    ("20%", "20% - Accent1"),
    ("20%", "20% - Accent2"),
    ("20%", "20% - Accent3"),
    ("20%", "20% - Accent4"),
    ("20%", "20% - Accent5"),
    ("20%", "20% - Accent6"),
    ("100%", "Accent1"),
    ("100%", "Accent2"),
    ("100%", "Accent3"),
    ("100%", "Accent4"),
    ("100%", "Accent5"),
    ("100%", "Accent6"),
];

/// How a rule that makes cells stand out paints them, as Excel begins.
pub(super) const STANDS: &str = "lightRedFillDarkRedText";

/// A number format in the words of the list, by what its code is made of.
fn format_name(code: &str) -> &'static str {
    // What stands in quotes or brackets is no part of the pattern.
    let (mut bare, mut quoted, mut held) = (String::new(), false, false);
    for c in code.split(';').next().unwrap_or("").chars() {
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => held = true,
            ']' if !quoted => held = false,
            c if !quoted && !held => bare.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    let money = code.contains(['$', '€', '£', '¥', '₩']);
    if code.eq_ignore_ascii_case("general") || code.is_empty() {
        t("General")
    } else if bare.contains('%') {
        t("Percentage")
    } else if bare.contains("e+") {
        t("Scientific")
    } else if bare == "@" {
        t("Text")
    } else if bare.contains("?/") || bare.contains("#/") {
        t("Fraction")
    } else if code == "checkbox" {
        t("General")
    } else if bare.contains(['0', '#']) {
        if money && bare.contains('_') && bare.contains('*') {
            t("Accounting")
        } else if money {
            t("Currency")
        } else {
            t("Number")
        }
    } else if bare.contains(['y', 'd']) {
        t("Date")
    } else if bare.contains(['h', 's']) {
        t("Time")
    } else {
        t("Custom")
    }
}

/// The theme's colors, each from light to dark, keyed as the engine takes
/// them.
fn theme_colors(theme: &gridcraft_model::Theme) -> Vec<Vec<Swatch>> {
    (0..10u8)
        .map(|slot| {
            let light = Color::Theme(slot, 0).resolve(theme).map_or(0, |[r, g, b]| (r.max(g).max(b) as u32 + r.min(g).min(b) as u32) / 2);
            let tints: [f64; 5] = if light > 203 {
                [-0.05, -0.15, -0.25, -0.35, -0.5]
            } else if light < 51 {
                [0.5, 0.35, 0.25, 0.15, 0.05]
            } else {
                [0.8, 0.6, 0.4, -0.25, -0.5]
            };
            std::iter::once(0.)
                .chain(tints)
                .filter_map(|tint| {
                    let c = Color::Theme(slot, (tint * 1000.) as i16).resolve(theme)?;
                    Some(Swatch { key: json!({"theme": slot, "tint": tint}).to_string().into(), color: rgb(c) })
                })
                .collect()
        })
        .collect()
}

/// A color as a card's key has it.
pub(super) fn color_of(key: &str) -> Option<Color> {
    match serde_json::from_str::<Value>(key) {
        Ok(Value::Object(o)) => Some(Color::Theme(o.get("theme")?.as_u64()?.min(11) as u8, (o.get("tint").and_then(Value::as_f64).unwrap_or(0.) * 1000.) as i16)),
        _ => Color::from_hex(key),
    }
}

/// Values typed in one field, parted as people part them.
fn listed(typed: &str) -> Vec<String> {
    typed.split([',', '，', ';', '；', '、', '\n']).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect()
}

impl SheetPane {
    pub(super) fn here(&self) -> Option<Here> {
        if self.leaf.writing.is_some() {
            return Some(Here::Ends);
        }
        if let Some(here) = self.thing_here() {
            return Some(here);
        }
        match self.object.map(|o| o.what) {
            Some(What::Chart) => Some(Here::Chart),
            Some(What::Image) => Some(Here::Picture),
            Some(What::Shape) => Some(Here::Shape),
            Some(What::Slicer) => Some(Here::Slicer),
            Some(What::Control | What::Tie) => Some(Here::Control),
            None if self.pivot_here().is_some() => Some(Here::Pivot),
            None => self.table_here().map(|_| Here::Table),
        }
    }

    /// What is chosen may have changed: its page comes and goes with it.
    pub(super) fn follow(&mut self) {
        let here = self.here();
        if here != self.was_here {
            self.was_here = here;
            let turns = here.map(|h| !matches!(h, Here::Table | Here::Pivot));
            self.pages.follow(Tab::Here, turns);
        }
    }

    pub(super) fn at_now(&self) -> CellRef {
        CellRef::new(self.sel.active.0, self.sel.active.1)
    }

    pub(super) fn table_here(&self) -> Option<&Table> {
        let at = self.at_now();
        self.data.book()?.sheet().tables.iter().find(|x| x.range.contains(at))
    }

    pub(super) fn style_here(&self) -> Style {
        let at = self.at_now();
        let mut st = self.data.book().map(|b| b.style_of(at).into_owned()).unwrap_or_default();
        // Of a cell being written in, the letters chosen.
        if let Some(l) = self.letters() {
            st.font = l.now(&st.font);
        }
        st
    }

    fn home(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (st, at, theme) = (self.style_here(), self.at_now(), &b.wb().theme);
        let color = |c: &Color| c.resolve(theme).map(rgb);
        let merged = b.sheet().merge_at(at).is_some();
        let align = |key: &str, at: HAlign, icon: &'static str, words: &'static str| row_on("home.formatCells", json!({"style": {"align": {"h": key}}}), icon, t(words), st.align.h == at);
        vec![
            set(Hue::Text, vec![
                    call("sheet-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(crate::font_list::shown(&st.font.name).to_string(), 108.)),
                    call("sheet-size", "icons/a-large-small.svg", phrase("Font Size"), Self::drop_sizes).face(Face::Words(neat(st.font.size as f64), 58.)),
                ]),
            set(Hue::Text, vec![
                    does("sheet-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "home.bold", json!({})).lit(st.font.bold),
                    does("sheet-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "home.italic", json!({})).lit(st.font.italic),
                    does("sheet-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "home.underline", json!({})).lit(st.font.underline != Underline::None).kinds(
                        "sheet-underline-kinds",
                        phrase("Underline Style"),
                        Do::Menu(vec![
                            row_on("home.underline", json!({}), "icons/underline.svg", t("Underline"), !matches!(st.font.underline, Underline::None | Underline::Double)),
                            row_on("home.doubleUnderline", json!({}), "icons/underline.svg", t("Double Underline"), st.font.underline == Underline::Double),
                        ]),
                    ),
                    menu("sheet-borders", "icons/border-all.svg", phrase("Borders"), borders()),
                    call("sheet-fill", "icons/bucket-droplet.svg", phrase("Fill Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-fill", w, cx)).face(Face::Color(color(&st.fill.fg).filter(|_| st.fill.pattern != gridcraft_model::style::PatternType::None))),
                    call("sheet-ink", "icons/text-color.svg", phrase("Font Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-ink", w, cx)).face(Face::Color(color(&st.font.color).or(Some(gpui::black())))),
                ]),
            set(Hue::Lay, vec![
                    does("sheet-left", "icons/align-left.svg", phrase("Align Left"), "home.alignLeft", json!({})).lit(st.align.h == HAlign::Left),
                    does("sheet-center", "icons/align-center.svg", phrase("Center"), "home.alignCenter", json!({})).lit(st.align.h == HAlign::Center),
                    does("sheet-right", "icons/align-right.svg", phrase("Align Right"), "home.alignRight", json!({})).lit(st.align.h == HAlign::Right),
                    does("sheet-wrap", "icons/text-wrap.svg", phrase("Wrap Text"), "home.wrapText", json!({})).lit(st.align.wrap).kinds(
                        "sheet-wrap-kinds",
                        phrase("Text Control"),
                        Do::Menu(vec![
                            row_on("home.wrapText", json!({}), "icons/text-wrap.svg", t("Wrap Text"), st.align.wrap),
                            row_on("home.shrinkToFit", json!({}), "icons/arrows-horizontal.svg", t("Shrink to Fit"), st.align.shrink),
                            Entry::Rule,
                            align("Justify", HAlign::Justify, "icons/align-justified.svg", phrase("Justify")),
                            align("Distributed", HAlign::Distributed, "icons/text-distribute.svg", phrase("Distributed")),
                            align("CenterAcross", HAlign::CenterAcross, "icons/align-center.svg", phrase("Center Across Selection")),
                        ]),
                    ),
                    call("sheet-merge", "icons/merge-cells.svg", phrase("Merge & Center"), |this: &mut Self, w, cx| this.menu_act("merge", w, cx)).lit(merged).kinds(
                        "sheet-merge-kinds",
                        phrase("Merge Options"),
                        Do::Menu(vec![
                            row("home.mergeCenter", json!({}), "icons/merge-cells.svg", t("Merge & Center")),
                            row("home.mergeAcross", json!({}), "icons/arrows-horizontal.svg", t("Merge Across")),
                            row("home.mergeCells", json!({}), "icons/merge-cells.svg", t("Merge Cells")),
                            row("home.unmergeCells", json!({}), "icons/split-cells.svg", t("Unmerge Cells")),
                        ]),
                    ),
                ]),
            // What a sheet is opened for, in the one row there may be.
            set(Hue::Data, vec![
                    sum_tool("sheet-sum", "sheet-sum-kinds"),
                    menu("sheet-sort", "icons/sort-ascending.svg", phrase("Sort & Filter"), self.sorts()).lit(self.any_filter()),
                ]),
            set(Hue::Data, vec![
                    menu("sheet-number", "icons/number-123.svg", phrase("Number Format"), {
                        let now = format_name(&st.num_fmt.0);
                        let mut rows: Vec<Entry> = FORMATS.iter().map(|(words, icon, name)| row_on("home.numberFormat", json!({ "format": name }), icon, t(words), now == t(words))).collect();
                        rows.extend([Entry::Rule, one("ask:format", "icons/code.svg", phrase("Custom…"))]);
                        rows
                    })
                    .face(Face::Words(format_name(&st.num_fmt.0).into(), 92.)),
                    menu("sheet-money", "icons/currency-dollar.svg", phrase("Accounting Number Format"), MONEY.iter().map(|sign| row("home.accounting", json!({ "symbol": sign }), "icons/currency-dollar.svg", *sign)).collect()),
                    does("sheet-percent", "icons/percentage.svg", phrase("Percent Style"), "home.percent", json!({})),
                    does("sheet-comma", "icons/comma.svg", phrase("Comma Style"), "home.comma", json!({})),
                    does("sheet-decimal-more", "icons/decimal-more.svg", phrase("Increase Decimal"), "home.increaseDecimal", json!({})),
                    does("sheet-decimal-less", "icons/decimal-less.svg", phrase("Decrease Decimal"), "home.decreaseDecimal", json!({})),
                ]),
        ]
    }

    /// What sorts and what filters, as rows of one menu.
    fn sorts(&self) -> Vec<Entry> {
        let mut rows = vec![one("sort-up", "icons/sort-ascending.svg", phrase("Sort Ascending")), one("sort-down", "icons/sort-descending.svg", phrase("Sort Descending")), one("card:sort", "icons/adjustments-horizontal.svg", phrase("Custom Sort…")), Entry::Rule];
        rows.push(Entry::Choice { id: "filter".into(), icon: "icons/filter.svg", label: t("Filter").into(), picture: false, chosen: self.filters() });
        rows.extend(self.refilters());
        rows
    }

    /// Whether the cells have their filters' buttons.
    fn filters(&self) -> bool {
        // A table's own, where the chosen cell is in one.
        self.table_here().map_or_else(|| self.data.book().is_some_and(|b| b.sheet().autofilter.is_some()), |t| t.filter_button)
    }

    /// What is done to a filter that keeps rows out.
    fn refilters(&self) -> Vec<Entry> {
        if self.any_filter() { vec![one("filter-off", "icons/filter-off.svg", phrase("Clear Filters")), row("data.reapply", json!({}), "icons/refresh.svg", t("Reapply"))] } else { Vec::new() }
    }

    fn insert_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        vec![
            named(Hue::Put, vec![
                call("sheet-table", "icons/insert-table.svg", phrase("Table"), |this: &mut Self, w, cx| this.drop_tables("sheet-table", w, cx)).lit(self.table_here().is_some()),
                call("sheet-pivot", "icons/table-options.svg", phrase("PivotTable"), Self::drop_pivots),
                self.slicer_tool("sheet-slicers"),
                self.forms_tool(),
            ]),
            named(Hue::Put, vec![
                call("sheet-picture", "icons/photo.svg", phrase("Insert Picture…"), Self::ask_picture).short(phrase("Picture")).kinds("sheet-picture-kinds", phrase("Insert Picture From"), Do::Menu(crate::parts::screen::rows())),
                call("sheet-shape", "icons/shapes.svg", phrase("Shapes"), |this: &mut Self, w, cx| this.drop_shapes("sheet-shape", w, cx)),
                does("sheet-tick", "icons/checkbox.svg", phrase("Checkbox"), "insert.checkbox", json!({})),
                call("sheet-icons", crate::parts::icons::INSERT.0, crate::parts::icons::INSERT.1, Self::drop_icons),
                call("sheet-model", crate::parts::model3d::INSERT.0, crate::parts::model3d::INSERT.1, |this: &mut Self, _, cx| this.ask_model(cx)),
                call("sheet-diagram", crate::parts::diagram::INSERT.0, crate::parts::diagram::INSERT.1, Self::drop_layouts),
            ]),
            named(Hue::Data, vec![
                menu("sheet-chart", "icons/chart-pie.svg", phrase("Insert Chart"), {
                    let mut rows = vec![row("insert.recommendedCharts", json!({}), "icons/sparkles.svg", t("Recommended Charts")), Entry::Rule];
                    rows.extend(chart_rows(0..USUAL, "insert.chart", &json!({}), None));
                    rows.extend([Entry::Rule, one("more:charts", "icons/ellipsis.svg", phrase("More…"))]);
                    rows
                })
                .short(phrase("Chart")),
                menu(
                    "sheet-spark",
                    "icons/chart-line.svg",
                    phrase("Sparklines"),
                    vec![one("ask:spark-line", "icons/chart-line.svg", phrase("Line")), one("ask:spark-column", "icons/chart-bar.svg", phrase("Column")), one("ask:spark-win", "icons/arrows-vertical.svg", phrase("Win/Loss"))],
                ),
            ]),
            named(Hue::Text, vec![
                call("sheet-link", "icons/link.svg", phrase("Link"), |this: &mut Self, w, cx| this.open_form(Topic::of("link"), "sheet-link", w, cx)).lit(b.sheet().hyperlinks.contains_key(&self.at_now())),
                call("sheet-comment", "icons/message-plus.svg", phrase("Comment"), |this: &mut Self, w, cx| this.ask_for(if this.noted_here() { Asked::Reply } else { Asked::Comment }, "sheet-comment", w, cx)).lit(self.noted_here()),
            ]),
            named(Hue::Text, vec![
                does("sheet-words-box", "icons/square-letter-a.svg", phrase("Text Box"), "insert.textBox", json!({"text": ""})),
                call("sheet-head-foot", "icons/app-window.svg", phrase("Header & Footer"), Self::write_heads).lit(!b.sheet().print.header.is_empty() || !b.sheet().print.footer.is_empty()),
                call("sheet-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols),
                call("sheet-word-art", "icons/letter-a.svg", phrase("WordArt"), Self::drop_word_art),
                call("sheet-equation", crate::parts::equation::INSERT.0, crate::parts::equation::INSERT.1, Self::equation_new),
            ]),
        ]
    }

    /// Large words in the workbook's own colors, in a box with no ground and no line.
    fn drop_word_art(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.data.book().map(|b| b.wb().theme.clone()) else { return };
        let cells = (1u8..=10)
            .filter(|i| !matches!(i, 2 | 3 | 10))
            .map(|i| {
                let ink = super::art::ink(&Color::Theme(i, 0), &book);
                let face = Drawn::Draw(Rc::new(move |b: Bounds<Pixels>, own: Hsla, window: &mut Window| {
                    // A bold A. The book's black is the window's ink.
                    let (c, h) = (b.center(), f32::from(b.size.height) * 0.32);
                    let mut p = gpui::PathBuilder::stroke(px(4.5));
                    p.move_to(c + point(px(-h * 0.85), px(h)));
                    p.line_to(c + point(px(0.), px(-h)));
                    p.line_to(c + point(px(h * 0.85), px(h)));
                    p.move_to(c + point(px(-h * 0.5), px(h * 0.4)));
                    p.line_to(c + point(px(h * 0.5), px(h * 0.4)));
                    if let Ok(p) = p.build() {
                        window.paint_path(p, ink.filter(|_| i > 1).unwrap_or(own));
                    }
                }));
                let words = match i {
                    1 => t("Black"),
                    4 => t("Accent 1"),
                    5 => t("Accent 2"),
                    6 => t("Accent 3"),
                    7 => t("Accent 4"),
                    8 => t("Accent 5"),
                    _ => t("Accent 6"),
                };
                PickCell { key: i.to_string().into(), words: words.into(), face }
            })
            .collect();
        self.drop("sheet-word-art", Card::Cells(Cells { cells, across: 7, size: (36., 36.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    fn make_word_art(&mut self, ink: u8, cx: &mut Context<Self>) {
        let mark = self.data.book().map(|b| b.mark());
        crate::ribbon::Ribbon::command(self, "insert.textBox", json!({"text": t("Your text here"), "width": 420, "height": 78}), cx);
        if let Some(o) = self.object {
            self.reshape(
                o,
                |s| {
                    (s.fill, s.line, s.format.no_line) = (Color::default(), Color::default(), true);
                    (s.format.font_size, s.format.bold, s.format.text_color) = (Some(40.), true, Some(Color::Theme(ink, 0)));
                    (s.format.align, s.format.anchor) = (Some(ShapeTextAlign::Center), Some(ShapeTextAnchor::Middle));
                    true
                },
                cx,
            );
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
    }

    /// Slicers for the table or the report the chosen cell is in, and a report's line of time.
    fn slicer_tool(&self, id: &'static str) -> Tool<Self> {
        let (pivot, table) = (self.pivot_here().is_some(), self.table_here().is_some());
        let mut rows = vec![one("card:slicers", "icons/view-list.svg", phrase("Insert Slicer…"))];
        if pivot {
            rows.push(one("card:timelines", "icons/calendar.svg", phrase("Insert Timeline…")));
        }
        menu(id, "icons/view-list.svg", phrase("Slicer"), rows).live(pivot || table)
    }

    fn formulas_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        // While a formula is being written the functions go into it, and
        // the rest wait.
        let free = self.edit.is_none();
        let calc = &b.wb().calc;
        let mode = |key: &str, at: CalcMode, words: &'static str| row_on("formulas.calculationOptions", json!({ "mode": key }), "icons/refresh.svg", t(words), calc.mode == at);
        let names: Vec<_> = b.wb().names.iter().filter(|n| !n.hidden && !n.name.starts_with('_')).collect();
        let mut rows = vec![
            one("card:name", "icons/plus.svg", phrase("Define Name…")),
            one("card:names", "icons/list-details.svg", phrase("Name Manager…")),
            one("card:names-from", "icons/box-align-top.svg", phrase("Create from Selection…")),
        ];
        if !names.is_empty() {
            rows.push(Entry::Rule);
            rows.extend(names.iter().map(|n| row("edit.goTo", json!({"reference": n.name}), "icons/tag.svg", n.name.clone())));
            rows.extend([Entry::Rule, one("names-out", "icons/trash.svg", phrase("Delete a Name"))]);
        }
        let mut library = vec![sum_tool("sheet-sums", "sheet-sums-kinds").live(free), call("sheet-fn", "icons/math-function.svg", phrase("Insert Function"), |this: &mut Self, w, cx| this.drop_functions("sheet-fn", &[], w, cx)).short(phrase("Insert Function|short"))];
        library.extend(FUNCTIONS[..FIRST].iter().zip(DROPS).map(|((id, icon, words, _), act)| call(id, icon, words, act).short(BRIEF.iter().find(|b| b.0 == *id).map_or(*words, |b| b.1))));
        library.push(menu("sheet-fn-more", "icons/ellipsis.svg", phrase("More Functions"), FUNCTIONS[FIRST..].iter().enumerate().map(|(i, (_, icon, words, _))| Entry::choice(format!("fn:{}", FIRST + i), icon, t(words))).collect()));
        vec![
            named(Hue::Put, library),
            named(Hue::Text, vec![menu("sheet-names", "icons/tag.svg", phrase("Defined Names"), rows).live(free)]),
            named(Hue::Data, vec![does("sheet-calc", "icons/refresh.svg", phrase("Calculate Now"), "formulas.calculateNow", json!({})).short(phrase("Calculate Now|short")).live(free).kinds(
                "sheet-calc-how",
                phrase("Calculation Options"),
                Do::Menu(vec![
                    mode("automatic", CalcMode::Automatic, phrase("Automatic")),
                    mode("automaticExceptTables", CalcMode::AutomaticExceptTables, phrase("Automatic Except for Data Tables")),
                    mode("manual", CalcMode::Manual, phrase("Manual")),
                    Entry::Rule,
                    row_on("formulas.calculationOptions", json!({"iterative": !calc.iterative}), "icons/repeat.svg", t("Enable Iterative Calculation"), calc.iterative),
                    one("card:calc", "icons/settings-2.svg", phrase("Iteration Settings…")),
                    Entry::Rule,
                    row("formulas.calculateSheet", json!({}), "icons/refresh.svg", t("Calculate Sheet")),
                ]),
            )]),
            named(Hue::Plain, vec![
                does("sheet-formulas", "icons/code.svg", phrase("Show Formulas"), "formulas.showFormulas", json!({})).lit(b.sheet().show_formulas).live(free),
                call("sheet-reads", "icons/arrow-left.svg", phrase("Trace Precedents"), |this: &mut Self, _, cx| this.trace(true, cx)).short(phrase("Trace Precedents|short")).live(free),
                call("sheet-read-by", "icons/arrow-right.svg", phrase("Trace Dependents"), |this: &mut Self, _, cx| this.trace(false, cx)).short(phrase("Trace Dependents|short")).live(free),
                call("sheet-wrong", "icons/alert-triangle.svg", phrase("Error Checking"), |this: &mut Self, w, cx| this.open_wrongs("sheet-wrong", w, cx)).live(free),
                call("sheet-steps", "icons/list-numbers.svg", phrase("Evaluate Formula"), |this: &mut Self, w, cx| if this.data.holds(this.sel.active.0, this.sel.active.1).starts_with('=') { this.open_form(Topic::of("steps"), "sheet-steps", w, cx) } else { this.say(t("This cell has no formula."), cx) }).live(free),
                call("sheet-watch", "icons/eye.svg", phrase("Watch Window"), |this: &mut Self, w, cx| this.open_form(Topic::of("watch"), "sheet-watch", w, cx)).live(free),
                call("sheet-arrows-out", "icons/eraser.svg", phrase("Remove Arrows"), |this: &mut Self, _, cx| {
                    this.arrows.clear();
                    cx.notify();
                })
                .live(!self.arrows.is_empty()),
            ]),
        ]
    }

    fn data_page(&self) -> Vec<Set<Self>> {
        let cut = |at: &str, words: &'static str| row("data.textToColumns", json!({ "delimiters": [at] }), "icons/columns-2.svg", t(words));
        let total = |how: &str, words: &'static str, icon: &'static str| row("totals", json!({ "function": how }), icon, t(words));
        let mut filters = self.refilters();
        filters.push(one("ask:terms", "icons/list-search.svg", phrase("Advanced Filter…")));
        vec![
            named(Hue::Lay, vec![
                menu("sheet-sort", "icons/sort-ascending.svg", phrase("Sort"), vec![one("sort-up", "icons/sort-ascending.svg", phrase("Sort Ascending")), one("sort-down", "icons/sort-descending.svg", phrase("Sort Descending")), Entry::Rule, one("card:sort", "icons/adjustments-horizontal.svg", phrase("Custom Sort…"))]),
                call("sheet-filter", "icons/filter.svg", phrase("Filter"), |this: &mut Self, w, cx| this.filter_tool(w, cx)).lit(self.filters()).kinds("sheet-filter-kinds", phrase("Filter Options"), Do::Menu(filters)),
            ]),
            named(Hue::Data, vec![
                menu("sheet-cut", "icons/columns-2.svg", phrase("Text to Columns"), vec![cut(",", phrase("Comma")), cut("\t", phrase("Tab")), cut(";", phrase("Semicolon")), cut(" ", phrase("Space")), one("ask:cut", "icons/ellipsis.svg", phrase("Other…")), Entry::Rule, one("card:cut", "icons/settings-2.svg", phrase("More Options…"))]),
                does("sheet-flash", "icons/sparkles.svg", phrase("Flash Fill"), "edit.flashFill", json!({})),
                call("sheet-repeated", "icons/copy-minus.svg", phrase("Remove Duplicates"), |this: &mut Self, w, cx| this.open_form(Topic::of("repeated"), "sheet-repeated", w, cx)),
                menu(
                    "sheet-allow",
                    "icons/circle-check.svg",
                    phrase("Data Validation"),
                    vec![
                        one("ask:offers", "icons/list-bullets.svg", phrase("List…|cells")),
                        one("ask:whole", "icons/number-123.svg", phrase("Whole Number…")),
                        one("ask:decimal", "icons/number-123.svg", phrase("Decimal…")),
                        one("ask:date", "icons/calendar.svg", phrase("Date…")),
                        one("ask:time", "icons/stopwatch.svg", phrase("Time…")),
                        one("ask:length", "icons/ruler-2.svg", phrase("Text Length…")),
                        one("ask:test", "icons/math-function.svg", phrase("Custom…")),
                        Entry::Rule,
                        one("card:allow", "icons/settings-2.svg", phrase("More Options…")),
                        row("data.validation", json!({"clear": true}), "icons/eraser.svg", t("Any Value")),
                        row("data.circleInvalid", json!({}), "icons/alert-circle.svg", t("Circle Invalid Data")),
                    ],
                ),
                call("sheet-gather", "icons/arrows-join.svg", phrase("Consolidate…"), |this: &mut Self, w, cx| this.open_form(Topic::of("gather"), "sheet-gather", w, cx)),
                menu(
                    "sheet-bring",
                    "icons/database.svg",
                    phrase("Get Data"),
                    vec![one("text-in", "icons/file-text.svg", phrase("From Text/CSV…")), one("workbook-in", "icons/insert-table.svg", phrase("From Workbook…")), Entry::Rule, one("refresh-all", "icons/refresh-cw.svg", phrase("Refresh All"))],
                ),
            ]),
            named(Hue::Lay, vec![
                menu(
                    "sheet-group",
                    "icons/fold.svg",
                    phrase("Group"),
                    vec![
                        row("data.group", json!({"by": "rows"}), "icons/fold.svg", t("Group Rows")),
                        row("data.group", json!({"by": "cols"}), "icons/fold.svg", t("Group Columns")),
                        row("data.ungroup", json!({"by": "rows"}), "icons/unfold.svg", t("Ungroup Rows")),
                        row("data.ungroup", json!({"by": "cols"}), "icons/unfold.svg", t("Ungroup Columns")),
                        Entry::Rule,
                        row("data.hideDetail", json!({}), "icons/eye-off.svg", t("Hide Detail")),
                        row("data.showDetail", json!({}), "icons/eye.svg", t("Show Detail")),
                        one("more:levels", "icons/list-tree.svg", phrase("Outline Level…")),
                        Entry::Rule,
                        row("data.outline", json!({"auto": true}), "icons/sparkles.svg", t("Auto Outline")),
                        row("data.outline", json!({"clear": true}), "icons/eraser.svg", t("Clear Outline")),
                        one("card:outline", "icons/settings-2.svg", phrase("Settings…|sheet")),
                    ],
                ),
                menu("sheet-totals", "icons/sum.svg", phrase("Subtotal"), vec![total("sum", phrase("Sum"), "icons/sum.svg"), total("average", phrase("Average"), "icons/math-avg.svg"), total("count", phrase("Count"), "icons/hash.svg"), total("max", phrase("Max"), "icons/math-max.svg"), Entry::Rule, one("card:totals", "icons/settings-2.svg", phrase("More Options…"))]),
            ]),
            named(Hue::Data, vec![
                call("sheet-goal", "icons/gauge.svg", phrase("Goal Seek"), |this: &mut Self, w, cx| this.ask_for(Asked::Goal, "sheet-goal", w, cx)).kinds(
                    "sheet-what-if",
                    phrase("What-If Analysis"),
                    Do::Menu(vec![one("card:scenarios", "icons/stack-2.svg", phrase("Scenario Manager…")), one("ask:goal", "icons/gauge.svg", phrase("Goal Seek…")), one("card:what-if", "icons/table-options.svg", phrase("Data Table…"))]),
                ),
                call("sheet-forecast", "icons/trending-up.svg", phrase("Forecast Sheet…"), |this: &mut Self, w, cx| this.ask_for(Asked::Forecast, "sheet-forecast", w, cx)),
                menu("sheet-study", "icons/chart-dots.svg", phrase("Data Analysis"), STUDIES.iter().map(|(key, words)| Entry::choice(format!("card:study {key}"), "icons/chart-dots.svg", t(words))).collect()),
                call("sheet-solver", "icons/adjustments-horizontal.svg", phrase("Solver…"), |this: &mut Self, w, cx| this.open_form(Topic::of("solver"), "sheet-solver", w, cx)),
                call("sheet-books", "icons/link.svg", phrase("Workbook Links"), |this: &mut Self, w, cx| this.open_form(Topic::of("books"), "sheet-books", w, cx)).live(self.has_books()),
            ]),
        ]
    }

    fn view_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let s = b.sheet();
        let shown = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, on: bool| does(id, icon, words, cmd, json!({ "on": !on })).lit(on);
        vec![
            named(Hue::Look, vec![
                shown("sheet-lines", "icons/border-all.svg", phrase("Gridlines|sheet"), "view.gridlines", s.show_gridlines),
                shown("sheet-heads", "icons/hash.svg", phrase("Headings|sheet"), "view.headings", s.show_headings),
                shown("sheet-zeros", "icons/number-123.svg", phrase("Zero Values"), "view.showZeros", s.show_zeros),
                menu("sheet-views", "icons/page-break.svg", phrase("Workbook Views"), self.views()).lit(self.breaks_shown() || self.paging()),
            ]),
            named(Hue::Lay, vec![
                menu(
                    "sheet-freeze",
                    "icons/snowflake.svg",
                    phrase("Freeze Panes"),
                    if s.freeze.is_some() {
                        vec![one("freeze", "icons/snowflake.svg", phrase("Unfreeze Panes"))]
                    } else {
                        vec![one("freeze", "icons/snowflake.svg", phrase("Freeze Panes")), row("view.freezeTopRow", json!({}), "icons/box-align-top.svg", t("Freeze Top Row")), row("view.freezeFirstColumn", json!({}), "icons/panel-left.svg", t("Freeze First Column"))]
                    },
                )
                .lit(s.freeze.is_some()),
                call("sheet-near", "icons/zoom-in-area.svg", phrase("Zoom to Selection"), |this: &mut Self, _, cx| this.zoom_here(cx)),
                call("sheet-split", "icons/split-window.svg", phrase("Split|window"), |this: &mut Self, _, cx| this.part_here(cx)).lit(self.parted()).live(!self.paging()),
            ]),
            named(Hue::Data, vec![
                call("sheet-column", "icons/chart-histogram.svg", phrase("Column Statistics"), |this: &mut Self, _, cx| this.side_turn(Which::Column, cx)).lit(self.side.open == Some(Which::Column)),
                call("sheet-row", "icons/list-details.svg", phrase("Row Details"), |this: &mut Self, _, cx| this.side_turn(Which::Row, cx)).lit(self.side.open == Some(Which::Row)),
            ]),
        ]
    }

    fn chart_page(&self) -> Vec<Set<Self>> {
        let Some((o, c)) = self.object.and_then(|o| Some((o, self.chart_of(o)?))) else { return Vec::new() };
        let look = |n: u32, words: &'static str| row("chart.quickLayout", json!({"chart": o.id, "layout": n}), "icons/layout-dashboard.svg", t(words));
        let colors = |key: &str, words: &'static str| row("chart.changeColors", json!({"chart": o.id, "palette": key}), "icons/palette.svg", t(words));
        let axes = !matches!(c.kind, ChartKind::Pie | ChartKind::Doughnut | ChartKind::Treemap | ChartKind::Sunburst | ChartKind::Funnel);
        let on = |cmd: &str, key: &str, on: bool, icon: &'static str, words: &'static str| row_on(cmd, json!({"chart": o.id, key: !on}), icon, t(words), on);
        let mut parts = vec![one("title:chart", "icons/heading.svg", phrase("Chart Title"))];
        if axes {
            parts.extend([one("title:across", "icons/arrow-right.svg", phrase("Horizontal Axis Title")), one("title:up", "icons/arrow-up.svg", phrase("Vertical Axis Title"))]);
        }
        parts.push(on("chart.set", "dataLabels", c.data_labels, "icons/tag.svg", phrase("Data Labels")));
        if axes {
            parts.push(on("chart.set", "gridlines", c.gridlines, "icons/border-all.svg", phrase("Gridlines")));
        }
        parts.push(one("more:legend", "icons/list-details.svg", phrase("Legend…")));
        if axes {
            parts.push(one("more:trend", "icons/chart-line.svg", phrase("Trendline…")));
        }
        let mut kinds = chart_rows(0..USUAL, "chart.changeType", &json!({"chart": o.id}), Some(kind_of(c)));
        kinds.extend([Entry::Rule, one("more:kinds", "icons/ellipsis.svg", phrase("More…")), one("card:combo", "icons/adjustments-horizontal.svg", phrase("Combo…"))]);
        let mut all = vec![
            named(Hue::Look, vec![
                menu("sheet-chart-part", "icons/plus.svg", phrase("Add Chart Element"), parts),
                menu(
                    "sheet-chart-look",
                    "icons/layout-dashboard.svg",
                    phrase("Quick Layout"),
                    vec![
                        look(1, phrase("Legend at the Right")),
                        look(2, phrase("Legend on Top, with Labels")),
                        look(3, phrase("Legend Below, with Gridlines")),
                        look(4, phrase("Legend Below, with Labels")),
                        look(5, phrase("Axis Titles, No Legend")),
                        look(6, phrase("Axis Titles and Legend")),
                    ],
                ),
                menu(
                    "sheet-chart-colors",
                    "icons/palette.svg",
                    phrase("Change Colors"),
                    vec![
                        colors("colorful", phrase("Colorful")),
                        colors("monochrome", phrase("Monochromatic")),
                        Entry::Rule,
                        colors("accent2", phrase("Accent 2")),
                        colors("accent3", phrase("Accent 3")),
                        colors("accent4", phrase("Accent 4")),
                        colors("accent5", phrase("Accent 5")),
                        colors("accent6", phrase("Accent 6")),
                        Entry::Rule,
                        one("more:series", "icons/paint.svg", phrase("Series Color…")),
                    ],
                ),
            ]),
            named(Hue::Data, vec![
                menu("sheet-chart-kind", "icons/chart-bar.svg", phrase("Change Chart Type"), kinds),
                call("sheet-chart-data", "icons/insert-table.svg", phrase("Select Data"), |this: &mut Self, w, cx| this.ask_for(Asked::ChartData, "sheet-chart-data", w, cx)),
                does("sheet-chart-turn", "icons/table-transpose.svg", phrase("Switch Row/Column"), "chart.switchRowColumn", json!({"chart": o.id})).live(c.source.is_some()),
            ]),
        ];
        // One in three dimensions is turned, and its columns are of a shape.
        if c.in_room() {
            let mut deep = vec![call("sheet-chart-room", "icons/rotate.svg", phrase("3-D Rotation"), |this: &mut Self, w, cx| this.open_form(Topic::of("chart-turn"), "sheet-chart-room", w, cx))];
            if c.has_solids() {
                deep.push(menu("sheet-chart-shape", "icons/cylinder.svg", phrase("Column Shape"), self.shape_rows(o, c)));
            }
            all.push(named(Hue::Look, deep));
        }
        all.extend(self.arrange(o));
        all
    }

    fn table_page(&self) -> Vec<Set<Self>> {
        let Some(x) = self.table_here() else { return Vec::new() };
        let part = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, on: bool| does(id, icon, words, cmd, json!({"on": !on})).lit(on);
        let column = x.columns.get((self.at_now().col - x.range.start.col) as usize);
        let totals = column.into_iter().flat_map(|c| TOTALS.iter().map(|(key, at, icon, words)| row_on("table.totalFunction", json!({"column": c.name, "function": key}), icon, t(words), x.totals_row && c.totals == *at))).collect();
        vec![
            named(Hue::Look, vec![
                call("sheet-table-look", "icons/palette.svg", phrase("Table Style"), |this: &mut Self, w, cx| this.drop_tables("sheet-table-look", w, cx)),
                part("sheet-table-head", "icons/box-align-top.svg", phrase("Header Row"), "table.headerRow", x.header_row),
                part("sheet-table-total", "icons/box-align-bottom.svg", phrase("Total Row"), "table.totalRow", x.totals_row).kinds("sheet-table-sum", phrase("Total Row Function"), Do::Menu(totals)),
                part("sheet-table-rows", "icons/layout-rows.svg", phrase("Banded Rows"), "table.bandedRows", x.banded_rows),
                part("sheet-table-first", "icons/panel-left.svg", phrase("First Column"), "table.firstColumn", x.first_col),
                part("sheet-table-last", "icons/panel-right.svg", phrase("Last Column"), "table.lastColumn", x.last_col),
                part("sheet-table-cols", "icons/layout-columns.svg", phrase("Banded Columns"), "table.bandedColumns", x.banded_cols),
            ]),
            named(Hue::Lay, vec![
                call("sheet-table-name", "icons/tag.svg", phrase("Table Name"), Self::name_table).face(Face::Words(x.name.clone(), 104.)),
                call("sheet-table-cells", "icons/dimensions.svg", phrase("Resize Table"), |this: &mut Self, w, cx| this.ask_for(Asked::TableCells, "sheet-table-cells", w, cx)),
            ]),
            named(Hue::Plain, vec![
                call("sheet-table-pivot", "icons/table-options.svg", phrase("PivotTable"), Self::drop_pivots),
                call("sheet-table-repeated", "icons/copy-minus.svg", phrase("Remove Duplicates"), |this: &mut Self, w, cx| this.open_form(Topic::of("repeated"), "sheet-table-repeated", w, cx)),
                does("sheet-table-plain", "icons/border-none.svg", phrase("Convert to Range"), "table.convertToRange", json!({})),
                call("sheet-table-slicer", "icons/view-list.svg", phrase("Insert Slicer"), |this: &mut Self, w, cx| this.open_form(Topic::of("slicers"), "sheet-table-slicer", w, cx)),
            ]),
        ]
    }

    /// The table's name written over in the tool that says it.
    fn name_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.table_here().map(|x| x.name.clone()) else { return };
        if self.data.book().is_some_and(|b| b.sheet().is_protected()) {
            return self.say(t("This sheet is protected."), cx);
        }
        if !crate::office_ui::says("sheet-table-name") {
            return self.ask_for(Asked::TableName, "sheet-table-name", window, cx);
        }
        self.table_named = Some(crate::naming::Naming::begin("sheet-table-name", &name, Self::table_done, window, cx));
        cx.notify();
    }

    fn table_done(&mut self, over: crate::naming::Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.table_named.take() else { return };
        if over != crate::naming::Over::Left {
            window.focus(&self.focus_handle(cx), cx);
        }
        let name = naming.typed(cx).trim().to_string();
        if over != crate::naming::Over::Undone && !name.is_empty() && self.table_here().is_some_and(|x| x.name != name) {
            self.run("table.rename", json!({ "name": name }), cx);
        }
        cx.notify();
    }

    fn picture_page(&self) -> Vec<Set<Self>> {
        let Some(o) = self.object else { return Vec::new() };
        let mut tools = vec![
            call("sheet-picture-swap", "icons/replace.svg", phrase("Change Picture…"), Self::ask_swap),
            call("sheet-alt", "icons/accessibility.svg", phrase("Alt Text…"), |this: &mut Self, w, cx| this.ask_for(Asked::Alt, "sheet-alt", w, cx)),
        ];
        tools.extend(self.picture_tools());
        let mut all = vec![named(Hue::Put, tools)];
        all.extend(self.arrange(o));
        all
    }

    fn shape_page(&self) -> Vec<Set<Self>> {
        let Some((o, s)) = self.object.and_then(|o| Some((o, self.shape_of(o)?))) else { return Vec::new() };
        let theme = self.data.book().map(|b| b.wb().theme.clone()).unwrap_or_default();
        let color = |c: &Color| c.resolve(&theme).map(rgb);
        let (line, f) = (self.is_line(o), &s.format);
        let align = |key: &str, at: ShapeTextAlign, icon: &'static str, words: &'static str| row_on("shape.words", json!({ "align": key }), icon, t(words), f.align == Some(at));
        let stand = |key: &str, at: ShapeTextAnchor, icon: &'static str, words: &'static str| row_on("shape.words", json!({ "anchor": key }), icon, t(words), f.anchor == Some(at));
        let size = f.font_size.unwrap_or(11.);
        let mut all = vec![named(Hue::Look, vec![
            call("sheet-shape-fill", "icons/bucket-droplet.svg", phrase("Shape Fill"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-fill", w, cx)).short(phrase("Fill")).face(Face::Color(color(&s.fill))).live(!line),
            call("sheet-shape-line", "icons/pencil.svg", phrase("Shape Outline"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-line", w, cx)).short(phrase("Outline")).face(Face::Color(color(&s.line).filter(|_| !f.no_line))).kinds("sheet-shape-lines", phrase("Weight"), Do::Menu(self.line_rows(s))),
            call("sheet-shape-change", "icons/shapes.svg", phrase("Change Shape"), |this: &mut Self, w, cx| this.drop_shapes("sheet-shape-change", w, cx)).live(!line && f.group.is_empty()),
        ])];
        if !line {
            all.push(named(Hue::Text, vec![call("sheet-shape-write", "icons/square-letter-a.svg", phrase("Edit Text"), |this: &mut Self, w, cx| this.object_act("write", w, cx))]));
            all.push(set(Hue::Text, vec![
                menu("sheet-shape-size", "icons/a-large-small.svg", phrase("Font Size"), strip::SIZES.iter().map(|n| row_on("shape.words", json!({ "size": n }), "icons/a-large-small.svg", neat(*n as f64), (size - n).abs() < 0.05)).collect()).face(Face::Words(neat(size as f64), 58.)),
                does("sheet-shape-bold", "icons/bold.svg", phrase("Bold"), "shape.words", json!({"bold": !f.bold})).lit(f.bold),
                does("sheet-shape-italic", "icons/italic.svg", phrase("Italic"), "shape.words", json!({"italic": !f.italic})).lit(f.italic),
                call("sheet-shape-ink", "icons/text-color.svg", phrase("Font Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-ink", w, cx)).face(Face::Color(f.text_color.as_ref().and_then(color))),
                menu(
                    "sheet-shape-align",
                    "icons/layout-align-middle.svg",
                    phrase("Align Text"),
                    vec![
                        align("left", ShapeTextAlign::Left, "icons/align-left.svg", phrase("Align Left")),
                        align("center", ShapeTextAlign::Center, "icons/align-center.svg", phrase("Center")),
                        align("right", ShapeTextAlign::Right, "icons/align-right.svg", phrase("Align Right")),
                        Entry::Rule,
                        stand("top", ShapeTextAnchor::Top, "icons/align-box-center-top.svg", phrase("Align Top")),
                        stand("middle", ShapeTextAnchor::Middle, "icons/align-box-center-middle.svg", phrase("Align Middle")),
                        stand("bottom", ShapeTextAnchor::Bottom, "icons/align-box-center-bottom.svg", phrase("Align Bottom")),
                    ],
                ),
            ]));
        }
        all.extend(self.arrange(o));
        all
    }


    pub(super) fn noted_here(&self) -> bool {
        self.data.book().is_some_and(|b| b.sheet().comments.contains_key(&self.at_now()))
    }

    // -- what drops from them

    pub(super) fn drop(&mut self, what: &'static str, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(what).copied() else { return };
        self.picker.update(cx, |p, cx| p.open(what, under, card, window, cx));
    }

    fn drop_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::font_list::Given;
        let now = self.style_here().font;
        let theme = self.data.book().map(|b| &b.wb().theme).map(|t| vec![Given::theme(t.major_font.clone(), "Headings"), Given::theme(t.minor_font.clone(), "Body")]).unwrap_or_default();
        let list = crate::font_list::list(Some(&now.name), (now.bold, now.italic), theme, self.fonts());
        let Some(under) = self.anchors.borrow().get("sheet-font").copied() else { return };
        self.picker.update(cx, |p, cx| p.open_faces("sheet-font", under, list, window, cx));
    }

    fn drop_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // By the same words as the rows, in every language.
        let now = self.style_here().font.size.to_string();
        let rows = strip::SIZES.iter().map(|s| Row::new(format!("{s}"), format!("{s}"))).collect();
        self.drop("sheet-size", Card::List(List { rows, chosen: Some(now.into()), width: 84., entry: Typed::Value }), window, cx);
    }

    pub(super) fn drop_colors(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = self.data.book().map(|b| theme_colors(&b.wb().theme)) else { return };
        let none = match what {
            "sheet-ink" | "sheet-shape-ink" | "sheet-chart-ink" => Row::new("auto", t("Automatic")),
            "sheet-tab-ink" => Row::new("none", t("None")),
            "sheet-shape-line" | "sheet-picture-line" => Row::new("none", t("No Outline")),
            _ => Row::new("none", t("No Fill")),
        };
        self.drop(what, Card::Colors(Colors { theme, standard: Colors::standard(), none: Some(none), chosen: None, more: Vec::new() }), window, cx);
    }

    /// The looks of a table, for the cells to be made one or for the one
    /// they are in.
    pub(super) fn drop_tables(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = self.data.book().map(|b| b.wb().theme.clone()) else { return };
        let cells = gridcraft_engine::tables::gallery()
            .into_iter()
            .map(|name| {
                let look = super::table::dress(&name);
                let color = |c: Option<Color>| c.and_then(|c| c.resolve(&theme)).map(rgb);
                let (head, band, body, line, ink) = (color(look.head), color(look.bands[0]), color(look.bands[1]), color(look.round()), color(Some(look.head_ink)));
                let face = Drawn::Draw(Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.dilate(px(-4.));
                    let (rows, tall) = (5, b.size.height / 5.);
                    window.paint_quad(fill(b, body.unwrap_or(gpui::white())).corner_radii(px(2.)));
                    for r in 0..rows {
                        let at = Bounds::new(point(b.left(), b.top() + tall * r as f32), size(b.size.width, tall));
                        let ground = if r == 0 { head } else if r % 2 == 1 { band } else { None };
                        if let Some(g) = ground {
                            window.paint_quad(fill(at, g));
                        }
                        let words = if r == 0 { ink.unwrap_or(gpui::black()) } else { gpui::black().opacity(0.45) };
                        for c in 0..3 {
                            let w = b.size.width / 3.;
                            window.paint_quad(fill(Bounds::new(point(b.left() + w * c as f32 + w * 0.2, at.center().y - px(0.5)), size(w * 0.6, px(1.))), words));
                        }
                    }
                    if let Some(l) = line {
                        window.paint_quad(outline(b, l, gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(px(2.)));
                    }
                }));
                let words = name.trim_start_matches("TableStyle").to_string();
                let at = words.find(|c: char| c.is_ascii_digit()).unwrap_or(words.len());
                let family = match &words[..at] { "Light" => t("Light"), "Dark" => t("Dark"), _ => t("Medium") };
                PickCell { key: name.clone().into(), words: format!("{family} {}", &words[at..]).into(), face }
            })
            .collect();
        let chosen = self.table_here().map(|x| x.style.clone().into());
        self.drop(what, Card::Cells(Cells { cells, across: 7, size: (52., 38.), named: false, chosen, more: Vec::new() }), window, cx);
    }

    pub(super) fn drop_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = self.data.book().map(|b| b.wb().theme.clone()) else { return };
        let cells = STYLES
            .iter()
            .map(|(words, name)| {
                let st = gridcraft_engine::cmd::format::builtin_cell_style(name, &theme).unwrap_or_default();
                let words = if words.ends_with('%') { words } else { t(words) };
                let color = |c: &Color| c.resolve(&theme).map(rgb);
                let (ground, ink, line) = (color(&st.fill.fg).filter(|_| st.fill.pattern != gridcraft_model::style::PatternType::None), color(&st.font.color), color(&st.borders.bottom.color).filter(|_| st.borders.bottom.style != gridcraft_model::style::BorderStyle::None));
                let family = cx.theme().font_family.clone();
                let face = Drawn::Draw(Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.dilate(px(-2.));
                    window.paint_quad(fill(b, ground.unwrap_or(gpui::white())).corner_radii(px(4.)));
                    if let Some(l) = line {
                        window.paint_quad(fill(Bounds::new(point(b.left() + px(6.), b.bottom() - px(3.)), size(b.size.width - px(12.), px(1.5))), l));
                    }
                    let size = st.font.size.clamp(10., 13.);
                    let mut words = Turned { text: words, family: &family, size, bold: st.font.bold, italic: st.font.italic, ink: ink.unwrap_or(gpui::black()), turn: 0. };
                    let room = f32::from(b.size.width) - 10.;
                    let long = words.long();
                    if long > room {
                        words.size *= room / long;
                    }
                    words.paint(b.center(), window);
                }));
                PickCell { key: (*name).into(), words: words.into(), face }
            })
            .collect();
        self.drop("sheet-styles", Card::Cells(Cells { cells, across: 6, size: (76., 30.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    /// The shapes, to be put in or to be the outline of the one chosen.
    fn drop_shapes(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // Excel's Arrow is a straight connector in the file, and a kind of its own in the engine.
        let now = self.object.and_then(|o| self.shape_of(o)).filter(|_| what != "sheet-shape").map(|s| match super::art::outline_of(s).to_string() {
            arrow if arrow == "arrow" => "straightConnector1".into(),
            name => name.into(),
        });
        self.drop(what, crate::shapes::gallery(now, what == "sheet-shape", window), window, cx);
    }

    pub(super) fn make_shape(&mut self, name: &str, cx: &mut Context<Self>) {
        let kind = engine_shape(name).unwrap_or("rectangle");
        let mark = self.data.book().map(|b| b.mark());
        crate::ribbon::Ribbon::command(self, "insert.shape", json!({ "kind": kind }), cx);
        if engine_shape(name).is_some() {
            return;
        }
        if let Some(o) = self.object {
            let name = name.to_string();
            self.reshape(
                o,
                |s| {
                    s.format.geom = Some(name);
                    true
                },
                cx,
            );
        }
        if let Some((b, mark)) = self.data.book_mut().zip(mark) {
            b.gather(mark);
        }
    }

    fn drop_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cells = crate::office_ui::SYMBOLS.chars().map(|c| PickCell { key: c.to_string().into(), words: c.to_string().into(), face: Drawn::Letter(c.to_string().into()) }).collect();
        self.drop("sheet-symbol", Card::Cells(Cells { cells, across: 12, size: (28., 28.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    fn drop_kind(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_functions(FUNCTIONS[at].0, FUNCTIONS[at].3, window, cx);
    }

    /// The functions of these kinds, or of every kind.
    fn drop_functions(&mut self, id: &'static str, kinds: &[&str], window: &mut Window, cx: &mut Context<Self>) {
        let rows = functions(kinds).into_iter().map(|(name, says)| Row::new(name, says)).collect();
        self.drop(id, Card::List(List { rows, chosen: None, width: 340., entry: Typed::Filter }), window, cx);
    }

    /// What a report of the cells here could say, each one to be made.
    fn drop_pivots(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let under = ["sheet-pivot", "sheet-table-pivot"].into_iter().find(|id| self.pages.on == if *id == "sheet-pivot" { Tab::Insert } else { Tab::Here });
        let Some(found) = self.run("insert.recommendedPivotTables", json!({}), cx) else { return };
        let rows: Vec<Entry> = found["suggestions"].as_array().into_iter().flatten().enumerate().map(|(i, s)| row("insert.recommendedPivotTables", json!({"apply": i, "source": found["source"]}), "icons/table-options.svg", pivot_words(s))).collect();
        if rows.is_empty() {
            return self.say(t("Nothing here repeats, so there is nothing to sum up."), cx);
        }
        if let Some((id, spot)) = under.and_then(|id| Some((id, self.anchors.borrow().get(id).copied()?))) {
            self.menus.show_under(id, spot, rows);
            cx.notify();
        }
    }

    /// One of the grid's own menus, under a tool.
    pub(super) fn under(&mut self, tool: &'static str, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.anchors.borrow().get(tool).copied() {
            self.menu_at = point(b.left(), b.bottom() + px(4.));
        }
        self.menu_act(id, window, cx);
    }

    /// A choice made in a card.
    pub(super) fn picked(&mut self, what: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let color = || serde_json::from_str::<Value>(key).ok().filter(Value::is_object).unwrap_or_else(|| json!(key));
        if self.picked_more(what, key, cx) || self.thing_picked(what, key, cx) {
            return window.focus(&self.focus_handle(cx), cx);
        }
        match what {
            "sheet-font" => {
                let (name, look) = crate::font_list::asked(key);
                crate::office_faces::bring([name], crate::office_faces::For::Sheet);
                crate::office_faces::read_in(cx);
                crate::font_list::chose(key);
                self.run("home.fontName", json!({ "name": name }), cx);
                let now = self.style_here().font;
                for (id, was, on) in look.iter().flat_map(|(bold, italic)| [("home.bold", now.bold, *bold), ("home.italic", now.italic, *italic)]) {
                    if was != on {
                        self.run(id, json!({}), cx);
                    }
                }
            }
            "sheet-size" => {
                if let Some(size) = number(key.trim().trim_end_matches("pt")).filter(|s| (1. ..=409.).contains(s)) {
                    self.run("home.fontSize", json!({ "size": size }), cx);
                }
            }
            "sheet-word-art" => {
                if let Ok(ink) = key.parse() {
                    self.make_word_art(ink, cx);
                }
            }
            "sheet-ink" => {
                self.run("home.fontColor", json!({ "color": color() }), cx);
            }
            "sheet-fill" => {
                self.run("home.fillColor", json!({ "color": color() }), cx);
            }
            "sheet-picture-line" => {
                let c = color_of(key);
                self.repicture(|i| i.look.line = c.map(|c| (c, i.look.line.map_or(0.75, |l| l.1))), cx);
            }
            "sheet-shape" => {
                self.make_shape(key, cx);
            }
            "sheet-shape-change" => self.arrange_act(&format!("outline={key}"), window, cx),
            "sheet-shape-fill" | "sheet-shape-line" | "sheet-shape-ink" => {
                let Some(o) = self.object else { return };
                let c = color_of(key);
                self.reshape(
                    o,
                    |s| {
                        match what {
                            "sheet-shape-fill" => s.fill = c.unwrap_or_default(),
                            "sheet-shape-ink" => s.format.text_color = c,
                            _ => {
                                s.format.no_line = c.is_none();
                                s.line = c.unwrap_or_default();
                            }
                        }
                        true
                    },
                    cx,
                );
            }
            "sheet-as-table" | "sheet-table" | "sheet-table-look" => {
                let made = self.table_here().is_some();
                self.run(if made { "table.style" } else { "home.formatAsTable" }, json!({ "style": key }), cx);
            }
            "sheet-styles" => {
                self.run("home.cellStyle", json!({ "name": key }), cx);
            }
            "sheet-symbol" => {
                self.run("insert.symbol", json!({ "char": key }), cx);
            }
            _ if what == "sheet-fn" || FUNCTIONS.iter().any(|f| f.0 == what) => return self.write_function(key, window, cx),
            _ => {}
        }
        if self.edit.is_none() {
            window.focus(&self.focus_handle(cx), cx);
        }
    }

    /// A function goes into the formula being written, or begins one.
    fn write_function(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut words = format!("{name}(");
        if self.edit.is_none() {
            let at = self.sel.active;
            let held = self.data.holds(at.0, at.1);
            self.open(Place::Cell, window, cx);
            if self.edit.is_none() {
                return;
            }
            if !held.starts_with('=') {
                words.insert(0, '=');
                self.field.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        self.type_in(&words, window, cx);
    }

    fn ask_picture(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.choose_file(cx, |this, bytes, cx| this.put_picture(&bytes, cx));
    }

    fn ask_swap(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.object else { return };
        self.choose_file(cx, move |this, bytes, cx| {
            let Some(kind) = image::guess_format(&bytes).ok() else { return this.say(t("This picture could not be read."), cx) };
            this.mind();
            let Some(b) = this.data.book_mut() else { return };
            let ix = b.ix();
            b.change("Change Picture", |wb| {
                let Some(i) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.images.iter_mut().find(|i| i.id == o.id)) else { return false };
                (i.data, i.mime) = (bytes, kind.to_mime_type().into());
                true
            });
            this.shots.borrow_mut().clear();
            this.after(cx);
        });
    }

    /// Data brought in from a file: a text's onto a sheet of its own, and of a workbook the sheets that are chosen.
    fn bring(&mut self, text: bool, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        fn texts(name: &str) -> bool {
            name.rsplit_once('.').is_some_and(|(_, e)| ["csv", "txt", "tsv", "prn", "tab"].iter().any(|x| e.eq_ignore_ascii_case(x)))
        }
        fn books(name: &str) -> bool {
            name.rsplit_once('.').is_some_and(|(_, e)| ["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods"].iter().any(|x| e.eq_ignore_ascii_case(x)))
        }
        let ask = crate::ask::one("data", if text { texts } else { books }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = ask.await.and_then(|p| p.to_str().map(str::to_string)) else { return };
            let _ = this.update_in(cx, |this, window, cx| this.bring_from(text, path, under, window, cx));
        })
        .detach();
    }

    pub(super) fn bring_from(&mut self, text: bool, path: String, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if text {
            if self.run("data.fromText", json!({ "path": path }), cx).is_some() {
                self.landed(cx);
            }
            return;
        }
        let Some(all) = self.run("data.workbookSheets", json!({ "path": path }), cx).and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()) else { return };
        self.bringing = Some((path, all));
        self.open_form(Topic::of("sheets-in"), under, window, cx);
    }

    /// The files of text and the reports read again, and what could not be, said.
    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.run("data.refreshAll", json!({}), cx) else { return };
        match out["errors"].as_array().and_then(|e| e.first()) {
            Some(e) => {
                // A file by its name, and a report's own refusal in the window's words.
                let file = e["file"].as_str().map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string());
                self.say(file.map_or_else(|| t("This could not be done.").to_string(), |f| tf("{name} could not be read.", &[("name", &f)])), cx)
            }
            None => self.tell(t("Refreshed"), cx),
        }
    }

    /// Every sheet as it stood when a view was kept.
    pub(super) fn show_view(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.run("view.showView", json!({ "name": name }), cx).is_some() {
            if let Some(z) = self.data.book().map(|b| b.sheet().zoom) {
                self.zoom_to((z as f32 / 100.).clamp(ENDS.0, ENDS.1), None, cx);
            }
            self.landed(cx);
        }
    }

    fn choose_file(&mut self, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Vec<u8>, &mut Context<Self>) + 'static) {
        let ask = crate::ask::pictures(false, cx);
        cx.spawn(async move |this, cx| {
            let Some(files) = ask.await else { return };
            let read = cx.background_executor().spawn(async move { files.first().and_then(|f| std::fs::read(f).ok()) }).await;
            let _ = this.update(cx, |this, cx| match read {
                Some(bytes) => then(this, bytes, cx),
                None => this.say(t("This picture could not be read."), cx),
            });
        })
        .detach();
    }

    /// Pictures let go on a workbook, each at the chosen cell and made one a
    /// workbook can have.
    pub fn put_files(&mut self, files: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let (files, svg) = (files.to_vec(), cx.svg_renderer());
        let made = cx.background_executor().spawn(async move { files.iter().map(|f| crate::bring::ready(std::fs::read(f).ok()?, Some(f), &svg)).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                for bytes in made {
                    match bytes {
                        Some(bytes) => this.put_picture(&bytes, cx),
                        None => this.say(t("This picture could not be read."), cx),
                    }
                }
            });
        })
        .detach();
    }

    /// A picture by its bytes, at the chosen cell.
    pub(super) fn put_picture(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let Some(kind) = image::guess_format(bytes).ok() else { return self.say(t("This picture could not be read."), cx) };
        let words = deckcraft_engine::cmd::base64_encode(bytes);
        self.command("insert.picture", json!({"base64": words, "mime": kind.to_mime_type()}), cx);
    }

    // -- what is asked in a card

    pub(super) fn ask_for(&mut self, what: Asked, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spot) = self.anchors.borrow().get(under).copied() else { return };
        let Some(b) = self.data.book() else { return };
        let (s, at) = (b.sheet(), self.at_now());
        let one = |words: &'static str, value: String| vec![(SharedString::from(words), value)];
        let two = |a: &'static str, b: &'static str| vec![(SharedString::from(a), String::new()), (SharedString::from(b), String::new())];
        let block = || a1(self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last()));
        let fields: Vec<(SharedString, String)> = match &what {
            Asked::Link => one("https://", s.hyperlinks.get(&at).map(|l| l.target.clone()).unwrap_or_default()),
            Asked::Comment | Asked::Reply => one(if what == Asked::Reply { t("Reply") } else { t("Comment") }, String::new()),
            Asked::Name => vec![(t("Name").into(), String::new()), (t("Cells").into(), block())],
            Asked::Goal => vec![(t("Set Cell").into(), at.a1()), (t("To Value").into(), String::new()), (t("By Changing Cell").into(), String::new())],
            Asked::Format => one(t("Number Format"), self.style_here().num_fmt.0.to_string()),
            Asked::Spark(_) => {
                // Drawn beside the cells chosen, from their last row's end.
                let g = self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last());
                vec![(t("Cells").into(), a1(g)), (t("Drawn in").into(), CellRef::new(g.r0, g.c1 + 1).a1())]
            }
            Asked::Stand("formula") | Asked::Between("custom") => one(t("Formula"), "=".into()),
            Asked::Stand("between") | Asked::Between(_) => two(t("From"), t("To")),
            Asked::Stand(_) => one(t("Value"), String::new()),
            Asked::Offers => {
                // Choices kept in cells are shown as the cells they are in.
                let rule = s.validations.iter().find(|v| v.kind == gridcraft_model::ValidationKind::List && v.ranges.iter().any(|r| r.contains(at)));
                let cells = rule.map(|v| v.f1.trim()).filter(|f| !f.starts_with('"') && !f.contains(','));
                one(t("Choices"), cells.map_or_else(|| b.offers(at).join(", "), |f| format!("={f}")))
            }
            Asked::Cut => one(t("Split at"), String::new()),
            Asked::RowSize => one(t("Row Height"), neat((s.row_height(at.row) * super::fit::DOT) as f64)),
            Asked::ColumnSize => one(t("Column Width"), neat(super::fit::figures(s.col_width(at.col)) as f64)),
            Asked::Size => {
                let geo = self.geo();
                let Some(b) = self.object.and_then(|o| self.place_of(&geo, o)) else { return };
                vec![(t("Width").into(), neat(b[2] as f64 / CM)), (t("Height").into(), neat(b[3] as f64 / CM))]
            }
            Asked::Alt => one(t("Alt Text"), self.object.and_then(|o| s.images.iter().find(|i| i.id == o.id)).map(|i| i.alt.clone()).unwrap_or_default()),
            Asked::ChartData => one(t("Cells"), self.object.and_then(|o| self.chart_of(o)).and_then(|c| c.source.clone()).unwrap_or_default()),
            Asked::TableName => one(t("Name"), self.table_here().map(|x| x.name.clone()).unwrap_or_default()),
            Asked::TableCells => one(t("Cells"), self.table_here().map(|x| x.range.a1()).unwrap_or_default()),
            other => match self.asks_more(other) {
                Some(fields) => fields,
                None => return,
            },
        };
        let mut dress = Dress::plain(fields.len() > 1);
        match what {
            Asked::Size | Asked::Margins => dress.unit = "cm",
            Asked::RowSize | Asked::ColumnSize => dress.unit = "pt",
            Asked::Comment | Asked::Reply | Asked::Note | Asked::Offers => dress.wide = 300.,
            _ => {}
        }
        let comment = !self.shut && matches!(what, Asked::Comment | Asked::Reply);
        asking::open(self, what, fields, dress, spot, window, cx);
        if let Some(card) = asking::Asks::card(self).as_ref().filter(|_| comment) {
            card.suggests(crate::suggest::Field::new(cx.weak_entity(), Self::near_comment), cx);
        }
    }

    /// A row of one of the tools' menus chosen, where it is one of theirs.
    /// `what` is the tool the menu is under.
    pub(super) fn tool_menu(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((cmd, with)) = crate::ribbon::command(id) {
            self.command(cmd, with, cx);
            return true;
        }
        if id == "put:picture" {
            self.ask_picture(window, cx);
            return true;
        }
        if let Some(whole) = crate::parts::screen::asked(id) {
            crate::parts::screen::take(whole, |this: &mut Self, bytes, cx| this.put_picture(&bytes, cx), cx);
            return true;
        }
        if let Some(id) = id.strip_prefix("tool:") {
            self.press_folded(what, id, window, cx);
            return true;
        }
        if let Some(card) = id.strip_prefix("card:") {
            // `kind`, or `kind words`.
            let (kind, words) = card.split_once(' ').unwrap_or((card, ""));
            let topic = Topic { kind: super::form::key_of(kind.to_string()), at: words.parse().unwrap_or(0), words: words.to_string() };
            self.open_form(topic, what, window, cx);
            return true;
        }
        if let Some(with) = id.strip_prefix("filter-by ") {
            self.filter_by(with, window, cx);
            return true;
        }
        if let Some(act) = id.strip_prefix("arr-") {
            self.arrange_act(act, window, cx);
            return true;
        }
        if crate::ink::chose(self, id, window, cx) {
            return true;
        }
        if id == "text-in" || id == "workbook-in" {
            self.bring(id == "text-in", what, window, cx);
            return true;
        }
        if id == "refresh-all" {
            self.refresh_all(cx);
            return true;
        }
        if id == "ground" {
            self.choose_file(cx, |this, bytes, cx| {
                let Some(kind) = image::guess_format(&bytes).ok() else { return this.say(t("This picture could not be read."), cx) };
                this.shots.borrow_mut().clear();
                this.run("pageLayout.sheetBackground", json!({"base64": deckcraft_engine::cmd::base64_encode(&bytes), "mime": kind.to_mime_type()}), cx);
            });
            return true;
        }
        if let Some(name) = id.strip_prefix("view ") {
            self.show_view(name, cx);
            return true;
        }
        if id == "unprotect" {
            self.protect_tool(false, what, window, cx);
            return true;
        }
        if let Some(act) = id.strip_prefix("ctl-") {
            self.control_act(act, what, window, cx);
            return true;
        }
        if let Some(act) = id.strip_prefix("object-") {
            self.object_act(act, window, cx);
            return true;
        }
        if let Some(n) = id.strip_prefix("series:").and_then(|n| n.parse().ok()) {
            self.series_at = n;
            crate::office_ui::under_more(&self.anchors, "sheet-chart-ink", what);
            self.drop_colors("sheet-chart-ink", window, cx);
            return true;
        }
        if id == "tab-ink" {
            crate::office_ui::under_more(&self.anchors, "sheet-tab-ink", what);
            self.drop_colors("sheet-tab-ink", window, cx);
            return true;
        }
        if let Some(at) = id.strip_prefix("fn:").and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < FUNCTIONS.len()) {
            crate::office_ui::under_more(&self.anchors, FUNCTIONS[at].0, what);
            self.drop_kind(at, window, cx);
            return true;
        }
        if let Some(title) = id.strip_prefix("title:").and_then(crate::naming::chart::Title::of) {
            if let Some(o) = self.object {
                self.write_title(o, title, window, cx);
            }
            return true;
        }
        if let Some(id) = id.strip_prefix("more:") {
            return self.more_of(what, id, window, cx);
        }
        if id.starts_with("paste-") && self.paste_as(id, cx) {
            return true;
        }
        if id == "names-out" {
            let rows = self.data.book().map(|b| b.wb().names.iter().filter(|n| !n.hidden && !n.name.starts_with('_')).map(|n| row("formulas.deleteName", json!({"name": n.name}), "icons/trash.svg", n.name.clone())).collect()).unwrap_or_default();
            if let Some(under) = self.anchors.borrow().get(what).copied() {
                self.menus.show_under(what, under, rows);
            }
            cx.notify();
            return true;
        }
        let Some(asked) = id.strip_prefix("ask:") else { return false };
        let asked = match asked {
            "name" => Asked::Name,
            "goal" => Asked::Goal,
            "format" => Asked::Format,
            "greater" => Asked::Stand("greater"),
            "less" => Asked::Stand("less"),
            "between" => Asked::Stand("between"),
            "equal" => Asked::Stand("equal"),
            "contains" => Asked::Stand("contains"),
            "spark-line" => Asked::Spark("line"),
            "spark-column" => Asked::Spark("column"),
            "spark-win" => Asked::Spark("winLoss"),
            "offers" => Asked::Offers,
            "whole" => Asked::Between("whole"),
            "decimal" => Asked::Between("decimal"),
            "date" => Asked::Between("date"),
            "length" => Asked::Between("textLength"),
            "cut" => Asked::Cut,
            "row-size" => Asked::RowSize,
            "column-size" => Asked::ColumnSize,
            "series" => Asked::Series,
            "margins" => Asked::Margins,
            "width-all" => Asked::UsualWidth,
            "note" => Asked::Note,
            "terms" => Asked::Terms,
            "formula-true" => Asked::Stand("formula"),
            "time" => Asked::Between("time"),
            "test" => Asked::Between("custom"),
            "pivot-source" => Asked::PivotSource,
            _ => return false,
        };
        self.ask_for(asked, what, window, cx);
        true
    }

    /// The formats taken up go onto the cells just chosen.
    pub(super) fn paint_on(&mut self, cx: &mut Context<Self>) {
        if self.data.book().is_some_and(|b| b.session.format_painter.is_some()) {
            let to = a1(self.sel.last().within(self.data.dims()).unwrap_or(self.sel.last()));
            self.run("edit.formatPainter", json!({ "apply": to }), cx);
            self.take_selection();
        }
    }

    /// Totals after each run of the same in the chosen column, of every
    /// other column with numbers in it.
    fn totals(&mut self, how: &str, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let (s, at) = (b.sheet(), self.at_now());
        let r = gridcraft_engine::selection::current_region(s, at);
        let figures: Vec<String> = (r.start.col..=r.end.col)
            .filter(|c| *c != at.col && (r.start.row..=r.end.row).take(200).any(|row| matches!(s.value(CellRef::new(row, *c)), gridcraft_core::Value::Number(_))))
            .map(gridcraft_core::col_to_letters)
            .collect();
        if figures.is_empty() {
            return self.say(t("There are no numbers beside this column."), cx);
        }
        let with = self.totals_words(json!({"range": r.a1(), "groupBy": gridcraft_core::col_to_letters(at.col), "function": how, "columns": figures, "replace": true}), how);
        self.run("data.subtotal", with, cx);
    }
}

const CM: f64 = 72. / 2.54;

/// What each kind of function with a tool of its own drops.
const DROPS: [crate::ribbon::Act<SheetPane>; FIRST] = [
    |v, w, cx| v.drop_kind(0, w, cx),
    |v, w, cx| v.drop_kind(1, w, cx),
    |v, w, cx| v.drop_kind(2, w, cx),
    |v, w, cx| v.drop_kind(3, w, cx),
    |v, w, cx| v.drop_kind(4, w, cx),
    |v, w, cx| v.drop_kind(5, w, cx),
];

/// The sum at a press, the other ways to put figures together after it.
fn sum_tool(id: &'static str, kinds: &'static str) -> Tool<SheetPane> {
    call(id, "icons/sum.svg", phrase("Sum"), |this: &mut SheetPane, w, cx| this.menu_act("sum", w, cx)).kinds(kinds, phrase("Other Sums"), Do::Menu(sums()))
}

/// How large an object is, which begins the second row where a kind of it has many tools of its own.
pub(super) fn size_tool() -> crate::ribbon::Tool<SheetPane> {
    call("sheet-object-size", "icons/dimensions.svg", phrase("Size…"), |this: &mut SheetPane, w, cx| this.ask_for(Asked::Size, "sheet-object-size", w, cx))
}

/// A chart's kind, and whether its lines bend, whether it is in three dimensions, whether it is a pie with another beside it, a pie or a bar, whether its series stand one behind another, and what its columns are where that has a name of its own.
pub(super) type Kind = (ChartKind, bool, bool, Option<bool>, bool, Option<ColumnShape>);

pub(super) fn kind_of(c: &gridcraft_model::Chart) -> Kind {
    (c.kind, matches!(c.kind, ChartKind::ScatterLines | ChartKind::ScatterLinesMarkers) && c.series.iter().any(|s| s.smooth), c.more.deep.is_some(), c.more.second.map(|s| s.bar), c.more.ranks, named_shape(c.kind, &c.more))
}

/// The shape of a chart's columns, where a kind is called by it: each beside the others and no box.
fn named_shape(kind: ChartKind, more: &gridcraft_model::ChartMore) -> Option<ColumnShape> {
    Some(more.shape).filter(|s| *s != ColumnShape::Box && kind == ChartKind::ColumnClustered && !more.ranks)
}

/// Some of the kinds of chart as rows of a menu, each with what `with` says
/// of the chart it is for, the one it is now marked.
pub(super) fn chart_rows(some: std::ops::Range<usize>, cmd: &str, with: &Value, now: Option<Kind>) -> Vec<Entry> {
    CHARTS[some]
        .iter()
        .map(|(words, kind, sub, icon)| {
            let mut all = with.clone();
            (all["type"], all["subtype"]) = (json!(kind), json!(sub));
            let more = gridcraft_engine::cmd::insert::chart_more(kind, sub);
            row_on(cmd, all, icon, t(words), now == Some((gridcraft_engine::cmd::insert::chart_kind(kind, sub), sub.starts_with("smooth"), more.deep.is_some(), more.second.map(|s| s.bar), more.ranks, named_shape(gridcraft_engine::cmd::insert::chart_kind(kind, sub), &more))))
        })
        .collect()
}

fn sums() -> Vec<Entry> {
    let more = |name: &str, icon: &'static str, words: &'static str| row("formulas.autoSum", json!({ "function": name }), icon, t(words));
    vec![Entry::choice("sum", "icons/sum.svg", t("Sum")), more("AVERAGE", "icons/math-avg.svg", phrase("Average")), more("COUNT", "icons/hash.svg", phrase("Count")), more("MAX", "icons/math-max.svg", phrase("Max")), more("MIN", "icons/arrow-down.svg", phrase("Min"))]
}

/// The engine's functions of these kinds, all with none named: each name, and how it is
/// written.
fn functions(kinds: &[&str]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = gridcraft_engine::cmd::formulas::function_list()
        .iter()
        .filter(|f| kinds.is_empty() || f["category"].as_str().is_some_and(|c| kinds.contains(&c.to_ascii_lowercase().as_str())))
        .filter_map(|f| {
            let name = f["name"].as_str()?;
            Some((name.to_string(), f["signature"].as_str().filter(|s| !s.is_empty()).unwrap_or(name).to_string()))
        })
        .collect();
    all.sort();
    all
}

/// A report offered, in words: what is added up, by what.
fn pivot_words(s: &Value) -> String {
    let names = |key: &str| s[key].as_array().into_iter().flatten().filter_map(|x| x.as_str().or_else(|| x["field"].as_str())).collect::<Vec<_>>().join(", ");
    let by = [names("rows"), names("columns")].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
    tf("{what} by {by}", &[("what", &names("values")), ("by", &by)])
}

impl Asks for SheetPane {
    type What = Asked;
    fn card(&self) -> &Option<asking::Card<Asked>> {
        &self.asked
    }
    fn card_mut(&mut self) -> &mut Option<asking::Card<Asked>> {
        &mut self.asked
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refer_home(window, cx);
        window.focus(&self.focus_handle(cx), cx);
    }
    fn bare(&self, window: &Window) -> Option<Bounds<Pixels>> {
        self.refer_room(window)
    }
    fn strength(&self) -> f32 {
        if matches!(self.grab, Some(Grab::Refer(..))) { 0.35 } else { 1. }
    }
    fn answered(&mut self, what: Asked, typed: Vec<String>, cx: &mut Context<Self>) {
        let typed: Vec<String> = typed.into_iter().map(|w| w.trim().to_string()).collect();
        if self.answered_more(&what, &typed, cx) {
            return;
        }
        let one = typed.first().cloned().unwrap_or_default();
        let two = typed.get(1).cloned().unwrap_or_default();
        // A number as a number, so that a rule or a goal weighs it as one.
        let value = |w: &str| number(w).map_or_else(|| json!(w), |n| json!(n));
        let chart = self.object.filter(|o| o.what == What::Chart).map(|o| o.id);
        let (cmd, with) = match what {
            Asked::Link if one.is_empty() => ("insert.link", json!({"remove": true})),
            Asked::Link => {
                ("insert.link", json!({ "target": address(&one) }))
            }
            Asked::Comment | Asked::Reply if one.is_empty() => return,
            Asked::Comment => ("review.newComment", json!({ "text": one })),
            Asked::Reply => ("review.replyComment", json!({ "text": one })),
            Asked::Name if one.is_empty() || two.is_empty() => return,
            Asked::Name => {
                let sheet = self.data.book().map(|b| b.sheet().name.replace('\'', "''")).unwrap_or_default();
                let to = if two.contains('!') { two } else { format!("'{sheet}'!{}", pinned(&two)) };
                ("formulas.defineName", json!({"name": one, "refersTo": format!("={}", to.trim_start_matches('='))}))
            }
            Asked::Goal => {
                let Some(to) = number(&two) else { return };
                ("data.goalSeek", json!({"set": one, "to": to, "changing": typed.get(2).cloned().unwrap_or_default()}))
            }
            Asked::Format if one.is_empty() => return,
            Asked::Format => ("home.numberFormat", json!({ "format": gridcraft_numfmt::tidy(&one) })),
            Asked::Spark(kind) => ("insert.sparkline", json!({"range": one, "location": two, "type": kind})),
            Asked::Stand(_) if one.is_empty() => return,
            Asked::Stand("formula") | Asked::Between("custom") if one.trim_start_matches('=').trim().is_empty() => return,
            Asked::Stand("formula") => ("home.conditionalFormat", json!({"rule": {"type": "expression", "formula": one, "preset": STANDS}})),
            Asked::Between("custom") => ("data.validation", json!({"type": "custom", "formula1": one})),
            Asked::Stand("contains") => ("home.conditionalFormat", json!({"rule": {"type": "containsText", "text": one, "preset": STANDS}})),
            Asked::Stand("between") => ("home.conditionalFormat", json!({"rule": {"type": "cellIs", "operator": "between", "value": value(&one), "value2": value(&two), "preset": STANDS}})),
            Asked::Stand(how) => ("home.conditionalFormat", json!({"rule": {"type": "cellIs", "operator": how, "value": value(&one), "preset": STANDS}})),
            Asked::Offers => {
                let block = one.starts_with('=') || gridcraft_core::RangeRef::parse(&one).is_some_and(|r| !r.is_single());
                let list = if block { format!("={}", pinned(one.trim_start_matches('='))) } else { format!("\"{}\"", listed(&one).join(",").replace('"', "")) };
                if list == "\"\"" {
                    return;
                }
                ("data.validation", json!({"type": "list", "formula1": list}))
            }
            Asked::Between(kind) => match (one.is_empty(), two.is_empty()) {
                (true, true) => return,
                (false, true) => ("data.validation", json!({"type": kind, "operator": "greaterOrEqual", "formula1": one})),
                (true, false) => ("data.validation", json!({"type": kind, "operator": "lessOrEqual", "formula1": two})),
                _ => ("data.validation", json!({"type": kind, "operator": "between", "formula1": one, "formula2": two})),
            },
            Asked::Cut => {
                let Some(c) = one.chars().next() else { return };
                ("data.textToColumns", json!({"delimiters": [], "other": c.to_string()}))
            }
            Asked::RowSize | Asked::ColumnSize => {
                let Some(n) = number(&one).filter(|n| *n > 0.) else { return };
                if what == Asked::RowSize { ("home.rowHeight", json!({ "height": n.min(409.) as f32 / super::fit::DOT })) } else { ("home.columnWidth", json!({ "width": super::fit::of_figures(n.min(255.) as f32) })) }
            }
            Asked::Size => {
                let geo = self.geo();
                let Some((o, was)) = self.object.and_then(|o| Some((o, self.place_of(&geo, o)?))) else { return };
                let (Some(w), Some(h)) = (number(&one), number(&two)) else { return };
                let (mut w, mut h) = (((w * CM) as f32).max(2.), ((h * CM) as f32).max(2.));
                // One of a picture's two changed takes the other with it.
                if o.what == What::Image {
                    let near = |a: f32, b: f32| (a - b).abs() < 0.2;
                    match (near(w, was[2]), near(h, was[3])) {
                        (false, true) => h = w * was[3] / was[2].max(0.1),
                        (true, false) => w = h * was[2] / was[3].max(0.1),
                        _ => {}
                    }
                }
                return self.set_place(o, [was[0], was[1], w, h], cx);
            }
            Asked::Alt => {
                let Some(o) = self.object else { return };
                self.mind();
                let Some(b) = self.data.book_mut() else { return };
                let ix = b.ix();
                b.change("Description", |wb| {
                    let Some(i) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.images.iter_mut().find(|i| i.id == o.id && i.alt != one)) else { return false };
                    i.alt = one;
                    true
                });
                return self.after(cx);
            }
            Asked::ChartData if one.is_empty() => return,
            Asked::ChartData => ("chart.selectData", json!({"chart": chart, "range": one})),
            Asked::TableName | Asked::TableCells if one.is_empty() => return,
            Asked::TableName => ("table.rename", json!({ "name": one })),
            Asked::TableCells => ("table.resize", json!({ "range": one })),
            // Answered above.
            _ => return,
        };
        self.command(cmd, with, cx);
    }
}

/// What is typed for a link as it goes in the file: a place in the workbook as it is, an address whole.
pub(super) fn address(typed: &str) -> String {
    let inside = typed.contains('!') || gridcraft_core::RangeRef::parse(typed).is_some();
    if inside || typed.contains(':') { typed.to_string() } else if typed.contains('@') { format!("mailto:{typed}") } else { format!("https://{typed}") }
}

/// A block of cells held in place, `$A$1:$B$4`, or the words as they are.
pub(super) fn pinned(words: &str) -> String {
    let Some(r) = gridcraft_core::RangeRef::parse(words).filter(|r| !r.is_full_cols() && !r.is_full_rows()) else { return words.into() };
    let cell = |c: CellRef| format!("${}${}", gridcraft_core::col_to_letters(c.col), c.row + 1);
    if r.is_single() { cell(r.start) } else { format!("{}:{}", cell(r.start), cell(r.end)) }
}

/// What is changed of the words in a shape.
fn dress_words(s: &mut Shape, with: &Value) {
    let f = &mut s.format;
    if let Some(on) = with["bold"].as_bool() {
        f.bold = on;
    }
    if let Some(on) = with["italic"].as_bool() {
        f.italic = on;
    }
    if let Some(size) = with["size"].as_f64() {
        f.font_size = Some(size as f32);
    }
    match with["align"].as_str() {
        Some("left") => f.align = Some(ShapeTextAlign::Left),
        Some("center") => f.align = Some(ShapeTextAlign::Center),
        Some("right") => f.align = Some(ShapeTextAlign::Right),
        _ => {}
    }
    match with["anchor"].as_str() {
        Some("top") => f.anchor = Some(ShapeTextAnchor::Top),
        Some("middle") => f.anchor = Some(ShapeTextAnchor::Middle),
        Some("bottom") => f.anchor = Some(ShapeTextAnchor::Bottom),
        _ => {}
    }
}

fn and<V>(mut first: Vec<Set<V>>, then: Vec<Set<V>>) -> Vec<Set<V>> {
    first.extend(then);
    first
}

impl Ribbon for SheetPane {
    type Page = Tab;
    const PAGES: &'static [(Tab, &'static str, &'static str)] = &[
        (Tab::Home, "icons/pencil.svg", phrase("Home")),
        (Tab::Insert, "icons/insert.svg", phrase("Insert")),
        (Tab::Draw, crate::ink::PAGE.0, crate::ink::PAGE.1),
        (Tab::Page, "icons/page-layout.svg", phrase("Page Layout")),
        (Tab::Formulas, "icons/calculator.svg", phrase("Formulas")),
        (Tab::Data, "icons/database.svg", phrase("Data")),
        (Tab::Review, "icons/message.svg", phrase("Review")),
        (Tab::View, "icons/eye.svg", phrase("View|page")),
    ];
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Chart"), phrase("Picture"), phrase("Shape"), phrase("Slicer"), phrase("PivotTable"), phrase("Table"), crate::parts::icons::PAGE.1, phrase("Equation"), phrase("Diagram"), crate::parts::model3d::PAGE.1, phrase("Ink")];
    const MORE: &'static str = "sheet-more";

    fn kept(&self) -> &KeptPages<Tab> {
        &self.pages
    }
    fn kept_mut(&mut self) -> &mut KeptPages<Tab> {
        &mut self.pages
    }
    fn thing(&self) -> Option<(&'static str, &'static str)> {
        Some(match self.here()? {
            Here::Chart => ("icons/chart-pie.svg", phrase("Chart")),
            Here::Picture => ("icons/photo.svg", phrase("Picture")),
            Here::Shape => ("icons/shapes.svg", phrase("Shape")),
            Here::Slicer => ("icons/view-list.svg", phrase("Slicer")),
            Here::Control => ("icons/form.svg", phrase("Control|sheet")),
            Here::Pivot => ("icons/table-options.svg", phrase("PivotTable")),
            Here::Table => ("icons/insert-table.svg", phrase("Table")),
            Here::Graphic => crate::parts::icons::PAGE,
            Here::Equation => ("icons/equation.svg", phrase("Equation")),
            Here::Diagram => ("icons/sitemap.svg", phrase("Diagram")),
            Here::Model => crate::parts::model3d::PAGE,
            Here::Ink => (crate::ink::PAGE.0, phrase("Ink")),
            Here::Ends => ("icons/app-window.svg", phrase("Header & Footer")),
        })
    }
    fn sets(&self, page: Tab) -> Vec<Set<Self>> {
        match page {
            Tab::Home => and(self.home(), self.home_more()),
            Tab::Insert => self.insert_page(),
            Tab::Draw => crate::ink::sets(self, crate::ink::For::Excel),
            Tab::Page => self.page_page(),
            Tab::Formulas => self.formulas_page(),
            Tab::Data => self.data_page(),
            Tab::Review => self.review_page(),
            Tab::View => self.view_page(),
            Tab::Here => match self.here() {
                Some(Here::Chart) => self.chart_page(),
                Some(Here::Picture) => self.cut_page().unwrap_or_else(|| self.picture_page()),
                Some(here @ (Here::Graphic | Here::Equation | Here::Diagram | Here::Model | Here::Ink)) => self.thing_page(here),
                Some(Here::Shape) => self.shape_page(),
                Some(Here::Slicer) => self.slicer_page(),
                Some(Here::Control) => self.control_page(),
                Some(Here::Pivot) => self.pivot_page(),
                Some(Here::Table) => self.table_page(),
                Some(Here::Ends) => self.end_page(),
                None => Vec::new(),
            },
            Tab::Text => self.text_page(),
        }
    }
    fn breaks(&self, page: Tab) -> &'static [&'static str] {
        match page {
            Tab::Home => &["sheet-paste"],
            Tab::Insert => &["sheet-link"],
            Tab::Page => &["sheet-print-fit"],
            Tab::Formulas => &["sheet-names"],
            Tab::Data => &["sheet-group"],
            Tab::Here => match self.here() {
                Some(Here::Chart) => &["sheet-chart-kind"],
                Some(Here::Pivot) => &["sheet-pivot-fresh"],
                Some(Here::Table) => &["sheet-table-name"],
                // What every object has is under what a diagram has of its own.
                Some(Here::Diagram) => &["sheet-object-size"],
                _ => &[],
            },
            Tab::Draw | Tab::Review | Tab::View | Tab::Text => &[],
        }
    }
    fn history(&self) -> Set<Self> {
        let (undo, redo) = self.data.can();
        set(Hue::Plain, vec![
            call("sheet-undo", "icons/arrow-back-up.svg", phrase("Undo (⌘Z)"), |this: &mut Self, _, cx| this.turn_back(false, cx)).live(undo),
            call("sheet-redo", "icons/arrow-forward-up.svg", phrase("Redo (⌘⇧Z)"), |this: &mut Self, _, cx| this.turn_back(true, cx)).live(redo),
        ])
    }
    fn anchors(&self) -> &crate::widgets::Anchors {
        &self.anchors
    }
    fn written(&self, id: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.picker.read(cx).writes(id) {
            return Some(div().flex_1().into_any_element());
        }
        self.table_named.as_ref().filter(|n| n.of == id).map(|n| n.draw(false, Self::table_done, cx))
    }
    fn writes(&self) -> bool {
        // A book of a kind that is only read is saved as another file.
        self.writes || self.data.book().is_some()
    }
    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pop(cx);
        self.picker.update(cx, |p, cx| p.close(window, cx));
        // A formula being written stays open for a function to go into it.
        if self.pages.on == Tab::Formulas && self.edit.is_some() && self.written(cx).starts_with('=') {
            return;
        }
        self.commit(None, window, cx);
        self.words_done(false, window, cx);
        // An equation being written keeps the keyboard: the tools of its page write in it.
        if self.leaf.writing.is_some() {
            // So does a header, whose page puts its fields in.
            if self.pages.on != Tab::Here {
                self.end_done(true, window, cx);
            }
        } else if !self.equation_open_now() {
            window.focus(&self.focus_handle(cx), cx);
        }
    }
    fn ready_for(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.letters_take(id) {
            return self.ready(window, cx);
        }
        self.close_pop(cx);
        self.picker.update(cx, |p, cx| p.close(window, cx));
    }
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>) {
        if self.told(cmd, cx) || self.thing_command(cmd, &with, cx) {
            return;
        }
        match cmd {
            "end-turn" => return self.end_turn(with["key"].as_str().unwrap_or_default(), with["on"] == true, cx),
            "view.pageLayout" | "view.normal" | "view.pageBreakPreview" => return self.seen_as(cmd, cx),
            "totals" => return self.totals(with["function"].as_str().unwrap_or("sum"), cx),
            "shape.words" => {
                if let Some(o) = self.object {
                    self.reshape(
                        o,
                        |s| {
                            dress_words(s, &with);
                            true
                        },
                        cx,
                    );
                }
                return;
            }
            "edit.formatPainter" => {
                // Pressed again it is put down.
                if let Some(b) = self.data.book_mut().filter(|b| b.session.format_painter.is_some()) {
                    b.session.format_painter = None;
                    return cx.notify();
                }
            }
            "home.autofitColumnWidth" | "home.autofitRowHeight" => {
                let col = cmd == "home.autofitColumnWidth";
                return self.fit_lines(col, self.lines(col), cx);
            }
            // A column's total is asked for where there is no row of them
            // yet: the row and the total are one step.
            "table.totalFunction" if with["function"] != "none" && self.table_here().is_some_and(|x| !x.totals_row) => {
                self.mind();
                if let Some(b) = self.data.book_mut() {
                    let mark = b.mark();
                    let out = b.run("table.totalRow", json!({"on": true})).and_then(|_| b.run(cmd, with));
                    b.gather(mark);
                    if let Err(why) = out {
                        self.say(why, cx);
                    }
                }
                return self.after(cx);
            }
            _ => {}
        }
        let (sheet, had) = (self.data.key().2, self.objects());
        if self.run(cmd, with, cx).is_none() {
            return;
        }
        if matches!(cmd, "edit.goTo" | "edit.goToSpecial" | "review.nextComment" | "review.previousComment") {
            self.take_selection();
            self.look_at(self.sel.active);
        }
        if self.data.key().2 != sheet {
            // A report stands on a sheet of its own.
            self.landed(cx);
        } else if cmd.starts_with("insert.") {
            if let Some(new) = self.objects().into_iter().find(|o| !had.contains(o)) {
                self.choose_object(Some(new), cx);
            }
        }
        self.follow();
    }
    fn drop_menu(&mut self, id: &'static str, under: Bounds<Pixels>, rows: Vec<Entry>, cx: &mut Context<Self>) {
        self.menu_at = point(under.left(), under.bottom() + px(4.));
        self.menus.show_under(id, under, rows);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::super::data::{blank, BookData, Data};
    use super::{format_name, functions, pinned, FORMATS, FUNCTIONS};

    /// Every study of Data Analysis has a card, and every kind of combined series a word.
    #[test]
    fn every_study_has_a_card() {
        for (key, _) in super::STUDIES {
            assert!(super::super::works::studied(key), "{key}");
        }
    }

    /// Data brought in from a text is there after a save, says where it is from, and goes in one step.
    #[test]
    fn a_text_brought_in_goes_back_whole() {
        let file = std::env::temp_dir().join(format!("sekai-sheet-{}.csv", std::process::id()));
        std::fs::write(&file, "Month,Sold\nJan,3\nFeb,4\n").unwrap();
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        let b = d.book_mut().unwrap();
        b.run("data.fromText", json!({"path": file.to_str().unwrap()})).unwrap();
        let _ = std::fs::remove_file(&file);
        let (wb, _) = gridcraft_xlsx::read_xlsx(&gridcraft_xlsx::write_xlsx(b.wb()).unwrap()).unwrap();
        assert_eq!((wb.sheets.len(), gridcraft_xlsx::asides::queries(&wb).len()), (2, 1));
        b.run("edit.undo", json!({})).unwrap();
        assert_eq!((b.wb().sheets.len(), gridcraft_xlsx::asides::queries(b.wb()).len()), (1, 0));
        b.run("edit.redo", json!({})).unwrap();
        assert_eq!(b.wb().sheets.len(), 2);
    }

    /// A workbook's macros are kept as they are, whatever is changed beside them.
    #[test]
    fn a_workbook_keeps_its_macros() {
        let mut wb = gridcraft_model::Workbook::new();
        wb.vba_project = Some(b"a project of macros".to_vec());
        let bytes = gridcraft_engine::io::save_bytes(&wb, "a.xlsm").unwrap();
        let (mut wb, _) = gridcraft_engine::io::open_bytes("a.xlsm", &bytes).unwrap();
        std::sync::Arc::make_mut(&mut wb.sheets[0]).name = "Other".into();
        let bytes = gridcraft_engine::io::save_bytes(&wb, "a.xlsm").unwrap();
        assert_eq!(gridcraft_engine::io::open_bytes("a.xlsm", &bytes).unwrap().0.vba_project, wb.vba_project);
    }

    #[test]
    fn a_format_is_named_by_its_code() {
        let _ = crate::i18n::t("General");
        for (code, name) in [("General", "General"), ("0.00", "Number"), ("#,##0", "Number"), ("0.0%", "Percentage"), ("0.00E+00", "Scientific"), ("@", "Text"), ("$#,##0.00", "Currency"), ("[$€-407] #,##0.00", "Currency"), ("_($* #,##0.00_);_($* (#,##0.00)", "Accounting"), ("m/d/yyyy", "Date"), ("h:mm:ss AM/PM", "Time"), ("# ?/?", "Fraction")] {
            assert_eq!(format_name(code), name, "{code}");
        }
    }

    #[test]
    fn a_block_is_held_in_place() {
        assert_eq!((pinned("A1:B4"), pinned("c3"), pinned("Rates")), ("$A$1:$B$4".into(), "$C$3".into(), "Rates".into()));
    }

    #[test]
    fn every_kind_of_function_has_some() {
        for (_, _, words, kinds) in FUNCTIONS {
            assert!(functions(kinds).len() > 3, "{words}");
        }
    }
    #[test]
    fn every_command_named_is_one_of_the_engines() {
        let mut seen = 0;
        for src in [include_str!("tools.rs"), include_str!("more.rs"), include_str!("menus.rs"), include_str!("objects.rs"), include_str!("edit.rs")] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for word in src.split('"') {
                let Some((of, name)) = word.split_once('.') else { continue };
                let one = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic());
                if one(of) && one(name) && name != "svg" && word != "shape.words" {
                    assert!(gridcraft_engine::cmd::find_command(word).is_some(), "the engine has no `{word}`");
                    seen += 1;
                }
            }
        }
        assert!(seen > 90, "only {seen} were read");
    }

    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    fn sample() -> Data {
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        let rows = [["Region", "Kind", "Units", "Sales"], ["North", "Tea", "4", "10"], ["South", "Tea", "7", "0"], ["North", "Rice", "2", "31"], ["South", "Rice", "9", "12"], ["North", "Tea", "4", "10"]];
        d.put(rows.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, w)| (r as u32, c as u32, w.to_string()))).collect()).unwrap();
        d
    }

    /// The workbook as another program would find it: saved, and read.
    fn again(b: &BookData) -> Value {
        let bytes = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").expect("it is written");
        let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).expect("it is read");
        let mut all = serde_json::to_value(&wb).unwrap();
        if let Some(all) = all.as_object_mut() {
            all.remove("props");
        }
        all
    }

    /// A tool whose work the file does not hold is worse than no tool. Each
    /// command here is run on a workbook, and the file it leaves must read
    /// differently from the one before it.
    #[test]
    fn the_work_of_every_tool_is_in_the_file() {
        type Step = (&'static str, Value);
        let cells = || vec![("selection.set", json!({"range": "C2:C6"}))];
        let table = || vec![("selection.set", json!({"range": "A1:D6"})), ("home.formatAsTable", json!({"style": "TableStyleMedium2"}))];
        let chart = || vec![("selection.set", json!({"range": "B1:C5"})), ("insert.chart", json!({"type": "column", "subtype": "clustered"}))];
        let noted = || vec![("selection.set", json!({"range": "C2"})), ("review.newComment", json!({"text": "Why?"}))];
        let across = || vec![("selection.set", json!({"range": "C2:D3"}))];
        let linked = || vec![("selection.set", json!({"range": "C2"})), ("insert.link", json!({"target": "https://example.com"}))];
        let grouped = || vec![("selection.set", json!({"range": "A3:A4"})), ("data.group", json!({"by": "rows"}))];
        let asked = || vec![("range.setValues", json!({"range": "F1", "values": [["Units"], [">3"]]}))];
        let dated = || vec![("range.setValues", json!({"range": "F1", "values": [["Day", "Sold"], [1, 3], [2, 5], [3, 6], [4, 9], [5, 10], [6, 12], [7, 15], [8, 16]]}))];
        let pivot = || vec![("insert.pivotTable", json!({"source": "'Sheet1'!$A$1:$D$6", "rows": ["Region", "Kind"], "values": ["Sales"], "destination": "Sheet1!H3"})), ("selection.set", json!({"range": "H4"}))];
        let rule = |r: Value| json!({ "rule": r });
        let mut cases: Vec<(Vec<Step>, &str, Value)> = vec![
            (cells(), "home.bold", json!({})),
            (cells(), "home.italic", json!({})),
            (cells(), "home.underline", json!({})),
            (cells(), "home.strikethrough", json!({})),
            (cells(), "home.superscript", json!({})),
            (cells(), "home.subscript", json!({})),
            (cells(), "home.fontName", json!({"name": "Georgia"})),
            (cells(), "home.fontSize", json!({"size": 18})),
            (cells(), "home.fontColor", json!({"color": {"theme": 5, "tint": 0.4}})),
            (cells(), "home.fillColor", json!({"color": "#FFCC00"})),
            (cells(), "home.alignLeft", json!({})),
            (cells(), "home.alignCenter", json!({})),
            (cells(), "home.alignRight", json!({})),
            (cells(), "home.alignTop", json!({})),
            (cells(), "home.alignMiddle", json!({})),
            (cells(), "home.increaseIndent", json!({})),
            (cells(), "home.shrinkToFit", json!({})),
            (cells(), "home.wrapText", json!({})),
            (cells(), "home.orientation", json!({"angle": 45})),
            (cells(), "home.orientation", json!({"angle": "vertical"})),
            (cells(), "home.mergeCenter", json!({})),
            (cells(), "home.mergeCells", json!({})),
            (vec![("selection.set", json!({"range": "A2:B4"}))], "home.mergeAcross", json!({})),
            (cells(), "home.percent", json!({})),
            (cells(), "home.comma", json!({})),
            (cells(), "home.increaseDecimal", json!({})),
            (cells(), "home.cellStyle", json!({"name": "Good"})),
            (cells(), "home.rowHeight", json!({"height": 40})),
            (cells(), "home.columnWidth", json!({"width": 140})),
            (cells(), "home.conditionalFormat", rule(json!({"type": "cellIs", "operator": "greater", "value": 3, "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "cellIs", "operator": "between", "value": 3, "value2": 8, "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "containsText", "text": "a", "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "duplicate", "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "top10", "rank": 10, "bottom": true, "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "aboveAverage", "below": true, "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "dataBar"}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "colorScale"}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "iconSet", "set": "3Arrows"}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "iconSet", "set": "3TrafficLights1"}))),
            (table(), "table.style", json!({"style": "TableStyleDark3"})),
            (table(), "table.headerRow", json!({"on": false})),
            (table(), "table.totalRow", json!({"on": true})),
            (table(), "table.bandedRows", json!({"on": false})),
            (table(), "table.bandedColumns", json!({"on": true})),
            (table(), "table.firstColumn", json!({"on": true})),
            (table(), "table.lastColumn", json!({"on": true})),
            (table(), "table.rename", json!({"name": "Harvest"})),
            (table(), "table.resize", json!({"range": "A1:D8"})),
            (table(), "table.convertToRange", json!({})),
            (table(), "table.removeDuplicates", json!({})),
            (vec![("selection.set", json!({"range": "A2"}))], "insert.recommendedPivotTables", json!({"apply": 0})),
            (vec![], "insert.picture", json!({"base64": DOT, "mime": "image/png"})),
            (vec![], "insert.textBox", json!({"text": "Look"})),
            (cells(), "insert.checkbox", json!({})),
            (vec![("selection.set", json!({"range": "B1:C5"}))], "insert.recommendedCharts", json!({})),
            (cells(), "insert.sparkline", json!({"range": "C2:C6", "location": "F2", "type": "column"})),
            (cells(), "insert.link", json!({"target": "https://example.com"})),
            (cells(), "insert.symbol", json!({"char": "€"})),
            (cells(), "review.newComment", json!({"text": "Why?"})),
            (noted(), "review.replyComment", json!({"text": "Because."})),
            (noted(), "review.deleteComment", json!({})),
            (vec![], "review.protectSheet", json!({})),
            (cells(), "formulas.defineName", json!({"name": "Units", "refersTo": "='Sheet1'!$C$2:$C$6"})),
            (vec![], "formulas.showFormulas", json!({})),
            (vec![("selection.set", json!({"range": "C7"}))], "formulas.autoSum", json!({"function": "AVERAGE"})),
            (cells(), "data.validation", json!({"type": "list", "formula1": "\"4,7,9\""})),
            (cells(), "data.validation", json!({"type": "whole", "operator": "between", "formula1": "1", "formula2": "9"})),
            (cells(), "data.group", json!({"by": "rows"})),
            (cells(), "data.group", json!({"by": "cols"})),
            (cells(), "data.filter", json!({})),
            (vec![], "data.subtotal", json!({"range": "A1:D6", "groupBy": "B", "function": "sum", "columns": ["C", "D"]})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["a,b"]]})), ("selection.set", json!({"range": "F1"}))], "data.textToColumns", json!({"delimiters": [","]})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["a!b"]]})), ("selection.set", json!({"range": "F1"}))], "data.textToColumns", json!({"delimiters": [], "other": "!"})),
            (vec![("cell.set", json!({"cell": "F1", "input": "=C2*3"}))], "data.goalSeek", json!({"set": "F1", "to": 33.0, "changing": "C2"})),
            (vec![], "view.freezeTopRow", json!({})),
            (vec![], "view.freezeFirstColumn", json!({})),
            (vec![], "view.gridlines", json!({"on": false})),
            (vec![], "view.headings", json!({"on": false})),
            (vec![], "view.showZeros", json!({"on": false})),
            (chart(), "chart.set", json!({"title": "Harvest"})),
            (chart(), "chart.set", json!({"legend": "right"})),
            (chart(), "chart.set", json!({"dataLabels": true})),
            (chart(), "chart.set", json!({"gridlines": false})),
            (chart(), "chart.switchRowColumn", json!({})),
            ([chart(), vec![("chart.changeType", json!({"type": "column", "subtype": "clustered3d"}))]].concat(), "chart.set", json!({"eye": {"up": 40, "around": 75}})),
            ([chart(), vec![("chart.changeType", json!({"type": "bar", "subtype": "stacked3d"}))]].concat(), "chart.set", json!({"shape": "pyramidToMax"})),
            ([chart(), vec![("chart.changeType", json!({"type": "column", "subtype": "cylinder3d"}))]].concat(), "chart.set", json!({"shape": "coneToMax", "series": 0})),
            (chart(), "chart.addElement", json!({"element": "trendline", "type": "linear"})),
            (chart(), "chart.addElement", json!({"element": "trendline", "type": "movingAverage"})),
            (chart(), "chart.changeColors", json!({"palette": "monochrome"})),
            (chart(), "chart.changeColors", json!({"palette": "accent3"})),
            (chart(), "chart.selectData", json!({"range": "B1:C4"})),
            // The rows under the first.
            (cells(), "home.doubleUnderline", json!({})),
            (cells(), "home.increaseFontSize", json!({})),
            (cells(), "home.decreaseFontSize", json!({})),
            (cells(), "home.justify", json!({})),
            (cells(), "home.accounting", json!({"symbol": "€"})),
            (cells(), "home.formatCells", json!({"style": {"align": {"h": "Distributed"}}})),
            (cells(), "home.lockCell", json!({"on": false})),
            (vec![], "home.defaultWidth", json!({"width": 90})),
            (cells(), "home.insertCells", json!({"shift": "right"})),
            (cells(), "home.insertCells", json!({"shift": "down"})),
            (cells(), "home.deleteCells", json!({"shift": "left"})),
            (cells(), "home.deleteCells", json!({"shift": "up"})),
            (cells(), "edit.fillDown", json!({})),
            (cells(), "edit.fillUp", json!({})),
            (across(), "edit.fillRight", json!({})),
            (across(), "edit.fillLeft", json!({})),
            (cells(), "edit.fillSeries", json!({"step": 3, "type": "linear"})),
            (cells(), "edit.fillSeries", json!({"step": 2, "type": "growth"})),
            (cells(), "edit.clearAll", json!({})),
            (cells(), "edit.clearContents", json!({})),
            (noted(), "edit.clearComments", json!({})),
            (linked(), "edit.clearHyperlinks", json!({})),
            (vec![], "insert.pivotTable", json!({"source": "'Sheet1'!$A$1:$D$6", "rows": ["Region"], "values": ["Sales"]})),
            (vec![], "pageLayout.orientation", json!({"orientation": "landscape"})),
            (vec![], "pageLayout.size", json!({"paper": "A3"})),
            (vec![], "pageLayout.margins", json!({"preset": "wide"})),
            (cells(), "pageLayout.printArea", json!({})),
            (vec![], "pageLayout.printTitles", json!({"rows": "1:1"})),
            (vec![], "pageLayout.scaleToFit", json!({"width": 1, "height": 0})),
            (vec![], "pageLayout.scaleToFit", json!({"scale": 80})),
            (vec![], "pageLayout.printGridlines", json!({"on": true})),
            (vec![], "pageLayout.printHeadings", json!({"on": true})),
            (cells(), "pageLayout.breaks", json!({"insert": true})),
            (vec![], "pageLayout.headerFooter", json!({"header": "&CUnits", "footer": "&CPage &P of &N"})),
            (vec![], "pageLayout.theme", json!({"name": "Ocean"})),
            (vec![], "pageLayout.themeColors", json!({"name": "Ember"})),
            (vec![], "pageLayout.themeFonts", json!({"major": "Georgia", "minor": "Verdana"})),
            (vec![], "review.protectWorkbook", json!({"on": true})),
            (noted(), "review.resolveComment", json!({"resolved": true})),
            (cells(), "review.newNote", json!({"text": "A note"})),
            (vec![("selection.set", json!({"range": "C1:D6"}))], "formulas.createFromSelection", json!({"top": true})),
            (vec![], "formulas.calculationOptions", json!({"mode": "manual"})),
            (vec![], "formulas.calculationOptions", json!({"iterative": true})),
            (grouped(), "data.showLevels", json!({"rows": 1})),
            (asked(), "data.advancedFilter", json!({"range": "A1:D6", "criteria": "F1:F2"})),
            (vec![("selection.set", json!({"range": "F1"}))], "data.consolidate", json!({"sources": ["Sheet1!B1:D6"], "function": "sum", "topRow": true, "leftColumn": true})),
            (dated(), "data.forecastSheet", json!({"timeline": "F1:F9", "values": "G1:G9", "periods": 3})),
            (cells(), "data.analysisToolPak", json!({"tool": "descriptive", "input": "C2:C6"})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["=3*G1+2*G2"]]})), ("range.setValues", json!({"range": "G1", "values": [[1], [1]]}))], "data.solver", json!({"objective": "F1", "goal": "max", "variables": "G1:G2", "constraints": ["G1 <= 4", "G2 <= 5"]})),
            (vec![("selection.set", json!({"range": "A1:D6"})), ("home.formatAsTable", json!({"style": "TableStyleMedium2"})), ("table.totalRow", json!({"on": true}))], "table.totalFunction", json!({"column": "Sales", "function": "average"})),
            (pivot(), "pivot.addField", json!({"field": "Kind", "area": "columns"})),
            (pivot(), "pivot.addField", json!({"field": "Kind", "area": "filters"})),
            (pivot(), "pivot.addField", json!({"field": "Units", "area": "values", "func": "average"})),
            (pivot(), "pivot.removeField", json!({"field": "Region", "area": "rows"})),
            (pivot(), "pivot.valueSettings", json!({"index": 0, "func": "max"})),
            (pivot(), "pivot.valueSettings", json!({"index": 0, "showAs": "percentOfGrandTotal"})),
            (pivot(), "pivot.sort", json!({"field": "Region", "order": "desc"})),
            (pivot(), "pivot.reportLayout", json!({"layout": "tabular"})),
            (pivot(), "pivot.grandTotals", json!({"mode": "off"})),
            (pivot(), "pivot.subtotals", json!({"mode": "bottom"})),
            (pivot(), "pivot.style", json!({"style": "PivotStyleMedium9"})),
            (pivot(), "insert.pivotChart", json!({"type": "column"})),
            (pivot(), "pivot.calculatedField", json!({"name": "Price", "formula": "=Sales/Units"})),
            (pivot(), "pivot.changeSource", json!({"source": "'Sheet1'!$A$1:$D$4"})),
            (pivot(), "pivot.delete", json!({})),
            ([pivot(), vec![("range.setValues", json!({"range": "D2", "values": [[99]]}))]].concat(), "data.refreshAll", json!({})),
            (cells(), "home.formatCells", json!({"style": {"align": {"h": "CenterAcross"}}})),
            (cells(), "home.formatCells", json!({"style": {"align": {"h": "Justify"}}})),
            (vec![("selection.set", json!({"range": "C2:C6"})), ("home.rowHeight", json!({"height": 40}))], "home.autofitRowHeight", json!({})),
            (cells(), "home.conditionalFormat", rule(json!({"type": "expression", "formula": "=C2>3", "preset": super::STANDS}))),
            (cells(), "home.conditionalFormat", rule(json!({"type": "timePeriod", "period": "today", "preset": super::STANDS}))),
            (vec![("selection.set", json!({"range": "C2:C6"})), ("home.conditionalFormat", rule(json!({"type": "dataBar"})))], "home.manageRules", json!({"delete": 0})),
            (cells(), "data.validation", json!({"type": "custom", "formula1": "=C2>1"})),
            (cells(), "data.validation", json!({"type": "time", "operator": "greaterOrEqual", "formula1": "9:00"})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["Mary Shelley", "Mary"], ["Jane Austen", null]]})), ("selection.set", json!({"range": "G2"}))], "edit.flashFill", json!({})),
            (vec![("selection.set", json!({"range": "C2"})), ("review.newNote", json!({"text": "A note"}))], "review.convertToComments", json!({})),
            (vec![], "sheet.move", json!({"sheet": 0, "to": 1, "copy": true})),
            // What the cards of options ask for.
            (vec![], "data.sort", json!({"range": "A1:D6", "header": true, "keys": [{"column": "A", "order": "desc"}, {"column": "C", "order": "asc"}]})),
            (vec![], "data.sort", json!({"range": "A1:D6", "header": true, "keys": [{"column": "B", "order": "asc", "customList": ["Tea", "Rice"]}]})),
            (vec![("home.fillColor", json!({"range": "C4", "color": "#FFCC00"}))], "data.sort", json!({"range": "A1:D6", "header": true, "keys": [{"column": "C", "by": "cellColor", "only": "#FFCC00", "order": "asc"}]})),
            (table(), "data.filterBy", json!({"column": "C", "custom": {"op": ">", "value": "3"}})),
            (table(), "data.filterBy", json!({"column": "C", "top": {"count": 2, "bottom": true}})),
            (table(), "data.filterBy", json!({"column": "C", "aboveAverage": true})),
            (vec![], "review.protectSheet", json!({"password": "pa55", "sort": true, "objects": true})),
            (vec![], "review.protectWorkbook", json!({"on": true, "password": "pa55"})),
            (vec![], "pageLayout.pageSetup", json!({"firstPage": 3, "overThenDown": true, "blackAndWhite": true, "comments": "atEnd", "errors": "dash", "centerH": true, "margins": {"left": 1.2}, "fitWidth": 1, "fitHeight": 0})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["a;2/3/2024"]]}))], "data.textToColumns", json!({"range": "F1", "delimiters": [";"], "formats": ["text", "DMY"]})),
            (vec![], "data.subtotal", json!({"range": "A1:D6", "groupBy": "A", "function": "average", "columns": ["C"], "summaryBelow": false, "pageBreaks": true, "label": "{group} Average", "grandLabel": "Grand Average"})),
            (vec![], "data.outline", json!({"summaryBelow": false})),

            (vec![("view.saveView", json!({"name": "Near"})), ("home.hideRows", json!({"rows": "3:4"}))], "view.showView", json!({"name": "Near"})),

            (vec![], "review.allowEditRanges", json!({"action": "add", "title": "Open", "range": "C2:C6", "password": "pa55"})),

            (vec![], "data.scenarioAdd", json!({"name": "Best", "changing": "C2:C3", "values": [40, 50], "comment": "A good year"})),
            (vec![("range.setValues", json!({"range": "F1", "values": [["=C2*2", 1], [5, null], [6, null]]}))], "data.dataTable", json!({"range": "F1:G3", "columnInput": "C2", "rowInput": "C3"})),
            (cells(), "data.validation", json!({"type": "whole", "operator": "greater", "formula1": "1", "inputTitle": "Units", "inputMessage": "Whole ones", "errorStyle": "warning", "errorTitle": "No", "errorMessage": "Not that", "showInput": true, "showError": true, "ignoreBlank": false})),
            (cells(), "home.conditionalFormat", rule(json!({"type": "dataBar", "color": "#63C384", "gradient": false}))),
            (table(), "insert.slicer", json!({"table": "Table1", "column": "Region"})),
            ([table(), vec![("insert.slicer", json!({"table": "Table1", "column": "Region"}))]].concat(), "slicer.toggle", json!({"value": "North"})),
            ([table(), vec![("insert.slicer", json!({"table": "Table1", "column": "Region"}))]].concat(), "slicer.set", json!({"caption": "Where", "columns": 2, "style": "SlicerStyleDark2", "header": false, "descending": true, "hideEmpty": true})),
            (pivot(), "insert.slicer", json!({"pivot": "PivotTable1", "column": "Kind"})),
            ([pivot(), vec![("insert.slicer", json!({"pivot": "PivotTable1", "column": "Kind"}))]].concat(), "slicer.toggle", json!({"value": "Tea"})),
            (pivot(), "pivot.collapse", json!({"field": "Region"})),
            (pivot(), "pivot.filterRule", json!({"field": "Region", "label": {"op": "beginsWith", "a": "N"}})),
            (pivot(), "pivot.filterRule", json!({"field": "Region", "top": {"n": 1, "how": "items", "value": "Sum of Sales"}})),
            (pivot(), "pivot.valueSettings", json!({"index": 0, "showAs": "percentOf", "baseField": "Region", "baseItem": "(previous)"})),
            (pivot(), "pivot.layout", json!({"repeatLabels": true, "blankRows": true, "rowStripes": true, "emptyText": "-", "layout": "tabular"})),
            (pivot(), "pivot.showDetails", json!({"cell": "I4"})),
            (vec![], "view.pageBreakPreview", json!({})),
        ];
        // What a paste can put in alone, from a cell with a formula, a look
        // and a width of its own.
        for (_, _, words, with) in super::super::more::PASTES {
            let copied = vec![("cell.set", json!({"cell": "F1", "input": "=C2*2"})), ("selection.set", json!({"range": "F1"})), ("home.bold", json!({})), ("home.numberFormat", json!({"format": "Percentage"})), ("home.columnWidth", json!({"width": 140})), ("edit.copy", json!({})), ("selection.set", json!({"range": "H3"}))];
            let with = serde_json::from_str(with).unwrap_or_else(|e| panic!("{words}: {e}"));
            cases.push((copied, "edit.pasteSpecial", with));
        }
        for layout in [1, 2, 4, 5, 6] {
            cases.push((chart(), "chart.quickLayout", json!({ "layout": layout })));
        }
        for (_, preset, _) in super::BORDERS {
            let first = if preset == "none" { vec![("selection.set", json!({"range": "B2:C6"})), ("home.borders", json!({"preset": "all"}))] } else { vec![("selection.set", json!({"range": "B2:C6"}))] };
            cases.push((first, "home.borders", json!({ "preset": preset })));
        }
        for (_, _, name) in &FORMATS[1..] {
            cases.push((cells(), "home.numberFormat", json!({ "format": name })));
        }
        for kind in crate::shapes::ALL.iter().flat_map(|(_, all)| all.iter()).filter_map(|s| super::engine_shape(s.0)) {
            cases.push((vec![], "insert.shape", json!({ "kind": kind })));
        }
        for (_, name) in &super::STYLES[1..] {
            cases.push((cells(), "home.cellStyle", json!({ "name": name })));
        }
        for (_, kind, sub, _) in &super::CHARTS[1..] {
            let four = json!({"range": "H1", "values": [["Day", "Open", "High", "Low", "Close"], ["Mon", 10, 14, 9, 12], ["Tue", 12, 15, 11, 14], ["Wed", 14, 16, 10, 11]]});
            let chart = || vec![("range.setValues", four.clone()), ("insert.chart", json!({"type": "column", "subtype": "clustered", "range": "H1:L4"}))];
            cases.push((chart(), "chart.changeType", json!({"type": kind, "subtype": sub})));
        }
        let mut lost = Vec::new();
        for (n, (first, id, with)) in cases.into_iter().enumerate() {
            let mut d = sample();
            let b = d.book_mut().unwrap();
            for (id, with) in first {
                b.run(id, with.clone()).unwrap_or_else(|e| panic!("{id} {with}: {e}"));
            }
            let was = again(b);
            if let Err(e) = b.run(id, with.clone()) {
                lost.push(format!("{id} {with}: {e}"));
                continue;
            }
            if again(b) == was {
                lost.push(format!("{id} {with}: not in the file"));
            }
            crate::office_faces::leave(&format!("x {n} {id} {with}"), "xlsx", &gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap());
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    }

    /// A workbook with some of everything the grid draws, written to the
    /// path in `FILE_VIEW_BOOK`, to be looked at in a window.
    #[test]
    fn a_book_to_look_at() {
        let Some(to) = std::env::var_os("FILE_VIEW_BOOK") else { return };
        let mut d = Data::new(blank("/tmp/x.xlsx".as_ref())).0;
        let b = d.book_mut().unwrap();
        let mut run = |id: &str, with: Value| b.run(id, with.clone()).unwrap_or_else(|e| panic!("{id} {with}: {e}"));
        run("range.setValues", json!({"range": "A1", "values": [["Region", "Kind", "Units", "Sales", "Growth", "Done"], ["North", "Tea", 4, 1210, 0.12, true], ["South", "Tea", 7, 0, -0.04, false], ["East", "Rice", 2, 3100, 0.31, true], ["West", "Rice", 9, 1250, 0.02, false], ["North", "Cups", 5, 2040, 0.18, true]]}));
        run("selection.set", json!({"range": "A1:F6"}));
        run("home.formatAsTable", json!({"style": "TableStyleMedium2"}));
        run("home.numberFormat", json!({"range": "D2:D6", "format": "Currency"}));
        run("home.percent", json!({"range": "E2:E6"}));
        run("insert.checkbox", json!({"range": "F2:F6"}));
        run("home.conditionalFormat", json!({"range": "C2:C6", "rule": {"type": "iconSet", "set": "3Arrows"}}));
        run("home.conditionalFormat", json!({"range": "E2:E6", "rule": {"type": "dataBar"}}));
        for i in 0..5 {
            run("insert.sparkline", json!({"range": format!("C{}:E{}", i + 2, i + 2), "location": format!("G{}", i + 2), "type": (if i % 2 == 0 { "line" } else { "column" })}));
        }
        run("range.setValues", json!({"range": "A8", "values": [["Slanted", "Up", "Stacked", "x2", "Double", "4,7"]]}));
        run("home.orientation", json!({"range": "A8", "angle": 45}));
        run("home.orientation", json!({"range": "B8", "angle": 90}));
        run("home.orientation", json!({"range": "C8", "angle": "vertical"}));
        run("home.superscript", json!({"range": "D8"}));
        run("home.doubleUnderline", json!({"range": "E8"}));
        run("home.rowHeight", json!({"rows": "8:8", "height": 90}));
        run("range.setValues", json!({"range": "A10", "values": [["Pick", "red"]]}));
        run("data.validation", json!({"range": "B10", "type": "list", "formula1": "\"red,green,blue\""}));
        run("home.cellStyle", json!({"range": "A10", "name": "Good"}));
        run("review.newComment", json!({"cell": "A10", "text": "Why this one?", "author": "Alex Rivera"}));
        run("review.replyComment", json!({"cell": "A10", "text": "It was the last.", "author": "Morgan Chen"}));
        run("insert.link", json!({"cell": "C10", "target": "https://example.com", "text": "A link"}));
        run("selection.set", json!({"range": "B1:C6"}));
        run("insert.chart", json!({"type": "column", "subtype": "clustered", "at": "I1", "width": 340, "height": 200, "title": "Units"}));
        run("insert.shape", json!({"kind": "roundedRectangle", "at": "I13", "width": 130, "height": 60, "text": "A shape"}));
        run("insert.shape", json!({"kind": "arrow", "at": "K13", "width": 90, "height": 40}));
        run("insert.textBox", json!({"at": "I17", "width": 160, "height": 40, "text": "A text box"}));
        run("insert.pivotTable", json!({"source": "'Sheet1'!$A$1:$D$6", "rows": ["Region"], "columns": ["Kind"], "values": ["Sales"], "destination": "Sheet1!A16"}));
        run("insert.picture", json!({"base64": DOT, "mime": "image/png", "at": "I21", "width": 90, "height": 60}));
        run("selection.set", json!({"range": "A12"}));
        std::fs::write(to, gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap()).unwrap();
    }

    /// A bar, a scale and a set of marks are read again as they were given.
    #[test]
    fn a_cells_look_is_read_again_as_it_was() {
        let bars = super::super::more::BARS.iter().map(|(c, _)| json!({"type": "dataBar", "color": super::super::more::hex(*c)}));
        let scales = super::super::more::SCALES.iter().map(|all| json!({"type": "colorScale", "colors": all.iter().map(|(c, _)| super::super::more::hex(*c)).collect::<Vec<_>>()}));
        let marks = super::super::more::MARKS.iter().map(|(set, _)| json!({"type": "iconSet", "set": set}));
        let mut lost = Vec::new();
        for rule in bars.chain(scales).chain(marks) {
            let mut d = sample();
            let b = d.book_mut().unwrap();
            b.run("home.conditionalFormat", json!({"range": "C2:C6", "rule": rule})).unwrap();
            let look = |b: &gridcraft_model::Workbook| {
                let mut cf = gridcraft_engine::cf::CfCache::new();
                (0..5).map(|r| format!("{:?}", cf.look(b, 0, gridcraft_core::CellRef::new(r + 1, 2)))).collect::<Vec<_>>()
            };
            let was = look(b.wb());
            let bytes = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap();
            let now = look(&gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap().0);
            if was != now {
                lost.push(format!("{rule}: {was:?} came back {now:?}"));
            }
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    }

    /// The kind a chart is made is the kind it is when read again.
    #[test]
    fn a_chart_is_read_again_as_the_kind_it_was() {
        let mut lost = Vec::new();
        for (words, kind, sub, _) in super::CHARTS {
            let mut d = sample();
            let b = d.book_mut().unwrap();
            b.run("range.setValues", json!({"range": "H1", "values": [["Day", "Open", "High", "Low", "Close"], ["Mon", 10, 14, 9, 12], ["Tue", 12, 15, 11, 14], ["Wed", 14, 16, 10, 11]]})).unwrap();
            b.run("insert.chart", json!({"type": kind, "subtype": sub, "range": "H1:L4"})).unwrap();
            let now = b.sheet().charts[0].kind;
            let bytes = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap();
            let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap();
            let then = wb.sheet(0).unwrap().charts.first().map(|c| c.kind);
            if then != Some(now) {
                lost.push(format!("{words}: {now:?} came back {then:?}"));
            }
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    }

    /// Each shape the gallery has is drawn on a sheet by its own outline.
    #[test]
    fn every_shape_offered_is_drawn() {
        let b = gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(90.), gpui::px(60.)));
        let none: Vec<_> = crate::shapes::ALL.iter().flat_map(|(_, all)| all.iter()).map(|s| s.0).filter(|name| crate::sheet::art::parts(name, &[], Default::default(), b, 1.).iter().all(|p| p.runs.is_empty())).collect();
        assert!(none.is_empty(), "{none:?}");
    }
}
