//! The Draw page over a sheet (`ink.rs`): the sheet is its page, in points from the corner of A1, and each drawing on it an object of the sheet with its ink in a part beside it, as Excel has it.
//!
//! While the page is open the ink is over the grid, where the hand can change it (`ink::layer`). Otherwise it is an object among the others, painted in its place among them (`paint_ink`). A dark window has a dark sheet, and ink that would not be seen on it is shown light (`ink_seen`); the file has its own color.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use gridcraft_model::{Anchor, AnchorMode, Sheet as Leaf};

use super::objects::{Object, What};
use super::tools::Tab;
use super::*;
use crate::ink::part::{self, Named, Written, INK_REL, INK_TYPE, PICTURE_REL};
use crate::ink::{self, inkml, Brush, Change, Did, Drawing, Frame, Ink, InkHost, Kind, Place as On, Sheet, Stroke};
use crate::parts::{take, Part, Piece};

/// How many drawings are remembered as they were read, those an undo may bring back among them.
const KEPT: usize = 600;

/// What tells a drawing as it was read: its sheet, its object, the object's own text, and its box.
type Told = (usize, u32, u64, [u32; 4]);

#[derive(Default)]
pub(super) struct Inks {
    pub ink: Ink,
    read: RefCell<HashMap<Told, Option<Drawing>>>,
    /// What the sheet is in a dark window, and none in a light one, where it is white as paper.
    ground: Option<Hsla>,
    /// Review's Hide Ink: none is drawn. The file has it as before.
    pub(super) hidden: bool,
}

impl Inks {
    pub(super) fn forget(&mut self) {
        self.read.borrow_mut().clear();
    }
}

/// Whether an object's own text says it is ink.
pub(super) fn is_ink(xml: &str) -> bool {
    xml.contains("contentPart")
}

pub(super) fn hash(xml: &str) -> u64 {
    let mut h = DefaultHasher::new();
    xml.hash(&mut h);
    h.finish()
}

/// The ink of an object, whose box on the sheet is this.
fn opened(sheet: &Leaf, id: u32, on: On, stands: Frame) -> Option<Drawing> {
    let xml = take::sheet_xml(sheet, id)?;
    let held = part::held(xml).into_iter().next()?;
    let text = String::from_utf8(take::sheet_bytes(sheet, &held.ink)?).ok()?;
    inkml::open(&text, Some(stands), u64::from(id), on)
}

/// An object's own text with the names its words begin with said in it, for it to stand alone.
fn alone(xml: &str) -> String {
    const ALL: [(&str, &str); 7] = [
        ("mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
        ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
        ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
        ("xdr", "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"),
        ("xdr14", "http://schemas.microsoft.com/office/excel/2010/spreadsheetDrawing"),
        ("a14", "http://schemas.microsoft.com/office/drawing/2010/main"),
        ("a16", "http://schemas.microsoft.com/office/drawing/2014/main"),
    ];
    let Some(end) = xml.find([' ', '>', '/']) else { return xml.into() };
    let tag = &xml[..xml.find('>').unwrap_or(xml.len())];
    let said: String = ALL.iter().filter(|(p, _)| xml.contains(&format!("{p}:")) && !tag.contains(&format!("xmlns:{p}="))).map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\"")).collect();
    format!("{}{said}{}", &xml[..end], &xml[end..])
}

/// A drawing as an object: `was` is the text of the one it stands in the place of.
fn piece(w: &Written, id: u32, name: &str, was: Option<&str>) -> Piece {
    let again = was.and_then(|xml| {
        let held = part::held(xml).into_iter().next()?;
        let xml = part::refitted(&alone(&xml[held.range.clone()]), held.frame, w)?;
        Some((xml, held.ink, held.picture?))
    });
    let (xml, ink, picture) = again.unwrap_or_else(|| (part::sheet(w, Named { id, name, ink: "rIdInk", picture: "rIdPicture" }), "rIdInk".into(), "rIdPicture".into()));
    let one = |id: String, rel, kind, folder, stem, ext, bytes: Vec<u8>| Part { id, rel, kind, folder, stem, ext, bytes: Arc::new(bytes), own: Vec::new() };
    Piece {
        xml,
        parts: vec![one(ink, INK_REL, INK_TYPE, "ink", "ink", "xml", w.inkml.clone().into_bytes()), one(picture, PICTURE_REL, "image/png", "media", "image", "png", w.picture.clone())],
        picture: Arc::new(w.picture.clone()),
        size: (w.frame.wide() as f32, w.frame.tall() as f32),
        fallback: None,
    }
}

/// What was done with a pen, as the sheet has it: `anchor` says where a box stands among its cells. The number of the drawing that was put.
pub(super) fn step(leaf: &mut Leaf, mut next: u32, all: Vec<Change>, anchor: &dyn Fn(Frame, Option<AnchorMode>) -> Anchor) -> u64 {
    let mut put = 0;
    for change in all {
        match change {
            Change::Put(d) => {
                let Some(w) = part::written(&d) else { continue };
                let n = count(leaf) + 1;
                take::sheet(leaf, piece(&w, next, &format!("{} {n}", t("Ink")), None), anchor(w.frame, None), next);
                (put, next) = (u64::from(next), next + 1);
            }
            Change::Set(d) => {
                let (id, Some(w)) = (d.id as u32, part::written(&d)) else { continue };
                let Some(mode) = stands(leaf, id).map(|a| a.mode) else { continue };
                let was = take::sheet_xml(leaf, id).map(str::to_string);
                take::sheet(leaf, piece(&w, id, t("Ink"), was.as_deref()), anchor(w.frame, Some(mode)), id);
            }
            Change::Drop(_, id) => take::sheet_drop(leaf, id as u32),
            // Excel's page has neither (`docs/ink.md`).
            Change::Shape(..) | Change::Words(..) => {}
        }
    }
    put
}

/// Ink as a picture's file, for paper, and where in its object's box the picture stands.
pub(super) fn printed(leaf: &Leaf, id: u32, size: (f32, f32)) -> Option<(Vec<u8>, objects::Place4)> {
    let d = opened(leaf, id, 0, Frame::new(0., 0., size.0 as f64, size.1 as f64))?;
    let w = part::written(&d)?;
    Some((w.picture, [w.shows.x0, w.shows.y0, w.shows.wide(), w.shows.tall()].map(|v| v as f32)))
}

/// Another of a drawing of one sheet, put on this one.
pub(super) fn again(leaf: &mut Leaf, from: &Leaf, id: u32, new: u32, anchor: Anchor) -> bool {
    let dot = super::fit::DOT;
    let frame = Frame::new(0., 0., (anchor.width * dot) as f64, (anchor.height * dot) as f64);
    let Some(w) = opened(from, id, 0, frame).as_ref().and_then(part::written) else { return false };
    let n = count(leaf) + 1;
    take::sheet(leaf, piece(&w, new, &format!("{} {n}", t("Ink")), None), anchor, new);
    true
}

/// How many drawings a sheet has.
fn count(leaf: &Leaf) -> usize {
    leaf.stack().into_iter().filter(|id| take::sheet_xml(leaf, *id).is_some_and(is_ink)).count()
}

/// The object of a number, by what the engine takes it for: ink read from a file is a picture to it.
fn object(leaf: &Leaf, id: u32) -> Object {
    Object { what: if leaf.images.iter().any(|i| i.id == id) { What::Image } else { What::Shape }, id }
}

fn stands(leaf: &Leaf, id: u32) -> Option<&Anchor> {
    leaf.shapes.iter().find(|s| s.id == id).map(|s| &s.anchor).or_else(|| leaf.images.iter().find(|i| i.id == id).map(|i| &i.anchor))
}

impl SheetPane {
    pub(super) fn ink_object(&self, o: Object) -> bool {
        matches!(o.what, What::Shape | What::Image) && self.data.book().and_then(|b| take::sheet_xml(b.sheet(), o.id)).is_some_and(is_ink)
    }

    /// The ink of an object of the sheet showing, read once for its text and its box.
    fn ink_of(&self, geo: &Geo, leaf: &Leaf, ix: usize, id: u32) -> Option<Drawing> {
        let xml = take::sheet_xml(leaf, id).filter(|x| is_ink(x))?;
        let [x, y, w, h] = self.stands(geo, object(leaf, id))?;
        let key = (ix, id, hash(xml), [x, y, w, h].map(f32::to_bits));
        if let Some(had) = self.inks.read.borrow().get(&key) {
            return had.clone();
        }
        let read = opened(leaf, id, ix as On, Frame::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64));
        let mut all = self.inks.read.borrow_mut();
        if all.len() > KEPT {
            all.clear();
        }
        all.insert(key, read.clone());
        read
    }

    /// Where a box of the sheet's points stands among its cells.
    pub(super) fn anchored(&self, [x, y, w, h]: objects::Place4, mode: AnchorMode) -> Anchor {
        let geo = self.geo();
        let (x, y) = (x.max(0.), y.max(0.));
        let (col, row) = (geo.col_at(x as f64 * geo.k), geo.row_at(y as f64 * geo.k));
        let at = geo.kept(x);
        let dx = at - geo.filed.as_ref().map_or(0., |f| f.start(col) as f32);
        let dy = (y - (geo.y(row) / geo.k) as f32) / super::fit::DOT;
        Anchor { cell: gridcraft_core::CellRef::new(row, col), dx, dy, width: (geo.kept(x + w) - at).max(1.), height: (h / super::fit::DOT).max(1.), mode }
    }

    pub(super) fn has_ink(&self) -> bool {
        self.data.book().is_some_and(|b| b.wb().sheets.iter().any(|s| s.stack().into_iter().any(|id| take::sheet_xml(s, id).is_some_and(is_ink))))
    }

    pub(super) fn turn_ink(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.inks.hidden = !self.inks.hidden;
        ink::hand::put_down(self, cx);
        if self.object.is_some_and(|o| self.is_hidden_ink(o)) {
            self.choose_object(None, cx);
        }
        cx.notify();
    }

    pub(super) fn is_hidden_ink(&self, o: Object) -> bool {
        self.inks.hidden && self.data.book().is_some_and(|b| take::sheet_xml(b.sheet(), o.id).is_some_and(is_ink))
    }

    /// Ink among the other objects, at rest.
    pub(super) fn paint_ink(&self, id: u32, at: Bounds<Pixels>, k: f32, window: &mut Window, cx: &mut Context<Self>) {
        // On its own page it is over the grid (`ink::layer`).
        if self.pages.on == Tab::Draw {
            return;
        }
        let Some(b) = self.data.book() else { return };
        let geo = self.geo();
        let Some(d) = self.ink_of(&geo, b.sheet(), b.ix(), id) else { return };
        let (own, shows) = (d.frame(), d.inked());
        // Drawn for the size it shows, and while it is carried or sized, stretched.
        let dense = window.scale_factor() * k;
        let mark = hash(take::sheet_xml(b.sheet(), id).unwrap_or_default()) ^ u64::from(dense.to_bits()) ^ if self.inks.ground.is_some() { 0x5555 } else { 0 };
        let shot = self.shot(id, mark, || {
            let seen = self.ink_seen(&d.strokes);
            Some(objects::shown(ink::paint::picture(seen.as_ref().unwrap_or(&d.strokes), dense as f64)?.0))
        }, window, cx);
        let Some(shot) = shot else { return };
        let by = (f32::from(at.size.width) / (own.wide() as f32).max(0.01), f32::from(at.size.height) / (own.tall() as f32).max(0.01));
        let by = (if own.wide() < 0.5 { k } else { by.0 }, if own.tall() < 0.5 { k } else { by.1 });
        let corner = at.origin - point(px((own.x0 - shows.x0) as f32 * by.0), px((own.y0 - shows.y0) as f32 * by.1));
        // The picture has a dot of room about the ink.
        let room = 1. / dense;
        let of = Bounds::new(corner - point(px(room * by.0), px(room * by.1)), size(px((shows.wide() as f32 + 2. * room) * by.0), px((shows.tall() as f32 + 2. * room) * by.1)));
        let _ = window.paint_image(of, of, Corners::default(), shot, 0, false);
    }

    /// The page left, or another sheet turned to: the pen is put down. And what a dark window has for paper.
    pub(super) fn ink_sync(&mut self, cx: &mut Context<Self>) {
        let theme = cx.theme();
        self.inks.ground = theme.mode.is_dark().then_some(theme.background);
        // A pen taken up shows what it draws.
        self.inks.hidden &= self.inks.ink.tool().is_none();
        if self.inks.ink.tool().is_some() && (self.pages.on != Tab::Draw || self.data.book().is_none_or(|b| b.sheet().is_protected())) {
            ink::hand::put_down(self, cx);
        }
    }
}

impl InkHost for SheetPane {
    fn ink(&self) -> &Ink {
        &self.inks.ink
    }

    fn ink_mut(&mut self) -> &mut Ink {
        &mut self.inks.ink
    }

    /// The sheet in each of the four parts panes held still make of the grid.
    fn ink_sheets(&self) -> Vec<Sheet> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let (geo, frame) = (self.geo(), self.frame.get());
        let scale = geo.k as f32;
        let first = frame.origin + point(px(geo.num_w), px(geo.head_h));
        let (cols, rows) = (self.zones(&geo, true, 0.), self.zones(&geo, false, 0.));
        let mut out = Vec::new();
        for y in rows.iter().rev() {
            for x in cols.iter().rev().filter(|x| x.clip.1 > x.clip.0 && y.clip.1 > y.clip.0) {
                let at = |a: f64, b: f64| first + point(px(a as f32), px(b as f32));
                out.push(Sheet { place: b.ix() as On, corner: at(-x.off, -y.off), scale, room: Bounds::from_corners(at(x.clip.0, y.clip.0), at(x.clip.1, y.clip.1)) });
            }
        }
        out
    }

    fn ink_drawings(&self, place: On) -> Vec<Drawing> {
        if self.inks.hidden {
            return Vec::new();
        }
        let Some(b) = self.data.book().filter(|b| b.ix() as On == place) else { return Vec::new() };
        let geo = self.geo();
        let s = b.sheet();
        s.stack().into_iter().filter(|id| !s.tags.get(id).is_some_and(|t| t.hidden)).filter_map(|id| self.ink_of(&geo, s, b.ix(), id)).collect()
    }

    fn ink_step(&mut self, did: Did, all: Vec<Change>, _: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.mind();
        let anchor = |f: Frame, mode: Option<AnchorMode>| self.anchored([f.x0 as f32, f.y0 as f32, f.wide() as f32, f.tall() as f32], mode.unwrap_or(AnchorMode::MoveAndSize));
        // Where each stands is worked out while the grid can be asked.
        let mut places: Vec<(Frame, Option<AnchorMode>, Anchor)> = Vec::new();
        for c in &all {
            if let Change::Put(d) | Change::Set(d) = c {
                let mode = self.data.book().and_then(|b| stands(b.sheet(), d.id as u32).map(|a| a.mode)).filter(|_| d.id != 0);
                places.push((d.frame(), mode, anchor(d.frame(), mode)));
            }
        }
        let given: Vec<Drawing> = all.iter().filter_map(|c| if let Change::Put(d) | Change::Set(d) = c { Some(d.clone()) } else { None }).collect();
        let label = match did {
            Did::Drew => "Ink",
            Did::Erased => "Eraser",
            Did::Moved => "Move",
            Did::Deleted => "Delete",
            Did::Shaped | Did::Worded => "Ink",
        };
        let mut put = 0;
        let Some(b) = self.data.book_mut() else { return 0 };
        let (next, ix) = (b.wb().next_object_id(), b.ix());
        b.change(label, |wb| {
            let Some(leaf) = wb.sheets.get_mut(ix).map(Arc::make_mut) else { return false };
            put = step(leaf, next, all, &|f, mode| places.iter().find(|p| p.0 == f && p.1 == mode).map(|p| p.2.clone()).unwrap_or_default());
            true
        });
        // What is put is known already as it would be read.
        let geo = self.geo();
        if let Some(b) = self.data.book() {
            for mut d in given {
                if d.id == 0 {
                    d.id = put;
                }
                let id = d.id as u32;
                if let (Some(xml), Some(p)) = (take::sheet_xml(b.sheet(), id), self.stands(&geo, object(b.sheet(), id))) {
                    self.inks.read.borrow_mut().insert((ix, id, hash(xml), p.map(f32::to_bits)), Some(d));
                }
            }
        }
        self.after(cx);
        put
    }

    fn ink_seen(&self, strokes: &[Stroke]) -> Option<Vec<Stroke>> {
        let ground = self.inks.ground?;
        let seen = |b: &Brush| {
            // A highlighter is what it is over, and an effect its own colors.
            if b.kind() == Kind::Highlighter || !b.effect.colors().is_empty() {
                return b.color;
            }
            let own = Rgba { r: (b.color >> 16 & 255) as f32 / 255., g: (b.color >> 8 & 255) as f32 / 255., b: (b.color & 255) as f32 / 255., a: 1. };
            let c = Rgba::from(super::paint::readable(own.into(), ground));
            let one = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
            one(c.r) << 16 | one(c.g) << 8 | one(c.b)
        };
        if strokes.iter().all(|s| seen(&s.brush) == s.brush.color) {
            return None;
        }
        let one = |s: &Stroke| {
            let mut s = s.clone();
            s.brush = Arc::new(Brush { color: seen(&s.brush), ..(*s.brush).clone() });
            s
        };
        Some(strokes.iter().map(one).collect())
    }

    fn ink_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(None, window, cx);
        self.words_done(false, window, cx);
        self.choose_object(None, cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    fn ink_said(&mut self, words: SharedString, cx: &mut Context<Self>) {
        self.tell(words, cx);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;
    use crate::ink::{Dot, Effect};

    fn line(kind: Kind, color: u32, way: &[(f64, f64)]) -> Stroke {
        Stroke::new(Arc::new(Brush::new(kind, color, 1., Effect::default())), way.iter().map(|p| Dot::new([p.0, p.1], 0.5)).collect())
    }

    fn there(f: Frame, mode: Option<AnchorMode>) -> Anchor {
        let dot = super::super::fit::DOT as f64;
        Anchor { cell: Default::default(), dx: (f.x0 / dot) as f32, dy: (f.y0 / dot) as f32, width: (f.wide() / dot) as f32, height: (f.tall() / dot) as f32, mode: mode.unwrap_or(AnchorMode::MoveAndSize) }
    }

    fn again(wb: &gridcraft_model::Workbook) -> gridcraft_model::Workbook {
        let (wb, said) = gridcraft_engine::io::open_bytes("x.xlsx", &gridcraft_engine::io::save_bytes(wb, "x.xlsx").unwrap()).unwrap();
        assert!(!said.iter().any(|w| w.starts_with("not kept")), "{said:?}");
        wb
    }

    #[test]
    fn ink_goes_into_the_file_and_is_kept_there() {
        let mut wb = gridcraft_model::Workbook::new();
        let strokes = vec![line(Kind::Highlighter, 0xFFFF00, &[(100., 100.), (300., 104.)]), line(Kind::Pen, 0xFF0000, &[(120., 140.), (160., 180.), (260., 150.)])];
        let whole = Drawing::new(0, strokes.clone());
        let id = step(Arc::make_mut(&mut wb.sheets[0]), 5, vec![Change::Put(whole.clone())], &there);
        assert_eq!(id, 5);
        let mut wb = again(&again(&wb));
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let id = s.stack()[0];
        let read = opened(s, id, 0, whole.frame()).unwrap();
        assert_eq!((read.strokes.len(), read.strokes[0].brush.kind(), read.strokes[1].brush.color), (2, Kind::Highlighter, 0xFF0000));
        // One stroke rubbed out: the object is the one it was, with a new part and no part left behind.
        let parts = s.preserved.as_ref().unwrap().parts.len();
        let xml = take::sheet_xml(s, id).unwrap().to_string();
        let mark = xml.split("creationId").nth(1).unwrap().split('/').next().unwrap().to_string();
        let mut less = read.clone();
        less.strokes.remove(0);
        step(s, 9, vec![Change::Set(less)], &there);
        // The picture for older readers was the engine's own image, and is a part now.
        assert_eq!((take::sheet_xml(s, id).unwrap().contains(&mark), s.preserved.as_ref().unwrap().parts.len()), (true, parts + 1));
        let mut wb = again(&wb);
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let id = s.stack()[0];
        assert_eq!(opened(s, id, 0, whole.frame()).unwrap().strokes.len(), 1);
        step(s, 9, vec![Change::Drop(0, u64::from(id))], &there);
        assert!(s.stack().is_empty() && s.preserved.as_ref().is_none_or(|p| p.parts.iter().all(|p| !p.name.contains("/ink/"))));
    }

    /// Ink that Excel drew is found, and goes back as it came.
    #[test]
    fn the_ink_of_excel_is_kept_as_it_is() {
        let file = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/ink/excel.xlsx"));
        let Ok(bytes) = file else { return };
        let (wb, _) = gridcraft_engine::io::open_bytes("x.xlsx", &bytes).unwrap();
        let inks = |wb: &gridcraft_model::Workbook| -> Vec<(u32, Vec<u8>)> {
            let s = &wb.sheets[0];
            s.stack().into_iter().filter_map(|id| Some((id, take::sheet_bytes(s, &part::held(take::sheet_xml(s, id)?).first()?.ink)?))).collect()
        };
        let was = inks(&wb);
        assert!(!was.is_empty());
        let now = inks(&again(&wb));
        assert_eq!(was.iter().map(|x| &x.1).collect::<Vec<_>>(), now.iter().map(|x| &x.1).collect::<Vec<_>>());
    }
}
