//! A mark on a page as it is worked with: what it is, where it stands in the page's own units, how it looks and what it says, read out of the file and compared with what it was.

use std::sync::Arc;

use hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Rect, Stream, String as PdfString};

use super::base::{text, Base};
use super::{look, shapes};

pub type Rgb = [f32; 3];
pub type Spot = [f64; 2];

/// The most marks read of a page, and points of a drawing.
const MOST: usize = 5_000;
const POINTS: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Highlight,
    Underline,
    Strike,
    /// Words in a card, a small sign on the page.
    Note,
    /// Words on the page itself.
    Text,
    Ink,
    Line,
    Box,
    Oval,
    /// A closed shape by its corners: a star, a bubble.
    Polygon,
    /// Ink as its outline, filled: a name signed.
    Sign,
    /// A glass over the page with what is under its middle larger in it.
    Loupe,
    /// A stamp, a file pinned to the page: shown, moved and taken out as it is.
    Other,
}

impl Kind {
    /// Laid over words, and held to them.
    pub fn on_words(self) -> bool {
        matches!(self, Kind::Highlight | Kind::Underline | Kind::Strike)
    }
}

/// How a line is drawn along its way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dash {
    #[default]
    None,
    Dashed,
    Dotted,
}

impl Dash {
    /// What is drawn and what is left of a line this wide, over and over; dots are round ends with nothing between them.
    pub fn steps(self, wide: f64) -> Option<[f64; 2]> {
        match self {
            Dash::None => None,
            Dash::Dashed => Some([(wide * 3.).max(3.), (wide * 2.).max(2.5)]),
            Dash::Dotted => Some([0.01, (wide * 2.).max(2.)]),
        }
    }
}

/// The faces every PDF reader has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Family {
    #[default]
    Sans,
    Serif,
    Mono,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub family: Family,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub ink: Rgb,
    /// 0 left, 1 in the middle, 2 right.
    pub align: u8,
}

impl Default for Type {
    fn default() -> Self {
        Type { family: Family::Sans, bold: false, italic: false, size: 14., ink: [0.; 3], align: 0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// Its name while the file is open.
    pub id: u64,
    /// Its place among those the file has on its page; none for one made here.
    pub from: Option<usize>,
    pub kind: Kind,
    /// Left, foot, right, top, in the page's units, which go up.
    pub rect: [f64; 4],
    /// The words it is laid on, a box a line: its two top corners, then its two at the foot.
    pub quads: Vec<[Spot; 4]>,
    /// A drawing's strokes, a line's two ends, a polygon's corners, or the outlines of ink.
    pub strokes: Arc<Vec<Vec<Spot>>>,
    /// Whether the line's first and last ends are arrows.
    pub heads: (bool, bool),
    pub ink: Option<Rgb>,
    pub fill: Option<Rgb>,
    pub wide: f32,
    pub dash: Dash,
    /// How round a box's corners are.
    pub round: f32,
    /// How many times larger a loupe shows what is under it.
    pub zoom: f32,
    pub alpha: f32,
    pub words: String,
    pub face: Type,
    pub by: String,
    /// When it was last changed, as the file writes a time.
    pub when: String,
    /// How far its page was turned as it was made, in quarters, which its words stand upright by.
    pub turn: u8,
    /// The file says how it looks.
    pub drawn: bool,
    /// Its owner let nobody change it.
    pub held: bool,
}

impl Mark {
    /// One made here, with nothing in it yet.
    pub fn new(id: u64, kind: Kind) -> Self {
        Mark {
            id,
            from: None,
            kind,
            rect: [0.; 4],
            quads: Vec::new(),
            strokes: Default::default(),
            heads: (false, false),
            ink: None,
            fill: None,
            wide: 2.,
            dash: Dash::None,
            round: 0.,
            zoom: 1.,
            alpha: 1.,
            words: String::new(),
            face: Type::default(),
            by: String::new(),
            when: String::new(),
            turn: 0,
            drawn: false,
            held: false,
        }
    }

    /// One like it that is not the file's own.
    pub fn copied(&self, id: u64) -> Option<Self> {
        // What the file alone can draw cannot be made again from what is known of it.
        (self.kind != Kind::Other).then(|| Mark { id, from: None, drawn: false, held: false, ..self.clone() })
    }

    /// The same mark, but for its name.
    pub fn same(&self, other: &Mark) -> bool {
        Mark { id: other.id, ..self.clone() } == *other
    }

    /// Whether the two look alike on the page: what a card says and when it was said does not show.
    pub fn looks(&self, other: &Mark) -> bool {
        let bare = |m: &Mark| Mark { id: 0, words: if m.kind == Kind::Text { m.words.clone() } else { String::new() }, by: String::new(), when: String::new(), ..m.clone() };
        bare(self) == bare(other)
    }

    /// Whether the way the file draws it still holds: it is where it was, or has been moved and no more.
    pub(super) fn only_moved(&self, was: &Mark) -> bool {
        let still = |a: f64, b: f64| (a - b).abs() < 0.01;
        still(self.rect[2] - self.rect[0], was.rect[2] - was.rect[0])
            && still(self.rect[3] - self.rect[1], was.rect[3] - was.rect[1])
            && (self.kind != Kind::Text || self.words == was.words)
            && (&self.ink, &self.fill, self.wide, self.alpha, &self.face, self.heads, self.dash, self.round) == (&was.ink, &was.fill, was.wide, was.alpha, &was.face, was.heads, was.dash, was.round)
            // A loupe carried elsewhere shows what is there.
            && (self.kind != Kind::Loupe || self.rect == was.rect && self.zoom == was.zoom)
            // A bubble's point goes anywhere in the same box.
            && (self.kind != Kind::Polygon || self.strokes.iter().flatten().zip(was.strokes.iter().flatten()).all(|(a, b)| still(a[0] - b[0], self.rect[0] - was.rect[0]) && still(a[1] - b[1], self.rect[1] - was.rect[1])))
    }

    /// Whether how it looks is known well enough to draw it here.
    pub fn is_ours(&self) -> bool {
        self.kind != Kind::Other
    }

    pub fn move_by(&mut self, x: f64, y: f64) {
        let [x0, y0, x1, y1] = self.rect;
        self.rect = [x0 + x, y0 + y, x1 + x, y1 + y];
        let go = |p: &mut Spot| *p = [p[0] + x, p[1] + y];
        self.quads.iter_mut().flatten().for_each(go);
        if !self.strokes.is_empty() {
            Arc::make_mut(&mut self.strokes).iter_mut().flatten().for_each(go);
        }
    }

    /// Stretched to another box, what is drawn in it with it.
    pub fn fit(&mut self, to: [f64; 4]) {
        let was = self.rect;
        let part = |v: f64, a: f64, b: f64, c: f64, d: f64| if (b - a).abs() < 1e-6 { c + v - a } else { c + (v - a) / (b - a) * (d - c) };
        let go = |p: &mut Spot| *p = [part(p[0], was[0], was[2], to[0], to[2]), part(p[1], was[1], was[3], to[1], to[3])];
        // A bubble keeps its corners as round as they were.
        if let Some((mut body, mut tip)) = shapes::bubble_of(self) {
            let (mut a, mut b) = ([body[0], body[1]], [body[2], body[3]]);
            [&mut a, &mut b, &mut tip].into_iter().for_each(go);
            body = [a[0], a[1], b[0], b[1]];
            self.strokes = Arc::new(vec![shapes::bubble(body, tip)]);
        } else if !self.strokes.is_empty() {
            Arc::make_mut(&mut self.strokes).iter_mut().flatten().for_each(go);
        }
        self.rect = to;
    }

    /// Its box taken from what is drawn, with room for its lines and arrows.
    pub fn bound(&mut self) {
        let of = |all: &mut dyn Iterator<Item = Spot>| all.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        if self.kind.on_words() && !self.quads.is_empty() {
            self.rect = of(&mut self.quads.iter().flatten().copied());
        } else if self.strokes.iter().any(|s| !s.is_empty()) {
            let [x0, y0, x1, y1] = of(&mut self.strokes.iter().flatten().copied());
            let out = if self.kind == Kind::Sign { 1. } else { self.wide as f64 / 2. + 1. } + if self.heads == (false, false) { 0. } else { self.head() * 0.6 };
            self.rect = [x0 - out, y0 - out, x1 + out, y1 + out];
        }
    }

    /// How long an arrow's head is.
    pub fn head(&self) -> f64 {
        8. + self.wide as f64 * 3.
    }

    /// The three corners of the arrow at an end of its line, its point first, and none at an end without one.
    pub fn arrow(&self, last: bool) -> Option<[Spot; 3]> {
        if !(if last { self.heads.1 } else { self.heads.0 }) {
            return None;
        }
        let line = self.strokes.first()?;
        let (a, b) = (*line.first()?, *line.last()?);
        let (to, from) = if last { (b, a) } else { (a, b) };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let long = dx.hypot(dy);
        if long < 0.01 {
            return None;
        }
        let (dx, dy, tall) = (dx / long, dy / long, self.head().min(long));
        let (back, half) = ([to[0] - dx * tall, to[1] - dy * tall], tall * 0.38);
        Some([to, [back[0] - dy * half, back[1] + dx * half], [back[0] + dy * half, back[1] - dx * half]])
    }
}

fn color(dict: &Dict<'_>, key: &str) -> Option<Rgb> {
    let c: Vec<f32> = dict.get::<Array<'_>>(key)?.iter::<f32>().take(5).map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0. }).collect();
    ink_of(&c)
}

pub(super) fn ink_of(c: &[f32]) -> Option<Rgb> {
    match *c {
        [g] => Some([g; 3]),
        [r, g, b] => Some([r, g, b]),
        [c, m, y, k] => Some([c, m, y].map(|v| (1. - v) * (1. - k))),
        _ => None,
    }
}

fn spots(array: &Array<'_>) -> Vec<Spot> {
    let all: Vec<f64> = array.iter::<f64>().take(POINTS).collect();
    all.chunks_exact(2).map(|p| [p[0], p[1]]).filter(|p| p.iter().all(|v| v.is_finite() && v.abs() < 1e7)).collect()
}

/// How words are set, out of a default appearance (`/Helv 12 Tf 1 0 0 rg`).
pub(super) fn type_of(said: &str) -> Type {
    let mut face = Type { size: 0., ..Default::default() };
    let all: Vec<&str> = said.split_ascii_whitespace().collect();
    for (ix, op) in all.iter().enumerate() {
        let back = |n: usize| -> Vec<f32> { all[ix.saturating_sub(n)..ix].iter().filter_map(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).collect() };
        match *op {
            "Tf" if ix >= 2 => {
                face.size = back(1).first().copied().unwrap_or(0.).clamp(0., 1000.);
                let name = all[ix - 2].trim_start_matches('/').to_ascii_lowercase();
                (face.family, face.bold, face.italic) = family_of(&name);
            }
            "g" => face.ink = ink_of(&back(1)).unwrap_or_default(),
            "rg" => face.ink = ink_of(&back(3)).unwrap_or_default(),
            "k" => face.ink = ink_of(&back(4)).unwrap_or_default(),
            _ => {}
        }
    }
    face.ink = face.ink.map(|v| v.clamp(0., 1.));
    face
}

pub(super) fn family_of(name: &str) -> (Family, bool, bool) {
    let has = |all: &[&str]| all.iter().any(|w| name.contains(w));
    let family = if has(&["cour", "mono", "menlo", "consol"]) || name.starts_with("co") {
        Family::Mono
    } else if has(&["time", "serif", "georgia", "garamond", "song", "ming"]) && !name.contains("sans") || name.starts_with("ti") {
        Family::Serif
    } else {
        Family::Sans
    };
    let short = |all: &[&str]| all.contains(&name);
    (family, has(&["bold", "black", "heavy"]) || short(&["hebo", "tibo", "cobo", "hebi", "tibi", "cobi"]), has(&["ital", "obli"]) || short(&["heob", "tiit", "coob", "hebi", "tibi", "cobi"]))
}

impl Base {
    /// The marks a page has in the file, in the order they are drawn. Off the main thread.
    pub fn marks(&self, page: usize) -> Vec<Mark> {
        let read = || {
            let raw = self.pdf.pages().get(page)?.raw();
            let turn = self.paper(page).map_or(0, |p| p.1);
            let all = raw.get::<Array<'_>>("Annots")?;
            Some(all.raw_iter().take(MOST).enumerate().filter_map(|(ix, a)| self.mark(&self.annot(&a)?, ix, turn)).collect::<Vec<_>>())
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten().unwrap_or_default()
    }

    /// The dictionary of a thing in a page's list.
    pub(super) fn annot<'a>(&'a self, at: &MaybeRef<Object<'a>>) -> Option<Dict<'a>> {
        match at {
            MaybeRef::Ref(r) => self.dict((r.obj_number, r.gen_number)),
            MaybeRef::NotRef(o) => o.clone().into_dict(),
        }
    }

    fn mark(&self, a: &Dict<'_>, ix: usize, turn: u8) -> Option<Mark> {
        let flags = a.get::<i64>("F").unwrap_or(0);
        // Hidden, or an answer to another, which stands in that one's card.
        if flags & 2 != 0 || a.contains_key("IRT") {
            return None;
        }
        let kind = match a.get::<Name<'_>>("Subtype")?.as_str() {
            "Highlight" => Kind::Highlight,
            "Underline" | "Squiggly" => Kind::Underline,
            "StrikeOut" => Kind::Strike,
            "Text" => Kind::Note,
            "FreeText" => Kind::Text,
            "Ink" => Kind::Ink,
            "Line" => Kind::Line,
            "Square" => Kind::Box,
            "Circle" => Kind::Oval,
            // One drawn as a cloud is drawn by whoever made it.
            "Polygon" if !a.contains_key("BE") => Kind::Polygon,
            "Stamp" if a.get::<Name<'_>>("Name").is_some_and(|n| n.as_str() == look::SIGNED) => Kind::Sign,
            "Stamp" if super::is_loupe(a) => Kind::Loupe,
            "Link" | "Widget" | "Popup" | "PrinterMark" | "TrapNet" | "Watermark" | "Screen" | "Movie" | "Sound" | "RichMedia" | "3D" => return None,
            _ => Kind::Other,
        };
        let r = a.get::<Rect>("Rect")?;
        let rect = [r.x0, r.y0, r.x1, r.y1];
        if !rect.iter().all(|v| v.is_finite() && v.abs() < 1e7) {
            return None;
        }
        let mut m = Mark { from: Some(ix), rect, turn, held: flags & (64 | 128 | 512) != 0, ..Mark::new(ix as u64 + 1, kind) };
        m.drawn = a.get::<Dict<'_>>("AP").is_some_and(|ap| ap.contains_key("N"));
        (m.ink, m.fill) = (color(a, "C"), color(a, "IC"));
        m.alpha = a.get::<f32>("CA").filter(|v| v.is_finite()).unwrap_or(1.).clamp(0., 1.);
        m.words = text(a, "Contents").unwrap_or_default();
        m.by = text(a, "T").unwrap_or_default();
        m.when = text(a, "M").or_else(|| text(a, "CreationDate")).unwrap_or_default();
        m.wide = a.get::<Dict<'_>>("BS").and_then(|bs| bs.get::<f32>("W")).or_else(|| a.get::<Array<'_>>("Border")?.iter::<f32>().nth(2)).filter(|w| w.is_finite()).unwrap_or(1.).clamp(0., 200.);
        let edge: Vec<f32> = a.get::<Array<'_>>("Border").map(|b| b.iter::<f32>().take(3).filter(|v| v.is_finite()).collect()).unwrap_or_default();
        let steps = a.get::<Dict<'_>>("BS").and_then(|bs| (bs.get::<Name<'_>>("S")?.as_str() == "D").then(|| bs.get::<Array<'_>>("D"))).or_else(|| a.get::<Array<'_>>("Border").and_then(|b| b.raw_iter().find_map(|v| if let MaybeRef::NotRef(Object::Array(a)) = v { Some(a) } else { None })).map(Some));
        if let Some(steps) = steps {
            let on = steps.and_then(|s| s.iter::<f32>().next()).unwrap_or(3.);
            m.dash = if on < m.wide * 1.5 { Dash::Dotted } else { Dash::Dashed };
        }
        if let (Kind::Box, [x, y, ..]) = (kind, &edge[..]) {
            m.round = x.min(*y).clamp(0., 500.);
        }
        match kind {
            _ if kind.on_words() => {
                m.quads = spots(&a.get::<Array<'_>>("QuadPoints").unwrap_or_default()).chunks_exact(4).take(MOST).map(quad).collect();
                if m.quads.is_empty() {
                    m.quads = vec![[[rect[0], rect[3]], [rect[2], rect[3]], [rect[0], rect[1]], [rect[2], rect[1]]]];
                }
            }
            Kind::Ink => m.strokes = Arc::new(a.get::<Array<'_>>("InkList").unwrap_or_default().iter::<Array<'_>>().take(MOST).map(|s| spots(&s)).filter(|s| !s.is_empty()).collect()),
            Kind::Line => {
                let ends = spots(&a.get::<Array<'_>>("L")?);
                if ends.len() < 2 {
                    return None;
                }
                m.strokes = Arc::new(vec![ends]);
                let heads: Vec<bool> = a.get::<Array<'_>>("LE").unwrap_or_default().iter::<Name<'_>>().take(2).map(|n| n.as_str().contains("Arrow")).collect();
                m.heads = (heads.first() == Some(&true), heads.get(1) == Some(&true));
            }
            Kind::Polygon => {
                let all = spots(&a.get::<Array<'_>>("Vertices").unwrap_or_default());
                if all.len() < 3 { m.kind = Kind::Other } else { m.strokes = Arc::new(vec![all]) }
            }
            // Its outlines are in its drawing and nowhere else, and it stands wherever that was carried.
            Kind::Sign => match a.get::<Dict<'_>>("AP").and_then(|ap| look::outlines(&ap.get::<Stream<'_>>("N")?)) {
                Some((bounds, all, ink)) => {
                    m.strokes = Arc::new(all);
                    m.ink = Some(ink);
                    m.rect = bounds;
                    m.fit(rect);
                }
                None => m.kind = Kind::Other,
            },
            // So is how far a loupe enlarges, and its rim.
            Kind::Loupe => match a.get::<Dict<'_>>("AP").and_then(|ap| look::enlarged(&ap.get::<Stream<'_>>("N")?)) {
                Some((zoom, wide, ink)) => (m.zoom, m.wide, m.ink) = (zoom, wide, Some(ink)),
                None => m.kind = Kind::Other,
            },
            Kind::Text => {
                m.face = type_of(&a.get::<PdfString<'_>>("DA").map(|s| super::val::said(s.as_bytes())).unwrap_or_default());
                m.face.align = a.get::<u8>("Q").unwrap_or(0).min(2);
                if m.face.size < 1. {
                    m.face.size = 12.;
                }
                // Its color is what is behind its words.
                (m.fill, m.ink) = (m.ink, None);
            }
            _ => {}
        }
        Some(m)
    }

    /// Whether the file says no way to draw one of a page's marks that is known here: other readers draw those by themselves.
    pub fn undrawn(&self, marks: &[Mark]) -> bool {
        marks.iter().any(|m| !m.drawn && m.is_ours())
    }
}

/// Four corners in the order the format is written in practice, whichever they came in: the two at the top, then the two at the foot, each from the left as its words run.
fn quad(p: &[Spot]) -> [Spot; 4] {
    let p = [p[0], p[1], p[2], p[3]];
    // Round the box, as the standard has it, instead of a side and then the other.
    let cross = |a: Spot, b: Spot, c: Spot, d: Spot| (b[0] - a[0]) * (d[0] - c[0]) + (b[1] - a[1]) * (d[1] - c[1]) < 0.;
    let p = if cross(p[0], p[1], p[2], p[3]) { [p[0], p[1], p[3], p[2]] } else { p };
    // From the foot up, by the page's own up, where its words run across it.
    let across = (p[1][0] - p[0][0]).abs() > (p[1][1] - p[0][1]).abs();
    if across && p[0][1] < p[2][1] && p[1][0] > p[0][0] { [p[2], p[3], p[0], p[1]] } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_appearance_is_read() {
        assert_eq!(type_of("/Helv 12 Tf 1 0 0 rg"), Type { size: 12., ink: [1., 0., 0.], ..Default::default() });
        assert_eq!(type_of("0.5 g /TiBo 9.5 Tf"), Type { family: Family::Serif, bold: true, size: 9.5, ink: [0.5; 3], ..Default::default() });
        assert_eq!(type_of("/Courier-Oblique 0 Tf"), Type { family: Family::Mono, italic: true, size: 0., ..Default::default() });
        assert_eq!(type_of("Tf rg 1 g x /a b Tf").size, 0.);
    }

    #[test]
    fn corners_come_in_any_order() {
        let want = [[0., 10.], [50., 10.], [0., 0.], [50., 0.]];
        assert_eq!(quad(&want), want);
        assert_eq!(quad(&[[0., 0.], [50., 0.], [50., 10.], [0., 10.]]), want);
        assert_eq!(quad(&[[0., 10.], [50., 10.], [50., 0.], [0., 0.]]), want);
    }

    #[test]
    fn a_mark_moved_takes_what_is_in_it() {
        let mut m = Mark { strokes: Arc::new(vec![vec![[0., 0.], [10., 20.]]]), heads: (false, true), ..Mark::new(1, Kind::Line) };
        m.bound();
        let was = m.clone();
        m.move_by(5., 5.);
        assert!(m.only_moved(&was) && m.strokes[0][1] == [15., 25.] && m.arrow(true).unwrap()[0] == [15., 25.] && m.arrow(false).is_none());
        let [x0, y0, x1, y1] = m.rect;
        m.fit([x0, y0, x0 + 2. * (x1 - x0), y1]);
        assert!(!m.only_moved(&was));
        let mut flat = Mark { strokes: Arc::new(vec![vec![[0., 0.], [0., 0.]]]), rect: [0.; 4], ..Mark::new(2, Kind::Ink) };
        flat.fit([1., 1., 4., 4.]);
        assert!(flat.strokes[0][0].iter().all(|v| v.is_finite()));
    }
}
