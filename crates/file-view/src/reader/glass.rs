//! Glasses over the pages: the magnifier, which goes with the pointer, and a loupe in the hand, which is a mark. What one shows is put together from squares of the page drawn at the size it is shown at, kept on the shelf the pages' own are on, so it is as sharp as the page and nothing is drawn for a move of the pointer. Until its squares are in, those of the page stand in.

use file_core::pdf_marks::{self as pdf, Kind, Mark};
use serde::{Deserialize, Serialize};

use super::*;
use crate::i18n::phrase;

/// The magnifier's shape and width, kept for every file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Glass {
    /// How wide it is, in points.
    wide: f32,
    square: bool,
}

impl Default for Glass {
    fn default() -> Self {
        Glass { wide: 220., square: false }
    }
}

/// How many times larger it shows as it comes out. Another size was for what
/// was being looked at, and goes with it.
const PLAIN: f32 = 2.;

const ZOOMS: [(&str, f32); 5] = [("1.5×", 1.5), ("2×", 2.), ("3×", 3.), ("4×", 4.), ("6×", 6.)];
const WIDTHS: [(&str, f32); 3] = [(phrase("Small"), 150.), (phrase("Medium"), 220.), (phrase("Large"), 340.)];
const LEAST: f32 = 100.;
const MOST: f32 = 600.;
/// One that is no circle is so much less tall.
const FLAT: f32 = 0.66;

/// What of the magnifier a menu says otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lens {
    Zoom(f32),
    Wide(f32),
    Square(bool),
}

/// The magnifier while it is out: where the pointer is over the pages, where it is.
pub(super) struct Magnifying {
    pub(super) on: bool,
    pub(super) at: Option<Point<Pixels>>,
    zoom: f32,
}

impl Default for Magnifying {
    fn default() -> Self {
        Magnifying { on: false, at: None, zoom: PLAIN }
    }
}

impl Magnifying {
    /// Away, and as it was at first for when it is out again.
    fn end(&mut self) -> bool {
        std::mem::take(self).on
    }
}

/// One as it is drawn in this frame, from the view's corner.
#[derive(Clone)]
pub(super) struct Seen {
    pub(super) at: Bounds<Pixels>,
    pub(super) round: Pixels,
    pub(super) image: Option<Arc<RenderImage>>,
    /// It has a rim and a shadow of its own; a loupe's rim is the mark's.
    pub(super) rim: bool,
    /// The squares it is made of, and what it was put together from: the same again is the same picture.
    squares: Vec<tiles::Key>,
    of: Of,
}

/// Its place, how much larger it shows, where the pages stand, how they are drawn and how large all of them are, and what is laid over them.
#[derive(Clone, PartialEq)]
struct Of {
    at: Bounds<Pixels>,
    zoom: f32,
    roll: (f64, f64),
    drawn: (u64, u8, bool, u32),
    pages: (f64, f64),
    washes: Rc<Vec<(Bounds<Pixels>, Rgba)>>,
    /// Every square of it was there.
    whole: bool,
}

/// A page under a glass: how it is drawn in it, its corner in the glass's pixels, and what is laid over it there.
struct Under {
    look: Look,
    /// The page as it is drawn in the view, and small, to stand in.
    near: [Look; 2],
    page: (u32, u32),
    corner: (i64, i64),
}

/// A picture being put together, blue first, and clear where there is no page.
struct Sheet {
    w: i64,
    h: i64,
    pixels: Vec<u8>,
}

impl Sheet {
    fn new(w: u32, h: u32) -> Self {
        Sheet { w: w as i64, h: h as i64, pixels: vec![0; w as usize * h as usize * 4] }
    }

    /// The rows and the columns of a box that are on it.
    fn on(&self, (x, y): (i64, i64), (w, h): (i64, i64)) -> Option<(Range<i64>, Range<i64>)> {
        let (cols, rows) = (x.max(0)..(x + w).min(self.w), y.max(0)..(y + h).min(self.h));
        (!cols.is_empty() && !rows.is_empty()).then_some((cols, rows))
    }

    fn fill(&mut self, at: (i64, i64), size: (i64, i64), [r, g, b, a]: [u8; 4]) {
        let Some((cols, rows)) = self.on(at, size) else { return };
        for y in rows {
            let from = ((y * self.w + cols.start) * 4) as usize;
            self.pixels[from..from + (cols.end - cols.start) as usize * 4].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[b, g, r, a]));
        }
    }

    /// A picture put on it as it is.
    fn put(&mut self, (x, y): (i64, i64), bytes: &[u8], wide: i64) {
        let tall = bytes.len() as i64 / 4 / wide.max(1);
        let Some((cols, rows)) = self.on((x, y), (wide, tall)) else { return };
        let long = (cols.end - cols.start) as usize * 4;
        for row in rows {
            let (from, to) = ((((row - y) * wide + cols.start - x) * 4) as usize, ((row * self.w + cols.start) * 4) as usize);
            self.pixels[to..to + long].copy_from_slice(&bytes[from..from + long]);
        }
    }

    /// A color laid over a box of it.
    fn wash(&mut self, at: (i64, i64), size: (i64, i64), ink: Rgba) {
        let Some((cols, rows)) = self.on(at, size) else { return };
        let over = [ink.b, ink.g, ink.r].map(|v| v * 255. * ink.a);
        for y in rows {
            let from = ((y * self.w + cols.start) * 4) as usize;
            for p in self.pixels[from..from + (cols.end - cols.start) as usize * 4].chunks_exact_mut(4).filter(|p| p[3] > 0) {
                (0..3).for_each(|n| p[n] = (p[n] as f32 * (1. - ink.a) + over[n]).round() as u8);
            }
        }
    }
}

impl Reader {
    /// The magnifier out, or away.
    pub(crate) fn magnify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.contact_away(None, cx);
        let was = self.magnifying.end();
        self.magnifying.on = !was && self.is_open();
        let view = self.roll.0.view.get();
        let at = window.mouse_position();
        // Asked for by a key it is there at once where the pointer is, and by its button once that comes back over the pages.
        self.magnifying.at = view.contains(&at).then_some(at);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn unmagnify(&mut self) -> bool {
        self.magnifying.end()
    }

    /// What its button's arrow drops.
    pub(super) fn glass_menu(&self, under: Bounds<Pixels>, cx: &mut Context<Self>) {
        let (now, zoom) = (places::kept().glass, self.magnifying.zoom);
        let item = |name: &'static str, lens: Lens, on: bool| (name, MenuDo::Read(ReadDo::Lens(lens), on));
        let mut items: Vec<_> = ZOOMS.iter().map(|(name, z)| item(name, Lens::Zoom(*z), zoom == *z)).collect();
        items.push(("", MenuDo::Rule));
        items.extend(WIDTHS.iter().map(|(name, w)| item(t(name), Lens::Wide(*w), now.wide == *w)));
        items.push(("", MenuDo::Rule));
        items.push(item(t("Circle"), Lens::Square(false), !now.square));
        items.push(item(t("Rectangle"), Lens::Square(true), now.square));
        cx.emit(ReaderEvent::Menu(point(under.left(), under.bottom() + px(4.)), items));
    }

    /// Set otherwise from there, which has it out.
    pub(super) fn lens(&mut self, to: Lens, cx: &mut Context<Self>) {
        match to {
            Lens::Zoom(z) => self.magnifying.zoom = z,
            Lens::Wide(w) => self.set_glass(|g| g.wide = w, cx),
            Lens::Square(on) => self.set_glass(|g| g.square = on, cx),
        }
        self.contact_away(None, cx);
        self.magnifying.on = true;
    }

    fn set_glass(&mut self, change: impl FnOnce(&mut Glass), cx: &mut Context<Self>) {
        let was = places::kept().glass;
        change(&mut places::kept().glass);
        if places::kept().glass != was {
            cx.background_executor().spawn(async { places::write() }).detach();
            cx.notify();
        }
    }

    /// A pinch, or ⌘ and the wheel, over the pages with the magnifier out: how far it enlarges. Whether it is out.
    pub(super) fn glass_zoomed(&mut self, by: f32, cx: &mut Context<Self>) -> bool {
        if !self.magnifying.on || self.magnifying.at.is_none() {
            return false;
        }
        self.magnifying.zoom = (self.magnifying.zoom * by.exp()).clamp(pdf::ZOOMS.0, pdf::ZOOMS.1);
        cx.notify();
        self.on_its_way(cx);
        true
    }

    /// ⌥ and the wheel, and [ and ]: how wide it is. Whether it is out.
    pub(super) fn glass_sized(&mut self, by: f32, cx: &mut Context<Self>) -> bool {
        if !self.magnifying.on {
            return false;
        }
        self.set_glass(|g| g.wide = (g.wide * by.exp()).clamp(LEAST, MOST).round(), cx);
        true
    }

    /// The glasses of this frame put together, and the squares they want that are not on the shelf. `washes` are what is chosen and found on the pages, from the view's corner.
    pub(super) fn glasses(&mut self, washes: &[(Bounds<Pixels>, Rgba)], still: bool, tasks: &mut Vec<Task>, cx: &mut Context<Self>) {
        let mut all = Vec::new();
        let view = self.roll.0.view.get();
        // A loupe in the hand, or on its way to its page.
        let held: Vec<(u32, Mark)> = self.marking.over.iter().filter(|(_, m)| m.kind == Kind::Loupe).cloned().collect();
        for (leaf, mark) in held {
            let b = self.doc().and_then(|d| d.place_of(leaf)).and_then(|page| self.box_in(page, mark.rect));
            if let Some([x0, y0, x1, y1]) = b {
                let at = Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0)));
                all.push((at, mark.zoom, at.size.width.min(at.size.height) / 2., false));
            }
        }
        if let Some(at) = self.magnifying.at.filter(|_| self.magnifying.on && self.marking.grip.is_none()) {
            let g = places::kept().glass;
            let wide = g.wide.min(f32::from(view.size.width) - 24.).max(60.);
            let tall = if g.square { wide * FLAT } else { wide };
            let at = Bounds::centered_at(at - view.origin, size(px(wide), px(tall)));
            all.push((at, self.magnifying.zoom, if g.square { px(12.) } else { px(wide / 2.) }, true));
        }
        if all.is_empty() && self.glass.is_empty() {
            return;
        }
        let was = std::mem::take(&mut self.glass);
        let mut gone: Vec<Arc<RenderImage>> = was.iter().filter_map(|s| s.image.clone()).collect();
        let washes = Rc::new(washes.to_vec());
        for (at, zoom, round, rim) in all {
            let id = self.doc().map_or(0, |d| d.id);
            let of = Of { at, zoom, roll: self.roll.at(), drawn: (id, self.turn, self.night, tiles::steps(self.layout.usual * self.scale)), pages: (self.layout.width, self.layout.height), washes: washes.clone(), whole: true };
            // One whole stays so whatever else comes to the shelf; its squares are in use all the same.
            if let Some(same) = was.iter().find(|s| s.of == of) {
                same.squares.iter().for_each(|key| _ = self.shelf.has(key));
                self.glass.push(Seen { round, rim, ..same.clone() });
                continue;
            }
            let (image, squares, whole) = self.under_glass(at, zoom, &washes, still, tasks);
            self.glass.push(Seen { at, round, image, rim, squares, of: Of { whole, ..of } });
        }
        gone.retain(|g| self.glass.iter().all(|s| s.image.as_ref().is_none_or(|i| !Arc::ptr_eq(i, g))));
        drop_images(gone, cx);
    }

    /// What is under a glass, so many times larger about its middle.
    fn under_glass(&mut self, at: Bounds<Pixels>, zoom: f32, washes: &[(Bounds<Pixels>, Rgba)], still: bool, tasks: &mut Vec<Task>) -> (Option<Arc<RenderImage>>, Vec<tiles::Key>, bool) {
        let Some(doc) = self.doc().cloned() else { return (None, Vec::new(), false) };
        let scale = self.scale;
        let (w, h) = ((f32::from(at.size.width) * scale).round().max(1.) as u32, (f32::from(at.size.height) * scale).round().max(1.) as u32);
        if w > 4096 || h > 4096 || self.layout.len() == 0 {
            return (None, Vec::new(), false);
        }
        let middle = at.center();
        let off = self.roll.at();
        // The middle on the pages, and how much of them the glass shows.
        let (mx, my) = (f32::from(middle.x) as f64 + off.0, f32::from(middle.y) as f64 + off.1);
        let half = f32::from(at.size.height) as f64 / 2. / zoom as f64;
        let mut sheet = Sheet::new(w, h);
        let (mut squares, mut whole) = (Vec::new(), true);
        for page in self.layout.between(my - half, my + half) {
            let [left, top, ..] = self.layout.page(page);
            let own = self.layout.zoom(page);
            let (leaf, drawn) = doc.leaves[page];
            let look = Look { doc: drawn, page: leaf, turn: self.turn, night: self.night, scale: tiles::steps(own * scale * zoom) };
            let k = look.pixels() as f64 / own as f64;
            let size_of = layout::turned(doc.sizes[page], self.turn);
            let under = Under {
                look,
                near: [Look { scale: tiles::steps(own * scale), ..look }, Look { scale: tiles::whole_scale(doc.sizes[page]), ..look }],
                page: (((size_of.0 * look.pixels()).ceil() as u32).max(1), ((size_of.1 * look.pixels()).ceil() as u32).max(1)),
                // To a whole pixel, so a square lies on it as it was drawn.
                corner: ((w as f64 / 2. - (mx - left) * k).round() as i64, (h as f64 / 2. - (my - top) * k).round() as i64),
            };
            whole &= self.lay_page(&mut sheet, &under, self.block_of(page), still, tasks, &mut squares);
        }
        // What is chosen and what is found is larger with the page.
        let k = zoom * scale;
        for (b, ink) in washes {
            let to = |v: Pixels, m: Pixels, side: u32| (f32::from(v - m) * k + side as f32 / 2.).round() as i64;
            let (x0, y0, x1, y1) = (to(b.left(), middle.x, w), to(b.top(), middle.y, h), to(b.right(), middle.x, w), to(b.bottom(), middle.y, h));
            sheet.wash((x0, y0), (x1 - x0, y1 - y0), *ink);
        }
        let image = image::RgbaImage::from_raw(w, h, sheet.pixels).map(|made| Arc::new(RenderImage::new(vec![image::Frame::new(made)])));
        (image, squares, whole)
    }

    /// A page in a glass: its squares there are, and for the rest the page as the view has it, until they are drawn, `block` by `block` of them at a time. Whether all were there.
    fn lay_page(&mut self, sheet: &mut Sheet, under: &Under, block: u16, still: bool, tasks: &mut Vec<Task>, squares: &mut Vec<tiles::Key>) -> bool {
        let paper = if self.night { hayro::NIGHT_PAPER } else { [255; 4] };
        let page = (under.page.0 as i64, under.page.1 as i64);
        let Some((cols, rows)) = sheet.on(under.corner, page) else { return true };
        let side = tiles::TILE as i64;
        let (x, y) = under.corner;
        let mut wanted = Vec::new();
        for r in (rows.start - y) / side..=(rows.end - 1 - y) / side {
            for c in (cols.start - x) / side..=(cols.end - 1 - x) / side {
                let corner = (x + c * side, y + r * side);
                let room = (side.min(page.0 - c * side), side.min(page.1 - r * side));
                let part = Part::Tile(c as u16, r as u16);
                squares.push((under.look, part));
                match self.shelf.get(&(under.look, part)) {
                    Some(Made::Flat(ink)) => sheet.fill(corner, room, ink),
                    Some(Made::Image(image, _)) => {
                        if let Some(bytes) = image.as_bytes(0) {
                            sheet.put(corner, bytes, image.size(0).width.0 as i64);
                        }
                    }
                    None => {
                        sheet.fill(corner, room, paper);
                        self.stand_in(sheet, under, corner, room);
                        wanted.push(Task::Block(under.look, c as u16 / block * block, r as u16 / block * block, block));
                    }
                }
            }
        }
        let whole = wanted.is_empty();
        if still {
            // The pages small come first, and then what is looked at closest.
            let at = tasks.iter().take_while(|t| matches!(t, Task::Whole(_))).count();
            let mut asked = HashSet::new();
            wanted.retain(|t| !tasks.contains(t) && asked.insert(*t));
            tasks.splice(at..at, wanted);
        }
        whole
    }

    /// A square not drawn yet, out of those the view has of the page or its small picture, each pixel the nearest there is.
    fn stand_in(&mut self, sheet: &mut Sheet, under: &Under, corner: (i64, i64), room: (i64, i64)) {
        let Some((cols, rows)) = sheet.on(corner, room) else { return };
        let small = match self.shelf.get(&(under.near[1], Part::Whole)) {
            Some(Made::Image(image, _)) => Some(image),
            _ => None,
        };
        let side = tiles::TILE as i64;
        let k = [0, 1].map(|n| under.near[n].pixels() as f64 / under.look.pixels() as f64);
        let mut last: Option<((i64, i64), Option<Made>)> = None;
        for y in rows {
            for x in cols.clone() {
                let on = |k: f64| (((x - under.corner.0) as f64 + 0.5) * k, ((y - under.corner.1) as f64 + 0.5) * k);
                let (nx, ny) = on(k[0]);
                let (nx, ny) = (nx as i64, ny as i64);
                let tile = (nx / side, ny / side);
                if last.as_ref().is_none_or(|l| l.0 != tile) {
                    last = Some((tile, self.shelf.get(&(under.near[0], Part::Tile(tile.0 as u16, tile.1 as u16)))));
                }
                let of = |image: &RenderImage, x: i64, y: i64| -> Option<[u8; 4]> {
                    let size = image.size(0);
                    let (w, h) = (size.width.0 as i64, size.height.0 as i64);
                    let at = ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
                    image.as_bytes(0)?.get(at..at + 4)?.try_into().ok()
                };
                let ink = match last.as_ref().and_then(|l| l.1.as_ref()) {
                    Some(Made::Flat([r, g, b, a])) => Some([*b, *g, *r, *a]),
                    Some(Made::Image(image, _)) => of(image, nx % side, ny % side),
                    None => small.as_ref().and_then(|image| {
                        let (sx, sy) = on(k[1]);
                        of(image, sx as i64, sy as i64)
                    }),
                };
                if let Some(ink) = ink {
                    let at = ((y * sheet.w + x) * 4) as usize;
                    sheet.pixels[at..at + 4].copy_from_slice(&ink);
                }
            }
        }
    }

    /// The glasses drawn over the pages: the page in them, and round the magnifier its rim.
    pub(super) fn draw_glasses(&self, cx: &App) -> Vec<AnyElement> {
        let theme = cx.theme();
        self.glass
            .iter()
            .filter(|s| s.rim)
            .map(|s| {
                div()
                    .absolute()
                    .left(s.at.left())
                    .top(s.at.top())
                    .w(s.at.size.width)
                    .h(s.at.size.height)
                    .rounded(s.round)
                    .bg(theme.background)
                    .shadow(crate::widgets::float_shadow(theme))
                    .children(s.image.clone().map(|i| img(ImageSource::Render(i)).size_full().rounded(s.round)))
                    .child(div().absolute().inset_0().rounded(s.round).border_2().border_color(theme.foreground.opacity(0.28)))
                    .into_any_element()
            })
            .collect()
    }

    /// The loupes in the hand, for what is painted with the marks.
    pub(super) fn held_glass(&self, at: Bounds<Pixels>) -> Option<Seen> {
        self.glass.iter().find(|s| !s.rim && s.at == at).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::{Glass, Magnifying, Rgba, Sheet, PLAIN};

    /// How much it enlarges begins anew each time, and what was kept of it
    /// before is read over; its width and its shape are kept.
    #[test]
    fn the_magnifier_begins_at_its_own_strength() {
        let mut out = Magnifying { on: true, zoom: 6., ..Default::default() };
        assert!(out.end() && !out.on && out.zoom == PLAIN);
        let kept: Glass = serde_json::from_str(r#"{"zoom":6.0,"wide":340.0,"square":true}"#).unwrap();
        assert_eq!(kept, Glass { wide: 340., square: true });
        assert!(serde_json::to_value(kept).unwrap().get("zoom").is_none());
    }

    #[test]
    fn a_picture_lies_where_it_is_put_and_no_further() {
        let mut s = Sheet::new(4, 3);
        s.fill((1, 1), (9, 9), [1, 2, 3, 255]);
        assert_eq!((&s.pixels[..4], &s.pixels[4 * 5..4 * 6]), (&[0, 0, 0, 0][..], &[3, 2, 1, 255][..]));
        // Two by two, its last column and row past the edge.
        let picture: Vec<u8> = (0..16).collect();
        s.put((3, 2), &picture, 2);
        s.put((-1, 0), &picture, 2);
        assert_eq!((&s.pixels[4 * 11..], &s.pixels[..4], &s.pixels[4 * 4..4 * 5]), (&[0, 1, 2, 3][..], &[4, 5, 6, 7][..], &[12, 13, 14, 15][..]));
        s.put((9, 9), &picture, 2);
        // A wash leaves what is no page alone.
        s.wash((0, 0), (4, 3), Rgba { r: 1., g: 1., b: 1., a: 1. });
        assert_eq!((&s.pixels[4 * 5..4 * 6], &s.pixels[4 * 2..4 * 3]), (&[255; 4][..], &[0; 4][..]));
    }
}
