//! The rest of a workbook's tools: the rows under the first of each page,
//! the pages asked for less (how it is printed, what is said about it),
//! and what a pivot report has of its own. Every command offered is in
//! `tools.rs`'s test of what the file holds.

use gridcraft_core::RangeRef;
use gridcraft_model::features::{Orientation, PivotTable, TotalsFn};
use gridcraft_model::style::VertAlign;
use gridcraft_model::{CfOperator, CfRule, Color, LegendPos, VAlign};
use serde_json::{json, Value};

use super::paint::rgb;
use super::tools::{Asked, CHARTS};
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Draw, Face as Drawn};
use crate::ribbon::{call, does, menu, row, row_on, set, named, Do, Hue, Set, Tool};

const PAPERS: [&str; 7] = ["Letter", "Legal", "Tabloid", "Executive", "A3", "A4", "A5"];

const PAIRS: [(&str, &str); 8] = [("Aptos Display", "Aptos Narrow"), ("Calibri Light", "Calibri"), ("Cambria", "Calibri"), ("Georgia", "Georgia"), ("Times New Roman", "Times New Roman"), ("Arial", "Arial"), ("Helvetica Neue", "Helvetica Neue"), ("Verdana", "Verdana")];

pub(super) const MONEY: [&str; 6] = ["$", "€", "£", "¥", "₩", "₹"];

/// How a report's figures are put together, by the engine's names.
const WAYS: [(&str, &str, &str); 11] = [
    ("sum", "icons/sum.svg", phrase("Sum")),
    ("count", "icons/hash.svg", phrase("Count")),
    ("average", "icons/math-avg.svg", phrase("Average")),
    ("max", "icons/math-max.svg", phrase("Max")),
    ("min", "icons/arrow-down.svg", phrase("Min")),
    ("product", "icons/x.svg", phrase("Product")),
    ("countNumbers", "icons/number-123.svg", phrase("Count Numbers")),
    ("stdDev", "icons/chart-bell-curve.svg", phrase("StdDev")),
    ("stdDevP", "icons/chart-bell-curve.svg", phrase("StdDevp")),
    ("var", "icons/chart-dots.svg", phrase("Var")),
    ("varP", "icons/chart-dots.svg", phrase("Varp")),
];

pub(super) const TOTALS: [(&str, TotalsFn, &str, &str); 7] = [
    ("none", TotalsFn::None, "icons/ban.svg", phrase("None")),
    ("sum", TotalsFn::Sum, "icons/sum.svg", phrase("Sum")),
    ("average", TotalsFn::Average, "icons/math-avg.svg", phrase("Average")),
    ("count", TotalsFn::Count, "icons/hash.svg", phrase("Count")),
    ("max", TotalsFn::Max, "icons/math-max.svg", phrase("Max")),
    ("min", TotalsFn::Min, "icons/arrow-down.svg", phrase("Min")),
    ("stdDev", TotalsFn::StdDev, "icons/chart-bell-curve.svg", phrase("Standard Deviation")),
];

/// A table of figures about the chosen cells.
pub(super) const STUDIES: [(&str, &str); 13] = [
    ("descriptive", phrase("Descriptive Statistics")),
    ("correlation", phrase("Correlation")),
    ("covariance", phrase("Covariance")),
    ("histogram", phrase("Histogram")),
    ("rankPercentile", phrase("Rank and Percentile")),
    ("anovaSingle", phrase("Anova: Single Factor")),
    ("exponentialSmoothing", phrase("Exponential Smoothing")),
    ("fTest", phrase("F-Test Two-Sample for Variances")),
    ("movingAverage", phrase("Moving Average")),
    ("regression", phrase("Regression")),
    ("tTestPaired", phrase("t-Test: Paired Two Sample for Means")),
    ("tTestEqual", phrase("t-Test: Two-Sample Assuming Equal Variances")),
    ("tTestUnequal", phrase("t-Test: Two-Sample Assuming Unequal Variances")),
];

pub(super) fn one(id: &'static str, icon: &'static str, words: &'static str) -> Entry {
    Entry::choice(id, icon, t(words))
}

pub(super) fn act(id: &'static str, icon: &'static str, words: &'static str, cmd: &'static str) -> Tool<SheetPane> {
    does(id, icon, words, cmd, json!({}))
}

/// What a paste can put in alone, and the engine's words for it.
pub(super) const PASTES: [(&str, &str, &str, &str); 7] = [
    ("paste-formulas", "icons/math-function.svg", phrase("Paste Formulas"), r#"{"what":"formulas"}"#),
    ("paste-figures", "icons/number-123.svg", phrase("Paste Values and Number Formats"), r#"{"what":"valuesAndNumberFormats"}"#),
    ("paste-looks", "icons/brush.svg", phrase("Paste Formatting"), r#"{"what":"formats"}"#),
    ("paste-bare", "icons/border-none.svg", phrase("Paste without Borders"), r#"{"what":"allExceptBorders"}"#),
    ("paste-widths", "icons/arrows-horizontal.svg", phrase("Paste Column Widths"), r#"{"what":"columnWidths"}"#),
    ("paste-turned", "icons/table-transpose.svg", phrase("Paste Rows as Columns"), r#"{"what":"all","transpose":true}"#),
    ("paste-links", "icons/link.svg", phrase("Paste Links to the Cells"), r#"{"what":"all","link":true}"#),
];

pub(super) const WHENS: [(&str, &str); 10] = [
    ("yesterday", phrase("Yesterday")),
    ("today", phrase("Today")),
    ("tomorrow", phrase("Tomorrow")),
    ("last7Days", phrase("Last 7 Days")),
    ("lastWeek", phrase("Last Week")),
    ("thisWeek", phrase("This Week")),
    ("nextWeek", phrase("Next Week")),
    ("lastMonth", phrase("Last Month")),
    ("thisMonth", phrase("This Month")),
    ("nextMonth", phrase("Next Month")),
];

/// The colors of a cell's bar, and the scales from the least to the most, as
/// Excel offers them.
pub(super) const BARS: [([u8; 3], &str); 6] = [([0x63, 0x8E, 0xC6], phrase("Blue")), ([0x63, 0xC3, 0x84], phrase("Green")), ([0xFF, 0x55, 0x5A], phrase("Red")), ([0xFF, 0xB6, 0x28], phrase("Orange")), ([0x00, 0x8A, 0xEF], phrase("Light Blue")), ([0xD6, 0x00, 0x7B], phrase("Purple"))];
pub(super) type Stop = ([u8; 3], &'static str);
const GREEN: Stop = ([0x63, 0xBE, 0x7B], phrase("Green"));
const YELLOW: Stop = ([0xFF, 0xEB, 0x84], phrase("Yellow"));
const RED: Stop = ([0xF8, 0x69, 0x6B], phrase("Red"));
const BLUE: Stop = ([0x5A, 0x8A, 0xC6], phrase("Blue"));
const WHITE: Stop = ([0xFC, 0xFC, 0xFF], phrase("White"));
pub(super) const SCALES: [&[Stop]; 12] = [&[RED, YELLOW, GREEN], &[GREEN, YELLOW, RED], &[RED, WHITE, GREEN], &[GREEN, WHITE, RED], &[RED, WHITE, BLUE], &[BLUE, WHITE, RED], &[RED, WHITE], &[WHITE, RED], &[WHITE, GREEN], &[GREEN, WHITE], &[YELLOW, GREEN], &[GREEN, YELLOW]];

pub(super) const MARKS: [(&str, &str); 19] = [
    ("3Arrows", phrase("Arrows")),
    ("4Arrows", phrase("Arrows")),
    ("5Arrows", phrase("Arrows")),
    ("3ArrowsGray", phrase("Arrows")),
    ("4ArrowsGray", phrase("Arrows")),
    ("5ArrowsGray", phrase("Arrows")),
    ("3TrafficLights1", phrase("Traffic Lights")),
    ("4TrafficLights", phrase("Traffic Lights")),
    ("4RedToBlack", phrase("Traffic Lights")),
    ("3Triangles", phrase("Triangles")),
    ("3Signs", phrase("Signs")),
    ("3Flags", phrase("Flags")),
    ("3Symbols", phrase("Symbols")),
    ("3Symbols2", phrase("Symbols")),
    ("3Stars", phrase("Stars")),
    ("4Rating", phrase("Ratings")),
    ("5Rating", phrase("Ratings")),
    ("5Quarters", phrase("Quarters")),
    ("5Boxes", phrase("Boxes")),
];

/// A color as the engine is given it.
pub(super) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// What a rule looks for, in words.
pub(super) fn rule_said(rule: &CfRule) -> String {
    let with = |words: &'static str, what: &str| format!("{} {what}", t(words));
    match rule {
        CfRule::CellIs { op, a, b, .. } => {
            let words = match op {
                CfOperator::Greater => phrase("Greater Than"),
                CfOperator::Less => phrase("Less Than"),
                CfOperator::GreaterOrEqual => phrase("Greater Than or Equal To"),
                CfOperator::LessOrEqual => phrase("Less Than or Equal To"),
                CfOperator::Equal => phrase("Equal To"),
                CfOperator::NotEqual => phrase("Not Equal To"),
                CfOperator::Between => phrase("Between"),
                CfOperator::NotBetween => phrase("Not Between"),
            };
            with(words, &b.as_ref().map_or_else(|| a.clone(), |b| format!("{a} – {b}")))
        }
        CfRule::Expression { formula, .. } => format!("={formula}"),
        CfRule::ContainsText { text, .. } => with(phrase("Contains"), text),
        CfRule::NotContainsText { text, .. } => with(phrase("Does Not Contain"), text),
        CfRule::BeginsWith { text, .. } => with(phrase("Begins With"), text),
        CfRule::EndsWith { text, .. } => with(phrase("Ends With"), text),
        CfRule::Blanks { .. } => t("Blanks").into(),
        CfRule::NoBlanks { .. } => t("Is Not Empty").into(),
        CfRule::Errors { .. } | CfRule::NoErrors { .. } => t("Errors").into(),
        CfRule::Duplicate { .. } => t("Duplicate Values").into(),
        CfRule::Unique { .. } => t("Unique Values").into(),
        CfRule::Top10 { bottom, percent, rank, .. } => format!("{} {rank}{}", if *bottom { t("Min") } else { t("Max") }, if *percent { "%" } else { "" }),
        CfRule::AboveAverage { below, .. } => if *below { t("Below Average") } else { t("Above Average") }.into(),
        CfRule::TimePeriod { period, .. } => WHENS.iter().find(|w| w.0 == period).map_or(t("Date"), |w| t(w.1)).into(),
        CfRule::ColorScale { .. } => t("Color Scale").into(),
        CfRule::DataBar { .. } => t("Data Bars").into(),
        CfRule::IconSet { set, .. } => MARKS.iter().find(|m| m.0 == set).map_or(t("Icons"), |m| t(m.1)).into(),
    }
}

/// The two ends of a page, as they are written: what is in the middle.
fn middle(all: &str) -> String {
    all.strip_prefix("&C").unwrap_or(all).to_string()
}

impl SheetPane {
    pub(super) fn home_more(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (st, s, ix) = (self.style_here(), b.sheet(), b.ix());
        let put = |cmd: &str, shift: &str, icon: &'static str, words: &'static str| row(cmd, json!({ "shift": shift }), icon, t(words));
        let find = |kind: &str, icon: &'static str, words: &'static str| row("edit.goToSpecial", json!({ "kind": kind }), icon, t(words));
        let turn = |angle: Value, words: &'static str, now: i16| row_on("home.orientation", json!({ "angle": angle }), "icons/text-orientation.svg", t(words), st.align.rotation == now);
        let mark = |cmd: &str, icon: &'static str, words: &'static str, on: bool| row_on(cmd, json!({}), icon, t(words), on);
        let of_sheet = |what: &str, icon: &'static str, words: &'static str| Entry::choice(format!("tab-{what}-{ix}"), icon, t(words));
        let several = b.wb().sheets.iter().filter(|s| s.visibility == gridcraft_model::Visibility::Visible).count() > 1;
        let shut = s.is_protected();
        let mut out = vec![
            put("home.deleteCells", "left", "icons/arrow-left.svg", phrase("Delete Cells, Shift Left")),
            put("home.deleteCells", "up", "icons/arrow-up.svg", phrase("Delete Cells, Shift Up")),
            Entry::Rule,
            one("rows-out", "icons/row-remove.svg", phrase("Delete Row")),
            one("cols-out", "icons/column-remove.svg", phrase("Delete Column")),
        ];
        let mut sheet = vec![of_sheet("rename", "icons/pencil-simple.svg", phrase("Rename Sheet…")), of_sheet("twice", "icons/copy-plus.svg", phrase("Duplicate Sheet"))];
        if several {
            sheet.push(of_sheet("hide", "icons/eye-off.svg", phrase("Hide Sheet")));
            out.extend([Entry::Rule, of_sheet("out", "icons/trash.svg", phrase("Delete Sheet"))]);
        }
        // What was copied here can go in a part at a time.
        let mut pastes = vec![one("paste", "icons/clipboard.svg", phrase("Paste"))];
        pastes.push(one("paste-plain", "icons/clipboard-text.svg", phrase("Paste Values")));
        if b.session.clipboard.as_ref().is_some_and(|c| !c.cut) {
            pastes.push(Entry::Rule);
            pastes.extend(PASTES.iter().map(|(id, icon, words, _)| one(id, icon, words)));
            pastes.extend([Entry::Rule, one("card:paste", "icons/settings-2.svg", phrase("Paste Special…"))]);
        }
        vec![
            set(Hue::Plain, vec![
                call("sheet-paste", "icons/clipboard.svg", phrase("Paste (⌘V)"), |this: &mut Self, w, cx| this.menu_act("paste", w, cx)).kinds("sheet-paste-kinds", phrase("Paste Options"), Do::Menu(pastes)),
                call("sheet-scissors", "icons/scissors.svg", phrase("Cut (⌘X)"), |this: &mut Self, w, cx| this.menu_act("cut", w, cx)),
                call("sheet-copy", "icons/copy.svg", phrase("Copy (⌘C)"), |this: &mut Self, w, cx| this.menu_act("copy", w, cx)),
                act("sheet-paint", "icons/brush.svg", phrase("Format Painter"), "edit.formatPainter").lit(b.session.format_painter.is_some()),
            ]),
            set(Hue::Text, vec![
                act("sheet-larger", "icons/text-increase.svg", phrase("Increase Font Size"), "home.increaseFontSize"),
                act("sheet-smaller", "icons/text-decrease.svg", phrase("Decrease Font Size"), "home.decreaseFontSize"),
                menu(
                    "sheet-effects",
                    "icons/text-effects.svg",
                    phrase("Text Effects"),
                    vec![
                        mark("home.strikethrough", "icons/strikethrough.svg", phrase("Strikethrough"), st.font.strike),
                        mark("home.superscript", "icons/superscript.svg", phrase("Superscript"), st.font.vert == VertAlign::Superscript),
                        mark("home.subscript", "icons/subscript.svg", phrase("Subscript"), st.font.vert == VertAlign::Subscript),
                    ],
                )
                .lit(st.font.strike || st.font.vert != VertAlign::Baseline),
            ]),
            set(Hue::Lay, vec![
                act("sheet-top", "icons/align-box-center-top.svg", phrase("Align Top"), "home.alignTop").lit(st.align.v == VAlign::Top),
                act("sheet-middle", "icons/align-box-center-middle.svg", phrase("Align Middle"), "home.alignMiddle").lit(st.align.v == VAlign::Center),
                act("sheet-bottom", "icons/align-box-center-bottom.svg", phrase("Align Bottom"), "home.alignBottom").lit(st.align.v == VAlign::Bottom),
                act("sheet-outdent", "icons/indent-decrease.svg", phrase("Decrease Indent"), "home.decreaseIndent"),
                act("sheet-indent", "icons/indent-increase.svg", phrase("Increase Indent"), "home.increaseIndent"),
                menu(
                    "sheet-turn",
                    "icons/text-orientation.svg",
                    phrase("Orientation|text"),
                    vec![
                        turn(json!(0), phrase("Horizontal"), 0),
                        turn(json!(45), phrase("Angle Counterclockwise"), 45),
                        turn(json!(-45), phrase("Angle Clockwise"), -45),
                        turn(json!(90), phrase("Rotate Text Up"), 90),
                        turn(json!(-90), phrase("Rotate Text Down"), -90),
                        turn(json!("vertical"), phrase("Vertical Text"), 255),
                    ],
                )
                .lit(st.align.rotation != 0),
            ]),
            set(Hue::Look, vec![
                menu("sheet-stands", "icons/color-swatch.svg", phrase("Conditional Formatting"), {
                    let mut rows = vec![
                        one("more:cells", "icons/highlight.svg", phrase("Highlight Cells Rules…")),
                        one("more:ends", "icons/arrows-vertical.svg", phrase("Top/Bottom Rules…")),
                        Entry::Rule,
                        one("more:bars", "icons/chart-bar-horizontal.svg", phrase("Data Bars…")),
                        one("more:scales", "icons/color-swatch.svg", phrase("Color Scales…")),
                        one("more:marks", "icons/flag.svg", phrase("Icon Sets…")),
                    ];
                    rows.extend([Entry::Rule, one("card:rule", "icons/plus.svg", phrase("New Rule…"))]);
                    if !s.cond_formats.is_empty() {
                        rows.extend([one("card:rules", "icons/list-details.svg", phrase("Manage Rules…")), one("more:rules", "icons/trash.svg", phrase("Delete Rule…")), row("home.clearRules", json!({}), "icons/eraser.svg", t("Clear Rules from Selected Cells")), row("home.clearRules", json!({"sheet": true}), "icons/eraser.svg", t("Clear Rules from Entire Sheet"))]);
                    }
                    rows
                }),
                call("sheet-as-table", "icons/insert-table.svg", phrase("Format as Table"), |this: &mut Self, w, cx| this.drop_tables("sheet-as-table", w, cx)).lit(self.table_here().is_some()),
                call("sheet-styles", "icons/palette.svg", phrase("Cell Styles"), Self::drop_styles),
            ]),
            set(Hue::Put, vec![
                menu(
                    "sheet-cells-in",
                    "icons/insert.svg",
                    phrase("Insert"),
                    vec![
                        put("home.insertCells", "right", "icons/arrow-right.svg", phrase("Insert Cells, Shift Right")),
                        put("home.insertCells", "down", "icons/arrow-down.svg", phrase("Insert Cells, Shift Down")),
                        Entry::Rule,
                        one("row-above", "icons/row-insert-top.svg", phrase("Insert Row Above")),
                        one("row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
                        one("col-left", "icons/column-insert-left.svg", phrase("Insert Column Left")),
                        one("col-right", "icons/column-insert-right.svg", phrase("Insert Column Right")),
                        Entry::Rule,
                        one("sheet-add", "icons/plus.svg", phrase("Insert Sheet")),
                    ],
                ),
                menu("sheet-cells-out", "icons/trash.svg", phrase("Delete"), out),
                menu("sheet-cells-how", "icons/cell-size.svg", phrase("Format|cells"), {
                    let mut rows = vec![
                        one("ask:row-size", "icons/arrows-vertical.svg", phrase("Row Height…")),
                        row("home.autofitRowHeight", json!({}), "icons/arrow-autofit-height.svg", t("AutoFit Row Height")),
                        one("ask:column-size", "icons/arrows-horizontal.svg", phrase("Column Width…")),
                        row("home.autofitColumnWidth", json!({}), "icons/arrow-autofit-width.svg", t("AutoFit Column Width")),
                        one("ask:width-all", "icons/columns-3.svg", phrase("Default Width…")),
                        Entry::Rule,
                        one("more:hide", "icons/eye-off.svg", phrase("Hide & Unhide…")),
                        Entry::Rule,
                    ];
                    rows.extend(sheet);
                    rows.extend([
                        one("tab-ink", "icons/tag.svg", phrase("Tab Color…")),
                        Entry::Rule,
                        Entry::Choice { id: if shut { "unprotect" } else { "card:protect" }.into(), icon: "icons/shield.svg", label: t("Protect Sheet").into(), picture: false, chosen: shut },
                        row_on("home.lockCell", json!({"on": !st.protection.locked}), "icons/lock.svg", t("Lock Cell"), st.protection.locked),
                    ]);
                    rows
                }),
            ]),
            set(Hue::Plain, vec![
                menu(
                    "sheet-pour",
                    "icons/arrow-bar-to-down.svg",
                    phrase("Fill|cells"),
                    vec![
                        row("edit.fillDown", json!({}), "icons/arrow-down.svg", t("Down")),
                        row("edit.fillRight", json!({}), "icons/arrow-right.svg", t("Right")),
                        row("edit.fillUp", json!({}), "icons/arrow-up.svg", t("Up")),
                        row("edit.fillLeft", json!({}), "icons/arrow-left.svg", t("Left")),
                        Entry::Rule,
                        one("ask:series", "icons/number-123.svg", phrase("Series…")),
                        row("edit.flashFill", json!({}), "icons/sparkles.svg", t("Flash Fill")),
                    ],
                ),
                menu(
                    "sheet-clear",
                    "icons/eraser.svg",
                    phrase("Clear"),
                    vec![
                        row("edit.clearAll", json!({}), "icons/eraser.svg", t("Clear All")),
                        row("edit.clearFormats", json!({}), "icons/text-clear.svg", t("Clear Formats")),
                        row("edit.clearContents", json!({}), "icons/typography.svg", t("Clear Contents")),
                        row("edit.clearComments", json!({}), "icons/message.svg", t("Clear Comments and Notes")),
                        row("edit.clearHyperlinks", json!({}), "icons/link.svg", t("Clear Hyperlinks")),
                    ],
                ),
                call("sheet-replace", "icons/replace.svg", phrase("Replace"), |this: &mut Self, w, cx| this.find_turn(true, w, cx)),
                menu(
                    "sheet-take",
                    "icons/select-all.svg",
                    phrase("Go To Special"),
                    vec![
                        find("currentRegion", "icons/insert-table.svg", phrase("Current Region")),
                        find("lastCell", "icons/arrow-bar-to-right.svg", phrase("Last Cell")),
                        Entry::Rule,
                        find("blanks", "icons/border-none.svg", phrase("Blanks")),
                        find("constants", "icons/typography.svg", phrase("Constants")),
                        find("formulas", "icons/calculator.svg", phrase("Formulas")),
                        find("numbers", "icons/number-123.svg", phrase("Numbers")),
                        find("errors", "icons/alert-triangle.svg", phrase("Errors")),
                        Entry::Rule,
                        find("comments", "icons/message.svg", phrase("Comments")),
                        find("conditionalFormats", "icons/color-swatch.svg", phrase("Conditional Formats")),
                        find("dataValidation", "icons/circle-check.svg", phrase("Data Validation")),
                        find("visible", "icons/eye.svg", phrase("Visible Cells Only")),
                    ],
                ),
            ]),
        ]
    }

    pub(super) fn page_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (s, p) = (b.sheet(), &b.sheet().print);
        let edge = |key: &str, at: [f32; 4], words: &'static str| row_on("pageLayout.margins", json!({ "preset": key }), "icons/box-margin.svg", t(words), at.iter().zip(&p.margins).all(|(a, b)| (a - b).abs() < 0.01));
        let across = p.orientation == Orientation::Landscape;
        let fits = |w: u32, h: u32, words: &'static str| row_on("pageLayout.scaleToFit", json!({"width": w, "height": h}), "icons/focus-2.svg", t(words), p.fit_to == Some((w as u16, h as u16)));
        let shown = |cmd: &str, on: bool, icon: &'static str, words: &'static str| row_on(cmd, json!({ "on": !on }), icon, t(words), on);
        let at = self.at_now();
        let broken = p.row_breaks.contains(&at.row) || p.col_breaks.contains(&at.col);
        let mut breaks = vec![row("pageLayout.breaks", json!({"insert": true}), "icons/page-break.svg", t("Insert Page Break"))];
        if broken {
            breaks.push(row("pageLayout.breaks", json!({"remove": true}), "icons/trash.svg", t("Remove Page Break")));
        }
        breaks.push(row("pageLayout.breaks", json!({"reset": true}), "icons/eraser.svg", t("Reset All Page Breaks")));
        vec![
            named(Hue::Lay, vec![
                menu(
                    "sheet-margins",
                    "icons/box-margin.svg",
                    phrase("Margins"),
                    vec![edge("normal", [0.7, 0.7, 0.75, 0.75], phrase("Normal|margins")), edge("wide", [1., 1., 1., 1.], phrase("Wide|margins")), edge("narrow", [0.25, 0.25, 0.75, 0.75], phrase("Narrow|margins")), Entry::Rule, one("ask:margins", "icons/dimensions.svg", phrase("Custom…"))],
                ),
                menu(
                    "sheet-paper-way",
                    if across { "icons/rectangle.svg" } else { "icons/rectangle-vertical.svg" },
                    phrase("Orientation"),
                    vec![
                        row_on("pageLayout.orientation", json!({"orientation": "portrait"}), "icons/rectangle-vertical.svg", t("Portrait"), !across),
                        row_on("pageLayout.orientation", json!({"orientation": "landscape"}), "icons/rectangle.svg", t("Landscape"), across),
                    ],
                ),
                menu("sheet-paper", "icons/dimensions.svg", phrase("Paper Size"), PAPERS.iter().map(|name| row_on("pageLayout.size", json!({ "paper": name }), "icons/file.svg", *name, p.paper.eq_ignore_ascii_case(name))).collect()),
                menu(
                    "sheet-print-area",
                    "icons/printer.svg",
                    phrase("Print Area"),
                    vec![row("pageLayout.printArea", json!({}), "icons/printer.svg", t("Set Print Area")), row("pageLayout.printArea", json!({"clear": true}), "icons/eraser.svg", t("Clear Print Area"))],
                )
                .lit(p.print_area.is_some()),
                menu("sheet-breaks", "icons/page-break.svg", phrase("Page Breaks"), breaks).lit(!p.row_breaks.is_empty() || !p.col_breaks.is_empty()).short(phrase("Breaks")),
                menu(
                    "sheet-repeat",
                    "icons/box-align-top.svg",
                    phrase("Print Titles"),
                    vec![
                        row_on("pageLayout.printTitles", json!({}), "icons/ban.svg", t("None"), p.title_rows.is_none() && p.title_cols.is_none()),
                        row_on("pageLayout.printTitles", json!({"rows": "1:1"}), "icons/box-align-top.svg", t("First Row"), p.title_rows == Some((0, 0)) && p.title_cols.is_none()),
                        row_on("pageLayout.printTitles", json!({"cols": "A:A"}), "icons/panel-left.svg", t("First Column"), p.title_cols == Some((0, 0)) && p.title_rows.is_none()),
                        row_on("pageLayout.printTitles", json!({"rows": "1:1", "cols": "A:A"}), "icons/insert-table.svg", t("First Row and Column"), p.title_cols == Some((0, 0)) && p.title_rows == Some((0, 0))),
                    ],
                )
                .lit(p.title_rows.is_some() || p.title_cols.is_some()),
                if gridcraft_xlsx::asides::background(s).is_some() { menu("sheet-ground", "icons/photo.svg", phrase("Background|sheet"), vec![one("ground", "icons/replace.svg", phrase("Change Picture…")), row("pageLayout.sheetBackground", json!({}), "icons/trash.svg", t("Delete Background"))]).lit(true) } else { menu("sheet-ground", "icons/photo.svg", phrase("Background|sheet"), vec![one("ground", "icons/photo.svg", phrase("Picture…"))]) },
            ]),
            named(Hue::Lay, vec![
                menu("sheet-print-fit", "icons/focus-2.svg", phrase("Scale to Fit"), {
                    let mut rows = vec![fits(1, 1, phrase("Fit Sheet on One Page")), fits(1, 0, phrase("Fit All Columns on One Page")), fits(0, 1, phrase("Fit All Rows on One Page")), Entry::Rule];
                    rows.extend([50u16, 75, 90, 100, 125, 150].map(|n| row_on("pageLayout.scaleToFit", json!({ "scale": n }), "icons/search.svg", format!("{n}%"), p.fit_to.is_none() && p.scale == n)));
                    rows
                }),
                menu(
                    "sheet-options",
                    "icons/settings-2.svg",
                    phrase("Sheet Options"),
                    vec![
                        shown("view.gridlines", s.show_gridlines, "icons/border-all.svg", phrase("View Gridlines")),
                        shown("pageLayout.printGridlines", p.gridlines, "icons/printer.svg", phrase("Print Gridlines")),
                        Entry::Rule,
                        shown("view.headings", s.show_headings, "icons/hash.svg", phrase("View Headings")),
                        shown("pageLayout.printHeadings", p.headings, "icons/printer.svg", phrase("Print Headings")),
                    ],
                ),
            ]),
            named(Hue::Look, vec![
                call("sheet-theme", "icons/palette.svg", phrase("Theme"), |this: &mut Self, w, cx| this.drop_themes("sheet-theme", w, cx)),
                call("sheet-theme-colors", "icons/color-swatch.svg", phrase("Theme Colors"), |this: &mut Self, w, cx| this.drop_themes("sheet-theme-colors", w, cx)),
                menu(
                    "sheet-theme-faces",
                    "icons/typography.svg",
                    phrase("Theme Fonts"),
                    PAIRS.iter().map(|(major, minor)| row_on("pageLayout.themeFonts", json!({"major": major, "minor": minor}), "icons/typography.svg", if major == minor { major.to_string() } else { format!("{major}, {minor}") }, b.wb().theme.major_font == *major && b.wb().theme.minor_font == *minor)).collect(),
                ),
            ]),
        ]
    }

    pub(super) fn review_page(&self) -> Vec<Set<Self>> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (s, noted) = (b.sheet(), self.noted_here());
        let (shut, held) = (s.is_protected(), b.wb().protected_structure);
        let done = s.comments.get(&self.at_now()).is_some_and(|c| c.resolved);
        let mut notes = Vec::new();
        if !noted {
            notes.push(one("ask:note", "icons/notes.svg", phrase("New Note…")));
        }
        notes.push(row("review.convertToComments", json!({}), "icons/message-plus.svg", t("Convert to Comments")));
        vec![
            set(Hue::Text, vec![
                call("sheet-note", "icons/message-plus.svg", phrase("Comment"), |this: &mut Self, w, cx| this.ask_for(if this.noted_here() { Asked::Reply } else { Asked::Comment }, "sheet-note", w, cx)).lit(noted).short(phrase("Comment")),
                act("sheet-note-back", "icons/arrow-up.svg", phrase("Previous Comment"), "review.previousComment").live(!s.comments.is_empty()),
                act("sheet-note-on", "icons/arrow-down.svg", phrase("Next Comment"), "review.nextComment").live(!s.comments.is_empty()),
                does("sheet-note-done", "icons/message-check.svg", phrase("Resolve"), "review.resolveComment", json!({"resolved": !done})).lit(done).live(noted).short(phrase("Resolve")),
                act("sheet-note-out", "icons/trash.svg", phrase("Delete Comment"), "review.deleteComment").short(phrase("Delete")).live(noted),
                menu("sheet-old-note", "icons/notes.svg", phrase("Notes|sheet"), notes).short(phrase("Notes|sheet")),
            ]),
            named(Hue::Plain, vec![
                call("sheet-lock", "icons/shield.svg", if shut { phrase("Unprotect Sheet") } else { phrase("Protect Sheet") }, |this: &mut Self, w, cx| this.protect_tool(false, "sheet-lock", w, cx)).lit(shut).kinds("sheet-lock-kinds", phrase("Allow Edit Ranges"), Do::Menu(vec![one("card:edit-ranges", "icons/lock-open.svg", phrase("Allow Edit Ranges"))])),
                call("sheet-lock-book", "icons/shield-lock.svg", if held { phrase("Unprotect Workbook") } else { phrase("Protect Workbook") }, |this: &mut Self, w, cx| this.protect_tool(true, "sheet-lock-book", w, cx)).lit(held).kinds("sheet-lock-book-kinds", phrase("Always Open Read-Only"), Do::Menu(vec![row_on("review.readOnly", json!({"on": !gridcraft_xlsx::asides::read_only(b.wb())}), "icons/lock.svg", t("Always Open Read-Only"), gridcraft_xlsx::asides::read_only(b.wb()))])),
            ]),
            named(Hue::Data, vec![
                call("sheet-figures", "icons/chart-histogram.svg", phrase("Workbook Statistics"), Self::drop_figures).short(phrase("Statistics")),
                call("sheet-thesaurus", crate::parts::thesaurus::REVIEW.0, crate::parts::thesaurus::REVIEW.1, Self::drop_thesaurus).live(self.has_thesaurus()),
                call("sheet-access", crate::parts::access::REVIEW.0, crate::parts::access::REVIEW.1, Self::turn_access),
                call("sheet-ink-hide", "icons/eye-off.svg", phrase("Hide Ink"), Self::turn_ink).lit(self.inks.hidden).live(self.inks.hidden || self.has_ink()).reads(),
                call("sheet-spelling", crate::parts::spell::REVIEW_SHORT.0, crate::parts::spell::REVIEW_SHORT.1, |this: &mut Self, w, cx| crate::parts::spell::Spells::spell_turn(this, w, cx)).short(phrase("Spelling")),
            ].into_iter().chain(crate::parts::translate::ready().then(|| call("sheet-translate", crate::parts::translate::REVIEW.0, crate::parts::translate::REVIEW.1, |this: &mut Self, w, cx| {
                    let under = this.anchors.borrow().get("sheet-translate").copied();
                    crate::parts::translate::Translates::turn_words(this, under, w, cx)
                }).reads())).collect()),
        ]
    }

    /// The sheet or the workbook kept from change, by a card, or let go: with its password where it has one.
    pub(super) fn protect_tool(&mut self, book: bool, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        use super::dialogs::Topic;
        let Some(b) = self.data.book() else { return };
        let (shut, asks) = if book { (b.wb().protected_structure, b.wb().structure_password.is_some()) } else { (b.sheet().is_protected(), b.sheet().protection.as_ref().is_some_and(|p| p.password.is_some() || p.legacy_password_hash.is_some())) };
        match (shut, asks) {
            (false, _) => self.open_form(Topic::of(if book { "protect-book" } else { "protect" }), under, window, cx),
            (true, true) => self.open_form(Topic::of(if book { "unlock-book" } else { "unlock" }), under, window, cx),
            _ if book => {
                self.run("review.protectWorkbook", json!({"on": false}), cx);
            }
            _ => {
                self.run("review.unprotectSheet", json!({}), cx);
            }
        }
    }

    // -- what a row of one of the menus has under it

    /// The rows or the drawings a row of a tool's menu opens in its place.
    /// Whether it was one of those.
    pub(super) fn more_of(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let rule = |with: Value, icon: &'static str, words: &'static str| row("home.conditionalFormat", json!({ "rule": with }), icon, t(words));
        let stood = |mut with: Value, icon: &'static str, words: &'static str| {
            with["preset"] = json!(super::tools::STANDS);
            rule(with, icon, words)
        };
        let ends = |bottom: bool, percent: bool, icon: &'static str, words: &'static str| stood(json!({"type": "top10", "rank": 10, "bottom": bottom, "percent": percent}), icon, words);
        let chart = self.object.and_then(|o| Some((o.id, self.chart_of(o)?)));
        let rows = match id {
            "cells" => vec![
                one("ask:greater", "icons/chevron-right.svg", phrase("Greater Than…")),
                one("ask:less", "icons/chevron-left.svg", phrase("Less Than…")),
                one("ask:between", "icons/arrows-horizontal.svg", phrase("Between…")),
                one("ask:equal", "icons/math-equal-greater.svg", phrase("Equal To…")),
                one("ask:contains", "icons/typography.svg", phrase("Text that Contains…")),
                one("ask:formula-true", "icons/math-function.svg", phrase("Use a Formula…")),
                one("more:when", "icons/calendar.svg", phrase("A Date Occurring…")),
                Entry::Rule,
                stood(json!({"type": "duplicate"}), "icons/copy.svg", phrase("Duplicate Values")),
                stood(json!({"type": "unique"}), "icons/square.svg", phrase("Unique Values")),
                stood(json!({"type": "blanks"}), "icons/border-none.svg", phrase("Blanks")),
                stood(json!({"type": "errors"}), "icons/alert-triangle.svg", phrase("Errors")),
            ],
            "when" => WHENS.iter().map(|(key, words)| stood(json!({"type": "timePeriod", "period": key}), "icons/calendar.svg", words)).collect(),
            "ends" => vec![
                ends(false, false, "icons/arrow-up.svg", phrase("Top 10 Items")),
                ends(false, true, "icons/percentage.svg", phrase("Top 10%")),
                ends(true, false, "icons/arrow-down.svg", phrase("Bottom 10 Items")),
                ends(true, true, "icons/percentage.svg", phrase("Bottom 10%")),
                Entry::Rule,
                stood(json!({"type": "aboveAverage"}), "icons/trending-up.svg", phrase("Above Average")),
                stood(json!({"type": "aboveAverage", "below": true}), "icons/trending-down.svg", phrase("Below Average")),
            ],
            "bars" | "scales" | "marks" => {
                self.drop_looks(what, id, window, cx);
                return true;
            }
            "rules" => self.data.book().map(|b| b.sheet().cond_formats.iter().enumerate().map(|(i, c)| row("home.manageRules", json!({ "delete": i }), "icons/trash.svg", format!("{}  {}", c.ranges.first().map(|r| r.a1()).unwrap_or_default(), rule_said(&c.rule)))).collect()).unwrap_or_default(),
            "hide" => vec![
                one("rows-hide", "icons/eye-off.svg", phrase("Hide Rows")),
                one("cols-hide", "icons/eye-off.svg", phrase("Hide Columns")),
                Entry::Rule,
                one("rows-show", "icons/eye.svg", phrase("Unhide Rows")),
                one("cols-show", "icons/eye.svg", phrase("Unhide Columns")),
            ],
            "levels" => {
                let level = |key: &'static str, n: u32| row("data.showLevels", json!({ key: n }), "icons/list-tree.svg", if key == "rows" { tf("Rows, Level {n}", &[("n", &n)]) } else { tf("Columns, Level {n}", &[("n", &n)]) });
                (1..=4).map(|n| level("rows", n)).chain(std::iter::once(Entry::Rule)).chain((1..=4).map(|n| level("cols", n))).collect()
            }
            "charts" => super::tools::chart_rows(super::tools::USUAL..super::tools::DEEP, "insert.chart", &json!({}), None).into_iter().chain([Entry::Rule, one("more:charts-deep", "icons/cube.svg", phrase("3-D…"))]).collect(),
            "charts-deep" => super::tools::chart_rows(super::tools::DEEP..CHARTS.len(), "insert.chart", &json!({}), None),
            _ => {
                let Some((id_of, c)) = chart else { return false };
                match id {
                    "kinds" => super::tools::chart_rows(super::tools::USUAL..super::tools::DEEP, "chart.changeType", &json!({ "chart": id_of }), Some(super::tools::kind_of(c))).into_iter().chain([Entry::Rule, one("more:kinds-deep", "icons/cube.svg", phrase("3-D…"))]).collect(),
                    "kinds-deep" => super::tools::chart_rows(super::tools::DEEP..CHARTS.len(), "chart.changeType", &json!({ "chart": id_of }), Some(super::tools::kind_of(c))),
                    "legend" => {
                        let at = |key: &str, at: LegendPos, icon: &'static str, words: &'static str| row_on("chart.set", json!({"chart": id_of, "legend": key}), icon, t(words), c.legend == at);
                        vec![
                            at("none", LegendPos::None, "icons/ban.svg", phrase("None")),
                            at("top", LegendPos::Top, "icons/layout-align-top.svg", phrase("Top")),
                            at("bottom", LegendPos::Bottom, "icons/layout-align-bottom.svg", phrase("Bottom")),
                            at("left", LegendPos::Left, "icons/layout-align-left.svg", phrase("Left")),
                            at("right", LegendPos::Right, "icons/layout-align-right.svg", phrase("Right")),
                        ]
                    }
                    "trend" => {
                        let line = |key: &str, words: &'static str| row("chart.addElement", json!({"chart": id_of, "element": "trendline", "type": key}), "icons/chart-line.svg", t(words));
                        let mut rows = vec![line("linear", phrase("Linear|trend")), line("exponential", phrase("Exponential")), line("movingAverage", phrase("Moving Average"))];
                        if c.series.iter().any(|s| !s.trendlines.is_empty()) {
                            rows.extend([Entry::Rule, row("chart.addElement", json!({"chart": id_of, "element": "trendline", "on": false}), "icons/trash.svg", t("Remove"))]);
                        }
                        rows
                    }
                    "series" => c.series.iter().enumerate().take(40).map(|(i, s)| Entry::choice(format!("series:{i}"), "icons/paint.svg", self.series_name(s, i))).collect(),
                    _ => return false,
                }
            }
        };
        self.show_rows(what, rows, cx);
        true
    }

    /// The bars, the colors and the marks a cell's figure can be shown by,
    /// each as it looks in the cells.
    fn drop_looks(&mut self, what: &'static str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = |rule: Value| SharedString::from(format!("home.conditionalFormat {}", json!({ "rule": rule })));
        let (cells, across, size_of) = match id {
            // Those that fade, then those of one color.
            "bars" => {
                let cells = [true, false]
                    .into_iter()
                    .flat_map(|fades| BARS.iter().map(move |b| (b, fades)))
                    .map(|((color, words), fades)| {
                        let full = super::paint::bar_ground(rgb(*color), fades);
                        let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                            let tall = f32::from(b.size.height) / 3.;
                            for (i, part) in [0.45, 0.95, 0.7].into_iter().enumerate() {
                                let at = Bounds::new(point(b.left(), b.top() + px(tall * i as f32 + 1.)), size(b.size.width * part, px(tall - 2.)));
                                window.paint_quad(fill(at, full).corner_radii(px(1.5)));
                            }
                        });
                        PickCell { key: key(json!({"type": "dataBar", "color": hex(*color), "gradient": fades})), words: format!("{}, {}", t(words), if fades { t("Gradient Fill") } else { t("Solid Fill") }).into(), face: Drawn::Draw(face) }
                    })
                    .collect();
                (cells, 6, (40., 34.))
            }
            "scales" => {
                let cells = SCALES
                    .iter()
                    .map(|all| {
                        let inks: Vec<Hsla> = all.iter().rev().map(|(c, _)| rgb(*c)).collect();
                        let words = all.iter().rev().map(|(_, w)| t(w)).collect::<Vec<_>>().join(" – ");
                        let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                            // The most at the top, as the cells of a sorted column.
                            let n = inks.len();
                            let tall = b.size.height / n as f32;
                            for (i, ink) in inks.iter().enumerate() {
                                let r = |on: bool| if on { px(3.) } else { px(0.) };
                                let round = Corners { top_left: r(i == 0), top_right: r(i == 0), bottom_left: r(i + 1 == n), bottom_right: r(i + 1 == n) };
                                window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + tall * i as f32), size(b.size.width, tall)), *ink).corner_radii(round));
                            }
                            // White ends somewhere.
                            window.paint_quad(outline(b, gpui::black().opacity(0.12), gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(px(3.)));
                        });
                        PickCell { key: key(json!({"type": "colorScale", "colors": all.iter().map(|(c, _)| hex(*c)).collect::<Vec<_>>()})), words: words.into(), face: Drawn::Draw(face) }
                    })
                    .collect();
                (cells, 6, (40., 34.))
            }
            _ => {
                let theme = cx.theme().clone();
                let cells = MARKS
                    .iter()
                    .map(|(set, words)| {
                        let theme = theme.clone();
                        let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                            let n = gridcraft_engine::cf::icon_count(set);
                            let step = 19.;
                            let from = f32::from(b.center().x) - (n as f32 * step - 6.) / 2.;
                            for i in 0..n {
                                let at = Bounds::new(point(px(from + (n - 1 - i) as f32 * step), b.center().y - px(6.5)), size(px(13.), px(13.)));
                                super::paint::paint_icon(set, i, at, &theme, window);
                            }
                        });
                        PickCell { key: key(json!({"type": "iconSet", "set": set})), words: t(words).into(), face: Drawn::Draw(face) }
                    })
                    .collect();
                (cells, 3, (112., 30.))
            }
        };
        self.drop(what, Card::Cells(Cells { cells, across, size: size_of, named: false, chosen: None, more: Vec::new() }), window, cx);
    }

    /// A part of what was copied here put in: the formulas alone, the looks
    /// alone, its rows as columns.
    pub(super) fn paste_as(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some((.., with)) = PASTES.iter().find(|p| p.0 == id) else { return false };
        // Something else has been copied since, which has no such parts.
        let ours = cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| t == self.copied_text);
        if !ours {
            self.say(t("What was copied is words alone."), cx);
            return true;
        }
        if self.run("edit.pasteSpecial", serde_json::from_str(with).unwrap_or_default(), cx).is_some() {
            self.take_selection();
            self.after(cx);
        }
        true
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
            // Those held against a field are chosen in the card.
            shown.extend(super::pivots::SHOWN.iter().filter(|(k, _)| !super::pivots::based(k).0).map(|(key, words)| row_on("pivot.valueSettings", json!({"index": i, "showAs": key}), "icons/percentage.svg", t(words), super::pivots::shown_key(v.show_as) == *key)));
            shown.push(Entry::choice(format!("card:pivot-value {i}"), "icons/settings-2.svg", t("More Options…")));
        }
        let field = self.pivot_field_here();
        let mut about = Vec::new();
        if let Some(f) = &field {
            let card = |kind: &str, icon: &'static str, words: &'static str| Entry::choice(format!("card:{kind} {f}"), icon, t(words));
            about.extend([
                Entry::Note(f.clone().into()),
                card("pivot-group", "icons/fold.svg", phrase("Group…")),
                row("pivot.group", json!({"field": f, "by": "none"}), "icons/ungroup.svg", t("Ungroup")),
                Entry::Rule,
                row("pivot.collapse", json!({"field": f, "collapse": false}), "icons/unfold.svg", t("Expand Entire Field")),
                row("pivot.collapse", json!({"field": f}), "icons/fold.svg", t("Collapse Entire Field")),
                Entry::Rule,
                card("pivot-label", "icons/filter.svg", phrase("Label Filters…")),
                card("pivot-figure", "icons/filter.svg", phrase("Value Filters…")),
                card("pivot-top", "icons/filter.svg", phrase("Top 10…")),
                Entry::Rule,
                row("pivot.showDetails", json!({}), "icons/list-details.svg", t("Show Details")),
            ]);
        }
        let pages: Vec<Entry> = p.filters.iter().filter(|f| !f.aside && !p.rows.iter().chain(&p.columns).any(|a| a.source_col.eq_ignore_ascii_case(&f.source_col))).map(|f| row("pivot.filterPages", json!({"field": f.source_col}), "icons/files.svg", tf("Show Report Filter Pages: {name}", &[("name", &f.source_col)]))).collect();
        about.extend(pages);
        let turn = |key: &str, on: bool, icon: &'static str, words: &'static str| {
            let mut with = json!({});
            with[key] = json!(!on);
            row_on("pivot.layout", with, icon, t(words), on)
        };
        vec![
            named(Hue::Put, vec![
                call("sheet-pivot-rows", "icons/layout-rows.svg", phrase("Rows"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-rows", "rows", cx)),
                call("sheet-pivot-cols", "icons/layout-columns.svg", phrase("Columns|pivot"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-cols", "columns", cx)),
                call("sheet-pivot-vals", "icons/sum.svg", phrase("Values"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-vals", "values", cx)),
                call("sheet-pivot-only", "icons/filter.svg", phrase("Filters"), |this: &mut Self, _, cx| this.drop_fields("sheet-pivot-only", "filters", cx)),
            ]),
            named(Hue::Data, vec![
                menu("sheet-pivot-how", "icons/calculator.svg", phrase("Summarize Values By"), figures).live(!p.values.is_empty()),
                menu("sheet-pivot-as", "icons/percentage.svg", phrase("Show Values As"), shown).live(!p.values.is_empty()),
                menu("sheet-pivot-sort", "icons/sort-ascending.svg", phrase("Sort"), order).live(!fields.is_empty()),
                call("sheet-pivot-calc", "icons/math-function.svg", phrase("Calculated Field…"), |this: &mut Self, w, cx| this.ask_for(Asked::PivotField, "sheet-pivot-calc", w, cx)),
                menu("sheet-pivot-field", "icons/adjustments-horizontal.svg", phrase("Active Field"), about).live(field.is_some()),
            ]),
            named(Hue::Plain, vec![
                act("sheet-pivot-fresh", "icons/refresh.svg", phrase("Refresh"), "pivot.refresh").kinds(
                    "sheet-pivot-fresh-kinds",
                    phrase("Data Source"),
                    Do::Menu(vec![row("pivot.refresh", json!({}), "icons/refresh.svg", t("Refresh")), row("data.refreshAll", json!({}), "icons/refresh-cw.svg", t("Refresh All")), Entry::Rule, one("ask:pivot-source", "icons/insert-table.svg", phrase("Change Data Source…"))]),
                ),
                menu(
                    "sheet-pivot-chart",
                    "icons/chart-pie.svg",
                    phrase("PivotChart"),
                    [("column", "icons/chart-bar.svg", phrase("Column")), ("bar", "icons/chart-bar-horizontal.svg", phrase("Bar")), ("line", "icons/chart-line.svg", phrase("Line")), ("pie", "icons/chart-pie.svg", phrase("Pie"))].into_iter().map(|(kind, icon, words)| row("insert.pivotChart", json!({ "type": kind }), icon, t(words))).collect(),
                )
                .short(phrase("Chart")),
                act("sheet-pivot-out", "icons/trash.svg", phrase("Delete"), "pivot.delete"),
                menu("sheet-pivot-slicers", "icons/view-list.svg", phrase("Slicer"), vec![one("card:slicers", "icons/view-list.svg", phrase("Insert Slicer…")), one("card:timelines", "icons/calendar.svg", phrase("Insert Timeline…"))]),
            ]),
            named(Hue::Look, vec![
                menu("sheet-pivot-part", "icons/box-align-bottom.svg", phrase("Subtotals"), vec![part("top", p.subtotals && p.subtotals_top, phrase("Show at Top of Group")), part("bottom", p.subtotals && !p.subtotals_top, phrase("Show at Bottom of Group")), part("none", !p.subtotals, phrase("Do Not Show Subtotals"))]),
                menu(
                    "sheet-pivot-grand",
                    "icons/sum.svg",
                    phrase("Grand Totals"),
                    vec![grand("on", true, true, phrase("On for Rows and Columns")), grand("rows", true, false, phrase("On for Rows Only")), grand("columns", false, true, phrase("On for Columns Only")), grand("off", false, false, phrase("Off for Rows and Columns"))],
                ),
                menu("sheet-pivot-look", "icons/list-tree.svg", phrase("Report Layout"), vec![look("compact", phrase("Compact Form"), layout == "compact"), look("outline", phrase("Outline Form"), layout == "outline"), look("tabular", phrase("Tabular Form"), layout == "tabular"), Entry::Rule, turn("repeatLabels", p.repeat_labels, "icons/repeat.svg", phrase("Repeat All Item Labels")), turn("blankRows", p.blank_rows, "icons/row-insert-bottom.svg", phrase("Insert Blank Line after Each Item")), Entry::Rule, one("card:pivot-options", "icons/settings-2.svg", phrase("PivotTable Options…"))]),
                call("sheet-pivot-style", "icons/palette.svg", phrase("PivotTable Styles"), Self::drop_pivot_styles).short(phrase("Style")),
            ]),
        ]
    }

    /// The looks of a report: its names' row over its rows, in each of the
    /// theme's colors, light, medium and dark.
    fn drop_pivot_styles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((theme, now)) = self.data.book().map(|b| b.wb().theme.clone()).zip(self.pivot_here().map(|p| p.style.clone())) else { return };
        let mut cells = Vec::new();
        for (family, words, first) in [("Light", phrase("Light"), 15), ("Medium", phrase("Medium"), 1), ("Dark", phrase("Dark"), 1)] {
            for i in 0..7u8 {
                let tone = |tint: i16| Color::Theme(if i == 0 { 1 } else { 3 + i }, tint).resolve(&theme).map(rgb).unwrap_or(gpui::black());
                let (head, line) = match family {
                    "Dark" => (Color::Theme(1, 0).resolve(&theme).map(rgb).unwrap_or(gpui::black()), tone(0)),
                    "Medium" => (tone(0), tone(0)),
                    _ => (tone(800), tone(400)),
                };
                let ink = if family == "Light" { gpui::black().opacity(0.55) } else { gpui::white() };
                let face: Draw = Rc::new(move |b: Bounds<Pixels>, _: Hsla, window: &mut Window| {
                    let b = b.dilate(px(-4.));
                    let tall = b.size.height / 5.;
                    window.paint_quad(fill(b, gpui::white()).corner_radii(px(2.)));
                    window.paint_quad(fill(Bounds::new(b.origin, size(b.size.width, tall)), head).corner_radii(Corners { top_left: px(2.), top_right: px(2.), bottom_left: px(0.), bottom_right: px(0.) }));
                    window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + tall * 4.), size(b.size.width, px(1.))), line));
                    for r in 0..5 {
                        for c in 0..3 {
                            let w = b.size.width / 3.;
                            let ink = if r == 0 { ink } else { gpui::black().opacity(0.45) };
                            window.paint_quad(fill(Bounds::new(point(b.left() + w * c as f32 + w * 0.2, b.top() + tall * (r as f32 + 0.5) - px(0.5)), size(w * 0.6, px(1.))), ink));
                        }
                    }
                });
                let n = first + i;
                cells.push(PickCell { key: format!("PivotStyle{family}{n}").into(), words: format!("{} {n}", t(words)).into(), face: Drawn::Draw(face) });
            }
        }
        self.drop("sheet-pivot-style", Card::Cells(Cells { cells, across: 7, size: (52., 38.), named: false, chosen: Some(now.into()), more: Vec::new() }), window, cx);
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

    fn drop_figures(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let of = |sheets: &[Arc<gridcraft_model::Sheet>]| {
            let sum = |f: &dyn Fn(&gridcraft_model::Sheet) -> usize| sheets.iter().map(|s| f(s)).sum::<usize>();
            [
                (t("Cells with Data"), sum(&|s| s.cells.iter().filter(|(_, c)| !c.value.is_empty()).count())),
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
    pub(super) fn zoom_here(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn series_name(&self, s: &gridcraft_model::Series, i: usize) -> String {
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
            // A look for the cells' figures: the command it is.
            "sheet-stands" => {
                if let Some((cmd, with)) = crate::ribbon::command(key) {
                    self.run(cmd, with, cx);
                }
            }
            "sheet-slicer-look" => {
                let id = self.object.map(|o| o.id);
                self.run("slicer.set", json!({"slicer": id, "style": key}), cx);
            }
            "sheet-pivot-style" => {
                self.run("pivot.style", json!({ "style": key }), cx);
            }
            "sheet-theme-colors" => {
                self.run("pageLayout.themeColors", json!({ "name": key }), cx);
            }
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
            Asked::PivotSource => vec![ask(phrase("Cells"), self.pivot_here().map(|p| p.source.clone()).unwrap_or_default())],
            Asked::PivotField => vec![ask(phrase("Name"), String::new()), ask(phrase("Formula"), "=".into())],
            Asked::Series => vec![ask(phrase("Step"), "1".into()), ask(phrase("Stop At"), String::new())],
            Asked::Ends => vec![ask(phrase("Header"), middle(&s.print.header)), ask(phrase("Footer"), middle(&s.print.footer))],
            Asked::Margins => [phrase("Left"), phrase("Right"), phrase("Top"), phrase("Bottom")].into_iter().zip(s.print.margins).map(|(w, v)| ask(w, super::strip::neat(v as f64 * 2.54))).collect(),
            Asked::Terms => vec![ask(phrase("Cells"), region()), ask(phrase("Criteria Range"), String::new())],
            Asked::Forecast => vec![ask(phrase("Timeline Range"), String::new()), ask(phrase("Values Range"), String::new()), ask(phrase("Periods to Forecast"), "5".into())],
            _ => return None,
        })
    }

    pub(super) fn answered_more(&mut self, what: &Asked, typed: &[String], cx: &mut Context<Self>) -> bool {
        let at = |i: usize| typed.get(i).map(String::as_str).unwrap_or("").trim();
        let n = |i: usize| crate::asking::number(at(i));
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
            Asked::PivotSource if at(0).is_empty() => return true,
            Asked::PivotSource => ("pivot.changeSource", json!({ "source": at(0) })),
            Asked::PivotField if at(0).is_empty() || at(1).trim_start_matches('=').is_empty() => return true,
            Asked::PivotField => ("pivot.calculatedField", json!({"name": at(0), "formula": at(1)})),
            Asked::Terms if at(1).is_empty() => return true,
            Asked::Terms => ("data.advancedFilter", json!({"range": at(0), "criteria": at(1)})),
            Asked::Forecast => {
                let mut with = json!({"periods": n(2).unwrap_or(5.).max(1.) as u64});
                if !at(0).is_empty() && !at(1).is_empty() {
                    (with["timeline"], with["values"]) = (json!(at(0)), json!(at(1)));
                }
                ("data.forecastSheet", with)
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
