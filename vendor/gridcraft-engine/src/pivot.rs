//! PivotTables: reading the source list, grouping and aggregating, laying out the report and
//! writing it onto the sheet as static, styled cells.
//!
//! Behaviour follows Excel's documented PivotTable model (rows/columns/values/filters areas,
//! Compact/Outline/Tabular layouts, subtotals, grand totals, show-values-as); the code and the
//! look (our own palette) are original.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use gridcraft_core::date::datetime_from_serial;
use gridcraft_core::{CellError, CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value};
use gridcraft_model::*;

use crate::pivot_calc::CalcSet;

/// Largest source block read (cells).
pub const MAX_SOURCE_CELLS: u64 = 10_000_000;
/// Largest report written (cells).
pub const MAX_OUTPUT_CELLS: u64 = 2_000_000;
/// Most fields in the Rows plus Columns areas.
pub const MAX_AXIS_FIELDS: usize = 32;
/// Most fields in the Values area.
pub const MAX_VALUE_FIELDS: usize = 256;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// ---------------------------------------------------------------- source

/// The source list: header names, per-column number formats and the records.
#[derive(Clone, Debug)]
pub struct Source {
    pub sheet: usize,
    pub range: RangeRef,
    pub headers: Vec<String>,
    pub formats: Vec<String>,
    /// Every non-blank value in the column is a number.
    pub numeric: Vec<bool>,
    /// Numeric with a date number format.
    pub dates: Vec<bool>,
    pub rows: Vec<Vec<Value>>,
}

impl Source {
    pub fn col(&self, name: &str) -> Option<usize> {
        self.headers.iter().position(|h| h.eq_ignore_ascii_case(name))
    }
}

/// `'My Sheet'!A1` → (`Some("My Sheet")`, `A1`).
fn split_sheet(r: &str) -> (Option<String>, &str) {
    match r.rsplit_once('!') {
        Some((sh, body)) => (Some(sh.trim_matches('\'').replace("''", "'")), body),
        None => (None, r),
    }
}

/// Quotes a sheet name for a reference when needed.
pub fn quote_sheet(name: &str) -> String {
    if !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && !name.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Absolute reference text for a range on a sheet: `Sheet1!$A$1:$E$20`.
pub fn range_text(sheet_name: &str, r: RangeRef) -> String {
    let abs = |c: CellRef| format!("${}${}", gridcraft_core::col_to_letters(c.col), c.row as u64 + 1);
    format!("{}!{}:{}", quote_sheet(sheet_name), abs(r.start), abs(r.end))
}

/// Resolves source text (range, table name or defined name) to (sheet, range including header).
pub fn resolve_source(wb: &Workbook, text: &str, default_sheet: usize) -> Result<(usize, RangeRef), String> {
    resolve_inner(wb, text, default_sheet, 0)
}

fn resolve_inner(wb: &Workbook, text: &str, default_sheet: usize, depth: u32) -> Result<(usize, RangeRef), String> {
    const INVALID: &str = "The reference isn't valid.";
    let t = text.trim().trim_start_matches('=').trim();
    if t.is_empty() || depth > 4 {
        return Err(INVALID.into());
    }
    if let Some((si, ti)) = wb.table(t)
        && let Some(tb) = wb.sheet(si).and_then(|s| s.tables.get(ti))
    {
        if !tb.header_row {
            return Err("The table needs a header row to be used as a PivotTable source.".into());
        }
        let end_row = tb.range.end.row.saturating_sub(tb.totals_row as u32).max(tb.range.start.row);
        return Ok((si, RangeRef::new(tb.range.start, CellRef::new(end_row, tb.range.end.col))));
    }
    let (sheet, body) = split_sheet(t);
    if let Some(r) = RangeRef::parse(body) {
        let si = match sheet {
            Some(n) => wb.sheet_index(&n).ok_or_else(|| INVALID.to_string())?,
            None => default_sheet,
        };
        let sh = wb.sheet(si).ok_or_else(|| INVALID.to_string())?;
        let r = if r.is_full_cols() || r.is_full_rows() {
            let used = sh.used_range().ok_or_else(|| INVALID.to_string())?;
            r.intersection(&used).ok_or_else(|| INVALID.to_string())?
        } else {
            r
        };
        return Ok((si, r));
    }
    if sheet.is_none()
        && let Some(n) = wb.name(t, default_sheet)
    {
        let f = n.formula.clone();
        return resolve_inner(wb, &f, default_sheet, depth + 1);
    }
    Err(INVALID.into())
}

const FIELD_NAME_ERR: &str =
    "The PivotTable field name is not valid. To create a PivotTable, you must use data that is organized as a list with labeled columns.";

/// Reads the source list.
pub fn read_source(wb: &Workbook, text: &str, default_sheet: usize) -> Result<Source, String> {
    let (si, r) = resolve_source(wb, text, default_sheet)?;
    let sh = wb.sheet(si).ok_or("The reference isn't valid.")?;
    if r.count() > MAX_SOURCE_CELLS {
        return Err("The source range is too large for a PivotTable.".into());
    }
    let mut headers: Vec<String> = Vec::new();
    // Names taken so far (lower-case), and the next suffix to try for each repeated header, so
    // that thousands of equal headers don't take cubic time.
    let mut taken: HashSet<String> = HashSet::new();
    let mut next_suffix: HashMap<String, usize> = HashMap::new();
    let mut formats = Vec::new();
    for c in r.start.col..=r.end.col {
        let h = crate::display::cell_text(wb, sh, CellRef::new(r.start.row, c)).trim().to_string();
        if h.is_empty() {
            return Err(FIELD_NAME_ERR.into());
        }
        let key = h.to_ascii_lowercase();
        let mut n = h.clone();
        let mut k = next_suffix.get(&key).copied().unwrap_or(2);
        while taken.contains(&n.to_ascii_lowercase()) {
            n = format!("{h}{k}");
            k += 1;
        }
        next_suffix.insert(key, k);
        taken.insert(n.to_ascii_lowercase());
        headers.push(n);
        let fmt = if r.end.row > r.start.row {
            wb.styles.get(sh.style_id(CellRef::new(r.start.row + 1, c))).num_fmt.as_str().to_string()
        } else {
            "General".into()
        };
        formats.push(fmt);
    }
    let w = headers.len();
    let mut rows = Vec::new();
    let mut numeric = vec![true; w];
    let mut any = vec![false; w];
    if r.end.row > r.start.row {
        for row in r.start.row + 1..=r.end.row {
            let rec: Vec<Value> = (r.start.col..=r.end.col).map(|c| sh.value(CellRef::new(row, c)).scalar()).collect();
            if rec.iter().all(Value::is_empty) {
                continue;
            }
            for (i, v) in rec.iter().enumerate() {
                if !v.is_empty() {
                    if let Some(a) = any.get_mut(i) {
                        *a = true;
                    }
                    if !v.is_number()
                        && let Some(n) = numeric.get_mut(i)
                    {
                        *n = false;
                    }
                }
            }
            rows.push(rec);
        }
    }
    for (n, a) in numeric.iter_mut().zip(any.iter()) {
        *n = *n && *a;
    }
    let dates = numeric.iter().zip(formats.iter()).map(|(n, f)| *n && crate::display::number_format(f).is_date()).collect();
    Ok(Source { sheet: si, range: r, headers, formats, numeric, dates, rows })
}

// ---------------------------------------------------------------- items

/// How a field's values are put together: a part of the date, or runs of numbers. (Studio addition.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grp {
    pub date: PivotDateGroup,
    /// From, to and by how much.
    pub runs: Option<(f64, f64, f64)>,
}

impl From<PivotDateGroup> for Grp {
    fn from(date: PivotDateGroup) -> Grp {
        Grp { date, runs: None }
    }
}

/// The grouping of a field on an axis, its open ends taken from the column. (Studio addition.)
pub fn group_of(f: &PivotField, src: &Source, col: usize) -> Grp {
    let runs = f.runs.filter(|r| r.by > 0. && r.by.is_finite()).map(|r| {
        let all = || src.rows.iter().filter_map(|rec| match rec.get(col) {
            Some(Value::Number(n)) => Some(*n),
            _ => None,
        });
        let start = r.start.unwrap_or_else(|| all().fold(f64::INFINITY, f64::min));
        let end = r.end.unwrap_or_else(|| all().fold(f64::NEG_INFINITY, f64::max));
        if start.is_finite() && end.is_finite() { (start, end.max(start), r.by) } else { (0., 0., r.by) }
    });
    Grp { date: f.date_group, runs }
}

/// What a run of numbers is called, with its place: whole numbers end before the next run begins. (Studio addition.)
pub fn run_label(n: f64, (start, end, by): (f64, f64, f64)) -> (String, f64) {
    let say = |v: f64| gridcraft_core::number_to_text(v);
    if n < start {
        return (format!("<{}", say(start)), f64::NEG_INFINITY);
    }
    if n > end {
        return (format!(">{}", say(end)), f64::INFINITY);
    }
    let whole = start.fract() == 0. && end.fract() == 0. && by.fract() == 0.;
    let mut k = ((n - start) / by).floor();
    // The last run holds the end itself.
    if !whole && k > 0. && n == end && start + k * by >= end {
        k -= 1.;
    }
    let a = start + k * by;
    let b = if whole { a + by - 1. } else { a + by };
    (if a == b { say(a) } else { format!("{}-{}", say(a), say(b)) }, a)
}

fn hour_said(h: u32) -> String {
    format!("{} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// The words the report is written with, in the language of who reads it. (Studio addition.)
static SAID: std::sync::RwLock<Option<fn(&str) -> String>> = std::sync::RwLock::new(None);

pub fn say_with(how: fn(&str) -> String) {
    if let Ok(mut said) = SAID.write() {
        *said = Some(how);
    }
}

fn say(en: &str) -> String {
    SAID.read().ok().and_then(|s| *s).map_or_else(|| en.to_string(), |how| how(en))
}

pub(crate) fn say_of(en: &str, name: &str) -> String {
    say(en).replace("{name}", name)
}

#[derive(Clone, Debug)]
struct Item {
    value: Value,
    label: String,
    class: u8,
    num: f64,
    text: String,
    first: usize,
    /// The value is a number shown with the source format.
    formatted: bool,
}

#[derive(Default)]
struct FieldItems {
    items: Vec<Item>,
    index: HashMap<String, u32>,
}

fn cmp_items(a: &Item, b: &Item) -> Ordering {
    a.class.cmp(&b.class).then(a.num.total_cmp(&b.num)).then_with(|| a.text.cmp(&b.text))
}

/// (identity key, item) for a source value under a field's date grouping.
fn make_item(wb: &Workbook, v: &Value, group: Grp, fmt: &str, first: usize) -> (String, Item) {
    let it = |value: Value, label: String, class: u8, num: f64, formatted: bool| Item {
        text: label.to_lowercase(),
        value,
        label,
        class,
        num,
        first,
        formatted,
    };
    match v {
        Value::Empty => ("b".into(), it(Value::text("(blank)"), "(blank)".into(), 4, 0.0, false)),
        Value::Number(n) => {
            if let Some(runs) = group.runs {
                let (label, at) = run_label(*n, runs);
                return (format!("r{}", at.to_bits()), it(Value::text(label.as_str()), label, 0, at, false));
            }
            if group.date != PivotDateGroup::None
                && let Some(dt) = datetime_from_serial(wb.date_system, *n)
            {
                let mon = MONTHS.get(dt.month.saturating_sub(1) as usize).copied().unwrap_or("Jan");
                let (label, key) = match group.date {
                    PivotDateGroup::Hours => (hour_said(dt.hour), dt.hour as f64),
                    PivotDateGroup::Minutes => (format!(":{:02}", dt.minute), dt.minute as f64),
                    PivotDateGroup::Seconds => (format!(":{:02}", dt.second), dt.second as f64),
                    PivotDateGroup::Years => (dt.year.to_string(), dt.year as f64),
                    PivotDateGroup::Quarters => {
                        let q = (dt.month.saturating_sub(1)) / 3 + 1;
                        (format!("Qtr{q}"), q as f64)
                    }
                    PivotDateGroup::Months => (mon.to_string(), dt.month as f64),
                    _ => (format!("{}-{mon}", dt.day), (dt.month * 100 + dt.day) as f64),
                };
                return (format!("g{key}"), it(Value::text(label.as_str()), label, 0, key, false));
            }
            let label = crate::display::format(v, fmt, wb).text;
            (format!("n{}", n.to_bits()), it(v.clone(), label, 0, *n, true))
        }
        Value::Text(t) => (format!("t{}", t.to_lowercase()), it(v.clone(), t.to_string(), 1, 0.0, false)),
        Value::Bool(b) => {
            let l = if *b { "TRUE" } else { "FALSE" };
            (format!("l{l}"), it(Value::Bool(*b), l.into(), 2, *b as u8 as f64, false))
        }
        Value::Error(e) => (format!("e{}", e.as_str()), it(v.clone(), e.as_str().into(), 3, 0.0, false)),
        Value::Array(_) => make_item(wb, &v.scalar(), group, fmt, first),
    }
}

impl FieldItems {
    fn intern(&mut self, wb: &Workbook, v: &Value, group: Grp, fmt: &str, first: usize) -> u32 {
        let (key, item) = make_item(wb, v, group, fmt, first);
        if let Some(i) = self.index.get(&key) {
            return *i;
        }
        let i = self.items.len() as u32;
        self.items.push(item);
        self.index.insert(key, i);
        i
    }
    fn get(&self, i: u32) -> Option<&Item> {
        self.items.get(i as usize)
    }
    fn label(&self, i: u32) -> String {
        self.get(i).map(|x| x.label.clone()).unwrap_or_default()
    }
}

/// The label of a source value under a date grouping (for filters and field lists).
pub fn item_label(wb: &Workbook, v: &Value, group: impl Into<Grp>, fmt: &str) -> String {
    make_item(wb, v, group.into(), fmt, 0).1.label
}

/// Distinct item labels of a source column, sorted like the field list shows them.
pub fn distinct_labels(wb: &Workbook, src: &Source, col: usize, group: impl Into<Grp>, limit: usize) -> Vec<String> {
    let mut fi = FieldItems::default();
    let group = group.into();
    let fmt = src.formats.get(col).map(String::as_str).unwrap_or("General");
    for (i, r) in src.rows.iter().enumerate() {
        if let Some(v) = r.get(col) {
            fi.intern(wb, v, group, fmt, i);
        }
        if fi.items.len() > 100_000 {
            break;
        }
    }
    let mut items = fi.items;
    items.sort_by(cmp_items);
    items.into_iter().take(limit).map(|i| i.label).collect()
}

// ---------------------------------------------------------------- aggregation

#[derive(Clone, Debug, Default)]
struct Acc {
    count: u64,
    nums: u64,
    sum: f64,
    prod: f64,
    min: f64,
    max: f64,
    mean: f64,
    m2: f64,
    err: Option<CellError>,
}

impl Acc {
    fn add(&mut self, v: &Value) {
        match v {
            Value::Empty => {}
            Value::Number(n) => {
                let n = *n;
                self.count += 1;
                self.nums += 1;
                self.sum += n;
                if self.nums == 1 {
                    self.prod = n;
                    self.min = n;
                    self.max = n;
                } else {
                    self.prod *= n;
                    self.min = self.min.min(n);
                    self.max = self.max.max(n);
                }
                let d = n - self.mean;
                self.mean += d / self.nums as f64;
                self.m2 += d * (n - self.mean);
            }
            Value::Error(e) => {
                self.count += 1;
                if self.err.is_none() {
                    self.err = Some(*e);
                }
            }
            _ => self.count += 1,
        }
    }
    fn result(&self, f: PivotFunc) -> Value {
        let n = self.nums as f64;
        match f {
            PivotFunc::Count => return Value::number(self.count as f64),
            PivotFunc::CountNumbers => return Value::number(n),
            _ => {}
        }
        if let Some(e) = self.err {
            return Value::Error(e);
        }
        let div0 = Value::Error(CellError::Div0);
        match f {
            PivotFunc::Sum => Value::number(self.sum),
            PivotFunc::Average => {
                if self.nums == 0 {
                    div0
                } else {
                    Value::number(self.sum / n)
                }
            }
            PivotFunc::Max => Value::number(if self.nums == 0 { 0.0 } else { self.max }),
            PivotFunc::Min => Value::number(if self.nums == 0 { 0.0 } else { self.min }),
            PivotFunc::Product => Value::number(if self.nums == 0 { 0.0 } else { self.prod }),
            PivotFunc::StdDev | PivotFunc::Var => {
                if self.nums < 2 {
                    div0
                } else {
                    let var = (self.m2 / (n - 1.0)).max(0.0);
                    Value::number(if f == PivotFunc::Var { var } else { var.sqrt() })
                }
            }
            PivotFunc::StdDevP | PivotFunc::VarP => {
                if self.nums < 1 {
                    div0
                } else {
                    let var = (self.m2 / n).max(0.0);
                    Value::number(if f == PivotFunc::VarP { var } else { var.sqrt() })
                }
            }
            PivotFunc::Count | PivotFunc::CountNumbers => Value::Empty,
        }
    }
}

/// Excel's caption verb for a function ("Sum of Sales").
pub fn func_caption(f: PivotFunc) -> &'static str {
    match f {
        PivotFunc::Sum => "Sum",
        PivotFunc::Count => "Count",
        PivotFunc::Average => "Average",
        PivotFunc::Max => "Max",
        PivotFunc::Min => "Min",
        PivotFunc::Product => "Product",
        PivotFunc::CountNumbers => "Count Numbers",
        PivotFunc::StdDev => "StdDev",
        PivotFunc::StdDevP => "StdDevp",
        PivotFunc::Var => "Var",
        PivotFunc::VarP => "Varp",
    }
}

// ---------------------------------------------------------------- trees

#[derive(Clone, Debug)]
struct Node {
    item: u32,
    children: Vec<Node>,
}

fn build_tree(paths: &[&[u32]], depth: usize, fields: &[&PivotField], items: &[FieldItems]) -> Vec<Node> {
    let (Some(field), Some(fi)) = (fields.get(depth), items.get(depth)) else { return vec![] };
    let mut order: Vec<u32> = Vec::new();
    let mut groups: HashMap<u32, Vec<&[u32]>> = HashMap::new();
    for p in paths {
        if let Some(&it) = p.get(depth) {
            let g = groups.entry(it).or_default();
            if g.is_empty() {
                order.push(it);
            }
            g.push(p);
        }
    }
    let mut nodes: Vec<Node> = order
        .into_iter()
        .map(|it| {
            let ps = groups.remove(&it).unwrap_or_default();
            Node { item: it, children: build_tree(&ps, depth + 1, fields, items) }
        })
        .collect();
    let by = |a: &Node, b: &Node| match (fi.get(a.item), fi.get(b.item)) {
        (Some(x), Some(y)) => match field.sort {
            PivotSort::Asc => cmp_items(x, y),
            PivotSort::Desc => cmp_items(y, x),
            PivotSort::None => x.first.cmp(&y.first),
        },
        _ => Ordering::Equal,
    };
    nodes.sort_by(by);
    nodes
}

fn is_collapsed(field: &PivotField, label: &str) -> bool {
    field.collapsed_items.iter().any(|c| c.eq_ignore_ascii_case(label))
}

fn collect_siblings(nodes: &[Node], prefix: &mut Vec<u32>, out: &mut HashMap<Vec<u32>, Vec<u32>>) {
    out.insert(prefix.clone(), nodes.iter().map(|n| n.item).collect());
    for n in nodes {
        prefix.push(n.item);
        collect_siblings(&n.children, prefix, out);
        prefix.pop();
    }
}

// ---------------------------------------------------------------- output

/// What a report cell is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum CellKind {
    Empty,
    Header,
    RowLabel,
    ColLabel,
    Data,
    Subtotal,
    GrandTotal,
    Filter,
    Placeholder,
}

/// What a report row is (for row-wide styling).
/// An item of the report that can be folded, by its cell from the top left. (Studio addition.)
#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub row: u32,
    pub col: u32,
    /// The field, by its place among the rows or the columns.
    pub field: usize,
    pub across: bool,
    pub label: String,
    pub folded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum RowKind {
    Filter,
    Blank,
    Header,
    /// Item row; `true` for a parent item (bold).
    Item(bool),
    Subtotal,
    Grand,
    Placeholder,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutCell {
    pub value: Value,
    pub kind: CellKind,
    pub indent: u8,
    pub num_fmt: Option<String>,
}

impl OutCell {
    fn empty() -> OutCell {
        OutCell { value: Value::Empty, kind: CellKind::Empty, indent: 0, num_fmt: None }
    }
}

/// A computed report: a dense grid relative to its top-left, with row kinds.
#[derive(Clone, Debug)]
pub struct Output {
    pub grid: Vec<Vec<OutCell>>,
    pub row_kinds: Vec<RowKind>,
    /// Rows above the body (report filters plus a blank row).
    pub body_offset: u32,
    pub width: u32,
    /// Grid rows of the innermost (or collapsed) items: a PivotChart's categories.
    pub chart_rows: Vec<u32>,
    /// Grid columns of item (not total) values with their series names: a PivotChart's series.
    pub chart_cols: Vec<(u32, String)>,
    /// Grid column holding the innermost row labels (`None` without row fields).
    pub label_col: Option<u32>,
    /// What can be folded, and the items each row and each column stands for, outer first; none where it is no figure's. (Studio addition.)
    pub folds: Vec<Fold>,
    pub row_items: Vec<Option<Vec<String>>>,
    pub col_items: Vec<Option<Vec<String>>>,
}

impl Output {
    pub fn height(&self) -> u32 {
        self.grid.len() as u32
    }
    /// Value at (row, col) relative to the top-left.
    pub fn value(&self, r: usize, c: usize) -> Value {
        self.grid.get(r).and_then(|row| row.get(c)).map(|x| x.value.clone()).unwrap_or_default()
    }
}

struct Grid {
    rows: Vec<Vec<OutCell>>,
    kinds: Vec<RowKind>,
    width: usize,
}

impl Grid {
    fn push_row(&mut self, kind: RowKind) -> Result<usize, String> {
        if (self.rows.len() as u64 + 1) * self.width.max(1) as u64 > MAX_OUTPUT_CELLS || self.rows.len() as u64 >= MAX_ROWS as u64 {
            return Err("The PivotTable report is too large.".into());
        }
        self.rows.push(vec![OutCell::empty(); self.width]);
        self.kinds.push(kind);
        Ok(self.rows.len() - 1)
    }
    fn set(&mut self, r: usize, c: usize, value: Value, kind: CellKind, indent: u8, fmt: Option<String>) {
        if let Some(cell) = self.rows.get_mut(r).and_then(|row| row.get_mut(c)) {
            *cell = OutCell { value, kind, indent, num_fmt: fmt };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Item(bool),
    Subtotal,
    Grand,
    Blank,
}

struct Line {
    kind: LineKind,
    /// A category of a PivotChart: an innermost (or collapsed) item.
    leaf: bool,
    path: Vec<u32>,
    values: bool,
    /// (column, value, indent, number format)
    labels: Vec<(usize, Value, u8, Option<String>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColKind {
    Leaf,
    Subtotal,
    Grand,
}

struct ColSpec {
    kind: ColKind,
    path: Vec<u32>,
}

struct Ctx<'a> {
    pt: &'a PivotTable,
    rows: Vec<&'a PivotField>,
    row_items: Vec<FieldItems>,
    row_fmts: Vec<String>,
}

impl Ctx<'_> {
    fn label_cell(&self, depth: usize, item: u32) -> (Value, Option<String>, String) {
        let Some(it) = self.row_items.get(depth).and_then(|fi| fi.get(item)) else { return (Value::Empty, None, String::new()) };
        let fmt = if it.formatted { self.row_fmts.get(depth).cloned() } else { None };
        (it.value.clone(), fmt, it.label.clone())
    }

    fn flatten(&self, nodes: &[Node], depth: usize, prefix: &mut Vec<u32>, out: &mut Vec<Line>) {
        let n = self.rows.len();
        let outline = self.pt.layout == PivotLayout::Outline;
        for node in nodes {
            if depth + 1 < n && self.pt.blank_rows && out.last().is_some_and(|l| l.kind != LineKind::Blank) {
                out.push(Line { kind: LineKind::Blank, leaf: false, path: vec![], values: false, labels: vec![] });
            }
            prefix.push(node.item);
            let (v, fmt, label) = self.label_cell(depth, node.item);
            let (col, indent) = if outline { (depth, 0) } else { (0, depth.min(250) as u8) };
            let collapsed = depth + 1 < n && self.rows.get(depth).is_some_and(|f| is_collapsed(f, &label));
            if depth + 1 >= n || collapsed || node.children.is_empty() {
                out.push(Line {
                    kind: LineKind::Item(depth + 1 < n),
                    leaf: true,
                    path: prefix.clone(),
                    values: true,
                    labels: vec![(col, v, indent, fmt)],
                });
            } else {
                let top = self.pt.subtotals && self.pt.subtotals_top;
                out.push(Line { kind: LineKind::Item(true), leaf: false, path: prefix.clone(), values: top, labels: vec![(col, v, indent, fmt)] });
                self.flatten(&node.children, depth + 1, prefix, out);
                if self.pt.subtotals && !self.pt.subtotals_top {
                    out.push(Line {
                        kind: LineKind::Subtotal,
                        leaf: false,
                        path: prefix.clone(),
                        values: true,
                        labels: vec![(col, Value::text(say_of("{name} Total", &label)), indent, None)],
                    });
                }
            }
            prefix.pop();
        }
    }

    fn flatten_tabular(
        &self,
        nodes: &[Node],
        depth: usize,
        prefix: &mut Vec<u32>,
        pending: &[(usize, Value, u8, Option<String>)],
        out: &mut Vec<Line>,
    ) {
        let n = self.rows.len();
        for (i, node) in nodes.iter().enumerate() {
            if i > 0 && depth + 1 < n && self.pt.blank_rows && out.last().is_some_and(|l| l.kind != LineKind::Blank) {
                out.push(Line { kind: LineKind::Blank, leaf: false, path: vec![], values: false, labels: vec![] });
            }
            prefix.push(node.item);
            let (v, fmt, label) = self.label_cell(depth, node.item);
            let mut labels: Vec<(usize, Value, u8, Option<String>)> = if i == 0 { pending.to_vec() } else { vec![] };
            labels.push((depth, v, 0, fmt));
            let collapsed = depth + 1 < n && self.rows.get(depth).is_some_and(|f| is_collapsed(f, &label));
            if depth + 1 >= n || collapsed || node.children.is_empty() {
                out.push(Line { kind: LineKind::Item(false), leaf: true, path: prefix.clone(), values: true, labels });
            } else {
                self.flatten_tabular(&node.children, depth + 1, prefix, &labels, out);
                if self.pt.subtotals {
                    out.push(Line {
                        kind: LineKind::Subtotal,
                        leaf: false,
                        path: prefix.clone(),
                        values: true,
                        labels: vec![(depth, Value::text(say_of("{name} Total", &label)), 0, None)],
                    });
                }
            }
            prefix.pop();
        }
    }
}

fn flatten_cols(
    nodes: &[Node],
    depth: usize,
    fields: &[&PivotField],
    items: &[FieldItems],
    subtotals: bool,
    prefix: &mut Vec<u32>,
    out: &mut Vec<ColSpec>,
) {
    let n = fields.len();
    for node in nodes {
        prefix.push(node.item);
        let label = items.get(depth).map(|fi| fi.label(node.item)).unwrap_or_default();
        let collapsed = depth + 1 < n && fields.get(depth).is_some_and(|f| is_collapsed(f, &label));
        if depth + 1 >= n || collapsed || node.children.is_empty() {
            out.push(ColSpec { kind: ColKind::Leaf, path: prefix.clone() });
        } else {
            flatten_cols(&node.children, depth + 1, fields, items, subtotals, prefix, out);
            if subtotals {
                out.push(ColSpec { kind: ColKind::Subtotal, path: prefix.clone() });
            }
        }
        prefix.pop();
    }
}

type AggMap = HashMap<(Vec<u32>, Vec<u32>), Vec<Acc>>;

/// Where a value field's numbers come from.
#[derive(Clone, Copy)]
enum ValSrc {
    /// A source column.
    Col(usize),
    /// A calculated field (index into the PivotTable's calculated fields).
    Calc(usize),
}

/// Computes a PivotTable report from the workbook.
pub fn compute(wb: &Workbook, pt: &PivotTable, pivot_sheet: usize) -> Result<Output, String> {
    let src = read_source(wb, &pt.source, pivot_sheet)?;
    let fmt_of = |c: usize| src.formats.get(c).cloned().unwrap_or_else(|| "General".into());
    let rows: Vec<(usize, &PivotField)> = pt.rows.iter().filter_map(|f| src.col(&f.source_col).map(|c| (c, f))).collect();
    let cols: Vec<(usize, &PivotField)> = pt.columns.iter().filter_map(|f| src.col(&f.source_col).map(|c| (c, f))).collect();
    // Value fields: a source column, or a calculated field evaluated on sums (see `pivot_calc`).
    let calc = CalcSet::new(pt, &src.headers);
    let vals: Vec<(ValSrc, &PivotValue)> = pt
        .values
        .iter()
        .filter_map(|v| match src.col(&v.source_col) {
            Some(c) => Some((ValSrc::Col(c), v)),
            None => calc.index(&v.source_col).map(|i| (ValSrc::Calc(i), v)),
        })
        .collect();
    // Source columns summed for the calculated fields, accumulated after the value fields.
    let mut extra: Vec<usize> = Vec::new();
    for (vs, _) in &vals {
        if let ValSrc::Calc(i) = vs {
            for name in calc.source_refs(*i) {
                if let Some(c) = src.col(&name)
                    && !extra.contains(&c)
                {
                    extra.push(c);
                }
            }
        }
    }
    if rows.len() + cols.len() > MAX_AXIS_FIELDS {
        return Err(format!("A PivotTable can have at most {MAX_AXIS_FIELDS} row and column fields."));
    }
    if vals.len() > MAX_VALUE_FIELDS {
        return Err(format!("A PivotTable can have at most {MAX_VALUE_FIELDS} value fields."));
    }
    let axis_group = |name: &str| -> Option<Grp> {
        pt.rows.iter().chain(pt.columns.iter()).find(|f| f.source_col.eq_ignore_ascii_case(name)).and_then(|f| Some(group_of(f, &src, src.col(&f.source_col)?)))
    };
    let row_groups: Vec<Grp> = rows.iter().map(|(c, f)| group_of(f, &src, *c)).collect();
    let col_groups: Vec<Grp> = cols.iter().map(|(c, f)| group_of(f, &src, *c)).collect();
    // (column, filter, grouping used for labels, shown as a report filter)
    let filters: Vec<(usize, &PivotFilter, Grp, bool)> = pt
        .filters
        .iter()
        .filter_map(|f| {
            let c = src.col(&f.source_col)?;
            let g = axis_group(&f.source_col);
            Some((c, f, g.unwrap_or_default(), g.is_none() && !f.aside))
        })
        .collect();
    let shown_filters: Vec<&(usize, &PivotFilter, Grp, bool)> = filters.iter().filter(|f| f.3).collect();

    let k = vals.len();
    let empty = rows.is_empty() && cols.is_empty() && vals.is_empty();

    // ---- aggregate
    let mut row_items: Vec<FieldItems> = rows.iter().map(|_| FieldItems::default()).collect();
    let mut col_items: Vec<FieldItems> = cols.iter().map(|_| FieldItems::default()).collect();
    let mut aggs: AggMap = HashMap::new();
    let mut row_set: HashSet<Vec<u32>> = HashSet::new();
    let mut col_set: HashSet<Vec<u32>> = HashSet::new();
    let filter_fmts: Vec<String> = filters.iter().map(|f| fmt_of(f.0)).collect();
    let row_fmts: Vec<String> = rows.iter().map(|(c, _)| fmt_of(*c)).collect();
    let col_fmts: Vec<String> = cols.iter().map(|(c, _)| fmt_of(*c)).collect();
    // The items a value or a top-ten rule of a field leaves out, by the items they stand under: found one field at a time from the outermost, each over what the ones before let through. (Studio addition, and the loop.)
    let mut cut: [HashSet<Vec<u32>>; 2] = Default::default();
    let mut rules = filters.iter().filter_map(|(c, f, _, _)| Some((*c, f.rule.as_ref().filter(|r| !matches!(r, PivotRule::Label { .. } | PivotRule::Dates { .. }))?))).collect::<Vec<_>>();
    rules.sort_by_key(|(c, _)| rows.iter().chain(cols.iter()).position(|(x, _)| x == c));
    let mut rules = rules.into_iter();
    loop {
    aggs.clear();
    row_set.clear();
    col_set.clear();
    'rec: for (ri, rec) in src.rows.iter().enumerate() {
        for ((c, f, g, _), fmt) in filters.iter().zip(filter_fmts.iter()) {
            if let Some(sel) = &f.selected {
                let label = item_label(wb, rec.get(*c).unwrap_or(&Value::Empty), *g, fmt);
                if !sel.iter().any(|s| s.eq_ignore_ascii_case(&label)) {
                    continue 'rec;
                }
            }
            if let Some(PivotRule::Dates { from, to }) = &f.rule {
                match rec.get(*c) {
                    Some(Value::Number(n)) if (*from..=*to).contains(&n.floor()) => {}
                    _ => continue 'rec,
                }
            }
            if let Some(PivotRule::Label { op, a, b }) = &f.rule {
                let v = rec.get(*c).unwrap_or(&Value::Empty);
                let label = item_label(wb, v, *g, fmt);
                let n = if *g == Grp::default() { v.as_f64() } else { None };
                if !label_ok(&label, n, op, a, b) {
                    continue 'rec;
                }
            }
        }
        if empty {
            continue;
        }
        let mut rp = Vec::with_capacity(rows.len());
        for ((((c, _), g), fi), fmt) in rows.iter().zip(&row_groups).zip(row_items.iter_mut()).zip(row_fmts.iter()) {
            rp.push(fi.intern(wb, rec.get(*c).unwrap_or(&Value::Empty), *g, fmt, ri));
        }
        let mut cp = Vec::with_capacity(cols.len());
        for ((((c, _), g), fi), fmt) in cols.iter().zip(&col_groups).zip(col_items.iter_mut()).zip(col_fmts.iter()) {
            cp.push(fi.intern(wb, rec.get(*c).unwrap_or(&Value::Empty), *g, fmt, ri));
        }
        if (1..=rp.len()).any(|n| cut[0].contains(&rp[..n])) || (1..=cp.len()).any(|n| cut[1].contains(&cp[..n])) {
            continue;
        }
        for a in 0..=rp.len() {
            for b in 0..=cp.len() {
                let e = aggs.entry((rp[..a].to_vec(), cp[..b].to_vec())).or_insert_with(|| vec![Acc::default(); k + extra.len()]);
                for (acc, (vs, _)) in e.iter_mut().zip(vals.iter()) {
                    if let ValSrc::Col(c) = vs {
                        acc.add(rec.get(*c).unwrap_or(&Value::Empty));
                    }
                }
                for (acc, c) in e.iter_mut().skip(k).zip(extra.iter()) {
                    acc.add(rec.get(*c).unwrap_or(&Value::Empty));
                }
            }
        }
        row_set.insert(rp);
        col_set.insert(cp);
        if aggs.len() > 5_000_000 {
            return Err("The PivotTable report is too large.".into());
        }
    }
    let Some((c, rule)) = rules.next() else { break };
    let Some((across, depth)) = rows.iter().position(|(x, _)| *x == c).map(|d| (false, d)).or_else(|| cols.iter().position(|(x, _)| *x == c).map(|d| (true, d))) else { continue };
    let figure = |path: &[u32], value: &str| -> f64 {
        let Some(vi) = vals.iter().position(|(_, v)| v.name.eq_ignore_ascii_case(value)).or((k > 0).then_some(0)) else { return 0. };
        let accs = if across { aggs.get(&(vec![], path.to_vec())) } else { aggs.get(&(path.to_vec(), vec![])) };
        match (accs, vals.get(vi)) {
            (Some(a), Some((ValSrc::Col(_), v))) => a.get(vi).and_then(|x| x.result(v.func).as_f64()).unwrap_or(0.),
            (Some(a), Some((ValSrc::Calc(i), _))) => {
                let sum = |name: &str| src.col(name).and_then(|c| extra.iter().position(|x| *x == c)).and_then(|j| a.get(k + j)).map(|x| x.result(PivotFunc::Sum)).unwrap_or(Value::Number(0.));
                calc.value(wb, *i, &sum).as_f64().unwrap_or(0.)
            }
            _ => 0.,
        }
    };
    let set = if across { &col_set } else { &row_set };
    let mut under: HashMap<Vec<u32>, Vec<u32>> = HashMap::new();
    for p in set {
        if let Some(item) = p.get(depth) {
            let list = under.entry(p[..depth].to_vec()).or_default();
            if !list.contains(item) {
                list.push(*item);
            }
        }
    }
    let mut gone: Vec<Vec<u32>> = vec![];
    for (parent, items) in under {
        let at = |i: u32| parent.iter().copied().chain([i]).collect::<Vec<u32>>();
        match rule {
            PivotRule::Label { .. } | PivotRule::Dates { .. } => {}
            PivotRule::Value { op, value, a, b } => gone.extend(items.iter().filter(|i| !value_ok(figure(&at(**i), value), op, *a, *b)).map(|i| at(*i))),
            PivotRule::Top { bottom, how, n, value } => {
                let mut all: Vec<(u32, f64)> = items.iter().map(|i| (*i, figure(&at(*i), value))).collect();
                all.sort_by(|x, y| if *bottom { x.1.total_cmp(&y.1) } else { y.1.total_cmp(&x.1) });
                let total: f64 = all.iter().map(|x| x.1).sum();
                let mut kept = 0usize;
                let mut run = 0.;
                match how {
                    // Two alike at the edge both stay.
                    PivotTop::Items => {
                        kept = (*n as usize).min(all.len());
                        while kept > 0 && kept < all.len() && all[kept].1 == all[kept - 1].1 {
                            kept += 1;
                        }
                    }
                    PivotTop::Percent | PivotTop::Sum => {
                        let want = if *how == PivotTop::Sum { *n } else { total * n / 100. };
                        while kept < all.len() && run < want {
                            run += all[kept].1;
                            kept += 1;
                        }
                    }
                }
                gone.extend(all.iter().skip(kept).map(|x| at(x.0)));
            }
        }
    }
    cut[usize::from(across)].extend(gone);
    }

    // ---- axes
    let row_fields: Vec<&PivotField> = rows.iter().map(|(_, f)| *f).collect();
    let col_fields: Vec<&PivotField> = cols.iter().map(|(_, f)| *f).collect();
    let row_paths: Vec<&[u32]> = row_set.iter().map(Vec::as_slice).collect();
    let col_paths: Vec<&[u32]> = col_set.iter().map(Vec::as_slice).collect();
    let mut row_tree = build_tree(&row_paths, 0, &row_fields, &row_items);
    let mut col_tree = build_tree(&col_paths, 0, &col_fields, &col_items);
    // A field in the order of one of the figures. (Studio addition.)
    let total_at = |rp: &[u32], cp: &[u32], value: &str| -> f64 {
        let vi = vals.iter().position(|(_, v)| v.name.eq_ignore_ascii_case(value)).unwrap_or(0);
        match (aggs.get(&(rp.to_vec(), cp.to_vec())), vals.get(vi)) {
            (Some(a), Some((ValSrc::Col(_), v))) => a.get(vi).and_then(|x| x.result(v.func).as_f64()).unwrap_or(0.),
            _ => 0.,
        }
    };
    by_figure(&mut row_tree, &row_fields, 0, &mut vec![], &|p, v| total_at(p, &[], v));
    by_figure(&mut col_tree, &col_fields, 0, &mut vec![], &|p, v| total_at(&[], p, v));
    let mut siblings: HashMap<Vec<u32>, Vec<u32>> = HashMap::new();
    collect_siblings(&row_tree, &mut Vec::new(), &mut siblings);
    let mut col_siblings: HashMap<Vec<u32>, Vec<u32>> = HashMap::new();
    collect_siblings(&col_tree, &mut Vec::new(), &mut col_siblings);

    let ctx = Ctx { pt, rows: row_fields.clone(), row_items, row_fmts: row_fmts.clone() };
    let mut lines: Vec<Line> = Vec::new();
    if rows.is_empty() {
        lines.push(Line { kind: LineKind::Item(false), leaf: true, path: vec![], values: true, labels: vec![] });
    } else {
        if pt.layout == PivotLayout::Tabular {
            ctx.flatten_tabular(&row_tree, 0, &mut Vec::new(), &[], &mut lines);
        } else {
            ctx.flatten(&row_tree, 0, &mut Vec::new(), &mut lines);
        }
        if pt.blank_rows && rows.len() > 1 {
            lines.push(Line { kind: LineKind::Blank, leaf: false, path: vec![], values: false, labels: vec![] });
        }
        if pt.grand_totals_cols {
            lines.push(Line {
                kind: LineKind::Grand,
                leaf: false,
                path: vec![],
                values: true,
                labels: vec![(0, Value::text(say("Grand Total")), 0, None)],
            });
        }
    }
    let mut specs: Vec<ColSpec> = Vec::new();
    if cols.is_empty() {
        specs.push(ColSpec { kind: ColKind::Leaf, path: vec![] });
    } else {
        flatten_cols(&col_tree, 0, &col_fields, &col_items, pt.subtotals, &mut Vec::new(), &mut specs);
        if pt.grand_totals_rows {
            specs.push(ColSpec { kind: ColKind::Grand, path: vec![] });
        }
    }
    let mut data_cols: Vec<(usize, Option<usize>)> = Vec::new();
    for (si, _) in specs.iter().enumerate() {
        if k == 0 {
            if !cols.is_empty() {
                data_cols.push((si, None));
            }
        } else {
            for vi in 0..k {
                data_cols.push((si, Some(vi)));
            }
        }
        if data_cols.len() > MAX_COLS as usize {
            return Err("The PivotTable report will not fit on the sheet.".into());
        }
    }

    let compact = pt.layout == PivotLayout::Compact;
    let l = if rows.is_empty() && cols.is_empty() {
        0
    } else if compact {
        1
    } else {
        rows.len().max(1)
    };
    let mut width = l + data_cols.len();
    if !shown_filters.is_empty() {
        width = width.max(2);
    }
    if empty {
        width = width.max(1);
    }
    let width = width.max(1);
    let mut g = Grid { rows: vec![], kinds: vec![], width };

    // ---- report filters
    for (c, f, _, _) in &shown_filters {
        let r = g.push_row(RowKind::Filter)?;
        let name = src.headers.get(*c).cloned().unwrap_or_default();
        let shown = match &f.selected {
            None => say("(All)"),
            Some(v) if v.len() == 1 => v.first().cloned().unwrap_or_default(),
            Some(_) => say("(Multiple Items)"),
        };
        g.set(r, 0, Value::text(name), CellKind::Filter, 0, None);
        g.set(r, 1, Value::text(shown), CellKind::Filter, 0, None);
    }
    if !shown_filters.is_empty() {
        g.push_row(RowKind::Blank)?;
    }
    let body_offset = g.rows.len() as u32;

    if empty {
        let r = g.push_row(RowKind::Placeholder)?;
        g.set(r, 0, Value::text(format!("{} — choose fields", pt.name)), CellKind::Placeholder, 0, None);
        return Ok(Output {
            width: g.width as u32,
            grid: g.rows,
            row_kinds: g.kinds,
            body_offset,
            chart_rows: vec![],
            chart_cols: vec![],
            label_col: None,
            folds: vec![],
            row_items: vec![],
            col_items: vec![],
        });
    }

    let val_name = |vi: usize| vals.get(vi).map(|(_, v)| v.name.clone()).unwrap_or_default();
    let headers_on = pt.show_headers;
    let row_header = |g: &mut Grid, r: usize| {
        if rows.is_empty() || !headers_on {
            return;
        }
        if compact {
            g.set(r, 0, Value::text(say("Row Labels")), CellKind::Header, 0, None);
        } else {
            for (i, f) in row_fields.iter().enumerate() {
                g.set(r, i, Value::text(field_said(f, &row_fields)), CellKind::Header, 0, None);
            }
        }
    };

    // ---- header rows
    if cols.is_empty() {
        let r = g.push_row(RowKind::Header)?;
        row_header(&mut g, r);
        for (j, (_, vi)) in data_cols.iter().enumerate() {
            if let Some(vi) = vi {
                g.set(r, l + j, Value::text(val_name(*vi)), CellKind::Header, 0, None);
            }
        }
    } else {
        let cap = g.push_row(RowKind::Header)?;
        if l > 0 && k == 1 {
            g.set(cap, 0, Value::text(val_name(0)), CellKind::Header, 0, None);
        }
        if headers_on {
            let caption = if compact { say("Column Labels") } else { col_fields.first().map(|f| field_said(f, &col_fields)).unwrap_or_default() };
            g.set(cap, l, Value::text(caption), CellKind::Header, 0, None);
        }
        let levels = cols.len() + usize::from(k > 1);
        let first_level = g.rows.len();
        for _ in 0..levels {
            g.push_row(RowKind::Header)?;
        }
        let mut prev: Option<&ColSpec> = None;
        for (j, (si, vi)) in data_cols.iter().enumerate() {
            let Some(spec) = specs.get(*si) else { continue };
            let c = l + j;
            match spec.kind {
                ColKind::Leaf => {
                    for (lv, &it) in spec.path.iter().enumerate() {
                        let same = prev.is_some_and(|p| p.kind != ColKind::Grand && p.path.get(..=lv) == spec.path.get(..=lv));
                        if !same {
                            let Some(item) = col_items.get(lv).and_then(|fi| fi.get(it)) else { continue };
                            let fmt = if item.formatted { cols.get(lv).map(|(cc, _)| fmt_of(*cc)) } else { None };
                            g.set(first_level + lv, c, item.value.clone(), CellKind::ColLabel, 0, fmt);
                        }
                    }
                    if k > 1
                        && let Some(vi) = vi
                    {
                        g.set(first_level + cols.len(), c, Value::text(val_name(*vi)), CellKind::ColLabel, 0, None);
                    }
                }
                ColKind::Subtotal => {
                    let lv = spec.path.len().saturating_sub(1);
                    let label = spec.path.last().and_then(|it| col_items.get(lv).map(|fi| fi.label(*it))).unwrap_or_default();
                    let text = match vi {
                        Some(vi) if k > 1 => format!("{label} {}", val_name(*vi)),
                        _ => say_of("{name} Total", &label),
                    };
                    g.set(first_level + lv, c, Value::text(text), CellKind::ColLabel, 0, None);
                }
                ColKind::Grand => {
                    let text = match vi {
                        Some(vi) if k > 1 => say_of("Total {name}", &val_name(*vi)),
                        _ => say("Grand Total"),
                    };
                    g.set(first_level, c, Value::text(text), CellKind::ColLabel, 0, None);
                }
            }
            prev = Some(spec);
        }
        let last = g.rows.len() - 1;
        row_header(&mut g, last);
    }

    // ---- body
    let get = |rp: &[u32], cp: &[u32], vi: usize| -> Option<Value> {
        let (vs, v) = vals.get(vi)?;
        let accs = aggs.get(&(rp.to_vec(), cp.to_vec()))?;
        match vs {
            ValSrc::Col(_) => accs.get(vi).map(|a| a.result(v.func)),
            ValSrc::Calc(i) => {
                let sum = |name: &str| -> Value {
                    src.col(name)
                        .and_then(|c| extra.iter().position(|x| *x == c))
                        .and_then(|j| accs.get(k + j))
                        .map(|a| a.result(PivotFunc::Sum))
                        .unwrap_or(Value::Number(0.0))
                };
                Some(calc.value(wb, *i, &sum))
            }
        }
    };
    let num = |v: &Option<Value>| v.as_ref().and_then(Value::as_f64);
    let ratio = |a: Value, b: Option<Value>| -> Value {
        match (a, b) {
            (Value::Error(e), _) => Value::Error(e),
            (_, Some(Value::Error(e))) => Value::Error(e),
            (Value::Number(x), Some(Value::Number(y))) => {
                if y == 0.0 {
                    Value::Error(CellError::Div0)
                } else {
                    Value::number(x / y)
                }
            }
            (v, _) => v,
        }
    };
    let data_fmt: Vec<Option<String>> = vals
        .iter()
        .map(|(vs, v)| match v.show_as {
            PivotShowAs::PercentOfGrandTotal
            | PivotShowAs::PercentOfColumnTotal
            | PivotShowAs::PercentOfRowTotal
            | PivotShowAs::PercentOf
            | PivotShowAs::PercentDifferenceFrom
            | PivotShowAs::PercentOfParentRowTotal
            | PivotShowAs::PercentOfParentColumnTotal
            | PivotShowAs::PercentOfParentTotal
            | PivotShowAs::PercentRunningTotal => Some(v.number_format.clone().unwrap_or_else(|| "0.00%".into())),
            PivotShowAs::Rank | PivotShowAs::RankSmallest | PivotShowAs::Index => v.number_format.clone(),
            _ => v.number_format.clone().or_else(|| match v.func {
                PivotFunc::Count | PivotFunc::CountNumbers => None,
                _ => {
                    let f = match vs {
                        ValSrc::Col(c) => fmt_of(*c),
                        ValSrc::Calc(_) => "General".to_string(),
                    };
                    (f != "General").then_some(f)
                }
            }),
        })
        .collect();
    let mut chart_rows: Vec<u32> = Vec::new();
    let chart_cols: Vec<(u32, String)> = data_cols
        .iter()
        .enumerate()
        .filter_map(|(j, (si, vi))| {
            let spec = specs.get(*si)?;
            if spec.kind != ColKind::Leaf {
                return None;
            }
            let mut parts: Vec<String> =
                spec.path.iter().enumerate().map(|(lv, it)| col_items.get(lv).map(|fi| fi.label(*it)).unwrap_or_default()).collect();
            if let Some(vi) = vi
                && (k > 1 || parts.is_empty())
            {
                parts.push(val_name(*vi));
            }
            Some(((l + j) as u32, parts.join(" - ")))
        })
        .filter(|_| k > 0)
        .collect();
    let label_col = if rows.is_empty() {
        None
    } else if compact {
        Some(0)
    } else {
        Some(rows.len().saturating_sub(1) as u32)
    };
    // The items each row and each column stands for, and what can be folded. (Studio addition.)
    let said = |path: &[u32], items: &[FieldItems]| path.iter().enumerate().map(|(d, i)| items.get(d).map(|fi| fi.label(*i)).unwrap_or_default()).collect::<Vec<String>>();
    let mut row_said: Vec<Option<Vec<String>>> = vec![None; g.rows.len()];
    let mut col_said: Vec<Option<Vec<String>>> = vec![None; l];
    col_said.extend(data_cols.iter().map(|(si, vi)| vi.and(specs.get(*si)).map(|s| said(&s.path, &col_items))));
    let mut folds: Vec<Fold> = vec![];
    if !cols.is_empty() {
        let first = g.rows.len() - (cols.len() + usize::from(k > 1));
        let mut seen: HashSet<Vec<u32>> = HashSet::new();
        for (j, (si, _)) in data_cols.iter().enumerate() {
            let Some(spec) = specs.get(*si).filter(|s| s.kind == ColKind::Leaf) else { continue };
            for d in 0..spec.path.len().min(cols.len().saturating_sub(1)) {
                if seen.insert(spec.path[..=d].to_vec()) {
                    let label = col_items.get(d).map(|fi| fi.label(spec.path[d])).unwrap_or_default();
                    let folded = col_fields.get(d).is_some_and(|f| is_collapsed(f, &label));
                    folds.push(Fold { row: (first + d) as u32, col: (l + j) as u32, field: d, across: true, label, folded });
                }
            }
        }
    }
    for line in &lines {
        if line.kind == LineKind::Blank {
            g.push_row(RowKind::Blank)?;
            row_said.push(None);
            continue;
        }
        let rk = match line.kind {
            LineKind::Blank => RowKind::Blank,
            LineKind::Item(b) => RowKind::Item(b),
            LineKind::Subtotal => RowKind::Subtotal,
            LineKind::Grand => RowKind::Grand,
        };
        let ck = match line.kind {
            LineKind::Item(_) | LineKind::Blank => (CellKind::RowLabel, CellKind::Data),
            LineKind::Subtotal => (CellKind::Subtotal, CellKind::Subtotal),
            LineKind::Grand => (CellKind::GrandTotal, CellKind::GrandTotal),
        };
        let r = g.push_row(rk)?;
        if line.leaf && k > 0 {
            chart_rows.push(r as u32);
        }
        for (c, v, indent, fmt) in &line.labels {
            g.set(r, *c, v.clone(), ck.0, *indent, fmt.clone());
        }
        let rp = line.path.as_slice();
        if matches!(line.kind, LineKind::Item(_)) {
            let had: Vec<usize> = line.labels.iter().map(|x| x.0).collect();
            for d in 0..rp.len() {
                let here = if compact { d + 1 == rp.len() } else { had.contains(&d) };
                if !compact && !here && pt.repeat_labels {
                    let (v, fmt, _) = ctx.label_cell(d, rp[d]);
                    g.set(r, d, v, ck.0, 0, fmt);
                }
                if here && d + 1 < rows.len() {
                    let label = ctx.row_items.get(d).map(|fi| fi.label(rp[d])).unwrap_or_default();
                    let folded = row_fields.get(d).is_some_and(|f| is_collapsed(f, &label));
                    folds.push(Fold { row: r as u32, col: if compact { 0 } else { d as u32 }, field: d, across: false, label, folded });
                }
            }
        }
        row_said.push(line.values.then(|| said(rp, &ctx.row_items)));
        if !line.values {
            continue;
        }
        for (j, (si, vi)) in data_cols.iter().enumerate() {
            let (Some(spec), Some(vi)) = (specs.get(*si), vi) else { continue };
            let Some((_, vdef)) = vals.get(*vi) else { continue };
            let cp = spec.path.as_slice();
            let Some(raw) = get(rp, cp, *vi) else {
                if let Some(words) = &pt.empty_text {
                    g.set(r, l + j, Value::text(words.as_str()), ck.1, 0, None);
                }
                continue;
            };
            // Where the field it goes along stands, and its other items beside this one. (Studio addition, with what uses it.)
            let along = match &vdef.base_field {
                Some(f) => row_fields.iter().position(|x| x.source_col.eq_ignore_ascii_case(f)).map(|d| (false, d)).or_else(|| col_fields.iter().position(|x| x.source_col.eq_ignore_ascii_case(f)).map(|d| (true, d))),
                None if !rows.is_empty() => Some((false, if vdef.show_as == PivotShowAs::Rank || vdef.show_as == PivotShowAs::RankSmallest { rp.len().saturating_sub(1) } else { 0 })),
                None if !cols.is_empty() => Some((true, 0)),
                None => None,
            };
            let beside: Vec<u32> = along
                .and_then(|(across, d)| {
                    let path = if across { cp } else { rp };
                    let map = if across { &col_siblings } else { &siblings };
                    path.get(d)?;
                    map.get(&path[..d])
                })
                .cloned()
                .unwrap_or_default();
            let me = along.and_then(|(across, d)| if across { cp } else { rp }.get(d).copied());
            let other = |item: u32| -> Option<Value> {
                let (across, d) = along?;
                let mut p = if across { cp.to_vec() } else { rp.to_vec() };
                *p.get_mut(d)? = item;
                if across { get(rp, &p, *vi) } else { get(&p, cp, *vi) }
            };
            let base: Option<u32> = me.and_then(|me| {
                let at = beside.iter().position(|x| *x == me)?;
                match &vdef.base_item {
                    PivotBase::Previous => beside.get(at.checked_sub(1)?).copied(),
                    PivotBase::Next => beside.get(at + 1).copied(),
                    PivotBase::Item(name) => {
                        let (across, d) = along?;
                        let items = if across { col_items.get(d) } else { ctx.row_items.get(d) }?;
                        beside.iter().copied().find(|i| items.label(*i).eq_ignore_ascii_case(name))
                    }
                }
            });
            let running = || -> Option<f64> {
                let me = me?;
                let mut acc = 0.0;
                for it in &beside {
                    acc += num(&other(*it)).unwrap_or(0.0);
                    if *it == me {
                        break;
                    }
                }
                Some(acc)
            };
            let shown = match vdef.show_as {
                PivotShowAs::Normal => raw,
                PivotShowAs::PercentOf => match (me, base) {
                    (None, _) => Value::Empty,
                    (Some(_), Some(b)) => match other(b) {
                        Some(b) => ratio(raw, Some(b)),
                        None => Value::Error(CellError::Null),
                    },
                    // The first has none before it, and is all of itself.
                    (Some(_), None) if !matches!(vdef.base_item, PivotBase::Item(_)) => Value::number(1.),
                    _ => Value::Error(CellError::NA),
                },
                PivotShowAs::DifferenceFrom | PivotShowAs::PercentDifferenceFrom => match (me, base) {
                    (Some(m), Some(b)) if m != b => {
                        let b = other(b).and_then(|v| v.as_f64()).unwrap_or(0.);
                        match (raw.as_f64(), vdef.show_as) {
                            (Some(x), PivotShowAs::DifferenceFrom) => Value::number(x - b),
                            (Some(_), _) if b == 0. => Value::Error(CellError::Null),
                            (Some(x), _) => Value::number((x - b) / b),
                            _ => raw,
                        }
                    }
                    _ => Value::Empty,
                },
                PivotShowAs::PercentOfParentRowTotal => ratio(raw, get(&rp[..rp.len().saturating_sub(1)], cp, *vi)),
                PivotShowAs::PercentOfParentColumnTotal => ratio(raw, get(rp, &cp[..cp.len().saturating_sub(1)], *vi)),
                PivotShowAs::PercentOfParentTotal => match along {
                    Some((false, d)) if rp.len() > d => ratio(raw, get(&rp[..=d], cp, *vi)),
                    Some((true, d)) if cp.len() > d => ratio(raw, get(rp, &cp[..=d], *vi)),
                    _ => Value::Empty,
                },
                PivotShowAs::PercentRunningTotal => match (running(), along) {
                    (Some(run), Some((across, d))) => {
                        let whole = if across { get(rp, &cp[..d], *vi) } else { get(&rp[..d], cp, *vi) };
                        // Of what this row comes to over all the items it runs along.
                        let all: f64 = beside.iter().filter_map(|i| num(&other(*i))).sum();
                        let whole = if (if across { cp } else { rp }).len() == d + 1 { whole.and_then(|v| v.as_f64()).unwrap_or(all) } else { all };
                        if whole == 0. { Value::Error(CellError::Div0) } else { Value::number(run / whole) }
                    }
                    _ => Value::Empty,
                },
                PivotShowAs::Index => match (raw.as_f64(), num(&get(&[], &[], *vi)), num(&get(rp, &[], *vi)), num(&get(&[], cp, *vi))) {
                    (Some(x), Some(all), Some(row), Some(col)) if row * col != 0. => Value::number(x * all / (row * col)),
                    _ => Value::Error(CellError::Div0),
                },
                PivotShowAs::RunningTotal => match running() {
                    Some(run) => Value::number(run),
                    None if rows.is_empty() && cols.is_empty() => raw,
                    None => Value::Empty,
                },
                PivotShowAs::Rank | PivotShowAs::RankSmallest => match (me, raw.as_f64()) {
                    (Some(_), Some(x)) => {
                        let least = vdef.show_as == PivotShowAs::RankSmallest;
                        // Those alike have one place, and the next has the place after it.
                        let mut before: Vec<f64> = beside.iter().filter_map(|i| num(&other(*i))).filter(|y| if least { *y < x } else { *y > x }).collect();
                        before.sort_by(f64::total_cmp);
                        before.dedup();
                        Value::number(before.len() as f64 + 1.)
                    }
                    _ => Value::Empty,
                },
                PivotShowAs::PercentOfGrandTotal => ratio(raw, get(&[], &[], *vi)),
                PivotShowAs::PercentOfColumnTotal => ratio(raw, get(&[], cp, *vi)),
                PivotShowAs::PercentOfRowTotal => ratio(raw, get(rp, &[], *vi)),
            };
            let shown = match (&shown, &pt.error_text) {
                (Value::Error(_), Some(words)) => Value::text(words.as_str()),
                _ => shown,
            };
            g.set(r, l + j, shown, ck.1, 0, data_fmt.get(*vi).cloned().flatten());
        }
    }
    Ok(Output { width: g.width as u32, grid: g.rows, row_kinds: g.kinds, body_offset, chart_rows, chart_cols, label_col, folds, row_items: row_said, col_items: col_said })
}

/// What a field is called over its items: by its part of the date where the column is there more than once. (Studio addition.)
fn field_said(f: &PivotField, all: &[&PivotField]) -> String {
    if f.date_group == PivotDateGroup::None || all.iter().filter(|x| x.source_col.eq_ignore_ascii_case(&f.source_col)).count() < 2 {
        return f.source_col.clone();
    }
    say(match f.date_group {
        PivotDateGroup::Years => "Years",
        PivotDateGroup::Quarters => "Quarters",
        PivotDateGroup::Months => "Months",
        PivotDateGroup::Days => "Days",
        PivotDateGroup::Hours => "Hours",
        PivotDateGroup::Minutes => "Minutes",
        PivotDateGroup::Seconds | PivotDateGroup::None => "Seconds",
    })
}

/// Fields told to go by a figure sorted by it, inside each item they stand under. (Studio addition.)
fn by_figure(nodes: &mut [Node], fields: &[&PivotField], depth: usize, prefix: &mut Vec<u32>, figure: &dyn Fn(&[u32], &str) -> f64) {
    let Some(f) = fields.get(depth) else { return };
    if let Some(value) = &f.sort_by {
        let mut all: Vec<(f64, Node)> = nodes
            .iter()
            .map(|n| {
                prefix.push(n.item);
                let x = figure(prefix, value);
                prefix.pop();
                (x, n.clone())
            })
            .collect();
        all.sort_by(|a, b| if f.sort == PivotSort::Desc { b.0.total_cmp(&a.0) } else { a.0.total_cmp(&b.0) });
        for (slot, (_, n)) in nodes.iter_mut().zip(all) {
            *slot = n;
        }
    }
    for n in nodes {
        prefix.push(n.item);
        by_figure(&mut n.children, fields, depth + 1, prefix, figure);
        prefix.pop();
    }
}

/// Whether a label passes a rule: as numbers where it is one and is compared with numbers. (Studio addition.)
fn label_ok(label: &str, n: Option<f64>, op: &str, a: &str, b: &str) -> bool {
    let (l, x, y) = (label.to_lowercase(), a.to_lowercase(), b.to_lowercase());
    let order = |with: &str| match (n, with.trim().parse::<f64>()) {
        (Some(n), Ok(w)) => n.total_cmp(&w),
        _ => l.as_str().cmp(with),
    };
    let equal = || order(&x) == Ordering::Equal || super_like(&l, &x);
    match op {
        "equal" => equal(),
        "notEqual" => !equal(),
        "beginsWith" => l.starts_with(&x),
        "notBeginsWith" => !l.starts_with(&x),
        "endsWith" => l.ends_with(&x),
        "notEndsWith" => !l.ends_with(&x),
        "contains" => l.contains(&x),
        "notContains" => !l.contains(&x),
        "greater" => order(&x) == Ordering::Greater,
        "greaterOrEqual" => order(&x) != Ordering::Less,
        "less" => order(&x) == Ordering::Less,
        "lessOrEqual" => order(&x) != Ordering::Greater,
        "between" => order(&x) != Ordering::Less && order(&y) != Ordering::Greater,
        "notBetween" => order(&x) == Ordering::Less || order(&y) == Ordering::Greater,
        _ => true,
    }
}

/// With `*` and `?` standing for what they do in a filter.
fn super_like(label: &str, with: &str) -> bool {
    with.contains(['*', '?']) && crate::cmd::edit::wildcard(label, with)
}

fn value_ok(v: f64, op: &str, a: f64, b: f64) -> bool {
    match op {
        "equal" => v == a,
        "notEqual" => v != a,
        "greater" => v > a,
        "greaterOrEqual" => v >= a,
        "less" => v < a,
        "lessOrEqual" => v <= a,
        "between" => (a..=b).contains(&v),
        "notBetween" => !(a..=b).contains(&v),
        _ => true,
    }
}

/// The records a figure of the report is made of, by their places in the source, and the source. None where the cell is no figure. (Studio addition.)
pub fn records_at(wb: &Workbook, pt: &PivotTable, sheet: usize, at: CellRef) -> Result<Option<(Source, Vec<usize>)>, String> {
    let Some(area) = pt.last_range.filter(|r| r.contains(at)) else { return Ok(None) };
    let out = compute(wb, pt, sheet)?;
    let (r, c) = ((at.row - area.start.row) as usize, (at.col - area.start.col) as usize);
    let (Some(Some(rows)), Some(Some(cols))) = (out.row_items.get(r), out.col_items.get(c)) else { return Ok(None) };
    let src = read_source(wb, &pt.source, sheet)?;
    let mut tests: Vec<(usize, Grp, Vec<String>)> = vec![];
    for (fields, items) in [(&pt.rows, rows), (&pt.columns, cols)] {
        for (f, label) in fields.iter().filter(|f| src.col(&f.source_col).is_some()).zip(items) {
            if let Some(c) = src.col(&f.source_col) {
                tests.push((c, group_of(f, &src, c), vec![label.clone()]));
            }
        }
    }
    for f in &pt.filters {
        if let (Some(c), Some(sel)) = (src.col(&f.source_col), &f.selected) {
            let g = pt.rows.iter().chain(&pt.columns).find(|x| x.source_col.eq_ignore_ascii_case(&f.source_col)).map(|x| group_of(x, &src, c)).unwrap_or_default();
            tests.push((c, g, sel.clone()));
        }
    }
    let hit = |rec: &Vec<Value>| {
        tests.iter().all(|(c, g, all)| {
            let fmt = src.formats.get(*c).map(String::as_str).unwrap_or("General");
            let label = item_label(wb, rec.get(*c).unwrap_or(&Value::Empty), *g, fmt);
            all.iter().any(|x| x.eq_ignore_ascii_case(&label))
        })
    };
    let list = src.rows.iter().enumerate().filter(|(_, rec)| hit(rec)).map(|(i, _)| i).collect();
    Ok(Some((src, list)))
}

// ---------------------------------------------------------------- styling and writing

/// Colours for a PivotTable style name (our own palette, keyed by the familiar
/// `PivotStyleLight1…28 / Medium1…28 / Dark1…28` names).
struct Look {
    header_fill: Color,
    header_font: Color,
    line: Color,
    filter_fill: Color,
}

fn look(style: &str) -> Look {
    let rest = style.strip_prefix("PivotStyle").unwrap_or(style);
    let (fam, n) = ["Light", "Medium", "Dark"]
        .iter()
        .find_map(|f| rest.strip_prefix(f).map(|num| (*f, num.parse::<u32>().unwrap_or(16))))
        .unwrap_or(("Light", 16));
    let k = n.saturating_sub(1) % 7;
    let acc = if k == 0 { None } else { Some(3 + k as u8) };
    let tone = |tint: i16| match acc {
        Some(a) => Color::Theme(a, tint),
        None => Color::Theme(1, tint.clamp(-1000, 1000)),
    };
    match fam {
        "Dark" => Look { header_fill: Color::Theme(1, 0), header_font: Color::Theme(0, 0), line: tone(0), filter_fill: tone(600) },
        "Medium" => Look { header_fill: tone(0), header_font: Color::Theme(0, 0), line: tone(0), filter_fill: tone(800) },
        _ => Look { header_fill: tone(800), header_font: Color::Auto, line: tone(400), filter_fill: tone(800) },
    }
}

/// `base` is a bare cell of the workbook, and `parts` what of the look is asked for: the names' row, the first column, and whether this row and this column are in a band. (Studio change: upstream's took none of them.)
fn cell_style(lk: &Look, rk: RowKind, cell: &OutCell, last_header: bool, base: &Style, parts: (bool, bool, bool)) -> Style {
    let mut s = base.clone();
    let (heads, first, band) = parts;
    if band && matches!(rk, RowKind::Item(_)) {
        s.fill = Fill::solid(lk.filter_fill);
    }
    if first {
        s.font.bold = true;
    }
    match rk {
        RowKind::Header if !heads => {}
        RowKind::Header => {
            s.font.bold = true;
            s.fill = Fill::solid(lk.header_fill);
            s.font.color = lk.header_font;
            if last_header {
                s.borders.bottom = BorderLine { style: BorderStyle::Thin, color: lk.line };
            }
        }
        RowKind::Filter => {
            s.fill = Fill::solid(lk.filter_fill);
            s.font.bold = last_header;
        }
        RowKind::Item(parent) => s.font.bold |= parent && !first || first && parent,
        RowKind::Subtotal => s.font.bold = true,
        RowKind::Grand => {
            s.font.bold = true;
            s.borders.top = BorderLine { style: BorderStyle::Thin, color: lk.line };
        }
        RowKind::Placeholder => {
            s.font.italic = true;
            s.font.color = Color::Theme(1, 500);
        }
        RowKind::Blank => {}
    }
    if matches!(cell.kind, CellKind::RowLabel | CellKind::ColLabel | CellKind::Subtotal | CellKind::GrandTotal) && !cell.value.is_number() {
        s.align.h = HAlign::Left;
    }
    if matches!(cell.kind, CellKind::RowLabel | CellKind::ColLabel) && cell.value.is_number() {
        s.align.h = HAlign::Left;
    }
    s.align.indent = cell.indent.min(15);
    if let Some(f) = &cell.num_fmt {
        s.num_fmt = NumFmt::new(f);
    }
    s
}

fn st_is_bare(wb: &Workbook, id: StyleId, base: &Style) -> bool {
    wb.styles.get(id) == base
}

/// What the look of a report puts on its cells, over what they have of their own. (Studio addition: upstream wrote it into the cells, where it stayed when the look was changed elsewhere.)
pub fn dress(wb: &Workbook, sheet: usize, pt: &PivotTable) -> Vec<(CellRef, Style)> {
    let Some(first) = pt.last_range.map(|r| r.start) else { return vec![] };
    let Ok(out) = compute(wb, pt, sheet) else { return vec![] };
    if pt.style.is_empty() || pt.style == "None" {
        return vec![];
    }
    let base = Style::default();
    let mut all = vec![];
    for_cells(pt, &out, &base, true, &mut |ri, ci, _, st| {
        if st != base {
            all.push((CellRef::new(first.row + ri as u32, first.col + ci as u32), st));
        }
    });
    all
}

/// Each cell of a report with its style: with the report's look, or what the cell itself has of it, its number's format and its place. (Studio change: upstream had this in `refresh`.)
fn for_cells(pt: &PivotTable, out: &Output, base: &Style, dressed: bool, each: &mut dyn FnMut(usize, usize, &OutCell, Style)) {
    let lk = look(&pt.style);
    let header_last = out.row_kinds.iter().rposition(|k| *k == RowKind::Header);
    let labels = out.label_col.map_or(0, |c| c as usize + 1);
    let mut nth = 0;
    for (ri, row) in out.grid.iter().enumerate() {
        let rk = out.row_kinds.get(ri).copied().unwrap_or(RowKind::Blank);
        if rk == RowKind::Blank {
            continue;
        }
        if matches!(rk, RowKind::Item(_)) {
            nth += 1;
        }
        for (ci, oc) in row.iter().enumerate() {
            if matches!(rk, RowKind::Filter | RowKind::Placeholder) && oc.value.is_empty() {
                continue;
            }
            let flag = match rk {
                RowKind::Header => Some(ri) == header_last,
                RowKind::Filter => ci == 0,
                _ => false,
            };
            let band = pt.row_stripes && nth % 2 == 1 || pt.col_stripes && ci >= labels && (ci - labels) % 2 == 0;
            let full = cell_style(&lk, rk, oc, flag, base, (pt.col_headers, false, band));
            let st = if dressed { full } else { Style { align: full.align, num_fmt: full.num_fmt, ..base.clone() } };
            each(ri, ci, oc, st);
        }
    }
}

/// Recomputes a pivot and writes its report. With `replace` false, refuses when the target area
/// holds other data. Returns the written area.
pub fn refresh(wb: &mut Workbook, sheet: usize, idx: usize, replace: bool) -> Result<RangeRef, String> {
    let pt = wb.sheet(sheet).and_then(|s| s.pivots.get(idx)).cloned().ok_or("There's no such PivotTable.")?;
    let out = compute(wb, &pt, sheet)?;
    let h = out.height().max(1);
    let w = out.width.max(1);
    let k = out.body_offset;
    let origin_row = if pt.anchor.row >= k { pt.anchor.row - k } else { pt.anchor.row };
    let origin = CellRef::new(origin_row, pt.anchor.col);
    let end_row = origin.row as u64 + h as u64 - 1;
    let end_col = origin.col as u64 + w as u64 - 1;
    if end_row >= MAX_ROWS as u64 || end_col >= MAX_COLS as u64 {
        return Err("The PivotTable report will not fit on the sheet. Choose a different location.".into());
    }
    let area = RangeRef::new(origin, CellRef::new(end_row as u32, end_col as u32));
    let sh = wb.sheet(sheet).ok_or("There's no such sheet.")?;
    for (j, other) in sh.pivots.iter().enumerate() {
        if j != idx && other.last_range.is_some_and(|r| r.intersects(&area)) {
            return Err("A PivotTable report cannot overlap another PivotTable report.".into());
        }
    }
    if sh.is_protected() {
        return Err("The cell or chart you're trying to change is on a protected sheet.".into());
    }
    if let Ok((ssi, sr)) = resolve_source(wb, &pt.source, sheet)
        && ssi == sheet
        && sr.intersects(&area)
    {
        return Err("The PivotTable report can't overlap its source data. Choose a different location.".into());
    }
    if sh.tables.iter().any(|t| t.range.intersects(&area)) {
        return Err("A PivotTable report cannot overlap a table.".into());
    }
    if !replace {
        for (c, cell) in sh.cells.iter_range(area) {
            if (!cell.value.is_empty() || cell.formula.is_some()) && !pt.last_range.is_some_and(|r| r.contains(c)) {
                return Err(format!(
                    "There's already data in {}!{}. Do you want to replace it? (Run again with replace: true to overwrite.)",
                    quote_sheet(&sh.name),
                    c.a1()
                ));
            }
        }
        if let Some(c) = sh.spill.keys().find(|c| area.contains(**c) && !pt.last_range.is_some_and(|r| r.contains(**c))) {
            return Err(format!(
                "There's already data in {}!{}. Do you want to replace it? (Run again with replace: true to overwrite.)",
                quote_sheet(&sh.name),
                c.a1()
            ));
        }
    }
    // Styles first (the style table is workbook-wide).
    let mut cache: HashMap<Style, StyleId> = HashMap::new();
    let mut cells: Vec<(CellRef, Cell)> = Vec::new();
    let base = wb.styles.get(StyleId::DEFAULT).clone();
    for_cells(&pt, &out, &base, false, &mut |ri, ci, oc, st| {
        let id = match cache.get(&st) {
            Some(id) => *id,
            None => {
                let id = wb.styles.intern(st.clone());
                cache.insert(st, id);
                id
            }
        };
        if oc.value.is_empty() && (id == StyleId::default() || st_is_bare(wb, id, &base)) {
            return;
        }
        cells.push((CellRef::new(origin.row + ri as u32, origin.col + ci as u32), Cell { value: oc.value.clone(), formula: None, style: id }));
    });
    // Column widths that fit the labels.
    let mut widths: HashMap<u32, f32> = HashMap::new();
    for (c, cell) in &cells {
        if cell.value.is_empty() {
            continue;
        }
        let st = wb.styles.get(cell.style);
        let text = crate::display::format(&cell.value, st.num_fmt.as_str(), wb).text;
        let wpt = crate::cmd::format::approx_text_width(&text, st.font.size, st.font.bold) + st.align.indent as f32 * 9.0 + 14.0;
        let e = widths.entry(c.col).or_insert(0.0);
        *e = e.max(wpt.min(320.0));
    }
    let shm = wb.sheet_mut(sheet).ok_or("There's no such sheet.")?;
    if let Some(old) = pt.last_range {
        shm.take_cells(old);
    }
    shm.take_cells(area);
    for (c, cell) in cells {
        shm.set_cell(c, cell);
    }
    for (col, wpt) in widths {
        if wpt > shm.col_width(col) && !shm.is_col_hidden(col) {
            shm.cols.entry(col).or_default().size = Some(wpt);
        }
    }
    if let Some(p) = shm.pivots.get_mut(idx) {
        p.last_range = Some(area);
        p.refreshed = true;
    }
    let sheet_name = shm.name.clone();
    rebind_charts(wb, &sheet_name, &pt.name, origin, &out);
    Ok(area)
}

// ---------------------------------------------------------------- PivotCharts

/// The link a PivotChart stores to its PivotTable: `Sheet2!PivotTable1`.
pub fn chart_link(sheet: &str, pivot: &str) -> String {
    format!("{}!{pivot}", quote_sheet(sheet))
}

/// (sheet, PivotTable name) of a PivotChart link; a leading `[Book.xlsx]` is ignored.
pub fn parse_chart_link(link: &str) -> Option<(String, String)> {
    let t = link.trim();
    let t = match t.strip_prefix('[') {
        Some(rest) => rest.split_once(']').map(|(_, r)| r).unwrap_or(rest),
        None => t,
    };
    let (sheet, name) = t.rsplit_once('!')?;
    let sheet = sheet.trim();
    let sheet = sheet.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')).map(|x| x.replace("''", "'")).unwrap_or_else(|| sheet.to_string());
    let name = name.trim();
    if sheet.is_empty() || name.is_empty() {
        return None;
    }
    Some((sheet, name.to_string()))
}

/// Whether a PivotChart link points at `pivot` on `sheet`.
pub fn links_to(link: &str, sheet: &str, pivot: &str) -> bool {
    parse_chart_link(link).is_some_and(|(s, n)| s.eq_ignore_ascii_case(sheet) && n.eq_ignore_ascii_case(pivot))
}

/// An absolute reference to `col` over grid `rows` (contiguous runs joined into a union).
fn rows_ref(sheet: &str, origin: CellRef, col: u32, rows: &[u32]) -> Option<String> {
    let q = quote_sheet(sheet);
    let c = origin.col.checked_add(col)?;
    let letters = gridcraft_core::col_to_letters(c);
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(&start) = rows.get(i) {
        let mut end = start;
        while rows.get(i + 1).is_some_and(|n| Some(*n) == end.checked_add(1)) {
            end += 1;
            i += 1;
        }
        i += 1;
        let (a, b) = (origin.row.checked_add(start)? + 1, origin.row.checked_add(end)? + 1);
        parts.push(if a == b { format!("{q}!${letters}${a}") } else { format!("{q}!${letters}${a}:${letters}${b}") });
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(format!("({})", parts.join(","))),
    }
}

/// Most category rows a PivotChart plots.
const MAX_CHART_ROWS: usize = 10_000;

/// A PivotChart's series for a report written at `origin`: categories are the innermost row
/// items, one series per item column (column items × value fields); totals are left out.
pub fn chart_series(sheet: &str, origin: CellRef, out: &Output) -> Vec<Series> {
    let rows: Vec<u32> = out.chart_rows.iter().copied().take(MAX_CHART_ROWS).collect();
    let categories = out.label_col.and_then(|c| rows_ref(sheet, origin, c, &rows));
    out.chart_cols
        .iter()
        .filter_map(|(c, name)| {
            Some(Series {
                more: Default::default(),
                name: Some(format!("\"{}\"", name.replace('"', "\"\""))),
                categories: categories.clone(),
                values: rows_ref(sheet, origin, *c, &rows)?,
                bubble_sizes: None,
                color: None,
                secondary: false,
                kind: None,
                smooth: false,
                trendlines: Vec::new(),
            })
        })
        .collect()
}

/// Rebuilds the series of every PivotChart of a PivotTable after its report was written.
fn rebind_charts(wb: &mut Workbook, sheet: &str, pivot: &str, origin: CellRef, out: &Output) {
    let linked = |ch: &Chart| ch.pivot.as_deref().is_some_and(|l| links_to(l, sheet, pivot));
    let hits: Vec<usize> = (0..wb.sheets.len()).filter(|i| wb.sheet(*i).is_some_and(|sh| sh.charts.iter().any(linked))).collect();
    if hits.is_empty() {
        return;
    }
    let series = chart_series(sheet, origin, out);
    for i in hits {
        let Some(sh) = wb.sheet_mut(i) else { continue };
        for ch in sh.charts.iter_mut().filter(|c| linked(c)) {
            ch.series = series.clone();
        }
    }
}

/// Clears a pivot's last output area.
pub fn clear_output(wb: &mut Workbook, sheet: usize, idx: usize) {
    let Some(shm) = wb.sheet_mut(sheet) else { return };
    let Some(r) = shm.pivots.get(idx).and_then(|p| p.last_range) else { return };
    shm.take_cells(r);
    if let Some(p) = shm.pivots.get_mut(idx) {
        p.last_range = None;
    }
}
