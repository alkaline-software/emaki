//! What was done to a file, written: after its own bytes, which stay as they are, with a new table that names what changed (ISO 32000-2, 7.5.6), so that what others signed or keep a sum of still holds; or, where pages were taken out or the file's own tables are broken, the whole of it anew.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use hayro_syntax::object::{Array, Dict, MaybeRef, Rect};

use super::base::{Base, Why, PASSED};
use super::form::Filled;
use super::lock::{Lock, Protect};
use super::look;
use super::mark::{Kind, Mark, Spot};
use super::typeset::{base_font, Faces};
use super::val::{name, num, nums, words, Dic, Id, Val};

/// Where a page is from.
#[derive(Clone)]
pub enum From {
    Page(usize),
    Blank(f64, f64),
    Other(Arc<Base>, usize),
    /// The page of that number drawn anew, by the one page of a file made for it, with what was in those boxes of it gone for good. What is laid over it stays its own.
    Redrawn(Arc<Base>, usize, Arc<Vec<[f64; 4]>>),
}

impl From {
    /// Another file whose page it is, and which.
    fn other(&self) -> Option<(&Arc<Base>, usize)> {
        match self {
            From::Other(base, n) => Some((base, *n)),
            From::Redrawn(base, ..) => Some((base, 0)),
            _ => None,
        }
    }
}

impl PartialEq for From {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (From::Page(a), From::Page(b)) => a == b,
            (From::Blank(a, b), From::Blank(c, d)) => (a, b) == (c, d),
            (From::Other(a, n), From::Other(b, m)) | (From::Redrawn(a, n, _), From::Redrawn(b, m, _)) => Arc::ptr_eq(a, b) && n == m,
            _ => false,
        }
    }
}

/// A page as it is now.
#[derive(Clone, PartialEq)]
pub struct Leaf {
    /// Its name while the file is open, wherever it goes.
    pub key: u32,
    pub from: From,
    /// Turned further than its file has it, in quarters.
    pub turn: u8,
    /// Its marks, none while they are as the file has them.
    pub marks: Option<Arc<Vec<Mark>>>,
    /// The part of it that shows, where that is another than its file's.
    pub crop: Option<[f64; 4]>,
}

impl Leaf {
    pub fn new(key: u32, from: From) -> Self {
        Leaf { key, from, turn: 0, marks: None, crop: None }
    }
}

/// Everything done to a file: what it is now, less what it was. Two are told apart cheaply, so each step back is one of these.
#[derive(Clone, PartialEq)]
pub struct Edits {
    pub leaves: Arc<Vec<Leaf>>,
    pub fields: Arc<BTreeMap<Id, Filled>>,
}

impl Edits {
    pub fn none(pages: usize) -> Self {
        Edits { leaves: Arc::new((0..pages).map(|n| Leaf::new(n as u32, From::Page(n))).collect()), fields: Default::default() }
    }

    /// Whether the pages stand as the file has them, whatever is on them.
    pub fn in_order(&self, pages: usize) -> bool {
        self.leaves.len() == pages && self.leaves.iter().enumerate().all(|(n, l)| l.from == From::Page(n))
    }
}

/// How the changes are written.
#[derive(Default)]
pub struct How {
    /// Pages, by their keys, whose marks are drawn here though the file does not say how they look: to be seen, never saved.
    pub dress: BTreeSet<u32>,
    /// A mark left out, by its page's key and its own name: it is in the hand.
    pub hide: Option<(u32, u64)>,
    /// A page with nothing on it but this one mark, for its picture.
    pub only: Option<(u32, u64)>,
    /// A page with nothing laid over it, no mark and no field: what is its own alone.
    pub bare: Option<u32>,
    /// What stands between the file's own end and this, where that is more than nothing.
    pub after: usize,
}

struct Out<'a> {
    faces: &'a dyn Faces,
    next: i32,
    made: BTreeMap<Id, Val>,
    /// What comes from other files: each of its objects by its number there, none for one left behind.
    others: Vec<(Arc<Base>, HashMap<Id, Option<Id>>)>,
    due: Vec<(usize, Id, Id)>,
    /// What the loupes of the page being written show: its own drawing.
    under: Option<Id>,
    /// The marks of that page drawn already: a loupe over one shows the same drawing.
    drawn: HashMap<u64, Id>,
}

impl Out<'_> {
    fn id(&mut self) -> Id {
        self.next += 1;
        (self.next - 1, 0)
    }

    fn carry(&mut self, other: usize, val: &mut Val) {
        let (map, due, next) = (&mut self.others[other].1, &mut self.due, &mut self.next);
        val.refs(&mut |v| {
            if let Val::Ref(id) = v {
                let to = *map.entry(*id).or_insert_with(|| {
                    let to = (*next, 0);
                    *next += 1;
                    due.push((other, *id, to));
                    Some(to)
                });
                *v = to.map_or(Val::Null, Val::Ref);
            }
        });
    }

    /// A page's own dictionary, with what it has from the lists above it where it leaves them.
    fn page(&self, base: &Base, page: usize, whole: bool) -> Dic {
        let mut dic = base.pdf.pages().get(page).map(|p| Dic::of(p.raw())).unwrap_or_default();
        if whole {
            for key in PASSED {
                if dic.get(key).is_none() {
                    dic.set(key, base.above(page, key));
                }
            }
        }
        dic
    }
}

/// A box and what is in it, taken to another box.
fn taken(all: Val, was: [f64; 4], to: [f64; 4]) -> Val {
    let Val::Arr(all) = all else { return all };
    let part = |v: f64, a: f64, b: f64, c: f64, d: f64| if (b - a).abs() < 1e-6 { c + v - a } else { c + (v - a) / (b - a) * (d - c) };
    let of = |v: &Val| match v {
        Val::Int(n) => Some(*n as f64),
        Val::Real(v) => Some(*v),
        _ => None,
    };
    let go = |(ix, v): (usize, &Val)| of(v).map_or_else(|| v.clone(), |v| Val::Real(if ix % 2 == 0 { part(v, was[0], was[2], to[0], to[2]) } else { part(v, was[1], was[3], to[1], to[3]) }));
    Val::Arr(all.iter().enumerate().map(go).collect())
}

fn spots<'a>(all: impl IntoIterator<Item = &'a Spot>) -> Val {
    nums(all.into_iter().flatten().copied())
}

/// The names the faces every reader has go by in a form.
fn short_name(font: &str) -> &'static str {
    match font {
        "Helvetica" => "Helv",
        "Helvetica-Bold" => "HeBo",
        "Helvetica-Oblique" => "HeOb",
        "Helvetica-BoldOblique" => "HeBI",
        "Times-Roman" => "TiRo",
        "Times-Bold" => "TiBo",
        "Times-Italic" => "TiIt",
        "Times-BoldItalic" => "TiBI",
        "Courier" => "Cour",
        "Courier-Bold" => "CoBo",
        "Courier-Oblique" => "CoOb",
        _ => "CoBI",
    }
}

impl Out<'_> {
    /// A mark's dictionary: the file's own with what changed in it, or a new one.
    fn mark(&mut self, had: Option<(Dic, &Mark)>, m: &Mark, page: Option<Id>, dress: bool, under: &[&Mark]) -> Dic {
        let was = had.as_ref().map(|(_, was)| (*was).clone());
        let mut dic = had.map_or_else(Dic::default, |(dic, _)| dic);
        let new = was.is_none();
        let other = |of: &dyn Fn(&Mark, &Mark) -> bool| was.as_ref().is_none_or(|was| of(m, was));
        if new {
            let kind = match m.kind {
                Kind::Highlight => "Highlight",
                Kind::Underline => "Underline",
                Kind::Strike => "StrikeOut",
                Kind::Note => "Text",
                Kind::Text => "FreeText",
                Kind::Ink => "Ink",
                Kind::Line => "Line",
                Kind::Box => "Square",
                Kind::Oval => "Circle",
                Kind::Polygon => "Polygon",
                Kind::Sign | Kind::Loupe | Kind::Other => "Stamp",
            };
            dic = Dic::new([("Type", name("Annot")), ("Subtype", name(kind)), ("F", Val::Int(4))]);
            dic.set("P", page.map(Val::Ref));
            let own = md5::compute(format!("{} {} {}", m.id, m.when, num(m.rect[0] + m.rect[1])));
            dic.put("NM", Val::Str(format!("{own:x}").into_bytes()));
            dic.put("CreationDate", words(&m.when));
            if m.kind == Kind::Note {
                dic.put("Name", name("Comment"));
            }
            if m.kind == Kind::Sign {
                dic.put("Name", name(look::SIGNED));
            }
            if m.kind == Kind::Loupe {
                dic.put("Name", name(look::LOUPE));
            }
        }
        if new || was.as_ref().is_some_and(|w| w.rect != m.rect) {
            dic.put("Rect", nums(m.rect));
            if let Some(was) = &was {
                for key in ["Vertices", "CL"] {
                    if let Some(all) = dic.get(key).cloned() {
                        dic.put(key, taken(all, was.rect, m.rect));
                    }
                }
            }
            // The room between its box and what it draws was that box's.
            if was.as_ref().is_some_and(|w| !m.only_moved(w)) {
                dic.cut("RD");
            }
        }
        if m.kind.on_words() && other(&|a, b| a.quads != b.quads) {
            dic.put("QuadPoints", spots(m.quads.iter().flatten()));
        }
        if m.kind == Kind::Ink && other(&|a, b| a.strokes != b.strokes) {
            dic.put("InkList", Val::Arr(m.strokes.iter().map(spots).collect()));
        }
        if m.kind == Kind::Polygon && other(&|a, b| a.strokes != b.strokes) {
            dic.put("Vertices", spots(m.strokes.iter().flatten()));
        }
        if m.kind == Kind::Line && other(&|a, b| a.strokes != b.strokes || a.heads != b.heads) {
            dic.put("L", spots(m.strokes.first().iter().flat_map(|s| s.first().into_iter().chain(s.last()))));
            let end = |on: bool| name(if on { "ClosedArrow" } else { "None" });
            dic.put("LE", Val::Arr(vec![end(m.heads.0), end(m.heads.1)]));
        }
        let color = |c: Option<[f32; 3]>| c.map(|c| nums(c.map(|v| v as f64)));
        if m.kind == Kind::Text {
            if other(&|a, b| a.fill != b.fill) {
                dic.set("C", color(m.fill));
            }
            if other(&|a, b| a.face != b.face) {
                let [r, g, b] = m.face.ink.map(|v| num(v as f64));
                dic.put("DA", Val::Str(format!("/{} {} Tf {r} {g} {b} rg", short_name(base_font(&m.face)), num(m.face.size as f64)).into_bytes()));
                dic.put("Q", Val::Int(m.face.align as i64));
            }
            if new {
                dic.put("BS", Val::Dict(Dic::new([("W", Val::Int(0))])));
                dic.set("Rotate", (m.turn != 0).then(|| Val::Int(m.turn as i64 * 90)));
            }
            if other(&|a, b| a.face != b.face || a.words != b.words) {
                dic.cut("RC");
                dic.cut("DS");
            }
        } else {
            if other(&|a, b| a.ink != b.ink) {
                dic.set("C", color(m.ink));
            }
            if other(&|a, b| a.fill != b.fill) {
                dic.set("IC", color(m.fill));
            }
            if matches!(m.kind, Kind::Ink | Kind::Line | Kind::Box | Kind::Oval | Kind::Polygon) && other(&|a, b| (a.wide, a.dash, a.round) != (b.wide, b.dash, b.round)) {
                let steps = m.dash.steps(m.wide as f64).map(nums);
                if m.round > 0. {
                    // The one place the format has for round corners.
                    dic.put("Border", Val::Arr([m.round, m.round, m.wide].map(|v| Val::Real(v as f64)).into_iter().chain(steps).collect()));
                    dic.cut("BS");
                } else {
                    let mut bs = Dic::new([("W", Val::Real(m.wide as f64)), ("S", name(if steps.is_some() { "D" } else { "S" }))]);
                    bs.set("D", steps);
                    dic.put("BS", Val::Dict(bs));
                    dic.cut("Border");
                }
            }
        }
        if other(&|a, b| a.alpha != b.alpha) {
            dic.set("CA", (m.alpha < 1.).then_some(Val::Real(m.alpha as f64)));
        }
        if other(&|a, b| a.words != b.words) {
            dic.put("Contents", words(&m.words));
            dic.cut("RC");
        }
        if other(&|a, b| a.by != b.by) {
            dic.set("T", (!m.by.is_empty()).then(|| words(&m.by)));
        }
        if new || was.as_ref().is_some_and(|w| !m.same(w)) {
            dic.set("M", (!m.when.is_empty()).then(|| words(&m.when)));
        }
        // Drawn here where the file does not draw it, or draws what it no longer is.
        let holds = was.as_ref().is_some_and(|w| w.drawn && m.only_moved(w));
        // A loupe shows the page as it is now, whatever was changed on it.
        if let (Kind::Loupe, Some(paper)) = (m.kind, self.under) {
            // Those that reach into what it shows, which is that much smaller than its glass.
            let [x0, y0, x1, y1] = m.rect;
            let (cx, cy, z) = ((x0 + x1) / 2., (y0 + y1) / 2., 2. * m.zoom.max(1.) as f64);
            let (w, h) = ((x1 - x0) / z, (y1 - y0) / z);
            let seen = |r: &[f64; 4]| r[2] >= cx - w && r[0] <= cx + w && r[3] >= cy - h && r[1] <= cy + h;
            let marks = under.iter().filter(|u| u.is_ours() && !matches!(u.kind, Kind::Loupe | Kind::Note) && seen(&u.rect)).map(|u| self.drawing(u)).collect();
            let id = self.id();
            self.made.insert(id, look::loupe(m, &look::Glass { page: paper, marks }));
            dic.put("AP", Val::Dict(Dic::new([("N", Val::Ref(id))])));
            dic.cut("AS");
        } else if m.is_ours() && !holds && (dress || was.as_ref().is_none_or(|w| !m.same(w))) {
            let id = self.drawing(m);
            dic.put("AP", Val::Dict(Dic::new([("N", Val::Ref(id))])));
            dic.cut("AS");
        }
        dic
    }

    /// How a mark looks, written.
    fn drawing(&mut self, m: &Mark) -> Id {
        if let Some(id) = self.drawn.get(&m.id) {
            return *id;
        }
        let faces = self.faces;
        let form = look::draw(m, faces, &mut |v| {
            let id = self.id();
            self.made.insert(id, v);
            id
        });
        let id = self.id();
        self.made.insert(id, form);
        self.drawn.insert(m.id, id);
        id
    }

    /// A page's own drawing as a thing that can be drawn again on it, for its loupes: its words and lines whole, so what is larger is as sharp.
    fn paper(&mut self, base: &Base, page: usize, dic: &Dic) -> Id {
        let mut form = base.drawing_of(page);
        if let Val::Stream(d, _) = &mut form {
            d.put("Type", name("XObject"));
            d.put("Subtype", name("Form"));
            d.put("BBox", nums(base.whole_paper(page)));
            d.put("Resources", dic.get("Resources").cloned().or_else(|| base.above(page, "Resources")).unwrap_or_else(|| Val::Dict(Dic::default())));
        }
        let id = self.id();
        self.made.insert(id, form);
        id
    }

    /// A page's list of things with its marks as they are now, and nothing of what stood in the boxes `over`.
    #[allow(clippy::too_many_arguments)]
    fn annots(&mut self, base: &Base, other: Option<usize>, page: usize, own: Option<Id>, marks: &[Mark], dress: bool, only: Option<u64>, over: &[[f64; 4]]) -> Vec<Val> {
        let raw = base.pdf.pages().get(page).and_then(|p| p.raw().get::<Array<'_>>("Annots"));
        let was = base.marks(page);
        let now: HashMap<usize, &Mark> = marks.iter().filter_map(|m| Some((m.from?, m))).collect();
        let gone: BTreeSet<usize> = was.iter().filter_map(|m| m.from).filter(|ix| !now.contains_key(ix)).collect();
        let all: Vec<MaybeRef<_>> = raw.iter().flat_map(|a| a.raw_iter()).collect();
        let number = |v: &MaybeRef<_>| if let MaybeRef::Ref(r) = v { Some((r.obj_number, r.gen_number)) } else { None };
        // A mark's card and the answers to it go with it.
        let left: BTreeSet<Id> = gone.iter().filter_map(|ix| number(all.get(*ix)?)).collect();
        let cards: BTreeSet<Id> = gone.iter().filter_map(|ix| base.annot(all.get(*ix)?)?.get_ref("Popup")).map(|r| (r.obj_number, r.gen_number)).collect();
        let mut out = Vec::new();
        for (ix, entry) in all.into_iter().enumerate() {
            let id = number(&entry);
            if gone.contains(&ix) || id.is_some_and(|id| cards.contains(&id)) {
                continue;
            }
            let mark = now.get(&ix).copied();
            if only.is_some() && mark.is_none_or(|m| Some(m.id) != only) {
                continue;
            }
            let before = was.iter().find(|m| m.from == Some(ix));
            // Under what was drawn over nothing is left, what a field held included.
            if before.is_none() && !over.is_empty() && base.annot(&entry).is_some_and(|d| d.get::<Rect>("Rect").is_none_or(|r| over.iter().any(|b| r.x1 > b[0] && r.x0 < b[2] && r.y1 > b[1] && r.y0 < b[3]))) {
                self.made.extend(id.map(|id| (id, Val::Null)));
                let mut up = base.annot(&entry).and_then(|d| d.get_ref("Parent"));
                for _ in 0..16 {
                    let Some((id, dict)) = up.and_then(|r| Some(((r.obj_number, r.gen_number), base.dict((r.obj_number, r.gen_number))?))) else { break };
                    let mut field = Dic::of(&dict);
                    ["V", "DV", "RV"].into_iter().for_each(|key| field.cut(key));
                    self.made.insert(id, Val::Dict(field));
                    up = dict.get_ref("Parent");
                }
                continue;
            }
            let changed = mark.zip(before).filter(|(m, w)| !m.same(w) || dress && !w.drawn && w.is_ours() || m.kind == Kind::Loupe);
            // What a loupe lies over: the marks before it.
            let under: Vec<&Mark> = mark.filter(|m| m.kind == Kind::Loupe).map(|m| marks.iter().take_while(|u| u.id != m.id).collect()).unwrap_or_default();
            let Some(dict) = base.annot(&entry) else { continue };
            if !left.is_empty() && ["IRT", "Parent"].iter().any(|key| dict.get_ref(key).is_some_and(|r| left.contains(&(r.obj_number, r.gen_number)))) && mark.is_none() {
                continue;
            }
            match changed {
                None => {
                    let mut v = id.map_or_else(|| Val::Dict(Dic::of(&dict)), Val::Ref);
                    if let Some(other) = other {
                        self.carry(other, &mut v);
                    }
                    out.push(v);
                }
                Some((m, w)) => {
                    let mut had = Val::Dict(Dic::of(&dict));
                    if let Some(other) = other {
                        self.carry(other, &mut had);
                    }
                    let Val::Dict(had) = had else { continue };
                    let dic = self.mark(Some((had, w)), m, own, dress, &under);
                    let to = match (other, id) {
                        (None, Some(id)) => id,
                        _ => self.id(),
                    };
                    self.made.insert(to, Val::Dict(dic));
                    out.push(Val::Ref(to));
                }
            }
        }
        for m in marks.iter().filter(|m| m.from.is_none() && only.is_none_or(|only| only == m.id)) {
            let under: Vec<&Mark> = if m.kind == Kind::Loupe { marks.iter().take_while(|u| u.id != m.id).collect() } else { Vec::new() };
            let dic = self.mark(None, m, own, dress, &under);
            let id = self.id();
            self.made.insert(id, Val::Dict(dic));
            out.push(Val::Ref(id));
        }
        out
    }
}

impl Base {
    /// The objects that are other than the file's.
    fn changes<'a>(&'a self, edits: &Edits, faces: &'a dyn Faces, how: &How) -> Result<Out<'a>, Why> {
        let mut out = Out { faces, next: self.end.as_ref().map_or_else(|| self.most() + 1, |e| e.next), made: BTreeMap::new(), others: Vec::new(), due: Vec::new(), under: None, drawn: HashMap::new() };
        let touched = |l: &Leaf| l.turn != 0 || l.crop.is_some() || l.marks.is_some() || matches!(l.from, From::Redrawn(..)) || how.dress.contains(&l.key) || how.hide.is_some_and(|h| h.0 == l.key) || how.only.is_some_and(|o| o.0 == l.key) || how.bare == Some(l.key);
        // Pages that stand as they did stay in the lists they are in.
        let plain = edits.in_order(self.len()) && edits.leaves.iter().zip(&self.ids).all(|(l, id)| id.is_some() || !touched(l));
        let mut own = Vec::with_capacity(edits.leaves.len());
        for leaf in edits.leaves.iter() {
            let id = match leaf.from {
                From::Page(n) | From::Redrawn(_, n, _) => self.ids.get(n).copied().flatten(),
                _ => None,
            };
            let id = id.unwrap_or_else(|| out.id());
            if let Some((other, n)) = leaf.from.other() {
                let at = out.others.iter().position(|(o, _)| Arc::ptr_eq(o, other)).unwrap_or_else(|| {
                    // A page of the other file not brought along is nowhere to go to.
                    out.others.push((other.clone(), other.ids.iter().flatten().map(|id| (*id, None)).collect()));
                    out.others.len() - 1
                });
                if let Some(was) = other.ids.get(n).copied().flatten() {
                    out.others[at].1.insert(was, Some(id));
                }
            }
            own.push(id);
        }
        let pages = self.dict(self.root()).and_then(|r| r.get_ref("Pages")).map(|r| (r.obj_number, r.gen_number)).ok_or(Why::Broken)?;
        for (leaf, id) in edits.leaves.iter().zip(&own) {
            let blank = From::Blank(0., 0.);
            let (base, other, page) = match &leaf.from {
                From::Page(n) => (self, None, *n),
                From::Other(other, n) => (&**other, out.others.iter().position(|(o, _)| Arc::ptr_eq(o, other)), *n),
                From::Redrawn(other, ..) => (&**other, out.others.iter().position(|(o, _)| Arc::ptr_eq(o, other)), 0),
                From::Blank(..) => (self, None, usize::MAX),
            };
            if plain && !touched(leaf) {
                continue;
            }
            out.drawn.clear();
            let mut dic = match &leaf.from {
                From::Blank(w, h) => Dic::new([("Type", name("Page")), ("MediaBox", nums([0., 0., *w, *h])), ("Resources", Val::Dict(Dic::default()))]),
                _ => out.page(base, page, !plain),
            };
            if !plain {
                dic.put("Parent", Val::Ref(pages));
                dic.put("Type", name("Page"));
            }
            if leaf.turn != 0 {
                let was = match dic.get("Rotate").cloned().or_else(|| base.above(page, "Rotate")) {
                    Some(Val::Int(n)) => n.rem_euclid(360),
                    _ => 0,
                };
                dic.put("Rotate", Val::Int((was + 90 * leaf.turn as i64) % 360));
            }
            if let Some(crop) = leaf.crop {
                dic.put("CropBox", nums(crop));
                // What a printer cuts by stands inside what shows.
                for key in ["TrimBox", "BleedBox", "ArtBox"] {
                    dic.cut(key);
                }
            }
            let mut marks = leaf.marks.clone();
            let (dress, hide, only) = (how.dress.contains(&leaf.key), how.hide.filter(|h| h.0 == leaf.key), how.only.filter(|o| o.0 == leaf.key));
            if marks.is_none() && (matches!(leaf.from, From::Redrawn(..)) || dress || hide.is_some() || only.is_some()) {
                marks = Some(Arc::new(if let From::Redrawn(_, n, _) = leaf.from { self.marks(n) } else { base.marks(page) }));
            }
            if let Some((_, id)) = hide {
                marks = marks.map(|m| Arc::new(m.iter().filter(|m| m.id != id).cloned().collect()));
            }
            let list = marks.is_some().then(|| dic.get("Annots").is_some());
            if marks.is_some() || only.is_some() {
                dic.cut("Annots");
            }
            if only.is_some() {
                dic.cut("Contents");
            }
            if let Some(other) = other {
                for key in ["Parent", "StructParents", "B", "Tabs"] {
                    dic.cut(key);
                }
                let mut all = Val::Dict(dic);
                out.carry(other, &mut all);
                let Val::Dict(back) = all else { continue };
                dic = back;
                // One drawn anew stands in the list it was in.
                let list = if let (true, From::Redrawn(_, n, _)) = (plain, &leaf.from) { self.pdf.pages().get(*n).and_then(|p| p.raw().get_ref("Parent")).map(|r| (r.obj_number, r.gen_number)) } else { None };
                dic.put("Parent", Val::Ref(list.unwrap_or(pages)));
            }
            if how.bare == Some(leaf.key) {
                dic.cut("Annots");
                marks = None;
            }
            if let (Some(marks), false) = (&marks, leaf.from == blank) {
                // By what the page is now: of one drawn anew nothing of the old one is shown again.
                out.under = marks.iter().any(|m| m.kind == Kind::Loupe).then(|| out.paper(base, page, &dic));
                let only = only.map(|o| o.1);
                let all = match &leaf.from {
                    From::Blank(..) => out.annots(self, None, usize::MAX, Some(*id), marks, dress, only, &[]),
                    // What is laid over it is its own as before.
                    From::Redrawn(_, n, over) => out.annots(self, None, *n, Some(*id), marks, dress, only, over),
                    _ => out.annots(base, other, page, Some(*id), marks, dress, only, &[]),
                };
                if !all.is_empty() || list == Some(true) {
                    dic.put("Annots", Val::Arr(all));
                }
            }
            out.made.insert(*id, Val::Dict(dic));
        }
        if !plain {
            let mut list = self.dict(pages).map(|d| Dic::of(&d)).unwrap_or_default();
            for key in ["Resources", "MediaBox", "CropBox", "Rotate", "Parent"] {
                list.cut(key);
            }
            list.put("Type", name("Pages"));
            list.put("Kids", Val::Arr(own.iter().map(|id| Val::Ref(*id)).collect()));
            list.put("Count", Val::Int(own.len() as i64));
            out.made.insert(pages, Val::Dict(list));
        }
        for (of, with) in edits.fields.iter() {
            let mut made = Vec::new();
            let next = &mut out.next;
            let all = self.fill(*of, with, faces, &mut |v| {
                made.push(((*next, 0), v));
                *next += 1;
                (*next - 1, 0)
            });
            out.made.extend(made);
            out.made.extend(all.into_iter().map(|(id, dic)| (id, Val::Dict(dic))));
        }
        if !edits.fields.is_empty() {
            self.plain_form(&mut out.made);
        }
        // What the file tells of its own pages' words for those who hear it has the words that were drawn over.
        if edits.leaves.iter().any(|l| matches!(l.from, From::Redrawn(..))) {
            let mut root = match out.made.remove(&self.root()) {
                Some(Val::Dict(root)) => root,
                _ => self.dict(self.root()).map(|r| Dic::of(&r)).unwrap_or_default(),
            };
            ["StructTreeRoot", "MarkInfo"].into_iter().for_each(|key| root.cut(key));
            out.made.insert(self.root(), Val::Dict(root));
        }
        while let Some((other, from, to)) = out.due.pop() {
            let mut val = out.others[other].0.object(from).map_or(Val::Null, |o| Val::of(&o));
            if let Val::Dict(d) = &val {
                if [Some(&name("Pages")), Some(&name("Catalog"))].contains(&d.get("Type")) {
                    val = Val::Null;
                }
            }
            out.carry(other, &mut val);
            out.made.insert(to, val);
        }
        (out.next < i32::MAX - 1_000_000).then_some(out).ok_or(Why::Broken)
    }

    /// A form written twice over, the second way in XML, is read by that where it is there: what is filled in would not show.
    fn plain_form(&self, made: &mut BTreeMap<Id, Val>) {
        let Some(root) = self.dict(self.root()) else { return };
        let Some(form) = root.get::<Dict<'_>>("AcroForm").filter(|f| f.contains_key("XFA")) else { return };
        let mut form = Dic::of(&form);
        form.cut("XFA");
        match root.get_ref("AcroForm") {
            Some(r) => drop(made.insert((r.obj_number, r.gen_number), Val::Dict(form))),
            None => {
                let mut root = Dic::of(&root);
                root.put("AcroForm", Val::Dict(form));
                made.insert(self.root(), Val::Dict(root));
            }
        }
    }

    /// The highest number an object of a file with broken tables has.
    fn most(&self) -> i32 {
        self.reached(&BTreeMap::new(), &BTreeSet::new()).keys().map(|id| id.0).max().unwrap_or(1)
    }

    /// Every object there is a way to from the file's root, as `made` has it where it does, and nothing of those `gone`.
    fn reached(&self, made: &BTreeMap<Id, Val>, gone: &BTreeSet<Id>) -> BTreeMap<Id, Val> {
        let mut out: BTreeMap<Id, Val> = BTreeMap::new();
        let mut due = vec![self.root()];
        if let Some(Val::Ref(info)) = self.trailer.get("Info") {
            due.push(*info);
        }
        let meta = self.lock.as_ref().is_none_or(|l| l.meta);
        while let Some(id) = due.pop() {
            if out.contains_key(&id) {
                continue;
            }
            let mut val = made.get(&id).cloned().unwrap_or_else(|| self.object(id).map_or(Val::Null, |o| Val::of(&o)));
            // What the lock left open was read as if it were not.
            if matches!(&val, Val::Stream(d, _) if !meta && d.get("Type") == Some(&name("Metadata"))) {
                val = Val::Null;
            }
            val.refs(&mut |v| {
                if let Val::Ref(id) = v {
                    if gone.contains(id) {
                        *v = Val::Null;
                    } else {
                        due.push(*id);
                    }
                }
            });
            out.insert(id, val);
        }
        out
    }

    /// An object with its number round it.
    fn object_out(lock: Option<&Lock>, id: Id, val: &Val, out: &mut Vec<u8>) {
        out.extend(format!("{} {} obj\n", id.0, id.1).bytes());
        match lock {
            Some(lock) => val.write(out, Some(&|data, stream| lock.shut(id, data, stream))),
            None => val.write(out, None),
        }
        out.extend(b"\nendobj\n");
    }

    fn trailer_of(&self, size: i32, sum: &[u8]) -> Dic {
        let mut dic = Dic::default();
        dic.put("Size", Val::Int(size as i64));
        let root = self.root();
        dic.put("Root", Val::Ref(root));
        for key in ["Info", "Encrypt"] {
            dic.set(key, self.trailer.get(key).cloned());
        }
        let new = Val::Str(md5::compute(sum).0.to_vec());
        let first = match self.trailer.get("ID") {
            Some(Val::Arr(all)) => all.first().cloned(),
            _ => None,
        };
        dic.put("ID", Val::Arr(vec![first.unwrap_or_else(|| new.clone()), new]));
        dic
    }

    /// Whether the file is written anew whole, and not after itself.
    pub fn anew(&self, edits: &Edits) -> bool {
        self.end.is_none() || edits.leaves.iter().any(|l| matches!(l.from, From::Redrawn(..))) || self.gone(edits).next().is_some()
    }

    fn gone<'a>(&'a self, edits: &Edits) -> impl Iterator<Item = usize> + 'a {
        let stay: BTreeSet<usize> = edits.leaves.iter().filter_map(|l| if let From::Page(n) | From::Redrawn(_, n, _) = l.from { Some(n) } else { None }).collect();
        (0..self.len()).filter(move |n| !stay.contains(n))
    }

    /// What is written after the file's own bytes for it to be as `edits` have it. Off the main thread.
    pub fn tail(&self, edits: &Edits, faces: &dyn Faces, how: &How) -> Result<Vec<u8>, Why> {
        guarded(|| self.tail_of(edits, faces, how))
    }

    fn tail_of(&self, edits: &Edits, faces: &dyn Faces, how: &How) -> Result<Vec<u8>, Why> {
        let mut made = self.changes(edits, faces, how)?;
        let start = self.bytes().len() + how.after;
        let mut out = Vec::new();
        if how.after > 0 || !self.bytes().ends_with(b"\n") {
            out.push(b'\n');
        }
        let mut rows: Vec<(Id, usize)> = Vec::new();
        for (id, val) in &made.made {
            rows.push((*id, start + out.len()));
            Self::object_out(self.lock.as_ref(), *id, val, &mut out);
        }
        let Some(end) = &self.end else {
            // A reader looks through a file with broken tables whole, and takes the last it finds of each.
            out.extend(b"trailer\n");
            self.trailer_of(made.next, &out.clone()).write(&mut out, None);
            out.push(b'\n');
            return Ok(out);
        };
        let table = start + out.len();
        if end.stream {
            let id = made.id();
            rows.push((id, table));
            rows.sort();
            let mut dic = self.trailer_of(made.next, &out);
            dic.put("Type", name("XRef"));
            dic.put("Prev", Val::Int(end.table as i64));
            dic.put("W", Val::Arr([1, 4, 2].map(Val::Int).to_vec()));
            dic.put("Index", Val::Arr(runs(&rows).iter().flat_map(|r| [Val::Int(r[0].0 .0 as i64), Val::Int(r.len() as i64)]).collect()));
            let data = rows.iter().flat_map(|((_, g), at)| [&[1][..], &(*at as u32).to_be_bytes(), &(*g as u16).to_be_bytes()].concat()).collect();
            u32::try_from(table).map_err(|_| Why::Broken)?;
            out.extend(format!("{} 0 obj\n", id.0).bytes());
            Val::Stream(dic, data).write(&mut out, None);
            out.extend(b"\nendobj\n");
        } else {
            rows.sort();
            let mut dic = self.trailer_of(made.next, &out);
            dic.put("Prev", Val::Int(end.table as i64));
            table_out(&rows, false, &mut out);
            out.extend(b"trailer\n");
            dic.write(&mut out, None);
            out.push(b'\n');
        }
        out.extend(format!("startxref\n{table}\n%%EOF\n").bytes());
        Ok(out)
    }

    /// The file written anew with only what there is a way to: a page taken out is not in it. Off the main thread.
    pub fn whole(&self, edits: &Edits, faces: &dyn Faces) -> Result<Vec<u8>, Why> {
        self.anew_of(edits, faces, &[], self.crypt.clone().zip(self.lock.clone()))
    }

    /// A file apart from this one: as `edits` have it, and locked as it is said here or open to anyone, whatever this one is locked with. Pages taken out of it are left as `alone` leaves them.
    pub fn apart(&self, edits: &Edits, faces: &dyn Faces, with: Option<&Protect>) -> Result<Vec<u8>, Why> {
        let lock = match with.filter(|w| w.locks()) {
            Some(with) => Some(Lock::new(with).ok_or(Why::Locked)?),
            None => None,
        };
        self.anew_of(edits, faces, if self.gone(edits).next().is_some() { ALONE } else { &[] }, lock)
    }

    /// The same of a page or a few, a file of their own: what the file says of all its pages together, its headings, its names and what is pinned to it, stays behind with them.
    pub fn alone(&self, edits: &Edits, faces: &dyn Faces) -> Result<Vec<u8>, Why> {
        self.anew_of(edits, faces, ALONE, self.crypt.clone().zip(self.lock.clone()))
    }

    /// The fields that stand on pages taken out and nowhere else, which hold what was filled in there.
    fn fields_gone(&self, edits: &Edits) -> BTreeSet<Id> {
        let number = |r: hayro_syntax::object::ObjRef| (r.obj_number, r.gen_number);
        let on = |n: usize| -> Vec<Id> {
            let all = self.pdf.pages().get(n).and_then(|p| p.raw().get::<Array<'_>>("Annots"));
            all.iter().flat_map(|a| a.raw_iter()).filter_map(|v| if let MaybeRef::Ref(r) = v { Some(number(r)) } else { None }).collect()
        };
        let out: BTreeSet<usize> = self.gone(edits).collect();
        let stay: BTreeSet<Id> = (0..self.len()).filter(|n| !out.contains(n)).flat_map(on).collect();
        let mut gone: BTreeSet<Id> = out.into_iter().flat_map(on).filter(|id| !stay.contains(id)).collect();
        // One over them goes once all that is under it has.
        let mut due: Vec<Id> = gone.iter().copied().collect();
        while let Some(id) = due.pop() {
            let Some(up) = self.dict(id).and_then(|d| d.get_ref("Parent")).map(number).filter(|up| !gone.contains(up)) else { continue };
            let kids = self.dict(up).and_then(|d| d.get::<Array<'_>>("Kids"));
            if kids.is_some_and(|k| k.raw_iter().all(|v| matches!(v, MaybeRef::Ref(r) if gone.contains(&number(r))))) {
                gone.insert(up);
                due.push(up);
            }
        }
        gone
    }

    fn anew_of(&self, edits: &Edits, faces: &dyn Faces, less: &[&str], lock: Option<(Dic, Lock)>) -> Result<Vec<u8>, Why> {
        guarded(|| {
            let mut made = self.changes(edits, faces, &How::default())?;
            let mut gone: BTreeSet<Id> = self.gone(edits).filter_map(|n| self.ids[n]).collect();
            gone.extend(self.fields_gone(edits));
            // The kind of lock made here is newer than the format it is written in, which then says so.
            let newer = lock.as_ref().is_some_and(|(d, _)| d.get("R") == Some(&Val::Int(6)));
            if !less.is_empty() || newer {
                let mut root = match made.made.remove(&self.root()) {
                    Some(Val::Dict(root)) => root,
                    _ => self.dict(self.root()).map(|r| Dic::of(&r)).unwrap_or_default(),
                };
                less.iter().for_each(|key| root.cut(key));
                if newer && root.get("Extensions").is_none() {
                    root.put("Extensions", Val::Dict(Dic::new([("ADBE", Val::Dict(Dic::new([("BaseVersion", name("1.7")), ("ExtensionLevel", Val::Int(8))])))])));
                }
                made.made.insert(self.root(), Val::Dict(root));
            }
            let all = self.reached(&made.made, &gone);
            let bytes = self.bytes();
            let head = memchr::memmem::find(&bytes[..bytes.len().min(1024)], b"%PDF-").and_then(|at| bytes.get(at + 5..at + 8)).filter(|v| v[0].is_ascii_digit() && v[1] == b'.' && v[2].is_ascii_digit()).unwrap_or(b"1.7");
            let head = if newer { head.max(b"1.7") } else { head };
            let mut out = [b"%PDF-", head, b"\n%\xe2\xe3\xcf\xd3\n"].concat();
            let mut rows = Vec::new();
            for (id, val) in &all {
                rows.push((*id, out.len()));
                Self::object_out(lock.as_ref().map(|l| &l.1), *id, val, &mut out);
            }
            let size = all.keys().map(|id| id.0).max().unwrap_or(0) + 1;
            let mut dic = self.trailer_of(size, &out);
            dic.set("Encrypt", lock.map(|l| Val::Dict(l.0)));
            let table = out.len();
            table_out(&rows, true, &mut out);
            out.extend(b"trailer\n");
            dic.write(&mut out, None);
            out.extend(format!("\nstartxref\n{table}\n%%EOF\n").bytes());
            Ok(out)
        })
    }
}

/// What a file says of all its pages together, which means nothing of a few of them.
const ALONE: &[&str] = &["Outlines", "StructTreeRoot", "MarkInfo", "Names", "Dests", "PageLabels", "OpenAction", "AA", "Threads", "AF", "PieceInfo", "Metadata"];

/// The writer goes where a stranger's file leads it, in the parser too: one either stops on is a file that cannot be written.
fn guarded(write: impl FnOnce() -> Result<Vec<u8>, Why>) -> Result<Vec<u8>, Why> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(write)).unwrap_or(Err(Why::Broken))
}

/// Objects whose numbers follow one another, together. In a table a number stands once: of two of its generations the last.
fn runs(rows: &[(Id, usize)]) -> Vec<&[(Id, usize)]> {
    rows.chunk_by(|a, b| a.0 .0 + 1 == b.0 .0).collect()
}

/// A table of plain rows, `first` with the one every file's first begins with.
fn table_out(rows: &[(Id, usize)], first: bool, out: &mut Vec<u8>) {
    out.extend(b"xref\n");
    if first {
        out.extend(b"0 1\n0000000000 65535 f\r\n");
    }
    for run in runs(rows) {
        out.extend(format!("{} {}\n", run[0].0 .0, run.len()).bytes());
        for ((_, g), at) in run {
            out.extend(format!("{at:010} {g:05} n\r\n").bytes());
        }
    }
}
