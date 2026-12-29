//! A line of the text that is several where it is drawn: a `<br>` in a table's
//! cell, or among a paragraph's words. What a key or a press does by the line
//! it does by the one a person sees, so all of it asks here.
//!
//! ⌘⌫ at the end of a cell's second line took the first one too (December 29,
//! 2026): only the drawing knew of the break.

use std::ops::Range;

/// The breaks of a line that are drawn as a line's end, each by its bytes, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breaks(pub Vec<Range<usize>>);

impl Breaks {
    /// The drawn line at `col`, of those `within` a cell or a whole line.
    pub fn row(&self, within: Range<usize>, col: usize) -> Range<usize> {
        let held = self.0.iter().filter(|b| within.start <= b.start && b.end <= within.end);
        held.fold(within.clone(), |row, b| if b.end <= col { b.end..row.end } else { row.start..row.end.min(b.start) })
    }

    /// The break that ends where `col` begins a drawn line.
    pub fn before(&self, col: usize) -> Option<Range<usize>> {
        self.0.iter().find(|b| b.end == col).cloned()
    }

    /// The break at the end of the drawn line that `col` ends.
    pub fn after(&self, col: usize) -> Option<Range<usize>> {
        self.0.iter().find(|b| b.start == col).cloned()
    }

    /// Whether `col` is where a break begins or among its letters, which nothing stands in.
    pub fn at(&self, col: usize) -> bool {
        self.0.iter().any(|b| b.start <= col && col < b.end)
    }

    /// What is seen of `from..to`, a line's end for each break: `seen` says a part with none.
    pub fn read(&self, from: usize, to: usize, seen: impl Fn(usize, usize) -> String) -> String {
        let (mut out, mut at) = (String::new(), from);
        for b in self.0.iter().filter(|b| from <= b.start && b.end <= to) {
            out.push_str(&seen(at, b.start));
            out.push('\n');
            at = b.end;
        }
        out.push_str(&seen(at, to));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cells_lines_are_lines() {
        let text = "| a | 1. GEICO<br>2. MINI Plus<br>3. FedEx | z |";
        let at = |w: &str| text.find(w).unwrap();
        let end = |w: &str| at(w) + w.len();
        let breaks = Breaks(text.match_indices("<br>").map(|(i, b)| i..i + b.len()).collect());
        let cell = at("1.")..end("FedEx");
        let row = |col: usize| &text[breaks.row(cell.clone(), col)];
        // At its end, its beginning and in it, the line is the second alone.
        for col in [end("Plus"), at("2."), at("MINI")] {
            assert_eq!(row(col), "2. MINI Plus");
        }
        assert_eq!((row(at("1.")), row(end("GEICO")), row(end("FedEx"))), ("1. GEICO", "1. GEICO", "3. FedEx"));
        assert_eq!(breaks.before(at("2.")).map(|b| b.start), Some(end("GEICO")));
        assert_eq!(breaks.after(end("Plus")).map(|b| b.end), Some(at("3.")));
        assert!(breaks.before(at("MINI")).is_none() && breaks.after(end("FedEx")).is_none());
        // Another cell's breaks are not this one's.
        assert_eq!(&text[breaks.row(at("a")..end("a "), at("a"))], "a ");
        assert_eq!(breaks.read(at("1."), end("FedEx"), |a, b| text[a..b].into()), "1. GEICO\n2. MINI Plus\n3. FedEx");
    }

    #[test]
    fn empty_lines_are_lines_too() {
        let breaks = Breaks(vec![0..4, 4..8]);
        assert_eq!((breaks.row(0..10, 0), breaks.row(0..10, 4), breaks.row(0..10, 8)), (0..0, 4..4, 8..10));
    }
}
