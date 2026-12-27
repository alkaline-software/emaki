//! The cards of a workbook's formulas and figures: scenarios, what-if tables, what is watched, a formula worked out a step at a time, the rules that color cells, a filter's own terms, and the studies of figures.

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_model::style::{BorderLine, BorderStyle, Borders, Fill, Underline};
use gridcraft_model::{CfRule, CfValueKind, Color, CondFormat, FilterCriterion, Style};
use serde_json::json;

use super::data::a1;
use super::dialogs::{done, figure, is, op_key, parts, said, unwritten, writes, written_in, Then, Topic, OPS, RULE, SUMS};
use super::form::{field, flag, key_of, line, pick, switch, Dot, Held, Line, Part, Plan, WRITING};
use super::*;
use crate::i18n::phrase;

/// The looks a rule may give, by the engine's names.
const LOOKS: [(&str, &str); 7] = [
    ("lightRedFillDarkRedText", phrase("Light Red Fill with Dark Red Text")),
    ("yellowFill", phrase("Yellow Fill with Dark Yellow Text")),
    ("greenFill", phrase("Green Fill with Dark Green Text")),
    ("lightRedFill", phrase("Light Red Fill")),
    ("redText", phrase("Red Text")),
    ("redBorder", phrase("Red Border")),
    ("own", phrase("Custom Format…")),
];

const INKS: [u32; 16] = [0xFFFFFF, 0x000000, 0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060, 0x7030A0, 0xFFC7CE, 0xFFEB9C, 0xC6EFCE, 0x638EC6];

fn ink(c: &Color, theme: &gridcraft_model::Theme) -> String {
    c.resolve(theme).map_or("none".into(), |[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"))
}

fn of_ink(key: &str) -> Color {
    Color::from_hex(&format!("#{key}")).unwrap_or_default()
}

/// The colors to choose from, with the one there is.
fn dots(key: &'static str, now: &str, none: bool) -> Part {
    let mut all: Vec<(SharedString, Dot)> = if none { vec![("none".into(), Dot::Color(None))] } else { vec![] };
    let known = INKS.iter().any(|c| format!("{c:06X}") == now);
    if let Some(c) = u32::from_str_radix(now, 16).ok().filter(|_| !known && now.len() == 6) {
        all.push((now.to_string().into(), Dot::Color(Some(gpui::rgb(c).into()))));
    }
    all.extend(INKS.iter().map(|c| (SharedString::from(format!("{c:06X}")), Dot::Color(Some(gpui::rgb(*c).into())))));
    all.truncate(13);
    Part::Dots { key, all }
}

fn preset(name: &str) -> Style {
    let mut s = Style::default();
    let hex = |c: &str| Color::from_hex(c).unwrap_or_default();
    match name {
        "redText" => s.font.color = hex("#9C0006"),
        "yellowFill" => (s.fill, s.font.color) = (Fill::solid(hex("#FFEB9C")), hex("#9C5700")),
        "greenFill" => (s.fill, s.font.color) = (Fill::solid(hex("#C6EFCE")), hex("#006100")),
        "lightRedFill" => s.fill = Fill::solid(hex("#FFC7CE")),
        "redBorder" => {
            let l = BorderLine { style: BorderStyle::Thin, color: hex("#C00000") };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        _ => (s.fill, s.font.color) = (Fill::solid(hex("#FFC7CE")), hex("#9C0006")),
    }
    s
}

const KINDS: [(&str, &str); 16] = [
    ("value", phrase("Cell Value")),
    ("contains", phrase("Text that Contains")),
    ("lacks", phrase("Text that Does Not Contain")),
    ("begins", phrase("Text that Begins With")),
    ("ends", phrase("Text that Ends With")),
    ("when", phrase("Dates Occurring")),
    ("blank", phrase("Blanks")),
    ("filled", phrase("No Blanks")),
    ("wrong", phrase("Errors")),
    ("right", phrase("No Errors")),
    ("top", phrase("Top or Bottom Ranked Values")),
    ("mean", phrase("Above or Below Average")),
    ("twice", phrase("Duplicate Values")),
    ("once", phrase("Unique Values")),
    ("formula", phrase("Use a Formula")),
    ("bar", phrase("Data Bar")),
];

const MOST: [(&str, &str); 7] = [
    ("auto", phrase("Automatic")),
    ("min", phrase("Lowest Value")),
    ("max", phrase("Highest Value")),
    ("number", phrase("Number")),
    ("percent", phrase("Percent")),
    ("percentile", phrase("Percentile")),
    ("formula", phrase("Formula")),
];

fn worth(v: &CfValueKind) -> (&'static str, String) {
    match v {
        CfValueKind::Min => ("min", String::new()),
        CfValueKind::Max => ("max", String::new()),
        CfValueKind::Number(n) => ("number", n.to_string()),
        CfValueKind::Percent(n) => ("percent", n.to_string()),
        CfValueKind::Percentile(n) => ("percentile", n.to_string()),
        CfValueKind::Formula(f) => ("formula", format!("={}", f.trim_start_matches('='))),
    }
}

fn of_worth(kind: &str, v: &str, or: CfValueKind) -> CfValueKind {
    let n = crate::asking::number(v).unwrap_or(0.);
    match kind {
        "min" => CfValueKind::Min,
        "max" => CfValueKind::Max,
        "number" => CfValueKind::Number(n),
        "percent" => CfValueKind::Percent(n),
        "percentile" => CfValueKind::Percentile(n),
        "formula" => CfValueKind::Formula(v.trim_start_matches('=').to_string()),
        _ => or,
    }
}

/// A value as a rule's formula: words in quotes.
fn quoted(v: &str) -> String {
    if gridcraft_core::parse::parse_number_text(v).is_some() || v.starts_with('=') { v.trim_start_matches('=').to_string() } else { format!("\"{}\"", v.replace('"', "\"\"")) }
}

fn unquoted(f: &str) -> String {
    if let Some(w) = f.strip_prefix('"').and_then(|w| w.strip_suffix('"')) {
        return w.replace("\"\"", "\"");
    }
    if f.is_empty() || f.parse::<f64>().is_ok() { f.to_string() } else { format!("={f}") }
}

fn style_in(r: &CfRule) -> Option<&Style> {
    match r {
        CfRule::CellIs { style, .. } | CfRule::Expression { style, .. } | CfRule::ContainsText { style, .. } | CfRule::NotContainsText { style, .. } | CfRule::BeginsWith { style, .. } | CfRule::EndsWith { style, .. } => Some(style),
        CfRule::Blanks { style } | CfRule::NoBlanks { style } | CfRule::Errors { style } | CfRule::NoErrors { style } | CfRule::Duplicate { style } | CfRule::Unique { style } => Some(style),
        CfRule::Top10 { style, .. } | CfRule::AboveAverage { style, .. } | CfRule::TimePeriod { style, .. } => Some(style),
        _ => None,
    }
}

/// A study's own lines: each its key for the engine, its words and what it begins as, `?` before one that is on or off.
type Asks = &'static [(&'static str, &'static str, &'static str)];
const STUDY: [(&str, Asks); 13] = [
    ("anovaSingle", &[("range", phrase("Input Range"), "*"), ("alpha", phrase("Alpha"), "0.05")]),
    ("correlation", &[("range", phrase("Input Range"), "*")]),
    ("covariance", &[("range", phrase("Input Range"), "*")]),
    ("descriptive", &[("range", phrase("Input Range"), "*"), ("?summary", phrase("Summary statistics"), "1"), ("confidence", phrase("Confidence Level for Mean"), "95"), ("kthLargest", phrase("Kth Largest"), ""), ("kthSmallest", phrase("Kth Smallest"), "")]),
    ("exponentialSmoothing", &[("range", phrase("Input Range"), "*"), ("damping", phrase("Damping Factor"), "0.3"), ("?standardErrors", phrase("Standard Errors"), "")]),
    ("fTest", &[("range1", phrase("Variable 1 Range"), "*0"), ("range2", phrase("Variable 2 Range"), "*1"), ("alpha", phrase("Alpha"), "0.05")]),
    ("histogram", &[("range", phrase("Input Range"), "*"), ("bins", phrase("Bin Range"), ""), ("?pareto", phrase("Pareto (sorted histogram)"), ""), ("?cumulative", phrase("Cumulative Percentage"), "")]),
    ("movingAverage", &[("range", phrase("Input Range"), "*"), ("interval", phrase("Interval"), "3"), ("?standardErrors", phrase("Standard Errors"), "")]),
    ("rankPercentile", &[("range", phrase("Input Range"), "*")]),
    ("regression", &[("inputY", phrase("Input Y Range"), "*0"), ("inputX", phrase("Input X Range"), "*1"), ("?constantZero", phrase("Constant is Zero"), ""), ("confidence", phrase("Confidence Level"), "95"), ("?residuals", phrase("Residuals"), ""), ("?standardizedResiduals", phrase("Standardized Residuals"), ""), ("?normalProbability", phrase("Normal Probability Plots"), "")]),
    ("tTestPaired", &[("range1", phrase("Variable 1 Range"), "*0"), ("range2", phrase("Variable 2 Range"), "*1"), ("hypothesizedDifference", phrase("Hypothesized Mean Difference"), "0"), ("alpha", phrase("Alpha"), "0.05")]),
    ("tTestEqual", &[("range1", phrase("Variable 1 Range"), "*0"), ("range2", phrase("Variable 2 Range"), "*1"), ("hypothesizedDifference", phrase("Hypothesized Mean Difference"), "0"), ("alpha", phrase("Alpha"), "0.05")]),
    ("tTestUnequal", &[("range1", phrase("Variable 1 Range"), "*0"), ("range2", phrase("Variable 2 Range"), "*1"), ("hypothesizedDifference", phrase("Hypothesized Mean Difference"), "0"), ("alpha", phrase("Alpha"), "0.05")]),
];

impl SheetPane {
    pub(super) fn plan_more(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        let b = self.data.book()?;
        let (s, at) = (b.sheet(), self.at_now());
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        let block = self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last());
        Some(match topic.kind {
            "scenarios" => {
                let mut lines: Vec<Line> = vec![];
                let writing = or(WRITING, String::new());
                let mut had = vec![(WRITING, writing.clone())];
                for (i, x) in s.scenarios.iter().enumerate() {
                    let k = key_of(format!("scene {i}"));
                    if writing == i.to_string() {
                        had.push((k, or(k, x.name.clone())));
                    }
                    lines.push(line(
                        x.name.clone(),
                        vec![
                            Part::Said(x.cells.iter().map(|(c, v)| format!("{} = {v}", c.a1())).collect::<Vec<_>>().join(", ").into()),
                            Part::Button { act: key_of(format!("show {i}")), icon: "icons/eye.svg", words: phrase("Show"), live: true },
                            Part::Button { act: key_of(format!("edit {i}")), icon: "icons/pencil-simple.svg", words: phrase("Edit…"), live: true },
                            Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete"), live: true },
                        ],
                    ).written(key_of(format!("write {i}")), k, ""));
                }
                let mut plan = Plan::new(phrase("Close"), had, lines).wide(460., 130.);
                if !s.scenarios.is_empty() {
                    plan = plan.foot("sum", "icons/insert-table.svg", phrase("Summary…"));
                }
                plan.foot("new", "icons/plus.svg", phrase("Add…"))
            }
            "scenario" => {
                let had = (!topic.words.is_empty()).then(|| s.scenarios.get(topic.at)).flatten();
                let cells = or("cells", had.map_or_else(|| a1(block), |x| x.cells.iter().map(|(c, _)| c.a1()).collect::<Vec<_>>().join(", ")));
                let mut h: Vec<(&'static str, String)> = vec![("name", or("name", had.map(|x| x.name.clone()).unwrap_or_default())), ("cells", cells.clone()), ("note", or("note", had.map(|x| x.comment.clone()).unwrap_or_default()))];
                let mut lines = vec![line(t("Scenario Name"), vec![field("name")]), line(t("Changing Cells"), vec![field("cells"), Part::Button { act: "cells", icon: "icons/refresh.svg", words: phrase("Refresh"), live: true }]), line(t("Comment"), vec![field("note")]), RULE()];
                let list: Vec<CellRef> = parts(&cells).iter().filter_map(|w| RangeRef::parse(w)).flat_map(|r| r.iter().take(33).collect::<Vec<_>>()).take(32).collect();
                for c in list {
                    let k = key_of(format!("in {}", c.a1()));
                    let now = had.and_then(|x| x.cells.iter().find(|y| y.0 == c)).map_or_else(|| self.data.holds(c.row, c.col), |y| y.1.clone());
                    h.push((k, or(k, now)));
                    lines.push(line(c.a1(), vec![field(k)]));
                }
                Plan::new(phrase("Done"), h, lines).wide(380., 130.)
            }
            "scenario-sum" => Plan::new(phrase("Done"), vec![("cells", or("cells", String::new()))], vec![line(t("Result Cells"), vec![field("cells")])]).wide(320., 110.),
            "what-if" => Plan::new(
                phrase("Done"),
                vec![("range", or("range", a1(block))), ("row", or("row", String::new())), ("col", or("col", String::new()))],
                vec![line(t("Cells"), vec![field("range")]), line(t("Row Input Cell"), vec![field("row")]), line(t("Column Input Cell"), vec![field("col")])],
            )
            .wide(320., 140.),
            "watch" => {
                let lines = self
                    .watched
                    .iter()
                    .enumerate()
                    .map(|(i, (sheet, c))| {
                        let sh = b.wb().sheets.iter().find(|x| x.name == *sheet);
                        let value = sh.map(|x| gridcraft_engine::display::cell_text(b.wb(), x, *c)).unwrap_or_default();
                        let how = sh.and_then(|x| x.cell(*c)).and_then(|x| x.formula.as_ref()).map(|f| format!("={}", f.text)).unwrap_or_default();
                        line(
                            format!("{sheet}!{}", c.a1()),
                            vec![
                                Part::Said(value.into()),
                                Part::Said(how.into()),
                                Part::Button { act: key_of(format!("go {i}")), icon: "icons/arrow-right.svg", words: phrase("Go To"), live: true },
                                Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete Watch"), live: true },
                            ],
                        )
                    })
                    .collect();
                Plan::new(phrase("Close"), vec![], lines).foot("add", "icons/plus.svg", phrase("Add Watch")).wide(480., 130.)
            }
            "steps" => {
                if held.is_none() {
                    *self.working.borrow_mut() = super::steps::Working::new(b, at, &self.data.holds(at.row, at.col));
                }
                let working = self.working.borrow();
                let w = working.as_ref()?;
                let mut lines: Vec<_> = w.shown(b).into_iter().enumerate().map(|(i, (name, shown))| line(name, vec![Part::Worked { nth: i, shown }])).collect();
                // Its room is there whether or not there is something to say.
                lines.push(line("", vec![Part::Said(w.said(b).map(t).unwrap_or_default().into())]));
                let (over, inside) = (w.steps.over(), w.steps.can_step_out());
                let mut plan = Plan::new(if over && !inside { phrase("Restart") } else { phrase("Evaluate") }, vec![], lines);
                if let Some(first) = plan.feet.first_mut() {
                    (first.live, first.or) = (!over || !inside, Some(if over && !inside { phrase("Evaluate") } else { phrase("Restart") }));
                }
                plan.foot("close", "icons/x.svg", phrase("Close")).foot_if("in", "icons/log-in.svg", phrase("Step In"), w.steps.can_step_in(b.wb())).foot_if("out", "icons/logout.svg", phrase("Step Out"), inside).wide(600., 60.)
            }
            "wrong" => {
                let all = super::steps::wrongs(b);
                let Some((sheet, c, why)) = all.get(topic.at.min(all.len().saturating_sub(1))).cloned() else {
                    return Some(Plan::new(phrase("Close"), vec![], vec![line("", vec![Part::Said(t("There are no errors.").into())])]).wide(300., 100.));
                };
                let sh = b.wb().sheet(sheet)?;
                let holds = sh.cell(c).and_then(|x| x.formula.as_ref()).map_or_else(|| sh.value(c).display(), |f| format!("={}", f.text));
                Plan::new(phrase("Close"), vec![], vec![line(format!("{}!{}", sh.name, c.a1()), vec![Part::Said(holds.into())]), line("", vec![Part::Said(t(why).into())])])
                    .foot("steps", "icons/list-numbers.svg", phrase("Show Calculation Steps"))
                    .foot("back", "icons/arrow-up.svg", phrase("Previous"))
                    .foot("next", "icons/arrow-down.svg", phrase("Next"))
                    .wide(500., 130.)
            }
            "calc" => {
                let c = &b.wb().calc;
                Plan::new(
                    phrase("Done"),
                    vec![("again", or("again", flag(c.iterative))), ("times", or("times", c.max_iterations.to_string())), ("least", or("least", super::strip::neat(c.max_change)))],
                    vec![line(t("Enable Iterative Calculation"), vec![switch("again")]), line(t("Maximum Iterations"), vec![field("times")]), line(t("Maximum Change"), vec![field("least")])],
                )
                .wide(320., 160.)
            }
            "outline" => Plan::new(
                phrase("Done"),
                vec![("below", or("below", flag(s.summary_below))), ("right", or("right", flag(s.summary_right)))],
                vec![line(t("Summary rows below detail"), vec![switch("below")]), line(t("Summary columns to right of detail"), vec![switch("right")])],
            )
            .foot("auto", "icons/sparkles.svg", phrase("Auto Outline"))
            .wide(360., 220.),
            "gather" => Plan::new(
                phrase("Consolidate"),
                vec![("how", or("how", "sum".into())), ("of", or("of", String::new())), ("to", or("to", at.a1())), ("top", or("top", "1".into())), ("left", or("left", "1".into()))],
                vec![
                    line(t("Function"), vec![pick("how", &SUMS)]),
                    line(t("All References"), vec![field("of")]),
                    line(t("Destination"), vec![field("to")]),
                    line(t("Use Labels in Top Row"), vec![switch("top")]),
                    line(t("Use Labels in Left Column"), vec![switch("left")]),
                ],
            )
            .wide(400., 140.),
            "solver" => Plan::new(
                phrase("Solve"),
                vec![
                    ("goal", or("goal", at.a1())),
                    ("to", or("to", "max".into())),
                    ("value", or("value", "0".into())),
                    ("by", or("by", String::new())),
                    ("with", or("with", String::new())),
                    ("zero", or("zero", "1".into())),
                    ("way", or("way", "grg".into())),
                ],
                vec![
                    line(t("Set Objective"), vec![field("goal")]),
                    line(t("To|solver"), if or("to", "max".into()) == "value" { vec![pick("to", &GOALS), field("value")] } else { vec![pick("to", &GOALS)] }),
                    line(t("By Changing Variable Cells"), vec![field("by")]),
                    line(t("Subject to the Constraints"), vec![field("with")]),
                    line(t("Make Unconstrained Variables Non-Negative"), vec![switch("zero")]),
                    line(t("Solving Method"), vec![pick("way", &[("grg", phrase("GRG Nonlinear")), ("simplex", phrase("Simplex LP"))])]),
                ],
            )
            .wide(480., 190.),
            "study" => {
                let asks = STUDY.iter().find(|s| s.0 == topic.words)?.1;
                let g = block;
                let mut h = vec![("labels", or("labels", String::new())), ("out", or("out", String::new()))];
                let mut lines = vec![];
                for (key, words, first) in asks {
                    let (turn, key) = (key.starts_with('?'), key.trim_start_matches('?'));
                    let first = match *first {
                        "*" => a1(g),
                        "*0" => a1(Rg { c1: g.c0, ..g }),
                        "*1" => a1(Rg { c0: (g.c0 + 1).min(g.c1), ..g }),
                        w => w.to_string(),
                    };
                    let key = key_of(key.to_string());
                    h.push((key, or(key, first)));
                    lines.push(line(t(words), vec![if turn { switch(key) } else { field(key) }]));
                }
                lines.extend([line(t("Labels in first row"), vec![switch("labels")]), line(t("Output Range"), vec![field("out")])]);
                Plan::new(phrase("Done"), h, lines).wide(400., 190.)
            }
            "top" | "terms-two" => {
                let col = topic.at as u32;
                let now = self.filter_at(col);
                if topic.kind == "top" {
                    let (bottom, percent, n) = match now {
                        Some(FilterCriterion::Top10 { bottom, percent, count }) => (bottom, percent, count),
                        _ => (false, false, 10),
                    };
                    return Some(
                        Plan::new(
                            phrase("Done"),
                            vec![("end", or("end", if bottom { "bottom" } else { "top" }.into())), ("n", or("n", n.to_string())), ("how", or("how", if percent { "percent" } else { "items" }.into()))],
                            vec![line(t("Show"), vec![pick("end", &[("top", phrase("Top")), ("bottom", phrase("Bottom"))]), field("n"), pick("how", &[("items", phrase("Items")), ("percent", phrase("Percent"))])])],
                        )
                        .wide(400., 60.),
                    );
                }
                let read = |p: &(String, String)| super::filter::read_custom(&p.0, &p.1);
                let ((k1, w1), (k2, w2), and) = match &now {
                    Some(FilterCriterion::Custom { a, b, and }) => (read(a), b.as_ref().map(read).unwrap_or((2, String::new())), *and || b.is_none()),
                    _ => ((2, String::new()), (2, String::new()), true),
                };
                let kinds: Vec<(String, String)> = super::filter::RULES.iter().enumerate().map(|(i, (w, _))| (i.to_string(), t(w).to_string())).collect();
                Plan::new(
                    phrase("Done"),
                    vec![("k1", or("k1", k1.to_string())), ("w1", or("w1", w1)), ("join", or("join", if and { "and" } else { "or" }.into())), ("k2", or("k2", k2.to_string())), ("w2", or("w2", w2))],
                    vec![
                        line("", vec![super::form::pick_of("k1", kinds.clone()), field("w1")]),
                        line("", vec![pick("join", &[("and", phrase("And")), ("or", phrase("Or"))])]),
                        line("", vec![super::form::pick_of("k2", kinds), field("w2")]),
                    ],
                )
                .wide(420., 60.)
            }
            "rules" => {
                let mut lines = vec![];
                let n = s.cond_formats.len();
                for (i, c) in s.cond_formats.iter().enumerate().take(200) {
                    let cells = c.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(", ");
                    lines.push(line(
                        super::more::rule_said(&c.rule),
                        vec![
                            Part::Said(cells.into()),
                            Part::Button { act: key_of(format!("up {i}")), icon: "icons/arrow-up.svg", words: phrase("Move Up"), live: i > 0 },
                            Part::Button { act: key_of(format!("down {i}")), icon: "icons/arrow-down.svg", words: phrase("Move Down"), live: i + 1 < n },
                            Part::Button { act: key_of(format!("edit {i}")), icon: "icons/pencil-simple.svg", words: phrase("Edit…"), live: true },
                            Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete Rule"), live: true },
                        ],
                    ));
                }
                Plan::new(phrase("Close"), vec![], lines).foot("new", "icons/plus.svg", phrase("New Rule…")).wide(540., 220.)
            }
            "rule" => self.plan_rule(topic, held)?,
            "combo" => {
                let c = self.object.and_then(|o| self.chart_of(o))?;
                let (mut lines, mut h) = (vec![], vec![]);
                for (i, x) in c.series.iter().enumerate().take(60) {
                    let (k, on) = (key_of(format!("kind{i}")), key_of(format!("other{i}")));
                    // Begun as Excel begins one: the last as a line over the columns.
                    let begun = if i > 0 && i + 1 == c.series.len() { gridcraft_model::ChartKind::Line } else { gridcraft_model::ChartKind::ColumnClustered };
                    let now = x.kind.filter(|_| c.kind == gridcraft_model::ChartKind::Combo).unwrap_or(begun);
                    h.extend([(k, or(k, COMBOS.iter().find(|x| x.2 == now).map_or("column", |x| x.0).into())), (on, or(on, flag(x.secondary)))]);
                    lines.push(line(self.series_name(x, i), vec![Part::Choice { key: k, all: COMBOS.iter().map(|(k, w, _)| (SharedString::from(*k), t(w).into())).collect(), icon: "icons/chevron-down.svg" }, Part::Said(t("Secondary Axis").into()), switch(on)]));
                }
                Plan::new(phrase("Done"), h, lines).wide(480., 120.)
            }
            _ => return None,
        })
    }

    fn plan_rule(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        let b = self.data.book()?;
        let theme = &b.wb().theme;
        let had = (!topic.words.is_empty()).then(|| b.sheet().cond_formats.get(topic.at)).flatten();
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        let (mut kind, mut op, mut a, mut z) = ("value", "between", String::new(), String::new());
        let (mut n, mut percent, mut end, mut from, mut to) = ("10".to_string(), false, "top", ("auto", String::new()), ("auto", String::new()));
        let (mut color, mut fade, mut bare, mut colors, mut set, mut turned) = ("638EC6".to_string(), true, false, vec![], "3TrafficLights1".to_string(), false);
        let mut when = "today".to_string();
        let mut marks: Vec<CfValueKind> = vec![];
        if let Some(c) = had {
            match &c.rule {
                CfRule::CellIs { op: o, a: x, b, .. } => (op, a, z) = (op_key(*o), unquoted(x), b.as_deref().map(unquoted).unwrap_or_default()),
                CfRule::Expression { formula, .. } => (kind, a) = ("formula", format!("={}", formula.trim_start_matches('='))),
                CfRule::ContainsText { text, .. } => (kind, a) = ("contains", text.clone()),
                CfRule::NotContainsText { text, .. } => (kind, a) = ("lacks", text.clone()),
                CfRule::BeginsWith { text, .. } => (kind, a) = ("begins", text.clone()),
                CfRule::EndsWith { text, .. } => (kind, a) = ("ends", text.clone()),
                CfRule::Blanks { .. } => kind = "blank",
                CfRule::NoBlanks { .. } => kind = "filled",
                CfRule::Errors { .. } => kind = "wrong",
                CfRule::NoErrors { .. } => kind = "right",
                CfRule::Duplicate { .. } => kind = "twice",
                CfRule::Unique { .. } => kind = "once",
                CfRule::Top10 { bottom, percent: p, rank, .. } => (kind, end, percent, n) = ("top", if *bottom { "bottom" } else { "top" }, *p, rank.to_string()),
                CfRule::AboveAverage { below, .. } => (kind, end) = ("mean", if *below { "bottom" } else { "top" }),
                CfRule::TimePeriod { period, .. } => (kind, when) = ("when", period.clone()),
                CfRule::DataBar { min, max, color: c, gradient, show_value } => {
                    let auto = |v: &CfValueKind, own: CfValueKind| if *v == own { ("auto", String::new()) } else { worth(v) };
                    (kind, from, to, color, fade, bare) = ("bar", auto(min, CfValueKind::Min), auto(max, CfValueKind::Max), ink(c, theme), *gradient, !*show_value);
                }
                CfRule::ColorScale { stops } => (kind, colors) = ("scale", stops.iter().map(|(v, c)| (worth(v), ink(c, theme))).collect()),
                CfRule::IconSet { set: x, reverse, show_value, thresholds } => (kind, set, turned, bare, marks) = ("marks", x.clone(), *reverse, !*show_value, thresholds.clone()),
            }
        }
        let kind = or("kind", kind.into());
        let style = had.and_then(|c| style_in(&c.rule)).cloned();
        let look = style.as_ref().map_or("lightRedFillDarkRedText", |s| LOOKS[..6].iter().find(|l| preset(l.0) == *s).map_or("own", |l| l.0));
        let own = style.unwrap_or_default();
        let cells = had.map_or_else(|| a1(self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last())), |c| c.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(", "));
        let mut h: Vec<(&'static str, String)> = vec![("kind", kind.clone()), ("cells", or("cells", cells)), ("stop", or("stop", flag(had.is_some_and(|c| c.stop_if_true))))];
        let kinds: Vec<(&str, &'static str)> = KINDS.iter().copied().chain([("scale", phrase("Color Scale")), ("marks", phrase("Icon Set"))]).collect();
        let mut lines = vec![line(t("Rule Type"), vec![pick("kind", &kinds)])];
        let mut looks = true;
        match kind.as_str() {
            "value" => {
                let op = or("op", op.into());
                lines.push(line(t("Data"), vec![pick("op", &OPS)]));
                lines.push(line(t("Value"), if op.ends_with("etween") { vec![field("a"), field("b")] } else { vec![field("a")] }));
                h.extend([("op", op), ("a", or("a", a)), ("b", or("b", z))]);
            }
            "contains" | "lacks" | "begins" | "ends" | "formula" => {
                lines.push(line(if kind == "formula" { t("Formula") } else { t("Text") }, vec![field("a")]));
                h.push(("a", or("a", if kind == "formula" && a.is_empty() { "=".into() } else { a })));
            }
            "when" => {
                lines.push(line(t("Date"), vec![pick("when", &super::more::WHENS)]));
                h.push(("when", or("when", when)));
            }
            "top" => {
                lines.push(line(t("Show"), vec![pick("end", &[("top", phrase("Top")), ("bottom", phrase("Bottom"))]), field("n"), pick("how", &[("items", phrase("Items")), ("percent", phrase("Percent"))])]));
                h.extend([("end", or("end", end.into())), ("n", or("n", n)), ("how", or("how", if percent { "percent" } else { "items" }.into()))]);
            }
            "mean" => {
                lines.push(line(t("Show"), vec![pick("end", &[("top", phrase("Above Average")), ("bottom", phrase("Below Average"))])]));
                h.push(("end", or("end", end.into())));
            }
            "bar" => {
                looks = false;
                for (w, k, v, now) in [(phrase("Minimum"), "from", "from-v", from), (phrase("Maximum"), "to", "to-v", to)] {
                    let kind = or(k, now.0.into());
                    let typed = !matches!(kind.as_str(), "auto" | "min" | "max");
                    lines.push(line(t(w), if typed { vec![pick(k, &MOST), field(v)] } else { vec![pick(k, &MOST)] }));
                    h.extend([(k, kind), (v, or(v, now.1))]);
                }
                let color = or("color", color);
                lines.push(line(t("Color"), vec![dots("color", &color, false)]));
                lines.push(line(t("Fill"), vec![pick("fade", &[("1", phrase("Gradient Fill")), ("", phrase("Solid Fill"))])]));
                lines.push(line(t("Show Bar Only"), vec![switch("bare")]));
                h.extend([("color", color), ("fade", or("fade", flag(fade))), ("bare", or("bare", flag(bare)))]);
            }
            "scale" => {
                looks = false;
                if colors.is_empty() {
                    colors = vec![(("min", String::new()), "F8696B".into()), (("percentile", "50".into()), "FFEB84".into()), (("max", String::new()), "63BE7B".into())];
                }
                let three = is_on(&or("three", flag(colors.len() > 2)));
                h.push(("three", flag(three)));
                let mid = colors.get(1).filter(|_| colors.len() > 2).cloned().unwrap_or((("percentile", "50".into()), "FFEB84".into()));
                let last = colors.last().cloned().unwrap_or_default();
                lines.push(line(t("3-Color Scale"), vec![switch("three")]));
                for (w, i, now, on) in [(phrase("Minimum"), 0, colors[0].clone(), true), (phrase("Midpoint"), 1, mid, three), (phrase("Maximum"), 2, last, true)] {
                    if !on {
                        continue;
                    }
                    let (k, v, c) = (key_of(format!("k{i}")), key_of(format!("v{i}")), key_of(format!("c{i}")));
                    let kind = or(k, now.0 .0.into());
                    let typed = !matches!(kind.as_str(), "auto" | "min" | "max");
                    lines.push(line(t(w), if typed { vec![pick(k, &MOST[1..]), field(v)] } else { vec![pick(k, &MOST[1..])] }));
                    let color = or(c, now.1);
                    lines.push(line("", vec![dots(c, &color, false)]));
                    h.extend([(k, kind), (v, or(v, now.0 .1)), (c, color)]);
                }
            }
            "marks" => {
                looks = false;
                let set = or("set", set);
                let many = gridcraft_engine::cf::icon_count(&set);
                lines.push(line(t("Icon Style"), vec![Part::Dots { key: "set", all: super::more::MARKS.iter().take(12).map(|(k, _)| ((*k).into(), Dot::Mark(k.to_string(), 0))).collect() }]));
                for i in 1..many {
                    let (k, v) = (key_of(format!("mk{i}")), key_of(format!("mv{i}")));
                    let now = marks.get(i).filter(|_| marks.len() == many).map_or(("percent", ((100 * i) as f64 / many as f64).round().to_string()), worth);
                    lines.push(line(tf("Icon {n} when value is ≥", &[("n", &(many - i))]), vec![pick(k, &MOST[3..]), field(v)]));
                    h.extend([(k, or(k, now.0.into())), (v, or(v, now.1))]);
                }
                lines.push(line(t("Reverse Icon Order"), vec![switch("turned")]));
                lines.push(line(t("Show Icon Only"), vec![switch("bare")]));
                h.extend([("set", set), ("turned", or("turned", flag(turned))), ("bare", or("bare", flag(bare)))]);
            }
            _ => {}
        }
        if looks {
            let look = or("look", look.into());
            lines.push(line(t("Format With"), vec![pick("look", &LOOKS)]));
            if look == "own" {
                let fill = or("fill", if own.fill.pattern == gridcraft_model::style::PatternType::None { "none".into() } else { ink(&if own.fill.fg == Color::Auto { own.fill.bg } else { own.fill.fg }, theme) });
                let font = or("font", ink(&own.font.color, theme));
                lines.extend([
                    line(t("Fill"), vec![dots("fill", &fill, true)]),
                    line(t("Font Color"), vec![dots("font", &font, true)]),
                    line(t("Bold"), vec![switch("bold")]),
                    line(t("Italic"), vec![switch("italic")]),
                    line(t("Underline"), vec![switch("under")]),
                    line(t("Strikethrough"), vec![switch("strike")]),
                    line(t("Borders"), vec![switch("border")]),
                    line(t("Number Format"), vec![field("format")]),
                ]);
                h.extend([
                    ("fill", fill),
                    ("font", font),
                    ("bold", or("bold", flag(own.font.bold))),
                    ("italic", or("italic", flag(own.font.italic))),
                    ("under", or("under", flag(own.font.underline != Underline::None))),
                    ("strike", or("strike", flag(own.font.strike))),
                    ("border", or("border", flag(own.borders.bottom.style != BorderStyle::None))),
                    ("format", or("format", if own.num_fmt.0.as_ref() == "General" { String::new() } else { own.num_fmt.0.to_string() })),
                ]);
            }
            h.push(("look", look));
        }
        lines.extend([RULE(), line(t("Applies To"), vec![field("cells")]), line(t("Stop If True"), vec![switch("stop")])]);
        Some(Plan::new(phrase("Done"), h, lines).wide(480., 150.))
    }

    /// The rule a card says.
    fn rule_of(&self, h: &Held) -> Option<CfRule> {
        let style = || {
            let look = said(h, "look");
            if look != "own" {
                return Box::new(preset(look));
            }
            let mut s = Style::default();
            if !matches!(said(h, "fill"), "" | "none") {
                s.fill = Fill::solid(of_ink(said(h, "fill")));
            }
            if !matches!(said(h, "font"), "" | "none") {
                s.font.color = of_ink(said(h, "font"));
            }
            (s.font.bold, s.font.italic, s.font.strike) = (is(h, "bold"), is(h, "italic"), is(h, "strike"));
            if is(h, "under") {
                s.font.underline = Underline::Single;
            }
            if is(h, "border") {
                let l = BorderLine { style: BorderStyle::Thin, color: Color::Auto };
                s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
            }
            if is(h, "format") {
                s.num_fmt = gridcraft_model::NumFmt::new(said(h, "format"));
            }
            Box::new(s)
        };
        let (a, z) = (said(h, "a"), said(h, "b"));
        let text = a.to_string();
        let bottom = said(h, "end") == "bottom";
        Some(match said(h, "kind") {
            "value" => {
                let op = super::dialogs::op_of(said(h, "op"));
                if a.is_empty() {
                    return None;
                }
                CfRule::CellIs { op, a: quoted(a), b: said(h, "op").ends_with("etween").then(|| quoted(z)), style: style() }
            }
            "formula" => {
                let f = a.trim_start_matches('=').trim();
                if f.is_empty() {
                    return None;
                }
                CfRule::Expression { formula: f.into(), style: style() }
            }
            "contains" | "lacks" | "begins" | "ends" if a.is_empty() => return None,
            "contains" => CfRule::ContainsText { text, style: style() },
            "lacks" => CfRule::NotContainsText { text, style: style() },
            "begins" => CfRule::BeginsWith { text, style: style() },
            "ends" => CfRule::EndsWith { text, style: style() },
            "when" => CfRule::TimePeriod { period: said(h, "when").into(), style: style() },
            "blank" => CfRule::Blanks { style: style() },
            "filled" => CfRule::NoBlanks { style: style() },
            "wrong" => CfRule::Errors { style: style() },
            "right" => CfRule::NoErrors { style: style() },
            "twice" => CfRule::Duplicate { style: style() },
            "once" => CfRule::Unique { style: style() },
            "top" => CfRule::Top10 { bottom, percent: said(h, "how") == "percent", rank: figure(h, "n").unwrap_or(10.).clamp(1., 1000.) as u32, style: style() },
            "mean" => CfRule::AboveAverage { below: bottom, equal: false, std_dev: 0, style: style() },
            "bar" => CfRule::DataBar { min: of_worth(said(h, "from"), said(h, "from-v"), CfValueKind::Min), max: of_worth(said(h, "to"), said(h, "to-v"), CfValueKind::Max), color: of_ink(said(h, "color")), gradient: is(h, "fade"), show_value: !is(h, "bare") },
            "scale" => {
                let some = if is(h, "three") { vec![0, 1, 2] } else { vec![0, 2] };
                CfRule::ColorScale { stops: some.into_iter().map(|i| (of_worth(said(h, key_of(format!("k{i}"))), said(h, key_of(format!("v{i}"))), if i == 0 { CfValueKind::Min } else { CfValueKind::Max }), of_ink(said(h, key_of(format!("c{i}")))))).collect() }
            }
            _ => {
                let set = said(h, "set").to_string();
                let n = gridcraft_engine::cf::icon_count(&set);
                let at = |i: usize| if i == 0 { CfValueKind::Percent(0.) } else { of_worth(said(h, key_of(format!("mk{i}"))), said(h, key_of(format!("mv{i}"))), CfValueKind::Percent(0.)) };
                CfRule::IconSet { thresholds: (0..n).map(at).collect(), set, reverse: is(h, "turned"), show_value: !is(h, "bare") }
            }
        })
    }

    /// A scenario is called something else, where no other is called that.
    fn rename_scenario(&mut self, i: usize, to: String, cx: &mut Context<Self>) {
        let Some(all) = self.data.book().map(|b| b.sheet().scenarios.iter().map(|s| s.name.clone()).collect::<Vec<_>>()) else { return };
        if to.is_empty() || all.get(i).is_none_or(|was| *was == to) {
            return;
        }
        if all.iter().enumerate().any(|(n, name)| n != i && name.eq_ignore_ascii_case(&to)) {
            return self.say(t("This could not be done."), cx);
        }
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        if b.sheet().is_protected() {
            return self.say(t("This sheet is protected."), cx);
        }
        let ix = b.ix();
        b.change("Rename", |wb| wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.scenarios.get_mut(i)).map(|s| s.name = to).is_some());
        self.after(cx);
    }

    pub(super) fn answer_more(&mut self, topic: &Topic, act: &'static str, h: &Held, _: &mut Window, cx: &mut Context<Self>) -> Option<Then> {
        let nth = act.split_once(' ').and_then(|(w, i)| Some((w, i.parse::<usize>().ok()?)));
        Some(match topic.kind {
            "scenarios" => {
                if let Some((i, to)) = written_in(h, "scene") {
                    self.rename_scenario(i, to, cx);
                    if act == "done" {
                        return Some(Then::Again(unwritten(h)));
                    }
                }
                let h = &unwritten(h);
                match (act, nth) {
                    ("new", _) => Then::On(Topic::of("scenario")),
                    ("sum", _) => Then::On(Topic::of("scenario-sum")),
                    (_, Some((what, i))) => {
                        let name = self.data.book()?.sheet().scenarios.get(i)?.name.clone();
                        match what {
                            "write" => writes(h, i),
                            "edit" => Then::On(Topic { kind: "scenario", at: i, words: name }),
                            "show" => done(self.run("data.scenarioShow", json!({ "name": name }), cx).is_some()),
                            _ => {
                                self.run("data.scenarioDelete", json!({ "name": name }), cx);
                                Then::Again(h.clone())
                            }
                        }
                    }
                    _ => Then::Close,
                }
            }
            "scenario" => {
                if act == "cells" {
                    return Some(Then::Again(h.clone()));
                }
                let list: Vec<(String, String)> = parts(said(h, "cells")).iter().filter_map(|w| RangeRef::parse(w)).flat_map(|r| r.iter().take(33).collect::<Vec<_>>()).map(|c| (c.a1(), h.get(key_of(format!("in {}", c.a1())) as &str).cloned().unwrap_or_else(|| self.data.holds(c.row, c.col)))).collect();
                if !is(h, "name") || list.is_empty() {
                    return Some(Then::Stay);
                }
                let with = json!({"name": said(h, "name"), "changing": list.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(","), "values": list.iter().map(|x| &x.1).collect::<Vec<_>>(), "comment": said(h, "note"), "replace": topic.words.eq_ignore_ascii_case(said(h, "name"))});
                let mut all = vec![("data.scenarioAdd", with)];
                if !topic.words.is_empty() && !topic.words.eq_ignore_ascii_case(said(h, "name")) {
                    all.push(("data.scenarioDelete", json!({"name": topic.words})));
                }
                if self.run_all(all, cx) { Then::On(Topic::of("scenarios")) } else { Then::Stay }
            }
            "scenario-sum" => {
                let ok = self.run("data.scenarioSummary", json!({"resultCells": said(h, "cells")}), cx).is_some();
                if ok {
                    self.landed(cx);
                }
                done(ok)
            }
            "what-if" => done(self.run("data.dataTable", json!({"range": said(h, "range"), "rowInput": said(h, "row"), "columnInput": said(h, "col")}), cx).is_some()),
            "watch" => {
                match (act, nth) {
                    ("add", _) => {
                        let sheet = self.data.book()?.sheet().name.clone();
                        let g = self.sel.last().within(self.data.dims()).unwrap_or(self.sel.last());
                        for c in (g.r0..=g.r1).take(200).flat_map(|r| (g.c0..=g.c1).take(50).map(move |c| CellRef::new(r, c))).take(200) {
                            if !self.watched.iter().any(|w| w.0 == sheet && w.1 == c) {
                                self.watched.push((sheet.clone(), c));
                            }
                        }
                    }
                    (_, Some(("out", i))) if i < self.watched.len() => {
                        self.watched.remove(i);
                    }
                    (_, Some((_, i))) => {
                        let (sheet, c) = self.watched.get(i)?.clone();
                        crate::ribbon::Ribbon::command(self, "edit.goTo", json!({"reference": format!("'{}'!{}", sheet.replace('\'', "''"), c.a1())}), cx);
                    }
                    _ => return Some(Then::Close),
                }
                Then::Again(h.clone())
            }
            "steps" => {
                if act == "close" {
                    self.working.take();
                    return Some(Then::Close);
                }
                let b = self.data.book()?;
                if let Some(w) = self.working.borrow_mut().as_mut() {
                    match act {
                        "in" => drop(w.steps.step_in(b.wb())),
                        "out" => drop(w.steps.step_out(b.wb())),
                        _ => w.on(b),
                    }
                }
                Then::Again(h.clone())
            }
            "wrong" => {
                let all = super::steps::wrongs(self.data.book()?);
                let n = all.len();
                if n == 0 || act == "done" {
                    return Some(Then::Close);
                }
                let to = match act {
                    "next" => (topic.at + 1) % n,
                    "back" => (topic.at + n - 1) % n,
                    _ => topic.at.min(n - 1),
                };
                self.to_wrong(&all[to], cx);
                if act == "steps" { Then::On(Topic::of("steps")) } else { Then::On(Topic::at("wrong", to)) }
            }
            "calc" => done(self.run("formulas.calculationOptions", json!({"iterative": is(h, "again"), "maxIterations": figure(h, "times").unwrap_or(100.).clamp(1., 32767.) as u64, "maxChange": figure(h, "least").unwrap_or(0.001)}), cx).is_some()),
            "outline" => {
                let mut with = json!({"summaryBelow": is(h, "below"), "summaryRight": is(h, "right")});
                if act == "auto" {
                    with["auto"] = json!(true);
                }
                done(self.run("data.outline", with, cx).is_some())
            }
            "gather" => {
                if !is(h, "of") {
                    return Some(Then::Stay);
                }
                done(self.run("data.consolidate", json!({"sources": parts(said(h, "of")), "destination": said(h, "to"), "function": said(h, "how"), "topRow": is(h, "top"), "leftColumn": is(h, "left")}), cx).is_some())
            }
            "solver" => {
                if !is(h, "by") {
                    return Some(Then::Stay);
                }
                let mut with = json!({"objective": said(h, "goal"), "goal": said(h, "to"), "variables": said(h, "by"), "constraints": parts(said(h, "with")), "nonNegative": is(h, "zero"), "method": said(h, "way")});
                if said(h, "to") == "value" {
                    with["value"] = json!(figure(h, "value").unwrap_or(0.));
                }
                match self.run("data.solver", with, cx) {
                    Some(told) if told["changed"] == true => Then::Close,
                    Some(_) => {
                        self.say(t("No values were found that fit."), cx);
                        Then::Stay
                    }
                    None => Then::Stay,
                }
            }
            "study" => {
                let asks = STUDY.iter().find(|s| s.0 == topic.words)?.1;
                let mut with = json!({"tool": topic.words, "labels": is(h, "labels")});
                for (key, ..) in asks {
                    let (turn, key) = (key.starts_with('?'), key.trim_start_matches('?'));
                    if turn {
                        with[key] = json!(is(h, key));
                    } else if is(h, key) {
                        with[key] = figure(h, key).map_or_else(|| json!(said(h, key)), |n| json!(n));
                    }
                }
                if is(h, "out") {
                    with["output"] = json!(said(h, "out"));
                }
                let sheet = self.data.key().2;
                let ok = self.run("data.analysisToolPak", with, cx).is_some();
                if ok && self.data.key().2 != sheet {
                    self.landed(cx);
                }
                done(ok)
            }
            "top" => {
                let with = json!({"column": gridcraft_core::col_to_letters(topic.at as u32), "top": {"count": figure(h, "n").unwrap_or(10.).clamp(1., 500.) as u32, "bottom": said(h, "end") == "bottom", "percent": said(h, "how") == "percent"}});
                done(self.run("data.filterBy", with, cx).is_some())
            }
            "terms-two" => {
                let term = |k: &str, w: &str| super::filter::written(said(h, k).parse().unwrap_or(2), said(h, w));
                let Some(a) = term("k1", "w1") else { return Some(Then::Stay) };
                let mut custom = json!({"op": a.0, "value": a.1});
                if let Some(b) = term("k2", "w2") {
                    (custom["op2"], custom["value2"], custom["and"]) = (json!(b.0), json!(b.1), json!(said(h, "join") == "and"));
                }
                done(self.run("data.filterBy", json!({"column": gridcraft_core::col_to_letters(topic.at as u32), "custom": custom}), cx).is_some())
            }
            "rules" => {
                let Some((what, i)) = nth else { return Some(if act == "new" { Then::On(Topic::of("rule")) } else { Then::Close }) };
                match what {
                    "edit" => return Some(Then::On(Topic { kind: "rule", at: i, words: "edit".into() })),
                    "out" => self.run("home.manageRules", json!({ "delete": i }), cx),
                    "up" => self.run("home.manageRules", json!({ "moveUp": i }), cx),
                    _ => self.run("home.manageRules", json!({ "moveDown": i }), cx),
                };
                Then::Again(h.clone())
            }
            "combo" => {
                let id = self.object?.id;
                let kinds: Vec<_> = (0..60).map_while(|i| Some((COMBOS.iter().find(|x| x.0 == said(h, key_of(format!("kind{i}")))).map(|x| x.2)?, is(h, key_of(format!("other{i}")))))).collect();
                self.mind();
                let b = self.data.book_mut()?;
                let ix = b.ix();
                b.change("Change Chart Type", |wb| {
                    let Some(c) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.charts.iter_mut().find(|c| c.id == id)) else { return false };
                    c.kind = gridcraft_model::ChartKind::Combo;
                    for (s, (kind, other)) in c.series.iter_mut().zip(kinds) {
                        (s.kind, s.secondary) = (Some(kind), other);
                    }
                    true
                });
                self.after(cx);
                Then::Close
            }
            "rule" => {
                let ranges: Vec<RangeRef> = parts(said(h, "cells")).iter().filter_map(|w| RangeRef::parse(w)).collect();
                let Some(rule) = self.rule_of(h).filter(|_| !ranges.is_empty()) else { return Some(Then::Stay) };
                let (stop, at, old) = (is(h, "stop"), topic.at, !topic.words.is_empty());
                self.mind();
                let b = self.data.book_mut()?;
                let ix = b.ix();
                b.change("Conditional Formatting", |wb| {
                    let Some(s) = wb.sheets.get_mut(ix).map(Arc::make_mut) else { return false };
                    if old {
                        let Some(c) = s.cond_formats.get_mut(at) else { return false };
                        (c.ranges, c.rule, c.stop_if_true) = (ranges, rule, stop);
                    } else {
                        s.cond_formats.iter_mut().for_each(|c| c.priority += 1);
                        s.cond_formats.insert(0, CondFormat { ranges, rule, priority: 1, stop_if_true: stop });
                    }
                    true
                });
                self.after(cx);
                if old { Then::On(Topic::of("rules")) } else { Then::Close }
            }
            _ => return None,
        })
    }

    /// To a cell the errors' card is about.
    fn to_wrong(&mut self, (sheet, c, _): &(usize, CellRef, &'static str), cx: &mut Context<Self>) {
        let Some(name) = self.data.book().and_then(|b| b.wb().sheet(*sheet)).map(|s| s.name.replace('\'', "''")) else { return };
        crate::ribbon::Ribbon::command(self, "edit.goTo", json!({"reference": format!("'{name}'!{}", c.a1())}), cx);
    }

    /// The errors' card, begun at the one after the chosen cell.
    pub(super) fn open_wrongs(&mut self, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.data.book() else { return };
        let (all, ix, at) = (super::steps::wrongs(b), b.ix(), self.at_now());
        let first = all.iter().position(|(s, c, _)| (*s, c.row, c.col) >= (ix, at.row, at.col)).unwrap_or(0);
        if let Some(w) = all.get(first) {
            self.to_wrong(w, cx);
        }
        self.open_form(Topic::at("wrong", first), under, window, cx);
    }
}

/// What a series of a combined chart is drawn as.
const COMBOS: [(&str, &str, gridcraft_model::ChartKind); 7] = [
    ("column", phrase("Column"), gridcraft_model::ChartKind::ColumnClustered),
    ("stacked", phrase("Stacked Column"), gridcraft_model::ChartKind::ColumnStacked),
    ("line", phrase("Line"), gridcraft_model::ChartKind::Line),
    ("marked", phrase("Line with Markers"), gridcraft_model::ChartKind::LineMarkers),
    ("lines", phrase("Stacked Line"), gridcraft_model::ChartKind::LineStacked),
    ("area", phrase("Area"), gridcraft_model::ChartKind::Area),
    ("areas", phrase("Stacked Area"), gridcraft_model::ChartKind::AreaStacked),
];

const GOALS: [(&str, &str); 3] = [("max", phrase("Max")), ("min", phrase("Min")), ("value", phrase("Value Of"))];

fn is_on(v: &str) -> bool {
    !v.is_empty()
}

/// Whether a study has a card.
#[cfg(test)]
pub(super) fn studied(key: &str) -> bool {
    STUDY.iter().any(|s| s.0 == key)
}

