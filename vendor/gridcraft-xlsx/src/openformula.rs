//! The formulas of an `.ods` as Excel writes them (ODF 1.3, part 4, OpenFormula): `of:=SUM([.A1:.B3];[$Other.C1])` is `SUM(A1:B3,Other!C1)`. One that says what Excel has no word for is none, and its cell keeps what it came to. (Studio addition.)

use gridcraft_formula::quote_sheet;

/// OpenFormula's names whose function has another in Excel.
const NAMES: [(&str, &str); 21] = [
    ("B", "BINOM.DIST.RANGE"),
    ("CHISQDIST", "CHISQ.DIST"),
    ("CHISQINV", "CHISQ.INV"),
    ("FDIST", "F.DIST"),
    ("FINV", "F.INV"),
    ("FORMULA", "FORMULATEXT"),
    ("JIS", "DBCS"),
    ("SKEWP", "SKEW.P"),
    ("USDOLLAR", "DOLLAR"),
    ("LEGACY.CHIDIST", "CHIDIST"),
    ("LEGACY.CHIINV", "CHIINV"),
    ("LEGACY.CHITEST", "CHITEST"),
    ("LEGACY.FDIST", "FDIST"),
    ("LEGACY.FINV", "FINV"),
    ("LEGACY.FTEST", "FTEST"),
    ("LEGACY.NORMSDIST", "NORMSDIST"),
    ("LEGACY.NORMSINV", "NORMSINV"),
    ("LEGACY.TDIST", "TDIST"),
    ("LEGACY.TINV", "TINV"),
    ("LEGACY.TTEST", "TTEST"),
    ("LEGACY.ZTEST", "ZTEST"),
];

/// The function's name in Excel. What only another program has (`ORG.OPENOFFICE.EASTERSUNDAY`, `MULTIPLE.OPERATIONS`) has none.
fn function(name: &str) -> Option<String> {
    let name = name.to_ascii_uppercase();
    if let Some((_, own)) = NAMES.iter().find(|n| n.0 == name) {
        return Some((*own).into());
    }
    let name = name.strip_prefix("COM.MICROSOFT.").unwrap_or(&name);
    let foreign = ["ORG.", "COM.", "LEGACY."].iter().any(|p| name.starts_with(p)) || matches!(name, "MULTIPLE.OPERATIONS" | "DDE" | "EASTERSUNDAY");
    (!foreign).then(|| name.to_string())
}

/// A sheet's name at the head of `text`, in quotes or bare up to its point, and what is left. None where it names another file.
fn sheet(text: &str) -> Option<(Option<String>, &str)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    if let Some(rest) = text.strip_prefix('\'') {
        let mut name = String::new();
        let mut chars = rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c != '\'' {
                name.push(c);
            } else if chars.peek().is_some_and(|n| n.1 == '\'') {
                chars.next();
                name.push('\'');
            } else {
                return Some((Some(name), rest[i + 1..].strip_prefix('.')?));
            }
        }
        return None;
    }
    let (name, rest) = text.split_once('.')?;
    if name.contains('#') && name != "#REF!" {
        return None;
    }
    Some(((!name.is_empty()).then(|| name.to_string()), rest))
}

/// A cell, a column or a row, as it stands: `$A$1`, `A`, `$3`.
fn place(text: &str) -> Option<(&str, bool, bool)> {
    let rest = text.strip_prefix('$').unwrap_or(text);
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let after = &rest[letters..];
    let digits = after.strip_prefix('$').filter(|_| letters > 0).unwrap_or(after);
    (letters <= 3 && digits.bytes().all(|b| b.is_ascii_digit()) && (letters > 0 || !digits.is_empty()) && (!digits.is_empty() || after.is_empty())).then_some((text, letters > 0, !digits.is_empty()))
}

/// What stands in square brackets, and in the address of a named range: `.A1`, `$Sheet.A1:.B2`. `named` says what a sheet is called here.
pub fn reference(text: &str, named: &dyn Fn(&str) -> String) -> Option<String> {
    if text == "#REF!" {
        return Some("#REF!".into());
    }
    let one = |text: &str| -> Option<(Option<String>, String)> {
        let (of, at) = sheet(text)?;
        if at == "#REF!" || of.as_deref() == Some("#REF!") {
            return Some((None, "#REF!".into()));
        }
        let (at, ..) = place(at)?;
        Some((of, at.to_string()))
    };
    // The colon of a range is outside the quotes.
    let mut quoted = false;
    let cut = text.char_indices().find(|(_, c)| { quoted ^= *c == '\''; *c == ':' && !quoted }).map(|c| c.0);
    let Some(cut) = cut else {
        let (of, at) = one(text)?;
        // A column or a row alone is no cell.
        let (_, col, row) = place(&at).unwrap_or(("", true, true));
        return (col && row).then(|| of.map_or(at.clone(), |s| format!("{}!{at}", quote_sheet(&named(&s)))));
    };
    let ((of, a), (to, z)) = (one(&text[..cut])?, one(&text[cut + 1..])?);
    if a == "#REF!" || z == "#REF!" {
        return Some("#REF!".into());
    }
    let ((_, col, row), (_, col2, row2)) = (place(&a)?, place(&z)?);
    if (col, row) != (col2, row2) {
        return None;
    }
    let plain = |s: &str| s.replace('$', "").to_ascii_uppercase();
    let (pa, pz) = (plain(&a), plain(&z));
    let split = |s: &str| { let n = s.bytes().take_while(u8::is_ascii_alphabetic).count(); (s[..n].to_string(), s[n..].to_string()) };
    let ((ca, ra), (cz, rz)) = (split(&pa), split(&pz));
    let fixed = |s: &str, by: &str| if s.contains(&format!("${by}")) { format!("${by}") } else { by.to_string() };
    // From the first row to the last it is whole columns, and the other way round.
    let range = if ra == "1" && rz == "1048576" {
        format!("{}:{}", fixed(&a, &ca), fixed(&z, &cz))
    } else if ca == "A" && matches!(cz.as_str(), "XFD" | "AMJ") && !ra.is_empty() {
        format!("{}:{}", fixed(&a, &ra), fixed(&z, &rz))
    } else {
        format!("{a}:{z}")
    };
    Some(match (of, to) {
        (None, _) => range,
        (Some(s), Some(t)) if s != t => {
            let (s, t) = (named(&s), named(&t));
            let bare = |s: &str| quote_sheet(s) == s;
            if bare(&s) && bare(&t) { format!("{s}:{t}!{range}") } else { format!("'{}:{}'!{range}", s.replace('\'', "''"), t.replace('\'', "''")) }
        }
        (Some(s), _) => format!("{}!{range}", quote_sheet(&named(&s))),
    })
}

/// A formula as Excel writes it, without its equals sign.
pub fn read(text: &str, named: &dyn Fn(&str) -> String) -> Option<String> {
    let body = match text.split_once(":=") {
        Some(("of" | "oooc", rest)) => rest,
        // Excel's own words, as its files have them.
        Some(("msoxl", rest)) => return Some(rest.trim_start_matches('=').to_string()),
        // Of another writer's own kind.
        Some((kind, _)) if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => return None,
        _ => text.strip_prefix('=')?,
    };
    // Two of them ask for it to be worked out whenever the file is opened.
    let body = body.strip_prefix('=').unwrap_or(body);
    let mut out = String::with_capacity(body.len());
    // Where the argument being read begins, and whether it is of several areas; and whether an array of values is open.
    let mut open: Vec<(usize, bool)> = vec![(0, false)];
    let mut braces = false;
    let close = |out: &mut String, (from, several): (usize, bool)| {
        if several {
            out.insert(from, '(');
            out.push(')');
        }
    };
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        let mut take = c.len_utf8();
        match c {
            '"' => {
                // Up to the quote that is not one of two.
                let mut end = 1;
                loop {
                    end += rest[end..].find('"')? + 1;
                    if !rest[end..].starts_with('"') {
                        break;
                    }
                    end += 1;
                }
                out.push_str(&rest[..end]);
                take = end;
            }
            '[' => {
                let mut quoted = false;
                let end = rest.char_indices().find(|(_, c)| { quoted ^= *c == '\''; *c == ']' && !quoted })?.0;
                out.push_str(&reference(&rest[1..end], named)?);
                take = end + 1;
            }
            '(' => {
                out.push('(');
                open.push((out.len(), false));
            }
            ')' => {
                if open.len() < 2 {
                    return None;
                }
                close(&mut out, open.pop()?);
                out.push(')');
            }
            '{' => (braces, _) = (true, out.push('{')),
            '}' => (braces, _) = (false, out.push('}')),
            ';' if braces => out.push(','),
            '|' if braces => out.push(';'),
            ';' => {
                close(&mut out, open.pop()?);
                out.push(',');
                open.push((out.len(), false));
            }
            '~' => {
                open.last_mut()?.1 = true;
                out.push(',');
            }
            '!' => {
                // Two of them take the cell where a name's row and column cross, which Excel has no more.
                if rest[1..].starts_with('!') {
                    return None;
                }
                out.push(' ');
            }
            '#' => {
                let end = rest.char_indices().skip(1).find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '/' | '!' | '?' | '_'))).map_or(rest.len(), |c| c.0);
                out.push_str(gridcraft_core::CellError::ALL.iter().find(|e| e.as_str() == &rest[..end])?.as_str());
                take = end;
            }
            '0'..='9' | '.' => {
                // The figures and an exponent, whose letter is no name.
                let mut end = rest.bytes().take_while(|b| b.is_ascii_digit() || *b == b'.').count();
                if rest[end..].starts_with(['e', 'E']) {
                    let sign = usize::from(rest[end + 1..].starts_with(['+', '-']));
                    let more = rest[end + 1 + sign..].bytes().take_while(u8::is_ascii_digit).count();
                    end += if more > 0 { 1 + sign + more } else { 0 };
                }
                out.push_str(&rest[..end]);
                take = end;
            }
            // A label, which takes the row or the column under it.
            '\'' | '$' => return None,
            c if c.is_alphabetic() || c == '_' => {
                let end = rest.char_indices().find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '.'))).map_or(rest.len(), |c| c.0);
                let called = rest[end..].trim_start().starts_with('(');
                match called {
                    true => out.push_str(&function(&rest[..end])?),
                    false => out.push_str(&rest[..end]),
                }
                take = end;
            }
            ' ' | '\t' | '\r' | '\n' => {}
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '<' | '>' | '%' => out.push(c),
            _ => return None,
        }
        rest = &rest[take..];
    }
    if open.len() != 1 || braces {
        return None;
    }
    close(&mut out, open.pop()?);
    Some(out).filter(|f| !f.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_read_as_excel_writes_it() {
        let named = |s: &str| if s == "Was" { "Is now".to_string() } else { s.to_string() };
        for (from, to) in [
            ("of:=SUM([.A1:.B3];[$Other.C1])", "SUM(A1:B3,Other!C1)"),
            ("of:=[.$G3]/[.G$9]", "$G3/G$9"),
            ("of:=IF([.G3]>10000;\"over; [.A1]\";\"o\"\"k\")", "IF(G3>10000,\"over; [.A1]\",\"o\"\"k\")"),
            ("of:=VLOOKUP(\"JPY\";[$Rates.$A$2:.$B$6];2;0)", "VLOOKUP(\"JPY\",Rates!$A$2:$B$6,2,0)"),
            ("of:=['It''s: a.b'.A1]+[$Was.A1:$Was.A2]", "'It''s: a.b'!A1+'Is now'!A1:A2"),
            ("of:=SUM([$One.A1:$Two.B2])", "SUM(One:Two!A1:B2)"),
            ("of:=SUM([.A1:.$A$1048576])+SUM([.$A$2:.$XFD$3])+COUNT([.B:.C];[.4:.5])", "SUM(A:$A)+SUM($2:$3)+COUNT(B:C,4:5)"),
            ("of:=SUMPRODUCT({1;2|3;4.5E-2};[.A1:.B2])", "SUMPRODUCT({1,2;3,4.5E-2},A1:B2)"),
            ("of:=SUM([.A1:.A2]~[.C1];3)", "SUM((A1:A2,C1),3)"),
            ("of:=SUM([.A1:.B2]![.B1:.C2])", "SUM(A1:B2 B1:C2)"),
            ("of:==COM.MICROSOFT.XLOOKUP([.A1];[.B1:.B3];[.C1:.C3])", "XLOOKUP(A1,B1:B3,C1:C3)"),
            ("of:=LEGACY.NORMSDIST(1)+CHISQDIST(1;2;TRUE())", "NORMSDIST(1)+CHISQ.DIST(1,2,TRUE())"),
            ("oooc:=[.G7]*VAT*10%", "G7*VAT*10%"),
            ("=[.A1]&#N/A", "A1&#N/A"),
            ("of:=[.#REF!]+[#REF!.A1]", "#REF!+#REF!"),
            ("msoxl:=SUM(A1,B1)", "SUM(A1,B1)"),
        ] {
            assert_eq!(read(from, &named).as_deref(), Some(to), "{from}");
            assert!(gridcraft_formula::parse(to).is_ok(), "{to}");
        }
        for none in ["of:=ORG.OPENOFFICE.EASTERSUNDAY(2026)", "of:=['file:///tmp/a.ods'#$Sheet1.A1]", "of:='Sales'!!'May'", "of:=MULTIPLE.OPERATIONS([.A1];[.A2];[.A3])", "of:=SUM([.A1]", "gnm:=1", "of:=\"open", "of:=Err:502", "of:="] {
            assert_eq!(read(none, &named), None, "{none}");
        }
    }
}
