//! Form controls: made, set, and pressed. What one says goes into the cell it is linked to. (Studio addition.)

use gridcraft_core::{CellError, CellRef, Value};
use gridcraft_model::{Anchor, AnchorMode, Control, ControlKind, Sheet};
use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "control.make",
            "Form Controls",
            ["Insert", "Forms"],
            None,
            "{kind: button|check|option|group|label|list|drop|spin|scroll, at?, dx?, dy?, width?, height?, words?: what is written on it, before its number} → {id}. A new form control over the active sheet's cells.",
            has_doc,
            make
        ),
        cmd!(
            "control.format",
            "Format Control",
            ["Insert", "Forms"],
            None,
            "{id, link?: \"$B$2\" or \"\", source?: \"$J$1:$J$4\" or \"\", min?, max?, step?, page?, lines?, pick?: single|multi|extend, flat?, prints?, value?, words?, name?, mode?: moveAndSize|moveOnly|absolute}. The options of one choice have one linked cell.",
            has_doc,
            format
        ),
        cmd!(
            "control.set",
            "Form Control",
            ["Insert", "Forms"],
            None,
            "{id, value: how a box is ticked (0, 1, 2), 1 for the option chosen, how far a bar is, or the row of a list, sheet?} → {value}. Where the control is linked to a cell, the cell has it. A list where several may be chosen takes {picked: [rows]}.",
            has_doc,
            set
        ),
    ]
}

/// The largest a bar or a spinner goes to, as in Excel.
const MOST: i64 = 30_000;

/// What each is called in a file, how large it is where it is only pressed for, and what it begins with.
pub fn fresh(kind: ControlKind) -> (&'static str, (f32, f32), Control) {
    let bar = Control { kind, max: if kind == ControlKind::Spin { MOST } else { 100 }, step: 1, page: 10, lines: 8, ..Default::default() };
    match kind {
        ControlKind::Check => ("Check Box", (120., 24.), Control { flat: true, ..bar }),
        ControlKind::Option => ("Option Button", (120., 24.), Control { flat: true, ..bar }),
        ControlKind::Spin => ("Spinner", (24., 48.), bar),
        ControlKind::Scroll => ("Scroll Bar", (24., 160.), bar),
        ControlKind::List => ("List Box", (128., 88.), Control { flat: true, ..bar }),
        ControlKind::Drop => ("Drop Down", (128., 26.), Control { flat: true, ..bar }),
        ControlKind::Button => ("Button", (120., 32.), Control { unprinted: true, ..bar }),
        ControlKind::Group => ("Group Box", (176., 112.), Control { flat: true, ..bar }),
        ControlKind::Label => ("Label", (96., 24.), bar),
    }
}

fn kind_param(p: &Json) -> Option<ControlKind> {
    Some(match str_param(p, "kind")? {
        "button" => ControlKind::Button,
        "check" => ControlKind::Check,
        "option" => ControlKind::Option,
        "group" => ControlKind::Group,
        "label" => ControlKind::Label,
        "list" => ControlKind::List,
        "drop" => ControlKind::Drop,
        "spin" => ControlKind::Spin,
        "scroll" => ControlKind::Scroll,
        _ => return None,
    })
}

/// The number after the last of the sheet's objects, which a new control has in its name.
fn number(sh: &Sheet) -> u32 {
    let said = |name: &str| name.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    let names = sh.controls.iter().map(|c| said(&c.name)).chain(sh.tags.values().map(|t| said(&t.name))).filter(|n| *n < 1_000_000).max().unwrap_or(0);
    names.max((sh.controls.len() + sh.shapes.len() + sh.images.len() + sh.charts.len()) as u32) + 1
}

/// Another of a control, put down beside where it was: named anew, with its words and what it was set to.
pub fn again(sh: &mut Sheet, was: Control, id: u32) {
    let (kind, mut a) = (was.kind, was.anchor);
    a.dx += 12.;
    a.dy += 12.;
    sh.controls.push(Control { id, file: 0, name: format!("{} {}", fresh(kind).0, number(sh)), anchor: a, ..was });
    // Of the options of one choice, one has the cell.
    if kind == ControlKind::Option {
        let choice = sh.options_with(id);
        let first = sh.controls.iter().filter(|c| choice.contains(&c.id) && c.link.is_some()).map(|c| c.id).min();
        for c in sh.controls.iter_mut().filter(|c| choice.contains(&c.id) && Some(c.id) != first) {
            c.link = None;
        }
        // And one is chosen.
        if choice.len() > 1 {
            if let Some(c) = sh.controls.iter_mut().find(|c| c.id == id) {
                c.value = 0;
            }
        }
    }
}

fn make(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "control.make";
    let kind = kind_param(p).ok_or_else(|| bad(CMD, "no such `kind`"))?;
    let d = s.doc()?;
    let (sheet, id) = (d.wb.active_sheet, d.wb.next_object_id());
    let at = cell_param(s, p, "at")?.unwrap_or(d.selection.active);
    let (name, size, control) = fresh(kind);
    let of = |key: &str, or: f32| f64_param(p, key).map_or(or, |v| v as f32);
    let (width, height) = (of("width", size.0).clamp(4., 10_000.), of("height", size.1).clamp(4., 10_000.));
    let anchor = Anchor { cell: at, dx: of("dx", 0.), dy: of("dy", 0.), width, height, mode: if matches!(kind, ControlKind::Button | ControlKind::Label | ControlKind::Spin) { AnchorMode::MoveAndSize } else { AnchorMode::MoveOnly } };
    let words = str_param(p, "words").map(str::to_string);
    edit(s, |cx| {
        let sh = cx.sheet_mut(sheet)?;
        let n = number(sh);
        let words = if matches!(kind, ControlKind::Spin | ControlKind::Scroll | ControlKind::List | ControlKind::Drop) { String::new() } else { format!("{} {n}", words.as_deref().unwrap_or(name)) };
        sh.controls.push(Control { id, name: format!("{name} {n}"), words, anchor, across: kind == ControlKind::Scroll && width > height, ..control });
        Ok(json!({ "id": id }))
    })
}

fn format(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "control.format";
    let si = target_sheet(s, p)?;
    let id = u32_param(p, "id").ok_or_else(|| bad(CMD, "missing `id`"))?;
    let d = s.doc()?;
    let sh = d.wb.sheet(si).ok_or_else(|| bad(CMD, "no such sheet"))?;
    let was = sh.controls.iter().find(|c| c.id == id).cloned().ok_or_else(|| bad(CMD, "no such control"))?;
    let choice = if was.kind == ControlKind::Option { sh.options_with(id) } else { vec![id] };
    // A place is written as the file has it, whatever way it was typed.
    let place = |key: &str, one: bool| -> Result<Option<Option<String>>> {
        let Some(text) = str_param(p, key).map(|t| t.trim().trim_start_matches('=')) else { return Ok(None) };
        if text.is_empty() {
            return Ok(Some(None));
        }
        let (at, r) = d.wb.area_of(si, text).ok_or_else(|| EngineError::Other("Reference isn't valid.".into()))?;
        let named = gridcraft_formula::parse(text).is_ok_and(|e| matches!(e, gridcraft_formula::Expr::Name(_)));
        if named {
            return Ok(Some(Some(text.to_string())));
        }
        let cell = |c: CellRef| {
            let a = c.a1();
            let n = a.find(|x: char| x.is_ascii_digit()).unwrap_or(0);
            format!("${}${}", &a[..n], &a[n..])
        };
        let cells = if one || r.is_single() { cell(r.start) } else { format!("{}:{}", cell(r.start), cell(r.end)) };
        let sheet = d.wb.sheet(at).map(|s| s.name.clone()).unwrap_or_default();
        Ok(Some(Some(if at == si { cells } else { format!("{}!{cells}", gridcraft_formula::quote_sheet(&sheet)) })))
    };
    let (link, source) = (place("link", true)?, place("source", false)?);
    let whole = |key: &str, least: i64, most: i64| -> Result<Option<i64>> {
        let Some(v) = f64_param(p, key) else { return Ok(None) };
        if v.fract() != 0. || (v as i64) < least || (v as i64) > most {
            return Err(EngineError::Other(format!("Enter a whole number between {least} and {most}.")));
        }
        Ok(Some(v as i64))
    };
    let (min, max, step, page, lines) = (whole("min", 0, MOST)?, whole("max", 0, MOST)?, whole("step", 0, MOST)?, whole("page", 0, MOST)?, whole("lines", 1, MOST)?);
    if min.unwrap_or(was.min) > max.unwrap_or(was.max) && matches!(was.kind, ControlKind::Spin | ControlKind::Scroll) {
        return Err(EngineError::Other("The minimum has to be less than the maximum.".into()));
    }
    let mode = anchor_mode_param(p);
    let value = p.get("value").and_then(Json::as_i64);
    edit(s, |cx| {
        let says = cx.wb.sheet(si).and_then(|s| s.controls.iter().find(|c| c.id == id)).map_or(0, |c| cx.wb.control_says(si, c));
        let sh = cx.sheet_mut(si)?;
        // The first of a choice has its cell.
        let first = choice.first().copied().unwrap_or(id);
        let linked = |c: &Control| c.link.clone();
        let before = sh.controls.iter().filter(|c| choice.contains(&c.id)).find_map(linked);
        for c in sh.controls.iter_mut().filter(|c| choice.contains(&c.id)) {
            if let Some(link) = &link {
                c.link = link.clone().filter(|_| c.id == first);
            }
        }
        let after = sh.controls.iter().filter(|c| choice.contains(&c.id)).find_map(linked);
        let Some(c) = sh.controls.iter_mut().find(|c| c.id == id) else { return Err(bad(CMD, "no such control")) };
        c.value = says;
        if let Some(source) = source {
            c.source = source;
        }
        c.min = min.unwrap_or(c.min);
        c.max = max.unwrap_or(c.max);
        c.step = step.unwrap_or(c.step);
        c.page = page.unwrap_or(c.page);
        c.lines = lines.map_or(c.lines, |n| n as u32);
        if let Some(pick) = str_param(p, "pick") {
            (c.several, c.extend) = (pick != "single", pick == "extend");
            if !c.several {
                c.picked.clear();
            }
        }
        c.flat = bool_param(p, "flat").unwrap_or(c.flat);
        c.unprinted = bool_param(p, "prints").map_or(c.unprinted, |on| !on);
        if let Some(words) = str_param(p, "words") {
            c.words = words.into();
        }
        if let Some(name) = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()) {
            c.name = name.into();
        }
        c.anchor.mode = mode.unwrap_or(c.anchor.mode);
        if matches!(c.kind, ControlKind::Spin | ControlKind::Scroll) {
            c.value = c.value.clamp(c.min, c.max);
        }
        let now = value.unwrap_or(c.value);
        // The cell it is linked to anew has what it says, and so has one that said what it no longer can.
        if value.is_some() || (after.is_some() && (after != before || now != says)) {
            put(cx, si, id, now, value.is_none())?;
        }
        Ok(json!({ "value": now }))
    })
}

/// A control given a value, and its cell with it. `quiet`: an empty cell stays so where the control says nothing.
fn put(cx: &mut Ctx, si: usize, id: u32, value: i64, quiet: bool) -> Result<i64> {
    const CMD: &str = "control.set";
    let sh = cx.wb.sheet(si).ok_or_else(|| bad(CMD, "no such sheet"))?;
    let c = sh.controls.iter().find(|c| c.id == id).cloned().ok_or_else(|| bad(CMD, "no such control"))?;
    let choice = if c.kind == ControlKind::Option { sh.options_with(id) } else { vec![] };
    let link = c.link.clone().or_else(|| choice.iter().filter_map(|o| sh.controls.iter().find(|x| x.id == *o)?.link.clone()).next());
    let mut value = value;
    let place = |of: u32| choice.iter().position(|o| *o == of).map_or(0., |i| i as f64 + 1.);
    let says = match c.kind {
        ControlKind::Check if value == 2 => Value::Error(CellError::NA),
        ControlKind::Check => Value::Bool(value != 0),
        // An option that is let go of leaves the one that is chosen, or none.
        ControlKind::Option if value == 0 => Value::Number(sh.controls.iter().find(|x| x.id != id && choice.contains(&x.id) && x.value != 0).map_or(0., |x| place(x.id))),
        ControlKind::Option => Value::Number(place(id)),
        ControlKind::Spin | ControlKind::Scroll => {
            value = value.clamp(c.min, c.max.max(c.min));
            Value::Number(value as f64)
        }
        ControlKind::List | ControlKind::Drop => Value::Number(value.max(0) as f64),
        _ => return Ok(value),
    };
    let cell = link.filter(|_| !c.several).and_then(|l| cx.wb.area_of(si, &l));
    for x in cx.sheet_mut(si)?.controls.iter_mut() {
        if x.id == id {
            x.value = value;
        } else if value != 0 && choice.contains(&x.id) {
            x.value = 0;
        }
    }
    if let Some((at, r)) = cell {
        let cells = &mut cx.sheet_mut(at)?.cells;
        let was = cells.get(r.start).cloned();
        if quiet && was.is_none() && matches!(says, Value::Number(0.) | Value::Bool(false)) {
            return Ok(value);
        }
        let mut new = was.unwrap_or_default();
        (new.value, new.formula) = (says, None);
        cells.set(r.start, new);
        cx.touch(at, r.start);
    }
    Ok(value)
}

fn set(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "control.set";
    let si = target_sheet(s, p)?;
    let id = u32_param(p, "id").ok_or_else(|| bad(CMD, "missing `id`"))?;
    let value = p.get("value").and_then(Json::as_i64);
    let picked: Option<Vec<u32>> = p.get("picked").and_then(Json::as_array).map(|a| a.iter().filter_map(|n| n.as_u64().map(|n| n as u32)).collect());
    edit(s, |cx| {
        if let Some(rows) = picked {
            let c = cx.sheet_mut(si)?.controls.iter_mut().find(|c| c.id == id).ok_or_else(|| bad(CMD, "no such control"))?;
            c.picked = rows;
            return Ok(json!({}));
        }
        let value = put(cx, si, id, value.ok_or_else(|| bad(CMD, "missing `value`"))?, false)?;
        Ok(json!({ "value": value }))
    })
}

/// Controls taken off a sheet: where an option had the cell of its choice, the next one has it now.
pub fn gone(sh: &mut Sheet, ids: &[u32]) {
    for id in ids {
        let Some(c) = sh.controls.iter().find(|c| c.id == *id).cloned() else { continue };
        let others: Vec<u32> = if c.kind == ControlKind::Option { sh.options_with(*id).into_iter().filter(|o| !ids.contains(o)).collect() } else { vec![] };
        sh.controls.retain(|c| c.id != *id);
        if let (Some(link), Some(next)) = (c.link, others.first()) {
            if !sh.controls.iter().any(|x| others.contains(&x.id) && x.link.is_some()) {
                if let Some(x) = sh.controls.iter_mut().find(|x| x.id == *next) {
                    x.link = Some(link);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "J1", "values": [["Red"], ["Green"], ["Blue"]]})).unwrap();
        s
    }

    fn cell(s: &Session, a: &str) -> Value {
        s.active().unwrap().wb.sheets[0].value(CellRef::parse(a).unwrap())
    }

    fn of(s: &Session, id: u64) -> Control {
        s.active().unwrap().wb.sheets[0].controls.iter().find(|c| u64::from(c.id) == id).cloned().unwrap()
    }

    fn make(s: &mut Session, with: Json) -> u64 {
        s.execute("control.make", with).unwrap()["id"].as_u64().unwrap()
    }

    /// As Excel does it: the cell linked anew has what the control says, but an empty one where it says nothing; a bound that leaves the value out takes it along.
    #[test]
    fn a_control_and_its_cell_say_the_same() {
        let mut s = open();
        let spin = make(&mut s, json!({"kind": "spin", "at": "B2"}));
        s.execute("control.format", json!({"id": spin, "link": "M1"})).unwrap();
        assert_eq!((cell(&s, "M1"), of(&s, spin).link.as_deref()), (Value::Empty, Some("$M$1")));
        s.execute("control.set", json!({"id": spin, "value": 12})).unwrap();
        s.execute("range.setValues", json!({"range": "M2", "values": [[4]]})).unwrap();
        s.execute("control.format", json!({"id": spin, "link": "=$M$2"})).unwrap();
        assert_eq!((cell(&s, "M1"), cell(&s, "M2")), (Value::Number(12.), Value::Number(12.)));
        s.execute("control.format", json!({"id": spin, "max": 10})).unwrap();
        assert_eq!(cell(&s, "M2"), Value::Number(10.));
        for wrong in [json!({"link": "nonsense!!"}), json!({"max": 40000}), json!({"min": 20}), json!({"step": 1.5})] {
            let mut with = wrong;
            with["id"] = json!(spin);
            assert!(s.execute("control.format", with).is_err());
        }
        let list = make(&mut s, json!({"kind": "list", "at": "D2"}));
        s.execute("control.format", json!({"id": list, "source": "j1:j3", "link": "M3", "value": 9})).unwrap();
        let wb = &s.active().unwrap().wb;
        assert_eq!((of(&s, list).source.as_deref(), wb.control_says(0, &of(&s, list))), (Some("$J$1:$J$3"), 3));
        // Words in the cell of a box leave it as it was.
        let check = make(&mut s, json!({"kind": "check"}));
        s.execute("control.format", json!({"id": check, "link": "M4", "value": 1})).unwrap();
        s.execute("range.setValues", json!({"range": "M4", "values": [["abc"]]})).unwrap();
        assert_eq!(s.active().unwrap().wb.control_says(0, &of(&s, check)), 1);
    }

    /// Options have one cell between them, which the next one has where the first is taken away.
    #[test]
    fn options_have_one_cell() {
        let mut s = open();
        let all: Vec<u64> = ["B2", "B4", "B6"].iter().map(|at| make(&mut s, json!({"kind": "option", "at": at}))).collect();
        s.execute("control.format", json!({"id": all[2], "link": "M1", "value": 1})).unwrap();
        assert_eq!((of(&s, all[0]).link.as_deref(), of(&s, all[2]).link, cell(&s, "M1")), (Some("$M$1"), None, Value::Number(3.)));
        s.execute("object.delete", json!({"kind": "control", "id": all[0]})).unwrap();
        assert_eq!(of(&s, all[1]).link.as_deref(), Some("$M$1"));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!((of(&s, all[0]).link.as_deref(), of(&s, all[1]).link), (Some("$M$1"), None));
    }

    /// Each is named after its kind and counted on, moved as the other objects are, and goes along to a copied sheet.
    #[test]
    fn controls_are_named_moved_and_copied() {
        let mut s = open();
        let button = make(&mut s, json!({"kind": "button", "words": "按钮", "width": 90}));
        let check = make(&mut s, json!({"kind": "check", "words": "Check Box"}));
        assert_eq!((of(&s, button).name, of(&s, button).words, of(&s, check).words), ("Button 1".into(), "按钮 1".into(), "Check Box 2".into()));
        s.execute("object.move", json!({"kind": "control", "id": check, "at": "C9", "dx": 4, "width": 200})).unwrap();
        assert_eq!((of(&s, check).anchor.cell.a1(), of(&s, check).anchor.width), ("C9".into(), 200.));
        s.execute("sheet.move", json!({"sheet": 0, "to": 1, "copy": true})).unwrap();
        assert_eq!(s.active().unwrap().wb.sheets[1].controls.len(), 2);
    }
}
