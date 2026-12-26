//! Data brought in from a file of text or from another workbook, and read again. (Studio addition.)
//!
//! Text comes in as Excel's own reading of a text does: a connection that says the file and what parts its columns, so that Refresh reads the file again here and there alike. A workbook's sheets come in as they are.

use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_model::{Cell, Sheet, StyleId, Workbook};
use gridcraft_xlsx::asides::{self, Query};
use serde_json::{Value as Json, json};

use super::*;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("data.fromText", "From Text/CSV", ["Data", "Get & Transform Data"], None, "{path, mark?: what parts the columns, at?: cell of the sheet shown} (a new sheet otherwise) → {sheet, range}; Refresh All reads the file again", has_doc, from_text),
        cmd!("data.fromWorkbook", "From Workbook", ["Data", "Get & Transform Data"], None, "{path, sheets?: [names]} → {sheets: [names here]}", has_doc, from_workbook),
        cmd!(query "data.workbookSheets", "Sheets of a Workbook", [], None, "{path} → [names]", always, |_, p| {
            let wb = open(p)?;
            Ok(json!(wb.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>()))
        }),
        cmd!("pageLayout.sheetBackground", "Background", [], None, "{path? | base64? , mime?} the picture behind the sheet; with none of them it goes", has_doc, sheet_background),
        cmd!("review.readOnly", "Always Open Read-Only", [], None, "{on: bool}", has_doc, |s, p| {
            let on = bool_param(p, "on").unwrap_or(true);
            edit(s, |cx| {
                asides::set_read_only(&mut cx.wb, on);
                Ok(Json::Null)
            })
        }),
        cmd!("view.saveView", "Add View", [], None, "{name, zoom?: percent} keeps how every sheet stands", has_doc, |s, p| {
            let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad("view.saveView", "missing `name`"))?.to_string();
            let size = p.get("zoom").and_then(Json::as_f64).map(|z| z.round() as u16);
            edit(s, |cx| {
                asides::save_view(&mut cx.wb, &name, size);
                Ok(json!(asides::views(&cx.wb)))
            })
        }),
        cmd!("view.showView", "Show View", [], None, "{name}", has_doc, |s, p| {
            let name = str_param(p, "name").ok_or_else(|| bad("view.showView", "missing `name`"))?.to_string();
            edit(s, |cx| {
                if !asides::show_view(&mut cx.wb, &name) {
                    return Err(bad("view.showView", "no such view"));
                }
                cx.structural = true;
                Ok(Json::Null)
            })
        }),
        cmd!("view.dropView", "Delete View", [], None, "{name}", has_doc, |s, p| {
            let name = str_param(p, "name").ok_or_else(|| bad("view.dropView", "missing `name`"))?.to_string();
            edit(s, |cx| {
                asides::drop_view(&mut cx.wb, &name);
                Ok(Json::Null)
            })
        }),
    ]
}

fn open(p: &Json) -> Result<Workbook> {
    let path = str_param(p, "path").ok_or_else(|| bad("data.fromWorkbook", "missing `path`"))?;
    let bytes = crate::io::read_file(path)?;
    let bad = |e: gridcraft_xlsx::IoError| EngineError::Other(e.to_string());
    Ok(match gridcraft_xlsx::sniff(&bytes) {
        gridcraft_xlsx::Format::Xls => gridcraft_xlsx::read_xls(&bytes).map_err(bad)?.0,
        gridcraft_xlsx::Format::Xlsb => gridcraft_xlsx::read_xlsb(&bytes).map_err(bad)?.0,
        gridcraft_xlsx::Format::Ods => gridcraft_xlsx::read_ods(&bytes).map_err(bad)?.0,
        _ => gridcraft_xlsx::read_xlsx(&bytes).map_err(bad)?.0,
    })
}

fn read(path: &str, mark: u8) -> Result<Workbook> {
    let bytes = crate::io::read_file(path)?;
    gridcraft_xlsx::read_csv(&bytes, &gridcraft_xlsx::CsvOptions { delimiter: mark, ..Default::default() }).map_err(|e| EngineError::Other(e.to_string()))
}

/// A sheet's name none has.
fn free(wb: &Workbook, name: &str) -> String {
    let name: String = name.chars().filter(|c| !r"[]:*?/\".contains(*c)).take(31).collect();
    let name = if name.trim().is_empty() { "Sheet".to_string() } else { name };
    let taken = |n: &str| wb.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(n));
    if !taken(&name) {
        return name;
    }
    (2..).map(|i| format!("{} ({i})", name.chars().take(26).collect::<String>())).find(|n| !taken(n)).unwrap_or(name)
}

/// Lays what was read at a cell of a sheet, in the place of what was there before.
fn lay(wb: &mut Workbook, si: usize, from: CellRef, was: Option<RangeRef>, text: &Workbook) -> Result<RangeRef> {
    let read = text.sheet(0).ok_or(EngineError::NoDocument)?;
    let end = read.used_range().ok_or_else(|| EngineError::Other("The file is empty.".into()))?.end;
    let at = RangeRef::new(from, CellRef::new(from.row + end.row, from.col + end.col));
    if at.end.row >= gridcraft_core::MAX_ROWS || at.end.col >= gridcraft_core::MAX_COLS {
        return Err(EngineError::Other("The data does not fit on the sheet.".into()));
    }
    let looks: Vec<(StyleId, gridcraft_model::NumFmt)> = read.cells.iter().map(|(_, c)| c.style).collect::<std::collections::BTreeSet<_>>().into_iter().filter(|s| *s != StyleId::DEFAULT).map(|s| (s, text.styles.get(s).num_fmt.clone())).collect();
    let mut styles = std::mem::take(&mut wb.styles);
    let sheet = wb.sheets.get_mut(si).map(Arc::make_mut).ok_or(EngineError::NoDocument)?;
    if let Some(old) = was {
        for c in old.iter() {
            if let Some(cell) = sheet.cell(c).cloned() {
                sheet.cells.set(c, Cell { value: Value::Empty, formula: None, ..cell });
            }
        }
    }
    for (c, cell) in read.cells.iter() {
        let to = CellRef::new(from.row + c.row, from.col + c.col);
        // What the person dressed a cell in stays; a date is a date the first time.
        let now = sheet.cell(to).map_or(StyleId::DEFAULT, |c| c.style);
        let style = match looks.iter().find(|l| l.0 == cell.style) {
            Some((_, f)) if styles.get(now).num_fmt == Default::default() => styles.derive(now, |s| s.num_fmt = f.clone()),
            _ => now,
        };
        sheet.cells.set(to, Cell { value: cell.value.clone(), formula: None, style });
    }
    wb.styles = styles;
    Ok(at)
}

fn from_text(s: &mut Session, p: &Json) -> Result<Json> {
    let path = str_param(p, "path").ok_or_else(|| bad("data.fromText", "missing `path`"))?.to_string();
    let mark = str_param(p, "mark").and_then(|m| m.chars().next()).and_then(|c| u8::try_from(c).ok()).unwrap_or(0);
    let text = read(&path, mark)?;
    let mark = text.csv_delimiter.unwrap_or(b',') as char;
    let stem = std::path::Path::new(&path).file_stem().and_then(|f| f.to_str()).unwrap_or("Data").to_string();
    let at = str_param(p, "at").and_then(CellRef::parse);
    edit(s, |cx| {
        let si = match at {
            Some(_) => cx.wb.active_sheet,
            None => {
                let name = free(&cx.wb, &stem);
                let si = (cx.wb.active_sheet + 1).min(cx.wb.sheets.len());
                add(&mut cx.wb, si, Sheet::new(name));
                si
            }
        };
        let from = at.unwrap_or_default();
        let range = lay(&mut cx.wb, si, from, None, &text)?;
        // The name says the cells: letters, figures and lines, beginning with a letter.
        let word: String = stem.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let word = if word.chars().next().is_some_and(char::is_alphabetic) && RangeRef::parse(&word).is_none() { word } else { format!("_{word}") };
        let name = std::iter::once(word.clone()).chain((1..).map(|i| format!("{word}_{i}"))).find(|n| !cx.wb.names.iter().any(|x| x.name.eq_ignore_ascii_case(n))).unwrap_or(word);
        asides::add_query(&mut cx.wb, &Query { sheet: si, name, file: path.clone(), mark, at: range });
        cx.structural = true;
        Ok(json!({"sheet": cx.wb.sheet(si).map(|s| s.name.clone()), "range": range.a1()}))
    })
}

/// A sheet put in, the names and the shown one following.
fn add(wb: &mut Workbook, si: usize, sheet: Sheet) {
    wb.sheets.insert(si, Arc::new(sheet));
    for n in &mut wb.names {
        n.scope = n.scope.map(|i| if i >= si { i + 1 } else { i });
    }
    wb.active_sheet = si;
}

/// Reads every file of text the workbook holds again. What each could not be read for is said.
pub(super) fn refresh(wb: &mut Workbook) -> (usize, Vec<Json>) {
    let (mut n, mut errors) = (0, vec![]);
    for mut q in asides::queries(wb) {
        let done = read(&q.file, u8::try_from(q.mark).unwrap_or(0)).and_then(|text| lay(wb, q.sheet, q.at.start, Some(q.at), &text));
        match done {
            Ok(at) => {
                q.at = at;
                asides::moved_query(wb, &q);
                n += 1;
            }
            Err(e) => errors.push(json!({"file": q.file, "error": e.to_string()})),
        }
    }
    (n, errors)
}

fn from_workbook(s: &mut Session, p: &Json) -> Result<Json> {
    let from = open(p)?;
    let want: Option<Vec<String>> = p.get("sheets").and_then(Json::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
    edit(s, |cx| {
        let mut names = vec![];
        for src in from.sheets.iter().filter(|s| want.as_ref().is_none_or(|w| w.contains(&s.name))) {
            let name = free(&cx.wb, &src.name);
            let mut to = Sheet::new(name.clone());
            // What each cell looks like comes with it, its value in place of a formula of the other workbook's.
            let mut looks = std::collections::HashMap::new();
            let mut styles = std::mem::take(&mut cx.wb.styles);
            for (c, cell) in src.cells.iter() {
                let style = *looks.entry(cell.style).or_insert_with(|| styles.intern(from.styles.get(cell.style).clone()));
                to.cells.set(c, Cell { value: cell.value.clone(), formula: None, style });
            }
            cx.wb.styles = styles;
            (to.merges, to.default_col_width, to.default_row_height) = (src.merges.clone(), src.default_col_width, src.default_row_height);
            for (mine, theirs) in [(&mut to.cols, &src.cols), (&mut to.rows, &src.rows)] {
                mine.extend(theirs.iter().map(|(i, l)| (*i, gridcraft_model::LineInfo { size: l.size, hidden: l.hidden, ..Default::default() })));
            }
            let si = (cx.wb.active_sheet + 1).min(cx.wb.sheets.len());
            add(&mut cx.wb, si, to);
            names.push(name);
        }
        if names.is_empty() {
            return Err(EngineError::Other("Nothing to import.".into()));
        }
        cx.structural = true;
        Ok(json!({ "sheets": names }))
    })
}

fn sheet_background(s: &mut Session, p: &Json) -> Result<Json> {
    let bytes = match (str_param(p, "path"), str_param(p, "base64")) {
        (Some(path), _) => Some(crate::io::read_file(path)?),
        (None, Some(b)) => Some(crate::io::base64_decode(b).ok_or_else(|| bad("pageLayout.sheetBackground", "bad base64"))?),
        _ => None,
    };
    let mime = str_param(p, "mime").unwrap_or("image/png").to_string();
    let si = s.doc()?.wb.active_sheet;
    edit(s, |cx| {
        asides::set_background(cx.sheet_mut(si)?, bytes.map(|b| (b, mime.as_str())));
        Ok(Json::Null)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(s: &Session) -> Workbook {
        let bytes = gridcraft_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap();
        gridcraft_xlsx::read_xlsx(&bytes).unwrap().0
    }

    #[test]
    fn a_text_is_brought_in_and_read_again() {
        let file = std::env::temp_dir().join(format!("sheet-text-{}.csv", std::process::id()));
        std::fs::write(&file, "Day;Sold\n2026-01-02;3\n2026-01-03;4\n").unwrap();
        let mut s = Session::new();
        s.new_workbook();
        s.execute("data.fromText", json!({"path": file.to_str().unwrap()})).unwrap();
        let q = asides::queries(&there_and_back(&s));
        assert_eq!((q.len(), q[0].mark, q[0].at.a1(), q[0].sheet), (1, ';', "A1:B3".to_string(), 1));
        std::fs::write(&file, "Day;Sold\n2026-01-02;9\n").unwrap();
        let mut again = Session::new();
        again.new_workbook();
        again.doc_mut().unwrap().wb = Arc::new(there_and_back(&s));
        again.execute("data.refreshAll", json!({})).unwrap();
        let wb = there_and_back(&again);
        assert_eq!((wb.sheet(1).unwrap().value(CellRef::new(1, 1)), wb.sheet(1).unwrap().value(CellRef::new(2, 1))), (Value::Number(9.), Value::Empty));
        assert_eq!(asides::queries(&wb)[0].at.a1(), "A1:B2");
        let _ = std::fs::remove_file(&file);
        let r = again.execute("data.refreshAll", json!({})).unwrap();
        assert_eq!(r["errors"].as_array().unwrap().len(), 1, "{r}");
    }

    /// The sheets asked for of another workbook come in after those there are, with their looks, under names of their own, and one undo takes them out.
    #[test]
    fn sheets_are_brought_in_from_a_workbook() {
        let file = std::env::temp_dir().join(format!("sheet-book-{}.xlsx", std::process::id()));
        let mut from = Session::new();
        from.new_workbook();
        for (id, with) in [
            ("range.setValues", json!({"range": "A1", "values": [["Day", "Sold"], ["Mon", 3], ["Tue", 4]]})),
            ("selection.set", json!({"range": "A1:B1"})),
            ("home.bold", json!({})),
            ("home.insertSheet", json!({})),
            ("range.setValues", json!({"range": "A1", "values": [["Not asked for"]]})),
        ] {
            from.execute(id, with).unwrap();
        }
        std::fs::write(&file, crate::io::save_bytes(&from.doc().unwrap().wb, "x.xlsx").unwrap()).unwrap();
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "Mine"})).unwrap();
        let names = s.execute("data.workbookSheets", json!({"path": file})).unwrap();
        let names: Vec<String> = serde_json::from_value(names).unwrap();
        assert_eq!(names.len(), 2);
        s.execute("data.fromWorkbook", json!({"path": file, "sheets": [names[0].clone()]})).unwrap();
        let wb = s.doc().unwrap().wb.clone();
        assert_eq!(wb.sheets.len(), 2);
        let (mine, new) = if wb.sheets[0].value(CellRef::new(0, 0)) == Value::text("Mine") { (0, 1) } else { (1, 0) };
        assert_eq!(wb.sheets[new].value(CellRef::new(2, 1)), Value::Number(4.));
        assert!(wb.styles.get(wb.sheets[new].style_id(CellRef::new(0, 0))).font.bold);
        assert_ne!(wb.sheets[mine].name.to_lowercase(), wb.sheets[new].name.to_lowercase());
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.doc().unwrap().wb.sheets.len(), 1);
        assert!(s.execute("data.workbookSheets", json!({"path": "/no/such.xlsx"})).is_err());
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn views_are_kept_and_shown() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("home.insertSheet", json!({"name": "It's"})).unwrap();
        s.execute("view.zoom", json!({"percent": 150})).unwrap();
        s.execute("home.hideRows", json!({"rows": "3:5"})).unwrap();
        let hidden = |wb: &Workbook| (0..9).filter(|r| wb.sheet(1).unwrap().is_row_hidden(*r)).collect::<Vec<_>>();
        let was = hidden(&s.doc().unwrap().wb);
        assert!(!was.is_empty());
        s.execute("view.saveView", json!({"name": "Near & far"})).unwrap();
        s.execute("view.saveView", json!({"name": "Other"})).unwrap();
        s.execute("view.zoom", json!({"percent": 80})).unwrap();
        s.execute("home.unhideRows", json!({"rows": "1:9"})).unwrap();
        let mut again = Session::new();
        again.new_workbook();
        again.doc_mut().unwrap().wb = Arc::new(there_and_back(&s));
        assert_eq!(asides::views(&again.doc().unwrap().wb), ["Near & far", "Other"]);
        again.execute("view.showView", json!({"name": "near & far"})).unwrap();
        let wb = &again.doc().unwrap().wb;
        assert_eq!((wb.sheet(1).unwrap().zoom, hidden(wb)), (150, was));
        again.execute("view.dropView", json!({"name": "Near & far"})).unwrap();
        let wb = there_and_back(&again);
        assert_eq!(asides::views(&wb), ["Other"]);
        assert!(wb.names.iter().all(|n| n.name.starts_with("Z_")) && wb.names.len() == 1, "{:?}", wb.names);
    }

    #[test]
    fn a_background_is_laid_and_taken_away() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("review.readOnly", json!({"on": true})).unwrap();
        assert!(asides::read_only(&there_and_back(&s)));
        s.execute("review.readOnly", json!({"on": false})).unwrap();
        assert!(!asides::read_only(&there_and_back(&s)));
        s.execute("pageLayout.sheetBackground", json!({"base64": "iVBORw0KGgo="})).unwrap();
        let wb = there_and_back(&s);
        assert_eq!(asides::background(wb.sheet(0).unwrap()).unwrap().len(), 8);
        s.execute("pageLayout.sheetBackground", json!({})).unwrap();
        assert!(asides::background(there_and_back(&s).sheet(0).unwrap()).is_none());
    }
}
