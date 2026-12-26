//! What a workbook says beside its cells, read and changed where it is kept: the picture behind a sheet, the views a person named, and where a sheet's text was read from. (Studio addition.)

use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef};
use gridcraft_model::{DefinedName, LineInfo, Preserved, PreservedPart, PreservedRel, PreservedXml, Sheet, SheetViewMode, Workbook};

use crate::patch::put;
use crate::whole::{BOOK, FRAME, Said, part};
use crate::xml::{self, El, esc_attr};

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn held(p: &mut Option<Arc<Preserved>>) -> &mut Preserved {
    Arc::make_mut(p.get_or_insert_default())
}

/// A name for a part no other kept one has.
fn free(p: &Preserved, make: impl Fn(usize) -> String) -> String {
    (1..).map(make).find(|n| !p.parts.iter().any(|x| x.name.eq_ignore_ascii_case(n))).unwrap_or_default()
}

fn next_id(p: &Preserved) -> String {
    (1..).map(|i| format!("rIdOwn{i}")).find(|n| !p.rels.iter().any(|r| r.id == *n)).unwrap_or_default()
}

// ---------------------------------------------------------------- the picture behind a sheet

/// The picture laid behind a sheet, over and over.
pub fn background(sheet: &Sheet) -> Option<Arc<[u8]>> {
    let p = sheet.preserved.as_deref()?;
    let el = xml::parse(p.elements.iter().find(|e| e.slot == "picture")?.xml.as_bytes()).ok()?;
    let rel = p.rels.iter().find(|r| Some(r.id.as_str()) == el.attr("id"))?;
    p.parts.iter().find(|x| x.name.eq_ignore_ascii_case(&rel.target)).map(|x| x.data.clone())
}

/// Lays a picture behind a sheet, in place of the one there; none takes it away.
pub fn set_background(sheet: &mut Sheet, picture: Option<(Vec<u8>, &str)>) {
    if picture.is_none() && background(sheet).is_none() {
        return;
    }
    let p = held(&mut sheet.preserved);
    for e in p.elements.iter().filter(|e| e.slot == "picture") {
        let id = xml::parse(e.xml.as_bytes()).ok().and_then(|e| e.attr("id").map(str::to_string));
        if let Some(at) = p.rels.iter().position(|r| Some(&r.id) == id.as_ref()) {
            let gone = p.rels.remove(at).target;
            if !p.rels.iter().any(|r| r.target == gone) {
                p.parts.retain(|x| x.name != gone);
            }
        }
    }
    p.elements.retain(|e| e.slot != "picture");
    if let Some((data, mime)) = picture {
        let end = match mime {
            "image/jpeg" => "jpeg",
            "image/gif" => "gif",
            "image/bmp" => "bmp",
            "image/tiff" => "tiff",
            _ => "png",
        };
        let (name, id) = (free(p, |i| format!("xl/media/background{i}.{end}")), next_id(p));
        p.elements.push(PreservedXml { slot: "picture".into(), xml: format!("<picture xmlns:r=\"{REL}\" r:id=\"{id}\"/>") });
        p.rels.push(PreservedRel { id, rel_type: format!("{REL}/image"), target: name.clone(), external: false });
        p.parts.push(PreservedPart { name, content_type: mime.into(), data: data.into(), rels: vec![] });
    }
}

// ---------------------------------------------------------------- the views a person named

/// The file's own word for a view: its name and its mark.
fn marks(wb: &Workbook) -> Vec<(String, String)> {
    let Some(said) = Said::book(wb) else { return vec![] };
    said.child("customWorkbookViews").into_iter().flat_map(|v| v.kids("customWorkbookView")).filter_map(|v| Some((v.attr("name")?.to_string(), v.attr("guid")?.to_string()))).collect()
}

pub fn views(wb: &Workbook) -> Vec<String> {
    marks(wb).into_iter().map(|v| v.0).collect()
}

/// The text kept in a slot, there to be changed.
fn slot<'a>(p: &'a mut Option<Arc<Preserved>>, slot: &str, root: &str) -> &'a mut String {
    let p = held(p);
    let at = p.elements.iter().position(|e| e.slot == slot).unwrap_or_else(|| {
        p.elements.push(PreservedXml { slot: slot.into(), xml: format!("<{root} xmlns=\"{NS}\" xmlns:r=\"{REL}\"></{root}>") });
        p.elements.len() - 1
    });
    &mut p.elements[at].xml
}

/// The list in a kept text with one view's entry taken out and another put in. None where nothing is left.
fn relist(raw: &mut String, list: &str, one: &str, guid: &str, new: &str) {
    let mut all: Vec<String> = vec![];
    if let Some((a, z)) = crate::patch::at(raw, &[list]) {
        let old = raw[a..z].to_string();
        all.extend(crate::kept::spans(&old).unwrap_or_default().into_iter().filter(|s| s.0 == one).map(|s| old[s.1..s.2].to_string()).filter(|x| !x.contains(guid)));
    }
    if !new.is_empty() {
        all.push(new.into());
    }
    // `put` says which names its own drawing words are of; these are the sheet's own.
    let whole = if all.is_empty() { String::new() } else { format!("<{list}>{}</{list}>", all.concat()) };
    let _ = put(raw, &[], &[list], &[], "");
    let end = raw.rfind("</").unwrap_or(raw.len());
    if raw.trim_end().ends_with("/>") && end == raw.len() {
        return;
    }
    raw.insert_str(end, &whole);
}

fn hidden_names(guid: &str) -> [String; 2] {
    let g = guid.trim_matches(['{', '}']).replace('-', "_");
    [format!("Z_{g}_.wvu.Rows"), format!("Z_{g}_.wvu.Cols")]
}

/// Takes a view out of the workbook.
pub fn drop_view(wb: &mut Workbook, name: &str) {
    let Some((_, guid)) = marks(wb).into_iter().find(|v| v.0.eq_ignore_ascii_case(name)) else { return };
    relist(slot(&mut wb.preserved, BOOK, "workbook"), "customWorkbookViews", "customWorkbookView", &guid, "");
    for s in &mut wb.sheets {
        if part(s.preserved.as_deref(), FRAME).is_some_and(|x| x.contains(&guid)) {
            relist(slot(&mut Arc::make_mut(s).preserved, FRAME, "worksheet"), "customSheetViews", "customSheetView", &guid, "");
        }
    }
    let g = guid.trim_matches(['{', '}']).replace('-', "_");
    wb.names.retain(|n| !n.name.contains(&g));
}

fn quoted(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}

/// Keeps how every sheet stands now under a name: its size, what is shown of it, what is frozen, the chosen cell, and the rows and columns hidden.
/// `size` is how large the sheet shown is now, in percent, where that is another than its file's.
pub fn save_view(wb: &mut Workbook, name: &str, size: Option<u16>) {
    drop_view(wb, name);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (name, marks(wb).len(), "a view").hash(&mut h);
    let a = h.finish();
    a.hash(&mut h);
    let b = h.finish();
    let guid = format!("{{{:08X}-{:04X}-4{:03X}-A{:03X}-{:012X}}}", (a >> 32) as u32, (a >> 16) as u16, a & 0xFFF, b >> 52, b & 0xFFFF_FFFF_FFFF);
    let entry = format!("<customWorkbookView name=\"{}\" guid=\"{guid}\" xWindow=\"0\" yWindow=\"0\" windowWidth=\"1400\" windowHeight=\"900\" activeSheetId=\"{}\"/>", esc_attr(name), wb.active_sheet + 1);
    relist(slot(&mut wb.preserved, BOOK, "workbook"), "customWorkbookViews", "customWorkbookView", &guid, &entry);
    let [rows, cols] = hidden_names(&guid);
    let mut names = vec![];
    let shown = wb.active_sheet;
    for (i, s) in wb.sheets.iter_mut().enumerate() {
        let mut x = format!("<customSheetView guid=\"{guid}\" scale=\"{}\"", size.filter(|_| i == shown).unwrap_or(s.zoom).clamp(10, 400));
        for (key, on, usual) in [("showGridLines", s.show_gridlines, true), ("showRowCol", s.show_headings, true), ("showFormulas", s.show_formulas, false), ("zeroValues", s.show_zeros, true)] {
            if on != usual {
                let _ = write!(x, " {key}=\"{}\"", u8::from(on));
            }
        }
        let runs = |lines: &std::collections::BTreeMap<u32, LineInfo>| {
            let mut out: Vec<(u32, u32)> = vec![];
            for (n, _) in lines.iter().filter(|(_, l)| l.hidden) {
                match out.last_mut() {
                    Some(l) if l.1 + 1 == *n => l.1 = *n,
                    _ => out.push((*n, *n)),
                }
            }
            out
        };
        for (key, name, lines, of_rows) in [("hiddenRows", &rows, &s.rows, true), ("hiddenColumns", &cols, &s.cols, false)] {
            let said: Vec<String> = runs(lines).into_iter().take(400).map(|(a, z)| format!("{}!{}", quoted(&s.name), if of_rows { format!("${}:${}", a + 1, z + 1) } else { format!("${}:${}", gridcraft_core::addr::col_to_letters(a), gridcraft_core::addr::col_to_letters(z)) })).collect();
            if !said.is_empty() {
                let _ = write!(x, " {key}=\"1\"");
                names.push(DefinedName { name: name.clone(), scope: Some(i), formula: said.join(","), comment: String::new(), hidden: true });
            }
        }
        if s.view != SheetViewMode::Normal {
            let _ = write!(x, " view=\"{}\"", s.view.as_str());
        }
        x.push('>');
        let at = s.view_active.a1();
        if let Some((r, c)) = s.freeze.filter(|f| *f != (0, 0)) {
            let pane = if r == 0 { "topRight" } else if c == 0 { "bottomLeft" } else { "bottomRight" };
            let split = |k: &str, n: u32| if n > 0 { format!(" {k}=\"{n}\"") } else { String::new() };
            let _ = write!(x, "<pane{}{} topLeftCell=\"{}\" activePane=\"{pane}\" state=\"frozen\"/><selection pane=\"{pane}\" activeCell=\"{at}\" sqref=\"{at}\"/>", split("xSplit", c), split("ySplit", r), CellRef::new(r, c).a1());
        } else {
            let _ = write!(x, "<selection activeCell=\"{at}\" sqref=\"{at}\"/>");
        }
        x.push_str("<pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/></customSheetView>");
        relist(slot(&mut Arc::make_mut(s).preserved, FRAME, "worksheet"), "customSheetViews", "customSheetView", &guid, &x);
    }
    wb.names.extend(names);
}

/// Puts every sheet as it stood when the view was kept. False where there is no such view.
pub fn show_view(wb: &mut Workbook, name: &str) -> bool {
    let Some((_, guid)) = marks(wb).into_iter().find(|v| v.0.eq_ignore_ascii_case(name)) else { return false };
    let at = Said::book(wb).and_then(|s| s.child("customWorkbookViews")?.kids("customWorkbookView").find(|v| v.attr("guid") == Some(&guid))?.attr_u32("activeSheetId"));
    let names = hidden_names(&guid);
    let said: Vec<[Option<String>; 2]> = (0..wb.sheets.len()).map(|i| names.each_ref().map(|n| wb.names.iter().find(|d| d.scope == Some(i) && d.name.eq_ignore_ascii_case(n)).map(|d| d.formula.clone()))).collect();
    for (s, lines) in wb.sheets.iter_mut().zip(said) {
        let Some(kept) = Said::sheet(s) else { continue };
        let Some(v) = kept.child("customSheetViews").and_then(|v| v.kids("customSheetView").find(|v| v.attr("guid") == Some(&guid))).cloned() else { continue };
        let s = Arc::make_mut(s);
        s.zoom = v.attr_u32("scale").unwrap_or(100).clamp(10, 400) as u16;
        (s.show_gridlines, s.show_headings, s.show_formulas, s.show_zeros) = (v.flag("showGridLines", true), v.flag("showRowCol", true), v.flag("showFormulas", false), v.flag("zeroValues", true));
        s.view = v.attr("view").and_then(SheetViewMode::parse).unwrap_or_default();
        let frozen = |p: &&El| matches!(p.attr("state"), Some("frozen" | "frozenSplit"));
        s.freeze = v.child("pane").filter(frozen).map(|p| (p.attr_f64("ySplit").unwrap_or(0.) as u32, p.attr_f64("xSplit").unwrap_or(0.) as u32)).filter(|f| *f != (0, 0));
        if let Some(c) = v.kids("selection").last().and_then(|x| x.attr("activeCell")).and_then(CellRef::parse) {
            s.view_active = c;
        }
        let [rows, cols] = lines.map(|l| l.unwrap_or_default().split(',').filter_map(|r| RangeRef::parse(&r.rsplit('!').next()?.replace('$', ""))).collect::<Vec<_>>());
        let put = |lines: &mut std::collections::BTreeMap<u32, LineInfo>, hid: Vec<(u32, u32)>| {
            lines.values_mut().for_each(|l| l.hidden = false);
            hid.into_iter().flat_map(|(a, z)| a..=z.min(a + 100_000)).for_each(|n| lines.entry(n).or_default().hidden = true);
        };
        put(&mut s.rows, rows.iter().map(|r| (r.start.row, r.end.row)).collect());
        put(&mut s.cols, cols.iter().map(|r| (r.start.col, r.end.col)).collect());
    }
    if let Some(i) = at.map(|i| i.saturating_sub(1) as usize).filter(|i| *i < wb.sheets.len()) {
        wb.active_sheet = i;
    }
    true
}

// ---------------------------------------------------------------- opened to be read

/// The workbook asks to be opened to be read alone.
pub fn read_only(wb: &Workbook) -> bool {
    Said::book(wb).is_some_and(|s| s.child("fileSharing").is_some_and(|f| f.flag("readOnlyRecommended", false)))
}

pub fn set_read_only(wb: &mut Workbook, on: bool) {
    if on == read_only(wb) {
        return;
    }
    let raw = slot(&mut wb.preserved, BOOK, "workbook");
    match crate::patch::at(raw, &["fileSharing"]) {
        Some((a, _)) => {
            let _ = crate::whole::set_attr(raw, a, "readOnlyRecommended", on.then_some("1"));
        }
        None => {
            if let Some(end) = raw.rfind("</") {
                raw.insert_str(end, "<fileSharing readOnlyRecommended=\"1\"/>");
            }
        }
    }
}

// ---------------------------------------------------------------- where a sheet's text was read from

/// Cells filled from a file of text, which can be read again.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub sheet: usize,
    pub name: String,
    pub file: String,
    /// What parts the columns: a comma, a semicolon, a tab, a space, or one of its own.
    pub mark: char,
    pub at: RangeRef,
}

const TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";

pub fn queries(wb: &Workbook) -> Vec<Query> {
    let said = |p: Option<&Arc<Preserved>>, end: &str| -> Vec<El> {
        let Some(p) = p else { return vec![] };
        p.rels.iter().filter(|r| r.rel_type.ends_with(end)).filter_map(|r| p.parts.iter().find(|x| x.name.eq_ignore_ascii_case(&r.target))).filter_map(|x| xml::parse(&x.data).ok()).collect()
    };
    let links = said(wb.preserved.as_ref(), "/connections");
    let mut out = vec![];
    for (i, s) in wb.sheets.iter().enumerate() {
        for q in said(s.preserved.as_ref(), "/queryTable") {
            let one = || {
                let (name, id) = (q.attr("name")?, q.attr("connectionId")?);
                let text = links.iter().flat_map(|l| l.kids("connection")).find(|c| c.attr("id") == Some(id))?.child("textPr")?;
                let mark = match text.attr("delimiter").and_then(|d| d.chars().next()) {
                    Some(c) => c,
                    None if text.flag("comma", false) => ',',
                    None if text.flag("semicolon", false) => ';',
                    None if text.flag("space", false) => ' ',
                    None => '\t',
                };
                let named = wb.names.iter().find(|n| n.scope == Some(i) && n.name.eq_ignore_ascii_case(name))?;
                let at = RangeRef::parse(&named.formula.rsplit('!').next()?.replace('$', ""))?;
                Some(Query { sheet: i, name: name.into(), file: text.attr("sourceFile")?.into(), mark, at })
            };
            out.extend(one());
        }
    }
    out
}

/// Says that cells were filled from a file: a connection of the workbook's, a table of the sheet's, and the cells by name, as Excel's own reading of a text does.
pub fn add_query(wb: &mut Workbook, q: &Query) {
    let link = {
        let p = held(&mut wb.preserved);
        let at = p.rels.iter().find(|r| r.rel_type.ends_with("/connections")).and_then(|r| p.parts.iter().position(|x| x.name.eq_ignore_ascii_case(&r.target)));
        let at = at.unwrap_or_else(|| {
            let id = next_id(p);
            p.rels.push(PreservedRel { id, rel_type: format!("{REL}/connections"), target: "xl/connections.xml".into(), external: false });
            p.parts.push(PreservedPart { name: "xl/connections.xml".into(), content_type: format!("{TYPES}connections+xml"), data: Arc::from(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<connections xmlns=\"{NS}\"></connections>").into_bytes()), rels: vec![] });
            p.parts.len() - 1
        });
        let raw = String::from_utf8_lossy(&p.parts[at].data).into_owned();
        let id = xml::parse(raw.as_bytes()).map(|e| e.kids("connection").filter_map(|c| c.attr_u32("id")).max().unwrap_or(0)).unwrap_or(0) + 1;
        let mark = match q.mark {
            '\t' => String::new(),
            ',' => " tab=\"0\" comma=\"1\"".into(),
            ';' => " tab=\"0\" semicolon=\"1\"".into(),
            ' ' => " tab=\"0\" space=\"1\"".into(),
            c => format!(" tab=\"0\" delimiter=\"{}\"", esc_attr(&c.to_string())),
        };
        // Excel mends a file whose connection does not say the columns.
        let fields = q.at.width().min(4096);
        let one = format!("<connection id=\"{id}\" name=\"{}\" type=\"6\" refreshedVersion=\"6\" background=\"1\" saveData=\"1\"><textPr codePage=\"65001\" sourceFile=\"{}\"{mark}><textFields count=\"{fields}\">{}</textFields></textPr></connection>", esc_attr(&q.name), esc_attr(&q.file), "<textField/>".repeat(fields as usize));
        let end = raw.rfind("</").unwrap_or(raw.len());
        p.parts[at].data = Arc::from(format!("{}{one}{}", &raw[..end], &raw[end..]).into_bytes());
        id
    };
    let Some(s) = wb.sheets.get_mut(q.sheet).map(Arc::make_mut) else { return };
    let title = s.name.clone();
    let p = held(&mut s.preserved);
    let (name, id) = (free(p, |i| format!("xl/queryTables/queryTable{i}.xml")), next_id(p));
    let table = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<queryTable xmlns=\"{NS}\" name=\"{}\" connectionId=\"{link}\" autoFormatId=\"16\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" applyFontFormats=\"1\" applyPatternFormats=\"1\" applyAlignmentFormats=\"0\" applyWidthHeightFormats=\"0\"/>", esc_attr(&q.name));
    p.rels.push(PreservedRel { id, rel_type: format!("{REL}/queryTable"), target: name.clone(), external: false });
    p.parts.push(PreservedPart { name, content_type: format!("{TYPES}queryTable+xml"), data: Arc::from(table.into_bytes()), rels: vec![] });
    wb.names.push(DefinedName { name: q.name.clone(), scope: Some(q.sheet), formula: place(&title, q.at), comment: String::new(), hidden: false });
}

/// The cells of a query, now that it was read again.
pub fn moved_query(wb: &mut Workbook, q: &Query) {
    let Some(title) = wb.sheets.get(q.sheet).map(|s| s.name.clone()) else { return };
    if let Some(n) = wb.names.iter_mut().find(|n| n.scope == Some(q.sheet) && n.name.eq_ignore_ascii_case(&q.name)) {
        n.formula = place(&title, q.at);
    }
}

fn place(sheet: &str, r: RangeRef) -> String {
    let one = |c: CellRef| format!("${}${}", gridcraft_core::addr::col_to_letters(c.col), c.row + 1);
    format!("{}!{}:{}", quoted(sheet), one(r.start), one(r.end))
}
