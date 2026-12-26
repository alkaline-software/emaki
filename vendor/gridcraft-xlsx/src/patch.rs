//! What a picture and a shape look like, read from their XML and put into it where it is: whatever else the file says of them stays. (Studio addition.)

use std::fmt::Write as _;

use gridcraft_core::CellRef;
use gridcraft_model::{Anchor, Color, Image, PictureLook, Recolor, Shape, Sheet, Theme, Turned};

use crate::drawing::{dml_color, srgb};
use crate::kept::spans;
use crate::xml::El;

const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];

pub fn read_place(x: Option<&El>) -> Turned {
    let Some(x) = x else { return Turned::default() };
    Turned { angle: (x.attr_f64("rot").unwrap_or(0.) / 60_000.).rem_euclid(360.) as f32, flip_h: x.flag("flipH", false), flip_v: x.flag("flipV", false) }
}

pub fn read_look(pic: &El) -> PictureLook {
    let part = |e: Option<&El>, k: &str| e.and_then(|e| e.attr_f64(k)).map_or(0., |v| (v / 100_000.) as f32);
    let cut = pic.path(&["blipFill", "srcRect"]);
    let blip = pic.path(&["blipFill", "blip"]);
    let light = blip.and_then(|b| b.child("lum"));
    // Office's newer corrections stand in an extension of the picture.
    let newer = blip.and_then(|b| b.child("extLst")).into_iter().flat_map(|l| l.kids("ext")).find_map(|e| e.path(&["imgProps", "imgLayer", "imgEffect", "brightnessContrast"]));
    let hundredth = |e: Option<&El>, k: &str| e.and_then(|e| e.attr_f64(k)).map_or(0, |v| (v / 1000.).round() as i32);
    let recolor = blip.map_or(Recolor::None, |b| {
        if b.child("grayscl").is_some() {
            Recolor::Grayscale
        } else if let Some(x) = b.child("biLevel") {
            Recolor::BlackAndWhite((x.attr_f64("thresh").unwrap_or(50_000.) / 1000.).round() as u8)
        } else if let Some(d) = b.child("duotone") {
            let wrapped = |c: &El| dml_color(&El { children: vec![c.clone()], ..Default::default() });
            let mut inks = d.children.iter().filter_map(wrapped);
            Recolor::Duotone(inks.next().unwrap_or_default(), inks.next().unwrap_or_default())
        } else {
            Recolor::None
        }
    });
    let sp = pic.child("spPr");
    let ln = sp.and_then(|s| s.child("ln"));
    PictureLook {
        crop: [part(cut, "l"), part(cut, "t"), part(cut, "r"), part(cut, "b")],
        place: read_place(sp.and_then(|s| s.child("xfrm"))),
        bright: if newer.is_some() { hundredth(newer, "bright") } else { hundredth(light, "bright") },
        contrast: if newer.is_some() { hundredth(newer, "contrast") } else { hundredth(light, "contrast") },
        recolor,
        clear: blip.and_then(|b| b.child("alphaModFix")).map_or(0, |a| 100 - (a.attr_f64("amt").unwrap_or(100_000.) / 1000.).round().clamp(0., 100.) as u32),
        line: ln.and_then(|l| Some((dml_color(l.child("solidFill")?)?, (l.attr_f64("w").unwrap_or(9525.) / 12700.) as f32))),
    }
}

/// An anchor as the file has it from the frame the object has before it is turned, and the other way round: one on its side stands in the file as the frame it would have then.
pub fn on_side(sheet: &Sheet, a: &Anchor, place: Turned) -> Anchor {
    if !place.on_side() {
        return *a;
    }
    let (x, y) = (sheet.col_left(a.cell.col) + f64::from(a.dx), sheet.row_top(a.cell.row) + f64::from(a.dy));
    let (w, h) = (f64::from(a.width), f64::from(a.height));
    let (x, y) = ((x + (w - h) / 2.).max(0.), (y + (h - w) / 2.).max(0.));
    let (col, row) = (sheet.col_at(x), sheet.row_at(y));
    Anchor { cell: CellRef::new(row, col), dx: (x - sheet.col_left(col)) as f32, dy: (y - sheet.row_top(row)) as f32, width: a.height, height: a.width, mode: a.mode }
}

pub fn xfrm(a: &Anchor, place: Turned) -> String {
    let whole = crate::drawing::xfrm(a, "a:xfrm");
    let mut with = String::new();
    if place.angle != 0. {
        let _ = write!(with, " rot=\"{}\"", (f64::from(place.angle.rem_euclid(360.)) * 60_000.).round() as i64);
    }
    for (key, on) in [("flipH", place.flip_h), ("flipV", place.flip_v)] {
        if on {
            let _ = write!(with, " {key}=\"1\"");
        }
    }
    whole.replacen("<a:xfrm", &format!("<a:xfrm{with}"), 1)
}

/// The parts of a picture's look that stand in its `blip`.
fn effects(look: &PictureLook, theme: &Theme) -> String {
    let mut s = String::new();
    if look.clear > 0 {
        let _ = write!(s, "<a:alphaModFix amt=\"{}\"/>", 100_000 - look.clear.min(100) * 1000);
    }
    match look.recolor {
        Recolor::None => {}
        Recolor::Grayscale => s.push_str("<a:grayscl/>"),
        Recolor::BlackAndWhite(at) => {
            let _ = write!(s, "<a:biLevel thresh=\"{}\"/>", u32::from(at) * 1000);
        }
        Recolor::Duotone(a, b) => {
            let ink = |c: &Color| srgb(c, theme).unwrap_or_else(|| "<a:prstClr val=\"black\"/>".into());
            let _ = write!(s, "<a:duotone>{}{}</a:duotone>", ink(&a), ink(&b));
        }
    }
    if look.bright != 0 || look.contrast != 0 {
        let _ = write!(s, "<a:lum bright=\"{}\" contrast=\"{}\"/>", look.bright * 1000, look.contrast * 1000);
    }
    s
}

pub fn blip(rid: &str, look: &PictureLook, theme: &Theme) -> String {
    format!("<a:blip r:embed=\"{rid}\">{}</a:blip>", effects(look, theme))
}

pub fn cut(look: &PictureLook) -> String {
    if look.crop == [0.; 4] {
        return String::new();
    }
    let mut s = String::from("<a:srcRect");
    for (key, v) in ["l", "t", "r", "b"].iter().zip(look.crop) {
        if v != 0. {
            let _ = write!(s, " {key}=\"{}\"", (f64::from(v) * 100_000.).round() as i64);
        }
    }
    s + "/>"
}

pub fn line(color: Option<Color>, width: Option<f32>, dash: Option<&str>, theme: &Theme) -> String {
    let Some(c) = color.and_then(|c| srgb(&c, theme)) else { return String::new() };
    let dash = dash.map(|d| format!("<a:prstDash val=\"{}\"/>", crate::xml::esc_attr(d))).unwrap_or_default();
    format!("<a:ln w=\"{}\"><a:solidFill>{c}</a:solidFill>{dash}</a:ln>", (f64::from(width.unwrap_or(0.75)) * 12700.).round() as i64)
}

/// What a shape's handles are set to, by the names its outline has for them.
pub fn handles(prst: &str, all: &[f64]) -> String {
    // An outline with one handle calls it `adj`, one with more `adj1` and on.
    let one = all.len() == 1 && !matches!(prst, "rtl" | "curvedConnector3" | "bentConnector3");
    all.iter().enumerate().map(|(i, v)| format!("<a:gd name=\"adj{}\" fmla=\"val {}\"/>", if one { String::new() } else { (i + 1).to_string() }, v.round() as i64)).collect()
}

// ================================================================ into what is there

/// Where the element at a path of names under the first one stands.
pub fn at(raw: &str, path: &[&str]) -> Option<(usize, usize)> {
    let (mut a, mut z) = (0, raw.len());
    for name in path {
        let (_, x, y) = spans(&raw[a..z])?.into_iter().find(|s| s.0 == *name)?;
        (a, z) = (a + x, a + y);
    }
    Some((a, z))
}

/// Puts `new` among the children of the element at a path: in place of those called one of `names`, or after the last of those called one of `before`. With nothing to put, those are taken out.
pub fn put(raw: &mut String, parent: &[&str], names: &[&str], before: &[&str], new: &str) -> Option<()> {
    let (a, z) = at(raw, parent)?;
    let mut el = raw[a..z].to_string();
    if el.ends_with("/>") {
        // It held nothing.
        let name: String = el[1..].chars().take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>').collect();
        el.truncate(el.len() - 2);
        let _ = write!(el, "></{name}>");
    }
    let kids = spans(&el)?;
    let old: Vec<_> = kids.iter().filter(|k| names.contains(&k.0.as_str())).cloned().collect();
    let place = old.first().map(|o| o.1).or_else(|| kids.iter().filter(|k| before.contains(&k.0.as_str())).map(|k| k.2).max()).or_else(|| Some(el.find('>')? + 1))?;
    for (_, x, y) in old.iter().rev() {
        el.replace_range(*x..*y, "");
    }
    // It says for itself what its names are of.
    let new = if new.is_empty() { String::new() } else { named(new) };
    el.insert_str(place, &new);
    raw.replace_range(a..z, &el);
    Some(())
}

/// Each element of a run with the namespaces of `a:` and `xdr:` said in it.
fn named(xml: &str) -> String {
    let whole = format!("<x>{xml}</x>");
    let Some(all) = spans(&whole) else { return xml.to_string() };
    all.into_iter()
        .map(|(_, a, z)| {
            let el = &whole[a..z];
            let end = el.find([' ', '/', '>']).unwrap_or(el.len());
            let say = if el.starts_with("<c:") { format!(" xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"{NS_A}\"") } else if el.starts_with("<xdr:") { format!(" xmlns:xdr=\"{NS_XDR}\" xmlns:a=\"{NS_A}\"") } else { format!(" xmlns:a=\"{NS_A}\"") };
            format!("{}{say}{}", &el[..end], &el[end..])
        })
        .collect()
}

pub fn picture(raw: &str, was: &PictureLook, img: &Image, theme: &Theme) -> Option<String> {
    let now = &img.look;
    let mut raw = raw.to_string();
    if was.place != now.place {
        put(&mut raw, &["pic", "spPr"], &["xfrm"], &[], &xfrm(&img.anchor, now.place))?;
    }
    if was.crop != now.crop {
        put(&mut raw, &["pic", "blipFill"], &["srcRect"], &["blip"], &cut(now))?;
    }
    let light = |l: &PictureLook| (l.bright, l.contrast, l.recolor, l.clear);
    if light(was) != light(now) {
        put(&mut raw, &["pic", "blipFill", "blip"], &["alphaModFix", "grayscl", "biLevel", "duotone", "lum"], &[], &effects(now, theme))?;
        // A newer correction beside it says the same thing otherwise.
        if (was.bright, was.contrast) != (now.bright, now.contrast) {
            if let Some((a, z)) = at(&raw, &["pic", "blipFill", "blip", "extLst"]) {
                let list = raw[a..z].to_string();
                let gone: Vec<_> = spans(&list)?.into_iter().filter(|(_, x, y)| list[*x..*y].contains("brightnessContrast")).collect();
                let mut less = list.clone();
                for (_, x, y) in gone.iter().rev() {
                    less.replace_range(*x..*y, "");
                }
                if spans(&less)?.is_empty() {
                    less.clear();
                }
                raw.replace_range(a..z, &less);
            }
        }
    }
    if was.line != now.line {
        put(&mut raw, &["pic", "spPr"], &["ln"], &["xfrm", "custGeom", "prstGeom", "noFill", "solidFill", "gradFill", "blipFill", "pattFill"], &line(now.line.map(|l| l.0), now.line.map(|l| l.1), None, theme))?;
    }
    Some(raw)
}

pub fn group(raw: &str, now: &Shape) -> Option<String> {
    let mut raw = raw.to_string();
    // The room its things are placed in stays.
    let kept: String = ["chOff", "chExt"].iter().filter_map(|n| at(&raw, &["grpSp", "grpSpPr", "xfrm", n])).map(|(a, z)| raw[a..z].to_string()).collect();
    let new = xfrm(&now.anchor, now.format.place).replace("</a:xfrm>", &format!("{kept}</a:xfrm>"));
    put(&mut raw, &["grpSp", "grpSpPr"], &["xfrm"], &[], &new)?;
    Some(raw)
}

/// A shape's changes put into what the file says of it. `kind` is what it is called there.
pub fn shape(raw: &str, kind: &str, was: &Shape, now: &Shape, theme: &Theme) -> Option<String> {
    let mut raw = raw.to_string();
    let sp = [kind, "spPr"];
    let geometry = ["xfrm", "custGeom", "prstGeom"];
    let (f, g) = (&was.format, &now.format);
    if f.place != g.place {
        put(&mut raw, &sp, &["xfrm"], &[], &xfrm(&now.anchor, g.place))?;
    }
    let prst = |s: &Shape| s.format.geom.clone().unwrap_or_else(|| {
        use gridcraft_model::ShapeKind as K;
        match s.kind {
            K::RoundedRectangle => "roundRect",
            K::Ellipse => "ellipse",
            K::Triangle => "triangle",
            K::Line | K::Arrow => "line",
            _ => "rect",
        }
        .into()
    });
    if (prst(was), &f.adjust) != (prst(now), &g.adjust) {
        let name = prst(now);
        put(&mut raw, &sp, &geometry[1..], &["xfrm"], &format!("<a:prstGeom prst=\"{}\"><a:avLst>{}</a:avLst></a:prstGeom>", crate::xml::esc_attr(&name), handles(&name, &g.adjust)))?;
    }
    if was.fill != now.fill {
        let new = srgb(&now.fill, theme).map_or_else(|| "<a:noFill/>".to_string(), |c| format!("<a:solidFill>{c}</a:solidFill>"));
        put(&mut raw, &sp, &FILLS, &geometry, &new)?;
    }
    if (was.line, f.no_line, f.line_width, &f.dash) != (now.line, g.no_line, g.line_width, &g.dash) {
        // The line's own ends and joints stay.
        let inner: String = at(&raw, &[kind, "spPr", "ln"]).and_then(|(a, z)| Some((a, spans(&raw[a..z])?))).map(|(a, kids)| kids.into_iter().filter(|k| matches!(k.0.as_str(), "round" | "bevel" | "miter" | "headEnd" | "tailEnd")).map(|k| raw[a + k.1..a + k.2].to_string()).collect()).unwrap_or_default();
        let w = g.line_width.map(|w| format!(" w=\"{}\"", (f64::from(w) * 12700.).round() as i64)).unwrap_or_default();
        let ink = match srgb(&now.line, theme) {
            _ if g.no_line => "<a:noFill/>".to_string(),
            Some(c) => format!("<a:solidFill>{c}</a:solidFill>"),
            None => String::new(),
        };
        let dash = g.dash.as_ref().filter(|_| !g.no_line).map(|d| format!("<a:prstDash val=\"{}\"/>", crate::xml::esc_attr(d))).unwrap_or_default();
        put(&mut raw, &sp, &["ln"], &[&geometry[..], &FILLS[..]].concat(), &format!("<a:ln{w}>{ink}{dash}{inner}</a:ln>"))?;
    }
    let words = |s: &Shape| {
        let f = &s.format;
        (s.text.clone(), f.font_size, f.bold, f.italic, f.font.clone(), f.text_color, f.text_outline, f.align, f.anchor)
    };
    if words(was) != words(now) {
        put(&mut raw, &[kind], &["txBody"], &["nvSpPr", "spPr", "style"], &crate::drawing::words_xml(now, theme))?;
    }
    Some(raw)
}
