//! What a form control says: the cell it is linked to has it, and the control itself where there is none. (Studio addition.)

use gridcraft_core::{RangeRef, Value};
use gridcraft_formula::Expr;
use gridcraft_formula::ast::SheetSel;

use crate::{Control, ControlKind, Sheet, Workbook};

impl Workbook {
    /// The cells a reference or a name is of, as `sheet` reads it.
    pub fn area_of(&self, sheet: usize, text: &str) -> Option<(usize, RangeRef)> {
        let mut text = text.trim().trim_start_matches('=').to_string();
        for _ in 0..8 {
            match gridcraft_formula::parse(&text).ok()? {
                Expr::Ref(r) => {
                    let at = match &r.sheet {
                        SheetSel::Current => sheet,
                        SheetSel::Named(n) => self.sheet_index(n)?,
                        SheetSel::Span(..) => return None,
                    };
                    return Some((at, r.range()));
                }
                _ => {
                    let named = |scope: Option<usize>| self.names.iter().find(|n| n.scope == scope && n.name.eq_ignore_ascii_case(&text));
                    text = named(Some(sheet)).or_else(|| named(None))?.formula.trim_start_matches('=').to_string();
                }
            }
        }
        None
    }

    /// The value of the cell a control is linked to.
    pub fn control_cell(&self, sheet: usize, link: &str) -> Option<Value> {
        let (at, r) = self.area_of(sheet, link)?;
        Some(self.sheet(at)?.value(r.start))
    }

    /// What a control says now: a box ticked (1) or neither (2), an option chosen (1), how far a bar is, the row of a list.
    pub fn control_says(&self, sheet: usize, c: &Control) -> i64 {
        let Some(s) = self.sheet(sheet) else { return c.value };
        let choice = if c.kind == ControlKind::Option { s.options_with(c.id) } else { vec![] };
        let link = c.link.as_deref().or_else(|| choice.iter().filter_map(|id| s.controls.iter().find(|x| x.id == *id)?.link.as_deref()).next());
        let Some(value) = link.and_then(|l| self.control_cell(sheet, l)) else { return c.value };
        let number = match &value {
            Value::Number(n) => Some(*n),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Empty => Some(0.),
            _ => None,
        };
        match (c.kind, number) {
            // Words in the cell say nothing of it: it stays as it was.
            (ControlKind::Check, None) => if matches!(value, Value::Error(_)) { 2 } else { c.value },
            (ControlKind::Check, Some(n)) => i64::from(n != 0.),
            (ControlKind::Option, n) => i64::from(n.is_some_and(|n| choice.iter().position(|id| *id == c.id) == Some((n as usize).wrapping_sub(1)))),
            (ControlKind::Spin | ControlKind::Scroll, Some(n)) => (n as i64).clamp(c.min, c.max.max(c.min)),
            // Past the last row it is the last, as in Excel.
            (ControlKind::List | ControlKind::Drop, Some(n)) => (n as i64).max(0).min(c.source.as_deref().and_then(|s| self.area_of(sheet, s)).map_or(i64::MAX, |(_, r)| i64::from(r.end.row - r.start.row) + 1)),
            _ => c.value,
        }
    }
}

impl Sheet {
    /// The options that are one choice with this one, in the order they were made: those in one group box, or in none.
    pub fn options_with(&self, id: u32) -> Vec<u32> {
        let frame = |c: &Control| {
            let (x, y) = (self.col_left(c.anchor.cell.col) + f64::from(c.anchor.dx), self.row_top(c.anchor.cell.row) + f64::from(c.anchor.dy));
            (x, y, x + f64::from(c.anchor.width), y + f64::from(c.anchor.height))
        };
        let boxes: Vec<_> = self.controls.iter().filter(|c| c.kind == ControlKind::Group).map(|c| (c.id, frame(c))).collect();
        let home = |c: &Control| {
            let (x, y, ..) = frame(c);
            boxes.iter().find(|(_, b)| x >= b.0 - 1. && y >= b.1 - 1. && x < b.2 && y < b.3).map(|b| b.0)
        };
        let Some(of) = self.controls.iter().find(|c| c.id == id).map(home) else { return vec![] };
        let mut all: Vec<u32> = self.controls.iter().filter(|c| c.kind == ControlKind::Option && home(c) == of).map(|c| c.id).collect();
        all.sort_unstable();
        all
    }
}
