//! Form controls pressed: what one says goes into the cell it is linked to. (Studio addition.)

use gridcraft_core::{CellError, Value};
use gridcraft_model::ControlKind;
use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "control.set",
        "Form Control",
        ["Developer", "Controls"],
        None,
        "{id, value: how a box is ticked (0, 1, 2), 1 for the option chosen, how far a bar is, or the row of a list, sheet?} → {value}. Where the control is linked to a cell, the cell has it. A list where several may be chosen takes {picked: [rows]}.",
        has_doc,
        set
    )]
}

fn set(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "control.set";
    let si = target_sheet(s, p)?;
    let id = u32_param(p, "id").ok_or_else(|| bad(CMD, "missing `id`"))?;
    let value = p.get("value").and_then(Json::as_i64);
    let picked: Option<Vec<u32>> = p.get("picked").and_then(Json::as_array).map(|a| a.iter().filter_map(|n| n.as_u64().map(|n| n as u32)).collect());
    edit(s, |cx| {
        let sh = cx.wb.sheet(si).ok_or_else(|| bad(CMD, "no such sheet"))?;
        let c = sh.controls.iter().find(|c| c.id == id).cloned().ok_or_else(|| bad(CMD, "no such control"))?;
        if let Some(rows) = picked {
            if let Some(c) = cx.sheet_mut(si)?.controls.iter_mut().find(|c| c.id == id) {
                c.picked = rows;
            }
            return Ok(json!({}));
        }
        let mut value = value.ok_or_else(|| bad(CMD, "missing `value`"))?;
        let choice = if c.kind == ControlKind::Option { sh.options_with(id) } else { vec![] };
        let link = c.link.clone().or_else(|| choice.iter().filter_map(|o| sh.controls.iter().find(|x| x.id == *o)?.link.clone()).next());
        let says = match c.kind {
            ControlKind::Check if value == 2 => Value::Error(CellError::NA),
            ControlKind::Check => Value::Bool(value != 0),
            ControlKind::Option => Value::Number(choice.iter().position(|o| *o == id).map_or(0., |i| i as f64 + 1.)),
            ControlKind::Spin | ControlKind::Scroll => {
                value = value.clamp(c.min, c.max.max(c.min));
                Value::Number(value as f64)
            }
            ControlKind::List | ControlKind::Drop => Value::Number(value.max(0) as f64),
            _ => return Ok(json!({})),
        };
        let cell = link.and_then(|l| cx.wb.area_of(si, &l));
        for x in cx.sheet_mut(si)?.controls.iter_mut() {
            if x.id == id {
                x.value = value;
            } else if choice.contains(&x.id) {
                x.value = 0;
            }
        }
        if let Some((at, r)) = cell {
            let cells = &mut cx.sheet_mut(at)?.cells;
            let mut new = cells.get(r.start).cloned().unwrap_or_default();
            (new.value, new.formula) = (says, None);
            cells.set(r.start, new);
            cx.touch(at, r.start);
        }
        Ok(json!({ "value": value }))
    })
}
