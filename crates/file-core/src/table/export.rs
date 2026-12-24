//! Cells written as something else: for another file, or to be pasted.

use super::query::{number, Cells};
use crate::files::cell_written;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum As {
    Csv,
    Tsv,
    Markdown,
    Html,
    Json,
    Latex,
}

impl As {
    pub const ALL: [As; 6] = [As::Csv, As::Tsv, As::Markdown, As::Html, As::Json, As::Latex];

    pub fn name(self) -> &'static str {
        match self {
            As::Csv => "CSV",
            As::Tsv => "TSV",
            As::Markdown => "Markdown",
            As::Html => "HTML",
            As::Json => "JSON",
            As::Latex => "LaTeX",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            As::Csv => "csv",
            As::Tsv => "tsv",
            As::Markdown => "md",
            As::Html => "html",
            As::Json => "json",
            As::Latex => "tex",
        }
    }
}

pub fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The cells of `rows` and `cols`. With `head` the first of the rows is the
/// columns' names.
pub fn write(cells: &dyn Cells, rows: &[u32], cols: &[usize], head: bool, how: As) -> String {
    let mut out = String::new();
    let row = |r: u32| cols.iter().map(move |c| cells.cell(r as usize, *c));
    // A column of numbers stands to the right.
    let numbers: Vec<bool> = cols
        .iter()
        .map(|c| {
            let body = rows.iter().skip(head as usize).take(500).map(|r| cells.cell(*r as usize, *c)).filter(|v| !v.trim().is_empty()).map(|v| number(&v).is_some()).collect::<Vec<_>>();
            !body.is_empty() && body.iter().all(|n| *n)
        })
        .collect();
    match how {
        As::Csv | As::Tsv => {
            let sep = if how == As::Csv { ',' } else { '\t' };
            for r in rows {
                let mut line = row(*r).map(|v| cell_written(&v, sep, false)).collect::<Vec<_>>().join(&sep.to_string());
                if line.is_empty() {
                    line.push_str("\"\"");
                }
                out.push_str(&line);
                out.push('\n');
            }
        }
        As::Markdown => {
            let cell = |v: &str| v.replace('\\', "\\\\").replace('|', "\\|").replace("\r\n", "<br>").replace('\n', "<br>");
            let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
            let mut rest = rows;
            if head && !rows.is_empty() {
                out.push_str(&line(row(rows[0]).map(|v| cell(&v)).collect()));
                rest = &rows[1..];
            } else {
                out.push_str(&line(vec![String::new(); cols.len()]));
            }
            out.push_str(&line(numbers.iter().map(|n| if *n { "---:" } else { "---" }.to_string()).collect()));
            for r in rest {
                out.push_str(&line(row(*r).map(|v| cell(&v)).collect()));
            }
        }
        As::Html => {
            out.push_str("<table>\n");
            for (ix, r) in rows.iter().enumerate() {
                let named = head && ix == 0;
                let tag = if named { "th" } else { "td" };
                if named {
                    out.push_str("<thead>\n");
                } else if ix == head as usize {
                    out.push_str("<tbody>\n");
                }
                out.push_str("<tr>");
                for v in row(*r) {
                    out.push_str(&format!("<{tag}>{}</{tag}>", html(&v).replace('\n', "<br>")));
                }
                out.push_str("</tr>\n");
                if named {
                    out.push_str("</thead>\n");
                }
            }
            if rows.len() > head as usize {
                out.push_str("</tbody>\n");
            }
            out.push_str("</table>\n");
        }
        As::Json => {
            use serde_json::{Map, Value};
            // A cell that is written as JSON writes a number is one; `007`
            // and `1,200` are words.
            let value = |v: &str| match v {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                "" => Value::Null,
                v => match serde_json::from_str::<serde_json::Number>(v) {
                    Ok(n) if n.to_string() == v => Value::Number(n),
                    _ => Value::String(v.into()),
                },
            };
            let list: Vec<Value> = if head && !rows.is_empty() {
                let mut names: Vec<String> = Vec::new();
                for (ix, name) in row(rows[0]).enumerate() {
                    let name = if name.trim().is_empty() { format!("column_{}", ix + 1) } else { name.into_owned() };
                    let same = names.iter().filter(|n| **n == name || n.strip_prefix(&name).is_some_and(|r| r.starts_with('_'))).count();
                    names.push(if names.contains(&name) { format!("{name}_{}", same + 1) } else { name });
                }
                rows[1..].iter().map(|r| Value::Object(names.iter().cloned().zip(row(*r).map(|v| value(&v))).collect::<Map<_, _>>())).collect()
            } else {
                rows.iter().map(|r| Value::Array(row(*r).map(|v| value(&v)).collect())).collect()
            };
            out = serde_json::to_string_pretty(&Value::Array(list)).unwrap_or_default();
            out.push('\n');
        }
        As::Latex => {
            out.push_str(&format!("\\begin{{tabular}}{{{}}}\n\\toprule\n", numbers.iter().map(|n| if *n { 'r' } else { 'l' }).collect::<String>()));
            for (ix, r) in rows.iter().enumerate() {
                out.push_str(&format!("{} \\\\\n", row(*r).map(|v| latex(&v)).collect::<Vec<_>>().join(" & ")));
                if head && ix == 0 {
                    out.push_str("\\midrule\n");
                }
            }
            out.push_str("\\bottomrule\n\\end{tabular}\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::Table;
    use super::*;

    #[test]
    fn cells_are_written_as_other_things() {
        let t = Table::new("name,n,n\na|b,1,007\n\"x & \"\"y\"\"\",2.5,\n", ',');
        let all = |how| write(&t, &[0, 1, 2], &[0, 1, 2], true, how);
        assert_eq!(all(As::Markdown), "| name | n | n |\n| --- | ---: | ---: |\n| a\\|b | 1 | 007 |\n| x & \"y\" | 2.5 |  |\n");
        assert_eq!(all(As::Csv), t.text());
        assert!(all(As::Html).contains("<thead>\n<tr><th>name</th>") && all(As::Html).contains("<td>x &amp; &quot;y&quot;</td>"));
        let json: serde_json::Value = serde_json::from_str(&all(As::Json)).unwrap();
        assert_eq!(json, serde_json::json!([{"name": "a|b", "n": 1, "n_2": "007"}, {"name": "x & \"y\"", "n": 2.5, "n_2": null}]));
        assert!(all(As::Latex).contains("{lrr}") && all(As::Latex).contains("x \\& \"y\" & 2.5 &  \\\\"));
        assert_eq!(write(&t, &[1], &[1], false, As::Tsv), "1\n");
    }
}
