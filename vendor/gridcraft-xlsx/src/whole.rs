//! What a file says of its workbook, its sheets, its tables and its notes beside what the model holds, kept in the file's own words and written back with what is ours: the theme with its faces for every script, the window and the printer, the looks of a table's parts, the runs and the box of a note. Each is put back where it still belongs: whole where nothing it stands for has changed, else its parts that nobody changed. (Studio addition.)

use std::fmt::Write as _;
use std::sync::Arc;

use gridcraft_core::CellRef;
use gridcraft_model::{Comment, Preserved, PreservedPart, PreservedRel, PreservedXml, Sheet, Table, Theme, Workbook};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::kept::{children, spans, with};
use crate::passthrough::{map_rel_ids, raw_rels};
use crate::read::Ctx;
use crate::xml::{self, El, esc_attr};

pub const THEME: &str = "theme";
pub const STYLES: &str = "styles";
/// The workbook's own part and the two of the document, and a sheet's, without what is written anew whole.
pub const BOOK: &str = "book";
pub const CORE: &str = "core";
pub const APP: &str = "app";
pub const FRAME: &str = "frame";

// ---------------------------------------------------------------- words of a part

/// Whether an attribute is one of the marks a newer Excel tells its things apart by, which a part has to say an older one may pass over: what is written here does not say it.
fn is_mark(key: &[u8]) -> bool {
    let prefix = key.split(|b| *b == b':').next().unwrap_or(key);
    prefix.len() < key.len() && (prefix.starts_with(b"xr") || prefix == b"x14ac" || prefix == b"mc")
}

/// An element without such marks, inside too, for a place in a part that names the namespaces of its own.
pub fn bare(raw: &str) -> String {
    let named = |k: &[u8], v: &[u8]| {
        k == b"xmlns" && v == crate::write::NS_MAIN.as_bytes() || k == b"xmlns:r" && v == crate::write::NS_REL.as_bytes() || k.strip_prefix(b"xmlns:").is_some_and(|p| p.starts_with(b"xr") || p == b"x14ac" || p == b"mc" && !raw.contains("<mc:"))
    };
    unmarked(raw, &named)
}

/// The same for what is a part by itself.
fn bare_part(raw: &str) -> String {
    unmarked(raw, &|_, _| false)
}

fn unmarked(raw: &str, named: &dyn Fn(&[u8], &[u8]) -> bool) -> String {
    let clean = |e: &BytesStart<'_>| -> Option<BytesStart<'static>> {
        let mut out = BytesStart::new(String::from_utf8(e.name().as_ref().to_vec()).ok()?);
        for a in e.attributes().with_checks(false).flatten().filter(|a| !is_mark(a.key.as_ref()) && !named(a.key.as_ref(), &a.value)) {
            out.push_attribute(a);
        }
        Some(out)
    };
    let again = || -> Option<String> {
        let mut reader = Reader::from_str(raw);
        let mut writer = Writer::new(Vec::with_capacity(raw.len()));
        loop {
            match reader.read_event().ok()? {
                Event::Eof => break,
                Event::Start(e) => writer.write_event(Event::Start(clean(&e)?)).ok()?,
                Event::Empty(e) => writer.write_event(Event::Empty(clean(&e)?)).ok()?,
                ev => writer.write_event(ev).ok()?,
            }
        }
        String::from_utf8(writer.into_inner()).ok()
    };
    again().unwrap_or_else(|| raw.to_string())
}

/// The attributes of an element but those named, as they are written.
pub fn but(e: &El, known: &[&str]) -> String {
    e.attrs.iter().filter(|(k, _)| !known.contains(&k.as_str()) && !["uid", "Ignorable", "dyDescent", "knownFonts"].contains(&k.as_str())).fold(String::new(), |mut s, (k, v)| {
        let _ = write!(s, " {k}=\"{}\"", esc_attr(v));
        s
    })
}

fn text(bytes: &[u8]) -> Option<String> {
    String::from_utf8(xml::to_utf8(bytes).into_owned()).ok()
}

/// A sheet's part without its rows, which are most of it and are read by themselves.
pub fn frame(bytes: &[u8]) -> Option<String> {
    let data = xml::to_utf8(bytes);
    let all = std::str::from_utf8(&data).ok()?;
    let Some(at) = all.find("sheetData") else { return Some(all.to_string()) };
    let open = at + all[at..].find('>')? + 1;
    if all[..open].ends_with("/>") {
        return Some(all.to_string());
    }
    let end = all.rfind("sheetData>").filter(|z| *z > open)?;
    let shut = all[..end].rfind("</")?;
    Some(format!("{}{}", &all[..open], &all[shut..]))
}

/// The first element of a part with only some of what is in it, where there is any.
fn only(raw: &str, names: &[&str]) -> Option<String> {
    let from = root_at(raw)?;
    let raw = &raw[from..];
    let open = raw.find('>')?;
    let name = raw.get(1..)?.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next()?;
    if raw[..open].ends_with('/') {
        return None;
    }
    let inside: String = spans(raw)?.into_iter().filter(|(n, ..)| names.contains(&n.as_str())).map(|(_, a, z)| &raw[a..z]).collect();
    (!inside.is_empty()).then(||format!("{}{inside}</{name}>", &raw[..=open]))
}

/// Where the first element begins, past the declaration and what is said to people.
fn root_at(raw: &str) -> Option<usize> {
    let mut reader = Reader::from_str(raw);
    loop {
        let from = usize::try_from(reader.buffer_position()).ok()?;
        match reader.read_event().ok()? {
            Event::Start(_) | Event::Empty(_) => return Some(from),
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// A part's first element, without the marks: what is said before it goes.
pub fn part_text(raw: &str) -> Option<String> {
    Some(bare_part(&raw[root_at(raw)?..]))
}

/// Where an element stands in a text, by the names on the way to it.
pub fn find(raw: &str, way: &[&str]) -> Option<(usize, usize)> {
    let (mut a, mut z) = (root_at(raw)?, raw.len());
    for name in way {
        let (_, x, y) = spans(&raw[a..z])?.into_iter().find(|(n, ..)| n == name)?;
        (a, z) = (a + x, a + y);
    }
    Some((a, z))
}

/// An attribute of the element at `at` given another value, or taken out.
pub fn set_attr(raw: &mut String, at: usize, key: &str, value: Option<&str>) -> Option<()> {
    let end = at + raw[at..].find('>')?;
    let new = value.map(|v| format!(" {key}=\"{}\"", esc_attr(v))).unwrap_or_default();
    let mark = format!(" {key}=\"");
    if let Some(from) = raw[at..end].find(&mark).map(|i| i + at) {
        let to = from + mark.len() + raw[from + mark.len()..].find('"')? + 1;
        raw.replace_range(from..to, &new);
    } else if value.is_some() {
        let name = at + raw[at..].find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
        raw.insert_str(name, &new);
    }
    Some(())
}

// ---------------------------------------------------------------- the workbook's parts

fn held<'a>(p: Option<&'a Preserved>, slot: &str) -> Option<&'a PreservedPart> {
    p?.parts.iter().find(|q| q.content_type.is_empty() && q.name == slot)
}

pub fn part<'a>(p: Option<&'a Preserved>, slot: &str) -> Option<&'a str> {
    p?.elements.iter().find(|e| e.slot == slot).map(|e| e.xml.as_str())
}

fn hold(p: &mut Option<Arc<Preserved>>, slot: &str, data: Arc<[u8]>, rels: Vec<PreservedRel>) {
    Arc::make_mut(p.get_or_insert_default()).parts.push(PreservedPart { name: slot.into(), content_type: String::new(), data, rels });
}

fn put(p: &mut Option<Arc<Preserved>>, slot: impl Into<String>, xml: String) {
    Arc::make_mut(p.get_or_insert_default()).elements.push(PreservedXml { slot: slot.into(), xml });
}

/// Keeps a part of the workbook's under its slot: the theme as it is to the byte with the pictures it names, the others less what is written anew whole.
pub fn keep_part(cx: &mut Ctx<'_>, wb: &mut Workbook, part: &str, slot: &str) {
    let Ok(Some(bytes)) = cx.pkg.read(part) else { return };
    if slot == THEME {
        let rels = raw_rels(cx, part).unwrap_or_default();
        if !rels.is_empty() {
            let Some(mut kept) = cx.kept.take() else { return };
            let p = Arc::make_mut(wb.preserved.get_or_insert_default());
            let parts = kept.within(cx, p, &rels);
            cx.kept = Some(kept);
            match parts {
                Ok(parts) => p.parts.extend(parts),
                Err(why) => return cx.lost(format!("the pictures of the theme: {why}")),
            }
        }
        return hold(&mut wb.preserved, slot, Arc::from(bytes), rels);
    }
    let Some(all) = text(&bytes) else { return };
    let less = match slot {
        STYLES => only(&all, &["numFmts", "cellStyleXfs", "cellStyles", "dxfs", "tableStyles", "colors", "extLst"]),
        BOOK => only(&all, &["fileVersion", "fileSharing", "workbookPr", "bookViews", "workbookProtection", "functionGroups", "oleSize", "customWorkbookViews", "webPublishing", "fileRecoveryPr", "webPublishObjects", "calcPr", "extLst"]),
        _ => root_at(&all).map(|at| all[at..].to_string()),
    };
    if let Some(less) = less {
        put(&mut wb.preserved, slot, less);
    }
}

/// A part's words with what of them is written back as it is.
pub struct Said {
    root: El,
    raws: Vec<(String, String)>,
}

impl Said {
    fn new(raw: &str) -> Option<Said> {
        Some(Said { root: xml::parse(raw.as_bytes()).ok()?, raws: children(raw)? })
    }
    pub fn book(wb: &Workbook) -> Option<Said> {
        Said::new(part(wb.preserved.as_deref(), BOOK)?)
    }
    pub fn sheet(sheet: &Sheet) -> Option<Said> {
        Said::new(part(sheet.preserved.as_deref(), FRAME)?)
    }
    pub fn child(&self, name: &str) -> Option<&El> {
        self.root.child(name)
    }
    /// The first of these as it is, without the marks.
    pub fn raw(&self, name: &str) -> Option<String> {
        self.raws.iter().find(|(n, _)| n == name).map(|(_, x)| bare(x))
    }
    /// The extensions but those written here.
    fn exts(&self, but: &[&str]) -> String {
        let Some((_, list)) = self.raws.iter().find(|(n, _)| n == "extLst") else { return String::new() };
        let ours = |ext: &str| children(ext).unwrap_or_default().iter().any(|(n, _)| but.contains(&n.as_str()));
        children(list).unwrap_or_default().into_iter().filter(|(n, x)| n == "ext" && !ours(x)).map(|(_, x)| bare(&x)).collect()
    }
}

/// What a part of the document says, with ours in its place: `ours` are children by their names, one with nothing in it taken out, and `without` are never kept.
pub fn props(wb: &Workbook, slot: &str, ours: &[(&str, String)], without: &[&str]) -> Option<String> {
    let raw = part(wb.preserved.as_deref(), slot)?;
    let open = raw.find('>')?;
    let name = raw.get(1..)?.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next()?;
    let mut left: Vec<&(&str, String)> = ours.iter().collect();
    let mut inside = String::new();
    if !raw[..open].ends_with('/') {
        for (n, a, z) in spans(raw)? {
            if without.contains(&n.as_str()) {
                continue;
            }
            match left.iter().position(|(o, _)| o.rsplit(':').next() == Some(n.as_str())) {
                Some(i) => {
                    let (_, new) = left.remove(i);
                    let same = xml::parse(raw[a..z].as_bytes()).ok().zip(xml::parse(with(new, &vec![("xmlns:dc".into(), "d".into()), ("xmlns:cp".into(), "c".into())]).as_bytes()).ok()).is_some_and(|(a, b)| a.text == b.text);
                    inside.push_str(if same { &raw[a..z] } else { new });
                }
                None => inside.push_str(&raw[a..z]),
            }
        }
    }
    left.iter().for_each(|(_, new)| inside.push_str(new));
    Some(format!("{}>{inside}</{name}>", raw[..open].trim_end_matches('/')))
}

// ---------------------------------------------------------------- the theme

/// The theme's part: the file's to the byte while it says what the model holds, and else the file's with what was changed.
pub fn theme(wb: &Workbook) -> Vec<u8> {
    let anew = || crate::theme::write_theme(&wb.theme).into_bytes();
    let Some(p) = held(wb.preserved.as_deref(), THEME) else { return anew() };
    let Ok(root) = xml::parse(&p.data) else { return anew() };
    let was = crate::theme::read_theme(&root);
    if was == wb.theme {
        return p.data.to_vec();
    }
    text(&p.data).and_then(|raw| rethemed(raw, &was, &wb.theme)).map_or_else(anew, String::into_bytes)
}

/// What the theme's part refers to, by the names its files are given.
pub fn theme_rels(wb: &Workbook) -> &[PreservedRel] {
    held(wb.preserved.as_deref(), THEME).map_or(&[], |p| p.rels.as_slice())
}

fn rethemed(mut raw: String, was: &Theme, now: &Theme) -> Option<String> {
    let set = |raw: &mut String, way: &[&str], key: &str, value: Option<&str>| {
        let (at, _) = find(raw, way)?;
        set_attr(raw, at, key, value)
    };
    for (slot, i) in crate::theme::SLOTS {
        if was.colors[i] != now.colors[i] {
            let (a, z) = find(&raw, &["themeElements", "clrScheme", slot])?;
            let name = raw[a + 1..].split(|c: char| c.is_whitespace() || c == '>' || c == '/').next()?.to_string();
            let prefix = name.rsplit_once(':').map_or(String::new(), |(p, _)| format!("{p}:"));
            raw.replace_range(a..z, &format!("<{name}><{prefix}srgbClr val=\"{:06X}\"/></{name}>", now.colors[i] & 0xFF_FFFF));
        }
    }
    if was.colors != now.colors {
        set(&mut raw, &["themeElements", "clrScheme"], "name", Some(&now.name))?;
    }
    for (font, a, b) in [("majorFont", &was.major_font, &now.major_font), ("minorFont", &was.minor_font, &now.minor_font)] {
        if a != b {
            let way = ["themeElements", "fontScheme", font, "latin"];
            set(&mut raw, &way, "typeface", Some(b))?;
            // It is a measure of the face that was.
            set(&mut raw, &way, "panose", None)?;
        }
    }
    if (&was.major_font, &was.minor_font) != (&now.major_font, &now.minor_font) {
        set(&mut raw, &["themeElements", "fontScheme"], "name", Some(&now.minor_font))?;
    }
    if was.name != now.name {
        set(&mut raw, &[], "name", Some(&now.name))?;
    }
    Some(raw)
}

// ---------------------------------------------------------------- a sheet

/// Keeps of a sheet's part what the model does not say of it.
pub fn keep_sheet(cx: &mut Ctx<'_>, part: &str, frame: &str, sheet: &mut Sheet) {
    const KEPT: [&str; 16] = ["sheetPr", "sheetViews", "sheetFormatPr", "sheetCalcPr", "sheetProtection", "scenarios", "sortState", "dataConsolidate", "customSheetViews", "phoneticPr", "pageSetup", "customProperties", "cellWatches", "ignoredErrors", "webPublishItems", "extLst"];
    if let Some(less) = only(frame, &KEPT) {
        put(&mut sheet.preserved, FRAME, less);
    }
    let Some(all) = children(&frame[root_at(frame).unwrap_or(0)..]) else { return };
    let rels = raw_rels(cx, part).unwrap_or_default();
    // What refers to files of its own: the pictures of the headers, what a program put by.
    for (name, raw) in all.iter().filter(|(n, _)| matches!(n.as_str(), "legacyDrawingHF" | "customProperties" | "customSheetViews")) {
        let mut roots: Vec<PreservedRel> = vec![];
        let known = map_rel_ids(raw, &mut |id| {
            roots.push(rels.iter().find(|r| r.id == id)?.clone());
            Some(id.to_string())
        });
        if known.is_none() {
            cx.lost(format!("{name} of \"{}\"", sheet.name));
            continue;
        }
        if name == "customSheetViews" && roots.is_empty() {
            continue;
        }
        let Some(mut kept) = cx.kept.take() else { return };
        let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
        let parts = kept.within(cx, p, &roots);
        cx.kept = Some(kept);
        match parts {
            Ok(parts) => {
                p.parts.extend(parts);
                for r in roots {
                    if !p.rels.iter().any(|x| x.id == r.id) {
                        p.rels.push(r);
                    }
                }
                if name == "legacyDrawingHF" {
                    put(&mut sheet.preserved, name.clone(), raw.clone());
                }
            }
            Err(why) => cx.lost(format!("{name} of \"{}\": {why}", sheet.name)),
        }
    }
    // Each by all the model says of it: the same thing later is the same words.
    for (name, raw) in &all {
        let Ok(el) = xml::parse(raw.as_bytes()) else { continue };
        match name.as_str() {
            "autoFilter" => {
                if let Some(af) = &sheet.autofilter {
                    let slot = format!("filter:{af:?}@");
                    put(&mut sheet.preserved, slot, bare(raw));
                }
            }
            "dataValidations" => {
                for (_, one) in children(raw).unwrap_or_default() {
                    if let Some(v) = xml::parse(one.as_bytes()).ok().and_then(|e| crate::sheet_read::read_validation(&e)) {
                        put(&mut sheet.preserved, format!("rule-of-entry:{v:?}@"), bare(&one));
                    }
                }
            }
            "hyperlinks" => {
                for h in el.kids("hyperlink") {
                    let more = but(h, &["ref", "id", "location", "tooltip"]);
                    if let Some(c) = h.attr("ref").and_then(gridcraft_core::RangeRef::parse).filter(|_| !more.is_empty())
                        && let Some(link) = sheet.hyperlinks.get(&c.start)
                    {
                        let slot = format!("link:{link:?}@{}", c.start.a1());
                        put(&mut sheet.preserved, slot, more);
                    }
                }
            }
            _ => {}
        }
    }
}

/// What was read of a sheet's things, each by all the model says of it, with the cells it was read of.
#[derive(Default)]
pub struct Were<'a>(std::collections::HashMap<&'a str, Vec<(&'a str, &'a str)>>);

impl<'a> Were<'a> {
    pub fn of(sheet: &'a Sheet) -> Were<'a> {
        let mut all: std::collections::HashMap<&str, Vec<(&str, &str)>> = Default::default();
        for e in sheet.preserved.iter().flat_map(|p| &p.elements).filter(|e| e.slot.contains('@')) {
            if let Some((what, cell)) = e.slot.rsplit_once('@') {
                all.entry(what).or_default().push((cell, &e.xml));
            }
        }
        Were(all)
    }
    /// The words of a thing the model says the same of still: those read of this cell, or of any.
    pub fn same(&self, kind: &str, now: &impl std::fmt::Debug, cell: Option<CellRef>) -> Option<&'a str> {
        let all = self.0.get(format!("{kind}:{now:?}").as_str())?;
        let here = cell.map(|c| c.a1());
        all.iter().find(|(c, _)| here.as_deref() == Some(*c)).or(all.first()).map(|(_, x)| *x)
    }
}

impl Said {
    /// The scenarios as the file had them.
    pub fn scenarios(&self) -> Option<Vec<gridcraft_model::Scenario>> {
        let raw = self.raw("scenarios")?;
        let x = crate::xml::parse(raw.as_bytes()).ok()?;
        Some(crate::sheet_read::scenarios(&x))
    }
}

/// What a copy of a sheet keeps of this: not the name its macros know it by, nor what is one sheet's alone.
pub fn copied(raw: &str) -> String {
    let mut out = only(raw, &["sheetPr", "sheetViews", "sheetFormatPr", "sheetCalcPr", "sheetProtection", "scenarios", "sortState", "phoneticPr", "pageSetup", "ignoredErrors"]).unwrap_or_default();
    if let Some((at, _)) = find(&out, &["sheetPr"]) {
        let _ = set_attr(&mut out, at, "codeName", None);
    }
    out
}

/// The extensions of a sheet that are not written here.
pub fn sheet_exts(said: Option<&Said>) -> String {
    said.map(|s| s.exts(&["sparklineGroups", "conditionalFormattings", "dataValidations", "slicerList", "timelineRefs"])).unwrap_or_default()
}

/// The extensions of the workbook that are not written here.
pub fn book_exts(said: Option<&Said>) -> String {
    said.map(|s| s.exts(&["slicerCaches", "timelineCacheRefs"])).unwrap_or_default()
}

// ---------------------------------------------------------------- tables

/// A table without the number it is known by, which a save gives anew.
fn unnumbered(t: &Table) -> Table {
    Table { id: 0, ..t.clone() }
}

/// Keeps a table's part, with what it refers to: the query it is filled by.
pub fn keep_table(cx: &mut Ctx<'_>, part: &str, t: &Table, sheet: &mut Sheet) {
    let Some(raw) = cx.pkg.read(part).ok().flatten().and_then(|b| text(&b)) else { return };
    let Some(at) = root_at(&raw) else { return };
    put(&mut sheet.preserved, format!("table:{}", t.name), raw[at..].to_string());
    put(&mut sheet.preserved, format!("table-was:{}", t.name), format!("{:?}", unnumbered(t)));
    if let Err(why) = crate::kept::chart_rels(cx, part, sheet, format!("table:{}", t.name)) {
        cx.lost(format!("what the table \"{}\" is filled by: {why}", t.name));
    }
}

/// A table's part as it was read, under the number and the name it has now, where nothing the model says of it changed.
pub fn table(sheet: &Sheet, t: &Table, id: u32, name: &str) -> Option<String> {
    let p = sheet.preserved.as_ref()?;
    let of = |slot: String| p.elements.iter().find(|e| e.slot == slot).map(|e| e.xml.as_str());
    if of(format!("table-was:{}", t.name))? != format!("{:?}", unnumbered(t)) || name != t.name {
        return None;
    }
    let mut raw = bare_part(of(format!("table:{}", t.name))?);
    set_attr(&mut raw, 0, "id", Some(&id.to_string()))?;
    Some(raw)
}

/// What a changed table's part says that is not written of it: of the table, of a column by its name, and its last extensions.
pub struct TableSaid(Option<El>, String);

impl TableSaid {
    pub fn of(sheet: &Sheet, t: &Table) -> TableSaid {
        let raw = sheet.preserved.as_ref().and_then(|p| p.elements.iter().find(|e| e.slot == format!("table:{}", t.name))).map(|e| e.xml.as_str());
        let ext = raw.and_then(children).and_then(|all| all.into_iter().find(|(n, _)| n == "extLst")).map(|(_, x)| bare(&x)).unwrap_or_default();
        TableSaid(raw.and_then(|x| xml::parse(x.as_bytes()).ok()), ext)
    }
    pub fn attrs(&self) -> String {
        self.0.as_ref().map(|e| but(e, &["id", "name", "displayName", "ref", "headerRowCount", "totalsRowCount", "totalsRowShown"])).unwrap_or_default()
    }
    pub fn column(&self, name: &str) -> String {
        let one = self.0.as_ref().and_then(|e| e.child("tableColumns")).and_then(|c| c.kids("tableColumn").find(|c| c.attr("name").map(xml::decode_xstring).as_deref() == Some(name)));
        one.map(|e| but(e, &["id", "name", "totalsRowFunction", "totalsRowLabel"])).unwrap_or_default()
    }
    pub fn ext(&self) -> &str {
        &self.1
    }
}

// ---------------------------------------------------------------- notes

fn note_key(c: &Comment) -> (&str, &str) {
    (&c.author, &c.text)
}

/// Keeps the runs of a sheet's notes, each by what it says and who says it.
pub fn keep_notes(raw: &str, x: &El, sheet: &mut Sheet) {
    let list = |raw: &str, name: &str| children(raw).unwrap_or_default().into_iter().filter(|(n, _)| n == name).map(|(_, x)| x).collect::<Vec<_>>();
    let Some(at) = root_at(raw) else { return };
    let Some(all) = list(&raw[at..], "commentList").pop() else { return };
    let cells = x.child("commentList").map(|l| l.kids("comment").map(|c| c.attr("ref").and_then(CellRef::parse)).collect::<Vec<_>>()).unwrap_or_default();
    for (cell, one) in cells.into_iter().zip(list(&all, "comment")) {
        let Some((cell, c)) = cell.and_then(|c| Some((c, sheet.comments.get(&c)?))) else { continue };
        if let Some(words) = list(&one, "text").pop() {
            let slot = format!("note:{:?}@{}", note_key(c), cell.a1());
            put(&mut sheet.preserved, slot, bare(&words));
        }
    }
}

/// Keeps the boxes the notes are shown in: how large, where from their cells, and in which colors.
pub fn keep_boxes(vml: &str, sheet: &mut Sheet) {
    for (a, z) in crate::passthrough::shape_spans(vml) {
        let raw = &vml[a..z];
        if !raw.contains("ObjectType=\"Note\"") || raw.contains("o:relid") {
            continue;
        }
        let num = |k: &str| inner(raw, k)?.trim().parse::<u32>().ok();
        let Some(cell) = num("x:Row").zip(num("x:Column")).map(|(r, c)| CellRef::new(r, c)) else { continue };
        let Some(c) = sheet.comments.get(&cell) else { continue };
        let slot = format!("note-box:{:?}@{}", note_key(c), cell.a1());
        put(&mut sheet.preserved, slot, raw.to_string());
    }
}

fn inner<'a>(raw: &'a str, name: &str) -> Option<&'a str> {
    let a = raw.find(&format!("<{name}>"))? + name.len() + 2;
    let z = a + raw[a..].find(&format!("</{name}>"))?;
    Some(&raw[a..z])
}

pub fn note<'a>(were: &Were<'a>, cell: CellRef, c: &Comment) -> Option<&'a str> {
    were.same("note", &note_key(c), Some(cell))
}

/// A note's box as it was read, about the cell it is on now.
pub fn note_box(were: &Were<'_>, cell: CellRef, c: &Comment, id: u64) -> Option<String> {
    let mut raw = were.same("note-box", &note_key(c), Some(cell))?.to_string();
    let was = CellRef::new(inner(&raw, "x:Row")?.trim().parse().ok()?, inner(&raw, "x:Column")?.trim().parse().ok()?);
    let put = |raw: &mut String, name: &str, with: &str| {
        let from = raw.find(&format!("<{name}>"))? + name.len() + 2;
        let to = from + raw[from..].find(&format!("</{name}>"))?;
        raw.replace_range(from..to, with);
        Some(())
    };
    if was != cell {
        let at: Vec<i64> = inner(&raw, "x:Anchor")?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let [c0, dx0, r0, dy0, c1, dx1, r1, dy1] = at[..] else { return None };
        let (dc, dr) = (i64::from(cell.col) - i64::from(was.col), i64::from(cell.row) - i64::from(was.row));
        let on = |n: i64, by: i64| (n + by).max(0);
        put(&mut raw, "x:Anchor", &format!("{}, {dx0}, {}, {dy0}, {}, {dx1}, {}, {dy1}", on(c0, dc), on(r0, dr), on(c1, dc), on(r1, dr)))?;
        put(&mut raw, "x:Row", &cell.row.to_string())?;
        put(&mut raw, "x:Column", &cell.col.to_string())?;
    }
    if raw.contains("<x:Visible") != c.visible {
        if c.visible {
            let at = raw.find("</x:ClientData>")?;
            raw.insert_str(at, "<x:Visible/>");
        } else {
            raw = raw.replace("<x:Visible/>", "").replace("<x:Visible></x:Visible>", "");
        }
        raw = if c.visible { raw.replace("visibility:hidden", "visibility:visible") } else { raw.replace("visibility:visible", "visibility:hidden") };
    }
    set_attr(&mut raw, 0, "id", Some(&format!("_x0000_s{id}")))?;
    set_attr(&mut raw, 0, "o:spid", None)?;
    set_attr(&mut raw, 0, "type", Some("#_x0000_t202"))?;
    Some(raw)
}

/// A thread by all it says.
fn thread_key(c: &Comment) -> impl std::fmt::Debug + use<'_> {
    (&c.author, &c.text, &c.replies, c.resolved, &c.dates)
}

/// Keeps the threads as they are written: whom they name, and the ids of who wrote them.
pub fn keep_threads(raw: &str, sheet: &mut Sheet) {
    let Some(at) = root_at(raw) else { return };
    let mut of: Vec<(String, CellRef, String)> = vec![];
    for (_, one) in children(&raw[at..]).unwrap_or_default() {
        let Ok(el) = xml::parse(one.as_bytes()) else { continue };
        match el.attr("parentId") {
            Some(p) => {
                if let Some(t) = of.iter_mut().find(|t| t.0 == p) {
                    t.2.push_str(&one);
                }
            }
            None => {
                if let Some((id, c)) = el.attr("id").zip(el.attr("ref").and_then(CellRef::parse)) {
                    of.push((id.to_string(), c, one));
                }
            }
        }
    }
    for (_, cell, all) in of {
        if let Some(c) = sheet.comments.get(&cell) {
            let slot = format!("thread:{:?}@{}", thread_key(c), cell.a1());
            put(&mut sheet.preserved, slot, all);
        }
    }
}

/// A thread as it was read, on the cell it is on now, with the ids in it: the thread's first.
pub fn thread(were: &Were<'_>, cell: CellRef, c: &Comment) -> Option<(String, Vec<String>)> {
    let raw = were.same("thread", &thread_key(c), Some(cell))?;
    let all = format!("<all>{raw}</all>");
    let ids: Vec<String> = xml::parse(all.as_bytes()).ok()?.children.iter().filter_map(|t| t.attr("id").map(str::to_string)).collect();
    let mut out = String::new();
    for (_, a, z) in spans(&all)? {
        let mut one = all[a..z].to_string();
        set_attr(&mut one, 0, "ref", Some(&cell.a1()))?;
        out.push_str(&one);
    }
    (ids.len() == c.replies.len() + 1).then_some((out, ids))
}

/// Keeps who wrote the threads, each by the name shown.
pub fn keep_persons(x: &El, wb: &mut Workbook) {
    for p in x.kids("person") {
        if let Some(name) = p.attr("displayName") {
            put(&mut wb.preserved, format!("person:{name}"), but(p, &["displayName"]));
        }
    }
}

/// The ids of those who wrote, and what else the file says of them.
pub fn persons(wb: &Workbook) -> Vec<(String, String, String)> {
    let all = wb.preserved.iter().flat_map(|p| &p.elements).filter_map(|e| Some((e.slot.strip_prefix("person:")?, &e.xml)));
    all.filter_map(|(name, more)| {
        let id = xml::parse(format!("<p{more}/>").as_bytes()).ok()?.attr("id")?.to_string();
        Some((name.to_string(), id, more.clone()))
    })
    .collect()
}
