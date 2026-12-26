//! What a key changes of a page's picture. A page is drawn from a flat list
//! of what is on it (`page_display`), so the list it was drawn from laid
//! beside the one it has now says which of it differs, and how far up and
//! down that reaches; everywhere else the two pictures are the same. That
//! band alone is drawn again, and stands over the picture as it was
//! (`Drawn::patch`). A whole page drawn at every key was most of what a key
//! cost, and all of it went to the GPU again.
//!
//! It holds for what is written: a page whose paper changed, that has a
//! watermark, or on which something turned, bent or drawn as a figure
//! differs, is drawn whole.

use std::fmt::Write as _;
use std::sync::Arc;

use gpui::{canvas, point, px, size, Bounds, Corners, IntoElement, RenderImage, Styled as _};
use wordcraft_doc::props::Rgb;
use wordcraft_doc::Document;
use wordcraft_layout::display::{page_display, Draw};
use wordcraft_layout::{DocLayout, Page};

use super::side::Look;

/// The most of a page a patch is worth: past it the page is drawn whole, and
/// is what the next key is told from.
const MOST: f32 = 0.45;

/// A page's picture and what it was drawn from.
pub(super) struct Drawn {
    pub(super) rev: u64,
    pub(super) look: Look,
    pub(super) px_w: u32,
    pub(super) image: Arc<RenderImage>,
    sheet: Vec<Draw>,
    paper: Option<Rgb>,
    size: (f32, f32),
    /// What was written on it since, over its place.
    pub(super) patch: Option<Patch>,
}

#[derive(Clone)]
pub(super) struct Patch {
    /// The first of the picture's rows it stands over.
    from: u32,
    pub(super) image: Arc<RenderImage>,
}

/// What drawing a page anew came to.
pub(super) enum Now {
    /// As it is drawn already.
    Same,
    Patch(Patch),
    Whole,
}

/// The pixels of a page's rows `from` to `to`, blue first, `px_w` wide.
/// `sheet` is what is on the page.
fn rows(doc: &Document, page: &Page, sheet: &[Draw], px_w: u32, look: Look, band: Option<(u32, u32)>) -> Option<(u32, u32, Vec<u8>)> {
    let (how, scale) = (look.how(), px_w as f32 / page.w.max(1.));
    // A page the renderer panics on is left undrawn, not the app.
    let mut shot = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match band {
        None => wordcraft_render::render_page(doc, page, scale, &how),
        Some((from, to)) => wordcraft_render::render_area(doc, page, 0., from as f32 / scale, page.w, ((to - from) as f32 - 0.25) / scale, scale, &how),
    }))
    .ok()?;
    let from = band.map_or(0, |b| b.0);
    super::emoji::put_on(sheet, &mut shot.pixels, shot.width, from, scale);
    // The toolkit's pixels are blue first.
    crate::widgets::blue_first(&mut shot.pixels);
    Some((shot.width, shot.height, shot.pixels))
}

fn image(wide: u32, tall: u32, pixels: Vec<u8>) -> Option<Arc<RenderImage>> {
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(wide, tall, pixels)?)])))
}

/// A page with the words of the box written in upright, where they are turned with it: a caret and a choice stand level.
fn upright<'a>(doc: &Document, page: &'a Page, look: Look) -> std::borrow::Cow<'a, Page> {
    use std::borrow::Cow;
    let Some(id) = look.upright else { return Cow::Borrowed(page) };
    let turns: Vec<_> = [&page.items, &page.header, &page.footer].into_iter().flat_map(|i| wordcraft_layout::display::turned_boxes(doc, i)).collect();
    if !turns.iter().any(|t| t.0 == id) {
        return Cow::Borrowed(page);
    }
    Cow::Owned(Page { turns: Some(turns.into_iter().filter(|t| t.0 != id).collect()), ..page.clone() })
}

/// A page drawn whole, `px_w` pixels wide.
pub(super) fn whole(doc: &Document, page: &Page, px_w: u32, look: Look, rev: u64) -> Option<Drawn> {
    let page = &*upright(doc, page, look);
    let sheet = page_display(doc, page, &look.how().display);
    let (wide, tall, pixels) = rows(doc, page, &sheet, px_w, look, None)?;
    Some(Drawn { rev, look, px_w, image: image(wide, tall, pixels)?, sheet, paper: doc.settings.page_color, size: (page.w, page.h), patch: None })
}

impl Drawn {
    /// What is to be drawn for the page as it is now, seen the same way.
    pub(super) fn now(&self, doc: &Document, page: &Page) -> Now {
        if doc.settings.watermark.is_some() || doc.settings.page_color != self.paper || (page.w, page.h) != self.size {
            return Now::Whole;
        }
        let page = &*upright(doc, page, self.look);
        let sheet = page_display(doc, page, &self.look.how().display);
        let (top, foot) = match differs(&self.sheet, &sheet) {
            None => return Now::Same,
            Some(reach) if reach.1 - reach.0 <= page.h * MOST => reach,
            Some(_) => return Now::Whole,
        };
        let scale = self.px_w as f32 / page.w.max(1.);
        let all = self.image.size(0).height.0.max(1) as u32;
        let (from, to) = (((top * scale).floor().max(0.) as u32).min(all), ((foot * scale).ceil().max(0.) as u32).min(all));
        if from >= to {
            return Now::Same;
        }
        let Some((wide, tall, pixels)) = rows(doc, page, &sheet, self.px_w, self.look, Some((from, to))) else { return Now::Whole };
        match image(wide, tall, pixels) {
            Some(image) if tall == to - from && wide == self.image.size(0).width.0 as u32 => Now::Patch(Patch { from, image }),
            _ => Now::Whole,
        }
    }

    /// The page as it is drawn, in the page's own room. It stands on the
    /// screen's own pixels where it was drawn for this size, a pixel of its
    /// own on each, and the patch on the rows it was drawn for; while the
    /// pages are on their way to another size it is stretched to it.
    pub(super) fn paint(&self) -> impl IntoElement {
        let (whole, patch, px_w) = (self.image.clone(), self.patch.clone(), self.px_w as f32);
        canvas(
            |_, _, _| (),
            move |room, _, window, _| {
                let scale = window.scale_factor();
                let wide = f32::from(room.size.width) * scale;
                let one = if (wide - px_w).abs() < 1. { 1. / scale } else { wide / px_w / scale };
                let mut put = |image: Arc<RenderImage>, from: u32| {
                    let of = image.size(0);
                    let at = Bounds::new(room.origin + point(px(0.), px(from as f32 * one)), size(px(of.width.0 as f32 * one), px(of.height.0 as f32 * one)));
                    let _ = window.paint_image(at, at, Corners::default(), image, 0, false);
                };
                put(whole, 0);
                if let Some(patch) = patch {
                    put(patch.image, patch.from);
                }
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn images(self) -> impl Iterator<Item = Arc<RenderImage>> {
        std::iter::once(self.image).chain(self.patch.map(|p| p.image))
    }
}

/// The pages to be drawn before they are scrolled to, and what they are drawn from: the document and its pages as they stood, which another thread may read.
#[derive(Default)]
pub(super) struct Ahead {
    of: Option<(Arc<DocLayout>, Arc<Document>, u64, Look)>,
    /// Each page still to do, and how wide it is drawn.
    pub(super) due: Vec<(usize, u32)>,
}

/// One of them, on its way to its thread.
pub(super) struct Due {
    of: (Arc<DocLayout>, Arc<Document>, u64, Look),
    ix: usize,
    px_w: u32,
}

impl Ahead {
    pub(super) fn of(&mut self, layout: &Arc<DocLayout>, doc: &Document, rev: u64, look: Look) {
        if !self.of.as_ref().is_some_and(|(l, _, r, k)| Arc::ptr_eq(l, layout) && *r == rev && *k == look) {
            self.of = Some((layout.clone(), Arc::new(doc.clone()), rev, look));
        }
    }

    /// Whether what is drawn is of the pages at this address.
    pub(super) fn is_of(&self, layout: usize) -> bool {
        self.of.as_ref().is_some_and(|(l, ..)| Arc::as_ptr(l) as usize == layout)
    }

    /// The first to do. With none left the document is let go of: it is a whole one.
    pub(super) fn next(&mut self) -> Option<(usize, Due)> {
        let of = self.of.clone()?;
        if self.due.is_empty() {
            self.of = None;
            return None;
        }
        let (ix, px_w) = self.due.remove(0);
        Some((ix, Due { of, ix, px_w }))
    }
}

impl Due {
    pub(super) fn draw(self) -> Option<Drawn> {
        let (layout, doc, rev, look) = self.of;
        whole(&doc, layout.pages.get(self.ix)?, self.px_w, look, rev)
    }
}

/// How far down the page what two lists have apart begins and ends, or none
/// where they are the same.
fn differs(was: &[Draw], now: &[Draw]) -> Option<(f32, f32)> {
    let mut reach: Option<(f32, f32)> = None;
    let mut add = |d: &Draw| {
        let (top, foot) = reaches(d);
        reach = Some(reach.map_or((top, foot), |(a, b)| (a.min(top), b.max(foot))));
    };
    if was.len() == now.len() {
        for (a, b) in was.iter().zip(now).filter(|(a, b)| !same(a, b)) {
            add(a);
            add(b);
        }
        return reach;
    }
    let least = was.len().min(now.len());
    let head = was.iter().zip(now).take_while(|(a, b)| same(a, b)).count();
    let tail = was.iter().rev().zip(now.iter().rev()).take(least - head).take_while(|(a, b)| same(a, b)).count();
    was[head..was.len() - tail].iter().chain(&now[head..now.len() - tail]).for_each(add);
    reach
}

/// How far up and down what is drawn may be seen, with room to spare.
fn reaches(d: &Draw) -> (f32, f32) {
    let all = (f32::NEG_INFINITY, f32::INFINITY);
    let (top, foot, room) = match d {
        Draw::Glyphs { size, glyphs, .. } => {
            let (top, foot) = glyphs.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), g| (a.min(g.2), b.max(g.2)));
            // The tallest letters of a face go past its line.
            (top - size * 1.5, foot + size, *size)
        }
        Draw::Fill { rect, .. } | Draw::Image { rect, .. } => (rect.y, rect.y + rect.h, 0.),
        Draw::Line { y0, y1, width, .. } => (y0.min(*y1), y0.max(*y1), width * 3.),
        Draw::Mark { baseline, size, .. } | Draw::MarkText { baseline, size, .. } => (baseline - size * 1.5, baseline + size, *size),
        _ => return all,
    };
    // One with nothing in it is nowhere.
    if top > foot { (f32::INFINITY, f32::NEG_INFINITY) } else { (top - room - 1.5, foot + room + 1.5) }
}

/// Whether two are drawn alike.
fn same(a: &Draw, b: &Draw) -> bool {
    match (a, b) {
        (Draw::Glyphs { face, size, glyphs, color, alpha, synth_bold, synth_italic, .. }, Draw::Glyphs { face: f, size: s, glyphs: g, color: c, alpha: al, synth_bold: sb, synth_italic: si, .. }) => {
            face.id() == f.id() && size == s && color == c && alpha == al && synth_bold == sb && synth_italic == si && glyphs == g
        }
        (Draw::Fill { rect, color, alpha }, Draw::Fill { rect: r, color: c, alpha: al }) => rect == r && color == c && alpha == al,
        (Draw::Line { x0, y0, x1, y1, width, color, stroke, alpha }, Draw::Line { x0: a0, y0: b0, x1: a1, y1: b1, width: w, color: c, stroke: st, alpha: al }) => (x0, y0, x1, y1, width, alpha) == (a0, b0, a1, b1, w, al) && color == c && stroke == st,
        _ if std::mem::discriminant(a) != std::mem::discriminant(b) => false,
        // A chart, a shape: by everything they are written down as.
        _ => said(a) == said(b),
    }
}

/// A sum of what a thing writes itself as, kept nowhere.
fn said(d: &Draw) -> u64 {
    struct Sum(std::hash::DefaultHasher);
    impl std::fmt::Write for Sum {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            std::hash::Hasher::write(&mut self.0, s.as_bytes());
            Ok(())
        }
    }
    let mut sum = Sum(Default::default());
    let _ = write!(sum, "{d:?}");
    std::hash::Hasher::finish(&sum.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wordcraft_doc::{Pos, StoryRef};
    use wordcraft_engine::Session;

    const LOOK: Look = Look { body_pale: false, margins_pale: true, changes: true, simple: false, marks: false, apart: false, upright: None };

    fn pixels(d: &Drawn) -> Vec<u8> {
        let mut all = d.image.as_bytes(0).unwrap().to_vec();
        if let Some(p) = &d.patch {
            let from = p.from as usize * d.image.size(0).width.0 as usize * 4;
            let band = p.image.as_bytes(0).unwrap();
            all[from..from + band.len()].copy_from_slice(band);
        }
        all
    }

    /// A page written on and patched is the page drawn whole, in every
    /// sample: words put in and taken out all down it, a style changed.
    #[test]
    fn a_patched_page_is_the_page_drawn_whole() {
        let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
        let (mut patched, mut most) = (0, 0u8);
        for file in std::fs::read_dir(samples).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "docx")) {
            let Ok(doc) = wordcraft_docx::read(&std::fs::read(&file).unwrap()) else { continue };
            let mut session = Session::new(doc);
            let paras = session.doc.para_paths(StoryRef::Body);
            for path in paras.iter().step_by((paras.len() / 6).max(1)) {
                let _ = session.run("caret.set", &json!({"pos": Pos { story: StoryRef::Body, path: path.clone(), off: 0 }}));
                let first = session.layout();
                let mut kept: std::collections::HashMap<usize, Drawn> = first.pages.iter().enumerate().take(3).filter_map(|(ix, page)| Some((ix, whole(&session.doc, page, 700, LOOK, 0)?))).collect();
                for (cmd, with) in [("text.insert", json!({"text": "g"})), ("text.insert", json!({"text": "Ähnlich \u{4E2D}\u{6587}"})), ("text.deleteBackward", json!({})), ("text.insert", json!({"text": " \u{1F600}"}))] {
                    let _ = session.run(cmd, &with);
                    let layout = session.layout();
                    for (ix, page) in layout.pages.iter().enumerate().take(3) {
                        let Some(was) = kept.get_mut(&ix) else { continue };
                        let fresh = whole(&session.doc, page, 700, LOOK, 0).unwrap();
                        match was.now(&session.doc, page) {
                            Now::Same => was.patch = None,
                            Now::Patch(p) => {
                                patched += 1;
                                was.patch = Some(p);
                            }
                            Now::Whole => {
                                kept.insert(ix, fresh);
                                continue;
                            }
                        }
                        let apart = pixels(was).iter().zip(pixels(&fresh)).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0);
                        most = most.max(apart);
                        assert!(apart <= 3, "{}: page {ix} after {cmd} at {path:?}: {apart}", file.display());
                    }
                }
            }
        }
        assert!(patched > 20, "{patched}");
        eprintln!("{patched} patches, at most {most} apart");
    }
}
