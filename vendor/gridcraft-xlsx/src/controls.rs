//! Form controls: read from the list a sheet keeps of them, their own parts and the old drawing that has their words, and written back into those three where one says or stands otherwise. (Studio addition.)

use std::sync::Arc;

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS};
use gridcraft_model::{Anchor, AnchorMode, Control, ControlKind, Preserved, Sheet, Workbook};

use crate::passthrough::shape_spans;
use crate::xml::{self, El, esc_attr};

const EMU: f64 = 9525.;

/// Where how a control is drawn is kept.
pub fn slot(id: u32) -> String {
    format!("control:{id}")
}

/// The control an entry of the drawing draws.
pub fn drawn_id(raw: &str) -> Option<u32> {
    raw.split("compatExt").nth(1)?.split("_x0000_s").nth(1)?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

pub fn any_drawn(sheet: &Sheet) -> bool {
    sheet.preserved.iter().flat_map(|p| &p.elements).any(|e| e.slot.starts_with("control:"))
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
        out.push(Control {
            id,
            kind,
            name: c.attr("name").unwrap_or_default().to_string(),
            words: shape(&vml, id).map(|(a, z)| words(&vml[a..z])).unwrap_or_default(),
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
            several: matches!(x.attr("selType").or_else(|| x.attr("seltype")), Some("multi" | "extended" | "Multi" | "Extended")),
            picked: x.attr("multiSel").map(|m| m.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default(),
            lines: x.attr_u32("dropLines").unwrap_or(8),
        });
    }
    out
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
        shape.insert_str(at, &format!("{open}{}{close}", xml::esc(v)));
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

/// What a sheet keeps with its controls as they are now. None where they are as they were read.
pub fn settled(wb: &Workbook, si: usize) -> Option<Preserved> {
    let sheet = wb.sheet(si)?;
    if sheet.controls.is_empty() {
        return None;
    }
    let was = read(sheet);
    let mut p: Preserved = sheet.preserved.as_deref()?.clone();
    let rows = listed(&p);
    let mut vml = p.vml.as_ref().map(|v| String::from_utf8_lossy(&v.data).into_owned());
    let mut any = false;
    for now in &sheet.controls {
        let Some(old) = was.iter().find(|c| c.id == now.id) else { continue };
        let now = &Control { value: wb.control_says(si, now), ..now.clone() };
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        let (a, b) = (&now.anchor, &old.anchor);
        let shifted = a.cell != b.cell || !near(a.dx, b.dx) || !near(a.dy, b.dy) || !near(a.width, b.width) || !near(a.height, b.height);
        let other = now.value != old.value || now.link != old.link || now.source != old.source || now.picked != old.picked;
        if !shifted && !other {
            continue;
        }
        any = true;
        let place = stands(sheet, a);
        let mut turned = vml.as_deref().and_then(|v| shape(v, now.id)).map(|(a, z)| (a, z, vml.as_deref().unwrap_or_default()[a..z].to_string()));
        if other {
            let mut set: Vec<(&str, &str, Option<String>)> = vec![("fmlaLink", "FmlaLink", now.link.clone()), ("fmlaRange", "FmlaRange", now.source.clone())];
            let some = |n: i64| (n != 0).then(|| n.to_string());
            match now.kind {
                ControlKind::Check | ControlKind::Option => set.push(("checked", "Checked", some(now.value))),
                ControlKind::Spin | ControlKind::Scroll => set.push(("val", "Val", Some(now.value.to_string()))),
                ControlKind::List | ControlKind::Drop => {
                    set.push(("sel", "Sel", some(now.value)));
                    let picked: Vec<String> = now.picked.iter().map(u32::to_string).collect();
                    set.push(("multiSel", "MultiSel", (!picked.is_empty()).then(|| picked.join(", "))));
                }
                _ => {}
            }
            let part = rows.iter().find(|c| c.attr_u32("shapeId") == Some(now.id)).and_then(|c| part_of(&p, c));
            if let Some(part) = part.and_then(|i| p.parts.get_mut(i)) {
                let mut raw = String::from_utf8_lossy(&part.data).into_owned();
                for (name, _, v) in &set {
                    let said = match (*name, v.as_deref()) {
                        ("checked", Some("1")) => Some("Checked"),
                        ("checked", Some(_)) => Some("Mixed"),
                        (_, v) => v,
                    };
                    say(&mut raw, name, said);
                }
                part.data = Arc::from(raw.into_bytes());
            }
            if let Some((.., shape)) = &mut turned {
                set.iter().for_each(|(_, name, v)| say_old(shape, name, v.as_deref()));
            }
        }
        if shifted {
            if let Some((.., shape)) = &mut turned {
                let px = |v: i64| (v as f64 / EMU).round() as i64;
                let (f, t) = (&place.from, &place.to);
                say_old(shape, "Anchor", Some(&format!("{}, {}, {}, {}, {}, {}, {}, {}", f.0, px(f.1), f.2, px(f.3), t.0, px(t.1), t.2, px(t.3))));
            }
            let marks = [format!("shapeId=\"{}\"", now.id)];
            for e in p.elements.iter_mut().filter(|e| e.slot == "controls") {
                let mut from = 0;
                while let Some(a) = e.xml[from..].find("<control ").map(|a| from + a) {
                    let z = e.xml[a..].find("</control>").map_or(e.xml.len(), |z| a + z + "</control>".len());
                    let mut one = e.xml[a..z].to_string();
                    if one.split('>').next().is_some_and(|head| head.contains(&marks[0])) {
                        moved(&mut one, "", &place);
                        moved(&mut one, "x14:", &place);
                    }
                    e.xml.replace_range(a..z, &one);
                    from = a + one.len();
                }
            }
            for e in p.elements.iter_mut().filter(|e| e.slot == slot(now.id)) {
                moved(&mut e.xml, "xdr:", &place);
            }
        }
        if let (Some((a, z, shape)), Some(v)) = (turned, &mut vml) {
            v.replace_range(a..z, &shape);
        }
    }
    if !any {
        return None;
    }
    if let (Some(part), Some(v)) = (&mut p.vml, vml) {
        part.data = Arc::from(v.into_bytes());
    }
    Some(p)
}

/// How the controls are drawn, for the drawing's end.
pub fn drawn(sheet: &Sheet, now: Option<&Preserved>) -> String {
    let Some(p) = now.or(sheet.preserved.as_deref()) else { return String::new() };
    p.elements.iter().filter(|e| e.slot.starts_with("control:")).filter_map(|e| crate::kept::again(sheet, &e.xml, None)).collect()
}
