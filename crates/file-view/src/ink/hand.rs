//! What is in the hand and what it does to the pages: a pen drawn with, an eraser, the lasso and what it holds, by the pointer or by a finger on the trackpad. A view that shows pages is an `InkHost`: it says where they lie in the window and what ink is on them, and takes each change as one step of its own history.
//!
//! Nothing is laid out while a hand moves: the stroke under way, the lasso, the eraser's ring and strokes being carried are painted again alone (`Window::paint_live`), at most once for each frame the display shows, and a window where nothing moves paints nothing. Ink at rest is a picture of itself (`Stills`), made off the main thread; until it is there the strokes are drawn as they are.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use cursors::Cursor;
use gpui::*;
use gpui_component::{h_flex, ActiveTheme as _, Icon, Sizable as _};

use super::card::{CardEvent, PenCard};
use super::pad::{self, Pad};
use super::paint::{self, Raw};
use super::pens::{self, Eraser};
use super::shape::{self, Shaped};
use super::stroke::{far, onto, Brush, Drawing, Frame, Id, Kind, Place, Spot, Stroke};
use super::words::{self, Words};
use crate::i18n::t;
use crate::sys::Fingers;
use crate::widgets::float_shadow;

/// Where a page lies in the window. One that is seen in two parts (a sheet with panes held still) is two of these with one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub place: Place,
    /// Where its upper left corner is, seen or not.
    pub corner: Point<Pixels>,
    /// How many points of the window one of the page's is.
    pub scale: f32,
    /// The part of the window it shows in: ink is drawn there and a press there is on it.
    pub room: Bounds<Pixels>,
}

impl Sheet {
    /// Where on the page a point of the window is.
    pub fn on(&self, at: Point<Pixels>) -> Spot {
        let by = at - self.corner;
        [f32::from(by.x) as f64 / self.scale as f64, f32::from(by.y) as f64 / self.scale as f64]
    }

    /// Where in the window a place of the page is.
    pub fn at(&self, p: Spot) -> Point<Pixels> {
        self.corner + point(px((p[0] * self.scale as f64) as f32), px((p[1] * self.scale as f64) as f32))
    }

    fn box_of(&self, f: Frame) -> Bounds<Pixels> {
        Bounds::from_corners(self.at([f.x0, f.y0]), self.at([f.x1, f.y1]))
    }
}

/// A change to what is on a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A drawing that was not there. Its `id` is 0: the host gives it one.
    Put(Drawing),
    /// The drawing of this place and id is this one now.
    Set(Drawing),
    Drop(Place, Id),
    /// A shape of the document's own where strokes were.
    Shape(Place, Shaped),
    /// A box with words where strokes were.
    Words(Place, Words),
}

/// What a step was, for a host whose history says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Drew,
    Erased,
    Moved,
    Deleted,
    Shaped,
    Worded,
}

/// A view with pages that can be drawn on.
pub trait InkHost: Render + Sized + 'static {
    fn ink(&self) -> &Ink;
    fn ink_mut(&mut self) -> &mut Ink;

    /// The pages in view and where each lies. Asked at every draw.
    fn ink_sheets(&self) -> Vec<Sheet>;

    /// The ink on a page, the lowest first. Asked at every draw, so what is kept is handed over and nothing is read for it.
    fn ink_drawings(&self, place: Place) -> Vec<Drawing>;

    /// Changes to make to the document, all of them one step of undo. The id given to the drawing that was put, 0 for a step that put none.
    fn ink_step(&mut self, did: Did, all: Vec<Change>, window: &mut Window, cx: &mut Context<Self>) -> Id;

    /// Whether the host's own page shows this drawing now, as it is. What it does not show is painted over the page here.
    fn ink_shows(&self, _place: Place, _id: Id) -> bool {
        false
    }

    /// The strokes as they are seen on the page: a page that is dark in a dark window has black ink light, as it has its words. None where they are seen as they are. What is in the file is never this.
    fn ink_seen(&self, _strokes: &[Stroke]) -> Option<Vec<Stroke>> {
        None
    }

    /// The keyboard goes to the pages as a tool is taken.
    fn ink_ready(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// A word for the person: the drawing could not be read.
    fn ink_said(&mut self, _words: SharedString, _cx: &mut Context<Self>) {}

    /// A lasso was closed round this part of a page, for a host that chooses other things by it too.
    fn ink_lassoed(&mut self, _place: Place, _round: &[Spot], _cx: &mut Context<Self>) {}
}

/// What is in the hand: a pen by its place in the row, an eraser, the lasso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen(usize),
    Eraser(Eraser),
    Lasso,
}

/// What a view keeps of ink.
#[derive(Default)]
pub struct Ink {
    tool: Option<Tool>,
    live: Rc<RefCell<Live>>,
    pad: Option<Pad>,
    /// The drawing the next stroke is part of where it is near enough.
    joins: Option<(Place, Id)>,
    stills: Rc<RefCell<Stills>>,
    card: Option<(Entity<PenCard>, Subscription)>,
    /// Strokes are being read.
    reading: bool,
    /// The page of tools has Ink to Text, so what is chosen may be read.
    pub(super) worded: Cell<bool>,
}

impl Ink {
    pub fn tool(&self) -> Option<Tool> {
        self.tool
    }

    /// Whether the trackpad is drawn on.
    pub fn on_trackpad(&self) -> bool {
        self.pad.is_some()
    }

    /// Whether strokes are chosen by the lasso.
    pub fn chosen(&self) -> bool {
        self.live.borrow().chosen.is_some()
    }

    pub fn reading(&self) -> bool {
        self.reading
    }

    /// Whether a drawing is in the hand, half rubbed out or being carried: a host that draws ink in its own page leaves it out meanwhile.
    pub fn holds(&self, place: Place, id: Id) -> bool {
        self.live.borrow().holds(place, id)
    }
}

/// Strokes the lasso went round.
#[derive(Clone)]
struct Chosen {
    place: Place,
    /// Each by its drawing and its place among that one's strokes.
    of: Vec<(Id, usize, Stroke)>,
    frame: Frame,
}

impl Chosen {
    fn new(place: Place, of: Vec<(Id, usize, Stroke)>) -> Option<Self> {
        let frame = of.iter().map(|s| s.2.frame()).reduce(Frame::and)?;
        Some(Chosen { place, of, frame })
    }

    /// Whether these are still the strokes there are.
    fn stands(&self, all: &[Drawing]) -> bool {
        self.of.iter().all(|(id, n, s)| all.iter().find(|d| d.id == *id).and_then(|d| d.strokes.get(*n)).is_some_and(|o| Arc::ptr_eq(&o.dots, &s.dots) && Arc::ptr_eq(&o.brush, &s.brush)))
    }
}

/// What the hand is in the middle of.
#[derive(Default)]
enum Doing {
    #[default]
    Nothing,
    Draw { place: Place, brush: Arc<Brush>, raw: Vec<Raw>, zoom: f64 },
    Rub { place: Place, eraser: Eraser, last: Spot, now: Vec<Drawing>, touched: Vec<Id> },
    Loop { place: Place, round: Vec<Spot> },
    /// What is chosen, carried or drawn larger by one of its handles, from here.
    Carry { grip: Option<usize>, from: Spot, to: Frame },
}

#[derive(Default)]
struct Live {
    sheets: Vec<Sheet>,
    doing: Doing,
    chosen: Option<Chosen>,
    /// The brush in the hand as it is seen on the page, and the strokes chosen, where that is another ink than their own.
    seen: Option<Arc<Brush>>,
    carried: Option<Vec<Stroke>>,
    /// Half of the eraser in the hand, and where it is.
    rubs: Option<f64>,
    pointer: Option<Point<Pixels>>,
    /// Where the trackpad's own shape lies in the window while it is drawn on.
    pad: Option<Bounds<Pixels>>,
    /// A paint is asked for and not done yet.
    due: Rc<Cell<bool>>,
}

impl Live {
    /// The page under a point.
    fn under(&self, at: Point<Pixels>) -> Option<Sheet> {
        self.sheets.iter().find(|s| s.room.contains(&at)).copied()
    }

    /// A page, by the part of it nearest a point where it has two.
    fn sheet(&self, place: Place, at: Point<Pixels>) -> Option<Sheet> {
        let all = || self.sheets.iter().filter(|s| s.place == place);
        all().find(|s| s.room.contains(&at)).or_else(|| all().next()).copied()
    }

    fn holds(&self, place: Place, id: Id) -> bool {
        match &self.doing {
            Doing::Rub { place: p, touched, .. } => *p == place && touched.contains(&id),
            Doing::Carry { .. } => self.chosen.as_ref().is_some_and(|c| c.place == place && c.of.iter().any(|o| o.0 == id)),
            _ => false,
        }
    }

    /// The box round what is chosen, where it is now.
    fn held(&self) -> Option<Frame> {
        let chosen = self.chosen.as_ref()?;
        Some(if let Doing::Carry { to, .. } = &self.doing { *to } else { chosen.frame })
    }
}

/// How large a handle is, and how far off its middle a press still takes it.
const HANDLE: f32 = 8.;
const REACH: f32 = 7.;
/// Between the ink chosen and the line round it, in the window's points.
const ROOM: f32 = 6.;

/// The eight handles of a box, as gpui's cursors for them, by where along each way they stand.
const HANDLES: [((f32, f32), Cursor); 8] = [
    ((0., 0.), Cursor::CornerDown),
    ((0.5, 0.), Cursor::Height),
    ((1., 0.), Cursor::CornerUp),
    ((1., 0.5), Cursor::Width),
    ((1., 1.), Cursor::CornerDown),
    ((0.5, 1.), Cursor::Height),
    ((0., 1.), Cursor::CornerUp),
    ((0., 0.5), Cursor::Width),
];

/// The line round what is chosen, a little off its ink.
fn ringed(sheet: &Sheet, f: Frame) -> Bounds<Pixels> {
    sheet.box_of(f).dilate(px(ROOM))
}

fn handle_at(b: Bounds<Pixels>, n: usize) -> Point<Pixels> {
    let ((x, y), _) = HANDLES[n];
    b.origin + point(b.size.width * x, b.size.height * y)
}

/// A box with one of its handles moved by so much. A corner keeps the box's shape, and no side goes past the other.
fn sized(was: Frame, n: usize, by: Spot) -> Frame {
    let (x, y) = HANDLES[n].0;
    const LEAST: f64 = 3.;
    let one = |long: f64, at: f32, by: f64| if at == 0.5 { long } else { (long + if at == 0. { -by } else { by }).max(LEAST.min(long.max(0.01))) };
    let (mut w, mut h) = (one(was.wide(), x, by[0]), one(was.tall(), y, by[1]));
    if x != 0.5 && y != 0.5 && was.wide() > 0.5 && was.tall() > 0.5 {
        let k = (w / was.wide()).max(h / was.tall());
        (w, h) = (was.wide() * k, was.tall() * k);
    }
    let x0 = if x == 0. { was.x1 - w } else { was.x0 };
    let y0 = if y == 0. { was.y1 - h } else { was.y0 };
    Frame::new(x0, y0, x0 + w, y0 + h)
}

// -- ink at rest ------------------------------------------------------------------------

/// The pictures of drawings at rest, each at the size it shows.
#[derive(Default)]
struct Stills(HashMap<(Place, Id), Still>);

struct Still {
    strokes: Vec<Stroke>,
    /// Pixels to a point of the page.
    scale: f32,
    /// Whether it was drawn as another ink than its own (`ink_seen`).
    other: bool,
    picture: Option<(Arc<RenderImage>, Frame)>,
    asked: bool,
}

/// Whether two lists of strokes are the same ones.
fn same(a: &[Stroke], b: &[Stroke]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(&a.dots, &b.dots) && Arc::ptr_eq(&a.brush, &b.brush))
}

/// The most dots of a drawing painted as they are in the frame it is first seen, before its picture is there.
const PLAIN: usize = 40_000;

/// The picture a drawing has, and one asked for where it has none at this size.
fn still<V: InkHost>(v: &V, d: &Drawing, scale: f32, cx: &mut Context<V>) -> Option<(Arc<RenderImage>, Frame)> {
    let key = (d.place, d.id);
    let mut all = v.ink().stills.borrow_mut();
    let now = all.0.entry(key).or_insert_with(|| Still { strokes: Vec::new(), scale: 0., other: false, picture: None, asked: false });
    let seen = v.ink_seen(&d.strokes);
    let other = seen.is_some();
    let alike = same(&now.strokes, &d.strokes) && now.other == other;
    if (!alike || now.scale != scale) && !now.asked {
        now.asked = true;
        let strokes = d.strokes.clone();
        cx.spawn(async move |this, cx| {
            let of = seen.unwrap_or_else(|| strokes.clone());
            let made = cx
                .background_executor()
                .spawn(async move {
                    let (mut pixels, frame) = std::panic::catch_unwind(|| paint::picture(&of, scale as f64)).ok().flatten()?;
                    crate::widgets::blue_first(&mut pixels);
                    Some((Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])), frame))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let gone = {
                    let mut all = this.ink().stills.borrow_mut();
                    all.0.get_mut(&key).and_then(|s| std::mem::replace(s, Still { strokes, scale, other, picture: made, asked: false }).picture)
                };
                if let Some((gone, _)) = gone {
                    cx.drop_image(gone, None);
                }
                cx.notify();
            });
        })
        .detach();
    }
    // One of another size stands in for it, and one of other strokes does not.
    now.picture.clone().filter(|_| alike)
}

/// The pictures of drawings that are not in view, let go.
fn let_go<V: InkHost>(v: &V, seen: &[(Place, Id)], cx: &mut Context<V>) {
    let gone: Vec<Arc<RenderImage>> = {
        let mut all = v.ink().stills.borrow_mut();
        let out: Vec<_> = all.0.iter().filter(|(k, s)| !s.asked && !seen.contains(k)).map(|(k, _)| *k).collect();
        out.iter().filter_map(|k| all.0.remove(k)?.picture).map(|p| p.0).collect()
    };
    if !gone.is_empty() {
        cx.defer(move |cx| gone.into_iter().for_each(|p| cx.drop_image(p, None)));
    }
}

// -- drawn --------------------------------------------------------------------------------

/// What the live part is painted in.
#[derive(Clone, Copy)]
struct Inks {
    accent: Hsla,
    ground: Hsla,
}

enum Shown {
    Picture(Arc<RenderImage>, Frame),
    Strokes(Vec<Stroke>),
}

/// The ink over the pages, and the hand. It goes over the pages and under all that floats over them, and is as large as the room they stand in; where nothing is drawn on them and nothing is in the hand it is nothing.
pub fn layer<V: InkHost>(v: &V, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
    let ink = v.ink();
    let theme = cx.theme();
    let inks = Inks { accent: theme.primary, ground: theme.background };
    let dense = window.scale_factor();
    let sheets = v.ink_sheets();
    let mut shown: Vec<(Sheet, Shown)> = Vec::new();
    let mut seen: Vec<(Place, Id)> = Vec::new();
    let mut places: Vec<Place> = Vec::new();
    for s in &sheets {
        if !places.contains(&s.place) {
            places.push(s.place);
        }
    }
    for place in places {
        let all = v.ink_drawings(place);
        {
            // What was chosen and is no longer there, after an undo, is not chosen.
            let mut live = ink.live.borrow_mut();
            if live.chosen.as_ref().is_some_and(|c| c.place == place && !c.stands(&all)) {
                (live.chosen, live.doing) = (None, Doing::Nothing);
            }
        }
        for d in &all {
            let live = ink.live.borrow();
            let strokes: Option<Vec<Stroke>> = live.holds(place, d.id).then(|| match (&live.doing, &live.chosen) {
                (Doing::Rub { now, .. }, _) => now.iter().find(|n| n.id == d.id).map(|n| n.strokes.clone()).unwrap_or_default(),
                // What is carried is painted with the hand.
                (_, Some(c)) => d.strokes.iter().enumerate().filter(|(n, _)| !c.of.iter().any(|o| o.0 == d.id && o.1 == *n)).map(|s| s.1.clone()).collect(),
                _ => d.strokes.clone(),
            });
            drop(live);
            let inked = d.inked();
            for s in sheets.iter().filter(|s| s.place == place && s.box_of(inked).intersects(&s.room)) {
                if let Some(strokes) = &strokes {
                    shown.push((*s, Shown::Strokes(v.ink_seen(strokes).unwrap_or_else(|| strokes.clone()))));
                } else if !v.ink_shows(place, d.id) {
                    seen.push((place, d.id));
                    let drawn = match still(v, d, s.scale * dense, cx) {
                        Some((p, f)) => Shown::Picture(p, f),
                        None => {
                            // As much of one with very much in it as a frame has time for.
                            let mut dots = 0;
                            let first = |s: &&Stroke| {
                                dots += s.dots.len();
                                dots < PLAIN
                            };
                            let some: Vec<Stroke> = d.strokes.iter().take_while(first).cloned().collect();
                            Shown::Strokes(v.ink_seen(&some).unwrap_or(some))
                        }
                    };
                    shown.push((*s, drawn));
                }
            }
        }
    }
    let_go(v, &seen, cx);
    let tool = ink.tool;
    {
        let mut live = ink.live.borrow_mut();
        live.sheets = sheets;
        live.rubs = if let Some(Tool::Eraser(e)) = tool { Some(e.half()) } else { None };
        live.pad = ink.pad.as_ref().and(live.pad);
        let brush = if let Some(Tool::Pen(n)) = tool { pens::pens().all.get(n).map(|p| Arc::new(p.brush())) } else { None };
        live.seen = brush.and_then(|b| v.ink_seen(&[Stroke::new(b, Vec::new())])).and_then(|s| Some(s.first()?.brush.clone()));
        live.carried = live.chosen.as_ref().and_then(|c| v.ink_seen(&c.of.iter().map(|o| o.2.clone()).collect::<Vec<_>>()));
    }
    if shown.is_empty() && tool.is_none() {
        return div().into_any_element();
    }
    let (live, host, on_pad) = (ink.live.clone(), cx.entity().downgrade(), ink.pad.is_some());
    let boxes = live.clone();
    let hand = canvas(
        // What a press and the pointer's look go by: the pages, and over them the box round what is chosen and its handles.
        move |_, window, _| {
            if tool.is_none() || on_pad {
                return Vec::new();
            }
            let live = boxes.borrow();
            let mut all: Vec<(Hitbox, Cursor)> = live.sheets.iter().map(|s| (window.insert_hitbox(s.room, HitboxBehavior::Normal), Cursor::Draw)).collect();
            if let (Some(c), Some(f), Some(Tool::Lasso)) = (&live.chosen, live.held(), tool) {
                for s in live.sheets.iter().filter(|s| s.place == c.place) {
                    let b = ringed(s, f);
                    let mut put = |b: Bounds<Pixels>, cursor| {
                        let b = b.intersect(&s.room);
                        if b.size.width > px(0.) && b.size.height > px(0.) {
                            all.push((window.insert_hitbox(b, HitboxBehavior::Normal), cursor));
                        }
                    };
                    put(b, Cursor::Move);
                    (0..8).for_each(|n| put(Bounds::centered_at(handle_at(b, n), size(px(2. * REACH), px(2. * REACH))), HANDLES[n].1));
                }
            }
            all
        },
        move |_, boxes, window, cx| {
            for (s, what) in &shown {
                window.with_content_mask(Some(ContentMask { bounds: s.room }), |window| match what {
                    Shown::Picture(p, f) => {
                        // On whole pixels, where it is as sharp as it was drawn.
                        let whole = |v: Pixels| px((f32::from(v) * dense).round() / dense);
                        let b = s.box_of(*f);
                        let b = Bounds::new(point(whole(b.origin.x), whole(b.origin.y)), b.size);
                        let _ = window.paint_image(b, b, Corners::default(), p.clone(), 0, false);
                    }
                    Shown::Strokes(all) => all.iter().for_each(|k| paint::paint(k, |p| s.at(p), 1., s.room.origin, window)),
                });
            }
            let Some(tool) = tool else { return };
            let painted = live.clone();
            // In one layer with a ground as large as the pages, too faint to be seen: whatever the hand's ink grows to, it stays over all of them.
            window.paint_layer(|window| {
                live.borrow().sheets.iter().for_each(|s| window.paint_quad(fill(s.room, inks.accent.opacity(FAINT))));
                window.paint_live(cx, move |window, _| {
                    let live = painted.borrow();
                    live.due.set(false);
                    paint_hand(&live, tool, inks, window);
                });
            });
            // Set after, the uppermost says what the pointer looks like.
            boxes.iter().for_each(|(b, cursor)| window.set_cursor_style(cursor.style(), b));
            if on_pad {
                return;
            }
            let pages: Vec<HitboxId> = boxes.iter().map(|b| b.0.id).collect();
            let down = host.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && pages.iter().any(|p| p.is_hovered(window)) {
                    let took = down.update(cx, |v, cx| press(v, e.position, window, cx)).unwrap_or(false);
                    if took {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }
            });
            // Heard wherever the pointer goes with its button down.
            let to = host.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = to.update(cx, |v, cx| moved(v, e.position, e.pressed_button == Some(MouseButton::Left), pad::press(), window, cx));
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    let _ = host.update(cx, |v, cx| lifted(v, window, cx));
                }
            });
        },
    )
    .absolute()
    .inset_0();
    let note = ink.pad.as_ref().and_then(|_| ink.live.borrow().pad).map(|b| pad_note(b, cx));
    div().absolute().inset_0().child(hand).children(note).into_any_element()
}

/// The hand and what it holds. The same number of things for one tool and one movement, whatever they have grown to, or the window is drawn whole for it.
fn paint_hand(live: &Live, tool: Tool, inks: Inks, window: &mut Window) {
    if let (Some(c), Some(f)) = (&live.chosen, live.held()) {
        for s in live.sheets.iter().filter(|s| s.place == c.place) {
            window.with_content_mask(Some(ContentMask { bounds: s.room }), |window| {
                if matches!(live.doing, Doing::Carry { .. }) {
                    for (n, (.., stroke)) in c.of.iter().enumerate() {
                        let stroke = live.carried.as_ref().and_then(|all| all.get(n)).unwrap_or(stroke);
                        paint::paint(&stroke.put(|p| onto(p, c.frame, f)), |p| s.at(p), 1., s.room.origin, window);
                    }
                }
                let b = ringed(s, f);
                let discs: Vec<Vec<Point<Pixels>>> = (0..8).map(|n| disc(handle_at(b, n), HANDLE / 2.)).collect();
                let line = vec![b.origin, b.top_right(), b.bottom_right(), b.bottom_left()];
                lined(&[line], None, 1., inks.accent, window);
                lined(&discs, Some(white()), 1.25, inks.accent, window);
            });
        }
    }
    match &live.doing {
        Doing::Draw { place, brush, raw, zoom } => {
            let brush = live.seen.as_ref().map_or_else(|| brush.clone(), |seen| Arc::new(Brush { color: seen.color, ..(**brush).clone() }));
            let stroke = Stroke::new(brush, paint::made(raw, *zoom));
            for s in live.sheets.iter().filter(|s| s.place == *place) {
                window.with_content_mask(Some(ContentMask { bounds: s.room }), |window| paint::paint(&stroke, |p| s.at(p), 1., s.room.origin, window));
            }
        }
        Doing::Loop { place, round } => {
            for s in live.sheets.iter().filter(|s| s.place == *place) {
                let mut path = PathBuilder::stroke(px(1.5)).dash_array(&[px(5.), px(4.)]);
                let from = s.at(round[0]);
                path.move_to(from);
                if round.len() < 2 {
                    path.line_to(from + point(px(0.5), px(0.)));
                }
                round[1..].iter().for_each(|p| path.line_to(s.at(*p)));
                if let Ok(path) = path.build() {
                    window.with_content_mask(Some(ContentMask { bounds: s.room }), |window| window.paint_path(path, inks.accent));
                }
            }
        }
        _ => {}
    }
    if let (Tool::Eraser(_), Some(half)) = (tool, live.rubs) {
        let here = live.pointer.and_then(|at| Some((at, live.under(at)?)));
        // Where the pointer is on no page there is a ring too, as good as unseen, for the next to take its place.
        let Some((at, room, r, there)) = here.map(|(at, s)| (at, s.room, (half as f32 * s.scale).max(4.), 1.)).or_else(|| live.sheets.first().map(|s| (s.room.center(), s.room, 2., FAINT))) else { return };
        window.with_content_mask(Some(ContentMask { bounds: room }), |window| lined(&[disc(at, r)], Some(inks.ground.opacity(0.4 * there)), 1.25, inks.accent.opacity(there), window));
    }
}

/// So little of a color that no pixel is another for it. What is of no color at all is not painted, and what is not painted cannot be painted again.
const FAINT: f32 = 1. / 1024.;

fn disc(at: Point<Pixels>, r: f32) -> Vec<Point<Pixels>> {
    let count = (r as usize + 20).min(72);
    (0..count).map(|n| (n as f32 / count as f32 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| at + point(px(r * c), px(r * s))).collect()
}

/// Closed lines, filled and drawn round: as many paths each time, wherever they are.
fn lined(all: &[Vec<Point<Pixels>>], ground: Option<Hsla>, wide: f32, ink: Hsla, window: &mut Window) {
    let paths = ground.map(|g| (PathBuilder::fill(), g)).into_iter().chain([(PathBuilder::stroke(px(wide)), ink)]);
    for (mut path, color) in paths {
        all.iter().for_each(|line| path.add_polygon(line, true));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// While the trackpad is drawn on: where on the page it is, and how it is let go of.
fn pad_note(b: Bounds<Pixels>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    // Its place is the window's, and what holds this begins somewhere in it.
    deferred(
        anchored().position(b.origin).child(
            div().relative().w(b.size.width).h(b.size.height).rounded(px(12.)).border_1().border_color(theme.primary.opacity(0.55)).child(
                // On the line, where it covers the least of the room.
                div().absolute().bottom(px(-14.)).left_0().right_0().flex().justify_center().child(
                    h_flex()
                        .h(px(28.))
                        .px(px(12.))
                        .gap(px(7.))
                        .rounded(px(14.))
                        .bg(theme.popover)
                        .text_color(theme.popover_foreground)
                        .text_size(px(12.5))
                        .shadow(float_shadow(theme))
                        .child(Icon::default().path("icons/trackpad.svg").with_size(px(14.)).text_color(theme.muted_foreground))
                        .child(t("Press any key to exit.")),
                ),
            ),
        ),
    )
    .into_any_element()
}

// -- the hand moves -------------------------------------------------------------------------

/// What the hand did, painted at the display's next refresh and nothing else with it.
fn step(live: &Rc<RefCell<Live>>, window: &Window) {
    let due = live.borrow().due.clone();
    if !due.replace(true) {
        window.request_live_step(move |fits, window, _| {
            due.set(false);
            if !fits {
                window.refresh();
            }
        });
    }
}

/// The pen, the eraser or the lasso put on the page. Whether there was a page under it.
fn press<V: InkHost>(v: &mut V, at: Point<Pixels>, window: &mut Window, cx: &mut Context<V>) -> bool {
    let live = v.ink().live.clone();
    let Some((tool, sheet)) = v.ink().tool.zip(live.borrow().under(at)) else { return false };
    let spot = sheet.on(at);
    live.borrow_mut().pointer = Some(at);
    let doing = match tool {
        Tool::Pen(n) => {
            let Some(pen) = pens::pens().all.get(n).copied() else { return false };
            let press = pad::press();
            let mut brush = pen.brush();
            // A hand that says nothing of how hard it presses draws one width, as Office writes a mouse's strokes.
            brush.steady |= press.is_none();
            Doing::Draw { place: sheet.place, brush: Arc::new(brush), raw: vec![Raw { at: spot, press: press.unwrap_or(0.5) }], zoom: sheet.scale as f64 }
        }
        Tool::Eraser(eraser) => Doing::Rub { place: sheet.place, eraser, last: spot, now: v.ink_drawings(sheet.place), touched: Vec::new() },
        Tool::Lasso => {
            let grip = live.borrow().chosen.as_ref().filter(|c| c.place == sheet.place).and_then(|c| {
                let b = ringed(&sheet, c.frame);
                let on = (0..8).find(|n| {
                    let by = at - handle_at(b, *n);
                    f32::from(by.x).abs() <= REACH && f32::from(by.y).abs() <= REACH
                });
                on.map(Some).or(b.contains(&at).then_some(None)).map(|g| (g, c.frame))
            });
            match grip {
                Some((grip, to)) => Doing::Carry { grip, from: spot, to },
                None => {
                    live.borrow_mut().chosen = None;
                    Doing::Loop { place: sheet.place, round: vec![spot] }
                }
            }
        }
    };
    live.borrow_mut().doing = doing;
    if matches!(tool, Tool::Eraser(_)) {
        rub(v, at);
    }
    cx.notify();
    let _ = window;
    true
}

/// The eraser went on to a point. Whether anything was rubbed out.
fn rub<V: InkHost>(v: &mut V, at: Point<Pixels>) -> bool {
    let live = v.ink().live.clone();
    let mut live = live.borrow_mut();
    let Doing::Rub { place, .. } = &live.doing else { return false };
    let Some(sheet) = live.sheet(*place, at) else { return false };
    let (to, mut any) = (sheet.on(at), false);
    let Doing::Rub { eraser, last, now, touched, .. } = &mut live.doing else { return false };
    let half = eraser.half().max(4. / sheet.scale as f64);
    let from = std::mem::replace(last, to);
    // What a piece is cut between: every stroke of the page, as it is now.
    let others: Vec<Stroke> = if *eraser == Eraser::Segment { now.iter().flat_map(|d| d.strokes.iter().cloned()).collect() } else { Vec::new() };
    for d in now.iter_mut() {
        let mut left = Vec::with_capacity(d.strokes.len());
        let mut cut = false;
        for s in &d.strokes {
            let pieces = match eraser {
                Eraser::Stroke => s.touched(from, to, half).then(Vec::new),
                Eraser::Segment => s.touched(from, to, half).then(|| s.snipped(to, &others.iter().filter(|o| !Arc::ptr_eq(&o.dots, &s.dots)).cloned().collect::<Vec<_>>())),
                _ => s.rubbed(from, to, half),
            };
            match pieces {
                Some(pieces) => {
                    cut = true;
                    left.extend(pieces);
                }
                None => left.push(s.clone()),
            }
        }
        if cut {
            d.strokes = left;
            any = true;
            if !touched.contains(&d.id) {
                touched.push(d.id);
            }
        }
    }
    any
}

fn moved<V: InkHost>(v: &mut V, at: Point<Pixels>, held: bool, press: Option<f32>, window: &mut Window, cx: &mut Context<V>) {
    let live = v.ink().live.clone();
    if matches!(live.borrow().doing, Doing::Nothing) {
        let mut l = live.borrow_mut();
        let was = l.pointer.replace(at);
        // An eraser is seen where the pointer is; nothing else in the hand is seen before it is pressed.
        let seen = l.rubs.is_some() && (l.under(at).is_some() || was.is_some_and(|w| l.under(w).is_some()));
        drop(l);
        if seen {
            step(&live, window);
        }
        return;
    }
    if !held {
        return lifted(v, window, cx);
    }
    let mut whole = false;
    {
        let mut l = live.borrow_mut();
        l.pointer = Some(at);
        let on = |l: &Live, place| l.sheet(place, at).map(|s| s.on(at));
        let place = match &l.doing {
            Doing::Draw { place, .. } | Doing::Loop { place, .. } | Doing::Rub { place, .. } => Some(*place),
            Doing::Carry { .. } => l.chosen.as_ref().map(|c| c.place),
            Doing::Nothing => None,
        };
        let Some(spot) = place.and_then(|p| on(&l, p)) else { return };
        let frame = l.chosen.as_ref().map(|c| c.frame);
        match &mut l.doing {
            Doing::Draw { raw, .. } => raw.push(Raw { at: spot, press: press.unwrap_or(0.5) }),
            Doing::Loop { round, .. } => round.push(spot),
            Doing::Carry { grip, from, to } => {
                let (by, Some(frame)) = ([spot[0] - from[0], spot[1] - from[1]], frame) else { return };
                *to = match grip {
                    None => frame.moved(by),
                    Some(n) => sized(frame, *n, by),
                };
            }
            Doing::Rub { .. } => whole = true,
            Doing::Nothing => {}
        }
    }
    if whole && rub(v, at) {
        cx.notify();
    } else {
        step(&live, window);
    }
}

/// How near a drawing a stroke is that is one of it, in points of the page, and the most strokes one has.
const NEAR: f64 = 24.;
const TOGETHER: usize = 400;

/// The hand is off the page: what it did is a step.
fn lifted<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let live = v.ink().live.clone();
    let doing = std::mem::take(&mut live.borrow_mut().doing);
    match doing {
        Doing::Nothing => return,
        Doing::Draw { place, brush, raw, zoom } => {
            let stroke = Stroke::new(brush, paint::made(&raw, zoom));
            if !stroke.dots.is_empty() {
                draw(v, place, stroke, window, cx);
            }
        }
        Doing::Rub { place, now, touched, .. } => {
            let all: Vec<Change> = now.into_iter().filter(|d| touched.contains(&d.id)).map(|d| if d.strokes.is_empty() { Change::Drop(place, d.id) } else { Change::Set(d) }).collect();
            if !all.is_empty() {
                v.ink_step(Did::Erased, all, window, cx);
            }
        }
        Doing::Loop { place, round } => choose(v, place, &round, cx),
        Doing::Carry { to, .. } => {
            let chosen = live.borrow().chosen.clone();
            if let Some(c) = chosen.filter(|c| c.frame != to) {
                let mut now = c.clone();
                now.of.iter_mut().for_each(|o| o.2 = o.2.put(|p| onto(p, c.frame, to)));
                now.frame = to;
                let all = with(v, &c, |id, n, _| now.of.iter().find(|o| (o.0, o.1) == (id, n)).map(|o| o.2.clone()));
                live.borrow_mut().chosen = Some(now);
                v.ink_step(Did::Moved, all, window, cx);
            }
        }
    }
    cx.notify();
}

/// A stroke drawn: part of the drawing before it where the hand is still at that one, and else a drawing of its own.
fn draw<V: InkHost>(v: &mut V, place: Place, stroke: Stroke, window: &mut Window, cx: &mut Context<V>) {
    let before = v.ink().joins.filter(|j| j.0 == place).and_then(|(_, id)| v.ink_drawings(place).into_iter().find(|d| d.id == id));
    let near = before.filter(|d| d.strokes.len() < TOGETHER && d.frame().out(NEAR).meets(&stroke.frame()));
    let id = match near {
        Some(mut d) => {
            let id = d.id;
            d.strokes.push(stroke);
            v.ink_step(Did::Drew, vec![Change::Set(d)], window, cx);
            id
        }
        None => v.ink_step(Did::Drew, vec![Change::Put(Drawing::new(place, vec![stroke]))], window, cx),
    };
    v.ink_mut().joins = (id != 0).then_some((place, id));
}

/// The strokes most of which are inside a line drawn round them, or the one a press alone was on.
fn choose<V: InkHost>(v: &mut V, place: Place, round: &[Spot], cx: &mut Context<V>) {
    let long: f64 = round.windows(2).map(|w| far(w[0], w[1])).sum();
    let all = v.ink_drawings(place);
    let each = || all.iter().flat_map(|d| d.strokes.iter().enumerate().map(move |(n, s)| (d.id, n, s)));
    let of: Vec<(Id, usize, Stroke)> = if long < 4. {
        each().rfind(|(.., s)| s.touched(round[0], round[0], 3.)).map(|(id, n, s)| (id, n, s.clone())).into_iter().collect()
    } else {
        each().filter(|(.., s)| s.inside(round) > 0.5).map(|(id, n, s)| (id, n, s.clone())).collect()
    };
    v.ink().live.borrow_mut().chosen = Chosen::new(place, of);
    if long >= 4. {
        v.ink_lassoed(place, round, cx);
    }
}

/// The drawings that have strokes of these, each stroke of them put through `to`: another in its place, or none.
fn with<V: InkHost>(v: &V, chosen: &Chosen, to: impl Fn(Id, usize, &Stroke) -> Option<Stroke>) -> Vec<Change> {
    let all = v.ink_drawings(chosen.place).into_iter().filter(|d| chosen.of.iter().any(|o| o.0 == d.id));
    all.map(|mut d| {
        let id = d.id;
        d.strokes = d.strokes.iter().enumerate().filter_map(|(n, s)| if chosen.of.iter().any(|o| (o.0, o.1) == (id, n)) { to(id, n, s) } else { Some(s.clone()) }).collect();
        if d.strokes.is_empty() { Change::Drop(chosen.place, id) } else { Change::Set(d) }
    })
    .collect()
}

// -- what is done from outside ----------------------------------------------------------------

/// A tool taken in the hand, or put down where it is the one there: a second press does what the first undid.
pub fn take<V: InkHost>(v: &mut V, tool: Tool, window: &mut Window, cx: &mut Context<V>) {
    if v.ink().tool == Some(tool) {
        return put_down(v, cx);
    }
    match tool {
        Tool::Pen(n) => pens::change(|p| p.last = n, cx),
        Tool::Eraser(e) => pens::change(|p| p.eraser = e, cx),
        Tool::Lasso => {}
    }
    if tool == Tool::Lasso && v.ink().worded.get() {
        words::ready(languages(), cx);
    }
    let live = v.ink().live.clone();
    {
        let mut live = live.borrow_mut();
        (live.doing, live.chosen) = (Doing::Nothing, None);
    }
    let ink = v.ink_mut();
    (ink.tool, ink.joins) = (Some(tool), None);
    v.ink_ready(window, cx);
    cx.notify();
}

/// The hand is empty, and nothing is chosen.
pub fn put_down<V: InkHost>(v: &mut V, cx: &mut Context<V>) {
    {
        let ink = v.ink_mut();
        (ink.tool, ink.joins, ink.pad) = (None, None, None);
        let mut live = ink.live.borrow_mut();
        (live.doing, live.chosen, live.pad) = (Doing::Nothing, None, None);
    }
    cx.notify();
}

/// Drawing begun with the pen last used, or ended.
pub fn turn<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    if v.ink().tool.is_some() {
        return put_down(v, cx);
    }
    let all = pens::pens();
    if !all.all.is_empty() {
        take(v, Tool::Pen(all.last), window, cx);
    }
}

/// Escape: what is chosen is let go, then the tool. False where there is neither, for the host to do what Escape does there.
pub fn escape<V: InkHost>(v: &mut V, cx: &mut Context<V>) -> bool {
    let live = v.ink().live.clone();
    if !matches!(live.borrow().doing, Doing::Nothing) {
        // A movement taken back half done leaves nothing.
        live.borrow_mut().doing = Doing::Nothing;
    } else if live.borrow_mut().chosen.take().is_none() {
        if v.ink().tool.is_none() {
            return false;
        }
        put_down(v, cx);
    }
    cx.notify();
    true
}

/// A key, before the host hears it. True where it was the ink's.
pub fn key<V: InkHost>(v: &mut V, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<V>) -> bool {
    let k = &e.keystroke;
    if k.modifiers.modified() {
        return false;
    }
    match k.key.as_str() {
        "backspace" | "delete" if v.ink().chosen() => {
            delete(v, window, cx);
            true
        }
        "escape" => escape(v, cx),
        _ => false,
    }
}

/// The strokes chosen, taken out.
pub fn delete<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let chosen = v.ink().live.borrow_mut().chosen.take();
    if let Some(c) = chosen {
        let all = with(v, &c, |_, _, _| None);
        v.ink_step(Did::Deleted, all, window, cx);
        cx.notify();
    }
}

/// All the ink of a page, taken out: Office's Erase All Ink on Slide.
pub fn clear<V: InkHost>(v: &mut V, place: Place, window: &mut Window, cx: &mut Context<V>) {
    v.ink().live.borrow_mut().chosen = None;
    let all: Vec<Change> = v.ink_drawings(place).iter().map(|d| Change::Drop(place, d.id)).collect();
    if !all.is_empty() {
        v.ink_step(Did::Deleted, all, window, cx);
    }
    cx.notify();
}

/// The page most of which is seen, for what is done to a page and names none.
pub fn place_seen<V: InkHost>(v: &V) -> Option<Place> {
    let room = |s: &Sheet| f32::from(s.room.size.width) * f32::from(s.room.size.height);
    // The first of those as well seen as each other.
    v.ink_sheets().into_iter().rev().max_by(|a, b| room(a).total_cmp(&room(b))).map(|s| s.place)
}

const UNREAD: &str = crate::i18n::phrase("We couldn't recognize your ink. Please rewrite your selection and try again.");

/// Ink to Shape: each group of the strokes chosen that is a shape becomes one, and the rest stays ink.
pub fn to_shape<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let chosen = v.ink().live.borrow().chosen.clone();
    let Some(c) = chosen else { return };
    let strokes: Vec<Stroke> = c.of.iter().map(|o| o.2.clone()).collect();
    let (mut shapes, mut gone) = (Vec::new(), Vec::new());
    for group in shape::groups(&strokes) {
        if let Some(found) = shape::found(&group.iter().map(|n| strokes[*n].clone()).collect::<Vec<_>>()) {
            shapes.push(Change::Shape(c.place, found));
            gone.extend(group.iter().map(|n| (c.of[*n].0, c.of[*n].1)));
        }
    }
    if shapes.is_empty() {
        return v.ink_said(t(UNREAD).into(), cx);
    }
    let mut all = with(v, &c, |id, n, s| (!gone.contains(&(id, n))).then(|| s.clone()));
    all.retain(|a| match a {
        Change::Set(d) => gone.iter().any(|g| g.0 == d.id),
        _ => true,
    });
    all.extend(shapes);
    v.ink().live.borrow_mut().chosen = None;
    v.ink_step(Did::Shaped, all, window, cx);
    cx.notify();
}

/// The languages writing is read in, the likeliest first.
fn languages() -> Vec<String> {
    vec![crate::i18n::lang().to_string()]
}

/// Ink to Text: the strokes chosen, read, become a box of words.
pub fn to_text<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let chosen = v.ink().live.borrow().chosen.clone();
    let Some(c) = chosen.filter(|_| !v.ink().reading) else { return };
    v.ink_mut().reading = true;
    cx.notify();
    let strokes: Vec<Stroke> = c.of.iter().map(|o| o.2.clone()).collect();
    let languages = languages();
    // The first time may take a while, and that is said.
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
        let _ = this.update(cx, |v, cx| {
            if v.ink().reading {
                v.ink_said(t("Working on it…").into(), cx);
            }
        });
    })
    .detach();
    cx.spawn_in(window, async move |this, cx| {
        let read = cx.background_executor().spawn(async move { std::panic::catch_unwind(|| words::read(&strokes, &languages)).ok().flatten() }).await;
        let _ = this.update_in(cx, |v, window, cx| {
            v.ink_mut().reading = false;
            cx.notify();
            // Not what was chosen any more, and so not what was asked for.
            if !c.stands(&v.ink_drawings(c.place)) {
                return;
            }
            match read {
                Some(words) => {
                    let mut all = with(v, &c, |_, _, _| None);
                    all.push(Change::Words(c.place, words));
                    v.ink().live.borrow_mut().chosen = None;
                    v.ink_step(Did::Worded, all, window, cx);
                }
                None => v.ink_said(t(UNREAD).into(), cx),
            }
        });
    })
    .detach();
}

// -- the trackpad ---------------------------------------------------------------------------

/// Draw with Trackpad: the trackpad taken as a sheet over the page in view, or let go. With no pen in the hand the last one is taken.
pub fn turn_pad<V: InkHost>(v: &mut V, window: &mut Window, cx: &mut Context<V>) {
    if v.ink().pad.is_some() {
        return pad_over(v, cx);
    }
    if !matches!(v.ink().tool, Some(Tool::Pen(_) | Tool::Eraser(_))) {
        put_down(v, cx);
        turn(v, window, cx);
    }
    let Some(room) = pad_room(v) else { return };
    let pad = pad::take(window, cx, heard::<V>);
    let ink = v.ink_mut();
    ink.live.borrow_mut().pad = pad.as_ref().map(|_| room);
    ink.pad = pad;
    cx.notify();
}

/// Where the trackpad lies: in the middle of the page most of which is seen, as large as it can be there.
fn pad_room<V: InkHost>(v: &V) -> Option<Bounds<Pixels>> {
    let place = place_seen(v)?;
    let sheet = v.ink_sheets().into_iter().filter(|s| s.place == place).max_by(|a, b| f32::from(a.room.size.width).total_cmp(&f32::from(b.room.size.width)))?;
    let (w, h) = (f32::from(sheet.room.size.width), f32::from(sheet.room.size.height));
    let tall = (h * 0.86).min(w * 0.94 / pad::SHAPE).max(1.);
    Some(Bounds::centered_at(sheet.room.center(), size(px(tall * pad::SHAPE), px(tall))))
}

fn pad_over<V: InkHost>(v: &mut V, cx: &mut Context<V>) {
    let ink = v.ink_mut();
    ink.pad = None;
    ink.live.borrow_mut().pad = None;
    cx.notify();
}

/// What the trackpad says.
fn heard<V: InkHost>(v: &mut V, said: Fingers, _: Instant, window: &mut Window, cx: &mut Context<V>) {
    match said {
        Fingers::Key => {
            lifted(v, window, cx);
            pad_over(v, cx);
        }
        Fingers::Finger(f) => {
            let live = v.ink().live.clone();
            let Some(b) = live.borrow().pad else { return };
            let (x, y) = pad::on(f, (f32::from(b.size.width), f32::from(b.size.height)));
            let at = b.origin + point(px(x), px(y));
            let begun = !matches!(live.borrow().doing, Doing::Nothing);
            if begun {
                moved(v, at, true, None, window, cx);
            } else if f.down {
                press(v, at, window, cx);
            }
            if !f.down {
                lifted(v, window, cx);
            }
        }
    }
}

// -- a pen's card -----------------------------------------------------------------------------

/// The card of a pen's color and thickness, dropped from under what opened it, or put away where it is out for the same pen.
pub fn open_card<V: InkHost>(v: &mut V, pen: usize, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<V>) {
    if v.ink().card.is_none() {
        let card = cx.new(|cx| PenCard::new(window, cx));
        let heard = cx.subscribe(&card, |v: &mut V, _, e: &CardEvent, cx| {
            match e {
                CardEvent::Changed => {}
                // The pen in the hand may have been this one, or stands a place nearer now.
                CardEvent::Removed(at) => match v.ink().tool {
                    Some(Tool::Pen(n)) if n == *at => put_down(v, cx),
                    Some(Tool::Pen(n)) if n > *at => v.ink_mut().tool = Some(Tool::Pen(n - 1)),
                    _ => {}
                },
            }
            cx.notify();
        });
        v.ink_mut().card = Some((card, heard));
    }
    if let Some((card, _)) = &v.ink().card {
        card.clone().update(cx, |c, cx| c.turn(pen, under, window, cx));
    }
}

/// The card, for the host to draw over its window with its other cards, and whether it is out.
pub fn card<V: InkHost>(v: &V, cx: &App) -> (Option<AnyElement>, bool) {
    let Some((card, _)) = &v.ink().card else { return (None, false) };
    (Some(card.clone().into_any_element()), card.read(cx).is_out())
}

/// Whether a pen is of a kind that marks what is under it.
pub fn marks(tool: Option<Tool>) -> bool {
    matches!(tool, Some(Tool::Pen(n)) if pens::pens().all.get(n).is_some_and(|p| p.kind == Kind::Highlighter))
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size, Bounds};

    use super::{sized, Frame, Sheet};

    #[test]
    fn a_corner_keeps_the_shape_and_a_side_does_not() {
        let was = Frame::new(0., 0., 100., 50.);
        assert_eq!(sized(was, 4, [100., 0.]), Frame::new(0., 0., 200., 100.));
        assert_eq!(sized(was, 0, [-100., 0.]), Frame::new(-100., -50., 100., 50.));
        assert_eq!(sized(was, 3, [20., 90.]), Frame::new(0., 0., 120., 50.));
        assert_eq!(sized(was, 7, [500., 0.]), Frame::new(97., 0., 100., 50.));
        // A line that lies has no height to draw larger, and keeps none.
        let line = Frame::new(0., 10., 100., 10.);
        assert_eq!(sized(line, 3, [50., 0.]), Frame::new(0., 10., 150., 10.));
    }

    #[test]
    fn a_place_on_the_page_and_in_the_window_are_one() {
        let s = Sheet { place: 1, corner: point(px(100.), px(-40.)), scale: 1.5, room: Bounds::new(point(px(0.), px(0.)), size(px(500.), px(500.))) };
        let at = point(px(250.), px(110.));
        assert_eq!(s.on(at), [100., 100.]);
        assert_eq!(s.at([100., 100.]), at);
    }
}
