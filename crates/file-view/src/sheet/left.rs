//! Where a table was left: the sheet, the cell in hand and the first cell in
//! view (`crate::left`).

use super::*;
use crate::left::{Left, Leaves};

impl Leaves for SheetPane {
    fn left(&mut self) -> &mut Left {
        &mut self.left
    }

    fn left_path(&self) -> &Path {
        &self.path
    }

    fn standing(&self, _: &App) -> Option<serde_json::Value> {
        let geo = self.geo();
        let first = |col: bool| geo.line_at(col, self.place_under(&geo, col, self.span(&geo, col).0 + 1.).0);
        let top = (first(false), first(true));
        Some(serde_json::json!({"sheet": self.data.book().map(|b| b.ix()), "cell": self.sel.active, "top": top, "language": self.tongue}))
    }

    fn go_back(&mut self, at: &serde_json::Value, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.frame.get().size.height <= px(0.) {
            return false;
        }
        let pair = |v: &serde_json::Value| serde_json::from_value::<(u32, u32)>(v.clone()).ok();
        let (Some(cell), Some(top)) = (pair(&at["cell"]), pair(&at["top"])) else { return true };
        if let Some(ix) = at["sheet"].as_u64() {
            self.show_sheet(ix as usize, window, cx);
        }
        // A sheet grown by scrolling past its cells is grown again.
        let n = self.geo().n;
        if let Some(b) = self.data.book_mut() {
            let short = |to: u32, n: u32| if to >= n { to - n + 40 } else { 0 };
            let more = (short(cell.0.max(top.0).min(gridcraft_core::MAX_ROWS - 1), n.0), short(cell.1.max(top.1).min(gridcraft_core::MAX_COLS - 1), n.1));
            if more != (0, 0) {
                b.grown = (b.grown.0 + more.0, b.grown.1 + more.1);
                b.turn += 1;
            }
        }
        self.sel = Sel::at(cell.0, cell.1);
        self.keep_inside();
        let geo = self.geo();
        let at = self.at.get();
        let place = |col: bool, line: u32, at: f64| geo.line(col, line) - self.span(&geo, col).0 + at - self.off_of(&geo, col, line);
        self.scroll_to(place(true, top.1, at.0), place(false, top.0, at.1));
        self.follow();
        cx.notify();
        true
    }
}
