//! Workbook Links: the books a workbook leans on. A formula names one by its number among them (`[1]Data!A1`) and the file keeps what its cells said when it was last read, so its values show whether the book is there or not. Nothing here opens one by itself: its values are read again, or another book is put in its place, at the person's own press, and a link that is broken leaves the values its formulas had.
//!
//! The engine reads no such formula. It is worked out here by putting what the other book's cells say in the place of their names, in a workbook of its own that is let go of after (`worked`).

use std::ops::Range;
use std::path::{Path, PathBuf};

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_engine::{DocState, Session};
use gridcraft_model::Workbook;
use serde_json::json;

use super::form::{key_of, line, Held, Line, Part, Plan};
use super::*;
use crate::i18n::phrase;
use crate::parts::xml;

/// The most cells one name of another book's is read for.
const MOST: u64 = 20_000;
const SLOT: &str = "externalReferences";
const PATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One of the books, as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Book {
    /// Its number in a formula, from 1.
    pub n: usize,
    /// Where it is, as the file says it.
    pub target: String,
    /// The part of the file that has what it said.
    part: String,
}

impl Book {
    pub fn name(&self) -> String {
        let plain = decoded(&self.target);
        plain.rsplit(['/', '\\']).next().unwrap_or(&plain).to_string()
    }

    /// Where it would be on this computer, beside `own` where the file says no more than its name.
    fn path(&self, own: &Path) -> PathBuf {
        let plain = decoded(&self.target);
        let plain = plain.strip_prefix("file://").map_or(plain.as_str(), |p| p.strip_prefix("localhost").unwrap_or(p));
        let path = Path::new(plain);
        if path.is_absolute() { path.to_path_buf() } else { own.parent().unwrap_or(Path::new("")).join(path) }
    }
}

fn decoded(target: &str) -> String {
    let bytes = target.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| target.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| target.into())
}

fn encoded(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~()".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The books a workbook leans on, in the order their numbers go by.
pub(super) fn books(wb: &Workbook) -> Vec<Book> {
    let Some(kept) = &wb.preserved else { return Vec::new() };
    let Some(all) = kept.elements.iter().find(|e| e.slot == SLOT) else { return Vec::new() };
    let ids = all.xml.split("r:id=\"").skip(1).filter_map(|w| w.split('"').next());
    ids.enumerate()
        .filter_map(|(n, id)| {
            let part = &kept.rels.iter().find(|r| r.id == id)?.target;
            let target = kept.parts.iter().find(|p| p.name == *part)?.rels.iter().find(|r| r.external)?.target.clone();
            Some(Book { n: n + 1, target, part: part.clone() })
        })
        .collect()
}

/// A name of another book's in a formula: where it is written, which book, which sheet and which cells.
#[derive(Clone, Debug, PartialEq)]
struct Named {
    at: Range<usize>,
    book: usize,
    /// Where in the text the book's number is.
    number: Range<usize>,
    sheet: String,
    cells: String,
}

/// Every such name in a formula, words in quotes left out.
fn named(text: &str) -> Vec<Named> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let from = i;
        i += c.len_utf8();
        let (whole, end) = match c {
            '"' => {
                i = text[i..].find('"').map_or(text.len(), |e| i + e + 1);
                continue;
            }
            '\'' => {
                // Two of them within the quotes are one that is written.
                let mut end = i;
                loop {
                    match text[end..].find('\'') {
                        None => break,
                        Some(e) if text[end + e + 1..].starts_with('\'') => end += e + 2,
                        Some(e) => {
                            end += e;
                            break;
                        }
                    }
                }
                let whole = text[i..end].replace("''", "'");
                let after = (end + 1).min(text.len());
                let was = i;
                i = after;
                if !text[after..].starts_with('!') || !text[was..].starts_with('[') {
                    continue;
                }
                (whole, after)
            }
            '[' => {
                let end = text[i..].find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | ']'))).map_or(text.len(), |e| i + e);
                if !text[end..].starts_with('!') {
                    continue;
                }
                (text[from..end].to_string(), end)
            }
            _ => continue,
        };
        let Some((number, sheet)) = whole.strip_prefix('[').and_then(|w| w.split_once(']')) else { continue };
        let Ok(book) = number.parse::<usize>() else { continue };
        let first = from + text[from..].find('[').unwrap_or(0) + 1;
        let rest = &text[end + 1..];
        let long = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '$' | ':' | '_' | '.'))).unwrap_or(rest.len());
        i = end + 1 + long;
        out.push(Named { at: from..i, book, number: first..first + number.len(), sheet: sheet.into(), cells: rest[..long].into() });
    }
    out
}

/// A formula as it is read: with each book's own name for its number.
pub(super) fn told(text: &str, wb: &Workbook) -> String {
    if !text.contains('[') || wb.preserved.is_none() {
        return text.into();
    }
    let (all, mut out) = (named(text), text.to_string());
    if all.is_empty() {
        return out;
    }
    let books = books(wb);
    for x in all.iter().rev() {
        let Some(book) = books.iter().find(|b| b.n == x.book) else { continue };
        let name = book.name();
        out.replace_range(x.number.clone(), &name);
        // A name with a space in it is in quotes, and so is the sheet after it.
        if text[x.at.start..].starts_with('[') && !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) {
            let bang = x.at.start + out[x.at.start..].find('!').unwrap_or(0);
            out.insert(bang, '\'');
            out.insert(x.at.start, '\'');
        }
    }
    out
}

/// Which cells a name is of, held to what a sheet has.
fn cells(x: &Named, used: Option<RangeRef>) -> Option<RangeRef> {
    let r = RangeRef::parse(&x.cells)?;
    let r = match used {
        // A whole column is as much of it as there is.
        Some(u) if r.is_full_cols() || r.is_full_rows() => {
            let (a, z) = (CellRef::new(r.start.row.max(u.start.row), r.start.col.max(u.start.col)), CellRef::new(r.end.row.min(u.end.row), r.end.col.min(u.end.col)));
            (a.row <= z.row && a.col <= z.col).then(|| RangeRef::new(a, z))?
        }
        _ => r,
    };
    let n = u64::from(r.end.row - r.start.row + 1) * u64::from(r.end.col - r.start.col + 1);
    (n <= MOST).then_some(r)
}

/// What a book's cells say, by the sheet's name in small letters.
type Says = std::collections::HashMap<(String, CellRef), Value>;

fn written(v: Option<&Value>, alone: bool) -> String {
    match v {
        Some(Value::Number(n)) => format!("{n}"),
        Some(Value::Bool(b)) => if *b { "TRUE".into() } else { "FALSE".into() },
        Some(Value::Text(w)) => format!("\"{}\"", w.replace('"', "\"\"")),
        Some(Value::Empty) | None => if alone { "0".into() } else { "\"\"".into() },
        Some(other) => other.display(),
    }
}

/// A formula with what the books' cells say in the place of their names. None where it has a name of something else.
fn filled(text: &str, says: &dyn Fn(usize, &str, CellRef) -> Option<Value>, used: &dyn Fn(usize, &str) -> Option<RangeRef>) -> Option<String> {
    let mut out = text.to_string();
    for x in named(text).iter().rev() {
        let r = cells(x, used(x.book, &x.sheet))?;
        let sheet = x.sheet.to_lowercase();
        let one = |row: u32, col: u32, alone: bool| written(says(x.book, &sheet, CellRef::new(row, col)).as_ref(), alone);
        let with = if r.is_single() {
            one(r.start.row, r.start.col, true)
        } else {
            let rows: Vec<String> = (r.start.row..=r.end.row).map(|row| (r.start.col..=r.end.col).map(|col| one(row, col, false)).collect::<Vec<_>>().join(",")).collect();
            format!("{{{}}}", rows.join(";"))
        };
        out.replace_range(x.at.clone(), &with);
    }
    Some(out)
}

/// The cells whose formulas name a book, by their sheet.
fn leaning(wb: &Workbook, book: usize) -> Vec<(usize, CellRef, String)> {
    let mut out = Vec::new();
    for (ix, s) in wb.sheets.iter().enumerate() {
        for (at, cell) in s.cells.iter() {
            if let Some(f) = cell.formula.as_ref().filter(|f| f.text.contains('[')) {
                if named(&f.text).iter().any(|x| x.book == book) {
                    out.push((ix, at, f.text.clone()));
                }
            }
        }
    }
    out
}

/// Whether something else than a cell names a book: a name, a rule. Such a link cannot be broken.
fn named_elsewhere(wb: &Workbook, book: usize) -> bool {
    let has = |f: &str| named(f).iter().any(|x| x.book == book);
    wb.names.iter().any(|n| has(&n.formula)) || wb.sheets.iter().any(|s| s.validations.iter().any(|v| has(&v.f1) || v.f2.as_deref().is_some_and(has)))
}

/// What the file last had of a book's cells.
fn remembered(wb: &Workbook, book: &Book) -> Says {
    let mut out = Says::new();
    let part = wb.preserved.as_ref().and_then(|p| p.parts.iter().find(|x| x.name == book.part));
    let Some(doc) = part.and_then(|p| xml::parse(&p.data)) else { return out };
    let Some(own) = doc.root.child("externalBook") else { return out };
    let sheets: Vec<String> = own.child("sheetNames").map(|n| n.els().filter_map(|e| Some(xml::unescape(e.attr("val")?).to_lowercase())).collect()).unwrap_or_default();
    for data in own.child("sheetDataSet").into_iter().flat_map(|d| d.els()) {
        let Some(sheet) = data.attr("sheetId").and_then(|n| n.parse::<usize>().ok()).and_then(|n| sheets.get(n)) else { continue };
        for cell in data.els().flat_map(|row| row.els()) {
            let Some(at) = cell.attr("r").and_then(CellRef::parse) else { continue };
            let words = cell.child("v").map(|v| v.children.iter().map(|c| if let xml::Node::Raw(t) = c { xml::unescape(t).to_string() } else { String::new() }).collect::<String>()).unwrap_or_default();
            let value = match cell.attr("t") {
                Some("str") => Value::Text(words.into()),
                Some("b") => Value::Bool(words.trim() == "1"),
                Some("e") => gridcraft_core::CellError::parse(words.trim()).map_or(Value::Empty, Value::Error),
                _ => words.trim().parse().map_or(Value::Empty, Value::Number),
            };
            out.insert((sheet.clone(), at), value);
        }
    }
    out
}

/// Formulas that name other books worked out anew, with `fresh` for what one of them says, and what each cell is then.
fn worked(wb: &Workbook, these: &[(usize, CellRef, String)], fresh: (usize, &Workbook)) -> Vec<(usize, CellRef, Value)> {
    let others: Vec<(usize, Says)> = books(wb).iter().filter(|b| b.n != fresh.0).map(|b| (b.n, remembered(wb, b))).collect();
    let sheet = |name: &str| fresh.1.sheets.iter().find(|s| s.name.to_lowercase() == name.to_lowercase());
    let says = |book: usize, name: &str, at: CellRef| if book == fresh.0 { sheet(name).map(|s| s.value(at)) } else { others.iter().find(|(n, _)| *n == book)?.1.get(&(name.to_string(), at)).cloned() };
    let used = |book: usize, name: &str| if book == fresh.0 { sheet(name)?.cells.used_range() } else { None };
    let mut session = Session::new();
    session.add_document(DocState::new(wb.clone(), None, String::new()));
    let (mut put, mut on) = (Vec::new(), None);
    for (ix, at, text) in these {
        let Some(text) = filled(text, &says, &used) else { continue };
        if on.replace(*ix) != Some(*ix) {
            let _ = session.run("sheet.activate", json!({ "sheet": ix }));
        }
        if session.run("cell.set", json!({"cell": at.a1(), "input": format!("={text}")})).is_ok() {
            put.push((*ix, *at));
        }
    }
    let Some(d) = session.active() else { return Vec::new() };
    put.into_iter().filter_map(|(ix, at)| Some((ix, at, d.wb.sheets.get(ix)?.value(at)))).collect()
}

/// What the file is to have of a book: its sheets, and what the cells that are named say.
fn part_of(target: &str, book: &Workbook, these: &[(usize, CellRef, String)], n: usize) -> Vec<u8> {
    let esc = |w: &str| w.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut wanted: std::collections::BTreeMap<usize, std::collections::BTreeSet<(u32, u32)>> = Default::default();
    for x in these.iter().flat_map(|(_, _, text)| named(text)).filter(|x| x.book == n) {
        let Some(ix) = book.sheets.iter().position(|s| s.name.to_lowercase() == x.sheet.to_lowercase()) else { continue };
        if let Some(r) = cells(&x, book.sheets[ix].cells.used_range()) {
            wanted.entry(ix).or_default().extend(r.iter().map(|c| (c.row, c.col)));
        }
    }
    let names: String = book.sheets.iter().map(|s| format!("<sheetName val=\"{}\"/>", esc(&s.name))).collect();
    let mut data = String::new();
    for (ix, all) in wanted {
        data.push_str(&format!("<sheetData sheetId=\"{ix}\">"));
        let mut row = None;
        for (r, c) in all {
            let at = CellRef::new(r, c);
            let (kind, words) = match book.sheets[ix].value(at) {
                Value::Number(n) => ("", format!("{n}")),
                Value::Bool(b) => (" t=\"b\"", u8::from(b).to_string()),
                Value::Text(w) => (" t=\"str\"", esc(&w)),
                Value::Empty => continue,
                other => (" t=\"e\"", esc(&other.display())),
            };
            if row != Some(r) {
                data.push_str(if row.is_some() { "</row>" } else { "" });
                data.push_str(&format!("<row r=\"{}\">", r + 1));
                row = Some(r);
            }
            data.push_str(&format!("<cell r=\"{}\"{kind}><v>{words}</v></cell>", at.a1()));
        }
        data.push_str(if row.is_some() { "</row></sheetData>" } else { "</sheetData>" });
    }
    let _ = target;
    let data = if data.is_empty() { data } else { format!("<sheetDataSet>{data}</sheetDataSet>") };
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<externalLink xmlns=\"{MAIN}\" xmlns:r=\"{REL}\"><externalBook r:id=\"rId1\"><sheetNames>{names}</sheetNames>{data}</externalBook></externalLink>").into_bytes()
}

/// A book as the file names it: by its name alone beside the workbook, and else by the whole of where it is.
fn target_of(file: &Path, own: &Path) -> String {
    match (file.parent(), own.parent()) {
        (Some(a), Some(b)) if a == b => encoded(&file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        _ => format!("file://{}", encoded(&file.to_string_lossy())),
    }
}

/// Another book, or the same one read again, in the place of one: its cells' values, those worked out from them, and what the file has of it.
fn lean_on(wb: &mut Workbook, book: &Book, target: &str, fresh: &Workbook) -> Result<(), String> {
    let these = leaning(wb, book.n);
    let lacks = these.iter().flat_map(|(_, _, t)| named(t)).filter(|x| x.book == book.n).find(|x| !fresh.sheets.iter().any(|s| s.name.to_lowercase() == x.sheet.to_lowercase()));
    if let Some(x) = lacks {
        return Err(tf("That workbook has no sheet named “{name}”.", &[("name", &x.sheet)]));
    }
    let values = worked(wb, &these, (book.n, fresh));
    for (ix, at, v) in values {
        if let Some(cell) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.cells.get_mut(at)) {
            cell.value = v;
        }
    }
    let data = part_of(target, fresh, &these, book.n);
    if let Some(kept) = wb.preserved.as_mut().map(Arc::make_mut) {
        if let Some(part) = kept.parts.iter_mut().find(|p| p.name == book.part) {
            part.data = data.into();
            part.rels = vec![gridcraft_model::PreservedRel { id: "rId1".into(), rel_type: PATH.into(), target: target.into(), external: true }];
        }
    }
    Ok(())
}

/// The formulas that name a book become what they said, and the book is no longer one of those the workbook leans on. False where something else names it, which keeps it there.
fn break_off(wb: &mut Workbook, book: &Book) -> bool {
    for (ix, at, _) in leaning(wb, book.n) {
        if let Some(cell) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.cells.get_mut(at)) {
            cell.formula = None;
        }
    }
    if named_elsewhere(wb, book.n) {
        return false;
    }
    let all = books(wb);
    // Those after it have the number before theirs from now on.
    let less = |f: &str| {
        let mut out = f.to_string();
        for x in named(f).iter().rev().filter(|x| x.book > book.n) {
            out.replace_range(x.number.clone(), &(x.book - 1).to_string());
        }
        out
    };
    for later in all.iter().filter(|b| b.n > book.n) {
        for (ix, at, text) in leaning(wb, later.n) {
            if let Some(f) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.cells.get_mut(at)).and_then(|c| c.formula.as_mut()) {
                // One that names two of them is come to twice, and is written once.
                if f.text == text && named(&text).iter().map(|x| x.book).filter(|n| *n > book.n).min() == Some(later.n) {
                    Arc::make_mut(f).text = less(&text);
                }
            }
        }
    }
    for name in wb.names.iter_mut() {
        name.formula = less(&name.formula);
    }
    for s in wb.sheets.iter_mut() {
        if s.validations.iter().any(|v| v.f1.contains('[') || v.f2.as_ref().is_some_and(|f| f.contains('['))) {
            for v in &mut Arc::make_mut(s).validations {
                (v.f1, v.f2) = (less(&v.f1), v.f2.as_deref().map(less));
            }
        }
    }
    let Some(kept) = wb.preserved.as_mut().map(Arc::make_mut) else { return true };
    let ids: Vec<String> = kept.rels.iter().filter(|r| r.target == book.part).map(|r| r.id.clone()).collect();
    kept.rels.retain(|r| r.target != book.part);
    kept.parts.retain(|p| p.name != book.part);
    if let Some(e) = kept.elements.iter_mut().find(|e| e.slot == SLOT) {
        for id in ids {
            e.xml = e.xml.replace(&format!("<externalReference r:id=\"{id}\"/>"), "");
        }
    }
    if all.len() < 2 {
        kept.elements.retain(|e| e.slot != SLOT);
    }
    true
}

impl SheetPane {
    pub(super) fn has_books(&self) -> bool {
        self.data.book().is_some_and(|b| !books(b.wb()).is_empty())
    }

    /// The card: a line for each book, with where it is and what can be done with it.
    pub(super) fn plan_books(&self) -> Option<Plan> {
        let b = self.data.book()?;
        let lines: Vec<Line> = books(b.wb())
            .iter()
            .map(|book| {
                let place = book.path(&self.path);
                let place = place.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                // A folder of the person's own as they know it.
                let place = std::env::var("HOME").ok().and_then(|home| Some(format!("~{}", place.strip_prefix(&home)?))).unwrap_or(place);
                let act = |what: &str| key_of(format!("{what} {}", book.n));
                line(
                    book.name(),
                    vec![
                        Part::Said(place.into()),
                        Part::Button { act: act("fresh"), icon: "icons/refresh.svg", words: phrase("Update Values"), live: true },
                        Part::Button { act: act("source"), icon: "icons/replace.svg", words: phrase("Change Source…"), live: true },
                        Part::Button { act: act("break"), icon: "icons/unlink.svg", words: phrase("Break Link"), live: true },
                    ],
                )
            })
            .collect();
        let lines = if lines.is_empty() { vec![line("", vec![Part::Said(t("This workbook has no links to others.").into())])] } else { lines };
        Some(Plan::new(phrase("Close"), Vec::new(), lines).wide(500., 150.))
    }

    /// One of the card's buttons.
    pub(super) fn answer_books(&mut self, act: &str, h: &Held, window: &mut Window, cx: &mut Context<Self>) -> dialogs::Then {
        let Some((what, n)) = act.split_once(' ').and_then(|(w, n)| Some((w, n.parse::<usize>().ok()?))) else { return dialogs::Then::Close };
        let Some(book) = self.data.book().and_then(|b| books(b.wb()).into_iter().find(|b| b.n == n)) else { return dialogs::Then::Close };
        match what {
            "break" => {
                self.mind();
                let Some(b) = self.data.book_mut() else { return dialogs::Then::Close };
                let mut whole = true;
                b.change("Break Link", |wb| {
                    whole = break_off(wb, &book);
                    true
                });
                self.after(cx);
                if !whole {
                    self.say(t("A name or a rule of this workbook still leans on that one.").to_string(), cx);
                }
            }
            "fresh" => {
                let file = book.path(&self.path);
                if !file.is_file() {
                    self.say(tf("“{name}” was not found.", &[("name", &book.name())]), cx);
                } else {
                    self.lean(book, file, None, window, cx);
                }
            }
            _ => {
                let ask = crate::ask::one("sheet-source", |name| name.rsplit_once('.').is_some_and(|(_, e)| data::is_book(&e.to_ascii_lowercase())), cx);
                let own = self.path.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let Some(file) = ask.await else { return };
                    let target = target_of(&file, &own);
                    let _ = this.update_in(cx, |this, window, cx| this.lean(book, file, Some(target), window, cx));
                })
                .detach();
            }
        }
        dialogs::Then::Again(h.clone())
    }

    /// A book read, off the main thread, and its values taken: from another file, which is its source from now on, where there is a new one.
    fn lean(&mut self, book: Book, file: PathBuf, target: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let target = target.unwrap_or_else(|| book.target.clone());
        let Some(wb) = self.data.book().map(|b| b.wb().clone()) else { return };
        let of = book.clone();
        let work = cx.background_spawn(async move {
            let data::Read::Book(d, _) = data::read(&file, None)? else { return Err(t("This document could not be read.").to_string()) };
            let mut now = (*wb).clone();
            lean_on(&mut now, &of, &target, &d.wb)?;
            Ok::<_, String>((wb, now))
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match done {
                    Err(why) => this.say(why, cx),
                    Ok((was, now)) => {
                        this.mind();
                        let Some(b) = this.data.book_mut() else { return };
                        // Changed while the other was read: what was made is of a workbook that is no more.
                        if !Arc::ptr_eq(b.wb(), &was) {
                            return;
                        }
                        let mark = b.mark();
                        b.change("Workbook Links", |wb| {
                            *wb = now;
                            true
                        });
                        let _ = b.run("formulas.calculateNow", json!({}));
                        b.gather(mark);
                        this.after(cx);
                        this.tell(tf("The values of “{name}” were read.", &[("name", &books(this.data.book().map_or(&was, |b| b.wb())).iter().find(|b| b.n == book.n).map(Book::name).unwrap_or_default())]), cx);
                    }
                }
                if this.form.as_ref().is_some_and(|f| f.topic.kind == "books") {
                    this.form_again(window, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;

    #[test]
    fn the_names_of_another_book_are_found() {
        let all = named("SUM([1]Data!$A$1:A3)+'[2]My ''own'' sheet'!B2&\"[3]no!A1\"+Table1[Col]+[1]!Rate");
        let told: Vec<(usize, &str, &str)> = all.iter().map(|x| (x.book, x.sheet.as_str(), x.cells.as_str())).collect();
        assert_eq!(told, [(1, "Data", "$A$1:A3"), (2, "My 'own' sheet", "B2"), (1, "", "Rate")]);
        assert_eq!((decoded("Prices%202027.xlsx"), encoded("a b.xlsx")), ("Prices 2027.xlsx".into(), "a%20b.xlsx".into()));
    }

    fn cell(wb: &Workbook, at: &str) -> String {
        wb.sheets[0].value(CellRef::parse(at).unwrap()).display()
    }

    /// A workbook that leans on another of these names, as Excel writes one, and what Excel does with it: `FILE_VIEW_BOOKS=<folder>` keeps what was made, for Excel to open.
    #[test]
    fn another_book_is_leaned_on_and_let_go_of() {
        let book = |a: [f64; 3], words: &str| {
            let mut wb = Workbook::new();
            let s = Arc::make_mut(&mut wb.sheets[0]);
            s.name = "Data".into();
            a.iter().enumerate().for_each(|(r, v)| s.cells.set(CellRef::new(r as u32, 0), gridcraft_model::Cell { value: Value::Number(*v), ..Default::default() }));
            s.cells.set(CellRef::new(0, 1), gridcraft_model::Cell { value: Value::Text(words.into()), ..Default::default() });
            wb
        };
        let (first, other) = (book([7., 9., 11.], "Buoy"), book([70., 90., 110.], "Float"));
        let mut wb = Workbook::new();
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let mut put = |at: &str, f: &str, v: Value| s.cells.set(CellRef::parse(at).unwrap(), gridcraft_model::Cell { value: v, formula: Some(Arc::new(gridcraft_model::Formula::new(f))), ..Default::default() });
        put("A1", "[1]Data!A1*2", Value::Number(14.));
        put("A2", "SUM([1]Data!A1:A3)+[2]Data!A2", Value::Number(36.));
        put("B1", "[1]Data!B1", Value::Text("Buoy".into()));
        put("C1", "[2]Data!A1", Value::Number(7.));
        let rel = |n: usize| gridcraft_model::PreservedRel { id: format!("rId{n}"), rel_type: format!("{REL}/externalLink"), target: format!("xl/externalLinks/externalLink{n}.xml"), external: false };
        let part = |n: usize, target: &str| gridcraft_model::PreservedPart {
            name: format!("xl/externalLinks/externalLink{n}.xml"),
            content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml".into(),
            data: part_of(target, &first, &leaning(&wb, n), n).into(),
            rels: vec![gridcraft_model::PreservedRel { id: "rId1".into(), rel_type: PATH.into(), target: target.into(), external: true }],
        };
        wb.preserved = Some(Arc::new(gridcraft_model::Preserved {
            rels: vec![rel(1), rel(2)],
            parts: vec![part(1, "Prices.xlsx"), part(2, "Second%20book.xlsx")],
            elements: vec![gridcraft_model::PreservedXml { slot: SLOT.into(), xml: format!("<externalReferences xmlns:r=\"{REL}\"><externalReference r:id=\"rId1\"/><externalReference r:id=\"rId2\"/></externalReferences>") }],
            ..Default::default()
        }));
        let all = books(&wb);
        assert_eq!(all.iter().map(Book::name).collect::<Vec<_>>(), ["Prices.xlsx", "Second book.xlsx"]);
        assert_eq!(told("[1]Data!A1+[2]Data!A1", &wb), "[Prices.xlsx]Data!A1+'[Second book.xlsx]Data'!A1");
        assert_eq!(remembered(&wb, &all[0]).len(), 4);
        // Another in the first one's place: the second's are as the file had them.
        lean_on(&mut wb, &all[0], "Prices%202027.xlsx", &other).unwrap();
        assert_eq!((cell(&wb, "A1"), cell(&wb, "A2"), cell(&wb, "B1"), cell(&wb, "C1")), ("140".into(), "279".into(), "Float".into(), "7".into()));
        assert_eq!(books(&wb)[0].name(), "Prices 2027.xlsx");
        assert!(lean_on(&mut wb.clone(), &all[0], "x.xlsx", &Workbook::new()).is_err());
        // It is in the file, and read again.
        let bytes = gridcraft_xlsx::write_xlsx(&wb).unwrap();
        let (back, _) = gridcraft_xlsx::read_xlsx(&bytes).unwrap();
        assert_eq!((books(&back).len(), cell(&back, "A2"), remembered(&back, &books(&back)[0]).len()), (2, "279".into(), 4));
        // The first broken off: its values stay, and the second has its number.
        let one = books(&wb)[0].clone();
        assert!(break_off(&mut wb, &one));
        assert_eq!((cell(&wb, "A1"), cell(&wb, "A2")), ("140".into(), "279".into()));
        assert_eq!(books(&wb).iter().map(Book::name).collect::<Vec<_>>(), ["Second book.xlsx"]);
        let f = |wb: &Workbook, at: &str| wb.sheets[0].cell(CellRef::parse(at).unwrap()).unwrap().formula.as_ref().map(|f| f.text.clone());
        assert_eq!((f(&wb, "A1"), f(&wb, "A2"), f(&wb, "C1")), (None, None, Some("[1]Data!A1".into())));
        let bytes = gridcraft_xlsx::write_xlsx(&wb).unwrap();
        if let Some(to) = std::env::var_os("FILE_VIEW_BOOKS") {
            std::fs::write(Path::new(&to).join("Broken.xlsx"), &bytes).unwrap();
        }
        let last = books(&wb)[0].clone();
        assert!(break_off(&mut wb, &last) && books(&wb).is_empty());
    }
}
