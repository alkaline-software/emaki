//! What is drawn on a slide of a .ppt: its shapes with what each says of
//! itself, what they take from the master's and from the document's own,
//! and all of it as the XML a .pptx has.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;

use super::super::xml::escape;
use super::words::{self, Styles, Text};
use super::{emu, i16_at, i32_at, rgb, u16_at, u32_at, Doc, Ink, Links, Part, Rec};

/// The settings of a shape by their numbers, those with more to them with
/// the rest beside.
#[derive(Clone, Default, Debug)]
pub struct Props(HashMap<u16, (u32, Vec<u8>)>);

impl Props {
    pub fn take(&mut self, r: &Rec) {
        let count = r.inst as usize;
        let mut rest = count * 6;
        for n in 0..count {
            let Some((id, value)) = u16_at(r.body, n * 6).zip(u32_at(r.body, n * 6 + 2)) else { return };
            let mut more = Vec::new();
            if id & 0x8000 != 0 {
                let end = rest.saturating_add(value as usize).min(r.body.len());
                more = r.body.get(rest..end).unwrap_or_default().to_vec();
                rest = end;
            }
            let id = id & 0x3FFF;
            // The yes and no of a set are kept one by one, as each may be
            // said without the others.
            let value = match self.0.get(&id) {
                Some((was, _)) if id & 0x3F == 0x3F => {
                    let said = value >> 16;
                    (was & !(said | said << 16)) | value
                }
                _ => value,
            };
            self.0.insert(id, (value, more));
        }
    }
}

/// A box, its lengths in whatever the group it is in counts by.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn sides(l: i32, t: i32, r: i32, b: i32) -> Rect {
        let (l, t, r, b) = (l as f64, t as f64, r as f64, b as f64);
        Rect { x: l.min(r), y: t.min(b), w: (r - l).abs(), h: (b - t).abs() }
    }

    fn xfrm(&self) -> String {
        format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(self.x), emu(self.y), emu(self.w), emu(self.h))
    }
}

/// A shape, or a group of them.
#[derive(Clone, Default)]
pub struct Shape {
    pub kind: u16,
    pub id: u32,
    flags: u32,
    pub rect: Rect,
    /// What the shapes in a group count by.
    inner: Rect,
    props: Props,
    pub kids: Vec<Shape>,
    pub group: bool,
    /// Its place among the layout's, by number.
    pub place: Option<u8>,
    /// A date, a number or a footer that a later PowerPoint put on the slide.
    pub foot: Option<u8>,
    pub text: Option<Text>,
    /// Which of the slide's texts in the outline is its.
    pub outline: Option<usize>,
    link: Option<u32>,
}

impl Shape {
    /// The place alone, with no words in it, for a layout.
    pub fn bare(&self, kind: u32) -> Shape {
        Shape { text: Some(Text::none(kind)), outline: None, link: None, ..self.clone() }
    }
}

/// The shapes of a drawing, and what its ground is.
pub fn drawing(r: &Rec) -> (Vec<Shape>, Option<Shape>) {
    let Some(held) = r.kid(0xF002) else { return Default::default() };
    let shapes = held.kid(0xF003).map(|g| group(&g, 0).kids).unwrap_or_default();
    let ground = held.kids().filter(|k| k.kind == 0xF004).map(|k| shape(&k)).find(|s| s.flags & 0x400 != 0);
    (shapes, ground)
}

fn group(r: &Rec, deep: usize) -> Shape {
    let mut kids = r.kids();
    let mut out = kids.next().map(|k| shape(&k)).unwrap_or_default();
    out.group = true;
    out.kids = kids
        .filter_map(|k| match k.kind {
            0xF003 if deep < 24 => Some(group(&k, deep + 1)),
            0xF004 => Some(shape(&k)),
            _ => None,
        })
        // One taken away is still in the file, marked.
        .filter(|s| s.flags & 8 == 0)
        .collect();
    out
}

fn shape(r: &Rec) -> Shape {
    let mut out = Shape::default();
    for k in r.kids() {
        let four = |at: usize| i32_at(k.body, at).unwrap_or(0);
        match k.kind {
            0xF009 => out.inner = Rect::sides(four(0), four(4), four(8), four(12)),
            0xF00A => (out.kind, out.id, out.flags) = (k.inst, u32_at(k.body, 0).unwrap_or(0), u32_at(k.body, 4).unwrap_or(0)),
            0xF00B | 0xF121 | 0xF122 => out.props.take(&k),
            0xF00F => out.rect = Rect::sides(four(0), four(4), four(8), four(12)),
            // Top, left, right, bottom.
            0xF010 if k.body.len() >= 16 => out.rect = Rect::sides(four(4), four(0), four(8), four(12)),
            0xF010 => {
                let two = |at: usize| i16_at(k.body, at).unwrap_or(0) as i32;
                out.rect = Rect::sides(two(2), two(0), two(4), two(6));
            }
            0xF011 => {
                out.place = k.kid(3011).and_then(|p| p.body.get(4).copied()).filter(|p| *p != 0);
                out.foot = k.kid(1056).and_then(|p| p.body.first().copied());
                out.link = k.kids().filter(|l| l.kind == 4082 && l.inst == 0).find_map(|l| super::link_of(&l));
                if let Some(later) = k.tagged("___PPT9").and_then(|t| t.kid(4012)) {
                    out.text.get_or_insert_default().later = words::later(later.body);
                }
            }
            0xF00D => {
                let later = out.text.take().map(|t| t.later).unwrap_or_default();
                out.outline = k.kid(3998).and_then(|o| u32_at(o.body, 0)).map(|n| n as usize);
                out.text = words::texts(k.kids()).into_iter().next().map(|t| t.with(later));
            }
            _ => {}
        }
    }
    out
}

/// Which of a layout's places a shape is, as a .pptx names it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Slot {
    pub name: &'static str,
    pub at: u32,
}

/// The name of a place by its number on a slide or a master.
pub fn slot_name(place: u8) -> Option<&'static str> {
    Some(match place {
        1 | 13 | 17 => "title",
        3 | 15 => "ctrTitle",
        4 | 16 => "subTitle",
        2 | 6 | 12 | 14 | 18 => "body",
        7 => "dt",
        8 => "sldNum",
        9 => "ftr",
        10 => "hdr",
        5 | 11 => "sldImg",
        19 | 25 => "obj",
        20 => "chart",
        21 => "tbl",
        22 => "clipArt",
        23 => "dgm",
        24 => "media",
        26 => "pic",
        _ => return None,
    })
}

/// A slide, a layout or a master as its shapes are written.
pub struct Page<'a> {
    pub doc: &'a Doc,
    pub ink: &'a Ink,
    pub styles: &'a Styles,
    /// The master's shapes, whose settings a slide's take where they say none.
    pub above: &'a HashMap<u32, Rc<Shape>>,
    pub part: &'a mut Part,
    /// The slide's texts in the outline.
    pub outline: &'a [Text],
    /// The styles of loose words differ from the document's.
    pub own_loose: bool,
    pub next: u32,
}

impl Page<'_> {
    fn said<'s>(&'s self, s: &'s Shape, id: u16) -> Option<&'s (u32, Vec<u8>)> {
        s.props.0.get(&id).or_else(|| self.above_of(s)?.props.0.get(&id)).or_else(|| self.defaults(s)?.0.get(&id))
    }

    /// The document's settings of a shape that says none. They are for what
    /// is drawn: a picture and what another program made have none.
    fn defaults(&self, s: &Shape) -> Option<&Props> {
        (!matches!(s.kind, 75 | 201)).then_some(&self.doc.defaults)
    }

    fn above_of(&self, s: &Shape) -> Option<&Shape> {
        let (id, _) = s.props.0.get(&0x301)?;
        self.above.get(id).map(|s| s.as_ref())
    }

    fn get(&self, s: &Shape, id: u16) -> Option<u32> {
        self.said(s, id).map(|(v, _)| *v)
    }

    fn part_of(&self, s: &Shape, id: u16) -> Option<f64> {
        self.get(s, id).map(|v| v as i32 as f64 / 65536.)
    }

    /// One yes or no of a set of them.
    fn flag(&self, s: &Shape, id: u16, bit: u32, else_: bool) -> bool {
        let said = |p: &Props| p.0.get(&id).filter(|(v, _)| v >> 16 & bit != 0).map(|(v, _)| v & bit != 0);
        said(&s.props).or_else(|| said(&self.above_of(s)?.props)).or_else(|| said(self.defaults(s)?)).unwrap_or(else_)
    }

    fn color(&self, s: &Shape, c: u32, inside: &str) -> String {
        match c >> 24 {
            f if f & 8 != 0 => self.ink.with((c & 0xFF) as usize & 7, inside),
            // Another of the shape's colors, made darker or lighter.
            f if f & 0x10 != 0 => {
                let from = match c & 0xFF {
                    0xF1 | 0xF2 => 0x1C0,
                    0xF3 => 0x201,
                    0xF5 => 0x183,
                    0xF7 => 0x1C0,
                    _ => 0x181,
                };
                let base = self.get(s, from).filter(|c| c >> 24 & 0x10 == 0).unwrap_or(0xFF_FFFF);
                let share = (c >> 16 & 0xFF) * 100_000 / 255;
                let how = match c >> 8 & 0xF {
                    1 => format!("<a:shade val=\"{share}\"/>"),
                    2 => format!("<a:tint val=\"{share}\"/>"),
                    _ => String::new(),
                };
                self.color(s, base, &(how + inside))
            }
            _ => rgb(c, inside),
        }
    }

    fn alpha(&self, s: &Shape, id: u16) -> String {
        match self.part_of(s, id) {
            Some(a) if a < 0.999 => format!("<a:alpha val=\"{}\"/>", (a.max(0.) * 100_000.).round()),
            _ => String::new(),
        }
    }

    pub fn fill(&mut self, s: &Shape, else_: bool) -> String {
        if !self.flag(s, 0x1BF, 0x10, else_) {
            return "<a:noFill/>".into();
        }
        let (a, b) = (self.alpha(s, 0x182), self.alpha(s, 0x184));
        let fore = self.color(s, self.get(s, 0x181).unwrap_or(0xFF_FFFF), &a);
        let back = self.color(s, self.get(s, 0x183).unwrap_or(0xFF_FFFF), &b);
        let blip = self.get(s, 0x186).and_then(|n| self.doc.blip(n));
        match self.get(s, 0x180).unwrap_or(0) {
            1 if blip.is_some() => {
                let name = self.said(s, 0x187).map(|(_, n)| words_of(n)).unwrap_or_default();
                match PATTERNS.iter().find(|(said, _)| name.eq_ignore_ascii_case(said)) {
                    Some((_, preset)) => format!("<a:pattFill prst=\"{preset}\"><a:fgClr>{fore}</a:fgClr><a:bgClr>{back}</a:bgClr></a:pattFill>"),
                    None => match self.doc.pattern(self.get(s, 0x186).unwrap_or(0)) {
                        Some(preset) => format!("<a:pattFill prst=\"{preset}\"><a:fgClr>{fore}</a:fgClr><a:bgClr>{back}</a:bgClr></a:pattFill>"),
                        None => format!("<a:solidFill>{fore}</a:solidFill>"),
                    },
                }
            }
            how @ (2 | 3) if blip.is_some() => {
                let id = self.part.media(blip.unwrap_or_default());
                let fit = if how == 2 { "<a:tile tx=\"0\" ty=\"0\" sx=\"100000\" sy=\"100000\" flip=\"none\" algn=\"tl\"/>" } else { "<a:stretch><a:fillRect/></a:stretch>" };
                let (open, shut) = if a.is_empty() { (String::new(), "/>".into()) } else { (">".into(), format!("<a:alphaModFix amt{}</a:blip>", a.trim_start_matches("<a:alpha val"))) };
                format!("<a:blipFill dpi=\"0\" rotWithShape=\"1\"><a:blip r:embed=\"{id}\"{open}{shut}<a:srcRect/>{fit}</a:blipFill>")
            }
            how @ 4..=8 => {
                let focus = self.get(s, 0x18C).unwrap_or(0) as i32 as f64 / 100.;
                let stops = self.stops(s, &fore, &back, &a, focus);
                let way = if how == 5 || how == 6 {
                    let side = |id: u16| (self.part_of(s, id).unwrap_or(0.).clamp(0., 1.) * 100_000.).round();
                    let (l, t, r, b) = (side(0x18D), side(0x18E), side(0x18F), side(0x190));
                    let (r, b) = (100_000. - r, 100_000. - b);
                    let path = if how == 6 { "shape" } else { "rect" };
                    let round = self.get(s, 0x180) == Some(6) && s.kind == 3;
                    format!("<a:path path=\"{}\"><a:fillToRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/></a:path>", if round { "circle" } else { path })
                } else {
                    let turned = (90. - self.part_of(s, 0x18B).unwrap_or(0.)).rem_euclid(360.);
                    format!("<a:lin ang=\"{}\" scaled=\"{}\"/>", (turned * 60_000.).round() as i64 % 21_600_000, (how == 7) as u8)
                };
                format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{stops}</a:gsLst>{way}</a:gradFill>")
            }
            _ => format!("<a:solidFill>{fore}</a:solidFill>"),
        }
    }

    /// The colors of a shade from its beginning on. With a focus inside it
    /// goes to the other color there and back again.
    fn stops(&self, s: &Shape, fore: &str, back: &str, a: &str, focus: f64) -> String {
        let mut list: Vec<(f64, String)> = vec![(0., fore.into()), (1., back.into())];
        if let Some((_, more)) = self.said(s, 0x197).filter(|(_, m)| m.len() >= 22) {
            let said: Vec<_> = more[6..].chunks_exact(8).filter_map(|c| Some((i32_at(c, 4)? as f64 / 65536., self.color(s, u32_at(c, 0)?, a)))).collect();
            if said.len() > 1 {
                list = said;
            }
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = focus.abs().clamp(0., 1.);
        let turned = |list: &[(f64, String)]| list.iter().rev().map(|(p, c)| (1. - p, c.clone())).collect::<Vec<_>>();
        let (first, last) = if focus > 0. { (list.clone(), turned(&list)) } else { (turned(&list), list.clone()) };
        let mut out: Vec<(f64, String)> = Vec::new();
        if at > 0. {
            out.extend(first.into_iter().map(|(p, c)| (p * at, c)));
        }
        if at < 1. {
            let skip = usize::from(!out.is_empty());
            out.extend(last.into_iter().skip(skip).map(|(p, c)| (at + p * (1. - at), c)));
        }
        out.iter().fold(String::new(), |mut x, (p, c)| {
            let _ = write!(x, "<a:gs pos=\"{}\">{c}</a:gs>", (p.clamp(0., 1.) * 100_000.).round());
            x
        })
    }

    fn line(&mut self, s: &Shape, else_: bool, tag: &str) -> String {
        if !self.flag(s, 0x1FF, 8, else_) {
            return format!("<{tag}><a:noFill/></{tag}>");
        }
        let wide = self.get(s, 0x1CB).unwrap_or(9525);
        let style = ["sng", "dbl", "thickThin", "thinThick", "tri"].get(self.get(s, 0x1CD).unwrap_or(0) as usize).unwrap_or(&"sng");
        let cap = ["rnd", "sq", "flat"].get(self.get(s, 0x1D7).unwrap_or(2) as usize).unwrap_or(&"flat");
        let color = self.color(s, self.get(s, 0x1C0).unwrap_or(0), &self.alpha(s, 0x1C1));
        let mut out = format!("<{tag} w=\"{}\" cap=\"{cap}\" cmpd=\"{style}\">", wide.min(20_116_800));
        let pattern = self.get(s, 0x1C5).filter(|_| self.get(s, 0x1C4) == Some(1)).and_then(|n| self.doc.pattern(n));
        match pattern {
            Some(p) => {
                let back = self.color(s, self.get(s, 0x1C2).unwrap_or(0xFF_FFFF), "");
                let _ = write!(out, "<a:pattFill prst=\"{p}\"><a:fgClr>{color}</a:fgClr><a:bgClr>{back}</a:bgClr></a:pattFill>");
            }
            None => {
                let _ = write!(out, "<a:solidFill>{color}</a:solidFill>");
            }
        }
        let dash = ["solid", "sysDash", "sysDot", "sysDashDot", "sysDashDotDot", "dot", "dash", "lgDash", "dashDot", "lgDashDot", "lgDashDotDot"];
        let _ = write!(out, "<a:prstDash val=\"{}\"/>", dash.get(self.get(s, 0x1CE).unwrap_or(0) as usize).unwrap_or(&"solid"));
        out += match self.get(s, 0x1D6).unwrap_or(2) {
            0 => "<a:bevel/>",
            1 => "<a:miter lim=\"800000\"/>",
            _ => "<a:round/>",
        };
        for (name, kind, w, l) in [("headEnd", 0x1D0, 0x1D2, 0x1D3), ("tailEnd", 0x1D1, 0x1D4, 0x1D5)] {
            let how = self.get(s, kind).unwrap_or(0) as usize;
            if let Some(how) = ["", "triangle", "stealth", "diamond", "oval", "arrow"].get(how).filter(|h| !h.is_empty()) {
                let size = |id: u16| ["sm", "med", "lg"].get(self.get(s, id).unwrap_or(1) as usize).copied().unwrap_or("med");
                let _ = write!(out, "<a:{name} type=\"{how}\" w=\"{}\" len=\"{}\"/>", size(w), size(l));
            }
        }
        out + format!("</{tag}>").as_str()
    }

    fn shadow(&self, s: &Shape) -> String {
        if !self.flag(s, 0x23F, 2, false) {
            return String::new();
        }
        let (x, y) = (self.get(s, 0x205).map_or(25400., |v| v as i32 as f64), self.get(s, 0x206).map_or(25400., |v| v as i32 as f64));
        let color = self.color(s, self.get(s, 0x201).unwrap_or(0x80_8080), &self.alpha(s, 0x204));
        let turned = y.atan2(x).to_degrees().rem_euclid(360.);
        format!("<a:effectLst><a:outerShdw blurRad=\"{}\" dist=\"{}\" dir=\"{}\" algn=\"ctr\" rotWithShape=\"0\">{color}</a:outerShdw></a:effectLst>", self.get(s, 0x21C).unwrap_or(0), x.hypot(y).round(), (turned * 60_000.).round())
    }

    /// Where a shape is and how it is turned. One turned nearer to upright
    /// has the box it would have lying.
    fn xfrm(&self, s: &Shape) -> (String, Rect) {
        let turned = self.part_of(s, 4).unwrap_or(0.).rem_euclid(360.);
        let mut r = s.rect;
        if (45. ..135.).contains(&turned) || (225. ..315.).contains(&turned) {
            r = Rect { x: r.x + (r.w - r.h) / 2., y: r.y + (r.h - r.w) / 2., w: r.h, h: r.w };
        }
        let mut out = String::new();
        if turned != 0. {
            let _ = write!(out, " rot=\"{}\"", (turned * 60_000.).round());
        }
        if s.flags & 0x40 != 0 {
            out += " flipH=\"1\"";
        }
        if s.flags & 0x80 != 0 {
            out += " flipV=\"1\"";
        }
        (out, r)
    }

    fn head(&mut self, s: &Shape, slot: Option<&Slot>, own: &str) -> String {
        self.next += 1;
        let words = |id: u16| self.said(s, id).map(|(_, w)| words_of(w)).unwrap_or_default();
        let (name, about) = (words(0x380), words(0x381));
        let mut out = format!("<p:cNvPr id=\"{}\" name=\"{}\"", self.next, escape(if name.is_empty() { slot.map_or("Shape", |s| s.name) } else { &name }));
        if !about.is_empty() {
            let _ = write!(out, " descr=\"{}\"", escape(&about));
        }
        if self.flag(s, 0x3BF, 2, false) {
            out += " hidden=\"1\"";
        }
        match s.link {
            Some(id) => {
                let link = Links { doc: self.doc, part: self.part }.text(id);
                let _ = write!(out, ">{link}</p:cNvPr>");
            }
            None => out += "/>",
        }
        out += own;
        match slot {
            Some(slot) => {
                let kind = if slot.name == "obj" { String::new() } else { format!(" type=\"{}\"", slot.name) };
                let at = if slot.at > 0 { format!(" idx=\"{}\"", slot.at) } else { String::new() };
                let _ = write!(out, "<p:nvPr><p:ph{kind}{at}/></p:nvPr>");
            }
            None => out += "<p:nvPr/>",
        }
        out
    }

    /// How a shape's words lie in it.
    fn body(&self, s: &Shape) -> String {
        let side = |id: u16, else_: u32| self.get(s, id).unwrap_or(else_) as i32;
        let anchor = self.get(s, 0x87).unwrap_or(0);
        let (at, middle) = match anchor {
            0 | 6 => ("t", 0),
            1 => ("ctr", 0),
            2 | 7 => ("b", 0),
            3 | 8 => ("t", 1),
            4 => ("ctr", 1),
            _ => ("b", 1),
        };
        let way = match (self.get(s, 0x88).unwrap_or(0), self.get(s, 0x89).unwrap_or(0)) {
            (1, _) => " vert=\"eaVert\"",
            (2, _) | (0 | 4, 3) => " vert=\"vert270\"",
            (3 | 5, _) | (0 | 4, 1) => " vert=\"vert\"",
            _ => "",
        };
        let wrap = if self.get(s, 0x85) == Some(2) { "none" } else { "square" };
        let fit = if self.flag(s, 0xBF, 2, false) { "<a:spAutoFit/>" } else { "<a:noAutofit/>" };
        let turned = if self.get(s, 0x89) == Some(2) { " rot=\"10800000\"" } else { "" };
        format!(
            "<a:bodyPr{turned}{way} wrap=\"{wrap}\" lIns=\"{}\" tIns=\"{}\" rIns=\"{}\" bIns=\"{}\" anchor=\"{at}\" anchorCtr=\"{middle}\">{}{fit}</a:bodyPr>",
            side(0x81, 91440), side(0x82, 45720), side(0x83, 91440), side(0x84, 45720), self.bend(s)
        )
    }

    /// The bend of words that are themselves the shape.
    fn bend(&self, s: &Shape) -> String {
        match WARPS.get((s.kind as usize).wrapping_sub(136)).filter(|_| s.kind >= 136) {
            Some(name) => format!("<a:prstTxWarp prst=\"{name}\"><a:avLst/></a:prstTxWarp>"),
            None => String::new(),
        }
    }

    fn words<'s>(&'s self, s: &'s Shape) -> Option<&'s Text> {
        s.outline.and_then(|n| self.outline.get(n)).or(s.text.as_ref())
    }

    fn paragraphs(&mut self, s: &Shape) -> String {
        let text = match (self.words(s), &s.text) {
            // The later settings are kept with the shape.
            (Some(t), Some(own)) if t.later.is_empty() && !own.later.is_empty() => Some(t.clone().with(own.later.clone())),
            (t, _) => t.cloned(),
        };
        let said = text.map(|t| t.paragraphs(self.styles, self.doc, self.ink, &mut Links { doc: self.doc, part: self.part })).unwrap_or_default();
        if said.is_empty() { "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>".into() } else { said }
    }

    /// The styles a shape's words follow, where those are not the ones its
    /// place or the document gives them.
    fn list(&self, s: &Shape, slot: Option<&Slot>, whole: bool) -> String {
        let kind = self.words(s).map_or(words::OTHER, |t| t.kind);
        let under = match slot.map(|s| s.name) {
            Some("title" | "ctrTitle") => words::TITLE,
            Some("dt" | "ftr" | "sldNum" | "hdr") | None => words::OTHER,
            _ => words::BODY,
        };
        let held = kind == under && !(kind == words::OTHER && self.own_loose);
        if held || slot.is_some() && !whole { "<a:lstStyle/>".into() } else { format!("<a:lstStyle>{}</a:lstStyle>", self.styles.levels(kind, self.doc, self.ink)) }
    }

    /// A shape as what a slide holds. `slot` is its place among the
    /// layout's; `whole` writes the styles that place has.
    pub fn write(&mut self, s: &Shape, slot: Option<&Slot>, whole: bool, out: &mut String) {
        if s.group {
            if self.get(s, 0x39F).is_some_and(|v| v & 1 != 0) && self.table(s, slot, out) {
                return;
            }
            let (turned, r) = self.xfrm(s);
            let head = self.head(s, None, "<p:cNvGrpSpPr/>");
            let i = if s.inner.w > 0. || s.inner.h > 0. { s.inner } else { s.rect };
            let i = if r.w == s.rect.w { i } else { Rect { x: i.x + (i.w - i.h) / 2., y: i.y + (i.h - i.w) / 2., w: i.h, h: i.w } };
            let _ = write!(out, "<p:grpSp><p:nvGrpSpPr>{head}</p:nvGrpSpPr><p:grpSpPr><a:xfrm{turned}>{}{}</a:xfrm></p:grpSpPr>", r.xfrm(), r.xfrm().replace("a:off", "a:chOff").replace("a:ext", "a:chExt"));
            // What is in it is counted as the slide is. A later PowerPoint
            // counts by numbers too large to be lengths.
            let (fx, fy) = (r.w / i.w.max(1e-6), r.h / i.h.max(1e-6));
            for k in &s.kids {
                let rect = Rect { x: r.x + (k.rect.x - i.x) * fx, y: r.y + (k.rect.y - i.y) * fy, w: k.rect.w * fx, h: k.rect.h * fy };
                self.write(&Shape { rect, ..k.clone() }, None, false, out);
            }
            *out += "</p:grpSp>";
            return;
        }
        let (turned, r) = self.xfrm(s);
        let xfrm = format!("<a:xfrm{turned}>{}</a:xfrm>", r.xfrm());
        let line = matches!(s.kind, 20 | 32..=40);
        let blip = self.get(s, 0x104).filter(|_| !line).and_then(|n| self.doc.blip(n));
        if let Some(blip) = blip {
            let head = self.head(s, slot, "<p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr>");
            let id = self.part.media(blip);
            let crop = |id: u16| (self.part_of(s, id).unwrap_or(0.) * 100_000.).round();
            let (t, b, l, right) = (crop(0x100), crop(0x101), crop(0x102), crop(0x103));
            let mut how = String::new();
            if let Some(c) = self.get(s, 0x107).filter(|c| *c != u32::MAX) {
                let c = self.color(s, c, "");
                let clear = c.replacen("/>", "><a:alpha val=\"0\"/></a:srgbClr>", 1);
                if c.ends_with("/>") && c.contains("srgbClr") {
                    let _ = write!(how, "<a:clrChange><a:clrFrom>{c}</a:clrFrom><a:clrTo>{clear}</a:clrTo></a:clrChange>");
                }
            }
            if self.flag(s, 0x13F, 2, false) {
                how += "<a:biLevel thresh=\"50000\"/>";
            } else if self.flag(s, 0x13F, 4, false) {
                how += "<a:grayscl/>";
            }
            let bright = self.part_of(s, 0x109).map_or(0., |v| v * 2.);
            let hard = self.part_of(s, 0x108).map_or(0., |v| if v <= 1. { v - 1. } else { 1. - 1. / v });
            if bright.abs() > 0.001 || hard.abs() > 0.001 {
                let _ = write!(how, "<a:lum bright=\"{}\" contrast=\"{}\"/>", (bright.clamp(-1., 1.) * 100_000.).round(), (hard.clamp(-1., 1.) * 100_000.).round());
            }
            let (fill, edge, shadow) = (self.fill(s, false), self.line(s, false, "a:ln"), self.shadow(s));
            let shape = if s.kind == 0 || s.kind == 201 { "rect" } else { SHAPES.get(s.kind as usize).copied().filter(|n| !n.is_empty()).unwrap_or("rect") };
            let _ = write!(
                out,
                "<p:pic><p:nvPicPr>{head}</p:nvPicPr><p:blipFill><a:blip r:embed=\"{id}\">{how}</a:blip><a:srcRect l=\"{l}\" t=\"{t}\" r=\"{right}\" b=\"{b}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr bwMode=\"auto\">{xfrm}<a:prstGeom prst=\"{shape}\"><a:avLst/></a:prstGeom>{fill}{edge}{shadow}</p:spPr></p:pic>"
            );
            return;
        }
        let shape = self.outline_of(s, r);
        if line && self.words(s).is_none_or(|t| t.is_empty()) && slot.is_none() {
            let head = self.head(s, None, "<p:cNvCxnSpPr/>");
            let (edge, shadow) = (self.line(s, true, "a:ln"), self.shadow(s));
            let _ = write!(out, "<p:cxnSp><p:nvCxnSpPr>{head}</p:nvCxnSpPr><p:spPr bwMode=\"auto\">{xfrm}{shape}<a:noFill/>{edge}{shadow}</p:spPr></p:cxnSp>");
            return;
        }
        let art = (136..=175).contains(&s.kind) || self.flag(s, 0xFF, 0x4000, false);
        let head = self.head(s, slot, if s.kind == 202 { "<p:cNvSpPr txBox=\"1\"/>" } else { "<p:cNvSpPr/>" });
        let plain = slot.is_none() && s.kind != 202 || s.props.0.contains_key(&0x1BF);
        let (fill, edge, shadow) = (self.fill(s, plain && !line), self.line(s, plain, "a:ln"), self.shadow(s));
        let (look, words) = if art {
            // The letters have what the shape would: its fill and its line.
            ("<a:noFill/><a:ln><a:noFill/></a:ln>".to_string(), self.art(s, &fill, &edge, &shadow))
        } else {
            (format!("{fill}{edge}{shadow}"), format!("{}{}{}", self.body(s), self.list(s, slot, whole), self.paragraphs(s)))
        };
        let _ = write!(out, "<p:sp><p:nvSpPr>{head}</p:nvSpPr><p:spPr bwMode=\"auto\">{xfrm}{shape}{look}</p:spPr><p:txBody>{words}</p:txBody></p:sp>");
    }

    /// Words that are themselves the shape.
    fn art(&self, s: &Shape, fill: &str, edge: &str, shadow: &str) -> String {
        let said = |id: u16| self.said(s, id).map(|(_, w)| words_of(w)).unwrap_or_default();
        let (words, face) = (said(0xC0), said(0xC5));
        let size = self.part_of(s, 0xC3).unwrap_or(36.).clamp(1., 4000.);
        let align = ["dist", "l", "ctr", "r", "just", "just"].get(self.get(s, 0xC2).unwrap_or(2) as usize).unwrap_or(&"ctr");
        let align = if *align == "dist" { "ctr" } else { align };
        let (bold, italic) = (self.flag(s, 0xFF, 0x20, false) as u8, self.flag(s, 0xFF, 0x10, false) as u8);
        let face = if face.is_empty() { String::new() } else { format!("<a:latin typeface=\"{0}\"/><a:ea typeface=\"{0}\"/>", escape(&face)) };
        let lines = words.split(['\r', '\n']).fold(String::new(), |mut out, line| {
            let _ = write!(out, "<a:p><a:pPr algn=\"{align}\"><a:buNone/></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"{}\" b=\"{bold}\" i=\"{italic}\">{edge}{fill}{shadow}{face}</a:rPr><a:t>{}</a:t></a:r></a:p>", (size * 100.).round(), escape(line));
            out
        });
        let bend = if s.kind >= 136 && s.kind <= 175 { self.bend(s) } else { "<a:prstTxWarp prst=\"textPlain\"><a:avLst/></a:prstTxWarp>".into() };
        format!("<a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" anchor=\"ctr\">{bend}</a:bodyPr><a:lstStyle/>{lines}")
    }

    /// A shape's outline: one there is a name for, or its own.
    fn outline_of(&self, s: &Shape, r: Rect) -> String {
        if (s.kind == 0 || s.props.0.contains_key(&0x145)) && self.said(s, 0x145).is_some() {
            if let Some(own) = self.path(s) {
                return own;
            }
        }
        let name = SHAPES.get(s.kind as usize).copied().filter(|n| !n.is_empty()).unwrap_or("rect");
        let said: Vec<Option<f64>> = (0..8).map(|n| self.get(s, 0x147 + n).map(|v| v as i32 as f64)).collect();
        let mut out = format!("<a:prstGeom prst=\"{name}\"><a:avLst>");
        for (n, v) in adjusted(s.kind, &said, r.w.max(1.), r.h.max(1.)).into_iter().enumerate() {
            let one = SINGLE.contains(&name);
            let _ = write!(out, "<a:gd name=\"{}\" fmla=\"val {}\"/>", if one { "adj".to_string() } else { format!("adj{}", n + 1) }, v.round());
        }
        out + "</a:avLst></a:prstGeom>"
    }

    /// The outline a shape draws itself: points, and how each is reached.
    fn path(&self, s: &Shape) -> Option<String> {
        let side = |id: u16, else_: i32| self.get(s, id).map_or(else_, |v| v as i32) as f64;
        let (l, t, r, b) = (side(0x140, 0), side(0x141, 0), side(0x142, 21600), side(0x143, 21600));
        let (w, h) = ((r - l).max(1.), (b - t).max(1.));
        let (_, points) = self.said(s, 0x145)?;
        let guides = self.guides(s, w, h);
        let of = |v: i32| if v as u32 >> 16 == 0x8000 { guides.get(v as u32 as usize & 0xFFFF).copied().unwrap_or(0.) } else { v as f64 };
        let small = matches!(u16_at(points, 4)?, 0xFFF0 | 4);
        let points: Vec<(f64, f64)> = points.get(6..)?.chunks_exact(if small { 4 } else { 8 }).filter_map(|c| if small { Some((i16_at(c, 0)? as f64, i16_at(c, 2)? as f64)) } else { Some((of(i32_at(c, 0)?), of(i32_at(c, 4)?))) }).collect();
        let segments: Vec<u16> = match self.said(s, 0x146).filter(|(_, m)| m.len() > 6) {
            Some((_, m)) => m[6..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
            None => {
                let how = self.get(s, 0x144).unwrap_or(1);
                let n = points.len().checked_sub(1)? as u16;
                let go = if how >= 2 { 0x2000 | (n / 3) } else { n };
                if how % 2 == 1 { vec![0x4000, go, 0x6001, 0x8000] } else { vec![0x4000, go, 0x8000] }
            }
        };
        let (mut paths, mut path, mut now, mut at) = (String::new(), String::new(), (0., 0.), 0);
        let (mut fill, mut stroke) = (true, true);
        let mut next = || {
            at += 1;
            points.get(at - 1).copied()
        };
        let pt = |(x, y): (f64, f64)| format!("<a:pt x=\"{}\" y=\"{}\"/>", (x - l).round(), (y - t).round());
        let shut = |paths: &mut String, path: &mut String, fill: bool, stroke: bool| {
            if !path.is_empty() {
                let _ = write!(paths, "<a:path w=\"{w}\" h=\"{h}\"{}{}>{path}</a:path>", if fill { "" } else { " fill=\"none\"" }, if stroke { "" } else { " stroke=\"0\"" });
                path.clear();
            }
        };
        'all: for seg in segments {
            let (how, n) = (seg >> 13, seg & 0x1FFF);
            match how {
                0 => for _ in 0..n.max(1) {
                    let Some(p) = next() else { break 'all };
                    let _ = write!(path, "<a:lnTo>{}</a:lnTo>", pt(p));
                    now = p;
                },
                1 => for _ in 0..n.max(1) {
                    let Some(((a, b), c)) = next().zip(next()).zip(next()) else { break 'all };
                    let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(a), pt(b), pt(c));
                    now = c;
                },
                2 => {
                    let Some(p) = next() else { break };
                    let _ = write!(path, "<a:moveTo>{}</a:moveTo>", pt(p));
                    now = p;
                }
                3 => if !path.is_empty() { path += "<a:close/>" },
                4 => {
                    shut(&mut paths, &mut path, fill, stroke);
                    (fill, stroke) = (true, true);
                }
                5 => {
                    let (code, n) = (n >> 8, n & 0xFF);
                    match code {
                        // Around a middle, by an angle and how far.
                        1 | 2 => for _ in 0..n / 3 {
                            let Some(((c, size), ang)) = next().zip(next()).zip(next()) else { break 'all };
                            let (from, far) = (ang.0 / 65536., ang.1 / 65536.);
                            arc(&mut path, c, size, -from.to_radians(), -far.to_radians(), code == 1, &pt, &mut now);
                        },
                        // Inside a box, from the way to one point to another's.
                        3..=6 => for _ in 0..n / 4 {
                            let Some((((a, b), from), to)) = next().zip(next()).zip(next()).zip(next()) else { break 'all };
                            let (c, size) = (((a.0 + b.0) / 2., (a.1 + b.1) / 2.), ((b.0 - a.0).abs() / 2., (b.1 - a.1).abs() / 2.));
                            let way = |p: (f64, f64)| ((p.1 - c.1) / size.1.max(1e-6)).atan2((p.0 - c.0) / size.0.max(1e-6));
                            let mut far = way(to) - way(from);
                            let turn = std::f64::consts::TAU;
                            if code >= 5 { while far <= 0. { far += turn } } else { while far >= 0. { far -= turn } }
                            arc(&mut path, c, size, way(from), far, code == 3 || code == 5, &pt, &mut now);
                        },
                        // A quarter of an oval, going along or up first.
                        7 | 8 => for i in 0..n {
                            let Some(p) = next() else { break 'all };
                            const K: f64 = 0.5523;
                            let along = (code == 7) == (i % 2 == 0);
                            let (dx, dy) = (p.0 - now.0, p.1 - now.1);
                            let (a, b) = if along { ((now.0 + dx * K, now.1), (p.0, p.1 - dy * K)) } else { ((now.0, now.1 + dy * K), (p.0 - dx * K, p.1)) };
                            let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(a), pt(b), pt(p));
                            now = p;
                        },
                        9 => for _ in 0..n / 2 {
                            let Some((a, p)) = next().zip(next()) else { break 'all };
                            let _ = write!(path, "<a:quadBezTo>{}{}</a:quadBezTo>", pt(a), pt(p));
                            now = p;
                        },
                        10 => fill = false,
                        11 => stroke = false,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        shut(&mut paths, &mut path, fill, stroke);
        (!paths.is_empty()).then(|| format!("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst>{paths}</a:pathLst></a:custGeom>"))
    }

    /// The numbers an outline works out for its points.
    fn guides(&self, s: &Shape, w: f64, h: f64) -> Vec<f64> {
        let Some((_, all)) = self.said(s, 0x156).filter(|(_, m)| m.len() > 6) else { return Vec::new() };
        let adj = |n: u16| self.get(s, n).map_or(0., |v| v as i32 as f64);
        let mut out: Vec<f64> = Vec::new();
        for g in all[6..].chunks_exact(8) {
            let how = u16_at(g, 0).unwrap_or(0);
            let of = |n: usize| {
                let raw = u16_at(g, 2 + n * 2).unwrap_or(0);
                if how >> (13 + n) & 1 == 0 {
                    return raw as i16 as f64;
                }
                match raw {
                    0x140 | 0x141 => adj(raw),
                    0x142 => w,
                    0x143 => h,
                    0x147..=0x150 => adj(raw),
                    r if r & 0x400 != 0 => out.get((r & 0x3FF) as usize).copied().unwrap_or(0.),
                    _ => 0.,
                }
            };
            let (a, b, c) = (of(0), of(1), of(2));
            let turn = |v: f64| (v / 65536.).to_radians();
            out.push(match how & 0x1FFF {
                0 => a + b - c,
                1 => a * b / if c == 0. { 1. } else { c },
                2 => (a + b) / 2.,
                3 => a.abs(),
                4 => a.min(b),
                5 => a.max(b),
                6 => if a > 0. { b } else { c },
                7 => (a * a + b * b + c * c).sqrt(),
                8 => b.atan2(a).to_degrees() * 65536.,
                9 => a * turn(b).sin(),
                10 => a * turn(b).cos(),
                11 => a * c.atan2(b).cos(),
                12 => a * c.atan2(b).sin(),
                13 => a.max(0.).sqrt(),
                14 => a + (b - c) * 65536.,
                15 => c * (1. - (a / if b == 0. { 1. } else { b }).powi(2)).max(0.).sqrt(),
                16 => a * turn(b).tan(),
                _ => 0.,
            });
        }
        out
    }

    /// A group that is a table, as one. Whether it could be told as one.
    fn table(&mut self, s: &Shape, slot: Option<&Slot>, out: &mut String) -> bool {
        let (lines, cells): (Vec<&Shape>, Vec<&Shape>) = s.kids.iter().partition(|k| k.kind == 20);
        if cells.is_empty() || cells.iter().any(|c| c.group) {
            return false;
        }
        let edges = |of: &dyn Fn(&Rect) -> (f64, f64)| {
            let mut all: Vec<f64> = cells.iter().flat_map(|c| { let (a, b) = of(&c.rect); [a, b] }).collect();
            all.sort_by(f64::total_cmp);
            all.dedup_by(|a, b| (*a - *b).abs() < 1.5);
            all
        };
        let (xs, ys) = (edges(&|r| (r.x, r.x + r.w)), edges(&|r| (r.y, r.y + r.h)));
        let at = |all: &[f64], v: f64| all.iter().position(|e| (*e - v).abs() < 1.6);
        let (cols, rows) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
        if cols == 0 || rows == 0 {
            return false;
        }
        let mut held: HashMap<(usize, usize), (&Shape, usize, usize)> = HashMap::new();
        for c in &cells {
            let r = c.rect;
            let (Some(x), Some(y), Some(x2), Some(y2)) = (at(&xs, r.x), at(&ys, r.y), at(&xs, r.x + r.w), at(&ys, r.y + r.h)) else { return false };
            held.insert((y, x), (c, (x2 - x).max(1), (y2 - y).max(1)));
        }
        let (fx, fy) = (s.rect.w / s.inner.w.max(1.), s.rect.h / s.inner.h.max(1.));
        let (fx, fy) = (if s.inner.w > 0. { fx } else { 1. }, if s.inner.h > 0. { fy } else { 1. });
        let head = self.head(s, slot, "<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr>");
        let _ = write!(out, "<p:graphicFrame><p:nvGraphicFramePr>{head}</p:nvGraphicFramePr><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>", s.rect.xfrm());
        for x in xs.windows(2) {
            let _ = write!(out, "<a:gridCol w=\"{}\"/>", emu((x[1] - x[0]) * fx));
        }
        *out += "</a:tblGrid>";
        for y in 0..rows {
            let _ = write!(out, "<a:tr h=\"{}\">", emu((ys[y + 1] - ys[y]) * fy));
            for x in 0..cols {
                let Some((c, wide, tall)) = held.get(&(y, x)).copied() else {
                    // Inside a cell that goes over it.
                    let over = held.iter().find(|((cy, cx), (_, w, t))| (*cx..cx + w).contains(&x) && (*cy..cy + t).contains(&y));
                    let (h, v) = over.map_or((false, false), |((cy, cx), _)| (x > *cx, y > *cy));
                    let _ = write!(out, "<a:tc{}{}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></a:txBody><a:tcPr/></a:tc>", if h { " hMerge=\"1\"" } else { "" }, if v { " vMerge=\"1\"" } else { "" });
                    continue;
                };
                let span = |name: &str, n: usize| if n > 1 { format!(" {name}=\"{n}\"") } else { String::new() };
                let words = self.paragraphs(c);
                let list = self.list(c, None, true);
                let side = |id: u16, else_: u32| self.get(c, id).unwrap_or(else_);
                let anchor = match side(0x87, 0) { 1 | 4 => "ctr", 2 | 5 | 7 | 9 => "b", _ => "t" };
                let way = match (side(0x88, 0), side(0x89, 0)) { (1, _) => " vert=\"eaVert\"", (2, _) | (0, 3) => " vert=\"vert270\"", (3 | 5, _) | (0, 1) => " vert=\"vert\"", _ => "" };
                let _ = write!(out, "<a:tc{}{}><a:txBody><a:bodyPr/>{list}{words}</a:txBody>", span("rowSpan", tall), span("gridSpan", wide));
                let _ = write!(out, "<a:tcPr marL=\"{}\" marR=\"{}\" marT=\"{}\" marB=\"{}\"{way} anchor=\"{anchor}\">", side(0x81, 91440), side(0x83, 91440), side(0x82, 45720), side(0x84, 45720));
                let r = c.rect;
                for (tag, a, b) in [("a:lnL", (r.x, r.y), (r.x, r.y + r.h)), ("a:lnR", (r.x + r.w, r.y), (r.x + r.w, r.y + r.h)), ("a:lnT", (r.x, r.y), (r.x + r.w, r.y)), ("a:lnB", (r.x, r.y + r.h), (r.x + r.w, r.y + r.h))] {
                    // The line that goes along this whole side.
                    let along = lines.iter().find(|l| {
                        let l = l.rect;
                        let near = |v: f64, lo: f64, hi: f64| v >= lo - 1.6 && v <= hi + 1.6;
                        near(a.0, l.x, l.x + l.w) && near(b.0, l.x, l.x + l.w) && near(a.1, l.y, l.y + l.h) && near(b.1, l.y, l.y + l.h)
                    });
                    *out += &match along {
                        Some(l) => self.line(l, true, tag),
                        None => format!("<{tag}><a:noFill/></{tag}>"),
                    };
                }
                let fill = self.fill(c, false);
                let _ = write!(out, "{fill}</a:tcPr></a:tc>");
            }
            *out += "</a:tr>";
        }
        *out += "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>";
        true
    }
}

/// An arc as curves, `far` of the way round from `from`.
#[allow(clippy::too_many_arguments)]
fn arc(path: &mut String, c: (f64, f64), size: (f64, f64), from: f64, far: f64, joined: bool, pt: &dyn Fn((f64, f64)) -> String, now: &mut (f64, f64)) {
    let at = |a: f64| (c.0 + size.0 * a.cos(), c.1 + size.1 * a.sin());
    let start = at(from);
    let _ = if joined && !path.is_empty() { write!(path, "<a:lnTo>{}</a:lnTo>", pt(start)) } else { write!(path, "<a:moveTo>{}</a:moveTo>", pt(start)) };
    let n = (far.abs() / std::f64::consts::FRAC_PI_2).ceil().clamp(1., 8.);
    let step = far / n;
    let k = 4. / 3. * (step / 4.).tan();
    for i in 0..n as usize {
        let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
        let (p, q) = (at(a), at(b));
        let one = (p.0 - k * size.0 * a.sin(), p.1 + k * size.1 * a.cos());
        let two = (q.0 + k * size.0 * b.sin(), q.1 - k * size.1 * b.cos());
        let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(one), pt(two), pt(q));
        *now = q;
    }
}

fn words_of(bytes: &[u8]) -> String {
    let all: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&all)
}

/// The outlines by the numbers a .ppt has for them.
#[rustfmt::skip]
const SHAPES: [&str; 203] = [
    "", "rect", "roundRect", "ellipse", "diamond", "triangle", "rtTriangle", "parallelogram", "trapezoid", "hexagon",
    "octagon", "plus", "star5", "rightArrow", "rightArrow", "homePlate", "cube", "wedgeRoundRectCallout", "star16", "arc",
    "line", "plaque", "can", "donut", "rect", "rect", "rect", "rect", "rect", "rect",
    "rect", "rect", "straightConnector1", "bentConnector2", "bentConnector3", "bentConnector4", "bentConnector5", "curvedConnector2", "curvedConnector3", "curvedConnector4",
    "curvedConnector5", "callout1", "callout2", "callout3", "accentCallout1", "accentCallout2", "accentCallout3", "borderCallout1", "borderCallout2", "borderCallout3",
    "accentBorderCallout1", "accentBorderCallout2", "accentBorderCallout3", "ribbon", "ribbon2", "chevron", "pentagon", "noSmoking", "star8", "star16",
    "star32", "wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout", "wave", "foldedCorner", "leftArrow", "downArrow", "upArrow", "leftRightArrow",
    "upDownArrow", "irregularSeal1", "irregularSeal2", "lightningBolt", "heart", "rect", "quadArrow", "leftArrowCallout", "rightArrowCallout", "upArrowCallout",
    "downArrowCallout", "leftRightArrowCallout", "upDownArrowCallout", "quadArrowCallout", "bevel", "leftBracket", "rightBracket", "leftBrace", "rightBrace", "leftUpArrow",
    "bentUpArrow", "bentArrow", "star24", "stripedRightArrow", "notchedRightArrow", "blockArc", "smileyFace", "verticalScroll", "horizontalScroll", "circularArrow",
    "circularArrow", "uturnArrow", "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow", "cloudCallout", "ellipseRibbon", "ellipseRibbon2", "flowChartProcess",
    "flowChartDecision", "flowChartInputOutput", "flowChartPredefinedProcess", "flowChartInternalStorage", "flowChartDocument", "flowChartMultidocument", "flowChartTerminator", "flowChartPreparation", "flowChartManualInput", "flowChartManualOperation",
    "flowChartConnector", "flowChartPunchedCard", "flowChartPunchedTape", "flowChartSummingJunction", "flowChartOr", "flowChartCollate", "flowChartSort", "flowChartExtract", "flowChartMerge", "flowChartOfflineStorage",
    "flowChartOnlineStorage", "flowChartMagneticTape", "flowChartMagneticDisk", "flowChartMagneticDrum", "flowChartDisplay", "flowChartDelay", "rect", "rect", "rect", "rect",
    "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect",
    "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect",
    "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect", "rect",
    "rect", "rect", "rect", "rect", "rect", "rect", "flowChartAlternateProcess", "flowChartOffpageConnector", "callout1", "accentCallout1",
    "borderCallout1", "accentBorderCallout1", "leftRightUpArrow", "sun", "moon", "bracketPair", "bracePair", "star4", "doubleWave", "actionButtonBlank",
    "actionButtonHome", "actionButtonHelp", "actionButtonInformation", "actionButtonForwardNext", "actionButtonBackPrevious", "actionButtonEnd", "actionButtonBeginning", "actionButtonReturn", "actionButtonDocument", "actionButtonSound",
    "actionButtonMovie", "rect", "rect",
];

/// The outlines whose one number is just `adj`.
const SINGLE: [&str; 24] = ["roundRect", "triangle", "parallelogram", "trapezoid", "octagon", "plus", "homePlate", "cube", "plaque", "can", "donut", "chevron", "noSmoking", "star8", "star16", "star24", "star32", "foldedCorner", "bevel", "leftBracket", "rightBracket", "sun", "moon", "star4"];

/// Words bent into shapes, from 136 on.
#[rustfmt::skip]
const WARPS: [&str; 40] = [
    "textPlain", "textStop", "textTriangle", "textTriangleInverted", "textChevron", "textChevronInverted", "textRingInside", "textRingOutside", "textArchUp", "textArchDown",
    "textCircle", "textButton", "textArchUpPour", "textArchDownPour", "textCirclePour", "textButtonPour", "textCurveUp", "textCurveDown", "textCascadeUp", "textCascadeDown",
    "textWave1", "textWave2", "textDoubleWave1", "textWave4", "textInflate", "textDeflate", "textInflateBottom", "textDeflateBottom", "textInflateTop", "textDeflateTop",
    "textDeflateInflate", "textDeflateInflateDeflate", "textFadeRight", "textFadeLeft", "textFadeUp", "textFadeDown", "textSlantUp", "textSlantDown", "textCanUp", "textCanDown",
];

/// The patterns by the names PowerPoint writes beside them.
#[rustfmt::skip]
pub const PATTERNS: [(&str, &str); 48] = [
    ("5%", "pct5"), ("10%", "pct10"), ("20%", "pct20"), ("25%", "pct25"), ("30%", "pct30"), ("40%", "pct40"), ("50%", "pct50"), ("60%", "pct60"), ("70%", "pct70"), ("75%", "pct75"), ("80%", "pct80"), ("90%", "pct90"),
    ("Light downward diagonal", "ltDnDiag"), ("Light upward diagonal", "ltUpDiag"), ("Dark downward diagonal", "dkDnDiag"), ("Dark upward diagonal", "dkUpDiag"), ("Wide downward diagonal", "wdDnDiag"), ("Wide upward diagonal", "wdUpDiag"),
    ("Light vertical", "ltVert"), ("Light horizontal", "ltHorz"), ("Narrow vertical", "narVert"), ("Narrow horizontal", "narHorz"), ("Dark vertical", "dkVert"), ("Dark horizontal", "dkHorz"),
    ("Dashed downward diagonal", "dashDnDiag"), ("Dashed upward diagonal", "dashUpDiag"), ("Dashed horizontal", "dashHorz"), ("Dashed vertical", "dashVert"),
    ("Small confetti", "smConfetti"), ("Large confetti", "lgConfetti"), ("Zig zag", "zigZag"), ("Wave", "wave"), ("Diagonal brick", "diagBrick"), ("Horizontal brick", "horzBrick"), ("Weave", "weave"), ("Plaid", "plaid"),
    ("Divot", "divot"), ("Dotted grid", "dotGrid"), ("Dotted diamond", "dotDmnd"), ("Shingle", "shingle"), ("Trellis", "trellis"), ("Sphere", "sphere"), ("Small grid", "smGrid"), ("Large grid", "lgGrid"),
    ("Small checker board", "smCheck"), ("Large checker board", "lgCheck"), ("Outlined diamond", "openDmnd"), ("Solid diamond", "solidDmnd"),
];

/// An outline's numbers as a .pptx has them. In a .ppt they are places in a
/// box 21600 wide and high; in a .pptx mostly shares of the shorter side.
fn adjusted(kind: u16, said: &[Option<f64>], w: f64, h: f64) -> Vec<f64> {
    let v = |n: usize, else_: f64| said.get(n).copied().flatten().unwrap_or(else_) / 21600.;
    let short = w.min(h);
    let (by_w, by_h) = (w / short, h / short);
    let k = 100_000.;
    let turn = |a: f64| (a / 65536. * 60_000.).rem_euclid(21_600_000.);
    let raw = |n: usize, else_: f64| said.get(n).copied().flatten().unwrap_or(else_);
    match kind {
        2 | 21 | 185 => vec![v(0, 3600.) * k],
        186 => vec![v(0, 1800.) * k],
        5 => vec![v(0, 10800.) * k],
        7 => vec![v(0, 5400.) * k * by_w],
        9 => vec![v(0, 5400.) * k * by_w, 115_470.],
        10 => vec![v(0, 6326.) * k],
        11 => vec![v(0, 5400.) * k],
        13 | 93 | 94 => vec![(1. - 2. * v(1, 5400.)) * k, (1. - v(0, 16200.)) * k * by_w],
        66 => vec![(1. - 2. * v(1, 5400.)) * k, v(0, 5400.) * k * by_w],
        67 => vec![(1. - 2. * v(1, 5400.)) * k, (1. - v(0, 16200.)) * k * by_h],
        68 => vec![(1. - 2. * v(1, 5400.)) * k, v(0, 5400.) * k * by_h],
        69 => vec![(1. - 2. * v(1, 5400.)) * k, v(0, 4320.) * k * by_w],
        70 => vec![(1. - 2. * v(0, 5400.)) * k, v(1, 4320.) * k * by_h],
        76 => vec![(1. - 2. * v(1, 8640.)) * k, (0.5 - v(0, 6480.)) * k, v(2, 4320.) * k],
        15 | 55 => vec![(1. - v(0, 16200.)) * k * by_w],
        16 => vec![v(0, 5400.) * k],
        22 => vec![v(0, 5400.) * k * by_h],
        84 => vec![v(0, 2700.) * k],
        65 => vec![(1. - v(0, 18900.)) * k],
        23 | 183 => vec![v(0, 5400.) * k],
        57 => vec![v(0, 4050.) * k],
        184 => vec![v(0, 10800.) * k],
        85 | 86 => vec![v(0, 1800.) * k * by_h],
        87 | 88 => vec![v(0, 1800.) * k * by_h, v(1, 10800.) * k],
        187 => vec![(0.5 - v(0, 8100.)) * k],
        58 => vec![(0.5 - v(0, 2538.)) * k],
        18 | 59 | 60 | 92 => vec![(0.5 - v(0, 2700.)) * k],
        97 | 98 => vec![v(0, 2700.) * k],
        96 => vec![(v(0, 17520.) - 16515. / 21600.) * k],
        64 => vec![v(0, 2809.) * k, (v(1, 10800.) - 0.5) * k],
        188 => vec![v(0, 1404.) * k, (v(1, 10800.) - 0.5) * k],
        61 | 63 | 106 => vec![(v(0, 1350.) - 0.5) * k, (v(1, 25920.) - 0.5) * k],
        17 | 62 => vec![(v(0, 1350.) - 0.5) * k, (v(1, 25920.) - 0.5) * k, 16_667.],
        53 => vec![v(1, 2700.) * k, (0.5 - v(0, 5400.)) * 2. * k],
        54 => vec![(1. - v(1, 18900.)) * k, (0.5 - v(0, 5400.)) * 2. * k],
        19 => vec![turn(raw(0, -5_898_240.)), turn(raw(1, 0.))],
        95 => {
            let from = raw(0, 11_796_480.);
            vec![turn(from), turn(180. * 65536. - from), (0.5 - v(1, 5400.)) * k * short / w.min(h)]
        }
        34..=36 | 38..=40 => (0..(kind as usize - 1) % 4).filter_map(|n| said.get(n).copied().flatten().map(|a| a / 21600. * k)).collect(),
        41..=52 | 178..=181 => {
            let all: Vec<f64> = said.iter().map_while(|a| *a).map(|a| a / 21600. * k).collect();
            if all.len() % 2 == 0 { all.into_iter().rev().collect() } else { Vec::new() }
        }
        _ => Vec::new(),
    }
}
