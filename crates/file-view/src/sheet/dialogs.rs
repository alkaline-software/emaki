//! What Excel asks for in a dialog, each a card of options (`form.rs`): how it is made (`plan`) and what its buttons do (`answer_form`). A card reads the workbook as it stands and keeps nothing of its own.

use gridcraft_core::{col_to_letters, CellRef, RangeRef, Value as Worth};
use gridcraft_engine::cmd::data as engine;
use gridcraft_model::{CfOperator, ErrorStyle, PrintComments, PrintErrors, ValidationKind};
use serde_json::{json, Value};

use super::data::a1;
use super::form::{field, flag, key_of, line, pick, pick_of, switch, Dot, Held, Line, Part, Plan, WRITING};
use super::*;
use crate::asking::number;
use crate::i18n::phrase;

/// What a card is for, and which one of several.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Topic {
    pub kind: &'static str,
    pub at: usize,
    pub words: String,
}

impl Topic {
    pub fn of(kind: &'static str) -> Topic {
        Topic { kind, at: 0, words: String::new() }
    }
    pub fn at(kind: &'static str, at: usize) -> Topic {
        Topic { kind, at, words: String::new() }
    }
}

/// What a card does after a button.
pub(super) enum Then {
    Close,
    Stay,
    Again(Held),
    On(Topic),
}

pub(super) fn said<'a>(h: &'a Held, key: &str) -> &'a str {
    h.get(key).map(String::as_str).unwrap_or("")
}

pub(super) fn is(h: &Held, key: &str) -> bool {
    !said(h, key).is_empty()
}

pub(super) fn figure(h: &Held, key: &str) -> Option<f64> {
    number(said(h, key))
}

pub(super) fn done(on: bool) -> Then {
    if on { Then::Close } else { Then::Stay }
}

/// Words parted as people part them.
pub(super) fn parts(words: &str) -> Vec<String> {
    words.split([',', '，', ';', '；', '、', '\n']).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect()
}

pub(super) const RULE: fn() -> Line = || line("", vec![]);

/// How a group of figures is put together, by the engine's names, in Excel's order.
pub(super) const SUMS: [(&str, &str); 11] = [
    ("sum", phrase("Sum")),
    ("count", phrase("Count")),
    ("average", phrase("Average")),
    ("max", phrase("Max")),
    ("min", phrase("Min")),
    ("product", phrase("Product")),
    ("countNums", phrase("Count Numbers")),
    ("stdDev", phrase("StdDev")),
    ("stdDevP", phrase("StdDevp")),
    ("var", phrase("Var")),
    ("varP", phrase("Varp")),
];

/// The weekdays and the months, which are sorted by their own order.
fn own_lists() -> Vec<Vec<String>> {
    let days = [phrase("Sunday"), phrase("Monday"), phrase("Tuesday"), phrase("Wednesday"), phrase("Thursday"), phrase("Friday"), phrase("Saturday")];
    let months = [phrase("January"), phrase("February"), phrase("March"), phrase("April"), phrase("May"), phrase("June"), phrase("July"), phrase("August"), phrase("September"), phrase("October"), phrase("November"), phrase("December")];
    let short = |all: &[&str]| all.iter().map(|w| w[..3].to_string()).collect::<Vec<_>>();
    let mut lists = vec![short(&days), days.iter().map(|w| w.to_string()).collect(), short(&months), months.iter().map(|w| w.to_string()).collect::<Vec<_>>()];
    if t("Sunday") != "Sunday" {
        lists.insert(0, months.iter().map(|w| t(w).to_string()).collect());
        lists.insert(0, days.iter().map(|w| t(w).to_string()).collect());
    }
    lists
}

/// What a protected sheet lets people do, by the engine's names, and whether it does as Excel begins.
const LETS: [(&str, &str, bool); 15] = [
    ("selectLocked", phrase("Select locked cells"), true),
    ("selectUnlocked", phrase("Select unlocked cells"), true),
    ("formatCells", phrase("Format cells"), false),
    ("formatColumns", phrase("Format columns"), false),
    ("formatRows", phrase("Format rows"), false),
    ("insertColumns", phrase("Insert columns"), false),
    ("insertRows", phrase("Insert rows"), false),
    ("insertHyperlinks", phrase("Insert hyperlinks"), false),
    ("deleteColumns", phrase("Delete columns"), false),
    ("deleteRows", phrase("Delete rows"), false),
    ("sort", phrase("Sort|allowed"), false),
    ("autofilter", phrase("Filter|allowed"), false),
    ("pivotTables", phrase("Use PivotTable reports"), false),
    ("objects", phrase("Edit objects"), false),
    ("scenarios", phrase("Edit scenarios"), false),
];

const PAPERS: [&str; 9] = ["Letter", "Legal", "Tabloid", "Ledger", "Executive", "A3", "A4", "A5", "B5"];

/// The three parts of a page's end, from the words the file has.
fn thirds(all: &str) -> [String; 3] {
    let mut out: [String; 3] = Default::default();
    let mut at = 1;
    let mut it = all.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if let Some(i) = it.peek().and_then(|c| ['L', 'C', 'R'].iter().position(|x| *x == c.to_ascii_uppercase())) {
                at = i;
                it.next();
                continue;
            }
            // A code's own letter is no side.
            out[at].push(c);
            out[at].extend(it.next());
            continue;
        }
        out[at].push(c);
    }
    out
}

fn whole(all: [&str; 3]) -> String {
    ["&L", "&C", "&R"].iter().zip(all).filter(|(_, w)| !w.is_empty()).map(|(s, w)| format!("{s}{w}")).collect()
}

/// A custom view given another name in what the workbook keeps of it: it is the same view, by the number it has.
fn view_called(wb: &mut gridcraft_model::Workbook, was: &str, to: &str) -> bool {
    let said = |name: &str| format!(" name=\"{}\"", name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;"));
    let Some(kept) = wb.preserved.as_mut().map(Arc::make_mut) else { return false };
    let Some(e) = kept.elements.iter_mut().find(|e| e.xml.contains("<customWorkbookView ") && e.xml.contains(&said(was))) else { return false };
    e.xml = e.xml.replacen(&said(was), &said(to), 1);
    true
}

/// The name of a list being written over, by its place there, and what is written.
pub(super) fn written_in(h: &Held, of: &str) -> Option<(usize, String)> {
    let i = said(h, WRITING).parse::<usize>().ok()?;
    Some((i, h.get(format!("{of} {i}").as_str())?.trim().to_string()))
}

/// The card with none of its names written over any more.
pub(super) fn unwritten(h: &Held) -> Held {
    let mut h = h.clone();
    let i = h.insert(WRITING, String::new()).unwrap_or_default();
    h.retain(|k, _| i.is_empty() || !["name", "view", "scene"].iter().any(|of| *k == format!("{of} {i}")));
    h
}

/// And with the one at a place.
pub(super) fn writes(h: &Held, i: usize) -> Then {
    let mut h = unwritten(h);
    h.insert(WRITING, i.to_string());
    Then::Again(h)
}

impl SheetPane {
    /// A view kept in the workbook is called something else, and is the same view.
    fn rename_view(&mut self, was: &str, to: &str, cx: &mut Context<Self>) {
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        if gridcraft_xlsx::asides::views(b.wb()).iter().any(|v| v != was && v.to_lowercase() == to.to_lowercase()) {
            return self.say(t("This could not be done."), cx);
        }
        b.change("Rename", |wb| view_called(wb, was, to));
        self.after(cx);
    }

    /// Several commands as one step.
    pub(super) fn run_all(&mut self, all: Vec<(&'static str, Value)>, cx: &mut Context<Self>) -> bool {
        self.mind();
        let Some(b) = self.data.book_mut() else { return false };
        let mark = b.mark();
        let mut wrong = None;
        for (cmd, with) in all {
            if let Err(why) = b.run(cmd, with) {
                wrong = Some(why);
                break;
            }
        }
        b.gather(mark);
        self.keep_inside();
        self.after(cx);
        let ok = wrong.is_none();
        if let Some(why) = wrong {
            self.say(why, cx);
        }
        ok
    }

    /// The cells a command on a list is about, and whether they begin with names.
    fn list_here(&self) -> Option<(RangeRef, bool)> {
        let b = self.data.book()?;
        if let Some(x) = self.table_here() {
            return Some((x.range, x.header_row));
        }
        let r = engine::data_range(&b.session, &json!({})).ok()?;
        let r = b.sheet().used_range().and_then(|u| r.intersection(&u)).unwrap_or(r);
        Some((r, engine::guess_header(b.wb(), b.sheet(), r)))
    }

    /// The columns of a list by their names, or by their letters.
    fn columns_of(&self, r: RangeRef, header: bool) -> Vec<(String, String)> {
        let name = |c: u32| {
            let letters = col_to_letters(c);
            let said = self.data.says(r.start.row, c);
            (letters.clone(), if header && !said.trim().is_empty() { said } else { tf("Column {n}", &[("n", &letters)]) })
        };
        (r.start.col..=r.end.col).take(400).map(name).collect()
    }

    pub(super) fn plan(&self, topic: &Topic, held: Option<&Held>) -> Option<Plan> {
        if let Some(plan) = self.plan_pivot(topic, held).or_else(|| self.plan_more(topic, held)).or_else(|| self.plan_object(topic, held)).or_else(|| self.plan_control(topic, held)).or_else(|| self.plan_turn(topic, held)) {
            return Some(plan);
        }
        if topic.kind == "books" {
            return self.plan_books();
        }
        let b = self.data.book()?;
        let (s, at) = (b.sheet(), self.at_now());
        let or = |key: &str, first: String| held.and_then(|h| h.get(key).cloned()).unwrap_or(first);
        let block = || a1(self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last()));
        Some(match topic.kind {
            "sort" => {
                let (r, guess) = self.list_here()?;
                let mut h = held.cloned().unwrap_or_default();
                if held.is_none() {
                    h.insert("header", flag(guess));
                    h.insert("count", "1".into());
                    h.insert(key_of("by0".into()), col_to_letters(at.col.clamp(r.start.col, r.end.col)));
                }
                let (header, across) = (is(&h, "header"), is(&h, "across"));
                let by: Vec<(String, String)> = if across { (r.start.row..=r.end.row).take(400).map(|x| ((x + 1).to_string(), tf("Row {n}", &[("n", &(x + 1))]))).collect() } else { self.columns_of(r, header) };
                let n = said(&h, "count").parse::<usize>().unwrap_or(1).clamp(1, 64);
                let mut lines = vec![];
                for i in 0..n {
                    let k = |w: &str| key_of(format!("{w}{i}"));
                    let col = h.entry(k("by")).or_insert_with(|| by.first().map(|b| b.0.clone()).unwrap_or_default()).clone();
                    if !by.iter().any(|b| b.0 == col) {
                        h.insert(k("by"), by.first().map(|b| b.0.clone()).unwrap_or_default());
                    }
                    let on = h.entry(k("on")).or_insert_with(|| "values".into()).clone();
                    let cells = |all: bool| {
                        let c = if across { col.parse::<u32>().unwrap_or(1) - 1 } else { gridcraft_core::letters_to_col(&col).unwrap_or(r.start.col) };
                        let first = r.start.row + u32::from(header && !across);
                        let list: Vec<CellRef> = if across { (r.start.col..=r.end.col).map(|x| CellRef::new(c, x)).collect() } else { (first..=r.end.row).map(|x| CellRef::new(x, c)).collect() };
                        list.into_iter().take(if all { 20_000 } else { 200 })
                    };
                    let mut line_parts = vec![
                        pick_of(k("by"), by.clone()),
                        pick(k("on"), &[("values", phrase("Cell Values")), ("cellColor", phrase("Cell Color")), ("fontColor", phrase("Font Color")), ("icon", phrase("Conditional Formatting Icon"))]),
                    ];
                    if on == "values" {
                        let first = cells(false).map(|c| (s.value(c), b.style_of(c).num_fmt.0.to_string())).find(|(v, _)| !v.is_empty());
                        let words = match first {
                            Some((Worth::Number(_), f)) if gridcraft_numfmt::NumberFormat::parse(&f).is_date() => [phrase("Oldest to Newest"), phrase("Newest to Oldest")],
                            Some((Worth::Number(_), _)) => [phrase("Smallest to Largest"), phrase("Largest to Smallest")],
                            _ => [phrase("A to Z"), phrase("Z to A")],
                        };
                        let mut orders: Vec<(String, String)> = vec![("asc".into(), t(words[0]).into()), ("desc".into(), t(words[1]).into())];
                        orders.extend(own_lists().iter().enumerate().map(|(i, l)| (format!("list{i}"), format!("{}, {}, {}…", l[0], l[1], l[2]))));
                        orders.push(("own".into(), t("Custom List…").into()));
                        h.entry(k("way")).or_insert_with(|| "asc".into());
                        line_parts.push(pick_of(k("way"), orders));
                    } else {
                        let (grounds, inks, marks) = engine::seen_in(b.wb(), b.ix(), cells(true));
                        let color = |c: &Option<u32>| (c.map_or("none".to_string(), |c| format!("{c:06X}")), Dot::Color(c.map(|c| gpui::rgb(c).into())));
                        let all: Vec<(String, Dot)> = match on.as_str() {
                            "cellColor" => grounds.iter().map(color).collect(),
                            "fontColor" => inks.iter().map(color).collect(),
                            _ => marks.iter().map(|m| m.as_ref().map_or(("none".to_string(), Dot::Color(None)), |(set, i)| (format!("{set} {i}"), Dot::Mark(set.clone(), *i)))).collect(),
                        };
                        let now = h.get(k("dot")).cloned().unwrap_or_default();
                        if !all.iter().any(|a| a.0 == now) {
                            h.insert(k("dot"), all.iter().find(|a| a.0 != "none").or(all.first()).map(|a| a.0.clone()).unwrap_or_default());
                        }
                        h.entry(k("end")).or_insert_with(|| "asc".into());
                        line_parts.push(Part::Dots { key: k("dot"), all: all.into_iter().take(9).map(|(k, d)| (k.into(), d)).collect() });
                        line_parts.push(pick(k("end"), &[("asc", phrase("On Top")), ("desc", phrase("On Bottom"))]));
                    }
                    line_parts.push(Part::Button { act: k("up"), icon: "icons/arrow-up.svg", words: phrase("Move Up"), live: i > 0 });
                    line_parts.push(Part::Button { act: k("out"), icon: "icons/trash.svg", words: phrase("Delete Level"), live: n > 1 });
                    lines.push(line(if i == 0 { t("Sort By") } else { t("Then By") }, line_parts));
                    if on == "values" && h.get(k("way")).is_some_and(|w| w == "own") {
                        lines.push(line(t("List Entries"), vec![field(k("own"))]));
                    }
                }
                lines.push(RULE());
                lines.push(Line { off: across, ..line(t("My Data Has Headers"), vec![switch("header")]) });
                lines.push(line(t("Case Sensitive"), vec![switch("case")]));
                lines.push(line(t("Sort Left to Right"), vec![switch("across")]));
                let mut plan = Plan::new(phrase("Sort"), vec![], lines).wide(640., 76.);
                plan.held = h;
                plan.foot("copy", "icons/copy-plus.svg", phrase("Copy Level")).foot("add", "icons/plus.svg", phrase("Add Level"))
            }
            "protect" => {
                let p = s.protection.clone();
                let mut lines = vec![line(t("Password (optional)"), vec![field("password")]), line(t("Verify"), vec![field("password2")]), RULE()];
                lines.extend(LETS.iter().map(|(key, words, _)| line(t(words), vec![switch(key)])));
                let mut h = vec![("password", or("password", String::new())), ("password2", or("password2", String::new()))];
                h.extend(LETS.iter().map(|(key, _, on)| (*key, or(key, flag(p.is_none() && *on)))));
                Plan::new(phrase("Protect"), h, lines).wide(360., 150.)
            }
            "protect-book" => Plan::new(phrase("Protect"), vec![("password", or("password", String::new())), ("password2", or("password2", String::new()))], vec![line(t("Password (optional)"), vec![field("password")]), line(t("Verify"), vec![field("password2")])]).wide(360., 150.),
            "unlock" | "unlock-book" => Plan::new(phrase("Unprotect"), vec![("password", or("password", String::new()))], vec![line(t("Password"), vec![field("password")])]).wide(320., 100.),
            "repeated" => {
                let (r, guess) = self.list_here()?;
                let mut h = held.cloned().unwrap_or_default();
                if held.is_none() {
                    h.insert("header", flag(guess));
                }
                let all = self.columns_of(r, is(&h, "header"));
                let mut lines = vec![line(t("My List Has Headers"), vec![switch("header")]), RULE()];
                for (letters, name) in all.into_iter().take(100) {
                    let k = key_of(format!("col {letters}"));
                    if held.is_none() {
                        h.insert(k, "1".into());
                    }
                    lines.push(line(name, vec![switch(k)]));
                }
                let mut plan = Plan::new(phrase("Remove Duplicates"), vec![], lines).foot("none", "icons/square.svg", phrase("Unselect All")).foot("all", "icons/select-all.svg", phrase("Select All"));
                plan.held = h;
                plan.wide(380., 200.)
            }
            "cut" => {
                let mut h = held.cloned().unwrap_or_default();
                if held.is_none() {
                    for (k, v) in [("how", "delimited"), ("tab", "1"), ("quote", "\""), ("to", &at.a1())] {
                        h.insert(k, v.to_string());
                    }
                    h.insert("to", CellRef::new(self.sel.last().r0, self.sel.last().c0).a1());
                }
                let fixed = said(&h, "how") == "fixed";
                let mut lines = vec![line(t("Original Data Type"), vec![pick("how", &[("delimited", phrase("Delimited")), ("fixed", phrase("Fixed width"))])])];
                if fixed {
                    lines.push(line(t("Break Lines At"), vec![field("breaks")]));
                } else {
                    for (k, w) in [("tab", phrase("Tab")), ("semi", phrase("Semicolon")), ("comma", phrase("Comma")), ("space", phrase("Space"))] {
                        lines.push(line(t(w), vec![switch(k)]));
                    }
                    lines.push(line(t("Other"), vec![field("other")]));
                    lines.push(line(t("Treat consecutive delimiters as one"), vec![switch("one")]));
                    lines.push(line(t("Text Qualifier"), vec![Part::Choice { key: "quote", all: vec![("\"".into(), "\"".into()), ("'".into(), "'".into()), ("none".into(), t("None").into())], icon: "icons/chevron-down.svg" }]));
                }
                lines.push(line(t("Destination"), vec![field("to")]));
                // Each piece as the first rows give it, and how it is read.
                let g = self.sel.last().within(self.data.filled()).unwrap_or(self.sel.last());
                let with = cut_with(&h);
                let rows: Vec<Vec<String>> = (g.r0..=g.r1).take(30).map(|r| engine::cut_words(&self.data.says(r, g.c0), &with)).collect();
                let n = rows.iter().map(Vec::len).max().unwrap_or(0).min(40);
                lines.push(RULE());
                for i in 0..n {
                    let k = key_of(format!("as{i}"));
                    h.entry(k).or_insert_with(|| "general".into());
                    let first = rows.iter().filter_map(|r| r.get(i)).find(|w| !w.is_empty()).cloned().unwrap_or_default();
                    lines.push(line(first, vec![pick_of(k, piece_kinds())]));
                }
                let mut plan = Plan::new(phrase("Finish"), vec![], lines).wide(400., 190.);
                plan.held = h;
                plan
            }
            "allow" => {
                let rule = s.validations.iter().find(|v| v.ranges.iter().any(|r| r.contains(at))).cloned().unwrap_or_default();
                let kind = or("kind", kind_key(rule.kind).into());
                let op = or("op", op_key(rule.op).into());
                let (list, any) = (kind == "list", kind == "any");
                let twice = matches!(op.as_str(), "between" | "notBetween");
                let mut lines = vec![line(t("Allow"), vec![pick("kind", &ALLOWS)])];
                if !matches!(kind.as_str(), "any" | "list" | "custom") {
                    lines.push(line(t("Data"), vec![pick("op", &OPS)]));
                }
                let (first, second) = match kind.as_str() {
                    "list" => (phrase("Source"), None),
                    "custom" => (phrase("Formula"), None),
                    "date" => (if twice { phrase("Start date") } else { phrase("Date") }, Some(phrase("End date"))),
                    "time" => (if twice { phrase("Start time") } else { phrase("Time") }, Some(phrase("End time"))),
                    _ if twice => (phrase("Minimum"), Some(phrase("Maximum"))),
                    _ => (phrase("Value"), None),
                };
                if !any {
                    lines.push(line(t(first), vec![field("f1")]));
                    if let Some(w) = second.filter(|_| twice && !list) {
                        lines.push(line(t(w), vec![field("f2")]));
                    }
                }
                if list {
                    lines.push(line(t("In-cell dropdown"), vec![switch("drop")]));
                }
                lines.push(Line { off: any, ..line(t("Ignore blank"), vec![switch("blank")]) });
                lines.push(RULE());
                lines.push(line(t("Show input message when cell is selected"), vec![switch("tell")]));
                lines.push(line(t("Title"), vec![field("title")]));
                lines.push(line(t("Input Message"), vec![field("words")]));
                lines.push(RULE());
                lines.push(line(t("Show error alert after invalid data is entered"), vec![switch("stop")]));
                lines.push(line(t("Style"), vec![pick("style", &[("stop", phrase("Stop")), ("warning", phrase("Warning")), ("information", phrase("Information|alert"))])]));
                lines.push(line(t("Title"), vec![field("title2")]));
                lines.push(line(t("Error Message"), vec![field("words2")]));
                let style = match rule.error_style {
                    ErrorStyle::Warning => "warning",
                    ErrorStyle::Information => "information",
                    _ => "stop",
                };
                let had = [
                    ("kind", kind.clone()),
                    ("op", op),
                    ("f1", or("f1", shown_formula(&rule.f1, rule.kind))),
                    ("f2", or("f2", rule.f2.as_deref().map(|f| shown_formula(f, rule.kind)).unwrap_or_default())),
                    ("drop", or("drop", flag(rule.in_cell_dropdown))),
                    ("blank", or("blank", flag(rule.allow_blank))),
                    ("tell", or("tell", flag(rule.show_input))),
                    ("title", or("title", rule.input_title.clone())),
                    ("words", or("words", rule.input_message.clone())),
                    ("stop", or("stop", flag(rule.show_error))),
                    ("style", or("style", style.into())),
                    ("title2", or("title2", rule.error_title.clone())),
                    ("words2", or("words2", rule.error_message.clone())),
                ];
                Plan::new(phrase("Done"), had.to_vec(), lines).foot("clear", "icons/eraser.svg", phrase("Clear All")).wide(400., 130.)
            }
            "totals" => {
                let (r, header) = self.list_here()?;
                let all = self.columns_of(r, header);
                let mut h = held.cloned().unwrap_or_default();
                if held.is_none() {
                    h.insert("by", col_to_letters(at.col.clamp(r.start.col, r.end.col)));
                    for (k, v) in [("how", "sum"), ("replace", "1"), ("below", if s.summary_below { "1" } else { "" })] {
                        h.insert(k, v.to_string());
                    }
                    let last = all.iter().rev().find(|(l, _)| gridcraft_core::letters_to_col(l).is_some_and(|c| matches!(s.value(CellRef::new(r.start.row + 1, c)), Worth::Number(_)))).or(all.last());
                    if let Some((l, _)) = last {
                        h.insert(key_of(format!("col {l}")), "1".into());
                    }
                }
                let mut lines = vec![line(t("At Each Change In"), vec![pick_of("by", all.clone())]), line(t("Use Function"), vec![pick("how", &SUMS)]), RULE()];
                lines.extend(all.into_iter().take(100).map(|(l, name)| line(name, vec![switch(key_of(format!("col {l}")))])));
                lines.extend([RULE(), line(t("Replace current subtotals"), vec![switch("replace")]), line(t("Page break between groups"), vec![switch("pages")]), line(t("Summary below data"), vec![switch("below")])]);
                let mut plan = Plan::new(phrase("Subtotal"), vec![], lines).foot("remove", "icons/trash.svg", phrase("Remove All")).wide(380., 150.);
                plan.held = h;
                plan
            }
            "paste" => {
                let what = [
                    ("all", phrase("All|paste")),
                    ("formulas", phrase("Formulas")),
                    ("values", phrase("Values")),
                    ("formats", phrase("Formats")),
                    ("comments", phrase("Comments and Notes")),
                    ("validation", phrase("Validation")),
                    ("allExceptBorders", phrase("All except borders")),
                    ("columnWidths", phrase("Column widths")),
                    ("formulasAndNumberFormats", phrase("Formulas and number formats")),
                    ("valuesAndNumberFormats", phrase("Values and number formats")),
                ];
                let how = [("none", phrase("None")), ("add", phrase("Add|figures")), ("subtract", phrase("Subtract")), ("multiply", phrase("Multiply")), ("divide", phrase("Divide"))];
                Plan::new(
                    phrase("Paste"),
                    vec![("what", or("what", "all".into())), ("how", or("how", "none".into())), ("skip", or("skip", String::new())), ("turn", or("turn", String::new()))],
                    vec![line(t("Paste"), vec![pick("what", &what)]), line(t("Operation"), vec![pick("how", &how)]), line(t("Skip Blanks"), vec![switch("skip")]), line(t("Transpose"), vec![switch("turn")])],
                )
                .foot("link", "icons/link.svg", phrase("Paste Link"))
            }
            "page" => {
                let p = &s.print;
                let cm = |v: f32| super::strip::neat(v as f64 * 2.54);
                let fit = or("scaling", if p.fit_to.is_some() { "fit" } else { "scale" }.into());
                let (w, h) = p.fit_to.unwrap_or((1, 1));
                let pages = |n: u16| if n == 0 { String::new() } else { n.to_string() };
                let (head, foot) = (thirds(&p.header), thirds(&p.footer));
                let comments = match p.comments {
                    PrintComments::None => "none",
                    PrintComments::AtEnd => "atEnd",
                    PrintComments::AsDisplayed => "asShown",
                };
                let errors = match p.errors {
                    PrintErrors::Displayed => "shown",
                    PrintErrors::Blank => "blank",
                    PrintErrors::Dash => "dash",
                    PrintErrors::NotAvailable => "na",
                };
                let rows = p.title_rows.map(|(a, z)| format!("{}:{}", a + 1, z + 1)).unwrap_or_default();
                let cols = p.title_cols.map(|(a, z)| format!("{}:{}", col_to_letters(a), col_to_letters(z))).unwrap_or_default();
                let mut had = vec![
                    ("way", or("way", if p.orientation == gridcraft_model::features::Orientation::Landscape { "landscape" } else { "portrait" }.into())),
                    ("paper", or("paper", PAPERS.iter().find(|n| n.eq_ignore_ascii_case(&p.paper)).map_or_else(|| p.paper.clone(), |n| n.to_string()))),
                    ("scaling", fit.clone()),
                    ("scale", or("scale", p.scale.to_string())),
                    ("across", or("across", pages(w))),
                    ("down", or("down", pages(h))),
                    ("first", or("first", p.first_page.map(|n| n.to_string()).unwrap_or_default())),
                    ("center", or("center", flag(p.center_h))),
                    ("middle", or("middle", flag(p.center_v))),
                    ("area", or("area", p.print_area.map(|r| r.a1()).unwrap_or_default())),
                    ("rows", or("rows", rows)),
                    ("cols", or("cols", cols)),
                    ("lines", or("lines", flag(p.gridlines))),
                    ("heads", or("heads", flag(p.headings))),
                    ("gray", or("gray", flag(p.black_and_white))),
                    ("draft", or("draft", flag(p.draft))),
                    ("comments", or("comments", comments.into())),
                    ("errors", or("errors", errors.into())),
                    ("order", or("order", if p.over_then_down { "over" } else { "down" }.into())),
                ];
                let edges = ["left", "right", "top", "bottom", "header", "footer"];
                had.extend(edges.iter().zip(p.margins).map(|(k, v)| (*k, or(k, cm(v)))));
                for (i, k) in ["head0", "head1", "head2"].into_iter().enumerate() {
                    had.push((k, or(k, head[i].clone())));
                }
                for (i, k) in ["foot0", "foot1", "foot2"].into_iter().enumerate() {
                    had.push((k, or(k, foot[i].clone())));
                }
                let cm = |key: &'static str| Part::Field { key, unit: "cm" };
                let mut lines = vec![
                    line(t("Orientation"), vec![pick("way", &[("portrait", phrase("Portrait")), ("landscape", phrase("Landscape"))])]),
                    line(t("Paper Size"), vec![pick_of("paper", PAPERS.iter().map(|n| (n.to_string(), n.to_string())).collect())]),
                    line(t("Scaling"), vec![pick("scaling", &[("scale", phrase("Adjust to")), ("fit", phrase("Fit to"))])]),
                ];
                if fit == "fit" {
                    lines.push(line(t("Pages Wide"), vec![field("across")]));
                    lines.push(line(t("Pages Tall"), vec![field("down")]));
                } else {
                    lines.push(line("", vec![Part::Field { key: "scale", unit: "%" }]));
                }
                lines.extend([
                    line(t("First Page Number"), vec![field("first")]),
                    RULE(),
                    line(format!("{}, {}", t("Left"), t("Right")), vec![cm("left"), cm("right")]),
                    line(format!("{}, {}", t("Top"), t("Bottom")), vec![cm("top"), cm("bottom")]),
                    line(format!("{}, {}", t("Header"), t("Footer")), vec![cm("header"), cm("footer")]),
                    line(t("Center Horizontally on Page"), vec![switch("center")]),
                    line(t("Center Vertically on Page"), vec![switch("middle")]),
                    RULE(),
                    line(t("Header"), vec![field("head0"), field("head1"), field("head2")]),
                    line(t("Footer"), vec![field("foot0"), field("foot1"), field("foot2")]),
                    RULE(),
                    line(t("Print Area"), vec![field("area")]),
                    line(t("Rows to Repeat at Top"), vec![field("rows")]),
                    line(t("Columns to Repeat at Left"), vec![field("cols")]),
                    line(t("Print Gridlines"), vec![switch("lines")]),
                    line(t("Print Headings"), vec![switch("heads")]),
                    line(t("Black and White"), vec![switch("gray")]),
                    line(t("Draft Quality"), vec![switch("draft")]),
                    line(t("Comments and Notes"), vec![pick("comments", &[("none", phrase("None")), ("atEnd", phrase("At end of sheet")), ("asShown", phrase("As displayed on sheet"))])]),
                    line(t("Cell Errors As"), vec![pick("errors", &[("shown", phrase("Displayed")), ("blank", phrase("<blank>")), ("dash", phrase("--|errors")), ("na", phrase("#N/A|errors"))])]),
                    line(t("Page Order"), vec![pick("order", &[("down", phrase("Down, then Over")), ("over", phrase("Over, then Down"))])]),
                ]);
                Plan::new(phrase("Done"), had, lines).wide(460., 170.)
            }
            "names-from" => {
                let on = |k: &str, first: bool| or(k, flag(first));
                Plan::new(
                    phrase("Create|names"),
                    vec![("top", on("top", true)), ("left", on("left", false)), ("bottom", on("bottom", false)), ("right", on("right", false))],
                    vec![line(t("Top Row"), vec![switch("top")]), line(t("Left Column"), vec![switch("left")]), line(t("Bottom Row"), vec![switch("bottom")]), line(t("Right Column"), vec![switch("right")])],
                )
                .wide(280., 150.)
            }
            "edit-ranges" => {
                let shut = s.is_protected();
                let open = |title: &str| b.doc().unlocked_ranges.iter().any(|(sheet, x)| *sheet == s.name && x == title);
                let mut lines: Vec<Line> = vec![];
                for (i, r) in s.edit_ranges.iter().enumerate().take(200) {
                    let mut parts = vec![Part::Said(r.ranges.iter().map(|r| r.a1()).collect::<Vec<_>>().join(", ").into())];
                    if !shut {
                        parts.push(Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete"), live: true });
                    } else if r.password.is_some() {
                        parts.push(Part::Button { act: key_of(format!("open {i}")), icon: "icons/lock-open.svg", words: phrase("Unlock"), live: !open(&r.title) });
                    }
                    lines.push(line(r.title.clone(), parts));
                }
                let h = vec![("name", or("name", String::new())), ("to", or("to", block())), ("password", or("password", String::new()))];
                if shut {
                    lines.push(line(t("Password"), vec![field("password")]));
                    Plan::new(phrase("Done"), h, lines)
                } else {
                    lines.extend([line(t("Title"), vec![field("name")]), line(t("Refers to cells"), vec![field("to")]), line(t("Password (optional)"), vec![field("password")])]);
                    Plan::new(phrase("Add"), h, lines)
                }
                .wide(420., 140.)
            }
            "views" => {
                let writing = or(WRITING, String::new());
                let mut had = vec![("name", or("name", String::new())), (WRITING, writing.clone())];
                let all = gridcraft_xlsx::asides::views(b.wb());
                if let Some((i, n)) = writing.parse::<usize>().ok().and_then(|i| Some((i, all.get(i)?))) {
                    let k = key_of(format!("view {i}"));
                    had.push((k, or(k, n.clone())));
                }
                let mut lines: Vec<Line> = all
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| line(n, vec![Part::Button { act: key_of(format!("show {i}")), icon: "icons/eye.svg", words: phrase("Show"), live: true }, Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete"), live: true }]).written(key_of(format!("write {i}")), key_of(format!("view {i}")), ""))
                    .collect();
                lines.push(line(t("Name"), vec![field("name")]));
                Plan::new(phrase("Add"), had, lines).wide(400., 90.)
            }
            "sheets-in" => {
                let (_, all) = self.bringing.as_ref()?;
                let keys: Vec<&'static str> = (0..all.len()).map(|i| key_of(format!("sheet{i}"))).collect();
                Plan::new(phrase("Import"), keys.iter().map(|k| (*k, or(k, flag(true)))).collect(), all.iter().zip(&keys).map(|(n, k)| line(n.clone(), vec![switch(k)])).collect())
            }
            "names" => {
                let (mut lines, writing) = (vec![], or(WRITING, String::new()));
                let mut had = vec![(WRITING, writing.clone())];
                for (i, n) in b.wb().names.iter().enumerate().filter(|(_, n)| !n.hidden && !n.name.starts_with("_xl") && !n.name.starts_with("_sc_")).take(300) {
                    let scope = n.scope.and_then(|x| b.wb().sheet(x)).map(|s| format!(" ({})", s.name)).unwrap_or_default();
                    let k = key_of(format!("name {i}"));
                    if writing == i.to_string() {
                        had.push((k, or(k, n.name.clone())));
                    }
                    lines.push(line(
                        n.name.clone(),
                        vec![
                            Part::Said(format!("={}", n.formula.trim_start_matches('=')).into()),
                            Part::Button { act: key_of(format!("go {i}")), icon: "icons/arrow-right.svg", words: phrase("Go To"), live: true },
                            Part::Button { act: key_of(format!("edit {i}")), icon: "icons/pencil-simple.svg", words: phrase("Edit…"), live: true },
                            Part::Button { act: key_of(format!("out {i}")), icon: "icons/trash.svg", words: phrase("Delete"), live: true },
                        ],
                    ).written(key_of(format!("write {i}")), k, scope));
                }
                Plan::new(phrase("Close"), had, lines).foot("new", "icons/plus.svg", phrase("New…")).wide(520., 150.)
            }
            "name" => {
                let had = (!topic.words.is_empty()).then(|| b.wb().names.get(topic.at)).flatten();
                let mut scopes = vec![(String::new(), t("Workbook").to_string())];
                scopes.extend(b.wb().sheets.iter().map(|s| (s.name.clone(), s.name.clone())));
                let sheet = s.name.replace('\'', "''");
                let first = format!("='{sheet}'!{}", super::tools::pinned(&block()));
                Plan::new(
                    phrase("Done"),
                    vec![
                        ("name", or("name", had.map(|n| n.name.clone()).unwrap_or_default())),
                        ("scope", or("scope", had.and_then(|n| n.scope).and_then(|x| b.wb().sheet(x)).map(|s| s.name.clone()).unwrap_or_default())),
                        ("note", or("note", had.map(|n| n.comment.clone()).unwrap_or_default())),
                        ("to", or("to", had.map_or(first, |n| format!("={}", n.formula.trim_start_matches('='))))),
                    ],
                    vec![line(t("Name"), vec![field("name")]), Line { off: had.is_some(), ..line(t("Scope"), vec![pick_of("scope", scopes)]) }, line(t("Comment"), vec![field("note")]), line(t("Refers To"), vec![field("to")])],
                )
                .wide(400., 110.)
            }
            "link" => {
                let had = s.hyperlinks.get(&at);
                Plan::new(
                    phrase("Done"),
                    vec![("words", or("words", self.data.says(at.row, at.col))), ("to", or("to", had.map(|l| l.target.clone()).unwrap_or_default())), ("tip", or("tip", had.and_then(|l| l.tooltip.clone()).unwrap_or_default()))],
                    vec![line(t("Text to Display"), vec![field("words")]), line(t("Address|cell"), vec![field("to")]), line(t("ScreenTip"), vec![field("tip")])],
                )
                .foot("remove", "icons/unlink.svg", phrase("Remove Link"))
                .wide(400., 120.)
            }
            _ => return None,
        })
    }

    pub(super) fn answer_form(&mut self, topic: &Topic, act: &'static str, h: &Held, window: &mut Window, cx: &mut Context<Self>) -> Then {
        if topic.kind == "books" {
            return self.answer_books(act, h, window, cx);
        }
        if let Some(then) = self.answer_pivot(topic, act, h, window, cx) {
            return then;
        }
        if let Some(then) = self.answer_more(topic, act, h, window, cx) {
            return then;
        }
        if let Some(then) = self.answer_object(topic, act, h, window, cx).or_else(|| self.answer_control(topic, act, h, cx)).or_else(|| self.answer_turn(topic, act, h, cx)) {
            return then;
        }
        let run = |this: &mut Self, cmd: &str, with: Value, cx: &mut Context<Self>| done(this.run(cmd, with, cx).is_some());
        match topic.kind {
            "sort" => {
                let n = said(h, "count").parse::<usize>().unwrap_or(1);
                let mut next = h.clone();
                let level = |next: &mut Held, from: usize, to: usize| {
                    for w in ["by", "on", "way", "dot", "end", "own"] {
                        let v = h.get(key_of(format!("{w}{from}")) as &str).cloned();
                        match v {
                            Some(v) => next.insert(key_of(format!("{w}{to}")), v),
                            None => next.remove(key_of(format!("{w}{to}")) as &str),
                        };
                    }
                };
                match act {
                    "add" | "copy" => {
                        for w in ["by", "on", "way", "dot", "end", "own"] {
                            next.remove(key_of(format!("{w}{n}")) as &str);
                        }
                        if act == "copy" {
                            level(&mut next, n - 1, n);
                        }
                        next.insert("count", (n + 1).min(64).to_string());
                        return Then::Again(next);
                    }
                    "done" => {}
                    _ => {
                        let (what, i) = act.split_at(act.find(|c: char| c.is_ascii_digit()).unwrap_or(act.len()));
                        let i: usize = i.parse().unwrap_or(0);
                        if what == "up" && i > 0 {
                            level(&mut next, i, i - 1);
                            level(&mut next, i - 1, i);
                        } else if what == "out" && n > 1 {
                            for x in i..n - 1 {
                                level(&mut next, x + 1, x);
                            }
                            next.insert("count", (n - 1).to_string());
                        }
                        return Then::Again(next);
                    }
                }
                let Some((r, _)) = self.list_here() else { return Then::Stay };
                let across = is(h, "across");
                let lists = own_lists();
                let keys: Vec<Value> = (0..n)
                    .map(|i| {
                        let v = |w: &str| said(h, key_of(format!("{w}{i}")));
                        let mut key = json!({});
                        if across {
                            key["row"] = json!(v("by").parse::<u32>().unwrap_or(1));
                        } else {
                            key["column"] = json!(v("by"));
                        }
                        key["by"] = json!(v("on"));
                        if v("on") == "values" {
                            let way = v("way");
                            key["order"] = json!(if way == "desc" { "desc" } else { "asc" });
                            if way == "own" {
                                key["customList"] = json!(parts(v("own")));
                            } else if let Some(l) = way.strip_prefix("list").and_then(|x| x.parse::<usize>().ok()).and_then(|x| lists.get(x)) {
                                key["customList"] = json!(l);
                            }
                        } else {
                            key["order"] = json!(v("end"));
                            key["only"] = match v("dot") {
                                "none" | "" => Value::Null,
                                dot if v("on") == "icon" => json!(dot.rsplit_once(' ').and_then(|d| d.1.parse::<u32>().ok())),
                                dot => json!(format!("#{dot}")),
                            };
                        }
                        key
                    })
                    .collect();
                let mut with = json!({"range": r.a1(), "header": is(h, "header") && !across, "keys": keys, "matchCase": is(h, "case")});
                if across {
                    with["orientation"] = json!("columns");
                }
                run(self, "data.sort", with, cx)
            }
            "protect" | "protect-book" => {
                if said(h, "password") != said(h, "password2") {
                    self.say(t("The passwords are not the same."), cx);
                    return Then::Stay;
                }
                let mut with = json!({});
                if is(h, "password") {
                    with["password"] = json!(said(h, "password"));
                }
                if topic.kind == "protect-book" {
                    with["on"] = json!(true);
                    return run(self, "review.protectWorkbook", with, cx);
                }
                for (key, ..) in LETS {
                    with[key] = json!(is(h, key));
                }
                run(self, "review.protectSheet", with, cx)
            }
            "unlock" => run(self, "review.unprotectSheet", json!({"password": said(h, "password")}), cx),
            "unlock-book" => run(self, "review.protectWorkbook", json!({"on": false, "password": said(h, "password")}), cx),
            "repeated" => {
                let Some((r, _)) = self.list_here() else { return Then::Stay };
                let all: Vec<String> = (r.start.col..=r.end.col).map(col_to_letters).collect();
                if act != "done" {
                    let mut next = h.clone();
                    for l in all {
                        next.insert(key_of(format!("col {l}")), flag(act == "all"));
                    }
                    return Then::Again(next);
                }
                let some: Vec<&String> = all.iter().filter(|l| is(h, key_of(format!("col {l}")))).collect();
                if some.is_empty() {
                    return Then::Stay;
                }
                match self.run("data.removeDuplicates", json!({"range": r.a1(), "header": is(h, "header"), "columns": some}), cx) {
                    Some(out) => {
                        let n = out["removed"].as_u64().unwrap_or(0) as usize;
                        self.tell(if n == 0 { t("No duplicate rows found.").to_string() } else { crate::i18n::count(n, "{n} duplicate row removed.", "{n} duplicate rows removed.") }, cx);
                        Then::Close
                    }
                    None => Then::Stay,
                }
            }
            "cut" => {
                let mut with = cut_with(h);
                with["destination"] = json!(said(h, "to"));
                with["formats"] = json!((0..40).map_while(|i| h.get(key_of(format!("as{i}")) as &str)).collect::<Vec<_>>());
                run(self, "data.textToColumns", with, cx)
            }
            "allow" => {
                if act == "clear" {
                    return run(self, "data.validation", json!({"clear": true}), cx);
                }
                let kind = said(h, "kind");
                let mut one = said(h, "f1").to_string();
                if kind == "list" && !one.starts_with('=') {
                    one = format!("\"{}\"", parts(&one).join(",").replace('"', ""));
                }
                if kind == "custom" && !one.starts_with('=') {
                    one.insert(0, '=');
                }
                let mut with = json!({
                    "type": kind, "operator": said(h, "op"), "formula1": one, "ignoreBlank": is(h, "blank"), "dropdown": is(h, "drop"),
                    "inputTitle": said(h, "title"), "inputMessage": said(h, "words"), "showInput": is(h, "tell"),
                    "errorStyle": said(h, "style"), "errorTitle": said(h, "title2"), "errorMessage": said(h, "words2"), "showError": is(h, "stop"),
                });
                if is(h, "f2") && matches!(said(h, "op"), "between" | "notBetween") {
                    with["formula2"] = json!(said(h, "f2"));
                }
                run(self, "data.validation", with, cx)
            }
            "totals" => {
                let Some((r, _)) = self.list_here() else { return Then::Stay };
                if act == "remove" {
                    return run(self, "data.subtotal", json!({"range": r.a1(), "remove": true}), cx);
                }
                let columns: Vec<String> = (r.start.col..=r.end.col).map(col_to_letters).filter(|l| is(h, key_of(format!("col {l}")))).collect();
                if columns.is_empty() {
                    return Then::Stay;
                }
                let how = said(h, "how");
                run(self, "data.subtotal", self.totals_words(json!({"range": r.a1(), "groupBy": said(h, "by"), "function": how, "columns": columns, "replace": is(h, "replace"), "pageBreaks": is(h, "pages"), "summaryBelow": is(h, "below")}), how), cx)
            }
            "paste" => {
                let mut with = json!({"what": said(h, "what"), "operation": said(h, "how"), "skipBlanks": is(h, "skip"), "transpose": is(h, "turn")});
                if act == "link" {
                    with = json!({"what": "all", "link": true});
                }
                if !self.ours_copied(cx) {
                    self.say(t("What was copied is words alone."), cx);
                    return Then::Stay;
                }
                let ok = self.run("edit.pasteSpecial", with, cx).is_some();
                if ok {
                    self.take_selection();
                }
                done(ok)
            }
            "page" => {
                let inch = |k: &str| figure(h, k).map(|v| v / 2.54);
                let mut with = json!({
                    "orientation": said(h, "way"), "centerH": is(h, "center"), "centerV": is(h, "middle"), "gridlines": is(h, "lines"), "headings": is(h, "heads"),
                    "header": whole([said(h, "head0"), said(h, "head1"), said(h, "head2")]), "footer": whole([said(h, "foot0"), said(h, "foot1"), said(h, "foot2")]),
                    "printArea": said(h, "area"), "titleRows": said(h, "rows"), "titleCols": said(h, "cols"),
                    "firstPage": figure(h, "first").map(|n| n.max(0.) as u64), "overThenDown": said(h, "order") == "over", "blackAndWhite": is(h, "gray"), "draft": is(h, "draft"),
                    "comments": said(h, "comments"), "errors": said(h, "errors"), "margins": {},
                });
                if PAPERS.contains(&said(h, "paper")) {
                    with["paper"] = json!(said(h, "paper"));
                }
                for k in ["left", "right", "top", "bottom", "header", "footer"] {
                    if let Some(v) = inch(k) {
                        with["margins"][k] = json!(v);
                    }
                }
                if said(h, "scaling") == "fit" {
                    with["fitWidth"] = json!(figure(h, "across").unwrap_or(0.).max(0.) as u64);
                    with["fitHeight"] = json!(figure(h, "down").unwrap_or(0.).max(0.) as u64);
                } else {
                    with["fitToPage"] = json!(false);
                    with["scale"] = json!(figure(h, "scale").unwrap_or(100.).clamp(10., 400.) as u64);
                }
                run(self, "pageLayout.pageSetup", with, cx)
            }
            "names-from" => run(self, "formulas.createFromSelection", json!({"top": is(h, "top"), "left": is(h, "left"), "bottom": is(h, "bottom"), "right": is(h, "right")}), cx),
            "names" => {
                let told = |me: &Self, i: usize| me.data.book().and_then(|b| b.wb().names.get(i).map(|n| (n.clone(), n.scope.and_then(|x| b.wb().sheet(x)).map_or("Workbook".to_string(), |s| s.name.clone()))));
                // The one pressed on is known by its name, since another written over may put them in another order.
                let mut on = act.split_once(' ').and_then(|(w, i)| Some((w, told(self, i.parse().ok()?)?)));
                // A name being written is taken with whatever is pressed.
                if let Some((i, to)) = written_in(h, "name") {
                    if let Some((n, scope)) = told(self, i).filter(|(n, _)| !to.is_empty() && n.name != to) {
                        let done = self.run("formulas.defineName", json!({"name": to, "oldName": n.name, "refersTo": format!("={}", n.formula.trim_start_matches('=')), "comment": n.comment, "scope": scope, "oldScope": scope}), cx).is_some();
                        if let Some((_, (on, _))) = on.as_mut().filter(|(_, (on, _))| done && on.name == n.name && on.scope == n.scope) {
                            on.name = to;
                        }
                    }
                    if act == "done" {
                        return Then::Again(unwritten(h));
                    }
                }
                let h = &unwritten(h);
                let Some((what, (n, scope))) = on else {
                    return if act == "new" { Then::On(Topic::of("name")) } else { Then::Close };
                };
                let Some(i) = self.data.book().and_then(|b| b.wb().names.iter().position(|x| x.name == n.name && x.scope == n.scope)) else { return Then::Stay };
                let name = n.name;
                match what {
                    "write" => writes(h, i),
                    "edit" => Then::On(Topic { kind: "name", at: i, words: name }),
                    "go" => {
                        crate::ribbon::Ribbon::command(self, "edit.goTo", json!({ "reference": name }), cx);
                        Then::Close
                    }
                    _ => {
                        self.run("formulas.deleteName", json!({"name": name, "scope": scope}), cx);
                        Then::Again(h.clone())
                    }
                }
            }
            "name" => {
                if !is(h, "name") || !is(h, "to") {
                    return Then::Stay;
                }
                let scope = if is(h, "scope") { said(h, "scope") } else { "Workbook" };
                let mut with = json!({"name": said(h, "name"), "refersTo": said(h, "to"), "comment": said(h, "note"), "scope": scope});
                if !topic.words.is_empty() {
                    with["oldName"] = json!(topic.words);
                    with["oldScope"] = json!(scope);
                }
                run(self, "formulas.defineName", with, cx)
            }
            "edit-ranges" => {
                let Some((shut, titles)) = self.data.book().map(|b| (b.sheet().is_protected(), b.sheet().edit_ranges.iter().map(|r| r.title.clone()).collect::<Vec<_>>())) else { return Then::Close };
                let with = match act.split_once(' ').and_then(|(w, i)| Some((w, titles.get(i.parse::<usize>().ok()?)?.clone()))) {
                    Some(("open", title)) => json!({"action": "unlock", "title": title, "password": said(h, "password")}),
                    Some((_, title)) => json!({"action": "delete", "title": title}),
                    None if shut => return Then::Close,
                    None if !is(h, "to") => return Then::Stay,
                    None => json!({"action": "add", "title": said(h, "name"), "range": said(h, "to"), "password": said(h, "password")}),
                };
                if self.run("review.allowEditRanges", with, cx).is_none() {
                    return Then::Stay;
                }
                Then::On(Topic::of("edit-ranges"))
            }
            "views" => {
                if let Some((i, to)) = written_in(h, "view") {
                    let was = self.data.book().and_then(|b| gridcraft_xlsx::asides::views(b.wb()).get(i).cloned());
                    if let Some(was) = was.filter(|was| !to.is_empty() && *was != to) {
                        self.rename_view(&was, &to, cx);
                    }
                    if act == "done" {
                        return Then::Again(unwritten(h));
                    }
                }
                let h = &unwritten(h);
                let Some((what, i)) = act.split_once(' ').and_then(|(w, i)| Some((w, i.parse::<usize>().ok()?))) else {
                    if !is(h, "name") {
                        return Then::Stay;
                    }
                    self.run("view.saveView", json!({"name": said(h, "name"), "zoom": self.zoom * 100.}), cx);
                    return Then::On(Topic::of("views"));
                };
                let Some(name) = self.data.book().and_then(|b| gridcraft_xlsx::asides::views(b.wb()).get(i).cloned()) else { return Then::Stay };
                if what == "write" {
                    return writes(h, i);
                }
                if what == "out" {
                    self.run("view.dropView", json!({"name": name}), cx);
                    return Then::On(Topic::of("views"));
                }
                self.show_view(&name, cx);
                Then::Close
            }
            "sheets-in" => {
                let Some((path, all)) = self.bringing.clone() else { return Then::Close };
                let want: Vec<String> = all.into_iter().enumerate().filter(|(i, _)| is(h, key_of(format!("sheet{i}")))).map(|x| x.1).collect();
                if want.is_empty() {
                    return Then::Stay;
                }
                if self.run("data.fromWorkbook", json!({"path": path, "sheets": want}), cx).is_some() {
                    self.landed(cx);
                }
                Then::Close
            }
            "link" => {
                if act == "remove" || !is(h, "to") {
                    return run(self, "insert.link", json!({"remove": true}), cx);
                }
                let mut with = json!({"target": super::tools::address(said(h, "to")), "tooltip": said(h, "tip")});
                let at = self.at_now();
                if is(h, "words") && said(h, "words") != self.data.says(at.row, at.col) {
                    with["text"] = json!(said(h, "words"));
                }
                run(self, "insert.link", with, cx)
            }
            _ => Then::Close,
        }
    }

    /// What the rows of totals are called, in the person's language.
    pub(super) fn totals_words(&self, mut with: Value, how: &str) -> Value {
        let word = if how == "sum" { t("Total") } else { SUMS.iter().find(|s| s.0 == how).map_or(t("Total"), |s| t(s.1)) };
        with["label"] = json!(tf("{group} {total}|subtotal", &[("total", &word)]));
        with["grandLabel"] = json!(if how == "sum" { t("Grand Total").to_string() } else { tf("Grand {total}|subtotal", &[("total", &word)]) });
        with
    }

    /// Whether what is on the clipboard was copied here.
    pub(super) fn ours_copied(&self, cx: &App) -> bool {
        cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| t == self.copied_text)
    }
}

fn piece_kinds() -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = vec![("general".into(), t("General").into()), ("text".into(), t("Text").into())];
    all.extend(["MDY", "DMY", "YMD", "MYD", "DYM", "YDM"].map(|o| (o.to_string(), format!("{} ({o})", t("Date")))));
    all.push(("skip".into(), t("Do not import column (skip)").into()));
    all
}

/// How the words are cut, as the engine is told it.
fn cut_with(h: &Held) -> Value {
    if said(h, "how") == "fixed" {
        let at: Vec<u64> = parts(said(h, "breaks")).iter().flat_map(|w| w.split_whitespace()).filter_map(|w| w.parse().ok()).collect();
        return json!({ "fixedWidths": at });
    }
    let marks: Vec<&str> = [("tab", "\t"), ("semi", ";"), ("comma", ","), ("space", " ")].iter().filter(|(k, _)| is(h, k)).map(|x| x.1).collect();
    let quote = if said(h, "quote") == "none" { "" } else { said(h, "quote") };
    let mut with = json!({"delimiters": marks, "treatConsecutive": is(h, "one"), "textQualifier": quote});
    if is(h, "other") {
        with["other"] = json!(said(h, "other"));
    }
    with
}

const ALLOWS: [(&str, &str); 8] = [
    ("any", phrase("Any Value")),
    ("whole", phrase("Whole Number")),
    ("decimal", phrase("Decimal")),
    ("list", phrase("List|allowed")),
    ("date", phrase("Date")),
    ("time", phrase("Time")),
    ("textLength", phrase("Text Length")),
    ("custom", phrase("Custom")),
];

pub(super) const OPS: [(&str, &str); 8] = [
    ("between", phrase("between")),
    ("notBetween", phrase("not between")),
    ("equal", phrase("equal to")),
    ("notEqual", phrase("not equal to")),
    ("greater", phrase("greater than")),
    ("less", phrase("less than")),
    ("greaterOrEqual", phrase("greater than or equal to")),
    ("lessOrEqual", phrase("less than or equal to")),
];

fn kind_key(k: ValidationKind) -> &'static str {
    match k {
        ValidationKind::Any => "any",
        ValidationKind::Whole => "whole",
        ValidationKind::Decimal => "decimal",
        ValidationKind::List => "list",
        ValidationKind::Date => "date",
        ValidationKind::Time => "time",
        ValidationKind::TextLength => "textLength",
        ValidationKind::Custom => "custom",
    }
}

pub(super) fn op_key(o: CfOperator) -> &'static str {
    match o {
        CfOperator::Between => "between",
        CfOperator::NotBetween => "notBetween",
        CfOperator::Equal => "equal",
        CfOperator::NotEqual => "notEqual",
        CfOperator::Greater => "greater",
        CfOperator::Less => "less",
        CfOperator::GreaterOrEqual => "greaterOrEqual",
        CfOperator::LessOrEqual => "lessOrEqual",
    }
}

pub(super) fn op_of(key: &str) -> CfOperator {
    match key {
        "between" => CfOperator::Between,
        "notBetween" => CfOperator::NotBetween,
        "notEqual" => CfOperator::NotEqual,
        "greater" => CfOperator::Greater,
        "less" => CfOperator::Less,
        "greaterOrEqual" => CfOperator::GreaterOrEqual,
        "lessOrEqual" => CfOperator::LessOrEqual,
        _ => CfOperator::Equal,
    }
}

/// A rule's formula as it is typed: a list of words without its quotes, a day as a day.
fn shown_formula(f: &str, kind: ValidationKind) -> String {
    let f = f.trim();
    match kind {
        ValidationKind::List if f.starts_with('"') => f.trim_matches('"').replace(',', ", "),
        ValidationKind::List | ValidationKind::Custom => if f.is_empty() || f.starts_with('=') { f.to_string() } else { format!("={f}") },
        ValidationKind::Date | ValidationKind::Time => match f.parse::<f64>() {
            Ok(n) => gridcraft_numfmt::format_value(&Worth::Number(n), &gridcraft_numfmt::NumberFormat::parse(if kind == ValidationKind::Date { "yyyy-mm-dd" } else { "h:mm:ss" }), Default::default()).text,
            Err(_) if f.is_empty() || f.starts_with('=') => f.to_string(),
            Err(_) => format!("={f}"),
        },
        _ => if f.is_empty() || f.starts_with('=') || f.parse::<f64>().is_ok() { f.to_string() } else { format!("={f}") },
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_ends_of_a_page_are_three_parts_and_one_again() {
        for all in ["&LUnits&CPage &P of &N&R&D", "&CPage &P", "&R&\"Arial,Bold\"&12Words"] {
            let p = thirds(all);
            assert_eq!(whole([&p[0], &p[1], &p[2]]), all);
        }
        assert_eq!(thirds("Plain")[1], "Plain");
    }

    #[test]
    fn a_view_of_another_name_is_the_same_view() {
        let mut wb = gridcraft_model::Workbook::new();
        Arc::make_mut(&mut wb.sheets[0]).show_gridlines = false;
        gridcraft_xlsx::asides::save_view(&mut wb, "Wide & \"long\"", None);
        gridcraft_xlsx::asides::save_view(&mut wb, "Other", None);
        assert!(view_called(&mut wb, "Wide & \"long\"", "Mine <1>"));
        assert_eq!(gridcraft_xlsx::asides::views(&wb).iter().filter(|v| *v == "Mine <1>").count(), 1);
        assert!(!view_called(&mut wb, "Wide & \"long\"", "x"));
        Arc::make_mut(&mut wb.sheets[0]).show_gridlines = true;
        assert!(gridcraft_xlsx::asides::show_view(&mut wb, "Mine <1>") && !wb.sheets[0].show_gridlines);
    }

    /// A name written over is told by its place, and no other field of the card goes with it.
    #[test]
    fn one_name_of_a_list_is_written_at_a_time() {
        let mut h = Held::from([("name", "New".to_string()), (WRITING, "3".into())]);
        h.insert(key_of("view 3".into()), " Wide ".into());
        assert_eq!(written_in(&h, "view"), Some((3, "Wide".into())));
        assert_eq!(written_in(&h, "scene"), None);
        let done = unwritten(&h);
        assert_eq!((done.get("name").map(String::as_str), done.contains_key("view 3"), written_in(&done, "view")), (Some("New"), false, None));
        let Then::Again(on) = writes(&h, 1) else { panic!() };
        assert_eq!((said(&on, WRITING), on.contains_key("view 3")), ("1", false));
    }
}
