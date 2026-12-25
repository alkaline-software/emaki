//! A workbook's tools, a page at a time: `ribbon.rs` draws them, and every
//! press comes to the engine's command (`SheetPane::run`), to a card
//! (`office_ui.rs`) or to something asked (`asking.rs`). A table that is a
//! text file has its own one row (`strip.rs`).

use gridcraft_core::CellRef;
use gridcraft_model::style::{Underline, VertAlign};
use gridcraft_model::{ChartKind, Color, HAlign, LegendPos, Shape, ShapeTextAlign, ShapeTextAnchor, Style, Table, VAlign};
use serde_json::{json, Value};

use super::data::a1;
use super::letters::Turned;
use super::objects::{Object, What};
use super::paint::rgb;
use super::side::Which;
use super::strip::neat;
use super::*;
use crate::asking::{self, number, Asks, Dress};
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Colors, Entry as Typed, Face as Drawn, List, Row, Swatch};
use crate::ribbon::{call, does, menu, row, row_on, set, under, Face, Hue, Kept as KeptPages, Ribbon, Set, Tool};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Insert,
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
    Pivot,
    Table,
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
    ChartTitle,
    AxisTitles,
    ChartData,
    TableName,
    TableCells,
    /// A note of the older kind, with nobody's answer under it.
    Note,
    UsualWidth,
    /// Numbers that go on by a step.
    Series,
    /// What is printed at the top and the foot of every page.
    Ends,
    Margins,
    Terms,
    Gather,
    Forecast,
    Solver,
}

pub(super) const FORMATS: [(&str, &str, &str); 11] = [
    (phrase("General"), "icons/number-123.svg", "General"),
    (phrase("Number"), "icons/number-123.svg", "Number"),
    (phrase("Currency"), "icons/currency-dollar.svg", "Currency"),
    (phrase("Accounting"), "icons/currency-dollar.svg", "Accounting"),
    (phrase("Percentage"), "icons/percentage.svg", "Percentage"),
    (phrase("Date"), "icons/calendar.svg", "Short Date"),
    (phrase("Long Date"), "icons/calendar.svg", "Long Date"),
    (phrase("Time"), "icons/stopwatch.svg", "Time"),
    (phrase("Fraction"), "icons/math-x-divide-y.svg", "Fraction"),
    (phrase("Scientific"), "icons/number-123.svg", "Scientific"),
    (phrase("Text"), "icons/typography.svg", "Text"),
];

/// Each by its words, the engine's type and its kind of that type.
pub(super) const CHARTS: [(&str, &str, &str, &str); 19] = [
    (phrase("Column"), "column", "clustered", "icons/chart-bar.svg"),
    (phrase("Stacked Column"), "column", "stacked", "icons/chart-column-stacked.svg"),
    (phrase("Bar"), "bar", "clustered", "icons/chart-bar-horizontal.svg"),
    (phrase("Stacked Bar"), "bar", "stacked", "icons/chart-bar-stacked.svg"),
    (phrase("Line"), "line", "", "icons/chart-line.svg"),
    (phrase("Line with Markers"), "line", "markers", "icons/chart-line-dots.svg"),
    (phrase("Area"), "area", "", "icons/chart-area.svg"),
    (phrase("Stacked Area"), "area", "stacked", "icons/chart-area.svg"),
    (phrase("Pie"), "pie", "", "icons/chart-pie.svg"),
    (phrase("Doughnut"), "doughnut", "", "icons/chart-donut.svg"),
    (phrase("Scatter"), "scatter", "", "icons/chart-dots.svg"),
    (phrase("Bubble"), "bubble", "", "icons/chart-bubble.svg"),
    (phrase("Radar"), "radar", "", "icons/chart-radar.svg"),
    (phrase("Histogram"), "histogram", "", "icons/chart-histogram.svg"),
    (phrase("Box and Whisker"), "boxWhisker", "", "icons/chart-boxplot.svg"),
    (phrase("Waterfall"), "waterfall", "", "icons/chart-waterfall.svg"),
    (phrase("Funnel"), "funnel", "", "icons/chart-funnel.svg"),
    (phrase("Treemap"), "treemap", "", "icons/treemap.svg"),
    (phrase("Sunburst"), "sunburst", "", "icons/target.svg"),
];

pub(super) const BORDERS: [(&str, &str, &str); 11] = [
    (phrase("All Borders"), "all", "icons/border-all.svg"),
    (phrase("Outside Borders"), "outside", "icons/border-outer.svg"),
    (phrase("Thick Outside Borders"), "thickOutside", "icons/border-outer.svg"),
    (phrase("Inside Borders"), "inside", "icons/border-inner.svg"),
    (phrase("Top Border"), "top", "icons/border-top.svg"),
    (phrase("Bottom Border"), "bottom", "icons/border-bottom.svg"),
    (phrase("Left Border"), "left", "icons/border-left.svg"),
    (phrase("Right Border"), "right", "icons/border-right.svg"),
    (phrase("Thick Bottom Border"), "thickBottom", "icons/border-bottom.svg"),
    (phrase("Top and Double Bottom"), "topDoubleBottom", "icons/border-bottom.svg"),
    (phrase("No Border"), "none", "icons/border-none.svg"),
];

const SHAPES: [(&str, &str, &str); 6] = [
    (phrase("Rectangle"), "rectangle", "icons/square.svg"),
    (phrase("Rounded Rectangle"), "roundedRectangle", "icons/squircle.svg"),
    (phrase("Ellipse"), "ellipse", "icons/circle.svg"),
    (phrase("Triangle"), "triangle", "icons/triangle.svg"),
    (phrase("Line"), "line", "icons/minus.svg"),
    (phrase("Arrow"), "arrow", "icons/arrow-right.svg"),
];

/// The functions by what they are for: the tool, its words, and the
/// engine's names of the kinds in it.
pub(super) const FUNCTIONS: [(&str, &str, &str, &[&str]); 11] = [
    ("sheet-fn-money", "icons/currency-dollar.svg", phrase("Financial"), &["financial"]),
    ("sheet-fn-logic", "icons/arrows-split.svg", phrase("Logical"), &["logical"]),
    ("sheet-fn-text", "icons/typography.svg", phrase("Text"), &["text"]),
    ("sheet-fn-date", "icons/calendar.svg", phrase("Date and Time"), &["datetime"]),
    ("sheet-fn-look", "icons/search.svg", phrase("Lookup"), &["lookup"]),
    ("sheet-fn-math", "icons/math-function.svg", phrase("Math"), &["mathtrig"]),
    ("sheet-fn-stat", "icons/chart-histogram.svg", phrase("Statistics"), &["statistical"]),
    ("sheet-fn-info", "icons/info.svg", phrase("Information"), &["information"]),
    ("sheet-fn-tech", "icons/ruler-2.svg", phrase("Engineering"), &["engineering"]),
    ("sheet-fn-base", "icons/database.svg", phrase("Database"), &["database"]),
    ("sheet-fn-old", "icons/history.svg", phrase("Compatibility"), &["compatibility"]),
];
/// How many of them are in the first row.
pub(super) const FIRST: usize = 7;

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
    (phrase("Warning"), "Warning Text"),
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
const STANDS: &str = "lightRedFillDarkRedText";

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
        match self.object.map(|o| o.what) {
            Some(What::Chart) => Some(Here::Chart),
            Some(What::Image) => Some(Here::Picture),
            Some(What::Shape) => Some(Here::Shape),
            None if self.pivot_here().is_some() => Some(Here::Pivot),
            None => self.table_here().map(|_| Here::Table),
        }
    }

    /// What is chosen may have changed: its page comes and goes with it.
    pub(super) fn follow(&mut self) {
        let here = self.here();
        if here != self.was_here {
            self.was_here = here;
            let turns = self.turns_to_own(here.map(|h| !matches!(h, Here::Table | Here::Pivot)));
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
        self.data.book().map(|b| b.style_of(at).into_owned()).unwrap_or_default()
    }

    fn home(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (st, at, theme) = (self.style_here(), self.at_now(), &b.wb().theme);
        let color = |c: &Color| c.resolve(theme).map(rgb);
        let merged = b.sheet().merge_at(at).is_some();
        let turn = |angle: Value, words: &'static str, now: i16| row_on("home.orientation", json!({ "angle": angle }), "icons/text-orientation.svg", t(words), st.align.rotation == now);
        let one = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(id, icon, t(words));
        let rule = |with: Value, icon: &'static str, words: &'static str| row("home.conditionalFormat", json!({ "rule": with }), icon, t(words));
        let painted = |kind: &str| json!({"type": kind, "preset": STANDS});
        vec![
            set(Hue::Text, vec![
                    call("sheet-font", "icons/typography.svg", phrase("Font"), Self::drop_fonts).face(Face::Words(st.font.name.clone(), 108.)),
                    call("sheet-size", "icons/a-large-small.svg", phrase("Font Size"), Self::drop_sizes).face(Face::Words(neat(st.font.size as f64), 58.)),
                ]),
            set(Hue::Text, vec![
                    does("sheet-bold", "icons/bold.svg", phrase("Bold (⌘B)"), "home.bold", json!({})).lit(st.font.bold),
                    does("sheet-italic", "icons/italic.svg", phrase("Italic (⌘I)"), "home.italic", json!({})).lit(st.font.italic),
                    does("sheet-underline", "icons/underline.svg", phrase("Underline (⌘U)"), "home.underline", json!({})).lit(st.font.underline != Underline::None),
                    call("sheet-ink", "icons/text-color.svg", phrase("Text Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-ink", w, cx)).face(Face::Color(color(&st.font.color))),
                    call("sheet-fill", "icons/bucket-droplet.svg", phrase("Fill Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-fill", w, cx)).face(Face::Color(color(&st.fill.fg).filter(|_| st.fill.pattern != gridcraft_model::style::PatternType::None))),
                    menu("sheet-borders", "icons/border-all.svg", phrase("Borders"), BORDERS.iter().map(|(words, preset, icon)| row("home.borders", json!({ "preset": preset }), icon, t(words))).collect()),
                    does("sheet-strike", "icons/strikethrough.svg", phrase("Strikethrough"), "home.strikethrough", json!({})).lit(st.font.strike),
                    does("sheet-super", "icons/superscript.svg", phrase("Superscript"), "home.superscript", json!({})).lit(st.font.vert == VertAlign::Superscript),
                    does("sheet-sub", "icons/subscript.svg", phrase("Subscript"), "home.subscript", json!({})).lit(st.font.vert == VertAlign::Subscript),
                    does("sheet-paint", "icons/brush.svg", phrase("Format Painter"), "edit.formatPainter", json!({})).lit(b.session.format_painter.is_some()),
                    does("sheet-plain", "icons/eraser.svg", phrase("Clear Formatting"), "edit.clearFormats", json!({})),
                ]),
            set(Hue::Lay, vec![
                    does("sheet-left", "icons/align-left.svg", phrase("Align Left"), "home.alignLeft", json!({})).lit(st.align.h == HAlign::Left),
                    does("sheet-center", "icons/align-center.svg", phrase("Center"), "home.alignCenter", json!({})).lit(st.align.h == HAlign::Center),
                    does("sheet-right", "icons/align-right.svg", phrase("Align Right"), "home.alignRight", json!({})).lit(st.align.h == HAlign::Right),
                    menu(
                        "sheet-stand",
                        "icons/layout-align-middle.svg",
                        phrase("Text Placement"),
                        vec![
                            row_on("home.alignTop", json!({}), "icons/layout-align-top.svg", t("Top"), st.align.v == VAlign::Top),
                            row_on("home.alignMiddle", json!({}), "icons/layout-align-middle.svg", t("Middle"), st.align.v == VAlign::Center),
                            row_on("home.alignBottom", json!({}), "icons/layout-align-bottom.svg", t("Bottom"), st.align.v == VAlign::Bottom),
                            Entry::Rule,
                            row("home.increaseIndent", json!({}), "icons/indent-increase.svg", t("Increase indent")),
                            row("home.decreaseIndent", json!({}), "icons/indent-decrease.svg", t("Decrease indent")),
                            row_on("home.shrinkToFit", json!({}), "icons/arrows-horizontal.svg", t("Shrink to Fit"), st.align.shrink),
                        ],
                    ),
                    menu(
                        "sheet-turn",
                        "icons/text-orientation.svg",
                        phrase("Text Direction"),
                        vec![
                            turn(json!(0), phrase("Horizontal"), 0),
                            turn(json!(45), phrase("Slanted Up"), 45),
                            turn(json!(-45), phrase("Slanted Down"), -45),
                            turn(json!(90), phrase("Turned Up"), 90),
                            turn(json!(-90), phrase("Turned Down"), -90),
                            turn(json!("vertical"), phrase("Stacked"), 255),
                        ],
                    ),
                    does("sheet-wrap", "icons/text-wrap.svg", phrase("Wrap Text"), "home.wrapText", json!({})).lit(st.align.wrap),
                    menu(
                        "sheet-merge",
                        "icons/merge-cells.svg",
                        phrase("Merge Cells"),
                        vec![
                            row("home.mergeCenter", json!({}), "icons/merge-cells.svg", t("Merge and Center")),
                            row("home.mergeAcross", json!({}), "icons/arrows-horizontal.svg", t("Merge Across")),
                            row("home.mergeCells", json!({}), "icons/merge-cells.svg", t("Merge Cells")),
                            row("home.unmergeCells", json!({}), "icons/arrows-split.svg", t("Split Cell")),
                        ],
                    )
                    .lit(merged),
                ]),
            set(Hue::Data, vec![
                    menu("sheet-number", "icons/number-123.svg", phrase("Number Format"), {
                        let now = format_name(&st.num_fmt.0);
                        let mut rows: Vec<Entry> = FORMATS.iter().map(|(words, icon, name)| row_on("home.numberFormat", json!({ "format": name }), icon, t(words), now == t(words))).collect();
                        rows.extend([Entry::Rule, one("ask:format", "icons/code.svg", phrase("Custom…"))]);
                        rows
                    })
                    .face(Face::Words(format_name(&st.num_fmt.0).into(), 92.)),
                    does("sheet-percent", "icons/percentage.svg", phrase("Percentage"), "home.percent", json!({})),
                    does("sheet-comma", "icons/comma.svg", phrase("Thousands Separator"), "home.comma", json!({})),
                    does("sheet-decimal-more", "icons/decimal-more.svg", phrase("More Decimals"), "home.increaseDecimal", json!({})),
                    does("sheet-decimal-less", "icons/decimal-less.svg", phrase("Fewer Decimals"), "home.decreaseDecimal", json!({})),
                ]),
            set(Hue::Look, vec![
                    menu(
                        "sheet-stands",
                        "icons/color-swatch.svg",
                        phrase("Conditional Formatting"),
                        vec![
                            one("ask:greater", "icons/chevron-right.svg", phrase("Greater Than…")),
                            one("ask:less", "icons/chevron-left.svg", phrase("Less Than…")),
                            one("ask:between", "icons/arrows-horizontal.svg", phrase("Between…")),
                            one("ask:equal", "icons/math-equal-greater.svg", phrase("Equal To…")),
                            one("ask:contains", "icons/typography.svg", phrase("Contains…")),
                            rule(painted("duplicate"), "icons/copy.svg", phrase("Repeated Values")),
                            Entry::Rule,
                            rule(json!({"type": "top10", "rank": 10, "preset": STANDS}), "icons/arrow-up.svg", phrase("Top 10")),
                            rule(json!({"type": "top10", "rank": 10, "bottom": true, "preset": STANDS}), "icons/arrow-down.svg", phrase("Bottom 10")),
                            rule(painted("aboveAverage"), "icons/trending-up.svg", phrase("Above Average")),
                            rule(json!({"type": "aboveAverage", "below": true, "preset": STANDS}), "icons/trending-down.svg", phrase("Below Average")),
                            Entry::Rule,
                            rule(json!({"type": "dataBar"}), "icons/chart-bar-horizontal.svg", phrase("Data Bars")),
                            rule(json!({"type": "colorScale"}), "icons/color-swatch.svg", phrase("Color Scale")),
                            rule(json!({"type": "iconSet", "set": "3Arrows"}), "icons/arrows-vertical.svg", phrase("Arrows")),
                            rule(json!({"type": "iconSet", "set": "3TrafficLights1"}), "icons/ellipsis-vertical.svg", phrase("Traffic Lights")),
                            Entry::Rule,
                            row("home.clearRules", json!({}), "icons/eraser.svg", t("Clear from These Cells")),
                            row("home.clearRules", json!({"sheet": true}), "icons/eraser.svg", t("Clear from the Sheet")),
                        ],
                    ),
                    call("sheet-as-table", "icons/insert-table.svg", phrase("Format as Table"), |this: &mut Self, w, cx| this.drop_tables("sheet-as-table", w, cx)).lit(self.table_here().is_some()),
                    call("sheet-styles", "icons/palette.svg", phrase("Cell Styles"), Self::drop_styles),
                ]),
            set(Hue::Plain, {
                let mut all = vec![
                    menu("sheet-sum", "icons/sum.svg", phrase("Sum"), sums()),
                    menu(
                        "sheet-lines",
                        "icons/row-insert-bottom.svg",
                        phrase("Rows and Columns"),
                        vec![
                            one("row-above", "icons/row-insert-top.svg", phrase("Insert Row Above")),
                            one("row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
                            one("col-left", "icons/column-insert-left.svg", phrase("Insert Column Left")),
                            one("col-right", "icons/column-insert-right.svg", phrase("Insert Column Right")),
                            Entry::Rule,
                            one("rows-out", "icons/row-remove.svg", phrase("Delete Row")),
                            one("cols-out", "icons/column-remove.svg", phrase("Delete Column")),
                            Entry::Rule,
                            one("ask:row-size", "icons/arrows-vertical.svg", phrase("Row Height…")),
                            one("ask:column-size", "icons/arrows-horizontal.svg", phrase("Column Width…")),
                            row("home.autofitColumnWidth", json!({}), "icons/arrow-autofit-width.svg", t("Fit to Contents")),
                            Entry::Rule,
                            one("rows-hide", "icons/eye-off.svg", phrase("Hide Row")),
                            one("cols-hide", "icons/eye-off.svg", phrase("Hide Column")),
                            one("rows-show", "icons/eye.svg", phrase("Show Hidden Rows")),
                            one("cols-show", "icons/eye.svg", phrase("Show Hidden Columns")),
                        ],
                    ),
                ];
                all.extend(self.sorting());
                all
            }),
        ]
    }

    /// The tools that sort and filter, on two pages.
    fn sorting(&self) -> Vec<Tool<Self>> {
        vec![
            menu(
                "sheet-sort",
                "icons/sort-ascending.svg",
                phrase("Sort"),
                vec![Entry::choice("sort-up", "icons/sort-ascending.svg", t("Sort Ascending")), Entry::choice("sort-down", "icons/sort-descending.svg", t("Sort Descending"))],
            ),
            call("sheet-filter", "icons/filter.svg", phrase("Filter"), |this: &mut Self, w, cx| this.filter_tool(w, cx)).lit(self.data.book().is_some_and(|b| b.sheet().autofilter.is_some())),
        ]
    }

    fn insert_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let noted = b.sheet().comments.contains_key(&self.at_now());
        vec![
            set(Hue::Put, vec![
                call("sheet-pivot", "icons/table-options.svg", phrase("PivotTable"), Self::drop_pivots).short(phrase("PivotTable")),
                call("sheet-table", "icons/insert-table.svg", phrase("Table"), |this: &mut Self, w, cx| this.drop_tables("sheet-table", w, cx)).lit(self.table_here().is_some()).short(phrase("Table")),
            ]),
            set(Hue::Put, vec![
                call("sheet-picture", "icons/photo.svg", phrase("Insert Picture…"), Self::ask_picture).short(phrase("Picture")),
                menu("sheet-shape", "icons/shapes.svg", phrase("Shape"), SHAPES.iter().map(|(words, kind, icon)| row("insert.shape", json!({ "kind": kind }), icon, t(words))).collect()),
                does("sheet-words-box", "icons/square-letter-a.svg", phrase("Text Box"), "insert.textBox", json!({"text": ""})),
                does("sheet-tick", "icons/checkbox.svg", phrase("Checkbox"), "insert.checkbox", json!({})),
            ]),
            set(Hue::Data, vec![
                menu("sheet-chart", "icons/chart-pie.svg", phrase("Insert Chart"), {
                    let mut rows = vec![row("insert.recommendedCharts", json!({}), "icons/sparkles.svg", t("What Suits These Cells")), Entry::Rule];
                    rows.extend(CHARTS.iter().map(|(words, kind, sub, icon)| row("insert.chart", json!({"type": kind, "subtype": sub}), icon, t(words))));
                    rows
                })
                .short(phrase("Chart")),
                menu(
                    "sheet-spark",
                    "icons/chart-line.svg",
                    phrase("Chart in a Cell"),
                    vec![
                        Entry::choice("ask:spark-line", "icons/chart-line.svg", t("Line")),
                        Entry::choice("ask:spark-column", "icons/chart-bar.svg", t("Column")),
                        Entry::choice("ask:spark-win", "icons/arrows-vertical.svg", t("Win and Loss")),
                    ],
                ),
            ]),
            set(Hue::Text, vec![
                call("sheet-link", "icons/link.svg", phrase("Link"), |this: &mut Self, w, cx| this.ask_for(Asked::Link, "sheet-link", w, cx)).lit(b.sheet().hyperlinks.contains_key(&self.at_now())),
                call("sheet-comment", "icons/message-plus.svg", phrase("Comment"), |this: &mut Self, w, cx| this.ask_for(if this.noted_here() { Asked::Reply } else { Asked::Comment }, "sheet-comment", w, cx)).lit(noted),
                call("sheet-symbol", "icons/omega.svg", phrase("Symbol"), Self::drop_symbols),
            ]),
        ]
    }

    fn formulas_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        // While a formula is being written the functions go into it, and
        // the rest wait.
        let free = self.edit.is_none();
        let names: Vec<_> = b.wb().names.iter().filter(|n| !n.hidden && !n.name.starts_with('_')).collect();
        let mut rows = vec![Entry::choice("ask:name", "icons/plus.svg", t("Name These Cells…"))];
        if !names.is_empty() {
            rows.push(Entry::Rule);
            rows.extend(names.iter().map(|n| row("edit.goTo", json!({"reference": n.name}), "icons/tag.svg", n.name.clone())));
            rows.push(Entry::Rule);
            rows.push(Entry::choice("names-out", "icons/trash.svg", t("Delete a Name")));
        }
        vec![
            set(Hue::Data, vec![menu("sheet-sums", "icons/sum.svg", phrase("Sum"), sums()).short(phrase("Sum")).live(free)]),
            set(Hue::Put, function_tools(0..FIRST)),
            set(Hue::Text, vec![
                menu("sheet-names", "icons/tag.svg", phrase("Names"), rows).live(free),
                does("sheet-formulas", "icons/code.svg", phrase("Show Formulas"), "formulas.showFormulas", json!({})).lit(b.sheet().show_formulas).live(free),
                does("sheet-calc", "icons/refresh.svg", phrase("Calculate Now"), "formulas.calculateNow", json!({})).live(free),
            ]),
        ]
    }

    fn data_page(&self) -> Vec<Set<Self>> {
        let filtered = self.any_filter();
        let one = |id: &'static str, icon: &'static str, words: &'static str| Entry::choice(id, icon, t(words));
        let cut = |at: &str, words: &'static str| row("data.textToColumns", json!({ "delimiters": [at] }), "icons/columns-2.svg", t(words));
        let total = |how: &str, words: &'static str, icon: &'static str| row("totals", json!({ "function": how }), icon, t(words));
        let mut sorting = self.sorting();
        sorting.push(call("sheet-filter-off", "icons/filter-off.svg", phrase("Clear Filters"), |this: &mut Self, _, cx| this.unfilter(cx)).short(phrase("Clear")).live(filtered));
        sorting.push(does("sheet-reapply", "icons/refresh.svg", phrase("Sort and Filter Again"), "data.reapply", json!({})).short(phrase("Reapply")).live(filtered));
        vec![
            set(Hue::Lay, sorting),
            set(Hue::Data, vec![
                menu("sheet-cut", "icons/columns-2.svg", phrase("Text to Columns"), vec![cut(",", phrase("Comma")), cut("\t", phrase("Tab")), cut(";", phrase("Semicolon")), cut(" ", phrase("Space")), one("ask:cut", "icons/ellipsis.svg", phrase("Other…"))]),
                does("sheet-flash", "icons/sparkles.svg", phrase("Fill by Example"), "data.flashFill", json!({})),
                call("sheet-repeated", "icons/copy-minus.svg", phrase("Remove Repeated Rows"), |this: &mut Self, w, cx| this.menu_act("repeated", w, cx)).short(phrase("Repeated Rows")),
                call("sheet-text", "icons/transform.svg", phrase("Change Text…"), |this: &mut Self, w, cx| this.under("sheet-text", "text", w, cx)),
            ]),
            set(Hue::Lay, vec![
                menu(
                    "sheet-allow",
                    "icons/circle-check.svg",
                    phrase("What May Be Typed"),
                    vec![
                        one("ask:offers", "icons/list-bullets.svg", phrase("One of a List…")),
                        one("ask:whole", "icons/number-123.svg", phrase("Whole Number…")),
                        one("ask:decimal", "icons/number-123.svg", phrase("Number…")),
                        one("ask:date", "icons/calendar.svg", phrase("Date…")),
                        one("ask:length", "icons/ruler-2.svg", phrase("Text Length…")),
                        Entry::Rule,
                        row("data.validation", json!({"clear": true}), "icons/eraser.svg", t("Anything")),
                    ],
                ),
            ]),
            under(Hue::Data, vec![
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
                    ],
                ),
                menu("sheet-totals", "icons/list-tree.svg", phrase("Subtotals by This Column"), vec![total("sum", phrase("Sum"), "icons/sum.svg"), total("average", phrase("Average"), "icons/math-avg.svg"), total("count", phrase("Count"), "icons/hash.svg"), total("max", phrase("Largest"), "icons/math-max.svg")]),
            ]),
        ]
    }

    fn view_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let s = b.sheet();
        let shown = |cmd: &str, on: bool, icon: &'static str, words: &'static str| row_on(cmd, json!({ "on": !on }), icon, t(words), on);
        vec![
            set(Hue::Lay, vec![
                menu(
                    "sheet-freeze",
                    "icons/snowflake.svg",
                    phrase("Freeze Panes"),
                    if s.freeze.is_some() {
                        vec![Entry::choice("freeze", "icons/snowflake.svg", t("Unfreeze Panes"))]
                    } else {
                        vec![
                            Entry::choice("freeze", "icons/snowflake.svg", t("Above and Left of This Cell")),
                            row("view.freezeTopRow", json!({}), "icons/box-align-top.svg", t("First Row")),
                            row("view.freezeFirstColumn", json!({}), "icons/panel-left.svg", t("First Column")),
                        ]
                    },
                )
                .lit(s.freeze.is_some()),
                menu(
                    "sheet-shown",
                    "icons/eye.svg",
                    phrase("What Shows"),
                    vec![
                        shown("view.gridlines", s.show_gridlines, "icons/border-all.svg", phrase("Gridlines")),
                        shown("view.headings", s.show_headings, "icons/hash.svg", phrase("Row and Column Names")),
                        shown("view.showZeros", s.show_zeros, "icons/number-123.svg", phrase("Zeros")),
                    ],
                ),
            ]),
            set(Hue::Lay, vec![
                call("sheet-column", "icons/chart-histogram.svg", phrase("Column in Figures"), |this: &mut Self, _, cx| this.side_turn(Which::Column, cx)).lit(self.side.open == Some(Which::Column)),
                call("sheet-row", "icons/list-details.svg", phrase("Row as a List"), |this: &mut Self, _, cx| this.side_turn(Which::Row, cx)).lit(self.side.open == Some(Which::Row)),
                call("sheet-find", "icons/search.svg", phrase("Find (⌘F)"), |this: &mut Self, w, cx| this.find_turn(false, w, cx)).lit(self.finding()),
            ]),
        ]
    }

    fn chart_page(&self) -> Vec<Set<Self>> {
        let Some((o, c)) = self.object.and_then(|o| Some((o, self.chart_of(o)?))) else { return Vec::new() };
        let of = |more: Value| {
            let mut all = json!({"chart": o.id});
            if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
                all.extend(more);
            }
            all
        };
        let legend = |key: &str, at: LegendPos, icon: &'static str, words: &'static str| row_on("chart.set", of(json!({ "legend": key })), icon, t(words), c.legend == at);
        let colors = |key: &str, words: &'static str| row("chart.changeColors", of(json!({ "palette": key })), "icons/palette.svg", t(words));
        let line = |key: &str, words: &'static str| row("chart.addElement", of(json!({"element": "trendline", "type": key})), "icons/chart-line.svg", t(words));
        let trended = c.series.iter().any(|s| !s.trendlines.is_empty());
        let mut trends = vec![line("linear", phrase("Straight")), line("exponential", phrase("Exponential")), line("movingAverage", phrase("Moving Average"))];
        if trended {
            trends.extend([Entry::Rule, row("chart.addElement", of(json!({"element": "trendline", "on": false})), "icons/trash.svg", t("Remove"))]);
        }
        let axes = !matches!(c.kind, ChartKind::Pie | ChartKind::Doughnut | ChartKind::Treemap | ChartKind::Sunburst | ChartKind::Funnel);
        let mut all = vec![
            set(Hue::Put, vec![
                menu("sheet-chart-kind", "icons/chart-bar.svg", phrase("Chart Type"), CHARTS.iter().map(|(words, kind, sub, icon)| row_on("chart.changeType", of(json!({"type": kind, "subtype": sub})), icon, t(words), gridcraft_engine::cmd::insert::chart_kind(kind, sub) == c.kind)).collect()),
                call("sheet-chart-data", "icons/insert-table.svg", phrase("Edit Data"), |this: &mut Self, w, cx| this.ask_for(Asked::ChartData, "sheet-chart-data", w, cx)),
                does("sheet-chart-turn", "icons/rotate.svg", phrase("Swap Rows and Columns"), "chart.switchRowColumn", of(json!({}))).live(c.source.is_some()),
            ]),
            set(Hue::Look, vec![
                call("sheet-chart-title", "icons/heading.svg", phrase("Chart Title"), |this: &mut Self, w, cx| this.ask_for(Asked::ChartTitle, "sheet-chart-title", w, cx)).lit(c.title.as_ref().is_some_and(|x| !x.is_empty())),
                call("sheet-chart-axes", "icons/arrow-ramp-right-2.svg", phrase("Axis Titles"), |this: &mut Self, w, cx| this.ask_for(Asked::AxisTitles, "sheet-chart-axes", w, cx)).lit(c.x_title.is_some() || c.y_title.is_some()).live(axes),
                menu(
                    "sheet-chart-legend",
                    "icons/list-details.svg",
                    phrase("Legend"),
                    vec![
                        legend("none", LegendPos::None, "icons/ban.svg", phrase("None")),
                        legend("top", LegendPos::Top, "icons/layout-align-top.svg", phrase("Top")),
                        legend("bottom", LegendPos::Bottom, "icons/layout-align-bottom.svg", phrase("Bottom")),
                        legend("left", LegendPos::Left, "icons/layout-align-left.svg", phrase("Left")),
                        legend("right", LegendPos::Right, "icons/layout-align-right.svg", phrase("Right")),
                    ],
                ),
                does("sheet-chart-labels", "icons/tag.svg", phrase("Data Labels"), "chart.set", of(json!({"dataLabels": !c.data_labels}))).lit(c.data_labels),
                does("sheet-chart-lines", "icons/border-all.svg", phrase("Gridlines"), "chart.set", of(json!({"gridlines": !c.gridlines}))).short(phrase("Gridlines")).lit(c.gridlines).live(axes),
            ]),
            under(Hue::Data, vec![
                menu("sheet-chart-trend", "icons/chart-line.svg", phrase("Trendline"), trends).lit(trended).live(axes),
                menu(
                    "sheet-chart-colors",
                    "icons/palette.svg",
                    phrase("Colors"),
                    vec![colors("colorful", phrase("Many Colors")), colors("monochrome", phrase("One Color")), Entry::Rule, colors("accent2", phrase("Accent 2")), colors("accent3", phrase("Accent 3")), colors("accent4", phrase("Accent 4")), colors("accent5", phrase("Accent 5")), colors("accent6", phrase("Accent 6"))],
                ),
            ]),
        ];
        all.extend(self.arrange(o).into_iter().map(|s| under(Hue::Lay, s.tools)));
        all
    }

    fn table_page(&self) -> Vec<Set<Self>> {
        let Some(x) = self.table_here() else { return Vec::new() };
        let part = |id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str, on: bool| does(id, icon, words, cmd, json!({"on": !on})).lit(on);
        vec![
            set(Hue::Lay, vec![
                call("sheet-table-name", "icons/tag.svg", phrase("Name"), |this: &mut Self, w, cx| this.ask_for(Asked::TableName, "sheet-table-name", w, cx)).face(Face::Words(x.name.clone(), 104.)),
                call("sheet-table-cells", "icons/dimensions.svg", phrase("Cells of the Table"), |this: &mut Self, w, cx| this.ask_for(Asked::TableCells, "sheet-table-cells", w, cx)),
            ]),
            set(Hue::Look, vec![
                call("sheet-table-look", "icons/palette.svg", phrase("Table Style"), |this: &mut Self, w, cx| this.drop_tables("sheet-table-look", w, cx)),
                part("sheet-table-head", "icons/box-align-top.svg", phrase("Header Row"), "table.headerRow", x.header_row),
                part("sheet-table-total", "icons/box-align-bottom.svg", phrase("Total Row"), "table.totalRow", x.totals_row),
                part("sheet-table-rows", "icons/layout-rows.svg", phrase("Banded Rows"), "table.bandedRows", x.banded_rows),
            ]),
            under(Hue::Look, vec![
                part("sheet-table-cols", "icons/layout-columns.svg", phrase("Banded Columns"), "table.bandedColumns", x.banded_cols),
                part("sheet-table-first", "icons/panel-left.svg", phrase("First Column"), "table.firstColumn", x.first_col),
                part("sheet-table-last", "icons/panel-right.svg", phrase("Last Column"), "table.lastColumn", x.last_col),
            ]),
            under(Hue::Plain, vec![
                call("sheet-table-pivot", "icons/table-options.svg", phrase("PivotTable"), Self::drop_pivots),
                does("sheet-table-repeated", "icons/copy-minus.svg", phrase("Remove Repeated Rows"), "table.removeDuplicates", json!({})),
                does("sheet-table-plain", "icons/border-none.svg", phrase("Plain Cells Again"), "table.convertToRange", json!({})),
            ]),
        ]
    }

    fn picture_page(&self) -> Vec<Set<Self>> {
        let Some(o) = self.object else { return Vec::new() };
        let mut all = vec![set(Hue::Put, vec![
            call("sheet-picture-swap", "icons/replace.svg", phrase("Change Picture…"), Self::ask_swap),
            call("sheet-alt", "icons/accessibility.svg", phrase("Description…"), |this: &mut Self, w, cx| this.ask_for(Asked::Alt, "sheet-alt", w, cx)),
        ])];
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
        let mut all = vec![set(Hue::Look, vec![
            call("sheet-shape-fill", "icons/bucket-droplet.svg", phrase("Fill"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-fill", w, cx)).face(Face::Color(color(&s.fill))).live(!line),
            call("sheet-shape-line", "icons/pencil.svg", phrase("Outline"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-line", w, cx)).face(Face::Color(color(&s.line).filter(|_| !f.no_line))),
        ])];
        if !line {
            all.push(set(Hue::Text, vec![
                call("sheet-shape-write", "icons/square-letter-a.svg", phrase("Edit Text"), |this: &mut Self, w, cx| this.object_act("write", w, cx)),
                does("sheet-shape-bold", "icons/bold.svg", phrase("Bold"), "shape.words", json!({"bold": !f.bold})).lit(f.bold),
                does("sheet-shape-italic", "icons/italic.svg", phrase("Italic"), "shape.words", json!({"italic": !f.italic})).lit(f.italic),
                call("sheet-shape-ink", "icons/text-color.svg", phrase("Text Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-shape-ink", w, cx)).face(Face::Color(f.text_color.as_ref().and_then(color))),
                menu("sheet-shape-size", "icons/a-large-small.svg", phrase("Font Size"), strip::SIZES.iter().map(|n| row_on("shape.words", json!({ "size": n }), "icons/a-large-small.svg", neat(*n as f64), (size - n).abs() < 0.05)).collect()),
                menu(
                    "sheet-shape-align",
                    "icons/layout-align-middle.svg",
                    phrase("Text Placement"),
                    vec![
                        align("left", ShapeTextAlign::Left, "icons/align-left.svg", phrase("Align Left")),
                        align("center", ShapeTextAlign::Center, "icons/align-center.svg", phrase("Center")),
                        align("right", ShapeTextAlign::Right, "icons/align-right.svg", phrase("Align Right")),
                        Entry::Rule,
                        stand("top", ShapeTextAnchor::Top, "icons/layout-align-top.svg", phrase("Top")),
                        stand("middle", ShapeTextAnchor::Middle, "icons/layout-align-middle.svg", phrase("Middle")),
                        stand("bottom", ShapeTextAnchor::Bottom, "icons/layout-align-bottom.svg", phrase("Bottom")),
                    ],
                ),
            ]));
        }
        all.extend(self.arrange(o));
        all
    }

    /// What every object has: its size, its place among the others, and
    /// its end.
    fn arrange(&self, o: Object) -> Vec<Set<Self>> {
        vec![set(Hue::Lay, vec![
            call("sheet-object-size", "icons/dimensions.svg", phrase("Size…"), |this: &mut Self, w, cx| this.ask_for(Asked::Size, "sheet-object-size", w, cx)),
            menu("sheet-object-order", "icons/bring-front.svg", phrase("Order"), vec![row("arrange.bringForward", o.with(json!({"toFront": true})), "icons/bring-front.svg", t("Bring to Front")), row("arrange.sendBackward", o.with(json!({"toBack": true})), "icons/send-back.svg", t("Send to Back"))]),
            call("sheet-object-out", "icons/trash.svg", phrase("Delete"), |this: &mut Self, w, cx| this.object_act("out", w, cx)),
        ])]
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
        let now = self.style_here().font.name;
        let rows = self.fonts(&now, cx).into_iter().map(|f| Row::new(f.clone(), f)).collect();
        self.drop("sheet-font", Card::List(List { rows, chosen: Some(now.into()), width: 220., entry: Typed::Filter }), window, cx);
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
            "sheet-shape-line" => Row::new("none", t("No Outline")),
            _ => Row::new("none", t("No Fill")),
        };
        self.drop(what, Card::Colors(Colors { theme, standard: Colors::standard(), none: Some(none), chosen: None, more: Vec::new() }), window, cx);
    }

    /// The looks of a table, for the cells to be made one or for the one
    /// they are in.
    fn drop_tables(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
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

    fn drop_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn drop_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cells = crate::office_ui::SYMBOLS.chars().map(|c| PickCell { key: c.to_string().into(), words: c.to_string().into(), face: Drawn::Letter(c.to_string().into()) }).collect();
        self.drop("sheet-symbol", Card::Cells(Cells { cells, across: 12, size: (28., 28.), named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    fn drop_functions(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (id, _, _, kinds) = FUNCTIONS[at];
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
        if self.picked_more(what, key, cx) {
            return window.focus(&self.focus_handle(cx), cx);
        }
        match what {
            "sheet-font" => {
                crate::office_faces::bring([key], crate::office_faces::For::Sheet);
                crate::office_faces::read_in(cx);
                self.run("home.fontName", json!({ "name": key }), cx);
            }
            "sheet-size" => {
                if let Some(size) = number(key.trim().trim_end_matches("pt")).filter(|s| (1. ..=409.).contains(s)) {
                    self.run("home.fontSize", json!({ "size": size }), cx);
                }
            }
            "sheet-ink" => {
                self.run("home.fontColor", json!({ "color": color() }), cx);
            }
            "sheet-fill" => {
                self.run("home.fillColor", json!({ "color": color() }), cx);
            }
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
            _ if FUNCTIONS.iter().any(|f| f.0 == what) => return self.write_function(key, window, cx),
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
            Asked::Goal => vec![(t("Formula Cell").into(), at.a1()), (t("Should Be").into(), String::new()), (t("By Changing Cell").into(), String::new())],
            Asked::Format => one(t("Number Format"), self.style_here().num_fmt.0.to_string()),
            Asked::Spark(_) => {
                // Drawn beside the cells chosen, from their last row's end.
                let g = self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last());
                vec![(t("Cells").into(), a1(g)), (t("Drawn in").into(), CellRef::new(g.r0, g.c1 + 1).a1())]
            }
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
            Asked::Alt => one(t("Description"), self.object.and_then(|o| s.images.iter().find(|i| i.id == o.id)).map(|i| i.alt.clone()).unwrap_or_default()),
            Asked::ChartTitle => one(t("Chart Title"), self.object.and_then(|o| self.chart_of(o)).and_then(|c| c.title.clone()).unwrap_or_default()),
            Asked::AxisTitles => {
                let Some(c) = self.object.and_then(|o| self.chart_of(o)) else { return };
                vec![(t("Across").into(), c.x_title.clone().unwrap_or_default()), (t("Up").into(), c.y_title.clone().unwrap_or_default())]
            }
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
            Asked::Comment | Asked::Reply | Asked::Note | Asked::Offers | Asked::Ends | Asked::Solver => dress.wide = 300.,
            _ => {}
        }
        asking::open(self, what, fields, dress, spot, window, cx);
    }

    /// A row of one of the tools' menus chosen, where it is one of theirs.
    /// `what` is the tool the menu is under.
    pub(super) fn tool_menu(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((cmd, with)) = crate::ribbon::command(id) {
            self.command(cmd, with, cx);
            return true;
        }
        if let Some(id) = id.strip_prefix("tool:") {
            self.press_folded(what, id, window, cx);
            return true;
        }
        if let Some(act) = id.strip_prefix("object-") {
            self.object_act(act, window, cx);
            return true;
        }
        if let Some(n) = id.strip_prefix("series:").and_then(|n| n.parse().ok()) {
            self.series_at = n;
            self.drop_colors(what, window, cx);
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
        self.run("data.subtotal", json!({"range": r.a1(), "groupBy": gridcraft_core::col_to_letters(at.col), "function": how, "columns": figures}), cx);
    }
}

const CM: f64 = 72. / 2.54;

/// The tools of some of the kinds of function.
pub(super) fn function_tools(some: std::ops::Range<usize>) -> Vec<Tool<SheetPane>> {
    some.map(|i| call(FUNCTIONS[i].0, FUNCTIONS[i].1, FUNCTIONS[i].2, DROPS[i])).collect()
}

const DROPS: [crate::ribbon::Act<SheetPane>; 11] = [
    |v, w, cx| v.drop_functions(0, w, cx),
    |v, w, cx| v.drop_functions(1, w, cx),
    |v, w, cx| v.drop_functions(2, w, cx),
    |v, w, cx| v.drop_functions(3, w, cx),
    |v, w, cx| v.drop_functions(4, w, cx),
    |v, w, cx| v.drop_functions(5, w, cx),
    |v, w, cx| v.drop_functions(6, w, cx),
    |v, w, cx| v.drop_functions(7, w, cx),
    |v, w, cx| v.drop_functions(8, w, cx),
    |v, w, cx| v.drop_functions(9, w, cx),
    |v, w, cx| v.drop_functions(10, w, cx),
];

fn sums() -> Vec<Entry> {
    let more = |name: &str, icon: &'static str, words: &'static str| row("formulas.autoSum", json!({ "function": name }), icon, t(words));
    vec![Entry::choice("sum", "icons/sum.svg", t("Sum")), more("AVERAGE", "icons/math-avg.svg", phrase("Average")), more("COUNT", "icons/hash.svg", phrase("Count")), more("MAX", "icons/math-max.svg", phrase("Largest")), more("MIN", "icons/arrow-down.svg", phrase("Smallest"))]
}

/// The engine's functions of these kinds: each name, and how it is
/// written.
fn functions(kinds: &[&str]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = gridcraft_engine::cmd::formulas::function_list()
        .iter()
        .filter(|f| f["category"].as_str().is_some_and(|c| kinds.contains(&c.to_ascii_lowercase().as_str())))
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
        window.focus(&self.focus_handle(cx), cx);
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
                // A place in the workbook goes as it is.
                let inside = one.contains('!') || gridcraft_core::RangeRef::parse(&one).is_some();
                let to = if inside || one.contains(':') { one } else if one.contains('@') { format!("mailto:{one}") } else { format!("https://{one}") };
                ("insert.link", json!({ "target": to }))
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
            Asked::ChartTitle => ("chart.set", json!({"chart": chart, "title": one})),
            Asked::AxisTitles => {
                let Some(id) = chart else { return };
                self.mind();
                let Some(b) = self.data.book_mut() else { return };
                let ix = b.ix();
                b.change("Axis Titles", |wb| {
                    let Some(c) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.charts.iter_mut().find(|c| c.id == id)) else { return false };
                    (c.x_title, c.y_title) = (Some(one).filter(|w| !w.is_empty()), Some(two).filter(|w| !w.is_empty()));
                    true
                });
                return self.after(cx);
            }
            Asked::ChartData if one.is_empty() => return,
            Asked::ChartData => ("chart.selectData", json!({"chart": chart, "range": one})),
            Asked::TableName if one.is_empty() => return,
            Asked::TableName => ("table.rename", json!({ "name": one })),
            Asked::TableCells if one.is_empty() => return,
            Asked::TableCells => ("table.resize", json!({ "range": one })),
            // Answered above.
            _ => return,
        };
        self.command(cmd, with, cx);
    }
}

/// A block of cells held in place, `$A$1:$B$4`, or the words as they are.
fn pinned(words: &str) -> String {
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
        (Tab::Page, "icons/file.svg", phrase("Page")),
        (Tab::Formulas, "icons/calculator.svg", phrase("Formulas")),
        (Tab::Data, "icons/database.svg", phrase("Data")),
        (Tab::Review, "icons/message.svg", phrase("Review")),
        (Tab::View, "icons/eye.svg", phrase("View")),
    ];
    const OWN: Tab = Tab::Here;
    const THINGS: &'static [&'static str] = &[phrase("Chart"), phrase("Picture"), phrase("Shape"), phrase("PivotTable"), phrase("Table")];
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
            Here::Pivot => ("icons/table-options.svg", phrase("PivotTable")),
            Here::Table => ("icons/insert-table.svg", phrase("Table")),
        })
    }
    fn sets(&self, page: Tab) -> Vec<Set<Self>> {
        match page {
            Tab::Home => and(self.home(), self.home_more()),
            Tab::Insert => and(self.insert_page(), self.insert_more()),
            Tab::Page => self.page_page(),
            Tab::Formulas => and(self.formulas_page(), self.formulas_more()),
            Tab::Data => and(self.data_page(), self.data_more()),
            Tab::Review => self.review_page(),
            Tab::View => and(self.view_page(), self.view_more()),
            Tab::Here => match self.here() {
                Some(Here::Chart) => and(self.chart_page(), self.object.map(|o| self.chart_more(o)).unwrap_or_default()),
                Some(Here::Picture) => self.picture_page(),
                Some(Here::Shape) => self.shape_page(),
                Some(Here::Pivot) => self.pivot_page(),
                Some(Here::Table) => and(self.table_page(), self.table_more()),
                None => Vec::new(),
            },
            Tab::Text => self.text_page(),
        }
    }
    fn long_rows(&self) -> (f32, f32) {
        if self.data.book().is_some() { (crate::ribbon::ROW, crate::ribbon::LONG) } else { (crate::ribbon::BAR, crate::ribbon::BAR) }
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
        window.focus(&self.focus_handle(cx), cx);
    }
    fn command(&mut self, cmd: &str, with: Value, cx: &mut Context<Self>) {
        if self.told(cmd, cx) {
            return;
        }
        match cmd {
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
            "home.autofitColumnWidth" => {
                return self.fit_lines(true, self.lines(true), cx);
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
        const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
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
            (pivot(), "pivot.delete", json!({})),
        ];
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
        for (_, kind, _) in super::SHAPES {
            cases.push((vec![], "insert.shape", json!({ "kind": kind })));
        }
        for (_, name) in &super::STYLES[1..] {
            cases.push((cells(), "home.cellStyle", json!({ "name": name })));
        }
        for (_, kind, sub, _) in &super::CHARTS[1..] {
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
        run("selection.set", json!({"range": "A12"}));
        std::fs::write(to, gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap()).unwrap();
    }

    /// The kind a chart is made is the kind it is when read again.
    #[test]
    fn a_chart_is_read_again_as_the_kind_it_was() {
        let mut lost = Vec::new();
        for (words, kind, sub, _) in super::CHARTS {
            let mut d = sample();
            let b = d.book_mut().unwrap();
            b.run("selection.set", json!({"range": "B1:C5"})).unwrap();
            b.run("insert.chart", json!({"type": kind, "subtype": sub})).unwrap();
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
}
