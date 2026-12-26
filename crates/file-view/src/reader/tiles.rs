//! What a page is drawn in: small and whole, to show at once at any zoom,
//! and over that in sharp squares of `TILE` pixels, only those in view and
//! a little past it. They are kept on a shelf that holds so many bytes and
//! lets go of what was looked at longest ago.
//!
//! The order of the work is Darkline's
//! (<https://github.com/anomalyco/darkline>), `crates/view-core/src/tiles.rs`,
//! Copyright (c) 2026 Anomaly, MIT OR Apache-2.0.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use gpui::RenderImage;

use super::layout::{turned, Layout};

/// A square's side in the screen's pixels.
pub(crate) const TILE: u32 = 512;

/// The least room the shelf has, in bytes. A large window has more
/// (`room_for`).
const ROOM: usize = 96 << 20;
/// What a tab that is not showing keeps.
pub(crate) const ROOM_AWAY: usize = 24 << 20;
/// How much of what is out of view stays on the graphics card, which holds
/// it a second time. The rest goes up again when it is shown.
const CARD: usize = 48 << 20;

/// The shelf's room for a view this large: the view, half a screen over and
/// under it, and as much again. With less than what is asked for, what was
/// drawn ahead would go for what is drawn ahead, and the drawing never end.
pub(crate) fn room_for((w, h): (f32, f32), scale: f32) -> usize {
    let view = (w * scale + TILE as f32) as usize * (h * scale + TILE as f32) as usize * 4;
    (view * 4).max(ROOM)
}

/// A size in pixels a unit, in 256ths: what is drawn is drawn at one.
pub(crate) fn steps(scale: f32) -> u32 {
    (scale * 256.).round().max(1.) as u32
}

/// A page drawn one way: which leaf of the file and which change of it
/// (`Doc::leaves`), how far turned, how large, and whether for the dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Look {
    pub(crate) doc: u64,
    pub(crate) page: u32,
    pub(crate) turn: u8,
    pub(crate) night: bool,
    pub(crate) scale: u32,
}

impl Look {
    pub(crate) fn pixels(&self) -> f32 {
        self.scale as f32 / 256.
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    Whole,
    Tile(u16, u16),
}

pub(crate) type Key = (Look, Part);

/// Something drawn. Half the squares of a page of words are bare paper, and
/// those are a color.
#[derive(Clone)]
pub(crate) enum Made {
    Flat([u8; 4]),
    Image(Arc<RenderImage>, usize),
}

impl Made {
    fn bytes(&self) -> usize {
        match self {
            Made::Flat(_) => 64,
            Made::Image(_, bytes) => *bytes,
        }
    }
}

struct Kept {
    made: Made,
    /// When it was last wanted, and last shown, in frames.
    wanted: Cell<u64>,
    shown: u64,
    /// The graphics card has it.
    up: bool,
}

#[derive(Default)]
pub(crate) struct Shelf {
    kept: HashMap<Key, Kept>,
    bytes: usize,
    clock: u64,
}

impl Shelf {
    /// At the start of a frame: what is asked for from here on is in use
    /// and stays.
    pub(crate) fn begin(&mut self) {
        self.clock += 1;
    }

    /// Something to be shown in this frame.
    pub(crate) fn get(&mut self, key: &Key) -> Option<Made> {
        let kept = self.kept.get_mut(key)?;
        kept.wanted.set(self.clock);
        (kept.shown, kept.up) = (self.clock, true);
        Some(kept.made.clone())
    }

    /// Whether it is there, for one that will be wanted if not.
    pub(crate) fn has(&self, key: &Key) -> bool {
        self.kept.get(key).is_some_and(|kept| {
            kept.wanted.set(self.clock);
            true
        })
    }

    /// What else is kept of a page in the same turn and colors at another
    /// size, the largest last, for while its own are being drawn.
    pub(crate) fn others(&mut self, look: &Look) -> Vec<(Key, Made)> {
        let clock = self.clock;
        let mut out: Vec<(Key, Made)> = self
            .kept
            .iter_mut()
            .filter(|((l, _), _)| (l.doc, l.page, l.turn, l.night) == (look.doc, look.page, look.turn, look.night) && l.scale != look.scale)
            .map(|(key, kept)| {
                kept.wanted.set(clock);
                (kept.shown, kept.up) = (clock, true);
                (*key, kept.made.clone())
            })
            .collect();
        out.sort_by_key(|((l, part), _)| (*part != Part::Whole, l.scale));
        out
    }

    /// The pictures the graphics card is to let go of: what has been out of
    /// view longest, past what it may hold. They stay on the shelf.
    pub(crate) fn off_the_card(&mut self) -> Vec<Arc<RenderImage>> {
        let mut up: usize = self.kept.values().filter(|k| k.up && k.shown < self.clock).map(|k| k.made.bytes()).sum();
        if up <= CARD {
            return Vec::new();
        }
        let mut old: Vec<&mut Kept> = self.kept.values_mut().filter(|k| k.up && k.shown < self.clock).collect();
        old.sort_by_key(|k| k.shown);
        let mut out = Vec::new();
        for kept in old {
            // Down to half, so it is not done at every frame.
            if up <= CARD / 2 {
                break;
            }
            up -= kept.made.bytes();
            kept.up = false;
            if let Made::Image(image, _) = &kept.made {
                out.push(image.clone());
            }
        }
        out
    }

    /// Put on the shelf; what had to go for it, whose pictures the window
    /// is to let go of.
    #[must_use]
    pub(crate) fn put(&mut self, key: Key, made: Made, room: usize) -> Vec<Arc<RenderImage>> {
        self.bytes += made.bytes();
        let was = self.kept.insert(key, Kept { made, wanted: Cell::new(self.clock), shown: 0, up: false });
        let mut gone = Vec::new();
        if let Some(was) = was {
            self.let_go(was.made, &mut gone);
        }
        self.trim(room, &mut gone);
        gone
    }

    fn let_go(&mut self, made: Made, gone: &mut Vec<Arc<RenderImage>>) {
        self.bytes -= made.bytes();
        if let Made::Image(image, _) = made {
            gone.push(image);
        }
    }

    /// Down to so many bytes: squares before whole pages, which everything
    /// else is drawn over, and what was wanted longest ago first. What this
    /// frame wants stays whatever it takes.
    pub(crate) fn trim(&mut self, room: usize, gone: &mut Vec<Arc<RenderImage>>) {
        if self.bytes <= room {
            return;
        }
        let mut old: Vec<(bool, u64, Key)> = self.kept.iter().filter(|(_, k)| k.wanted.get() < self.clock).map(|(key, k)| (key.1 == Part::Whole, k.wanted.get(), *key)).collect();
        old.sort_by_key(|(whole, at, _)| (*whole, *at));
        for (_, _, key) in old {
            if self.bytes <= room {
                return;
            }
            if let Some(kept) = self.kept.remove(&key) {
                self.let_go(kept.made, gone);
            }
        }
    }

    /// Everything kept that `stays` does not name goes.
    #[must_use]
    pub(crate) fn keep(&mut self, stays: impl Fn(&Key) -> bool) -> Vec<Arc<RenderImage>> {
        let out: Vec<Key> = self.kept.keys().filter(|k| !stays(k)).copied().collect();
        let mut gone = Vec::new();
        for key in out {
            if let Some(kept) = self.kept.remove(&key) {
                self.let_go(kept.made, &mut gone);
            }
        }
        gone
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.bytes
    }
}

/// The size a whole page is kept at: some 640 pixels on its long side.
pub(crate) fn whole_scale((w, h): (f32, f32)) -> u32 {
    steps((640. / w.max(h)).clamp(0.02, 2.))
}

/// How many squares a page has across and down.
pub(crate) fn squares(size: (f32, f32), look: &Look) -> (u32, u32) {
    let (w, h) = turned(size, look.turn);
    let n = |v: f32| ((v * look.pixels()).ceil() as u32).max(1).div_ceil(TILE);
    (n(w), n(h))
}

/// Work asked of the workers: a part of a page, or a block of `n` by `n`
/// squares drawn at once and cut up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Task {
    Whole(Look),
    Block(Look, u16, u16, u16),
    /// The page's words and its links.
    Words(u64, u32),
}

pub(crate) struct Plan {
    /// What is in view, each page's squares.
    pub(crate) seen: Vec<(usize, Vec<(u16, u16)>)>,
    /// In the order it is wanted.
    pub(crate) tasks: Vec<Task>,
}

/// What a view is made of and what is still to be drawn for it: the pages
/// in view small, then their squares from the middle of the view out, then
/// the pages a screen away, and the squares half a screen ahead. `still`
/// is false while the zoom is on its way, when no square is asked for.
/// `block` says how many squares of a page are drawn at a time: a page that
/// takes long to read is read once for all of them. `name` is what a page is
/// drawn as: its leaf, and the change it last had (`Doc::leaves`). Each
/// page's squares are of its own size, whatever `look` has.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(look: Look, name: &dyn Fn(usize) -> (u32, u64), sizes: &[(f32, f32)], l: &Layout, at: (f64, f64), room: (f32, f32), scale: f32, still: bool, has: &dyn Fn(&Key) -> bool, block: &dyn Fn(usize) -> u16) -> Plan {
    let (x, y, w, h) = (at.0, at.1, room.0 as f64, room.1 as f64);
    let side = TILE as f64 / scale as f64;
    let seen = l.between(y, y + h);
    let page = |ix: usize| {
        let (page, doc) = name(ix);
        Look { page, doc, scale: steps(l.zoom(ix) * scale), ..look }
    };
    let whole = |ix: usize| Look { scale: whole_scale(sizes[ix]), ..page(ix) };
    // The squares of a page between two heights.
    let squares_in = |ix: usize, from: f64, to: f64| {
        let [px, py, _, _] = l.page(ix);
        let (across, down) = squares(sizes[ix], &page(ix));
        let range = |from: f64, to: f64, n: u32| ((from / side).floor().max(0.) as u32).min(n)..((to / side).ceil().max(0.) as u32).min(n);
        let (cols, rows) = (range(x - px, x + w - px, across), range(from - py, to - py, down));
        rows.flat_map(|r| cols.clone().map(move |c| (c as u16, r as u16))).collect::<Vec<_>>()
    };
    let mut tasks = Vec::new();
    let mut asked = HashSet::new();
    let mut ask = |task: Task, tasks: &mut Vec<Task>| {
        if asked.insert(task) {
            tasks.push(task);
        }
    };
    let wholes = |range: Range<usize>| range.map(whole).filter(|look| !has(&(*look, Part::Whole))).map(Task::Whole).collect::<Vec<_>>();
    for task in wholes(seen.clone()) {
        ask(task, &mut tasks);
    }
    let shown: Vec<(usize, Vec<(u16, u16)>)> = seen.clone().map(|ix| (ix, squares_in(ix, y, y + h))).collect();
    let missing = |ix: usize, list: &[(u16, u16)]| {
        let n = block(ix).max(1);
        list.iter().filter(|(c, r)| !has(&(page(ix), Part::Tile(*c, *r)))).map(|(c, r)| Task::Block(page(ix), c / n * n, r / n * n, n)).collect::<Vec<_>>()
    };
    if still {
        let off = |(ix, task): &(usize, Task)| {
            let Task::Block(_, c, r, n) = task else { return 0. };
            let [px, py, _, _] = l.page(*ix);
            let mid = |v: u16| (v as f64 + *n as f64 / 2.) * side;
            (px + mid(*c) - x - w / 2.).powi(2) + (py + mid(*r) - y - h / 2.).powi(2)
        };
        let mut near: Vec<(usize, Task)> = shown.iter().flat_map(|(ix, list)| missing(*ix, list).into_iter().map(|t| (*ix, t))).collect();
        near.sort_by(|a, b| off(a).total_cmp(&off(b)));
        for (_, task) in near {
            ask(task, &mut tasks);
        }
    }
    for ix in seen.clone() {
        ask(Task::Words(look.doc, ix as u32), &mut tasks);
    }
    let around = l.between(y - h, y + 2. * h);
    for task in wholes(seen.end..around.end).into_iter().chain(wholes(around.start..seen.start)) {
        ask(task, &mut tasks);
    }
    if still {
        for ix in l.between(y - h * 0.5, y + h * 1.5) {
            for task in missing(ix, &squares_in(ix, y - h * 0.5, y + h * 1.5)) {
                ask(task, &mut tasks);
            }
        }
    }
    Plan { seen: shown, tasks }
}

#[cfg(test)]
mod tests {
    use crate::size::Fit;
    use super::*;

    const LOOK: Look = Look { doc: 1, page: 0, turn: 0, night: false, scale: 512 };

    #[test]
    fn only_what_is_in_view_is_asked_for_and_the_middle_first() {
        let sizes = vec![(600., 800.); 1000];
        let l = Layout::new(&sizes, Fit::At(2.), 0, false, (900., 700.), 0., 2.);
        let look = Look { scale: steps(l.usual * 2.), ..LOOK };
        let at = (0., l.page(500)[1]);
        let plan = plan(look, &|ix| (ix as u32, 1), &sizes, &l, at, (900., 700.), 2., true, &|_| false, &|_| 1);
        assert_eq!(plan.tasks[0], Task::Whole(Look { page: 500, scale: whole_scale(sizes[500]), ..LOOK }));
        assert!(plan.tasks.len() < 60, "{}", plan.tasks.len());
        assert!(plan.seen[0].1.iter().all(|(_, r)| *r < 3));
        // The first square is nearer the middle than the last in view.
        let first = plan.tasks.iter().find_map(|t| if let Task::Block(_, c, r, _) = t { Some((*c, *r)) } else { None }).unwrap();
        assert_eq!(first, (1, 1));
        // On its way to another zoom only whole pages are drawn.
        let moving = super::plan(look, &|ix| (ix as u32, 1), &sizes, &l, at, (900., 700.), 2., false, &|_| false, &|_| 1);
        assert!(!moving.tasks.iter().any(|t| matches!(t, Task::Block(..))));
        // A page slow to read is read once for many squares.
        let slow = super::plan(look, &|ix| (ix as u32, 1), &sizes, &l, at, (900., 700.), 2., true, &|_| false, &|_| 4);
        assert!(slow.tasks.iter().filter(|t| matches!(t, Task::Block(l, ..) if l.page == 500)).count() <= 2);
    }

    #[test]
    fn a_full_shelf_lets_go_of_old_squares_before_whole_pages() {
        let image = || {
            let pixels = image::RgbaImage::from_raw(1, 1, vec![0; 4]).unwrap();
            Made::Image(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])), 100)
        };
        let mut shelf = Shelf::default();
        assert!(shelf.put((LOOK, Part::Whole), image(), 250).is_empty());
        shelf.begin();
        assert!(shelf.put((LOOK, Part::Tile(0, 0)), image(), 250).is_empty());
        shelf.begin();
        assert_eq!(shelf.put((LOOK, Part::Tile(1, 0)), image(), 250).len(), 1);
        assert!(shelf.has(&(LOOK, Part::Whole)) && !shelf.has(&(LOOK, Part::Tile(0, 0))));
        assert_eq!(shelf.bytes(), 200);
        // What this frame wants stays though there is no room for it.
        shelf.begin();
        assert!(shelf.has(&(LOOK, Part::Tile(1, 0))));
        assert!(shelf.put((LOOK, Part::Tile(2, 0)), image(), 10).len() == 1 && shelf.has(&(LOOK, Part::Tile(1, 0))));
    }
}
