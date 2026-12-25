//! The cells a formula names: where each stands in its words, for the frames round them while it is written, and the `$` that hold one in place.

use std::ops::Range;

use gridcraft_core::RangeRef;

use super::{Rg, ALL};

/// The cells named in a formula, with the sheet each is on where it says one. Words in quotes, functions and other names are passed over.
pub(super) fn named(text: &str) -> Vec<(Range<usize>, Option<String>, Rg)> {
    let mut out = Vec::new();
    if !text.starts_with('=') {
        return out;
    }
    let bytes = text.as_bytes();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '$');
    let word = |from: usize| from + text[from..].find(|c| !part(c)).unwrap_or(text.len() - from);
    let quoted = |from: usize, q: u8| {
        let mut at = from + 1;
        while at < bytes.len() {
            if bytes[at] == q {
                if bytes.get(at + 1) != Some(&q) {
                    return at + 1;
                }
                at += 1;
            }
            at += 1;
        }
        bytes.len()
    };
    let (mut at, mut sheet) = (1, None::<String>);
    while at < bytes.len() {
        let c = text[at..].chars().next().unwrap_or(' ');
        if c == '"' {
            at = quoted(at, b'"');
        } else if c == '\'' {
            let end = quoted(at, b'\'');
            if bytes.get(end) == Some(&b'!') {
                sheet = Some(text[at + 1..end - 1].replace("''", "'"));
                at = end + 1;
                continue;
            }
            at = end;
        } else if part(c) {
            let mut end = word(at);
            if bytes.get(end) == Some(&b'!') {
                sheet = Some(text[at..end].to_string());
                at = end + 1;
                continue;
            }
            // Two with a colon between are a block, or whole rows or columns.
            let both = (bytes.get(end) == Some(&b':')).then(|| word(end + 1)).filter(|z| *z > end + 1);
            let mut found = None;
            if let Some(far) = both {
                found = RangeRef::parse(&text[at..far]).map(|r| (far, r));
            }
            let found = found.or_else(|| RangeRef::parse(&text[at..end]).map(|r| (end, r)));
            if let Some((far, r)) = found.filter(|(far, _)| bytes.get(*far) != Some(&b'(')) {
                end = far;
                out.push((at..far, sheet.take(), Rg { r0: r.start.row, c0: r.start.col, r1: if r.is_full_cols() { ALL } else { r.end.row }, c1: if r.is_full_rows() { ALL } else { r.end.col } }));
            }
            at = end;
        } else {
            at += c.len_utf8();
        }
        sheet = None;
    }
    out
}

/// A sheet's name as a formula has it before a cell: in quotes where it could be read as anything else.
pub(super) fn sheet(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit()) && RangeRef::parse(name).is_none() && !matches!(name.to_ascii_uppercase().as_str(), "TRUE" | "FALSE" | "R" | "C" | "RC");
    if plain { format!("{name}!") } else { format!("'{}'!", name.replace('\'', "''")) }
}

/// The cells named where the caret is, held in place one way more: A1, $A$1, A$1, $A1 and round again. What is written after it, and where the name stands in it.
pub(super) fn held(text: &str, caret: usize) -> Option<(String, Range<usize>)> {
    let (span, ..) = named(text).into_iter().find(|(s, ..)| s.start <= caret && caret <= s.end)?;
    let turn = |cell: &str| {
        let bare = cell.replace('$', "");
        let cut = bare.find(|c: char| c.is_ascii_digit()).unwrap_or(bare.len());
        let (col, row) = bare.split_at(cut);
        let was = (cell.starts_with('$') && !col.is_empty(), !row.is_empty() && cell.trim_start_matches('$').contains('$') || col.is_empty() && cell.starts_with('$'));
        let (c, r) = match was {
            _ if row.is_empty() => (!was.0, false),
            _ if col.is_empty() => (false, !was.1),
            (false, false) => (true, true),
            (true, true) => (false, true),
            (false, true) => (true, false),
            (true, false) => (false, false),
        };
        format!("{}{col}{}{row}", if c { "$" } else { "" }, if r { "$" } else { "" })
    };
    // A block's two ends go together, by the first.
    let words = &text[span.clone()];
    let now = match words.split_once(':') {
        Some((a, b)) => {
            let first = turn(a);
            let mut last = turn(b);
            for _ in 0..4 {
                if dollars(&last) == dollars(&first) {
                    break;
                }
                last = turn(&last);
            }
            format!("{first}:{last}")
        }
        None => turn(words),
    };
    let end = span.start + now.len();
    Some((format!("{}{now}{}", &text[..span.start], &text[span.end..]), span.start..end))
}

fn dollars(cell: &str) -> (bool, bool) {
    (cell.starts_with('$'), cell.get(1..).is_some_and(|c| c.contains('$')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(text: &str) -> Vec<String> {
        named(text).into_iter().map(|(s, sheet, _)| format!("{}{}", sheet.map(|s| format!("[{s}]")).unwrap_or_default(), &text[s])).collect()
    }

    #[test]
    fn the_cells_of_a_formula_are_found() {
        assert_eq!(says("=SUM(B3:B5, $C$7)+a1*2"), ["B3:B5", "$C$7", "a1"]);
        assert_eq!(says("=\"A1\"&B2&LOG10(4)&Rate"), ["B2"]);
        assert_eq!(says("='My ''own'' sheet'!A1+Notes!B2:B3+C4"), ["[My 'own' sheet]A1", "[Notes]B2:B3", "C4"]);
        assert_eq!(says("=SUM(B:B)+SUM(2:3)+中文+D4"), ["B:B", "2:3", "D4"]);
        assert!(says("A1+B2").is_empty() && says("=").is_empty() && says("=\"open").is_empty() && says("=A1:").len() == 1);
        assert_eq!(named("=B:B")[0].2, Rg { r0: 0, r1: ALL, c0: 1, c1: 1 });
    }

    #[test]
    fn a_sheet_is_named_before_its_cells() {
        assert_eq!((sheet("Notes"), sheet("My notes"), sheet("Q1"), sheet("Bob's"), sheet("2026"), sheet("売上")), ("Notes!".into(), "'My notes'!".into(), "'Q1'!".into(), "'Bob''s'!".into(), "'2026'!".into(), "売上!".into()));
        assert_eq!(named(&format!("={}B2", sheet("Bob's Q1")))[0].1.as_deref(), Some("Bob's Q1"));
    }

    #[test]
    fn a_name_is_held_four_ways_round() {
        let mut text = "=A1*2".to_string();
        let mut seen = Vec::new();
        for _ in 0..4 {
            text = held(&text, 2).unwrap().0;
            seen.push(text.clone());
        }
        assert_eq!(seen, ["=$A$1*2", "=A$1*2", "=$A1*2", "=A1*2"]);
        assert_eq!(held("=SUM(B3:C5)", 10).unwrap(), ("=SUM($B$3:$C$5)".into(), 5..14));
        assert_eq!(held("=SUM(B:C)", 6).unwrap().0, "=SUM($B:$C)");
        assert!(held("=1+2", 2).is_none() && held("A1", 1).is_none());
    }
}
