//! The words of a .ppt: what they are, how each run and paragraph is set,
//! the styles they follow by, and all of it as the XML a .pptx has.

use std::fmt::Write as _;

use super::super::xml::escape;
use super::{emu, i32_at, rgb, u16_at, u32_at, Doc, Ink, Links, Rec};

/// How a paragraph is set, as far as it says. Lengths are 576ths of an inch.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Para {
    bullet: Option<bool>,
    font_on: Option<bool>,
    color_on: Option<bool>,
    size_on: Option<bool>,
    mark: Option<u16>,
    font: Option<u16>,
    size: Option<i16>,
    color: Option<u32>,
    align: Option<u16>,
    line: Option<i16>,
    before: Option<i16>,
    after: Option<i16>,
    left: Option<i16>,
    indent: Option<i16>,
    tab: Option<i16>,
    tabs: Option<Vec<(u16, u16)>>,
    rtl: Option<bool>,
    number: Option<(u16, u16)>,
}

/// How letters are set, as far as they say.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Letters {
    bold: Option<bool>,
    italic: Option<bool>,
    under: Option<bool>,
    shadow: Option<bool>,
    latin: Option<u16>,
    east: Option<u16>,
    symbol: Option<u16>,
    size: Option<u16>,
    color: Option<u32>,
    lift: Option<i16>,
    /// Which of the text's later settings (numbers for bullets) are its.
    later: u16,
}

macro_rules! over {
    ($top:expr, $under:expr, $($f:ident)*) => { $(if $top.$f.is_none() { $top.$f = $under.$f.clone(); })* };
}

impl Para {
    fn over(mut self, under: &Para) -> Para {
        over!(self, under, bullet font_on color_on size_on mark font size color align line before after left indent tab tabs rtl number);
        self
    }
}

impl Letters {
    fn over(mut self, under: &Letters) -> Letters {
        over!(self, under, bold italic under shadow latin east symbol size color lift);
        self
    }
}

/// Bytes read one after another; past the end everything is none.
pub struct Bytes<'a>(pub &'a [u8], pub usize);

impl Bytes<'_> {
    pub fn u16(&mut self) -> Option<u16> {
        let out = u16_at(self.0, self.1)?;
        self.1 += 2;
        Some(out)
    }
    pub fn i16(&mut self) -> Option<i16> {
        self.u16().map(|v| v as i16)
    }
    pub fn u32(&mut self) -> Option<u32> {
        let out = u32_at(self.0, self.1)?;
        self.1 += 4;
        Some(out)
    }
    fn tabs(&mut self) -> Option<Vec<(u16, u16)>> {
        let n = self.u16()?;
        (0..n.min(64)).map(|_| Some((self.u16()?, self.u16()?))).collect()
    }
}

fn para(b: &mut Bytes) -> Option<Para> {
    let mask = b.u32()?;
    let has = |bit: u32| mask & bit != 0;
    let mut p = Para::default();
    if has(0xF) {
        let on = b.u16()?;
        let of = |bit: u32| has(bit).then_some(on as u32 & bit != 0);
        (p.bullet, p.font_on, p.color_on, p.size_on) = (of(1), of(2), of(4), of(8));
    }
    if has(0x80) {
        p.mark = Some(b.u16()?);
    }
    if has(0x10) {
        p.font = Some(b.u16()?);
    }
    if has(0x40) {
        p.size = Some(b.i16()?);
    }
    if has(0x20) {
        p.color = Some(b.u32()?);
    }
    if has(0x800) {
        p.align = Some(b.u16()?);
    }
    if has(0x1000) {
        p.line = Some(b.i16()?);
    }
    if has(0x2000) {
        p.before = Some(b.i16()?);
    }
    if has(0x4000) {
        p.after = Some(b.i16()?);
    }
    if has(0x100) {
        p.left = Some(b.i16()?);
    }
    if has(0x400) {
        p.indent = Some(b.i16()?);
    }
    if has(0x8000) {
        p.tab = Some(b.i16()?);
    }
    if has(0x10_0000) {
        p.tabs = Some(b.tabs()?);
    }
    if has(0x1_0000) {
        b.u16()?;
    }
    if has(0xE_0000) {
        b.u16()?;
    }
    if has(0x20_0000) {
        p.rtl = Some(b.u16()? == 1);
    }
    Some(p)
}

fn letters(b: &mut Bytes) -> Option<Letters> {
    let mask = b.u32()?;
    let has = |bit: u32| mask & bit != 0;
    let mut l = Letters::default();
    if has(0xFFFF) {
        let on = b.u16()?;
        let of = |bit: u32| has(bit).then_some(on as u32 & bit != 0);
        (l.bold, l.italic, l.under, l.shadow) = (of(1), of(2), of(4), of(0x10));
        l.later = on >> 10 & 0xF;
    }
    if has(0x1_0000) {
        l.latin = Some(b.u16()?);
    }
    if has(0x20_0000) {
        l.east = Some(b.u16()?);
    }
    if has(0x40_0000) {
        l.latin = l.latin.or(Some(b.u16()?));
    }
    if has(0x80_0000) {
        l.symbol = Some(b.u16()?);
    }
    if has(0x2_0000) {
        l.size = Some(b.u16()?);
    }
    if has(0x4_0000) {
        l.color = Some(b.u32()?);
    }
    if has(0x8_0000) {
        l.lift = Some(b.i16()?);
    }
    Some(l)
}

pub const TITLE: u32 = 0;
pub const BODY: u32 = 1;
pub const NOTES: u32 = 2;
pub const OTHER: u32 = 4;
const KINDS: usize = 9;

/// The five levels of each kind of text.
#[derive(Clone, Default)]
pub struct Styles(Vec<Vec<(Para, Letters)>>);

impl Styles {
    /// The styles a master's records say, and the document's own under them.
    pub fn of<'a>(own: impl Iterator<Item = Rec<'a>>, under: Option<&Styles>) -> Styles {
        let mut said: Vec<Vec<(Para, Letters)>> = vec![Vec::new(); KINDS];
        for r in own.filter(|r| r.kind == 4003 && (r.inst as usize) < KINDS) {
            let mut b = Bytes(r.body, 0);
            for level in 0..b.u16().unwrap_or(0).min(5) {
                if r.inst >= 5 {
                    b.u16();
                }
                let Some((p, l)) = para(&mut b).zip(letters(&mut b)) else { break };
                let list = &mut said[r.inst as usize];
                list.resize(level as usize, Default::default());
                list.push((p, l));
            }
        }
        let mut out = Styles(vec![Vec::new(); KINDS]);
        // The kinds others are made from come first.
        for kind in [4, 0, 1, 2, 3, 5, 6, 7, 8] {
            let from = match kind {
                5 | 7 | 8 => Some(1),
                6 => Some(0),
                _ => None,
            };
            let mut before: (Para, Letters) = Default::default();
            for level in 0..5 {
                let (p, l) = said[kind].get(level).cloned().unwrap_or_default();
                let below = match from {
                    Some(from) => out.0[from].get(level).cloned().unwrap_or_default(),
                    None if level == 0 => under.map(|u| u.get(kind as u32, 0)).unwrap_or_default(),
                    None => before,
                };
                before = (p.over(&below.0), l.over(&below.1));
                out.0[kind].push(before.clone());
            }
        }
        out
    }

    pub fn get(&self, kind: u32, level: usize) -> (Para, Letters) {
        self.0.get(kind as usize).and_then(|k| k.get(level)).cloned().unwrap_or_default()
    }

    /// The faces a kind is set in at its first level.
    pub fn faces(&self, kind: u32) -> (Option<u16>, Option<u16>) {
        let (_, l) = self.get(kind, 0);
        (l.latin, l.east)
    }

    /// The levels of a kind, as the inside of a list of styles.
    pub fn levels(&self, kind: u32, doc: &Doc, ink: &Ink) -> String {
        (0..9).fold(String::new(), |mut out, n| {
            let (p, l) = self.get(kind, n.min(4));
            let (attrs, inside) = para_xml(&p, &p, None, doc, ink);
            let _ = write!(out, "<a:lvl{}pPr{attrs}>{inside}{}</a:lvl{}pPr>", n + 1, letters_xml("a:defRPr", "", &l, "", doc, ink), n + 1);
            out
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Number,
    Date(u8),
    /// The date, the header or the footer the document says.
    Said(u16),
}

/// The words of one shape.
#[derive(Clone, Default)]
pub struct Text {
    pub kind: u32,
    pub chars: Vec<u16>,
    paras: Vec<(usize, u16, Para)>,
    runs: Vec<(usize, Letters)>,
    ruler: Vec<(Option<i16>, Option<i16>)>,
    tab: Option<i16>,
    tabs: Option<Vec<(u16, u16)>>,
    fields: Vec<(usize, Field)>,
    links: Vec<(usize, usize, u32)>,
    /// The numbers paragraphs count with, by `Letters::later`.
    pub later: Vec<Option<(u16, u16)>>,
}

/// The texts a run of records says, each begun by its header.
pub fn texts<'a>(records: impl Iterator<Item = Rec<'a>>) -> Vec<Text> {
    let mut out: Vec<Text> = Vec::new();
    let mut link = None;
    for r in records {
        if r.kind == 3999 {
            out.push(Text { kind: u32_at(r.body, 0).unwrap_or(OTHER), ..Default::default() });
        }
        let Some(text) = out.last_mut() else { continue };
        let at = i32_at(r.body, 0).unwrap_or(0).max(0) as usize;
        match r.kind {
            4000 => text.chars = r.body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
            4008 => text.chars = r.body.iter().map(|b| *b as u16).collect(),
            4001 => (text.paras, text.runs) = set(r.body, text.chars.len() + 1),
            4002 => {
                let mut b = Bytes(r.body, 0);
                while let Some((n, level)) = b.u32().zip(b.u16()) {
                    text.paras.push((n as usize, level, Para::default()));
                }
            }
            4006 => ruler(r.body, text),
            4056 => text.fields.push((at, Field::Number)),
            4087 => text.fields.push((at, Field::Date(r.body.get(4).copied().unwrap_or(0)))),
            4088 => text.fields.push((at, Field::Said(0))),
            4089 => text.fields.push((at, Field::Said(1))),
            4090 => text.fields.push((at, Field::Said(2))),
            4082 => link = super::link_of(&r),
            4063 => {
                if let Some((link, to)) = link.take().zip(i32_at(r.body, 4)) {
                    text.links.push((at, to.max(0) as usize, link));
                }
            }
            _ => {}
        }
    }
    out
}

fn set(body: &[u8], whole: usize) -> (Vec<(usize, u16, Para)>, Vec<(usize, Letters)>) {
    let mut b = Bytes(body, 0);
    let (mut paras, mut runs) = (Vec::new(), Vec::new());
    let mut read = 0;
    while read < whole {
        let Some(((n, level), p)) = b.u32().zip(b.u16()).and_then(|head| Some((head, para(&mut b)?))) else { return (paras, runs) };
        read += (n as usize).max(1);
        paras.push((n as usize, level, p));
    }
    read = 0;
    while read < whole {
        let Some((n, l)) = b.u32().and_then(|n| Some((n, letters(&mut b)?))) else { break };
        read += (n as usize).max(1);
        runs.push((n as usize, l));
    }
    (paras, runs)
}

fn ruler(body: &[u8], text: &mut Text) {
    let mut b = Bytes(body, 0);
    let Some(mask) = b.u32() else { return };
    if mask & 2 != 0 {
        b.u16();
    }
    if mask & 1 != 0 {
        text.tab = b.i16();
    }
    if mask & 4 != 0 {
        text.tabs = b.tabs();
    }
    text.ruler = (0..5).map(|n| ((mask & 8 << n != 0).then(|| b.i16()).flatten(), (mask & 0x100 << n != 0).then(|| b.i16()).flatten())).collect();
}

/// What a text's later settings say of its paragraphs' numbers.
pub fn later(body: &[u8]) -> Vec<Option<(u16, u16)>> {
    let mut b = Bytes(body, 0);
    let mut one = || {
        let mask = b.u32()?;
        let has = |bit: u32| mask & bit != 0;
        if has(0x80_0000) {
            b.u16()?;
        }
        let on = if has(0x200_0000) { b.u16()? != 0 } else { true };
        let number = if has(0x100_0000) { Some((b.u16()?, b.u16()?)) } else { None };
        let number = number.or((has(0x200_0000) && on).then_some((3, 1))).filter(|_| on);
        let mask = b.u32()?;
        for (bit, long) in [(0x10_0000, 4), (0x100_0000, 2), (0x200_0000, 2), (0x400_0000, 4)] {
            if mask & bit != 0 {
                b.1 += long;
            }
        }
        let mask = b.u32()?;
        for (bit, long) in [(1, 2), (2, 2), (4, 2), (0x20, 4), (0x40, 2)] {
            if mask & bit != 0 {
                b.1 += long;
            }
        }
        if mask & 0x200 != 0 {
            b.1 += b.u32()? as usize * 4;
        }
        Some(number)
    };
    std::iter::from_fn(&mut one).take(16).collect()
}

/// How a count is written, by its number.
const COUNTS: [&str; 23] = [
    "alphaLcPeriod", "alphaUcPeriod", "arabicParenR", "arabicPeriod", "romanLcParenBoth", "romanLcParenR", "romanLcPeriod", "romanUcPeriod", "alphaLcParenBoth", "alphaLcParenR", "alphaUcParenBoth", "alphaUcParenR", "arabicParenBoth", "arabicPlain", "romanUcParenBoth", "romanUcParenR",
    "ea1ChsPlain", "ea1ChsPeriod", "circleNumDbPlain", "circleNumWdWhitePlain", "circleNumWdBlackPlain", "ea1ChtPlain", "ea1ChtPeriod",
];

fn space(name: &str, v: i16) -> String {
    // A hundredth of a line, or a length where it is below nothing.
    let inner = if v >= 0 { format!("<a:spcPct val=\"{}\"/>", v as i32 * 1000) } else { format!("<a:spcPts val=\"{}\"/>", (-(v as f64) * 12.5).round()) };
    format!("<a:{name}>{inner}</a:{name}>")
}

/// A paragraph's settings as attributes and what is inside. `p` is what it
/// says itself, `whole` that over the style it follows.
fn para_xml(p: &Para, whole: &Para, level: Option<u16>, doc: &Doc, ink: &Ink) -> (String, String) {
    let (mut attrs, mut inside) = (String::new(), String::new());
    if p.left.is_some() || p.indent.is_some() {
        let (left, indent) = (whole.left.unwrap_or(0), whole.indent.unwrap_or(0));
        let _ = write!(attrs, " marL=\"{}\" indent=\"{}\"", emu(left as f64).max(0), emu(indent as f64 - left as f64));
    }
    if let Some(n) = level.filter(|n| *n > 0) {
        let _ = write!(attrs, " lvl=\"{}\"", n.min(8));
    }
    if let Some(a) = p.align {
        let _ = write!(attrs, " algn=\"{}\"", ["l", "ctr", "r", "just", "dist", "thaiDist", "justLow"].get(a as usize).unwrap_or(&"l"));
    }
    if let Some(tab) = p.tab {
        let _ = write!(attrs, " defTabSz=\"{}\"", emu(tab as f64).max(1));
    }
    if let Some(rtl) = p.rtl {
        let _ = write!(attrs, " rtl=\"{}\"", rtl as u8);
    }
    inside.extend(p.line.map(|v| space("lnSpc", v)));
    inside.extend(p.before.map(|v| space("spcBef", v)));
    inside.extend(p.after.map(|v| space("spcAft", v)));
    // A bullet's color, size and letters are its own only where they are on.
    if p.color_on.is_some() || p.color.is_some() {
        inside += &match whole.color.filter(|_| whole.color_on == Some(true)) {
            Some(c) => format!("<a:buClr>{}</a:buClr>", ink.text(c)),
            None => "<a:buClrTx/>".into(),
        };
    }
    if p.size_on.is_some() || p.size.is_some() {
        inside += &match whole.size.filter(|_| whole.size_on == Some(true)) {
            Some(s) if s < 0 => format!("<a:buSzPts val=\"{}\"/>", (-(s as i32) * 100).clamp(100, 400_000)),
            Some(s) => format!("<a:buSzPct val=\"{}\"/>", (s as i32).clamp(25, 400) * 1000),
            None => "<a:buSzTx/>".into(),
        };
    }
    if p.font_on.is_some() || p.font.is_some() {
        inside += &match whole.font.filter(|_| whole.font_on == Some(true)).and_then(|f| doc.font(f)) {
            Some(f) => format!("<a:buFont typeface=\"{}\"/>", escape(f)),
            None => "<a:buFontTx/>".into(),
        };
    }
    match (p.number, whole.bullet) {
        (Some((how, from)), _) => {
            let _ = write!(inside, "<a:buAutoNum type=\"{}\"{}/>", COUNTS.get(how as usize).unwrap_or(&"arabicPeriod"), if from > 1 { format!(" startAt=\"{from}\"") } else { String::new() });
        }
        (None, Some(false)) if p.bullet.is_some() => inside += "<a:buNone/>",
        (None, Some(true)) if p.bullet.is_some() || p.mark.is_some() => {
            // A face of signs has its own at F000 and up; a .pptx names them low.
            let mark = whole.mark.filter(|m| *m >= 32).unwrap_or(0x2022);
            let mark = if mark & 0xFF00 == 0xF000 { mark & 0xFF } else { mark };
            let _ = write!(inside, "<a:buChar char=\"{}\"/>", escape(&char::from_u32(mark as u32).unwrap_or('•').to_string()));
        }
        _ => {}
    }
    if let Some(tabs) = p.tabs.as_ref().filter(|t| !t.is_empty()) {
        inside += "<a:tabLst>";
        for (pos, how) in tabs {
            let _ = write!(inside, "<a:tab pos=\"{}\" algn=\"{}\"/>", emu(*pos as f64), ["l", "ctr", "r", "dec"].get(*how as usize).unwrap_or(&"l"));
        }
        inside += "</a:tabLst>";
    }
    (attrs, inside)
}

fn letters_xml(tag: &str, lang: &str, l: &Letters, link: &str, doc: &Doc, ink: &Ink) -> String {
    let mut out = format!("<{tag}{lang}");
    if let Some(size) = l.size {
        let _ = write!(out, " sz=\"{}\"", (size as u32 * 100).clamp(100, 400_000));
    }
    for (name, on) in [("b", l.bold), ("i", l.italic)] {
        if let Some(on) = on {
            let _ = write!(out, " {name}=\"{}\"", on as u8);
        }
    }
    if let Some(on) = l.under {
        let _ = write!(out, " u=\"{}\"", if on { "sng" } else { "none" });
    }
    if let Some(lift) = l.lift {
        let _ = write!(out, " baseline=\"{}\"", lift as i32 * 1000);
    }
    out.push('>');
    if let Some(c) = l.color {
        let _ = write!(out, "<a:solidFill>{}</a:solidFill>", ink.text(c));
    }
    if l.shadow == Some(true) {
        out += "<a:effectLst><a:outerShdw blurRad=\"38100\" dist=\"38100\" dir=\"2700000\" algn=\"tl\"><a:srgbClr val=\"000000\"><a:alpha val=\"43137\"/></a:srgbClr></a:outerShdw></a:effectLst>";
    }
    for (name, font) in [("latin", l.latin), ("ea", l.east), ("sym", l.symbol)] {
        if let Some(f) = font.and_then(|f| doc.font(f)) {
            let _ = write!(out, "<a:{name} typeface=\"{}\"/>", escape(f));
        }
    }
    let _ = write!(out, "{link}</{tag}>");
    out
}

impl Text {
    /// No words yet, of a kind.
    pub fn none(kind: u32) -> Text {
        Text { kind, ..Default::default() }
    }

    pub fn with(self, later: Vec<Option<(u16, u16)>>) -> Text {
        Text { later, ..self }
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The paragraphs. `styles` are the ones it follows by its kind.
    pub fn paragraphs(&self, styles: &Styles, doc: &Doc, ink: &Ink, links: &mut Links) -> String {
        let mut out = String::new();
        let mut from = 0;
        for one in self.chars.split(|c| *c == 13) {
            let to = from + one.len();
            let (level, own) = self.para_at(from);
            let mut own = own.clone();
            let (style, _) = styles.get(self.kind, level as usize);
            // What the shape's ruler says is each of its paragraphs'.
            if let Some((left, indent)) = self.ruler.get(level as usize) {
                own.left = own.left.or(*left);
                own.indent = own.indent.or(*indent);
            }
            own.tab = own.tab.or(self.tab);
            own.tabs = own.tabs.or_else(|| self.tabs.clone());
            let on = own.bullet.or(style.bullet) == Some(true);
            own.number = self.run_at(from).and_then(|l| self.later.get(l.later as usize).copied().flatten()).filter(|_| on);
            let whole = own.clone().over(&style);
            let (attrs, inside) = para_xml(&own, &whole, Some(level), doc, ink);
            let _ = write!(out, "<a:p><a:pPr{attrs}>{inside}</a:pPr>");
            let mut at = from;
            while at < to {
                let end = self.runs_to(at).min(to);
                let set = self.run_at(at).cloned().unwrap_or_default();
                let link = self.links.iter().find(|(a, b, _)| (*a..*b).contains(&at)).map(|(.., id)| links.text(*id)).unwrap_or_default();
                let props = letters_xml("a:rPr", " lang=\"en-US\"", &set, &link, doc, ink);
                if let Some((_, field)) = self.fields.iter().find(|(n, _)| *n == at) {
                    let field = match field {
                        Field::Said(0) => doc.today().map_or(*field, Field::Date),
                        _ => *field,
                    };
                    let (id, kind, words) = match field {
                        Field::Number => (1, "slidenum".to_string(), "‹#›".to_string()),
                        Field::Date(how) => (2, format!("datetime{}", (how + 1).min(13)), String::new()),
                        Field::Said(which) => (0, String::new(), doc.said(which)),
                    };
                    if id == 0 {
                        let _ = write!(out, "<a:r>{props}<a:t>{}</a:t></a:r>", escape(&words));
                    } else {
                        let _ = write!(out, "<a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2{id}}}\" type=\"{kind}\">{props}<a:t>{words}</a:t></a:fld>");
                    }
                } else {
                    for (n, line) in self.chars[at..end].split(|c| *c == 11).enumerate() {
                        if n > 0 {
                            let _ = write!(out, "<a:br>{props}</a:br>");
                        }
                        if !line.is_empty() {
                            let said: String = String::from_utf16_lossy(line).chars().filter(|c| *c >= ' ' || *c == '\t').collect();
                            let _ = write!(out, "<a:r>{props}<a:t>{}</a:t></a:r>", escape(&said));
                        }
                    }
                }
                at = end;
            }
            let last = self.run_at(to).cloned().unwrap_or_default();
            let _ = write!(out, "{}</a:p>", letters_xml("a:endParaRPr", " lang=\"en-US\"", &last, "", doc, ink));
            from = to + 1;
        }
        out
    }

    fn para_at(&self, at: usize) -> (u16, &Para) {
        static NONE: Para = Para { bullet: None, font_on: None, color_on: None, size_on: None, mark: None, font: None, size: None, color: None, align: None, line: None, before: None, after: None, left: None, indent: None, tab: None, tabs: None, rtl: None, number: None };
        let mut end = 0;
        self.paras.iter().find(|(n, ..)| { end += n; at < end }).map_or((0, &NONE), |(_, level, p)| ((*level).min(4), p))
    }

    fn run_at(&self, at: usize) -> Option<&Letters> {
        let mut end = 0;
        self.runs.iter().find(|(n, _)| { end += n; at < end }).map(|(_, l)| l)
    }

    /// Where what is at `at` ends: its run, its link, or before a field.
    fn runs_to(&self, at: usize) -> usize {
        if self.fields.iter().any(|(n, _)| *n == at) {
            return at + 1;
        }
        let mut end = 0;
        let runs = self.runs.iter().map(|(n, _)| { end += n; end }).collect::<Vec<_>>();
        runs.into_iter().chain(self.links.iter().flat_map(|(a, b, _)| [*a, *b])).chain(self.fields.iter().map(|f| f.0)).filter(|n| *n > at).min().unwrap_or(usize::MAX)
    }
}

/// A color of the words: one of the scheme's eight, or its own.
impl Ink {
    pub fn text(&self, c: u32) -> String {
        match c >> 24 {
            n @ 0..=7 => self.scheme(n as usize),
            _ => rgb(c, ""),
        }
    }
}
