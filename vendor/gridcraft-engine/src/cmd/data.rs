//! Data tab: sort, filter, remove duplicates, text to columns, data validation, outline.

use std::cmp::Ordering;
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef, Value, sort_compare};
use gridcraft_model::*;
use serde_json::{Value as Json, json};

use super::*;
use crate::outline;
use crate::selection::current_region;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("data.sortAscending", "Sort A to Z", ["Data", "Sort & Filter"], None, "{range?, column?: \"B\"}", has_doc, |s, p| quick_sort(
            s, p, true
        )),
        cmd!("data.sortDescending", "Sort Z to A", ["Data", "Sort & Filter"], None, "{range?, column?}", has_doc, |s, p| quick_sort(s, p, false)),
        cmd!(
            "data.sort",
            "Sort…",
            ["Data", "Sort & Filter"],
            None,
            "{range?, header?: bool, keys: [{column: \"B\", order: asc|desc, by?: values|cellColor|fontColor, customList?: [..]}], orientation?: rows|columns, matchCase?}",
            has_doc,
            sort
        ),
        cmd!(
            "data.filter",
            "Filter",
            ["Data", "Sort & Filter"],
            Some("Ctrl+Shift+L"),
            "{range?} toggles AutoFilter on the current region",
            has_doc,
            toggle_filter
        ),
        cmd!(
            "data.filterBy",
            "Filter Column",
            [],
            None,
            "{column: \"B\" (or 0-based offset), values?: [..], blanks?: bool, custom?: {op: \">\", value: \"10\", op2?, value2?, and?}, top?: {count, bottom?, percent?}, aboveAverage?: bool, clear?: bool}",
            has_doc,
            filter_by
        ),
        cmd!("data.clearFilter", "Clear", ["Data", "Sort & Filter"], None, "{}", has_doc, clear_filter),
        cmd!("data.reapply", "Reapply", ["Data", "Sort & Filter"], None, "{}", has_doc, reapply),
        cmd!(
            "data.removeDuplicates",
            "Remove Duplicates",
            ["Data", "Data Tools"],
            None,
            "{range?, columns?: [\"A\",\"C\"], header?: bool}",
            has_doc,
            remove_duplicates
        ),
        cmd!(
            "data.textToColumns",
            "Text to Columns",
            ["Data", "Data Tools"],
            None,
            "{range?, delimiters?: [\",\", \"\\t\", \" \", \";\"], other?: \"|\", fixedWidths?: [5, 10], treatConsecutive?: bool, textQualifier?: \"\\\"\" (\"\" for none), destination?: \"B1\", formats?: [general|text|skip|MDY|DMY|YMD|MYD|DYM|YDM]}",
            has_doc,
            text_to_columns
        ),
        cmd!(
            "data.validation",
            "Data Validation…",
            ["Data", "Data Tools"],
            None,
            "{range?, type: any|whole|decimal|list|date|time|textLength|custom, operator?: between|notBetween|equal|notEqual|greater|less|greaterOrEqual|lessOrEqual, formula1, formula2?, ignoreBlank?, dropdown?, inputTitle?, inputMessage?, errorStyle?: stop|warning|information, errorTitle?, errorMessage?, clear?: bool}",
            has_doc,
            validation
        ),
        cmd!(query "data.validate", "Check Value Against Validation", [], None, "{cell?, input} → {ok, message?}", has_doc, validate_cmd),
        cmd!(noundo "data.circleInvalid", "Circle Invalid Data", ["Data", "Data Tools", "Data Validation"], None, "{} → invalid cells", has_doc, circle_invalid),
        cmd!(
            "data.group",
            "Group",
            ["Data", "Outline"],
            Some("Alt+Shift+Right"),
            "{rows?: \"2:5\" | cols?: \"B:C\" | by?: rows|cols (the selection's rows or columns; a block of cells groups rows by default)}",
            has_doc,
            |s, p| group(s, p, true)
        ),
        cmd!("data.ungroup", "Ungroup", ["Data", "Outline"], Some("Alt+Shift+Left"), "{rows? | cols? | by?: rows|cols}", has_doc, |s, p| group(
            s, p, false
        )),
        cmd!(
            "data.hideDetail",
            "Hide Detail",
            ["Data", "Outline"],
            None,
            "{rows? | cols? | by?, level?: 1-7} (the innermost group, or the one at `level`, holding the lines or summarised by them)",
            has_doc,
            |s, p| detail(s, p, true)
        ),
        cmd!("data.showDetail", "Show Detail", ["Data", "Outline"], None, "{rows? | cols? | by?, level?: 1-7}", has_doc, |s, p| detail(s, p, false)),
        cmd!(
            "data.showLevels",
            "Show Outline Levels",
            [],
            None,
            "{rows?: 1-8, cols?: 1-8} (1 shows only the top-level summaries, as the outline's level buttons)",
            has_doc,
            show_levels
        ),
        cmd!("data.outline", "Auto Outline", ["Data", "Outline"], None, "{auto?: true (groups the rows and columns the formulas beside them add up) | clear?: true | summaryBelow?: bool, summaryRight?: bool}", has_doc, outline_set),
        cmd!(
            "data.subtotal",
            "Subtotal",
            ["Data", "Outline"],
            None,
            "{range?, groupBy: \"A\", function?: sum|count|average|max|min|product|countNums|stdDev|stdDevP|var|varP, columns: [\"C\"], replace?: bool, remove?: bool (only takes them out), pageBreaks?: bool, summaryBelow?: true, label?: \"{group} Total\", grandLabel?}",
            has_doc,
            subtotal
        ),
        cmd!("data.flashFill", "Flash Fill", ["Data", "Data Tools"], None, "{range?}", has_doc, |s, p| s.execute("edit.flashFill", p.clone())),
    ]
}

fn col_param(v: Option<&Json>, base: u32) -> Option<u32> {
    match v? {
        Json::String(s) => gridcraft_core::letters_to_col(s.trim_start_matches('$')),
        Json::Number(n) => n.as_u64().map(|o| base + o as u32),
        _ => None,
    }
}

/// The range a data command works on: the selection when it's a block, else the current
/// region (trimmed to the used range for whole columns).
pub fn data_range(s: &Session, p: &Json) -> Result<RangeRef> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    if p.get("range").is_some() {
        return target_range(s, p);
    }
    if let Some(t) = sh.table_at(d.selection.active) {
        return Ok(t.data_range().map(|dr| RangeRef::new(t.range.start, dr.end)).unwrap_or(t.range));
    }
    let sel = d.selection.current();
    if !sel.is_single() {
        // An empty sheet has no data to work on: just the active cell.
        let Some(used) = sh.used_range() else { return Ok(RangeRef::cell(d.selection.active)) };
        return Ok(sel.intersection(&used).unwrap_or(sel));
    }
    Ok(current_region(sh, d.selection.active))
}

/// Excel's header guess: the first row is text over a column of numbers, or is bold.
pub fn guess_header(wb: &Workbook, sh: &Sheet, r: RangeRef) -> bool {
    if let Some(t) = sh.table_at(r.start) {
        return t.header_row;
    }
    if r.height() < 2 {
        return false;
    }
    let mut votes = 0i32;
    for c in r.start.col..=r.end.col {
        let a = sh.value(CellRef::new(r.start.row, c));
        let b = sh.value(CellRef::new(r.start.row + 1, c));
        if a.is_text() && !b.is_text() && !b.is_empty() {
            votes += 1;
        }
        if wb.styles.get(sh.style_id(CellRef::new(r.start.row, c))).font.bold
            != wb.styles.get(sh.style_id(CellRef::new(r.start.row + 1, c))).font.bold
        {
            votes += 1;
        }
        if a.is_text() && b.is_text() {
            votes -= 0;
        }
    }
    votes > 0
}

/// The ground a cell is seen on: a scale's, a rule's, its own. (Studio addition.)
fn fill_seen(st: &gridcraft_model::Style, look: Option<&crate::cf::CfLook>, of: &dyn Fn(gridcraft_model::Color) -> Option<u32>) -> Option<u32> {
    let solid = |s: &gridcraft_model::Style| if s.fill.pattern == gridcraft_model::PatternType::None { None } else { of(s.fill.fg) };
    if let Some([r, g, b]) = look.and_then(|l| l.scale_fill) {
        return Some(u32::from_be_bytes([0, r, g, b]));
    }
    look.and_then(|l| l.style.as_ref()).and_then(solid).or_else(|| solid(st))
}

/// The colors and the marks the cells of a column show, for a sort or a filter to go by: its grounds, its letters', its marks (the set and the place in it). None is among them where some cells have none. (Studio addition.)
pub fn seen_in(wb: &Workbook, sheet: usize, cells: impl Iterator<Item = CellRef>) -> (Vec<Option<u32>>, Vec<Option<u32>>, Vec<Option<(String, usize)>>) {
    let Some(sh) = wb.sheet(sheet) else { return Default::default() };
    let of = |c: gridcraft_model::Color| c.resolve(&wb.theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
    let mut cache = crate::cf::CfCache::new();
    let (mut grounds, mut inks, mut marks) = (vec![], vec![], vec![]);
    fn put<T: PartialEq>(all: &mut Vec<T>, one: T) {
        if all.len() < 64 && !all.contains(&one) {
            all.push(one);
        }
    }
    for c in cells {
        let st = wb.styles.get(sh.style_id(c));
        let look = if sh.cond_formats.is_empty() { None } else { cache.look(wb, sheet, c) };
        put(&mut grounds, fill_seen(st, look.as_ref(), &of));
        put(&mut inks, look.as_ref().and_then(|l| l.style.as_ref()).and_then(|s| of(s.font.color)).or_else(|| of(st.font.color)));
        put(&mut marks, look.and_then(|l| l.icon));
    }
    (grounds, inks, marks)
}

#[derive(Clone)]
struct SortKey {
    col: u32,
    desc: bool,
    by: String,
    list: Option<Vec<String>>,
    /// The color or the mark that goes to the one end, the rest as they stand; `Some(None)` is no color. (Studio addition.)
    only: Option<Option<u32>>,
}

fn quick_sort(s: &mut Session, p: &Json, asc: bool) -> Result<Json> {
    let r = data_range(s, p)?;
    let col = col_param(p.get("column"), r.start.col).unwrap_or(s.doc()?.selection.active.col).clamp(r.start.col, r.end.col);
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let header = guess_header(&d.wb, sh, r);
    do_sort(s, r, header, vec![SortKey { col, desc: !asc, by: "values".into(), list: None, only: None }], false, false)
}

fn sort(s: &mut Session, p: &Json) -> Result<Json> {
    let r = data_range(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let header = bool_param(p, "header").unwrap_or_else(|| guess_header(&d.wb, sh, r));
    let by_cols = str_param(p, "orientation") == Some("columns");
    let case = bool_param(p, "matchCase").unwrap_or(false);
    let keys: Vec<SortKey> = p
        .get("keys")
        .and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|k| {
                    let col = if by_cols {
                        k.get("row").and_then(Json::as_u64).map(|r| r as u32 - 1).or_else(|| col_param(k.get("column"), r.start.row))?
                    } else {
                        col_param(k.get("column"), r.start.col)?
                    };
                    Some(SortKey {
                        col,
                        desc: k.get("order").and_then(Json::as_str) == Some("desc"),
                        by: k.get("by").and_then(Json::as_str).unwrap_or("values").to_string(),
                        list: k.get("customList").and_then(Json::as_array).map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
                        only: k.get("only").map(|v| v.as_u64().map(|n| n as u32).or_else(|| u32::from_str_radix(v.as_str()?.trim_start_matches('#'), 16).ok())),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if keys.is_empty() {
        s.ui_requests.push(crate::UiRequest::Dialog("sort".into(), json!({"range": r.a1(), "header": header})));
        return ok();
    }
    if keys.len() > 64 {
        return Err(bad("data.sort", "too many sort levels (64 max)"));
    }
    do_sort(s, r, header, keys, by_cols, case)
}

fn do_sort(s: &mut Session, r: RangeRef, header: bool, keys: Vec<SortKey>, by_cols: bool, case: bool) -> Result<Json> {
    let body = if by_cols {
        if header && r.width() > 1 { RangeRef::new(CellRef::new(r.start.row, r.start.col + 1), r.end) } else { r }
    } else if header && r.height() > 1 {
        RangeRef::new(CellRef::new(r.start.row + 1, r.start.col), r.end)
    } else {
        r
    };
    if body.count() > 20_000_000 {
        return Err(bad("data.sort", "range too large"));
    }
    let sheet = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(Json::Null) };
        if sh.merges.iter().any(|m| m.intersects(&body) && !m.is_single()) {
            return Err(EngineError::Other("To do this, all the merged cells need to be the same size.".into()));
        }
        let n = if by_cols { body.width() } else { body.height() };
        let line = |i: u32, k: u32| if by_cols { CellRef::new(k, body.start.col + i) } else { CellRef::new(body.start.row + i, k) };
        let theme = cx.wb.theme.clone();
        let styles = &cx.wb.styles;
        // What a rule gives a cell counts as what it is given by hand, as it is seen so. (Studio addition.)
        let seen = std::cell::RefCell::new(crate::cf::CfCache::new());
        let ruled = keys.iter().any(|k| k.by != "values") && !sh.cond_formats.is_empty();
        let key_val = |i: u32, k: &SortKey| -> (Value, u32) {
            let c = line(i, k.col);
            let v = sh.value(c);
            let look = if ruled { seen.borrow_mut().look(&cx.wb, sheet, c) } else { None };
            let of = |c: gridcraft_model::Color| c.resolve(&theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
            if let Some(only) = k.only {
                let has = match k.by.as_str() {
                    "cellColor" => fill_seen(styles.get(sh.style_id(c)), look.as_ref(), &of),
                    "fontColor" => look.as_ref().and_then(|l| l.style.as_ref()).and_then(|s| of(s.font.color)).or_else(|| of(styles.get(sh.style_id(c)).font.color)),
                    _ => look.as_ref().and_then(|l| l.icon.as_ref()).map(|(_, i)| *i as u32),
                };
                return (v, u32::from(has != only));
            }
            let color = match k.by.as_str() {
                "cellColor" => {
                    styles.get(sh.style_id(c)).fill.fg.resolve(&theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])).unwrap_or(u32::MAX)
                }
                "fontColor" => {
                    styles.get(sh.style_id(c)).font.color.resolve(&theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b])).unwrap_or(u32::MAX)
                }
                _ => 0,
            };
            (v, color)
        };
        let mut order: Vec<u32> = (0..n).collect();
        let keyed: Vec<Vec<(Value, u32)>> = (0..n).map(|i| keys.iter().map(|k| key_val(i, k)).collect()).collect();
        order.sort_by(|&a, &b| {
            for (ki, k) in keys.iter().enumerate() {
                let (va, ca) = &keyed[a as usize][ki];
                let (vb, cb) = &keyed[b as usize][ki];
                let o = if k.by != "values" {
                    ca.cmp(cb)
                } else if let Some(list) = &k.list {
                    let pos = |v: &Value| v.as_text().and_then(|t| list.iter().position(|x| x.eq_ignore_ascii_case(t))).unwrap_or(usize::MAX);
                    pos(va).cmp(&pos(vb))
                } else if case && va.is_text() && vb.is_text() {
                    sort_compare(va, vb).then_with(|| case_order(va.as_text().unwrap_or(""), vb.as_text().unwrap_or("")))
                } else {
                    sort_compare(va, vb)
                };
                // Blanks always sort last, whatever the order.
                let o = if k.desc && (k.by != "values" || !(va.is_empty() || vb.is_empty())) { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        if order.iter().enumerate().all(|(i, &o)| i as u32 == o) {
            return Ok(Json::Null);
        }
        // Move whole lines (cells with formulas adjusted for relative references).
        let lanes: Vec<u32> = if by_cols { (body.start.row..=body.end.row).collect() } else { (body.start.col..=body.end.col).collect() };
        let mut moved: Vec<(CellRef, Option<Cell>)> = Vec::with_capacity(body.count() as usize);
        let mut pictures = Vec::new();
        for (dst_i, &src_i) in order.iter().enumerate() {
            for &k in &lanes {
                let src = line(src_i, k);
                let dst = line(dst_i as u32, k);
                let mut cell = sh.cell(src).cloned();
                if let Some(c) = cell.as_mut()
                    && let Some(f) = &c.formula
                    && let Some(e) = f.expr()
                {
                    let shifted = gridcraft_formula::adjust::shift_relative(e, dst.row as i64 - src.row as i64, dst.col as i64 - src.col as i64);
                    c.formula = Some(Arc::new(f.moved(shifted)));
                }
                if let Some(picture) = sh.cell_pictures.get(&src) {
                    pictures.push((dst, picture.clone()));
                }
                moved.push((dst, cell));
            }
        }
        // Row heights travel with rows.
        let heights: Vec<Option<LineInfo>> =
            if by_cols { vec![] } else { order.iter().map(|&i| sh.rows.get(&(body.start.row + i)).copied()).collect() };
        // Floating objects anchored inside the sorted body travel with their lines, unless they
        // are pinned absolutely ("Don't move or size with cells", `editAs="absolute"`). Reordering
        // is the inverse of `order`: `dst_of[src] = dst`.
        let dst_of: Vec<u32> = {
            let mut v = vec![0u32; order.len()];
            for (dst_i, &src_i) in order.iter().enumerate() {
                if let Some(slot) = v.get_mut(src_i as usize) {
                    *slot = dst_i as u32;
                }
            }
            v
        };
        // The object's own geometry (its top-left anchor cell, offset and size) is read from the
        // pre-sort `sh`; a two-cell object's bottom-right cell is derived from its size here so it
        // can be re-fitted to the lines it spans after the sort.
        let objs: Vec<Anchor> =
            sh.images.iter().map(|o| o.anchor).chain(sh.charts.iter().map(|o| o.anchor)).chain(sh.shapes.iter().map(|o| o.anchor)).collect();
        let descs: Vec<(u32, u32, f32, f32)> = objs
            .iter()
            .map(|a| {
                let x2 = sh.col_left(a.cell.col) + a.dx as f64 + a.width.max(0.0) as f64;
                let y2 = sh.row_top(a.cell.row) + a.dy as f64 + a.height.max(0.0) as f64;
                let tc = sh.col_at(x2);
                let tr = sh.row_at(y2);
                (tc, tr, (x2 - sh.col_left(tc)) as f32, (y2 - sh.row_top(tr)) as f32)
            })
            .collect();
        let shm = cx.sheet_mut(sheet)?;
        for (c, cell) in &moved {
            match cell {
                Some(x) => shm.set_cell(*c, x.clone()),
                None => {
                    shm.remove_cell(*c);
                }
            }
        }
        shm.cell_pictures.extend(pictures);
        for (i, h) in heights.into_iter().enumerate() {
            let row = body.start.row + i as u32;
            match h {
                Some(info) => {
                    shm.rows.insert(row, LineInfo { hidden: shm.rows.get(&row).is_some_and(|x| x.hidden), ..info });
                }
                None => {
                    if let Some(e) = shm.rows.get_mut(&row) {
                        e.size = None;
                    }
                }
            }
        }
        // Re-anchor floating objects now that the row heights are final. `objs` was collected as
        // images ++ charts ++ shapes, so the same index maps straight onto each vec.
        // Only objects anchored inside the sorted block move: within its lines on the sort axis
        // and within its span on the other axis (a picture beside the block stays put).
        let (b0, b1) = if by_cols { (body.start.col, body.end.col) } else { (body.start.row, body.end.row) };
        let (o0, o1) = if by_cols { (body.start.row, body.end.row) } else { (body.start.col, body.end.col) };
        let ni = shm.images.len();
        let nch = shm.charts.len();
        for (i, (a, desc)) in objs.into_iter().zip(descs).enumerate() {
            let other = if by_cols { a.cell.row } else { a.cell.col };
            if other < o0 || other > o1 {
                continue;
            }
            let na = sorted_anchor(shm, a, desc, by_cols, b0, b1, &dst_of);
            if na != a {
                if i < ni {
                    if let Some(o) = shm.images.get_mut(i) {
                        o.anchor = na;
                    }
                } else if i < ni + nch {
                    if let Some(o) = shm.charts.get_mut(i - ni) {
                        o.anchor = na;
                    }
                } else if let Some(o) = shm.shapes.get_mut(i - ni - nch) {
                    o.anchor = na;
                }
            }
        }
        for (c, _) in moved {
            cx.changed.push((sheet, c));
        }
        cx.structural = true;
        Ok(Json::Null)
    })?;
    Ok(json!({"sorted": body.a1()}))
}

/// Re-anchor one floating object for a sort. `bottom` is the object's bottom-right line and the
/// offset of that corner inside it, measured before the sort. `map` (via `dst_of`) translates a
/// line index on the moving axis and is the identity outside `b0..=b1`. `sh` is the post-sort
/// grid (row heights already reordered), so re-fitting uses the heights the object lands on.
/// Objects pinned absolutely ("Don't move or size with cells") never move; "move but don't size"
/// keeps its size; "move and size" is re-fitted when its whole extent stays inside the body.
fn sorted_anchor(sh: &Sheet, a: Anchor, bottom: (u32, u32, f32, f32), by_cols: bool, b0: u32, b1: u32, dst_of: &[u32]) -> Anchor {
    if a.mode == AnchorMode::Absolute {
        return a;
    }
    let (tc, tr, tdx, tdy) = bottom;
    let map = |v: u32| -> u32 { if v >= b0 && v <= b1 { dst_of.get((v - b0) as usize).map_or(v, |&d| b0 + d) } else { v } };
    let (axis_start, axis_end) = if by_cols { (a.cell.col, tc) } else { (a.cell.row, tr) };
    if axis_start < b0 || axis_start > b1 {
        return a;
    }
    let (nr, nc) = if by_cols { (a.cell.row, map(a.cell.col)) } else { (map(a.cell.row), a.cell.col) };
    if a.mode == AnchorMode::MoveAndSize && axis_end >= b0 && axis_end <= b1 {
        let (nbr, nbc) = if by_cols { (tr, map(tc)) } else { (map(tr), tc) };
        let x1 = sh.col_left(nc) + a.dx as f64;
        let y1 = sh.row_top(nr) + a.dy as f64;
        let x2 = sh.col_left(nbc) + tdx as f64;
        let y2 = sh.row_top(nbr) + tdy as f64;
        Anchor { cell: CellRef::new(nr, nc), dx: a.dx, dy: a.dy, width: (x2 - x1).max(0.0) as f32, height: (y2 - y1).max(0.0) as f32, mode: a.mode }
    } else {
        Anchor { cell: CellRef::new(nr, nc), ..a }
    }
}

// ---------------------------------------------------------------- filter

fn toggle_filter(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    let has = s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.autofilter.is_some());
    let in_table =
        s.doc()?.wb.sheet(sheet).and_then(|sh| sh.table_at(s.doc().map(|d| d.selection.active).unwrap_or_default()).map(|t| t.name.clone()));
    if let Some(name) = in_table {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            let mut home = None;
            if let Some((i, t)) = sh.tables.iter_mut().enumerate().find(|(_, t)| t.name == name) {
                t.filter_button = !t.filter_button;
                if !t.filter_button && !t.filter.is_empty() {
                    t.filter.clear();
                    home = Some(Home::Table(i));
                }
            }
            if let Some(home) = home {
                apply_filter(&mut cx.wb, sheet, home);
                cx.structural = true;
            }
            Ok(Json::Null)
        });
    }
    if has {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            // The rows it kept out, and no others: those a table's own filter keeps out stay so. (Studio change.)
            if let Some(a) = sh.autofilter.as_mut() {
                a.criteria.clear();
            }
            apply_filter(&mut cx.wb, sheet, Home::Sheet);
            cx.sheet_mut(sheet)?.autofilter = None;
            cx.structural = true;
            Ok(json!({"filter": false}))
        });
    }
    let mut r = data_range(s, p)?;
    // A selected header row filters the data below it (#201).
    if p.get("range").is_none() && r.height() == 1 {
        let d = s.doc()?;
        let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
        let below = current_region(sh, r.start).end.row;
        if below > r.end.row {
            r = RangeRef::new(r.start, CellRef::new(below, r.end.col));
        }
    }
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.autofilter = Some(AutoFilter { range: r, criteria: vec![] });
        Ok(json!({"filter": true, "range": r.a1()}))
    })
}

fn filter_by(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    let d = s.doc()?;
    let Some(sh) = d.wb.sheet(sheet) else { return Err(EngineError::NoDocument) };
    // A table's column is filtered by the table, and any other by the sheet. (Studio change: upstream knew the sheet's alone.)
    let named = str_param(p, "table").and_then(|n| sh.tables.iter().position(|t| t.name.eq_ignore_ascii_case(n)));
    let table = named.or_else(|| sh.tables.iter().position(|t| t.range.contains(d.selection.active)));
    let (home, range) = match table {
        Some(i) => (Home::Table(i), sh.tables.get(i).map(|t| t.range).unwrap_or_default()),
        None => {
            if sh.autofilter.is_none() {
                toggle_filter(s, &json!({}))?;
            }
            let af = s.doc()?.wb.sheet(sheet).and_then(|sh| sh.autofilter.as_ref().map(|a| a.range));
            (Home::Sheet, af.ok_or_else(|| EngineError::Other("no filter".into()))?)
        }
    };
    let col = col_param(p.get("column"), range.start.col).ok_or_else(|| bad("data.filterBy", "missing `column`"))?;
    if col < range.start.col || col > range.end.col {
        return Err(bad("data.filterBy", "column outside the filter range"));
    }
    let off = col - range.start.col;
    let color = |v: &Json| v.as_str().and_then(gridcraft_model::Color::from_hex).unwrap_or_default();
    let crit = if bool_param(p, "clear").unwrap_or(false) {
        None
    } else if let Some(vals) = p.get("values").and_then(Json::as_array) {
        Some(FilterCriterion::Values {
            values: vals.iter().map(super::edit::json_to_input).collect(),
            blanks: bool_param(p, "blanks").unwrap_or(false),
        })
    } else if let Some(c) = p.get("custom") {
        let a = (c.get("op").and_then(Json::as_str).unwrap_or("=").to_string(), c.get("value").map(super::edit::json_to_input).unwrap_or_default());
        let b = c.get("op2").and_then(Json::as_str).map(|o| (o.to_string(), c.get("value2").map(super::edit::json_to_input).unwrap_or_default()));
        Some(FilterCriterion::Custom { a, b, and: c.get("and").and_then(Json::as_bool).unwrap_or(true) })
    } else if let Some(t) = p.get("top") {
        Some(FilterCriterion::Top10 {
            bottom: t.get("bottom").and_then(Json::as_bool).unwrap_or(false),
            percent: t.get("percent").and_then(Json::as_bool).unwrap_or(false),
            count: t.get("count").and_then(Json::as_u64).unwrap_or(10) as u32,
        })
    } else if let Some(v) = p.get("fillColor") {
        Some(FilterCriterion::FillColor(color(v)))
    } else if let Some(v) = p.get("fontColor") {
        Some(FilterCriterion::FontColor(color(v)))
    } else if let Some(v) = p.get("icon") {
        Some(FilterCriterion::Icon { set: str_param(v, "set").unwrap_or("3Arrows").into(), id: u32_param(v, "id") })
    } else if let Some(v) = str_param(p, "when") {
        Some(FilterCriterion::Dynamic(v.into()))
    } else {
        bool_param(p, "aboveAverage").map(FilterCriterion::AboveAverage)
    };
    edit(s, |cx| {
        set_criterion(cx.sheet_mut(sheet)?, home, off, crit.clone());
        apply_filter(&mut cx.wb, sheet, home);
        cx.structural = true;
        Ok(Json::Null)
    })?;
    let hidden = s.doc()?.wb.sheet(sheet).map(|sh| sh.rows.values().filter(|r| r.hidden).count()).unwrap_or(0);
    Ok(json!({"hiddenRows": hidden}))
}

/// Does a value pass a custom comparison (`>`, `=*abc*`, `<>x`…)?
fn custom_ok(v: &Value, text: &str, op: &str, crit: &str) -> bool {
    let num = gridcraft_core::parse::parse_number_text(crit);
    let cmp = match (v.as_f64(), num) {
        (Some(a), Some(b)) => a.partial_cmp(&b),
        _ => Some(gridcraft_core::compare_text(text, crit)),
    };
    let wild = || super::edit::wildcard(&text.to_lowercase(), &crit.to_lowercase());
    match op {
        "=" => {
            if crit.contains(['*', '?']) {
                wild()
            } else {
                cmp == Some(Ordering::Equal)
            }
        }
        "<>" => {
            if crit.contains(['*', '?']) {
                !wild()
            } else {
                cmp != Some(Ordering::Equal)
            }
        }
        ">" => cmp == Some(Ordering::Greater),
        "<" => cmp == Some(Ordering::Less),
        ">=" => matches!(cmp, Some(Ordering::Greater | Ordering::Equal)),
        "<=" => matches!(cmp, Some(Ordering::Less | Ordering::Equal)),
        "beginsWith" => text.to_lowercase().starts_with(&crit.to_lowercase()),
        "endsWith" => text.to_lowercase().ends_with(&crit.to_lowercase()),
        "contains" => text.to_lowercase().contains(&crit.to_lowercase()),
        "notContains" => !text.to_lowercase().contains(&crit.to_lowercase()),
        _ => true,
    }
}

/// Hides rows of the autofilter range that fail any criterion.
/// What a filter is of: the sheet, or one of its tables. (Studio addition.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Sheet,
    Table(usize),
}

pub(crate) fn set_criterion(sh: &mut Sheet, home: Home, off: u32, crit: Option<FilterCriterion>) {
    let list = match home {
        Home::Sheet => sh.autofilter.as_mut().map(|a| &mut a.criteria),
        Home::Table(i) => sh.tables.get_mut(i).map(|t| &mut t.filter),
    };
    if let Some(list) = list {
        list.retain(|(o, _)| *o != off);
        list.extend(crit.map(|c| (off, c)));
        list.sort_by_key(|(o, _)| *o);
    }
}

/// The rows a filter is over, under its names, and what it asks. (Studio addition.)
fn filter_area(sh: &Sheet, home: Home) -> Option<AutoFilter> {
    match home {
        Home::Sheet => sh.autofilter.clone(),
        Home::Table(i) => {
            let t = sh.tables.get(i)?;
            let rows = t.data_range()?;
            Some(AutoFilter { range: RangeRef::new(CellRef::new(rows.start.row.saturating_sub(1), rows.start.col), rows.end), criteria: t.filter.clone() })
        }
    }
}

/// Hides the rows a filter keeps out and shows the rest of its own, but those another filter over them keeps out. (Studio change: upstream knew the sheet's alone.)
pub(crate) fn apply_filter(wb: &mut Workbook, sheet: usize, home: Home) {
    let Some(sh) = wb.sheet(sheet) else { return };
    let Some(own) = filter_area(sh, home) else { return };
    let mut keep = passes(wb, sheet, &own);
    let others = std::iter::once(Home::Sheet).chain((0..sh.tables.len()).map(Home::Table)).filter(|h| *h != home);
    for o in others.filter_map(|h| filter_area(sh, h)).filter(|a| !a.criteria.is_empty() && a.range.start.row <= own.range.end.row && a.range.end.row >= own.range.start.row) {
        for (row, ok) in passes(wb, sheet, &o) {
            if !ok && row > own.range.start.row && row <= own.range.end.row
                && let Some(k) = keep.get_mut((row - own.range.start.row - 1) as usize)
            {
                k.1 = false;
            }
        }
    }
    let Some(shm) = wb.sheet_mut(sheet) else { return };
    for (row, ok) in keep {
        if !ok {
            shm.rows.entry(row).or_default().hidden = true;
        } else if let Some(e) = shm.rows.get_mut(&row) {
            e.hidden = false;
        }
    }
}

/// Whether a date is where a filter by today or by the year has it. (Studio addition.)
fn when_ok(wb: &Workbook, n: f64, kind: &str) -> bool {
    use gridcraft_core::date::datetime_from_serial;
    let sys = wb.date_system;
    let today = gridcraft_calc::now_serial().floor();
    let d = n.floor();
    let (Some(t), Some(x)) = (datetime_from_serial(sys, today), datetime_from_serial(sys, d)) else { return false };
    let week = today - f64::from(t.weekday);
    let months = |y: i32, m: u32| i64::from(y) * 12 + i64::from(m) - 1;
    let (tm, xm) = (months(t.year, t.month), months(x.year, x.month));
    let quarter = |m: i64| m.div_euclid(3);
    match kind {
        "yesterday" => d == today - 1.,
        "today" => d == today,
        "tomorrow" => d == today + 1.,
        "lastWeek" => d >= week - 7. && d < week,
        "thisWeek" => d >= week && d < week + 7.,
        "nextWeek" => d >= week + 7. && d < week + 14.,
        "lastMonth" => xm == tm - 1,
        "thisMonth" => xm == tm,
        "nextMonth" => xm == tm + 1,
        "lastQuarter" => quarter(xm) == quarter(tm) - 1,
        "thisQuarter" => quarter(xm) == quarter(tm),
        "nextQuarter" => quarter(xm) == quarter(tm) + 1,
        "lastYear" => x.year == t.year - 1,
        "thisYear" => x.year == t.year,
        "nextYear" => x.year == t.year + 1,
        "yearToDate" => x.year == t.year && d <= today,
        k => match (k.get(..1), k.get(1..).and_then(|x| x.parse::<u32>().ok())) {
            (Some("Q"), Some(q)) => (x.month - 1) / 3 + 1 == q,
            (Some("M"), Some(m)) => x.month == m,
            _ => true,
        },
    }
}

/// Each row of a filter and whether it lets it through.
pub(crate) fn passes(wb: &Workbook, sheet: usize, af: &AutoFilter) -> Vec<(u32, bool)> {
    let Some(sh) = wb.sheet(sheet) else { return vec![] };
    let r = af.range;
    let mut hide = Vec::new();
    let mut looks = crate::cf::CfCache::new();
    let ruled = !sh.cond_formats.is_empty();
    let of = |c: gridcraft_model::Color| c.resolve(&wb.theme).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
    // Precompute per-column numbers for top10/average.
    let mut col_stats: std::collections::HashMap<u32, (Vec<f64>, f64)> = std::collections::HashMap::new();
    for (off, c) in &af.criteria {
        if matches!(c, FilterCriterion::Top10 { .. } | FilterCriterion::AboveAverage(_)) {
            let col = r.start.col + off;
            let nums: Vec<f64> = (r.start.row + 1..=r.end.row).filter_map(|row| sh.value(CellRef::new(row, col)).as_f64()).collect();
            let avg = if nums.is_empty() { 0.0 } else { nums.iter().sum::<f64>() / nums.len() as f64 };
            col_stats.insert(*off, (nums, avg));
        }
    }
    for row in r.start.row + 1..=r.end.row {
        let mut visible = true;
        for (off, crit) in &af.criteria {
            let c = CellRef::new(row, r.start.col + off);
            let v = sh.value(c);
            let text = crate::display::cell_text(wb, sh, c);
            let ok = match crit {
                FilterCriterion::Values { values, blanks } => {
                    if v.is_empty() {
                        *blanks
                    } else {
                        values.iter().any(|x| x.eq_ignore_ascii_case(&text) || x.eq_ignore_ascii_case(&v.display()))
                    }
                }
                FilterCriterion::Custom { a, b, and } => {
                    let x = custom_ok(&v, &text, &a.0, &a.1);
                    match b {
                        Some(b) => {
                            let y = custom_ok(&v, &text, &b.0, &b.1);
                            if *and { x && y } else { x || y }
                        }
                        None => x,
                    }
                }
                FilterCriterion::Top10 { bottom, percent, count } => match (v.as_f64(), col_stats.get(off)) {
                    (Some(n), Some((nums, _))) => {
                        let mut sorted = nums.clone();
                        sorted.sort_by(|a, b| if *bottom { a.partial_cmp(b) } else { b.partial_cmp(a) }.unwrap_or(Ordering::Equal));
                        let k = if *percent { ((sorted.len() as f64) * (*count as f64) / 100.0).ceil() as usize } else { *count as usize };
                        let k = k.clamp(1, sorted.len().max(1));
                        let thr = sorted.get(k - 1).copied().unwrap_or(n);
                        if *bottom { n <= thr } else { n >= thr }
                    }
                    _ => false,
                },
                FilterCriterion::AboveAverage(above) => match (v.as_f64(), col_stats.get(off)) {
                    (Some(n), Some((_, avg))) => {
                        if *above {
                            n > *avg
                        } else {
                            n < *avg
                        }
                    }
                    _ => false,
                },
                // As it is seen, a rule's color or mark among the others. (Studio change.)
                FilterCriterion::FillColor(col) => {
                    let look = if ruled { looks.look(wb, sheet, c) } else { None };
                    fill_seen(wb.styles.get(sh.style_id(c)), look.as_ref(), &of) == of(*col)
                }
                FilterCriterion::FontColor(col) => {
                    let look = if ruled { looks.look(wb, sheet, c) } else { None };
                    look.as_ref().and_then(|l| l.style.as_ref()).and_then(|s| of(s.font.color)).or_else(|| of(wb.styles.get(sh.style_id(c)).font.color)) == of(*col)
                }
                FilterCriterion::Icon { set, id } => match (if ruled { looks.look(wb, sheet, c) } else { None }.and_then(|l| l.icon), id) {
                    (Some((s, i)), Some(id)) => s == *set && i as u32 == *id,
                    (icon, None) => icon.is_none(),
                    _ => false,
                },
                FilterCriterion::Dynamic(kind) => v.as_f64().is_some_and(|n| when_ok(wb, n, kind)),
                FilterCriterion::Dates { parts, values, blanks } => {
                    let date = v.as_f64().and_then(|n| gridcraft_core::date::datetime_from_serial(wb.date_system, n));
                    let at = date.map(|d| [d.year.max(0) as u32, d.month, d.day, d.hour, d.minute, d.second]);
                    v.is_empty() && *blanks || at.is_some_and(|at| parts.iter().any(|p| p.iter().zip(at).all(|(a, b)| *a == b))) || !v.is_empty() && values.iter().any(|x| x.eq_ignore_ascii_case(&text))
                }
            };
            if !ok {
                visible = false;
                break;
            }
        }
        hide.push((row, visible));
    }
    hide
}

/// The filters of what the active cell is in: its table's, or the sheet's. (Studio addition.)
fn home_here(s: &Session) -> Result<Home> {
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    Ok(sh.tables.iter().position(|t| t.range.contains(d.selection.active)).map_or(Home::Sheet, Home::Table))
}

fn clear_filter(s: &mut Session, _: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    let home = home_here(s)?;
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        match home {
            Home::Sheet => {
                if let Some(a) = sh.autofilter.as_mut() {
                    a.criteria.clear();
                }
            }
            Home::Table(i) => {
                if let Some(t) = sh.tables.get_mut(i) {
                    t.filter.clear();
                }
            }
        }
        apply_filter(&mut cx.wb, sheet, home);
        cx.structural = true;
        Ok(Json::Null)
    })
}

fn reapply(s: &mut Session, _: &Json) -> Result<Json> {
    let sheet = s.doc()?.wb.active_sheet;
    let home = home_here(s)?;
    edit(s, |cx| {
        apply_filter(&mut cx.wb, sheet, home);
        cx.structural = true;
        Ok(Json::Null)
    })
}

/// Distinct display values of a filter column (for the dropdown list).
pub fn filter_values(wb: &Workbook, sheet: usize, col: u32) -> Vec<(String, bool)> {
    let Some(sh) = wb.sheet(sheet) else { return vec![] };
    let Some(af) = &sh.autofilter else { return vec![] };
    let off = col.saturating_sub(af.range.start.col);
    let selected: Option<&FilterCriterion> = af.criteria.iter().find(|(o, _)| *o == off).map(|(_, c)| c);
    let mut seen = std::collections::BTreeMap::new();
    for row in af.range.start.row + 1..=af.range.end.row.min(af.range.start.row + 1_000_000) {
        let c = CellRef::new(row, col);
        let v = sh.value(c);
        let t = if v.is_empty() { "(Blanks)".to_string() } else { crate::display::cell_text(wb, sh, c) };
        let on = match selected {
            Some(FilterCriterion::Values { values, blanks }) => {
                if v.is_empty() {
                    *blanks
                } else {
                    values.iter().any(|x| x.eq_ignore_ascii_case(&t))
                }
            }
            _ => true,
        };
        seen.entry((sort_key(&v), t)).or_insert(on);
    }
    seen.into_iter().map(|((_, t), on)| (t, on)).collect()
}

/// Case-sensitive tie-break for text that is equal ignoring case: as in Excel, lowercase sorts
/// before uppercase at the first letter that differs in case.
fn case_order(a: &str, b: &str) -> Ordering {
    a.chars().zip(b.chars()).find(|(x, y)| x != y).map_or(Ordering::Equal, |(x, y)| y.is_lowercase().cmp(&x.is_lowercase()))
}

fn sort_key(v: &Value) -> (u8, i64, String) {
    match v {
        Value::Number(n) => (0, (n * 1e6) as i64, String::new()),
        Value::Text(t) => (1, 0, t.to_lowercase()),
        Value::Bool(b) => (2, *b as i64, String::new()),
        Value::Empty => (9, 0, String::new()),
        _ => (3, 0, v.display()),
    }
}

// ---------------------------------------------------------------- tools

fn remove_duplicates(s: &mut Session, p: &Json) -> Result<Json> {
    let r = data_range(s, p)?;
    let d = s.doc()?;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    // Rows and columns past the data are blank: only the part with data is compared (whole
    // columns compared a million blank rows and reported them as removed duplicates).
    let r = sh.used_range().and_then(|u| r.intersection(&u)).unwrap_or(RangeRef::cell(r.start));
    let header = bool_param(p, "header").unwrap_or_else(|| guess_header(&d.wb, sh, r));
    let cols: Vec<u32> = p
        .get("columns")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|c| col_param(Some(c), r.start.col)).collect())
        .unwrap_or_else(|| (r.start.col..=r.end.col).collect());
    let sheet = d.wb.active_sheet;
    let start = r.start.row + header as u32;
    let mut removed = 0;
    edit(s, |cx| {
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(()) };
        let mut seen = std::collections::HashSet::new();
        let mut keep: Vec<u32> = Vec::new();
        // Cells are compared by the text they show, as in Excel: the same date in two formats
        // isn't a duplicate, while 1.01 and 1.02 shown as 1.0 are.
        let shown = |c: CellRef| crate::display::format(&sh.value(c), cx.wb.styles.get(sh.style_id(c)).num_fmt.as_str(), &cx.wb).text;
        for row in start..=r.end.row {
            let key: Vec<String> = cols.iter().map(|c| shown(CellRef::new(row, *c)).to_lowercase()).collect();
            if seen.insert(key) {
                keep.push(row);
            } else {
                removed += 1;
            }
        }
        let pictures: Vec<_> = keep
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                (r.start.col..=r.end.col)
                    .filter_map(move |col| sh.cell_pictures.get(&CellRef::new(*row, col)).map(|p| (CellRef::new(start + i as u32, col), p.clone())))
            })
            .collect();
        let rows: Vec<Vec<Option<Cell>>> =
            keep.iter().map(|row| (r.start.col..=r.end.col).map(|c| sh.cell(CellRef::new(*row, c)).cloned()).collect()).collect();
        let shm = cx.sheet_mut(sheet)?;
        for row in start..=r.end.row {
            for c in r.start.col..=r.end.col {
                shm.remove_cell(CellRef::new(row, c));
            }
        }
        for (i, cells) in rows.into_iter().enumerate() {
            for (j, cell) in cells.into_iter().enumerate() {
                if let Some(cell) = cell {
                    shm.set_cell(CellRef::new(start + i as u32, r.start.col + j as u32), cell);
                }
            }
        }
        shm.cell_pictures.extend(pictures);
        for c in RangeRef::new(CellRef::new(start, r.start.col), r.end).iter() {
            cx.changed.push((sheet, c));
        }
        Ok(())
    })?;
    let remaining = (r.end.row + 1 - start) as usize - removed;
    Ok(json!({"removed": removed, "remaining": remaining}))
}

/// The pieces a cell's words are cut into, as `data.textToColumns` is asked. (Studio change: upstream had this in the command.)
pub fn cut_words(text: &str, p: &Json) -> Vec<String> {
    let list = |k: &str| p.get(k).and_then(Json::as_array);
    if let Some(at) = list("fixedWidths") {
        let chars: Vec<char> = text.chars().collect();
        let mut cuts = vec![0];
        cuts.extend(at.iter().filter_map(|x| x.as_u64().map(|v| v as usize)).filter(|x| *x > 0 && *x < chars.len()));
        cuts.push(chars.len());
        cuts.sort_unstable();
        cuts.dedup();
        return cuts.windows(2).map(|p| chars.get(p[0]..p[1]).map(|s| s.iter().collect::<String>().trim().to_string()).unwrap_or_default()).collect();
    }
    let mut delims: Vec<char> = list("delimiters").map(|a| a.iter().filter_map(|d| d.as_str().and_then(|x| x.chars().next())).collect()).unwrap_or_else(|| vec!['\t']);
    delims.extend(str_param(p, "other").and_then(|o| o.chars().next()));
    // No qualifier is a character no text has.
    let quote = str_param(p, "textQualifier").map_or('"', |q| q.chars().next().unwrap_or('\0'));
    split_delimited(text, &delims, bool_param(p, "treatConsecutive").unwrap_or(false), quote)
}

/// A date written with its parts in this order (`MDY`, `YMD`…), as a serial number. (Studio addition.)
fn dated(text: &str, order: &str, sys: gridcraft_core::DateSystem) -> Option<f64> {
    let mut parts: Vec<String> = text.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(str::to_string).collect();
    if let [one] = &parts[..]
        && matches!(one.len(), 6 | 8)
    {
        let year = one.len() - 4;
        let mut at = 0;
        parts = order.chars().map(|c| { let n = if c == 'Y' { year } else { 2 }; at += n; one[at - n..at].to_string() }).collect();
    }
    let of = |c: char| parts.get(order.find(c)?)?.parse::<i64>().ok();
    let (y, m, d) = (of('Y')?, of('M')?, of('D')?);
    let y = match y { 0..=29 => 2000 + y, 30..=99 => 1900 + y, _ => y };
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| gridcraft_core::date::serial_from_ymd(sys, y, m, d))?
}

fn text_to_columns(s: &mut Session, p: &Json) -> Result<Json> {
    let r = target_range(s, p)?;
    let sheet = target_sheet(s, p)?;
    let dest = cell_param_on(s, p, "destination", sheet)?.unwrap_or(r.start);
    // How each piece is read: `general`, `text`, `skip`, or a date by the order of its parts. (Studio addition.)
    let formats: Vec<String> = p.get("formats").and_then(Json::as_array).map(|a| a.iter().map(|x| x.as_str().unwrap_or("general").to_string()).collect()).unwrap_or_default();
    edit(s, |cx| {
        let Some(sh) = cx.wb.sheet(sheet) else { return Ok(()) };
        let mut out: Vec<(CellRef, String, String)> = Vec::new();
        for (i, row) in (r.start.row..=r.end.row).enumerate() {
            let text = sh.value(CellRef::new(row, r.start.col)).display();
            let mut at = 0;
            for (j, part) in cut_words(&text, p).into_iter().enumerate() {
                let how = formats.get(j).cloned().unwrap_or_else(|| "general".into());
                if how != "skip" {
                    out.push((CellRef::new(dest.row + i as u32, dest.col + at), part, how));
                    at += 1;
                }
            }
        }
        for (c, t, how) in out {
            let serial = if how.len() == 3 { dated(&t, &how, cx.wb.date_system) } else { None };
            let cell = match (&*how, serial) {
                ("text", _) => (!t.is_empty()).then(|| Cell::value(Value::text(t))),
                (_, Some(n)) => Some(Cell::value(Value::Number(n))),
                _ => super::edit::input_to_cell(&t, sheet, c, &mut cx.wb).unwrap_or(None),
            };
            let had = cx.wb.sheet(sheet).map(|s| s.style_id(c)).unwrap_or_default();
            let styled = match (&*how, serial) {
                ("text", _) => Some("@"),
                (_, Some(_)) => Some("m/d/yyyy"),
                _ => None,
            };
            let style = styled.map(|f| {
                let mut st = cx.wb.styles.get(had).clone();
                st.num_fmt = NumFmt::new(f);
                cx.wb.styles.intern(st)
            });
            let shm = cx.sheet_mut(sheet)?;
            match cell {
                Some(x) => shm.set_cell(c, Cell { style: style.unwrap_or(x.style), ..x }),
                None => {
                    shm.remove_cell(c);
                }
            }
            cx.changed.push((sheet, c));
        }
        Ok(())
    })?;
    ok()
}

fn split_delimited(text: &str, delims: &[char], consecutive: bool, quote: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut last_delim = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == quote {
            if in_q && chars.peek() == Some(&quote) {
                cur.push(quote);
                chars.next();
            } else {
                in_q = !in_q;
            }
            continue;
        }
        if !in_q && delims.contains(&c) {
            if consecutive && last_delim {
                continue;
            }
            out.push(std::mem::take(&mut cur));
            last_delim = true;
            continue;
        }
        last_delim = false;
        cur.push(c);
    }
    out.push(cur);
    out
}

// ---------------------------------------------------------------- validation

fn op_param(s: Option<&str>) -> CfOperator {
    match s.unwrap_or("between") {
        "notBetween" => CfOperator::NotBetween,
        "equal" => CfOperator::Equal,
        "notEqual" => CfOperator::NotEqual,
        "greater" | "greaterThan" => CfOperator::Greater,
        "less" | "lessThan" => CfOperator::Less,
        "greaterOrEqual" | "greaterThanOrEqual" => CfOperator::GreaterOrEqual,
        "lessOrEqual" | "lessThanOrEqual" => CfOperator::LessOrEqual,
        _ => CfOperator::Between,
    }
}

/// `r` minus `cut`, as up to four non-overlapping rectangles.
fn subtract_range(r: RangeRef, cut: &RangeRef) -> Vec<RangeRef> {
    let Some(i) = r.intersection(cut) else { return vec![r] };
    let mut out = Vec::new();
    if i.start.row > r.start.row {
        out.push(RangeRef::new(r.start, CellRef::new(i.start.row - 1, r.end.col)));
    }
    if i.end.row < r.end.row {
        out.push(RangeRef::new(CellRef::new(i.end.row + 1, r.start.col), r.end));
    }
    if i.start.col > r.start.col {
        out.push(RangeRef::new(CellRef::new(i.start.row, r.start.col), CellRef::new(i.end.row, i.start.col - 1)));
    }
    if i.end.col < r.end.col {
        out.push(RangeRef::new(CellRef::new(i.start.row, i.end.col + 1), CellRef::new(i.end.row, r.end.col)));
    }
    out
}

/// Removes the cells of `cuts` from every validation, keeping the rest of each rule's ranges.
fn remove_validation_cells(validations: &mut Vec<Validation>, cuts: &[RangeRef]) {
    for dv in validations.iter_mut() {
        for cut in cuts {
            dv.ranges = dv.ranges.iter().flat_map(|r| subtract_range(*r, cut)).collect();
        }
    }
    validations.retain(|d| !d.ranges.is_empty());
}

fn validation(s: &mut Session, p: &Json) -> Result<Json> {
    let ranges = target_ranges(s, p)?;
    let sheet = target_sheet(s, p)?;
    if bool_param(p, "clear").unwrap_or(false) {
        return edit(s, |cx| {
            let sh = cx.sheet_mut(sheet)?;
            remove_validation_cells(&mut sh.validations, &ranges);
            Ok(Json::Null)
        });
    }
    let Some(kind) = str_param(p, "type") else {
        s.ui_requests.push(crate::UiRequest::Dialog("dataValidation".into(), json!({})));
        return ok();
    };
    let kind = match kind {
        "whole" => ValidationKind::Whole,
        "decimal" => ValidationKind::Decimal,
        "list" => ValidationKind::List,
        "date" => ValidationKind::Date,
        "time" => ValidationKind::Time,
        "textLength" => ValidationKind::TextLength,
        "custom" => ValidationKind::Custom,
        _ => ValidationKind::Any,
    };
    let dv = Validation {
        ranges: ranges.clone(),
        kind,
        op: op_param(str_param(p, "operator")),
        f1: str_param(p, "formula1").unwrap_or("").trim_start_matches('=').to_string(),
        f2: str_param(p, "formula2").map(|f| f.trim_start_matches('=').to_string()),
        allow_blank: bool_param(p, "ignoreBlank").unwrap_or(true),
        in_cell_dropdown: bool_param(p, "dropdown").unwrap_or(true),
        input_title: str_param(p, "inputTitle").unwrap_or("").into(),
        input_message: str_param(p, "inputMessage").unwrap_or("").into(),
        show_input: bool_param(p, "showInput").unwrap_or(true),
        error_title: str_param(p, "errorTitle").unwrap_or("").into(),
        error_message: str_param(p, "errorMessage").unwrap_or("").into(),
        error_style: match str_param(p, "errorStyle") {
            Some("warning") => ErrorStyle::Warning,
            Some("information") => ErrorStyle::Information,
            _ => ErrorStyle::Stop,
        },
        show_error: bool_param(p, "showError").unwrap_or(true),
    };
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        remove_validation_cells(&mut sh.validations, &ranges);
        sh.validations.push(dv.clone());
        Ok(Json::Null)
    })
}

/// List entries of a list validation (literal or from a range).
pub fn list_items(wb: &Workbook, sheet: usize, dv: &Validation) -> Vec<String> {
    let f = dv.f1.trim();
    if f.starts_with('"')
        || (!f.contains('!')
            && gridcraft_formula::parse(f).map(|e| !matches!(e, gridcraft_formula::Expr::Ref(_) | gridcraft_formula::Expr::Name(_))).unwrap_or(true))
    {
        return f.trim_matches('"').split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    }
    let at = dv.ranges.first().map(|r| r.start).unwrap_or_default();
    match gridcraft_calc::evaluate(wb, sheet, at, f) {
        Value::Array(a) => a.data.iter().filter(|v| !v.is_empty()).map(Value::display).collect(),
        v if !v.is_empty() && !v.is_error() => vec![v.display()],
        _ => vec![],
    }
}

/// Checks typed input against the validation of a cell. `Ok(None)` = valid.
pub fn check_validation(wb: &Workbook, sheet: usize, at: CellRef, input: &str) -> Option<(Validation, String)> {
    let sh = wb.sheet(sheet)?;
    let dv = sh.validations.iter().find(|d| d.ranges.iter().any(|r| r.contains(at)))?;
    if dv.kind == ValidationKind::Any || !dv.show_error {
        return None;
    }
    if input.is_empty() && dv.allow_blank {
        return None;
    }
    let v = gridcraft_core::parse::parse_input(input, wb.date_system).value;
    // The formulas are written for the first cell of the range and see the value being entered,
    // as in Excel (a custom `=A1>10` on A1:A9 checks A5's new value at A5).
    let first = dv.ranges.first().map(|r| r.start).unwrap_or(at);
    let entered;
    let wb = if sh.value(at) == v {
        wb
    } else {
        let mut w = wb.clone();
        if let Some(sh) = w.sheet_mut(sheet) {
            let style = sh.style_id(at);
            sh.cells.set(at, Cell { value: v.clone(), style, ..Default::default() });
        }
        entered = w;
        &entered
    };
    let eval = |f: &str| gridcraft_calc::evaluate(wb, sheet, at, &formula_at(f, first, at));
    let num = |f: &str| eval(f).to_number().ok();
    let ok = match dv.kind {
        ValidationKind::List => list_items(wb, sheet, dv).iter().any(|x| x.eq_ignore_ascii_case(input)),
        ValidationKind::Custom => eval(&dv.f1).to_bool().unwrap_or(false),
        ValidationKind::TextLength => {
            let n = input.chars().count() as f64;
            compare_op(dv.op, n, num(&dv.f1), dv.f2.as_deref().and_then(num))
        }
        _ => match v.as_f64() {
            Some(n) => {
                if dv.kind == ValidationKind::Whole && n.fract() != 0.0 {
                    false
                } else {
                    compare_op(dv.op, n, num(&dv.f1), dv.f2.as_deref().and_then(num))
                }
            }
            None => false,
        },
    };
    if ok {
        return None;
    }
    let msg = if dv.error_message.is_empty() {
        "This value doesn't match the data validation restrictions defined for this cell.".to_string()
    } else {
        dv.error_message.clone()
    };
    Some((dv.clone(), msg))
}

/// A formula written for `first`, as seen from `at` (relative references shifted).
fn formula_at(f: &str, first: CellRef, at: CellRef) -> String {
    if first == at {
        return f.to_string();
    }
    match gridcraft_formula::parse(f.trim_start_matches('=')) {
        Ok(e) => gridcraft_formula::print(&gridcraft_formula::adjust::shift_relative(
            e,
            at.row as i64 - first.row as i64,
            at.col as i64 - first.col as i64,
        )),
        Err(_) => f.to_string(),
    }
}

fn compare_op(op: CfOperator, n: f64, a: Option<f64>, b: Option<f64>) -> bool {
    let Some(a) = a else { return false };
    match op {
        CfOperator::Between => b.is_some_and(|b| n >= a.min(b) && n <= a.max(b)),
        CfOperator::NotBetween => b.is_some_and(|b| n < a.min(b) || n > a.max(b)),
        CfOperator::Equal => n == a,
        CfOperator::NotEqual => n != a,
        CfOperator::Greater => n > a,
        CfOperator::Less => n < a,
        CfOperator::GreaterOrEqual => n >= a,
        CfOperator::LessOrEqual => n <= a,
    }
}

fn validate_cmd(s: &mut Session, p: &Json) -> Result<Json> {
    let d = s.doc()?;
    let at = cell_param(s, p, "cell")?.unwrap_or(d.selection.active);
    let input = str_param(p, "input").unwrap_or("");
    match check_validation(&d.wb, d.wb.active_sheet, at, input) {
        None => Ok(json!({"ok": true})),
        Some((dv, msg)) => Ok(json!({"ok": false, "message": msg, "title": dv.error_title, "style": format!("{:?}", dv.error_style)})),
    }
}

fn circle_invalid(s: &mut Session, _: &Json) -> Result<Json> {
    let d = s.doc()?;
    let sheet = d.wb.active_sheet;
    let Some(sh) = d.wb.sheet(sheet) else { return Err(EngineError::NoDocument) };
    let mut bad_cells = Vec::new();
    for dv in &sh.validations {
        for r in &dv.ranges {
            let r = sh.used_range().and_then(|u| r.intersection(&u));
            let Some(r) = r else { continue };
            for c in r.iter().take(100_000) {
                let text = sh.input_text(c);
                if !text.is_empty() && check_validation(&d.wb, sheet, c, &text).is_some() {
                    bad_cells.push(c.a1());
                }
            }
        }
    }
    Ok(json!({"invalid": bad_cells}))
}

// ---------------------------------------------------------------- outline

fn outline_lines(s: &Session, p: &Json) -> Result<(bool, u32, u32)> {
    if let Some(r) = str_param(p, "rows").and_then(RangeRef::parse) {
        return Ok((true, r.start.row, r.end.row));
    }
    if let Some(r) = str_param(p, "cols").and_then(RangeRef::parse) {
        return Ok((false, r.start.col, r.end.col));
    }
    let r = s.doc()?.selection.current();
    match str_param(p, "by") {
        Some("rows") => Ok((true, r.start.row, r.end.row)),
        Some("cols" | "columns") => Ok((false, r.start.col, r.end.col)),
        _ if r.is_full_cols() && !r.is_full_rows() => Ok((false, r.start.col, r.end.col)),
        _ => Ok((true, r.start.row, r.end.row)),
    }
}

fn group(s: &mut Session, p: &Json, on: bool) -> Result<Json> {
    let (rows, a, b) = outline_lines(s, p)?;
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        let after = if rows { sh.summary_below } else { sh.summary_right };
        let map = if rows { &mut sh.rows } else { &mut sh.cols };
        let b = b.min(a.saturating_add(1_048_575));
        // All of an outline cleared, with what it hid shown. (Studio addition.)
        if !on && bool_param(p, "all") == Some(true) {
            for (_, e) in map.range_mut(a..=b).filter(|(_, e)| e.outline > 0 || e.collapsed) {
                (e.outline, e.collapsed, e.hidden) = (0, false, false);
            }
            return Ok(Json::Null);
        }
        for i in a..=b {
            let e = map.entry(i).or_default();
            e.outline = if on { (e.outline + 1).min(outline::MAX_LEVEL) } else { e.outline.saturating_sub(1) };
            if !on && e.outline == 0 {
                e.hidden = false;
            }
        }
        // A summary line whose group is gone has nothing left to collapse.
        let at = if after { b.saturating_add(1) } else { a.saturating_sub(1) };
        if !on
            && !outline::groups_of(map, after).iter().any(|g| g.summary() == at)
            && let Some(e) = map.get_mut(&at)
        {
            e.collapsed = false;
        }
        Ok(Json::Null)
    })
}

/// Hide Detail / Show Detail: the innermost group (or the one at `level`) that holds the lines, or
/// failing that the one they are the summary of. Hiding marks the summary line collapsed (the
/// + button, saved to XLSX); showing keeps inner groups that were collapsed on their own collapsed.
fn detail(s: &mut Session, p: &Json, hide: bool) -> Result<Json> {
    let (rows, a, b) = outline_lines(s, p)?;
    let want = p.get("level").and_then(Json::as_u64).map(|l| l.min(outline::MAX_LEVEL as u64) as u8);
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        let after = if rows { sh.summary_below } else { sh.summary_right };
        let map = if rows { &mut sh.rows } else { &mut sh.cols };
        let all = outline::groups_of(map, after);
        let level_ok = |g: &outline::OutlineGroup| want.is_none_or(|l| g.level == l);
        let pick = |hit: &dyn Fn(&outline::OutlineGroup) -> bool| -> Vec<outline::OutlineGroup> {
            let hits: Vec<_> = all.iter().filter(|g| level_ok(g) && hit(g)).copied().collect();
            let deepest = hits.iter().map(|g| g.level).max().unwrap_or(0);
            hits.into_iter().filter(|g| g.level == deepest).collect()
        };
        let mut chosen = pick(&|g| g.start <= b && g.end >= a);
        if chosen.is_empty() {
            chosen = pick(&|g| g.summary() >= a && g.summary() <= b);
        }
        for g in chosen {
            // Inner groups collapsed on their own (their summary marked), before this one changes.
            let inner: Vec<outline::OutlineGroup> = all
                .iter()
                .filter(|o| o.level > g.level && o.start >= g.start && o.end <= g.end && o.summary() != g.summary())
                .filter(|o| map.get(&o.summary()).is_some_and(|e| e.collapsed))
                .copied()
                .collect();
            for i in g.start..=g.end {
                if let Some(e) = map.get_mut(&i) {
                    e.hidden = hide || inner.iter().any(|o| o.contains(i));
                }
            }
            if hide {
                map.entry(g.summary()).or_default().collapsed = true;
            } else if let Some(e) = map.get_mut(&g.summary()) {
                e.collapsed = false;
            }
        }
        cx.structural = true;
        Ok(Json::Null)
    })
}

/// The outline's level buttons: show rows / columns down to outline level `n` (1 = only the
/// top-level summaries); deeper detail is hidden and its summary lines marked collapsed.
fn show_levels(s: &mut Session, p: &Json) -> Result<Json> {
    let level = |k: &str| p.get(k).and_then(Json::as_u64).map(|n| n.clamp(1, outline::MAX_LEVEL as u64 + 1) as u8);
    let (rows, cols) = (level("rows"), level("cols"));
    if rows.is_none() && cols.is_none() {
        return Err(EngineError::BadParams {
            cmd: "data.showLevels".into(),
            msg: "give `rows` or `cols`: the outline level to show (1 = top-level summaries only)".into(),
        });
    }
    edit(s, |cx| {
        let si = cx.sheet_index();
        let sh = cx.sheet_mut(si)?;
        for (map, n, after) in [(&mut sh.rows, rows, sh.summary_below), (&mut sh.cols, cols, sh.summary_right)] {
            let Some(n) = n else { continue };
            let groups = outline::groups_of(map, after);
            for e in map.values_mut().filter(|e| e.outline > 0) {
                e.hidden = e.outline >= n;
            }
            // Inner groups come first, so a summary line shared with the group around it ends up
            // as that outer group says.
            for g in groups {
                map.entry(g.summary()).or_default().collapsed = g.level >= n;
            }
        }
        cx.structural = true;
        Ok(Json::Null)
    })
}

/// What an outline is by the sheet's formulas, cleared, and where its summaries stand. (Studio addition.)
fn outline_set(s: &mut Session, p: &Json) -> Result<Json> {
    let d = s.doc()?;
    let si = d.wb.active_sheet;
    let sh = d.wb.active().ok_or(EngineError::NoDocument)?;
    let (mut rows, mut cols): (Vec<(u32, u32)>, Vec<(u32, u32)>) = Default::default();
    let auto = bool_param(p, "auto").unwrap_or(false);
    if auto {
        for (c, _) in sh.cells.iter().filter(|(_, x)| x.formula.is_some()) {
            for a in d.calc.graph.precedents_of((si, c)).iter().filter(|a| a.sheet == si) {
                let r = a.range;
                let add = |all: &mut Vec<(u32, u32)>, x: (u32, u32)| {
                    if !all.contains(&x) && all.len() < 5000 {
                        all.push(x);
                    }
                };
                if r.start.col == r.end.col && r.start.col == c.col && r.end.row > r.start.row && (r.end.row + 1 == c.row || r.start.row == c.row + 1) {
                    add(&mut rows, (r.start.row, r.end.row));
                } else if r.start.row == r.end.row && r.start.row == c.row && r.end.col > r.start.col && (r.end.col + 1 == c.col || r.start.col == c.col + 1) {
                    add(&mut cols, (r.start.col, r.end.col));
                }
            }
        }
        if rows.is_empty() && cols.is_empty() {
            return Err(EngineError::Other("Cannot create an outline.".into()));
        }
    }
    let clear = auto || bool_param(p, "clear").unwrap_or(false);
    let (below, right) = (bool_param(p, "summaryBelow"), bool_param(p, "summaryRight"));
    edit(s, |cx| {
        let sh = cx.sheet_mut(si)?;
        for map in [&mut sh.rows, &mut sh.cols] {
            for e in map.values_mut().filter(|e| clear && (e.outline > 0 || e.collapsed)) {
                (e.outline, e.collapsed, e.hidden) = (0, false, false);
            }
        }
        for (map, all) in [(&mut sh.rows, &rows), (&mut sh.cols, &cols)] {
            for (a, b) in all {
                for i in *a..=*b {
                    let e = map.entry(i).or_default();
                    e.outline = (e.outline + 1).min(outline::MAX_LEVEL);
                }
            }
        }
        sh.summary_below = below.unwrap_or(sh.summary_below);
        sh.summary_right = right.unwrap_or(sh.summary_right);
        cx.structural = true;
        Ok(json!({"rows": rows.len(), "cols": cols.len()}))
    })
}

/// The rows of a block that hold totals of groups in it. (Studio addition.)
fn total_rows(sh: &Sheet, r: RangeRef) -> Vec<u32> {
    let sums = |c: CellRef| sh.cell(c).and_then(|x| x.formula.as_ref()).is_some_and(|f| f.text.trim_start_matches('=').to_ascii_uppercase().starts_with("SUBTOTAL("));
    (r.start.row..=r.end.row).filter(|row| (r.start.col..=r.end.col).any(|c| sums(CellRef::new(*row, c)))).collect()
}

/// (Studio change: the totals there taken out first, every function, a page for each group, the totals above their rows, the words given.)
fn subtotal(s: &mut Session, p: &Json) -> Result<Json> {
    let mut r = data_range(s, p)?;
    let sheet = s.doc()?.wb.active_sheet;
    if bool_param(p, "replace").unwrap_or(false) || bool_param(p, "remove").unwrap_or(false) {
        let rows = s.doc()?.wb.sheet(sheet).map(|sh| total_rows(sh, r)).unwrap_or_default();
        if !rows.is_empty() {
            s.execute("data.ungroup", json!({"rows": format!("{}:{}", r.start.row + 1, r.end.row + 1), "all": true}))?;
            for row in rows.iter().rev() {
                s.execute("home.deleteRows", json!({"rows": format!("{}:{}", row + 1, row + 1)}))?;
            }
            r.end.row -= rows.len() as u32;
        }
        if bool_param(p, "remove").unwrap_or(false) {
            return Ok(json!({"removed": rows.len()}));
        }
    }
    let group_col = col_param(p.get("groupBy"), r.start.col).unwrap_or(r.start.col);
    let func = str_param(p, "function").unwrap_or("sum");
    let (code, label) = match func {
        "average" => (1, "Average"),
        "countNums" => (2, "Count"),
        "count" => (3, "Count"),
        "max" => (4, "Max"),
        "min" => (5, "Min"),
        "product" => (6, "Product"),
        "stdDev" => (7, "StdDev"),
        "stdDevP" => (8, "StdDevp"),
        "var" => (10, "Var"),
        "varP" => (11, "Varp"),
        _ => (9, "Total"),
    };
    // `{group}` in the words is what the group says.
    let said = str_param(p, "label").map_or_else(|| format!("{{group}} {label}"), str::to_string);
    let grand = str_param(p, "grandLabel").map_or_else(|| format!("Grand {label}"), str::to_string);
    let above = !bool_param(p, "summaryBelow").unwrap_or(true);
    let pages = bool_param(p, "pageBreaks").unwrap_or(false);
    let cols: Vec<u32> =
        p.get("columns").and_then(Json::as_array).map(|a| a.iter().filter_map(|c| col_param(Some(c), r.start.col)).collect()).unwrap_or_else(|| vec![r.end.col]);
    let sh = s.doc()?.wb.sheet(sheet).ok_or(EngineError::NoDocument)?;
    // Group boundaries (header in the first row).
    let mut groups: Vec<(u32, u32, String)> = Vec::new();
    let mut start = r.start.row + 1;
    let first = start;
    for row in first..=r.end.row + 1 {
        let cur = sh.value(CellRef::new(row, group_col)).display();
        let prev = sh.value(CellRef::new(start, group_col)).display();
        if row > r.end.row || cur != prev {
            groups.push((start, row - 1, prev));
            start = row;
        }
    }
    if first > r.end.row {
        return Err(EngineError::Other("There are no rows to total.".into()));
    }
    let bold = |s: &mut Session, row: u32| s.execute("home.bold", json!({"range": RangeRef::new(CellRef::new(row, r.start.col), CellRef::new(row, r.end.col)).a1(), "on": true}));
    let total = |s: &mut Session, row: u32, from: u32, to: u32, words: String| -> Result<()> {
        s.execute("cell.set", json!({"cell": CellRef::new(row, group_col).a1(), "input": words}))?;
        for c in cols.iter().filter(|c| **c != group_col) {
            let range = RangeRef::new(CellRef::new(from, *c), CellRef::new(to, *c)).a1();
            s.execute("cell.set", json!({"cell": CellRef::new(row, *c).a1(), "input": format!("=SUBTOTAL({code},{range})")}))?;
        }
        bold(s, row)?;
        Ok(())
    };
    // A row of totals for each group, from the last up so that the others stay where they are.
    let mut inserted = 0;
    for (g0, g1, name) in groups.iter().rev() {
        let row = if above { *g0 } else { g1 + 1 };
        s.execute("home.insertRows", json!({"rows": format!("{}:{}", row + 1, row + 1)}))?;
        let (from, to) = if above { (g0 + 1, g1 + 1) } else { (*g0, *g1) };
        total(s, row, from, to, said.replace("{group}", name))?;
        s.execute("data.group", json!({"rows": format!("{}:{}", from + 1, to + 1)}))?;
        inserted += 1;
    }
    let last = r.end.row + inserted + 1;
    let row = if above { first } else { last };
    s.execute("home.insertRows", json!({"rows": format!("{}:{}", row + 1, row + 1)}))?;
    let (from, to) = if above { (first + 1, last) } else { (first, last - 1) };
    total(s, row, from, to, grand)?;
    s.execute("data.group", json!({"rows": format!("{}:{}", from + 1, to + 1)}))?;
    let mut ends = vec![];
    if pages {
        // After each group but the last.
        let mut shift = 0;
        for (g0, g1, _) in &groups {
            shift += 1;
            let _ = g0;
            ends.push(if above { g1 + shift + 2 } else { g1 + shift + 1 });
        }
        ends.pop();
    }
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        sh.summary_below = !above;
        for at in ends {
            if !sh.print.row_breaks.contains(&at) {
                sh.print.row_breaks.push(at);
            }
        }
        sh.print.row_breaks.sort_unstable();
        Ok(())
    })?;
    Ok(json!({"groups": inserted}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_validation_edits_keep_the_rest_of_the_old_rule() {
        let mut s = Session::new();
        s.new_workbook();
        let rule = |range: &str, lo: &str, hi: &str| json!({"range": range, "type": "whole", "operator": "between", "formula1": lo, "formula2": hi});
        let ok = |s: &mut Session, cell: &str, input: &str| {
            s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == json!(true)
        };
        s.execute("data.validation", rule("B1:B3", "1", "10")).unwrap();
        s.execute("data.validation", json!({"range": "B2", "clear": true})).unwrap();
        assert!(ok(&mut s, "B2", "999"));
        assert!(!ok(&mut s, "B1", "999"));
        assert!(!ok(&mut s, "B3", "999"));
        s.execute("data.validation", rule("B2:B4", "100", "200")).unwrap();
        for cell in ["B2", "B3", "B4"] {
            assert!(ok(&mut s, cell, "150"), "{cell}");
            assert!(!ok(&mut s, cell, "5"), "{cell}");
        }
        assert!(ok(&mut s, "B1", "5"));
        assert!(!ok(&mut s, "B1", "150"));
    }

    /// Rows 5:8 grouped, with 6:7 grouped again inside (0-based 4..=7 and 5..=6).
    fn nested_rows() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("data.group", json!({"rows": "5:8"})).unwrap();
        s.execute("data.group", json!({"rows": "6:7"})).unwrap();
        s
    }

    /// (hidden, collapsed) of 0-based rows.
    fn row_state(s: &Session, rows: std::ops::RangeInclusive<u32>) -> Vec<(bool, bool)> {
        let sh = s.doc().unwrap().wb.active().unwrap();
        rows.map(|r| sh.rows.get(&r).map(|l| (l.hidden, l.collapsed)).unwrap_or_default()).collect()
    }

    #[test]
    fn hide_detail_marks_the_summary_collapsed_and_show_detail_keeps_inner_groups_collapsed() {
        let mut s = nested_rows();
        s.execute("data.hideDetail", json!({"rows": "6:7", "level": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.hideDetail", json!({"rows": "5:8", "level": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, true), (false, true)]);
        s.execute("data.showDetail", json!({"rows": "5:8", "level": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.showDetail", json!({"rows": "6:7", "level": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false); 5]);
        // Each step is one undoable command.
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(row_state(&s, 5..=7), [(true, false), (true, false), (false, true)]);
    }

    #[test]
    fn hide_detail_on_the_summary_row_collapses_the_group_above_it() {
        let mut s = nested_rows();
        s.execute("data.hideDetail", json!({"rows": "9:9"})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, false), (false, true)]);
    }

    #[test]
    fn show_levels_collapses_and_expands_to_a_level() {
        let mut s = nested_rows();
        s.execute("data.showLevels", json!({"rows": 1})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(true, false), (true, false), (true, false), (true, true), (false, true)]);
        s.execute("data.showLevels", json!({"rows": 2})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false), (true, false), (true, false), (false, true), (false, false)]);
        s.execute("data.showLevels", json!({"rows": 3})).unwrap();
        assert_eq!(row_state(&s, 4..=8), [(false, false); 5]);
        // Columns are separate; no level at all is an error rather than a guess.
        s.execute("data.group", json!({"cols": "C:E"})).unwrap();
        s.execute("data.showLevels", json!({"cols": 1})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!((2..=4).all(|c| sh.cols.get(&c).is_some_and(|l| l.hidden)));
        assert!(sh.cols.get(&5).is_some_and(|l| l.collapsed));
        assert_eq!(row_state(&s, 4..=4), [(false, false)]);
        assert!(s.execute("data.showLevels", json!({})).is_err());
    }

    #[test]
    fn group_by_columns_for_a_block_of_cells() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("selection.set", json!({"range": "B2:C5"})).unwrap();
        s.execute("data.group", json!({"by": "cols"})).unwrap();
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!((1..=2).all(|c| sh.cols.get(&c).is_some_and(|l| l.outline == 1)));
        assert!(sh.rows.values().all(|l| l.outline == 0));
    }

    #[test]
    fn group_shortcuts_are_the_windows_ones() {
        let sc = |id: &str| specs().into_iter().find(|c| c.id == id).and_then(|c| c.shortcut);
        assert_eq!(sc("data.group"), Some("Alt+Shift+Right"));
        assert_eq!(sc("data.ungroup"), Some("Alt+Shift+Left"));
    }

    #[test]
    fn split() {
        assert_eq!(split_delimited("a,b,,c", &[','], false, '"'), ["a", "b", "", "c"]);
        assert_eq!(split_delimited("a,b,,c", &[','], true, '"'), ["a", "b", "c"]);
        assert_eq!(split_delimited("\"x,y\",z", &[','], false, '"'), ["x,y", "z"]);
    }
}
