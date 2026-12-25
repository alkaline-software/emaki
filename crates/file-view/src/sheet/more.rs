//! The rest of a workbook's tools: the rows under the first of each page,
//! the pages asked for less (how it is printed, what is said about it),
//! and what a pivot report has of its own. Every command offered is in
//! `tools.rs`'s test of what the file holds.

use gridcraft_core::RangeRef;
use gridcraft_model::features::{Orientation, PivotTable, TotalsFn};
use gridcraft_model::style::Underline;
use gridcraft_model::workbook::CalcMode;
use gridcraft_model::HAlign;
use serde_json::{json, Value};

use super::objects::Object;
use super::paint::rgb;
use super::tools::{Asked, FUNCTIONS};
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Draw, Face as Drawn};
use crate::ribbon::{call, does, menu, row, row_on, set, under, Hue, Set, Tool};

const PAPERS: [&str; 7] = ["Letter", "Legal", "Tabloid", "Executive", "A3", "A4", "A5"];

const PAIRS: [(&str, &str); 8] = [("Aptos Display", "Aptos Narrow"), ("Calibri Light", "Calibri"), ("Cambria", "Calibri"), ("Georgia", "Georgia"), ("Times New Roman", "Times New Roman"), ("Arial", "Arial"), ("Helvetica Neue", "Helvetica Neue"), ("Verdana", "Verdana")];

const MONEY: [&str; 6] = ["$", "€", "£", "¥", "₩", "₹"];

/// How a report's figures are put together, by the engine's names.
const WAYS: [(&str, &str, &str); 6] = [
    ("sum", "icons/sum.svg", phrase("Sum")),
    ("count", "icons/hash.svg", phrase("Count")),
    ("average", "icons/math-avg.svg", phrase("Average")),
    ("max", "icons/math-max.svg", phrase("Largest")),
    ("min", "icons/arrow-down.svg", phrase("Smallest")),
    ("product", "icons/x.svg", phrase("Product")),
];

const SHOWN_AS: [(&str, &str); 6] = [
    ("normal", phrase("As They Are")),
    ("percentOfGrandTotal", phrase("Part of the Whole")),
    ("percentOfColumnTotal", phrase("Part of the Column")),
    ("percentOfRowTotal", phrase("Part of the Row")),
    ("runningTotal", phrase("Running Total")),
    ("rank", phrase("Rank")),
];

const TOTALS: [(&str, TotalsFn, &str, &str); 7] = [
    ("none", TotalsFn::None, "icons/ban.svg", phrase("None")),
    ("sum", TotalsFn::Sum, "icons/sum.svg", phrase("Sum")),
    ("average", TotalsFn::Average, "icons/math-avg.svg", phrase("Average")),
    ("count", TotalsFn::Count, "icons/hash.svg", phrase("Count")),
    ("max", TotalsFn::Max, "icons/math-max.svg", phrase("Largest")),
    ("min", TotalsFn::Min, "icons/arrow-down.svg", phrase("Smallest")),
    ("stdDev", TotalsFn::StdDev, "icons/chart-bell-curve.svg", phrase("Spread")),
];

/// A table of figures about the chosen cells.
const STUDIES: [(&str, &str); 6] = [
    ("descriptive", phrase("Descriptive Statistics")),
    ("correlation", phrase("Correlation")),
    ("covariance", phrase("Covariance")),
    ("histogram", phrase("Histogram")),
    ("rankPercentile", phrase("Rank and Percentile")),
    ("anovaSingle", phrase("Analysis of Variance")),
];

fn one(id: &'static str, icon: &'static str, words: &'static str) -> Entry {
    Entry::choice(id, icon, t(words))
}

fn act(id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str) -> Tool<SheetPane> {
    does(id, icon, words, cmd, json!({}))
}

/// The two ends of a page, as they are written: what is in the middle.
fn middle(all: &str) -> String {
    all.strip_prefix("&C").unwrap_or(all).to_string()
}

impl SheetPane {
    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let st = self.style_here();
        let put = |cmd: &str, shift: &str, icon: &'static str, words: &'static str| row(cmd, json!({ "shift": shift }), icon, t(words));
        let find = |kind: &str, icon: &'static str, words: &'static str| row("edit.goToSpecial", json!({ "kind": kind }), icon, t(words));
        vec![
            under(Hue::Text, vec![
                act("sheet-larger", "icons/text-increase.svg", phrase("Larger"), "home.increaseFontSize"),
                act("sheet-smaller", "icons/text-decrease.svg", phrase("Smaller"), "home.decreaseFontSize"),
                act("sheet-under-two", "icons/underline.svg", phrase("Double Underline"), "home.doubleUnderline").lit(st.font.underline == Underline::Double),
                act("sheet-justify", "icons/align-justified.svg", phrase("Justify"), "home.justify").lit(st.align.h == HAlign::Justify),
                does("sheet-distribute", "icons/arrows-horizontal.svg", phrase("Distribute"), "home.formatCells", json!({"style": {"align": {"h": "Distributed"}}})).lit(st.align.h == HAlign::Distributed),
                menu("sheet-money", "icons/currency-dollar.svg", phrase("Accounting"), MONEY.iter().map(|sign| row("home.accounting", json!({ "symbol": sign }), "icons/currency-dollar.svg", *sign)).collect()),
            ]),
            under(Hue::Plain, vec![
                menu(
                    "sheet-cells-in",
                    "icons/insert.svg",
                    phrase("Insert Cells"),
                    vec![put("home.insertCells", "right", "icons/arrow-right.svg", phrase("Move the Others Right")), put("home.insertCells", "down", "icons/arrow-down.svg", phrase("Move the Others Down"))],
                ),
                menu(
                    "sheet-cells-out",
                    "icons/trash.svg",
                    phrase("Delete Cells"),
                    vec![put("home.deleteCells", "left", "icons/arrow-left.svg", phrase("Move the Others Left")), put("home.deleteCells", "up", "icons/arrow-up.svg", phrase("Move the Others Up"))],
                ),
                menu(
                    "sheet-pour",
                    "icons/arrow-bar-to-down.svg",
                    phrase("Fill"),
                    vec![
                        row("edit.fillDown", json!({}), "icons/arrow-down.svg", t("Down")),
                        row("edit.fillRight", json!({}), "icons/arrow-right.svg", t("Right")),
                        row("edit.fillUp", json!({}), "icons/arrow-up.svg", t("Up")),
                        row("edit.fillLeft", json!({}), "icons/arrow-left.svg", t("Left")),
                        Entry::Rule,
                        one("ask:series", "icons/number-123.svg", phrase("Series…")),
                    ],
                ),
                menu(
                    "sheet-clear",
                    "icons/eraser.svg",
                    phrase("Clear"),
                    vec![
                        row("edit.clearAll", json!({}), "icons/eraser.svg", t("Everything")),
                        row("edit.clearContents", json!({}), "icons/typography.svg", t("What Is Written")),
                        row("edit.clearFormats", json!({}), "icons/palette.svg", t("Formatting")),
                        row("edit.clearComments", json!({}), "icons/message.svg", t("Comments")),
                        row("edit.clearHyperlinks", json!({}), "icons/link.svg", t("Links")),
                    ],
                ),
                menu(
                    "sheet-take",
                    "icons/select-all.svg",
                    phrase("Select"),
                    vec![
                        find("currentRegion", "icons/insert-table.svg", phrase("The Block Around")),
                        find("lastCell", "icons/arrow-bar-to-right.svg", phrase("Last Cell")),
                        Entry::Rule,
                        find("blanks", "icons/border-none.svg", phrase("Empty Cells")),
                        find("constants", "icons/typography.svg", phrase("Written Values")),
                        find("formulas", "icons/calculator.svg", phrase("Formulas")),
                        find("numbers", "icons/number-123.svg", phrase("Numbers")),
                        find("errors", "icons/alert-triangle.svg", phrase("Errors")),
                        Entry::Rule,
                        find("comments", "icons/message.svg", phrase("Comments")),
                        find("conditionalFormats", "icons/color-swatch.svg", phrase("Conditional Formatting")),
                        find("dataValidation", "icons/circle-check.svg", phrase("What May Be Typed")),
                        find("visible", "icons/eye.svg", phrase("Visible Cells")),
                    ],
                ),
            ]),
            under(Hue::Plain, vec![
                call("sheet-tab-ink", "icons/tag.svg", phrase("Tab Color"), |this: &mut Self, w, cx| this.drop_colors("sheet-tab-ink", w, cx)).face(crate::ribbon::Face::Color(b.sheet().tab_color.and_then(|c| c.resolve(&b.wb().theme)).map(rgb))),
                call("sheet-width-all", "icons/arrows-horizontal.svg", phrase("Usual Column Width…"), |this: &mut Self, w, cx| this.ask_for(Asked::UsualWidth, "sheet-width-all", w, cx)),
                does("sheet-cell-lock", "icons/lock.svg", phrase("Lock Cell"), "home.lockCell", json!({"on": !st.protection.locked})).lit(st.protection.locked),
            ]),
        ]
    }

    pub(super) fn insert_more(&self) -> Vec<Set<Self>> {
        vec![under(Hue::Put, vec![
            call("sheet-head-foot", "icons/app-window.svg", phrase("Header and Footer…"), |this: &mut Self, w, cx| this.ask_for(Asked::Ends, "sheet-head-foot", w, cx)),
            call("sheet-old-note", "icons/notes.svg", phrase("Note"), |this: &mut Self, w, cx| this.ask_for(Asked::Note, "sheet-old-note", w, cx)).live(!self.noted_here()),
        ])]
    }

    pub(super) fn page_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let p = &b.sheet().print;
        let edge = |key: &str, at: [f32; 4], words: &'static str| row_on("pageLayout.margins", json!({ "preset": key }), "icons/box-margin.svg", t(words), at.iter().zip(&p.margins).all(|(a, b)| (a - b).abs() < 0.01));
        let across = p.orientation == Orientation::Landscape;
        let fits = |w: u32, h: u32, words: &'static str| row_on("pageLayout.scaleToFit", json!({"width": w, "height": h}), "icons/focus-2.svg", t(words), p.fit_to == Some((w as u16, h as u16)));
        let at = self.at_now();
        let broken = p.row_breaks.contains(&at.row) || p.col_breaks.contains(&at.col);
        vec![
            set(Hue::Lay, vec![
                menu(
                    "sheet-paper-way",
                    "icons/rotate.svg",
                    phrase("Orientation"),
                    vec![
                        row_on("pageLayout.orientation", json!({"orientation": "portrait"}), "icons/rectangle-vertical.svg", t("Portrait"), !across),
                        row_on("pageLayout.orientation", json!({"orientation": "landscape"}), "icons/rectangle.svg", t("Landscape"), across),
                    ],
                )
                .short(phrase("Orientation")),
                menu("sheet-paper", "icons/file.svg", phrase("Paper"), PAPERS.iter().map(|name| row_on("pageLayout.size", json!({ "paper": name }), "icons/file.svg", *name, p.paper.eq_ignore_ascii_case(name))).collect()).short(phrase("Paper")),
                menu(
                    "sheet-margins",
                    "icons/box-margin.svg",
                    phrase("Margins"),
                    vec![edge("normal", [0.7, 0.7, 0.75, 0.75], phrase("Normal")), edge("wide", [1., 1., 1., 1.], phrase("Wide")), edge("narrow", [0.25, 0.25, 0.75, 0.75], phrase("Narrow")), Entry::Rule, one("ask:margins", "icons/dimensions.svg", phrase("Custom…"))],
                )
                .short(phrase("Margins")),
                menu(
                    "sheet-print-area",
                    "icons/printer.svg",
                    phrase("Print Area"),
                    vec![row("pageLayout.printArea", json!({}), "icons/printer.svg", t("These Cells")), row_on("pageLayout.printArea", json!({"clear": true}), "icons/insert-table.svg", t("The Whole Sheet"), p.print_area.is_none())],
                )
                .lit(p.print_area.is_some())
                .short(phrase("Print Area")),
                menu(
                    "sheet-breaks",
                    "icons/page-break.svg",
                    phrase("Page Breaks"),
                    vec![
                        row("pageLayout.breaks", json!({"insert": true}), "icons/page-break.svg", t("Break Above and Left of This Cell")),
                        if broken { row("pageLayout.breaks", json!({"remove": true}), "icons/trash.svg", t("Remove This Break")) } else { Entry::Rule },
                        row("pageLayout.breaks", json!({"reset": true}), "icons/eraser.svg", t("Remove All Breaks")),
                    ],
                )
                .lit(!p.row_breaks.is_empty() || !p.col_breaks.is_empty())
                .short(phrase("Breaks")),
            ]),
            under(Hue::Look, vec![
                menu(
                    "sheet-print-fit",
                    "icons/focus-2.svg",
                    phrase("Printed Size"),
                    {
                        let mut rows = vec![fits(1, 1, phrase("All on One Page")), fits(1, 0, phrase("One Page Wide")), fits(0, 1, phrase("One Page Tall")), Entry::Rule];
                        rows.extend([50u16, 75, 90, 100, 125, 150].map(|n| row_on("pageLayout.scaleToFit", json!({ "scale": n }), "icons/search.svg", format!("{n}%"), p.fit_to.is_none() && p.scale == n)));
                        rows
                    },
                ),
                menu(
                    "sheet-repeat",
                    "icons/box-align-top.svg",
                    phrase("Printed on Every Page"),
                    vec![
                        row_on("pageLayout.printTitles", json!({}), "icons/ban.svg", t("None"), p.title_rows.is_none() && p.title_cols.is_none()),
                        row_on("pageLayout.printTitles", json!({"rows": "1:1"}), "icons/box-align-top.svg", t("First Row"), p.title_rows == Some((0, 0)) && p.title_cols.is_none()),
                        row_on("pageLayout.printTitles", json!({"cols": "A:A"}), "icons/panel-left.svg", t("First Column"), p.title_cols == Some((0, 0)) && p.title_rows.is_none()),
                        row_on("pageLayout.printTitles", json!({"rows": "1:1", "cols": "A:A"}), "icons/insert-table.svg", t("First Row and Column"), p.title_cols == Some((0, 0)) && p.title_rows == Some((0, 0))),
                    ],
                )
                .lit(p.title_rows.is_some() || p.title_cols.is_some()),
                does("sheet-print-lines", "icons/border-all.svg", phrase("Print Gridlines"), "pageLayout.printGridlines", json!({"on": !p.gridlines})).lit(p.gridlines),
                does("sheet-print-names", "icons/hash.svg", phrase("Print Row and Column Names"), "pageLayout.printHeadings", json!({"on": !p.headings})).lit(p.headings),
                call("sheet-page-ends", "icons/app-window.svg", phrase("Header and Footer…"), |this: &mut Self, w, cx| this.ask_for(Asked::Ends, "sheet-page-ends", w, cx)).lit(!p.header.is_empty() || !p.footer.is_empty()),
            ]),
            under(Hue::Look, vec![
                call("sheet-theme", "icons/palette.svg", phrase("Theme"), |this: &mut Self, w, cx| this.drop_themes("sheet-theme", w, cx)),
                menu(
                    "sheet-theme-faces",
                    "icons/typography.svg",
                    phrase("Theme Fonts"),
                    PAIRS.iter().map(|(major, minor)| row_on("pageLayout.themeFonts", json!({"major": major, "minor": minor}), "icons/typography.svg", if major == minor { major.to_string() } else { format!("{major}, {minor}") }, b.wb().theme.major_font == *major && b.wb().theme.minor_font == *minor)).collect(),
                ),
            ]),
        ]
    }

    pub(super) fn formulas_more(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let free = self.edit.is_none();
        let calc = &b.wb().calc;
        let mode = |key: &str, at: CalcMode, words: &'static str| row_on("formulas.calculationOptions", json!({ "mode": key }), "icons/refresh.svg", t(words), calc.mode == at);
        let named = |with: Value, icon: &'static str, words: &'static str| row("formulas.createFromSelection", with, icon, t(words));
        vec![
            under(Hue::Put, super::tools::function_tools(super::tools::FIRST..FUNCTIONS.len())),
            under(Hue::Data, vec![
                menu(
                    "sheet-names-from",
                    "icons/tags.svg",
                    phrase("Name from These Cells"),
                    vec![named(json!({"top": true}), "icons/box-align-top.svg", phrase("Names in the First Row")), named(json!({"top": false, "left": true}), "icons/panel-left.svg", phrase("Names in the First Column"))],
                )
                .live(free),
                menu(
                    "sheet-calc-how",
                    "icons/settings.svg",
                    phrase("Calculation"),
                    vec![
                        mode("automatic", CalcMode::Automatic, phrase("Automatic")),
                        mode("automaticExceptTables", CalcMode::AutomaticExceptTables, phrase("Automatic Except Data Tables")),
                        mode("manual", CalcMode::Manual, phrase("When Asked")),
                        Entry::Rule,
                        row_on("formulas.calculationOptions", json!({"iterative": !calc.iterative}), "icons/repeat.svg", t("Circular Formulas Repeat"), calc.iterative),
                    ],
                )
                .live(free),
            ]),
            under(Hue::Plain, vec![
                act("sheet-reads", "icons/arrow-left.svg", phrase("Cells This One Reads"), "formulas.tracePrecedents").live(free),
                act("sheet-read-by", "icons/arrow-right.svg", phrase("Cells That Read This One"), "formulas.traceDependents").live(free),
                act("sheet-wrong", "icons/alert-triangle.svg", phrase("Next Error"), "formulas.errorChecking").live(free),
                call("sheet-steps", "icons/list-numbers.svg", phrase("Formula Step by Step"), Self::drop_steps).live(free),
            ]),
        ]
    }

    pub(super) fn data_more(&self) -> Vec<Set<Self>> {
        let level = |key: &str, n: u32| row("data.showLevels", json!({ key: n }), "icons/list-tree.svg", if key == "rows" { tf("Rows, Level {n}", &[("n", &n)]) } else { tf("Columns, Level {n}", &[("n", &n)]) });
        vec![
            under(Hue::Plain, vec![
                call("sheet-asked-by", "icons/list-search.svg", phrase("Filter by a List of Terms…"), |this: &mut Self, w, cx| this.ask_for(Asked::Terms, "sheet-asked-by", w, cx)),
                call("sheet-gather", "icons/arrows-join.svg", phrase("Consolidate…"), |this: &mut Self, w, cx| this.ask_for(Asked::Gather, "sheet-gather", w, cx)),
                act("sheet-invalid", "icons/alert-circle.svg", phrase("Select What Breaks the Rules"), "data.circleInvalid"),
                menu("sheet-levels", "icons/list-tree.svg", phrase("Outline Level"), (1..=4).map(|n| level("rows", n)).chain(std::iter::once(Entry::Rule)).chain((1..=4).map(|n| level("cols", n))).collect()),
            ]),
            under(Hue::Data, vec![
                call("sheet-forecast", "icons/trending-up.svg", phrase("Forecast Sheet…"), |this: &mut Self, w, cx| this.ask_for(Asked::Forecast, "sheet-forecast", w, cx)),
                call("sheet-goal", "icons/gauge.svg", phrase("Goal Seek"), |this: &mut Self, w, cx| this.ask_for(Asked::Goal, "sheet-goal", w, cx)),
                call("sheet-solver", "icons/adjustments-horizontal.svg", phrase("Solver…"), |this: &mut Self, w, cx| this.ask_for(Asked::Solver, "sheet-solver", w, cx)),
                menu("sheet-study", "icons/chart-dots.svg", phrase("Data Analysis"), STUDIES.iter().map(|(key, words)| row("data.analysisToolPak", json!({ "tool": key }), "icons/chart-dots.svg", t(words))).collect()),
            ]),
        ]
    }

    pub(super) fn review_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (s, noted) = (b.sheet(), self.noted_here());
        let (shut, held) = (s.is_protected(), b.wb().protected_structure);
        let done = s.comments.get(&self.at_now()).is_some_and(|c| c.resolved);
        vec![
            set(Hue::Text, vec![
                call("sheet-note", "icons/message-plus.svg", phrase("Comment"), |this: &mut Self, w, cx| this.ask_for(if this.noted_here() { Asked::Reply } else { Asked::Comment }, "sheet-note", w, cx)).short(phrase("Comment")),
                act("sheet-note-back", "icons/arrow-up.svg", phrase("Previous Comment"), "review.previousComment").live(!s.comments.is_empty()),
                act("sheet-note-on", "icons/arrow-down.svg", phrase("Next Comment"), "review.nextComment").live(!s.comments.is_empty()),
                does("sheet-note-done", "icons/message-check.svg", phrase("Resolve"), "review.resolveComment", json!({"resolved": !done})).lit(done).live(noted),
                act("sheet-note-out", "icons/trash.svg", phrase("Delete Comment"), "review.deleteComment").live(noted),
            ]),
            set(Hue::Plain, vec![
                does("sheet-lock", "icons/lock.svg", if shut { phrase("Unprotect the Sheet") } else { phrase("Protect the Sheet") }, if shut { "review.unprotectSheet" } else { "review.protectSheet" }, json!({})).lit(shut).short(phrase("Sheet")),
                does("sheet-lock-book", "icons/shield-lock.svg", if held { phrase("Unprotect the Workbook") } else { phrase("Protect the Workbook") }, "review.protectWorkbook", json!({"on": !held})).lit(held).short(phrase("Workbook")),
            ]),
            set(Hue::Data, vec![call("sheet-figures", "icons/chart-histogram.svg", phrase("Workbook Statistics"), Self::drop_figures)]),
        ]
    }

    pub(super) fn view_more(&self) -> Vec<Set<Self>> {
        vec![set(Hue::Data, vec![
            call("sheet-fit", "icons/focus-2.svg", phrase("Fit Page"), |this: &mut Self, _, cx| this.fit_page(cx)).lit(self.shown == Fit::Page),
            call("sheet-whole", "icons/zoom-reset.svg", phrase("Actual Size"), |this: &mut Self, _, cx| this.zoom_to(1., None, cx)).lit(self.shown == Fit::At(1.)),
            call("sheet-near", "icons/zoom-in-area.svg", phrase("Zoom to These Cells"), |this: &mut Self, _, cx| this.zoom_here(cx)),
        ])]
    }

    pub(super) fn chart_more(&self, o: Object) -> Vec<Set<Self>> {
        let Some(c) = self.chart_of(o) else { return Vec::new() };
        let look = |n: u32, words: &'static str| row("chart.quickLayout", json!({"chart": o.id, "layout": n}), "icons/layout-dashboard.svg", t(words));
        let series = c.series.iter().enumerate().take(40).map(|(i, s)| Entry::choice(format!("series:{i}"), "icons/palette.svg", self.series_name(s, i))).collect();
        vec![under(Hue::Look, vec![
            menu(
                "sheet-chart-look",
                "icons/layout-dashboard.svg",
                phrase("Chart Layout"),
                vec![
                    look(1, phrase("Legend at the Right")),
                    look(2, phrase("Legend on Top, with Labels")),
                    look(3, phrase("Legend Below, with Gridlines")),
                    look(4, phrase("Legend Below, with Labels")),
                    look(5, phrase("Axis Titles, No Legend")),
                    look(6, phrase("Axis Titles and Legend")),
                ],
            ),
            menu("sheet-chart-ink", "icons/paint.svg", phrase("Series Color"), series),
        ])]
    }

    pub(super) fn table_more(&self) -> Vec<Set<Self>> {
        let Some(x) = self.table_here() else { return Vec::new() };
        let ix = (self.at_now().col - x.range.start.col) as usize;
        let Some(column) = x.columns.get(ix) else { return Vec::new() };
        vec![under(Hue::Put, vec![menu(
            "sheet-table-sum",
            "icons/sum.svg",
            phrase("Total of This Column"),
            TOTALS.iter().map(|(key, at, icon, words)| row_on("table.totalFunction", json!({"column": column.name, "function": key}), icon, t(words), column.totals == *at)).collect(),
        )
        .live(x.totals_row)])]
    }

    // -- a pivot report

    pub(super) fn pivot_here(&self) -> Option<&PivotTable> {
        let at = self.at_now();
        self.data.book()?.sheet().pivots.iter().find(|p| p.last_range.is_some_and(|r| r.contains(at)))
    }

    pub(super) fn pivot_page(&self) -> Vec<Set<Self>> {
        let Some(p) = self.pivot_here() else { return Vec::new() };
        let look = |key: &str, words: &'static str, on: bool| row_on("pivot.reportLayout", json!({ "layout": key }), "icons/list-tree.svg", t(words), on);
        let layout = format!("{:?}", p.layout).to_lowercase();
        let grand = |key: &str, rows: bool, cols: bool, words: &'static str| row_on("pivot.grandTotals", json!({ "mode": key }), "icons/sum.svg", t(words), (p.grand_totals_rows, p.grand_totals_cols) == (rows, cols));
        let part = |key: &str, on: bool, words: &'static str| row_on("pivot.subtotals", json!({ "mode": key }), "icons/list-tree.svg", t(words), on);
        let mut fields: Vec<&str> = p.rows.iter().chain(&p.columns).map(|f| f.source_col.as_str()).collect();
        fields.dedup();
        let mut order = Vec::new();
        for f in &fields {
            if !order.is_empty() {
                order.push(Entry::Rule);
            }
            order.push(Entry::Note(f.to_string().into()));
            order.push(row("pivot.sort", json!({"field": f, "order": "asc"}), "icons/sort-ascending.svg", t("Sort Ascending")));
            order.push(row("pivot.sort", json!({"field": f, "order": "desc"}), "icons/sort-descending.svg", t("Sort Descending")));
        }
        let mut figures = Vec::new();
        for (i, v) in p.values.iter().enumerate() {
            if i > 0 {
                figures.push(Entry::Rule);
            }
            figures.push(Entry::Note(v.name.clone().into()));
            figures.extend(WAYS.iter().map(|(key, icon, words)| row_on("pivot.valueSettings", json!({"index": i, "func": key}), icon, t(words), format!("{:?}", v.func).eq_ignore_ascii_case(key))));
        }
        let mut shown = Vec::new();
        for (i, v) in p.values.iter().enumerate() {
            if i > 0 {
                shown.push(Entry::Rule);
            }
            shown.push(Entry::Note(v.name.clone().into()));
            shown.extend(SHOWN_AS.iter().map(|(key, words)| row_on("pivot.valueSettings", json!({"index": i, "showAs": key}), "icons/percentage.svg", t(words), format!("{:?}", v.show_as).eq_ignore_ascii_case(key))));
        }
        vec![
            set(Hue::Put, vec![
                call("sheet-pivot-rows", "icons/layout-rows.svg", phrase("Rows"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-rows", "rows", cx)).short(phrase("Rows")),
                call("sheet-pivot-cols", "icons/layout-columns.svg", phrase("Columns"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-cols", "columns", cx)).short(phrase("Columns")),
                call("sheet-pivot-vals", "icons/sum.svg", phrase("Values"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-vals", "values", cx)).short(phrase("Values")),
                call("sheet-pivot-only", "icons/filter.svg", phrase("Filters"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-only", "filters", cx)).short(phrase("Filters")),
            ]),
            set(Hue::Text, vec![
                menu("sheet-pivot-how", "icons/calculator.svg", phrase("Summed Up As"), figures).live(!p.values.is_empty()),
                menu("sheet-pivot-as", "icons/percentage.svg", phrase("Shown As"), shown).short(phrase("Shown As")).live(!p.values.is_empty()),
                menu("sheet-pivot-sort", "icons/sort-ascending.svg", phrase("Sort"), order).live(!fields.is_empty()),
            ]),
            set(Hue::Plain, vec![act("sheet-pivot-fresh", "icons/refresh.svg", phrase("Refresh"), "pivot.refresh"), act("sheet-pivot-out", "icons/trash.svg", phrase("Delete"), "pivot.delete")]),
            under(Hue::Look, vec![
                menu("sheet-pivot-look", "icons/list-tree.svg", phrase("Report Layout"), vec![look("compact", phrase("Compact"), layout == "compact"), look("outline", phrase("Outline"), layout == "outline"), look("tabular", phrase("Tabular"), layout == "tabular")]),
                menu(
                    "sheet-pivot-grand",
                    "icons/sum.svg",
                    phrase("Grand Totals"),
                    vec![grand("on", true, true, phrase("For Rows and Columns")), grand("rows", true, false, phrase("For Rows")), grand("columns", false, true, phrase("For Columns")), grand("off", false, false, phrase("None"))],
                ),
                menu("sheet-pivot-part", "icons/box-align-bottom.svg", phrase("Subtotals"), vec![part("top", p.subtotals && p.subtotals_top, phrase("Above Each Group")), part("bottom", p.subtotals && !p.subtotals_top, phrase("Below Each Group")), part("none", !p.subtotals, phrase("None"))]),
            ]),
            under(Hue::Put, vec![
                menu(
                    "sheet-pivot-chart",
                    "icons/chart-pie.svg",
                    phrase("Chart of This Report"),
                    [("column", "icons/chart-bar.svg", phrase("Column")), ("bar", "icons/chart-bar-horizontal.svg", phrase("Bar")), ("line", "icons/chart-line.svg", phrase("Line")), ("pie", "icons/chart-pie.svg", phrase("Pie"))].into_iter().map(|(kind, icon, words)| row("insert.pivotChart", json!({ "type": kind }), icon, t(words))).collect(),
                ),
            ]),
        ]
    }

    /// The columns the report is made from, those in one of its parts
    /// marked: one pressed goes in, or out.
    fn drop_fields(&mut self, id: &'static str, area: &'static str, cx: &mut Context<Self>) {
        let Some(found) = self.run("pivot.fields", json!({}), cx) else { return };
        let rows = found["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let name = f["name"].as_str()?;
                let on = f["areas"].as_array().is_some_and(|a| a.iter().any(|a| a == area));
                Some(row_on(if on { "pivot.removeField" } else { "pivot.addField" }, json!({"field": name, "area": area}), if f["numeric"] == true { "icons/number-123.svg" } else { "icons/typography.svg" }, name.to_string(), on))
            })
            .collect();
        self.show_rows(id, rows, cx);
    }

    fn show_rows(&mut self, id: &'static str, rows: Vec<Entry>, cx: &mut Context<Self>) {
        if let Some(under) = self.anchors.borrow().get(id).copied() {
            self.menus.show_under(id, under, rows);
        }
        cx.notify();
    }

    // -- what is told

    /// The parts of a formula, each with what it comes to.
    fn drop_steps(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(told) = self.run("formulas.evaluateFormula", json!({}), cx) else { return };
        let worth = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
        let mut rows: Vec<Entry> = told["steps"].as_array().into_iter().flatten().take(30).map(|s| Entry::Note(format!("{} = {}", s["expression"].as_str().unwrap_or(""), worth(&s["value"])).into())).collect();
        rows.extend([Entry::Rule, Entry::Note(format!("{} = {}", told["formula"].as_str().unwrap_or("").trim_start_matches('='), worth(&told["result"])).into())]);
        self.show_rows("sheet-steps", rows, cx);
    }

    fn drop_figures(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let of = |sheets: &[Arc<gridcraft_model::Sheet>]| {
            let sum = |f: &dyn Fn(&gridcraft_model::Sheet) -> usize| sheets.iter().map(|s| f(s)).sum::<usize>();
            [
                (t("Cells with something in them"), sum(&|s| s.cells.iter().filter(|(_, c)| !c.value.is_empty()).count())),
                (t("Formulas"), sum(&|s| s.cells.iter().filter(|(_, c)| c.formula.is_some()).count())),
                (t("Tables"), sum(&|s| s.tables.len())),
                (t("Charts"), sum(&|s| s.charts.len())),
                (t("Comments"), sum(&|s| s.comments.len())),
            ]
            .map(|(words, n)| Entry::Note(format!("{words}: {n}").into()))
        };
        let all = &b.wb().sheets;
        let mut rows = vec![Entry::Note(b.sheet().name.clone().into())];
        rows.extend(of(&all[b.ix()..=b.ix()]));
        if all.len() > 1 {
            rows.extend([Entry::Rule, Entry::Note(tf("All {n} Sheets", &[("n", &all.len())]).into())]);
            rows.extend(of(all));
        }
        self.show_rows("sheet-figures", rows, cx);
    }

    /// Cells the engine named, chosen and brought into view. Those on
    /// another sheet are gone to when there are none on this one.
    fn choose_told(&mut self, told: Vec<(Option<String>, String)>, none: &'static str, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let here = b.sheet().name.clone();
        let mine = |s: &Option<String>| s.as_ref().is_none_or(|s| *s == here);
        let on_this: Vec<&str> = told.iter().filter(|(s, _)| mine(s)).map(|(_, r)| r.as_str()).collect();
        if !on_this.is_empty() {
            let _ = self.data.book_mut().map(|b| b.run("selection.set", json!({"range": on_this.join(",")})));
            self.take_selection();
            self.look_at(self.sel.active);
            return cx.notify();
        }
        let Some((Some(sheet), at)) = told.into_iter().next() else { return self.tell(t(none), cx) };
        self.run("edit.goTo", json!({"reference": format!("'{}'!{at}", sheet.replace('\'', "''"))}), cx);
        self.landed(cx);
    }

    /// The commands that answer with cells. Whether it was one of them.
    pub(super) fn told(&mut self, cmd: &str, cx: &mut Context<Self>) -> bool {
        let none = match cmd {
            "formulas.tracePrecedents" => phrase("This cell reads no other."),
            "formulas.traceDependents" => phrase("No other cell reads this one."),
            "formulas.errorChecking" => phrase("There are no errors."),
            "data.circleInvalid" => phrase("Everything typed is allowed."),
            _ => return false,
        };
        let Some(out) = self.run(cmd, json!({}), cx) else { return true };
        let word = |v: &Value| v.as_str().map(str::to_string);
        let list = out.as_array().or_else(|| out["errors"].as_array()).or_else(|| out["invalid"].as_array()).cloned().unwrap_or_default();
        let mut all: Vec<(Option<String>, String)> = list.iter().filter_map(|v| Some((word(&v["sheet"]), word(&v["range"]).or_else(|| word(&v["cell"])).or_else(|| word(v))?))).collect();
        if cmd == "formulas.errorChecking" {
            // One at a time, going on from the cell written in.
            let (at, here) = (self.at_now(), self.data.book().map(|b| b.sheet().name.clone()));
            let next = all.iter().position(|(s, c)| *s == here && RangeRef::parse(c).is_some_and(|r| (r.start.row, r.start.col) > (at.row, at.col)));
            let after = next.or_else(|| all.iter().rposition(|(s, _)| *s == here).map(|i| (i + 1) % all.len())).unwrap_or(0);
            all = all.into_iter().skip(after).take(1).collect();
        }
        self.choose_told(all, none, cx);
        true
    }

    /// The chosen cells as large as the room lets them be.
    fn zoom_here(&mut self, cx: &mut Context<Self>) {
        let geo = self.geo();
        let g = self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last());
        let (w, h) = (geo.x(g.c1 + 1) - geo.x(g.c0), geo.y(g.r1 + 1) - geo.y(g.r0));
        let room = self.room(&geo);
        if w > 0. && h > 0. {
            let to = (self.zoom as f64 * (room.0 as f64 / w).min(room.1 as f64 / h)) as f32;
            self.zoom_to(to.clamp(0.25, 4.), None, cx);
            self.look_at((g.r0, g.c0));
        }
    }

    // -- cards

    fn drop_themes(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.data.book().map(|b| b.wb().theme.name.clone().into());
        let cells = gridcraft_engine::cmd::view::themes()
            .into_iter()
            .map(|(name, all)| {
                let ink: Vec<Hsla> = all.iter().map(|c| gpui::rgb(*c).into()).collect();
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    window.paint_quad(fill(b, ink[0]).corner_radii(px(4.)));
                    window.paint_quad(fill(Bounds::new(b.origin + point(px(8.), px(9.)), size(b.size.width * 0.5, px(6.))), ink[3]).corner_radii(px(2.)));
                    let w = (f32::from(b.size.width) - 16. - 15.) / 6.;
                    for i in 0..6 {
                        window.paint_quad(fill(Bounds::new(b.origin + point(px(8. + i as f32 * (w + 3.)), b.size.height - px(16.)), size(px(w), px(8.))), ink[4 + i]).corner_radii(px(2.)));
                    }
                });
                // The engine's first is Office's own set of colors.
                PickCell { key: name.into(), words: if name == "Craft" { "Office".into() } else { name.into() }, face: Drawn::Draw(face) }
            })
            .collect();
        self.drop(what, Card::Cells(Cells { cells, across: 4, size: (104., 56.), named: true, chosen: now, more: Vec::new() }), window, cx);
    }

    fn series_name(&self, s: &gridcraft_model::Series, i: usize) -> String {
        // Its name is a cell's, `Sheet1!$B$1`, or words.
        let of = |name: &String| {
            let b = self.data.book()?;
            let (sheet, cell) = name.trim_start_matches('=').rsplit_once('!')?;
            let at = RangeRef::parse(cell)?.start;
            let sheet = sheet.trim_matches('\'').replace("''", "'");
            Some(b.wb().sheets.iter().find(|s| s.name == sheet)?.value(at).display())
        };
        let told = s.name.as_ref().map(|n| of(n).unwrap_or_else(|| n.clone())).unwrap_or_default();
        if told.is_empty() { tf("Series {n}", &[("n", &(i + 1))]) } else { told }
    }

    /// What was chosen in one of them, where it is one of these.
    pub(super) fn picked_more(&mut self, what: &'static str, key: &str, cx: &mut Context<Self>) -> bool {
        match what {
            "sheet-theme" => {
                self.run("pageLayout.theme", json!({ "name": key }), cx);
            }
            "sheet-tab-ink" => {
                // A sheet's tab has one of the theme's colors or its own.
                let ink = super::tools::color_of(key);
                self.mind();
                let Some(b) = self.data.book_mut() else { return true };
                let ix = b.ix();
                b.change("Tab Color", |wb| {
                    let Some(s) = wb.sheets.get_mut(ix).map(Arc::make_mut).filter(|s| s.tab_color != ink) else { return false };
                    s.tab_color = ink;
                    true
                });
                self.after(cx);
            }
            "sheet-chart-ink" => {
                let (Some(o), ink, at) = (self.object, super::tools::color_of(key), self.series_at) else { return true };
                self.mind();
                let Some(b) = self.data.book_mut() else { return true };
                let ix = b.ix();
                b.change("Series Color", |wb| {
                    let Some(s) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.charts.iter_mut().find(|c| c.id == o.id)).and_then(|c| c.series.get_mut(at)) else { return false };
                    s.color = ink;
                    true
                });
                self.after(cx);
            }
            _ => return false,
        }
        true
    }

    /// The words asked for, with what they are now.
    pub(super) fn asks_more(&self, what: &Asked) -> Option<Vec<(SharedString, String)>> {
        let b = self.data.book()?;
        let (s, at) = (b.sheet(), self.at_now());
        let region = || gridcraft_engine::selection::current_region(s, at).a1();
        let ask = |words: &'static str, value: String| (SharedString::from(t(words)), value);
        Some(match what {
            Asked::Note => vec![ask(phrase("Note"), String::new())],
            Asked::UsualWidth => vec![ask(phrase("Column Width"), super::strip::neat(super::fit::figures(s.default_col_width) as f64))],
            Asked::Series => vec![ask(phrase("Step"), "1".into()), ask(phrase("Stop At"), String::new())],
            Asked::Ends => vec![ask(phrase("Header"), middle(&s.print.header)), ask(phrase("Footer"), middle(&s.print.footer))],
            Asked::Margins => [phrase("Left"), phrase("Right"), phrase("Top"), phrase("Bottom")].into_iter().zip(s.print.margins).map(|(w, v)| ask(w, super::strip::neat(v as f64 * 2.54))).collect(),
            Asked::Terms => vec![ask(phrase("Cells"), region()), ask(phrase("Terms In"), String::new())],
            Asked::Gather => vec![ask(phrase("Cells to Add Up"), String::new()), ask(phrase("Result At"), at.a1())],
            Asked::Forecast => vec![ask(phrase("Times"), String::new()), ask(phrase("Values"), String::new()), ask(phrase("How Many More"), "5".into())],
            Asked::Solver => vec![ask(phrase("Formula Cell"), at.a1()), ask(phrase("Should Be"), "max".into()), ask(phrase("By Changing Cells"), String::new()), ask(phrase("Such That"), String::new())],
            _ => return None,
        })
    }

    pub(super) fn answered_more(&mut self, what: &Asked, typed: &[String], cx: &mut Context<Self>) -> bool {
        let at = |i: usize| typed.get(i).map(String::as_str).unwrap_or("").trim();
        let n = |i: usize| crate::asking::number(at(i));
        let parts = |w: &str| w.split([',', '，', ';', '；']).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
        let (cmd, with) = match what {
            Asked::Note if at(0).is_empty() => return true,
            Asked::Note => ("review.newNote", json!({ "text": at(0) })),
            Asked::UsualWidth => {
                let Some(w) = n(0).filter(|w| *w > 0.) else { return true };
                ("home.defaultWidth", json!({ "width": super::fit::of_figures(w.min(255.) as f32) }))
            }
            Asked::Series => {
                let mut with = json!({"type": "linear", "step": n(0).unwrap_or(1.)});
                if let Some(stop) = n(1) {
                    with["stop"] = json!(stop);
                }
                ("edit.fillSeries", with)
            }
            Asked::Ends => {
                // What names a side itself is written as it is.
                let put = |w: &str| if w.is_empty() || ["&L", "&C", "&R"].iter().any(|s| w.starts_with(s)) { w.to_string() } else { format!("&C{w}") };
                ("pageLayout.headerFooter", json!({"header": put(at(0)), "footer": put(at(1))}))
            }
            Asked::Margins => {
                let (Some(l), Some(r), Some(top), Some(b)) = (n(0), n(1), n(2), n(3)) else { return true };
                ("pageLayout.margins", json!({"left": l / 2.54, "right": r / 2.54, "top": top / 2.54, "bottom": b / 2.54}))
            }
            Asked::Terms if at(1).is_empty() => return true,
            Asked::Terms => ("data.advancedFilter", json!({"range": at(0), "criteria": at(1)})),
            Asked::Gather if at(0).is_empty() => return true,
            Asked::Gather => ("data.consolidate", json!({"sources": parts(at(0)), "destination": at(1), "function": "sum", "topRow": true, "leftColumn": true})),
            Asked::Forecast => {
                let mut with = json!({"periods": n(2).unwrap_or(5.).max(1.) as u64});
                if !at(0).is_empty() && !at(1).is_empty() {
                    (with["timeline"], with["values"]) = (json!(at(0)), json!(at(1)));
                }
                ("data.forecastSheet", with)
            }
            Asked::Solver if at(2).is_empty() => return true,
            Asked::Solver => {
                let goal = match (at(1).to_lowercase().as_str(), n(1)) {
                    (_, Some(v)) => json!({"goal": "value", "value": v}),
                    ("min", _) => json!({"goal": "min"}),
                    _ => json!({"goal": "max"}),
                };
                let mut with = json!({"objective": at(0), "variables": at(2), "constraints": parts(at(3))});
                for key in ["goal", "value"] {
                    if !goal[key].is_null() {
                        with[key] = goal[key].clone();
                    }
                }
                if let Some(told) = self.run("data.solver", with, cx) {
                    if told["changed"] != true {
                        self.say(t("No values were found that fit."), cx);
                    }
                }
                return true;
            }
            _ => return false,
        };
        crate::ribbon::Ribbon::command(self, cmd, with, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::middle;

    #[test]
    fn a_header_is_asked_for_without_its_side() {
        assert_eq!((middle("&CUnits"), middle("&LUnits"), middle("Page &P")), ("Units".into(), "&LUnits".into(), "Page &P".into()));
    }
}
