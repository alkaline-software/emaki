//! The cards of a PivotTable and of the slicers and timelines, and what a press in a report does.

use gridcraft_core::CellRef;
use gridcraft_engine::cmd::slicer as tiles;
use gridcraft_engine::pivot as report;
use gridcraft_model::{PivotBase, PivotDateGroup, PivotRule, PivotShowAs, PivotTable, PivotTop, Slicer, TimeLevel};
use serde_json::{json, Value};

use super::dialogs::{done, figure, is, op_key, said, Then, Topic, OPS, RULE, SUMS};
use super::form::{field, flag, key_of, line, pick, pick_of, switch, Held, Line, Part, Plan};
use super::*;
use crate::i18n::phrase;

/// How a figure is shown beside others, in Excel's order.
pub(super) const SHOWN: [(&str, &str); 15] = [
    ("normal", phrase("No Calculation")),
    ("percentOfGrandTotal", phrase("% of Grand Total")),
    ("percentOfColumnTotal", phrase("% of Column Total")),
    ("percentOfRowTotal", phrase("% of Row Total")),
    ("percentOf", phrase("% Of")),
    ("percentOfParentRowTotal", phrase("% of Parent Row Total")),
    ("percentOfParentColumnTotal", phrase("% of Parent Column Total")),
    ("percentOfParentTotal", phrase("% of Parent Total")),
    ("differenceFrom", phrase("Difference From")),
    ("percentDifferenceFrom", phrase("% Difference From")),
    ("runningTotal", phrase("Running Total In")),
    ("percentRunningTotal", phrase("% Running Total In")),
    ("rankSmallest", phrase("Rank Smallest to Largest")),
    ("rank", phrase("Rank Largest to Smallest")),
    ("index", phrase("Index")),
];

const PARTS: [(&str, &str, PivotDateGroup); 7] = [
    ("seconds", phrase("Seconds"), PivotDateGroup::Seconds),
    ("minutes", phrase("Minutes"), PivotDateGroup::Minutes),
    ("hours", phrase("Hours"), PivotDateGroup::Hours),
    ("days", phrase("Days"), PivotDateGroup::Days),
    ("months", phrase("Months"), PivotDateGroup::Months),
    ("quarters", phrase("Quarters"), PivotDateGroup::Quarters),
    ("years", phrase("Years"), PivotDateGroup::Years),
];

/// What a label is held against, beside the figures' eight.
const WORDS: [(&str, &str); 14] = [
    ("equal", phrase("equals")),
    ("notEqual", phrase("does not equal")),
    ("beginsWith", phrase("begins with")),
    ("notBeginsWith", phrase("does not begin with")),
    ("endsWith", phrase("ends with")),
    ("notEndsWith", phrase("does not end with")),
    ("contains", phrase("contains")),
    ("notContains", phrase("does not contain")),
    ("greater", phrase("is greater than")),
    ("greaterOrEqual", phrase("is greater than or equal to")),
    ("less", phrase("is less than")),
    ("lessOrEqual", phrase("is less than or equal to")),
    ("between", phrase("is between")),
    ("notBetween", phrase("is not between")),
];

pub(super) const LEVELS: [(&str, &str, TimeLevel); 4] = [("years", phrase("Years"), TimeLevel::Years), ("quarters", phrase("Quarters"), TimeLevel::Quarters), ("months", phrase("Months"), TimeLevel::Months), ("days", phrase("Days"), TimeLevel::Days)];

pub(super) fn shown_key(v: PivotShowAs) -> &'static str {
    let name = format!("{v:?}");
    SHOWN.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)).map_or("normal", |s| s.0)
}

/// Whether showing a figure so asks for a field to be held against, and an item of it.
pub(super) fn based(key: &str) -> (bool, bool) {
    match key {
        "percentOf" | "differenceFrom" | "percentDifferenceFrom" => (true, true),
        "runningTotal" | "percentRunningTotal" | "rank" | "rankSmallest" | "percentOfParentTotal" => (true, false),
        _ => (false, false),
    }
}

/// The report's own words in the person's language.
pub(super) fn say_reports() {
    report::say_with(|en| match en {
        "Row Labels" => t("Row Labels").into(),
        "Column Labels" => t("Column Labels").into(),
        "Grand Total" => t("Grand Total").into(),
        "{name} Total" => t("{name} Total").into(),
        "Total {name}" => t("Total {name}").into(),
        "Values" => t("Values").into(),
        "(blank)" => t("(blank)").into(),
        "(All)" => t("(All)").into(),
        "(Multiple Items)" => t("(Multiple Items)").into(),
        "Sum of {name}" => t("Sum of {name}").into(),
        "Count of {name}" => t("Count of {name}").into(),
        "Average of {name}" => t("Average of {name}").into(),
        "Max of {name}" => t("Max of {name}").into(),
        "Min of {name}" => t("Min of {name}").into(),
        "Product of {name}" => t("Product of {name}").into(),
        _ => en.to_string(),
    });
}

impl SheetPane {
    /// The report's column the chosen cell is of: a field of its rows or columns.
    pub(super) fn pivot_field_here(&self) -> Option<String> {
        let (b, p, at) = (self.data.book()?, self.pivot_here()?, self.at_now());
        let first = || p.rows.first().or(p.columns.first()).map(|f| f.source_col.clone());
        let r = p.last_range?;
        let out = report::compute(b.wb(), p, b.ix()).ok()?;
        let (row, col) = (at.row - r.start.row, at.col - r.start.col);
        let across = out.col_items.get(col as usize).and_then(|x| x.as_ref()).filter(|_| row < out.body_offset + p.columns.len() as u32 + 1).filter(|x| !x.is_empty());
        if across.is_some() {
            if let Some(f) = p.columns.get(row.saturating_sub(out.body_offset + 1) as usize) {
                return Some(f.source_col.clone());
            }
        }
        let depth = match p.layout {
            gridcraft_model::PivotLayout::Compact => out.row_items.get(row as usize).and_then(|x| x.as_ref()).map(|x| x.len().saturating_sub(1)),
            _ => Some(col as usize),
        };
        depth.and_then(|d| p.rows.get(d)).map(|f| f.source_col.clone()).or_else(first)
    }

    fn pivot_source(&self, p: &PivotTable) -> Option<report::Source> {
        let b = self.data.book()?;
        report::read_source(b.wb(), &p.source, b.ix()).ok()
    }

    pub(super) fn slicer_here(&self, id: usize) -> Option<&Slicer> {
        self.data.book()?.sheet().slicers.iter().find(|s| s.id as usize == id)
    }

    pub(super) fn plan_pivot(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        let b = self.data.book()?;
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        Some(match topic.kind {
            "slicers" | "timelines" => {
                let mut lines = vec![];
                let names: Vec<String> = if let Some(p) = self.pivot_here() {
                    let src = self.pivot_source(p)?;
                    src.headers.iter().enumerate().filter(|(i, _)| topic.kind == "slicers" || src.dates.get(*i) == Some(&true)).map(|(_, h)| h.clone()).collect()
                } else {
                    self.table_here()?.columns.iter().map(|c| c.name.clone()).collect()
                };
                if names.is_empty() {
                    lines.push(line("", vec![Part::Said(t("No field has dates.").into())]));
                }
                let mut had = vec![];
                for name in names.into_iter().take(200) {
                    let k = key_of(format!("of {name}"));
                    had.push((k, or(k, String::new())));
                    lines.push(line(name, vec![switch(k)]));
                }
                Plan::new(phrase("Insert"), had, lines).wide(300., 200.)
            }
            "slicer" => {
                let s = self.slicer_here(topic.at)?;
                let time = s.timeline.is_some();
                let look = &s.look;
                let mut had = vec![("caption", or("caption", s.caption.clone())), ("header", or("header", flag(look.header)))];
                let mut lines = vec![line(t("Caption"), vec![field("caption")]), line(t("Display Header"), vec![switch("header")])];
                if !time {
                    had.extend([
                        ("order", or("order", if look.descending { "desc" } else { "asc" }.into())),
                        ("hide", or("hide", flag(look.hide_empty))),
                        ("mark", or("mark", flag(look.mark_empty))),
                        ("last", or("last", flag(look.empty_last))),
                        ("columns", or("columns", s.columns.to_string())),
                        ("row", or("row", super::strip::neat(look.row as f64 * super::fit::DOT as f64))),
                    ]);
                    let hides = is(&had.iter().cloned().collect(), "hide");
                    lines.extend([
                        line(t("Sort"), vec![pick("order", &[("asc", phrase("Ascending (A to Z)")), ("desc", phrase("Descending (Z to A)"))])]),
                        line(t("Hide items with no data"), vec![switch("hide")]),
                        Line { off: hides, ..line(t("Visually indicate items with no data"), vec![switch("mark")]) },
                        Line { off: hides, ..line(t("Show items with no data last"), vec![switch("last")]) },
                        RULE(),
                        line(t("Columns"), vec![field("columns")]),
                        line(t("Button Height"), vec![Part::Field { key: "row", unit: "pt" }]),
                    ]);
                }
                if !s.pivots.is_empty() {
                    // The reports it could filter: those of the same source.
                    let source = tiles::pivots_of(b.wb(), s).first().and_then(|(si, pi)| b.wb().sheet(*si)?.pivots.get(*pi)).map(|p| p.source.clone())?;
                    let all: Vec<(String, String)> = b.wb().sheets.iter().flat_map(|sh| sh.pivots.iter().filter(|p| p.source.eq_ignore_ascii_case(&source)).map(|p| (sh.name.clone(), p.name.clone()))).collect();
                    if all.len() > 1 {
                        lines.push(line(t("Report Connections"), vec![Part::Said(SharedString::default())]));
                        for (sheet, name) in all {
                            let k = key_of(format!("to {sheet}\u{1}{name}"));
                            had.push((k, or(k, flag(s.pivots.contains(&(sheet.clone(), name.clone()))))));
                            lines.push(line(format!("{name} ({sheet})"), vec![switch(k)]));
                        }
                    }
                }
                Plan::new(phrase("Done"), had, lines).wide(360., 130.)
            }
            "pivot-group" => {
                let (p, src) = self.pivot_here().and_then(|p| Some((p, self.pivot_source(p)?)))?;
                let c = src.col(&topic.words)?;
                let own: Vec<_> = p.rows.iter().chain(&p.columns).filter(|f| f.source_col.eq_ignore_ascii_case(&topic.words)).collect();
                if src.dates.get(c) == Some(&true) {
                    let fresh = own.iter().all(|f| f.date_group == PivotDateGroup::None);
                    let had = PARTS.iter().map(|(k, _, g)| (*k, or(k, flag(own.iter().any(|f| f.date_group == *g) || fresh && *g == PivotDateGroup::Months)))).collect();
                    Plan::new(phrase("Group"), had, PARTS.iter().map(|(k, w, _)| line(t(w), vec![switch(k)])).collect()).wide(260., 150.)
                } else {
                    let figures = || src.rows.iter().filter_map(|r| r.get(c)?.as_f64());
                    let (a, z) = (figures().fold(f64::INFINITY, f64::min), figures().fold(f64::NEG_INFINITY, f64::max));
                    if !a.is_finite() || src.numeric.get(c) != Some(&true) {
                        return Some(Plan::new(phrase("Close"), vec![], vec![line("", vec![Part::Said(t("Only dates and numbers can be grouped.").into())])]));
                    }
                    let runs = own.first().and_then(|f| f.runs);
                    let neat = super::strip::neat;
                    // As wide as makes about ten.
                    let step = 10f64.powf(((z - a) / 2.).max(1.).log10().floor()).max(1.);
                    Plan::new(
                        phrase("Group"),
                        vec![("start", or("start", neat(runs.and_then(|r| r.start).unwrap_or(a)))), ("end", or("end", neat(runs.and_then(|r| r.end).unwrap_or(z)))), ("by", or("by", neat(runs.map_or(step, |r| r.by))))],
                        vec![line(t("Starting at"), vec![field("start")]), line(t("Ending at"), vec![field("end")]), line(t("By"), vec![field("by")])],
                    )
                    .wide(260., 100.)
                }
            }
            "pivot-value" => {
                let p = self.pivot_here()?;
                let v = p.values.get(topic.at)?;
                let how = or("as", shown_key(v.show_as).into());
                let func = format!("{:?}", v.func);
                let base = or("base", v.base_field.clone().or_else(|| p.rows.first().or(p.columns.first()).map(|f| f.source_col.clone())).unwrap_or_default());
                let (by, item) = based(&how);
                let mut fields: Vec<String> = p.rows.iter().chain(&p.columns).map(|f| f.source_col.clone()).collect();
                fields.dedup();
                let mut lines = vec![
                    line(t("Custom Name"), vec![field("name")]),
                    line(t("Summarize by"), vec![pick("func", &SUMS)]),
                    line(t("Show Data As"), vec![pick("as", &SHOWN)]),
                ];
                if by {
                    lines.push(line(t("Base Field"), vec![pick_of("base", fields.into_iter().map(|f| (f.clone(), f)).collect())]));
                }
                let mut items = vec![("(previous)".to_string(), t("(previous)").to_string()), ("(next)".into(), t("(next)").into())];
                if item {
                    if let Some(src) = self.pivot_source(p) {
                        if let Some(c) = src.col(&base) {
                            let own = p.rows.iter().chain(&p.columns).find(|f| f.source_col.eq_ignore_ascii_case(&base));
                            let g = own.map(|f| report::group_of(f, &src, c)).unwrap_or_default();
                            items.extend(report::distinct_labels(b.wb(), &src, c, g, 500).into_iter().map(|l| (l.clone(), l)));
                        }
                    }
                    lines.push(line(t("Base Item"), vec![pick_of("item", items)]));
                }
                lines.push(line(t("Number Format"), vec![field("format")]));
                let now = match &v.base_item {
                    PivotBase::Next => "(next)".to_string(),
                    PivotBase::Item(x) => x.clone(),
                    _ => "(previous)".into(),
                };
                Plan::new(
                    phrase("Done"),
                    vec![
                        ("name", or("name", v.name.clone())),
                        ("func", or("func", SUMS.iter().find(|s| s.0.eq_ignore_ascii_case(&func)).map_or("countNums", |s| s.0).into())),
                        ("as", how),
                        ("base", base),
                        ("item", or("item", now)),
                        ("format", or("format", v.number_format.clone().unwrap_or_default())),
                    ],
                    lines,
                )
                .wide(400., 130.)
            }
            "pivot-label" | "pivot-figure" | "pivot-top" => {
                let p = self.pivot_here()?;
                let rule = p.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&topic.words)).and_then(|f| f.rule.clone());
                let values: Vec<(String, String)> = p.values.iter().map(|v| (v.name.clone(), v.name.clone())).collect();
                let first = values.first().map(|v| v.0.clone()).unwrap_or_default();
                let neat = super::strip::neat;
                let mut had: Vec<(&'static str, String)> = vec![];
                let mut lines = vec![];
                match (topic.kind, rule) {
                    ("pivot-top", rule) => {
                        let (bottom, how, n, value) = match rule {
                            Some(PivotRule::Top { bottom, how, n, value }) => (bottom, how, n, value),
                            _ => (false, PivotTop::Items, 10., first),
                        };
                        let how = match how {
                            PivotTop::Items => "items",
                            PivotTop::Percent => "percent",
                            PivotTop::Sum => "sum",
                        };
                        had.extend([("end", or("end", if bottom { "bottom" } else { "top" }.into())), ("n", or("n", neat(n))), ("how", or("how", how.into())), ("value", or("value", value))]);
                        lines.push(line(t("Show"), vec![pick("end", &[("top", phrase("Top")), ("bottom", phrase("Bottom"))]), field("n"), pick("how", &[("items", phrase("Items")), ("percent", phrase("Percent")), ("sum", phrase("Sum"))])]));
                        lines.push(line(t("By|value"), vec![pick_of("value", values)]));
                    }
                    ("pivot-figure", rule) => {
                        let (op, value, a, z) = match rule {
                            Some(PivotRule::Value { op, value, a, b }) => (op, value, neat(a), neat(b)),
                            _ => ("equal".into(), first, String::new(), String::new()),
                        };
                        let op = or("op", op);
                        lines.push(line(t("Show items for which"), vec![pick_of("value", values)]));
                        lines.push(line("", vec![pick("op", &WORDS[..2].iter().chain(&WORDS[8..]).copied().collect::<Vec<_>>())]));
                        lines.push(line("", if op.ends_with("etween") { vec![field("a"), field("b")] } else { vec![field("a")] }));
                        had.extend([("value", or("value", value)), ("op", op), ("a", or("a", a)), ("b", or("b", z))]);
                    }
                    (_, rule) => {
                        let (op, a, z) = match rule {
                            Some(PivotRule::Label { op, a, b }) => (op, a, b),
                            _ => ("equal".into(), String::new(), String::new()),
                        };
                        let op = or("op", op);
                        lines.push(line(t("Show items for which the label"), vec![pick("op", &WORDS)]));
                        lines.push(line("", if op.ends_with("etween") { vec![field("a"), field("b")] } else { vec![field("a")] }));
                        had.extend([("op", op), ("a", or("a", a)), ("b", or("b", z))]);
                    }
                }
                Plan::new(phrase("Done"), had, lines).foot("clear", "icons/filter-off.svg", phrase("Clear Filter")).wide(470., 210.)
            }
            "pivot-options" => {
                let p = self.pivot_here()?;
                Plan::new(
                    phrase("Done"),
                    vec![
                        ("name", or("name", p.name.clone())),
                        ("empty", or("empty", p.empty_text.clone().unwrap_or_default())),
                        ("wrong", or("wrong", p.error_text.clone().unwrap_or_default())),
                        ("rows", or("rows", flag(p.grand_totals_rows))),
                        ("cols", or("cols", flag(p.grand_totals_cols))),
                        ("heads", or("heads", flag(p.show_headers))),
                        ("again", or("again", flag(p.repeat_labels))),
                        ("blank", or("blank", flag(p.blank_rows))),
                        ("rh", or("rh", flag(p.row_headers))),
                        ("ch", or("ch", flag(p.col_headers))),
                        ("rs", or("rs", flag(p.row_stripes))),
                        ("cs", or("cs", flag(p.col_stripes))),
                    ],
                    vec![
                        line(t("PivotTable Name"), vec![field("name")]),
                        line(t("For Empty Cells Show"), vec![field("empty")]),
                        line(t("For Error Values Show"), vec![field("wrong")]),
                        RULE(),
                        line(t("Show grand totals for rows"), vec![switch("rows")]),
                        line(t("Show grand totals for columns"), vec![switch("cols")]),
                        line(t("Field Headers"), vec![switch("heads")]),
                        line(t("Repeat All Item Labels"), vec![switch("again")]),
                        line(t("Insert Blank Line after Each Item"), vec![switch("blank")]),
                        RULE(),
                        line(t("Row Headers"), vec![switch("rh")]),
                        line(t("Column Headers"), vec![switch("ch")]),
                        line(t("Banded Rows"), vec![switch("rs")]),
                        line(t("Banded Columns"), vec![switch("cs")]),
                    ],
                )
                .wide(380., 170.)
            }
            _ => return None,
        })
    }

    pub(super) fn answer_pivot(&mut self, topic: &Topic, act: &'static str, h: &Held, _: &mut Window, cx: &mut Context<Self>) -> Option<Then> {
        let mut run = |cmd: &str, with: Value| done(self.run(cmd, with, cx).is_some());
        Some(match topic.kind {
            "slicers" | "timelines" => {
                let of: Vec<String> = h.iter().filter(|(k, v)| k.starts_with("of ") && !v.is_empty()).map(|(k, _)| k[3..].to_string()).collect();
                let target = self.pivot_here().map(|p| json!({"pivot": p.name})).or_else(|| self.table_here().map(|x| json!({"table": x.name})))?;
                let cmd = if topic.kind == "slicers" { "insert.slicer" } else { "insert.timeline" };
                let all: Vec<_> = of
                    .into_iter()
                    .map(|name| {
                        let mut with = target.clone();
                        with["column"] = json!(name);
                        (cmd, with)
                    })
                    .collect();
                if all.is_empty() {
                    return Some(Then::Close);
                }
                let ok = self.run_all(all, cx);
                self.newest_slicer(cx);
                done(ok)
            }
            "slicer" => {
                let mut with = json!({"slicer": topic.at, "caption": said(h, "caption"), "header": is(h, "header")});
                if h.contains_key("order") {
                    with["descending"] = json!(said(h, "order") == "desc");
                    for (k, key) in [("hide", "hideEmpty"), ("mark", "markEmpty"), ("last", "emptyLast")] {
                        with[key] = json!(is(h, k));
                    }
                    if let Some(n) = figure(h, "columns") {
                        with["columns"] = json!(n.clamp(1., 20.) as u32);
                    }
                    if let Some(n) = figure(h, "row") {
                        with["row"] = json!(n / super::fit::DOT as f64);
                    }
                }
                let to: Vec<(&str, &str)> = h.iter().filter(|(k, v)| k.starts_with("to ") && !v.is_empty()).filter_map(|(k, _)| k[3..].split_once('\u{1}')).collect();
                if !to.is_empty() {
                    with["pivots"] = json!(to);
                }
                run("slicer.set", with)
            }
            "pivot-group" => {
                if h.contains_key("by") {
                    let Some(by) = figure(h, "by").filter(|n| *n > 0.) else { return Some(Then::Stay) };
                    return Some(run("pivot.group", json!({"field": topic.words, "start": figure(h, "start"), "end": figure(h, "end"), "step": by})));
                }
                if h.is_empty() {
                    return Some(Then::Close);
                }
                let by: Vec<&str> = PARTS.iter().filter(|p| is(h, p.0)).map(|p| p.0).collect();
                run("pivot.group", json!({"field": topic.words, "by": if by.is_empty() { json!("none") } else { json!(by) }}))
            }
            "pivot-value" => {
                let how = said(h, "as");
                let mut with = json!({"index": topic.at, "func": said(h, "func"), "name": said(h, "name"), "showAs": how, "numberFormat": if is(h, "format") { json!(said(h, "format")) } else { Value::Null }});
                let (by, item) = based(how);
                if by {
                    with["baseField"] = json!(said(h, "base"));
                }
                if item {
                    with["baseItem"] = json!(said(h, "item"));
                }
                run("pivot.valueSettings", with)
            }
            "pivot-label" | "pivot-figure" | "pivot-top" => {
                let mut with = json!({"field": topic.words});
                if act != "clear" {
                    match topic.kind {
                        "pivot-label" => with["label"] = json!({"op": said(h, "op"), "a": said(h, "a"), "b": said(h, "b")}),
                        "pivot-figure" => with["figure"] = json!({"op": said(h, "op"), "value": said(h, "value"), "a": figure(h, "a").unwrap_or(0.), "b": figure(h, "b").unwrap_or(0.)}),
                        _ => with["top"] = json!({"n": figure(h, "n").unwrap_or(10.), "how": said(h, "how"), "bottom": said(h, "end") == "bottom", "value": said(h, "value")}),
                    }
                }
                run("pivot.filterRule", with)
            }
            "pivot-options" => run(
                "pivot.layout",
                json!({
                    "name": said(h, "name"), "emptyText": said(h, "empty"), "errorText": said(h, "wrong"), "grandTotalsRows": is(h, "rows"), "grandTotalsCols": is(h, "cols"),
                    "showHeaders": is(h, "heads"), "repeatLabels": is(h, "again"), "blankRows": is(h, "blank"), "rowHeaders": is(h, "rh"), "colHeaders": is(h, "ch"), "rowStripes": is(h, "rs"), "colStripes": is(h, "cs"),
                }),
            ),
            _ => return None,
        })
    }

    /// Whether what an operator asks for is one value or two, kept here with the operators.
    #[allow(dead_code)]
    pub(super) fn op_words(op: gridcraft_model::CfOperator) -> &'static str {
        OPS.iter().find(|o| o.0 == op_key(op)).map_or("", |o| t(o.1))
    }

    /// A press on what folds a label of the report. Whether there was one there.
    pub(super) fn fold_at(&mut self, at: (u32, u32), cx: &mut Context<Self>) -> bool {
        let Some(f) = self.folds_of(at) else { return false };
        self.run("pivot.collapse", json!({"field": f.0, "group": f.1, "items": [f.2], "collapse": !f.3}), cx);
        true
    }

    /// Two presses in a report: a label folds or unfolds, and a figure shows the records behind it on a sheet of their own. Whether it was one of those.
    pub(super) fn pivot_twice(&mut self, at: (u32, u32), cx: &mut Context<Self>) -> bool {
        if self.fold_at(at, cx) {
            return true;
        }
        let Some(b) = self.data.book() else { return false };
        let cell = CellRef::new(at.0, at.1);
        let Some(p) = b.sheet().pivots.iter().find(|p| p.last_range.is_some_and(|x| x.contains(cell))) else { return false };
        if !matches!(report::records_at(b.wb(), p, b.ix(), cell), Ok(Some(_))) {
            return false;
        }
        self.sel = Sel::at(at.0, at.1);
        if self.run("pivot.showDetails", json!({"cell": cell.a1()}), cx).is_some() {
            self.landed(cx);
        }
        true
    }

    /// What a report's cell has in the menu of the cells.
    pub(super) fn pivot_rows(&self) -> Vec<crate::menu::Entry> {
        use crate::menu::Entry;
        let Some(p) = self.pivot_here() else { return Vec::new() };
        let field = self.pivot_field_here();
        let mut out = vec![crate::ribbon::row("pivot.refresh", json!({}), "icons/refresh.svg", t("Refresh"))];
        if let Some(f) = field {
            out.push(Entry::choice(format!("card:pivot-group {f}"), "icons/fold.svg", t("Group…")));
            out.push(crate::ribbon::row("pivot.group", json!({"field": f, "by": "none"}), "icons/ungroup.svg", t("Ungroup")));
        }
        out.push(crate::ribbon::row("pivot.showDetails", json!({}), "icons/list-details.svg", t("Show Details")));
        if !p.values.is_empty() {
            out.push(Entry::choice("card:pivot-value 0", "icons/settings-2.svg", t("Value Field Settings…")));
        }
        out.push(Entry::choice("card:pivot-options", "icons/settings-2.svg", t("PivotTable Options…")));
        out.push(Entry::Rule);
        out
    }

    /// The field, its grouping, the label and whether it is folded, of the fold at a cell.
    pub(super) fn folds_of(&self, (r, c): (u32, u32)) -> Option<(String, Value, String, bool)> {
        let b = self.data.book()?;
        let at = CellRef::new(r, c);
        let p = b.sheet().pivots.iter().find(|p| p.last_range.is_some_and(|x| x.contains(at)))?;
        let first = p.last_range?.start;
        let out = report::compute(b.wb(), p, b.ix()).ok()?;
        let f = out.folds.into_iter().find(|f| first.row + f.row == r && first.col + f.col == c)?;
        let of = if f.across { &p.columns } else { &p.rows }.get(f.field)?;
        let group = if of.date_group == PivotDateGroup::None { Value::Null } else { json!(format!("{:?}", of.date_group).to_lowercase()) };
        Some((of.source_col.clone(), group, f.label, f.folded))
    }
}

impl SheetPane {
    /// The slicer just made is the object chosen.
    fn newest_slicer(&mut self, cx: &mut Context<Self>) {
        let id = self.data.book().and_then(|b| b.sheet().slicers.last().map(|s| s.id));
        if let Some(id) = id {
            self.choose_object(Some(super::objects::Object { what: super::objects::What::Slicer, id }), cx);
        }
        self.follow();
    }
}
