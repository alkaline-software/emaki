//! Form controls: read from the list a sheet keeps of them, their own parts and the old drawing that has their words. One changed is written back into those three and into the new drawing, one made here is written into them all, and one that is gone is taken out of them. (Studio addition.)

use std::fmt::Write as _;
use std::sync::Arc;

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS};
use gridcraft_model::{Anchor, AnchorMode, Control, ControlKind, ObjectTag, Preserved, PreservedPart, PreservedRel, PreservedXml, Sheet, Workbook};

use crate::passthrough::shape_spans;
use crate::xml::{self, El, esc, esc_attr};

const EMU: f64 = 9525.;
/// Said of a number among the objects' order while a sheet is read: it is a control's in the file.
pub const IN_FILE: u32 = 0x8000_0000;
/// How many shapes one block of an old drawing has.
const BLOCK: u32 = 1024;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/ctrlProp";
const CT: &str = "application/vnd.ms-excel.controlproperties+xml";
/// What Excel for Mac writes the words of a new one in.
const FACE: &str = "Lucida Grande";
const SIZE: f32 = 13.;

/// Where how a control is drawn is kept.
pub fn slot(id: u32) -> String {
    format!("control:{id}")
}

/// The control an entry of the drawing draws.
pub fn drawn_id(raw: &str) -> Option<u32> {
    raw.split("compatExt").nth(1)?.split("_x0000_s").nth(1)?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

/// Whether the sheet's drawing has any.
pub fn any_drawn(sheet: &Sheet) -> bool {
    sheet.controls.iter().any(|c| c.file == 0) || sheet.preserved.iter().flat_map(|p| &p.elements).any(|e| e.slot.starts_with("control:"))
}

struct Place {
    from: (u32, i64, u32, i64),
    to: (u32, i64, u32, i64),
}

fn place(anchor: &El) -> Option<Place> {
    let one = |e: &El| {
        let n = |k: &str| e.child(k).and_then(|c| c.text.trim().parse::<i64>().ok()).unwrap_or(0);
        (n("col").clamp(0, i64::from(MAX_COLS) - 1) as u32, n("colOff").max(0), n("row").clamp(0, i64::from(MAX_ROWS) - 1) as u32, n("rowOff").max(0))
    };
    Some(Place { from: one(anchor.child("from")?), to: one(anchor.child("to")?) })
}

/// Each `control` of the list, whichever choices it stands in.
fn listed(p: &Preserved) -> Vec<El> {
    fn walk(e: &El, out: &mut Vec<El>) {
        if e.name == "control" {
            return out.push(e.clone());
        }
        if e.name == "AlternateContent" {
            // The first choice: a fallback has the same ones again.
            return e.child("Choice").or_else(|| e.child("Fallback")).into_iter().flat_map(|c| &c.children).for_each(|c| walk(c, out));
        }
        e.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = vec![];
    for e in p.elements.iter().filter(|e| e.slot == "controls") {
        if let Ok(e) = xml::parse(e.xml.as_bytes()) {
            walk(&e, &mut out);
        }
    }
    out
}

fn part_of(p: &Preserved, control: &El) -> Option<usize> {
    let rel = p.rels.iter().find(|r| Some(r.id.as_str()) == control.attr("id"))?;
    p.parts.iter().position(|x| x.name.trim_start_matches('/').eq_ignore_ascii_case(rel.target.trim_start_matches('/')))
}

fn props(p: &Preserved, control: &El) -> Option<El> {
    xml::parse(&p.parts.get(part_of(p, control)?)?.data).ok().filter(|e| e.name == "formControlPr")
}

fn kind(said: &str) -> Option<ControlKind> {
    Some(match said {
        "CheckBox" => ControlKind::Check,
        "Radio" => ControlKind::Option,
        "Spin" => ControlKind::Spin,
        "Scroll" => ControlKind::Scroll,
        "List" => ControlKind::List,
        "Drop" => ControlKind::Drop,
        "Button" => ControlKind::Button,
        "GBox" => ControlKind::Group,
        "Label" => ControlKind::Label,
        _ => return None,
    })
}

/// Whether what a sheet keeps of these is all read.
pub fn all_known(p: &Preserved) -> bool {
    !p.elements.iter().any(|e| e.slot == "oleObjects") && listed(p).iter().all(|c| props(p, c).and_then(|x| kind(x.attr("objectType")?)).is_some())
}

/// The old drawing's shape of a control.
fn shape(vml: &str, id: u32) -> Option<(usize, usize)> {
    let mark = format!("_x0000_s{id}\"");
    shape_spans(vml).into_iter().find(|(a, z)| vml[*a..*z].split('>').next().is_some_and(|head| head.contains(&mark)))
}

/// The words of a shape: what its text box holds, without the marks of how they look.
fn words(shape: &str) -> String {
    let Some(inner) = shape.split("<v:textbox").nth(1).and_then(|t| t.split_once('>')).and_then(|t| t.1.split("</v:textbox>").next()) else { return String::new() };
    let (mut out, mut tag) = (String::new(), None::<String>);
    for c in inner.chars() {
        match (&mut tag, c) {
            (None, '<') => tag = Some(String::new()),
            (None, c) => out.push(if c.is_whitespace() { ' ' } else { c }),
            (Some(t), '>') => {
                if t.starts_with("br") || t.starts_with("/div") {
                    out.push('\n');
                }
                tag = None;
            }
            (Some(t), c) => t.push(c),
        }
    }
    let plain = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#13;", "").replace("&#10;", "\n").replace("&amp;", "&");
    let lines: Vec<String> = plain.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    lines.join("\n").trim().to_string()
}

pub fn read(sheet: &Sheet) -> Vec<Control> {
    let Some(p) = sheet.preserved.as_deref() else { return vec![] };
    let vml = p.vml.as_ref().map(|v| String::from_utf8_lossy(&v.data).into_owned()).unwrap_or_default();
    let mut out = vec![];
    for c in listed(p) {
        let Some(x) = props(p, &c) else { continue };
        let (Some(kind), Some(id)) = (x.attr("objectType").and_then(kind), c.attr_u32("shapeId")) else { continue };
        let Some(el) = c.path(&["controlPr", "anchor"]) else { continue };
        let Some(at) = place(el) else { continue };
        let px = |v: i64| (v as f64 / EMU) as f32;
        let (x1, y1) = (sheet.col_left(at.from.0) + f64::from(px(at.from.1)), sheet.row_top(at.from.2) + f64::from(px(at.from.3)));
        let (x2, y2) = (sheet.col_left(at.to.0) + f64::from(px(at.to.1)), sheet.row_top(at.to.2) + f64::from(px(at.to.3)));
        let mode = match (el.flag("moveWithCells", false), el.flag("sizeWithCells", false)) {
            (_, true) => AnchorMode::MoveAndSize,
            (true, _) => AnchorMode::MoveOnly,
            _ => AnchorMode::Absolute,
        };
        let number = |k: &str, or: i64| x.attr_i64(k).unwrap_or(or);
        let text = |k: &str| x.attr(k).map(str::to_string).filter(|t| !t.is_empty());
        let value = match kind {
            ControlKind::Check | ControlKind::Option => match x.attr("checked") {
                Some("Checked") => 1,
                Some("Mixed") => 2,
                _ => 0,
            },
            ControlKind::List | ControlKind::Drop => number("sel", 0),
            _ => number("val", 0),
        };
        let old = shape(&vml, id).map(|(a, z)| &vml[a..z]);
        let pr = c.child("controlPr");
        let pick = x.attr("seltype").or_else(|| x.attr("selType")).unwrap_or_default().to_ascii_lowercase();
        out.push(Control {
            id,
            file: id,
            kind,
            name: c.attr("name").unwrap_or_default().to_string(),
            words: old.map(words).unwrap_or_default(),
            anchor: Anchor { cell: CellRef::new(at.from.2, at.from.0), dx: px(at.from.1), dy: px(at.from.3), width: (x2 - x1).max(0.) as f32, height: (y2 - y1).max(0.) as f32, mode },
            link: text("fmlaLink"),
            source: text("fmlaRange"),
            value,
            min: number("min", 0),
            max: number("max", 100),
            step: number("inc", 1),
            page: number("page", 10),
            across: x.flag("horiz", false),
            first: x.flag("firstButton", false),
            several: matches!(pick.as_str(), "multi" | "extended"),
            extend: pick == "extended",
            picked: x.attr("multiSel").map(|m| m.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default(),
            lines: x.attr_u32("dropLines").unwrap_or(8),
            flat: x.flag("noThreeD", false) || x.flag("noThreeD2", false),
            unprinted: pr.is_some_and(|p| !p.flag("print", true)),
            macro_name: pr.and_then(|p| p.attr("macro")).filter(|m| !m.is_empty()).map(str::to_string),
            face: old.and_then(|s| font(s, "face")),
            size: old.and_then(|s| font(s, "size")).and_then(|n| n.parse::<f32>().ok()).map(|n| n / 20.).filter(|n| (1. ..=400.).contains(n)),
        });
    }
    out
}

/// What the words of a shape are first written in.
fn font(shape: &str, what: &str) -> Option<String> {
    let tag = shape.split("<font").nth(1)?.split('>').next()?;
    let said = tag.split(&format!("{what}=\"")).nth(1)?.split('"').next()?;
    Some(said.to_string()).filter(|s| !s.is_empty())
}

/// Where the shapes of controls that have nothing else in the file are kept while it is read.
pub const OLD: &str = "old-controls";

fn old_kind(shape: &str) -> Option<ControlKind> {
    let said = shape.split("<x:ClientData").nth(1)?.split("ObjectType=\"").nth(1)?.split('"').next()?;
    kind(if said == "Checkbox" { "CheckBox" } else { said })
}

pub fn is_old(shape: &str) -> bool {
    old_kind(shape).is_some()
}

/// A control as the old drawing alone has it.
fn from_old(sheet: &Sheet, shape: &str) -> Option<Control> {
    let kind = old_kind(shape)?;
    let has = |k: &str| shape.contains(&format!("<x:{k}/>")) || shape.contains(&format!("<x:{k}>"));
    let text = |k: &str| {
        let v = shape.split(&format!("<x:{k}>")).nth(1)?.split(&format!("</x:{k}>")).next()?.trim();
        Some(v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")).filter(|v| !v.is_empty())
    };
    let number = |k: &str, or: i64| text(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(or);
    // A list has these too, which are of its own bar.
    let bar = |k: &str, or: i64| if matches!(kind, ControlKind::Spin | ControlKind::Scroll) { number(k, or) } else { or };
    let at: Vec<f64> = text("Anchor")?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    let [c, dx, r, dy, c2, dx2, r2, dy2] = at[..] else { return None };
    let (col, row) = ((c.max(0.) as u32).min(MAX_COLS - 1), (r.max(0.) as u32).min(MAX_ROWS - 1));
    let wide = sheet.col_left((c2.max(0.) as u32).min(MAX_COLS - 1)) + dx2 - sheet.col_left(col) - dx;
    let high = sheet.row_top((r2.max(0.) as u32).min(MAX_ROWS - 1)) + dy2 - sheet.row_top(row) - dy;
    let mode = if has("MoveWithCells") { AnchorMode::Absolute } else if has("SizeWithCells") { AnchorMode::MoveOnly } else { AnchorMode::MoveAndSize };
    let pick = text("SelType").unwrap_or_default();
    let id = text_number(shape).unwrap_or(0);
    let word = object_type(kind).0;
    Some(Control {
        id,
        kind,
        name: format!("{word} {}", id % BLOCK),
        words: words(shape),
        anchor: Anchor { cell: CellRef::new(row, col), dx: dx as f32, dy: dy as f32, width: wide.max(0.) as f32, height: high.max(0.) as f32, mode },
        link: text("FmlaLink"),
        source: text("FmlaRange"),
        value: match kind {
            ControlKind::Check | ControlKind::Option => number("Checked", 0),
            ControlKind::List | ControlKind::Drop => number("Sel", 0),
            _ => number("Val", 0),
        },
        min: bar("Min", 0),
        max: bar("Max", 100),
        step: bar("Inc", 1),
        page: bar("Page", 10),
        across: has("Horiz"),
        first: has("FirstButton"),
        several: matches!(pick.as_str(), "Multi" | "Extend"),
        extend: pick == "Extend",
        picked: text("MultiSel").map(|m| m.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default(),
        lines: number("DropLines", 8).clamp(1, 30_000) as u32,
        flat: has("NoThreeD") || has("NoThreeD2"),
        unprinted: text("PrintObject").as_deref() == Some("False"),
        macro_name: text("FmlaMacro"),
        face: font(shape, "face"),
        size: font(shape, "size").and_then(|n| n.parse::<f32>().ok()).map(|n| n / 20.).filter(|n| (1. ..=400.).contains(n)),
        file: 0,
    })
}

fn text_number(shape: &str) -> Option<u32> {
    crate::passthrough::shape_numbers(shape.split('>').next()?).into_iter().next().and_then(|n| u32::try_from(n).ok())
}

/// The controls of a sheet just read, with numbers of their own among its objects and the place of each in the order they lie in.
pub fn take(sheet: &mut Sheet, mut next: impl FnMut() -> u32) {
    let mut all = read(sheet);
    // Those of the old drawing alone are the model's from now on.
    if let Some(p) = sheet.preserved.as_deref().filter(|p| p.elements.iter().any(|e| e.slot == OLD)) {
        for e in p.elements.iter().filter(|e| e.slot == OLD) {
            all.extend(shape_spans(&e.xml).into_iter().filter_map(|(a, z)| from_old(sheet, &e.xml[a..z])));
        }
        let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
        p.elements.retain(|e| e.slot != OLD);
        if let Some(v) = &mut p.vml {
            let mut text = String::from_utf8_lossy(&v.data).into_owned();
            for (a, z) in shape_spans(&text).into_iter().rev().filter(|(a, z)| is_old(&text[*a..*z])).collect::<Vec<_>>() {
                text.replace_range(a..z, "");
            }
            v.data = Arc::from(text.into_bytes());
        }
        if p.is_empty() {
            sheet.preserved = None;
        }
    }
    let hidden: Vec<u32> = {
        let vml = sheet.preserved.as_deref().and_then(|p| p.vml.as_ref()).map(|v| String::from_utf8_lossy(&v.data).into_owned()).unwrap_or_default();
        all.iter().filter(|c| c.file != 0 && shape(&vml, c.file).is_some_and(|(a, z)| vml[a..z].split('>').next().is_some_and(|head| head.contains("visibility:hidden")))).map(|c| c.file).collect()
    };
    // In the order they were made, which is how the options of a choice are counted.
    all.sort_by_key(|c| c.id);
    for c in &mut all {
        c.id = next();
    }
    for c in all.iter().filter(|c| hidden.contains(&c.file)) {
        sheet.tags.insert(c.id, ObjectTag { name: String::new(), hidden: true });
    }
    let turned = |n: u32| if n & IN_FILE == 0 { Some(n) } else { all.iter().find(|c| c.file != 0 && c.file == n & !IN_FILE).map(|c| c.id) };
    sheet.order = sheet.order.iter().filter_map(|n| turned(*n)).collect();
    for tie in &mut sheet.ties {
        tie.of = tie.of.iter().filter_map(|n| turned(*n)).collect();
    }
    sheet.ties.retain(|t| t.of.len() > 1);
    sheet.controls = all;
}

/// The first element of a text with an attribute said anew, or taken out.
fn say(raw: &mut String, name: &str, value: Option<&str>) {
    let Some(a) = raw.find("<formControlPr") else { return };
    let Some(z) = raw[a..].find('>').map(|z| a + z) else { return };
    let key = format!(" {name}=\"");
    if let Some(x) = raw[a..z].find(&key).map(|x| a + x) {
        let Some(end) = raw[x + key.len()..].find('"').map(|e| x + key.len() + e + 1) else { return };
        raw.replace_range(x..end, "");
    }
    if let Some(v) = value {
        raw.insert_str(a + "<formControlPr".len(), &format!(" {name}=\"{}\"", esc_attr(v)));
    }
}

/// The same in the old drawing: an element of the shape's list.
fn say_old(shape: &mut String, name: &str, value: Option<&str>) {
    let (open, close, bare) = (format!("<x:{name}>"), format!("</x:{name}>"), format!("<x:{name}/>"));
    if let (Some(a), Some(z)) = (shape.find(&open), shape.find(&close)) {
        shape.replace_range(a..z + close.len(), "");
    } else if let Some(a) = shape.find(&bare) {
        shape.replace_range(a..a + bare.len(), "");
    }
    if let (Some(v), Some(at)) = (value, shape.find("</x:ClientData>")) {
        shape.insert_str(at, &if v.is_empty() { bare } else { format!("{open}{}{close}", xml::esc(v)) });
    }
}

/// Where a control stands, as the file says it.
fn stands(sheet: &Sheet, a: &Anchor) -> Place {
    let emu = |v: f64| (v.max(0.) * EMU).round() as i64;
    let x2 = sheet.col_left(a.cell.col) + f64::from(a.dx) + f64::from(a.width);
    let y2 = sheet.row_top(a.cell.row) + f64::from(a.dy) + f64::from(a.height);
    // One that ends at a line ends at the next cell's beginning.
    let (c, r) = (sheet.col_at(x2 + 0.5), sheet.row_at(y2 + 0.5));
    Place { from: (a.cell.col, emu(f64::from(a.dx)), a.cell.row, emu(f64::from(a.dy))), to: (c, emu(x2 - sheet.col_left(c)), r, emu(y2 - sheet.row_top(r))) }
}

fn markers(p: &Place, xdr: &str) -> String {
    let one = |(c, dx, r, dy): (u32, i64, u32, i64)| format!("<xdr:col>{c}</xdr:col><xdr:colOff>{dx}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{dy}</xdr:rowOff>");
    format!("<{xdr}from>{}</{xdr}from><{xdr}to>{}</{xdr}to>", one(p.from), one(p.to))
}

/// What is between the first `from` and the last `to` of a piece, put anew.
fn moved(raw: &mut String, xdr: &str, p: &Place) {
    let (open, close) = (format!("<{xdr}from>"), format!("</{xdr}to>"));
    if let Some(a) = raw.find(&open)
        && let Some(z) = raw[a..].find(&close).map(|z| a + z + close.len())
    {
        raw.replace_range(a..z, &markers(p, xdr));
    }
}

/// An attribute of the first tag that begins so, said anew or taken out.
fn attr(raw: &mut String, tag: &str, name: &str, value: Option<&str>) {
    let Some(a) = raw.find(tag) else { return };
    let Some(z) = raw[a..].find('>').map(|z| a + z) else { return };
    let key = format!(" {name}=\"");
    let mut at = a + tag.trim_end().len();
    if let Some(x) = raw[a..z].find(&key).map(|x| a + x) {
        let Some(end) = raw[x + key.len()..].find('"').map(|e| x + key.len() + e + 1) else { return };
        raw.replace_range(x..end, "");
        at = x;
    }
    if let Some(v) = value {
        raw.insert_str(at, &format!(" {name}=\"{}\"", esc_attr(v)));
    }
}

/// How a shape of the old drawing stands on the sheet.
fn old_anchor(p: &Place) -> String {
    let px = |v: i64| (v as f64 / EMU).round() as i64;
    let (f, t) = (&p.from, &p.to);
    format!("{}, {}, {}, {}, {}, {}, {}, {}", f.0, px(f.1), f.2, px(f.3), t.0, px(t.1), t.2, px(t.3))
}

/// What a control has beside its place and its words: its name in the control's own part and in the old drawing, and what each says.
fn said(c: &Control) -> Vec<(&'static str, &'static str, Option<String>, Option<String>)> {
    let text = |v: &Option<String>| (v.clone(), v.clone());
    let some = |n: i64, but: i64| (n != but).then(|| n.to_string());
    let on = |yes: bool| (yes.then(|| "1".to_string()), yes.then(String::new));
    let mut out = vec![];
    let mut say = |new, old, (a, b): (Option<String>, Option<String>)| out.push((new, old, a, b));
    match c.kind {
        ControlKind::Check | ControlKind::Option => {
            say("checked", "Checked", (match c.value { 0 => None, 1 => Some("Checked".into()), _ => Some("Mixed".into()) }, some(c.value, 0)));
            say("fmlaLink", "FmlaLink", text(&c.link));
            say("noThreeD", "NoThreeD", on(c.flat));
            if c.kind == ControlKind::Option {
                say("firstButton", "FirstButton", on(c.first));
            }
        }
        ControlKind::Spin | ControlKind::Scroll => {
            say("fmlaLink", "FmlaLink", text(&c.link));
            say("val", "Val", (Some(c.value.to_string()), Some(c.value.to_string())));
            say("min", "Min", (some(c.min, 0), Some(c.min.to_string())));
            say("max", "Max", (Some(c.max.to_string()), Some(c.max.to_string())));
            say("inc", "Inc", (some(c.step, 1), Some(c.step.to_string())));
            say("page", "Page", (Some(c.page.to_string()), Some(c.page.to_string())));
            say("horiz", "Horiz", on(c.across));
            say("noThreeD", "NoThreeD2", on(c.flat));
        }
        ControlKind::List | ControlKind::Drop => {
            say("fmlaLink", "FmlaLink", text(&c.link));
            say("fmlaRange", "FmlaRange", text(&c.source));
            say("sel", "Sel", (Some(c.value.to_string()), Some(c.value.to_string())));
            say("noThreeD", "NoThreeD2", on(c.flat));
            if c.kind == ControlKind::Drop {
                say("dropLines", "DropLines", (some(i64::from(c.lines), 8), Some(c.lines.to_string())));
            } else {
                let picked: Vec<String> = c.picked.iter().map(u32::to_string).collect();
                let picked = (c.several && !picked.is_empty()).then(|| picked.join(", "));
                say("multiSel", "MultiSel", (picked.clone(), picked));
                let (new, old) = if !c.several { (None, "Single") } else if c.extend { (Some("extended"), "Extend") } else { (Some("multi"), "Multi") };
                say("seltype", "SelType", (new.map(str::to_string), Some(old.to_string())));
            }
        }
        ControlKind::Group => say("noThreeD", "NoThreeD", on(c.flat)),
        ControlKind::Button | ControlKind::Label => {}
    }
    out
}

/// The words between the marks of a text box, on lines of their own.
fn old_words(words: &str) -> String {
    words.lines().map(esc).collect::<Vec<_>>().join("<br>\n")
}

/// The words of a shape said anew, written as its first ones were.
fn reword(shape: &mut String, words: &str) {
    let Some(a) = shape.find("<v:textbox").and_then(|a| Some(a + shape[a..].find('>')? + 1)) else { return };
    let Some(z) = shape[a..].find("</v:textbox>").map(|z| a + z) else { return };
    let inner = shape[a..z].to_string();
    let tag = |name: &str| inner.find(name).and_then(|x| Some(inner[x..x + inner[x..].find('>')? + 1].to_string())).filter(|t| !t.ends_with("/>"));
    let div = tag("<div").unwrap_or_else(|| "<div style='text-align:left'>".into());
    let font = tag("<font").unwrap_or_else(|| format!("<font face=\"{FACE}\" size=\"{}\" color=\"auto\">", (SIZE * 20.) as i64));
    shape.replace_range(a..z, &format!("{div}{font}{}</font></div>", old_words(words)));
}

/// The same in the new drawing.
fn reword_drawn(raw: &mut String, words: &str) {
    let Some(a) = raw.find("<a:p>").or_else(|| raw.find("<a:p ")) else { return };
    let Some(z) = raw.rfind("</a:p>").map(|z| z + "</a:p>".len()).filter(|z| *z > a) else { return };
    let was = raw[a..z].to_string();
    let piece = |name: &str| {
        let x = was.find(&format!("<a:{name}"))?;
        let close = format!("</a:{name}>");
        let shut = was[x..].find('>')? + x + 1;
        if was[..shut].ends_with("/>") { return Some(was[x..shut].to_string()) }
        Some(was[x..x + was[x..].find(&close)? + close.len()].to_string())
    };
    let (p, r) = (piece("pPr").unwrap_or_default(), piece("rPr").unwrap_or_default());
    let all: String = words.lines().map(|l| format!("<a:p>{p}<a:r>{r}<a:t>{}</a:t></a:r></a:p>", esc(l))).collect();
    raw.replace_range(a..z, if all.is_empty() { "<a:p/>" } else { &all });
}

/// A `control` of the list, by its number in the file.
fn entry(xml: &str, file: u32) -> Option<(usize, usize)> {
    let mark = format!("shapeId=\"{file}\"");
    let mut from = 0;
    while let Some(a) = xml[from..].find("<control ").map(|a| from + a) {
        let head = a + xml[a..].find('>')?;
        let z = if xml[..head].ends_with('/') { head + 1 } else { xml[a..].find("</control>").map_or(xml.len(), |z| a + z + "</control>".len()) };
        if xml[a..head].contains(&mark) {
            return Some((a, z));
        }
        from = z;
    }
    None
}

/// The same with the choice it stands alone in.
fn whole_entry(xml: &str, file: u32) -> Option<(usize, usize)> {
    let (a, z) = entry(xml, file)?;
    let open = xml[..a].rfind("<mc:AlternateContent").filter(|o| !xml[*o..a].contains("</") && !xml[*o..a].contains("<controls"));
    let close = "</mc:AlternateContent>";
    match (open, xml[z..].find(close)) {
        (Some(o), Some(c)) if !xml[z..z + c].contains("<control ") => Some((o, z + c + close.len())),
        _ => Some((a, z)),
    }
}

fn taken_out(p: &mut Preserved, vml: &mut Option<String>, file: u32) {
    let row = listed(p).into_iter().find(|c| c.attr_u32("shapeId") == Some(file));
    if let Some(row) = row {
        if let Some(i) = part_of(p, &row) {
            p.parts.remove(i);
        }
        p.rels.retain(|r| Some(r.id.as_str()) != row.attr("id"));
    }
    for e in p.elements.iter_mut().filter(|e| e.slot == "controls") {
        // A fallback has the same ones again.
        while let Some((a, z)) = whole_entry(&e.xml, file) {
            e.xml.replace_range(a..z, "");
        }
    }
    p.elements.retain(|e| e.slot != slot(file) && !(e.slot == "controls" && !e.xml.contains("<control ")));
    if let Some(v) = vml
        && let Some((a, z)) = shape(v, file)
    {
        v.replace_range(a..z, "");
    }
}

fn mode_of(a: &Anchor) -> (bool, bool) {
    (a.mode != AnchorMode::Absolute, a.mode == AnchorMode::MoveAndSize)
}

fn drawn_anchor(a: &Anchor) -> &'static str {
    match a.mode {
        AnchorMode::MoveAndSize => "<xdr:twoCellAnchor>",
        AnchorMode::MoveOnly => "<xdr:twoCellAnchor editAs=\"oneCell\">",
        AnchorMode::Absolute => "<xdr:twoCellAnchor editAs=\"absolute\">",
    }
}

fn object_type(kind: ControlKind) -> (&'static str, &'static str) {
    match kind {
        ControlKind::Check => ("CheckBox", "Checkbox"),
        ControlKind::Option => ("Radio", "Radio"),
        ControlKind::Spin => ("Spin", "Spin"),
        ControlKind::Scroll => ("Scroll", "Scroll"),
        ControlKind::List => ("List", "List"),
        ControlKind::Drop => ("Drop", "Drop"),
        ControlKind::Button => ("Button", "Button"),
        ControlKind::Group => ("GBox", "GBox"),
        ControlKind::Label => ("Label", "Label"),
    }
}

/// One made here, as Excel for Mac writes a new one: its part, its entry of the list, its shape of the old drawing and its place in the new.
fn made(sheet: &Sheet, c: &Control, file: u32, rel: &str, over: usize) -> (String, String, String, String) {
    let (new, old) = object_type(c.kind);
    let place = stands(sheet, &c.anchor);
    let has_words = matches!(c.kind, ControlKind::Check | ControlKind::Option | ControlKind::Button | ControlKind::Group | ControlKind::Label);
    let button = c.kind == ControlKind::Button;
    let plain = matches!(c.kind, ControlKind::Check | ControlKind::Option);
    let bare = matches!(c.kind, ControlKind::Spin | ControlKind::Scroll);
    let (moves, sizes) = mode_of(&c.anchor);

    // Its own part.
    let mut part = format!("{}<formControlPr xmlns=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\" objectType=\"{new}\"", crate::write::XML_DECL);
    let mut data = String::new();
    let mut all = said(c);
    all.sort_by_key(|s| s.0);
    for (name, _, v, _) in &all {
        if let Some(v) = v {
            let _ = write!(part, " {name}=\"{}\"", esc_attr(v));
        }
    }
    match c.kind {
        ControlKind::Drop => part.push_str(" dropStyle=\"combo\" dx=\"16\" val=\"0\""),
        ControlKind::List => part.push_str(" dx=\"16\" val=\"0\""),
        ControlKind::Spin | ControlKind::Scroll => part.push_str(" dx=\"16\""),
        _ => {}
    }
    if has_words && c.kind != ControlKind::Group {
        part.push_str(" lockText=\"1\"");
    }
    part.push_str("/>");

    // The list's entry.
    let off = |on: bool, name: &str| if on { String::new() } else { format!(" {name}=\"0\"") };
    let runs = c.macro_name.as_deref().unwrap_or_default();
    let told = if runs.is_empty() { String::new() } else { format!(" macro=\"{}\"", esc_attr(runs)) };
    let kept = |on: bool, name: &str| if on { format!(" {name}=\"1\"") } else { String::new() };
    let entry = format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice Requires=\"x14\"><control shapeId=\"{file}\" r:id=\"{rel}\" name=\"{}\"><controlPr defaultSize=\"0\"{}{}{} autoPict=\"0\"{told}><anchor{}{}><from>{}</to></anchor></controlPr></control></mc:Choice></mc:AlternateContent>",
        esc_attr(&c.name),
        off(!c.unprinted, "print"),
        off(!(plain || button || c.kind == ControlKind::Label), "autoFill"),
        off(!plain, "autoLine"),
        kept(moves, "moveWithCells"),
        kept(sizes, "sizeWithCells"),
        markers(&place, "").trim_start_matches("<from>").trim_end_matches("</to>"),
    );

    // The old drawing's shape.
    let pt = |v: f64| crate::xml::num((v * 0.75 * 100.).round() / 100.);
    let a = &c.anchor;
    let looks = if button {
        " fillcolor=\"#f0f0f0 [67]\" o:insetmode=\"auto\"><v:fill color2=\"#f0f0f0 [67]\" o:detectmouseclick=\"t\"/>"
    } else if plain {
        " filled=\"f\" fillcolor=\"window [65]\" stroked=\"f\" strokecolor=\"windowText [64]\" o:insetmode=\"auto\"><v:path shadowok=\"t\" strokeok=\"t\" fillok=\"t\"/>"
    } else if c.kind == ControlKind::Label {
        " filled=\"f\" fillcolor=\"window [65]\" stroked=\"f\" strokecolor=\"windowText [64]\" o:insetmode=\"auto\">"
    } else if bare {
        " o:insetmode=\"auto\">"
    } else {
        " fillcolor=\"window [65]\" strokecolor=\"windowText [64]\" o:insetmode=\"auto\"><v:fill color2=\"window [65]\"/>"
    };
    let (face, size) = (c.face.as_deref().unwrap_or(FACE), c.size.unwrap_or(SIZE));
    let side = if button { "center" } else { "left" };
    let words = if has_words {
        format!("<v:textbox style='mso-direction-alt:auto' o:singleclick=\"f\"><div style='text-align:{side}'><font face=\"{}\" size=\"{}\" color=\"{}\">{}</font></div></v:textbox>", esc_attr(face), (size * 20.).round() as i64, if button { "#000000" } else { "auto" }, old_words(&c.words))
    } else {
        String::new()
    };
    if !moves {
        data.push_str("<x:MoveWithCells/>");
    }
    if !sizes {
        data.push_str("<x:SizeWithCells/>");
    }
    let _ = write!(data, "<x:Anchor>{}</x:Anchor>", old_anchor(&place));
    if c.unprinted {
        data.push_str("<x:PrintObject>False</x:PrintObject>");
    }
    if plain || button || c.kind == ControlKind::Label {
        data.push_str("<x:AutoFill>False</x:AutoFill>");
    }
    if plain {
        data.push_str("<x:AutoLine>False</x:AutoLine>");
    }
    if !runs.is_empty() {
        let _ = write!(data, "<x:FmlaMacro>{}</x:FmlaMacro>", esc(runs));
    }
    if button {
        data.push_str("<x:TextHAlign>Center</x:TextHAlign>");
    }
    if plain || button {
        data.push_str("<x:TextVAlign>Center</x:TextVAlign>");
    }
    for (_, name, _, v) in said(c) {
        match v.as_deref() {
            Some("") => drop(write!(data, "<x:{name}/>")),
            Some(v) => drop(write!(data, "<x:{name}>{}</x:{name}>", esc(v))),
            None => {}
        }
    }
    match c.kind {
        ControlKind::Drop => data.push_str("<x:Val>0</x:Val><x:Min>0</x:Min><x:Max>0</x:Max><x:Inc>1</x:Inc><x:Page>8</x:Page><x:Dx>16</x:Dx><x:SelType>Single</x:SelType><x:LCT>Normal</x:LCT><x:DropStyle>Combo</x:DropStyle>"),
        ControlKind::List => data.push_str("<x:Val>0</x:Val><x:Min>0</x:Min><x:Max>0</x:Max><x:Inc>1</x:Inc><x:Page>4</x:Page><x:Dx>16</x:Dx><x:LCT>Normal</x:LCT>"),
        ControlKind::Spin | ControlKind::Scroll => data.push_str("<x:Dx>16</x:Dx>"),
        _ => {}
    }
    let shape = format!(
        "<v:shape id=\"_x0000_s{file}\" type=\"#_x0000_t201\" style='position:absolute;margin-left:{}pt;margin-top:{}pt;width:{}pt;height:{}pt;z-index:{over}{}'{looks}<o:lock v:ext=\"edit\" rotation=\"t\"{}/>{words}<x:ClientData ObjectType=\"{old}\">{data}</x:ClientData></v:shape>",
        pt(sheet.col_left(a.cell.col) + f64::from(a.dx)),
        pt(sheet.row_top(a.cell.row) + f64::from(a.dy)),
        pt(f64::from(a.width)),
        pt(f64::from(a.height)),
        if has_words { ";mso-wrap-style:tight" } else { "" },
        if has_words { "" } else { " text=\"t\"" },
    );

    // Its place in the new drawing.
    let line = if plain || c.kind == ControlKind::Label { "<a:ln><a:noFill/></a:ln>" } else { "<a:ln w=\"9525\"><a:miter lim=\"800000\"/><a:headEnd/><a:tailEnd/></a:ln>" };
    let text = if has_words {
        let color = "<a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill>";
        let run = format!("<a:rPr lang=\"en-US\" sz=\"{}\" b=\"0\" i=\"0\" u=\"none\" strike=\"noStrike\" baseline=\"0\">{color}<a:latin typeface=\"{f}\" charset=\"0\"/><a:cs typeface=\"{f}\" charset=\"0\"/></a:rPr>", (size * 100.).round() as i64, f = esc_attr(face));
        let lines: String = c.words.lines().map(|l| format!("<a:p><a:pPr algn=\"{}\" rtl=\"0\"><a:defRPr sz=\"1000\"/></a:pPr><a:r>{run}<a:t>{}</a:t></a:r></a:p>", if button { "ctr" } else { "l" }, esc(l))).collect();
        format!(
            "<xdr:txBody><a:bodyPr vertOverflow=\"clip\" wrap=\"square\" lIns=\"27432\" tIns=\"22860\" rIns=\"{}\" bIns=\"{}\" anchor=\"{}\" upright=\"1\"/><a:lstStyle/>{}</xdr:txBody>",
            if button { 27432 } else { 0 },
            if c.kind == ControlKind::Group { 0 } else { 22860 },
            if plain || button { "ctr" } else { "t" },
            if lines.is_empty() { "<a:p/>".into() } else { lines }
        )
    } else {
        String::new()
    };
    let drawn = format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" Requires=\"a14\">{}{}<xdr:sp macro=\"{}\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{file}\" name=\"{}\" hidden=\"1\"><a:extLst><a:ext uri=\"{{63B3BB69-23CF-44E3-9099-C40C66FF867C}}\"><a14:compatExt spid=\"_x0000_s{file}\"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr bwMode=\"auto\"><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>{line}</xdr:spPr>{text}</xdr:sp><xdr:clientData{}/></xdr:twoCellAnchor></mc:Choice><mc:Fallback/></mc:AlternateContent>",
        drawn_anchor(&c.anchor),
        markers(&place, "xdr:"),
        esc_attr(runs),
        esc_attr(&c.name),
        if c.unprinted { " fPrintsWithSheet=\"0\"" } else { "" },
    );
    (part, entry, shape, drawn)
}

/// An old drawing with nothing in it yet but the kind of shape every control is.
fn blank(block: u32) -> String {
    format!("<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{block}\"/></o:shapelayout>{KIND}</xml>")
}

const KIND: &str = "<v:shapetype id=\"_x0000_t201\" coordsize=\"21600,21600\" o:spt=\"201\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path shadowok=\"f\" o:extrusionok=\"f\" strokeok=\"f\" fillok=\"f\" o:connecttype=\"rect\"/><o:lock v:ext=\"edit\" shapetype=\"t\"/></v:shapetype>";

/// The old drawing says which blocks of numbers it has.
fn claim(vml: &mut String, block: u32) {
    if let Some(i) = vml.find("<o:idmap")
        && let Some(a) = vml[i..].find("data=\"").map(|d| i + d + 6)
        && let Some(z) = vml[a..].find('"').map(|z| a + z)
        && !vml[a..z].split(',').any(|n| n.trim() == block.to_string())
    {
        vml.insert_str(z, &format!(",{block}"));
    }
}

/// Said of a shape's look: one of the settings of its `style`.
fn style(shape: &mut String, name: &str, value: Option<&str>) {
    let Some(end) = shape.find('>') else { return };
    let Some((a, quote)) = ["style='", "style=\""].iter().find_map(|s| Some((shape[..end].find(s)? + s.len(), s.chars().last()?))) else { return };
    let Some(z) = shape[a..].find(quote).map(|z| a + z) else { return };
    let mut all: Vec<String> = shape[a..z].split(';').map(str::trim).filter(|s| !s.is_empty() && s.split(':').next().is_some_and(|n| n.trim() != name)).map(str::to_string).collect();
    all.extend(value.map(|v| format!("{name}:{v}")));
    shape.replace_range(a..z, &all.join(";"));
}

/// What a sheet keeps with its controls as they are now. None where they are as they were read.
pub fn settled(wb: &Workbook, si: usize) -> Option<Preserved> {
    let sheet = wb.sheet(si)?;
    let was = read(sheet);
    if sheet.controls.is_empty() && was.is_empty() {
        return None;
    }
    let mut p: Preserved = sheet.preserved.as_deref().cloned().unwrap_or_default();
    let mut vml = p.vml.as_ref().map(|v| String::from_utf8_lossy(&v.data).into_owned());
    let mut any = false;
    for old in was.iter().filter(|o| !sheet.controls.iter().any(|c| c.file == o.file)) {
        taken_out(&mut p, &mut vml, old.file);
        any = true;
    }
    let rows = listed(&p);
    let mut last = [
        vml.as_deref().into_iter().flat_map(crate::passthrough::shape_numbers).max().unwrap_or(0) as u32,
        rows.iter().filter_map(|r| r.attr_u32("shapeId")).max().unwrap_or(0),
    ]
    .into_iter()
    .fold(0, u32::max);
    if last < BLOCK {
        last = BLOCK * (si as u32 + 1);
    }
    let hidden = |c: &Control| sheet.tags.get(&c.id).is_some_and(|t| t.hidden);
    for c in &sheet.controls {
        let now = &Control { value: wb.control_says(si, c), first: c.kind == ControlKind::Option && sheet.options_with(c.id).first() == Some(&c.id), ..c.clone() };
        if let Some(old) = was.iter().find(|o| o.file == c.file) {
            // Which is the first of a choice is said anew only where the choice has others in it.
            let same = |all: &[Control]| all.iter().filter(|x| x.kind == ControlKind::Option).map(|x| x.file).collect::<Vec<_>>();
            let now = &Control { first: if same(&sheet.controls) == same(&was) { old.first } else { now.first }, ..now.clone() };
            any |= changed(sheet, now, old, hidden(c), &rows, &mut p, &mut vml);
            continue;
        }
        any = true;
        last += 1;
        if last % BLOCK == 0 {
            last += 1;
        }
        let file = last;
        let rel = format!("rIdMade{file}");
        let over = vml.as_deref().map_or(0, |v| shape_spans(v).len()) + 1;
        let (part, entry, mut shape, drawn) = made(sheet, now, file, &rel, over);
        if hidden(c) {
            style(&mut shape, "visibility", Some("hidden"));
        }
        let name = (0..).map(|n| if n == 0 { format!("xl/ctrlProps/ctrlProp{file}.xml") } else { format!("xl/ctrlProps/ctrlProp{file}_{n}.xml") }).find(|n| !p.parts.iter().any(|q| q.name.trim_start_matches('/').eq_ignore_ascii_case(n))).unwrap_or_default();
        p.parts.push(PreservedPart { name: name.clone(), content_type: CT.into(), data: Arc::from(part.into_bytes()), rels: vec![] });
        p.rels.push(PreservedRel { id: rel, rel_type: REL.into(), target: name, external: false });
        // Into the last list there is, which a file with a fallback has after it.
        match p.elements.iter_mut().find(|e| e.slot == "controls" && e.xml.contains("</controls>")) {
            Some(e) => {
                let at = e.xml.find("</controls>").unwrap_or(0);
                e.xml.insert_str(at, &entry);
            }
            None => p.elements.push(PreservedXml { slot: "controls".into(), xml: format!("<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\" xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><mc:Choice Requires=\"x14\"><controls>{entry}</controls></mc:Choice></mc:AlternateContent>") }),
        }
        p.elements.push(PreservedXml { slot: slot(file), xml: drawn });
        let v = vml.get_or_insert_with(|| blank(file / BLOCK));
        claim(v, file / BLOCK);
        if !v.contains("id=\"_x0000_t201\"") {
            shape.insert_str(0, KIND);
        }
        let end = v.rfind("</xml>").unwrap_or(v.len());
        v.insert_str(end, &shape);
    }
    if !any {
        return None;
    }
    match vml {
        // Nothing is left to draw.
        Some(v) if shape_spans(&v).is_empty() => p.vml = None,
        Some(v) => {
            let data = Arc::from(v.into_bytes());
            match &mut p.vml {
                Some(part) => part.data = data,
                None => p.vml = Some(PreservedPart { name: "xl/drawings/vmlDrawing1.vml".into(), content_type: "application/vnd.openxmlformats-officedocument.vmlDrawing".into(), data, rels: vec![] }),
            }
        }
        None => {}
    }
    Some(p)
}

/// One of the file's, written into its pieces where it is otherwise now. Whether it was.
fn changed(sheet: &Sheet, now: &Control, old: &Control, hidden: bool, rows: &[El], p: &mut Preserved, vml: &mut Option<String>) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    let (a, b) = (&now.anchor, &old.anchor);
    let shifted = a.cell != b.cell || a.mode != b.mode || !near(a.dx, b.dx) || !near(a.dy, b.dy) || !near(a.width, b.width) || !near(a.height, b.height);
    let set: Vec<_> = said(now).into_iter().zip(said(old)).filter(|(n, o)| n != o).map(|(n, _)| n).collect();
    let (worded, named) = (now.words != old.words, now.name != old.name);
    let printed = now.unprinted != old.unprinted;
    let span = vml.as_deref().and_then(|v| shape(v, now.file));
    let mut turned = span.map(|(a, z)| vml.as_deref().unwrap_or_default()[a..z].to_string());
    let hid = turned.as_ref().is_some_and(|t| t.split('>').next().is_some_and(|h| h.contains("visibility:hidden")));
    if !shifted && set.is_empty() && !worded && !named && !printed && hid == hidden {
        return false;
    }
    if !set.is_empty() {
        let part = rows.iter().find(|c| c.attr_u32("shapeId") == Some(now.file)).and_then(|c| part_of(p, c));
        if let Some(part) = part.and_then(|i| p.parts.get_mut(i)) {
            let mut raw = String::from_utf8_lossy(&part.data).into_owned();
            for (name, _, v, _) in &set {
                if *name == "seltype" {
                    say(&mut raw, "selType", None);
                }
                say(&mut raw, name, v.as_deref());
            }
            part.data = Arc::from(raw.into_bytes());
        }
    }
    let place = stands(sheet, a);
    if let Some(shape) = &mut turned {
        for (_, name, _, v) in &set {
            say_old(shape, name, v.as_deref());
        }
        if shifted {
            say_old(shape, "Anchor", Some(&old_anchor(&place)));
            let (moves, sizes) = mode_of(a);
            say_old(shape, "MoveWithCells", (!moves).then_some(""));
            say_old(shape, "SizeWithCells", (!sizes).then_some(""));
        }
        if printed {
            say_old(shape, "PrintObject", now.unprinted.then_some("False"));
        }
        if worded {
            reword(shape, &now.words);
        }
        if hid != hidden {
            style(shape, "visibility", hidden.then_some("hidden"));
        }
    }
    for e in p.elements.iter_mut().filter(|e| e.slot == "controls") {
        let Some((a, z)) = entry(&e.xml, now.file) else { continue };
        let mut one = e.xml[a..z].to_string();
        if named {
            attr(&mut one, "<control ", "name", Some(&now.name));
        }
        if printed {
            attr(&mut one, "<controlPr", "print", now.unprinted.then_some("0"));
        }
        if shifted {
            moved(&mut one, "", &place);
            moved(&mut one, "x14:", &place);
            let (moves, sizes) = mode_of(&now.anchor);
            attr(&mut one, "<anchor", "sizeWithCells", sizes.then_some("1"));
            attr(&mut one, "<anchor", "moveWithCells", moves.then_some("1"));
        }
        e.xml.replace_range(a..z, &one);
    }
    for e in p.elements.iter_mut().filter(|e| e.slot == slot(now.file)) {
        if shifted {
            moved(&mut e.xml, "xdr:", &place);
            attr(&mut e.xml, "<xdr:twoCellAnchor", "editAs", match now.anchor.mode {
                AnchorMode::MoveAndSize => None,
                AnchorMode::MoveOnly => Some("oneCell"),
                AnchorMode::Absolute => Some("absolute"),
            });
        }
        if named {
            attr(&mut e.xml, "<xdr:cNvPr", "name", Some(&now.name));
        }
        if printed {
            attr(&mut e.xml, "<xdr:clientData", "fPrintsWithSheet", now.unprinted.then_some("0"));
        }
        if worded {
            reword_drawn(&mut e.xml, &now.words);
        }
    }
    if let (Some((a, z)), Some(shape), Some(v)) = (span, turned, vml) {
        v.replace_range(a..z, &shape);
    }
    true
}

/// How each control is drawn, for the sheet's drawing: its number among the objects, and its piece.
pub fn drawn(sheet: &Sheet, now: Option<&Preserved>) -> Vec<(u32, String)> {
    let Some(p) = now.or(sheet.preserved.as_deref()) else { return vec![] };
    let mut made: Vec<u32> = sheet.controls.iter().filter(|c| c.file == 0).map(|c| c.id).collect();
    made.reverse();
    let mut out = vec![];
    for e in &p.elements {
        let Some(file) = e.slot.strip_prefix("control:").and_then(|n| n.parse::<u32>().ok()) else { continue };
        // Those made here were put at the end, in their order.
        let Some(id) = sheet.controls.iter().find(|c| c.file == file).map(|c| c.id).or_else(|| made.pop()) else { continue };
        if let Some(raw) = crate::kept::again(sheet, &e.xml, None) {
            out.push((id, raw));
        }
    }
    out
}
