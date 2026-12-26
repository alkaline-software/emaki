//! Objects of a sheet put together in one, and taken apart, as the file has groups: what each says of itself in its own XML goes along. (Studio addition.)

use std::sync::Arc;

use gridcraft_core::CellRef;
use gridcraft_model::{Anchor, Color, Grouped, Member, PreservedPart, PreservedRel, PreservedXml, Shape, ShapeFormat, ShapeKind, Sheet, Theme, Turned};

use crate::drawing::{Obj, anchor_open, image_content_type, image_ext, write_drawing};
use crate::kept::spans;
use crate::patch::{at, put};

const EMU: f64 = crate::tables::EMU_PER_PX;
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

/// Left, top, width and height in the grid.
fn frame(sheet: &Sheet, a: &Anchor) -> [f64; 4] {
    [sheet.col_left(a.cell.col) + f64::from(a.dx), sheet.row_top(a.cell.row) + f64::from(a.dy), f64::from(a.width), f64::from(a.height)]
}

fn anchored(sheet: &Sheet, [x, y, w, h]: [f64; 4], like: &Anchor) -> Anchor {
    let (x, y) = (x.max(0.), y.max(0.));
    let (col, row) = (sheet.col_at(x), sheet.row_at(y));
    Anchor { cell: CellRef::new(row, col), dx: (x - sheet.col_left(col)) as f32, dy: (y - sheet.row_top(row)) as f32, width: w as f32, height: h as f32, mode: like.mode }
}

fn xfrm([x, y, w, h]: [f64; 4], place: Turned, more: &str) -> String {
    let e = |v: f64| (v * EMU).round() as i64;
    let turned = crate::patch::xfrm(&Anchor { width: 0., height: 0., ..Default::default() }, place);
    let open = &turned[..turned.find('>').unwrap_or(0)];
    format!("{open}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>{more}</a:xfrm>", e(x), e(y), e(w), e(h))
}

/// The element an anchor holds, by its name, with its anchor's namespaces said in it.
fn held(raw: &str) -> Option<(String, String)> {
    crate::kept::children(raw)?.into_iter().find(|(n, _)| matches!(n.as_str(), "sp" | "cxnSp" | "pic" | "grpSp"))
}

/// Puts an element's place in it.
fn placed(name: &str, el: &str, at_: [f64; 4], place: Turned) -> Option<String> {
    let mut el = format!("<x>{el}</x>");
    if name == "grpSp" {
        let kept: String = ["chOff", "chExt"].iter().filter_map(|n| at(&el, &["grpSp", "grpSpPr", "xfrm", n])).map(|(a, z)| el[a..z].to_string()).collect();
        put(&mut el, &["grpSp", "grpSpPr"], &["xfrm"], &[], &xfrm(at_, place, &kept))?;
    } else {
        put(&mut el, &[name, "spPr"], &["xfrm"], &[], &xfrm(at_, place, ""))?;
    }
    Some(el[3..el.len() - 4].to_string())
}

/// Puts pictures and shapes together, by their numbers; the number of the group they make.
pub fn group(sheet: &mut Sheet, images: &[u32], shapes: &[u32], theme: &Theme, id: u32) -> Option<u32> {
    let mut members: Vec<([f64; 4], Turned, Member, String, String)> = vec![];
    let mut files = vec![];
    // In the order they lie over each other: the pictures are drawn first.
    for (n, img) in sheet.images.iter().filter(|i| images.contains(&i.id)).enumerate() {
        let rid = format!("rIdGrouped{id}x{n}");
        let whole = write_drawing(sheet, theme, &[Obj::Image(img, rid.clone())], false);
        let (name, el) = held(&crate::kept::children(&whole)?.into_iter().next()?.1)?;
        let ext = image_ext(&img.mime, &img.data);
        files.push((rid, format!("xl/media/grouped{id}x{n}.{ext}"), image_content_type(ext), img.data.clone()));
        members.push((frame(sheet, &img.anchor), img.look.place, Member::Picture(Arc::new(img.clone())), name, el));
    }
    for sh in sheet.shapes.iter().filter(|s| shapes.contains(&s.id) && !crate::kept::is_stranger(s)) {
        let whole = write_drawing(sheet, theme, &[Obj::Shape(sh)], false);
        let (name, el) = held(&crate::kept::children(&whole)?.into_iter().next()?.1)?;
        members.push((frame(sheet, &sh.anchor), sh.format.place, Member::Shape(Box::new(sh.clone())), name, el));
    }
    if members.len() < 2 {
        return None;
    }
    let first = sheet.images.iter().find(|i| images.contains(&i.id)).map(|i| i.anchor).or_else(|| sheet.shapes.iter().find(|s| shapes.contains(&s.id)).map(|s| s.anchor))?;
    let edge = |f: fn(f64, f64) -> f64, of: fn(&[f64; 4]) -> f64| members.iter().map(|m| of(&m.0)).reduce(f).unwrap_or(0.);
    let (l, t) = (edge(f64::min, |a| a[0]), edge(f64::min, |a| a[1]));
    let (r, b) = (edge(f64::max, |a| a[0] + a[2]), edge(f64::max, |a| a[1] + a[3]));
    let whole = [l, t, (r - l).max(1.), (b - t).max(1.)];
    let anchor = anchored(sheet, whole, &first);
    // Those made here have numbers of their own again.
    let mut next = crate::kept::last_id(sheet.preserved.iter().flat_map(|p| &p.elements).map(|e| e.xml.as_str())).max(1) + 1;
    let mut inner = String::new();
    let mut group = vec![];
    for (at_, place, what, name, el) in members {
        let own = match &what {
            Member::Picture(i) => i.id,
            Member::Shape(s) => s.id,
        };
        let mut el = placed(&name, &el, at_, place)?;
        if crate::kept::raw(sheet, own).is_none() {
            if let Some(a) = el.find("cNvPr id=\"").map(|a| a + 10) {
                let z = a + el[a..].find('"')?;
                el.replace_range(a..z, &next.to_string());
                next += 1;
            }
        }
        inner.push_str(&el);
        let part = [(at_[0] - l) / whole[2], (at_[1] - t) / whole[3], at_[2] / whole[2], at_[3] / whole[3]].map(|v| v as f32);
        group.push(Grouped { at: part, what });
    }
    let (open, close) = anchor_open(sheet, &anchor, false);
    let e = |v: f64| (v * EMU).round() as i64;
    let child = format!("<a:chOff x=\"{}\" y=\"{}\"/><a:chExt cx=\"{}\" cy=\"{}\"/>", e(l), e(t), e(whole[2]), e(whole[3]));
    let head = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
    let raw = format!(
        "{}<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{next}\" name=\"Group {id}\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>{}</xdr:grpSpPr>{inner}</xdr:grpSp><xdr:clientData/>{close}",
        open.replacen("<xdr:twoCellAnchor", &format!("<xdr:twoCellAnchor {head}"), 1),
        xfrm(whole, Turned::default(), &child)
    );
    // It lies where the highest of its things lay.
    let mut stack = sheet.stack();
    let top = stack.iter().rposition(|x| images.contains(x) || shapes.contains(x)).unwrap_or(0);
    stack[top] = id;
    stack.retain(|x| !images.contains(x) && !shapes.contains(x));
    sheet.order = stack;
    sheet.images.retain(|i| !images.contains(&i.id));
    sheet.shapes.retain(|s| !shapes.contains(&s.id));
    sheet.shapes.push(Shape { id, kind: ShapeKind::Rectangle, anchor, fill: Color::Auto, line: Color::Auto, text: String::new(), format: ShapeFormat { no_line: true, group, ..Default::default() } });
    let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
    for (rid, name, kind, data) in files {
        p.parts.push(PreservedPart { name: name.clone(), content_type: kind.into(), data: data.into(), rels: vec![] });
        p.package_rels.push(PreservedRel { id: rid, rel_type: REL_IMAGE.into(), target: name, external: false });
    }
    p.elements.push(PreservedXml { slot: crate::kept::slot(id), xml: raw });
    Some(id)
}

/// An object kept as its own text alone, which is a group of shapes, made one the model knows: what a diagram becomes as it is made shapes.
pub fn adopt(sheet: &mut Sheet, id: u32) -> Option<()> {
    let raw = crate::kept::raw(sheet, id)?.to_string();
    let (_, el) = held(&raw)?;
    let el = crate::xml::parse(el.as_bytes()).ok()?;
    let kept = sheet.preserved.clone()?;
    let mut group = vec![];
    let mut file = |rid: &str| {
        let part = kept.package_rels.iter().find(|r| r.id == rid && !r.external).and_then(|r| kept.parts.iter().find(|p| p.name == r.target));
        Ok(part.map(|p| (p.name.clone(), p.data.to_vec())))
    };
    crate::drawing::read_group(&mut file, &el, [0., 0., 1., 1.], &mut group).ok()?;
    let shape = sheet.shapes.iter_mut().find(|s| s.id == id).filter(|_| !group.is_empty())?;
    *shape = Shape { id, kind: ShapeKind::Rectangle, anchor: shape.anchor, fill: Color::Auto, line: Color::Auto, text: String::new(), format: ShapeFormat { no_line: true, group, ..Default::default() } };
    Some(())
}

/// Takes a group apart; the numbers its things have, from `next` on.
pub fn ungroup(sheet: &mut Sheet, id: u32, next: u32) -> Option<Vec<(bool, u32)>> {
    let sh = sheet.shapes.iter().find(|s| s.id == id && !s.format.group.is_empty())?.clone();
    let raw = crate::kept::raw(sheet, id)?.to_string();
    let (_, el) = held(&raw)?;
    let kids: Vec<(String, String)> = {
        let under = crate::kept::decls(&el);
        spans(&el)?.into_iter().filter(|k| matches!(k.0.as_str(), "sp" | "cxnSp" | "pic" | "grpSp")).map(|(n, a, z)| (n, crate::kept::with(&el[a..z], &under))).collect()
    };
    // A group in it is flat in the model: such a one is taken apart whole.
    let flat = kids.iter().all(|k| k.0 != "grpSp") && kids.len() == sh.format.group.len();
    if !flat {
        return None;
    }
    let whole = frame(sheet, &sh.anchor);
    let mut out = vec![];
    let mut elements = vec![];
    for (n, ((name, el), g)) in kids.into_iter().zip(&sh.format.group).enumerate() {
        let new = next + n as u32;
        let at_ = [whole[0] + f64::from(g.at[0]) * whole[2], whole[1] + f64::from(g.at[1]) * whole[3], f64::from(g.at[2]) * whole[2], f64::from(g.at[3]) * whole[3]];
        let anchor = anchored(sheet, at_, &sh.anchor);
        let place = match &g.what {
            Member::Picture(i) => i.look.place,
            Member::Shape(s) => s.format.place,
        };
        let body = placed(&name, &el, [0., 0., at_[2], at_[3]], place)?;
        let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, &anchor, place), false);
        let head = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"";
        elements.push(PreservedXml { slot: crate::kept::slot(new), xml: format!("{}{body}<xdr:clientData/>{close}", open.replacen("<xdr:twoCellAnchor", &format!("<xdr:twoCellAnchor {head}"), 1)) });
        match &g.what {
            Member::Picture(i) => sheet.images.push(gridcraft_model::Image { id: new, anchor, ..(**i).clone() }),
            Member::Shape(s) => sheet.shapes.push(Shape { id: new, anchor, ..(**s).clone() }),
        }
        out.push((matches!(g.what, Member::Picture(_)), new));
    }
    let mut stack = sheet.stack();
    stack.retain(|x| !out.iter().any(|o| o.1 == *x));
    let at_ = stack.iter().position(|x| *x == id).unwrap_or(stack.len());
    stack.splice(at_..(at_ + 1).min(stack.len()), out.iter().map(|o| o.1));
    sheet.order = stack;
    sheet.shapes.retain(|s| s.id != id);
    let p = Arc::make_mut(sheet.preserved.get_or_insert_default());
    p.elements.retain(|e| e.slot != crate::kept::slot(id));
    p.elements.extend(elements);
    Some(out)
}

// ---------------------------------------------------------------- groups with form controls in them

const XDR: &str = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"";
const MC: &str = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"";
const A14: &str = "xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\"";

/// Whether an entry of the drawing is a group with form controls in it, which are read one by one.
pub fn is_tied(raw: &str) -> bool {
    raw.contains("grpSp>") && raw.contains("compatExt")
}

/// The anchor an entry holds, out of the choices it may stand in, by itself.
fn anchor_of(raw: &str) -> Option<String> {
    let mut raw = raw.to_string();
    for _ in 0..4 {
        let name = raw.get(1..)?.split(|c: char| c.is_whitespace() || c == '>').next()?.rsplit(':').next()?.to_string();
        match name.as_str() {
            "AlternateContent" => raw = crate::kept::children(&raw)?.into_iter().find(|k| k.0 == "Choice")?.1,
            "Choice" => raw = crate::kept::children(&raw)?.into_iter().next()?.1,
            _ => return Some(raw),
        }
    }
    None
}

fn alone(sheet: &Sheet, at_: [f64; 4], like: &Anchor, name: &str, el: &str) -> Option<String> {
    let control = el.contains("compatExt");
    let place = crate::xml::parse(el.as_bytes()).ok().map(|e| crate::patch::read_place(e.path(&[if name == "grpSp" { "grpSpPr" } else { "spPr" }, "xfrm"]))).unwrap_or_default();
    let body = placed(name, el, if control { [0.; 4] } else { [0., 0., at_[2], at_[3]] }, place)?;
    let (open, close) = anchor_open(sheet, &crate::patch::on_side(sheet, &anchored(sheet, at_, like), place), false);
    let whole = format!("{}{body}<xdr:clientData/>{close}", open.replacen("<xdr:twoCellAnchor", &format!("<xdr:twoCellAnchor {XDR}"), 1));
    Some(if control { format!("<mc:AlternateContent {MC}><mc:Choice {A14} Requires=\"a14\">{whole}</mc:Choice><mc:Fallback/></mc:AlternateContent>") } else { whole })
}

/// A group with form controls in it, as entries of their own: what it is called, whether it is hidden, and each. None where it cannot be read.
pub fn parted(raw: &str, sheet: &Sheet) -> Option<(String, bool, Vec<String>)> {
    let anchor = anchor_of(raw)?;
    let like = crate::drawing::read_anchor(&crate::xml::parse(anchor.as_bytes()).ok()?, sheet)?;
    fn walk(sheet: &Sheet, el: &str, at_: [f64; 4], like: &Anchor, deep: u8, out: &mut Vec<String>) -> Option<()> {
        let whole = crate::xml::parse(el.as_bytes()).ok()?;
        let x = whole.path(&["grpSpPr", "xfrm"])?;
        let two = |name: &str, a: &str, b: &str| x.child(name).map(|e| (e.attr_i64(a).unwrap_or(0) as f64, e.attr_i64(b).unwrap_or(0) as f64));
        let (off, ext) = (two("chOff", "x", "y").or_else(|| two("off", "x", "y"))?, two("chExt", "cx", "cy").or_else(|| two("ext", "cx", "cy"))?);
        for (name, kid) in crate::kept::children(el)? {
            if !matches!(name.as_str(), "sp" | "cxnSp" | "pic" | "grpSp") {
                continue;
            }
            let k = crate::xml::parse(kid.as_bytes()).ok()?;
            let kx = k.path(&[if name == "grpSp" { "grpSpPr" } else { "spPr" }, "xfrm"])?;
            let of = |name: &str, a: &str| kx.child(name).and_then(|e| e.attr_i64(a)).unwrap_or(0) as f64;
            let (w, h) = (ext.0.max(1.), ext.1.max(1.));
            let frame = [at_[0] + (of("off", "x") - off.0) / w * at_[2], at_[1] + (of("off", "y") - off.1) / h * at_[3], of("ext", "cx") / w * at_[2], of("ext", "cy") / h * at_[3]];
            if name == "grpSp" && kid.contains("compatExt") && deep < 8 {
                walk(sheet, &kid, frame, like, deep + 1, out)?;
            } else {
                out.push(alone(sheet, frame, like, &name, &kid)?);
            }
        }
        Some(())
    }
    let (_, el) = held(&anchor)?;
    let mut out = vec![];
    walk(sheet, &el, frame(sheet, &like), &like, 0, &mut out)?;
    let whole = crate::xml::parse(el.as_bytes()).ok()?;
    let words = whole.path(&["nvGrpSpPr", "cNvPr"]);
    Some((words.and_then(|w| w.attr("name")).unwrap_or_default().to_string(), words.is_some_and(|w| w.flag("hidden", false)), out))
}

/// Where each object stands, by its number.
pub fn frame_of(sheet: &Sheet, id: u32) -> Option<([f64; 4], Turned)> {
    let still = Turned::default();
    let (a, place) = sheet
        .controls
        .iter()
        .find(|c| c.id == id)
        .map(|c| (&c.anchor, still))
        .or_else(|| sheet.shapes.iter().find(|c| c.id == id).map(|c| (&c.anchor, c.format.place)))
        .or_else(|| sheet.images.iter().find(|c| c.id == id).map(|c| (&c.anchor, c.look.place)))
        .or_else(|| sheet.charts.iter().find(|c| c.id == id).map(|c| (&c.anchor, still)))?;
    Some((frame(sheet, a), place))
}

/// The entries of a drawing with those of one group written as one, where the topmost of them lay.
pub(crate) fn tied(sheet: &Sheet, mut pieces: Vec<(u32, String)>) -> Vec<(u32, String)> {
    let mut next = crate::kept::last_id(pieces.iter().filter(|p| !p.1.contains("compatExt")).map(|p| p.1.as_str())).max(1) + 1;
    for tie in &sheet.ties {
        let mut inner = String::new();
        let mut edges: Option<[f64; 4]> = None;
        let mut mode = None;
        for (id, piece) in pieces.iter().filter(|p| tie.of.contains(&p.0)) {
            let Some((at_, place)) = frame_of(sheet, *id) else { continue };
            let Some((name, el)) = anchor_of(piece).and_then(|a| held(&a)) else { continue };
            let Some(el) = placed(&name, &el, at_, place) else { continue };
            inner.push_str(&el);
            let e = [at_[0], at_[1], at_[0] + at_[2], at_[1] + at_[3]];
            edges = Some(edges.map_or(e, |w| [w[0].min(e[0]), w[1].min(e[1]), w[2].max(e[2]), w[3].max(e[3])]));
            mode = mode.or_else(|| sheet.controls.iter().find(|c| c.id == *id).map(|c| c.anchor));
        }
        let Some([l, t, r, b]) = edges else { continue };
        let whole = [l, t, (r - l).max(1.), (b - t).max(1.)];
        let e = |v: f64| (v * EMU).round() as i64;
        let child = format!("<a:chOff x=\"{}\" y=\"{}\"/><a:chExt cx=\"{}\" cy=\"{}\"/>", e(l), e(t), e(whole[2]), e(whole[3]));
        let (open, close) = anchor_open(sheet, &anchored(sheet, whole, &mode.unwrap_or_default()), false);
        let tag = sheet.tags.get(&tie.id);
        let name = tag.map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Group {}", tie.id));
        let raw = format!(
            "<mc:AlternateContent {MC}><mc:Choice {A14} Requires=\"a14\">{open}<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{next}\" name=\"{}\"{}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>{}</xdr:grpSpPr>{inner}</xdr:grpSp><xdr:clientData/>{close}</mc:Choice><mc:Fallback/></mc:AlternateContent>",
            crate::xml::esc_attr(&name),
            if tag.is_some_and(|t| t.hidden) { " hidden=\"1\"" } else { "" },
            xfrm(whole, Turned::default(), &child)
        );
        next += 1;
        let at_ = pieces.iter().rposition(|p| tie.of.contains(&p.0)).unwrap_or(0);
        pieces[at_] = (tie.id, raw);
        pieces.retain(|p| !tie.of.contains(&p.0));
    }
    pieces
}

/// Puts objects together where a form control is among them: they lie one over another from where the highest lay. Whether it did.
pub fn tie(sheet: &mut Sheet, ids: &[u32], id: u32) -> bool {
    // Of a group among them, its own.
    let mut all: Vec<u32> = ids.iter().flat_map(|i| sheet.ties.iter().find(|t| t.id == *i).map_or_else(|| vec![*i], |t| t.of.clone())).collect();
    let was = sheet.stack();
    all.retain(|i| was.contains(i));
    all.sort_by_key(|i| was.iter().position(|x| x == i));
    all.dedup();
    if all.len() < 2 {
        return false;
    }
    for i in ids.iter().filter(|i| sheet.ties.iter().any(|t| t.id == **i)) {
        sheet.tags.remove(i);
    }
    sheet.ties.retain(|t| !ids.contains(&t.id));
    let top = was.iter().rposition(|x| all.contains(x)).unwrap_or(0);
    let mut order: Vec<u32> = was[..=top].iter().filter(|x| !all.contains(x)).copied().collect();
    order.extend(&all);
    order.extend(&was[top + 1..]);
    sheet.order = order;
    sheet.ties.push(gridcraft_model::Tie { id, of: all });
    // Named as Excel names a new one, after the last number there is.
    let last = |name: &str| name.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok()).filter(|n| *n < 1_000_000);
    let n = sheet.controls.iter().filter_map(|c| last(&c.name)).chain(sheet.tags.values().filter_map(|t| last(&t.name))).max().unwrap_or(was.len() as u32) + 1;
    sheet.tags.insert(id, gridcraft_model::ObjectTag { name: format!("Group {n}"), hidden: false });
    true
}

/// Lets them go again; those it had.
pub fn untie(sheet: &mut Sheet, id: u32) -> Option<Vec<u32>> {
    let at_ = sheet.ties.iter().position(|t| t.id == id)?;
    sheet.tags.remove(&id);
    Some(sheet.ties.remove(at_).of)
}
