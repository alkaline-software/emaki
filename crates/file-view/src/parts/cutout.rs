//! A picture's background taken out. What is in front is told by the system
//! (`sys::front`), and areas are kept and removed by lines drawn on them. The
//! picture made is a PNG with all its colors still in it and the background
//! only clear, so the first one is in the file, and comes back whole, even
//! after Office has saved it: Office keeps a picture's bytes as they are.
//!
//! Office itself keeps the first picture beside the other in JPEG XR
//! (`a14:backgroundRemoval`, `hdphoto`), which neither the system nor
//! anything here writes, so that is not claimed: one of Office's own is left
//! to the host as it was read.

use std::sync::Arc;

use cursors::{Cursor, Pointer as _};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::ActiveTheme as _;
use image::{GrayImage, Luma, RgbaImage};
use serde_json::{json, Value};

use super::{draw, part_id, pic, picture_part, sys, Frame, Piece};
use crate::i18n::phrase;
use crate::ribbon::{does, named, Hue, Ribbon, Set};

/// A line drawn on the picture, by parts of its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub keep: bool,
}

/// The name of the chunk of the PNG that says it is one of these, with its marks and what was clear before.
const CHUNK: &[u8; 4] = b"cuTm";
/// How large the map is that lines are followed on.
const MAP: u32 = 420;

#[derive(Clone)]
pub struct Cutout {
    /// The first picture, as it was.
    whole: Arc<RgbaImage>,
    /// How much of each pixel the system says is in front; none where it was not asked, or said nothing.
    front: Option<Arc<GrayImage>>,
    things: Option<Arc<GrayImage>>,
    marks: Vec<Mark>,
    /// What stays: 255 all of a pixel. None while nothing is taken out.
    mask: Option<Arc<GrayImage>>,
}

impl PartialEq for Cutout {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.whole, &other.whole) && self.marks == other.marks && self.mask.is_some() == other.mask.is_some()
    }
}

impl Cutout {
    /// A picture's bytes, one already cut out here with the marks it was cut by.
    pub fn new(bytes: Vec<u8>) -> Option<Cutout> {
        let mut picture = image::load_from_memory(&bytes).ok()?.into_rgba8();
        let Some((marks, clear)) = chunk(&bytes) else { return Some(Cutout { whole: Arc::new(picture), front: None, things: None, marks: Vec::new(), mask: None }) };
        // What shows now is what stayed, of what showed before.
        let mut mask = GrayImage::from_fn(picture.width(), picture.height(), |x, y| Luma([picture.get_pixel(x, y).0[3]]));
        match clear.and_then(|c| GrayImage::from_raw(picture.width(), picture.height(), c)) {
            Some(was) => picture.pixels_mut().zip(mask.pixels_mut()).zip(was.pixels()).for_each(|((p, m), a)| {
                m.0[0] = (u32::from(m.0[0]) * 255).div_ceil(u32::from(a.0[0]).max(1)).min(255) as u8;
                p.0[3] = a.0[0];
            }),
            None => picture.pixels_mut().for_each(|p| p.0[3] = 255),
        }
        let mask = Arc::new(mask);
        Some(Cutout { whole: Arc::new(picture), front: Some(mask.clone()), things: None, marks, mask: Some(mask) })
    }

    /// Its size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.whole.dimensions()
    }

    /// Whether anything is taken out of it.
    pub fn is_cut(&self) -> bool {
        self.mask.is_some()
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Whether some bytes are a picture cut out here, which can be put back whole.
    pub fn made_here(bytes: &[u8]) -> bool {
        chunk(bytes).is_some()
    }

    /// Takes out what is behind, as the system sees it. Never on the main
    /// thread: it takes up to a second. Where the system says nothing of a
    /// picture all of it stays, and lines take the rest out.
    pub fn cut(&mut self) -> Result<(), String> {
        const MOST: u32 = 2048;
        let (w, h) = self.size();
        // It looks at a smaller one as well, and what it says is drawn to the picture's size.
        let small = if w.max(h) > MOST { image::imageops::thumbnail(&*self.whole, (w as f32 * MOST as f32 / w.max(h) as f32) as u32, (h as f32 * MOST as f32 / w.max(h) as f32) as u32) } else { (*self.whole).clone() };
        let found = if sys::sees_front() { sys::front(&draw::png_of(&small).ok_or("the picture could not be read")?)? } else { None };
        if let Some(front) = found {
            let mask = if front.mask.dimensions() == (w, h) { front.mask } else { image::imageops::resize(&front.mask, w, h, image::imageops::FilterType::Triangle) };
            self.things = Some(Arc::new(front.things));
            self.front = Some(Arc::new(mask));
        } else {
            self.front = None;
        }
        self.settle();
        Ok(())
    }

    pub fn mark(&mut self, mark: Mark) {
        self.marks.push(mark);
        self.settle();
    }

    /// The last line taken back. Whether there was one.
    pub fn unmark(&mut self) -> bool {
        let was = self.marks.pop().is_some();
        if was {
            self.settle();
        }
        was
    }

    /// The first picture again.
    pub fn reset(&mut self) {
        (self.mask, self.marks) = (None, Vec::new());
    }

    /// What stays, by what the system says and then by each line in its turn.
    fn settle(&mut self) {
        let (w, h) = self.size();
        let by = (MAP as f32 / w.max(h) as f32).min(1.);
        let (sw, sh) = (((w as f32 * by) as u32).max(1), ((h as f32 * by) as u32).max(1));
        let mut mask = self.front.as_deref().cloned().unwrap_or_else(|| GrayImage::from_pixel(w, h, Luma([255])));
        if !self.marks.is_empty() {
            let small = image::imageops::thumbnail(&*self.whole, sw, sh);
            let mut now = image::imageops::resize(&mask, sw, sh, image::imageops::FilterType::Triangle);
            let was = now.clone();
            let things = self.things.as_ref().map(|t| image::imageops::resize(&**t, sw, sh, image::imageops::FilterType::Nearest));
            for mark in &self.marks {
                follow(&small, things.as_ref(), &mut now, mark);
            }
            tidied(&mut now, &was);
            // Only where a line changed it is it drawn from the small map, softened at its edge: the rest keeps the system's own edge, hair and all.
            let differs = |x: u32, y: u32| now.get_pixel(x, y).0[0].abs_diff(was.get_pixel(x, y).0[0]) > 24;
            // And two points round it, where the softening would leave a hair of what went.
            let changed = GrayImage::from_fn(sw, sh, |x, y| Luma([if (x.saturating_sub(2)..=(x + 2).min(sw - 1)).any(|x| (y.saturating_sub(2)..=(y + 2).min(sh - 1)).any(|y| differs(x, y))) { 255 } else { 0 }]));
            let soft = |m: &GrayImage| image::imageops::resize(&image::imageops::blur(m, 0.8), w, h, image::imageops::FilterType::Triangle);
            let (now, changed) = (soft(&now), soft(&changed));
            for ((m, n), c) in mask.pixels_mut().zip(now.pixels()).zip(changed.pixels()) {
                let c = u32::from(c.0[0]);
                m.0[0] = ((u32::from(n.0[0]) * c + u32::from(m.0[0]) * (255 - c)) / 255) as u8;
            }
        }
        self.mask = Some(Arc::new(mask));
    }

    /// The picture as it shows, with what is taken out clear.
    pub fn shown(&self) -> Option<RgbaImage> {
        let mut out = (*self.whole).clone();
        if let Some(mask) = &self.mask {
            out.pixels_mut().zip(mask.pixels()).for_each(|(p, m)| p.0[3] = (u32::from(p.0[3]) * u32::from(m.0[0]) / 255) as u8);
        }
        Some(out)
    }

    /// The picture with what goes under a wash of magenta, as Office shows it while it is worked on.
    fn washed(&self, most: u32) -> RgbaImage {
        let (w, h) = self.size();
        let by = (most as f32 / w.max(h) as f32).min(1.);
        let (sw, sh) = (((w as f32 * by) as u32).max(1), ((h as f32 * by) as u32).max(1));
        let mut out = image::imageops::thumbnail(&*self.whole, sw, sh);
        if let Some(mask) = &self.mask {
            let mask = image::imageops::thumbnail(&**mask, sw, sh);
            for (p, m) in out.pixels_mut().zip(mask.pixels()) {
                let gone = (255 - u32::from(m.0[0])) * 6 / 10;
                let mix = |c: u8, to: u32| ((u32::from(c) * (255 - gone) + to * gone) / 255) as u8;
                p.0 = [mix(p.0[0], 226), mix(p.0[1], 32), mix(p.0[2], 164), p.0[3].max(gone as u8)];
            }
        }
        out
    }

    /// Its bytes for a file: a PNG that holds the whole picture and the marks. One with nothing taken out is the first picture's colors, as a PNG.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let png = draw::png_of(&self.shown()?)?;
        if self.mask.is_none() {
            return Some(png);
        }
        let marks: Vec<Value> = self.marks.iter().map(|m| json!([m.from.0, m.from.1, m.to.0, m.to.1, m.keep])).collect();
        let mut body = serde_json::to_vec(&json!({ "marks": marks })).ok()?;
        body.push(0);
        // What was clear in the first one is not told by what is clear now.
        if self.whole.pixels().any(|p| p.0[3] != 255) {
            use std::io::Write as _;
            let clear: Vec<u8> = self.whole.pixels().map(|p| p.0[3]).collect();
            let mut deflated = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            deflated.write_all(&clear).ok()?;
            body.extend(deflated.finish().ok()?);
        }
        // Before the pixels, after the head, which is 8 + 25 bytes long in every PNG.
        const HEAD: usize = 33;
        let mut out = png[..HEAD].to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(CHUNK);
        out.extend(&body);
        let sum = crc(&out[from..]);
        out.extend(sum.to_be_bytes());
        out.extend(&png[HEAD..]);
        Some(out)
    }

    /// The picture as it is put in a document.
    pub fn piece(&self, frame: &Frame) -> Option<Piece> {
        let bytes = Arc::new(self.bytes()?);
        Some(Piece { xml: pic(frame, &format!("<a:blip r:embed=\"{}\"/>", part_id(1)), ""), parts: vec![picture_part(1, "png", bytes.clone())], picture: bytes, size: frame.size, fallback: None })
    }
}

/// The marks and what was clear, from the PNG's own chunk.
fn chunk(png: &[u8]) -> Option<(Vec<Mark>, Option<Vec<u8>>)> {
    let mut at = 8;
    if png.get(..8)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    loop {
        let long = u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as usize;
        let name = png.get(at + 4..at + 8)?;
        if name == b"IDAT" || name == b"IEND" {
            return None;
        }
        if name == CHUNK {
            let body = png.get(at + 8..at + 8 + long)?;
            let end = body.iter().position(|b| *b == 0)?;
            let told: Value = serde_json::from_slice(&body[..end]).ok()?;
            let part = |v: &Value, k: usize| v.get(k).and_then(Value::as_f64).unwrap_or(0.) as f32;
            let marks = told.get("marks")?.as_array()?.iter().map(|m| Mark { from: (part(m, 0), part(m, 1)), to: (part(m, 2), part(m, 3)), keep: m.get(4).and_then(Value::as_bool).unwrap_or(true) }).collect();
            let clear = (body.len() > end + 1).then(|| {
                use std::io::Read as _;
                let mut out = Vec::new();
                flate2::read::ZlibDecoder::new(&body[end + 1..]).read_to_end(&mut out).ok().map(|_| out)
            });
            return Some((marks, clear.flatten()));
        }
        at += 12 + long;
    }
}

/// The sum a PNG's chunk ends with.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }))
}

/// Specks a line left behind in what it changed go with the rest of it.
fn tidied(now: &mut GrayImage, was: &GrayImage) {
    let (w, h) = now.dimensions();
    let most = (w * h) as usize / 200;
    let mut seen = vec![false; (w * h) as usize];
    for from in 0..(w * h) {
        if seen[from as usize] {
            continue;
        }
        let side = |v: u8| v >= 128;
        let own = side(now.get_pixel(from % w, from / w).0[0]);
        let (mut patch, mut at, mut beside) = (vec![from], 0, false);
        seen[from as usize] = true;
        while at < patch.len() {
            let (x, y) = ((patch[at] % w) as i32, (patch[at] / w) as i32);
            at += 1;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, y) = (x + dx, y + dy);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let (x, y) = (x as u32, y as u32);
                let there = now.get_pixel(x, y).0[0];
                if side(there) == own {
                    let k = (y * w + x) as usize;
                    if !std::mem::replace(&mut seen[k], true) {
                        patch.push(k as u32);
                    }
                } else {
                    // Next to what a line changed, and to nothing the system's own eye parted from it.
                    beside |= side(was.get_pixel(x, y).0[0]) == own;
                }
            }
        }
        if beside && patch.len() < most {
            patch.iter().for_each(|k| now.put_pixel(k % w, k / w, Luma([if own { 0 } else { 255 }])));
        }
    }
}

/// Keeps or takes out what a line goes over, and what is of one piece with
/// it: a thing the system told apart whole, else as far as the colors go on
/// as they are under the line.
fn follow(picture: &RgbaImage, things: Option<&GrayImage>, now: &mut GrayImage, mark: &Mark) {
    let (w, h) = picture.dimensions();
    let to = if mark.keep { 255 } else { 0 };
    let done = |v: u8| v == to;
    let spot = |(x, y): (f32, f32)| ((x * w as f32).clamp(0., w as f32 - 1.), (y * h as f32).clamp(0., h as f32 - 1.));
    let (a, z) = (spot(mark.from), spot(mark.to));
    let steps = (a.0 - z.0).abs().max((a.1 - z.1).abs()).ceil().max(1.) as usize;
    let mut line: Vec<(u32, u32)> = (0..=steps).map(|k| k as f32 / steps as f32).map(|t| ((a.0 + (z.0 - a.0) * t) as u32, (a.1 + (z.1 - a.1) * t) as u32)).collect();
    line.dedup();
    // A thing the line is mostly on, that is not as it is wanted, goes as a whole.
    if let Some(things) = things {
        let mut count = [0usize; 256];
        line.iter().for_each(|p| count[usize::from(things.get_pixel(p.0, p.1).0[0])] += 1);
        let (most, n) = count.iter().enumerate().skip(1).max_by_key(|c| *c.1).map_or((0, 0), |c| (c.0, *c.1));
        let of: Vec<(u32, u32)> = if n * 2 > line.len() { things.enumerate_pixels().filter(|(.., p)| usize::from(p.0[0]) == most).map(|(x, y, _)| (x, y)).collect() } else { Vec::new() };
        let others = of.iter().filter(|p| !done(now.get_pixel(p.0, p.1).0[0])).count();
        let several = things.pixels().any(|p| p.0[0] != 0 && usize::from(p.0[0]) != most);
        // The only thing there is taken out by its colors, a part of it at a time.
        if !of.is_empty() && if mark.keep { others * 2 > of.len() } else { several } {
            for p in &of {
                now.put_pixel(p.0, p.1, Luma([to]));
                if mark.keep {
                    continue;
                }
                // Its soft edge goes with it, which is of no thing.
                for (x, y) in (-3i32..=3).flat_map(|dx| (-3i32..=3).map(move |dy| (p.0 as i32 + dx, p.1 as i32 + dy))) {
                    if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && things.get_pixel(x as u32, y as u32).0[0] == 0 {
                        now.put_pixel(x as u32, y as u32, Luma([to]));
                    }
                }
            }
            return;
        }
    }
    let color = |(x, y): (u32, u32)| {
        let p = picture.get_pixel(x, y).0;
        [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
    };
    // How far apart two colors are to the eye, near enough.
    let apart = |a: [f32; 3], b: [f32; 3]| {
        let r = (a[0] + b[0]) / 2.;
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        ((2. + r / 256.) * d[0] * d[0] + 4. * d[1] * d[1] + (2. + (255. - r) / 256.) * d[2] * d[2]).sqrt()
    };
    const NEXT: f32 = 26.;
    const ALL: f32 = 96.;
    // As it was before the line, whose own width is done already.
    let was = now.clone();
    let mut seen = vec![false; (w * h) as usize];
    let mut queue = std::collections::VecDeque::new();
    for p in &line {
        // The line itself, as thick as a finger's.
        for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
            let (x, y) = (p.0 as i32 + dx, p.1 as i32 + dy);
            if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                now.put_pixel(x as u32, y as u32, Luma([to]));
            }
        }
        let at = (p.1 * w + p.0) as usize;
        if !seen[at] {
            seen[at] = true;
            queue.push_back((*p, color(*p)));
        }
    }
    while let Some((p, from)) = queue.pop_front() {
        let here = color(p);
        for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (p.0 as i32 + dx, p.1 as i32 + dy);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                continue;
            }
            let q = (x as u32, y as u32);
            let at = (q.1 * w + q.0) as usize;
            let own = color(q);
            if seen[at] || done(was.get_pixel(q.0, q.1).0[0]) || apart(own, here) > NEXT || apart(own, from) > ALL {
                continue;
            }
            seen[at] = true;
            now.put_pixel(q.0, q.1, Luma([to]));
            queue.push_back((q, from));
        }
    }
    if !mark.keep {
        // The soft edge of what went is of another color, and goes with it.
        for k in (0..w * h).filter(|k| seen[*k as usize]) {
            for (x, y) in (-3i32..=3).flat_map(|dx| (-3i32..=3).map(move |dy| ((k % w) as i32 + dx, (k / w) as i32 + dy))) {
                if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && !(done(was.get_pixel(x as u32, y as u32).0[0]) || was.get_pixel(x as u32, y as u32).0[0] == 255) {
                    now.put_pixel(x as u32, y as u32, Luma([to]));
                }
            }
        }
    }
}

pub enum CutoutEvent {
    Changed,
    /// Kept: the picture as it is now, to be put in the place of the one there.
    Done(Cutout),
    /// Something to say of it.
    Said(SharedString),
}

/// The picture worked on where it stands: the host draws it in the
/// picture's own box, as large as that is.
pub struct CutoutView {
    now: Option<Cutout>,
    was: Option<Cutout>,
    out: bool,
    keep: bool,
    busy: bool,
    drag: Option<((f32, f32), (f32, f32))>,
    shown: Option<Arc<RenderImage>>,
    stood: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
}

impl EventEmitter<CutoutEvent> for CutoutView {}

impl CutoutView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        CutoutView { now: None, was: None, out: false, keep: true, busy: false, drag: None, shown: None, stood: Default::default(), focus: cx.focus_handle() }
    }

    pub fn is_out(&self) -> bool {
        self.out
    }

    /// Which line is drawn next: one that keeps, or one that takes out.
    pub fn keeps(&self) -> bool {
        self.keep
    }

    /// Whether there is a line to take back.
    pub fn has_marks(&self) -> bool {
        self.now.as_ref().is_some_and(|c| !c.marks().is_empty())
    }

    /// Begins with a picture: its background is taken out at once, off the main thread.
    pub fn open(&mut self, cutout: Cutout, cx: &mut Context<Self>) {
        (self.was, self.out, self.busy, self.drag) = (Some(cutout.clone()), true, true, None);
        self.set(cutout.clone(), cx);
        let work = cx.background_executor().spawn(async move {
            let mut c = cutout;
            let done = if c.is_cut() { Ok(()) } else { c.cut() };
            (c, done)
        });
        cx.spawn(async move |this, cx| {
            let (c, done) = work.await;
            let _ = this.update(cx, |this, cx| {
                if !std::mem::take(&mut this.busy) || !this.out {
                    return;
                }
                match done {
                    Ok(()) => this.set(c, cx),
                    Err(e) => cx.emit(CutoutEvent::Said(e.into())),
                }
                cx.emit(CutoutEvent::Changed);
                cx.notify();
            });
        })
        .detach();
    }

    fn set(&mut self, c: Cutout, cx: &mut Context<Self>) {
        const SHOWN: u32 = 1400;
        let made = draw::shown(c.washed(SHOWN));
        if let Some(was) = std::mem::replace(&mut self.shown, made) {
            cx.defer(move |cx| cx.drop_image(was, None));
        }
        self.now = Some(c);
        cx.notify();
    }

    /// One of the commands of its page (`owns`).
    pub fn run(&mut self, cmd: &str, _: &Value, cx: &mut Context<Self>) -> bool {
        if !self.out {
            return false;
        }
        match cmd {
            "cutout.keep" => self.keep = true,
            "cutout.remove" => self.keep = false,
            "cutout.undo" => {
                let Some(mut c) = self.now.clone() else { return false };
                if !c.unmark() {
                    return false;
                }
                self.set(c, cx);
            }
            "cutout.discard" => {
                self.out = false;
                let was = self.was.take();
                self.now = None;
                if let Some(was) = was {
                    cx.emit(CutoutEvent::Done(was));
                }
            }
            "cutout.done" => {
                self.out = false;
                self.was = None;
                if let Some(now) = self.now.take() {
                    cx.emit(CutoutEvent::Done(now));
                }
            }
            _ => return false,
        }
        cx.emit(CutoutEvent::Changed);
        cx.notify();
        true
    }

    /// For a script: `mark=0.1,0.2,0.4,0.2`, with `keep` or `remove` before it.
    pub fn step(&mut self, what: &str, with: &str, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if what == "mark" {
            let of: Vec<f32> = with.split(',').filter_map(|v| v.parse().ok()).collect();
            if let [x0, y0, x1, y1] = of[..] {
                self.drawn((x0, y0), (x1, y1), cx);
            }
            return true;
        }
        self.run(&format!("cutout.{what}"), &Value::Null, cx)
    }

    fn drawn(&mut self, from: (f32, f32), to: (f32, f32), cx: &mut Context<Self>) {
        let Some(mut c) = self.now.clone() else { return };
        c.mark(Mark { from, to, keep: self.keep });
        self.set(c, cx);
        cx.emit(CutoutEvent::Changed);
    }

    fn part(&self, at: Point<Pixels>) -> (f32, f32) {
        let b = self.stood.get();
        let of = |v: Pixels, from: Pixels, long: Pixels| (f32::from(v - from) / f32::from(long).max(1.)).clamp(0., 1.);
        (of(at.x, b.origin.x, b.size.width), of(at.y, b.origin.y, b.size.height))
    }
}

impl Render for CutoutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(now) = self.now.as_ref().filter(|_| self.out) else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let lines: Vec<(Mark, bool)> = now.marks.iter().map(|m| (*m, false)).chain(self.drag.map(|(from, to)| (Mark { from, to, keep: self.keep }, true))).collect();
        let stood = self.stood.clone();
        let held = self.drag.is_some().then(|| cx.entity());
        let over = canvas(
            move |bounds, _, _| stood.set(bounds),
            move |bounds, _, window, _| {
                if let Some(entity) = held {
                    // The line goes on outside the picture, and ends where the button is let go.
                    let on = entity.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            on.update(cx, |this, cx| {
                                let to = this.part(e.position);
                                if let Some(drag) = this.drag.as_mut() {
                                    drag.1 = to;
                                    cx.notify();
                                }
                            });
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            entity.update(cx, |this, cx| {
                                if let Some((from, _)) = this.drag.take() {
                                    let to = this.part(e.position);
                                    this.drawn(from, to, cx);
                                }
                            });
                        }
                    });
                }
                let at = |(x, y): (f32, f32)| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                for (m, _) in &lines {
                    let ink: Hsla = if m.keep { rgb(0x1E9E4A) } else { rgb(0xD23B3B) }.into();
                    for (wide, ink) in [(5., gpui::white()), (2.5, ink)] {
                        let mut line = PathBuilder::stroke(px(wide));
                        line.move_to(at(m.from));
                        line.line_to(at(m.to));
                        if let Ok(line) = line.build() {
                            window.paint_path(line, ink);
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        div()
            .id("part-cutout")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .pointer(Cursor::Draw)
            .border_1()
            .border_color(theme.primary)
            .children(self.shown.clone().map(|p| img(ImageSource::Render(p)).size_full()))
            .child(over)
            .when(self.busy, |d| d.opacity(0.75))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if !this.busy {
                        let at = this.part(e.position);
                        this.drag = Some((at, at));
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }
}

/// A view with pictures whose background can be taken out.
pub trait Cuts: Ribbon {
    fn cutout(&self) -> &Entity<CutoutView>;
}

/// Whether a command is this one's: the host's `Ribbon::command` gives it to
/// `CutoutView::run`, but for `cutout.open` and `cutout.reset`, which are
/// done to the picture the host has.
pub fn owns(cmd: &str) -> bool {
    cmd.starts_with("cutout.")
}

/// The tool that begins it, to stand with a picture's own, and beside it the
/// one that brings the first picture back, live for one cut out here.
pub fn tools<V: Cuts>(cut: bool) -> Vec<crate::ribbon::Tool<V>> {
    vec![does("part-cut", "icons/background.svg", phrase("Remove Background"), "cutout.open", json!({})), does("part-cut-back", "icons/refresh.svg", phrase("Reset Picture"), "cutout.reset", json!({})).live(cut)]
}

/// The page of tools while it is worked on (`CutoutView::is_out`), Office's Background Removal. `keeps` is `CutoutView::keeps`, and `marks` whether there is a line to take back.
pub fn page<V: Cuts>(keeps: bool, marks: bool) -> Vec<Set<V>> {
    vec![
        named(
            Hue::Put,
            vec![
                does("part-cut-keep", "icons/circle-plus.svg", phrase("Mark Areas to Keep"), "cutout.keep", json!({})).lit(keeps),
                does("part-cut-remove", "icons/circle-minus.svg", phrase("Mark Areas to Remove"), "cutout.remove", json!({})).lit(!keeps),
                does("part-cut-undo", "icons/arrow-back-up.svg", phrase("Delete Mark"), "cutout.undo", json!({})).live(marks),
            ],
        ),
        named(Hue::Plain, vec![does("part-cut-discard", "icons/close.svg", phrase("Discard All Changes"), "cutout.discard", json!({})), does("part-cut-done", "icons/check.svg", phrase("Keep Changes"), "cutout.done", json!({}))]),
    ]
}

#[cfg(test)]
mod tests {
    use super::{draw, Cutout, Mark, RgbaImage};
    #[cfg(target_os = "macos")]
    use super::sys;

    /// A red disc on blue, and a green box beside it.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(240, 160, |x, y| {
            let (dx, dy) = (x as f32 - 80., y as f32 - 80.);
            image::Rgba(if dx.hypot(dy) < 40. { [200, 40, 40, 255] } else if (150..200).contains(&x) && (50..110).contains(&y) { [40, 170, 60, 255] } else { [60, 90, 200, 255] })
        })
    }

    fn of(p: &RgbaImage) -> Cutout {
        Cutout::new(draw::png_of(p).unwrap()).unwrap()
    }

    #[test]
    fn lines_keep_and_take_out_what_they_go_over() {
        let mut c = of(&picture());
        assert!(!c.is_cut());
        // With nothing told by the system all of it stays till a line takes some out.
        c.mark(Mark { from: (0.05, 0.05), to: (0.9, 0.08), keep: false });
        let shown = c.shown().unwrap();
        assert_eq!(shown.get_pixel(5, 150).0[3], 0, "the ground goes as a whole");
        assert_eq!((shown.get_pixel(80, 80).0[3], shown.get_pixel(175, 80).0[3]), (255, 255));
        c.mark(Mark { from: (0.68, 0.5), to: (0.78, 0.5), keep: false });
        assert_eq!(c.shown().unwrap().get_pixel(175, 80).0[3], 0);
        c.mark(Mark { from: (0.7, 0.5), to: (0.72, 0.5), keep: true });
        assert_eq!(c.shown().unwrap().get_pixel(185, 90).0[3], 255);
        assert!(c.unmark() && c.unmark() && c.unmark() && !c.unmark());
    }

    /// One thing told apart is taken out a color at a time, and one of two goes whole, with its soft edge.
    #[test]
    fn a_line_takes_out_a_part_of_the_only_thing_and_the_whole_of_one_of_two() {
        use super::{follow, GrayImage, Luma};
        let p = picture();
        let thing = |x: u32, y: u32, second: u8| if (x as f32 - 80.).hypot(y as f32 - 80.) < 40. { 1 } else if (150..200).contains(&x) && (50..110).contains(&y) { second } else { 0 };
        let mark = Mark { from: (0.68, 0.5), to: (0.78, 0.5), keep: false };
        for second in [1, 2] {
            let things = GrayImage::from_fn(240, 160, |x, y| Luma([thing(x, y, second)]));
            // Kept so far: the things, and a pixel round them half clear.
            let mut now = GrayImage::from_fn(240, 160, |x, y| Luma([if thing(x, y, 1) > 0 { 255 } else if (149..201).contains(&x) && (49..111).contains(&y) { 120 } else { 0 }]));
            follow(&p, Some(&things), &mut now, &mark);
            assert_eq!((now.get_pixel(175, 80).0[0], now.get_pixel(80, 80).0[0]), (0, 255));
            assert_eq!(now.get_pixel(149, 80).0[0], 0);
        }
    }

    #[test]
    fn the_first_picture_is_in_the_one_made_and_comes_back() {
        let mut first = picture();
        // One that was clear in a corner before.
        first.put_pixel(0, 0, image::Rgba([9, 8, 7, 40]));
        let mut c = of(&first);
        c.mark(Mark { from: (0.05, 0.05), to: (0.9, 0.08), keep: false });
        let bytes = c.bytes().unwrap();
        assert!(Cutout::made_here(&bytes));
        assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgba8().get_pixel(5, 150).0[3], 0);
        let mut again = Cutout::new(bytes).unwrap();
        assert!(again.is_cut());
        assert_eq!(again.marks(), c.marks());
        assert!(again.shown() == c.shown());
        again.reset();
        assert!(again.shown() == Some(first));
        assert!(!Cutout::made_here(&again.bytes().unwrap()));
    }

    /// What the Mac sees in a photo of the samples: something stays and something goes.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_tells_what_is_in_front() {
        if !sys::sees_front() {
            return;
        }
        let mut c = of(&picture());
        c.cut().unwrap();
        assert!(c.is_cut());
    }
}
