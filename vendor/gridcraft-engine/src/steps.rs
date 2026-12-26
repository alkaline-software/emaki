//! A formula worked out one step at a time, and the cells Excel's error checking would mark. (Studio addition.)

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_formula::{Expr, parse, print};
use gridcraft_model::Workbook;

/// A value as it stands in a formula; none for one too large to be written there.
fn written(v: Value) -> Option<Expr> {
    Some(match v {
        Value::Number(n) => Expr::Number(n),
        Value::Text(t) => Expr::Text(t.as_ref().into()),
        Value::Bool(b) => Expr::Bool(b),
        Value::Error(e) => Expr::Error(e),
        Value::Empty => Expr::Number(0.),
        Value::Array(a) => {
            if a.rows * a.cols > 200 {
                return None;
            }
            let row = |r| (0..a.cols).map(|c| written(a.get(r, c).cloned().unwrap_or_default())).collect::<Option<Vec<_>>>();
            Expr::Array((0..a.rows).map(row).collect::<Option<Vec<_>>>()?)
        }
    })
}

fn plain(e: &Expr) -> bool {
    matches!(e, Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Array(_) | Expr::Missing) || matches!(e, Expr::Unary(_, x) if matches!(**x, Expr::Number(_)))
}

/// The first part that can be worked out by itself, replaced by what it comes to: what it was, and the whole with it done.
fn step(e: &Expr, value: &dyn Fn(&Expr) -> Value) -> Option<(String, Expr)> {
    let one = |e: &Expr| Some((print(e), written(value(e))?));
    // Of a list of parts, the first with a step in it.
    let among = |all: &[Expr]| {
        all.iter().enumerate().find_map(|(i, x)| {
            let (under, new) = step(x, value)?;
            let mut all = all.to_vec();
            if let Some(slot) = all.get_mut(i) {
                *slot = new;
            }
            Some((under, all))
        })
    };
    match e {
        _ if plain(e) => None,
        // A block of cells is read by what is around it.
        Expr::Ref(r) if !r.range().is_single() => None,
        Expr::Ref(_) | Expr::Name(_) | Expr::Struct(_) => match value(e) {
            Value::Array(_) => None,
            v => Some((print(e), written(v)?)),
        },
        Expr::Unary(op, x) => match step(x, value) {
            Some((under, x)) => Some((under, Expr::Unary(*op, Box::new(x)))),
            None => one(e),
        },
        Expr::Paren(x) => match step(x, value) {
            Some((under, x)) => Some((under, if plain(&x) { x } else { Expr::Paren(Box::new(x)) })),
            None => one(e),
        },
        Expr::Binary(op, a, b) => {
            if let Some((under, a)) = step(a, value) {
                return Some((under, Expr::Binary(*op, Box::new(a), b.clone())));
            }
            match step(b, value) {
                Some((under, b)) => Some((under, Expr::Binary(*op, a.clone(), Box::new(b)))),
                None => one(e),
            }
        }
        Expr::Call(name, args) => {
            // Those that read where a cell is, or name what they work with, are done whole; a choice works out the test first and then the one side.
            if matches!(name.as_str(), "LET" | "LAMBDA" | "ROW" | "COLUMN" | "ROWS" | "COLUMNS" | "OFFSET" | "CELL" | "ISREF" | "ISFORMULA" | "FORMULATEXT" | "SHEET" | "AREAS" | "MAP" | "REDUCE" | "SCAN" | "BYROW" | "BYCOL" | "MAKEARRAY" | "SUBTOTAL" | "AGGREGATE") {
                return one(e);
            }
            if name == "IF"
                && let Some(test) = args.first()
            {
                if let Some((under, test)) = step(test, value) {
                    let mut args = args.clone();
                    args[0] = test;
                    return Some((under, Expr::Call(name.clone(), args)));
                }
                return one(e);
            }
            match among(args) {
                Some((under, args)) => Some((under, Expr::Call(name.clone(), args))),
                None => one(e),
            }
        }
        _ => one(e),
    }
}

/// The next step of a formula in a cell: the part worked out, and the formula with it done. None where it is one value.
pub fn next_step(wb: &Workbook, sheet: usize, at: CellRef, formula: &str) -> Option<(String, String)> {
    let e = parse(formula.trim_start_matches('=')).ok()?;
    let (under, new) = step(&e, &|x| gridcraft_calc::recalc::evaluate_expr(wb, sheet, at, x))?;
    let new = print(&new);
    (new != formula.trim_start_matches('=')).then(|| (under, format!("={new}")))
}

/// Why a cell is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    Error(gridcraft_core::CellError),
    /// It reads itself.
    Circular,
    /// Digits kept as words.
    NumberAsText,
    /// Not the formula those on both sides of it have.
    Inconsistent,
    /// The cells it adds up have others next to them.
    Omits,
    /// A formula in a cell that is not locked.
    Unlocked,
}

/// The cells of the workbook that Excel would mark, sheet by sheet, row by row.
pub fn doubts(wb: &Workbook, circular: &[(usize, CellRef)]) -> Vec<(usize, CellRef, Doubt)> {
    let mut out = vec![];
    for (si, sh) in wb.sheets.iter().enumerate() {
        let mut here: Vec<(CellRef, Doubt)> = vec![];
        let form = |c: CellRef, to: CellRef| {
            let e = parse(&sh.cell(c)?.formula.as_ref()?.text).ok()?;
            Some(print(&gridcraft_formula::adjust::shift_relative(e, i64::from(to.row) - i64::from(c.row), i64::from(to.col) - i64::from(c.col))))
        };
        for (c, cell) in sh.cells.iter() {
            if here.len() >= 5_000 {
                break;
            }
            if circular.contains(&(si, c)) {
                here.push((c, Doubt::Circular));
                continue;
            }
            if let Some(e) = cell.value.as_error() {
                here.push((c, Doubt::Error(e)));
                continue;
            }
            let st = wb.styles.get(cell.style);
            let Some(f) = &cell.formula else {
                if let Value::Text(t) = &cell.value
                    && t.len() < 40
                    && gridcraft_core::parse::parse_number_text(t.trim()).is_some()
                {
                    here.push((c, Doubt::NumberAsText));
                }
                continue;
            };
            let next = |dr: i64, dc: i64| {
                let (r, x) = (i64::from(c.row) + dr, i64::from(c.col) + dc);
                (r >= 0 && x >= 0).then(|| CellRef::new(r as u32, x as u32)).and_then(|n| form(n, c))
            };
            let own = form(c, c);
            let sides = [(next(-1, 0), next(1, 0)), (next(0, -1), next(0, 1))];
            if sides.iter().any(|(a, b)| a.is_some() && a == b) && !sides.iter().any(|(a, b)| *a == own || *b == own) {
                here.push((c, Doubt::Inconsistent));
                continue;
            }
            if let Ok(Expr::Call(name, args)) = parse(&f.text)
                && matches!(name.as_str(), "SUM" | "AVERAGE" | "COUNT" | "MAX" | "MIN" | "PRODUCT")
                && let [Expr::Ref(r)] = &args[..]
            {
                let r: RangeRef = r.range();
                let number = |c: CellRef| matches!(sh.value(c), Value::Number(_)) && sh.cell(c).is_some_and(|x| x.formula.is_none());
                let down = r.start.col == r.end.col && r.start.col == c.col && !r.is_full_cols();
                let across = r.start.row == r.end.row && r.start.row == c.row && !r.is_full_rows();
                let beside = |before: bool| match (down, before) {
                    (true, true) => r.start.row.checked_sub(1).map(|x| CellRef::new(x, c.col)),
                    (true, false) => Some(CellRef::new(r.end.row + 1, c.col)),
                    (_, true) => r.start.col.checked_sub(1).map(|x| CellRef::new(c.row, x)),
                    _ => Some(CellRef::new(c.row, r.end.col + 1)),
                };
                if (down || across) && [true, false].into_iter().filter_map(beside).any(|x| x != c && number(x)) {
                    here.push((c, Doubt::Omits));
                    continue;
                }
            }
            if !st.protection.locked {
                here.push((c, Doubt::Unlocked));
            }
        }
        here.sort_by_key(|(c, _)| (c.row, c.col));
        out.extend(here.into_iter().map(|(c, d)| (si, c, d)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    #[test]
    fn a_formula_is_worked_out_a_part_at_a_time() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[2, 3], [4, 5]]})).unwrap();
        let wb = s.doc().unwrap().wb.clone();
        let mut now = "=IF(A1>1,SUM(A1:B2)*(A1+B1),0)".to_string();
        let mut seen = vec![];
        while let Some((under, next)) = next_step(&wb, 0, CellRef::new(5, 5), &now) {
            seen.push(under);
            now = next;
        }
        assert_eq!(now, "=70");
        assert_eq!(seen[..2], ["A1", "2>1"]);
    }

    #[test]
    fn what_excel_would_mark_is_marked() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, "=A1*2", "=1/0"], [2, "=A2*3", "'12"], [3, "=A3*2", null], ["=SUM(A2:A3)", null, null]]})).unwrap();
        let d = s.doc().unwrap();
        let said: Vec<_> = doubts(&d.wb, &[]).into_iter().map(|(_, c, w)| (c.a1(), w)).collect();
        assert_eq!(said, [("C1".to_string(), Doubt::Error(gridcraft_core::CellError::Div0)), ("B2".into(), Doubt::Inconsistent), ("C2".into(), Doubt::NumberAsText), ("A4".into(), Doubt::Omits)]);
    }
}
