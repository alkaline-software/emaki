//! What comes next in the cell being written in, in its words or its formula, in the cell and in the bar over the grid: the field is one, and has the toolkit's inline completion (`crate::suggest::Field`). What is sent of a sheet is a few rows and columns round the cell, as text.

use std::path::PathBuf;

use gpui::{App, Context, Keystroke, Window};
use gridcraft_core::CellRef;
use gridcraft_engine::display;

use super::*;
use crate::suggest::Near;

/// The rows over the cell and under it, and the columns before it and after it, that are sent, and how much of a cell.
const ROWS: (u32, u32) = (6, 2);
const COLS: (u32, u32) = (8, 3);
const WORDS: usize = 48;

/// The names of columns, `A` for the first.
fn col(c: u32) -> String {
    CellRef::new(0, c).a1().trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
}

/// The rows round a cell, each cell by a tab, with the columns' letters over them and the rows' numbers before: `says` has what a cell shows, and its formula where it has one.
fn round((r, c): (u32, u32), used: (u32, u32), says: &dyn Fn(u32, u32) -> String) -> String {
    let (c0, c1) = (c.saturating_sub(COLS.0), (c + COLS.1).min(used.1.max(c + 1) - 1));
    let row = |r: u32| (c0..=c1).map(|c| says(r, c)).collect::<Vec<_>>();
    // The names over the columns: the first row with more than a title in it.
    let head = (0..r.min(12)).find(|r| row(*r).iter().filter(|w| !w.is_empty()).count() > 1);
    let from = r.saturating_sub(ROWS.0);
    let rows = head.filter(|h| *h < from).into_iter().chain(from..=(r + ROWS.1).min(used.0.max(r + 1) - 1));
    let mut out = format!("\t{}\n", (c0..=c1).map(col).collect::<Vec<_>>().join("\t"));
    for i in rows {
        let mut words = row(i);
        if i == r {
            words[(c - c0) as usize].clear();
        }
        if words.iter().any(|w| !w.is_empty()) || i == r {
            out.push_str(&format!("{}\t{}\n", i + 1, words.join("\t").trim_end()));
        }
    }
    out
}

/// The cells with figures in them that end at the one over a cell, and those that end at the one before it: what a sum there is of.
fn figures((r, c): (u32, u32), number: &dyn Fn(u32, u32) -> bool) -> String {
    const FAR: u32 = 5000;
    let up = (0..r).rev().take(FAR as usize).take_while(|y| number(*y, c)).last();
    let left = (0..c).rev().take_while(|x| number(r, *x)).last();
    let name = |r: u32, c: u32| CellRef::new(r, c).a1();
    let mut out = String::new();
    if let Some(from) = up {
        out.push_str(&format!("Figures over it: {}:{}\n", name(from, c), name(r - 1, c)));
    }
    if let Some(from) = left {
        out.push_str(&format!("Figures before it: {}:{}\n", name(r, from), name(r, c - 1)));
    }
    out
}

fn short(words: &str) -> String {
    let words = words.replace(['\n', '\t', '\r'], " ");
    if words.chars().count() > WORDS { words.chars().take(WORDS).chain(['…']).collect() } else { words }
}

impl SheetPane {
    /// The sheet round a cell, by its name.
    fn round_here(&self, on: usize, at: (u32, u32)) -> Option<String> {
        Some(match &self.data {
            Data::Text(d) => round(at, (d.rows(), d.table.cols() as u32), &|r, c| short(&self.data.says(r, c))),
            Data::Book(b) => {
                let wb = b.wb();
                let s = wb.sheet(on)?;
                let used = s.used_range().map_or((0, 0), |u| (u.end.row + 1, u.end.col + 1));
                let says = |r: u32, c: u32| {
                    let cell = CellRef::new(r, c);
                    let shown = short(&display::cell_text(wb, s, cell));
                    let held = if display::formula_hidden(wb, s, cell) { String::new() } else { display::edit_text(wb, s, cell) };
                    if held.starts_with('=') { format!("{shown} ({})", short(&held)) } else { shown }
                };
                let number = |r: u32, c: u32| matches!(s.value_ref(CellRef::new(r, c)), Some(gridcraft_core::Value::Number(_)));
                format!("Sheet: {}\n{}{}", s.name, round(at, used, &says), figures(at, &number))
            }
        })
    }

    pub(super) fn near_cell(&self, text: &str, at: usize, _: &App) -> Option<(PathBuf, Near)> {
        // Words that are painted (`paint/writing.rs`) have no gray ones among them.
        let e = self.edit.as_ref().filter(|_| self.menus.open.is_none() && self.pop.is_none() && self.lettered.is_none())?;
        let formula = text.starts_with('=') && self.data.book().is_some();
        // A figure is the person's own to know.
        if !formula && !text.chars().any(char::is_alphabetic) {
            return None;
        }
        let cell = CellRef::new(e.at.0, e.at.1).a1();
        let before = format!("{}\nCell {cell}:\n{}", self.round_here(e.on, e.at)?, &text[..at]);
        let lang = if formula { "formula in an Excel sheet" } else { "cell of a table" };
        Some((self.path.clone(), Near { lang: Some(lang), bytes: text.len(), before, after: text[at..].to_string() }))
    }

    pub(super) fn near_comment(&self, text: &str, at: usize, _: &App) -> Option<(PathBuf, Near)> {
        let (r, c) = self.sel.active;
        let before = format!("{}\nComment on cell {}:\n{}", self.round_here(self.data.key().2, (r, c))?, CellRef::new(r, c).a1(), &text[..at]);
        Some((self.path.clone(), Near { lang: Some("comment on an Excel sheet"), bytes: text.len(), before, after: text[at..].to_string() }))
    }

    /// Nothing of this file is asked about: it opened with a password.
    pub(crate) fn asks_nobody(&mut self, cx: &mut Context<Self>) {
        self.shut = true;
        self.field.update(cx, |s, _| s.set_suggester(None));
    }

    /// The keys that are the gray words' own while they are in sight: ⇥ takes them, ⌘→ the next one, Escape puts them away. Return is a cell's Return.
    pub(super) fn key_gray(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        let word = if cfg!(any(target_os = "macos", target_os = "ios")) { m.platform && !m.alt } else { m.control && !m.alt };
        self.field.update(cx, |s, cx| {
            if s.suggestion().is_none() {
                return false;
            }
            match k.key.as_str() {
                "tab" if !m.modified() => s.take_suggestion(true, window, cx),
                "right" if word && !m.shift => s.take_suggestion(false, window, cx),
                "escape" => s.drop_suggestion(cx),
                _ => false,
            }
        })
    }

    /// The words of the field as wide as they are seen, the gray ones in them.
    pub(super) fn written_seen(&self, cx: &App) -> String {
        let field = self.field.read(cx);
        let mut words = field.value().to_string();
        if let Some(gray) = field.suggestion() {
            let at = field.selected_range().end.min(words.len());
            words.insert_str(at, &gray.to_string());
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::{figures, round};

    #[test]
    fn a_sum_is_told_what_it_may_be_of() {
        let number = |r: u32, c: u32| (3..9).contains(&r) && c > 0 && c < 4;
        assert_eq!(figures((9, 2), &number), "Figures over it: C4:C9\n");
        assert_eq!(figures((5, 4), &number), "Figures before it: B6:D6\n");
        assert_eq!(figures((20, 2), &number), "");
    }

    #[test]
    fn a_cell_is_told_with_its_names_and_the_rows_round_it() {
        let says = |r: u32, c: u32| match (r, c) {
            (0, c) => if c == 0 { "Budget".to_string() } else { String::new() },
            (1, c @ 0..=2) => ["Month", "Sales", "Cost"][c as usize].to_string(),
            (r, 0) if r < 30 => format!("m{r}"),
            (r, c) if r < 30 && c < 3 => format!("{}", r * c),
            _ => String::new(),
        };
        let told = round((20, 1), (30, 3), &says);
        assert_eq!(told.lines().next(), Some("\tA\tB\tC"));
        assert_eq!(told.lines().nth(1), Some("2\tMonth\tSales\tCost"));
        assert_eq!(told.lines().nth(2), Some("15\tm14\t14\t28"));
        // The cell itself is what is being written.
        assert!(told.contains("\n21\tm20\t\t40\n"), "{told}");
        assert!(told.ends_with("23\tm22\t22\t44\n") && told.len() < 200, "{told}");
        // Past all there is.
        assert_eq!(round((40, 1), (30, 3), &says).lines().last(), Some("41\t"));
    }
}
