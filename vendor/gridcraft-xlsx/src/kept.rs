//! What a file has that the model does not say, kept as it was written and put back where nobody touched it: an object of a drawing with all its looks, one the model has no place for (a group, a diagram, a linked picture), a sheet that is a chart, a rule's and a small chart's newer looks, words of several looks in one cell. (Studio addition.)

use std::collections::HashMap;
use std::sync::Arc;

use gridcraft_core::{CellRef, Value};
use gridcraft_model::{Anchor, CfRule, Color, Font, Preserved, PreservedPart, PreservedRel, PreservedXml, Shape, ShapeKind, Sheet, Sparkline, Underline, VertAlign, Workbook};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::package::normalize;
use crate::passthrough::map_rel_ids;
use crate::read::Ctx;
use crate::xml::{self, El, esc, esc_attr};

/// The namespaces an element names, as they are written.
type Decls = Vec<(String, String)>;

/// Those the first element of `text` has.
pub fn decls(text: &str) -> Decls {
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                return e
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .filter(|a| a.key.as_ref() == b"xmlns" || a.key.as_ref().starts_with(b"xmlns:"))
                    .filter_map(|a| Some((std::str::from_utf8(a.key.as_ref()).ok()?.to_string(), std::str::from_utf8(&a.value).ok()?.to_string())))
                    .filter(|(_, v)| !v.contains('"'))
                    .collect();
            }
            Ok(Event::Eof) | Err(_) => return vec![],
            _ => {}
        }
    }
}

/// An element with the namespaces it stood under, but those it names itself.
pub fn with(frag: &str, under: &Decls) -> String {
    let own = decls(frag);
    let Some(end) = frag.char_indices().skip(1).find(|(_, c)| c.is_whitespace() || *c == '/' || *c == '>').map(|(i, _)| i) else { return frag.to_string() };
    let add: String = under.iter().filter(|(k, _)| !own.iter().any(|(o, _)| o == k)).map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
    format!("{}{add}{}", &frag[..end], &frag[end..])
}

/// Where each child of the first element stands in `text`, with its name.
pub fn spans(text: &str) -> Option<Vec<(String, usize, usize)>> {
    let mut reader = Reader::from_str(text);
    let mut out = vec![];
    let mut inside = false;
    loop {
        let from = usize::try_from(reader.buffer_position()).ok()?;
        match reader.read_event().ok()? {
            Event::Eof => return None,
            Event::Start(_) if !inside => inside = true,
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                reader.read_to_end(e.name()).ok()?;
                out.push((name, from, usize::try_from(reader.buffer_position()).ok()?));
            }
            Event::Empty(e) if inside => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                out.push((name, from, usize::try_from(reader.buffer_position()).ok()?));
            }
            Event::Empty(_) | Event::End(_) => return Some(out),
            _ => {}
        }
    }
}

/// The children of the first element of `text`, each by its name and as it is written, standing by itself.
pub fn children(text: &str) -> Option<Vec<(String, String)>> {
    let under = decls(text);
    Some(spans(text)?.into_iter().map(|(name, a, z)| (name, with(&text[a..z], &under))).collect())
}

fn element<'a>(sheet: &'a Sheet, slot: &str) -> Option<&'a str> {
    sheet.preserved.as_ref()?.elements.iter().find(|e| e.slot == slot).map(|e| e.xml.as_str())
}

fn put(p: &mut Option<Arc<Preserved>>, slot: String, xml: String) {
    Arc::make_mut(p.get_or_insert_default()).elements.push(PreservedXml { slot, xml });
}

/// The ids of what an element refers to.
fn ids(raw: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    map_rel_ids(raw, &mut |id| {
        out.push(id.to_string());
        Some(id.to_string())
    })
    .ok_or("its XML is damaged")?;
    Ok(out)
}

// ---------------------------------------------------------------- objects of a drawing

pub fn slot(id: u32) -> String {
    format!("object:{id}")
}

/// The ids by which a diagram names the definitions of its layout, its style and its colors. They may be of nothing: Excel then draws it by its own definition, which it knows by the name in the diagram's data.
fn defined(raw: &str) -> Vec<(&'static str, String)> {
    if !raw.contains("drawingml/2006/diagram") {
        return vec![];
    }
    ["lo", "qs", "cs"].into_iter().filter_map(|k| Some((k, raw.split(&format!(":{k}=\"")).nth(1)?.split('"').next()?.to_string()))).collect()
}

/// An object kept in `at`, with all it refers to but `main`, which is written anew: a picture's own file, a chart.
pub fn object(cx: &mut Ctx<'_>, sheet: &mut Sheet, rels: &[PreservedRel], raw: &str, main: Option<&str>, at: String) -> Result<(), String> {
    let mut roots = vec![];
    for id in ids(raw)? {
        if main == Some(id.as_str()) || roots.iter().any(|r: &PreservedRel| r.id == id) {
            continue;
        }
        match rels.iter().find(|r| r.id == id) {
            Some(r) => roots.push(r.clone()),
            None if defined(raw).iter().any(|d| d.1 == id) => {}
            None => return Err("it refers to nothing".into()),
        }
    }
    // A diagram's drawing is named inside its data.
    if raw.contains("drawingml/2006/diagram") {
        roots.extend(rels.iter().filter(|r| r.rel_type.ends_with("/diagramDrawing")).cloned());
    }
    let mut kept = cx.kept.take().ok_or("nothing is kept of this file")?;
    let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
    let parts = kept.within(cx, p, &roots);
    cx.kept = Some(kept);
    p.parts.extend(parts?);
    for r in roots {
        if !p.package_rels.iter().any(|x| x.id == r.id) {
            p.package_rels.push(r);
        }
    }
    p.elements.push(PreservedXml { slot: at, xml: raw.to_string() });
    Ok(())
}

fn file_mark(data: &[u8]) -> String {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::hash::DefaultHasher::new();
    data.hash(&mut h);
    format!("{}:{:x}", data.len(), h.finish())
}

/// Which file a picture has, where a finer one is drawn beside it: with another in its place the finer one is of the picture it was.
pub fn mark_file(sheet: &mut Sheet, id: u32) {
    if raw(sheet, id).is_some_and(|x| x.contains("svgBlip")) {
        if let Some(mark) = sheet.images.iter().find(|i| i.id == id).map(|i| file_mark(&i.data)) {
            put(&mut sheet.preserved, format!("file:{id}"), mark);
        }
    }
}

pub fn same_file(sheet: &Sheet, of: &gridcraft_model::Image) -> bool {
    element(sheet, &format!("file:{}", of.id)).is_none_or(|mark| mark == file_mark(&of.data))
}

/// An object of a drawing the model has no place for, as a shape of the one kind no file is read as: it has the object's place, which goes with the rows and the columns as the others' do, and is not drawn. What it is stands under its id.
pub fn stranger(id: u32, anchor: Anchor) -> Shape {
    Shape { id, kind: ShapeKind::Icon, anchor, fill: Color::Auto, line: Color::Auto, text: String::new(), format: Default::default() }
}

pub fn is_stranger(shape: &Shape) -> bool {
    shape.kind == ShapeKind::Icon && shape.text.is_empty()
}

/// What a sheet's drawing refers to by the ids it had.
pub fn drawing_rels(sheet: &Sheet) -> &[PreservedRel] {
    sheet.preserved.as_ref().map_or(&[], |p| &p.package_rels)
}

/// An object as its file has it, by its id, where it is one.
pub fn raw(sheet: &Sheet, id: u32) -> Option<&str> {
    element(sheet, &slot(id))
}

/// Its ids made those they are written with: `main` is the picture's or the chart's.
pub fn again(sheet: &Sheet, raw: &str, main: Option<(&str, &str)>) -> Option<String> {
    let have = drawing_rels(sheet);
    let defined = defined(raw);
    map_rel_ids(raw, &mut |id| match main {
        Some((was, now)) if was == id => Some(now.to_string()),
        _ if have.iter().any(|r| r.id == id) => Some(id.to_string()),
        // Of nothing, and of no other part by chance.
        _ => defined.iter().find(|d| d.1 == id).map(|d| format!("rIdOwn-{}", d.0)),
    })
}

/// The same object at another place: `open` and `close` are the anchor there, written with `xdr:`.
pub fn moved(raw: &str, open: &str, close: &str) -> Option<String> {
    let name = raw.get(1..)?.split(|c: char| c.is_whitespace() || c == '>').next()?;
    let prefix = name.split_once(':').map_or(String::new(), |(p, _)| format!("{p}:"));
    let body: String = spans(raw)?.into_iter().filter(|(n, ..)| !matches!(n.as_str(), "from" | "to" | "pos" | "ext")).map(|(_, a, z)| &raw[a..z]).collect();
    Some(format!("{}{body}{}", with(&open.replace("xdr:", &prefix), &decls(raw)), close.replace("xdr:", &prefix)))
}

/// A picture's words for who cannot see it, put in its place.
pub fn said(raw: &str, alt: &str) -> Option<String> {
    let at = raw.find("cNvPr ")? + "cNvPr".len();
    let end = at + raw[at..].find('>')?;
    let mut tag = raw[at..end].to_string();
    if let Some(a) = tag.find(" descr=\"") {
        let z = a + 8 + tag[a + 8..].find('"')? + 1;
        tag.replace_range(a..z, "");
    }
    Some(format!("{} descr=\"{}\"{tag}{}", &raw[..at], esc_attr(alt), &raw[end..]))
}

/// The largest number an object is known by in what is put back, for the others to come after it.
pub fn last_id<'a>(raws: impl Iterator<Item = &'a str>) -> usize {
    raws.flat_map(|x| x.split("cNvPr ").skip(1)).filter_map(|t| t.split('>').next()?.split(" id=\"").nth(1).or_else(|| t.strip_prefix("id=\""))?.split('"').next()?.parse().ok()).filter(|n: &usize| *n < 1 << 30).max().unwrap_or(0)
}

// ---------------------------------------------------------------- a sheet that is a chart

/// A sheet that is a chart, as one with the chart on it and no cells: it has a name and a place among the others, is drawn, and goes back as what it was for as long as nothing is written in its cells.
pub fn chartsheet(cx: &mut Ctx<'_>, part: &str, sheet: &mut Sheet) -> Result<(), String> {
    let bytes = cx.pkg.read(part).map_err(|e| e.to_string())?.ok_or("it is missing")?;
    let text = String::from_utf8(xml::to_utf8(&bytes).into_owned()).map_err(|e| e.to_string())?;
    let root = xml::parse(text.as_bytes()).map_err(|e| e.to_string())?;
    let rels = crate::passthrough::raw_rels(cx, part)?;
    let id = root.child("drawing").and_then(|d| d.attr("id")).ok_or("it has no chart")?.to_string();
    let target = rels.iter().find(|r| r.id == id && !r.external).ok_or("it has no chart")?.target.clone();
    (sheet.show_gridlines, sheet.show_headings) = (false, false);
    crate::drawing::read_drawing(cx, &target, sheet).map_err(|e| e.to_string())?;
    let from = text.find("?>").map_or(0, |i| i + 2);
    let raw = text[from..].trim_start().to_string();
    let mut others = vec![];
    for other in ids(&raw)?.into_iter().filter(|x| *x != id) {
        others.push(rels.iter().find(|r| r.id == other).ok_or("it refers to nothing")?.clone());
    }
    let mut kept = cx.kept.take().ok_or("nothing is kept of this file")?;
    let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
    let parts = kept.within(cx, p, &others);
    cx.kept = Some(kept);
    p.parts.extend(parts?);
    p.rels.extend(others);
    p.elements.push(PreservedXml { slot: "chartsheet".into(), xml: raw });
    p.elements.push(PreservedXml { slot: "chartsheet-drawing".into(), xml: id });
    Ok(())
}

/// The sheet's own words and the id of its drawing, where it is a chart still.
pub fn as_chartsheet(sheet: &Sheet) -> Option<(&str, &str)> {
    let (raw, id) = (element(sheet, "chartsheet")?, element(sheet, "chartsheet-drawing")?);
    let bare = sheet.cells.iter().all(|(_, c)| c.value.is_empty() && c.formula.is_none());
    (bare && !(sheet.charts.is_empty() && sheet.shapes.is_empty() && sheet.images.is_empty())).then_some((raw, id))
}

// ---------------------------------------------------------------- charts

/// What a chart's own file refers to: its style, its colors, a picture, the shapes over it, the workbook it was copied with.
pub fn chart_rels(cx: &mut Ctx<'_>, part: &str, sheet: &mut Sheet, slot: String) -> Result<(), String> {
    let rels = crate::passthrough::raw_rels(cx, part)?;
    if rels.is_empty() {
        return Ok(());
    }
    let mut kept = cx.kept.take().ok_or("nothing is kept of this file")?;
    let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
    let parts = kept.within(cx, p, &rels);
    cx.kept = Some(kept);
    p.parts.extend(parts?);
    // No part of the package: the relationships alone, under the chart's name here.
    p.parts.push(PreservedPart { name: slot, content_type: String::new(), data: Arc::from([]), rels });
    Ok(())
}

pub fn rels_of<'a>(sheet: &'a Sheet, slot: &str) -> Option<&'a [PreservedRel]> {
    sheet.preserved.as_ref()?.parts.iter().find(|p| p.content_type.is_empty() && p.name == slot).map(|p| p.rels.as_slice())
}

// ---------------------------------------------------------------- a sheet's extensions

/// The last `extLst` of a sheet, which is its own; the ones of its rules stand before it.
fn extensions(text: &str) -> Option<Vec<(String, String)>> {
    let from = text.rfind("<extLst")?;
    let to = from + text[from..].find("</extLst>")? + "</extLst>".len();
    let list = with(&text[from..to], &decls(text));
    Some(children(&list)?.into_iter().filter_map(|(_, ext)| children(&ext)).flatten().collect())
}

/// Without the marks a newer Excel tells its things apart by (`xr2:uid`): a sheet has to say an older one may pass them over, and a sheet written here does not.
fn nameless(mut raw: String) -> String {
    while let Some(at) = raw.find(":uid=\"") {
        let (Some(from), Some(to)) = (raw[..at].rfind(" xr"), raw[at + 6..].find('"')) else { break };
        raw.replace_range(from..at + 6 + to + 1, "");
    }
    raw
}

/// How a rule is known by what the model says of it.
fn rule_slot(rule: &CfRule) -> String {
    format!("rule14:{rule:?}")
}

/// Keeps what a sheet's extensions say of its rules and its small charts. `rules` are the model's rules by the ids the file ties to the newer ones.
pub fn extras(cx: &mut Ctx<'_>, text: &str, sheet: &mut Sheet, rules: &HashMap<String, CfRule>) {
    let mut skipped = false;
    for (name, raw) in extensions(text).unwrap_or_default() {
        for (_, one) in children(&raw).unwrap_or_default() {
            let one = nameless(one);
            match name.as_str() {
                "sparklineGroups" => put(&mut sheet.preserved, "sparks".into(), one),
                "conditionalFormattings" => {
                    let Ok(el) = xml::parse(one.as_bytes()) else { continue };
                    let known: Vec<&CfRule> = el.kids("cfRule").filter_map(|r| rules.get(r.attr("id")?)).collect();
                    match (known.as_slice(), el.kids("cfRule").count()) {
                        ([rule], 1) => {
                            let mut rule = (*rule).clone();
                            // Whether a bar fades is said here alone.
                            let flat = el.child("cfRule").and_then(|r| r.child("dataBar")).is_some_and(|b| !b.flag("gradient", true));
                            if flat && matches!(rule, CfRule::DataBar { .. }) {
                                let was = rule.clone();
                                if let CfRule::DataBar { gradient, .. } = &mut rule {
                                    *gradient = false;
                                }
                                sheet.cond_formats.iter_mut().filter(|c| c.rule == was).for_each(|c| c.rule = rule.clone());
                            }
                            put(&mut sheet.preserved, rule_slot(&rule), one);
                        }
                        ([], _) => {
                            put(&mut sheet.preserved, "rule14".into(), one);
                            skipped = true;
                        }
                        // Several under one: each has a rule here, and the newer looks are written for none.
                        _ => cx.lost("the looks of some rules"),
                    }
                }
                _ => {}
            }
        }
    }
    if skipped {
        cx.warn("some rules of a newer kind are not shown; they are kept for saving");
    }
}

/// The ids given to rules so far, over the whole workbook.
pub type Ids = std::collections::HashSet<String>;

/// An id no other rule has: a copied sheet's rules came with those of the first.
fn own(id: &str, ids: &mut Ids) -> String {
    let mut now = id.to_string();
    let mut n = 0u32;
    while !ids.insert(now.to_ascii_uppercase()) {
        n += 1;
        let first = id.get(1..9).and_then(|x| u32::from_str_radix(x, 16).ok()).unwrap_or(0);
        now = format!("{{{:08X}{}", first.wrapping_add(n), id.get(9..).unwrap_or("-0000-0000-0000-000000000000}"));
    }
    now
}

/// What is written of a sheet's rules in its extensions.
#[derive(Default)]
pub struct Rules {
    used: Vec<String>,
    xml: String,
}

impl Rules {
    /// The newer looks of one rule at `cells`, and what is written in the rule to name them.
    pub fn of(&mut self, sheet: &Sheet, rule: &CfRule, cells: &str, ids: &mut Ids) -> Option<String> {
        let slot = rule_slot(rule);
        let named = |id: &str| format!("<extLst><ext xmlns:x14=\"{NS_X14}\" uri=\"{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}\"><x14:id>{}</x14:id></ext></extLst>", esc(id));
        let kept = sheet.preserved.as_ref().and_then(|p| p.elements.iter().filter(|e| e.slot == slot).map(|e| &e.xml).find(|x| !self.used.contains(x)));
        let Some(raw) = kept else {
            // A bar in one flat color, made here.
            let CfRule::DataBar { min, max, color, gradient: false, show_value } = rule else { return None };
            let id = own("{5EC1A100-0000-4000-8000-000000000000}", ids);
            let end = |v: &gridcraft_model::CfValueKind, auto: &str| {
                use gridcraft_model::CfValueKind as K;
                let with = |kind: &str, v: String| format!("<x14:cfvo type=\"{kind}\"><xm:f>{}</xm:f></x14:cfvo>", esc(&v));
                match v {
                    K::Min | K::Max => format!("<x14:cfvo type=\"{auto}\"/>"),
                    K::Number(n) => with("num", n.to_string()),
                    K::Percent(n) => with("percent", n.to_string()),
                    K::Percentile(n) => with("percentile", n.to_string()),
                    K::Formula(f) => with("formula", f.clone()),
                }
            };
            let _ = color;
            self.xml.push_str(&format!(
                "<x14:conditionalFormatting xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\"><x14:cfRule type=\"dataBar\" id=\"{id}\"><x14:dataBar minLength=\"0\" maxLength=\"100\"{} gradient=\"0\">{}{}<x14:negativeFillColor rgb=\"FFFF0000\"/><x14:axisColor rgb=\"FF000000\"/></x14:dataBar></x14:cfRule><xm:sqref>{}</xm:sqref></x14:conditionalFormatting>",
                if *show_value { "" } else { " showValue=\"0\"" },
                end(min, "autoMin"),
                end(max, "autoMax"),
                esc(cells)
            ));
            return Some(named(&id));
        };
        let was = xml::parse(raw.as_bytes()).ok()?.child("cfRule")?.attr("id")?.to_string();
        let id = own(&was, ids);
        let (a, z) = spans(raw)?.into_iter().find(|(n, ..)| n == "sqref").map(|(_, a, z)| (a, z))?;
        let open = a + raw[a..z].find('>')? + 1;
        let shut = a + raw[a..z].rfind("</")?;
        self.xml.push_str(&format!("{}{}{}", raw[..open].replace(&was, &id), esc(cells), &raw[shut..]));
        self.used.push(raw.clone());
        Some(named(&id))
    }

    /// The extension they stand in, with the rules nothing else says.
    pub fn ext(mut self, sheet: &Sheet, ids: &mut Ids) -> String {
        for e in sheet.preserved.iter().flat_map(|p| &p.elements).filter(|e| e.slot == "rule14") {
            let had = xml::parse(e.xml.as_bytes()).map(|x| x.kids("cfRule").filter_map(|r| r.attr("id").map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
            self.xml.push_str(&had.iter().fold(e.xml.clone(), |x, id| x.replace(id, &own(id, ids))));
        }
        if self.xml.is_empty() {
            return String::new();
        }
        format!("<ext xmlns:x14=\"{NS_X14}\" uri=\"{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}\"><x14:conditionalFormattings>{}</x14:conditionalFormattings></ext>", self.xml)
    }
}

const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

/// The groups of small charts as the file has them, each with its own words around where the charts stand.
pub struct Sparks<'a> {
    groups: Vec<(&'a str, El)>,
}

impl<'a> Sparks<'a> {
    pub fn new(sheet: &'a Sheet) -> Self {
        let raws = sheet.preserved.iter().flat_map(|p| &p.elements).filter(|e| e.slot == "sparks");
        Sparks { groups: raws.filter_map(|e| Some((e.xml.as_str(), xml::parse(e.xml.as_bytes()).ok().filter(|g| g.child("sparklines").is_some())?))).collect() }
    }

    /// The group one belongs to: one that looks as it does, and had it.
    pub fn group(&self, of: &Sparkline, looks: impl Fn(&El) -> bool) -> Option<usize> {
        let had = |g: &El, by: &str, what: &str| g.child("sparklines").is_some_and(|s| s.kids("sparkline").any(|k| k.child(by).is_some_and(|x| x.text.trim() == what)));
        let same: Vec<usize> = self.groups.iter().enumerate().filter(|(_, (_, g))| looks(g)).map(|(i, _)| i).collect();
        let find = |by: &str, what: &str| same.iter().copied().find(|i| had(&self.groups[*i].1, by, what));
        find("sqref", &of.cell.a1()).or_else(|| find("f", &of.source)).or_else(|| same.first().copied())
    }

    /// A group with these charts in it.
    pub fn write(&self, at: usize, charts: &str) -> Option<String> {
        let raw = self.groups.get(at)?.0;
        let (a, z) = spans(raw)?.into_iter().find(|(n, ..)| n == "sparklines").map(|(_, a, z)| (a, z))?;
        let open = a + raw[a..z].find('>')? + 1;
        let shut = a + raw[a..z].rfind("</")?;
        Some(format!("{}{charts}{}", &raw[..open], &raw[shut..]))
    }
}

// ---------------------------------------------------------------- words of several looks

/// A string of the shared table that is more than its words: runs of several looks, or how it is read aloud.
pub fn is_rich(si: &El) -> bool {
    si.children.iter().any(|c| c.name != "t")
}

pub fn string_xml(e: &El) -> String {
    let attrs: String = e.attrs.iter().map(|(k, v)| format!(" {}=\"{}\"", if k == "space" { "xml:space" } else { k }, esc_attr(v))).collect();
    let inner: String = e.children.iter().map(string_xml).collect();
    format!("<{0}{attrs}>{1}{inner}</{0}>", e.name, esc(&e.text))
}

/// Keeps the strings with looks of their own. Each is known by the very words its cells share, so that two cells that say the same keep each its own, wherever they go: they are kept beside the looks, as a part of no type.
pub fn strings(wb: &mut Workbook, rich: Vec<(Arc<str>, String)>) {
    if !rich.is_empty() {
        Arc::make_mut(wb.preserved.get_or_insert_default()).parts.extend(rich.into_iter().map(|(words, raw)| string_part(words, raw)));
    }
}

fn string_part(words: Arc<str>, raw: String) -> PreservedPart {
    PreservedPart { name: raw, content_type: String::new(), data: words.into(), rels: vec![] }
}

fn place(words: &str) -> usize {
    words.as_ptr() as usize
}

/// The strings with looks of their own by where their words are.
pub fn rich(wb: &Workbook) -> HashMap<usize, &str> {
    wb.preserved.iter().flat_map(|p| rich_in(p)).map(|(at, _, raw)| (at, raw)).collect()
}

/// The same of what a workbook keeps, each with its place among the parts: for who holds that, and needs to look again only when it is another.
pub fn rich_in(kept: &Preserved) -> impl Iterator<Item = (usize, usize, &str)> {
    kept.parts.iter().enumerate().filter(|(_, p)| p.content_type.is_empty() && p.name.starts_with("<si")).map(|(n, p)| (p.data.as_ptr() as usize, n, p.name.as_str()))
}

/// The runs of each string of several looks, by where its words are: how long each is, and its font where it has one of its own.
pub fn runs(wb: &Workbook) -> HashMap<usize, Vec<(usize, Option<Font>)>> {
    rich(wb).into_iter().filter_map(|(at, raw)| Some((at, runs_in(raw)?))).collect()
}

/// The runs of one such string, by how it stands in the file (`rich`).
pub fn runs_in(raw: &str) -> Option<Vec<(usize, Option<Font>)>> {
    let si = crate::xml::parse(raw.as_bytes()).ok()?;
    let all: Vec<_> = si
        .children
        .iter()
        .filter(|c| c.name == "r" || c.name == "t")
        .map(|r| {
            let words = if r.name == "t" { Some(r) } else { r.child("t") };
            (words.map_or(0, |t| crate::xml::decode_xstring(&t.text).len()), r.child("rPr").map(|p| crate::styles::read_font(p, &[])))
        })
        .filter(|r| r.0 > 0)
        .collect();
    all.iter().any(|r| r.1.is_some()).then_some(all)
}

/// Where the runs of a text go when it is written over: what is the same at its beginning and at its end keeps its look, and what is new between is in the look of what stands before it. Each as long as it is now, those that are gone with nothing. (Studio addition.)
pub fn reruns(runs: &[usize], old: &str, new: &str) -> Vec<usize> {
    let same = |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>();
    let head = same(&mut old.chars().zip(new.chars()));
    let most = old.len().min(new.len()) - head;
    let mut tail = 0;
    for (x, y) in old.chars().rev().zip(new.chars().rev()) {
        if x != y || tail + x.len_utf8() > most {
            break;
        }
        tail += x.len_utf8();
    }
    let (from, to, more) = (head, old.len() - tail, new.len() - head - tail);
    let mut at = 0;
    let mut given = more == 0;
    let last = runs.len().saturating_sub(1);
    runs.iter()
        .enumerate()
        .map(|(n, long)| {
            let (a, z) = (at, at + long);
            at = z;
            let mut now = z.min(from).saturating_sub(a) + z.saturating_sub(a.max(to));
            if !given && (z >= from && (a < from || from == 0) || n == last) {
                now += more;
                given = true;
            }
            now
        })
        .collect()
}

/// A cell of the sheet that shows written over: its words keep the looks those had that stood there before (`reruns`), as Excel keeps them. (Studio addition.)
pub fn reworded(wb: &mut Arc<Workbook>, was: &Workbook, at: CellRef) {
    let ix = wb.active_sheet;
    let old = match was.sheet(ix).and_then(|s| s.cell(at)) {
        Some(c) if c.formula.is_none() => match &c.value {
            Value::Text(w) => w.clone(),
            _ => return,
        },
        _ => return,
    };
    let Some(raw) = rich(was).get(&place(&old)).map(|r| r.to_string()) else { return };
    let new = match wb.sheet(ix).and_then(|s| s.cell(at)) {
        Some(c) if c.formula.is_none() => match &c.value {
            Value::Text(w) => w.clone(),
            _ => return,
        },
        _ => return,
    };
    // Words with nothing of the old ones in them are new ones, in the cell's own look.
    if Arc::ptr_eq(&old, &new) || old.chars().next() != new.chars().next() && old.chars().next_back() != new.chars().next_back() {
        return;
    }
    let Ok(mut si) = xml::parse(raw.as_bytes()) else { return };
    // How it is read aloud is of the words it had.
    si.children.retain(|c| c.name == "r" || c.name == "t");
    let said = |r: &El| if r.name == "t" { Some(xml::decode_xstring(&r.text)) } else { r.child("t").map(|t| xml::decode_xstring(&t.text)) }.unwrap_or_default();
    let longs: Vec<usize> = si.children.iter().map(|r| said(r).len()).collect();
    if longs.iter().sum::<usize>() != old.len() {
        return;
    }
    let mut from = 0;
    for (r, long) in si.children.iter_mut().zip(reruns(&longs, &old, &new)) {
        let Some(words) = new.get(from..from + long) else { return };
        from += long;
        let leaf = El { name: "t".into(), attrs: vec![("space".into(), "preserve".into())], text: xml::encode_xstring(words), ..Default::default() };
        if r.name == "t" {
            *r = leaf;
        } else {
            r.children.retain(|c| c.name != "t");
            r.children.push(leaf);
        }
    }
    si.children.retain(|r| !said(r).is_empty());
    if !si.children.iter().any(|c| c.child("rPr").is_some()) {
        return;
    }
    // The words are this cell's own from here on: another that says the same has its own looks.
    let own: Arc<str> = Arc::from(&*new);
    let wb = Arc::make_mut(wb);
    strings(wb, vec![(own.clone(), string_xml(&si))]);
    if let Some(cell) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.cells.get_mut(at)) {
        cell.value = Value::Text(own);
    }
}

/// Cells of the sheet that shows given the looks their words were written in: how long each stretch is, and its font where that is not the cell's. Words all in one look have it as the cell's own. `was` is the workbook before they were written, whose runs go on as its file has them. (Studio addition.)
pub fn lettered(wb: &mut Arc<Workbook>, was: &Workbook, cells: &[CellRef], looks: &[(usize, Option<Font>)]) {
    let ix = wb.active_sheet;
    let known = rich(was);
    let mut made: Vec<(Arc<str>, String)> = vec![];
    let mut set: Vec<(CellRef, Option<Value>, Option<Font>)> = vec![];
    for at in cells {
        let Some(cell) = wb.sheet(ix).and_then(|s| s.cell(*at)).filter(|c| c.formula.is_none()) else { continue };
        let own = &wb.styles.get(cell.style).font;
        // One that says what the cell does says nothing.
        let looks: Vec<(usize, Option<&Font>)> = looks.iter().filter(|l| l.0 > 0).map(|(n, f)| (*n, f.as_ref().filter(|f| *f != own))).collect();
        let Some(first) = looks.first().map(|l| l.1) else { continue };
        let even = looks.iter().all(|l| l.1 == first);
        let Value::Text(words) = &cell.value else {
            // A figure has one look, and takes it where all of it was given that.
            if let Some(f) = first.filter(|_| even) {
                set.push((*at, None, Some(f.clone())));
            }
            continue;
        };
        if looks.iter().map(|l| l.0).sum::<usize>() != words.len() {
            continue;
        }
        let new: Arc<str> = Arc::from(&**words);
        if even {
            set.push((*at, Some(Value::Text(new)), first.cloned()));
            continue;
        }
        let before = was.sheet(ix).and_then(|s| s.cell(*at)).and_then(|c| match &c.value {
            Value::Text(w) => Some((*w == new, xml::parse(known.get(&place(w))?.as_bytes()).ok()?)),
            _ => None,
        });
        let had: Vec<(Font, El)> = before.iter().flat_map(|(_, si)| si.kids("r")).filter_map(|r| r.child("rPr")).map(|p| (crate::styles::read_font(p, &[]), p.clone())).collect();
        let mut si = El { name: "si".into(), ..Default::default() };
        let mut from = 0;
        for (long, font) in &looks {
            let Some(part) = new.get(from..from + long) else { break };
            from += long;
            let look = font.and_then(|f| had.iter().find(|h| h.0 == *f).map(|h| h.1.clone()).or_else(|| run_look(f)));
            let leaf = El { name: "t".into(), attrs: vec![("space".into(), "preserve".into())], text: xml::encode_xstring(part), ..Default::default() };
            si.children.push(El { name: "r".into(), children: look.into_iter().chain([leaf]).collect(), ..Default::default() });
        }
        // How the words are read aloud stays with them while they are the same.
        if let Some((_, old)) = before.filter(|b| b.0) {
            si.children.extend(old.children.into_iter().filter(|c| c.name == "rPh" || c.name == "phoneticPr"));
        }
        made.push((new.clone(), string_xml(&si)));
        set.push((*at, Some(Value::Text(new)), None));
    }
    if set.is_empty() {
        return;
    }
    let wb = Arc::make_mut(wb);
    strings(wb, made);
    for (at, value, font) in set {
        let style = wb.sheet(ix).map(|s| s.style_id(at)).unwrap_or_default();
        let style = font.map_or(style, |f| wb.styles.derive(style, |st| st.font = f.clone()));
        if let Some(cell) = wb.sheets.get_mut(ix).map(Arc::make_mut).and_then(|s| s.cells.get_mut(at)) {
            cell.style = style;
            if let Some(v) = value {
                cell.value = v;
            }
        }
    }
}

/// A font as a run of a cell's words says it.
fn run_look(font: &Font) -> Option<El> {
    let mut look = xml::parse(crate::styles::font_xml(font, false).as_bytes()).ok()?;
    look.name = "rPr".into();
    for c in look.children.iter_mut().filter(|c| c.name == "name") {
        c.name = "rFont".into();
    }
    Some(look)
}

/// The looks of one cell's words, where they have their own.
pub fn looks_of<'a>(rich: &'a HashMap<usize, String>, words: &str) -> Option<&'a String> {
    rich.get(&place(words))
}

/// What of a cell's font was given it, for the words in it that have looks of their own to be given it too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Looks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub vert: bool,
    pub size: bool,
    pub color: bool,
    pub name: bool,
    /// The looks inside are taken away.
    pub plain: bool,
}

impl Looks {
    pub const ALL: Looks = Looks { bold: true, italic: true, underline: true, strike: true, vert: true, size: true, color: true, name: true, plain: false };

    fn between(a: &Font, b: &Font) -> Looks {
        Looks {
            bold: a.bold != b.bold,
            italic: a.italic != b.italic,
            underline: a.underline != b.underline,
            strike: a.strike != b.strike,
            vert: a.vert != b.vert,
            size: a.size != b.size,
            color: a.color != b.color,
            name: a.name != b.name,
            plain: false,
        }
    }
}

/// After a change to the cells of the sheet that shows: `was` is the workbook before it, `what` what it gave the font of the cells `on` says. A cell given a font by anything else is told from `was`. The words of a cell changed are its own from here on, so another that said the same keeps its looks.
pub fn restyle(wb: &mut Arc<Workbook>, was: &Workbook, what: Looks, on: impl Fn(CellRef) -> bool) {
    let known = rich(wb);
    let ix = wb.active_sheet;
    let (Some(sheet), before) = (wb.sheet(ix), was.sheet(ix)) else { return };
    if known.is_empty() {
        return;
    }
    let mut made: HashMap<(usize, u32), (Arc<str>, Option<String>)> = HashMap::new();
    let mut cells: Vec<(CellRef, Arc<str>)> = vec![];
    for (at, cell) in sheet.cells.iter() {
        let Value::Text(words) = &cell.value else { continue };
        let Some(raw) = known.get(&place(words)).filter(|_| cell.formula.is_none()) else { continue };
        let font = &wb.styles.get(cell.style).font;
        let what = if on(at) && what != Looks::default() {
            what
        } else {
            match before.and_then(|s| s.cell(at)).filter(|c| c.style != cell.style && matches!(&c.value, Value::Text(w) if Arc::ptr_eq(w, words))) {
                Some(c) => Looks::between(&was.styles.get(c.style).font, font),
                None => continue,
            }
        };
        if what == Looks::default() {
            continue;
        }
        let one = made.entry((place(words), cell.style.0)).or_insert_with(|| (Arc::from(&**words), dressed(raw, font, what)));
        cells.push((at, one.0.clone()));
    }
    if cells.is_empty() {
        return;
    }
    let wb = Arc::make_mut(wb);
    strings(wb, made.into_values().filter_map(|(words, raw)| Some((words, raw?))).collect());
    if let Some(sheet) = wb.sheets.get_mut(ix).map(Arc::make_mut) {
        for (at, words) in cells {
            if let Some(cell) = sheet.cells.get_mut(at) {
                cell.value = Value::Text(words);
            }
        }
    }
}

/// A string whose runs are given the cell's font in what of it is set. A run that says nothing of itself is in the cell's font already. None where nothing is left that is more than its words.
fn dressed(raw: &str, font: &Font, what: Looks) -> Option<String> {
    let mut si = xml::parse(raw.as_bytes()).ok()?;
    let leaf = |name: &str, attrs: &[(&str, String)]| El { name: name.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), ..Default::default() };
    for run in si.children.iter_mut().filter(|c| c.name == "r") {
        if what.plain {
            run.children.retain(|c| c.name != "rPr");
            continue;
        }
        let Some(rpr) = run.children.iter_mut().find(|c| c.name == "rPr") else { continue };
        let mut give = |set: bool, names: &[&str], new: Option<El>| {
            if set {
                rpr.children.retain(|c| !names.contains(&c.name.as_str()));
                rpr.children.extend(new);
            }
        };
        give(what.bold, &["b"], font.bold.then(|| leaf("b", &[])));
        give(what.italic, &["i"], font.italic.then(|| leaf("i", &[])));
        give(what.strike, &["strike"], font.strike.then(|| leaf("strike", &[])));
        let line = match font.underline {
            Underline::None => None,
            Underline::Single => Some(leaf("u", &[])),
            Underline::Double => Some(leaf("u", &[("val", "double".into())])),
            Underline::SingleAccounting => Some(leaf("u", &[("val", "singleAccounting".into())])),
            Underline::DoubleAccounting => Some(leaf("u", &[("val", "doubleAccounting".into())])),
        };
        give(what.underline, &["u"], line);
        let vert = match font.vert {
            VertAlign::Baseline => None,
            VertAlign::Superscript => Some("superscript"),
            VertAlign::Subscript => Some("subscript"),
        };
        give(what.vert, &["vertAlign"], vert.map(|v| leaf("vertAlign", &[("val", v.into())])));
        give(what.size, &["sz"], Some(leaf("sz", &[("val", xml::num(font.size as f64))])));
        let color = match font.color {
            Color::Auto => None,
            Color::Rgb(v) => Some(leaf("color", &[("rgb", format!("FF{:06X}", v & 0xFF_FFFF))])),
            Color::Theme(i, 0) => Some(leaf("color", &[("theme", i.to_string())])),
            Color::Theme(i, t) => Some(leaf("color", &[("theme", i.to_string()), ("tint", xml::num(t as f64 / 1000.))])),
        };
        give(what.color, &["color"], color);
        give(what.name, &["rFont", "family", "charset", "scheme"], Some(leaf("rFont", &[("val", font.name.clone())])));
        // In the order Excel has them.
        const ORDER: [&str; 15] = ["b", "i", "strike", "condense", "extend", "outline", "shadow", "u", "vertAlign", "sz", "color", "rFont", "family", "charset", "scheme"];
        rpr.children.sort_by_key(|c| ORDER.iter().position(|n| *n == c.name).unwrap_or(ORDER.len()));
    }
    let more = si.children.iter().any(|c| c.name == "rPh" || c.children.iter().any(|x| x.name == "rPr"));
    more.then(|| string_xml(&si))
}

// ---------------------------------------------------------------- a sheet copied

/// The tables of a sheet on its copy, the `to`th, under names and numbers of their own, which its formulas say too. The engine clears them, and a formula that named a column of its table had nothing to name.
pub fn copy_tables(from: &Sheet, wb: &mut Workbook, to: usize) {
    if from.tables.is_empty() || wb.sheet(to).is_none_or(|s| !s.tables.is_empty()) {
        return;
    }
    let mut taken: Vec<String> = wb.sheets.iter().flat_map(|s| s.tables.iter().map(|t| t.name.to_lowercase())).chain(wb.names.iter().map(|n| n.name.to_lowercase())).collect();
    let mut last = wb.sheets.iter().flat_map(|s| s.tables.iter().map(|t| t.id)).max().unwrap_or(0);
    let mut named: Vec<(String, String)> = vec![];
    let mut tables = from.tables.clone();
    for t in &mut tables {
        let stem = t.name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        let name = (2..).map(|n| format!("{stem}{n}")).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_default();
        taken.push(name.to_lowercase());
        named.push((std::mem::replace(&mut t.name, name.clone()), name));
        last += 1;
        t.id = last;
    }
    let turned = |e: gridcraft_formula::Expr| {
        e.map(&mut |x| match x {
            gridcraft_formula::Expr::Struct(mut s) => {
                if let Some((_, new)) = named.iter().find(|(old, _)| old.eq_ignore_ascii_case(&s.table)) {
                    s.table.clone_from(new);
                }
                gridcraft_formula::Expr::Struct(s)
            }
            x => x,
        })
    };
    let again = |words: &str| gridcraft_formula::parse(words).map_or_else(|_| words.to_string(), |e| gridcraft_formula::print(&turned(e)));
    for c in tables.iter_mut().flat_map(|t| &mut t.columns) {
        c.formula = c.formula.as_deref().map(again);
    }
    let Some(sheet) = wb.sheet_mut(to) else { return };
    for (at, was) in from.cells.iter().filter(|(_, c)| c.formula.is_some()) {
        let (Some(cell), Some(f)) = (sheet.cells.get_mut(at), was.formula.as_ref()) else { continue };
        // Read with no table there, it had come out as an error.
        cell.value = was.value.clone();
        if let Some(e) = f.expr() {
            let mut new = gridcraft_model::Formula::from_expr(turned(e));
            new.array = f.array;
            cell.formula = Some(Arc::new(new));
        }
    }
    sheet.tables = tables;
}

/// What a sheet keeps goes with a copy of it: its drawing's objects and what they refer to, the newer looks of its rules and small charts, its background, its printer's settings, and that it is a chart. Embedded objects are drawn by a part that numbers them for one sheet, and a query's table is one sheet's: the copy has none, and is marked so (`left_behind`). Its form controls are the model's, and are written anew.
pub fn copy_to(from: &Sheet, to: &mut Sheet) {
    let Some(p) = from.preserved.as_deref() else { return };
    let goes = |slot: &str| ["object:", "chart:", "file:", "rule14", "filter:", "rule-of-entry:", "link:", "note:", "note-box:"].iter().any(|s| slot.starts_with(s)) || ["sparks", "chartsheet", "chartsheet-drawing", "picture", "pageSetup", "uncopied", "legacyDrawingHF", crate::whole::FRAME].contains(&slot);
    let mut out = Preserved { package_rels: p.package_rels.clone(), elements: p.elements.iter().filter(|e| goes(&e.slot)).cloned().collect(), ..Default::default() };
    for e in out.elements.iter_mut().filter(|e| e.slot == crate::whole::FRAME) {
        e.xml = crate::whole::copied(&e.xml);
    }
    for e in &out.elements {
        let named = match e.slot.as_str() {
            "pageSetup" => vec![e.xml.clone()],
            "chartsheet" | "picture" | "legacyDrawingHF" => ids(&e.xml).unwrap_or_default(),
            _ => continue,
        };
        out.rels.extend(p.rels.iter().filter(|r| named.contains(&r.id)).cloned());
    }
    let charts = p.parts.iter().filter(|q| q.content_type.is_empty());
    let mut names: Vec<String> = out.rels.iter().chain(&out.package_rels).chain(charts.clone().flat_map(|q| &q.rels)).filter(|r| !r.external).map(|r| normalize(&r.target)).collect();
    out.parts = charts.cloned().collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(name) = names.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(q) = p.parts.iter().find(|q| !q.content_type.is_empty() && normalize(&q.name) == name) {
            names.extend(q.rels.iter().filter(|r| !r.external).map(|r| normalize(&r.target)));
            out.parts.push(q.clone());
        }
    }
    let stays = p.elements.iter().any(|e| e.slot == "oleObjects") || !crate::controls::all_known(p) || p.rels.iter().any(|r| r.rel_type.ends_with("/queryTable"));
    if stays && !out.elements.iter().any(|e| e.slot == "uncopied") {
        out.elements.push(PreservedXml { slot: "uncopied".into(), xml: String::new() });
    }
    to.preserved = (!out.is_empty()).then(|| Arc::new(out));
}

/// Whether a sheet is a copy that has less than the one it was made of.
pub fn left_behind(sheet: &Sheet) -> bool {
    element(sheet, "uncopied").is_some()
}

#[cfg(test)]
mod reruns_tests {
    use super::*;

    #[test]
    fn runs_follow_the_words() {
        // "x2 and y2", the figures raised.
        let runs = [1, 1, 5 + 1, 1];
        assert_eq!(reruns(&runs, "x2 and y2", "x2 and also y2"), [1, 1, 11, 1]);
        assert_eq!(reruns(&runs, "x2 and y2", "x2 and y"), [1, 1, 6, 0]);
        assert_eq!(reruns(&runs, "x2 and y2", "x2 and y23"), [1, 1, 6, 2]);
        assert_eq!(reruns(&runs, "x2 and y2", "ax2 and y2"), [2, 1, 6, 1]);
        assert_eq!(reruns(&runs, "x2 and y2", "x2"), [1, 1, 0, 0]);
        // As many letters as there are, whatever repeats.
        assert_eq!(reruns(&[2, 4], "aa aaa", "aa aaaa").iter().sum::<usize>(), 7);
    }

    #[test]
    fn a_cell_written_over_keeps_its_looks() {
        let mut wb = Workbook::default();
        let words: Arc<str> = Arc::from("x2 and y2");
        let raw = "<si><r><t>x</t></r><r><rPr><vertAlign val=\"superscript\"/><sz val=\"11\"/><rFont val=\"Calibri\"/></rPr><t>2</t></r><r><t xml:space=\"preserve\"> and y</t></r><r><rPr><b/><sz val=\"18\"/><rFont val=\"Calibri\"/></rPr><t>2</t></r></si>";
        if wb.sheets.is_empty() {
            wb.sheets.push(Arc::new(gridcraft_model::Sheet::new("S")));
        }
        let at = CellRef::new(0, 0);
        strings(&mut wb, vec![(words.clone(), raw.into())]);
        Arc::make_mut(&mut wb.sheets[0]).cells.set(at, gridcraft_model::Cell { value: Value::Text(words), ..Default::default() });
        let was = wb.clone();
        Arc::make_mut(&mut wb.sheets[0]).cells.set(at, gridcraft_model::Cell { value: Value::text("x2 and also y2"), ..Default::default() });
        let mut wb = Arc::new(wb);
        reworded(&mut wb, &was, at);
        let Some(Value::Text(now)) = wb.sheets[0].value_ref(at) else { panic!() };
        let all = runs(&wb);
        let looks = &all[&place(now)];
        assert_eq!(looks.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 1, 11, 1]);
        assert!(looks[1].1.as_ref().is_some_and(|f| f.vert == VertAlign::Superscript) && looks[3].1.as_ref().is_some_and(|f| f.bold && f.size == 18.0));
    }

    #[test]
    fn letters_are_given_the_looks_they_were_written_in() {
        let mut wb = Workbook::default();
        if wb.sheets.is_empty() {
            wb.sheets.push(Arc::new(gridcraft_model::Sheet::new("S")));
        }
        let at = CellRef::new(0, 0);
        Arc::make_mut(&mut wb.sheets[0]).cells.set(at, gridcraft_model::Cell { value: Value::text("H2O <b>"), ..Default::default() });
        let own = wb.styles.get(Default::default()).font.clone();
        let low = Font { vert: VertAlign::Subscript, ..own.clone() };
        let mut wb = Arc::new(wb);
        let was = wb.clone();
        // The cell's own font named is no look of its own.
        lettered(&mut wb, &was, &[at], &[(1, Some(own)), (1, Some(low.clone())), (5, None)]);
        let raw = rich(&wb).into_values().next().unwrap().to_string();
        assert!(raw.starts_with("<si><r><t xml:space=\"preserve\">H</t></r><r><rPr><vertAlign val=\"subscript\"></vertAlign><sz val=\"11\">"), "{raw}");
        assert!(raw.contains("O &lt;b&gt;"), "{raw}");
        assert_eq!(runs_in(&raw).unwrap(), [(1, None), (1, Some(low)), (5, None)]);
        // All of them in one look: the cell has it, and the words are plain.
        let bold = Font { bold: true, ..wb.styles.get(Default::default()).font.clone() };
        let was = wb.clone();
        lettered(&mut wb, &was, &[at], &[(3, Some(bold.clone())), (4, Some(bold))]);
        let cell = wb.sheets[0].cell(at).unwrap();
        let Value::Text(now) = &cell.value else { panic!() };
        assert!(wb.styles.get(cell.style).font.bold && !rich(&wb).contains_key(&place(now)));
    }
}
