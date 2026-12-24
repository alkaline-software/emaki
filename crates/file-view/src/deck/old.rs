//! A PowerPoint 97 to 2003 deck (.ppt), read as the .pptx it would be. The
//! engine reads only the later kind, so a deck is written again as one, in
//! memory, and opened from that; the file on the disk is never touched, and
//! a save makes a .pptx beside it.
//!
//! What is brought: the slides and their masters, each shape with its fill,
//! line, shadow and outline, pictures, tables, words as they are set, notes,
//! links, footers and how one slide goes to the next. Motions of a slide's
//! own shapes, pictures for bullets and sounds are not.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Cursor, Read as _, Write as _};
use std::rc::Rc;

use super::xml::escape;
use crate::i18n::t;
use art::{drawing, slot_name, Page, Props, Shape, Slot};
use words::{Styles, Text};

mod art;
mod words;

/// One record: what it is, and what it holds.
#[derive(Clone, Copy)]
pub struct Rec<'a> {
    ver: u8,
    pub inst: u16,
    pub kind: u16,
    pub body: &'a [u8],
}

impl<'a> Rec<'a> {
    fn at(b: &'a [u8], at: usize) -> Option<Rec<'a>> {
        let head = u16_at(b, at)?;
        let long = u32_at(b, at + 4)? as usize;
        let from = at + 8;
        // One cut short at the file's end is what is there of it.
        Some(Rec { ver: (head & 0xF) as u8, inst: head >> 4, kind: u16_at(b, at + 2)?, body: b.get(from..from.saturating_add(long).min(b.len()))? })
    }

    pub fn kids(&self) -> impl Iterator<Item = Rec<'a>> + use<'a> {
        let (body, mut at) = (if self.ver == 0xF { self.body } else { &[] }, 0);
        std::iter::from_fn(move || {
            let r = Rec::at(body, at)?;
            at += 8 + r.body.len();
            Some(r)
        })
    }

    pub fn kid(&self, kind: u16) -> Option<Rec<'a>> {
        self.kids().find(|k| k.kind == kind)
    }

    /// What a later PowerPoint wrote beside it, under that one's name.
    pub fn tagged(&self, name: &str) -> Option<Rec<'a>> {
        let held = self.kids().filter(|k| k.kind == 5000).flat_map(|t| t.kids()).filter(|t| t.kind == 5002).find(|t| t.kid(4026).is_some_and(|n| letters(n.body) == name))?;
        Some(Rec { ver: 0xF, ..held.kid(5003)? })
    }

    fn word(&self, inst: u16) -> Option<String> {
        self.kids().find(|k| k.kind == 4026 && k.inst == inst).map(|k| letters(k.body))
    }
}

pub fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(|v| v as i32)
}

fn letters(b: &[u8]) -> String {
    let all: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&all)
}

/// A length of the deck's (576 to an inch) in a .pptx's.
pub fn emu(v: f64) -> i64 {
    (v * 1587.5).round() as i64
}

/// A color by its red, green and blue, with what is said of it `inside`.
pub fn rgb(c: u32, inside: &str) -> String {
    let c = format!("{:02X}{:02X}{:02X}", c & 0xFF, c >> 8 & 0xFF, c >> 16 & 0xFF);
    if inside.is_empty() { format!("<a:srgbClr val=\"{c}\"/>") } else { format!("<a:srgbClr val=\"{c}\">{inside}</a:srgbClr>") }
}

/// A link that is a way to go: next, back, the first, the last, out.
const JUMP: u32 = 0x8000_0000;

pub fn link_of(r: &Rec) -> Option<u32> {
    let a = r.kid(4083)?;
    match *a.body.get(8)? {
        3 => Some(JUMP | *a.body.get(10)? as u32).filter(|j| (1..=6).contains(&(j & 0xFF))),
        4 => u32_at(a.body, 4).filter(|id| *id != 0),
        _ => None,
    }
}

/// The colors of a deck's scheme as a .pptx names them. Each scheme a
/// master is used with has a master of its own, so the names always hold.
pub struct Ink;

impl Ink {
    pub fn with(&self, n: usize, inside: &str) -> String {
        let name = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "hlink", "folHlink"][n & 7];
        if inside.is_empty() { format!("<a:schemeClr val=\"{name}\"/>") } else { format!("<a:schemeClr val=\"{name}\">{inside}</a:schemeClr>") }
    }

    pub fn scheme(&self, n: usize) -> String {
        self.with(n, "")
    }
}

type Scheme = [u32; 8];

/// What a page says at its foot.
#[derive(Clone, Default)]
struct Feet {
    flags: u16,
    how: u8,
    words: [String; 3],
}

impl Feet {
    fn of(r: &Rec) -> Feet {
        let a = r.kid(4058);
        let at = |n: usize| a.and_then(|a| u16_at(a.body, n)).unwrap_or(0);
        Feet { how: at(0).min(13) as u8, flags: at(2), words: [0, 1, 2].map(|n| r.word(n).unwrap_or_default()) }
    }

    /// Whether the page shows a place of the master's: its date, number or footer.
    fn shows(&self, place: u8) -> bool {
        self.flags & match place { 7 => 1, 8 => 8, 9 => 0x20, _ => 0 } != 0
    }
}

/// What the whole deck has, for each of its pages.
pub struct Doc {
    fonts: Vec<String>,
    blips: Vec<Option<String>>,
    patterns: Vec<Option<&'static str>>,
    pub defaults: Props,
    links: HashMap<u32, (Option<String>, Option<String>)>,
    /// Where each slide is, by its number in the file.
    slides: HashMap<u32, usize>,
    feet: RefCell<Feet>,
}

impl Doc {
    pub fn font(&self, n: u16) -> Option<&str> {
        self.fonts.get(n as usize).map(String::as_str).filter(|f| !f.is_empty())
    }

    /// The date, the header or the footer of the page being written.
    pub fn said(&self, n: u16) -> String {
        self.feet.borrow().words.get(n as usize).cloned().unwrap_or_default()
    }

    /// How the page being written says today's date, where it does.
    pub fn today(&self) -> Option<u8> {
        let feet = self.feet.borrow();
        (feet.flags & 2 != 0).then_some(feet.how)
    }

    pub fn blip(&self, n: u32) -> Option<&str> {
        self.blips.get((n as usize).checked_sub(1)?)?.as_deref()
    }

    /// The pattern a picture is, which a .pptx has only by its name.
    pub fn pattern(&self, n: u32) -> Option<&'static str> {
        *self.patterns.get((n as usize).checked_sub(1)?)?
    }
}

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// One file of the .pptx, by what it points to.
#[derive(Default)]
pub struct Part {
    rels: Vec<(&'static str, String, bool)>,
}

impl Part {
    fn to(&mut self, kind: &'static str, target: String, out: bool) -> String {
        let one = (kind, target, out);
        let at = self.rels.iter().position(|r| *r == one).unwrap_or_else(|| {
            self.rels.push(one);
            self.rels.len() - 1
        });
        format!("rId{}", at + 1)
    }

    pub fn media(&mut self, name: &str) -> String {
        self.to("image", format!("../media/{name}"), false)
    }

    fn xml(&self) -> String {
        let mut x = format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (n, (kind, target, out)) in self.rels.iter().enumerate() {
            let _ = write!(x, "<Relationship Id=\"rId{}\" Type=\"{REL}/{kind}\" Target=\"{}\"{}/>", n + 1, escape(target), if *out { " TargetMode=\"External\"" } else { "" });
        }
        x + "</Relationships>"
    }
}

/// Where links go, for the page they are on.
pub struct Links<'a> {
    pub doc: &'a Doc,
    pub part: &'a mut Part,
}

impl Links<'_> {
    pub fn text(&mut self, id: u32) -> String {
        if id & JUMP != 0 {
            let way = ["nextslide", "previousslide", "firstslide", "lastslide", "lastslideviewed", "endshow"][((id & 0xFF).clamp(1, 6) - 1) as usize];
            return format!("<a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump={way}\"/>");
        }
        let Some((target, place)) = self.doc.links.get(&id) else { return String::new() };
        match (target.as_deref().filter(|t| !t.is_empty()), place.as_deref().filter(|p| !p.is_empty())) {
            (Some(target), place) => {
                let whole = place.map_or(target.to_string(), |p| format!("{target}#{p}"));
                format!("<a:hlinkClick r:id=\"{}\"/>", self.part.to("hyperlink", whole, true))
            }
            // A slide of its own: its number in the file, its place, its title.
            (None, Some(place)) => {
                let slide = place.split(',').next().and_then(|n| n.trim().parse().ok()).and_then(|n: u32| self.doc.slides.get(&n));
                slide.map(|n| format!("<a:hlinkClick r:id=\"{}\" action=\"ppaction://hlinksldjump\"/>", self.part.to("slide", format!("../slides/slide{}.xml", n + 1), false))).unwrap_or_default()
            }
            _ => String::new(),
        }
    }
}

/// A master as the file has it.
struct Above<'a> {
    rec: Rec<'a>,
    /// The master a title's own one goes by.
    under: Option<u32>,
    scheme: Scheme,
    shapes: Vec<Shape>,
    ground: Option<Shape>,
}

/// One slide as the file has it.
struct Slide<'a> {
    rec: Rec<'a>,
    geom: u32,
    shapes: Vec<Shape>,
    ground: Option<Shape>,
    master: u32,
    notes: u32,
    flags: u16,
    outline: Vec<Text>,
}

/// A master as it is written: the file's, with the colors it is used with.
struct Master {
    of: u32,
    scheme: Scheme,
    layouts: Vec<Layout>,
}

struct Layout {
    title: Option<u32>,
    geom: u32,
    /// The places on it: the slide's own say, as a later PowerPoint leaves
    /// the file's list of them empty.
    places: Vec<Slot>,
    /// The slide its places are drawn from.
    from: usize,
    number: usize,
}

fn scheme_of(r: &Rec) -> Option<Scheme> {
    let r = r.kids().find(|k| k.kind == 2032 && k.inst == 1)?;
    let mut out = [0; 8];
    for (n, c) in out.iter_mut().enumerate() {
        *c = u32_at(r.body, n * 4)? & 0xFF_FFFF;
    }
    Some(out)
}

/// A .pptx of what a .ppt says.
pub fn to_pptx(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let unread = || t("This document could not be read.").to_string();
    let streams = crate::ole::streams(bytes).ok_or_else(unread)?;
    let main = streams.get("PowerPoint Document").ok_or_else(|| t("This deck is from before PowerPoint 97 and cannot be read.").to_string())?;
    let user = streams.get("Current User").map(Vec::as_slice).unwrap_or_default();
    if u32_at(user, 12) == Some(0xF3D1_C4DF) {
        return Err(t("This document is locked with a password.").into());
    }
    let none = Vec::new();
    let pictures = streams.get("Pictures").unwrap_or(&none);
    write(main, u32_at(user, 16), pictures).ok_or_else(unread)
}

/// Where each kept thing is, by its number: what the last save says, and
/// what the ones before it said of the rest.
fn kept(main: &[u8], from: Option<u32>) -> Option<(HashMap<u32, usize>, u32)> {
    let edit = |at: usize| Rec::at(main, at).filter(|r| r.kind == 4085);
    // The last save there is, where the file does not say which it was.
    let last = || {
        let (mut at, mut found) = (0, None);
        while let Some(r) = Rec::at(main, at) {
            if r.kind == 4085 {
                found = Some(at);
            }
            at += 8 + r.body.len();
        }
        found
    };
    let mut at = from.map(|f| f as usize).filter(|f| edit(*f).is_some()).or_else(last)?;
    let document = u32_at(edit(at)?.body, 16)?;
    let mut out = HashMap::new();
    let mut turns = 0;
    while let Some(r) = edit(at).filter(|_| turns < 4096) {
        turns += 1;
        if let Some(dir) = Rec::at(main, u32_at(r.body, 12)? as usize).filter(|d| d.kind == 6002) {
            let mut n = 0;
            while let Some(head) = u32_at(dir.body, n) {
                n += 4;
                for id in 0..head >> 20 {
                    let Some(place) = u32_at(dir.body, n) else { break };
                    out.entry((head & 0xF_FFFF) + id).or_insert(place as usize);
                    n += 4;
                }
            }
        }
        match u32_at(r.body, 8)? as usize {
            0 => break,
            before => at = before,
        }
    }
    Some((out, document))
}

/// The pictures a deck keeps, by their numbers, as files.
#[allow(clippy::type_complexity)]
fn blips(group: Option<Rec>, pictures: &[u8]) -> (Vec<Option<String>>, Vec<Option<&'static str>>, Vec<(String, Vec<u8>)>) {
    let (mut names, mut patterns, mut files) = (Vec::new(), Vec::new(), Vec::new());
    for r in group.and_then(|g| g.kid(0xF001)).iter().flat_map(|s| s.kids()) {
        let blip = if r.kind == 0xF007 {
            let place = u32_at(r.body, 28).filter(|p| *p != u32::MAX).map(|p| p as usize);
            let inside = 36 + r.body.get(33).copied().unwrap_or(0) as usize;
            Rec::at(r.body, inside).filter(|b| b.kind >= 0xF018).or_else(|| Rec::at(pictures, place?))
        } else {
            Some(r)
        };
        // A later PowerPoint keeps some under another kind's name.
        let made = blip.and_then(|b| picture(&b)).map(|(ext, b)| (match b.as_slice() {
            [b'G', b'I', b'F', ..] => "gif",
            [0x89, b'P', b'N', b'G', ..] => "png",
            [0xFF, 0xD8, ..] => "jpeg",
            _ => ext,
        }, b));
        patterns.push(made.as_ref().and_then(|(_, b)| pattern_of(b)));
        names.push(made.as_ref().map(|(ext, _)| format!("image{}.{ext}", names.len() + 1)));
        if let Some(((_, bytes), name)) = made.zip(names.last().cloned().flatten()) {
            files.push((name, bytes));
        }
    }
    (names, patterns, files)
}

/// The pattern a small picture is: eight by eight of two colors, its marks
/// the lighter, which some programs put in a corner of a larger one.
fn pattern_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > 4096 {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?.to_luma8();
    if !(8..=16).contains(&img.width()) || !(8..=16).contains(&img.height()) {
        return None;
    }
    let rows: [u8; 8] = std::array::from_fn(|y| (0..8).fold(0, |row, x| row << 1 | (img.get_pixel(x, y as u32).0[0] > 127) as u8));
    let named = |rows: [u8; 8]| art::PATTERNS.iter().map(|(_, preset)| *preset).find(|p| deckcraft_render::bits(p) == rows);
    // The same marks begun from another place.
    let moved = |rows: [u8; 8]| (0..64).find_map(|n| named(std::array::from_fn(|y| rows[(y + n / 8) % 8].rotate_left(n as u32 % 8))));
    moved(rows).or_else(|| moved(rows.map(|r| !r)))
}

fn picture(b: &Rec) -> Option<(&'static str, Vec<u8>)> {
    let from = if b.inst & 1 == 1 { 32 } else { 16 };
    let drawn = |ext: &'static str| -> Option<(&'static str, Vec<u8>)> {
        let head = b.body.get(from..from + 34)?;
        let held = b.body.get(from + 34..)?;
        let mut out = Vec::new();
        if ext == "wmf" {
            // The page it is on, which the record has beside it.
            let side = |n: usize| i32_at(head, 4 + n * 4).unwrap_or(0).clamp(-32768, 32767) as i16;
            let (l, t, r, bottom) = (side(0), side(1), side(2), side(3));
            let wide = i32_at(head, 20).unwrap_or(0).max(1) as f64 / 914_400.;
            let inch = (((r as f64 - l as f64).abs() / wide).round()).clamp(1., 65535.) as u16;
            let words = [0xCDD7u16, 0x9AC6, 0, l as u16, t as u16, r as u16, bottom as u16, inch, 0, 0];
            let sum = words.iter().fold(0, |a, w| a ^ w);
            words.iter().chain([&sum]).for_each(|w| out.extend(w.to_le_bytes()));
        }
        if head[32] == 0 {
            // No picture is more than this: a file that says so is broken.
            flate2::read::ZlibDecoder::new(held).take(256 << 20).read_to_end(&mut out).ok()?;
        } else {
            out.extend_from_slice(held);
        }
        Some((ext, out))
    };
    let plain = || b.body.get(from + 1..).map(<[u8]>::to_vec);
    match b.kind {
        0xF01A => drawn("emf"),
        0xF01B => drawn("wmf"),
        0xF01D | 0xF02A => Some(("jpeg", plain()?)),
        0xF01E => Some(("png", plain()?)),
        0xF029 => Some(("tiff", plain()?)),
        0xF01F => {
            let dib = plain()?;
            let (head, bits, used) = (u32_at(&dib, 0)?, u16_at(&dib, 14)? as u32, u32_at(&dib, 32).unwrap_or(0));
            let colors = if bits <= 8 && used == 0 { 1 << bits } else { used.min(256) };
            let masks = if head == 40 && u32_at(&dib, 16) == Some(3) { 12 } else { 0 };
            let mut out = b"BM".to_vec();
            out.extend((dib.len() as u32 + 14).to_le_bytes());
            out.extend([0; 4]);
            out.extend((14 + head + colors * 4 + masks).to_le_bytes());
            out.extend(dib);
            Some(("bmp", out))
        }
        _ => None,
    }
}

fn every<'s>(shapes: &'s [Shape], out: &mut Vec<&'s Shape>) {
    for s in shapes {
        out.push(s);
        every(&s.kids, out);
    }
}

fn is_foot(place: u8) -> bool {
    matches!(place, 7..=9)
}

/// The slots of a page's shapes: a title, then the rest by number.
fn slots(shapes: &[Shape], master: bool) -> Vec<Option<Slot>> {
    let mut at = 0;
    shapes
        .iter()
        .map(|s| {
            let place = s.place.or(s.foot)?;
            let name = slot_name(place)?;
            let at = match name {
                "title" | "ctrTitle" => 0,
                "dt" => if master { 2 } else { 10 },
                "ftr" => if master { 3 } else { 11 },
                "sldNum" => if master { 4 } else { 12 },
                _ => {
                    at += 1;
                    if at == 10 { at = 13 }
                    at
                }
            };
            Some(Slot { name, at })
        })
        .collect()
}

/// A slide's shapes with their places, without what stands at its foot.
fn held(shapes: &[Shape]) -> impl Iterator<Item = (&Shape, Option<Slot>)> {
    shapes.iter().zip(slots(shapes, false)).filter(|(s, _)| !s.place.or(s.foot).is_some_and(is_foot))
}

const GEOMS: [(u32, &str, &str); 9] = [
    (0, "title", "Title Slide"),
    (1, "tx", "Title and Text"),
    (7, "titleOnly", "Title Only"),
    (8, "twoObj", "Title and Two Columns"),
    (9, "objOverTx", "Title and Two Rows"),
    (14, "fourObj", "Title and Four Objects"),
    (15, "objOnly", "Object"),
    (16, "blank", "Blank"),
    (17, "vertTx", "Title and Vertical Text"),
];

fn write(main: &[u8], from: Option<u32>, pictures: &[u8]) -> Option<Vec<u8>> {
    let (places, document) = kept(main, from)?;
    let load = |id: u32| Rec::at(main, *places.get(&id)?);
    let document = load(document).filter(|d| d.kind == 1000)?;
    let atom = document.kid(1001)?;
    let environment = document.kid(1010)?;
    let art = document.kid(1035).and_then(|g| g.kid(0xF000));
    let mut defaults = Props::default();
    art.iter().flat_map(|a| a.kids()).filter(|k| matches!(k.kind, 0xF00B | 0xF121 | 0xF122)).for_each(|k| defaults.take(&k));
    let (blips, patterns, files) = blips(art, pictures);

    // The lists: masters, slides, notes, each by where it is kept.
    let list = |inst: u16| -> Vec<(u32, u32, Vec<Rec>)> {
        let mut out: Vec<(u32, u32, Vec<Rec>)> = Vec::new();
        for r in document.kids().filter(|k| k.kind == 4080 && k.inst == inst).flat_map(|l| l.kids()) {
            match (r.kind, out.last_mut()) {
                (1011, _) => out.push((u32_at(r.body, 0).unwrap_or(0), u32_at(r.body, 12).unwrap_or(0), Vec::new())),
                (_, Some(last)) => last.2.push(r),
                _ => {}
            }
        }
        out
    };

    let base = Styles::of(environment.kids(), None);
    let mut above: BTreeMap<u32, Above> = BTreeMap::new();
    let mut order = Vec::new();
    for (place, id, _) in list(1) {
        let Some(rec) = load(place).filter(|r| matches!(r.kind, 1016 | 1006)) else { continue };
        let under = (rec.kind == 1006).then(|| rec.kid(1007).and_then(|a| u32_at(a.body, 12))).flatten();
        let (shapes, ground) = rec.kid(1036).map(|d| drawing(&d)).unwrap_or_default();
        above.insert(id, Above { rec, under, scheme: scheme_of(&rec).unwrap_or([0xFF_FFFF, 0, 0x80_8080, 0, 0x99_CC00, 0xCC_3333, 0xFF_CCCC, 0xB2_B2B2]), shapes, ground });
        order.push(id);
    }
    let first = *order.iter().find(|id| above[id].under.is_none())?;
    let mut shapes_above = HashMap::new();
    for a in above.values() {
        let mut all = Vec::new();
        every(&a.shapes, &mut all);
        shapes_above.extend(all.into_iter().map(|s| (s.id, Rc::new(s.clone()))));
    }

    let mut slides: Vec<Slide> = Vec::new();
    let mut numbers = HashMap::new();
    for (place, id, records) in list(0) {
        let Some((rec, a)) = load(place).filter(|r| r.kind == 1006).and_then(|r| Some((r, r.kid(1007)?))) else { continue };
        numbers.insert(id, slides.len());
        let (shapes, ground) = rec.kid(1036).map(|d| drawing(&d)).unwrap_or_default();
        slides.push(Slide {
            rec,
            geom: u32_at(a.body, 0)?,
            shapes,
            ground,
            master: u32_at(a.body, 12).filter(|m| above.contains_key(m)).unwrap_or(first),
            notes: u32_at(a.body, 16).unwrap_or(0),
            flags: u16_at(a.body, 20).unwrap_or(7),
            outline: words::texts(records.into_iter()),
        });
    }
    let notes: HashMap<u32, Rec> = list(2).into_iter().filter_map(|(place, id, _)| Some((id, load(place).filter(|r| r.kind == 1008)?))).collect();

    let mut links = HashMap::new();
    for l in document.kid(1033).iter().flat_map(|l| l.kids()).filter(|l| l.kind == 4055) {
        if let Some(id) = l.kid(4051).and_then(|a| u32_at(a.body, 0)) {
            links.insert(id, (l.word(1), l.word(3)));
        }
    }
    let feet = |inst: u16| document.kids().find(|k| k.kind == 4057 && k.inst == inst).map(|k| Feet::of(&k)).unwrap_or_default();
    let (all_feet, note_feet) = (feet(3), feet(4));
    let mut fonts: Vec<String> = Vec::new();
    for f in environment.kid(2005).iter().flat_map(|c| c.kids()).filter(|f| f.kind == 4023) {
        let n = f.inst as usize;
        fonts.resize(fonts.len().max(n + 1), String::new());
        fonts[n] = letters(f.body.get(..64).unwrap_or(f.body));
    }
    let doc = Doc { fonts, blips, patterns, defaults, links, slides: numbers, feet: RefCell::default() };

    // Which master and which layout each slide goes by.
    let mut masters: Vec<Master> = Vec::new();
    let mut count = 0;
    let mut of_slide = Vec::new();
    let mut take = |main: u32, scheme: Scheme, title: Option<u32>, geom: u32, places: Vec<Slot>, from: usize| {
        let m = masters.iter().position(|m| m.of == main && m.scheme == scheme).unwrap_or_else(|| {
            masters.push(Master { of: main, scheme, layouts: Vec::new() });
            masters.len() - 1
        });
        let layouts = &mut masters[m].layouts;
        let l = layouts.iter().position(|l| l.title == title && l.geom == geom && l.places == places).unwrap_or_else(|| {
            count += 1;
            layouts.push(Layout { title, geom, places, from, number: count });
            layouts.len() - 1
        });
        (m, layouts[l].number)
    };
    for (n, s) in slides.iter().enumerate() {
        let up = &above[&s.master];
        let main = up.under.filter(|u| above.contains_key(u));
        let scheme = if s.flags & 2 != 0 { up.scheme } else { scheme_of(&s.rec).unwrap_or(up.scheme) };
        of_slide.push(take(main.unwrap_or(s.master), scheme, main.map(|_| s.master), s.geom, held(&s.shapes).filter_map(|(_, slot)| slot).collect(), n));
    }
    if slides.is_empty() {
        take(first, above[&first].scheme, None, 16, Vec::new(), usize::MAX);
    }

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut types = String::new();
    let mut put = |name: String, kind: Option<&str>, bytes: &[u8]| -> Option<()> {
        if let Some(kind) = kind {
            let _ = write!(types, "<Override PartName=\"/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>");
        }
        zip.start_file(name, how).ok()?;
        zip.write_all(bytes).ok()
    };
    for (name, bytes) in &files {
        put(format!("ppt/media/{name}"), None, bytes)?;
    }
    let rels = |of: &str, n: usize| format!("ppt/{of}s/_rels/{of}{n}.xml.rels");

    let mut whole = Part::default();
    let ink = &Ink;
    let mut masters_xml = String::new();
    let mut last_id = 2_147_483_647u32;
    let mut styles_of: Vec<(Styles, bool)> = Vec::new();
    for (n, m) in masters.iter().enumerate() {
        let up = &above[&m.of];
        let styles = Styles::of(up.rec.kids(), Some(&base));
        let own_loose = (0..5).any(|l| styles.get(words::OTHER, l) != base.get(words::OTHER, l));
        let mut part = Part::default();
        last_id += 1;
        let _ = write!(masters_xml, "<p:sldMasterId id=\"{last_id}\" r:id=\"{}\"/>", whole.to("slideMaster", format!("slideMasters/slideMaster{}.xml", n + 1), false));
        let mut list = String::new();
        for l in &m.layouts {
            last_id += 1;
            let _ = write!(list, "<p:sldLayoutId id=\"{last_id}\" r:id=\"{}\"/>", part.to("slideLayout", format!("../slideLayouts/slideLayout{}.xml", l.number), false));
        }
        *doc.feet.borrow_mut() = all_feet.clone();
        let mut page = Page { doc: &doc, ink, styles: &styles, above: &shapes_above, part: &mut part, outline: &[], own_loose, next: 1 };
        let ground = ground_xml(&mut page, up.ground.as_ref()).unwrap_or_else(|| format!("<p:bg><p:bgPr><a:solidFill>{}</a:solidFill><a:effectLst/></p:bgPr></p:bg>", ink.scheme(0)));
        let mut shapes = String::new();
        for (s, slot) in up.shapes.iter().zip(slots(&up.shapes, true)) {
            page.write(s, slot.as_ref(), true, &mut shapes);
        }
        part.to("theme", format!("../theme/theme{}.xml", n + 1), false);
        let xml = format!(
            "{HEAD}<p:sldMaster {SPACES}><p:cSld>{ground}{}</p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst>{list}</p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle></p:txStyles></p:sldMaster>",
            tree(&shapes), styles.levels(words::TITLE, &doc, ink), styles.levels(words::BODY, &doc, ink), styles.levels(words::OTHER, &doc, ink)
        );
        put(format!("ppt/slideMasters/slideMaster{}.xml", n + 1), Some("presentationml.slideMaster"), xml.as_bytes())?;
        put(rels("slideMaster", n + 1), None, part.xml().as_bytes())?;
        put(format!("ppt/theme/theme{}.xml", n + 1), Some("theme"), theme_xml(&m.scheme, &styles, &doc).as_bytes())?;

        for l in &m.layouts {
            let mut part = Part::default();
            part.to("slideMaster", format!("../slideMasters/slideMaster{}.xml", n + 1), false);
            let title = l.title.and_then(|t| above.get(&t));
            let mut page = Page { doc: &doc, ink, styles: &styles, above: &shapes_above, part: &mut part, outline: &[], own_loose, next: 1 };
            // A title's master may keep the ground of the one it goes by.
            let own = title.and_then(|t| Some(t.rec.kid(1007)?.body)).and_then(|b| u16_at(b, 20)).is_some_and(|f| f & 4 == 0);
            let ground = title.filter(|_| own).and_then(|t| ground_xml(&mut page, t.ground.as_ref())).unwrap_or_default();
            let mut shapes = String::new();
            for s in title.iter().flat_map(|t| &t.shapes).filter(|s| s.place.is_none()) {
                page.write(s, None, false, &mut shapes);
            }
            let outline = slides.get(l.from).map(|s| s.outline.as_slice()).unwrap_or_default();
            for (s, slot) in slides.get(l.from).into_iter().flat_map(|s| held(&s.shapes)).filter(|(s, _)| !s.group) {
                let Some(slot) = slot else { continue };
                let kind = s.outline.and_then(|n| outline.get(n)).or(s.text.as_ref()).map_or(if slot.at == 0 { words::TITLE } else { words::BODY }, |t| t.kind);
                page.write(&s.bare(kind), Some(&slot), true, &mut shapes);
            }
            let feet_from = title.unwrap_or(up);
            for (s, slot) in feet_from.shapes.iter().zip(slots(&feet_from.shapes, false)).filter(|(s, _)| s.place.is_some_and(is_foot)) {
                page.write(s, slot.as_ref(), true, &mut shapes);
            }
            let (kind, name) = GEOMS.iter().find(|g| g.0 == l.geom).map_or(("", "Custom Layout"), |g| (g.1, g.2));
            let kind = if kind.is_empty() { String::new() } else { format!(" type=\"{kind}\"") };
            // A title's master hides the other's shapes unless it says them.
            let shows = title.is_none() || title.and_then(|t| u16_at(t.rec.kid(1007)?.body, 20)).is_some_and(|f| f & 1 != 0);
            let xml = format!("{HEAD}<p:sldLayout {SPACES}{kind} preserve=\"1\"{}><p:cSld name=\"{name}\">{ground}{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>", if shows { "" } else { " showMasterSp=\"0\"" }, tree(&shapes));
            put(format!("ppt/slideLayouts/slideLayout{}.xml", l.number), Some("presentationml.slideLayout"), xml.as_bytes())?;
            put(rels("slideLayout", l.number), None, part.xml().as_bytes())?;
        }
        styles_of.push((styles, own_loose));
    }

    let mut slides_xml = String::new();
    let mut noted = 0;
    let notes_theme = masters.len() + 1;
    for (n, (s, (m, layout))) in slides.iter().zip(&of_slide).enumerate() {
        let (styles, own_loose) = &styles_of[*m];
        let mut part = Part::default();
        part.to("slideLayout", format!("../slideLayouts/slideLayout{layout}.xml"), false);
        let own_feet = s.rec.kids().find(|k| k.kind == 4057).map(|k| Feet::of(&k)).unwrap_or_else(|| all_feet.clone());
        *doc.feet.borrow_mut() = own_feet.clone();
        let mut page = Page { doc: &doc, ink, styles, above: &shapes_above, part: &mut part, outline: &s.outline, own_loose: *own_loose, next: 1 };
        let ground = if s.flags & 4 != 0 { String::new() } else { ground_xml(&mut page, s.ground.as_ref()).unwrap_or_default() };
        let mut shapes = String::new();
        // What the master says at the foot stands under the slide's own.
        let up = &above[&s.master];
        for (f, slot) in up.shapes.iter().zip(slots(&up.shapes, false)) {
            let Some(place) = f.place.filter(|p| is_foot(*p) && s.flags & 1 != 0 && own_feet.shows(*p)) else { continue };
            if s.shapes.iter().all(|h| h.foot != Some(place) && h.place != Some(place)) {
                page.write(f, slot.as_ref(), false, &mut shapes);
            }
        }
        for (h, slot) in s.shapes.iter().zip(slots(&s.shapes, false)) {
            page.write(h, slot.as_ref(), false, &mut shapes);
        }
        let info = s.rec.kid(1017);
        let hidden = info.and_then(|i| u16_at(i.body, 10)).is_some_and(|f| f & 4 != 0);
        let xml = format!(
            "{HEAD}<p:sld {SPACES}{}{}><p:cSld>{ground}{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{}</p:sld>",
            if s.flags & 1 == 0 { " showMasterSp=\"0\"" } else { "" }, if hidden { " show=\"0\"" } else { "" }, tree(&shapes), info.map(|i| transition(&i)).unwrap_or_default()
        );
        if let Some(words) = notes.get(&s.notes).filter(|_| s.notes != 0).and_then(|r| r.kid(1036)).and_then(|d| {
            let mut all = drawing(&d).0;
            all.iter_mut().find(|h| matches!(h.place, Some(12 | 6)))?.text.take()
        }) {
            noted += 1;
            part.to("notesSlide", format!("../notesSlides/notesSlide{noted}.xml"), false);
            let mut own = Part::default();
            own.to("notesMaster", "../notesMasters/notesMaster1.xml".into(), false);
            own.to("slide", format!("../slides/slide{}.xml", n + 1), false);
            *doc.feet.borrow_mut() = note_feet.clone();
            let said = words.paragraphs(&base, &doc, ink, &mut Links { doc: &doc, part: &mut own });
            let xml = format!("{HEAD}<p:notes {SPACES}><p:cSld>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>", tree(&note_shapes(&said, false)));
            put(format!("ppt/notesSlides/notesSlide{noted}.xml"), Some("presentationml.notesSlide"), xml.as_bytes())?;
            put(rels("notesSlide", noted), None, own.xml().as_bytes())?;
        }
        put(format!("ppt/slides/slide{}.xml", n + 1), Some("presentationml.slide"), xml.as_bytes())?;
        put(rels("slide", n + 1), None, part.xml().as_bytes())?;
        let _ = write!(slides_xml, "<p:sldId id=\"{}\" r:id=\"{}\"/>", 256 + n, whole.to("slide", format!("slides/slide{}.xml", n + 1), false));
    }

    let mut notes_xml = String::new();
    if noted > 0 {
        let _ = write!(notes_xml, "<p:notesMasterIdLst><p:notesMasterId r:id=\"{}\"/></p:notesMasterIdLst>", whole.to("notesMaster", "notesMasters/notesMaster1.xml".into(), false));
        let mut part = Part::default();
        part.to("theme", format!("../theme/theme{notes_theme}.xml"), false);
        let xml = format!(
            "{HEAD}<p:notesMaster {SPACES}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{}</p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:notesStyle>{}</p:notesStyle></p:notesMaster>",
            tree(&note_shapes("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>", true)), base.levels(words::NOTES, &doc, ink)
        );
        put("ppt/notesMasters/notesMaster1.xml".into(), Some("presentationml.notesMaster"), xml.as_bytes())?;
        put(rels("notesMaster", 1), None, part.xml().as_bytes())?;
        put(format!("ppt/theme/theme{notes_theme}.xml"), Some("theme"), theme_xml(&[0xFF_FFFF, 0, 0x80_8080, 0, 0x99_CC00, 0xCC_3333, 0xFF_CCCC, 0xB2_B2B2], &base, &doc).as_bytes())?;
    }
    let side = |n: usize, else_: i32| emu(i32_at(atom.body, n).filter(|v| *v > 0).unwrap_or(else_) as f64);
    let number = u16_at(atom.body, 32).unwrap_or(1);
    let bare_title = atom.body.get(37).is_some_and(|b| *b != 0);
    let xml = format!(
        "{HEAD}<p:presentation {SPACES} firstSlideNum=\"{number}\"{} saveSubsetFonts=\"1\"><p:sldMasterIdLst>{masters_xml}</p:sldMasterIdLst>{notes_xml}{}<p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"{}\" cy=\"{}\"/><p:defaultTextStyle>{}</p:defaultTextStyle></p:presentation>",
        if bare_title { " showSpecialPlsOnTitleSld=\"0\"" } else { "" },
        if slides_xml.is_empty() { String::new() } else { format!("<p:sldIdLst>{slides_xml}</p:sldIdLst>") },
        side(0, 5760), side(4, 4320), side(8, 4320), side(12, 5760), base.levels(words::OTHER, &doc, ink)
    );
    put("ppt/presentation.xml".into(), Some("presentationml.presentation.main"), xml.as_bytes())?;
    put("ppt/_rels/presentation.xml.rels".into(), None, whole.xml().as_bytes())?;
    let mut top = Part::default();
    top.to("officeDocument", "ppt/presentation.xml".into(), false);
    put("_rels/.rels".into(), None, top.xml().as_bytes())?;
    let ends = [("png", "image/png"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("bmp", "image/bmp"), ("tiff", "image/tiff"), ("emf", "image/x-emf"), ("wmf", "image/x-wmf")];
    let ends = ends.iter().fold(String::new(), |out, (e, t)| out + format!("<Default Extension=\"{e}\" ContentType=\"{t}\"/>").as_str());
    let types = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{ends}{types}</Types>");
    zip.start_file("[Content_Types].xml", how).ok()?;
    zip.write_all(types.as_bytes()).ok()?;
    Some(zip.finish().ok()?.into_inner())
}

fn tree(shapes: &str) -> String {
    format!("<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree>")
}

fn ground_xml(page: &mut Page, s: Option<&Shape>) -> Option<String> {
    Some(format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", page.fill(s?, true)))
}

/// A page of notes: the slide's picture, and the words under it.
fn note_shapes(words: &str, placed: bool) -> String {
    let at = |x: i64, y: i64, w: i64, h: i64| if placed { format!("<p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>") } else { "<p:spPr/>".into() };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr>{}</p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr>{}<p:txBody><a:bodyPr/><a:lstStyle/>{words}</p:txBody></p:sp>",
        at(1_143_000, 685_800, 4_572_000, 3_429_000), at(685_800, 4_343_400, 5_486_400, 4_114_800)
    )
}

fn transition(r: &Rec) -> String {
    let byte = |n: usize| r.body.get(n).copied().unwrap_or(0);
    let (way, kind, flags) = (byte(8), byte(9), u16_at(r.body, 10).unwrap_or(1));
    let side = ["l", "u", "r", "d", "lu", "ru", "ld", "rd"].get(way as usize).copied().unwrap_or("l");
    let lie = if way == 0 { "horz" } else { "vert" };
    let inside = match kind {
        0 if way == 1 => "<p:cut thruBlk=\"1\"/>".into(),
        1 => "<p:random/>".into(),
        2 => format!("<p:blinds dir=\"{}\"/>", if way == 0 { "vert" } else { "horz" }),
        3 => format!("<p:checker dir=\"{lie}\"/>"),
        4 => format!("<p:cover dir=\"{side}\"/>"),
        5 => "<p:dissolve/>".into(),
        6 => "<p:fade thruBlk=\"1\"/>".into(),
        7 => format!("<p:pull dir=\"{side}\"/>"),
        8 => format!("<p:randomBar dir=\"{lie}\"/>"),
        9 => format!("<p:strips dir=\"{}\"/>", if way >= 4 { side } else { "lu" }),
        10 => format!("<p:wipe dir=\"{side}\"/>"),
        11 => format!("<p:zoom dir=\"{}\"/>", if way == 1 { "in" } else { "out" }),
        13 => format!("<p:split orient=\"{}\" dir=\"{}\"/>", if way < 2 { "horz" } else { "vert" }, if way % 2 == 1 { "in" } else { "out" }),
        17 => "<p:diamond/>".into(),
        18 => "<p:plus/>".into(),
        19 => "<p:wedge/>".into(),
        20 => format!("<p:push dir=\"{side}\"/>"),
        21 => format!("<p:comb dir=\"{lie}\"/>"),
        22 => "<p:newsflash/>".into(),
        23 => "<p:fade/>".into(),
        26 => format!("<p:wheel spokes=\"{}\"/>", way.clamp(1, 8)),
        27 => "<p:circle/>".into(),
        _ => String::new(),
    };
    let auto = flags & 0x400 != 0;
    if inside.is_empty() && !auto && flags & 1 != 0 {
        return String::new();
    }
    let speed = ["slow", "med", "fast"].get(byte(12) as usize).unwrap_or(&"fast");
    let after = if auto { format!(" advTm=\"{}\"", i32_at(r.body, 0).unwrap_or(0).max(0)) } else { String::new() };
    format!("<p:transition spd=\"{speed}\"{}{after}>{inside}</p:transition>", if flags & 1 == 0 { " advClick=\"0\"" } else { "" })
}

fn theme_xml(s: &Scheme, styles: &Styles, doc: &Doc) -> String {
    let mut colors = String::new();
    for (name, c) in [("dk1", s[1]), ("lt1", s[0]), ("dk2", s[3]), ("lt2", s[2]), ("accent1", s[4]), ("accent2", s[5]), ("accent3", s[0]), ("accent4", s[1]), ("accent5", s[4]), ("accent6", s[5]), ("hlink", s[6]), ("folHlink", s[7])] {
        let _ = write!(colors, "<a:{name}>{}</a:{name}>", rgb(c, ""));
    }
    let face = |tag: &str, kind: u32| {
        let (latin, east) = styles.faces(kind);
        let name = |f: Option<u16>| f.and_then(|f| doc.font(f)).map(escape).unwrap_or_default();
        let latin = Some(name(latin)).filter(|n| !n.is_empty()).unwrap_or("Arial".into());
        format!("<a:{tag}><a:latin typeface=\"{latin}\"/><a:ea typeface=\"{}\"/><a:cs typeface=\"\"/></a:{tag}>", name(east))
    };
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}<a:prstDash val=\"solid\"/></a:ln>");
    let plain = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Deck\"><a:themeElements><a:clrScheme name=\"Deck\">{colors}</a:clrScheme><a:fontScheme name=\"Deck\">{}{}</a:fontScheme><a:fmtScheme name=\"Deck\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{plain}{plain}{plain}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        face("majorFont", words::TITLE), face("minorFont", words::BODY)
    )
}

#[cfg(test)]
mod tests {
    use deckcraft_model::ShapeKind;

    /// A deck PowerPoint wrote as a .ppt, of our own words: read with its
    /// slides, and their words, and written as a .pptx
    /// that is read as the same.
    #[test]
    fn an_older_deck_is_read_and_written_as_a_pptx() {
        let dir = std::env::temp_dir().join(format!("file-view-ppt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("a.ppt");
        std::fs::write(&from, include_bytes!("../../tests/files/layout-check-powerpoint97.ppt")).unwrap();
        let words = |deck: &deckcraft_model::Presentation, at: usize| -> Vec<(u8, String)> {
            let shapes = deck.slides[at].shapes.iter().filter(|s| !matches!(s.kind, ShapeKind::Picture { .. }));
            shapes.filter_map(|s| s.text.as_ref()).flat_map(|t| t.paragraphs.iter().map(|p| (p.level, p.text()))).collect()
        };
        let read = super::super::read(&from).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read.deck.slides.len(), 7);
        let second = words(&read.deck, 1);
        assert_eq!(second[0], (0, "Bulleted text at five levels".to_string()));
        assert_eq!(second[5].1, "\t\t\t\tFifth level");
        assert!(words(&read.deck, 2)[0].1.starts_with("\u{4e2d}\u{6587}"));
        let (bytes, _) = read.base.as_ref().unwrap().write(&super::super::undressed(&read.deck, &read.masters), &Default::default(), "pptx").unwrap();
        let to = dir.join("a.pptx");
        std::fs::write(&to, bytes).unwrap();
        let again = super::super::read(&to).unwrap_or_else(|e| panic!("{e}"));
        for at in 0..7 {
            assert_eq!(words(&read.deck, at), words(&again.deck, at));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file cut short, or of anything else, is turned down and never a crash.
    #[test]
    fn a_broken_deck_is_turned_down() {
        let whole = include_bytes!("../../tests/files/layout-check-powerpoint97.ppt");
        for long in (0..whole.len()).step_by(whole.len() / 40) {
            let _ = super::to_pptx(&whole[..long]);
        }
        assert!(super::to_pptx(b"not a deck").is_err());
        let mut bent = whole.to_vec();
        for at in (600..bent.len()).step_by(97) {
            bent[at] ^= 0xFF;
        }
        let _ = super::to_pptx(&bent);
    }
}
