//! What-if tables and scenarios of a sheet. (Studio addition.)

use gridcraft_core::{CellRef, RangeRef};
use serde::{Deserialize, Serialize};

/// Cells worked out from the formulas at their edges, with each edge's value put into one cell or two: Excel's `{=TABLE(row,column)}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataTable {
    /// The cells worked out, without the row and the column at their edges.
    pub body: RangeRef,
    /// The cell the values of the row above go into, and the one those of the column before go into.
    pub row_input: Option<CellRef>,
    pub col_input: Option<CellRef>,
}

impl DataTable {
    /// As it reads in the formula bar.
    pub fn formula(&self) -> String {
        let cell = |c: Option<CellRef>| c.map(|c| c.a1()).unwrap_or_default();
        format!("{{=TABLE({},{})}}", cell(self.row_input), cell(self.col_input))
    }
}

/// Values some cells can be given together, by a name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    /// Each cell with what is put into it, as it is typed.
    pub cells: Vec<(CellRef, String)>,
    pub comment: String,
    pub user: String,
    /// It cannot be changed, or is not listed, while the sheet is protected.
    pub locked: bool,
    pub hidden: bool,
}
