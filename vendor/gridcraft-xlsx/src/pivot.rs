//! PivotTables: pivot cache definitions and records (ECMA-376 Part 1 §18.10.1) and PivotTable
//! definitions (§18.10.1.73), written from the model's [`PivotTable`]s and read back into them.
//!
//! Writing: one cache per PivotTable, with a records snapshot of the source list (omitted, with
//! `saveData="0"`, for very large sources) and `refreshOnLoad="1"` so a reader recomputes the
//! report from the source on open. Fields used on an axis get shared items (or, for date
//! grouping, `fieldGroup` group items) so the table's `<items>` can refer to them. The report
//! cells the engine wrote stay on the sheet as plain cells.
//!
//! Reading: the cache's source and field names plus the table's areas, functions, show-values-as,
//! layout flags, grand totals and style become a model [`PivotTable`]. Anything we don't model
//! (OLAP sources, calculated fields, numeric grouping…) becomes a warning.

use std::collections::HashMap;
use std::fmt::Write as _;

use gridcraft_core::date::datetime_from_serial;
use gridcraft_core::{CellRef, DateSystem, RangeRef, Value, number_to_text};
use gridcraft_formula::quote_sheet;
use gridcraft_model::{
    PivotBase, PivotCalcField, PivotDateGroup, PivotField, PivotFilter, PivotFunc, PivotLayout, PivotRule, PivotRuns, PivotShowAs, PivotSort, PivotTable, PivotTop, PivotValue, Workbook,
};

use crate::IoError;
use crate::read::Ctx;
use crate::write::{NS_MAIN, NS_REL, Out, Rels, XML_DECL, abs_range};
use crate::xml::{El, esc_attr};

pub const CT_PIVOT_TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
pub const CT_PIVOT_CACHE_DEF: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
pub const CT_PIVOT_CACHE_REC: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheRecords+xml";

/// Largest source block scanned for a cache (cells); bigger sources are not written.
const MAX_SOURCE_CELLS: u64 = 10_000_000;
/// Largest records snapshot written (cells); bigger caches are written without records.
const MAX_RECORD_CELLS: u64 = 2_000_000;
/// Most shared items kept per field (Excel's limit is 1,048,576 unique items).
const MAX_ITEMS: usize = 1_048_576;
/// Most cache fields read.
const MAX_FIELDS: usize = 16_384;
/// The `x14:dataField` extension (Excel 2010 show-values-as additions such as rank).
const EXT_X14_DATA_FIELD: &str = "{E15A36E0-9728-4e99-A89B-3F7291B0FE68}";
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// ================================================================ shared helpers

/// The pivot item label of a value (blank shows as "(blank)").
fn label(v: &Value) -> String {
    match v {
        Value::Empty => "(blank)".into(),
        Value::Number(n) => number_to_text(*n),
        Value::Text(t) => t.to_string(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Error(e) => e.as_str().into(),
        Value::Array(_) => label(&v.scalar()),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn func_name(f: PivotFunc) -> &'static str {
    match f {
        PivotFunc::Sum => "sum",
        PivotFunc::Count => "count",
        PivotFunc::Average => "average",
        PivotFunc::Max => "max",
        PivotFunc::Min => "min",
        PivotFunc::Product => "product",
        PivotFunc::CountNumbers => "countNums",
        PivotFunc::StdDev => "stdDev",
        PivotFunc::StdDevP => "stdDevp",
        PivotFunc::Var => "var",
        PivotFunc::VarP => "varp",
    }
}

fn func_from(s: &str) -> Option<PivotFunc> {
    Some(match s {
        "sum" => PivotFunc::Sum,
        "count" => PivotFunc::Count,
        "average" => PivotFunc::Average,
        "max" => PivotFunc::Max,
        "min" => PivotFunc::Min,
        "product" => PivotFunc::Product,
        "countNums" => PivotFunc::CountNumbers,
        "stdDev" => PivotFunc::StdDev,
        "stdDevp" => PivotFunc::StdDevP,
        "var" => PivotFunc::Var,
        "varp" => PivotFunc::VarP,
        _ => return None,
    })
}

fn func_caption(f: PivotFunc) -> &'static str {
    match f {
        PivotFunc::Sum => "Sum",
        PivotFunc::Count => "Count",
        PivotFunc::Average => "Average",
        PivotFunc::Max => "Max",
        PivotFunc::Min => "Min",
        PivotFunc::Product => "Product",
        PivotFunc::CountNumbers => "Count",
        PivotFunc::StdDev => "StdDev",
        PivotFunc::StdDevP => "StdDevp",
        PivotFunc::Var => "Var",
        PivotFunc::VarP => "Varp",
    }
}

fn group_by_name(g: PivotDateGroup) -> &'static str {
    match g {
        PivotDateGroup::Years => "years",
        PivotDateGroup::Quarters => "quarters",
        PivotDateGroup::Months => "months",
        PivotDateGroup::Days => "days",
        PivotDateGroup::Hours => "hours",
        PivotDateGroup::Minutes => "minutes",
        PivotDateGroup::Seconds => "seconds",
        PivotDateGroup::None => "range",
    }
}

fn group_caption(g: PivotDateGroup) -> &'static str {
    match g {
        PivotDateGroup::Years => "Years",
        PivotDateGroup::Quarters => "Quarters",
        PivotDateGroup::Months => "Months",
        PivotDateGroup::Days => "Days",
        PivotDateGroup::Hours => "Hours",
        PivotDateGroup::Minutes => "Minutes",
        PivotDateGroup::Seconds => "Seconds",
        PivotDateGroup::None => "Group",
    }
}

/// `2024-03-05T00:00:00` for a date serial.
fn iso(sys: DateSystem, serial: f64) -> Option<String> {
    let d = datetime_from_serial(sys, serial)?;
    Some(format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second))
}

/// `3/5/2024` for a date serial (group boundary captions).
fn mdy(sys: DateSystem, serial: f64) -> String {
    match datetime_from_serial(sys, serial) {
        Some(d) => format!("{}/{}/{}", d.month, d.day, d.year),
        None => number_to_text(serial),
    }
}

// ================================================================ writing

/// Identity of a shared item (text items match case-insensitively, as in Excel).
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Blank,
    Num(u64),
    Text(String),
    Bool(bool),
    Err(&'static str),
}

fn key(v: &Value) -> Key {
    match v {
        Value::Empty => Key::Blank,
        Value::Number(n) => Key::Num(if *n == 0.0 { 0 } else { n.to_bits() }),
        Value::Text(t) => Key::Text(t.to_lowercase()),
        Value::Bool(b) => Key::Bool(*b),
        Value::Error(e) => Key::Err(e.as_str()),
        Value::Array(_) => key(&v.scalar()),
    }
}

#[derive(Clone, Default)]
struct Stats {
    blank: bool,
    text: bool,
    number: bool,
    non_int: bool,
    boolean: bool,
    error: bool,
    long: bool,
    min: f64,
    max: f64,
}

impl Stats {
    fn add(&mut self, v: &Value) {
        match v {
            Value::Empty => self.blank = true,
            Value::Number(n) => {
                if !self.number {
                    self.min = *n;
                    self.max = *n;
                }
                self.number = true;
                self.min = self.min.min(*n);
                self.max = self.max.max(*n);
                if n.fract() != 0.0 {
                    self.non_int = true;
                }
            }
            Value::Text(t) => {
                self.text = true;
                if t.chars().count() > 255 {
                    self.long = true;
                }
            }
            Value::Bool(_) => self.boolean = true,
            Value::Error(_) => self.error = true,
            Value::Array(_) => self.add(&v.scalar()),
        }
    }
    fn kinds(&self) -> usize {
        [self.text, self.number, self.boolean, self.error].iter().filter(|b| **b).count()
    }
}

/// Date grouping of a cache field.
#[derive(Clone)]
struct Group {
    by: PivotDateGroup,
    /// Runs of numbers: how long each is, and whether its ends are those of the figures. (Studio addition.)
    runs: Option<(f64, bool, bool)>,
    /// The database field the grouping applies to.
    base: usize,
    /// The next (coarser) grouping field of the same base.
    par: Option<usize>,
    start: f64,
    end: f64,
    /// Group item captions, including the `<start` and `>end` items.
    items: Vec<String>,
}

#[derive(Clone)]
struct CField {
    name: String,
    /// Its values are days, and are written so: a timeline runs over it. (Studio addition.)
    dated: bool,
    /// Column offset in the source (database fields only).
    col: Option<u32>,
    stats: Stats,
    /// Shared items (written when `itemized`).
    items: Vec<Value>,
    index: HashMap<Key, u32>,
    itemized: bool,
    group: Option<Group>,
    /// A calculated field's formula (without `=`); such fields aren't database fields.
    formula: Option<String>,
}

impl CField {
    /// Item captions the PivotTable's `<item x>` indices refer to.
    fn item_labels(&self) -> Vec<String> {
        match &self.group {
            Some(g) => g.items.clone(),
            None => self.items.iter().map(label).collect(),
        }
    }
}

/// A cache built from a PivotTable's source.
#[derive(Clone)]
struct Cache {
    fields: std::rc::Rc<Vec<CField>>,
    /// Pivot field → cache field, by the pivot field's position in rows, then columns.
    axis_map: Vec<Option<usize>>,
    source_xml: String,
    records: Option<(u64, String)>,
}

/// PivotTables being written; the tables themselves are finished after the styles part (their
/// value number formats need style number-format ids).
#[derive(Default)]
pub struct PivotWriter {
    /// (cache id, workbook-relative part name).
    caches: Vec<(u32, String)>,
    pending: Vec<Pending>,
    tables: u32,
    /// The caches written as the file had them, by their parts there. (Studio addition.)
    kept: HashMap<String, u32>,
    /// The reports written anew, those of one source together as far as their groupings agree, with the cache of each lot once it is built. (Studio addition.)
    lots: Vec<Lot>,
    /// By the sheet and the place there of a report: the number slicers know its cache by, and its fields' items in their order.
    infos: HashMap<(usize, usize), (u32, Vec<(String, Vec<String>)>)>,
}

/// Reports that stand on one cache: a slicer of several asks for that. (Studio addition.)
struct Lot {
    members: Vec<(usize, usize)>,
    /// All they ask of a cache, as one report.
    all: PivotTable,
    timed: Vec<String>,
    built: Option<(u32, Cache)>,
}

/// A report without its place, the number it is known by and whether it was worked out again: what the file's own words for it still hold of. (Studio addition.)
fn said_of(pt: &PivotTable) -> String {
    format!("{:?}", PivotTable { id: 0, anchor: CellRef::default(), last_range: None, refreshed: false, ..pt.clone() })
}

fn kept_text<'a>(p: Option<&'a gridcraft_model::Preserved>, slot: &str) -> Option<&'a str> {
    crate::whole::part(p, slot)
}

struct Pending {
    part: String,
    sheet: usize,
    idx: usize,
    cache_id: u32,
    cache: Cache,
}

impl PivotWriter {
    /// What is written of the workbook's reports: which go back as they were, and which stand on one cache. (Studio addition.)
    pub fn new(wb: &Workbook) -> PivotWriter {
        let mut anew: Vec<(usize, usize)> = vec![];
        for (si, sheet) in wb.sheets.iter().enumerate() {
            for (pi, pt) in sheet.pivots.iter().enumerate() {
                if kept_text(sheet.preserved.as_deref(), &format!("pivot-was:{}", pt.name)) != Some(said_of(pt).as_str()) {
                    anew.push((si, pi));
                }
            }
        }
        // A slicer's reports stand on one cache: where one is written anew, all are.
        let slicers: Vec<&gridcraft_model::Slicer> = wb.sheets.iter().flat_map(|s| &s.slicers).filter(|s| !s.pivots.is_empty()).collect();
        let place = |(sheet, name): &(String, String)| {
            let si = wb.sheet_index(sheet)?;
            Some((si, wb.sheet(si)?.pivots.iter().position(|p| p.name.eq_ignore_ascii_case(name))?))
        };
        loop {
            let more: Vec<(usize, usize)> = slicers
                .iter()
                .map(|s| s.pivots.iter().filter_map(place).collect::<Vec<_>>())
                .filter(|all| all.iter().any(|k| anew.contains(k)))
                .flatten()
                .filter(|k| !anew.contains(k))
                .collect();
            if more.is_empty() {
                break;
            }
            for k in more {
                if !anew.contains(&k) {
                    anew.push(k);
                }
            }
        }
        let mut lots: Vec<Lot> = vec![];
        for k in anew {
            let Some(pt) = wb.sheet(k.0).and_then(|s| s.pivots.get(k.1)) else { continue };
            let mut own = pt.clone();
            let mut timed = vec![];
            for s in slicers.iter().filter(|s| s.pivots.iter().filter_map(place).any(|x| x == k)) {
                if s.timeline.is_some() {
                    timed.push(s.column.clone());
                } else if !own.filters.iter().any(|f| same(&f.source_col, &s.column)) {
                    own.filters.push(PivotFilter { source_col: s.column.clone(), aside: true, ..Default::default() });
                }
            }
            let axes = |p: &PivotTable| p.rows.iter().chain(&p.columns).cloned().collect::<Vec<_>>();
            let agree = |lot: &Lot| {
                let bare = |f: &PivotField| f.date_group == PivotDateGroup::None && f.runs.is_none();
                same(&lot.all.source, &own.source)
                    && axes(&own).iter().all(|a| axes(&lot.all).iter().filter(|b| same(&a.source_col, &b.source_col)).all(|b| bare(a) == bare(b) && a.runs == b.runs))
                    && own.calculated_fields.iter().all(|c| lot.all.calculated_fields.iter().all(|d| !same(&c.name, &d.name) || c.formula == d.formula))
            };
            match lots.iter_mut().find(|l| agree(l)) {
                Some(lot) => {
                    for a in axes(&own) {
                        if !axes(&lot.all).iter().any(|b| same(&a.source_col, &b.source_col) && a.date_group == b.date_group) {
                            lot.all.rows.push(a);
                        }
                    }
                    lot.all.filters.extend(own.filters);
                    for c in own.calculated_fields {
                        if !lot.all.calculated_fields.iter().any(|d| same(&c.name, &d.name)) {
                            lot.all.calculated_fields.push(c);
                        }
                    }
                    lot.timed.extend(timed);
                    lot.members.push(k);
                }
                None => {
                    own.rows = axes(&own);
                    own.columns.clear();
                    lots.push(Lot { members: vec![k], all: own, timed, built: None });
                }
            }
        }
        PivotWriter { lots, ..Default::default() }
    }

    /// (Studio addition.)
    pub fn info(&self, of: (usize, usize)) -> Option<&(u32, Vec<(String, Vec<String>)>)> {
        self.infos.get(&of)
    }

    /// The first and the last day of a column of a report's source. (Studio addition.)
    pub fn days(&self, wb: &Workbook, sheet: usize, pt: &PivotTable, column: &str) -> Option<(f64, f64)> {
        let (si, r, _) = resolve_source(wb, &pt.source, sheet, 0)?;
        let sh = wb.sheet(si)?;
        let col = (r.start.col..=r.end.col).find(|c| same(&header_text(&sh.value(CellRef::new(r.start.row, *c)).scalar()), column))?;
        let all: Vec<f64> = (r.start.row + 1..=r.end.row).filter_map(|row| sh.value(CellRef::new(row, col)).as_f64()).collect();
        Some((all.iter().copied().reduce(f64::min)?, all.iter().copied().reduce(f64::max)?))
    }

    /// Writes the caches of a sheet's PivotTables and adds the sheet's relationships to its
    /// PivotTable parts. Pivots whose source can't be resolved are not written.
    pub fn add_sheet(&mut self, wb: &Workbook, si: usize, out: &mut Out, rels: &mut Rels) {
        let Some(sheet) = wb.sheet(si) else { return };
        // Those of a kind that is not read, as the file has them. (Studio addition.)
        for e in sheet.preserved.iter().flat_map(|p| &p.elements) {
            if let Some(n) = e.slot.strip_prefix("pivot-lone:")
                && let Some(cache) = kept_text(sheet.preserved.as_deref(), &format!("pivot-lone-cache:{n}"))
                && let Some(id) = self.kept_cache(wb, cache, false, out)
            {
                self.kept_table(&e.xml, id, cache, None, out, rels);
            }
        }
        for (idx, pt) in sheet.pivots.iter().enumerate() {
            // One nobody changed is written as it was, in the place it has now. (Studio addition.)
            let p = sheet.preserved.as_deref();
            let lot = self.lots.iter().position(|l| l.members.contains(&(si, idx)));
            if lot.is_none()
                && let (Some(raw), Some(cache)) = (kept_text(p, &format!("pivot:{}", pt.name)), kept_text(p, &format!("pivot-cache:{}", pt.name)))
                && let Some(id) = self.kept_cache(wb, cache, pt.refreshed, out)
            {
                if let Some(info) = kept_info(wb, cache) {
                    self.infos.insert((si, idx), info);
                }
                self.kept_table(raw, id, cache, Some(pt), out, rels);
                continue;
            }
            let (all, timed) = lot.and_then(|l| self.lots.get(l)).map_or_else(|| (pt.clone(), vec![]), |l| (l.all.clone(), l.timed.clone()));
            if let Some((n, whole)) = lot.and_then(|l| self.lots.get(l)).and_then(|l| l.built.clone()) {
                self.add_table(si, idx, pt, &all, n, &whole, out, rels);
                continue;
            }
            let Some(cache) = build_cache(wb, &all, si, &timed) else { continue };
            let n = self.next_id(wb);
            let cache_part = format!("xl/pivotCache/pivotCacheDefinition{n}.xml");
            let rec_rid = if let Some((count, xml)) = &cache.records {
                let mut r = Rels::default();
                let rid = r.add("pivotCacheRecords", &format!("pivotCacheRecords{n}.xml"));
                out.part(&format!("xl/pivotCache/_rels/pivotCacheDefinition{n}.xml.rels"), None, r.xml().into_bytes());
                let s = format!("{XML_DECL}<pivotCacheRecords xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_REL}\" count=\"{count}\">{xml}</pivotCacheRecords>");
                out.part(&format!("xl/pivotCache/pivotCacheRecords{n}.xml"), Some(CT_PIVOT_CACHE_REC), s.into_bytes());
                Some(rid)
            } else {
                None
            };
            out.part(&cache_part, Some(CT_PIVOT_CACHE_DEF), cache_xml(&cache, n, rec_rid.as_deref(), wb.date_system).into_bytes());
            self.caches.push((n, format!("pivotCache/pivotCacheDefinition{n}.xml")));
            let whole = Cache { records: None, ..cache };
            self.add_table(si, idx, pt, &all, n, &whole, out, rels);
            if let Some(l) = lot.and_then(|l| self.lots.get_mut(l)) {
                l.built = Some((n, whole));
            }
        }
    }

    /// A report on a cache that is written. (Studio addition: upstream's stood in `add_sheet`.)
    fn add_table(&mut self, si: usize, idx: usize, pt: &PivotTable, all: &PivotTable, n: u32, whole: &Cache, out: &mut Out, rels: &mut Rels) {
        self.tables += 1;
        let t = self.tables;
        rels.add("pivotTable", &format!("../pivotTables/pivotTable{t}.xml"));
        let mut tr = Rels::default();
        tr.add("pivotCacheDefinition", &format!("../pivotCache/pivotCacheDefinition{n}.xml"));
        out.part(&format!("xl/pivotTables/_rels/pivotTable{t}.xml.rels"), None, tr.xml().into_bytes());
        let place = |a: &PivotField| {
            let p = all.rows.iter().chain(&all.columns).position(|b| same(&a.source_col, &b.source_col) && a.date_group == b.date_group)?;
            whole.axis_map.get(p).copied().flatten()
        };
        let cache = Cache { axis_map: pt.rows.iter().chain(&pt.columns).map(place).collect(), ..whole.clone() };
        self.infos.insert((si, idx), (n, cache.fields.iter().map(|f| (f.name.clone(), f.item_labels())).collect()));
        self.pending.push(Pending { part: format!("xl/pivotTables/pivotTable{t}.xml"), sheet: si, idx, cache_id: n, cache });
    }

    /// A number no cache has, the file's own among them. (Studio addition.)
    fn next_id(&self, wb: &Workbook) -> u32 {
        let of_file = wb.preserved.iter().flat_map(|p| &p.elements).filter(|e| e.slot.starts_with("pivot-id:")).filter_map(|e| e.xml.parse::<u32>().ok());
        self.caches.iter().map(|c| c.0).chain(of_file).max().unwrap_or(0) + 1
    }

    /// A cache as the file had it, written once however many reports stand on it. (Studio addition.)
    fn kept_cache(&mut self, wb: &Workbook, part: &str, stale: bool, out: &mut Out) -> Option<u32> {
        if let Some(id) = self.kept.get(part) {
            return Some(*id);
        }
        let held = |name: &str| wb.preserved.as_ref()?.parts.iter().find(|p| p.content_type.is_empty() && p.name == name);
        let def = held(&format!("pivot-part:{part}"))?;
        let id = kept_text(wb.preserved.as_deref(), &format!("pivot-id:{part}")).and_then(|x| x.parse().ok()).filter(|id| !self.caches.iter().any(|c| c.0 == *id)).unwrap_or_else(|| self.next_id(wb));
        let mut xml = String::from_utf8(def.data.to_vec()).ok()?;
        if stale {
            // Its figures are worked out anew as the file is opened.
            let at = xml.find("<pivotCacheDefinition")?;
            crate::whole::set_attr(&mut xml, at, "refreshOnLoad", Some("1"))?;
        }
        let mut rels = String::new();
        for r in &def.rels {
            let target = if r.external {
                r.target.clone()
            } else {
                let rec = held(&format!("pivot-part:{}", r.target))?;
                let name = format!("pivotCacheRecords{id}.xml");
                out.part(&format!("xl/pivotCache/{name}"), Some(CT_PIVOT_CACHE_REC), rec.data.to_vec());
                name
            };
            let _ = write!(rels, "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>", esc_attr(&r.id), esc_attr(&r.rel_type), esc_attr(&target), if r.external { " TargetMode=\"External\"" } else { "" });
        }
        let file = format!("pivotCacheDefinition{id}.xml");
        if !rels.is_empty() {
            let rels = format!("{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>");
            out.part(&format!("xl/pivotCache/_rels/{file}.rels"), None, rels.into_bytes());
        }
        out.part(&format!("xl/pivotCache/{file}"), Some(CT_PIVOT_CACHE_DEF), xml.into_bytes());
        self.caches.push((id, format!("pivotCache/{file}")));
        self.kept.insert(part.to_string(), id);
        Some(id)
    }

    fn kept_table(&mut self, raw: &str, id: u32, _: &str, pt: Option<&PivotTable>, out: &mut Out, rels: &mut Rels) {
        let mut xml = raw.to_string();
        let _ = crate::whole::set_attr(&mut xml, 0, "cacheId", Some(&id.to_string()));
        if let Some(pt) = pt {
            let end = pt.last_range.map_or(pt.anchor, |r| r.end);
            let at = RangeRef::new(pt.anchor, CellRef::new(end.row.max(pt.anchor.row), end.col.max(pt.anchor.col)));
            if let Some(from) = xml.find("<location") {
                let _ = crate::whole::set_attr(&mut xml, from, "ref", Some(&at.a1()));
            }
            if pt.refreshed {
                // What stood in its rows and columns is of the figures as they were.
                for name in ["rowItems", "colItems"] {
                    if let Some((a, z)) = crate::whole::find(&xml, &[name]) {
                        xml.replace_range(a..z, "");
                    }
                }
            }
        }
        self.tables += 1;
        let t = self.tables;
        rels.add("pivotTable", &format!("../pivotTables/pivotTable{t}.xml"));
        let mut tr = Rels::default();
        tr.add("pivotCacheDefinition", &format!("../pivotCache/pivotCacheDefinition{id}.xml"));
        out.part(&format!("xl/pivotTables/_rels/pivotTable{t}.xml.rels"), None, tr.xml().into_bytes());
        out.part(&format!("xl/pivotTables/pivotTable{t}.xml"), Some(CT_PIVOT_TABLE), format!("{XML_DECL}{xml}").into_bytes());
    }

    /// Adds the workbook relationships to the caches; returns the `<pivotCaches>` element (empty
    /// when there are none).
    pub fn workbook_xml(&self, wb_rels: &mut Rels) -> String {
        if self.caches.is_empty() {
            return String::new();
        }
        let mut s = String::from("<pivotCaches>");
        for (id, target) in &self.caches {
            let rid = wb_rels.add("pivotCacheDefinition", target);
            let _ = write!(s, "<pivotCache cacheId=\"{id}\" r:id=\"{rid}\"/>");
        }
        s.push_str("</pivotCaches>");
        s
    }

    /// Number formats used by value fields (to be registered in the styles part).
    pub fn number_formats(&self, wb: &Workbook) -> Vec<String> {
        let mut v = Vec::new();
        for p in &self.pending {
            if let Some(pt) = wb.sheet(p.sheet).and_then(|s| s.pivots.get(p.idx)) {
                for val in &pt.values {
                    if let Some(f) = &val.number_format
                        && !v.contains(f)
                    {
                        v.push(f.clone());
                    }
                }
            }
        }
        v
    }

    /// Writes the PivotTable parts. `fmt_id` maps a number format code to its styles id.
    pub fn finish(self, wb: &Workbook, out: &mut Out, fmt_id: &dyn Fn(&str) -> Option<u32>) {
        for p in self.pending {
            let Some(pt) = wb.sheet(p.sheet).and_then(|s| s.pivots.get(p.idx)) else { continue };
            let xml = table_xml(pt, p.idx, p.cache_id, &p.cache, fmt_id);
            out.part(&p.part, Some(CT_PIVOT_TABLE), xml.into_bytes());
        }
    }
}

/// Whether a figure is shown as a part of another. (Studio addition.)
fn is_share(how: PivotShowAs) -> bool {
    matches!(
        how,
        PivotShowAs::PercentOfGrandTotal
            | PivotShowAs::PercentOfColumnTotal
            | PivotShowAs::PercentOfRowTotal
            | PivotShowAs::PercentOf
            | PivotShowAs::PercentDifferenceFrom
            | PivotShowAs::PercentOfParentRowTotal
            | PivotShowAs::PercentOfParentColumnTotal
            | PivotShowAs::PercentOfParentTotal
            | PivotShowAs::PercentRunningTotal
    )
}

/// What a kept cache says of itself to slicers. (Studio addition.)
fn kept_info(wb: &Workbook, part: &str) -> Option<(u32, Vec<(String, Vec<String>)>)> {
    let def = wb.preserved.as_ref()?.parts.iter().find(|p| p.name == format!("pivot-part:{part}"))?;
    let x = crate::xml::parse(&def.data).ok()?;
    let id = x.child("extLst").into_iter().flat_map(|l| l.kids("ext")).find_map(|e| e.child("pivotCacheDefinition")?.attr_u32("pivotCacheId")).unwrap_or(0);
    let fields = x.child("cacheFields")?.kids("cacheField").map(|f| {
        let items = f.path(&["fieldGroup", "groupItems"]).or_else(|| f.child("sharedItems"));
        (f.attr("name").unwrap_or("").to_string(), items.map(|i| i.children.iter().map(|e| item_label_el(e, wb.date_system)).collect()).unwrap_or_default())
    });
    Some((id, fields.collect()))
}

/// Resolves a pivot source to (sheet, range including the header row, worksheetSource XML).
fn resolve_source(wb: &Workbook, text: &str, default_sheet: usize, depth: u32) -> Option<(usize, RangeRef, String)> {
    let t = text.trim().trim_start_matches('=').trim();
    if t.is_empty() || depth > 4 {
        return None;
    }
    if let Some((si, ti)) = wb.table(t)
        && let Some(sh) = wb.sheet(si)
        && let Some(tb) = sh.tables.get(ti)
    {
        if !tb.header_row {
            return None;
        }
        let end_row = tb.range.end.row.saturating_sub(tb.totals_row as u32).max(tb.range.start.row);
        let r = RangeRef::new(tb.range.start, CellRef::new(end_row, tb.range.end.col));
        // Table names are sanitized when written; refer by range when this one would change.
        let valid = !tb.name.is_empty()
            && tb.name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
            && tb.name.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && CellRef::parse(&tb.name).is_none();
        let xml = if valid { format!("<worksheetSource name=\"{}\"/>", esc_attr(&tb.name)) } else { range_source_xml(&sh.name, r) };
        return Some((si, r, xml));
    }
    let (sheet, body) = match t.rsplit_once('!') {
        Some((sh, body)) => (Some(sh.trim_matches('\'').replace("''", "'")), body),
        None => (None, t),
    };
    if let Some(r) = RangeRef::parse(body) {
        let si = match &sheet {
            Some(n) => wb.sheet_index(n)?,
            None => default_sheet,
        };
        let sh = wb.sheet(si)?;
        let r = if r.is_full_cols() || r.is_full_rows() { r.intersection(&sh.used_range()?)? } else { r };
        return Some((si, r, range_source_xml(&sh.name, r)));
    }
    if sheet.is_none()
        && let Some(n) = wb.name(t, default_sheet)
    {
        let (si, r, _) = resolve_source(wb, &n.formula.clone(), default_sheet, depth + 1)?;
        let xml = if n.scope.is_none() {
            format!("<worksheetSource name=\"{}\"/>", esc_attr(&n.name))
        } else {
            wb.sheet(si).map(|s| range_source_xml(&s.name, r))?
        };
        return Some((si, r, xml));
    }
    None
}

fn range_source_xml(sheet: &str, r: RangeRef) -> String {
    let name: String = sheet.chars().take(31).collect();
    format!("<worksheetSource ref=\"{}\" sheet=\"{}\"/>", r.a1(), esc_attr(&name))
}

fn header_text(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        v => label(v).trim().to_string(),
    }
}

/// `timed` are the columns a timeline runs over. (Studio change.)
fn build_cache(wb: &Workbook, pt: &PivotTable, pivot_sheet: usize, timed: &[String]) -> Option<Cache> {
    let (si, r, source_xml) = resolve_source(wb, &pt.source, pivot_sheet, 0)?;
    if r.count() > MAX_SOURCE_CELLS {
        return None;
    }
    let sh = wb.sheet(si)?;
    let mut fields: Vec<CField> = Vec::new();
    // Lower-case names taken, and the next suffix for each header (linear for repeated headers).
    let mut taken = std::collections::HashSet::new();
    let mut next_suffix: HashMap<String, usize> = HashMap::new();
    for (k, c) in (r.start.col..=r.end.col).enumerate() {
        let mut h = header_text(&sh.value(CellRef::new(r.start.row, c)).scalar());
        if h.is_empty() {
            h = format!("Column{}", k + 1);
        }
        let mut n = h.clone();
        let mut i = next_suffix.get(&h.to_lowercase()).copied().unwrap_or(2);
        while taken.contains(&n.to_lowercase()) {
            n = format!("{h}{i}");
            i += 1;
        }
        next_suffix.insert(h.to_lowercase(), i);
        taken.insert(n.to_lowercase());
        fields.push(CField {
            name: n,
            col: Some(k as u32),
            stats: Stats::default(),
            items: vec![],
            index: HashMap::new(),
            itemized: false,
            group: None,
            formula: None,
            dated: false,
        });
    }
    let find = |fields: &[CField], name: &str| fields.iter().position(|f| f.col.is_some() && same(&f.name, name));

    // Records (rows that aren't entirely blank), read once.
    let mut rows: Vec<u32> = Vec::new();
    if r.end.row > r.start.row {
        for row in r.start.row + 1..=r.end.row {
            let blank = (r.start.col..=r.end.col).all(|c| sh.value(CellRef::new(row, c)).scalar().is_empty());
            if !blank {
                rows.push(row);
            }
        }
    }
    for &row in &rows {
        for f in fields.iter_mut() {
            let c = r.start.col + f.col.unwrap_or(0);
            f.stats.add(&sh.value(CellRef::new(row, c)).scalar());
        }
    }

    for f in fields.iter_mut().filter(|f| f.stats.number && !f.stats.text && timed.iter().any(|t| same(t, &f.name))) {
        f.dated = datetime_from_serial(wb.date_system, f.stats.min).is_some();
    }

    // Which fields are on an axis, and how dates are grouped: per base column, the base field
    // takes the finest grouping and coarser ones become extra (non-database) fields chained
    // through `par`, as Excel lays them out.
    let axis: Vec<&PivotField> = pt.rows.iter().chain(pt.columns.iter()).collect();
    let groupable = |f: &CField| {
        let s = &f.stats;
        s.number
            && !s.text
            && !s.boolean
            && !s.error
            && datetime_from_serial(wb.date_system, s.min).is_some()
            && datetime_from_serial(wb.date_system, s.max).is_some()
    };
    // (base column field, groupings fine → coarse)
    let mut groupings: Vec<(usize, Vec<PivotDateGroup>)> = Vec::new();
    for pf in &axis {
        let Some(b) = find(&fields, &pf.source_col) else { continue };
        if pf.date_group == PivotDateGroup::None || !fields.get(b).is_some_and(groupable) {
            continue;
        }
        match groupings.iter_mut().find(|(x, _)| *x == b) {
            Some((_, v)) => {
                if !v.contains(&pf.date_group) {
                    v.push(pf.date_group);
                }
            }
            None => groupings.push((b, vec![pf.date_group])),
        }
    }
    let fineness = |g: &PivotDateGroup| match g {
        PivotDateGroup::Seconds => 0,
        PivotDateGroup::Minutes => 1,
        PivotDateGroup::Hours => 2,
        PivotDateGroup::Days => 3,
        PivotDateGroup::Months => 4,
        PivotDateGroup::Quarters => 5,
        PivotDateGroup::Years => 6,
        PivotDateGroup::None => 7,
    };
    // Runs of numbers. (Studio addition.)
    let mut numbered: Vec<usize> = vec![];
    for pf in &axis {
        let (Some(b), Some(r)) = (find(&fields, &pf.source_col), pf.runs.filter(|r| r.by > 0.)) else { continue };
        let Some(f) = fields.get_mut(b).filter(|f| f.stats.number && !f.stats.text && f.group.is_none()) else { continue };
        let (start, end) = (r.start.unwrap_or(f.stats.min), r.end.unwrap_or(f.stats.max));
        let whole = start.fract() == 0. && end.fract() == 0. && r.by.fract() == 0.;
        let say = |v: f64| number_to_text(v);
        let mut items = vec![format!("<{}", say(start))];
        let mut a = start;
        while (a < end || a == start || whole && a == end) && items.len() < 65_536 {
            let z = if whole { a + r.by - 1. } else { a + r.by };
            items.push(if a == z { say(a) } else { format!("{}-{}", say(a), say(z)) });
            a += r.by;
        }
        items.push(format!(">{}", say(end)));
        f.group = Some(Group { by: PivotDateGroup::None, runs: Some((r.by, r.start.is_none(), r.end.is_none())), base: b, par: None, start, end, items });
        numbered.push(b);
    }
    for (b, list) in groupings.iter_mut() {
        list.sort_by_key(fineness);
        let (min, max) = fields.get(*b).map(|f| (f.stats.min, f.stats.max)).unwrap_or((0.0, 0.0));
        let (start, end) = (min.floor(), max.floor() + 1.0);
        let make = |by: PivotDateGroup| Group { by, runs: None, base: *b, par: None, start, end, items: group_items(wb.date_system, by, start, end) };
        let mut prev = *b;
        for (k, by) in list.iter().enumerate() {
            if k == 0 {
                if let Some(f) = fields.get_mut(*b) {
                    f.group = Some(make(*by));
                }
                continue;
            }
            let new = fields.len();
            let caption = group_caption(*by);
            let mut n = caption.to_string();
            let mut i = 2;
            while fields.iter().any(|f| same(&f.name, &n)) {
                n = format!("{caption}{i}");
                i += 1;
            }
            if let Some(g) = fields.get_mut(prev).and_then(|f| f.group.as_mut()) {
                g.par = Some(new);
            }
            fields.push(CField {
                name: n,
                col: None,
                stats: Stats::default(),
                items: vec![],
                index: HashMap::new(),
                itemized: false,
                group: Some(make(*by)),
                formula: None,
                dated: false,
            });
            prev = new;
        }
    }
    let mut axis_map: Vec<Option<usize>> = Vec::with_capacity(axis.len());
    for pf in &axis {
        let Some(b) = find(&fields, &pf.source_col) else {
            axis_map.push(None);
            continue;
        };
        let grouped = fields.iter().position(|f| f.group.as_ref().is_some_and(|g| g.base == b && g.by == pf.date_group));
        match grouped {
            Some(i) if pf.date_group != PivotDateGroup::None || numbered.contains(&b) => axis_map.push(Some(i)),
            _ => {
                if let Some(f) = fields.get_mut(b)
                    && f.group.is_none()
                {
                    f.itemized = true;
                }
                axis_map.push(Some(b));
            }
        }
    }
    // Page fields (filters not on an axis) need items too.
    for f in &pt.filters {
        let on_axis = axis.iter().any(|a| same(&a.source_col, &f.source_col));
        if !on_axis
            && let Some(i) = find(&fields, &f.source_col)
            && let Some(cf) = fields.get_mut(i)
        {
            cf.itemized = true;
        }
    }
    for f in fields.iter_mut() {
        if f.dated {
            // A timeline asks for every day by itself.
            f.itemized = true;
        } else if f.group.is_some() {
            f.itemized = false;
        } else if f.col.is_some() && (f.stats.text || f.stats.boolean || f.stats.error) {
            f.itemized = true;
        }
    }
    // Shared items, in order of first appearance.
    for &row in &rows {
        for f in fields.iter_mut().filter(|f| f.itemized) {
            let c = r.start.col + f.col.unwrap_or(0);
            let v = sh.value(CellRef::new(row, c)).scalar();
            let k = key(&v);
            if !f.index.contains_key(&k) && f.items.len() < MAX_ITEMS {
                f.index.insert(k, f.items.len() as u32);
                f.items.push(v);
            }
        }
    }
    // Records snapshot.
    let db_fields = fields.iter().filter(|f| f.col.is_some()).count() as u64;
    let records = if (rows.len() as u64).saturating_mul(db_fields) <= MAX_RECORD_CELLS {
        let mut s = String::new();
        for &row in &rows {
            s.push_str("<r>");
            for f in fields.iter().filter(|f| f.col.is_some()) {
                let c = r.start.col + f.col.unwrap_or(0);
                let v = sh.value(CellRef::new(row, c)).scalar();
                if f.itemized {
                    match f.index.get(&key(&v)) {
                        Some(i) => {
                            let _ = write!(s, "<x v=\"{i}\"/>");
                        }
                        None => s.push_str(&item_xml(&v, wb.date_system, false)),
                    }
                } else {
                    s.push_str(&item_xml(&v, wb.date_system, f.dated || f.group.as_ref().is_some_and(|g| g.runs.is_none())));
                }
            }
            s.push_str("</r>");
        }
        Some((rows.len() as u64, s))
    } else {
        None
    };
    // Calculated fields come after the database and grouping fields.
    for cf in &pt.calculated_fields {
        let f = cf.formula.trim();
        let f = f.strip_prefix('=').unwrap_or(f).trim();
        if cf.name.trim().is_empty() || f.is_empty() || fields.iter().any(|x| same(&x.name, &cf.name)) {
            continue;
        }
        fields.push(CField {
            name: cf.name.clone(),
            col: None,
            stats: Stats::default(),
            items: vec![],
            index: HashMap::new(),
            itemized: false,
            group: None,
            formula: Some(f.to_string()),
            dated: false,
        });
    }
    Some(Cache { fields: fields.into(), axis_map, source_xml, records })
}

fn group_items(sys: DateSystem, by: PivotDateGroup, start: f64, end: f64) -> Vec<String> {
    let mut v = vec![format!("<{}", mdy(sys, start))];
    match by {
        PivotDateGroup::Years => {
            let y0 = datetime_from_serial(sys, start).map(|d| d.year).unwrap_or(1900);
            let y1 = datetime_from_serial(sys, end - 1.0).map(|d| d.year).unwrap_or(y0).max(y0);
            for y in y0..=y1.min(y0 + 10_000) {
                v.push(y.to_string());
            }
        }
        PivotDateGroup::Quarters => v.extend((1..=4).map(|q| format!("Qtr{q}"))),
        PivotDateGroup::Months => v.extend(MONTHS.iter().map(|m| m.to_string())),
        PivotDateGroup::Hours => v.extend((0..24).map(|h| format!("{} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }))),
        PivotDateGroup::Minutes | PivotDateGroup::Seconds => v.extend((0..60).map(|m| format!(":{m:02}"))),
        PivotDateGroup::Days | PivotDateGroup::None => {
            const DAYS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            for (m, n) in MONTHS.iter().zip(DAYS) {
                for d in 1..=n {
                    v.push(format!("{d}-{m}"));
                }
            }
        }
    }
    v.push(format!(">{}", mdy(sys, end)));
    v
}

/// A cache value element (`<n>`, `<s>`, `<m>`…); `date` writes numbers as `<d>`.
fn item_xml(v: &Value, sys: DateSystem, date: bool) -> String {
    match v {
        Value::Empty => "<m/>".into(),
        Value::Number(n) => {
            if date && let Some(d) = iso(sys, *n) {
                return format!("<d v=\"{d}\"/>");
            }
            format!("<n v=\"{}\"/>", crate::xml::num(*n))
        }
        Value::Text(t) => format!("<s v=\"{}\"/>", esc_attr(t)),
        Value::Bool(b) => format!("<b v=\"{}\"/>", u8::from(*b)),
        Value::Error(e) => format!("<e v=\"{}\"/>", esc_attr(e.as_str())),
        Value::Array(_) => item_xml(&v.scalar(), sys, date),
    }
}

fn cache_xml(c: &Cache, id: u32, records_rid: Option<&str>, sys: DateSystem) -> String {
    let mut s = format!("{XML_DECL}<pivotCacheDefinition xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_REL}\"");
    match (records_rid, &c.records) {
        (Some(rid), Some((count, _))) => {
            let _ = write!(s, " r:id=\"{rid}\" recordCount=\"{count}\"");
        }
        _ => s.push_str(" saveData=\"0\""),
    }
    let least = if c.fields.iter().any(|f| f.dated) { 5 } else { 3 };
    let _ = write!(s, " refreshOnLoad=\"1\" refreshedBy=\"GridCraft\" createdVersion=\"6\" refreshedVersion=\"6\" minRefreshableVersion=\"{least}\">");
    let _ = write!(s, "<cacheSource type=\"worksheet\">{}</cacheSource>", c.source_xml);
    let _ = write!(s, "<cacheFields count=\"{}\">", c.fields.len());
    for f in c.fields.iter() {
        let dated = f.dated || f.group.as_ref().is_some_and(|g| g.runs.is_none());
        let fmt = if dated { 14 } else { 0 };
        let _ = write!(s, "<cacheField name=\"{}\" numFmtId=\"{fmt}\"", esc_attr(&f.name));
        if let Some(formula) = &f.formula {
            let _ = write!(s, " formula=\"{}\"", esc_attr(formula));
        }
        if f.col.is_none() {
            s.push_str(" databaseField=\"0\"");
        }
        s.push('>');
        let st = &f.stats;
        if f.col.is_some() {
            s.push_str("<sharedItems");
            if dated {
                s.push_str(" containsSemiMixedTypes=\"0\" containsNonDate=\"0\" containsDate=\"1\" containsString=\"0\"");
                if st.blank {
                    s.push_str(" containsBlank=\"1\"");
                }
                if let (Some(a), Some(b)) = (iso(sys, st.min), iso(sys, st.max)) {
                    let _ = write!(s, " minDate=\"{a}\" maxDate=\"{b}\"");
                }
            } else {
                let semi = st.text || st.blank || st.boolean || st.error;
                if !semi {
                    s.push_str(" containsSemiMixedTypes=\"0\"");
                }
                if !st.text {
                    s.push_str(" containsString=\"0\"");
                }
                if st.blank {
                    s.push_str(" containsBlank=\"1\"");
                }
                if st.kinds() > 1 {
                    s.push_str(" containsMixedTypes=\"1\"");
                }
                if st.number {
                    s.push_str(" containsNumber=\"1\"");
                    if !st.non_int {
                        s.push_str(" containsInteger=\"1\"");
                    }
                    let _ = write!(s, " minValue=\"{}\" maxValue=\"{}\"", crate::xml::num(st.min), crate::xml::num(st.max));
                }
                if st.long {
                    s.push_str(" longText=\"1\"");
                }
            }
            if f.itemized {
                let _ = write!(s, " count=\"{}\">", f.items.len());
                for v in &f.items {
                    s.push_str(&item_xml(v, sys, f.dated));
                }
                s.push_str("</sharedItems>");
            } else {
                s.push_str("/>");
            }
        }
        if let Some(g) = &f.group {
            s.push_str("<fieldGroup");
            if let Some(p) = g.par {
                let _ = write!(s, " par=\"{p}\"");
            }
            let _ = write!(s, " base=\"{}\">", g.base);
            if let Some((by, auto_start, auto_end)) = g.runs {
                let auto = |key: &str, on: bool| if on { String::new() } else { format!(" {key}=\"0\"") };
                let _ = write!(s, "<rangePr{}{} startNum=\"{}\" endNum=\"{}\" groupInterval=\"{}\"", auto("autoStart", auto_start), auto("autoEnd", auto_end), crate::xml::num(g.start), crate::xml::num(g.end), crate::xml::num(by));
            } else {
                let _ = write!(s, "<rangePr groupBy=\"{}\"", group_by_name(g.by));
            }
            if g.runs.is_some() {
            } else if let (Some(a), Some(b)) = (iso(sys, g.start), iso(sys, g.end)) {
                let _ = write!(s, " startDate=\"{a}\" endDate=\"{b}\"");
            }
            let _ = write!(s, "/><groupItems count=\"{}\">", g.items.len());
            for it in &g.items {
                let _ = write!(s, "<s v=\"{}\"/>", esc_attr(it));
            }
            s.push_str("</groupItems></fieldGroup>");
        }
        s.push_str("</cacheField>");
    }
    // The number slicers know it by. (Studio addition.)
    let _ = write!(s, "</cacheFields><extLst><ext uri=\"{{725AE2AE-9491-48be-B2B4-4EB974FC3084}}\" xmlns:x14=\"{NS_X14}\"><x14:pivotCacheDefinition pivotCacheId=\"{id}\"/></ext></extLst></pivotCacheDefinition>");
    s
}

fn table_xml(pt: &PivotTable, idx: usize, cache_id: u32, c: &Cache, fmt_id: &dyn Fn(&str) -> Option<u32>) -> String {
    let nf = c.fields.len();
    let find_db = |name: &str| c.fields.iter().position(|f| f.col.is_some() && same(&f.name, name));
    let row_idx: Vec<usize> = c.axis_map.iter().take(pt.rows.len()).filter_map(|x| *x).collect();
    let col_idx: Vec<usize> = c.axis_map.iter().skip(pt.rows.len()).filter_map(|x| *x).collect();
    // Filters: on an axis field → hidden items there; otherwise a page field.
    let mut hidden: HashMap<usize, &PivotFilter> = HashMap::new();
    let mut pages: Vec<(usize, &PivotFilter)> = Vec::new();
    for f in &pt.filters {
        let axis_pos = pt.rows.iter().chain(pt.columns.iter()).position(|a| same(&a.source_col, &f.source_col));
        match axis_pos {
            Some(p) => {
                if let Some(Some(i)) = c.axis_map.get(p) {
                    hidden.insert(*i, f);
                }
            }
            // A slicer's, which stands nowhere. (Studio addition.)
            None if f.aside => {
                if let Some(i) = find_db(&f.source_col) {
                    hidden.insert(i, f);
                }
            }
            None => {
                if let Some(i) = find_db(&f.source_col)
                    && !pages.iter().any(|(j, _)| *j == i)
                {
                    pages.push((i, f));
                    hidden.insert(i, f);
                }
            }
        }
    }
    let find_calc = |name: &str| c.fields.iter().position(|f| f.formula.is_some() && same(&f.name, name));
    let vals: Vec<(usize, &PivotValue)> =
        pt.values.iter().filter_map(|v| find_db(&v.source_col).or_else(|| find_calc(&v.source_col)).map(|i| (i, v))).collect();
    let axis_field = |i: usize| -> Option<&PivotField> {
        let p = c.axis_map.iter().position(|x| *x == Some(i))?;
        pt.rows.iter().chain(pt.columns.iter()).nth(p)
    };

    let compact = pt.layout == PivotLayout::Compact;
    let name = if pt.name.trim().is_empty() { format!("PivotTable{}", idx + 1) } else { pt.name.clone() };
    let mut s = format!(
        "{XML_DECL}<pivotTableDefinition xmlns=\"{NS_MAIN}\" name=\"{}\" cacheId=\"{cache_id}\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" applyFontFormats=\"0\" applyPatternFormats=\"0\" applyAlignmentFormats=\"0\" applyWidthHeightFormats=\"1\" dataCaption=\"Values\" updatedVersion=\"6\" minRefreshableVersion=\"3\" useAutoFormatting=\"1\" itemPrintTitles=\"1\" createdVersion=\"6\" indent=\"0\"",
        esc_attr(&name)
    );
    match pt.layout {
        PivotLayout::Compact => s.push_str(" outline=\"1\" outlineData=\"1\""),
        PivotLayout::Outline => s.push_str(" compact=\"0\" compactData=\"0\" outline=\"1\" outlineData=\"1\""),
        PivotLayout::Tabular => s.push_str(" compact=\"0\" compactData=\"0\""),
    }
    if !pt.show_headers {
        s.push_str(" showHeaders=\"0\"");
    }
    if !pt.grand_totals_rows {
        s.push_str(" rowGrandTotals=\"0\"");
    }
    if !pt.grand_totals_cols {
        s.push_str(" colGrandTotals=\"0\"");
    }
    // (Studio addition.)
    if let Some(w) = &pt.empty_text {
        let _ = write!(s, " missingCaption=\"{}\"", esc_attr(w));
    }
    if let Some(w) = &pt.error_text {
        let _ = write!(s, " errorCaption=\"{}\" showError=\"1\"", esc_attr(w));
    }
    s.push_str(" multipleFieldFilters=\"0\">");

    // Location: the body (report filters sit above it).
    let a = pt.anchor;
    let end = pt.last_range.map(|r| r.end).unwrap_or(a);
    let loc = RangeRef::new(a, CellRef::new(end.row.max(a.row), end.col.max(a.col)));
    let k = vals.len();
    let first_data_row = if col_idx.is_empty() { 1 } else { 1 + col_idx.len() + usize::from(k > 1) };
    let first_data_col = if row_idx.is_empty() && col_idx.is_empty() {
        0
    } else if compact {
        1
    } else {
        row_idx.len().max(1)
    };
    let _ = write!(s, "<location ref=\"{}\" firstHeaderRow=\"1\" firstDataRow=\"{first_data_row}\" firstDataCol=\"{first_data_col}\"", loc.a1());
    if !pages.is_empty() {
        let _ = write!(s, " rowPageCount=\"{}\" colPageCount=\"1\"", pages.len());
    }
    s.push_str("/>");

    // Fields.
    let _ = write!(s, "<pivotFields count=\"{nf}\">");
    for (i, f) in c.fields.iter().enumerate() {
        s.push_str("<pivotField");
        let axis = if row_idx.contains(&i) {
            Some("axisRow")
        } else if col_idx.contains(&i) {
            Some("axisCol")
        } else if pages.iter().any(|(j, _)| *j == i) {
            Some("axisPage")
        } else {
            None
        };
        if let Some(ax) = axis {
            let _ = write!(s, " axis=\"{ax}\"");
        }
        if vals.iter().any(|(j, _)| *j == i) {
            s.push_str(" dataField=\"1\"");
        }
        if f.formula.is_some() {
            s.push_str(" dragToRow=\"0\" dragToCol=\"0\" dragToPage=\"0\"");
        }
        match pt.layout {
            PivotLayout::Compact => {}
            PivotLayout::Outline => s.push_str(" compact=\"0\""),
            PivotLayout::Tabular => s.push_str(" compact=\"0\" outline=\"0\""),
        }
        if f.dated || f.group.as_ref().is_some_and(|g| g.runs.is_none()) {
            s.push_str(" numFmtId=\"14\"");
        }
        if pt.blank_rows && axis == Some("axisRow") {
            s.push_str(" insertBlankRow=\"1\"");
        }
        let filter = hidden.get(&i).copied();
        let labels = f.item_labels();
        let is_page = axis == Some("axisPage");
        // Hidden items; never hide every item (a field needs one visible item).
        let mut hide: Vec<bool> = match filter.and_then(|f| f.selected.as_ref()) {
            Some(sel) if !(is_page && sel.len() == 1) => labels.iter().map(|l| !sel.iter().any(|x| same(x, l))).collect(),
            _ => vec![false; labels.len()],
        };
        if !hide.is_empty() && hide.iter().all(|h| *h) {
            hide.iter_mut().for_each(|h| *h = false);
        }
        if is_page && hide.iter().any(|h| *h) {
            s.push_str(" multipleItemSelectionAllowed=\"1\"");
        }
        s.push_str(" showAll=\"0\"");
        if let Some(af) = axis_field(i) {
            match af.sort {
                PivotSort::Asc => s.push_str(" sortType=\"ascending\""),
                PivotSort::Desc => s.push_str(" sortType=\"descending\""),
                PivotSort::None => {}
            }
        }
        if !pt.subtotals {
            s.push_str(" defaultSubtotal=\"0\"");
        }
        if !pt.subtotals_top {
            s.push_str(" subtotalTop=\"0\"");
        }
        if axis.is_some() || f.dated || hide.iter().any(|h| *h) {
            let collapsed: &[String] = axis_field(i).map(|f| f.collapsed_items.as_slice()).unwrap_or(&[]);
            let count = labels.len() + usize::from(pt.subtotals);
            let _ = write!(s, "><items count=\"{count}\">");
            for (x, l) in labels.iter().enumerate() {
                let _ = write!(s, "<item x=\"{x}\"");
                if hide.get(x).copied().unwrap_or(false) {
                    s.push_str(" h=\"1\"");
                }
                if collapsed.iter().any(|cl| same(cl, l)) {
                    s.push_str(" sd=\"0\"");
                }
                s.push_str("/>");
            }
            if pt.subtotals {
                s.push_str("<item t=\"default\"/>");
            }
            s.push_str("</items>");
            // (Studio addition: what it is sorted by, and its labels on every row.)
            if let Some(at) = axis_field(i).and_then(|f| f.sort_by.as_ref()).and_then(|by| vals.iter().position(|(_, v)| same(&v.name, by))) {
                let _ = write!(s, "<autoSortScope><pivotArea dataOnly=\"0\" outline=\"0\" fieldPosition=\"0\"><references count=\"1\"><reference field=\"4294967294\" count=\"1\" selected=\"0\"><x v=\"{at}\"/></reference></references></pivotArea></autoSortScope>");
            }
            if pt.repeat_labels && axis == Some("axisRow") {
                let _ = write!(s, "<extLst><ext uri=\"{{2946ED86-A175-432a-8AC1-64E0C546D7DE}}\" xmlns:x14=\"{NS_X14}\"><x14:pivotField fillDownLabels=\"1\"/></ext></extLst>");
            }
            s.push_str("</pivotField>");
        } else {
            s.push_str("/>");
        }
    }
    s.push_str("</pivotFields>");

    if !row_idx.is_empty() {
        let _ = write!(s, "<rowFields count=\"{}\">", row_idx.len());
        for i in &row_idx {
            let _ = write!(s, "<field x=\"{i}\"/>");
        }
        s.push_str("</rowFields>");
    }
    let values_field = k > 1;
    if !col_idx.is_empty() || values_field {
        let _ = write!(s, "<colFields count=\"{}\">", col_idx.len() + usize::from(values_field));
        for i in &col_idx {
            let _ = write!(s, "<field x=\"{i}\"/>");
        }
        if values_field {
            s.push_str("<field x=\"-2\"/>");
        }
        s.push_str("</colFields>");
    }
    if !pages.is_empty() {
        let _ = write!(s, "<pageFields count=\"{}\">", pages.len());
        for (i, f) in &pages {
            let _ = write!(s, "<pageField fld=\"{i}\"");
            if let Some(sel) = &f.selected
                && sel.len() == 1
                && let Some(one) = sel.first()
                && let Some(x) = c.fields.get(*i).and_then(|cf| cf.item_labels().iter().position(|l| same(l, one)))
            {
                let _ = write!(s, " item=\"{x}\"");
            }
            s.push_str(" hier=\"-1\"/>");
        }
        s.push_str("</pageFields>");
    }
    if !vals.is_empty() {
        let _ = write!(s, "<dataFields count=\"{k}\">");
        let mut used: Vec<String> = Vec::new();
        for (i, v) in &vals {
            let base = if v.name.trim().is_empty() {
                format!("{} of {}", func_caption(v.func), c.fields.get(*i).map(|f| f.name.as_str()).unwrap_or(""))
            } else {
                v.name.clone()
            };
            let mut n = base.clone();
            let mut j = 2;
            while used.iter().any(|u| same(u, &n)) {
                n = format!("{base}{j}");
                j += 1;
            }
            used.push(n.clone());
            let _ = write!(s, "<dataField name=\"{}\" fld=\"{i}\"", esc_attr(&n));
            if v.func != PivotFunc::Sum {
                let _ = write!(s, " subtotal=\"{}\"", func_name(v.func));
            }
            // The field it goes along, and the place of the item it is told against. (Studio addition.)
            let named = v.base_field.as_ref().and_then(|f| {
                let p = pt.rows.iter().chain(&pt.columns).position(|a| same(&a.source_col, f))?;
                c.axis_map.get(p).copied().flatten()
            });
            let ranked = matches!(v.show_as, PivotShowAs::Rank | PivotShowAs::RankSmallest);
            let usual = if ranked { row_idx.last() } else { row_idx.first() };
            let base_field = named.or(usual.copied()).or(col_idx.first().copied()).unwrap_or(0);
            let base_item = match &v.base_item {
                PivotBase::Previous => 1_048_828,
                PivotBase::Next => 1_048_829,
                PivotBase::Item(name) => c.fields.get(base_field).and_then(|f| f.item_labels().iter().position(|l| same(l, name))).unwrap_or(0),
            };
            let x14 = match v.show_as {
                PivotShowAs::Rank => Some("rankDescending"),
                PivotShowAs::RankSmallest => Some("rankAscending"),
                PivotShowAs::PercentOfParentRowTotal => Some("percentOfParentRow"),
                PivotShowAs::PercentOfParentColumnTotal => Some("percentOfParentCol"),
                PivotShowAs::PercentOfParentTotal => Some("percentOfParent"),
                PivotShowAs::PercentRunningTotal => Some("percentOfRunningTotal"),
                _ => None,
            };
            match v.show_as {
                PivotShowAs::PercentOf | PivotShowAs::DifferenceFrom | PivotShowAs::PercentDifferenceFrom => {
                    let how = match v.show_as {
                        PivotShowAs::PercentOf => "percent",
                        PivotShowAs::DifferenceFrom => "difference",
                        _ => "percentDiff",
                    };
                    let _ = write!(s, " showDataAs=\"{how}\" baseField=\"{base_field}\" baseItem=\"{base_item}\"");
                }
                PivotShowAs::Index => s.push_str(" showDataAs=\"index\" baseField=\"0\" baseItem=\"0\""),
                PivotShowAs::Normal => s.push_str(" baseField=\"0\" baseItem=\"0\""),
                PivotShowAs::PercentOfGrandTotal => s.push_str(" showDataAs=\"percentOfTotal\" baseField=\"0\" baseItem=\"0\""),
                PivotShowAs::PercentOfColumnTotal => s.push_str(" showDataAs=\"percentOfCol\" baseField=\"0\" baseItem=\"0\""),
                PivotShowAs::PercentOfRowTotal => s.push_str(" showDataAs=\"percentOfRow\" baseField=\"0\" baseItem=\"0\""),
                PivotShowAs::RunningTotal => {
                    let _ = write!(s, " showDataAs=\"runTotal\" baseField=\"{base_field}\" baseItem=\"0\"");
                }
                PivotShowAs::Rank
                | PivotShowAs::RankSmallest
                | PivotShowAs::PercentOfParentRowTotal
                | PivotShowAs::PercentOfParentColumnTotal
                | PivotShowAs::PercentOfParentTotal
                | PivotShowAs::PercentRunningTotal => {
                    let _ = write!(s, " baseField=\"{base_field}\" baseItem=\"0\"");
                }
            }
            // A share with no format of its own is shown as one: another program shows it as a bare number. (Studio addition.)
            if let Some(id) = v.number_format.as_deref().or(is_share(v.show_as).then_some("0.00%")).and_then(fmt_id) {
                let _ = write!(s, " numFmtId=\"{id}\"");
            }
            if let Some(how) = x14 {
                let _ = write!(
                    s,
                    "><extLst><ext uri=\"{EXT_X14_DATA_FIELD}\" xmlns:x14=\"{NS_X14}\"><x14:dataField pivotShowAs=\"{how}\"/></ext></extLst></dataField>"
                );
            } else {
                s.push_str("/>");
            }
        }
        s.push_str("</dataFields>");
    }
    s.push_str("<pivotTableStyleInfo");
    if !pt.style.is_empty() {
        let _ = write!(s, " name=\"{}\"", esc_attr(&pt.style));
    }
    let _ = write!(
        s,
        " showRowHeaders=\"{}\" showColHeaders=\"{}\" showRowStripes=\"{}\" showColStripes=\"{}\" showLastColumn=\"1\"/>",
        u8::from(pt.row_headers),
        u8::from(pt.col_headers),
        u8::from(pt.row_stripes),
        u8::from(pt.col_stripes)
    );
    s.push_str(&rules_xml(pt, c, &vals));
    s.push_str("</pivotTableDefinition>");
    s
}

/// The rules of the fields, as the file's `filters`. (Studio addition.)
fn rules_xml(pt: &PivotTable, c: &Cache, vals: &[(usize, &PivotValue)]) -> String {
    let mut all: Vec<String> = vec![];
    let title = |op: &str| {
        let op = match op {
            "greater" => "greaterThan",
            "greaterOrEqual" => "greaterThanOrEqual",
            "less" => "lessThan",
            "lessOrEqual" => "lessThanOrEqual",
            o => o,
        };
        let mut x = op.to_string();
        if let Some(f) = x.get_mut(..1) {
            f.make_ascii_uppercase();
        }
        x
    };
    let ops = |op: &str, a: &str, b: &str| -> String {
        let one = |how: &str, val: String| format!("<customFilter{} val=\"{}\"/>", if how == "equal" { String::new() } else { format!(" operator=\"{how}\"") }, esc_attr(&val));
        match op {
            "between" => format!("<customFilters and=\"1\">{}{}</customFilters>", one("greaterThanOrEqual", a.into()), one("lessThanOrEqual", b.into())),
            "notBetween" => format!("<customFilters>{}{}</customFilters>", one("lessThan", a.into()), one("greaterThan", b.into())),
            _ => {
                let (how, val) = match op {
                    "notEqual" => ("notEqual", a.to_string()),
                    "beginsWith" => ("equal", format!("{a}*")),
                    "notBeginsWith" => ("notEqual", format!("{a}*")),
                    "endsWith" => ("equal", format!("*{a}")),
                    "notEndsWith" => ("notEqual", format!("*{a}")),
                    "contains" => ("equal", format!("*{a}*")),
                    "notContains" => ("notEqual", format!("*{a}*")),
                    "greater" => ("greaterThan", a.to_string()),
                    "greaterOrEqual" => ("greaterThanOrEqual", a.to_string()),
                    "less" => ("lessThan", a.to_string()),
                    "lessOrEqual" => ("lessThanOrEqual", a.to_string()),
                    _ => ("equal", a.to_string()),
                };
                format!("<customFilters>{}</customFilters>", one(how, val))
            }
        }
    };
    for f in &pt.filters {
        let Some(rule) = &f.rule else { continue };
        let on_axis = pt.rows.iter().chain(&pt.columns).position(|a| same(&a.source_col, &f.source_col)).and_then(|p| c.axis_map.get(p).copied().flatten());
        let Some(fld) = on_axis.or_else(|| c.fields.iter().position(|x| x.col.is_some() && same(&x.name, &f.source_col))) else { continue };
        let at = |name: &str| vals.iter().position(|(_, v)| same(&v.name, name)).unwrap_or(0);
        let id = all.len() + 1;
        let (attrs, inner) = match rule {
            PivotRule::Label { op, a, b } => {
                let second = if matches!(op.as_str(), "between" | "notBetween") { format!(" stringValue2=\"{}\"", esc_attr(b)) } else { String::new() };
                (format!("type=\"caption{}\" evalOrder=\"-1\" id=\"{id}\" stringValue1=\"{}\"{second}", title(op), esc_attr(a)), ops(op, a, b))
            }
            PivotRule::Value { op, value, a, b } => (format!("type=\"value{}\" evalOrder=\"-1\" id=\"{id}\" iMeasureFld=\"{}\"", title(op), at(value)), ops(op, &crate::xml::num(*a), &crate::xml::num(*b))),
            PivotRule::Dates { from, to } => (format!("type=\"dateBetween\" evalOrder=\"-1\" id=\"{id}\" name=\"{}\"", esc_attr(&f.source_col)), crate::slicers::days_rule(*from, *to)),
            PivotRule::Top { bottom, how, n, value } => {
                let kind = match how {
                    PivotTop::Items => "count",
                    PivotTop::Percent => "percent",
                    PivotTop::Sum => "sum",
                };
                let n = crate::xml::num(*n);
                let less = if *bottom { " top=\"0\"" } else { "" };
                let of = if *how == PivotTop::Percent { " percent=\"1\"" } else { "" };
                (format!("type=\"{kind}\" evalOrder=\"-1\" id=\"{id}\" iMeasureFld=\"{}\"", at(value)), format!("<top10{less}{of} val=\"{n}\" filterVal=\"{n}\"/>"))
            }
        };
        let whole = if matches!(rule, PivotRule::Dates { .. }) { "<extLst><ext uri=\"{0605FD5F-26C8-4aeb-8148-2DB25E43C511}\" xmlns:x15=\"http://schemas.microsoft.com/office/spreadsheetml/2010/11/main\"><x15:pivotFilter useWholeDay=\"1\"/></ext></extLst>" } else { "" };
        all.push(format!("<filter fld=\"{fld}\" {attrs}><autoFilter ref=\"A1\"><filterColumn colId=\"0\">{inner}</filterColumn></autoFilter>{whole}</filter>"));
    }
    if all.is_empty() { String::new() } else { format!("<filters count=\"{}\">{}</filters>", all.len(), all.concat()) }
}

/// A rule as the file has it. (Studio addition.)
fn read_rule(e: &El, vals: &[PivotValue]) -> Option<PivotRule> {
    let kind = e.attr("type")?;
    let of = |k: &str| e.attr_u32("iMeasureFld").and_then(|i| vals.get(i as usize)).map(|v| v.name.clone()).unwrap_or_else(|| k.to_string());
    let op = |rest: &str| -> String {
        let mut x = rest.to_string();
        if let Some(f) = x.get_mut(..1) {
            f.make_ascii_lowercase();
        }
        match x.as_str() {
            "greaterThan" => "greater".into(),
            "greaterThanOrEqual" => "greaterOrEqual".into(),
            "lessThan" => "less".into(),
            "lessThanOrEqual" => "lessOrEqual".into(),
            _ => x,
        }
    };
    let column = e.path(&["autoFilter", "filterColumn"]);
    if kind == "dateBetween" {
        let nums: Vec<f64> = column?.child("customFilters")?.kids("customFilter").filter_map(|c| c.attr_f64("val")).collect();
        return Some(PivotRule::Dates { from: *nums.first()?, to: *nums.get(1)? });
    }
    if let Some(rest) = kind.strip_prefix("caption") {
        return Some(PivotRule::Label { op: op(rest), a: e.attr("stringValue1").unwrap_or("").into(), b: e.attr("stringValue2").unwrap_or("").into() });
    }
    if let Some(rest) = kind.strip_prefix("value") {
        let nums: Vec<f64> = column?.child("customFilters")?.kids("customFilter").filter_map(|c| c.attr_f64("val")).collect();
        return Some(PivotRule::Value { op: op(rest), value: of(""), a: *nums.first()?, b: nums.get(1).copied().unwrap_or(0.) });
    }
    let how = match kind {
        "count" => PivotTop::Items,
        "percent" => PivotTop::Percent,
        "sum" => PivotTop::Sum,
        _ => return None,
    };
    let top = column?.child("top10")?;
    Some(PivotRule::Top { bottom: !top.flag("top", true), how, n: top.attr_f64("val")?, value: of("") })
}

// ================================================================ reading

/// A cache field as read.
#[derive(Clone, Debug, Default)]
struct FieldIn {
    name: String,
    database: bool,
    /// Shared item captions.
    items: Vec<String>,
    /// (base field, grouping, group item captions); grouping `None` = unsupported grouping.
    group: Option<(Option<usize>, Option<PivotDateGroup>, Vec<String>)>,
    /// Its runs of numbers. (Studio addition.)
    runs: Option<PivotRuns>,
    /// A calculated field's formula.
    formula: Option<String>,
}

impl FieldIn {
    fn labels(&self) -> &[String] {
        match &self.group {
            Some((_, _, items)) if !items.is_empty() => items,
            _ => &self.items,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct CacheIn {
    source: String,
    fields: Vec<FieldIn>,
}

/// Workbook-level pivot cache lookup, filled from `<pivotCaches>`; caches are parsed once.
#[derive(Default)]
pub struct CachesIn {
    by_id: HashMap<u32, String>,
    parsed: HashMap<String, Option<CacheIn>>,
    next_id: u32,
    /// The caches as they are written, for the workbook to keep. (Studio addition.)
    pub kept: gridcraft_model::Preserved,
}

impl CachesIn {
    pub fn new(wb_xml: &El, wb_rels: &[crate::package::Rel]) -> CachesIn {
        let mut by_id = HashMap::new();
        if let Some(pc) = wb_xml.child("pivotCaches") {
            for c in pc.kids("pivotCache") {
                if let (Some(id), Some(rid)) = (c.attr_u32("cacheId"), c.attr("id"))
                    && let Some(r) = wb_rels.iter().find(|r| r.id == rid)
                {
                    by_id.insert(id, r.target.clone());
                }
            }
        }
        CachesIn { by_id, parsed: HashMap::new(), next_id: 1, kept: Default::default() }
    }

    /// Keeps a cache's own part and its records, once. (Studio addition.)
    fn keep(&mut self, cx: &mut Ctx<'_>, part: &str) -> Option<()> {
        let slot = format!("pivot-part:{part}");
        if self.kept.parts.iter().any(|p| p.name == slot) {
            return Some(());
        }
        let bytes = cx.pkg.read(part).ok()??;
        let text = String::from_utf8(crate::xml::to_utf8(&bytes).into_owned()).ok()?;
        let rels = crate::passthrough::raw_rels(cx, part).ok()?;
        for r in rels.iter().filter(|r| !r.external) {
            let data = cx.pkg.read(&r.target).ok()??;
            self.kept.parts.push(gridcraft_model::PreservedPart { name: format!("pivot-part:{}", r.target), content_type: String::new(), data: data.into(), rels: vec![] });
        }
        self.kept.parts.push(gridcraft_model::PreservedPart { name: slot, content_type: String::new(), data: text.into_bytes().into(), rels });
        if let Some((id, _)) = self.by_id.iter().find(|(_, p)| p.as_str() == part) {
            self.kept.elements.push(gridcraft_model::PreservedXml { slot: format!("pivot-id:{part}"), xml: id.to_string() });
        }
        Some(())
    }
}

fn item_label_el(e: &El, sys: DateSystem) -> String {
    let v = e.attr("v").unwrap_or("");
    match e.name.as_str() {
        "m" => "(blank)".into(),
        "n" => v.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(number_to_text).unwrap_or_else(|| v.to_string()),
        "b" => if matches!(v.trim(), "1" | "true") { "TRUE" } else { "FALSE" }.into(),
        "d" => crate::sheet_read::parse_iso_datetime(v, sys).map(number_to_text).unwrap_or_else(|| v.to_string()),
        _ => v.to_string(),
    }
}

fn read_cache(cx: &mut Ctx<'_>, part: &str, sheet_name: &str) -> Option<CacheIn> {
    let x = cx.optional_xml(part).ok().flatten()?;
    if x.name != "pivotCacheDefinition" {
        cx.warn(format!("{part} is not a pivot cache definition; its PivotTable was kept as plain cells"));
        return None;
    }
    let src = x.child("cacheSource");
    let ty = src.and_then(|s| s.attr("type")).unwrap_or("worksheet");
    if ty != "worksheet" {
        cx.warn(format!("PivotTables with a {ty} data source are not supported; kept as plain cells"));
        return None;
    }
    let ws = src.and_then(|s| s.child("worksheetSource"));
    let source = match ws {
        Some(w) if w.attr("name").is_some_and(|n| !n.trim().is_empty()) => w.attr("name").unwrap_or("").trim().to_string(),
        Some(w) => {
            if w.attr("id").is_some() {
                cx.warn("a PivotTable's source is in another workbook; its source reference may not resolve");
            }
            let r = w.attr("ref").map(|r| r.replace('$', "")).and_then(|r| RangeRef::parse(&r));
            let Some(r) = r else {
                cx.warn("a PivotTable's source reference is missing or invalid; kept as plain cells");
                return None;
            };
            let sheet = w.attr("sheet").filter(|s| !s.is_empty()).unwrap_or(sheet_name);
            format!("{}!{}", quote_sheet(sheet), abs_range(&r))
        }
        None => {
            cx.warn("a PivotTable's cache has no worksheet source; kept as plain cells");
            return None;
        }
    };
    let sys = cx.date_system;
    let mut fields = Vec::new();
    if let Some(cf) = x.child("cacheFields") {
        for f in cf.kids("cacheField").take(MAX_FIELDS) {
            let items = f.child("sharedItems").map(|si| si.children.iter().map(|e| item_label_el(e, sys)).collect()).unwrap_or_default();
            let group = f.child("fieldGroup").map(|g| {
                let base = g.attr_u32("base").map(|b| b as usize);
                let by = match g.child("rangePr").map(|r| r.attr("groupBy").unwrap_or("range")) {
                    Some("years") => Some(PivotDateGroup::Years),
                    Some("quarters") => Some(PivotDateGroup::Quarters),
                    Some("months") => Some(PivotDateGroup::Months),
                    Some("days") => Some(PivotDateGroup::Days),
                    Some("hours") => Some(PivotDateGroup::Hours),
                    Some("minutes") => Some(PivotDateGroup::Minutes),
                    Some("seconds") => Some(PivotDateGroup::Seconds),
                    // Runs of numbers have a length. (Studio addition.)
                    Some("range") if g.child("discretePr").is_none() => Some(PivotDateGroup::None),
                    _ => None,
                };
                let gi = g.child("groupItems").map(|gi| gi.children.iter().map(|e| item_label_el(e, sys)).collect()).unwrap_or_default();
                (base, by, gi)
            });
            fields.push(FieldIn {
                name: f.attr("name").unwrap_or("").to_string(),
                database: f.flag("databaseField", true),
                items,
                group,
                runs: f.path(&["fieldGroup", "rangePr"]).filter(|r| r.attr("groupBy").unwrap_or("range") == "range").map(|r| PivotRuns {
                    start: r.attr_f64("startNum").filter(|_| !r.flag("autoStart", true)),
                    end: r.attr_f64("endNum").filter(|_| !r.flag("autoEnd", true)),
                    by: r.attr_f64("groupInterval").unwrap_or(1.),
                }),
                formula: f.attr("formula").map(str::to_string),
            });
        }
    }
    if fields.is_empty() {
        cx.warn("a PivotTable's cache has no fields; kept as plain cells");
        return None;
    }
    Some(CacheIn { source, fields })
}

/// Reads the PivotTables related to a worksheet part.
pub fn read_pivots(cx: &mut Ctx<'_>, caches: &mut CachesIn, sheet_part: &str, sheet_name: &str) -> Result<(Vec<PivotTable>, Vec<gridcraft_model::PreservedXml>), IoError> {
    let rels = cx.pkg.rels(sheet_part)?;
    let mut out = Vec::new();
    let mut kept = Vec::new();
    for rel in rels.iter().filter(|r| r.kind == "pivotTable" && !r.external) {
        let Some(x) = cx.optional_xml(&rel.target)? else { continue };
        if x.name != "pivotTableDefinition" {
            cx.warn(format!("{} is not a PivotTable definition; skipped", rel.target));
            continue;
        }
        // The cache: the table's own relationship, else the workbook's cache id.
        let trels = cx.pkg.rels(&rel.target)?;
        let cache_part = trels
            .iter()
            .find(|r| r.kind == "pivotCacheDefinition" && !r.external)
            .map(|r| r.target.clone())
            .or_else(|| x.attr_u32("cacheId").and_then(|id| caches.by_id.get(&id).cloned()));
        let Some(cache_part) = cache_part else {
            cx.warn(format!("PivotTable in {} has no cache; kept as plain cells", rel.target));
            continue;
        };
        let cache = match caches.parsed.get(&cache_part) {
            Some(c) => c.clone(),
            None => {
                let c = read_cache(cx, &cache_part, sheet_name);
                caches.parsed.insert(cache_part.clone(), c.clone());
                c
            }
        };
        // The report as it is written, for as long as nothing the model says of it changes. (Studio addition.)
        let raw = cx.pkg.read(&rel.target)?.and_then(|b| String::from_utf8(crate::xml::to_utf8(&b).into_owned()).ok()).and_then(|x| crate::whole::part_text(&x)).filter(|_| caches.keep(cx, &cache_part).is_some());
        let mut put = |slot: String, xml: String| kept.push(gridcraft_model::PreservedXml { slot, xml });
        let read = cache.and_then(|cache| read_table(cx, &x, &cache, caches.next_id));
        match (read, raw) {
            (Some(pt), raw) => {
                caches.next_id = caches.next_id.saturating_add(1);
                if let Some(raw) = raw {
                    put(format!("pivot:{}", pt.name), raw);
                    put(format!("pivot-was:{}", pt.name), said_of(&pt));
                    put(format!("pivot-cache:{}", pt.name), cache_part);
                }
                out.push(pt);
            }
            (None, Some(raw)) => {
                put(format!("pivot-lone:{}", rel.target), raw);
                put(format!("pivot-lone-cache:{}", rel.target), cache_part);
            }
            (None, None) => cx.lost(format!("the PivotTable in {}", rel.target)),
        }
    }
    Ok((out, kept))
}

/// A pivot field's data items (not subtotal or grand-total items).
fn items_of(e: &El) -> Vec<&El> {
    e.child("items").map(|it| it.kids("item").filter(|i| i.attr("t").is_none_or(|t| t == "data")).collect()).unwrap_or_default()
}

/// (source column name, date grouping) of a cache field used on an axis.
fn field_ref(cx: &mut Ctx<'_>, cache: &CacheIn, i: usize) -> Option<(String, PivotDateGroup)> {
    let f = cache.fields.get(i)?;
    if f.formula.is_some() {
        cx.warn("calculated PivotTable fields are not supported");
        return None;
    }
    match &f.group {
        Some((base, by, _)) => {
            let by = match by {
                Some(b) => *b,
                None => {
                    cx.warn(format!("PivotTable grouping of \"{}\" is not supported; the field is ungrouped", f.name));
                    PivotDateGroup::None
                }
            };
            let base_name = if f.database { f.name.clone() } else { base.and_then(|b| cache.fields.get(b))?.name.clone() };
            Some((base_name, by))
        }
        None if !f.database => {
            cx.warn(format!("PivotTable field \"{}\" (grouped items) is not supported", f.name));
            None
        }
        None => Some((f.name.clone(), PivotDateGroup::None)),
    }
}

fn read_table(cx: &mut Ctx<'_>, x: &El, cache: &CacheIn, id: u32) -> Option<PivotTable> {
    let mut pt = PivotTable { id, ..PivotTable::default() };
    if let Some(n) = x.attr("name").filter(|n| !n.trim().is_empty()) {
        pt.name = n.to_string();
    } else {
        pt.name = format!("PivotTable{id}");
    }
    pt.source = cache.source.clone();
    let Some(loc) = x.child("location").and_then(|l| l.attr("ref")).and_then(|r| RangeRef::parse(&r.replace('$', ""))) else {
        cx.warn(format!("PivotTable \"{}\" has no valid location; kept as plain cells", pt.name));
        return None;
    };
    let pfs: Vec<&El> = x.child("pivotFields").map(|p| p.kids("pivotField").collect()).unwrap_or_default();
    let pf = |i: usize| pfs.get(i).copied();
    let idx_list = |name: &str, attr: &str| -> Vec<i64> {
        x.child(name).map(|e| e.children.iter().filter_map(|f| f.attr_i64(attr)).collect()).unwrap_or_default()
    };
    let row_x = idx_list("rowFields", "x");
    let col_x = idx_list("colFields", "x");
    let pages: Vec<&El> = x.child("pageFields").map(|p| p.kids("pageField").collect()).unwrap_or_default();

    // Layout from the first axis field (pivotField defaults: compact and outline on).
    let first_axis = row_x.iter().chain(col_x.iter()).find(|i| **i >= 0).and_then(|i| pf(*i as usize));
    let (compact, outline) = match first_axis {
        Some(f) => (f.flag("compact", true), f.flag("outline", true)),
        None => (x.flag("compact", true), x.flag("outline", false)),
    };
    pt.layout = if compact {
        PivotLayout::Compact
    } else if outline {
        PivotLayout::Outline
    } else {
        PivotLayout::Tabular
    };
    if let Some(f) = first_axis {
        pt.subtotals = f.flag("defaultSubtotal", true);
        pt.subtotals_top = f.flag("subtotalTop", true);
    }
    pt.grand_totals_rows = x.flag("rowGrandTotals", true);
    pt.grand_totals_cols = x.flag("colGrandTotals", true);
    pt.show_headers = x.flag("showHeaders", true);
    pt.style = x.child("pivotTableStyleInfo").and_then(|s| s.attr("name")).unwrap_or("").to_string();
    if x.flag("dataOnRows", false) {
        cx.warn(format!("PivotTable \"{}\": values on rows are shown on columns", pt.name));
    }
    if x.child("calculatedItems").is_some() {
        cx.warn(format!("PivotTable \"{}\": calculated items are not supported", pt.name));
    }

    let mut filters: Vec<PivotFilter> = Vec::new();

    let axis = |cx: &mut Ctx<'_>, list: &[i64], filters: &mut Vec<PivotFilter>| -> Vec<PivotField> {
        let mut v = Vec::new();
        for &i in list {
            if i < 0 {
                continue;
            }
            let i = i as usize;
            let Some((name, group)) = field_ref(cx, cache, i) else { continue };
            let labels = cache.fields.get(i).map(|f| f.labels().to_vec()).unwrap_or_default();
            let runs = cache.fields.get(i).and_then(|f| f.runs);
            let mut f = PivotField { source_col: name.clone(), date_group: group, sort: PivotSort::None, runs, ..Default::default() };
            if let Some(e) = pf(i) {
                f.sort = match e.attr("sortType") {
                    Some("ascending") => PivotSort::Asc,
                    Some("descending") => PivotSort::Desc,
                    _ => PivotSort::None,
                };
                let items = items_of(e);
                let lab = |it: &El| it.attr_u32("x").and_then(|k| labels.get(k as usize)).cloned();
                f.collapsed_items = items.iter().filter(|it| !it.flag("sd", true)).filter_map(|it| lab(it)).collect();
                if items.iter().any(|it| it.flag("h", false)) {
                    let shown: Vec<String> = items.iter().filter(|it| !it.flag("h", false)).filter_map(|it| lab(it)).collect();
                    if !filters.iter().any(|ff| same(&ff.source_col, &name)) {
                        filters.push(PivotFilter { source_col: name.clone(), selected: Some(shown), ..Default::default() });
                    }
                }
            }
            v.push(f);
        }
        v
    };
    let mut page_filters = Vec::new();
    for p in &pages {
        let Some(i) = p.attr_i64("fld").filter(|i| *i >= 0).map(|i| i as usize) else { continue };
        let Some((name, _)) = field_ref(cx, cache, i) else { continue };
        let labels = cache.fields.get(i).map(|f| f.labels().to_vec()).unwrap_or_default();
        let selected = if let Some(k) = p.attr_u32("item") {
            labels.get(k as usize).map(|l| vec![l.clone()])
        } else {
            pf(i).and_then(|e| {
                let items = items_of(e);
                items.iter().any(|it| it.flag("h", false)).then(|| {
                    items
                        .iter()
                        .filter(|it| !it.flag("h", false))
                        .filter_map(|it| it.attr_u32("x").and_then(|k| labels.get(k as usize)).cloned())
                        .collect()
                })
            })
        };
        page_filters.push(PivotFilter { source_col: name, selected, ..Default::default() });
    }
    let mut axis_filters = Vec::new();
    pt.rows = axis(cx, &row_x, &mut axis_filters);
    pt.columns = axis(cx, &col_x, &mut axis_filters);
    filters.extend(page_filters);
    filters.extend(axis_filters);
    pt.filters = filters;

    // Values.
    if let Some(df) = x.child("dataFields") {
        for d in df.kids("dataField") {
            let Some(i) = d.attr_u32("fld").map(|i| i as usize) else { continue };
            let Some(f) = cache.fields.get(i) else { continue };
            let func = match d.attr("subtotal") {
                None => PivotFunc::Sum,
                Some(s) => func_from(s).unwrap_or_else(|| {
                    cx.warn(format!("PivotTable function {s} is not supported; using Sum"));
                    PivotFunc::Sum
                }),
            };
            let ext = d
                .child("extLst")
                .into_iter()
                .flat_map(|l| l.kids("ext"))
                .filter_map(|e| e.child("dataField"))
                .find_map(|e| e.attr("pivotShowAs").map(str::to_string));
            let show_as = match (ext.as_deref(), d.attr("showDataAs")) {
                (Some("rankDescending"), _) => PivotShowAs::Rank,
                (Some("rankAscending"), _) => PivotShowAs::RankSmallest,
                (Some("percentOfParentRow"), _) => PivotShowAs::PercentOfParentRowTotal,
                (Some("percentOfParentCol"), _) => PivotShowAs::PercentOfParentColumnTotal,
                (Some("percentOfParent"), _) => PivotShowAs::PercentOfParentTotal,
                (Some("percentOfRunningTotal"), _) => PivotShowAs::PercentRunningTotal,
                (Some(other), _) => {
                    cx.warn(format!("PivotTable show-values-as {other} is not supported"));
                    PivotShowAs::Normal
                }
                (None, None | Some("normal")) => PivotShowAs::Normal,
                (None, Some("percentOfTotal")) => PivotShowAs::PercentOfGrandTotal,
                (None, Some("percentOfCol")) => PivotShowAs::PercentOfColumnTotal,
                (None, Some("percentOfRow")) => PivotShowAs::PercentOfRowTotal,
                (None, Some("runTotal")) => PivotShowAs::RunningTotal,
                (None, Some("percent")) => PivotShowAs::PercentOf,
                (None, Some("difference")) => PivotShowAs::DifferenceFrom,
                (None, Some("percentDiff")) => PivotShowAs::PercentDifferenceFrom,
                (None, Some("index")) => PivotShowAs::Index,
                (None, Some(other)) => {
                    cx.warn(format!("PivotTable show-values-as {other} is not supported"));
                    PivotShowAs::Normal
                }
            };
            let number_format = d
                .attr_u32("numFmtId")
                .filter(|id| *id != 0)
                .and_then(|id| crate::tables::builtin_format(id).map(str::to_string).or_else(|| cx.num_fmts.get(&id).cloned()));
            let name = d.attr("name").map(str::to_string).unwrap_or_else(|| format!("{} of {}", func_caption(func), f.name));
            // (Studio addition: what it goes along and is told against.)
            let along = !matches!(show_as, PivotShowAs::Normal | PivotShowAs::PercentOfGrandTotal | PivotShowAs::PercentOfColumnTotal | PivotShowAs::PercentOfRowTotal | PivotShowAs::Index | PivotShowAs::PercentOfParentRowTotal | PivotShowAs::PercentOfParentColumnTotal);
            // The one it goes along when none is named is not named: the first of the rows, and for a rank the last.
            let ranked = matches!(show_as, PivotShowAs::Rank | PivotShowAs::RankSmallest);
            let rows = || row_x.iter().filter(|i| **i >= 0);
            let usual = if ranked { rows().last() } else { rows().next() }.or(col_x.iter().find(|i| **i >= 0)).map(|i| *i as u32);
            let base = d.attr_u32("baseField").filter(|i| Some(*i) != usual).and_then(|i| cache.fields.get(i as usize)).filter(|_| along);
            let base_field = base.map(|f| match &f.group {
                Some((Some(b), ..)) => cache.fields.get(*b).map_or_else(|| f.name.clone(), |x| x.name.clone()),
                _ => f.name.clone(),
            });
            let base_item = match d.attr_u32("baseItem") {
                Some(1_048_829) => PivotBase::Next,
                Some(i) if i < 1_048_828 && matches!(show_as, PivotShowAs::PercentOf | PivotShowAs::DifferenceFrom | PivotShowAs::PercentDifferenceFrom) => {
                    d.attr_u32("baseField").and_then(|b| cache.fields.get(b as usize)).and_then(|f| f.labels().get(i as usize)).map_or(PivotBase::Previous, |l| PivotBase::Item(l.clone()))
                }
                _ => PivotBase::Previous,
            };
            let number_format = number_format.filter(|n: &String| !(is_share(show_as) && n == "0.00%"));
            pt.values.push(PivotValue { source_col: f.name.clone(), func, name, show_as, number_format, base_field, base_item });
        }
    }
    // What a slicer keeps out of a field that stands nowhere in the report. (Studio addition.)
    for (i, e) in pfs.iter().enumerate().filter(|(_, e)| e.attr("axis").is_none() && items_of(e).iter().any(|it| it.flag("h", false))) {
        let Some((name, _)) = field_ref(cx, cache, i) else { continue };
        let labels = cache.fields.get(i).map(|f| f.labels().to_vec()).unwrap_or_default();
        let shown = items_of(e).iter().filter(|it| !it.flag("h", false)).filter_map(|it| it.attr_u32("x").and_then(|k| labels.get(k as usize)).cloned()).collect();
        if !pt.filters.iter().any(|f| same(&f.source_col, &name)) {
            pt.filters.push(PivotFilter { source_col: name, selected: Some(shown), aside: true, ..Default::default() });
        }
    }
    // (Studio addition: the rules, what a field is sorted by, and how the report is dressed.)
    for e in x.child("filters").into_iter().flat_map(|f| f.kids("filter")) {
        let name = e.attr_u32("fld").and_then(|i| field_ref(cx, cache, i as usize)).map(|(n, _)| n);
        match name.zip(read_rule(e, &pt.values)) {
            Some((name, rule)) => match pt.filters.iter_mut().find(|f| same(&f.source_col, &name)) {
                Some(f) => f.rule = Some(rule),
                None => pt.filters.push(PivotFilter { aside: !pt.rows.iter().chain(&pt.columns).any(|a| same(&a.source_col, &name)), source_col: name, rule: Some(rule), ..Default::default() }),
            },
            None => cx.warn(format!("PivotTable \"{}\": a filter is not supported", pt.name)),
        }
    }
    for (i, e) in pfs.iter().enumerate() {
        let by = e.path(&["autoSortScope", "pivotArea", "references"]).into_iter().flat_map(|r| r.kids("reference")).find(|r| r.attr("field") == Some("4294967294"));
        let Some(value) = by.and_then(|r| r.child("x")).and_then(|x| x.attr_u32("v")).and_then(|v| pt.values.get(v as usize)).map(|v| v.name.clone()) else { continue };
        if let Some((name, group)) = field_ref(cx, cache, i)
            && let Some(f) = pt.rows.iter_mut().chain(pt.columns.iter_mut()).find(|f| same(&f.source_col, &name) && f.date_group == group)
        {
            f.sort_by = Some(value);
        }
    }
    let on_rows: Vec<&&El> = row_x.iter().filter(|i| **i >= 0).filter_map(|i| pfs.get(*i as usize)).collect();
    pt.blank_rows = on_rows.iter().any(|e| e.flag("insertBlankRow", false));
    pt.repeat_labels = on_rows.iter().any(|e| e.child("extLst").into_iter().flat_map(|l| l.kids("ext")).any(|x| x.child("pivotField").is_some_and(|p| p.flag("fillDownLabels", false))));
    if let Some(s) = x.child("pivotTableStyleInfo") {
        (pt.row_headers, pt.col_headers, pt.row_stripes, pt.col_stripes) = (s.flag("showRowHeaders", false), s.flag("showColHeaders", false), s.flag("showRowStripes", false), s.flag("showColStripes", false));
    }
    pt.empty_text = x.attr("missingCaption").map(str::to_string);
    pt.error_text = x.attr("errorCaption").filter(|_| x.flag("showError", false)).map(str::to_string);

    // Calculated fields of the cache (each PivotTable on it can use them).
    for f in &cache.fields {
        if let Some(formula) = &f.formula
            && !f.name.trim().is_empty()
            && !pt.calculated_fields.iter().any(|c| same(&c.name, &f.name))
        {
            let formula = formula.trim();
            let formula = if formula.starts_with('=') { formula.to_string() } else { format!("={formula}") };
            pt.calculated_fields.push(PivotCalcField { name: f.name.clone(), formula });
        }
    }

    pt.anchor = loc.start;
    let above = if pages.is_empty() { 0 } else { pages.len() as u32 + 1 };
    pt.last_range = Some(RangeRef::new(CellRef::new(loc.start.row.saturating_sub(above), loc.start.col), loc.end));
    Some(pt)
}
