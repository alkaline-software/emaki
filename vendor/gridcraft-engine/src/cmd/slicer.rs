//! Slicers and timelines: buttons over the cells that filter a table's column or a field of PivotTables. (Studio change: upstream's were a table's alone, over the sheet's own filter.)
//!
//! What is chosen is kept in one place, the filter it sets: a table's in its [`Table::filter`], a report's in its [`PivotFilter`]. A slicer only shows it.

use gridcraft_core::{CellRef, Value};
use gridcraft_model::*;
use serde_json::{Value as Json, json};

use super::data::{Home, apply_filter, passes, set_criterion};
use super::*;
use crate::pivot as pv;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("insert.slicer", "Slicer", ["Insert", "Filters"], None, "{table?: name | pivot?: name, column?: \"Region\", columns?: 1, at?: \"H2\", width?, height?}", has_doc, insert_slicer),
        cmd!("table.insertSlicer", "Insert Slicer", ["Table", "Tools"], None, "{table?, column?: \"Region\", columns?: 1, at?, width?, height?}", has_doc, insert_slicer),
        cmd!("insert.timeline", "Timeline", ["Insert", "Filters"], None, "{pivot?: name, field, level?: years|quarters|months|days, at?, width?, height?}", has_doc, insert_timeline),
        cmd!("slicer.toggle", "Toggle Slicer Value", [], None, "{slicer?: id, value: \"East\", multi?: false}", has_doc, slicer_toggle),
        cmd!("slicer.choose", "Choose Slicer Values", [], None, "{slicer?: id, values: [..] | null (all)}", has_doc, slicer_choose),
        cmd!("slicer.selectAll", "Clear Slicer Filter", [], None, "{slicer?: id}", has_doc, slicer_select_all),
        cmd!("slicer.clear", "Clear Slicer Filter", [], None, "{slicer?: id}", has_doc, slicer_select_all),
        cmd!("slicer.delete", "Delete Slicer", [], None, "{slicer?: id}", has_doc, slicer_delete),
        cmd!("slicer.set", "Slicer Settings", [], None, "{slicer?: id, caption?, columns?, header?, style?, row?, descending?, hideEmpty?, markEmpty?, emptyLast?, pivots?: [[sheet, name]], level?}", has_doc, slicer_set),
        cmd!("slicer.span", "Choose a Span of Time", [], None, "{slicer?: id, from: serial | null (all), to?: serial}", has_doc, slicer_span),
    ]
}

/// A button of a slicer: its words, whether it is chosen, and whether anything is behind it as the other filters stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub value: String,
    pub on: bool,
    pub live: bool,
}

/// The table a slicer is of, as (sheet, table, column).
fn table_of(wb: &Workbook, sl: &Slicer) -> Option<(usize, usize, usize)> {
    let (si, ti) = wb.table(&sl.table).filter(|_| sl.pivots.is_empty())?;
    let ci = wb.sheet(si)?.tables.get(ti)?.column_index(&sl.column)?;
    Some((si, ti, ci))
}

/// The reports a slicer filters, as (sheet, report).
pub fn pivots_of(wb: &Workbook, sl: &Slicer) -> Vec<(usize, usize)> {
    let find = |(sheet, name): &(String, String)| {
        let si = wb.sheet_index(sheet)?;
        Some((si, wb.sheet(si)?.pivots.iter().position(|p| p.name.eq_ignore_ascii_case(name))?))
    };
    sl.pivots.iter().filter_map(find).collect()
}

/// What a slicer has chosen, by the filter it sets; none for all.
pub fn chosen(wb: &Workbook, sl: &Slicer) -> Option<Vec<String>> {
    if let Some((si, ti, ci)) = table_of(wb, sl) {
        let t = wb.sheet(si)?.tables.get(ti)?;
        return t.filter.iter().find(|(o, _)| *o as usize == ci).and_then(|(_, c)| match c {
            FilterCriterion::Values { values, .. } => Some(values.clone()),
            _ => None,
        });
    }
    let (si, pi) = *pivots_of(wb, sl).first()?;
    let pt = wb.sheet(si)?.pivots.get(pi)?;
    pt.filters.iter().find(|f| f.source_col.eq_ignore_ascii_case(&sl.column))?.selected.clone()
}

/// A slicer's buttons in their order.
pub fn slicer_items(wb: &Workbook, sl: &Slicer) -> Vec<Tile> {
    let picked = chosen(wb, sl);
    let mut all: Vec<(String, bool)> = vec![];
    if let Some((si, ti, ci)) = table_of(wb, sl) {
        let Some(sh) = wb.sheet(si) else { return vec![] };
        let Some((t, dr)) = sh.tables.get(ti).and_then(|t| Some((t, t.data_range()?))) else { return vec![] };
        // What the other columns let through.
        let rest: Vec<(u32, FilterCriterion)> = t.filter.iter().filter(|(o, _)| *o as usize != ci).cloned().collect();
        let head = RangeRef::new(CellRef::new(dr.start.row.saturating_sub(1), dr.start.col), dr.end);
        let through = if rest.is_empty() { vec![] } else { passes(wb, si, &AutoFilter { range: head, criteria: rest }) };
        let mut at: std::collections::HashMap<String, usize> = Default::default();
        let mut keys: Vec<(Value, String, bool)> = vec![];
        for (i, row) in (dr.start.row..=dr.end.row).enumerate() {
            let c = CellRef::new(row, dr.start.col + ci as u32);
            let text = crate::display::cell_text(wb, sh, c);
            if text.is_empty() {
                continue;
            }
            let live = through.get(i).is_none_or(|x| x.1);
            match at.get(&text.to_lowercase()).and_then(|k| keys.get_mut(*k)) {
                Some(k) => k.2 |= live,
                None => {
                    at.insert(text.to_lowercase(), keys.len());
                    keys.push((sh.value(c), text, live));
                }
            }
        }
        keys.sort_by(|a, b| gridcraft_core::sort_compare(&a.0, &b.0));
        all = keys.into_iter().map(|(_, t, l)| (t, l)).collect();
    } else if let Some((si, pi)) = pivots_of(wb, sl).first().copied()
        && let Some(pt) = wb.sheet(si).and_then(|s| s.pivots.get(pi))
        && let Ok(src) = pv::read_source(wb, &pt.source, si)
        && let Some(c) = src.col(&sl.column)
    {
        let group = |name: &str, c: usize| pt.rows.iter().chain(&pt.columns).find(|f| f.source_col.eq_ignore_ascii_case(name)).map(|f| pv::group_of(f, &src, c)).unwrap_or_default();
        let own = group(&sl.column, c);
        let mut others: Vec<(usize, pv::Grp, &PivotFilter)> = vec![];
        for f in pt.filters.iter().filter(|f| !f.source_col.eq_ignore_ascii_case(&sl.column)) {
            if let Some(c) = src.col(&f.source_col) {
                others.push((c, group(&f.source_col, c), f));
            }
        }
        let fmt = |c: usize| src.formats.get(c).map(String::as_str).unwrap_or("General");
        let ok = |rec: &[Value]| {
            others.iter().all(|(c, g, f)| {
                let v = rec.get(*c).unwrap_or(&Value::Empty);
                let days = match &f.rule {
                    Some(PivotRule::Dates { from, to }) => v.as_f64().is_some_and(|n| (*from..=*to).contains(&n.floor())),
                    _ => true,
                };
                days && f.selected.as_ref().is_none_or(|s| {
                    let l = pv::item_label(wb, v, *g, fmt(*c));
                    s.iter().any(|x| x.eq_ignore_ascii_case(&l))
                })
            })
        };
        let mut live: std::collections::HashSet<String> = Default::default();
        for rec in src.rows.iter().filter(|r| ok(r)) {
            live.insert(pv::item_label(wb, rec.get(c).unwrap_or(&Value::Empty), own, fmt(c)).to_lowercase());
        }
        all = pv::distinct_labels(wb, &src, c, own, 100_000).into_iter().map(|l| (l.clone(), live.contains(&l.to_lowercase()))).collect();
    }
    if sl.look.descending {
        all.reverse();
    }
    if sl.look.hide_empty {
        all.retain(|x| x.1);
    } else if sl.look.empty_last && sl.look.mark_empty {
        all.sort_by_key(|x| !x.1);
    }
    let on = |v: &str| picked.as_ref().is_none_or(|p| p.iter().any(|x| x.eq_ignore_ascii_case(v)));
    all.into_iter().map(|(value, live)| Tile { on: on(&value), live: live || !sl.look.mark_empty, value }).collect()
}

/// The first and the last date a timeline runs over.
pub fn time_ends(wb: &Workbook, sl: &Slicer) -> Option<(f64, f64)> {
    let (si, pi) = *pivots_of(wb, sl).first()?;
    let pt = wb.sheet(si)?.pivots.get(pi)?;
    let src = pv::read_source(wb, &pt.source, si).ok()?;
    let c = src.col(&sl.column)?;
    let days = || src.rows.iter().filter_map(|r| r.get(c)?.as_f64()).map(f64::floor);
    let (a, z) = (days().fold(f64::INFINITY, f64::min), days().fold(f64::NEG_INFINITY, f64::max));
    (a.is_finite() && z.is_finite()).then_some((a, z))
}

/// Sets what a slicer has chosen in what it filters.
fn give(cx: &mut Ctx, sl: &Slicer, pick: Option<Vec<String>>, days: Option<Option<(f64, f64)>>) -> Result<()> {
    if let Some((si, ti, ci)) = table_of(&cx.wb, sl) {
        let crit = pick.map(|values| FilterCriterion::Values { values, blanks: false });
        set_criterion(cx.sheet_mut(si)?, Home::Table(ti), ci as u32, crit);
        apply_filter(&mut cx.wb, si, Home::Table(ti));
        cx.structural = true;
        return Ok(());
    }
    for (si, pi) in pivots_of(&cx.wb, sl) {
        if let Some(pt) = cx.sheet_mut(si)?.pivots.get_mut(pi) {
            let on_axis = pt.rows.iter().chain(&pt.columns).any(|f| f.source_col.eq_ignore_ascii_case(&sl.column));
            let at = pt.filters.iter().position(|f| f.source_col.eq_ignore_ascii_case(&sl.column));
            let mut f = at.map(|i| pt.filters.remove(i)).unwrap_or_else(|| PivotFilter { source_col: sl.column.clone(), aside: true, ..Default::default() });
            match days {
                Some(span) => f.rule = span.map(|(from, to)| PivotRule::Dates { from, to }),
                None => f.selected.clone_from(&pick),
            }
            if f.selected.is_some() || f.rule.is_some() || !(on_axis || f.aside) {
                pt.filters.insert(at.unwrap_or(pt.filters.len()), f);
            }
        }
        pv::refresh(&mut cx.wb, si, pi, false).map_err(EngineError::Other)?;
    }
    cx.structural = true;
    Ok(())
}

fn free_name(wb: &Workbook, base: &str) -> String {
    let taken = |n: &str| wb.sheets.iter().any(|s| s.slicers.iter().any(|x| x.name.eq_ignore_ascii_case(n)));
    if !taken(base) { base.to_string() } else { (1..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap_or_else(|| base.to_string()) }
}

fn placed(s: &Session, p: &Json, w: f64, h: f64) -> Result<Anchor> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let at = d.selection.active;
    let beside = sh.table_at(at).map(|t| t.range).or_else(|| sh.pivots.iter().filter_map(|x| x.last_range).find(|r| r.contains(at)));
    let (row, col) = beside.map_or((at.row, at.col + 1), |r| (r.start.row, r.end.col.saturating_add(2)));
    let cell = cell_param(s, p, "at")?.unwrap_or_else(|| CellRef::new(row, col.min(gridcraft_core::MAX_COLS - 1)));
    // Each a little past the ones made before it.
    let step = sh.slicers.iter().filter(|x| x.anchor.cell == cell).count() as f32 * 16.;
    let size = |k: &str, or: f64| f64_param(p, k).unwrap_or(or).clamp(40., 10_000.) as f32;
    Ok(Anchor { cell, dx: 4. + step, dy: 4. + step, width: size("width", w), height: size("height", h), mode: AnchorMode::MoveOnly })
}

/// The report named, or the one the active cell is in.
fn report(s: &Session, p: &Json) -> Option<(usize, usize)> {
    let d = s.doc().ok()?;
    if let Some(n) = str_param(p, "pivot") {
        return d.wb.sheets.iter().enumerate().find_map(|(i, sh)| Some((i, sh.pivots.iter().position(|x| x.name.eq_ignore_ascii_case(n))?)));
    }
    let at = d.selection.active;
    Some((d.wb.active_sheet, d.wb.active()?.pivots.iter().position(|x| x.last_range.is_some_and(|r| r.contains(at)))?))
}

fn insert_slicer(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    let columns = u32_param(p, "columns").unwrap_or(1).clamp(1, 20);
    let asked = str_param(p, "column").or_else(|| str_param(p, "field"));
    let id = d.wb.next_object_id();
    let (table, column, pivots) = if let Some((si, pi)) = report(s, p).filter(|_| p.get("table").is_none()) {
        let owner = d.wb.sheet(si).ok_or(EngineError::NoDocument)?;
        let pt = owner.pivots.get(pi).ok_or(EngineError::NoDocument)?;
        let src = pv::read_source(&d.wb, &pt.source, si).map_err(EngineError::Other)?;
        let want = asked.map(str::to_string).or_else(|| pt.rows.first().map(|f| f.source_col.clone())).unwrap_or_default();
        let column = src.col(&want).and_then(|c| src.headers.get(c).cloned()).ok_or_else(|| bad("insert.slicer", format!("the report has no field `{want}`")))?;
        (String::new(), column, vec![(owner.name.clone(), pt.name.clone())])
    } else {
        let t = match str_param(p, "table") {
            Some(name) => sh.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name)),
            None => sh.table_at(d.selection.active),
        }
        .ok_or_else(|| EngineError::Other("Select a cell inside a table first, or pass `table`.".into()))?;
        let column = match asked {
            Some(c) => t.columns.iter().find(|tc| tc.name.eq_ignore_ascii_case(c)).map(|tc| tc.name.clone()).ok_or_else(|| bad("insert.slicer", format!("table has no column `{c}`")))?,
            None => {
                let idx = d.selection.active.col.checked_sub(t.range.start.col).map(|o| o as usize).filter(|o| *o < t.columns.len()).unwrap_or(0);
                t.columns.get(idx).map(|tc| tc.name.clone()).ok_or_else(|| bad("insert.slicer", "the table has no columns"))?
            }
        };
        (t.name.clone(), column, vec![])
    };
    let slicer = Slicer { id, table, name: free_name(&d.wb, &column), caption: column.clone(), column, anchor: placed(s, p, 192., 264.)?, selected: None, columns, pivots, look: Default::default(), timeline: None };
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.slicers.push(slicer);
        Ok(json!({"slicer": id}))
    })
}

fn level_param(v: Option<&str>) -> Option<TimeLevel> {
    Some(match v?.to_ascii_lowercase().as_str() {
        "years" => TimeLevel::Years,
        "quarters" => TimeLevel::Quarters,
        "months" => TimeLevel::Months,
        "days" => TimeLevel::Days,
        _ => return None,
    })
}

fn insert_timeline(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "insert.timeline";
    let (si, pi) = report(s, p).ok_or_else(|| EngineError::Other("Select a cell inside a PivotTable first.".into()))?;
    let d = s.doc()?;
    let owner = d.wb.sheet(si).ok_or(EngineError::NoDocument)?;
    let pt = owner.pivots.get(pi).ok_or(EngineError::NoDocument)?;
    let src = pv::read_source(&d.wb, &pt.source, si).map_err(EngineError::Other)?;
    let c = match str_param(p, "field").or_else(|| str_param(p, "column")) {
        Some(f) => src.col(f).filter(|c| src.dates.get(*c) == Some(&true)),
        None => src.dates.iter().position(|d| *d),
    };
    let column = c.and_then(|c| src.headers.get(c).cloned()).ok_or_else(|| EngineError::Other("We can't create a Timeline for this report because it doesn't have a field formatted as Date.".into()))?;
    let level = match str_param(p, "level") {
        Some(l) => level_param(Some(l)).ok_or_else(|| bad(C, format!("unknown level `{l}`")))?,
        None => TimeLevel::Months,
    };
    let id = d.wb.next_object_id();
    let sheet = d.wb.active_sheet;
    let slicer = Slicer {
        id,
        table: String::new(),
        name: free_name(&d.wb, &column),
        caption: column.clone(),
        column,
        anchor: placed(s, p, 350., 145.)?,
        selected: None,
        columns: 1,
        pivots: vec![(owner.name.clone(), pt.name.clone())],
        look: SlicerLook { style: "TimeSlicerStyleLight1".into(), ..Default::default() },
        timeline: Some(Timeline { level, chosen: None }),
    };
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.slicers.push(slicer);
        Ok(json!({"slicer": id}))
    })
}

/// The target slicer: by `slicer` id, else the last one on the active sheet.
fn find_slicer(s: &Session, p: &Json) -> Result<(usize, Slicer)> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let idx = match u32_param(p, "slicer") {
        Some(id) => sh.slicers.iter().position(|x| x.id == id),
        None => sh.slicers.len().checked_sub(1),
    };
    idx.and_then(|i| sh.slicers.get(i).map(|x| (i, x.clone()))).ok_or_else(|| bad("slicer", "no slicer on this sheet"))
}

fn pick(s: &mut Session, idx: usize, sl: &Slicer, new: Option<Vec<String>>) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        if let Some(x) = cx.sheet_mut(sheet)?.slicers.get_mut(idx) {
            x.selected.clone_from(&new);
        }
        give(cx, sl, new, None)?;
        Ok(Json::Null)
    })
}

fn slicer_toggle(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, sl) = find_slicer(s, p)?;
    let value = str_param(p, "value").ok_or_else(|| bad("slicer.toggle", "missing `value`"))?.to_string();
    let multi = bool_param(p, "multi").unwrap_or(false);
    let d = s.doc()?;
    let whole = Slicer { look: SlicerLook { hide_empty: false, ..sl.look.clone() }, ..sl.clone() };
    let all: Vec<String> = slicer_items(&d.wb, &whole).into_iter().map(|t| t.value).collect();
    let current = chosen(&d.wb, &sl);
    if !all.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
        return Err(bad("slicer.toggle", "value is not in the column"));
    }
    let new: Option<Vec<String>> = if multi {
        let mut set: Vec<String> = current.unwrap_or_else(|| all.clone());
        match set.iter().position(|x| x.eq_ignore_ascii_case(&value)) {
            // The last one stays: with none there would be nothing shown.
            Some(_) if set.len() == 1 => {}
            Some(pos) => {
                set.remove(pos);
            }
            None => set.push(value.clone()),
        }
        // Everything selected is the same as no filter.
        if all.iter().all(|a| set.iter().any(|x| x.eq_ignore_ascii_case(a))) { None } else { Some(set) }
    } else {
        // Single click: show only this value; clicking the sole selected value clears the filter.
        match &current {
            Some(set) if set.len() == 1 && set.iter().any(|x| x.eq_ignore_ascii_case(&value)) => None,
            _ => Some(vec![value.clone()]),
        }
    };
    pick(s, idx, &sl, new)
}

fn slicer_choose(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, sl) = find_slicer(s, p)?;
    let new = p.get("values").and_then(Json::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>()).filter(|v| !v.is_empty());
    pick(s, idx, &sl, new)
}

fn slicer_select_all(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, sl) = find_slicer(s, p)?;
    if sl.timeline.is_some() {
        return slicer_span(s, &json!({"slicer": sl.id}));
    }
    pick(s, idx, &sl, None)
}

fn slicer_span(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, sl) = find_slicer(s, p)?;
    let span = f64_param(p, "from").map(|a| (a, f64_param(p, "to").unwrap_or(a))).map(|(a, z)| (a.min(z), a.max(z)));
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        if let Some(t) = cx.sheet_mut(sheet)?.slicers.get_mut(idx).and_then(|x| x.timeline.as_mut()) {
            t.chosen = span;
        }
        give(cx, &sl, None, Some(span))?;
        Ok(Json::Null)
    })
}

/// A slicer deleted takes its filter along where no other slicer shows it: nothing on the sheet would say it is there.
fn slicer_delete(s: &mut Session, p: &Json) -> Result<Json> {
    let (_, sl) = find_slicer(s, p)?;
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.slicers.retain(|x| x.id != sl.id);
        let same = |x: &Slicer| x.column.eq_ignore_ascii_case(&sl.column) && x.table.eq_ignore_ascii_case(&sl.table) && x.pivots == sl.pivots && x.timeline.is_some() == sl.timeline.is_some();
        if !cx.wb.sheets.iter().any(|sh| sh.slicers.iter().any(same)) {
            give(cx, &sl, None, sl.timeline.map(|_| None))?;
        }
        Ok(Json::Null)
    })
}

fn slicer_set(s: &mut Session, p: &Json) -> Result<Json> {
    let (idx, was) = find_slicer(s, p)?;
    let sheet = s.doc()?.wb.active_sheet;
    let pair = |x: &Json| Some((x.get(0)?.as_str()?.to_string(), x.get(1)?.as_str()?.to_string()));
    let pivots: Option<Vec<(String, String)>> = p.get("pivots").and_then(Json::as_array).map(|a| a.iter().filter_map(pair).collect());
    let mut x = was.clone();
    if let Some(c) = str_param(p, "caption") {
        x.caption = c.to_string();
    }
    if let Some(n) = u32_param(p, "columns") {
        x.columns = n.clamp(1, 20);
    }
    if let Some(st) = str_param(p, "style") {
        x.look.style = st.to_string();
    }
    if let Some(h) = f64_param(p, "row") {
        x.look.row = h.clamp(8., 400.) as f32;
    }
    for (key, slot) in [
        ("header", &mut x.look.header),
        ("descending", &mut x.look.descending),
        ("hideEmpty", &mut x.look.hide_empty),
        ("markEmpty", &mut x.look.mark_empty),
        ("emptyLast", &mut x.look.empty_last),
    ] {
        if let Some(on) = bool_param(p, key) {
            *slot = on;
        }
    }
    if let (Some(l), Some(t)) = (level_param(str_param(p, "level")), x.timeline.as_mut()) {
        t.level = l;
    }
    edit(s, |cx| {
        if let Some(v) = pivots.filter(|v| !v.is_empty() && !was.pivots.is_empty() && *v != was.pivots) {
            let (now, span) = (chosen(&cx.wb, &was), was.timeline.map(|t| t.chosen));
            // A report no longer its own is let go of, and a new one filtered as the others are.
            let gone = Slicer { pivots: was.pivots.iter().filter(|x| !v.contains(x)).cloned().collect(), ..was.clone() };
            if !gone.pivots.is_empty() {
                give(cx, &gone, None, was.timeline.map(|_| None))?;
            }
            x.pivots = v;
            give(cx, &x, now, span)?;
        }
        if let Some(slot) = cx.sheet_mut(sheet)?.slicers.get_mut(idx) {
            *slot = x;
        }
        Ok(Json::Null)
    })
}
