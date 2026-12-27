//! A part of a page chosen by a box drawn on it: copied as a picture, the page cropped to it, or all under it gone for good. What is redacted is not covered: the page is made anew of a picture of itself with the box in it, and of the letters outside the box, and the file is written without the page it had.

use file_core::pdf_marks::{self as pdf, redrawn, Base, Kind, Mark};
use gpui_component::h_flex;
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::kurbo::{Affine, Point as Place};

use super::hand::{Grip, Hand, AREA};
use super::marks::System;
use super::*;
use crate::widgets::{float_shadow, swallow_click, Lights as _};

/// How dense a page drawn anew is, in points an inch: as a good scan.
const DENSE: f32 = 220.;
/// The least a part is, on the screen: under it a press was only a press.
const LEAST: f32 = 6.;
/// The room of its three buttons, and how far from it they stand.
const BAR: f32 = 32.;
const OFF: f32 = 8.;

/// Whether a box touches one of those.
pub(super) fn under(r: [f64; 4], boxes: &[[f64; 4]]) -> bool {
    boxes.iter().any(|b| r[2] > b[0] && r[0] < b[2] && r[3] > b[1] && r[1] < b[3])
}

impl Reader {
    /// Whether a point of the window is in the part chosen.
    pub(super) fn on_area(&self, at: Point<Pixels>) -> bool {
        self.marking.area.is_some_and(|(leaf, b)| self.spot(at).is_some_and(|(_, on, p)| on == leaf && p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]))
    }

    /// A press where a part is chosen: on its handles and in it the part is taken, and beside it let go. Whether it was the part's.
    pub(super) fn area_press(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some((leaf, rect)) = self.marking.area else { return false };
        cx.notify();
        let mark = Mark { rect, ..Mark::new(AREA, Kind::Box) };
        if let Some(n) = self.handle_at(at) {
            self.marking.grip = Some(Grip::Handle((leaf, AREA), n, mark, true));
            return true;
        }
        if let Some((_, _, p)) = self.spot(at).filter(|_| self.on_area(at)) {
            self.marking.grip = Some(Grip::Move((leaf, AREA), p, mark, true));
            return true;
        }
        self.marking.area = None;
        false
    }

    /// One drawn out: chosen, unless it was only a press.
    pub(super) fn area_drawn(&mut self) {
        let zoom = |leaf: u32| self.zoom_of(leaf);
        self.marking.area = self.marking.area.filter(|(leaf, b)| (b[2] - b[0]).min(b[3] - b[1]) * zoom(*leaf) >= LEAST as f64);
        if self.marking.area.is_some() {
            self.marking.hand = None;
        }
    }

    /// The part copied as a picture, as it is read.
    pub(super) fn area_copy(&mut self, cx: &mut Context<Self>) {
        if self.forbidden(super::owner::Forbid::Copy, cx) {
            return;
        }
        let (Some((leaf, rect)), Some(doc)) = (self.marking.area, self.doc().cloned()) else { return };
        let Some((page, up)) = doc.place_of(leaf).and_then(|page| Some((page, doc.pdf.pages().get(page)?.initial_transform(true).to_kurbo()))) else { return };
        let at = layout::turn_box(flat(up, rect), doc.sizes[page], self.turn);
        let turn = self.turn;
        cx.spawn(async move |_, cx| {
            let made = cx.background_executor().spawn(async move { png(&shot(&doc, page, turn, at, DENSE / 72.)?) }).await;
            if let Some(bytes) = made {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes))));
            }
        })
        .detach();
        self.marking.area = None;
        cx.notify();
    }

    /// The page cropped to the part.
    fn area_crop(&mut self, cx: &mut Context<Self>) {
        let Some((leaf, rect)) = self.marking.area.take() else { return };
        self.land = Some(leaf);
        self.crop(leaf, Some(rect), cx);
    }

    /// All that is under the part gone from the page. It can be taken back until the file is closed.
    fn area_redact(&mut self, cx: &mut Context<Self>) {
        let (Some((leaf, rect)), Some(doc), Some((own, base))) = (self.marking.area.take(), self.doc().cloned(), self.marking.base.clone()) else { return };
        cx.notify();
        if self.refuse(cx) {
            return;
        }
        let edits = self.marking.now.clone();
        let Some((page, from)) = doc.place_of(leaf).zip(edits.leaves.iter().find(|l| l.key == leaf).map(|l| l.from.clone())) else { return };
        // The marks under it go with it, whatever they say.
        let marks = self.marking.marks(leaf);
        let stay: Vec<Mark> = marks.iter().filter(|m| !under(m.rect, &[rect])).cloned().collect();
        let taken = edits.clone();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let kept: Vec<file::Kept> = taken.leaves.iter().map(|l| (l.key, false)).collect();
                    let how = |after| pdf::How { bare: Some(leaf), after, ..Default::default() };
                    let bare = doc.changed(&own, &kept, |after| base.tail(&taken, &System, &how(after)).ok())?;
                    let read = || drawn_over(&bare, page, rect);
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // What was done meanwhile stands on a page that is no more.
                let same = this.marking.now.leaves.iter().find(|l| l.key == leaf) == edits.leaves.iter().find(|l| l.key == leaf);
                let Some(made) = made.filter(|_| same) else { return cx.emit(ReaderEvent::Bad(t("That could not be done to this PDF.").into())) };
                let from = match from {
                    pdf::From::Page(n) => pdf::From::Redrawn(made, n, Arc::new(vec![rect])),
                    pdf::From::Redrawn(_, n, over) => pdf::From::Redrawn(made, n, Arc::new(over.iter().copied().chain([rect]).collect())),
                    _ => pdf::From::Other(made, 0),
                };
                let other = matches!(from, pdf::From::Other(..));
                this.marking.chosen = None;
                this.change(None, |edits| {
                    if let Some(l) = Arc::make_mut(&mut edits.leaves).iter_mut().find(|l| l.key == leaf) {
                        // A page brought from another file is one of this one's own now, and so are the marks on it.
                        let stay = if other { stay.iter().filter_map(|m| m.copied(m.id)).collect() } else { stay };
                        (l.from, l.turn, l.crop, l.marks) = (from, 0, None, Some(Arc::new(stay)));
                    }
                }, cx);
            });
        })
        .detach();
    }

    /// What can be done with the part, under it or over it, never off the view.
    pub(super) fn draw_area(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (leaf, rect) = self.marking.area.filter(|_| self.marking.grip.is_none())?;
        let b = self.box_in(self.doc()?.place_of(leaf)?, rect)?;
        let (w, h) = self.view_room();
        if b[3] < 0. || b[1] > h {
            return None;
        }
        let theme = cx.theme().clone();
        let y = if b[3] + OFF + BAR + 8. <= h { b[3] + OFF } else if b[1] - OFF - BAR >= 8. { b[1] - OFF - BAR } else { h - BAR - 16. };
        let may = self.marking.may();
        let tool = |id: &'static str, icon: &'static str, words: &'static str, live: bool, does: fn(&mut Reader, &mut Context<Reader>)| {
            h_flex()
                .id(id)
                .h(px(BAR - 8.))
                .px(px(9.))
                .gap(px(6.))
                .rounded(px(6.))
                .whitespace_nowrap()
                .when(!live, |d| d.opacity(0.4))
                .when(live, |d| {
                    d.cursor_pointer().lights(id, theme.foreground.opacity(0.07)).on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        does(this, cx);
                        window.focus(&this.focus, cx);
                    }))
                })
                .child(gpui_component::Icon::default().path(icon).size(px(14.)).text_color(theme.muted_foreground))
                .child(words)
        };
        // Its middle under the part's, in room as wide as the view.
        let middle = (b[0].max(0.) + b[2].min(w)) / 2.;
        let half = middle.min(w - middle).max(120.);
        Some(
            div()
                .absolute()
                .left(px((middle - half).max(0.)))
                .top(px(y))
                .w(px((half * 2.).min(w)))
                .flex()
                .justify_center()
                .child(
                    h_flex()
                        .id("pdf-area")
                        .p(px(3.))
                        .gap(px(1.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .text_size(px(12.))
                        .text_color(theme.popover_foreground)
                        .shadow(float_shadow(&theme))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .child(tool("pdf-area-copy", "icons/copy.svg", t("Copy"), true, |r, cx| r.area_copy(cx)))
                        .child(tool("pdf-area-crop", "icons/crop.svg", t("Crop"), may.pages, |r, cx| r.area_crop(cx)))
                        .child(tool("pdf-area-redact", "icons/redact.svg", t("Redact"), may.pages && may.mark, |r, cx| r.area_redact(cx))),
                )
                .into_any_element(),
        )
    }

    /// The part taken in the hand to be drawn, or put away.
    pub(crate) fn area_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take(Hand::Area, window, cx);
    }
}

/// A box of a page as it is read, unturned.
fn flat(up: Affine, r: [f64; 4]) -> [f32; 4] {
    let (a, b) = (up * Place::new(r[0], r[1]), up * Place::new(r[2], r[3]));
    [a.x.min(b.x) as f32, a.y.min(b.y) as f32, a.x.max(b.x) as f32, a.y.max(b.y) as f32]
}

/// A part of a page on white paper, red first.
fn shot(doc: &Doc, page: usize, turn: u8, at: [f32; 4], pixels: f32) -> Option<image::RgbImage> {
    let drawn = work::picture(doc, page, turn, at, pixels, false)?;
    let size = drawn.size(0);
    // It is clear where nothing is drawn, and blue first.
    let rgb = drawn.as_bytes(0)?.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]].map(|v| ((v as u32 * p[3] as u32 + 255 * (255 - p[3] as u32)) / 255) as u8)).collect();
    image::RgbImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgb)
}

fn png(picture: &image::RgbImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A page as a file of its own, drawn with nothing over it, black in the box, and the letters clear of it.
fn drawn_over(doc: &Doc, page: usize, over: [f64; 4]) -> Option<Arc<Base>> {
    let own = doc.pdf.pages().get(page)?;
    let (w, h) = doc.sizes[page];
    let up = own.initial_transform(true).to_kurbo();
    let down = up.inverse();
    let mut picture = shot(doc, page, 0, [0., 0., w, h], DENSE / 72.)?;
    let (pw, ph) = picture.dimensions();
    let black = flat(up, over);
    let across = |v: f32, w: f32, n: u32, up: bool| (if up { (v / w * n as f32).ceil() } else { (v / w * n as f32).floor() }).clamp(0., n as f32) as u32;
    // To the whole points round it, so that not a part of a letter's edge is left.
    for y in across(black[1], h, ph, false)..across(black[3], h, ph, true) {
        for x in across(black[0], w, pw, false)..across(black[2], w, pw, true) {
            picture.put_pixel(x, y, image::Rgb([0; 3]));
        }
    }
    // What takes a square to a box of the page as it is read, its foot below.
    let square = |x: f64, y: f64, right: [f64; 2], over: [f64; 2]| {
        let (o, a, b) = (down * Place::new(x, y), down * Place::new(x + right[0], y + right[1]), down * Place::new(x + over[0], y + over[1]));
        [a.x - o.x, a.y - o.y, b.x - o.x, b.y - o.y, o.x, o.y]
    };
    let words = doc.words(page);
    let letters = words
        .each()
        .filter(|(text, at, _)| *text != words::UNSAID.encode_utf8(&mut [0; 4]) && !(at[2] > black[0] && at[0] < black[2] && at[3] > black[1] && at[1] < black[3]))
        .map(|(text, at, way)| {
            let [x0, y0, x1, y1] = at.map(|v| v as f64);
            // A letter's line is a fifth of its box over the foot of it.
            let (long, tall) = if way % 2 == 0 { (x1 - x0, y1 - y0) } else { (y1 - y0, x1 - x0) };
            let (em, foot) = (tall / 1.1, tall * 0.2);
            let place = match way {
                0 => square(x0, y1 - foot, [long, 0.], [0., -em]),
                1 => square(x0 + foot, y0, [0., long], [em, 0.]),
                2 => square(x1, y0 + foot, [-long, 0.], [0., em]),
                _ => square(x1 - foot, y1, [0., -long], [-em, 0.]),
            };
            redrawn::Stays { text: text.to_string(), place }
        })
        .collect::<Vec<_>>();
    let b = own.intersected_crop_box();
    let turn = match own.rotation() {
        hayro::hayro_syntax::page::Rotation::None => 0,
        hayro::hayro_syntax::page::Rotation::Horizontal => 1,
        hayro::hayro_syntax::page::Rotation::Flipped => 2,
        hayro::hayro_syntax::page::Rotation::FlippedHorizontal => 3,
    };
    let place = square(0., h as f64, [w as f64, 0.], [0., -(h as f64)]);
    let made = redrawn::page(&redrawn::Shot { paper: [b.x0, b.y0, b.x1, b.y1], turn, size: (pw, ph), rgb: picture.into_raw(), place }, &letters)?;
    Base::read(Arc::new(hayro::hayro_syntax::Pdf::new(made).ok()?), "").ok().map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::{drawn_over, file, redrawn, shot};

    /// What is under the box is black and its letters are gone; the others are where they were, however the page is turned.
    #[test]
    fn what_is_redacted_is_gone_and_the_rest_stays() {
        for turn in 0..4 {
            let blank = redrawn::Shot { paper: [10., 20., 210., 120.], turn, size: (2, 1), rgb: vec![255; 6], place: [200., 0., 0., 100., 10., 20.] };
            let letter = |text: &str, x: f64, y: f64| redrawn::Stays { text: text.into(), place: [8., 0., 0., 12., x, y] };
            let bytes = redrawn::page(&blank, &[letter("a", 30., 40.), letter("b", 38., 40.), letter("c", 150., 90.)]).unwrap();
            let path = std::env::temp_dir().join(format!("area-{}-{turn}.pdf", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            let doc = file::open(&path, "").unwrap_or_else(|_| panic!("it opens"));
            let _ = std::fs::remove_file(&path);
            let was = doc.words(0);
            let made = drawn_over(&doc, 0, [20., 30., 60., 60.]).expect("it is drawn");
            std::fs::write(&path, made.bytes()).unwrap();
            let now = file::open(&path, "").unwrap_or_else(|_| panic!("it opens"));
            let _ = std::fs::remove_file(&path);
            assert_eq!(now.sizes[0], doc.sizes[0]);
            let words = now.words(0);
            let (before, after) = (was.each().last().unwrap(), words.each().last().unwrap());
            assert_eq!((words.len(), after.0, after.2), (1, "c", before.2), "turn {turn}");
            assert!(before.1.iter().zip(after.1).all(|(a, b)| (a - b).abs() < 0.6), "turn {turn}: {before:?} {after:?}");
            let (w, h) = now.sizes[0];
            let picture = shot(&now, 0, 0, [0., 0., w, h], 1.).unwrap();
            let black = picture.pixels().filter(|p| p.0[0] < 40).count() as i32;
            assert!((black - 40 * 30).abs() < 160, "turn {turn}: {black}");
        }
    }
}
