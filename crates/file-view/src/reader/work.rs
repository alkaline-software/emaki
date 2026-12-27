//! The workers that draw pages and read their words: a few threads of their
//! own, one list of what is wanted, replaced whole each time a view moves.
//! What is no longer wanted is taken off the list, and a drawing under way
//! that nobody waits for is stopped. A worker keeps the file it is on and
//! what it has read of its faces and pictures until it is given another
//! file, or nothing for a while.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui::RenderImage;
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::kurbo::Affine;
use hayro::{vello_cpu, RenderCache, RenderSettings};

use super::file::{Doc, Link};
use super::layout::turned;
use super::tiles::{Look, Made, Part, Task, TILE};
use super::words;

/// How long a worker with nothing to do keeps the file it was on.
const IDLE: Duration = Duration::from_secs(8);
/// How many pages' drawings a worker keeps what it read for.
const DRAWINGS: usize = 400;

/// What came of a task.
pub(crate) enum Done {
    /// The parts drawn, and how long the page took.
    Drawn(Look, Vec<(Part, Made)>, Duration),
    /// The page's words are kept in the file; its links.
    Read(u64, usize, Vec<Link>),
}

pub(crate) type Tell = futures::channel::mpsc::UnboundedSender<Done>;

struct Job {
    of: u64,
    doc: Arc<Doc>,
    task: Task,
    tell: Tell,
}

struct Busy {
    of: u64,
    task: Task,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    list: VecDeque<Job>,
    busy: Vec<Busy>,
}

struct Pool {
    state: Mutex<State>,
    wake: Condvar,
}

static POOL: LazyLock<Pool> = LazyLock::new(|| {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).clamp(2, 4);
    for ix in 0..n {
        let _ = std::thread::Builder::new().name(format!("pages-{ix}")).stack_size(8 << 20).spawn(|| loop {
            let job = POOL.next(None);
            if let Some(job) = job {
                serve(job);
            }
        });
    }
    Pool { state: Default::default(), wake: Condvar::new() }
});

/// All that a reader (`of`) wants, first what it wants first, in place of
/// what it wanted before.
pub(crate) fn want(of: u64, doc: &Arc<Doc>, tasks: Vec<Task>, tell: &Tell) {
    let mut state = POOL.state();
    state.list.retain(|job| job.of != of);
    for busy in state.busy.iter().filter(|b| b.of == of && !matches!(b.task, Task::Words(..))) {
        if !tasks.contains(&busy.task) {
            busy.stop.store(true, Ordering::Relaxed);
        }
    }
    for task in tasks {
        if !state.busy.iter().any(|b| b.of == of && b.task == task && !b.stop.load(Ordering::Relaxed)) {
            state.list.push_back(Job { of, doc: doc.clone(), task, tell: tell.clone() });
        }
    }
    drop(state);
    POOL.wake.notify_all();
}

/// A reader that wants nothing more.
pub(crate) fn forget(of: u64) {
    let mut state = POOL.state();
    state.list.retain(|job| job.of != of);
    for busy in state.busy.iter().filter(|b| b.of == of) {
        busy.stop.store(true, Ordering::Relaxed);
    }
}

impl Pool {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The next job. With a file in hand, none once the next is another
    /// file's or there has been none for a while.
    fn next(&self, hand: Option<u64>) -> Option<(Job, Arc<AtomicBool>)> {
        let mut state = self.state();
        let since = Instant::now();
        loop {
            if let Some(job) = state.list.front() {
                if hand.is_some_and(|id| id != job.doc.id) {
                    return None;
                }
                let job = state.list.pop_front()?;
                let stop = Arc::new(AtomicBool::new(false));
                state.busy.push(Busy { of: job.of, task: job.task, stop: stop.clone() });
                return Some((job, stop));
            }
            state = match hand {
                None => self.wake.wait(state).unwrap_or_else(|e| e.into_inner()),
                Some(_) => {
                    let left = IDLE.checked_sub(since.elapsed())?;
                    self.wake.wait_timeout(state, left).unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
    }

    fn finish(&self, stop: &Arc<AtomicBool>) {
        self.state().busy.retain(|b| !Arc::ptr_eq(&b.stop, stop));
    }
}

/// One job, and the ones after it of the same file, with one cache.
fn serve(first: (Job, Arc<AtomicBool>)) {
    let doc = first.0.doc.clone();
    let cache = RenderCache::new();
    let mut next = Some(first);
    let mut drawn = 0;
    while let Some((job, stop)) = next {
        let done = match job.task {
            Task::Words(_, page) => {
                let page = page as usize;
                if doc.words_now(page).is_none() {
                    doc.keep_words(page, Arc::new(words::read(&doc, page, cache.interpreter())));
                }
                Some(Done::Read(doc.id, page, doc.links(page)))
            }
            Task::Whole(look) => draw(&doc, &cache, look, None, &stop),
            Task::Block(look, c, r, n) => draw(&doc, &cache, look, Some((c, r, n)), &stop),
        };
        POOL.finish(&stop);
        if let Some(done) = done {
            let _ = job.tell.unbounded_send(done);
        }
        drawn += 1;
        next = if drawn < DRAWINGS { POOL.next(Some(doc.id)) } else { None };
    }
}

/// What turns a page `size` large by quarters, back into the room it then
/// takes.
pub(crate) fn turn_of(turn: u8, size: (f32, f32)) -> Affine {
    let (w, h) = (size.0 as f64, size.1 as f64);
    Affine::new(match turn % 4 {
        0 => [1., 0., 0., 1., 0., 0.],
        1 => [0., 1., -1., 0., h, 0.],
        2 => [-1., 0., 0., -1., w, h],
        _ => [0., -1., 1., 0., 0., w],
    })
}

/// What a page has in a box of it, on nothing: a mark alone, in the hand. The
/// box is of the turned page, in its units, and the page a file's of its own
/// with that mark on it (`file_core::pdf_marks::How::only`).
pub(crate) fn picture(doc: &Doc, page: usize, turn: u8, at: [f32; 4], pixels: f32, night: bool) -> Option<Arc<RenderImage>> {
    let read = || {
        let own = doc.pdf.pages().get(page)?;
        let pixels = pixels.min(3000. / (at[2] - at[0]).max(at[3] - at[1]).max(1.));
        let (w, h) = (((at[2] - at[0]) * pixels).ceil().max(1.) as u32, ((at[3] - at[1]) * pixels).ceil().max(1.) as u32);
        let mut ctx = vello_cpu::RenderContext::new(w as u16, h as u16);
        let place = Affine::scale(pixels as f64) * Affine::translate((-at[0] as f64, -at[1] as f64)) * turn_of(turn, doc.sizes[page]) * own.initial_transform(true).to_kurbo();
        hayro::render_into_until(own, &RenderCache::new(), &super::faces::settings(), &RenderSettings { night, ..Default::default() }, &mut ctx, place, None);
        ctx.flush();
        let mut out = vello_cpu::Pixmap::new(w as u16, h as u16);
        ctx.render(&mut out, &mut vello_cpu::Resources::default());
        // The window takes colors as they are, with how clear each is apart.
        let mut plain: Vec<u8> = out.data_as_u8_slice().chunks_exact(4).flat_map(|p| if p[3] == 0 { [0; 4] } else { [0, 1, 2, 3].map(|n| if n == 3 { p[3] } else { (p[n] as u32 * 255 / p[3] as u32).min(255) as u8 }) }).collect();
        crate::widgets::blue_first(&mut plain);
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, plain)?)])))
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten()
}

/// A page whole, or a block of its squares, cut up. None where it was
/// stopped. A page the engine panics on is drawn as bare paper, once.
fn draw<'a>(doc: &'a Doc, cache: &RenderCache<'a>, look: Look, block: Option<(u16, u16, u16)>, stop: &Arc<AtomicBool>) -> Option<Done> {
    let began = Instant::now();
    let ix = doc.place_of(look.page)?;
    let size = doc.sizes[ix];
    let scale = look.pixels();
    let (w, h) = turned(size, look.turn);
    let (all_w, all_h) = (((w * scale).ceil() as u32).max(1), ((h * scale).ceil() as u32).max(1));
    let (x, y, pw, ph) = match block {
        None => (0, 0, all_w.min(4096), all_h.min(4096)),
        Some((c, r, n)) => {
            let (x, y) = (c as u32 * TILE, r as u32 * TILE);
            (x, y, (n as u32 * TILE).min(all_w.checked_sub(x)?), (n as u32 * TILE).min(all_h.checked_sub(y)?))
        }
    };
    let paper = if look.night { hayro::NIGHT_PAPER } else { [255; 4] };
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let page = doc.pdf.pages().get(ix)?;
        let mut ctx = vello_cpu::RenderContext::new(pw as u16, ph as u16);
        let place = Affine::translate((-(x as f64), -(y as f64))) * Affine::scale(scale as f64) * turn_of(look.turn, size) * page.initial_transform(true).to_kurbo();
        hayro::render_into_until(page, cache, &super::faces::settings(), &RenderSettings { night: look.night, ..Default::default() }, &mut ctx, place, Some(stop.clone()));
        ctx.flush();
        let mut out = vello_cpu::Pixmap::new(pw as u16, ph as u16);
        let [r, g, b, a] = paper;
        let clear = vello_cpu::RasterizerSettings { target_init: vello_cpu::TargetInit::Clear(vello_cpu::color::AlphaColor::from_rgba8(r, g, b, a)), ..Default::default() };
        ctx.render_with(&mut out, &mut vello_cpu::Resources::default(), clear);
        Some(out)
    }));
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let drawn = match drawn {
        Ok(Some(drawn)) => drawn,
        _ => {
            let parts = match block {
                None => vec![(Part::Whole, Made::Flat(paper))],
                Some((c, r, n)) => (0..n).flat_map(|dr| (0..n).map(move |dc| (Part::Tile(c + dc, r + dr), Made::Flat(paper)))).collect(),
            };
            return Some(Done::Drawn(look, parts, began.elapsed()));
        }
    };
    let pixels = drawn.data_as_u8_slice();
    let parts = match block {
        None => vec![(Part::Whole, cut(pixels, pw, (0, 0, pw, ph))?)],
        Some((c, r, _)) => {
            let mut parts = Vec::new();
            for dr in 0..ph.div_ceil(TILE) {
                for dc in 0..pw.div_ceil(TILE) {
                    let (x, y) = (dc * TILE, dr * TILE);
                    parts.push((Part::Tile(c + dc as u16, r + dr as u16), cut(pixels, pw, (x, y, TILE.min(pw - x), TILE.min(ph - y)))?));
                }
            }
            parts
        }
    };
    Some(Done::Drawn(look, parts, began.elapsed()))
}

/// A piece of what was drawn, as the window takes it, which is blue first;
/// a color where it is all one.
fn cut(pixels: &[u8], across: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Option<Made> {
    let row = |n: u32| {
        let from = ((y + n) * across + x) as usize * 4;
        &pixels[from..from + w as usize * 4]
    };
    let first = [row(0)[0], row(0)[1], row(0)[2], row(0)[3]];
    let flat = (0..h).all(|n| row(n).chunks_exact(4).all(|px| px == first));
    if flat {
        return Some(Made::Flat(first));
    }
    let mut out = Vec::with_capacity((w * h) as usize * 4);
    for n in 0..h {
        out.extend_from_slice(row(n));
    }
    crate::widgets::blue_first(&mut out);
    let bytes = out.len();
    Some(Made::Image(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, out)?)])), bytes))
}

#[cfg(test)]
mod tests {
    use super::super::file::{self, Goes};
    use super::*;
    use hayro::hayro_interpret::InterpreterCache;

    /// Two pages made by hand: a black box, a yellow one with words on it, a
    /// picture of one blue pixel, two links; then a page with nothing on it.
    /// With an outline whose second heading is folded and under the first.
    fn made() -> Doc {
        let ink = "0 g 20 20 60 60 re f 1 1 0 rg 100 20 80 40 re f 0 g BT /F 30 Tf 104 28 Td (WWW) Tj ET q 60 0 0 60 20 120 cm /I Do Q";
        let parts = [
            "<</Type/Catalog/Pages 2 0 R/Outlines 8 0 R/Names<</Dests<</Names[(there)[4 0 R/XYZ 0 150 null]]>>>>>>".to_string(),
            "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 200 200]>>".into(),
            "<</Type/Page/Parent 2 0 R/Contents 5 0 R/Resources<</Font<</F 6 0 R>>/XObject<</I 7 0 R>>>>/Annots[<</Type/Annot/Subtype/Link/Rect[10 150 40 160]/Dest(there)>><</Type/Annot/Subtype/Link/Rect[50 150 90 160]/A<</S/URI/URI(https://example.com/)>>>><</Type/Annot/Subtype/Link/Rect[0 0 9 9]/A<</S/URI/URI(file:///etc/passwd)>>>>]>>".into(),
            "<</Type/Page/Parent 2 0 R/Rotate 90>>".into(),
            format!("<</Length {}>>stream\n{ink}\nendstream", ink.len()),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
            "<</Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceRGB/Filter/ASCIIHexDecode/Length 7>>stream\n2040C0>\nendstream".into(),
            "<</First 9 0 R/Last 9 0 R/Count 1>>".into(),
            "<</Title(One)/Parent 8 0 R/Dest[3 0 R/Fit]/First 10 0 R/Last 10 0 R/Count -1>>".into(),
            "<</Title<FEFF4E16754C>/Parent 9 0 R/A<</S/GoTo/D(there)>>>>".into(),
        ];
        file_of(&parts)
    }

    /// A file of these objects, the first its catalog.
    fn file_of(parts: &[String]) -> Doc {
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut at = Vec::new();
        for (ix, part) in parts.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{part}\nendobj\n", ix + 1).bytes());
        }
        let start = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
        out.extend(at.iter().flat_map(|a| format!("{a:010} 00000 n \n").into_bytes()));
        out.extend(format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF", at.len() + 1).bytes());
        let path = std::env::temp_dir().join(format!("file-view-made-{}-{:?}.pdf", std::process::id(), std::thread::current().id()));
        std::fs::write(&path, out).unwrap();
        let doc = file::open(&path, "").unwrap_or_else(|_| panic!("it opens"));
        let _ = std::fs::remove_file(path);
        doc
    }

    /// The pixel at a point of the first page, drawn one pixel a unit.
    fn pixel(doc: &Doc, night: bool, x: u32, y: u32) -> [u8; 4] {
        let look = Look { doc: doc.id, page: 0, turn: 0, night, scale: 256 };
        let Some(Done::Drawn(_, parts, _)) = draw(doc, &RenderCache::new(), look, None, &Default::default()) else { panic!("it is drawn") };
        let Made::Image(image, _) = &parts[0].1 else { panic!("with something on it") };
        let at = ((y * 200 + x) * 4) as usize;
        let px = &image.as_bytes(0).unwrap()[at..at + 4];
        [px[2], px[1], px[0], px[3]]
    }

    #[test]
    fn a_dark_page_turns_its_ink_and_keeps_its_pictures() {
        let doc = made();
        assert_eq!(pixel(&doc, false, 5, 5), [255; 4]);
        assert_eq!(pixel(&doc, true, 5, 5), hayro::NIGHT_PAPER);
        // A black box is light, and a picture as it was.
        assert_eq!(pixel(&doc, false, 50, 150), [0, 0, 0, 255]);
        assert!(pixel(&doc, true, 50, 150)[..3].iter().all(|v| *v > 200));
        assert_eq!(pixel(&doc, true, 50, 50), [0x20, 0x40, 0xC0, 255]);
        // A yellow box is still yellow, and the words on it still dark.
        let [r, g, b, _] = pixel(&doc, true, 178, 145);
        assert!(r > 150 && g > 150 && b < 110, "{r} {g} {b}");
        let darkest = (104..175).flat_map(|x| (150..172).map(move |y| (x, y))).map(|(x, y)| pixel(&doc, true, x, y)[1]).min().unwrap();
        assert!(darkest < 60, "{darkest}");
    }

    #[test]
    fn a_page_cut_up_is_the_page() {
        let doc = made();
        let cache = RenderCache::new();
        // 800 pixels a side: two squares across and two down.
        for turn in 0..4 {
            let look = Look { doc: doc.id, page: 0, turn, night: false, scale: 1024 };
            let image = |made: &Made| if let Made::Image(i, _) = made { i.as_bytes(0).unwrap().to_vec() } else { Vec::new() };
            let Some(Done::Drawn(_, whole, _)) = draw(&doc, &cache, look, None, &Default::default()) else { panic!() };
            let whole = image(&whole[0].1);
            let Some(Done::Drawn(_, parts, _)) = draw(&doc, &cache, look, Some((0, 0, 2)), &Default::default()) else { panic!() };
            assert_eq!(parts.len(), 4);
            for (part, made) in &parts {
                let Part::Tile(c, r) = part else { panic!() };
                let w = if *c == 0 { 512 } else { 288 };
                let Some(Done::Drawn(_, alone, _)) = draw(&doc, &cache, look, Some((*c, *r, 1)), &Default::default()) else { panic!() };
                let (cut, alone) = (image(made), image(&alone[0].1));
                let off = cut.iter().zip(&alone).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(cut.len() == alone.len() && off <= Some(3), "turn {turn}, {part:?}: {off:?}");
                for (n, row) in cut.chunks_exact(w * 4).enumerate().step_by(37) {
                    let from = ((*r as usize * 512 + n) * 800 + *c as usize * 512) * 4;
                    assert!(row.iter().zip(&whole[from..from + w * 4]).all(|(a, b)| a.abs_diff(*b) <= 3), "turn {turn}, {part:?}, row {n}");
                }
            }
        }
    }

    #[test]
    fn a_drawing_nobody_wants_is_stopped() {
        let doc = made();
        let look = Look { doc: doc.id, page: 0, turn: 0, night: false, scale: 256 };
        assert!(draw(&doc, &RenderCache::new(), look, None, &Arc::new(AtomicBool::new(true))).is_none());
    }

    /// What stands on a page leaves the page's own words to be read, however
    /// large its letters are and with a box of no size.
    #[test]
    fn a_page_drawn_on_has_its_words() {
        let ink = "BT /F 12 Tf 20 150 Td (own words) Tj ET";
        let on = "BT /F 12 Tf 0 0 Td (typed) Tj ET";
        let form = |bbox: &str| format!("<</Type/XObject/Subtype/Form/BBox[{bbox}]/Resources<</Font<</F 5 0 R>>>>/Length {}>>stream\n{on}\nendstream", on.len());
        let mark = |rect: &str, n: u32| format!("<</Type/Annot/Subtype/FreeText/Rect[{rect}]/AP<</N {n} 0 R>>>>");
        let doc = file_of(&[
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 200]>>".into(),
            format!("<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>/Annots[{}{}{}]>>", mark("20 60 80 80", 6), mark("0 0 200 200", 7), mark("10 10 10 10", 8)),
            format!("<</Length {}>>stream\n{ink}\nendstream", ink.len()),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
            form("0 0 60 20"),
            form("0 0 6 6"),
            form("0 0 0 0"),
        ]);
        let words = words::read(&doc, 0, &InterpreterCache::new());
        assert_eq!(words.text(0..words.len()), "own words\ntyped");
        // A press on the page's own words is on them.
        assert_eq!(words.caret(21., 46.), Some(0));
    }

    /// A loupe put on a page adds no words to it, and what it shows is drawn larger there.
    #[test]
    fn a_loupe_enlarges_and_says_nothing_twice() {
        use file_core::pdf_marks::{Base, Edits, How, Kind, Mark, NoFaces};
        let doc = made();
        let base = Base::read(doc.pdf.clone(), "").unwrap_or_else(|why| panic!("{why:?}"));
        let mut edits = Edits::none(base.len());
        // Over the edge of the black box from 20 to 80: twice as large about 80, black goes on to 80 and no further.
        let loupe = Mark { rect: [60., 30., 100., 70.], zoom: 2., wide: 0., ..Mark::new(1, Kind::Loupe) };
        Arc::make_mut(&mut edits.leaves)[0].marks = Some(Arc::new(vec![loupe]));
        let kept: Vec<_> = doc.leaves.iter().map(|(leaf, _)| (*leaf, *leaf != 0)).collect();
        let new = doc.changed(&doc, &kept, |after| base.tail(&edits, &NoFaces, &How { after, ..Default::default() }).ok()).expect("it is shown");
        let (was, now) = (words::read(&doc, 0, &InterpreterCache::new()), words::read(&new, 0, &InterpreterCache::new()));
        assert_eq!(was.text(0..was.len()), now.text(0..now.len()));
        // The yellow box from 100 is 20 off the middle, and 40 in the glass: past its rim.
        let look = Look { doc: new.id, page: 0, turn: 0, night: false, scale: 256 };
        let Some(Done::Drawn(_, parts, _)) = draw(&new, &RenderCache::new(), Look { doc: new.leaves[0].1, ..look }, None, &Arc::new(AtomicBool::new(false))) else { panic!("it is drawn") };
        let Made::Image(image, _) = &parts[0].1 else { panic!("it is a picture") };
        let at = |x: usize, y: usize| image.as_bytes(0).unwrap()[(y * 200 + x) * 4..][..3].to_vec();
        assert_eq!((at(76, 150), at(84, 150)), (vec![0; 3], vec![255; 3]));
    }

    /// A face in the file that says nothing of its words, as many Chinese and
    /// Japanese files have them, has them by its collection: CID 34 of Japan's
    /// is an A (`vendor/hayro-interpret/UPSTREAM.md`). One of its maker's own
    /// order has letters all the same, which can be chosen and marked.
    #[test]
    fn a_face_that_says_no_words_has_them() {
        let face = include_bytes!("../../../../vendor/hayro-interpret/assets/FoxitSans.pfb").iter().map(|b| format!("{b:02x}")).collect::<String>();
        let ink = "BT /F 12 Tf 20 150 Td <002200230024> Tj ET";
        let page = |order: &str| {
            let doc = file_of(&[
                "<</Type/Catalog/Pages 2 0 R>>".to_string(),
                "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 200]>>".into(),
                "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>".into(),
                format!("<</Length {}>>stream\n{ink}\nendstream", ink.len()),
                "<</Type/Font/Subtype/Type0/BaseFont/X/Encoding/Identity-H/DescendantFonts[6 0 R]>>".into(),
                format!("<</Type/Font/Subtype/CIDFontType0/BaseFont/X/CIDSystemInfo<</Registry(Adobe)/Ordering({order})/Supplement 0>>/FontDescriptor 7 0 R/DW 600>>"),
                "<</Type/FontDescriptor/FontName/X/Flags 4/FontFile 8 0 R>>".into(),
                format!("<</Filter/ASCIIHexDecode/Length {}>>stream\n{face}>\nendstream", face.len() + 1),
            ]);
            let words = words::read(&doc, 0, &InterpreterCache::new());
            words.text(0..words.len())
        };
        assert_eq!(page("Japan1"), "ABC");
        assert_eq!(page("Identity"), "\u{fffd}\u{fffd}\u{fffd}");
    }

    #[test]
    fn links_and_headings_lead_where_the_file_says() {
        let doc = made();
        let links = doc.links(0);
        // The second page is turned a quarter, and its top is its left side.
        assert_eq!(links.iter().map(|l| l.goes.clone()).collect::<Vec<_>>(), [Goes::Place((1, Some(0.))), Goes::Web("https://example.com/".into())]);
        assert_eq!(links[0].at, [10., 40., 40., 50.]);
        let heads = doc.headings();
        assert_eq!(heads.iter().map(|h| (h.title.as_str(), h.depth, h.kids, h.folded)).collect::<Vec<_>>(), [("One", 0, true, true), ("世界", 1, false, false)]);
        assert_eq!(heads[1].to, Some((1, Some(0.))));
    }

    /// How many letters each page of the files named in `FILE_VIEW_PDFS` (by
    /// `:`) has here, to set beside what another reader finds in them.
    #[test]
    #[ignore]
    fn letters_of() {
        for path in std::env::var("FILE_VIEW_PDFS").unwrap_or_default().split(':') {
            let password = std::env::var("FILE_VIEW_PDF_PASSWORD").unwrap_or_default();
            let opened = super::super::file::open(std::path::Path::new(path), "").or_else(|_| super::super::file::open(std::path::Path::new(path), &password));
            let Ok(doc) = opened else {
                println!("{path}: does not open");
                continue;
            };
            let (cache, count) = (InterpreterCache::new(), |w: &words::Words| w.text(0..w.len()).chars().filter(|c| !c.is_whitespace()).count());
            if std::env::var_os("FILE_VIEW_PDF_WORDS").is_some() {
                (0..doc.len().min(6)).for_each(|page| println!("--- {}\n{}", page + 1, { let w = words::read(&doc, page, &cache); w.text(0..w.len()) }));
            }
            println!("{path}: {}", (0..doc.len().min(6)).map(|page| count(&words::read(&doc, page, &cache)).to_string()).collect::<Vec<_>>().join(" "));
        }
    }

    /// How long the parts of reading a file take, for a file named in
    /// `FILE_VIEW_PDF`: `cargo test -p file-view how_long -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn how_long() {
        let Some(path) = std::env::var_os("FILE_VIEW_PDF") else { return };
        let began = Instant::now();
        let doc = super::super::file::open(std::path::Path::new(&path), &std::env::var("FILE_VIEW_PDF_PASSWORD").unwrap_or_default()).unwrap_or_else(|_| panic!("it opens"));
        println!("open {:?}, {} pages", began.elapsed(), doc.len());
        {
            use file_core::pdf_marks::{Base, Edits, How, Kind, Mark, NoFaces};
            let at = Instant::now();
            let base = Base::read(doc.pdf.clone(), &doc.key).unwrap_or_else(|why| panic!("{why:?}"));
            println!("what writing needs {:?}", at.elapsed());
            let mut edits = Edits::none(base.len());
            let mark = Mark { quads: vec![[[50., 70.], [90., 70.], [50., 50.], [90., 50.]]], rect: [50., 50., 90., 70.], ..Mark::new(1, Kind::Highlight) };
            Arc::make_mut(&mut edits.leaves)[0].marks = Some(Arc::new(vec![mark]));
            let kept: Vec<_> = doc.leaves.iter().map(|(leaf, _)| (*leaf, *leaf != 0)).collect();
            let at = Instant::now();
            let new = doc.changed(&doc, &kept, |after| base.tail(&edits, &NoFaces, &How { after, ..Default::default() }).ok()).expect("it is shown");
            println!("a mark written and read back {:?}", at.elapsed());
            assert!(new.leaves[0].1 != doc.leaves[0].1 && new.leaves[1..] == doc.leaves[1..]);
            Arc::make_mut(&mut edits.leaves).reverse();
            let at = Instant::now();
            let tail = base.tail(&edits, &NoFaces, &How::default()).map_or(0, |t| t.len());
            println!("its pages the other way round {:?}, {tail} bytes", at.elapsed());
            // Its first page full of loupes, and of highlights under them.
            let (w, h) = (doc.sizes[0].0 as f64, doc.sizes[0].1 as f64);
            let place = |n: usize, across: usize, down: usize| [w * (n % across) as f64 / across as f64, h * (n / across % down) as f64 / down as f64];
            let lit = (0..200).map(|n| {
                let [x, y] = place(n, 5, 40);
                Mark { quads: vec![[[x, y + 9.], [x + 60., y + 9.], [x, y], [x + 60., y]]], rect: [x, y, x + 60., y + 9.], ..Mark::new(n as u64 + 1, Kind::Highlight) }
            });
            let glass = (0..40).map(|n| {
                let [x, y] = place(n, 5, 8);
                Mark { rect: [x, y, x + 70., y + 70.], zoom: 2., ..Mark::new(n as u64 + 1000, Kind::Loupe) }
            });
            let mut edits = Edits::none(base.len());
            Arc::make_mut(&mut edits.leaves)[0].marks = Some(Arc::new(lit.chain(glass).collect()));
            let at = Instant::now();
            let tail = base.tail(&edits, &NoFaces, &How::default()).map_or(0, |t| t.len());
            println!("forty loupes over two hundred highlights written {:?}, {tail} bytes", at.elapsed());
            let new = doc.changed(&doc, &kept, |after| base.tail(&edits, &NoFaces, &How { after, ..Default::default() }).ok()).expect("it is shown");
            let (cache, stop) = (RenderCache::new(), Arc::new(AtomicBool::new(false)));
            let look = Look { doc: new.leaves[0].1, page: 0, turn: 0, night: false, scale: 1024 };
            for what in ["", " again"] {
                let at = Instant::now();
                draw(&new, &cache, look, Some((1, 1, 1)), &stop);
                println!("a square of that page{what} {:?}", at.elapsed());
            }
            let at = Instant::now();
            draw(&new, &cache, Look { scale: 256, ..look }, None, &stop);
            println!("that page whole {:?}", at.elapsed());
            let at = Instant::now();
            let shut = file_core::pdf_marks::locked(base.bytes().to_vec(), &file_core::pdf_marks::Protect { open: "word".into(), ..Default::default() }).map_or(0, |b| b.len());
            println!("locked {:?}, {shut} bytes", at.elapsed());
        }
        let (cache, stop) = (RenderCache::new(), Arc::new(AtomicBool::new(false)));
        let look = |page: usize, scale: u32, night: bool| Look { doc: doc.id, page: page as u32, turn: 0, night, scale };
        for page in [0, 0, doc.len() / 2, doc.len() - 1] {
            let time = |what: &str, scale: u32, block: Option<(u16, u16, u16)>| {
                let at = Instant::now();
                draw(&doc, &cache, look(page, scale, false), block, &stop);
                let day = at.elapsed();
                let at = Instant::now();
                draw(&doc, &cache, look(page, scale, true), block, &stop);
                println!("page {page} {what}: {day:?}, dark {:?}", at.elapsed());
            };
            time("small", super::super::tiles::whole_scale(doc.sizes[page]), None);
            time("square at 170%", 870, Some((1, 1, 1)));
            time("square at 1600%", 8192, Some((8, 8, 1)));
        }
        let at = Instant::now();
        println!("{} headings {:?}", doc.headings().len(), at.elapsed());
        let (at, words) = (Instant::now(), InterpreterCache::new());
        let letters: usize = (0..doc.len()).map(|page| words::read(&doc, page, &words).len()).sum();
        println!("{letters} letters read on one thread {:?}", at.elapsed());
        let at = Instant::now();
        let links: usize = (0..doc.len()).map(|page| doc.links(page).len()).sum();
        println!("{links} links {:?}", at.elapsed());
    }
}
