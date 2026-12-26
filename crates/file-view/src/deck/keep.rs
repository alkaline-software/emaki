//! Saving a deck with everything that was in it. The engine reads a
//! package into its model and writes a whole new one from the model, and
//! what it has no place for (macros, SmartArt's data, a chart's workbook,
//! threaded comments, an add-in's parts, the extensions on a shape) would
//! be gone from the file. So its package is never the one saved. The file
//! as it was opened is kept (`Base`), and a save changes in it only what
//! was changed in the deck.
//!
//! For a slide that changed, the engine writes two copies: the slide as it
//! was opened and as it is now. What differs between the two is what was
//! done, and that is put into the slide's own XML (`patch`): a word, an
//! attribute, a shape in or out, the rest left as it stands. A part
//! nobody changed is copied byte for byte.
//!
//! The package made is read again and compared with the deck before it is
//! handed back (`same_words`), so a slide that did not come through is
//! written the engine's way instead.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read as _, Write as _};
use std::sync::Arc;

use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::AutoFit;
use deckcraft_model::{CustomShow, Layout, LayoutId, Master, MediaId, MediaItem, Presentation, Section, Shape, ShapeId, ShapeKind, ShowSettings, Slide, SlideId};
use deckcraft_engine::geom::Size;

use super::chart;
use super::xml::{self, local, Doc, El, Node};
use crate::i18n::t;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_XMLNS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// The prefixes the engine's own XML is written with.
const PREFIXES: [(&str, &str); 3] = [("a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("r", REL), ("p", "http://schemas.openxmlformats.org/presentationml/2006/main")];
/// What stands in a relation's place between the engine's XML and the
/// file's: its type, whether it points outside, and what it points at.
const MARK: char = '\u{1}';
const TOKEN: &str = "studio-media:";

/// Said where the file is not as it was when it was opened: nothing of it
/// is written then, and what is there stays.
fn unread() -> String {
    t("a part of it could not be read").into()
}

/// A package's parts, read as they are asked for.
#[derive(Clone)]
struct Package {
    bytes: Arc<Vec<u8>>,
    /// The parts' names in lower case, since a name's case does not count,
    /// and as they are written.
    names: HashMap<String, String>,
}

impl Package {
    fn open(bytes: Arc<Vec<u8>>) -> Option<Self> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).ok()?;
        let names = zip.file_names().map(|n| (n.trim_start_matches('/').to_lowercase(), n.to_string())).collect();
        Some(Package { bytes, names })
    }

    fn has(&self, name: &str) -> bool {
        self.names.contains_key(&name.to_lowercase())
    }

    fn get(&self, name: &str) -> Option<Vec<u8>> {
        let name = self.names.get(&name.to_lowercase())?;
        let mut zip = zip::ZipArchive::new(Cursor::new(self.bytes.as_slice())).ok()?;
        let mut file = zip.by_name(name).ok()?;
        let mut out = Vec::new();
        file.read_to_end(&mut out).ok()?;
        Some(out)
    }
}

fn rels_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The part a relation's target names, from the part it is in.
fn resolve(from: &str, target: &str) -> String {
    if let Some(whole) = target.strip_prefix('/') {
        return whole.to_string();
    }
    let mut dirs: Vec<&str> = from.split('/').collect();
    dirs.pop();
    for piece in target.split('/') {
        match piece {
            ".." => {
                dirs.pop();
            }
            "." | "" => {}
            piece => dirs.push(piece),
        }
    }
    dirs.join("/")
}

/// `to` as a relation in `from` names it.
fn relative(from: &str, to: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (from.split('/').collect(), to.split('/').collect());
    let same = a.iter().zip(&b).take(a.len().min(b.len()) - 1).take_while(|(x, y)| x == y).count();
    format!("{}{}", "../".repeat(a.len() - 1 - same), b[same..].join("/"))
}

/// A part's relations.
#[derive(Clone)]
struct Rels {
    part: String,
    doc: Doc,
    changed: bool,
}

struct Rel {
    id: String,
    kind: String,
    target: String,
    outside: bool,
}

impl Rels {
    fn none(part: &str) -> Self {
        Rels { part: part.into(), doc: Doc { before: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".into(), root: El::new("Relationships").with("xmlns", REL_XMLNS) }, changed: false }
    }

    fn list(&self) -> Vec<Rel> {
        self.doc
            .root
            .els()
            .filter_map(|e| {
                let outside = e.attr("TargetMode") == Some("External");
                let target = xml::unescape(e.attr("Target")?);
                Some(Rel { id: e.attr("Id")?.into(), kind: e.attr("Type")?.into(), target: if outside { target } else { resolve(&self.part, &target) }, outside })
            })
            .collect()
    }

    /// The first relation of a kind, by the last word of its type, which
    /// is the same in both of the standard's sets of names.
    fn of(&self, kind: &str) -> Option<Rel> {
        self.list().into_iter().find(|r| r.kind.rsplit('/').next() == Some(kind))
    }

    fn by_id(&self, id: &str) -> Option<Rel> {
        self.list().into_iter().find(|r| r.id == id)
    }

    /// The id of a relation to `target`, made where there is none.
    fn to(&mut self, kind: &str, target: &str, outside: bool) -> String {
        let last = |k: &str| k.rsplit('/').next().unwrap_or_default().to_string();
        let have = self.list();
        if let Some(r) = have.iter().find(|r| last(&r.kind) == last(kind) && r.outside == outside && r.target.eq_ignore_ascii_case(target)) {
            return r.id.clone();
        }
        let id = (have.len() + 1..).map(|n| format!("rId{n}")).find(|id| !have.iter().any(|r| r.id.eq_ignore_ascii_case(id))).unwrap_or_default();
        let written = if outside { target.to_string() } else { relative(&self.part, target) };
        let name = match self.doc.root.name.split_once(':') {
            Some((prefix, _)) => format!("{prefix}:Relationship"),
            None => "Relationship".into(),
        };
        let mut el = El::new(&name).with("Id", &id).with("Type", kind).with("Target", xml::escape(&written));
        if outside {
            el.set("TargetMode", "External");
        }
        self.doc.root.children.push(Node::El(el));
        self.changed = true;
        id
    }

    fn drop_id(&mut self, id: &str) {
        self.doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.attr("Id") == Some(id)));
        self.changed = true;
    }

    /// The relation of a kind pointed elsewhere.
    fn turn(&mut self, kind: &str, target: &str) {
        let to = xml::escape(&relative(&self.part, target));
        if let Some(e) = self.doc.root.els_mut().find(|e| e.attr("Type").is_some_and(|k| k.rsplit('/').next() == Some(kind))) {
            e.set("Target", to);
            self.changed = true;
        }
    }
}

/// A slide as the file has it.
#[derive(Clone)]
pub struct SlideBase {
    part: String,
    /// The slide as the engine read it from that part.
    model: Arc<Slide>,
    /// The same slide with its fitted texts at the sizes the part says (`fitted`), which is what a change is told from.
    written: Arc<Slide>,
    /// Shapes whose id in the file is another than in the deck: a slide
    /// made a copy of another has its shapes under ids of their own, and
    /// its part is the other's.
    ids: HashMap<ShapeId, ShapeId>,
}

/// The file a deck was opened from, or last saved as.
#[derive(Clone)]
pub struct Base {
    package: Package,
    presentation: String,
    /// The masters as the deck has them, and their parts.
    pub masters: Vec<Arc<Master>>,
    master_parts: Vec<String>,
    /// The master of the notes and the one of the handouts, and how large their sheet is.
    papers: [Option<Arc<Master>>; 2],
    paper: Size,
    size: Size,
    layouts: HashMap<LayoutId, String>,
    media: HashMap<MediaId, String>,
    slides: HashMap<SlideId, SlideBase>,
    order: Vec<SlideId>,
    sections: Vec<Section>,
    shows: Vec<CustomShow>,
    show: ShowSettings,
    /// What the deck's own part says beyond the standard's words: its guides.
    more: Option<String>,
    /// The slides are spoken of in PowerPoint's later way, which is read
    /// and not written.
    pub old_comments: bool,
    /// Shapes the engine draws as a group and the file has as SmartArt:
    /// words written in one would make it plain shapes.
    pub smart: HashSet<(SlideId, ShapeId)>,
}

/// A drawing of the file's: its object's markup and its ink part.
pub struct Inked {
    pub xml: String,
    pub ink: String,
}

/// A thing on a slide as the file has it, and what it names.
pub struct Own {
    pub xml: String,
    base: Base,
    rels: Rels,
}

impl Own {
    /// The thing as the shared parts make one, with every file it names: what a copy of it is made from. None where one of them is of a kind nobody here knows.
    pub fn piece(&self) -> Option<crate::parts::Piece> {
        let mut parts = Vec::new();
        let mut take = |r: &Rel| -> Option<()> {
            let bytes = Arc::new(self.base.package.get(&r.target)?);
            let part = if r.kind == crate::ink::part::INK_REL {
                crate::parts::Part { id: r.id.clone(), rel: crate::ink::part::INK_REL, kind: crate::ink::part::INK_TYPE, folder: "ink", stem: "ink", ext: "xml", bytes, own: Vec::new() }
            } else if let Some(model) = crate::parts::model3d::part_of(&r.id, &r.kind) {
                crate::parts::Part { bytes, ..model }
            } else {
                self.part(&r.id)?
            };
            parts.push(part);
            Some(())
        };
        let named = |text: &str, r: &Rel| text.contains(&format!("\"{}\"", r.id));
        let all = self.rels.list();
        for r in all.iter().filter(|r| named(&self.xml, r)) {
            if r.outside {
                return None;
            }
            take(r)?;
            // A diagram's drawing is named in its data.
            if r.kind.ends_with("/diagramData") {
                let text = String::from_utf8_lossy(&self.base.package.get(&r.target)?).into_owned();
                for d in all.iter().filter(|d| d.kind.ends_with("/diagramDrawing") && named(&text, d)) {
                    take(d)?;
                }
            }
        }
        Some(crate::parts::Piece { xml: self.xml.clone(), parts, picture: Default::default(), size: (0., 0.), fallback: None })
    }

    /// The bytes of a part it names.
    pub fn bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.base.package.get(&self.rels.by_id(id)?.target)
    }

    /// A part it names, with those that part names itself, as the shared parts read one.
    pub fn part(&self, id: &str) -> Option<crate::parts::Part> {
        fn of(base: &Base, r: &Rel, deep: usize) -> Option<crate::parts::Part> {
            let its = base.package_rels(&r.target);
            let own = if deep > 3 { Vec::new() } else { its.list().iter().filter(|r| !r.outside).filter_map(|r| of(base, r, deep + 1)).collect() };
            crate::parts::diagram::part_of(&r.id, &r.kind, r.target.rsplit('.').next().unwrap_or_default(), base.package.get(&r.target)?, own)
        }
        of(&self.base, &self.rels.by_id(id)?, 0)
    }
}

/// Slides made in this session as copies of others: where each comes from.
pub type Born = HashMap<SlideId, SlideBase>;

const SHAPES: [&str; 5] = ["sp", "pic", "grpSp", "graphicFrame", "cxnSp"];

impl Base {
    /// The file `deck` was just read from. None when its slides cannot be
    /// told apart in it, and then it cannot be written back whole.
    pub fn of(bytes: Arc<Vec<u8>>, deck: &Presentation) -> Option<Base> {
        let package = Package::open(bytes)?;
        let rels = |part: &str| package.get(&rels_of(part)).and_then(|b| xml::parse(&b)).map_or_else(|| Rels::none(part), |doc| Rels { part: part.into(), doc, changed: false });
        let presentation = rels("").of("officeDocument").map(|r| r.target).unwrap_or_else(|| "ppt/presentation.xml".into());
        let doc = xml::parse(&package.get(&presentation)?)?;
        let own = rels(&presentation);
        let listed = |list: &str, item: &str, rels: &Rels, root: &El| -> Vec<String> { root.child(list).map(|l| l.els().filter(|e| e.is(item)).filter_map(|e| rels.by_id(e.spaced("id")?)).map(|r| r.target).filter(|t| package.has(t)).collect()).unwrap_or_default() };

        let mut masters = listed("sldMasterIdLst", "sldMasterId", &own, &doc.root);
        if masters.is_empty() {
            masters = own.list().into_iter().filter(|r| r.kind.ends_with("/slideMaster")).map(|r| r.target).collect();
        }
        let mut layouts = HashMap::new();
        if masters.len() == deck.masters.len() {
            for (part, master) in masters.iter().zip(&deck.masters) {
                let its = rels(part);
                let Some(root) = package.get(part).and_then(|b| xml::parse(&b)) else { continue };
                let mut parts = listed("sldLayoutIdLst", "sldLayoutId", &its, &root.root);
                for r in its.list().into_iter().filter(|r| r.kind.ends_with("/slideLayout")) {
                    if !parts.iter().any(|p| p.eq_ignore_ascii_case(&r.target)) {
                        parts.push(r.target);
                    }
                }
                if parts.len() == master.layouts.len() {
                    layouts.extend(master.layouts.iter().zip(parts).map(|(l, p)| (l.id, p)));
                }
            }
        }

        let parts = listed("sldIdLst", "sldId", &own, &doc.root);
        if parts.len() != deck.slides.len() {
            return None;
        }
        let mut smart = HashSet::new();
        let mut slides = HashMap::new();
        for (part, slide) in parts.into_iter().zip(&deck.slides) {
            let grouped = slide.shapes.iter().any(|s| s.is_group());
            if let Some(root) = grouped.then(|| package.get(&part).and_then(|b| xml::parse(&b))).flatten() {
                let tree = root.root.child("cSld").and_then(|c| c.child("spTree"));
                for s in slide.shapes.iter().filter(|s| s.is_group()) {
                    let id = s.id.0.to_string();
                    if tree.is_some_and(|t| t.els().any(|e| shape_in(e).is_some_and(|e| e.is("graphicFrame") && shape_id(e) == Some(id.as_str())))) {
                        smart.insert((slide.id, s.id));
                    }
                }
            }
            slides.insert(slide.id, SlideBase { part, model: slide.clone(), written: slide.clone(), ids: HashMap::new() });
        }

        // A picture is known by its file's name, and by its bytes where two
        // folders have one of the same name.
        let mut media = HashMap::new();
        for item in deck.media.iter().filter(|m| !m.data.is_empty()) {
            let file = item.name.to_lowercase();
            let same: Vec<&String> = package.names.keys().filter(|n| n.rsplit('/').next() == Some(file.as_str())).collect();
            let part = if let [one] = same.as_slice() { Some(*one) } else { same.into_iter().find(|n| package.get(n).is_some_and(|b| b == *item.data)) };
            // One kept under what was made of it is no picture to be shown (`first_part`).
            let original = |p: &String| package.get(p).is_some_and(|b| deckcraft_pptx::original::unmarked(&b).is_some());
            if let Some(name) = part.filter(|p| !original(p)).and_then(|p| package.names.get(p)) {
                media.insert(item.id, name.trim_start_matches('/').to_string());
            }
        }
        let old_comments = package.get("[Content_Types].xml").is_some_and(|b| String::from_utf8_lossy(&b).contains("presentationml.comments+xml"));
        Some(Base { presentation, masters: deck.masters.clone(), master_parts: masters, papers: [deck.notes_master.clone(), deck.handout_master.clone()], paper: deck.notes_size, size: deck.slide_size, layouts, media, slides, order: deck.slides.iter().map(|s| s.id).collect(), sections: deck.sections.clone(), shows: deck.custom_shows.clone(), show: deck.show.clone(), more: deck.raw_ext.clone(), old_comments, smart, package })
    }

    /// A shape as the file has it: the whole element it stands in, saying itself what its names are, and the slide's relations.
    fn element(&self, born: &Born, slide: SlideId, shape: ShapeId) -> Option<(El, Rels)> {
        let from = self.slides.get(&slide).or_else(|| born.get(&slide))?;
        let root = xml::parse(&self.package.get(&from.part)?)?.root;
        let id = from.ids.get(&shape).copied().unwrap_or(shape).0.to_string();
        let mut el = root.child("cSld")?.child("spTree")?.els().find(|e| shape_in(e).is_some_and(|e| shape_id(e) == Some(id.as_str())))?.clone();
        for (name, value) in root.attrs.iter().filter(|(n, _)| n.starts_with("xmlns")) {
            if el.attr(name).is_none() {
                el.attrs.push((name.clone(), value.clone()));
            }
        }
        Some((el, self.package_rels(&from.part)))
    }

    fn package_rels(&self, part: &str) -> Rels {
        self.package.get(&rels_of(part)).and_then(|b| xml::parse(&b)).map_or_else(|| Rels::none(part), |doc| Rels { part: part.into(), doc, changed: false })
    }

    /// The same as text, with the files it names.
    pub fn own(&self, born: &Born, slide: SlideId, shape: ShapeId) -> Option<Own> {
        let (el, rels) = self.element(born, slide, shape)?;
        let mut xml = String::new();
        el.write(&mut xml);
        Some(Own { xml, base: self.clone(), rels })
    }

    /// A slide of it seen another way than the engine read it, with nothing changed by that (`things::equations`).
    pub fn restand(&mut self, slide: &Arc<Slide>) {
        if let Some(b) = self.slides.get_mut(&slide.id) {
            (b.model, b.written) = (slide.clone(), slide.clone());
        }
    }

    /// Whether a slide's part has an equation in it.
    pub fn has_math(&self, slide: SlideId) -> bool {
        self.slides.get(&slide).and_then(|b| self.package.get(&b.part)).is_some_and(|b| String::from_utf8_lossy(&b).contains("oMath"))
    }

    /// The ink on a slide, by the shapes it is in the deck.
    pub fn inks(&self, born: &Born, slide: SlideId) -> HashMap<ShapeId, Inked> {
        let mut out = HashMap::new();
        let Some(from) = self.slides.get(&slide).or_else(|| born.get(&slide)) else {
            return out;
        };
        let Some(text) = self.package.get(&from.part).and_then(|b| String::from_utf8(b).ok()).filter(|t| t.contains("contentPart")) else {
            return out;
        };
        let rels = self.package_rels(&from.part);
        for held in crate::ink::part::held(&text) {
            let ink = rels.by_id(&held.ink).and_then(|r| String::from_utf8(self.package.get(&r.target)?).ok());
            let (Some(id), Some(ink)) = (held.id.map(ShapeId), ink) else {
                continue;
            };
            let here = from.ids.iter().find(|(_, was)| **was == id).map_or(id, |(now, _)| *now);
            let xml = self.own(born, slide, here).map_or_else(|| text[held.range.clone()].to_string(), |o| o.xml);
            out.insert(here, Inked { xml, ink });
        }
        out
    }

    /// What a slide just made from another is to be written from. `old`
    /// is the slide copied, `new` its copy, whose shapes stand in the
    /// same order.
    pub fn birth(&self, born: &Born, old: &Slide, new: &Slide) -> Option<SlideBase> {
        let from = self.slides.get(&old.id).or_else(|| born.get(&old.id))?;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        deckcraft_model::walk(&old.shapes, &mut |s, _| a.push(s.id));
        deckcraft_model::walk(&new.shapes, &mut |s, _| b.push(s.id));
        let mut ids = from.ids.clone();
        ids.extend(b.into_iter().zip(a).map(|(new, old)| (new, from.ids.get(&old).copied().unwrap_or(old))));
        Some(SlideBase { ids, ..from.clone() })
    }

    /// The file with the deck as it is now in it.
    pub fn write(&self, deck: &Presentation, born: &Born, ext: &str) -> Result<(Vec<u8>, Base), String> {
        let mut plain = HashSet::new();
        for _ in 0..2 {
            let (bytes, base) = Writer::new(self, deck, born)?.write(&plain, ext)?;
            let back = deckcraft_pptx::import(&bytes).map_err(|e| e.to_string())?;
            if back.slides.len() != deck.slides.len() {
                return Err(unread());
            }
            let lost: Vec<SlideId> = deck.slides.iter().zip(&back.slides).filter(|(a, b)| !same_words(a, b)).map(|(a, _)| a.id).collect();
            if lost.is_empty() {
                return Ok((bytes, base));
            }
            plain.extend(lost);
        }
        Err(unread())
    }
}

/// Whether a slide read back from a package is the one meant: its shapes
/// with their words and places, and its notes.
fn same_words(a: &Slide, b: &Slide) -> bool {
    fn all(shapes: &[Shape], out: &mut Vec<String>) {
        deckcraft_model::walk(shapes, &mut |s, _| {
            if s.is_group() {
                return;
            }
            let words = match &s.kind {
                ShapeKind::Table(t) => t.rows.iter().flat_map(|r| &r.cells).map(|c| c.text.text()).collect::<Vec<_>>().join("\t"),
                _ => s.text.as_ref().map(|t| t.text()).unwrap_or_default(),
            };
            let at = s.xfrm.map(|x| [x.x, x.y, x.w, x.h].map(|v| (v * 10.).round() as i64));
            out.push(format!("{words}|{at:?}"));
        });
    }
    let (mut x, mut y) = (Vec::new(), Vec::new());
    // What was made here of another program's is read back as what the engine has for it: a diagram as a group, an equation as its words.
    let made = |n: usize| a.shapes.len() == b.shapes.len() && matches!(&a.shapes[n].kind, ShapeKind::Opaque { xml, .. } if xml.contains("\"studio:"));
    for (shapes, out) in [(&a.shapes, &mut x), (&b.shapes, &mut y)] {
        for (n, s) in shapes.iter().enumerate().filter(|(n, _)| !made(*n)) {
            out.push(n.to_string());
            all(std::slice::from_ref(s), out);
        }
    }
    x == y && a.hidden == b.hidden && a.notes.text().trim_end() == b.notes.text().trim_end()
}

/// What a relation of the engine's XML points at that is made anew in the
/// file: a chart, mostly.
struct Made {
    kind: String,
    name: String,
    bytes: Vec<u8>,
}

struct Writer<'a> {
    base: &'a Base,
    deck: &'a Presentation,
    born: &'a Born,
    /// Parts written or written again, by name.
    parts: BTreeMap<String, Vec<u8>>,
    /// The list of what kind each part is, as it was and as it is to be.
    listed: Doc,
    types: Doc,
    media: HashMap<MediaId, String>,
    made: HashMap<String, Made>,
    /// Where each slide of the deck is in the file, and each layout.
    slide_parts: HashMap<SlideId, String>,
    layouts: HashMap<LayoutId, String>,
    /// The parts of the masters it has now, in their order.
    master_parts: Vec<String>,
}

impl<'a> Writer<'a> {
    fn new(base: &'a Base, deck: &'a Presentation, born: &'a Born) -> Result<Self, String> {
        let types = base.package.get("[Content_Types].xml").and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        Ok(Writer { base, deck, born, parts: BTreeMap::new(), listed: types.clone(), types, media: base.media.clone(), made: HashMap::new(), slide_parts: HashMap::new(), layouts: base.layouts.clone(), master_parts: base.master_parts.clone() })
    }

    fn part(&self, name: &str) -> Option<Vec<u8>> {
        self.parts.get(name).cloned().or_else(|| self.base.package.get(name))
    }

    fn rels(&self, part: &str) -> Rels {
        self.part(&rels_of(part)).and_then(|b| xml::parse(&b)).map_or_else(|| Rels::none(part), |doc| Rels { part: part.into(), doc, changed: false })
    }

    fn put_rels(&mut self, rels: &Rels) {
        if rels.changed {
            self.parts.insert(rels_of(&rels.part), rels.doc.text().into_bytes());
        }
    }

    /// A name no part has: `like` with the first free number in it.
    fn free(&self, dir: &str, stem: &str, ext: &str) -> String {
        (1..).map(|n| format!("{dir}/{stem}{n}.{ext}")).find(|n| !self.base.package.has(n) && !self.parts.contains_key(n)).unwrap_or_default()
    }

    fn type_of(&self, part: &str) -> Option<String> {
        let (path, ext) = (format!("/{part}").to_lowercase(), part.rsplit('.').next().unwrap_or_default().to_lowercase());
        let find = |tag: &str, key: &str, want: &str| self.types.root.els().find(|e| e.is(tag) && e.attr(key).is_some_and(|v| v.to_lowercase() == want)).and_then(|e| e.attr("ContentType")).map(str::to_string);
        find("Override", "PartName", &path).or_else(|| find("Default", "Extension", &ext))
    }

    fn say_type(&mut self, part: &str, kind: &str) {
        if self.type_of(part).as_deref() == Some(kind) {
            return;
        }
        let prefix = self.types.root.name.split_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default();
        let el = El::new(&format!("{prefix}Override")).with("PartName", format!("/{part}")).with("ContentType", kind);
        self.types.root.children.push(Node::El(el));
    }

    fn write(mut self, plain: &HashSet<SlideId>, ext: &str) -> Result<(Vec<u8>, Base), String> {
        let base = self.base;
        // What each slide is written from, and which are to be written.
        let from = |s: &Slide| base.slides.get(&s.id).or_else(|| self.born.get(&s.id));
        let changed: Vec<Arc<Slide>> = self.deck.slides.iter().filter(|s| base.slides.get(&s.id).is_none_or(|b| !Arc::ptr_eq(&b.model, s) && *b.model != ***s)).cloned().collect();
        let bases: Vec<Option<SlideBase>> = changed.iter().map(|s| from(s).cloned()).collect();

        for s in &self.deck.slides {
            let part = match base.slides.get(&s.id) {
                Some(b) => b.part.clone(),
                None => {
                    let dir = base.slides.values().next().and_then(|b| b.part.rsplit_once('/')).map_or("ppt/slides", |(d, _)| d).to_string();
                    let taken: HashSet<&String> = self.slide_parts.values().collect();
                    (1..).map(|n| format!("{dir}/slide{n}.xml")).find(|n| !base.package.has(n) && !taken.contains(n)).unwrap_or_default()
                }
            };
            self.slide_parts.insert(s.id, part);
        }

        // A slide may have a layout made since.
        self.masters()?;
        self.papers()?;
        let engine = Engine::write(self.deck, &changed, &bases)?;
        let mut slides = base.slides.clone();
        for (k, (slide, was)) in changed.iter().zip(&bases).enumerate() {
            let part = self.slide_parts[&slide.id].clone();
            let is_new = !base.slides.contains_key(&slide.id);
            if let (true, Some(was)) = (is_new, was) {
                self.copy_part(&was.part, &part, &mut HashMap::new());
            }
            self.slide(&engine, k, slide, was.as_ref(), &part, plain.contains(&slide.id))?;
            slides.insert(slide.id, SlideBase { part, model: slide.clone(), written: Arc::new(fitted(self.deck, slide, was.as_ref())), ids: was.as_ref().map(|w| w.ids.clone()).unwrap_or_default() });
        }
        slides.retain(|id, _| self.deck.slide_index(*id).is_some());
        self.presentation()?;
        self.kind(ext)?;

        let bytes = self.zip()?;
        let package = Package::open(Arc::new(bytes.clone())).ok_or_else(unread)?;
        let smart = base.smart.iter().filter(|(slide, _)| slides.contains_key(slide)).copied().collect();
        let next = Base { package, presentation: base.presentation.clone(), masters: self.deck.masters.clone(), master_parts: self.master_parts, papers: [self.deck.notes_master.clone(), self.deck.handout_master.clone()], paper: self.deck.notes_size, size: self.deck.slide_size, layouts: self.layouts.into_iter().filter(|(id, _)| self.deck.layout(*id).is_some()).collect(), media: self.media, slides, order: self.deck.slides.iter().map(|s| s.id).collect(), sections: self.deck.sections.clone(), shows: self.deck.custom_shows.clone(), show: self.deck.show.clone(), more: self.deck.raw_ext.clone(), old_comments: base.old_comments, smart };
        Ok((bytes, next))
    }

    /// A part under another name, with what is its own (its notes, its
    /// charts) copied beside it and what is shared left shared.
    fn copy_part(&mut self, old: &str, new: &str, done: &mut HashMap<String, String>) {
        done.insert(old.to_lowercase(), new.to_string());
        let (Some(bytes), was) = (self.part(old), self.rels(old)) else { return };
        self.parts.insert(new.to_string(), bytes);
        if let Some(kind) = self.type_of(old) {
            self.say_type(new, &kind);
        }
        if was.list().is_empty() {
            return;
        }
        let mut rels = Rels { part: new.to_string(), doc: was.doc.clone(), changed: true };
        for r in was.list().into_iter().filter(|r| !r.outside) {
            let shared = matches!(r.kind.rsplit('/').next(), Some("slideLayout" | "slideMaster" | "notesMaster" | "theme" | "image" | "media" | "video" | "audio" | "slide" | "hdphoto"));
            let target = match done.get(&r.target.to_lowercase()) {
                Some(to) => to.clone(),
                None if shared || self.part(&r.target).is_none() => r.target.clone(),
                None => {
                    let (dir, file) = r.target.rsplit_once('/').unwrap_or(("ppt", &r.target));
                    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, "xml"));
                    let to = self.free(dir, stem.trim_end_matches(|c: char| c.is_ascii_digit()), ext);
                    self.copy_part(&r.target, &to, done);
                    to
                }
            };
            let written = xml::escape(&relative(new, &target));
            if let Some(e) = rels.doc.root.els_mut().find(|e| e.attr("Id") == Some(r.id.as_str())) {
                e.set("Target", written);
            }
        }
        self.put_rels(&rels);
    }

    fn slide(&mut self, engine: &Engine, k: usize, slide: &Slide, was: Option<&SlideBase>, part: &str, plain: bool) -> Result<(), String> {
        let mut now = engine.slide(2 * k + 1, &mut self.made).ok_or_else(unread)?;
        let mut rels = self.rels(part);
        let layout = self.layouts.get(&slide.layout).cloned();
        let mut same = false;
        let doc = match was {
            Some(was) => {
                if was.model.layout != slide.layout {
                    rels.turn("slideLayout", &layout.ok_or_else(unread)?);
                }
                let own = self.part(part).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
                let before = engine.slide(2 * k, &mut self.made).ok_or_else(unread)?;
                if !plain {
                    self.charts(slide, was, &own.root, &before.root, &mut now.root, &rels)?;
                }
                let root = if plain { now.root.clone() } else { patch(&own.root, &before.root, &now.root) };
                same = root == own.root;
                Doc { root, before: own.before }
            }
            None => {
                rels.to(&format!("{REL}/slideLayout"), &layout.ok_or_else(unread)?, false);
                self.say_type(part, "application/vnd.openxmlformats-officedocument.presentationml.slide+xml");
                now
            }
        };
        // What was done to it may all be in another part: its notes, a chart.
        if !same {
            let doc = self.settle(doc, &mut rels);
            self.parts.insert(part.to_string(), doc.text().into_bytes());
        }
        if was.is_none_or(|w| w.model.notes != slide.notes) {
            self.notes(engine, k, was, part, &mut rels)?;
        }
        if was.map_or(&[][..], |w| &w.model.comments) != &slide.comments[..] {
            // A deck keeps the kind of comments it has, and one with none has what PowerPoint writes now.
            if self.base.old_comments {
                self.said(slide, &mut rels)?;
            } else {
                self.threads(slide, was.filter(|_| self.base.slides.contains_key(&slide.id)), part, &mut rels)?;
            }
        }
        self.put_rels(&rels);
        Ok(())
    }

    /// Each chart that has a part in the file is changed in that part, and
    /// stays the slide's by the relation it has: a new part would have none
    /// of its looks, and no workbook.
    fn charts(&mut self, slide: &Slide, was: &SlideBase, own: &El, before: &El, now: &mut El, rels: &Rels) -> Result<(), String> {
        fn of(slide: &Slide) -> Vec<(ShapeId, deckcraft_model::Chart)> {
            let mut out = Vec::new();
            deckcraft_model::walk(&slide.shapes, &mut |s, _| {
                if let ShapeKind::Chart(c) = &s.kind {
                    out.push((s.id, (**c).clone()));
                }
            });
            out
        }
        let to = of(&named_as(slide, Some(&was.ids)));
        if to.is_empty() {
            return Ok(());
        }
        let from = of(&named_as(&was.model, Some(&was.ids)));
        let mut done: HashSet<String> = HashSet::new();
        for (id, chart) in to {
            let Some((_, old)) = from.iter().find(|(x, _)| *x == id) else { continue };
            let id = id.0.to_string();
            let mark = |root: &El| chart_in(root, &id).and_then(|c| c.spaced("id").map(str::to_string));
            let (Some(rel), Some(first)) = (mark(own).and_then(|r| rels.by_id(&r)), mark(before)) else { continue };
            // One part drawn twice is one chart, and is given a part of its
            // own once one of the two is changed.
            if rel.outside || !done.insert(rel.target.to_lowercase()) {
                continue;
            }
            if !chart::alike(old, &chart) {
                let Some(text) = self.part(&rel.target).and_then(|b| String::from_utf8(b).ok()) else { continue };
                let text = text.trim_start_matches('\u{feff}');
                let Some(mut new) = chart::patched(text, old, &chart).or_else(|| chart::anew(text, &chart)) else { continue };
                let mut its = self.rels(&rel.target);
                if old.categories != chart.categories || old.series.len() != chart.series.len() || old.series.iter().zip(&chart.series).any(|(a, b)| a.name != b.name || a.values != b.values) {
                    let sheet = its.of("package").filter(|r| !r.outside && self.part(&r.target).is_some());
                    let bytes = sheet.as_ref().and_then(|r| self.part(&r.target));
                    match (sheet, chart::book(Some(text), &new, bytes.as_deref())) {
                        (Some(sheet), Some(book)) => {
                            self.parts.insert(sheet.target, book);
                        }
                        (None, Some(book)) => new = self.with_book(new, book, &mut its),
                        (_, None) => new = chart::tied(&new, None).unwrap_or(new),
                    }
                }
                self.put_rels(&its);
                self.parts.insert(rel.target, new.into_bytes());
            }
            now.each_mut(&mut |e| {
                if e.is("graphicFrame") && shape_id(e) == Some(id.as_str()) {
                    e.each_mut(&mut |c| {
                        if c.is("chart") && c.spaced("id").is_some() {
                            c.set("r:id", first.clone());
                        }
                    });
                }
            });
        }
        Ok(())
    }

    /// A chart's part given a workbook of its own, so its data can be
    /// edited in PowerPoint.
    fn with_book(&mut self, part: String, book: Vec<u8>, its: &mut Rels) -> String {
        let name = self.free("ppt/embeddings", "Microsoft_Excel_Sheet", "xlsx");
        let id = its.to(&format!("{REL}/package"), &name, false);
        let Some(tied) = chart::tied(&part, Some(&id)) else { return part };
        self.say_type(&name, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
        self.parts.insert(name, book);
        tied
    }

    /// The engine's marks turned into the part's own relations, and the
    /// prefixes it writes with said where the part does not have them.
    fn settle(&mut self, mut doc: Doc, rels: &mut Rels) -> Doc {
        // The relations' prefix, in a part that calls it something else.
        let spaces: Vec<(String, String)> = doc.root.attrs.iter().filter(|(n, _)| n.starts_with("xmlns:")).cloned().collect();
        for (prefix, uri) in PREFIXES {
            if !spaces.iter().any(|(n, _)| *n == format!("xmlns:{prefix}")) {
                doc.root.set(&format!("xmlns:{prefix}"), uri);
            }
        }
        let mut marks = Vec::new();
        doc.root.each(&mut |e| marks.extend(e.attrs.iter().filter(|(_, v)| v.starts_with(MARK)).map(|(_, v)| v.clone())));
        let ids: HashMap<String, String> = marks.into_iter().map(|m| (m.clone(), self.relation(&m, rels))).collect();
        doc.root.each_mut(&mut |e| {
            for (_, v) in e.attrs.iter_mut() {
                if let Some(id) = ids.get(v) {
                    *v = id.clone();
                }
            }
            // A picture nothing has the bytes of is said to be none: named
            // by nothing, it is a file PowerPoint asks to repair.
            e.attrs.retain(|(n, v)| !(v.is_empty() && matches!(n.as_str(), "r:embed" | "r:link")));
        });
        doc.root.each_mut(&mut |e| {
            // A slide seen small on another names it by the number the deck has it by, which the picture beside it names by its part.
            if e.is("AlternateContent") {
                let to = e.find("hlinkClick").and_then(|l| l.spaced("id").map(str::to_string)).and_then(|id| rels.by_id(&id)).and_then(|r| self.slide_number(&r.target));
                if let Some(n) = to {
                    e.each_mut(&mut |z| {
                        if z.is("sldZmObj") {
                            z.set("sldId", n.clone());
                        }
                    });
                }
            }
        });
        doc
    }

    /// The number a slide is known by in the deck, by its part: the one it has, or the one it will be given.
    fn slide_number(&self, part: &str) -> Option<String> {
        let name = &self.base.presentation;
        let doc = self.part(name).and_then(|b| xml::parse(&b))?;
        let rels = self.rels(name);
        let old: Vec<(u64, String)> = doc.root.child("sldIdLst").map(|l| l.els().filter_map(|e| Some((e.attr("id")?.parse().ok()?, rels.by_id(e.spaced("id")?)?.target))).collect()).unwrap_or_default();
        if let Some((n, _)) = old.iter().find(|(_, t)| t.eq_ignore_ascii_case(part)) {
            return Some(n.to_string());
        }
        let most = old.iter().map(|o| o.0).max().unwrap_or(255).max(255);
        let new = self.deck.slides.iter().filter_map(|s| self.slide_parts.get(&s.id)).filter(|p| !old.iter().any(|(_, t)| t.eq_ignore_ascii_case(p))).position(|p| p.eq_ignore_ascii_case(part))?;
        Some((most + 1 + new as u64).to_string())
    }

    fn relation(&mut self, mark: &str, rels: &mut Rels) -> String {
        let mut pieces = mark.split(MARK).skip(1);
        let (kind, outside, what) = (pieces.next().unwrap_or_default().to_string(), pieces.next() == Some("1"), pieces.next().unwrap_or_default().to_string());
        if outside {
            return rels.to(&kind, &what, true);
        }
        let target = match what.split_at(what.len().min(2)) {
            ("m:", id) if kind.ends_with("/hdphoto") => id.parse().ok().and_then(|id| self.first_part(MediaId(id), rels)),
            ("m:", id) => id.parse().ok().and_then(|id| self.naming_part(MediaId(id), rels).or_else(|| self.media_part(MediaId(id)))),
            ("s:", id) => id.parse().ok().and_then(|id| self.slide_parts.get(&SlideId(id)).cloned()),
            _ => self.made.get(&what).map(|m| (m.kind.clone(), m.name.clone(), m.bytes.clone())).map(|(kind, name, bytes)| {
                let (dir, file) = name.rsplit_once('/').unwrap_or(("ppt", &name));
                let (stem, ext) = file.rsplit_once('.').unwrap_or((file, "xml"));
                let part = self.free(dir, stem.trim_end_matches(|c: char| c.is_ascii_digit()), ext);
                self.say_type(&part, &kind);
                self.parts.insert(part.clone(), bytes);
                if part.contains("/charts/") {
                    self.booked(&part);
                }
                part
            }),
        };
        match target {
            Some(target) => rels.to(&kind, &target, false),
            None => String::new(),
        }
    }

    /// A chart new to the file is given its workbook.
    fn booked(&mut self, part: &str) {
        let Some(text) = self.parts.get(part).and_then(|b| String::from_utf8(b.clone()).ok()) else { return };
        let Some(book) = chart::book(None, &text, None) else { return };
        let mut its = Rels::none(part);
        let text = self.with_book(text, book, &mut its);
        self.put_rels(&its);
        self.parts.insert(part.to_string(), text.into_bytes());
    }

    fn media_part(&mut self, id: MediaId) -> Option<String> {
        if let Some(part) = self.media.get(&id) {
            return Some(part.clone());
        }
        let item = self.deck.media(id).filter(|m| !m.data.is_empty())?;
        // The same picture under another number has a part already.
        let like = self.deck.media.iter().filter(|m| m.id != id && m.data.len() == item.data.len() && m.data == item.data).find_map(|m| self.media.get(&m.id).cloned());
        if let Some(part) = like {
            self.media.insert(id, part.clone());
            return Some(part);
        }
        let ext = item.name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).filter(|e| (2..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()));
        let ext = match item.content_type.as_str() {
            "image/png" => "png".to_string(),
            "image/jpeg" => "jpeg".into(),
            "image/gif" => "gif".into(),
            "image/svg+xml" => "svg".into(),
            kind => ext.unwrap_or_else(|| kind.rsplit('/').next().unwrap_or("bin").into()),
        };
        // A file kept whole within the deck stands where Office keeps one.
        let part = match item.content_type.as_str() {
            k if k.starts_with("application/") => self.free("ppt/embeddings", if k.ends_with(".oleObject") { "oleObject" } else { "Microsoft_Office_File" }, &ext),
            k => self.free("ppt/media", if k.starts_with("image/") { "image" } else { "media" }, &ext),
        };
        let kind = if item.content_type.contains('/') { item.content_type.clone() } else { "application/octet-stream".into() };
        self.say_type(&part, &kind);
        self.parts.insert(part.clone(), item.data.as_ref().clone());
        self.media.insert(id, part.clone());
        Some(part)
    }

    /// A picture as it came, beside what was made of it. It is a part of its own: PowerPoint takes one that is named as both for broken, and gives two alike one part as it saves, so it has a mark (`original.rs` of the engine's).
    fn first_part(&mut self, id: MediaId, rels: &Rels) -> Option<String> {
        let item = self.deck.media(id).filter(|m| !m.data.is_empty())?;
        let marked = deckcraft_pptx::original::marked(&item.data);
        let had = rels.list().into_iter().filter(|r| r.kind.ends_with("/hdphoto")).map(|r| r.target).find(|t| self.part(t).is_some_and(|b| b == marked));
        if had.is_some() {
            return had;
        }
        let ext = if item.content_type == "image/jpeg" { "jpeg" } else { "png" };
        let part = self.free("ppt/media", "hdphoto", ext);
        self.say_type(&part, &item.content_type);
        self.parts.insert(part.clone(), marked);
        Some(part)
    }

    /// A part made here that names others: a diagram's data its drawing, by the slide's relation to it (`studio:<number>:<kind>`), and a diagram's pictures by its own (`studio-own:`).
    fn naming_part(&mut self, id: MediaId, rels: &mut Rels) -> Option<String> {
        let item = self.deck.media(id).filter(|m| m.content_type.ends_with("+xml") && m.content_type.starts_with("application/"))?;
        let (stem, kind) = (item.name.split_once('.').map_or("data", |n| n.0).trim_end_matches(|c: char| c.is_ascii_digit()).to_string(), item.content_type.clone());
        let mut text = String::from_utf8(item.data.as_ref().clone()).ok()?;
        let part = self.free(if kind == crate::ink::part::INK_TYPE { "ppt/ink" } else { "ppt/diagrams" }, &stem, "xml");
        self.say_type(&part, &kind);
        // Its name is taken before the next is looked for.
        self.parts.insert(part.clone(), Vec::new());
        let mut its = Rels::none(&part);
        let named: HashSet<String> = text.split('"').filter(|v| v.starts_with("studio:") || v.starts_with("studio-own:")).map(str::to_string).collect();
        let mut named: Vec<String> = named.into_iter().collect();
        named.sort();
        for name in named {
            let Some((file, kind)) = name.split_once(':').and_then(|(_, f)| f.split_once(':')) else { continue };
            let mark = format!("{MARK}{kind}{MARK}0{MARK}m:{file}");
            let to = if name.starts_with("studio-own:") { self.relation(&mark, &mut its) } else { self.relation(&mark, rels) };
            text = text.replace(&format!("\"{name}\""), &format!("\"{to}\""));
        }
        self.put_rels(&its);
        self.parts.insert(part.clone(), text.into_bytes());
        Some(part)
    }

    /// A slide's notes, changed or there for the first time.
    fn notes(&mut self, engine: &Engine, k: usize, was: Option<&SlideBase>, slide_part: &str, rels: &mut Rels) -> Result<(), String> {
        let now = engine.notes(2 * k + 1, &mut self.made);
        if let Some(part) = rels.of("notesSlide").map(|r| r.target) {
            let mut doc = self.part(&part).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
            let before = was.and_then(|_| engine.notes(2 * k, &mut self.made));
            fn words(doc: &Doc) -> Option<&El> {
                doc.root.child("cSld")?.child("spTree")?.els().find(|e| is_notes(e))?.child("txBody")
            }
            let (e, n) = (before.as_ref().and_then(words), now.as_ref().and_then(words));
            let mut its = self.rels(&part);
            let body = doc.root.child_mut("cSld").and_then(|c| c.child_mut("spTree")).and_then(|t| t.els_mut().find(|e| is_notes(e))).and_then(|s| s.child_mut("txBody")).ok_or_else(unread)?;
            match (e, n) {
                (Some(e), Some(n)) => *body = patch(body, e, n),
                (_, n) => {
                    body.children.retain(|c| !matches!(c, Node::El(e) if e.is("p")));
                    match n {
                        Some(n) => body.children.extend(n.els().filter(|e| e.is("p")).cloned().map(Node::El)),
                        None => body.children.push(Node::El(El { name: "a:p".into(), attrs: vec![("xmlns:a".into(), PREFIXES[0].1.into())], children: vec![] })),
                    }
                }
            }
            let doc = self.settle(doc, &mut its);
            self.parts.insert(part, doc.text().into_bytes());
            self.put_rels(&its);
            return Ok(());
        }
        let Some(now) = now else { return Ok(()) };
        let part = self.free("ppt/notesSlides", "notesSlide", "xml");
        let mut its = Rels::none(&part);
        let master = self.notes_master(engine)?;
        its.to(&format!("{REL}/notesMaster"), &master, false);
        its.to(&format!("{REL}/slide"), slide_part, false);
        let doc = self.settle(now, &mut its);
        self.say_type(&part, "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml");
        self.parts.insert(part.clone(), doc.text().into_bytes());
        self.put_rels(&its);
        rels.to(&format!("{REL}/notesSlide"), &part, false);
        Ok(())
    }

    /// What is said about a slide, in a part of its own, and who said it in
    /// the deck's. An answer is told by the one it answers.
    fn said(&mut self, slide: &Slide, rels: &mut Rels) -> Result<(), String> {
        const KIND: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
        const P15: &str = "http://schemas.microsoft.com/office/powerpoint/2012/main";
        let had = rels.of("comments");
        if slide.comments.is_empty() {
            if let Some(r) = had {
                rels.drop_id(&r.id);
            }
            return Ok(());
        }
        let name = self.base.presentation.clone();
        let mut own = self.rels(&name);
        let people = match own.of("commentAuthors") {
            Some(r) => r.target,
            None => {
                let part = self.free("ppt", "commentAuthors", "xml");
                self.say_type(&part, &format!("{KIND}commentAuthors+xml"));
                own.to(&format!("{REL}/commentAuthors"), &part, false);
                self.put_rels(&own);
                self.parts.insert(part.clone(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:cmAuthorLst xmlns:a=\"{}\" xmlns:r=\"{REL}\" xmlns:p=\"{}\"/>", PREFIXES[0].1, PREFIXES.iter().find(|p| p.0 == "p").map_or("", |p| p.1)).into_bytes());
                part
            }
        };
        let mut who = self.part(&people).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        let p = prefix_of(&who.root);
        let mut list = El { name: "p:cmLst".into(), attrs: Vec::new(), children: Vec::new() };
        for (prefix, uri) in PREFIXES.iter().filter(|x| ["a", "r", "p"].contains(&x.0)) {
            list.set(&format!("xmlns:{prefix}"), *uri);
        }
        // The numbers go on from the last each person has had.
        let mut one = |c: &deckcraft_model::Comment, to: Option<(String, String)>| {
            let author = if c.author.is_empty() { t("Author").to_string() } else { c.author.clone() };
            let is = |e: &El| e.attr("name").map(xml::unescape).as_deref() == Some(author.as_str());
            if !who.root.els().any(is) {
                let id = who.root.els().filter_map(|e| e.attr("id")?.parse::<u32>().ok()).max().map_or(0, |n| n + 1);
                let short: String = if c.initials.is_empty() { author.chars().take(1).collect() } else { c.initials.clone() };
                who.root.children.push(Node::El(El::new(&format!("{p}cmAuthor")).with("id", id.to_string()).with("name", xml::escape(&author)).with("initials", xml::escape(&short)).with("lastIdx", "0").with("clrIdx", id.to_string())));
            }
            let Some(person) = who.root.els_mut().find(|e| is(e)) else { return (String::new(), String::new()) };
            let idx = (person.attr("lastIdx").and_then(|n| n.parse::<u32>().ok()).unwrap_or(0) + 1).to_string();
            person.set("lastIdx", idx.clone());
            let id = person.attr("id").unwrap_or("0").to_string();
            let day = c.date.as_str();
            let pos = |v: f64| format!("{}", (v * 8.).round().clamp(0., 1e9) as i64);
            let mut el = El::new("p:cm").with("authorId", id.clone());
            if !day.is_empty() {
                el.set("dt", xml::escape(day));
            }
            el.set("idx", idx.clone());
            el.children.push(Node::El(El::new("p:pos").with("x", pos(c.x)).with("y", pos(c.y))));
            el.children.push(Node::El(El { name: "p:text".into(), attrs: Vec::new(), children: vec![Node::Raw(xml::escape(&c.text))] }));
            let parent = to.map(|(a, n)| Node::El(El::new("p15:parentCm").with("authorId", a).with("idx", n)));
            let thread = El { name: "p15:threadingInfo".into(), attrs: vec![("xmlns:p15".into(), P15.into()), ("timeZoneBias".into(), "0".into())], children: parent.into_iter().collect() };
            let ext = El { name: "p:ext".into(), attrs: vec![("uri".into(), "{C676402C-5697-4E1C-873F-D02D1690AC5C}".into())], children: vec![Node::El(thread)] };
            el.children.push(Node::El(El { name: "p:extLst".into(), attrs: Vec::new(), children: vec![Node::El(ext)] }));
            list.children.push(Node::El(el));
            (id, idx)
        };
        for c in &slide.comments {
            let first = one(c, None);
            for answer in &c.replies {
                one(answer, Some(first.clone()));
            }
        }
        let part = match had {
            Some(r) => r.target,
            None => {
                let part = self.free("ppt/comments", "comment", "xml");
                self.say_type(&part, &format!("{KIND}comments+xml"));
                rels.to(&format!("{REL}/comments"), &part, false);
                part
            }
        };
        self.parts.insert(people, who.text().into_bytes());
        self.parts.insert(part, Doc { root: list, before: who.before }.text().into_bytes());
        Ok(())
    }

    /// What is said about a slide as PowerPoint writes it now, each with its answers in it and whether it is settled. What the part has of those that stay is left as it is: who is named in them, the shape they are of.
    fn threads(&mut self, slide: &Slide, was: Option<&SlideBase>, part: &str, rels: &mut Rels) -> Result<(), String> {
        const KIND: &str = "application/vnd.ms-powerpoint.";
        const TO: &str = "http://schemas.microsoft.com/office/2018/10/relationships";
        const P188: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
        let had = rels.of("comments");
        if slide.comments.is_empty() || was.is_none() {
            if let Some(r) = &had {
                rels.drop_id(&r.id);
            }
            if slide.comments.is_empty() {
                return Ok(());
            }
        }
        let had = had.filter(|_| was.is_some());
        let blank = |tag: &str| {
            let mut root = El::new(tag).with("xmlns:p188", P188);
            for (prefix, uri) in PREFIXES.iter().filter(|x| ["a", "r"].contains(&x.0)) {
                root.set(&format!("xmlns:{prefix}"), *uri);
            }
            Doc { root, before: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".into() }
        };
        let mut own = self.rels(&self.base.presentation.clone());
        let (people, mut who) = match own.of("authors").and_then(|r| Some((r.target.clone(), xml::parse(&self.part(&r.target)?)?))) {
            Some(has) => has,
            None => {
                let part = if self.base.package.has("ppt/authors.xml") { self.free("ppt", "authors", "xml") } else { "ppt/authors.xml".to_string() };
                self.say_type(&part, &format!("{KIND}authors+xml"));
                own.to(&format!("{TO}/authors"), &part, false);
                self.put_rels(&own);
                (part, blank("p188:authorLst"))
            }
        };
        // Parts written by others may name them with another prefix, or none.
        let named = |root: &El, tag: &str| format!("{}{tag}", prefix_of(root));
        let mut made = 0;
        let mut author = |c: &deckcraft_model::Comment| -> String {
            let name = if c.author.is_empty() { t("Author").to_string() } else { c.author.clone() };
            if let Some(id) = who.root.els().find(|e| e.attr("name").map(xml::unescape).as_deref() == Some(name.as_str())).and_then(|e| e.attr("id")) {
                return id.to_string();
            }
            made += 1;
            let id = number(made);
            let short: String = if c.initials.is_empty() { name.chars().take(1).collect() } else { c.initials.clone() };
            let tag = named(&who.root, "author");
            who.root.children.push(Node::El(El::new(&tag).with("id", id.clone()).with("name", xml::escape(&name)).with("initials", xml::escape(&short)).with("userId", xml::escape(&name)).with("providerId", "None")));
            id
        };
        let old = had.as_ref().and_then(|r| xml::parse(&self.part(&r.target)?));
        let before: &[deckcraft_model::Comment] = was.map_or(&[], |w| &w.model.comments);
        let mut doc = old.filter(|d| d.root.els().filter(|e| e.is("cm")).count() == before.len()).unwrap_or_else(|| blank("p188:cmLst"));
        let has: Vec<El> = doc.root.els().filter(|e| e.is("cm")).cloned().collect();
        let p = prefix_of(&doc.root);
        let mut n = 100;
        let mut words = |tag: &str, c: &deckcraft_model::Comment, id: String| {
            n += 1;
            let mut el = El::new(&format!("{p}{tag}")).with("id", number(n)).with("authorId", id);
            el.set("created", xml::escape(if c.date.is_empty() { "2000-01-01T00:00:00.000" } else { c.date.trim_end_matches('Z') }));
            let lines: String = c.text.split('\n').map(|l| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", xml::escape(l))).collect();
            el.children.push(Node::Raw(format!("<{p}txBody xmlns:a=\"{}\"><a:bodyPr/><a:lstStyle/>{lines}</{p}txBody>", PREFIXES.iter().find(|x| x.0 == "a").map_or("", |x| x.1))));
            el
        };
        let same = |a: &deckcraft_model::Comment, b: &deckcraft_model::Comment| (&a.author, &a.date, &a.text) == (&b.author, &b.date, &b.text);
        // The slide it is of, by its number and by the one it was made with.
        let (id, first) = (self.slide_number(part).unwrap_or_else(|| "0".into()), self.part(part).and_then(|b| xml::parse(&b)).and_then(|d| Some(d.root.find("creationId")?.attr("val")?.to_string())).unwrap_or_else(|| "0".into()));
        let place = format!("<pc:sldMkLst xmlns:pc=\"http://schemas.microsoft.com/office/powerpoint/2013/main/command\"><pc:docMk/><pc:sldMk cId=\"{first}\" sldId=\"{id}\"/></pc:sldMkLst>");
        let mut left: Vec<usize> = (0..before.len().min(has.len())).collect();
        let mut now = Vec::new();
        for c in &slide.comments {
            let at = left.iter().position(|i| same(&before[*i], c)).map(|k| left.remove(k));
            let mut el = match at {
                Some(i) => has[i].clone(),
                None => {
                    let mut el = words("cm", c, author(c));
                    el.children.insert(0, Node::Raw(place.clone()));
                    el
                }
            };
            if at.map_or(false, |i| before[i].resolved) != c.resolved {
                if c.resolved {
                    el.set("status", "resolved");
                } else {
                    el.attrs.retain(|(n, _)| n != "status");
                }
            }
            let answers: &[deckcraft_model::Comment] = at.map_or(&[], |i| &before[i].replies);
            if answers != &c.replies[..] {
                let own: Vec<El> = el.child("replyLst").map(|l| l.els().filter(|e| e.is("reply")).cloned().collect()).unwrap_or_default();
                let mut list = El::new(&format!("{p}replyLst"));
                for r in &c.replies {
                    list.children.push(Node::El(match answers.iter().position(|a| same(a, r)).and_then(|i| own.get(i)) {
                        Some(kept) => kept.clone(),
                        None => words("reply", r, author(r)),
                    }));
                }
                el.children.retain(|k| !matches!(k, Node::El(e) if e.is("replyLst")));
                if !c.replies.is_empty() {
                    // Before its words, which come after what it is of and the answers.
                    let words_at = format!("<{p}txBody");
                    let at = el.children.iter().position(|k| match k {
                        Node::El(e) => e.is("txBody"),
                        Node::Raw(s) => s.starts_with(&words_at),
                    });
                    el.children.insert(at.unwrap_or(el.children.len()), Node::El(list));
                }
            }
            now.push(Node::El(el));
        }
        doc.root.children.retain(|k| !matches!(k, Node::El(e) if e.is("cm")));
        let mut children = now;
        children.append(&mut doc.root.children);
        doc.root.children = children;
        let name = match had {
            Some(r) => r.target,
            None => {
                let hex = |s: &str| s.parse::<u64>().map_or_else(|_| "0".into(), |n| format!("{n:X}"));
                let mut name = format!("ppt/comments/modernComment_{}_{}.xml", hex(&id), hex(&first));
                if self.base.package.has(&name) || self.parts.contains_key(&name) {
                    name = self.free("ppt/comments", "modernComment_", "xml");
                }
                self.say_type(&name, &format!("{KIND}comments+xml"));
                rels.to(&format!("{TO}/comments"), &name, false);
                name
            }
        };
        self.parts.insert(people, who.text().into_bytes());
        self.parts.insert(name, doc.text().into_bytes());
        Ok(())
    }

    /// The master notes are made from, taken from the engine where the
    /// file has none.
    fn notes_master(&mut self, engine: &Engine) -> Result<String, String> {
        let name = self.base.presentation.clone();
        let mut own = self.rels(&name);
        if let Some(r) = own.of("notesMaster") {
            return Ok(r.target);
        }
        let from = "ppt/notesMasters/notesMaster1.xml";
        let theme = engine.rels(from).of("theme").ok_or_else(unread)?.target;
        let (master, look) = (self.free("ppt/notesMasters", "notesMaster", "xml"), self.free("ppt/theme", "theme", "xml"));
        self.parts.insert(master.clone(), engine.package.get(from).ok_or_else(unread)?);
        self.parts.insert(look.clone(), engine.package.get(&theme).ok_or_else(unread)?);
        self.say_type(&master, "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml");
        self.say_type(&look, "application/vnd.openxmlformats-officedocument.theme+xml");
        let mut its = Rels::none(&master);
        its.to(&format!("{REL}/theme"), &look, false);
        self.put_rels(&its);
        let id = own.to(&format!("{REL}/notesMaster"), &master, false);
        self.put_rels(&own);
        let mut doc = self.part(&name).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        let (p, r) = (prefix_of(&doc.root), relation_prefix(&doc.root));
        let list = El { name: format!("{p}notesMasterIdLst"), attrs: vec![], children: vec![Node::El(El::new(&format!("{p}notesMasterId")).with(&format!("{r}id"), id))] };
        let after = doc.root.children.iter().position(|c| matches!(c, Node::El(e) if e.is("sldMasterIdLst"))).map_or(0, |i| i + 1);
        doc.root.children.insert(after, Node::El(list));
        self.parts.insert(name, doc.text().into_bytes());
        Ok(master)
    }

    /// The masters that changed, with their layouts and their themes: what
    /// the engine writes differently of each, put into its own part.
    fn masters(&mut self) -> Result<(), String> {
        let (was, now) = (&self.base.masters, &self.deck.masters);
        if was == now {
            return Ok(());
        }
        if was.len() != self.base.master_parts.len() || was.iter().any(|m| m.layouts.iter().any(|l| !self.base.layouts.contains_key(&l.id))) {
            return Err(unread());
        }
        self.master_parts.clear();
        for now in now {
            let part = match was.iter().position(|m| m.id == now.id) {
                Some(ix) => self.base.master_parts[ix].clone(),
                None => self.new_master(now)?,
            };
            self.master_parts.push(part);
        }
        if !was.iter().map(|m| m.id).eq(now.iter().map(|m| m.id)) {
            self.list_masters()?;
        }
        for (ix, was, now) in was.iter().enumerate().filter_map(|(ix, was)| Some((ix, was, now.iter().find(|m| m.id == was.id)?))).filter(|(_, a, b)| a != b) {
            let before = Engine::master(self.deck, was)?;
            let after = Engine::master(self.deck, now)?;
            let own = self.base.master_parts[ix].clone();
            let theme = self.rels(&own).of("theme").map(|r| r.target).ok_or_else(unread)?;
            let mut parts = vec![(own.clone(), "ppt/slideMasters/slideMaster1.xml".to_string(), Some("ppt/slideMasters/slideMaster1.xml".to_string())), (theme, "ppt/theme/theme1.xml".to_string(), Some("ppt/theme/theme1.xml".to_string()))];
            let numbered = |n: usize| format!("ppt/slideLayouts/slideLayout{}.xml", n + 1);
            let mut listed = Vec::new();
            for (n, l) in now.layouts.iter().enumerate() {
                let had = was.layouts.iter().position(|x| x.id == l.id);
                let part = match self.layouts.get(&l.id).filter(|_| had.is_some()) {
                    Some(part) => part.clone(),
                    None => {
                        let part = self.free("ppt/slideLayouts", "slideLayout", "xml");
                        // Its place is taken, so the next one has another.
                        self.parts.insert(part.clone(), Vec::new());
                        self.layouts.insert(l.id, part.clone());
                        part
                    }
                };
                listed.push(part.clone());
                parts.push((part, numbered(n), had.map(numbered)));
            }
            for (part, now, was) in parts {
                let mut b = after.read(&now, &mut self.made).ok_or_else(unread)?;
                let doc = match was {
                    Some(was) => {
                        let mut a = before.read(&was, &mut self.made).ok_or_else(unread)?;
                        // Which layouts there are is written apart, by the parts the file has.
                        for d in [&mut a, &mut b] {
                            d.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("sldLayoutIdLst")));
                        }
                        if a.text() == b.text() {
                            continue;
                        }
                        let own = self.part(&part).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
                        Doc { root: patch(&own.root, &a.root, &b.root), before: own.before }
                    }
                    None => {
                        self.say_type(&part, "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml");
                        b
                    }
                };
                let mut rels = self.rels(&part);
                if part.contains("slideLayout") {
                    rels.to(&format!("{REL}/slideMaster"), &own, false);
                }
                let doc = self.settle(doc, &mut rels);
                self.put_rels(&rels);
                self.parts.insert(part, doc.text().into_bytes());
            }
            if !was.layouts.iter().map(|l| l.id).eq(now.layouts.iter().map(|l| l.id)) {
                self.list_layouts(&own, &listed)?;
            }
        }
        Ok(())
    }

    /// The masters of the notes and of the handouts that changed: what is on each, put into its own part, and into a new one where the file has none.
    fn papers(&mut self) -> Result<(), String> {
        let now = [self.deck.notes_master.clone(), self.deck.handout_master.clone()];
        for (n, (stem, list)) in [("notesMaster", "notesMasterIdLst"), ("handoutMaster", "handoutMasterIdLst")].into_iter().enumerate() {
            let Some(now) = now[n].as_ref().filter(|m| self.base.papers[n].as_ref() != Some(*m)) else { continue };
            // Written as a slide's master is, whose slide and what is on it are said alike.
            let written = |m: &Master, made: &mut HashMap<String, Made>| -> Result<(Doc, Engine), String> {
                let engine = Engine::master(self.deck, &Arc::new(Master { layouts: vec![Layout { id: LayoutId(u32::MAX - 7), name: "L".into(), ..Default::default() }], ..m.clone() }))?;
                let doc = engine.read("ppt/slideMasters/slideMaster1.xml", made).ok_or_else(unread)?;
                Ok((doc, engine))
            };
            let (b, engine) = written(now, &mut self.made)?;
            let name = self.base.presentation.clone();
            let mut whole = self.rels(&name);
            let had = whole.of(stem).map(|r| r.target);
            let (part, doc) = match (had, self.base.papers[n].clone()) {
                (Some(part), Some(was)) => {
                    let (a, _) = written(&was, &mut self.made)?;
                    let mut own = self.part(&part).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
                    let (Some(a), Some(b), Some(at)) = (a.root.child("cSld"), b.root.child("cSld"), own.root.child_mut("cSld")) else { return Err(unread()) };
                    *at = patch(at, a, b);
                    (part, own)
                }
                (Some(_), None) => return Err(unread()),
                (None, _) => {
                    let (part, look) = (self.free(&format!("ppt/{stem}s"), stem, "xml"), self.free("ppt/theme", "theme", "xml"));
                    let theme = engine.rels("ppt/slideMasters/slideMaster1.xml").of("theme").and_then(|t| engine.package.get(&t.target)).ok_or_else(unread)?;
                    self.parts.insert(look.clone(), theme);
                    self.say_type(&part, &format!("application/vnd.openxmlformats-officedocument.presentationml.{stem}+xml"));
                    self.say_type(&look, "application/vnd.openxmlformats-officedocument.theme+xml");
                    let mut doc = b;
                    let p = prefix_of(&doc.root);
                    doc.root.name = format!("{p}{stem}");
                    doc.root.children.retain(|c| matches!(c, Node::El(e) if e.is("cSld") || e.is("clrMap")));
                    if n == 0 {
                        // Notes are set at 12 points, each level in from the last.
                        let level = |l: usize| format!("<a:lvl{}pPr marL=\"{}\" algn=\"l\"><a:defRPr sz=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl{}pPr>", l + 1, l * 457_200, l + 1);
                        let style = format!("<{p}notesStyle>{}</{p}notesStyle>", (0..9).map(level).collect::<String>());
                        doc.root.children.push(Node::El(xml::parse(style.as_bytes()).ok_or_else(unread)?.root));
                    }
                    let mut its = Rels::none(&part);
                    its.to(&format!("{REL}/theme"), &look, false);
                    self.put_rels(&its);
                    // Its place is taken, for what is settled in it.
                    self.parts.insert(part.clone(), Vec::new());
                    let id = whole.to(&format!("{REL}/{stem}"), &part, false);
                    self.put_rels(&whole);
                    let mut top = self.part(&name).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
                    let (p, r) = (prefix_of(&top.root), relation_prefix(&top.root));
                    let el = El { name: format!("{p}{list}"), attrs: vec![], children: vec![Node::El(El::new(&format!("{p}{stem}Id")).with(&format!("{r}id"), id))] };
                    let after = top.root.children.iter().rposition(|c| matches!(c, Node::El(e) if e.is("sldMasterIdLst") || e.is("notesMasterIdLst"))).map_or(0, |i| i + 1);
                    top.root.children.insert(after, Node::El(el));
                    self.parts.insert(name, top.text().into_bytes());
                    (part, doc)
                }
            };
            let mut rels = self.rels(&part);
            let doc = self.settle(doc, &mut rels);
            self.put_rels(&rels);
            self.parts.insert(part, doc.text().into_bytes());
        }
        Ok(())
    }

    /// A master the file has not, with its theme and its layouts in parts of their own.
    fn new_master(&mut self, master: &Arc<Master>) -> Result<String, String> {
        const KIND: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
        let engine = Engine::master(self.deck, &Arc::new(super::design::bare(master)))?;
        // A place is taken as it is found, so the next one has another.
        let mut place = |dir: &str, stem: &str, kind: &str| {
            let part = self.free(dir, stem, "xml");
            self.say_type(&part, kind);
            self.parts.insert(part.clone(), Vec::new());
            part
        };
        let own = place("ppt/slideMasters", "slideMaster", &format!("{KIND}slideMaster+xml"));
        let theme = place("ppt/theme", "theme", "application/vnd.openxmlformats-officedocument.theme+xml");
        let layouts: Vec<String> = master.layouts.iter().map(|_| place("ppt/slideLayouts", "slideLayout", &format!("{KIND}slideLayout+xml"))).collect();
        self.layouts.extend(master.layouts.iter().zip(&layouts).map(|(l, part)| (l.id, part.clone())));
        let all = [(own.clone(), "ppt/slideMasters/slideMaster1.xml".to_string()), (theme.clone(), "ppt/theme/theme1.xml".to_string())];
        let numbered = layouts.iter().enumerate().map(|(n, part)| (part.clone(), format!("ppt/slideLayouts/slideLayout{}.xml", n + 1)));
        for (part, made) in all.into_iter().chain(numbered) {
            let mut doc = engine.read(&made, &mut self.made).ok_or_else(unread)?;
            doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("sldLayoutIdLst")));
            let mut rels = Rels::none(&part);
            if part == own {
                rels.to(&format!("{REL}/theme"), &theme, false);
            } else if part != theme {
                rels.to(&format!("{REL}/slideMaster"), &own, false);
            }
            let doc = self.settle(doc, &mut rels);
            self.put_rels(&rels);
            self.parts.insert(part, doc.text().into_bytes());
        }
        self.list_layouts(&own, &layouts)?;
        Ok(own)
    }

    /// The masters the deck has, in their order.
    fn list_masters(&mut self) -> Result<(), String> {
        let name = self.base.presentation.clone();
        let mut most = self.most_layouts();
        let mut doc = self.part(&name).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        let mut rels = self.rels(&name);
        let (p, r) = (prefix_of(&doc.root), relation_prefix(&doc.root));
        let old: Vec<El> = doc.root.child("sldMasterIdLst").map(|l| l.els().cloned().collect()).unwrap_or_default();
        let mut children = Vec::new();
        for part in self.master_parts.clone() {
            let id = rels.to(&format!("{REL}/slideMaster"), &part, false);
            children.push(Node::El(old.iter().find(|e| e.spaced("id") == Some(id.as_str())).cloned().unwrap_or_else(|| {
                most += 1;
                El::new(&format!("{p}sldMasterId")).with("id", most.to_string()).with(&format!("{r}id"), id)
            })));
        }
        for gone in rels.list().into_iter().filter(|r| r.kind.ends_with("/slideMaster") && !self.master_parts.iter().any(|p| p.eq_ignore_ascii_case(&r.target))) {
            rels.drop_id(&gone.id);
        }
        doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("sldMasterIdLst")));
        doc.root.children.insert(0, Node::El(El { name: format!("{p}sldMasterIdLst"), attrs: vec![], children }));
        self.put_rels(&rels);
        self.parts.insert(name, doc.text().into_bytes());
        Ok(())
    }

    /// The largest number a master or a layout has: they are numbered together, each as no other is.
    fn most_layouts(&self) -> u64 {
        let mut most: u64 = 2_147_483_648;
        for part in self.base.master_parts.iter().chain(&self.master_parts).chain([&self.base.presentation]) {
            if let Some(d) = self.part(part).and_then(|b| xml::parse(&b)) {
                d.root.each(&mut |e| {
                    if e.is("sldLayoutId") || e.is("sldMasterId") {
                        most = most.max(e.attr("id").and_then(|n| n.parse().ok()).unwrap_or(0));
                    }
                });
            }
        }
        most
    }

    /// The layouts a master has, in their order.
    fn list_layouts(&mut self, master: &str, parts: &[String]) -> Result<(), String> {
        let mut most = self.most_layouts();
        let mut doc = self.part(master).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        let mut rels = self.rels(master);
        let (p, r) = (prefix_of(&doc.root), relation_prefix(&doc.root));
        let old: Vec<El> = doc.root.child("sldLayoutIdLst").map(|l| l.els().cloned().collect()).unwrap_or_default();
        let mut children = Vec::new();
        for part in parts {
            let id = rels.to(&format!("{REL}/slideLayout"), part, false);
            children.push(Node::El(old.iter().find(|e| e.spaced("id") == Some(id.as_str())).cloned().unwrap_or_else(|| {
                most += 1;
                El::new(&format!("{p}sldLayoutId")).with("id", most.to_string()).with(&format!("{r}id"), id)
            })));
        }
        for gone in rels.list().into_iter().filter(|r| r.kind.ends_with("/slideLayout") && !parts.iter().any(|p| p.eq_ignore_ascii_case(&r.target))) {
            rels.drop_id(&gone.id);
        }
        doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("sldLayoutIdLst")));
        stand(&mut doc.root, El { name: format!("{p}sldLayoutIdLst"), attrs: vec![], children }, &["transition", "timing", "hf", "txStyles", "extLst"]);
        self.put_rels(&rels);
        self.parts.insert(master.to_string(), doc.text().into_bytes());
        Ok(())
    }

    /// The deck's own part: which slides there are and in what order, how
    /// large they are, the sections they are in, and the shows made of
    /// some of them.
    fn presentation(&mut self) -> Result<(), String> {
        let order: Vec<SlideId> = self.deck.slides.iter().map(|s| s.id).collect();
        let sized = self.deck.slide_size != self.base.size;
        let paper = self.deck.notes_size != self.base.paper;
        let shown = self.deck.custom_shows != self.base.shows;
        if self.deck.show != self.base.show || shown {
            self.show()?;
        }
        if order == self.base.order && self.deck.sections == self.base.sections && !sized && !paper && !shown && self.deck.raw_ext == self.base.more {
            return Ok(());
        }
        let name = self.base.presentation.clone();
        let mut doc = self.part(&name).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        if sized {
            let size = self.deck.slide_size;
            let of = |v: f64| format!("{}", (v * 12700.).round() as i64);
            let el = doc.root.child_mut("sldSz").ok_or_else(unread)?;
            el.attrs.retain(|(n, _)| n != "type");
            el.set("cx", &of(size.width));
            el.set("cy", &of(size.height));
        }
        if let Some(el) = doc.root.child_mut("notesSz").filter(|_| paper) {
            let of = |v: f64| format!("{}", (v * 12700.).round() as i64);
            el.set("cx", &of(self.deck.notes_size.width));
            el.set("cy", &of(self.deck.notes_size.height));
        }
        let mut rels = self.rels(&name);
        let (p, r) = (prefix_of(&doc.root), relation_prefix(&doc.root));
        let old: Vec<(El, Option<String>)> = doc.root.child("sldIdLst").map(|l| l.els().map(|e| (e.clone(), e.spaced("id").and_then(|id| rels.by_id(id)).map(|r| r.target))).collect()).unwrap_or_default();
        let mut next = old.iter().filter_map(|(e, _)| e.attr("id")?.parse::<u64>().ok()).max().unwrap_or(255).max(255);
        let mut numbers: HashMap<SlideId, String> = HashMap::new();
        let mut list = Vec::new();
        for id in &order {
            let part = &self.slide_parts[id];
            let el = match old.iter().find(|(_, t)| t.as_ref().is_some_and(|t| t.eq_ignore_ascii_case(part))) {
                Some((e, _)) => e.clone(),
                None => {
                    next += 1;
                    El::new(&format!("{p}sldId")).with("id", next.to_string()).with(&format!("{r}id"), rels.to(&format!("{REL}/slide"), part, false))
                }
            };
            numbers.insert(*id, el.attr("id").unwrap_or_default().to_string());
            list.push(Node::El(el));
        }
        let list = El { name: format!("{p}sldIdLst"), attrs: vec![], children: list };
        match doc.root.child_mut("sldIdLst") {
            Some(l) => l.children = list.children,
            None => {
                let after = doc.root.children.iter().rposition(|c| matches!(c, Node::El(e) if ["sldMasterIdLst", "notesMasterIdLst", "handoutMasterIdLst"].contains(&local(&e.name)))).map_or(0, |i| i + 1);
                doc.root.children.insert(after, Node::El(list));
            }
        }
        // A slide gone is gone from the shows it was in.
        let parts: HashSet<String> = self.slide_parts.values().map(|p| p.to_lowercase()).collect();
        let gone: Vec<String> = rels.list().into_iter().filter(|r| r.kind.ends_with("/slide") && !parts.contains(&r.target.to_lowercase())).map(|r| r.id).collect();
        for id in &gone {
            rels.drop_id(id);
        }
        if let Some(shows) = doc.root.child_mut("custShowLst") {
            for show in shows.els_mut() {
                if let Some(l) = show.child_mut("sldLst") {
                    l.children.retain(|c| !matches!(c, Node::El(e) if e.spaced("id").is_some_and(|id| gone.iter().any(|g| g == id))));
                }
            }
        }
        if shown {
            let parts = &self.slide_parts;
            let one = |(n, show): (usize, &CustomShow)| {
                let slides = show.slides.iter().filter_map(|id| Some(Node::El(El::new(&format!("{p}sld")).with(&format!("{r}id"), rels.to(&format!("{REL}/slide"), parts.get(id)?, false))))).collect();
                let list = El { name: format!("{p}sldLst"), attrs: vec![], children: slides };
                Node::El(El { name: format!("{p}custShow"), attrs: vec![("name".into(), xml::escape(&show.name)), ("id".into(), n.to_string())], children: vec![Node::El(list)] })
            };
            let children: Vec<Node> = self.deck.custom_shows.iter().enumerate().map(one).collect();
            doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("custShowLst")));
            if !children.is_empty() {
                stand(&mut doc.root, El { name: format!("{p}custShowLst"), attrs: vec![], children }, &AFTER_SHOWS);
            }
        }
        self.sections(&mut doc.root, &numbers);
        self.further(&mut doc.root);
        self.put_rels(&rels);
        self.parts.insert(name, doc.text().into_bytes());
        Ok(())
    }

    /// The deck's own part named as what a file of this extension holds: a
    /// program goes by it, and refuses a file whose name says another.
    fn kind(&mut self, ext: &str) -> Result<(), String> {
        const OPEN: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
        const MACROS: &str = "application/vnd.ms-powerpoint.";
        let kind = match ext {
            "pptx" => format!("{OPEN}presentation.main+xml"),
            "ppsx" => format!("{OPEN}slideshow.main+xml"),
            "potx" => format!("{OPEN}template.main+xml"),
            "pptm" => format!("{MACROS}presentation.macroEnabled.main+xml"),
            "ppsm" => format!("{MACROS}slideshow.macroEnabled.main+xml"),
            "potm" => format!("{MACROS}template.macroEnabled.main+xml"),
            _ => return Ok(()),
        };
        let name = self.base.presentation.clone();
        if !ext.ends_with('m') && self.rels(&name).of("vbaProject").is_some() {
            return Err(t("it has macros, and is saved as .pptm").into());
        }
        if self.type_of(&name).is_some_and(|was| was != kind) {
            let part = format!("/{name}");
            self.types.root.children.retain(|c| !matches!(c, Node::El(e) if e.attr("PartName").is_some_and(|p| p.eq_ignore_ascii_case(&part))));
            self.say_type(&name, &kind);
        }
        Ok(())
    }

    /// Every slide in one section, in the order of the deck: a section there was keeps its number, one that is new is given one, and with none left the list goes.
    fn sections(&self, root: &mut El, numbers: &HashMap<SlideId, String>) {
        let sections = &self.deck.sections;
        let p = prefix_of(root);
        if sections.is_empty() {
            drop_ext(root, SECTIONS);
            return;
        }
        let had = root.child_mut("extLst").and_then(|x| x.els_mut().find_map(|e| e.child_mut("sectionLst"))).is_some();
        if !had {
            let list = El { name: "p14:sectionLst".into(), attrs: vec![("xmlns:p14".into(), P14.into())], children: vec![] };
            put_ext(root, El { name: format!("{p}ext"), attrs: vec![("uri".into(), SECTIONS.into())], children: vec![Node::El(list)] });
        }
        let Some(list) = root.child_mut("extLst").and_then(|x| x.els_mut().find_map(|e| e.child_mut("sectionLst"))) else { return };
        let mut within: Vec<Vec<&String>> = vec![Vec::new(); sections.len()];
        let mut at = 0;
        for s in &self.deck.slides {
            at = sections.iter().position(|x| x.slides.contains(&s.id)).filter(|k| *k >= at).unwrap_or(at);
            if let (Some(to), Some(n)) = (within.get_mut(at), numbers.get(&s.id)) {
                to.push(n);
            }
        }
        let p = prefix_of(list);
        let mut old: Vec<Option<El>> = list.els().cloned().map(Some).collect();
        let mut take = |is: &dyn Fn(&El) -> bool| old.iter_mut().find(|e| e.as_ref().is_some_and(is))?.take();
        // By their names first, and one of another name is the one that has a slide of it.
        let mut found: Vec<Option<El>> = sections.iter().map(|s| take(&|e| e.attr("name").map(xml::unescape).as_deref() == Some(s.name.as_str()))).collect();
        for (own, ids) in found.iter_mut().zip(&within).filter(|(own, _)| own.is_none()) {
            *own = take(&|e| e.child("sldIdLst").is_some_and(|l| l.els().any(|s| s.attr("id").is_some_and(|id| ids.iter().any(|x| *x == id)))));
        }
        list.children = sections
            .iter()
            .zip(found)
            .zip(within)
            .enumerate()
            .map(|(n, ((s, own), ids))| {
                let mut el = own.unwrap_or_else(|| El::new(&format!("{p}section")).with("name", "").with("id", number(n)));
                el.set("name", xml::escape(&s.name));
                let children: Vec<Node> = ids.into_iter().map(|id| Node::El(El::new(&format!("{p}sldId")).with("id", id))).collect();
                match el.child_mut("sldIdLst") {
                    Some(l) => l.children = children,
                    None => el.children.insert(0, Node::El(El { name: format!("{p}sldIdLst"), attrs: vec![], children })),
                }
                Node::El(el)
            })
            .collect();
    }

    /// What is said of the deck beyond the standard's words, where it is another than it was.
    fn further(&self, root: &mut El) {
        if self.deck.raw_ext == self.base.more {
            return;
        }
        let of = |raw: &Option<String>| -> Vec<El> { raw.as_ref().and_then(|t| xml::parse(format!("<x>{t}</x>").as_bytes())).map(|d| d.root.els().cloned().collect()).unwrap_or_default() };
        let (was, now) = (of(&self.base.more), of(&self.deck.raw_ext));
        for e in was.iter().filter(|e| now.iter().all(|n| n.attr("uri") != e.attr("uri"))) {
            drop_ext(root, e.attr("uri").unwrap_or_default());
        }
        for e in now.into_iter().filter(|e| !was.contains(e)) {
            put_ext(root, e);
        }
    }

    /// How the show is set up, in the part a deck has for it.
    fn show(&mut self) -> Result<(), String> {
        let name = self.base.presentation.clone();
        let mut own = self.rels(&name);
        let part = match own.of("presProps") {
            Some(r) => r.target,
            None => {
                let part = self.free("ppt", "presProps", "xml");
                self.say_type(&part, "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml");
                own.to(&format!("{REL}/presProps"), &part, false);
                self.put_rels(&own);
                let spaces: String = PREFIXES.iter().map(|(n, uri)| format!(" xmlns:{n}=\"{uri}\"")).collect();
                self.parts.insert(part.clone(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:presentationPr{spaces}/>").into_bytes());
                part
            }
        };
        let mut doc = self.part(&part).and_then(|b| xml::parse(&b)).ok_or_else(unread)?;
        let (p, show) = (prefix_of(&doc.root), &self.deck.show);
        let mut el = doc.root.child("showPr").cloned().unwrap_or_else(|| El::new(&format!("{p}showPr")));
        let bit = |on: bool| if on { "1" } else { "0" };
        el.set("showNarration", bit(!show.without_narration));
        for (key, on, plain) in [("loop", show.loop_until_esc, false), ("showAnimation", !show.without_animation, true), ("useTimings", show.use_timings, true)] {
            el.attrs.retain(|(n, _)| n != key);
            if on != plain {
                el.set(key, bit(on));
            }
        }
        el.children.retain(|c| !matches!(c, Node::El(e) if ["present", "browse", "kiosk", "sldAll", "sldRg", "custShow"].contains(&local(&e.name))));
        let kind = El::new(&format!("{p}{}", match show.show_type.as_str() { "browsed" => "browse", "kiosk" => "kiosk", _ => "present" }));
        let custom = show.custom_show.as_ref().and_then(|name| self.deck.custom_shows.iter().position(|c| c.name == *name));
        let which = match (custom, show.range) {
            (Some(n), _) => El::new(&format!("{p}custShow")).with("id", n.to_string()),
            (None, Some((a, b))) => El::new(&format!("{p}sldRg")).with("st", a.to_string()).with("end", b.to_string()),
            _ => El::new(&format!("{p}sldAll")),
        };
        el.children.splice(0..0, [Node::El(kind), Node::El(which)]);
        let media = El { name: "p14:showMediaCtrls".into(), attrs: vec![("xmlns:p14".into(), P14.into()), ("val".into(), bit(show.show_media_controls).into())], children: vec![] };
        if self.base.show.show_media_controls != show.show_media_controls {
            put_ext(&mut el, El { name: format!("{p}ext"), attrs: vec![("uri".into(), MEDIA_CONTROLS.into())], children: vec![Node::El(media)] });
        }
        doc.root.children.retain(|c| !matches!(c, Node::El(e) if e.is("showPr")));
        stand(&mut doc.root, el, &["clrMru", "extLst"]);
        if self.base.show.read_only != show.read_only {
            const READ: &str = "{1BD7E111-0CB8-44D6-8891-C1BB2F81B7CC}";
            if show.read_only {
                let said = El::new("p1710:readonlyRecommended").with("xmlns:p1710", "http://schemas.microsoft.com/office/powerpoint/2017/10/main").with("val", "1");
                put_ext(&mut doc.root, El { name: format!("{p}ext"), attrs: vec![("uri".into(), READ.into())], children: vec![Node::El(said)] });
            } else {
                drop_ext(&mut doc.root, READ);
            }
        }
        self.parts.insert(part, doc.text().into_bytes());
        Ok(())
    }

    /// Every part that can be come to from the package's own relations.
    fn reached(&self, now: bool) -> HashSet<String> {
        let rels = |part: &str| if now { self.rels(part) } else { self.base.package.get(&rels_of(part)).and_then(|b| xml::parse(&b)).map_or_else(|| Rels::none(part), |doc| Rels { part: part.into(), doc, changed: false }) };
        let (mut seen, mut next) = (HashSet::new(), vec![String::new()]);
        while let Some(part) = next.pop() {
            for r in rels(&part).list().into_iter().filter(|r| !r.outside) {
                if seen.insert(r.target.to_lowercase()) {
                    next.push(r.target);
                }
            }
        }
        seen
    }

    /// The package: what was not touched copied as it is compressed, what
    /// nothing leads to any more left out.
    fn zip(&mut self) -> Result<Vec<u8>, String> {
        let gone: HashSet<String> = if self.parts.contains_key(&rels_of(&self.base.presentation)) || self.parts.keys().any(|p| p.ends_with(".rels")) {
            let now = self.reached(true);
            self.reached(false).into_iter().filter(|p| !now.contains(p)).flat_map(|p| [rels_of(&p), p]).collect()
        } else {
            HashSet::new()
        };
        self.types.root.children.retain(|c| !matches!(c, Node::El(e) if e.attr("PartName").is_some_and(|p| gone.contains(&p.trim_start_matches('/').to_lowercase()))));
        self.media.retain(|_, part| !gone.contains(&part.to_lowercase()));
        if self.types.root != self.listed.root {
            self.parts.insert("[Content_Types].xml".into(), self.types.text().into_bytes());
        }

        let failed = |e: zip::result::ZipError| e.to_string();
        let mut from = zip::ZipArchive::new(Cursor::new(self.base.package.bytes.as_slice())).map_err(failed)?;
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(self.base.package.bytes.len())));
        let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..from.len() {
            let file = from.by_index_raw(i).map_err(failed)?;
            let name = file.name().trim_start_matches('/').to_string();
            if gone.contains(&name.to_lowercase()) {
                continue;
            }
            let key = self.parts.keys().find(|k| k.eq_ignore_ascii_case(&name)).cloned();
            match key.and_then(|k| self.parts.remove(&k)) {
                Some(bytes) => {
                    to.start_file(name, how).map_err(failed)?;
                    to.write_all(&bytes).map_err(|e| e.to_string())?;
                }
                None => to.raw_copy_file(file).map_err(failed)?,
            }
        }
        for (name, bytes) in std::mem::take(&mut self.parts) {
            to.start_file(name, how).map_err(failed)?;
            to.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        Ok(to.finish().map_err(failed)?.into_inner())
    }
}

const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
/// What PowerPoint knows a deck's sections, and whether a show has its clips' controls, by.
const SECTIONS: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";
const MEDIA_CONTROLS: &str = "{2FDB2607-1784-4EEB-B798-7EB5836EED8A}";
/// What stands after the custom shows in a deck's own part.
const AFTER_SHOWS: [&str; 7] = ["photoAlbum", "custDataLst", "kinsoku", "defaultTextStyle", "modifyVerifier", "smartTags", "extLst"];

/// An element put in before the first of those that stand after it.
fn stand(root: &mut El, el: El, after: &[&str]) {
    let at = root.children.iter().position(|c| matches!(c, Node::El(e) if after.contains(&local(&e.name)))).unwrap_or(root.children.len());
    root.children.insert(at, Node::El(el));
}

/// An extension of an element put in, or in the stead of the one of its kind.
fn put_ext(root: &mut El, ext: El) {
    let p = prefix_of(root);
    if root.child("extLst").is_none() {
        root.children.push(Node::El(El::new(&format!("{p}extLst"))));
    }
    let Some(list) = root.child_mut("extLst") else { return };
    let uri = ext.attr("uri").map(str::to_string);
    let at = list.children.iter().position(|c| matches!(c, Node::El(e) if e.attr("uri") == uri.as_deref()));
    match at {
        Some(at) => list.children[at] = Node::El(ext),
        None => list.children.push(Node::El(ext)),
    }
}

fn drop_ext(root: &mut El, uri: &str) {
    if let Some(list) = root.child_mut("extLst") {
        list.children.retain(|c| !matches!(c, Node::El(e) if e.attr("uri") == Some(uri)));
        if list.els().next().is_none() {
            root.children.retain(|c| !matches!(c, Node::El(e) if e.is("extLst")));
        }
    }
}

/// A number no other thing has, as Office writes one.
pub(super) fn number(n: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    let of = |k: usize| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_usize(n * 2 + k);
        h.finish()
    };
    let (a, b) = (of(0), of(1));
    format!("{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFF, 0x8000 | ((b >> 48) & 0x3FFF), b & 0xFFFF_FFFF_FFFF)
}

/// `p:` of a `p:presentation`.
fn prefix_of(el: &El) -> String {
    el.name.split_once(':').map(|(p, _)| format!("{p}:")).unwrap_or_default()
}

fn relation_prefix(root: &El) -> String {
    root.attrs.iter().find(|(_, v)| v.ends_with("/officeDocument/2006/relationships") || v.ends_with("/officeDocument/relationships")).and_then(|(n, _)| n.strip_prefix("xmlns:")).map_or("r:".into(), |p| format!("{p}:"))
}

/// Whether a notes page's shape is the one its words are in.
fn is_notes(e: &El) -> bool {
    e.is("sp") && e.child("txBody").is_some() && e.child("nvSpPr").and_then(|n| n.child("nvPr")).and_then(|n| n.child("ph")).is_some_and(|ph| matches!(ph.attr("type"), None | Some("body")))
}

/// The slides the engine wrote for a save: of each that changed, as it was
/// and as it is, under the numbers `2k` and `2k + 1`, and an empty one for
/// every slide of the deck, for links to point at.
struct Engine {
    package: Package,
    /// Which slide of the deck an empty one stands for.
    stands: HashMap<String, SlideId>,
}

impl Engine {
    fn write(deck: &Presentation, changed: &[Arc<Slide>], bases: &[Option<SlideBase>]) -> Result<Engine, String> {
        let mut small = deckcraft_model::defaults::blank_presentation(deck.slide_size, Default::default(), false);
        // The layouts by name alone: what is inherited from them is not
        // written in a slide.
        let layouts: Vec<Layout> = deck.masters.iter().flat_map(|m| &m.layouts).map(|l| Layout { id: l.id, name: "L".into(), ..Default::default() }).collect();
        if let Some(m) = small.masters.first_mut() {
            *m = Arc::new(Master { layouts, shapes: vec![], ..(**m).clone() });
        }
        small.notes_size = deck.notes_size;
        // A picture is its name in place of its bytes: it is the file's
        // already, or is put there as it is.
        small.media = deck.media.iter().map(|m| if m.data.is_empty() { m.clone() } else { MediaItem { data: Arc::new(format!("{TOKEN}{}", m.id.0).into_bytes()), ..m.clone() } }).collect();
        let mut number = u32::MAX / 2;
        let mut take = |slide: &Slide| {
            number += 1;
            Arc::new(Slide { id: SlideId(number), comments: vec![], ..slide.clone() })
        };
        for (slide, was) in changed.iter().zip(bases) {
            small.slides.push(match was {
                Some(was) => take(&named_as(&was.written, Some(&was.ids))),
                None => take(&Slide { layout: slide.layout, ..Default::default() }),
            });
            small.slides.push(take(&named_as(&fitted(deck, slide, was.as_ref()), was.as_ref().map(|w| &w.ids))));
        }
        let mut stands = HashMap::new();
        for slide in &deck.slides {
            small.slides.push(Arc::new(Slide { id: slide.id, layout: slide.layout, ..Default::default() }));
            stands.insert(format!("ppt/slides/slide{}.xml", small.slides.len()), slide.id);
        }
        let bytes = deckcraft_pptx::export(&small).map_err(|e| e.to_string())?;
        Ok(Engine { package: Package::open(Arc::new(bytes)).ok_or_else(unread)?, stands })
    }

    /// One master written alone, with its layouts and its theme.
    fn master(deck: &Presentation, master: &Arc<Master>) -> Result<Engine, String> {
        let mut small = deckcraft_model::defaults::blank_presentation(deck.slide_size, Default::default(), false);
        small.masters = vec![master.clone()];
        small.media = deck.media.iter().map(|m| if m.data.is_empty() { m.clone() } else { MediaItem { data: Arc::new(format!("{TOKEN}{}", m.id.0).into_bytes()), ..m.clone() } }).collect();
        let layout = master.layouts.first().map(|l| l.id).ok_or_else(unread)?;
        small.slides = vec![Arc::new(Slide { id: SlideId(u32::MAX / 2), layout, ..Default::default() })];
        let bytes = deckcraft_pptx::export(&small).map_err(|e| e.to_string())?;
        Ok(Engine { package: Package::open(Arc::new(bytes)).ok_or_else(unread)?, stands: HashMap::new() })
    }

    fn rels(&self, part: &str) -> Rels {
        self.package.get(&rels_of(part)).and_then(|b| xml::parse(&b)).map_or_else(|| Rels::none(part), |doc| Rels { part: part.into(), doc, changed: false })
    }

    fn slide(&self, n: usize, made: &mut HashMap<String, Made>) -> Option<Doc> {
        self.read(&format!("ppt/slides/slide{}.xml", n + 1), made)
    }

    fn notes(&self, n: usize, made: &mut HashMap<String, Made>) -> Option<Doc> {
        self.read(&format!("ppt/notesSlides/notesSlide{}.xml", n + 1), made)
    }

    /// A part with every relation in it written out as what it points at,
    /// so the same thing reads the same in two of them.
    fn read(&self, part: &str, made: &mut HashMap<String, Made>) -> Option<Doc> {
        let mut doc = xml::parse(&self.package.get(part)?)?;
        let mut marks = HashMap::new();
        for r in self.rels(part).list() {
            let what = if r.outside {
                r.target.clone()
            } else if let Some(slide) = self.stands.get(&r.target) {
                format!("s:{}", slide.0)
            } else {
                let Some(bytes) = self.package.get(&r.target) else { continue };
                match std::str::from_utf8(&bytes).ok().and_then(|t| t.strip_prefix(TOKEN)) {
                    Some(id) => format!("m:{id}"),
                    None => {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        bytes.hash(&mut h);
                        let key = format!("x:{:x}", h.finish());
                        let kind = if r.target.starts_with("ppt/charts/") { "application/vnd.openxmlformats-officedocument.drawingml.chart+xml" } else if r.target.ends_with(".png") { "image/png" } else { "application/xml" };
                        made.insert(key.clone(), Made { kind: kind.into(), name: r.target.clone(), bytes });
                        key
                    }
                }
            };
            marks.insert(r.id.clone(), format!("{MARK}{}{MARK}{}{MARK}{}", r.kind, u8::from(r.outside), what));
        }
        // The engine makes a field's number from the slide's own, which is
        // another in its two copies.
        let mut fields = 0;
        doc.root.each_mut(&mut |e| {
            if e.is("fld") {
                fields += 1;
                e.set("id", format!("{{5B6C1C52-0A47-4C5E-8D0B-{fields:012X}}}"));
            }
            for (n, v) in e.attrs.iter_mut().filter(|(n, _)| n.starts_with("r:")) {
                let _ = n;
                if let Some(mark) = marks.get(v) {
                    *v = mark.clone();
                }
            }
        });
        Some(doc)
    }
}

/// The slide with each text that is made to fit its shape at the size it is drawn in. PowerPoint draws such a text at the size its file says and fits it again only when it is edited there, so one that grew here would run out of its shape. A shape that is as it was keeps what the file says of it.
pub fn fitted(deck: &Presentation, slide: &Slide, was: Option<&SlideBase>) -> Slide {
    let mut out = slide.clone();
    let Some(ctx) = Ctx::for_slide(deck, slide) else { return out };
    let mut sizes = Vec::new();
    deckcraft_model::walk(&slide.shapes, &mut |shape, _| {
        let Some(body) = shape.text.as_ref().filter(|b| !b.is_empty()) else { return };
        if !matches!(resolve::body(&ctx, shape).autofit, Some(AutoFit::Shrink { .. })) {
            return;
        }
        let as_it_was = was.and_then(|w| deckcraft_model::find_shape(&w.model.shapes, shape.id).filter(|s| *s == shape).and_then(|_| deckcraft_model::find_shape(&w.written.shapes, shape.id)));
        if let Some(kept) = as_it_was {
            sizes.push((shape.id, kept.text.as_ref().and_then(|t| t.body.autofit)));
            return;
        }
        let x = resolve::xfrm(&ctx, shape);
        let rect = deckcraft_render::shape_geometry(shape, x.w, x.h).text_rect;
        let l = deckcraft_text::layout(&ctx, shape, body, &deckcraft_text::Opts { rect, fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: false });
        if l.font_scale < 1. || l.line_reduction > 0. || matches!(body.body.autofit, Some(AutoFit::Shrink { .. })) {
            sizes.push((shape.id, Some(AutoFit::Shrink { font_scale: l.font_scale, line_reduction: l.line_reduction })));
        }
    });
    for (id, size) in sizes {
        if let Some(text) = deckcraft_model::find_shape_mut(&mut out.shapes, id).and_then(|s| s.text.as_mut()) {
            text.body.autofit = size;
        }
    }
    out
}

/// The slide with its shapes under the ids they have in the file.
fn named_as(slide: &Slide, ids: Option<&HashMap<ShapeId, ShapeId>>) -> Slide {
    let mut slide = slide.clone();
    let Some(ids) = ids.filter(|ids| !ids.is_empty()) else { return slide };
    fn walk(shapes: &mut [Shape], ids: &HashMap<ShapeId, ShapeId>) {
        for s in shapes {
            let of = |id: &mut ShapeId| *id = ids.get(id).copied().unwrap_or(*id);
            of(&mut s.id);
            match &mut s.kind {
                ShapeKind::Connector { start, end } => [start, end].into_iter().flatten().for_each(|(id, _)| of(id)),
                ShapeKind::Group { children, .. } => walk(children, ids),
                _ => {}
            }
        }
    }
    walk(&mut slide.shapes, ids);
    for a in &mut slide.animations {
        a.shape = ids.get(&a.shape).copied().unwrap_or(a.shape);
        a.trigger = a.trigger.map(|t| ids.get(&t).copied().unwrap_or(t));
    }
    slide
}

// -- one change, put into the file's own XML ------------------------------------

/// The shape an element of a tree is: itself, or the way of drawing it the
/// engine read among those of an `mc:AlternateContent`.
fn shape_in(e: &El) -> Option<&El> {
    if SHAPES.contains(&local(&e.name)) {
        return Some(e);
    }
    branch(e).and_then(|b| b.els().find(|e| SHAPES.contains(&local(&e.name))))
}

/// The branch the engine's reader takes of an `mc:AlternateContent`.
fn branch(e: &El) -> Option<&El> {
    const KNOWN: [&str; 9] = ["p14", "p15", "p159", "a14", "a16", "p1510", "a15", "c14", "p188"];
    if !e.is("AlternateContent") {
        return None;
    }
    e.els().filter(|c| c.is("Choice")).find(|c| c.attr("Requires").unwrap_or_default().split_whitespace().all(|r| KNOWN.contains(&r)) && !c.els().any(|e| e.is("contentPart"))).or_else(|| e.child("Fallback"))
}

/// The chart in the frame of a shape: what names its part.
fn chart_in<'a>(root: &'a El, id: &str) -> Option<&'a El> {
    root.els().find_map(|e| {
        if e.is("graphicFrame") && shape_id(e) == Some(id) {
            return e.find("chart").filter(|c| c.spaced("id").is_some());
        }
        chart_in(e, id)
    })
}

fn shape_id(e: &El) -> Option<&str> {
    e.find("cNvPr").and_then(|c| c.attr("id"))
}

/// `own` with what changed from `before` to `now` done to it. The three
/// are one element: as the file has it, and as the engine writes it for
/// the deck as it was opened and as it is.
pub(super) fn patch(own: &El, before: &El, now: &El) -> El {
    if before == now {
        return own.clone();
    }
    let name = local(&own.name);
    if name != local(&before.name) || name != local(&now.name) {
        return now.clone();
    }
    // What plays on a slide is numbered through, and is one thing.
    if name == "timing" || name == "transition" {
        return now.clone();
    }
    let mut out = El { children: Vec::new(), ..own.clone() };
    attributes(&mut out, before, now);
    if name == "spTree" || name == "grpSp" {
        out.children = tree(own, before, now);
        return out;
    }
    let words = |e: &El| e.children.iter().filter_map(|c| if let Node::Raw(t) = c { Some(t.as_str()) } else { None }).collect::<String>();
    if before.els().next().is_none() && now.els().next().is_none() {
        out.children = if words(before) == words(now) { own.children.clone() } else { now.children.clone() };
        return out;
    }
    if name == "sld" {
        out.children = slide_parts(own, before, now);
        return out;
    }
    // Two colors, one for the other: neither stands alone.
    if name == "duotone" {
        return now.clone();
    }
    match children(own, before, now) {
        Some(children) => out.children = children,
        // The file says this its own way, and the engine's two do not
        // line up with it.
        None => return now.clone(),
    }
    out
}

/// What stands in an element one at a time. The file and the engine may say
/// the same with another of a set (the window's own black, and its number),
/// and what comes in then takes the place of what the file has.
const ONE_OF: [&[&str]; 13] = [
    &["scrgbClr", "srgbClr", "hslClr", "sysClr", "schemeClr", "prstClr"],
    &["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"],
    &["prstGeom", "custGeom"],
    &["noAutofit", "normAutofit", "spAutoFit"],
    &["buNone", "buAutoNum", "buChar", "buBlip"],
    &["buClrTx", "buClr"],
    &["buSzTx", "buSzPct", "buSzPts"],
    &["buFontTx", "buFont"],
    &["effectLst", "effectDag"],
    &["spcPct", "spcPts"],
    &["prstDash", "custDash"],
    &["round", "bevel", "miter"],
    &["bgPr", "bgRef"],
];

fn one_of(e: &El) -> Option<usize> {
    ONE_OF.iter().position(|set| set.contains(&local(&e.name)))
}

/// A slide's parts. Its transition and its animations stand by themselves or
/// among other ways of saying them (`mc:AlternateContent`), and the file and
/// the engine may differ in which: each is one thing, kept as the file has
/// it or put in anew at its place.
fn slide_parts(own: &El, before: &El, now: &El) -> Vec<Node> {
    let is = |e: &El, what: &str| e.is(what) || (e.is("AlternateContent") && e.els().any(|c| c.child(what).is_some()));
    let of = |root: &El, what: &str| root.els().find(|e| is(e, what)).cloned();
    let less = |root: &El| {
        let mut root = root.clone();
        root.children.retain(|c| !matches!(c, Node::El(e) if is(e, "transition") || is(e, "timing")));
        root
    };
    let (a, b, c) = (less(own), less(before), less(now));
    let mut out = children(&a, &b, &c).unwrap_or_else(|| c.children.clone());
    let mut at = out.iter().rposition(|n| matches!(n, Node::El(e) if e.is("cSld") || e.is("clrMapOvr"))).map_or(0, |i| i + 1);
    for what in ["transition", "timing"] {
        let (was, to) = (of(before, what), of(now, what));
        if let Some(e) = if was == to { of(own, what) } else { to } {
            out.insert(at, Node::El(e));
            at += 1;
        }
    }
    out
}

fn attributes(out: &mut El, before: &El, now: &El) {
    let key = |n: &str| if n.starts_with("xmlns") { n.to_string() } else { local(n).to_string() };
    let of = |e: &El, n: &str| e.attrs.iter().find(|(m, _)| key(m) == key(n)).map(|(_, v)| v.clone());
    for (n, v) in &now.attrs {
        if of(before, n).as_ref() != Some(v) {
            match out.attrs.iter_mut().find(|(m, _)| key(m) == key(n)) {
                Some((_, was)) => *was = v.clone(),
                None => out.attrs.push((n.clone(), v.clone())),
            }
        }
    }
    for (n, _) in before.attrs.iter().filter(|(n, _)| of(now, n).is_none()) {
        out.attrs.retain(|(m, _)| key(m) != key(n));
    }
}

/// What stands before the `k`th element of `own` and is no element: the
/// space a writer put there, a comment.
fn lead(own: &El, k: usize) -> Vec<Node> {
    let mut seen = 0;
    let mut out = Vec::new();
    for c in &own.children {
        match c {
            Node::El(_) if seen == k => return out,
            Node::El(_) => {
                seen += 1;
                out.clear();
            }
            Node::Raw(_) => out.push(c.clone()),
        }
    }
    Vec::new()
}

/// The children of an element patched, in the order they are in now. What
/// the engine does not know stays beside what it stood after.
fn children(own: &El, before: &El, now: &El) -> Option<Vec<Node>> {
    let (o, b, n): (Vec<&El>, Vec<&El>, Vec<&El>) = (own.els().collect(), before.els().collect(), now.els().collect());
    // Which of the file's own each of the engine's first copy is: by its
    // name and its place among those of the name.
    let count = |list: &[&El], name: &str| list.iter().filter(|e| e.is(name)).count();
    let mut mine: Vec<Option<usize>> = Vec::new();
    for (i, e) in b.iter().enumerate() {
        let name = local(&e.name);
        let have = count(&o, name);
        if have != 0 && have != count(&b, name) {
            return None;
        }
        let nth = b[..i].iter().filter(|x| x.is(name)).count();
        mine.push(o.iter().enumerate().filter(|(_, x)| x.is(name)).nth(nth).map(|(k, _)| k));
    }
    let pairs = pair(&b, &n);
    let mut out = Vec::new();
    let known: HashSet<usize> = mine.iter().flatten().copied().collect();
    let said: HashSet<usize> = n.iter().enumerate().filter(|(j, e)| pairs[*j].is_none_or(|i| mine[i].is_some() || b[i] != **e)).filter_map(|(_, e)| one_of(e)).collect();
    let follow = |from: Option<usize>, out: &mut Vec<Node>| {
        let start = from.map_or(0, |k| k + 1);
        for (k, e) in o.iter().enumerate().skip(start).take_while(|(k, _)| !known.contains(k)).filter(|(_, e)| !e.is("extLst") && one_of(e).is_none_or(|set| !said.contains(&set))) {
            out.extend(lead(own, k));
            out.push(Node::El((*e).clone()));
        }
    };
    follow(None, &mut out);
    for (j, e) in n.iter().enumerate() {
        match pairs[j] {
            Some(i) => match mine[i] {
                Some(k) => {
                    out.extend(lead(own, k));
                    out.push(Node::El(patch(o[k], b[i], e)));
                    follow(Some(k), &mut out);
                }
                // The engine writes it and the file does not: said only
                // once it is another.
                None if b[i] == *e => {}
                None => out.push(Node::El((*e).clone())),
            },
            None => out.push(Node::El((*e).clone())),
        }
    }
    for (_, e) in o.iter().enumerate().filter(|(k, e)| e.is("extLst") && !known.contains(k)) {
        // One list there: the file's own beside what is put in now, each kind once.
        match out.iter_mut().find_map(|n| if let Node::El(x) = n { x.is("extLst").then_some(x) } else { None }) {
            Some(list) => {
                let new: Vec<Option<String>> = list.els().map(|e| e.attr("uri").map(str::to_string)).collect();
                list.children.extend(e.els().filter(|e| !new.contains(&e.attr("uri").map(str::to_string))).cloned().map(Node::El));
            }
            None => out.push(Node::El((*e).clone())),
        }
    }
    Some(out)
}

/// For each of `now`, which of `before` it was: the same ones in the
/// longest order they share, and between those, one after another by name.
fn pair(before: &[&El], now: &[&El]) -> Vec<Option<usize>> {
    let (a, b) = (before.len(), now.len());
    let mut long = vec![vec![0u32; b + 1]; a + 1];
    for i in (0..a).rev() {
        for j in (0..b).rev() {
            long[i][j] = if before[i] == now[j] { long[i + 1][j + 1] + 1 } else { long[i + 1][j].max(long[i][j + 1]) };
        }
    }
    let mut out = vec![None; b];
    let (mut i, mut j, mut from) = (0, 0, (0, 0));
    let between = |out: &mut Vec<Option<usize>>, from: (usize, usize), to: (usize, usize)| {
        let mut at = from.0;
        for j in from.1..to.1 {
            if let Some(i) = (at..to.0).find(|i| local(&before[*i].name) == local(&now[j].name)) {
                out[j] = Some(i);
                at = i + 1;
            }
        }
    };
    while i < a && j < b {
        if before[i] == now[j] {
            between(&mut out, from, (i, j));
            out[j] = Some(i);
            (i, j) = (i + 1, j + 1);
            from = (i, j);
        } else if long[i + 1][j] >= long[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    between(&mut out, from, (a, b));
    out
}

/// A tree of shapes: each is told by its id, so one moved to the front is
/// moved, with all that is its own.
fn tree(own: &El, before: &El, now: &El) -> Vec<Node> {
    let is_shape = |e: &&El| shape_in(e).is_some();
    let (o, b): (Vec<&El>, Vec<&El>) = (own.els().collect(), before.els().filter(is_shape).collect());
    let places: Vec<usize> = o.iter().enumerate().filter(|(_, e)| shape_in(e).is_some()).map(|(k, _)| k).collect();
    let mine: Vec<Option<usize>> = if places.len() == b.len() { places.iter().copied().map(Some).collect() } else { b.iter().map(|e| places.iter().copied().find(|k| shape_id(o[*k]) == shape_id(e))).collect() };
    let mut out = Vec::new();
    // Its own head: the names and the frame of a group.
    for e in o.iter().take(places.first().copied().unwrap_or(o.len())).filter(|e| !e.is("extLst")) {
        let name = local(&e.name);
        out.push(Node::El(match (before.child(name), now.child(name)) {
            (Some(b), Some(n)) => patch(e, b, n),
            _ => (*e).clone(),
        }));
    }
    let rest = |k: usize| o.iter().skip(k + 1).take_while(|e| shape_in(e).is_none()).filter(|e| !e.is("extLst")).map(|e| Node::El((*e).clone()));
    let mut left: HashSet<usize> = places.iter().copied().collect();
    for e in now.els().filter(is_shape) {
        let was = b.iter().position(|x| shape_id(x).is_some() && shape_id(x) == shape_id(e));
        match was.and_then(|i| Some((b[i], mine[i]?))) {
            Some((b, k)) => {
                out.push(Node::El(shape(o[k], b, e)));
                left.remove(&k);
                out.extend(rest(k));
            }
            None => out.push(Node::El(e.clone())),
        }
    }
    let mut left: Vec<usize> = left.into_iter().collect();
    left.sort_unstable();
    // A shape the engine does not read is not one it was told to drop.
    for k in left {
        if !mine.contains(&Some(k)) {
            out.push(Node::El(o[k].clone()));
        }
        out.extend(rest(k));
    }
    out.extend(own.child("extLst").map(|e| Node::El(e.clone())));
    out
}

/// Where a shape went, if that is all that was done to it.
fn moved_alone(before: &El, now: &El) -> Option<El> {
    let still = |e: &El| {
        let mut e = e.clone();
        if let Some(x) = place_of(&mut e) {
            x.children.clear();
            x.attrs.retain(|(n, _)| n != "rot");
        }
        e
    };
    (still(before) == still(now)).then(|| place_of(&mut now.clone()).cloned()).flatten()
}

fn place_of(e: &mut El) -> Option<&mut El> {
    if e.is("graphicFrame") {
        return e.child_mut("xfrm");
    }
    e.els_mut().find(|c| c.name.ends_with("spPr") || c.is("grpSpPr"))?.child_mut("xfrm")
}

/// The place `to` said wherever a shape says its own, a picture within it too.
fn stand_at(e: &mut El, to: &El) {
    // What a zoom shows is framed for itself.
    if e.is("zmPr") {
        return;
    }
    // A model's own box is as large as the one it is in and stands at that one's corner, whatever the slide has it at; what is seen of it grows with it.
    if e.is("model3d") {
        let long = |x: &El, n: &str| x.child("ext").and_then(|c| c.attr(n)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
        let mut by = 1.;
        if let Some(x) = e.child_mut("spPr").and_then(|p| p.child_mut("xfrm")) {
            by = if long(x, "cy") > 0. { long(to, "cy") / long(x, "cy") } else { 1. };
            if let (Some(a), Some(b)) = (x.child_mut("ext"), to.child("ext")) {
                a.attrs = b.attrs.clone();
            }
        }
        if let Some(v) = e.child_mut("objViewport") {
            if let Some(size) = v.attr("viewportSz").and_then(|s| s.parse::<f64>().ok()).filter(|_| (by - 1.).abs() > 1e-4) {
                v.set("viewportSz", format!("{}", (size * by).round() as i64));
            }
        }
        return;
    }
    // Ink stands within its picture, which is as large as what the pen left and not as its points.
    if let Some(was) = e.find("Fallback").and_then(|f| f.find("spPr")).and_then(|p| p.find("xfrm")).cloned() {
        let mut own = None;
        e.each_mut(&mut |c| {
            if c.is("contentPart") {
                own = c.child_mut("xfrm").map(|x| set_within(x, &was, to)).or(own);
            }
        });
        if own.is_some() {
            if let Some(f) = e.child_mut("Fallback") {
                f.els_mut().for_each(|c| stand_at(c, to));
            }
            return;
        }
    }
    if e.is("xfrm") {
        for part in ["off", "ext"] {
            if let (Some(a), Some(b)) = (e.child_mut(part), to.child(part)) {
                a.attrs = b.attrs.clone();
            }
        }
        return;
    }
    e.els_mut().for_each(|c| stand_at(c, to));
}

/// The box `x` moved and sized as the one round it was, from `was` to `to`.
fn set_within(x: &mut El, was: &El, to: &El) {
    let of = |e: &El, part: &str, name: &str| e.child(part).and_then(|c| c.attr(name)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
    for (at, long) in [("x", "cx"), ("y", "cy")] {
        let (a, b) = (of(was, "ext", long), of(to, "ext", long));
        let by = if a.abs() < 1. { 1. } else { b / a };
        let (place, size) = (of(to, "off", at) + (of(x, "off", at) - of(was, "off", at)) * by, of(x, "ext", long) * by);
        if let Some(e) = x.child_mut("off") {
            e.set(at, format!("{}", place.round() as i64));
        }
        if let Some(e) = x.child_mut("ext") {
            e.set(long, format!("{}", size.round() as i64));
        }
    }
}

fn shape(own: &El, before: &El, now: &El) -> El {
    if before == now {
        return own.clone();
    }
    if let Some(to) = moved_alone(before, now).filter(|_| own.is("AlternateContent") || (own.is("graphicFrame") && !before.is("graphicFrame"))) {
        // Moved and sized it is still what it was, in each of the ways of drawing it.
        let mut out = own.clone();
        stand_at(&mut out, &to);
        return out;
    }
    if let Some(inner) = branch(own).and_then(|b| b.els().find(|e| SHAPES.contains(&local(&e.name)))) {
        // One way of drawing it changed, so the others are no longer it.
        let mut out = shape(inner, before, now);
        let names = own.attrs.iter().chain(own.els().flat_map(|c| &c.attrs)).filter(|(n, _)| n.starts_with("xmlns"));
        for (n, v) in names {
            if out.attr(n).is_none() {
                out.attrs.push((n.clone(), v.clone()));
            }
        }
        return out;
    }
    // SmartArt, which the engine has as a group of plain shapes: moved and
    // sized it is still SmartArt.
    if own.is("graphicFrame") && before.is("grpSp") && now.is("grpSp") {
        let frame = |e: &El| e.child("grpSpPr").and_then(|p| p.child("xfrm")).cloned();
        let same_inside = |a: &El, b: &El| a.els().filter(|e| !e.is("grpSpPr")).eq(b.els().filter(|e| !e.is("grpSpPr")));
        if let (true, Some(to)) = (same_inside(before, now), frame(now)) {
            let mut out = own.clone();
            if let Some(x) = out.child_mut("xfrm") {
                for part in ["off", "ext"] {
                    if let (Some(a), Some(b)) = (x.child_mut(part), to.child(part)) {
                        a.attrs = b.attrs.clone();
                    }
                }
            }
            return out;
        }
    }
    patch(own, before, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deckcraft_engine::{DocState, Session};
    use serde_json::json;

    /// A package with one part changed or put in by `change`.
    fn with(bytes: &[u8], change: &dyn Fn(&str, String) -> String, more: &[(&str, &str)]) -> Vec<u8> {
        let mut from = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default();
        for i in 0..from.len() {
            let mut file = from.by_index(i).unwrap();
            let name = file.name().to_string();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            to.start_file(&name, how).unwrap();
            match String::from_utf8(data) {
                Ok(text) => to.write_all(change(&name, text).as_bytes()).unwrap(),
                Err(e) => to.write_all(e.as_bytes()).unwrap(),
            }
        }
        for (name, text) in more {
            to.start_file(*name, how).unwrap();
            to.write_all(text.as_bytes()).unwrap();
        }
        to.finish().unwrap().into_inner()
    }

    fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut file = zip.by_index(i).unwrap();
                let mut data = Vec::new();
                file.read_to_end(&mut data).unwrap();
                (file.name().to_string(), data)
            })
            .collect()
    }

    fn differ(a: &[u8], b: &[u8]) -> Vec<String> {
        let (a, b) = (parts(a), parts(b));
        let names: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        names.into_iter().filter(|n| a.get(*n) != b.get(*n)).cloned().collect()
    }

    /// Three slides made by the engine, with what it does not know put in
    /// as another program would: macros, an extension and an attribute on a
    /// shape, a part an add-in keeps.
    fn foreign() -> Vec<u8> {
        let mut s = Session::with_new();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, &p).unwrap();
        run("slide.new", json!({"layout": "titleAndContent", "title": "第一页", "body": "one\ntwo\nthree"}));
        run("slide.notes", json!({"text": "备注 one"}));
        run("insert.table", json!({"rows": 2, "cols": 2}));
        run("insert.chart", json!({"type": "column"}));
        run("slide.new", json!({"layout": "titleAndContent", "title": "Last", "body": "end"}));
        run("section.add", json!({"name": "后半", "at": 1}));
        let bytes = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
        let change = |name: &str, text: String| match name {
            "ppt/slides/slide2.xml" => text.replacen("<a:bodyPr", "<a:bodyPr foreign=\"1\"", 1).replacen("</p:spTree>", "<p:extLst><p:ext uri=\"{tree}\"/></p:extLst></p:spTree>", 1).replacen("<a:r>", "<a:r><!-- kept -->", 1),
            "[Content_Types].xml" => text.replace("application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml", "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml").replace("</Types>", "<Default Extension=\"bin\" ContentType=\"application/vnd.ms-office.vbaProject\"/><Override PartName=\"/customXml/item1.xml\" ContentType=\"application/xml\"/></Types>"),
            "ppt/_rels/presentation.xml.rels" => text.replace("</Relationships>", "<Relationship Id=\"rIdVba\" Type=\"http://schemas.microsoft.com/office/2006/relationships/vbaProject\" Target=\"vbaProject.bin\"/></Relationships>"),
            _ => text,
        };
        with(&bytes, &change, &[("ppt/vbaProject.bin", "macros"), ("customXml/item1.xml", "<x/>")])
    }

    fn opened(bytes: &[u8]) -> (Session, Base) {
        let deck = deckcraft_pptx::import(bytes).unwrap();
        let base = Base::of(Arc::new(bytes.to_vec()), &deck).unwrap();
        let mut s = Session::new();
        s.add_document(DocState::new(deck, None, "x".into()));
        (s, base)
    }

    fn deck(s: &Session) -> Arc<Presentation> {
        s.doc().unwrap().doc.clone()
    }

    fn title(deck: &Presentation, n: usize) -> u32 {
        deck.slides[n].shapes.iter().find(|s| s.ph_type().is_some_and(|k| k.is_title())).unwrap().id.0
    }

    #[test]
    fn one_word_changed_changes_one_part_and_nothing_else_in_it() {
        let bytes = foreign();
        let (mut s, base) = opened(&bytes);
        s.execute("slide.go", &json!({"index": 1})).unwrap();
        let id = title(&deck(&s), 1);
        s.execute("text.edit", &json!({"id": id, "end": true})).unwrap();
        s.execute("text.insert", &json!({"text": "好"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        assert_eq!(differ(&bytes, &out), ["ppt/slides/slide2.xml"]);
        let was = String::from_utf8(parts(&bytes)["ppt/slides/slide2.xml"].clone()).unwrap();
        let now = String::from_utf8(parts(&out)["ppt/slides/slide2.xml"].clone()).unwrap();
        assert_eq!(now, xml::parse(was.as_bytes()).unwrap().text().replace("第一页", "第一页好"));
        assert!(now.contains("foreign") && now.contains("{tree}") && now.contains("<!-- kept -->"));
    }

    /// PowerPoint draws a fitted text at the size its file says.
    #[test]
    fn a_text_made_to_fit_is_saved_at_its_size() {
        let (mut s, mut base) = opened(&foreign());
        let id = title(&deck(&s), 0);
        s.execute("edit.select", &json!({"ids": [id]})).unwrap();
        s.execute("format.autofit", &json!({"mode": "shrink"})).unwrap();
        let mut size = |s: &mut Session, words: &str| {
            s.execute("text.edit", &json!({"id": id})).unwrap();
            s.execute("text.selectAll", &json!({})).unwrap();
            s.execute("text.insert", &json!({"text": words})).unwrap();
            let (out, next) = base.write(&deck(s), &Born::new(), "pptm").unwrap();
            base = next;
            let xml = String::from_utf8(parts(&out)["ppt/slides/slide1.xml"].clone()).unwrap();
            xml.split_once("normAutofit").map(|(_, t)| t.split_once('>').unwrap().0.to_string())
        };
        let long = size(&mut s, &"many words ".repeat(120)).unwrap();
        assert!(long.contains("fontScale=") && long.contains("lnSpcReduction=\"20000\""), "{long}");
        // And let go of when it fits again.
        assert_eq!(size(&mut s, "few").as_deref(), Some("/"));
    }

    /// A face that is not on this machine keeps its name through a change, and what is typed in it is in it too.
    #[test]
    fn a_face_that_is_not_here_keeps_its_name() {
        let absent = "Alkaline Absent";
        let (mut s, base) = opened(&foreign());
        let id = title(&deck(&s), 0);
        s.execute("edit.select", &json!({"ids": [id]})).unwrap();
        s.execute("format.font", &json!({"family": absent})).unwrap();
        let (first, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let (mut s, base) = opened(&first);
        let id = title(&deck(&s), 0);
        s.execute("text.edit", &json!({"id": id, "end": true})).unwrap();
        s.execute("text.insert", &json!({"text": "more"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let xml = String::from_utf8(parts(&out)["ppt/slides/slide1.xml"].clone()).unwrap();
        assert!(xml.contains(&format!("<a:latin typeface=\"{absent}\"")) && xml.contains("more"), "{xml}");
        assert_eq!(differ(&first, &out), ["ppt/slides/slide1.xml"]);
    }

    #[test]
    fn nothing_changed_is_the_same_package() {
        let bytes = foreign();
        let (s, base) = opened(&bytes);
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        assert_eq!(differ(&bytes, &out), Vec::<String>::new());
    }

    #[test]
    fn a_deck_with_macros_is_not_saved_as_one_without() {
        let bytes = foreign();
        let (s, base) = opened(&bytes);
        assert!(base.write(&deck(&s), &Born::new(), "pptx").is_err());
        let (out, _) = base.write(&deck(&s), &Born::new(), "ppsm").unwrap();
        assert_eq!(differ(&bytes, &out), ["[Content_Types].xml"]);
        assert!(String::from_utf8(parts(&out)["[Content_Types].xml"].clone()).unwrap().contains("slideshow.macroEnabled"));
    }

    #[test]
    fn slides_come_go_and_move_with_their_sections_and_notes() {
        let bytes = foreign();
        let (mut s, base) = opened(&bytes);
        let mut born = Born::new();
        // A copy of the second, its words changed; the last gone; the copy
        // moved to the front.
        s.execute("slide.duplicate", &json!({"index": 1})).unwrap();
        let d = deck(&s);
        born.insert(d.slides[2].id, base.birth(&born, &d.slides[1], &d.slides[2]).unwrap());
        s.execute("text.set", &json!({"id": title(&d, 2), "text": "Copy"})).unwrap();
        s.execute("slide.delete", &json!({"index": 3})).unwrap();
        s.execute("slide.move", &json!({"from": 2, "to": 0})).unwrap();
        s.execute("slide.notes", &json!({"index": 1, "text": "New notes\n两行"})).unwrap();
        let (out, next) = base.write(&deck(&s), &born, "pptm").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        assert_eq!(back.slides.iter().map(|s| s.title()).collect::<Vec<_>>(), ["Copy", "", "第一页"]);
        assert_eq!(back.slides[0].notes.text(), "备注 one");
        assert_eq!(back.slides[1].notes.text(), "New notes\n两行");
        assert_eq!(back.sections.iter().map(|s| s.slides.len()).sum::<usize>(), 3);
        let p = parts(&out);
        assert!(!p.contains_key("ppt/slides/slide3.xml"), "the slide taken out is out of the file");
        assert!(String::from_utf8(p["ppt/slides/slide4.xml"].clone()).unwrap().contains("foreign"), "a copy has what its slide had");
        assert_eq!(p["ppt/vbaProject.bin"], b"macros");
        assert_eq!(p.keys().filter(|k| k.starts_with("ppt/charts/")).count(), 2, "the copy has a chart of its own");

        // Saved once more from what was saved, with one thing changed.
        let copy = deck(&s).slides[0].clone();
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        s.execute("shape.move", &json!({"ids": [copy.shapes[0].id.0], "dx": 10, "dy": 4})).unwrap();
        let (again, _) = next.write(&deck(&s), &Born::new(), "pptm").unwrap();
        assert_eq!(differ(&out, &again), ["ppt/slides/slide4.xml"]);
    }

    #[test]
    fn shapes_and_pictures_go_into_the_slides_own_xml() {
        let bytes = foreign();
        let (mut s, base) = opened(&bytes);
        s.execute("slide.go", &json!({"index": 1})).unwrap();
        let png = deckcraft_engine::cmd::base64_encode(&{
            let mut out = Vec::new();
            image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
            out
        });
        s.execute("insert.picture", &json!({"data": png, "name": "a.png"})).unwrap();
        s.execute("insert.picture", &json!({"data": png, "name": "a.png"})).unwrap();
        s.execute("arrange.sendToBack", &json!({})).unwrap();
        s.execute("shape.insert", &json!({"preset": "ellipse", "rect": [10, 10, 50, 50], "text": "圆"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        let kinds = |d: &Presentation| d.slides[1].shapes.iter().map(|s| s.kind_name().to_string()).collect::<Vec<_>>();
        assert_eq!(kinds(&back), kinds(&deck(&s)));
        let text = String::from_utf8(parts(&out)["ppt/slides/slide2.xml"].clone()).unwrap();
        assert!(text.contains("foreign") && !text.contains(MARK));
        assert!(back.media.iter().all(|m| !m.data.starts_with(TOKEN.as_bytes())));
    }

    /// A chart as PowerPoint would have it: letters of its own size, a format
    /// for its numbers, and a workbook.
    fn charted() -> Vec<u8> {
        let bytes = foreign();
        let part = String::from_utf8(parts(&bytes)["ppt/charts/chart1.xml"].clone()).unwrap();
        let own = chart::tied(&part, Some("rId1")).unwrap().replace("</c:chart>", "</c:chart><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"1800\"/></a:pPr></a:p></c:txPr>").replacen("<c:formatCode>General", "<c:formatCode>0.0", 1);
        let book = chart::book(None, &own, None).unwrap();
        let bytes = with(&bytes, &|name, text| match name {
            "ppt/charts/chart1.xml" => own.clone(),
            "[Content_Types].xml" => text.replace("</Types>", "<Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/></Types>"),
            _ => text,
        }, &[("ppt/charts/_rels/chart1.xml.rels", "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/package\" Target=\"../embeddings/Microsoft_Excel_Sheet1.xlsx\"/></Relationships>")]);
        // Its bytes are no text, so it is put in by itself.
        let mut zip = zip::ZipWriter::new_append(Cursor::new(bytes)).unwrap();
        zip.start_file("ppt/embeddings/Microsoft_Excel_Sheet1.xlsx", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&book).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn chart_of(d: &Presentation) -> (u32, deckcraft_model::Chart) {
        d.slides[1].shapes.iter().find_map(|s| if let ShapeKind::Chart(c) = &s.kind { Some((s.id.0, (**c).clone())) } else { None }).unwrap()
    }

    /// The first sheet of a chart's workbook, a cell by its name.
    fn cell(bytes: &[u8], at: &str) -> String {
        let (wb, _) = gridcraft_engine::io::open_bytes("a.xlsx", bytes).unwrap();
        wb.sheet(0).unwrap().input_text(gridcraft_core::CellRef::parse(at).unwrap())
    }

    #[test]
    fn a_chart_is_changed_in_its_own_part() {
        const PART: &str = "ppt/charts/chart1.xml";
        const BOOK: &str = "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx";
        let bytes = charted();
        let changed = |cmd: &str, with: serde_json::Value| {
            let (mut s, base) = opened(&bytes);
            s.execute("slide.go", &json!({"index": 1})).unwrap();
            let id = chart_of(&deck(&s)).0;
            s.execute("edit.select", &json!({"ids": [id]})).unwrap();
            super::super::tended(&mut s, cmd, &with).unwrap();
            let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
            let raw = chart_of(&deck(&s)).1.raw.expect("its own XML, changed with it");
            assert!(raw.contains("sz=\"1800\""), "its letters stay their size as it is drawn");
            (out, chart_of(&deck(&s)).1)
        };
        let text = |out: &[u8]| String::from_utf8(parts(out)[PART].clone()).unwrap();

        let (out, now) = changed("chart.options", json!({"title": "标题 & more", "legend": "r", "dataLabels": true, "gridlines": false}));
        assert_eq!(differ(&bytes, &out), [PART]);
        let own = text(&out);
        assert!(own.contains("sz=\"1800\"") && own.contains("0.0") && own.contains("externalData"));
        assert_eq!(now.title.as_deref(), Some("标题 & more"));
        let back = chart_of(&deckcraft_pptx::import(&out).unwrap()).1;
        assert_eq!((back.title, back.legend, back.data_labels, back.gridlines), (now.title, now.legend, true, false));

        // Another number: the workbook has it too, where it was.
        let mut rows: Vec<serde_json::Value> = now.series.iter().map(|s| json!({"name": s.name, "values": s.values})).collect();
        rows[0]["values"][1] = json!(0.38125);
        let (out, _) = changed("chart.data", json!({"categories": now.categories, "series": rows}));
        assert_eq!(differ(&bytes, &out), [PART, BOOK]);
        assert!(text(&out).contains("<c:v>0.38125</c:v>") && text(&out).contains("0.0<"));
        assert_eq!(cell(&parts(&out)[BOOK], "B3"), "0.38125");
        assert_eq!(cell(&parts(&out)[BOOK], "C1"), now.series[1].name);

        // One series fewer and one name more: the places are named anew, and
        // what is past them is empty.
        let mut names = now.categories.clone();
        names.push("第五".into());
        rows.truncate(1);
        rows[0]["values"].as_array_mut().unwrap().push(json!(9));
        let (out, _) = changed("chart.data", json!({"categories": names, "series": rows}));
        let back = chart_of(&deckcraft_pptx::import(&out).unwrap()).1;
        assert_eq!((back.categories, back.series.len(), back.series[0].values.last().copied()), (names, 1, Some(Some(9.))));
        assert!(text(&out).contains("Sheet1!$B$2:$B$6") && !text(&out).contains("$C$"));
        let book = &parts(&out)[BOOK];
        assert_eq!((cell(book, "A6"), cell(book, "B6"), cell(book, "C2")), ("第五".into(), "9".into(), String::new()));

        // And one series more.
        let mut rows: Vec<serde_json::Value> = now.series.iter().map(|s| json!({"name": s.name, "values": s.values})).collect();
        rows.push(json!({"name": "new", "values": [1, 2, 3, 4]}));
        let (out, _) = changed("chart.data", json!({"categories": now.categories, "series": rows}));
        assert_eq!(cell(&parts(&out)[BOOK], "E1"), "new");
        assert_eq!(chart_of(&deckcraft_pptx::import(&out).unwrap()).1.series.len(), 4);

        // The ready layouts and the colors.
        let dressed = |f: &dyn Fn(&mut deckcraft_model::Chart)| {
            let (mut s, base) = opened(&bytes);
            s.execute("slide.go", &json!({"index": 1})).unwrap();
            let (id, mut chart) = chart_of(&deck(&s));
            s.execute("edit.select", &json!({"ids": [id]})).unwrap();
            f(&mut chart);
            assert!(super::super::ready::put(&mut s, deckcraft_model::ShapeId(id), chart.clone()));
            let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
            assert!(differ(&bytes, &out).iter().all(|p| p == PART));
            let back = chart_of(&deckcraft_pptx::import(&out).unwrap()).1;
            (text(&out), chart, back)
        };
        for n in 1..=6 {
            let (own, asked, back) = dressed(&|c| super::super::ready::laid(c, n, ("Title".into(), "轴 & axis".into())));
            assert_eq!((&back.title, &back.legend, back.gridlines, back.data_labels, &back.axis_titles), (&asked.title, &asked.legend, asked.gridlines, asked.data_labels, &asked.axis_titles), "{n}");
            assert!(own.contains("sz=\"1800\"") && own.contains("externalData"));
        }
        for set in ["colorful", "accent1", "accent4"] {
            let (own, asked, back) = dressed(&|c| super::super::ready::colored(c, set));
            for (a, b) in asked.series.iter().zip(&back.series) {
                assert_eq!((&a.fill, a.line.as_ref().map(|l| &l.fill), &a.point_fills), (&b.fill, b.line.as_ref().map(|l| &l.fill), &b.point_fills), "{set}");
            }
            assert!(own.contains("sz=\"1800\""));
        }

        // Another kind stands on the same axes.
        for (kind, ty) in [("line", "lineChart"), ("bar", "barChart"), ("pie", "pieChart"), ("scatter", "scatterChart")] {
            let (out, _) = changed("chart.type", json!({"type": kind}));
            assert_eq!(differ(&bytes, &out), [PART], "{kind}");
            assert!(text(&out).contains(ty) && text(&out).contains("sz=\"1800\""), "{kind}");
        }
    }

    /// What is said about a slide, its answers and whether it is settled, in a new deck and in one that has some.
    #[test]
    fn what_is_said_is_kept_with_its_answers() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "title"})).unwrap();
        s.execute("comment.add", &json!({"text": "Why & how?\nTell."})).unwrap();
        s.execute("comment.add", &json!({"text": "Two"})).unwrap();
        s.execute("comment.reply", &json!({"index": 0, "text": "So."})).unwrap();
        assert!(super::super::puts::put_zoom(&mut s, 0));
        let masters = deck(&s).masters.clone();
        let (out, base) = super::super::file_of(deck(&s), None, &Born::new(), &masters, "pptx").unwrap();
        let read = |out: &[u8]| {
            let deck = deckcraft_pptx::import(out).unwrap();
            let said = |c: &deckcraft_model::Comment| (c.text.clone(), c.resolved, c.replies.iter().map(|r| r.text.clone()).collect::<Vec<_>>());
            deck.slides.iter().flat_map(|s| s.comments.iter().map(said).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(read(&out), [("Why & how?\nTell.".to_string(), false, vec!["So.".to_string()]), ("Two".to_string(), false, vec![])]);
        let at = parts(&out).keys().find(|k| k.starts_with("ppt/comments/")).unwrap().clone();
        assert!(at.contains("modernComment_") && parts(&out).contains_key("ppt/authors.xml"));
        assert!(!String::from_utf8(parts(&out)[&at].clone()).unwrap().contains("sldId=\"0\""));
        assert!(!parts(&out).iter().any(|(k, b)| k.starts_with("ppt/slides/slide") && String::from_utf8_lossy(b).contains("sldId=\"0\"")));
        // Settled, answered again, one gone: what stays is as it was written.
        let whole = String::from_utf8(parts(&out)[&at].clone()).unwrap();
        let first = whole.split("id=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
        s.execute("comment.resolve", &json!({"index": 0, "resolved": true})).unwrap();
        s.execute("comment.reply", &json!({"index": 0, "text": "And so."})).unwrap();
        s.execute("comment.delete", &json!({"index": 1})).unwrap();
        let (again, _) = base.unwrap().write(&deck(&s), &Born::new(), "pptx").unwrap();
        assert_eq!(differ(&out, &again), [at.as_str()]);
        assert_eq!(read(&again), [("Why & how?\nTell.".to_string(), true, vec!["So.".to_string(), "And so.".to_string()])]);
        let now = String::from_utf8(parts(&again)[&at].clone()).unwrap();
        assert!(now.contains(&first) && now.matches("<p188:cm ").count() == 1);
    }

    /// A slide with two transitions, or a theme's color that is two, is a
    /// file PowerPoint repairs.
    #[test]
    fn what_stands_alone_is_changed_for_another() {
        let bytes = with(&foreign(), &|name, text| match name {
            "ppt/slides/slide1.xml" => text.replace("</p:sld>", "<p:transition spd=\"slow\"><p:fade/></p:transition></p:sld>"),
            "ppt/theme/theme1.xml" => {
                let from = text.find("<a:dk1>").unwrap() + 7;
                let to = text.find("</a:dk1>").unwrap();
                format!("{}<a:sysClr val=\"windowText\" lastClr=\"000000\"/>{}", &text[..from], &text[to..])
            }
            _ => text,
        }, &[]);
        let (mut s, base) = opened(&bytes);
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        s.execute("transition.set", &json!({"kind": "push"})).unwrap();
        s.execute("design.theme", &json!({"name": "Ember"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let text = |n: &str| String::from_utf8(parts(&out)[n].clone()).unwrap();
        let slide = xml::parse(text("ppt/slides/slide1.xml").as_bytes()).unwrap().root;
        assert_eq!(slide.els().filter(|e| e.is("transition") || e.is("AlternateContent")).count(), 1);
        assert!(!text("ppt/slides/slide1.xml").contains("<p:fade/></p:transition></p:sld>"));
        let theme = xml::parse(text("ppt/theme/theme1.xml").as_bytes()).unwrap().root;
        assert_eq!(theme.find("dk1").unwrap().els().count(), 1);
        // One nobody changed is as the file has it.
        let id = title(&deck(&s), 0);
        let (mut s, base) = opened(&bytes);
        s.execute("text.set", &json!({"id": id, "text": "x"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        assert!(String::from_utf8(parts(&out)["ppt/slides/slide1.xml"].clone()).unwrap().contains("<p:transition spd=\"slow\"><p:fade/></p:transition>"));
    }

    #[test]
    fn a_new_chart_has_a_workbook() {
        let (mut s, base) = opened(&foreign());
        s.execute("slide.go", &json!({"index": 0})).unwrap();
        s.execute("insert.chart", &json!({"type": "column"})).unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let p = parts(&out);
        let book = p.iter().find(|(n, _)| n.starts_with("ppt/embeddings/")).unwrap().1;
        assert_eq!(cell(book, "B1"), "Series 1");
        assert!(String::from_utf8(p["ppt/charts/chart2.xml"].clone()).unwrap().contains("<c:externalData r:id=\"rId1\">"));
        assert!(p.contains_key("ppt/charts/_rels/chart2.xml.rels"));
    }

    #[test]
    fn a_shape_drawn_two_ways_is_kept_until_it_is_changed() {
        let own = "<p:spTree><p:nvGrpSpPr/><mc:AlternateContent xmlns:mc=\"m\"><mc:Choice xmlns:p14=\"n\" Requires=\"p14\"><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"x\"/></p:nvSpPr><p:spPr/></p:sp></mc:Choice><mc:Fallback/></mc:AlternateContent><p:sp><p:nvSpPr><p:cNvPr id=\"4\"/></p:nvSpPr></p:sp></p:spTree>";
        let el = |t: &str| xml::parse(t.as_bytes()).unwrap().root;
        let made = |name: &str, last: &str| el(&format!("<p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"{name}\"/></p:nvSpPr><p:spPr/></p:sp>{last}</p:spTree>"));
        let four = "<p:sp><p:nvSpPr><p:cNvPr id=\"4\"/></p:nvSpPr></p:sp>";
        let text = |e: El| {
            let mut t = String::new();
            e.write(&mut t);
            t
        };
        assert!(text(patch(&el(own), &made("x", four), &made("x", ""))).contains("AlternateContent"));
        let changed = text(patch(&el(own), &made("x", four), &made("y", four)));
        assert!(!changed.contains("AlternateContent") && changed.contains("name=\"y\"") && changed.contains("xmlns:p14"));
    }

    /// Every kind of change the tools make to a slide is in the file, and
    /// is there when it is read again.
    #[test]
    fn what_the_tools_do_is_saved_and_read_again() {
        let bytes = foreign();
        const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let shape = |s: &Session| s.doc().unwrap().selected_shapes().first().map(|s| s.id.0);
        let all: &[(&str, &[(&str, serde_json::Value)])] = &[
            ("superscript", &[("title", json!(null)), ("format.superscript", json!({}))]),
            ("highlight", &[("title", json!(null)), ("format.highlight", json!({"color": "#FFFF00"}))]),
            ("spacing", &[("title", json!(null)), ("format.lineSpacing", json!({"lines": 1.5}))]),
            ("space before", &[("title", json!(null)), ("format.paragraph", json!({"spaceBefore": 12}))]),
            ("anchor", &[("title", json!(null)), ("format.anchor", json!({"anchor": "middle"}))]),
            ("columns", &[("title", json!(null)), ("format.columns", json!({"count": 2}))]),
            ("direction", &[("title", json!(null)), ("format.direction", json!({"dir": "rotate90"}))]),
            ("autofit", &[("title", json!(null)), ("format.autofit", json!({"mode": "shrink"}))]),
            ("justify", &[("title", json!(null)), ("format.justify", json!({}))]),
            ("scheme", &[("title", json!(null)), ("format.numbering", json!({"on": true, "scheme": "romanUcPeriod"}))]),
            ("bullet", &[("title", json!(null)), ("format.bullets", json!({"on": true, "char": "✓"}))]),
            ("link", &[("title", json!(null)), ("insert.hyperlink", json!({"url": "https://example.com/"}))]),
            ("link to a slide", &[("title", json!(null)), ("insert.hyperlink", json!({"slide": 0}))]),
            ("word art", &[("insert.wordArt", json!({"text": "Art", "style": 3}))]),
            ("number", &[("insert.slideNumber", json!({}))]),
            ("date", &[("insert.dateTime", json!({"format": "datetime1"}))]),
            ("chart", &[("insert.chart", json!({"type": "pie"}))]),
            ("chart's looks", &[("insert.chart", json!({"type": "bar"})), ("chart.options", json!({"title": "T", "legend": "b", "dataLabels": true})), ("chart.type", json!({"type": "line"}))]),
            ("chart's data", &[("insert.chart", json!({"type": "bar"})), ("chart.data", json!({"categories": ["a", "b"], "series": [{"name": "s", "values": [1, 2]}]}))]),
            ("smart art", &[("insert.smartArt", json!({"kind": "process", "items": ["a", "b", "c"]}))]),
            ("gradient", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.fill", json!({"gradient": {"stops": [[0, "#FF0000"], [1, "#0000FF"]], "angle": 90}}))]),
            ("line", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.line", json!({"color": "#FF0000", "width": 3, "dash": "dash"}))]),
            ("arrow", &[("shape.insert", json!({"preset": "line", "rect": [10, 10, 90, 50]})), ("shape.line", json!({"tail": "triangle"}))]),
            ("effects", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.effects", json!({"shadow": "outer", "softEdges": 3, "reflection": "half"}))]),
            ("glow", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.effects", json!({"glow": {"color": "#FF0000", "radius": 8}}))]),
            ("another shape", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.change", json!({"preset": "ellipse"})), ("shape.quickStyle", json!({"index": 9}))]),
            ("turned", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.rotateRight", json!({})), ("arrange.flipHorizontal", json!({}))]),
            ("alt text", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.altText", json!({"text": "a box"}))]),
            ("table's look", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.style", json!({"style": "medium2-accent2"})), ("table.options", json!({"totalRow": true, "firstColumn": true})), ("table.cellFill", json!({"color": "#00FF00", "cells": [[1, 1]]})), ("table.merge", json!({"from": [0, 0], "to": [0, 1]}))]),
            ("background", &[("design.background", json!({"color": "#112233"}))]),
            ("no graphics", &[("design.hideBackgroundGraphics", json!({"hide": true}))]),
            ("transition", &[("transition.set", json!({"kind": "push", "duration": 900})), ("transition.timing", json!({"after": 3000}))]),
            ("fade", &[("transition.set", json!({"kind": "fade"}))]),
            ("morph", &[("transition.set", json!({"kind": "morph"}))]),
            ("reveal", &[("transition.set", json!({"kind": "reveal"}))]),
            ("animation", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.add", json!({"effect": "fade"})), ("animation.timing", json!({"start": "afterPrevious", "duration": 700}))]),
            ("fly in", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.add", json!({"effect": "fly"}))]),
            ("bold", &[("title", json!(null)), ("format.bold", json!({}))]),
            ("italic", &[("title", json!(null)), ("format.italic", json!({}))]),
            ("underline", &[("title", json!(null)), ("format.underline", json!({}))]),
            ("struck", &[("title", json!(null)), ("format.strikethrough", json!({}))]),
            ("subscript", &[("title", json!(null)), ("format.subscript", json!({}))]),
            ("color", &[("title", json!(null)), ("format.color", json!({"color": "#AA2200"}))]),
            ("face", &[("title", json!(null)), ("format.font", json!({"family": "Georgia"}))]),
            ("size", &[("title", json!(null)), ("format.size", json!({"size": 31}))]),
            ("left", &[("title", json!(null)), ("format.alignLeft", json!({}))]),
            ("center", &[("title", json!(null)), ("format.alignCenter", json!({}))]),
            ("right", &[("title", json!(null)), ("format.alignRight", json!({}))]),
            ("indent", &[("title", json!(null)), ("format.indent", json!({}))]),
            ("symbol", &[("title", json!(null)), ("insert.symbol", json!({"text": "€"}))]),
            ("picture brighter", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.adjust", json!({"brightness": 0.2}))]),
            ("picture contrast", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.adjust", json!({"contrast": 0.4}))]),
            ("picture gray", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.adjust", json!({"grayscale": true}))]),
            ("picture see through", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.adjust", json!({"transparency": 0.5}))]),
            ("cropped", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.crop", json!({"left": 0.1, "top": 0.2, "right": 0.1, "bottom": 0}))]),
            ("another picture", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("picture.change", json!({"data": DOT}))]),
            ("foot date", &[("design.headerFooter", json!({"date": true}))]),
            ("foot slideNumber", &[("design.headerFooter", json!({"slideNumber": true}))]),
            ("foot footer", &[("design.headerFooter", json!({"footer": true, "footerText": "Foot"}))]),
            ("hidden", &[("slide.hide", json!({"hidden": true}))]),
            ("grouped", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [140, 80, 60, 50]})), ("edit.selectAll", json!({})), ("arrange.group", json!({}))]),
            ("ungrouped", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [140, 80, 60, 50]})), ("edit.selectAll", json!({})), ("arrange.group", json!({})), ("arrange.ungroup", json!({}))]),
            ("aligned left", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "left"}))]),
            ("aligned center", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "center"}))]),
            ("aligned right", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "right"}))]),
            ("aligned top", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "top"}))]),
            ("aligned middle", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "middle"}))]),
            ("aligned bottom", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.align", json!({"edge": "bottom"}))]),
            ("sent back", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [140, 80, 60, 50]})), ("arrange.sendToBack", json!({}))]),
            ("turned left", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("arrange.rotateLeft", json!({})), ("arrange.flipVertical", json!({}))]),
            ("insertRowAbove", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.insertRowAbove", json!({"row": 1}))]),
            ("insertRowBelow", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.insertRowBelow", json!({"row": 1}))]),
            ("insertColumnLeft", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.insertColumnLeft", json!({"col": 1}))]),
            ("insertColumnRight", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.insertColumnRight", json!({"col": 1}))]),
            ("deleteRow", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.deleteRow", json!({"row": 1}))]),
            ("deleteColumn", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.deleteColumn", json!({"col": 1}))]),
            ("distributeRows", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.distributeRows", json!({}))]),
            ("distributeColumns", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.distributeColumns", json!({}))]),
            ("split", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.merge", json!({"from": [0, 0], "to": [0, 1]})), ("table.split", json!({"cell": [0, 0]}))]),
            ("no gridlines", &[("insert.chart", json!({"type": "column"})), ("chart.options", json!({"gridlines": false, "legend": null}))]),
            ("two builds", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.set", json!({"effect": "fade"})), ("shape.insert", json!({"preset": "ellipse", "rect": [140, 80, 60, 50]})), ("animation.set", json!({"effect": "wipe"})), ("animation.move", json!({"index": 1, "to": 0}))]),
            ("a build gone", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.set", json!({"effect": "fade"})), ("animation.remove", json!({"index": 0}))]),
            // The rows under the first.
            ("larger", &[("title", json!(null)), ("format.grow", json!({}))]),
            ("smaller", &[("title", json!(null)), ("format.shrink", json!({}))]),
            ("capitals", &[("title", json!(null)), ("format.case", json!({"mode": "upper"}))]),
            ("small capitals", &[("title", json!(null)), ("format.caps", json!({"caps": "small"}))]),
            ("spread", &[("title", json!(null)), ("format.spacing", json!({"pt": 3}))]),
            ("shadowed words", &[("title", json!(null)), ("format.textShadow", json!({"on": true}))]),
            ("outlined words", &[("title", json!(null)), ("format.textOutline", json!({"color": "#FF0000", "width": 1}))]),
            ("no wrap", &[("title", json!(null)), ("format.wrap", json!({"on": false}))]),
            ("margins", &[("title", json!(null)), ("format.margins", json!({"left": 12, "top": 6}))]),
            ("stacked", &[("title", json!(null)), ("format.direction", json!({"dir": "stacked"}))]),
            ("fits the words", &[("title", json!(null)), ("format.autofit", json!({"mode": "resize"}))]),
            ("right to left", &[("title", json!(null)), ("format.rtl", json!({"on": true}))]),
            ("a bullet of a color", &[("title", json!(null)), ("format.bullets", json!({"on": true, "char": "◆", "color": "#AA0000", "size": 80}))]),
            ("numbered from three", &[("title", json!(null)), ("format.numbering", json!({"on": true, "scheme": "circleNumDbPlain", "start": 3}))]),
            ("distributed", &[("title", json!(null)), ("format.paragraph", json!({"align": "distributed"}))]),
            ("shapes union", &[("edit.selectAll", json!({})), ("edit.delete", json!({})), ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [60, 30, 90, 50]})), ("edit.selectAll", json!({})), ("shape.merge", json!({"op": "union"}))]),
            ("shapes combine", &[("edit.selectAll", json!({})), ("edit.delete", json!({})), ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [60, 30, 90, 50]})), ("edit.selectAll", json!({})), ("shape.merge", json!({"op": "combine"}))]),
            ("shapes fragment", &[("edit.selectAll", json!({})), ("edit.delete", json!({})), ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [60, 30, 90, 50]})), ("edit.selectAll", json!({})), ("shape.merge", json!({"op": "fragment"}))]),
            ("shapes intersect", &[("edit.selectAll", json!({})), ("edit.delete", json!({})), ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [60, 30, 90, 50]})), ("edit.selectAll", json!({})), ("shape.merge", json!({"op": "intersect"}))]),
            ("shapes subtract", &[("edit.selectAll", json!({})), ("edit.delete", json!({})), ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.insert", json!({"preset": "ellipse", "rect": [60, 30, 90, 50]})), ("edit.selectAll", json!({})), ("shape.merge", json!({"op": "subtract"}))]),
            ("quick style", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.quickStyle", json!({"index": 23}))]),
            ("an action", &[("insert.actionButton", json!({"kind": "forward"}))]),
            ("a comment", &[("comment.add", json!({"text": "Why?"}))]),
            ("a comment answered", &[("comment.add", json!({"text": "Why?"})), ("comment.reply", json!({"index": 0, "text": "So."}))]),
            ("column width", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.columnWidth", json!({"col": 1, "width": 50}))]),
            ("row height", &[("insert.table", json!({"rows": 3, "cols": 3})), ("table.rowHeight", json!({"row": 1, "height": 70}))]),
            ("ground gradient", &[("design.background", json!({"gradient": {"stops": [[0, "#FF0000"], [1, "#0000FF"]], "angle": 90}}))]),
            ("ground picture", &[("design.background", json!({"picture": DOT}))]),
            ("ground none", &[("design.background", json!({"color": "#112233"})), ("design.background", json!({"reset": true}))]),
            ("picture fill", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.fill", json!({"picture": DOT}))]),
            ("no fill", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.fill", json!({"none": true}))]),
            ("see through", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.fill", json!({"transparency": 0.5}))]),
            ("animations gone", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.set", json!({"effect": "fade"})), ("animation.clear", json!({}))]),
            ("delayed", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.set", json!({"effect": "fade"})), ("animation.timing", json!({"delay": 500}))]),
            ("two on one", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.add", json!({"effect": "fade"})), ("animation.add", json!({"effect": "pulse"}))]),
            ("picture outline", &[("insert.picture", json!({"data": DOT, "rect": [20, 20, 100, 80]})), ("shape.line", json!({"color": "#FF0000", "width": 3}))]),
            ("a comment gone", &[("comment.add", json!({"text": "One"})), ("comment.add", json!({"text": "Two"})), ("comment.delete", json!({"index": 0}))]),
            ("turned a little", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.rotate", json!({"deg": 20}))]),
            ("theme gradient", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.fill", json!({"gradient": {"stops": [[0, {"scheme": "accent2", "lumMod": 40000, "lumOff": 60000}], [1, "accent2"]], "angle": 45}}))]),
            ("on every slide", &[("transition.set", json!({"kind": "push"})), ("transition.applyAll", json!({}))]),
            ("a time alone", &[("transition.set", json!({"kind": "fade"})), ("transition.timing", json!({"after": 2000})), ("transition.timing", json!({"onClick": false}))]),
            ("turned upright", &[("design.slideSize", json!({"w": 540, "h": 960}))]),
            ("effects gone", &[("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("shape.effects", json!({"shadow": "inner", "glow": {"color": "#FF0000", "radius": 8}})), ("shape.effects", json!({"shadow": "none"})), ("shape.effects", json!({"glow": null}))]),
        ];
        // Every one the galleries offer.
        use super::super::{more::TABLES, tools};
        use deckcraft_model::anim::AnimClass;
        let mut offered: Vec<(&str, Vec<(&str, serde_json::Value)>)> = tools::MOVES.iter().map(|(id, _)| (*id, vec![("transition.set", json!({ "kind": id }))])).collect();
        for (id, _) in tools::MOVES {
            offered.extend(tools::ways(id, None).into_iter().map(|(o, _)| (id, vec![("transition.set", json!({"kind": id})), ("transition.options", json!({ "option": o }))])));
        }
        for class in [AnimClass::Entrance, AnimClass::Emphasis, AnimClass::Exit, AnimClass::Path] {
            for (id, _) in tools::effects_of(class) {
                let one = vec![("shape.insert", json!({"preset": "rect", "rect": [10, 10, 90, 50]})), ("animation.add", json!({"effect": id, "class": class.xml()}))];
                offered.extend(tools::ways(id, Some(class)).into_iter().map(|(o, _)| (*id, [one.clone(), vec![("animation.options", json!({ "option": o }))]].concat())));
                offered.push((*id, one));
            }
        }
        offered.extend(TABLES.iter().map(|(key, _)| (*key, vec![("insert.table", json!({"rows": 3, "cols": 3})), ("table.style", json!({"style": format!("{key}-accent6")}))])));
        offered.extend((0..4).map(|n| ("word art", vec![("insert.wordArt", json!({"text": "Art", "style": n}))])));
        let all = all.iter().map(|(name, steps)| (*name, *steps)).chain(offered.iter().map(|(name, steps)| (*name, &steps[..])));
        // The same said as another program says it: a color by its name, a
        // transition by itself.
        let other = with(&bytes, &|name, text| if name == "ppt/slides/slide2.xml" { named_color(&text.replace("</p:sld>", "<p:transition><p:fade/></p:transition></p:sld>")) } else { text }, &[]);
        assert!(String::from_utf8(parts(&other)["ppt/slides/slide2.xml"].clone()).unwrap().contains("prstClr"));
        let mut lost = Vec::new();
        for ((name, steps), bytes) in all.flat_map(|a| [(a, &bytes), (a, &other)]) {
            let (mut s, base) = opened(bytes);
            s.execute("slide.go", &json!({"index": 1})).unwrap();
            let mut bad = None;
            for (id, p) in steps {
                let done = if *id == "title" {
                    let t = title(&deck(&s), 1);
                    s.execute("text.edit", &json!({"id": t})).and_then(|_| s.execute("text.selectAll", &json!({})))
                } else {
                    s.execute(id, p)
                };
                if let Err(e) = done {
                    bad = Some(format!("{name}: {id}: {e}"));
                }
            }
            let _ = shape(&s);
            if let Some(bad) = bad {
                lost.push(bad);
                continue;
            }
            let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
            if let Some(what) = twice(&out) {
                lost.push(format!("{name}: {what}"));
            }
            crate::office_faces::leave(&format!("p {name}"), "pptm", &out);
            let back = deckcraft_pptx::import(&out).unwrap();
            // What moves is by the name it was given. A way the file says
            // nothing of is the first there is.
            let first = |a: &deckcraft_model::anim::Animation| if a.option.is_empty() { deckcraft_model::anim::animation_info(&a.effect, a.class).and_then(|i| i.5.first()).map_or(String::new(), |o| o.to_string()) } else { a.option.clone() };
            let now = deck(&s);
            let moves = |d: &Presentation| (d.slides[1].transition.as_ref().map(|t| (t.kind.clone(), t.option.clone(), t.advance_on_click, t.advance_after_ms)), d.slides[1].animations.iter().map(|a| (a.effect.clone(), a.class, first(a), a.path.clone())).collect::<Vec<_>>());
            if moves(&now) != moves(&back) {
                lost.push(format!("{name}: {:?} came back as {:?}", moves(&now), moves(&back)));
            }
            // What the engine itself keeps through a file of its own.
            let own = deckcraft_pptx::import(&deckcraft_pptx::export(&deck(&s)).unwrap()).unwrap();
            let bare = |d: &Presentation| {
                let mut d = d.clone();
                Arc::make_mut(&mut d.slides[1]).comments.clear();
                d
            };
            if let Some(what) = unlike(&bare(&own), &bare(&back), 1) {
                lost.push(format!("{name}: {what}"));
            }
            let said = |d: &Presentation| d.slides[1].comments.iter().map(|c| (c.text.clone(), c.author.clone(), c.replies.iter().map(|r| (r.text.clone(), r.author.clone())).collect::<Vec<_>>())).collect::<Vec<_>>();
            assert_eq!(said(&now), said(&back), "{name}");
            // And whether the engine keeps it at all.
            if let Some(what) = unlike(&deck(&s), &back, 1) {
                eprintln!("{name}, by the engine: {what}");
            }
        }
        assert!(lost.is_empty(), "{lost:#?}");
    }

    /// What is a cell's own is no command of the engine's: its lines, where
    /// its words stand and which way they run, and the room round them.
    #[test]
    fn what_is_done_to_cells_is_saved() {
        use deckcraft_model::text::{Anchor, TextDir};
        let (mut s, base) = opened(&foreign());
        s.execute("slide.go", &json!({"index": 1})).unwrap();
        let id = ShapeId(s.execute("insert.table", &json!({"rows": 3, "cols": 3})).unwrap()["id"].as_u64().unwrap() as u32);
        s.edit(|deck, sel| {
            let Some(ShapeKind::Table(table)) = deckcraft_engine::shapes_mut(deck, sel).and_then(|l| deckcraft_model::find_shape_mut(l, id)).map(|s| &mut s.kind) else { unreachable!() };
            super::super::tools::edged(table, (0, 0), (1, 1), "all", &deckcraft_model::Line::solid(deckcraft_model::ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.));
            super::super::tools::edged(table, (2, 2), (2, 2), "none", &deckcraft_model::Line::solid(deckcraft_model::ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1), 1.));
            let cell = table.cell_mut(1, 1).unwrap();
            (cell.anchor, cell.vertical, cell.margins) = (Some(Anchor::Bottom), Some(TextDir::Vertical270), Some([3., 4., 5., 6.]));
            Ok(())
        })
        .unwrap();
        let (out, _) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        let table = |d: &Presentation| match &d.slides[1].shapes.last().unwrap().kind {
            ShapeKind::Table(t) => t.clone(),
            _ => unreachable!(),
        };
        let (now, was) = (table(&back), table(&deck(&s)));
        let own = |t: &deckcraft_model::Table| t.rows.iter().flat_map(|r| &r.cells).map(|c| (c.borders.clone().map(|b| b.map(|l| (l.fill, l.width.filter(|w| *w > 0.)))), c.anchor, c.vertical, c.margins)).collect::<Vec<_>>();
        assert_eq!(own(&now), own(&was));
        assert_eq!(twice(&out), None);
    }

    /// The first run's color of a slide said by a name.
    fn named_color(text: &str) -> String {
        let (from, to) = (text.find("<a:rPr").unwrap(), text.find("<a:t>").unwrap());
        format!("{}<a:rPr lang=\"en-US\"><a:solidFill><a:prstClr val=\"red\"/></a:solidFill></a:rPr>{}", &text[..from], &text[to..])
    }

    /// The first element of a package that has two of what stands alone in
    /// one, which PowerPoint takes for a broken file.
    fn twice(bytes: &[u8]) -> Option<String> {
        let lists = ["duotone", "fillStyleLst", "bgFillStyleLst"];
        parts(bytes).into_iter().filter(|(n, _)| n.ends_with(".xml")).find_map(|(name, text)| {
            let mut bad = None;
            xml::parse(&text)?.root.each(&mut |e| {
                let sets: Vec<usize> = e.els().filter_map(one_of).collect();
                let moves = e.els().filter(|c| c.is("transition") || (c.is("AlternateContent") && c.els().any(|x| x.child("transition").is_some()))).count();
                if !lists.contains(&local(&e.name)) && (moves > 1 || sets.iter().enumerate().any(|(i, x)| sets[..i].contains(x))) {
                    bad = Some(format!("{name}: two in {}", e.name));
                }
            });
            bad
        })
    }

    /// Where a slide of two decks differs, the numbers of its shapes and of
    /// its pictures left out.
    fn unlike(a: &Presentation, b: &Presentation, n: usize) -> Option<String> {
        fn plain(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(o) => {
                    o.retain(|k, v| !matches!(k.as_str(), "id" | "shape" | "layout" | "media" | "raw" | "raw_ext" | "raw_xml" | "body_raw" | "smart") && !v.is_null());
                    o.values_mut().for_each(plain);
                }
                serde_json::Value::Array(l) => l.iter_mut().for_each(plain),
                serde_json::Value::Number(x) => *v = json!((x.as_f64().unwrap_or(0.) * 100.).round() / 100.),
                _ => {}
            }
        }
        fn first(a: &serde_json::Value, b: &serde_json::Value, at: &str) -> Option<String> {
            use serde_json::Value::{Array, Null, Object};
            match (a, b) {
                (Object(x), Object(y)) => x.keys().chain(y.keys()).find_map(|k| first(x.get(k).unwrap_or(&Null), y.get(k).unwrap_or(&Null), &format!("{at}.{k}"))),
                (Array(x), Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (x, y))| first(x, y, &format!("{at}[{i}]"))),
                _ if a == b => None,
                _ => Some(format!("{at}: {} / {}", a.to_string().chars().take(160).collect::<String>(), b.to_string().chars().take(160).collect::<String>())),
            }
        }
        let of = |d: &Presentation| {
            let mut v = serde_json::to_value(&*d.slides[n]).unwrap();
            plain(&mut v);
            v
        };
        first(&of(a), &of(b), "")
    }

    #[test]
    fn a_design_goes_into_the_masters_own_parts() {
        let bytes = foreign();
        let theme = "ppt/theme/theme1.xml";
        let run = |steps: &[(&str, serde_json::Value)]| {
            let (mut s, base) = opened(&bytes);
            for (id, p) in steps {
                s.execute(id, p).unwrap();
            }
            let (out, next) = base.write(&deck(&s), &Born::new(), "pptm").unwrap();
            assert_eq!(twice(&out), None);
            let back = deckcraft_pptx::import(&out).unwrap();
            // Saved again with nothing done, it is the same file.
            let (again, _) = next.write(&deck(&s), &Born::new(), "pptm").unwrap();
            assert_eq!(differ(&out, &again), Vec::<String>::new());
            (deck(&s), back, differ(&bytes, &out))
        };
        let (now, back, parts) = run(&[("design.colors", json!({"colors": {"accent1": "#123456"}}))]);
        assert_eq!(parts, [theme]);
        assert_eq!(back.masters[0].theme.colors, now.masters[0].theme.colors);
        let (now, back, parts) = run(&[("design.fonts", json!({"major": "Georgia", "minor": "Verdana"}))]);
        assert_eq!(parts, [theme]);
        assert_eq!(back.masters[0].theme.fonts.minor.latin, now.masters[0].theme.fonts.minor.latin);
        let mut s = Session::with_new();
        let names = s.execute("design.themes", &json!({})).unwrap();
        for name in names["themes"].as_array().unwrap() {
            let (now, back, _) = run(&[("design.theme", json!({"name": name["name"]}))]);
            assert_eq!(back.masters[0].theme.colors, now.masters[0].theme.colors, "{name}");
            assert_eq!(back.masters[0].theme.format, now.masters[0].theme.format, "{name}");
        }
        let (now, back, _) = run(&[("design.slideSize", json!({"preset": "standard"}))]);
        assert_eq!(back.slide_size, now.slide_size);
        assert_eq!(back.masters[0].layouts[1].shapes[0].xfrm.map(|x| x.w.round()), now.masters[0].layouts[1].shapes[0].xfrm.map(|x| x.w.round()));
    }

    /// Saved, read again, and saved once more from that with nothing done.
    fn through(s: &Session, base: &Base) -> (Vec<u8>, Presentation) {
        let (out, next) = base.write(&deck(s), &Born::new(), "pptm").unwrap();
        assert_eq!(twice(&out), None);
        let (again, _) = next.write(&deck(s), &Born::new(), "pptm").unwrap();
        assert_eq!(differ(&out, &again), Vec::<String>::new());
        let back = deckcraft_pptx::import(&out).unwrap();
        (out, back)
    }

    #[test]
    fn sections_are_made_named_moved_and_taken_away() {
        let of = |d: &Presentation| d.sections.iter().map(|s| (s.name.clone(), s.slides.len())).collect::<Vec<_>>();
        let (mut s, base) = opened(&foreign());
        let first = String::from_utf8(parts(&foreign())["ppt/presentation.xml"].clone()).unwrap();
        let number = |t: &str| t.split("<p14:section ").nth(1).and_then(|t| t.split("id=\"").nth(1)).and_then(|t| t.split('"').next()).unwrap().to_string();
        s.execute("section.add", &json!({"name": "A & B", "at": 2})).unwrap();
        s.execute("section.rename", &json!({"index": 0, "name": "起"})).unwrap();
        let (out, back) = through(&s, &base);
        assert_eq!(of(&back), of(&deck(&s)));
        assert_eq!(back.sections.last().unwrap().name, "A & B");
        assert!(!number(&first).is_empty() && String::from_utf8(parts(&out)["ppt/presentation.xml"].clone()).unwrap().contains(&number(&first)) , "a section that was there keeps its number");
        s.execute("section.move", &json!({"index": 2, "to": 0})).unwrap();
        assert_eq!(of(&through(&s, &base).1), of(&deck(&s)));
        s.execute("section.removeAll", &json!({})).unwrap();
        let (out, back) = through(&s, &base);
        assert!(back.sections.is_empty() && !String::from_utf8(parts(&out)["ppt/presentation.xml"].clone()).unwrap().contains("sectionLst"));
        // And the first of a file that had none.
        let (mut s, base) = opened(&out);
        s.execute("section.add", &json!({"name": "New", "at": 1})).unwrap();
        assert_eq!(of(&through(&s, &base).1), of(&deck(&s)));
    }

    #[test]
    fn a_show_is_set_up_in_the_file() {
        let (mut s, base) = opened(&foreign());
        s.execute("show.setup", &json!({"type": "kiosk", "noNarration": true, "noAnimation": true, "useTimings": false, "from": 1, "to": 2})).unwrap();
        s.execute("show.customShow", &json!({"name": "短 & short", "slides": [2, 0]})).unwrap();
        s.edit(|d, _| {
            d.show.show_media_controls = false;
            d.show.read_only = true;
            d.raw_ext = Some("<p:ext xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" uri=\"{EFAFB233-063F-42B5-8137-9DF3F51BA10A}\"><p15:sldGuideLst xmlns:p15=\"http://schemas.microsoft.com/office/powerpoint/2012/main\"><p15:guide id=\"1\" pos=\"3840\"/></p15:sldGuideLst></p:ext>".into());
            Ok(())
        })
        .unwrap();
        let (out, back) = through(&s, &base);
        let now = deck(&s);
        assert_eq!((&back.show.show_type, back.show.loop_until_esc, back.show.without_narration, back.show.without_animation, back.show.use_timings, back.show.range), (&now.show.show_type, true, true, true, false, Some((1, 2))));
        assert_eq!(back.custom_shows.iter().map(|c| (c.name.clone(), c.slides.iter().map(|id| back.slide_index(*id)).collect::<Vec<_>>())).collect::<Vec<_>>(), [("短 & short".to_string(), vec![Some(2), Some(0)])]);
        assert!(back.show.read_only && !back.show.show_media_controls);
        assert!(back.raw_ext.unwrap().contains("sldGuideLst"));
        assert!(String::from_utf8(parts(&out)["ppt/presProps.xml"].clone()).unwrap().contains("showMediaCtrls"));
        // One of its shows alone, by its name.
        s.edit(|d, _| {
            d.show.custom_show = Some("短 & short".into());
            Ok(())
        })
        .unwrap();
        assert_eq!(through(&s, &base).1.show.custom_show.as_deref(), Some("短 & short"));
        s.execute("show.customShow", &json!({"name": "短 & short", "delete": true})).unwrap();
        assert!(through(&s, &base).1.custom_shows.is_empty());
    }

    #[test]
    fn layouts_come_and_go_with_their_master() {
        let (mut s, base) = opened(&foreign());
        s.execute("view.slideMaster", &json!({"layout": 1})).unwrap();
        s.execute("master.insertLayout", &json!({"name": "我的版式"})).unwrap();
        s.execute("master.insertPlaceholder", &json!({"kind": "picture", "rect": [100, 100, 200, 120]})).unwrap();
        let (out, back) = through(&s, &base);
        let names = |d: &Presentation| d.masters[0].layouts.iter().map(|l| (l.name.clone(), l.shapes.len())).collect::<Vec<_>>();
        assert_eq!(names(&back), names(&deck(&s)));
        assert!(names(&back).iter().any(|n| n.0 == "我的版式"));
        // A slide of it, and then another taken away.
        s.execute("view.closeMaster", &json!({})).unwrap();
        s.execute("slide.new", &json!({"layout": "我的版式"})).unwrap();
        let spare = deck(&s).masters[0].layouts.iter().position(|l| deck(&s).slides.iter().all(|x| x.layout != l.id)).unwrap();
        s.execute("view.slideMaster", &json!({"layout": spare})).unwrap();
        s.execute("master.deleteLayout", &json!({})).unwrap();
        let (less, back) = through(&s, &base);
        assert_eq!(names(&back), names(&deck(&s)));
        assert_eq!(back.slides.iter().map(|x| back.layout(x.layout).unwrap().1.name.clone()).collect::<Vec<_>>(), deck(&s).slides.iter().map(|x| deck(&s).layout(x.layout).unwrap().1.name.clone()).collect::<Vec<_>>());
        let count = |b: &[u8]| parts(b).keys().filter(|k| k.starts_with("ppt/slideLayouts/slideLayout")).count();
        assert_eq!(count(&less), count(&out) - 1);
        // A size given to all of them makes no more of them.
        let (mut s, base) = opened(&foreign());
        s.execute("design.slideSize", &json!({"preset": "standard"})).unwrap();
        assert_eq!(count(&through(&s, &base).0), count(&foreign()));
    }

    /// Any deck named in `FILE_VIEW_DECKS` (`:` between), opened, one word put
    /// in each slide that has words, saved, and compared: for files of
    /// other programs, which are not kept here.
    #[test]
    fn decks_of_other_programs_keep_their_parts() {
        for path in std::env::var("FILE_VIEW_DECKS").unwrap_or_default().split(':').filter(|p| !p.is_empty()) {
            let bytes = std::fs::read(path).unwrap();
            let ext = path.rsplit('.').next().unwrap().to_lowercase();
            let (mut s, base) = opened(&bytes);
            let at = std::time::Instant::now();
            let (same, _) = base.write(&deck(&s), &Born::new(), &ext).unwrap();
            assert_eq!(differ(&bytes, &same), Vec::<String>::new(), "{path}");
            for n in 0..deck(&s).slides.len() {
                let d = deck(&s);
                let Some(id) = d.slides[n].shapes.iter().find(|x| x.text.as_ref().is_some_and(|t| !t.is_empty())).map(|x| x.id.0) else { continue };
                s.execute("slide.go", &json!({"index": n})).unwrap();
                s.execute("text.edit", &json!({"id": id})).unwrap();
                s.execute("text.insert", &json!({"text": "改"})).unwrap();
            }
            let (out, _) = base.write(&deck(&s), &Born::new(), &ext).unwrap();
            eprintln!("{path}: {:?} in {:?}", differ(&bytes, &out), at.elapsed());
            if let Ok(dir) = std::env::var("FILE_VIEW_DECKS_OUT") {
                std::fs::write(std::path::Path::new(&dir).join(std::path::Path::new(path).file_name().unwrap()), &out).unwrap();
            }
        }
    }

    /// What `parts` makes goes into the slide's own XML with its parts, is not written twice, and is itself when it is moved.
    #[test]
    fn a_diagram_an_equation_and_an_icon_are_the_slides_own() {
        use crate::parts::{diagram, equation, icons, sample, take, Frame, Home, Theme};
        let (mut s, base) = opened(&foreign());
        let theme = Theme::default();
        let frame = |id| Frame { home: Home::Slide, id, name: "Thing".into(), alt: String::new(), at: (40., 40.), size: (300., 200.) };
        let mut d = diagram::Diagram::new(diagram::Layout::of("process1").unwrap());
        d.set_text(0, "First");
        let mut deck_ = deck(&s);
        for piece in [d.piece(&frame(90), &theme).unwrap(), equation::Equation::linear("a/b").piece(&frame(91), &theme).unwrap(), icons::named("heart").unwrap().piece(Default::default(), &Default::default(), &theme, &frame(92)).unwrap()] {
            let deck = Arc::make_mut(&mut deck_);
            let xml = take::slide(&piece, &mut |name, kind, bytes| deck.add_media(name, kind, bytes).0);
            let preview = deck.add_media("preview.png", "image/png", piece.picture.to_vec());
            let id = ShapeId(deck.alloc_id());
            let kind = ShapeKind::Opaque { xml, preview: Some(preview), label: "Thing".into() };
            Arc::make_mut(&mut deck.slides[0]).shapes.push(Shape { id, xfrm: Some(deckcraft_engine::geom::Xfrm::new(40., 40., 300., 200.)), kind, ..Default::default() });
        }
        let (out, base) = base.write(&deck_, &Born::new(), "pptm").unwrap();
        let read = |out: &[u8]| {
            let files = sample::read(out);
            let part = files.keys().filter(|k| k.starts_with("ppt/slides/slide")).find(|k| String::from_utf8_lossy(&files[*k]).contains("relIds")).unwrap().clone();
            let xml = String::from_utf8_lossy(&files[&part]).into_owned();
            assert!(xml.contains("a14:m") && xml.contains("svgBlip") && !files.values().any(|b| String::from_utf8_lossy(b).contains("\"studio")), "{xml}");
            let source = diagram::Source::of(&xml, &|id| sample::related(&files, &part, id)).unwrap();
            assert!(source.drawing.is_some());
            let got = diagram::Diagram::read(source).unwrap();
            assert_eq!((got.items()[0].text.as_str(), got.is_changed()), ("First", false));
            files.keys().filter(|k| k.contains("diagrams/")).count()
        };
        assert_eq!(read(&out), 5);
        let slide = Arc::make_mut(&mut Arc::make_mut(&mut deck_).slides[0]);
        slide.shapes.iter_mut().filter(|s| matches!(s.kind, ShapeKind::Opaque { .. })).for_each(|s| s.xfrm.as_mut().unwrap().x += 60.);
        let (out, _) = base.write(&deck_, &Born::new(), "pptm").unwrap();
        assert_eq!(read(&out), 5);
        s.execute("slide.go", &json!({"index": 0})).unwrap();
    }
}
