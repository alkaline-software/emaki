//! Diagrams (SmartArt): an outline of words set out by a layout, in some of
//! the theme's colors and one of its styles. Read from Office's parts and
//! written as them; one that is not changed goes back part for part as it
//! was, and one that is keeps the looks of its words and its shapes' own.
//!
//! `catalog.rs` has the layouts, `lay.rs` where their shapes stand,
//! `look.rs` the colors and styles, `write.rs` the parts, and the views are
//! `card.rs` (the gallery), `pane.rs` (the text pane) and `tools.rs` (the
//! page of tools).

mod card;
mod catalog;
mod lay;
mod look;
mod pane;
mod tools;
mod write;

use std::sync::Arc;

use super::xml::{self, El, Node};
use super::{part_id, picture_part, Frame, Home, Part, Piece, Theme, REL, REL_IMAGE};
use crate::i18n::{phrase, t};

pub use card::{DiagramCard, DiagramPicked, Of as Gallery};
pub use catalog::{Group, Layout, LAYOUTS};
pub use look::{color_said, style_said, COLORS, STYLES};
pub use pane::{TextPane, TextPaneEvent};
pub use tools::{breaks, owns, page, run, Draws, Now};

/// The tool of the Insert page and the page of the thing.
pub const INSERT: (&str, &str) = ("icons/sitemap.svg", phrase("Diagram"));

/// The most a diagram says: Office's own takes more, and nobody reads them.
const MOST: usize = 200;
const DEEPEST: u8 = 8;

/// What an empty item shows: words that ask for words, as Office has them.
fn hint() -> String {
    "[Text]".into()
}

/// The same in the window's language, for the picture here.
fn hint_shown() -> String {
    format!("[{}]", t("Text"))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// Its words, a line for each paragraph; none shows what asks for them.
    pub text: String,
    /// How deep it is: 0 for a thing, 1 for what is under it.
    pub level: u8,
    /// An assistant, in a chart of an organization.
    pub helper: bool,
    pub picture: Option<Picture>,
    id: String,
    /// The point it was read from.
    kept: Option<El>,
}

/// An item's picture, its bytes and what they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// `png`, `jpeg`, `gif` or `svg`.
    pub ext: &'static str,
    pub bytes: Arc<Vec<u8>>,
}

impl Item {
    pub fn new(text: impl Into<String>, level: u8) -> Item {
        Item { text: text.into(), level, id: fresh_id(), ..Default::default() }
    }
}

/// An id no other point has: Office copies a diagram by these.
fn fresh_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    // Spread over all its digits (a step of splitmix).
    let mix = |mut z: u64| {
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let n = COUNT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let (a, b) = (mix(now.wrapping_add(n)), mix(now.rotate_left(32) ^ n ^ u64::from(std::process::id())));
    format!("{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFF, 0x8000 | (b >> 48) & 0x3FFF, b & 0xFFFF_FFFF_FFFF)
}

/// The five parts of a diagram as a file has them, each with what it names.
#[derive(Clone, Debug)]
pub struct Source {
    pub data: Part,
    pub layout: Part,
    pub style: Part,
    pub colors: Part,
    pub drawing: Option<Part>,
}

impl Source {
    /// The parts of the diagram whose frame this is (`p:graphicFrame`,
    /// `xdr:graphicFrame`, or the `a:graphic` of a page's box): `part` gives
    /// the one a relationship names, from the part the frame is in.
    pub fn of(frame: &str, part: &dyn Fn(&str) -> Option<Part>) -> Option<Source> {
        let doc = xml::parse(frame.as_bytes())?;
        let ids = if doc.root.is("relIds") { Some(&doc.root) } else { doc.root.find("relIds") }?;
        let of = |name: &str| part(ids.spaced(name)?);
        let data = of("dm")?;
        let drawing = xml::parse(&data.bytes).and_then(|d| d.root.find("dataModelExt")?.attr("relId").map(str::to_string)).and_then(|id| part(&id));
        Some(Source { data, layout: of("lo")?, style: of("qs")?, colors: of("cs")?, drawing })
    }
}

/// A part by its relationship, as a host has it from its package: none for one no part here knows.
pub fn part_of(id: &str, rel: &str, ext: &str, bytes: Vec<u8>, own: Vec<Part>) -> Option<Part> {
    let end = rel.rsplit('/').next()?;
    let (rel, kind, folder, stem, ext) = match end {
        "diagramData" => (RELS[0], KINDS[0], "diagrams", "data", "xml"),
        "diagramLayout" => (RELS[1], KINDS[1], "diagrams", "layout", "xml"),
        "diagramQuickStyle" => (RELS[2], KINDS[2], "diagrams", "quickStyle", "xml"),
        "diagramColors" => (RELS[3], KINDS[3], "diagrams", "colors", "xml"),
        "diagramDrawing" => (RELS[4], KINDS[4], "diagrams", "drawing", "xml"),
        "image" => {
            let (ext, kind) = match ext.to_ascii_lowercase().as_str() {
                "jpg" | "jpeg" | "jfif" => ("jpeg", "image/jpeg"),
                "gif" => ("gif", "image/gif"),
                "svg" => ("svg", "image/svg+xml"),
                "emf" => ("emf", "image/x-emf"),
                "wmf" => ("wmf", "image/x-wmf"),
                "tif" | "tiff" => ("tiff", "image/tiff"),
                "bmp" => ("bmp", "image/bmp"),
                "wdp" => ("wdp", "image/vnd.ms-photo"),
                _ => ("png", "image/png"),
            };
            (REL_IMAGE, kind, "media", "image", ext)
        }
        _ => return None,
    };
    Some(Part { id: id.into(), rel, kind, folder, stem, ext, bytes: Arc::new(bytes), own })
}

const RELS: [&str; 5] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramLayout",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramQuickStyle",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramColors",
    "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing",
];

const KINDS: [&str; 5] = [
    "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
    "application/vnd.openxmlformats-officedocument.drawingml.diagramLayout+xml",
    "application/vnd.openxmlformats-officedocument.drawingml.diagramStyle+xml",
    "application/vnd.openxmlformats-officedocument.drawingml.diagramColors+xml",
    "application/vnd.ms-office.drawingml.diagramDrawing+xml",
];

#[derive(Clone, Debug)]
pub struct Diagram {
    items: Vec<Item>,
    /// Its layout's address in a file, one drawn here or not.
    layout: String,
    /// The ids of its colors and its style: `accent1_2`, `simple1`.
    colors: String,
    style: String,
    reversed: bool,
    doc: String,
    /// What is behind it, as it was read.
    ground: Option<String>,
    source: Option<Arc<Source>>,
    changed: bool,
}

impl PartialEq for Diagram {
    fn eq(&self, other: &Self) -> bool {
        (&self.items, &self.layout, &self.colors, &self.style, self.reversed) == (&other.items, &other.layout, &other.colors, &other.style, other.reversed)
    }
}

impl Diagram {
    /// A new one, with as many empty items as Office begins it with.
    pub fn new(layout: &'static Layout) -> Diagram {
        let mut items = Vec::new();
        fn fill(items: &mut Vec<Item>, level: u8, below: &[usize]) {
            let Some((n, below)) = below.split_first() else { return };
            for _ in 0..*n {
                items.push(Item::new("", level));
                fill(items, level + 1, below);
            }
        }
        for _ in 0..layout.begins.0 {
            items.push(Item::new("", 0));
            fill(&mut items, 1, layout.begins.1);
        }
        Diagram { items, layout: layout.address(), colors: "accent1_2".into(), style: "simple1".into(), reversed: false, doc: fresh_id(), ground: None, source: None, changed: true }
    }

    /// One of an outline: the words of a list, a level each, for a list made a diagram.
    pub fn of(layout: &'static Layout, outline: &[(String, u8)]) -> Diagram {
        let mut d = Diagram::new(layout);
        d.set_outline(outline);
        d
    }

    /// Reads one from its parts.
    pub fn read(source: Source) -> Option<Diagram> {
        let model = xml::parse(&source.data.bytes)?.root;
        let points: std::collections::HashMap<&str, &El> = model.child("ptLst")?.els().filter_map(|p| Some((p.attr("modelId")?, p))).collect();
        let doc = points.values().find(|p| p.attr("type") == Some("doc"))?;
        let doc_id = doc.attr("modelId")?.to_string();
        let set = doc.child("prSet");
        let said = |name: &str, or: &str| set.and_then(|s| s.attr(name)).unwrap_or(or).to_string();
        // A number after it tells two of one name apart in a file.
        let end = |address: String| if address.contains("/2005/8/") { address.rsplit('/').next().and_then(|a| a.split('#').next()).unwrap_or("").to_string() } else { address };
        let mut ties: Vec<(&str, &str, i64)> = model
            .child("cxnLst")
            .into_iter()
            .flat_map(El::els)
            .filter(|c| c.attr("type").is_none_or(|t| t == "parOf"))
            .filter_map(|c| Some((c.attr("srcId")?, c.attr("destId")?, c.attr("srcOrd").and_then(|o| o.parse().ok()).unwrap_or(0))))
            .collect();
        ties.sort_by_key(|t| t.2);
        // The pictures of its things, by the point each is shown at.
        let mut pictures: std::collections::HashMap<&str, Picture> = Default::default();
        for p in points.values().filter(|p| p.attr("type") == Some("pres")) {
            let of = || {
                let blip = p.child("spPr")?.child("blipFill")?.child("blip")?;
                let part = source.data.own.iter().find(|o| Some(o.id.as_str()) == blip.spaced("embed"))?;
                Some((p.child("prSet")?.attr("presAssocID")?, Picture { ext: part.ext, bytes: part.bytes.clone() }))
            };
            pictures.extend(of());
        }
        let mut items = Vec::new();
        fn walk(of: &str, level: u8, ties: &[(&str, &str, i64)], points: &std::collections::HashMap<&str, &El>, pictures: &std::collections::HashMap<&str, Picture>, items: &mut Vec<Item>) {
            for (_, to, _) in ties.iter().filter(|t| t.0 == of) {
                let Some(p) = points.get(to) else { continue };
                if items.len() >= MOST || level > DEEPEST || !matches!(p.attr("type"), None | Some("node" | "asst")) {
                    continue;
                }
                items.push(Item { text: p.child("t").map(words_of).unwrap_or_default(), level, helper: p.attr("type") == Some("asst"), picture: pictures.get(to).cloned(), id: to.to_string(), kept: Some((*p).clone()) });
                walk(to, level + 1, ties, points, pictures, items);
            }
        }
        walk(&doc_id, 0, &ties, &points, &pictures, &mut items);
        let reversed = points.values().any(|p| p.child("prSet").and_then(|s| s.child("presLayoutVars")).and_then(|v| v.child("dir")).and_then(|d| d.attr("val")) == Some("rev"));
        let ground: String = ["bg", "whole"].iter().map(|n| model.child(n).map_or(format!("<dgm:{n}/>"), |e| {
            let mut out = String::new();
            e.write(&mut out);
            out
        })).collect();
        let layout = said("loTypeId", "urn:microsoft.com/office/officeart/2005/8/layout/default");
        Some(Diagram { items, layout, colors: end(said("csTypeId", "accent1_2")), style: end(said("qsTypeId", "simple1")), reversed, doc: doc_id, ground: Some(ground), source: Some(Arc::new(source)), changed: false })
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// How it is set out here. A layout of Office's that is not drawn here is
    /// shown by the nearest of its group and keeps its own name in the file.
    pub fn layout(&self) -> &'static Layout {
        Layout::of(&self.layout).unwrap_or_else(|| {
            let group = self.source.as_ref().and_then(|s| xml::parse(&s.data.bytes)).and_then(|d| Some(d.root.find("prSet")?.attr("loCatId")?.to_string()));
            let deep = self.items.iter().any(|i| i.level > 1);
            let of = LAYOUTS.iter().find(|l| group.as_deref() == Some(l.groups[0].id()) && (!deep || l.tree()));
            of.unwrap_or(&LAYOUTS[if deep { 50 } else { 0 }])
        })
    }

    /// Whether its layout is one drawn here.
    pub fn known(&self) -> bool {
        Layout::of(&self.layout).is_some()
    }

    fn address(&self) -> String {
        self.layout.clone()
    }

    pub fn colors(&self) -> &str {
        &self.colors
    }

    pub fn style(&self) -> &str {
        &self.style
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    /// Whether anything of it is not as it was read.
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    // -- what is done to it

    pub fn set_layout(&mut self, to: &'static Layout) {
        self.changed |= Layout::of(&self.layout).is_none_or(|l| l.id != to.id);
        self.layout = to.address();
    }

    pub fn set_colors(&mut self, id: &str) {
        self.changed |= self.colors != id;
        self.colors = id.into();
    }

    pub fn set_style(&mut self, id: &str) {
        self.changed |= self.style != id;
        self.style = id.into();
    }

    pub fn reverse(&mut self) {
        (self.reversed, self.changed) = (!self.reversed, true);
    }

    pub fn set_text(&mut self, at: usize, text: &str) {
        if let Some(item) = self.items.get_mut(at).filter(|i| i.text != text) {
            (item.text, self.changed) = (text.into(), true);
        }
    }

    pub fn set_picture(&mut self, at: usize, picture: Option<Picture>) {
        if let Some(item) = self.items.get_mut(at) {
            (item.picture, self.changed) = (picture, true);
        }
    }

    /// The items an item has under it, by their places.
    pub fn under(&self, at: usize) -> std::ops::Range<usize> {
        let level = self.items.get(at).map_or(0, |i| i.level);
        let end = self.items.iter().skip(at + 1).position(|i| i.level <= level).map_or(self.items.len(), |n| at + 1 + n);
        at + 1..end.max(at + 1)
    }

    /// What one is under.
    pub fn over(&self, at: usize) -> Option<usize> {
        let level = self.items.get(at)?.level;
        (0..at).rev().find(|k| self.items[*k].level < level)
    }

    /// A new item beside, over or under one. Its place, which the text pane takes the caret to.
    pub fn add(&mut self, at: Option<usize>, how: Add) -> Option<usize> {
        if self.items.len() >= MOST {
            return None;
        }
        let Some(at) = at.filter(|a| *a < self.items.len()) else {
            self.items.push(Item::new("", 0));
            self.changed = true;
            return Some(self.items.len() - 1);
        };
        let level = self.items[at].level;
        let (to, level, helper) = match how {
            Add::After => (self.under(at).end, level, false),
            Add::Before => (at, level, false),
            Add::Below => (self.under(at).end, level + 1, false),
            Add::Helper => (at + 1, level + 1, true),
            Add::Above => {
                // It takes the place of the one, which goes under it with all it has.
                let under = self.under(at);
                if self.items[at..under.end].iter().any(|i| i.level >= DEEPEST) {
                    return None;
                }
                self.items[at..under.end].iter_mut().for_each(|i| i.level += 1);
                (at, level, false)
            }
        };
        if level > DEEPEST {
            return None;
        }
        self.items.insert(to, Item { helper, ..Item::new("", level) });
        self.changed = true;
        Some(to)
    }

    /// One taken out; what is under it goes a level up, as in Office. The last stays.
    pub fn remove(&mut self, at: usize) -> bool {
        if self.items.len() < 2 || at >= self.items.len() {
            return false;
        }
        let under = self.under(at);
        self.items[under].iter_mut().for_each(|i| i.level -= 1);
        self.items.remove(at);
        self.mend();
        self.changed = true;
        true
    }

    /// A level up, with what is under it.
    pub fn promote(&mut self, at: usize) -> bool {
        let Some(level) = self.items.get(at).map(|i| i.level).filter(|l| *l > 0) else { return false };
        let under = self.under(at);
        self.items[at..under.end].iter_mut().for_each(|i| i.level -= 1);
        self.items[at].helper = false;
        self.changed = true;
        level > 0
    }

    /// A level down, under the one before it.
    pub fn demote(&mut self, at: usize) -> bool {
        let Some(level) = self.items.get(at).map(|i| i.level) else { return false };
        let under = self.under(at);
        // The one before it, or what that has, has to be there to go under.
        if at == 0 || self.items[at - 1].level < level || self.items[at..under.end].iter().any(|i| i.level >= DEEPEST) {
            return false;
        }
        self.items[at..under.end].iter_mut().for_each(|i| i.level += 1);
        self.changed = true;
        true
    }

    /// Past the one before it or after it at its level, with all it has. Its new place.
    pub fn shift(&mut self, at: usize, up: bool) -> Option<usize> {
        let level = self.items.get(at)?.level;
        let mine = self.under(at).end - at;
        if up {
            let to = (0..at).rev().take_while(|k| self.items[*k].level >= level).find(|k| self.items[*k].level == level)?;
            self.items[to..at + mine].rotate_right(mine);
            self.changed = true;
            return Some(to);
        }
        let next = at + mine;
        self.items.get(next).filter(|i| i.level == level)?;
        let theirs = self.under(next).end - next;
        self.items[at..next + theirs].rotate_left(mine);
        self.changed = true;
        Some(at + theirs)
    }

    /// All of it anew from an outline. An item whose words are where they were is the one it was, with its picture and its looks.
    pub fn set_outline(&mut self, outline: &[(String, u8)]) {
        if outline.len() == self.items.len() && outline.iter().zip(&self.items).all(|((text, level), item)| *text == item.text && *level == item.level) {
            return;
        }
        let was = std::mem::take(&mut self.items);
        // Those alike at both ends are the same; between them, those with the same words, and then by turn.
        let head = outline.iter().zip(&was).take_while(|((t, _), i)| *t == i.text).count();
        let most = outline.len().min(was.len()) - head;
        let tail = outline.iter().rev().zip(was.iter().rev()).take(most).take_while(|((t, _), i)| *t == i.text).count();
        let mut was: Vec<Option<Item>> = was.into_iter().map(Some).collect();
        let shift = was.len() as isize - outline.len() as isize;
        for (at, (text, level)) in outline.iter().take(MOST).enumerate() {
            let from = if at < head + usize::from(at < was.len() - tail) && at < was.len() { Some(at) } else if at >= outline.len() - tail { usize::try_from(at as isize + shift).ok() } else { Some(at).filter(|a| *a < was.len() - tail) };
            let one = from.and_then(|f| was.get_mut(f)?.take());
            self.items.push(match one {
                Some(item) => Item { text: text.clone(), level: *level, ..item },
                None => Item::new(text.clone(), *level),
            });
        }
        self.mend();
        self.changed = true;
    }

    /// Each level follows from the one before it.
    fn mend(&mut self) {
        let mut most = 0;
        for item in &mut self.items {
            item.level = item.level.min(most).min(DEEPEST);
            most = item.level + 1;
        }
    }

    // -- what it is in a file

    /// The diagram as it is put in a document: its frame and its five parts. The picture of it has the words that ask for words.
    pub fn piece(&self, frame: &Frame, theme: &Theme) -> Option<Piece> {
        let picture = Arc::new(super::draw::png_of(&self.shot(frame.size, theme, 2., true)?)?);
        let parts = match &self.source {
            Some(source) if !self.changed => {
                let mut parts = vec![source.data.clone(), source.layout.clone(), source.style.clone(), source.colors.clone()];
                // The data names the drawing by its id: tied, it has the package's, as it had.
                let was = source.drawing.as_ref().map(|d| d.id.clone());
                parts.extend(source.drawing.clone());
                for (k, part) in parts.iter_mut().enumerate() {
                    part.id = part_id(k + 1);
                }
                if let Some(was) = was {
                    let text = String::from_utf8_lossy(&parts[0].bytes).replace(&format!("relId=\"{was}\""), &format!("relId=\"{}\"", part_id(5)));
                    parts[0].bytes = Arc::new(text.into_bytes());
                }
                parts
            }
            _ => self.made(frame.size, theme),
        };
        Some(Piece { xml: framed(frame), parts, picture, size: frame.size, fallback: None })
    }

    /// Its parts written anew. What Office wrote of its layout, its style and its colors stays where those are the ones it had.
    fn made(&self, size: (f32, f32), theme: &Theme) -> Vec<Part> {
        let pictures: Vec<Part> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, i)| {
                let p = i.picture.as_ref()?;
                Some(Part { id: picture_id(at), ..picture_part(0, p.ext, p.bytes.clone()) })
            })
            .collect();
        let of = |at: usize| pictures.iter().find(|p| p.id == picture_id(at)).map(|p| p.id.clone());
        let part = |k: usize, stem: &'static str, text: String, own: Vec<Part>| Part { id: part_id(k + 1), rel: RELS[k], kind: KINDS[k], folder: "diagrams", stem, ext: "xml", bytes: Arc::new(text.into_bytes()), own };
        let own = |k: usize, kept: Option<&Part>| kept.map(|p| Part { id: part_id(k + 1), ..p.clone() });
        let was = self.source.as_deref();
        let same = |part: &Part, address: &str| xml::parse(&part.bytes).is_some_and(|d| d.root.attr("uniqueId").and_then(|a| a.split('#').next()) == address.split('#').next());
        let layout = own(1, was.map(|s| &s.layout).filter(|p| same(p, &self.layout) || !self.known())).unwrap_or_else(|| part(1, "layout", write::layout(self.layout()), Vec::new()));
        let style = own(2, was.map(|s| &s.style).filter(|p| same(p, &write::address("quickstyle", &self.style)))).unwrap_or_else(|| part(2, "quickStyle", write::style(&self.style), Vec::new()));
        let colors = own(3, was.map(|s| &s.colors).filter(|p| same(p, &write::address("colors", &self.colors)))).unwrap_or_else(|| part(3, "colors", write::colors(&self.colors, theme), Vec::new()));
        let laid = write::laid(self, size, theme);
        let mut data = write::data(self, &of);
        let mut parts = Vec::new();
        if self.known() {
            parts.push(part(4, "drawing", write::drawing(self, &laid, theme, &of), pictures.clone()));
        } else if let (Some(from), Some(to)) = (data.find("<dgm:extLst>"), data.find("</dgm:extLst>")) {
            // Office lays out its own from its own definition; a drawing by another's would be shown in its place.
            data.replace_range(from..to + "</dgm:extLst>".len(), "");
        }
        let mut all = vec![part(0, "data", data, pictures), layout, style, colors];
        all.append(&mut parts);
        all
    }

    /// The diagram drawn, `scale` pixels a point, on nothing. `hinted` shows
    /// an empty item by the words that ask for its own: not for a print or a show.
    pub fn shot(&self, size: (f32, f32), theme: &Theme, scale: f32, hinted: bool) -> Option<image::RgbaImage> {
        super::draw::shot(&self.loose(size, theme, Home::Slide, 2, hinted), theme, scale)
    }

    /// Its shapes by themselves, one element after another in the piece's XML.
    fn loose(&self, size: (f32, f32), theme: &Theme, home: Home, first: u32, hinted: bool) -> Piece {
        let laid = write::laid(self, size, theme);
        let mut parts = Vec::new();
        for (at, item) in self.items.iter().enumerate() {
            if let Some(p) = &item.picture {
                parts.push(Part { id: picture_id(at), ..picture_part(0, p.ext, p.bytes.clone()) });
            }
        }
        let of = |at: usize| parts.iter().find(|p| p.id == picture_id(at)).map(|p| p.id.clone());
        let xml = write::shapes(self, &laid, theme, home, first, hinted, &of).concat();
        parts.retain(|p| xml.contains(&format!("\"{}\"", p.id)));
        Piece { xml, parts, picture: Default::default(), size, fallback: None }
    }

    /// The diagram made shapes for good (Convert to Shapes): a group of them,
    /// where the diagram stood. Their numbers go on from the frame's.
    pub fn to_shapes(&self, frame: &Frame, theme: &Theme) -> Option<Piece> {
        let loose = self.loose(frame.size, theme, frame.home, frame.id + 1, false);
        let n = frame.home.prefix();
        let (w, h) = (super::emu(frame.size.0), super::emu(frame.size.1));
        let at = if frame.home == Home::Page { (0, 0) } else { (super::emu(frame.at.0), super::emu(frame.at.1)) };
        let place = format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"{w}\" cy=\"{h}\"/></a:xfrm>", at.0, at.1);
        let (name, alt) = (xml::escape(&frame.name), xml::escape(&frame.alt));
        let xml = match frame.home {
            Home::Page => super::graphic("http://schemas.microsoft.com/office/word/2010/wordprocessingGroup", &format!("<wpg:wgp xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wpg:cNvGrpSpPr/><wpg:grpSpPr>{place}</wpg:grpSpPr>{}</wpg:wgp>", loose.xml)),
            _ => {
                let slide = if frame.home == Home::Slide { "<p:nvPr/>" } else { "" };
                format!("<{n}:grpSp><{n}:nvGrpSpPr><{n}:cNvPr id=\"{}\" name=\"{name}\" descr=\"{alt}\"/><{n}:cNvGrpSpPr/>{slide}</{n}:nvGrpSpPr><{n}:grpSpPr>{place}</{n}:grpSpPr>{}</{n}:grpSp>", frame.id, loose.xml)
            }
        };
        let picture = Arc::new(super::draw::png_of(&self.shot(frame.size, theme, 2., false)?)?);
        Some(Piece { xml, parts: loose.parts, picture, size: frame.size, fallback: None })
    }

    /// The item at a place of the diagram, in points from its corner: the one on top there.
    pub fn item_at(&self, at: (f32, f32), size: (f32, f32), theme: &Theme) -> Option<usize> {
        let laid = write::laid(self, size, theme);
        let inside = |b: [f32; 4]| at.0 >= b[0] && at.0 <= b[0] + b[2] && at.1 >= b[1] && at.1 <= b[1] + b[3];
        laid.shapes.iter().rev().filter(|s| s.item.is_some()).find(|s| inside(s.tb) || s.rot == 0. && s.path.is_empty() && inside(s.b)).and_then(|s| s.item)
    }

    /// Where an item stands, `[x, y, w, h]` in points from the diagram's corner, to mark it.
    pub fn place_of(&self, item: usize, size: (f32, f32), theme: &Theme) -> Option<[f32; 4]> {
        let laid = write::laid(self, size, theme);
        let one = laid.shapes.iter().find(|s| s.item == Some(item) && !s.say.is_empty()).or_else(|| laid.shapes.iter().find(|s| s.say.iter().any(|w| w.0 == item)))?;
        // A box turned a quarter stands on its other side.
        let [x, y, w, h] = one.b;
        Some(if (one.rot - 90.).abs() < 1. || (one.rot - 270.).abs() < 1. { [x + (w - h) / 2., y + (h - w) / 2., h, w] } else { [x, y, w, h] })
    }
}

/// Where a new item goes by the one chosen, Office's Add Shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Add {
    After,
    Before,
    Above,
    Below,
    Helper,
}

fn picture_id(at: usize) -> String {
    format!("rIdImage{at}")
}

/// The words of a point's text: a line for each paragraph, and for each break in one.
fn words_of(t: &El) -> String {
    let mut out = Vec::new();
    for p in t.els().filter(|e| e.is("p")) {
        let mut line = String::new();
        for r in p.els() {
            if r.is("br") {
                line.push('\n');
            }
            for c in r.child("t").into_iter().flat_map(|t| &t.children) {
                if let Node::Raw(text) = c {
                    line.push_str(&xml::unescape(text));
                }
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// A diagram's frame in a drawing, naming its parts.
fn framed(frame: &Frame) -> String {
    let ids = format!("<dgm:relIds xmlns:dgm=\"{}\" xmlns:r=\"{REL}\" r:dm=\"{}\" r:lo=\"{}\" r:qs=\"{}\" r:cs=\"{}\"/>", write::NS_DGM, part_id(1), part_id(2), part_id(3), part_id(4));
    let graphic = super::graphic(write::NS_DGM, &ids);
    let n = frame.home.prefix();
    let (own, slide) = match frame.home {
        Home::Page => return graphic,
        Home::Sheet => (" macro=\"\"", ""),
        Home::Slide => ("", "<p:nvPr/>"),
    };
    let (name, alt) = (xml::escape(&frame.name), xml::escape(&frame.alt));
    format!(
        "<{n}:graphicFrame{own}><{n}:nvGraphicFramePr><{n}:cNvPr id=\"{}\" name=\"{name}\" descr=\"{alt}\"/><{n}:cNvGraphicFramePr/>{slide}</{n}:nvGraphicFramePr><{n}:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{n}:xfrm>{graphic}</{n}:graphicFrame>",
        frame.id,
        super::emu(frame.at.0),
        super::emu(frame.at.1),
        super::emu(frame.size.0),
        super::emu(frame.size.1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::sample;

    const BOX: (f32, f32) = (480., 300.);

    fn frame(home: Home) -> Frame {
        Frame { home, id: 4, name: "Diagram 3".into(), alt: "Steps".into(), at: (60., 60.), size: BOX }
    }

    fn filled(layout: &'static Layout) -> Diagram {
        let mut d = Diagram::new(layout);
        for at in 0..d.items.len() {
            d.set_text(at, &format!("Part {at}"));
        }
        d
    }

    /// The source of the diagram a package's part has.
    fn source(files: &std::collections::BTreeMap<String, Vec<u8>>, part: &str) -> Source {
        let xml = String::from_utf8_lossy(&files[part]).into_owned();
        Source::of(&xml, &|id| sample::related(files, part, id)).expect("no parts")
    }

    #[test]
    fn every_layout_is_drawn_inside_its_frame_with_all_its_words() {
        for layout in LAYOUTS {
            let d = filled(layout);
            let laid = write::laid(&d, BOX, &Theme::default());
            assert!(!laid.shapes.is_empty(), "{} has no shapes", layout.id);
            let mut told: Vec<usize> = laid.shapes.iter().flat_map(|s| s.say.iter().map(|w| w.0)).collect();
            told.sort();
            told.dedup();
            assert_eq!(told, (0..d.items.len()).collect::<Vec<_>>(), "{} leaves words out", layout.id);
            for (s, size) in laid.shapes.iter().zip(&laid.sizes) {
                assert!(s.b.iter().chain(&s.tb).all(|v| v.is_finite()) && s.b[2] >= 0. && s.b[3] >= 0. && s.tb[2] > 0. && s.tb[3] > 0., "{}: {:?}", layout.id, s);
                let (cx, cy) = (s.b[0] + s.b[2] / 2., s.b[1] + s.b[3] / 2.);
                assert!((-2. ..=BOX.0 + 2.).contains(&cx) && (-2. ..=BOX.1 + 2.).contains(&cy), "{} stands outside: {:?}", layout.id, s.b);
                assert!((5. ..=65.).contains(size));
            }
        }
    }

    #[test]
    fn a_diagram_is_written_and_read_again_in_every_kind_of_file() {
        let theme = Theme::default();
        for layout in LAYOUTS {
            let mut d = filled(layout);
            d.set_colors("colorful2");
            d.set_style("simple4");
            for home in sample::homes() {
                let piece = d.piece(&frame(home), &theme).unwrap();
                let (bytes, part) = match home {
                    Home::Slide => (sample::deck(&theme, (960., 540.), &[vec![piece]]), "ppt/slides/slide1.xml"),
                    Home::Sheet => (sample::sheet(&theme, &[piece], &[(60., 60.)]), "xl/drawings/drawing1.xml"),
                    Home::Page => (sample::page(&theme, &[(piece, "Steps".into())]), "word/document.xml"),
                };
                let files = sample::read(&bytes);
                for (name, bytes) in files.iter().filter(|(n, _)| n.ends_with(".xml") || n.ends_with(".rels")) {
                    let text = String::from_utf8_lossy(bytes);
                    roxmltree::Document::parse(&text).unwrap_or_else(|e| panic!("{} {name}: {e}", layout.id));
                }
                let again = Diagram::read(source(&files, part)).unwrap();
                assert_eq!(again.layout().id, layout.id);
                assert_eq!((again.colors(), again.style()), ("colorful2", "simple4"));
                let say = |d: &Diagram| d.items.iter().map(|i| (i.text.clone(), i.level)).collect::<Vec<_>>();
                assert_eq!(say(&again), say(&d));
                assert!(!again.is_changed());
                if home != Home::Slide {
                    break;
                }
            }
        }
    }

    /// Office's own, with what is not known here in it, goes back as it was until it is changed.
    #[test]
    fn a_diagram_that_is_not_changed_goes_back_as_it_was() {
        let theme = Theme::default();
        let mut d = filled(Layout::of("process1").unwrap());
        d.set_text(0, "Begin");
        let piece = d.piece(&frame(Home::Slide), &theme).unwrap();
        let mut files = sample::read(&sample::deck(&theme, (960., 540.), &[vec![piece]]));
        let data = files.keys().find(|k| k.contains("diagrams/data")).unwrap().clone();
        let text = String::from_utf8_lossy(&files[&data]).replacen("<a:rPr lang=\"en-US\"/><a:t>Begin", "<a:rPr lang=\"en-US\" b=\"1\" dirty=\"0\"/><a:t>Begin", 1).replacen("<dgm:bg/>", "<dgm:bg><a:solidFill><a:srgbClr val=\"EEEEEE\"/></a:solidFill></dgm:bg>", 1);
        files.insert(data, text.clone().into_bytes());
        let layout = files.keys().find(|k| k.contains("diagrams/layout")).unwrap().clone();
        let own = String::from_utf8_lossy(&files[&layout]).replace("<dgm:title val=\"\"/>", "<dgm:title val=\"Office's own\"/>");
        files.insert(layout, own.into_bytes());
        let mut read = Diagram::read(source(&files, "ppt/slides/slide1.xml")).unwrap();
        let same = read.piece(&frame(Home::Slide), &theme).unwrap();
        let body = |p: &Piece, k: usize| String::from_utf8_lossy(&p.parts[k].bytes).into_owned();
        let relless = |t: &str| t.split("relId=").next().unwrap().to_string();
        assert_eq!(relless(&body(&same, 0)), relless(&text));
        assert_eq!(same.parts.len(), 5);
        assert!(body(&same, 0).contains("relId=\"rIdPart5\""));
        // Another's words changed: its bold, its ground and Office's layout stay.
        read.set_text(1, "Go on");
        read.set_text(0, "Begin here");
        let now = read.piece(&frame(Home::Slide), &theme).unwrap();
        assert!(body(&now, 0).contains("b=\"1\"") && body(&now, 0).contains("Begin here") && body(&now, 0).contains("EEEEEE"));
        assert!(body(&now, 1).contains("Office's own"));
        assert!(body(&now, 4).contains("Go on"));
        // With another layout the definition is the new one's.
        read.set_layout(Layout::of("cycle2").unwrap());
        let now = read.piece(&frame(Home::Slide), &theme).unwrap();
        assert!(body(&now, 1).contains("layout/cycle2") && !body(&now, 1).contains("Office's own"));
    }

    /// One Office draws and this does not is shown by another, and left to Office in the file.
    #[test]
    fn a_layout_not_drawn_here_is_left_to_office() {
        let theme = Theme::default();
        let piece = filled(Layout::of("process1").unwrap()).piece(&frame(Home::Slide), &theme).unwrap();
        let mut files = sample::read(&sample::deck(&theme, (960., 540.), &[vec![piece]]));
        for (name, bytes) in files.iter_mut().filter(|(n, _)| n.contains("diagrams/data") || n.contains("diagrams/layout")) {
            let text = String::from_utf8_lossy(bytes).replace("2005/8/layout/process1", "2008/layout/BubblePictureList");
            assert!(text.contains("BubblePictureList"), "{name}");
            *bytes = text.into_bytes();
        }
        let mut read = Diagram::read(source(&files, "ppt/slides/slide1.xml")).unwrap();
        assert!(!read.known());
        read.set_text(0, "Other words");
        let now = read.piece(&frame(Home::Slide), &theme).unwrap();
        assert_eq!(now.parts.len(), 4);
        let data = String::from_utf8_lossy(&now.parts[0].bytes).into_owned();
        assert!(data.contains("BubblePictureList") && data.contains("Other words") && !data.contains("dataModelExt"));
        assert!(String::from_utf8_lossy(&now.parts[1].bytes).contains("BubblePictureList"));
    }

    #[test]
    fn items_go_up_and_down_and_in_and_out() {
        let say = |d: &Diagram| d.items.iter().map(|i| format!("{}{}", "-".repeat(i.level.into()), i.text)).collect::<Vec<_>>().join(" ");
        let make = |text: &[(&str, u8)]| Diagram::of(Layout::of("default").unwrap(), &text.iter().map(|(t, l)| (t.to_string(), *l)).collect::<Vec<_>>());
        let mut d = make(&[("a", 0), ("b", 1), ("c", 0), ("e", 0)]);
        assert_eq!(d.shift(2, true), Some(0));
        assert_eq!(say(&d), "c a -b e");
        assert_eq!(d.shift(1, false), Some(2));
        assert_eq!(say(&d), "c e a -b");
        assert!(d.demote(1) && !d.demote(1));
        assert_eq!(say(&d), "c -e a -b");
        assert!(d.promote(3) && !d.promote(3));
        assert_eq!(say(&d), "c -e a b");
        let at = d.add(Some(0), Add::After).unwrap();
        d.set_text(at, "new");
        assert_eq!(say(&d), "c -e new a b");
        let at = d.add(Some(1), Add::Above).unwrap();
        d.set_text(at, "over");
        assert_eq!(say(&d), "c -over --e new a b");
        assert!(d.remove(1));
        assert_eq!(say(&d), "c -e new a b");
        let at = d.add(Some(0), Add::Helper).unwrap();
        assert!(d.items[at].helper && d.items[at].level == 1);
        // An outline written anew keeps the items it still has.
        let mut d = make(&[("a", 0), ("b", 0), ("c", 0)]);
        d.set_picture(2, Some(Picture { ext: "png", bytes: Default::default() }));
        let ids: Vec<String> = d.items.iter().map(|i| i.id.clone()).collect();
        d.set_outline(&[("a".into(), 0), ("between".into(), 3), ("b".into(), 0), ("c".into(), 0)]);
        assert_eq!(say(&d), "a -between b c");
        assert!(d.items[3].picture.is_some());
        assert_eq!([&d.items[0].id, &d.items[2].id, &d.items[3].id], [&ids[0], &ids[1], &ids[2]]);
    }

    #[test]
    fn a_picture_of_an_item_is_in_the_file_and_comes_back() {
        let theme = Theme::default();
        let png = super::super::draw::png(4, 4, vec![200; 64]).unwrap();
        for layout in LAYOUTS.iter().filter(|l| l.pictures()) {
            let mut d = filled(layout);
            d.set_picture(0, Some(Picture { ext: "png", bytes: Arc::new(png.clone()) }));
            let piece = d.piece(&frame(Home::Sheet), &theme).unwrap();
            let files = sample::read(&sample::sheet(&theme, &[piece], &[(0., 0.)]));
            let again = Diagram::read(source(&files, "xl/drawings/drawing1.xml")).unwrap();
            assert_eq!(again.items[0].picture.as_ref().map(|p| p.bytes.to_vec()), Some(png.clone()), "{}", layout.id);
            assert!(again.items[1].picture.is_none());
        }
    }

    #[test]
    fn a_diagram_is_made_shapes_in_every_kind_of_file() {
        let theme = Theme::default();
        let d = filled(Layout::of("vList5").unwrap());
        for home in sample::homes() {
            let piece = d.to_shapes(&frame(home), &theme).unwrap();
            let bytes = match home {
                Home::Slide => sample::deck(&theme, (960., 540.), &[vec![piece]]),
                Home::Sheet => sample::sheet(&theme, &[piece], &[(60., 60.)]),
                Home::Page => sample::page(&theme, &[(piece, "Steps".into())]),
            };
            for (name, bytes) in sample::read(&bytes).iter().filter(|(n, _)| n.ends_with(".xml")) {
                roxmltree::Document::parse(&String::from_utf8_lossy(bytes)).unwrap_or_else(|e| panic!("{home:?} {name}: {e}"));
            }
            if home == Home::Slide {
                let deck = deckcraft_pptx::import(&bytes).unwrap();
                assert!(deck.slides[0].shapes[0].children().len() >= 6);
            }
        }
    }

    /// All of them on sheets to look at: `PARTS_LOOK=<a folder> cargo test -p file-view --lib every_layout_to_look_at`.
    #[test]
    fn every_layout_to_look_at() {
        let Ok(to) = std::env::var("PARTS_LOOK") else { return };
        let theme = Theme::default();
        const CELL: (u32, u32) = (320, 220);
        for (page, of) in LAYOUTS.chunks(24).enumerate() {
            let mut sheet = image::RgbaImage::from_pixel(CELL.0 * 6, CELL.1 * 4, image::Rgba([255; 4]));
            for (k, layout) in of.iter().enumerate() {
                let mut d = Diagram::new(layout);
                let words = ["Plan", "Design the work", "Build", "Test it", "Ship", "Learn", "计划", "More words than most of them have"];
                for at in 0..d.items.len() {
                    d.set_text(at, words[at % words.len()]);
                }
                d.set_colors(&std::env::var("PARTS_COLORS").unwrap_or("accent1_2".into()));
                d.set_style(&std::env::var("PARTS_STYLE").unwrap_or("simple1".into()));
                if std::env::var("PARTS_BACK").is_ok() {
                    d.reverse();
                }
                let shot = d.shot((480., 320.), &theme, 0.6, true).unwrap();
                let at = (CELL.0 * (k as u32 % 6) + 16, CELL.1 * (k as u32 / 6) + 14);
                image::imageops::overlay(&mut sheet, &shot, at.0.into(), at.1.into());
            }
            sheet.save(std::path::Path::new(&to).join(format!("layouts-{page}.png"))).unwrap();
        }
    }

    #[test]
    fn a_press_finds_the_item_under_it() {
        let d = filled(Layout::of("process1").unwrap());
        let theme = Theme::default();
        for at in 0..3 {
            let [x, y, w, h] = d.place_of(at, BOX, &theme).unwrap();
            assert_eq!(d.item_at((x + w / 2., y + h / 2.), BOX, &theme), Some(at));
        }
        assert_eq!(d.item_at((1., 1.), BOX, &theme), None);
    }
}
