//! A diagram's parts as Office has them: its data, its layout, its style,
//! its colors, and the drawing of it for who does not lay it out. The layout
//! is a definition of the studio's own under Office's address, so Office
//! takes its own for it.

use super::catalog::{Layout, Way};
use super::lay::{Role, Sh, Up, N};
use super::look::{ink, refs, Clr};
use super::{lay, Diagram, Item};
use crate::parts::xml::{escape, El, Node};
use crate::parts::{emu, part_id, Home, Theme, NS_A, REL};

pub(super) const NS_DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
pub(super) const NS_DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Letters under a heading in its own shape, beside its own.
const UNDER: f32 = 0.78;
/// A line's height, and what is left after a paragraph, by the letters'.
const LINE: f32 = 1.08;
const AFTER: f32 = 0.35;

/// How wide some words stand in a face, in points for letters of one.
fn wide(text: &str, face: &str) -> f32 {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local!(static WIDE: RefCell<HashMap<(String, char), f32>> = RefCell::default());
    WIDE.with_borrow_mut(|all| {
        let mut with = None;
        text.chars()
            .map(|c| {
                if let Some(w) = all.get(&(face.to_string(), c)) {
                    return *w;
                }
                let face_of = with.get_or_insert_with(|| crate::office_faces::face(face, false, false));
                let own = face_of.as_ref().and_then(|f| Some(f.glyph_for(c)).filter(|g| *g != 0).map(|g| (f.advance(g) / f.upem.max(1.)) as f32));
                let w = own.unwrap_or_else(|| if crate::fonts::is_cjk(c) { 1. } else if c.is_whitespace() { 0.28 } else { 0.55 });
                all.insert((face.to_string(), c), w);
                w
            })
            .sum()
    })
}

/// How many lines words take in so much room, and none where one of them is wider than it.
fn lines(text: &str, face: &str, size: f32, room: f32) -> Option<usize> {
    let space = wide(" ", face) * size;
    let (mut lines, mut at) = (1, 0.);
    for word in text.split_whitespace() {
        // Chinese parts anywhere.
        let parts: Vec<String> = if word.chars().any(crate::fonts::is_cjk) { word.chars().map(String::from).collect() } else { vec![word.into()] };
        for (k, part) in parts.iter().enumerate() {
            let w = wide(part, face) * size;
            if w > room {
                return None;
            }
            let gap = if at > 0. && k == 0 { space } else { 0. };
            if at + gap + w > room {
                (lines, at) = (lines + 1, w);
            } else {
                at += gap + w;
            }
        }
    }
    Some(lines)
}

/// The paragraphs a shape says: the words, and how deep.
fn said(sh: &Sh, items: &[Item], hint: &str) -> Vec<(String, u8)> {
    sh.say
        .iter()
        .filter_map(|(at, deep)| Some((items.get(*at)?, *deep)))
        .flat_map(|(item, deep)| {
            let text = if item.text.is_empty() { hint } else { &item.text };
            text.split('\n').map(move |l| (l.to_string(), deep)).collect::<Vec<_>>()
        })
        .collect()
}

/// How far a mark's words are from it, by the size of its letters, as Office steps it.
fn mark(size: f32) -> f32 {
    4.5 * (size / 5.7).ceil().clamp(1., 6.)
}

/// The size of a paragraph's letters in a shape whose own are `size`.
fn size_of(size: f32, deep: u8, heads: bool) -> f32 {
    if deep > 0 && heads { (size * UNDER).round().max(5.) } else { size }
}

/// The empty edge inside a shape, round its words.
fn edge(sh: &Sh, size: f32) -> f32 {
    if sh.tb == sh.b { size * 0.3 } else { size * 0.1 }
}

fn fits(sh: &Sh, words: &[(String, u8)], face: &str, size: f32) -> bool {
    let heads = words.iter().any(|w| w.1 == 0);
    let pad = edge(sh, size);
    let (wide, high) = if sh.vert.is_empty() { (sh.tb[2], sh.tb[3]) } else { (sh.tb[3], sh.tb[2]) };
    let (room, tall) = (wide - 2. * pad, high - 2. * pad);
    let mut used = 0.;
    for (k, (text, deep)) in words.iter().enumerate() {
        let s = size_of(size, *deep, heads);
        let from = if *deep > 0 { mark(s) * f32::from(*deep) } else { 0. };
        let Some(n) = lines(text, face, s, room - from) else { return false };
        used += n as f32 * s * LINE + if k + 1 < words.len() { s * AFTER } else { 0. };
    }
    used <= tall
}

/// The size of each shape's letters: shapes of one kind have one, the largest that all of them hold.
fn sizes(shapes: &[Sh], items: &[Item], theme: &Theme, hint: &str) -> Vec<f32> {
    let all: Vec<_> = shapes.iter().map(|s| said(s, items, hint)).collect();
    let mut by = [65_f32; 8];
    for (kind, most) in by.iter_mut().enumerate() {
        let of: Vec<_> = shapes.iter().zip(&all).filter(|(s, w)| usize::from(s.fit) == kind && !w.is_empty()).collect();
        let (mut low, mut high) = (5, 65);
        while low < high {
            let mid = (low + high + 1) / 2;
            if of.iter().all(|(s, w)| fits(s, w, &theme.words, mid as f32)) { low = mid } else { high = mid - 1 }
        }
        *most = low as f32;
    }
    // What is under a thing is never set larger than the thing.
    let first = by[0];
    if shapes.iter().zip(&all).any(|(s, w)| s.fit == 0 && !w.is_empty()) {
        by.iter_mut().skip(1).for_each(|s| *s = s.min(first));
    }
    shapes.iter().map(|s| by[usize::from(s.fit).min(7)]).collect()
}

/// The diagram laid out: its shapes, and the size of the letters in each.
pub(super) struct Laid {
    pub shapes: Vec<Sh>,
    pub sizes: Vec<f32>,
}

pub(super) fn laid(d: &Diagram, (w, h): (f32, f32), theme: &Theme) -> Laid {
    let tops = tops(&d.items);
    let mut shapes = lay::lay(d.layout().how, &tops, w, h);
    if d.reversed {
        shapes = lay::mirrored(shapes, w);
    }
    for s in &mut shapes {
        // Upside down is half a turn and its other side: words are turned back by the turn alone.
        if s.flip_v {
            (s.flip_v, s.flip, s.rot) = (false, !s.flip, (s.rot + 180.).rem_euclid(360.));
        }
    }
    // The words that ask for words are Office's in the file and the window's language on the screen: the letters hold either.
    let sizes: Vec<f32> = sizes(&shapes, &d.items, theme, &super::hint()).into_iter().zip(sizes(&shapes, &d.items, theme, &super::hint_shown())).map(|(a, b)| a.min(b)).collect();
    Laid { shapes, sizes }
}

pub(super) fn tops(items: &[Item]) -> Vec<N> {
    fn go(items: &[Item], at: &mut usize, level: u8) -> Vec<N> {
        let mut out = Vec::new();
        while let Some(item) = items.get(*at).filter(|i| i.level >= level) {
            let here = *at;
            *at += 1;
            out.push(N { at: here, helper: item.helper, kids: go(items, at, item.level + 1) });
        }
        out
    }
    go(items, &mut 0, 0)
}

fn paint(c: Option<&Clr>) -> String {
    c.map_or("<a:noFill/>".into(), |c| format!("<a:solidFill>{}</a:solidFill>", c.xml()))
}

/// The geometry of a shape, its fill and its edge.
fn looks(sh: &Sh, d: &Diagram, theme: &Theme, picture: Option<&str>, turned: f32) -> (String, String, &'static str) {
    let mut ink = ink(&d.colors, &d.style, sh.role, sh.nth, theme);
    if sh.nth.0 == usize::MAX {
        // Bare words that stand on a thing are in the thing's.
        ink.text = super::look::ink(&d.colors, &d.style, Role::Node, (0, 1), theme).text;
    }
    let rot = (sh.rot + turned).rem_euclid(360.);
    let mut at = String::new();
    if rot != 0. {
        at.push_str(&format!(" rot=\"{}\"", (rot * 60_000.).round() as i64));
    }
    if sh.flip {
        at.push_str(" flipH=\"1\"");
    }
    let [x, y, w, h] = sh.b;
    let mut out = format!("<a:xfrm{at}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>", emu(x), emu(y), emu(w.max(0.)), emu(h.max(0.)));
    if sh.path.is_empty() {
        let list: String = sh.adj.iter().map(|(n, v)| format!("<a:gd name=\"{n}\" fmla=\"val {v}\"/>")).collect();
        out.push_str(&if list.is_empty() { format!("<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>", sh.prst) } else { format!("<a:prstGeom prst=\"{}\"><a:avLst>{list}</a:avLst></a:prstGeom>", sh.prst) });
    } else {
        let to = |k: usize, (px, py): &(f32, f32)| {
            let tag = if k == 0 { "moveTo" } else { "lnTo" };
            format!("<a:{tag}><a:pt x=\"{}\" y=\"{}\"/></a:{tag}>", emu(*px), emu(*py))
        };
        let steps: String = sh.path.iter().enumerate().map(|(k, p)| to(k, p)).collect();
        out.push_str(&format!("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><a:pathLst><a:path w=\"{}\" h=\"{}\" fill=\"none\">{steps}</a:path></a:pathLst></a:custGeom>", emu(w), emu(h)));
    }
    let line_like = sh.role == Role::Line || sh.role == Role::Path;
    if let Some(id) = picture {
        out.push_str(&format!("<a:blipFill rotWithShape=\"1\"><a:blip r:embed=\"{id}\"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"));
    } else if line_like || ink.fill.is_none() {
        out.push_str("<a:noFill/>");
    } else if ink.refs.1 == 1 {
        out.push_str(&paint(ink.fill.as_ref()));
    }
    let head = if sh.head { "<a:tailEnd type=\"arrow\"/>" } else { "" };
    out.push_str(&match &ink.line {
        Some(c) => format!("<a:ln>{}{head}</a:ln>", paint(Some(c))),
        None => "<a:ln><a:noFill/></a:ln>".into(),
    });
    // A fill of the theme's own (its gradients) is given its color here.
    let none = "<a:scrgbClr r=\"0\" g=\"0\" b=\"0\"/>".to_string();
    let color = ink.fill.as_ref().filter(|_| ink.refs.1 > 1).map_or(none.clone(), Clr::xml);
    let style = format!(
        "<a:lnRef idx=\"{}\">{none}</a:lnRef><a:fillRef idx=\"{}\">{color}</a:fillRef><a:effectRef idx=\"{}\">{none}</a:effectRef><a:fontRef idx=\"minor\"><a:schemeClr val=\"{}\"/></a:fontRef>",
        ink.refs.0, ink.refs.1, ink.refs.2, ink.text
    );
    (out, style, ink.text)
}

/// The words of a shape in a body, set at `size`.
fn body(sh: &Sh, words: &[(String, u8)], size: f32, ink: &str) -> String {
    let pad = emu(edge(sh, size));
    let up = match sh.up {
        Up::Top => "t",
        Up::Middle => "ctr",
        Up::Bottom => "b",
    };
    let heads = words.iter().any(|w| w.1 == 0);
    let mut out = format!("<a:bodyPr spcFirstLastPara=\"0\" vert=\"{}\" wrap=\"square\" lIns=\"{pad}\" tIns=\"{pad}\" rIns=\"{pad}\" bIns=\"{pad}\" numCol=\"1\" spcCol=\"1270\" anchor=\"{up}\" anchorCtr=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>", if sh.vert.is_empty() { "horz" } else { sh.vert });
    for (text, deep) in words {
        let s = size_of(size, *deep, heads);
        let from = emu(mark(s));
        let (lead, dot) = if *deep > 0 { (format!("marL=\"{}\" lvl=\"{deep}\" indent=\"-{from}\"", from * i64::from(*deep)), "<a:buChar char=\"•\"/>") } else { ("marL=\"0\" lvl=\"0\" indent=\"0\"".into(), "<a:buNone/>") };
        let side = if *deep > 0 || sh.left { "l" } else { "ctr" };
        let sz = (s * 100.).round() as i64;
        out.push_str(&format!(
            "<a:p><a:pPr {lead} algn=\"{side}\"><a:lnSpc><a:spcPct val=\"90000\"/></a:lnSpc><a:spcBef><a:spcPct val=\"0\"/></a:spcBef><a:spcAft><a:spcPct val=\"{}\"/></a:spcAft>{dot}</a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"{sz}\" kern=\"1200\"><a:solidFill><a:schemeClr val=\"{ink}\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
            if *deep > 0 { 15_000 } else { 35_000 },
            escape(text)
        ));
    }
    out
}

/// The drawing part. `pictures` has the id a picture has in it, by its item.
pub(super) fn drawing(d: &Diagram, laid: &Laid, theme: &Theme, pictures: &dyn Fn(usize) -> Option<String>) -> String {
    let mut out = format!("{HEAD}<dsp:drawing xmlns:dgm=\"{NS_DGM}\" xmlns:dsp=\"{NS_DSP}\" xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>");
    for (k, (sh, size)) in laid.shapes.iter().zip(&laid.sizes).enumerate() {
        let picture = sh.picture.and_then(pictures);
        let (geometry, style, ink) = looks(sh, d, theme, picture.as_deref(), 0.);
        let words = said(sh, &d.items, &super::hint());
        out.push_str(&format!("<dsp:sp modelId=\"{}\"><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr>{geometry}</dsp:spPr><dsp:style>{style}</dsp:style>", numbered(0x1000 + k)));
        if !words.is_empty() {
            let turn = if sh.rot == 0. { String::new() } else { format!(" rot=\"{}\"", -(sh.rot * 60_000.).round() as i64) };
            let [x, y, w, h] = sh.tb;
            out.push_str(&format!("<dsp:txBody>{}</dsp:txBody><dsp:txXfrm{turn}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></dsp:txXfrm>", body(sh, &words, *size, ink), emu(x), emu(y), emu(w.max(0.)), emu(h.max(0.))));
        }
        out.push_str("</dsp:sp>");
    }
    out.push_str("</dsp:spTree></dsp:drawing>");
    out
}

/// The shapes by themselves, as a slide or a sheet has them: for a picture of
/// them, and for a diagram made shapes for good. Words that do not stand
/// where their shape would have them are a box of their own over it.
pub(super) fn shapes(d: &Diagram, laid: &Laid, theme: &Theme, home: Home, first: u32, hinted: bool, pictures: &dyn Fn(usize) -> Option<String>) -> Vec<String> {
    let n = if home == Home::Page { "wps" } else { home.prefix() };
    let slide = if home == Home::Slide { "<p:nvPr/>" } else { "" };
    let own = if home == Home::Sheet { " macro=\"\" textlink=\"\"" } else { "" };
    let mut out = Vec::new();
    let mut id = first;
    let mut push = |geometry: &str, style: &str, words: Option<String>, name: &str, box_: bool| {
        // A page's shape has no name of its own, and its words are its own paragraphs.
        let nv = if n == "wps" { format!("<wps:cNvPr id=\"{id}\" name=\"{name} {id}\"/><wps:cNvSpPr{}/>", if box_ { " txBox=\"1\"" } else { "" }) } else { format!("<{n}:nvSpPr><{n}:cNvPr id=\"{id}\" name=\"{name} {id}\"/><{n}:cNvSpPr{}/>{slide}</{n}:nvSpPr>", if box_ { " txBox=\"1\"" } else { "" }) };
        let style = if style.is_empty() { String::new() } else { format!("<{n}:style>{style}</{n}:style>") };
        let words = match (words, n) {
            (Some(w), "wps") => paged(&w),
            (Some(w), _) => format!("<{n}:txBody>{w}</{n}:txBody>"),
            (None, "wps") => "<wps:bodyPr/>".into(),
            (None, _) => String::new(),
        };
        out.push(format!("<{n}:sp{own}>{nv}<{n}:spPr>{geometry}</{n}:spPr>{style}{words}</{n}:sp>").replace("<wps:sp ", "<wps:wsp ").replace("<wps:sp>", "<wps:wsp>").replace("</wps:sp>", "</wps:wsp>"));
        id += 1;
    };
    let hint = if hinted { super::hint_shown() } else { String::new() };
    for (sh, size) in laid.shapes.iter().zip(&laid.sizes) {
        let picture = sh.picture.and_then(pictures);
        let (geometry, style, ink) = looks(sh, d, theme, picture.as_deref(), 0.);
        let words = said(sh, &d.items, &hint);
        let words: Vec<_> = if hinted || words.iter().any(|w| !w.0.is_empty()) { words } else { Vec::new() };
        let text = (!words.is_empty()).then(|| body(sh, &words, *size, ink));
        let bare = sh.role == Role::Bare;
        // A plain box holds its words by its own edge; any other shape has a rectangle of its own for them.
        let within = sh.rot == 0. && matches!(sh.prst, "rect" | "roundRect") && text.is_some() && !bare;
        if within {
            let own = text.map(|t| moved(&t, sh, *size));
            push(&geometry, &style, own, "Shape", false);
            continue;
        }
        if !bare {
            push(&geometry, &style, None, "Shape", false);
        }
        if let Some(text) = text {
            let [x, y, w, h] = sh.tb;
            push(&format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>", emu(x), emu(y), emu(w.max(1.)), emu(h.max(1.))), "", Some(text), "TextBox", true);
        }
    }
    out
}

/// A body whose edges put the words where the diagram has them in its shape.
fn moved(body: &str, sh: &Sh, size: f32) -> String {
    let pad = edge(sh, size);
    // A rounded box keeps its words clear of its corners by itself.
    let ss = sh.b[2].min(sh.b[3]);
    let corner = if sh.prst == "roundRect" { sh.adj.iter().find(|a| a.0 == "adj").map_or(0.16667, |a| a.1 as f32 / 100_000.) * ss * 0.29289 } else { 0. };
    let ins = [sh.tb[0] - sh.b[0], sh.tb[1] - sh.b[1], sh.b[0] + sh.b[2] - sh.tb[0] - sh.tb[2], sh.b[1] + sh.b[3] - sh.tb[1] - sh.tb[3]].map(|v| emu((v + pad - corner).max(0.)));
    let was = emu(pad);
    body.replacen(&format!("lIns=\"{was}\" tIns=\"{was}\" rIns=\"{was}\" bIns=\"{was}\""), &format!("lIns=\"{}\" tIns=\"{}\" rIns=\"{}\" bIns=\"{}\"", ins[0], ins[1], ins[2], ins[3]), 1)
}

/// A drawing's words as a page's: its paragraphs in `w:txbxContent`.
fn paged(body: &str) -> String {
    let Some(doc) = crate::parts::xml::parse(format!("<x>{body}</x>").as_bytes()) else { return "<wps:bodyPr/>".into() };
    let mut text = String::new();
    for p in doc.root.els().filter(|e| e.name == "a:p") {
        let props = p.child("pPr");
        let val = |name: &str| props.and_then(|p| p.attr(name)).unwrap_or("");
        let left = val("marL").parse::<i64>().unwrap_or(0) / 635;
        let jc = if val("algn") == "ctr" { "center" } else { "left" };
        let ind = if left > 0 { format!("<w:ind w:left=\"{left}\" w:hanging=\"{}\"/>", val("indent").trim_start_matches('-').parse::<i64>().unwrap_or(0) / 635) } else { String::new() };
        let run = p.child("r");
        let sz = run.and_then(|r| r.child("rPr")).and_then(|r| r.attr("sz")).and_then(|s| s.parse::<i64>().ok()).unwrap_or(1100) / 50;
        let ink = run.and_then(|r| r.child("rPr")).and_then(|r| r.child("solidFill")).and_then(|f| f.child("schemeClr")).and_then(|c| c.attr("val")).unwrap_or("tx1");
        let theme = match ink {
            "lt1" | "bg1" => ("background1", "FFFFFF"),
            _ => ("text1", "000000"),
        };
        let mut words = String::new();
        run.and_then(|r| r.child("t")).into_iter().flat_map(|t| &t.children).for_each(|c| if let Node::Raw(t) = c { words.push_str(t) });
        let dot = if left > 0 { "<w:t xml:space=\"preserve\">•</w:t><w:tab/>" } else { "" };
        text.push_str(&format!("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"40\" w:line=\"216\" w:lineRule=\"auto\"/>{ind}<w:jc w:val=\"{jc}\"/></w:pPr><w:r><w:rPr><w:color w:val=\"{}\" w:themeColor=\"{}\"/><w:sz w:val=\"{sz}\"/><w:szCs w:val=\"{sz}\"/></w:rPr>{dot}<w:t xml:space=\"preserve\">{words}</w:t></w:r></w:p>", theme.1, theme.0));
    }
    let props = doc.root.child("bodyPr").map(|b| {
        let all: String = b.attrs.iter().filter(|(n, _)| matches!(n.as_str(), "vert" | "wrap" | "lIns" | "tIns" | "rIns" | "bIns" | "anchor")).map(|(n, v)| format!(" {n}=\"{v}\"")).collect();
        format!("<wps:bodyPr{all}/>")
    });
    format!("<wps:txbx><w:txbxContent>{text}</w:txbxContent></wps:txbx>{}", props.unwrap_or("<wps:bodyPr/>".into()))
}

/// An id made of a number, for what a diagram's own parts alone know.
fn numbered(n: usize) -> String {
    format!("{{A1C4B7E2-5D3F-4E6A-9B10-{n:012X}}}")
}

const EMPTY: &str = "<dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></dgm:t>";

/// The words of an item as its data has them: what was there with other words in it, or new.
fn worded(item: &Item) -> String {
    let lines: Vec<&str> = item.text.split('\n').collect();
    if let Some(kept) = &item.kept {
        let t = kept.child("t");
        if let Some(t) = t.filter(|t| super::words_of(t) == item.text) {
            let mut out = String::new();
            t.write(&mut out);
            return out;
        }
        // The look of the first run and of the paragraph it is in, for the new words.
        if let Some(t) = t.filter(|_| !item.text.is_empty()) {
            let one = t.child("p");
            let write = |e: Option<&El>, name: &str| {
                let mut out = String::new();
                if let Some(e) = e {
                    let mut e = e.clone();
                    e.name = name.into();
                    e.write(&mut out);
                }
                out
            };
            let (para, run) = (write(one.and_then(|p| p.child("pPr")), "a:pPr"), write(one.and_then(|p| p.child("r").and_then(|r| r.child("rPr")).or_else(|| p.child("endParaRPr"))), "a:rPr"));
            let run = if run.is_empty() { "<a:rPr lang=\"en-US\"/>".to_string() } else { run };
            let text: String = lines.iter().map(|l| format!("<a:p>{para}<a:r>{run}<a:t>{}</a:t></a:r></a:p>", escape(l))).collect();
            return format!("<dgm:t><a:bodyPr/><a:lstStyle/>{text}</dgm:t>");
        }
    }
    if item.text.is_empty() {
        return EMPTY.into();
    }
    let text: String = lines.iter().map(|l| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", escape(l))).collect();
    format!("<dgm:t><a:bodyPr/><a:lstStyle/>{text}</dgm:t>")
}

/// The data part. `pictures` has the id a picture has in it, by its item.
pub(super) fn data(d: &Diagram, pictures: &dyn Fn(usize) -> Option<String>) -> String {
    let layout = d.layout();
    let doc = d.doc.clone();
    let mut points = format!(
        "<dgm:pt modelId=\"{doc}\" type=\"doc\"><dgm:prSet loTypeId=\"{}\" loCatId=\"{}\" qsTypeId=\"{}\" qsCatId=\"{}\" csTypeId=\"{}\" csCatId=\"{}\" phldr=\"{}\"/><dgm:spPr/>{EMPTY}</dgm:pt>",
        d.address(),
        layout.groups[0].id(),
        address("quickstyle", &d.style),
        if d.style.starts_with("3d") { "3D" } else { "simple" },
        address("colors", &d.colors),
        category(&d.colors),
        u8::from(d.items.iter().any(|i| i.text.is_empty()))
    );
    let mut ties = String::new();
    // What of a parent each is, and the last of each depth.
    let mut last: Vec<(String, usize)> = vec![(doc.clone(), 0)];
    for (at, item) in d.items.iter().enumerate() {
        let (tie, to, next) = (numbered(3 * at + 1), numbered(3 * at + 2), numbered(3 * at + 3));
        let id = &item.id;
        let kind = if item.helper { " type=\"asst\"" } else { "" };
        let part = |name: &str| {
            let mut out = String::new();
            if let Some(e) = item.kept.as_ref().and_then(|k| k.child(name)) {
                e.write(&mut out);
            }
            out
        };
        // What it is told of its own place in a layout is of the layout it was in.
        let set = if item.text.is_empty() { "<dgm:prSet phldrT=\"[Text]\" phldr=\"1\"/>".to_string() } else { "<dgm:prSet phldrT=\"[Text]\"/>".into() };
        let looks = Some(part("spPr")).filter(|s| !s.is_empty()).unwrap_or("<dgm:spPr/>".into());
        points.push_str(&format!("<dgm:pt modelId=\"{id}\"{kind}>{set}{looks}{}</dgm:pt>", worded(item)));
        for (id, kind) in [(&to, "parTrans"), (&next, "sibTrans")] {
            points.push_str(&format!("<dgm:pt modelId=\"{id}\" type=\"{kind}\" cxnId=\"{tie}\"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>"));
        }
        last.truncate(usize::from(item.level) + 1);
        let Some((parent, count)) = last.last_mut() else { continue };
        ties.push_str(&format!("<dgm:cxn modelId=\"{tie}\" srcId=\"{parent}\" destId=\"{id}\" srcOrd=\"{count}\" destOrd=\"0\" parTransId=\"{to}\" sibTransId=\"{next}\"/>"));
        *count += 1;
        last.push((id.clone(), 0));
    }
    // The drawing it stands in says which way it runs, and holds its pictures.
    let root = numbered(0x900);
    let shown = d.items.iter().enumerate().filter(|(_, i)| i.level == 0 || layout.how == super::catalog::How::Lined).count();
    let holds = layout.pictures().then(|| d.items.iter().enumerate().filter_map(|(at, i)| Some((i, pictures(at)?))).collect::<Vec<_>>()).unwrap_or_default();
    if d.reversed || !holds.is_empty() {
        let way = if d.reversed { "<dgm:dir val=\"rev\"/>" } else { "<dgm:dir/>" };
        points.push_str(&format!("<dgm:pt modelId=\"{root}\" type=\"pres\"><dgm:prSet presAssocID=\"{doc}\" presName=\"{}\" presStyleCnt=\"0\"><dgm:presLayoutVars>{way}</dgm:presLayoutVars></dgm:prSet><dgm:spPr/></dgm:pt>", layout.root));
        ties.push_str(&format!("<dgm:cxn modelId=\"{}\" type=\"presOf\" srcId=\"{doc}\" destId=\"{root}\" srcOrd=\"0\" destOrd=\"0\" presId=\"{}\"/>", numbered(0x901), d.address()));
    }
    for (k, (item, id)) in holds.iter().enumerate() {
        let me = numbered(0xA00 + 2 * k);
        points.push_str(&format!("<dgm:pt modelId=\"{me}\" type=\"pres\"><dgm:prSet presAssocID=\"{}\" presName=\"{}\" presStyleLbl=\"{}\" presStyleIdx=\"{k}\" presStyleCnt=\"{shown}\"/><dgm:spPr><a:blipFill rotWithShape=\"1\"><a:blip xmlns:r=\"{REL}\" r:embed=\"{id}\"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill></dgm:spPr></dgm:pt>", item.id, layout.image, Role::Image.label()));
        ties.push_str(&format!("<dgm:cxn modelId=\"{}\" type=\"presParOf\" srcId=\"{root}\" destId=\"{me}\" srcOrd=\"{k}\" destOrd=\"0\" presId=\"{}\"/>", numbered(0xA01 + 2 * k), d.address()));
    }
    let whole = d.ground.as_deref().unwrap_or("<dgm:bg/><dgm:whole/>");
    format!("{HEAD}<dgm:dataModel xmlns:dgm=\"{NS_DGM}\" xmlns:a=\"{NS_A}\"><dgm:ptLst>{points}</dgm:ptLst><dgm:cxnLst>{ties}</dgm:cxnLst>{whole}<dgm:extLst><a:ext uri=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dsp:dataModelExt xmlns:dsp=\"{NS_DSP}\" relId=\"{}\" minVer=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"/></a:ext></dgm:extLst></dgm:dataModel>", part_id(5))
}

pub(super) fn address(what: &str, id: &str) -> String {
    if id.contains(':') { id.into() } else { format!("urn:microsoft.com/office/officeart/2005/8/{what}/{id}") }
}

fn category(colors: &str) -> String {
    match colors.split_once('_') {
        Some(("accent0", _)) => "mainScheme1".into(),
        Some((accent, _)) => accent.into(),
        None => "colorful".into(),
    }
}

/// The parts of a definition's node: how it lays out what is in it.
struct Told {
    kind: &'static str,
    ways: &'static [(&'static str, &'static str)],
}

/// The layout's definition, the studio's own: what is laid out by which algorithm, with a shape for each thing.
pub(super) fn layout(l: &Layout) -> String {
    let told = match l.way {
        Way::Across => Told { kind: "lin", ways: &[("linDir", "fromL")] },
        Way::Down => Told { kind: "lin", ways: &[("linDir", "fromT")] },
        Way::Snake => Told { kind: "snake", ways: &[("grDir", "tL"), ("flowDir", "row"), ("contDir", "sameDir"), ("off", "ctr")] },
        Way::Round => Told { kind: "cycle", ways: &[("stAng", "0"), ("spanAng", "360")] },
        Way::Spokes => Told { kind: "cycle", ways: &[("stAng", "0"), ("spanAng", "360"), ("ctrShpMap", "fNode")] },
        Way::Pyramid => Told { kind: "pyra", ways: &[("linDir", "fromB")] },
        Way::Tree => Told { kind: "hierChild", ways: &[("linDir", "fromL")] },
        Way::TreeAcross => Told { kind: "hierChild", ways: &[("linDir", "fromT"), ("chAlign", "l")] },
    };
    let alg = |kind: &str, ways: &[(&str, &str)]| {
        let all: String = ways.iter().map(|(n, v)| format!("<dgm:param type=\"{n}\" val=\"{v}\"/>")).collect();
        if all.is_empty() { format!("<dgm:alg type=\"{kind}\"/>") } else { format!("<dgm:alg type=\"{kind}\">{all}</dgm:alg>") }
    };
    let shape = |kind: &str| if kind.is_empty() { "<dgm:shape r:blip=\"\"><dgm:adjLst/></dgm:shape>".to_string() } else { format!("<dgm:shape type=\"{kind}\" r:blip=\"\"><dgm:adjLst/></dgm:shape>") };
    let text = |name: &str, label: &str, kind: &str, of: &str| format!("<dgm:layoutNode name=\"{name}\" styleLbl=\"{label}\"><dgm:varLst><dgm:bulletEnabled val=\"1\"/></dgm:varLst>{}{}<dgm:presOf {of}/><dgm:constrLst><dgm:constr type=\"tMarg\" refType=\"primFontSz\" fact=\"0.3\"/><dgm:constr type=\"bMarg\" refType=\"primFontSz\" fact=\"0.3\"/><dgm:constr type=\"lMarg\" refType=\"primFontSz\" fact=\"0.3\"/><dgm:constr type=\"rMarg\" refType=\"primFontSz\" fact=\"0.3\"/></dgm:constrLst><dgm:ruleLst><dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst></dgm:layoutNode>", alg("tx", &[]), shape(kind));
    let kind = match l.way {
        Way::Round | Way::Spokes => "ellipse",
        Way::Pyramid => "trapezoid",
        Way::Snake => "rect",
        _ => "roundRect",
    };
    let all = "axis=\"desOrSelf\" ptType=\"node\"";
    let apart = format!("<dgm:forEach name=\"parted\" axis=\"followSib\" ptType=\"sibTrans\" cnt=\"1\"><dgm:layoutNode name=\"sibTrans\">{}{}<dgm:presOf/><dgm:constrLst/><dgm:ruleLst/></dgm:layoutNode></dgm:forEach>", alg("sp", &[]), shape(""));
    let (limits, inner) = match l.way {
        Way::Tree | Way::TreeAcross => (
            "<dgm:constr type=\"w\" for=\"des\" forName=\"node\" refType=\"w\"/><dgm:constr type=\"h\" for=\"des\" forName=\"node\" refType=\"w\" refFor=\"des\" refForName=\"node\" fact=\"0.5\"/><dgm:constr type=\"primFontSz\" for=\"des\" forName=\"node\" op=\"equ\" val=\"65\"/>",
            format!(
                "<dgm:forEach name=\"branches\" axis=\"ch\"><dgm:forEach name=\"branch\" axis=\"self\" ptType=\"node\"><dgm:layoutNode name=\"root\">{}{}<dgm:presOf/><dgm:constrLst/><dgm:ruleLst/>{}<dgm:layoutNode name=\"below\">{}{}<dgm:presOf/><dgm:constrLst/><dgm:ruleLst/><dgm:forEach name=\"deeper\" ref=\"branches\"/></dgm:layoutNode></dgm:layoutNode></dgm:forEach><dgm:forEach name=\"way\" axis=\"self\" ptType=\"parTrans\" cnt=\"1\"><dgm:layoutNode name=\"line\" styleLbl=\"parChTrans1D2\">{}<dgm:shape type=\"conn\" r:blip=\"\" zOrderOff=\"-99999\"><dgm:adjLst/></dgm:shape><dgm:presOf axis=\"self\"/><dgm:constrLst><dgm:constr type=\"begPad\"/><dgm:constr type=\"endPad\"/></dgm:constrLst><dgm:ruleLst/></dgm:layoutNode></dgm:forEach></dgm:forEach>",
                alg("hierRoot", if l.way == Way::Tree { &[] } else { &[("hierAlign", "lCtrCh")] }),
                shape(""),
                text("node", "node1", kind, "axis=\"self\""),
                alg("hierChild", told.ways),
                shape(""),
                alg("conn", if l.way == Way::Tree { &[("dim", "1D"), ("endSty", "noArr"), ("connRout", "bend"), ("bendPt", "end"), ("begPts", "bCtr"), ("endPts", "tCtr"), ("srcNode", "node"), ("dstNode", "node")] } else { &[("dim", "1D"), ("endSty", "noArr"), ("connRout", "bend"), ("begPts", "midR"), ("endPts", "midL"), ("srcNode", "node"), ("dstNode", "node")] })
            ),
        ),
        Way::Spokes => (
            "<dgm:constr type=\"w\" for=\"ch\" forName=\"middle\" refType=\"w\"/><dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\" refFor=\"ch\" refForName=\"middle\"/><dgm:constr type=\"sp\" refType=\"w\" refFor=\"ch\" refForName=\"node\" fact=\"0.3\"/><dgm:constr type=\"primFontSz\" for=\"ch\" op=\"equ\" val=\"65\"/>",
            format!("<dgm:forEach name=\"first\" axis=\"ch\" ptType=\"node\" cnt=\"1\">{}<dgm:forEach name=\"about\" axis=\"ch\" ptType=\"node\">{}</dgm:forEach></dgm:forEach>", text("middle", "node0", kind, "axis=\"self\""), text("node", "node1", kind, all)),
        ),
        _ => (
            "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/><dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"w\" refFor=\"ch\" refForName=\"node\" fact=\"0.6\"/><dgm:constr type=\"w\" for=\"ch\" forName=\"sibTrans\" refType=\"w\" refFor=\"ch\" refForName=\"node\" fact=\"0.1\"/><dgm:constr type=\"sp\" refType=\"w\" refFor=\"ch\" refForName=\"sibTrans\"/><dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"node\" op=\"equ\" val=\"65\"/>",
            format!("<dgm:forEach name=\"each\" axis=\"ch\" ptType=\"node\">{}{apart}</dgm:forEach>", text("node", "node1", kind, all)),
        ),
    };
    let groups: String = l.groups.iter().enumerate().map(|(k, g)| format!("<dgm:cat type=\"{}\" pri=\"{}\"/>", g.id(), 1000 * (k + 1))).collect();
    // What Office draws the layout's own picture of.
    let sample = "<dgm:dataModel><dgm:ptLst><dgm:pt modelId=\"0\" type=\"doc\"/><dgm:pt modelId=\"1\"/><dgm:pt modelId=\"2\"/><dgm:pt modelId=\"3\"/></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId=\"4\" srcId=\"0\" destId=\"1\" srcOrd=\"0\" destOrd=\"0\"/><dgm:cxn modelId=\"5\" srcId=\"0\" destId=\"2\" srcOrd=\"1\" destOrd=\"0\"/><dgm:cxn modelId=\"6\" srcId=\"0\" destId=\"3\" srcOrd=\"2\" destOrd=\"0\"/></dgm:cxnLst><dgm:bg/><dgm:whole/></dgm:dataModel>";
    format!(
        "{HEAD}<dgm:layoutDef xmlns:dgm=\"{NS_DGM}\" xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\" uniqueId=\"{}\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst>{groups}</dgm:catLst><dgm:sampData>{sample}</dgm:sampData><dgm:styleData>{sample}</dgm:styleData><dgm:clrData>{sample}</dgm:clrData><dgm:layoutNode name=\"{}\"><dgm:varLst><dgm:dir/><dgm:resizeHandles val=\"exact\"/></dgm:varLst>{}{}<dgm:presOf/><dgm:constrLst>{limits}</dgm:constrLst><dgm:ruleLst/>{inner}</dgm:layoutNode></dgm:layoutDef>",
        l.address(),
        l.root,
        alg(told.kind, told.ways),
        shape("")
    )
}

/// The style's definition: for each kind of shape, which of the theme's looks it has.
pub(super) fn style(id: &str) -> String {
    let scene = "<dgm:scene3d><a:camera prst=\"orthographicFront\"/><a:lightRig rig=\"threePt\" dir=\"t\"/></dgm:scene3d><dgm:sp3d/>";
    let black = "<a:scrgbClr r=\"0\" g=\"0\" b=\"0\"/>";
    let all: String = Role::ALL
        .iter()
        .map(|role| {
            let (ln, fill, effect) = refs(id, *role);
            let ink = match role {
                Role::Node | Role::Lead | Role::Arrow => format!("<a:schemeClr val=\"{}\"/>", if id == "simple3" { "dk1" } else { "lt1" }),
                Role::Venn => "<a:schemeClr val=\"tx1\"/>".into(),
                _ => String::new(),
            };
            let font = if ink.is_empty() { "<a:fontRef idx=\"minor\"/>".to_string() } else { format!("<a:fontRef idx=\"minor\">{ink}</a:fontRef>") };
            format!("<dgm:styleLbl name=\"{}\">{scene}<dgm:txPr/><dgm:style><a:lnRef idx=\"{ln}\">{black}</a:lnRef><a:fillRef idx=\"{fill}\">{black}</a:fillRef><a:effectRef idx=\"{effect}\">{black}</a:effectRef>{font}</dgm:style></dgm:styleLbl>", role.label())
        })
        .collect();
    let pri = id.chars().filter(char::is_ascii_digit).collect::<String>();
    format!("{HEAD}<dgm:styleDef xmlns:dgm=\"{NS_DGM}\" xmlns:a=\"{NS_A}\" uniqueId=\"{}\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst><dgm:cat type=\"{}\" pri=\"10{pri}00\"/></dgm:catLst><dgm:scene3d><a:camera prst=\"orthographicFront\"/><a:lightRig rig=\"threePt\" dir=\"t\"/></dgm:scene3d>{all}</dgm:styleDef>", address("quickstyle", id), if id.starts_with("3d") { "3D" } else { "simple" })
}

/// The colors' definition: for each kind of shape, the colors it goes through.
pub(super) fn colors(id: &str, theme: &Theme) -> String {
    let all: String = Role::ALL
        .iter()
        .map(|role| {
            // The first and the last of a row say how far it goes; the colorful one names each.
            let steps: Vec<(usize, usize)> = if id == "colorful1" { (0..5).map(|k| (k, 5)).collect() } else { vec![(0, 3), (if id.ends_with("_4") { 1 } else { 2 }, 3)] };
            let inks: Vec<_> = steps.iter().map(|nth| ink(id, "simple2", *role, *nth, theme)).collect();
            let list = |tag: &str, of: Vec<Option<&Clr>>| {
                let mut each: Vec<String> = of.into_iter().map(|c| c.map_or("<a:schemeClr val=\"lt1\"><a:alpha val=\"0\"/></a:schemeClr>".into(), Clr::xml)).collect();
                each.dedup();
                let how = if each.len() < 2 || id == "colorful1" { "repeat" } else if id.ends_with("_4") { "cycle" } else { "span" };
                format!("<dgm:{tag} meth=\"{how}\">{}</dgm:{tag}>", each.concat())
            };
            format!(
                "<dgm:styleLbl name=\"{}\">{}{}<dgm:effectClrLst/><dgm:txLinClrLst/><dgm:txFillClrLst meth=\"repeat\"><a:schemeClr val=\"{}\"/></dgm:txFillClrLst><dgm:txEffectClrLst/></dgm:styleLbl>",
                role.label(),
                list("fillClrLst", inks.iter().map(|i| i.fill.as_ref().or(i.line.as_ref()).filter(|_| *role != Role::Bare)).collect()),
                list("linClrLst", inks.iter().map(|i| i.line.as_ref()).collect()),
                inks[0].text
            )
        })
        .collect();
    format!("{HEAD}<dgm:colorsDef xmlns:dgm=\"{NS_DGM}\" xmlns:a=\"{NS_A}\" uniqueId=\"{}\"><dgm:title val=\"\"/><dgm:desc val=\"\"/><dgm:catLst><dgm:cat type=\"{}\" pri=\"11200\"/></dgm:catLst>{all}</dgm:colorsDef>", address("colors", id), category(id))
}
