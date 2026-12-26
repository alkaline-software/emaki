//! Slicers and timelines (MS-XLSX `slicers`, `slicerCacheDefinition`, `timelines`, `timelineCacheDefinition`): read into the model's [`Slicer`]s and written from them. What is chosen is the filter's of the table or the report a slicer is of. (Studio addition.)

use std::collections::HashMap;
use std::fmt::Write as _;

use gridcraft_core::date::{datetime_from_serial, serial_from_ymd};
use gridcraft_core::DateSystem;
use gridcraft_model::{Anchor, PivotRule, PreservedXml, Slicer, SlicerLook, TimeLevel, Timeline, Workbook};

use crate::package::Rel;
use crate::pivot::PivotWriter;
use crate::read::Ctx;
use crate::write::{NS_MAIN, Out, Rels, XML_DECL};
use crate::xml::{El, esc_attr, num};

const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const NS_X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const REL_SLICER: &str = "http://schemas.microsoft.com/office/2007/relationships/slicer";
const REL_SLICER_CACHE: &str = "http://schemas.microsoft.com/office/2007/relationships/slicerCache";
const REL_TIMELINE: &str = "http://schemas.microsoft.com/office/2011/relationships/timeline";
const REL_TIMELINE_CACHE: &str = "http://schemas.microsoft.com/office/2011/relationships/timelineCache";
/// A point of the grid in the file's units.
const EMU: f64 = crate::tables::EMU_PER_PX;

// ================================================================ reading

/// A cache as read: what a slicer is of.
#[derive(Clone, Default)]
struct CacheIn {
    source: String,
    /// The table's number in the file and the column's in the table.
    table: Option<(u32, u32)>,
    /// The number of the sheet and the name of the report.
    pivots: Vec<(u32, String)>,
    descending: bool,
    mark_empty: bool,
    empty_last: bool,
    hide_empty: bool,
    span: Option<(f64, f64)>,
}

fn day(s: &str, sys: DateSystem) -> Option<f64> {
    crate::sheet_read::parse_iso_datetime(s, sys).map(f64::floor)
}

fn ext<'a>(x: &'a El, name: &str) -> Option<&'a El> {
    x.child("extLst")?.kids("ext").find_map(|e| e.child(name))
}

fn read_cache(x: &El, sys: DateSystem) -> CacheIn {
    let tabular = x.path(&["data", "tabular"]);
    let of_table = ext(x, "tableSlicerCache");
    let says = tabular.or(of_table);
    let cross = says.and_then(|t| t.attr("crossFilter")).unwrap_or("showItemsWithDataAtTop");
    let span = x.child("state").filter(|s| s.attr("filterType") != Some("unknown")).and_then(|s| s.child("selection"));
    CacheIn {
        source: x.attr("sourceName").unwrap_or("").to_string(),
        table: of_table.and_then(|t| Some((t.attr_u32("tableId")?, t.attr_u32("column")?))),
        pivots: x.child("pivotTables").into_iter().flat_map(|p| p.kids("pivotTable")).filter_map(|p| Some((p.attr_u32("tabId")?, p.attr("name")?.to_string()))).collect(),
        descending: says.and_then(|t| t.attr("sortOrder")) == Some("descending"),
        mark_empty: cross != "none",
        empty_last: cross == "showItemsWithDataAtTop",
        hide_empty: ext(x, "slicerCacheHideItemsWithNoData").is_some(),
        span: span.and_then(|s| Some((day(s.attr("startDate")?, sys)?, day(s.attr("endDate")?, sys)?))),
    }
}

/// Reads the slicers of every sheet, whose places `places` has by the sheet's part. Those of what is not here are kept from being lost by a warning.
pub fn read(cx: &mut Ctx<'_>, wb: &mut Workbook, wb_xml: &El, wb_rels: &[Rel], sheets: &[(usize, String, Vec<(String, Anchor)>)]) {
    let mut caches: HashMap<String, CacheIn> = HashMap::new();
    for r in wb_rels.iter().filter(|r| matches!(r.kind.as_str(), "slicerCache" | "timelineCache")) {
        let Ok(Some(x)) = cx.pkg.read_xml(&r.target) else {
            cx.lost("a slicer's cache");
            continue;
        };
        if let Some(name) = x.attr("name") {
            caches.insert(name.to_string(), read_cache(&x, cx.date_system));
        }
    }
    let tabs: Vec<Option<u32>> = wb_xml.child("sheets").into_iter().flat_map(|s| s.kids("sheet")).map(|s| s.attr_u32("sheetId")).collect();
    let sheet_named = |id: u32| {
        let i = tabs.iter().position(|t| *t == Some(id))?;
        let name = wb_xml.child("sheets")?.kids("sheet").nth(i)?.attr("name")?;
        wb.sheet_index(name).and_then(|i| Some(wb.sheet(i)?.name.clone()))
    };
    let mut made: Vec<(usize, Slicer, Vec<PreservedXml>)> = vec![];
    for (si, part, places) in sheets {
        let rels = cx.pkg.rels(part).unwrap_or_default();
        for r in rels.iter().filter(|r| matches!(r.kind.as_str(), "slicer" | "timeline")) {
            let Ok(Some(x)) = cx.pkg.read_xml(&r.target) else {
                cx.lost("a sheet's slicers");
                continue;
            };
            for e in x.children.iter().filter(|e| matches!(e.name.as_str(), "slicer" | "timeline")) {
                let name = e.attr("name").unwrap_or("").to_string();
                let Some(c) = e.attr("cache").and_then(|c| caches.get(c)) else {
                    cx.lost(format!("the slicer \"{name}\""));
                    continue;
                };
                let (mut table, mut column) = (String::new(), c.source.clone());
                if let Some((id, col)) = c.table {
                    let found = cx.tables.iter().find(|t| t.0 == id).and_then(|t| Some((t.1.clone(), t.2.iter().find(|x| x.0 == col)?.1.clone())));
                    let Some((t, col)) = found else {
                        cx.lost(format!("the slicer \"{name}\""));
                        continue;
                    };
                    (table, column) = (t, col);
                }
                let pivots: Vec<(String, String)> = c.pivots.iter().filter_map(|(id, n)| Some((sheet_named(*id)?, n.clone()))).collect();
                let known = |(s, n): &(String, String)| wb.sheet_index(s).and_then(|i| wb.sheet(i)).is_some_and(|s| s.pivots.iter().any(|p| p.name == *n));
                let Some((_, anchor)) = places.iter().find(|(n, _)| *n == name).filter(|_| !table.is_empty() || !pivots.is_empty() && pivots.iter().all(known)) else {
                    cx.lost(format!("the slicer \"{name}\""));
                    continue;
                };
                let time = e.name == "timeline";
                let usual = SlicerLook::default();
                let level = match e.attr("level") {
                    Some("0") => TimeLevel::Years,
                    Some("1") => TimeLevel::Quarters,
                    Some("3") => TimeLevel::Days,
                    _ => TimeLevel::Months,
                };
                let sl = Slicer {
                    id: cx.next_object_id(),
                    table,
                    column,
                    caption: e.attr("caption").map_or_else(|| name.clone(), str::to_string),
                    anchor: *anchor,
                    selected: None,
                    columns: e.attr_u32("columnCount").unwrap_or(1).clamp(1, 20),
                    name: name.clone(),
                    pivots,
                    look: SlicerLook {
                        style: e.attr("style").unwrap_or(if time { "TimeSlicerStyleLight1" } else { "SlicerStyleLight1" }).to_string(),
                        header: e.flag(if time { "showHeader" } else { "showCaption" }, true),
                        row: e.attr_f64("rowHeight").map_or(usual.row, |h| (h / EMU) as f32),
                        descending: c.descending,
                        mark_empty: c.mark_empty,
                        empty_last: c.empty_last,
                        hide_empty: c.hide_empty,
                    },
                    timeline: time.then_some(Timeline { level, chosen: c.span }),
                };
                let more = crate::whole::but(e, &["name", "cache", "caption", "columnCount", "style", "showCaption", "showHeader", "rowHeight", "level"]);
                let kept = if more.is_empty() { vec![] } else { vec![PreservedXml { slot: format!("slicer:{name}"), xml: more }] };
                made.push((*si, sl, kept));
            }
        }
    }
    for (si, sl, kept) in made {
        if let Some(sheet) = wb.sheet_mut(si) {
            sheet.slicers.push(sl);
            if !kept.is_empty() {
                std::sync::Arc::make_mut(sheet.preserved.get_or_insert_default()).elements.extend(kept);
            }
        }
    }
    // What a table has chosen is its filter's, and a timeline's its reports'.
    for sheet in &mut wb.sheets {
        for sl in std::sync::Arc::make_mut(sheet).slicers.iter_mut() {
            sl.selected = None;
        }
    }
}

/// The names of the slicers in an anchor's words.
pub fn named_in(raw: &str) -> Option<String> {
    let at = raw.find(":slicer ").or_else(|| raw.find(":timeslicer "))?;
    let tag = &raw[at..at + raw[at..].find('>')?];
    let from = tag.find(" name=\"")? + 7;
    let name = &tag[from..from + tag[from..].find('"')?];
    crate::xml::parse(format!("<a n=\"{name}\"/>").as_bytes()).ok()?.attr("n").map(str::to_string)
}

// ================================================================ writing

/// The caches of a workbook's slicers: one for all those of one column or field.
#[derive(Default)]
pub struct Plan {
    /// (sheet, place among its slicers) → cache.
    of: HashMap<(usize, usize), usize>,
    caches: Vec<(String, Slicer)>,
}

pub fn plan(wb: &Workbook) -> Plan {
    let mut p = Plan::default();
    for (si, sheet) in wb.sheets.iter().enumerate() {
        for (i, sl) in sheet.slicers.iter().enumerate().filter(|(_, sl)| stands(wb, sl)) {
            let same = |c: &Slicer| c.table.eq_ignore_ascii_case(&sl.table) && c.column.eq_ignore_ascii_case(&sl.column) && c.pivots == sl.pivots && c.timeline.is_some() == sl.timeline.is_some();
            let at = p.caches.iter().position(|(_, c)| same(c)).unwrap_or_else(|| {
                let bare: String = sl.column.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
                let base = format!("{}_{bare}", if sl.timeline.is_some() { "NativeTimeline" } else { "Slicer" });
                let taken = |n: &str| p.caches.iter().any(|(x, _)| x.eq_ignore_ascii_case(n)) || wb.names.iter().any(|x| x.name.eq_ignore_ascii_case(n) && !x.formula.contains("#N/A"));
                let name = if taken(&base) { (1..).map(|n| format!("{base}{n}")).find(|n| !taken(n)).unwrap_or_default() } else { base };
                p.caches.push((name, sl.clone()));
                p.caches.len() - 1
            });
            p.of.insert((si, i), at);
        }
    }
    p
}

/// Whether what a slicer is of is still there.
fn stands(wb: &Workbook, sl: &Slicer) -> bool {
    if sl.pivots.is_empty() {
        return wb.table(&sl.table).and_then(|(s, t)| wb.sheet(s)?.tables.get(t)).is_some_and(|t| t.column_index(&sl.column).is_some());
    }
    sl.pivots.iter().any(|(s, n)| wb.sheet_index(s).and_then(|i| wb.sheet(i)).is_some_and(|s| s.pivots.iter().any(|p| p.name.eq_ignore_ascii_case(n))))
}

/// A sheet's slicers that are written, with their numbers there: 0 a report's, 1 a table's, 2 a line of time.
pub fn on_sheet<'a>(wb: &'a Workbook, si: usize, plan: &Plan) -> Vec<(u8, &'a Slicer, String)> {
    let kind = |sl: &Slicer| if sl.timeline.is_some() { 2 } else { u8::from(sl.pivots.is_empty()) };
    let all = wb.sheet(si).into_iter().flat_map(|s| s.slicers.iter().enumerate());
    all.filter_map(|(i, sl)| Some((kind(sl), sl, plan.caches.get(*plan.of.get(&(si, i))?)?.0.clone()))).collect()
}

/// Writes a sheet's slicer parts and answers with what names them in its extensions.
pub fn write_sheet(wb: &Workbook, si: usize, rels: &mut Rels, out: &mut Out) -> String {
    let all = on_sheet(wb, si, &out.slicers);
    let mut s = String::new();
    for kind in 0..3u8 {
        let some: Vec<_> = all.iter().filter(|x| x.0 == kind).collect();
        if some.is_empty() {
            continue;
        }
        out.slicer_parts += 1;
        let n = out.slicer_parts;
        let mut inner = String::new();
        for (_, sl, cache) in some {
            let had = wb.sheet(si).and_then(|s| crate::whole::part(s.preserved.as_deref(), &format!("slicer:{}", sl.name))).unwrap_or_default();
            let _ = write!(inner, "<{} name=\"{}\" cache=\"{}\" caption=\"{}\"", if kind == 2 { "timeline" } else { "slicer" }, esc_attr(&sl.name), esc_attr(cache), esc_attr(&sl.caption));
            if let Some(t) = sl.timeline {
                let level = t.level as u8;
                if !sl.look.header {
                    inner.push_str(" showHeader=\"0\"");
                }
                let _ = write!(inner, " level=\"{level}\"");
                if !had.contains("selectionLevel") {
                    let _ = write!(inner, " selectionLevel=\"{level}\"");
                }
                if sl.look.style != "TimeSlicerStyleLight1" {
                    let _ = write!(inner, " style=\"{}\"", esc_attr(&sl.look.style));
                }
                let _ = write!(inner, "{had}/>");
                continue;
            }
            if sl.columns != 1 {
                let _ = write!(inner, " columnCount=\"{}\"", sl.columns);
            }
            if !sl.look.header {
                inner.push_str(" showCaption=\"0\"");
            }
            if sl.look.style != "SlicerStyleLight1" {
                let _ = write!(inner, " style=\"{}\"", esc_attr(&sl.look.style));
            }
            let _ = write!(inner, "{had} rowHeight=\"{}\"/>", (f64::from(sl.look.row) * EMU).round() as i64);
        }
        if kind == 2 {
            out.part(&format!("xl/timelines/timeline{n}.xml"), Some("application/vnd.ms-excel.timeline+xml"), format!("{XML_DECL}<timelines xmlns=\"{NS_X15}\" xmlns:x=\"{NS_MAIN}\">{inner}</timelines>").into_bytes());
            let id = rels.add_uri(REL_TIMELINE, &format!("../timelines/timeline{n}.xml"));
            let _ = write!(s, "<ext uri=\"{{7E03D99C-DC04-49d9-9315-930204A7B6E9}}\" xmlns:x15=\"{NS_X15}\"><x15:timelineRefs><x15:timelineRef r:id=\"{id}\"/></x15:timelineRefs></ext>");
        } else {
            out.part(&format!("xl/slicers/slicer{n}.xml"), Some("application/vnd.ms-excel.slicer+xml"), format!("{XML_DECL}<slicers xmlns=\"{NS_X14}\" xmlns:x=\"{NS_MAIN}\">{inner}</slicers>").into_bytes());
            let id = rels.add_uri(REL_SLICER, &format!("../slicers/slicer{n}.xml"));
            let (uri, more) = if kind == 0 { ("{A8765BA9-456A-4dab-B4F3-ACF838C121DE}", String::new()) } else { ("{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}", format!(" xmlns:x15=\"{NS_X15}\"")) };
            let _ = write!(s, "<ext uri=\"{uri}\"{more} xmlns:x14=\"{NS_X14}\"><x14:slicerList><x14:slicer r:id=\"{id}\"/></x14:slicerList></ext>");
        }
    }
    s
}

/// A slicer in a sheet's drawing.
pub fn frame(kind: u8, sl: &Slicer, id: usize, words: &str) -> String {
    let (needs, inner) = match kind {
        0 => ("xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" Requires=\"a14\"", "<a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2010/slicer\"><sle:slicer xmlns:sle=\"http://schemas.microsoft.com/office/drawing/2010/slicer\""),
        1 => ("xmlns:sle15=\"http://schemas.microsoft.com/office/drawing/2012/slicer\" Requires=\"sle15\"", "<a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2010/slicer\"><sle:slicer xmlns:sle=\"http://schemas.microsoft.com/office/drawing/2010/slicer\""),
        _ => ("xmlns:tsle=\"http://schemas.microsoft.com/office/drawing/2012/timeslicer\" Requires=\"tsle\"", "<a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2012/timeslicer\"><tsle:timeslicer xmlns:tsle=\"http://schemas.microsoft.com/office/drawing/2012/timeslicer\""),
    };
    let name = esc_attr(&sl.name);
    let size = format!("<a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/>", (f64::from(sl.anchor.width) * EMU) as i64, (f64::from(sl.anchor.height) * EMU) as i64);
    format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice {needs}><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{name}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic>{inner} name=\"{name}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr><a:spLocks noTextEdit=\"1\"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr><a:xfrm>{size}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:prstClr val=\"white\"/></a:solidFill><a:ln w=\"1\"><a:solidFill><a:prstClr val=\"green\"/></a:solidFill></a:ln></xdr:spPr><xdr:txBody><a:bodyPr vertOverflow=\"clip\" horzOverflow=\"clip\"/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\" sz=\"1100\"/><a:t>{}</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>",
        esc_attr(words)
    )
}

fn iso(sys: DateSystem, serial: f64) -> String {
    datetime_from_serial(sys, serial).map(|d| format!("{:04}-{:02}-{:02}T00:00:00", d.year, d.month, d.day)).unwrap_or_default()
}

/// Writes the caches, and answers with the names they are known by and what stands for them in the workbook's extensions.
pub fn write_caches(wb: &Workbook, pivots: &PivotWriter, out: &mut Out, wb_rels: &mut Rels) -> (Vec<String>, String) {
    let plan = std::mem::take(&mut out.slicers);
    let mut ids: [Vec<String>; 3] = Default::default();
    let mut names = vec![];
    for (n, (name, sl)) in plan.caches.iter().enumerate() {
        let n = n + 1;
        let mut s = String::new();
        let tabs: String = sl.pivots.iter().filter_map(|(sheet, p)| Some(format!("<pivotTable tabId=\"{}\" name=\"{}\"/>", wb.sheet_index(sheet)? + 1, esc_attr(p)))).collect();
        let first = sl.pivots.iter().find_map(|(sheet, p)| {
            let si = wb.sheet_index(sheet)?;
            Some((si, wb.sheet(si)?.pivots.iter().position(|x| x.name.eq_ignore_ascii_case(p))?))
        });
        let info = first.and_then(|k| pivots.info(k));
        let pt = first.and_then(|(si, pi)| wb.sheet(si)?.pivots.get(pi));
        let filter = pt.and_then(|p| p.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&sl.column)));
        if sl.timeline.is_some() {
            let id = info.map_or(0, |i| i.0);
            let (a, z) = pt.and_then(|p| pivots.days(wb, first.map_or(0, |k| k.0), p, &sl.column)).unwrap_or((1., 366.));
            let year = |v: f64| datetime_from_serial(wb.date_system, v).map_or(1900, |d| d.year);
            let bound = |y: i32| serial_from_ymd(wb.date_system, i64::from(y), 1, 1).unwrap_or(1.);
            let chosen = match filter.and_then(|f| f.rule.as_ref()) {
                Some(PivotRule::Dates { from, to }) => Some((*from, *to)),
                _ => None,
            };
            let _ = write!(s, "{XML_DECL}<timelineCacheDefinition xmlns=\"{NS_X15}\" xmlns:x=\"{NS_MAIN}\" name=\"{}\" sourceName=\"{}\"><pivotTables>{tabs}</pivotTables><state{} minimalRefreshVersion=\"6\" lastRefreshVersion=\"6\" pivotCacheId=\"{id}\"", esc_attr(name), esc_attr(&sl.column), if chosen.is_some() { " singleRangeFilterState=\"1\"" } else { "" });
            // Excel takes the filter for its own by the days alone: with the report's name or the filter's number it lets go of both at the next refresh.
            match chosen {
                Some((from, to)) => {
                    let _ = write!(s, " filterType=\"dateBetween\"><selection startDate=\"{}\" endDate=\"{}\"/>", iso(wb.date_system, from), iso(wb.date_system, to));
                }
                None => s.push_str(" filterType=\"unknown\">"),
            }
            let _ = write!(s, "<bounds startDate=\"{}\" endDate=\"{}\"/></state></timelineCacheDefinition>", iso(wb.date_system, bound(year(a))), iso(wb.date_system, bound(year(z) + 1)));
            out.part(&format!("xl/timelineCaches/timelineCache{n}.xml"), Some("application/vnd.ms-excel.timelineCache+xml"), s.into_bytes());
            ids[2].push(wb_rels.add_uri(REL_TIMELINE_CACHE, &format!("timelineCaches/timelineCache{n}.xml")));
            names.push(name.clone());
            continue;
        }
        let mut says = String::new();
        if sl.look.descending {
            says.push_str(" sortOrder=\"descending\"");
        }
        match (sl.look.mark_empty, sl.look.empty_last) {
            (false, _) => says.push_str(" crossFilter=\"none\""),
            (true, false) => says.push_str(" crossFilter=\"showItemsWithNoData\""),
            _ => {}
        }
        let _ = write!(s, "{XML_DECL}<slicerCacheDefinition xmlns=\"{NS_X14}\" xmlns:x=\"{NS_MAIN}\" name=\"{}\" sourceName=\"{}\">", esc_attr(name), esc_attr(&sl.column));
        let hide = if sl.look.hide_empty { format!("<x:ext uri=\"{{470722E0-AACD-4C17-9CDC-17EF765DBC7E}}\" xmlns:x15=\"{NS_X15}\"><x15:slicerCacheHideItemsWithNoData/></x:ext>") } else { String::new() };
        if sl.pivots.is_empty() {
            let column = wb.table(&sl.table).and_then(|(si, ti)| wb.sheet(si)?.tables.get(ti)?.column_index(&sl.column)).unwrap_or(0) + 1;
            let id = out.table_ids.get(&sl.table.to_lowercase()).copied().unwrap_or(1);
            let _ = write!(s, "<extLst><x:ext uri=\"{{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}}\" xmlns:x15=\"{NS_X15}\"><x15:tableSlicerCache tableId=\"{id}\" column=\"{column}\"{says}/></x:ext>{hide}</extLst>");
        } else {
            let labels = info.and_then(|i| i.1.iter().find(|(n, _)| n.eq_ignore_ascii_case(&sl.column))).map(|(_, l)| l.clone()).unwrap_or_default();
            let picked = filter.and_then(|f| f.selected.as_ref());
            let _ = write!(s, "<pivotTables>{tabs}</pivotTables><data><tabular pivotCacheId=\"{}\"{says}><items count=\"{}\">", info.map_or(0, |i| i.0), labels.len());
            for (x, l) in labels.iter().enumerate() {
                let on = picked.is_none_or(|p| p.iter().any(|v| v.to_lowercase() == l.to_lowercase()));
                let _ = write!(s, "<i x=\"{x}\"{}/>", if on { " s=\"1\"" } else { "" });
            }
            s.push_str("</items></tabular></data>");
            if !hide.is_empty() {
                let _ = write!(s, "<extLst>{hide}</extLst>");
            }
        }
        s.push_str("</slicerCacheDefinition>");
        out.part(&format!("xl/slicerCaches/slicerCache{n}.xml"), Some("application/vnd.ms-excel.slicerCache+xml"), s.into_bytes());
        ids[usize::from(sl.pivots.is_empty())].push(wb_rels.add_uri(REL_SLICER_CACHE, &format!("slicerCaches/slicerCache{n}.xml")));
        names.push(name.clone());
    }
    let mut ext = String::new();
    let list = |ids: &[String], tag: &str| ids.iter().map(|i| format!("<{tag} r:id=\"{i}\"/>")).collect::<String>();
    if !ids[0].is_empty() {
        let _ = write!(ext, "<ext uri=\"{{BBE1A952-AA13-448e-AADC-164F8A28A991}}\" xmlns:x14=\"{NS_X14}\"><x14:slicerCaches>{}</x14:slicerCaches></ext>", list(&ids[0], "x14:slicerCache"));
    }
    if !ids[1].is_empty() {
        let _ = write!(ext, "<ext uri=\"{{46BE6895-7355-4a93-B00E-2C351335B9C9}}\" xmlns:x15=\"{NS_X15}\"><x15:slicerCaches xmlns:x14=\"{NS_X14}\">{}</x15:slicerCaches></ext>", list(&ids[1], "x14:slicerCache"));
    }
    if !ids[2].is_empty() {
        let _ = write!(ext, "<ext uri=\"{{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}}\" xmlns:x15=\"{NS_X15}\"><x15:timelineCacheRefs>{}</x15:timelineCacheRefs></ext>", list(&ids[2], "x15:timelineCacheRef"));
    }
    (names, ext)
}

/// A timeline's days as a report's filter has them.
pub fn days_rule(from: f64, to: f64) -> String {
    format!("<customFilters and=\"1\"><customFilter operator=\"greaterThanOrEqual\" val=\"{}\"/><customFilter operator=\"lessThanOrEqual\" val=\"{}\"/></customFilters>", num(from), num(to))
}
