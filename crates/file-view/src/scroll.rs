//! A scroll gesture belongs to the scroller it began in, its momentum
//! included, wherever the pointer is carried, and stops at that
//! scroller's edge.
//!
//! macOS goes on sending wheel events after the finger lifts, addressed
//! to wherever the pointer is by then, and gpui hands each to the
//! scroller under it. A momentum event is only `Moved`, so a flick in one
//! list followed by a move onto another scrolled the second. The router
//! runs in the capture phase, before any scroller: the scroller under the
//! pointer when a gesture begins (its `Started` phase, or the first event
//! after a short gap, since a mouse wheel sends no phases) owns it, and
//! every event of the gesture is applied to the owner, held to its ends,
//! and stopped.
//!
//! Every scroller that goes up and down names itself as it is drawn
//! (`name`). One that does not leaks: a flick in it scrolls whatever the
//! pointer reaches next. A strip that goes sideways on its own (the tabs)
//! is not named.
//!
//! What goes sideways inside a scroller that goes up and down (a table
//! wider than its page) says so as it is painted (the toolkit's
//! `scroll::name_side`), or it never hears the wheel: the page owns every
//! gesture over it, and moves up and down alone. It owns a gesture that
//! begins more across than down, and one that begins down it is the page's.
//!
//! A place that scrolls by a count of its own and not by a handle (a
//! terminal's rows back, a code editor that keeps its own offset) names
//! itself too, by where it is and what moves it (`name_own`), and owns a
//! gesture begun over it the same way: while the pointer stays on it the
//! wheel is its own listener's; carried off it, each event is handed to
//! what moves it (`Route::Give`) and nothing else hears it.
//!
//! ⌘ and the wheel zooms what names itself with a zoom (`name_zoom`), or
//! scrolls by its own count and hears ⌘ itself. The router says which, since
//! it hears the wheel first: a page's own listener never heard it, and ⌘ and
//! the wheel scrolled a Word document. A gesture is a zoom or a scroll from
//! its first event to its last, whatever becomes of the key.
//!
//! Whose a gesture is over such a place is told from its first few points
//! together (`SURE`), held back until then and given to its owner whole: a
//! hand going down begins with an event that leans across often enough, and
//! told from that one alone the page did not move at all.
//!
//! While something stands over the window (a menu, a card, a list a tool
//! drops), nothing under it scrolls, up and down or sideways: it says so as
//! it is drawn (`over`) and names its own scrollers with `name_over`, and the
//! wheel goes to those, or to what else is on the card, or nowhere.
//!
//! A gesture begun over nothing that scrolls (a toolbar, a margin) moves
//! no named scroller it is carried onto. What is not named (a sideways
//! strip) still has the events over it.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{canvas, div, point, px, AnyElement, App, Bounds, DispatchPhase, Div, EntityId, HitboxBehavior, IntoElement, ParentElement as _, Pixels, Point, ScrollDelta, ScrollHandle, ScrollEvent, Styled as _, TouchPhase, Window};

/// A wheel event this long after the previous one begins a new gesture.
const GAP: Duration = Duration::from_millis(150);

/// How far a gesture goes before it is told whose it is, where it may be a
/// page's or a sideways place's inside it.
const SURE: Pixels = px(4.);

/// What moves a place that scrolls by itself, given a wheel's event.
pub type Wheel = Rc<dyn Fn(&ScrollEvent, &mut Window, &mut App)>;

/// A scroller as the router knows it: a handle it moves itself, a place
/// that scrolls by its own count, where it was last laid out. A handle that
/// zooms may be wider than its room, and goes both ways.
#[derive(Clone)]
enum Scroller {
    Handle(ScrollHandle, Option<Wheel>),
    Own(Rc<Cell<Bounds<Pixels>>>, Wheel, bool),
    Inner(Inner),
}

/// A place that scrolls inside another scroller's page, a file in a frame in a
/// note: what of it is seen, what moves it, whether it has anything left to
/// scroll the way a gesture goes, and whether ⌘ and the wheel zooms it. One at
/// its end leaves a gesture begun over it to the page.
#[derive(Clone)]
pub struct Inner {
    pub seen: Bounds<Pixels>,
    pub wheel: Wheel,
    pub left: Rc<dyn Fn(Point<Pixels>, &Bounds<Pixels>) -> bool>,
    pub zooms: bool,
}

impl Inner {
    /// One moved by a handle: words in a frame.
    pub fn of(handle: &ScrollHandle, seen: Bounds<Pixels>) -> Self {
        let (to, of) = (handle.clone(), handle.clone());
        Inner {
            seen,
            wheel: Rc::new(move |e, _, _| {
                let (at, most) = (to.offset(), to.max_offset());
                to.set_offset(point(at.x, (at.y + e.delta.pixel_delta(px(20.)).y).clamp(-most.y.max(px(0.)), px(0.))));
            }),
            left: Rc::new(move |delta, _| if delta.y > px(0.) { of.offset().y < px(-0.5) } else { -of.offset().y < of.max_offset().y - px(0.5) }),
            zooms: false,
        }
    }
}

impl Scroller {
    fn contains(&self, at: &gpui::Point<Pixels>) -> bool {
        match self {
            Scroller::Handle(h, _) => h.bounds().contains(at),
            Scroller::Own(b, ..) => b.get().contains(at),
            Scroller::Inner(i) => i.seen.contains(at),
        }
    }

    /// Whether it has anything to scroll that way: a place of its own always
    /// may, and only one inside a page is asked which.
    fn scrolls(&self, gone: Point<Pixels>) -> bool {
        match self {
            Scroller::Handle(h, zoom) => h.max_offset().y > px(0.) || zoom.is_some() && h.max_offset().x > px(0.),
            Scroller::Own(..) => true,
            Scroller::Inner(i) => (i.left)(gone, &i.seen),
        }
    }

    /// Whether ⌘ and the wheel zooms it.
    fn zooms(&self) -> bool {
        matches!(self, Scroller::Own(_, _, true) | Scroller::Handle(_, Some(_)) | Scroller::Inner(Inner { zooms: true, .. }))
    }
}

/// Who a gesture belongs to: nobody yet, nothing that scrolls, a scroller,
/// or what goes sideways alone inside one.
#[derive(Clone, Default)]
enum Owner {
    #[default]
    None,
    Nowhere,
    Some(Scroller),
    Side(Wheel),
}

/// What the router did with an event: let it go on to what is under the
/// pointer, stopped it, or gives it to what moves a place that scrolls by
/// itself, or zooms one, with ⌘ taken off it where the gesture began without.
pub enum Route {
    Pass,
    Stop,
    Give(Wheel, bool),
}

#[derive(Default)]
pub struct Scrollers {
    /// The scrollers drawn in the last frame, in the order drawn: the last
    /// is on top.
    live: RefCell<Vec<Scroller>>,
    /// Those of what stands over the window, and whether anything does.
    over: RefCell<Vec<Scroller>>,
    covered: Cell<bool>,
    /// Who the gesture under way belongs to, and whether that stands over
    /// the window.
    owner: RefCell<Owner>,
    owner_over: Cell<bool>,
    /// The gesture under way began with ⌘ held, over what it zooms.
    zoom: Cell<bool>,
    /// Whose it is is not told yet: a touch may begin with events that
    /// carry no travel, or too little to say.
    still: Cell<bool>,
    /// How far it has gone while that was not told, and what of it its owner
    /// is still to be given.
    gone: Cell<Point<Pixels>>,
    owed: Cell<Point<Pixels>>,
    last: Cell<Option<Instant>>,
    /// The scroller a finger pulls past its end (`touch.rs`).
    pub stretches: crate::touch::Stretches,
}

impl Scrollers {
    /// At the start of a view's draw: the scrollers it names are this
    /// draw's.
    pub fn begin(&self) {
        self.live.borrow_mut().clear();
        self.over.borrow_mut().clear();
        self.covered.set(false);
    }

    /// A scroller drawn now.
    pub fn name(&self, handle: &ScrollHandle) {
        self.live.borrow_mut().push(Scroller::Handle(handle.clone(), None));
    }

    /// A scroller drawn now that ⌘ and the wheel zooms, by `zoom`.
    pub fn name_zoom(&self, handle: &ScrollHandle, zoom: Wheel) {
        self.live.borrow_mut().push(Scroller::Handle(handle.clone(), Some(zoom)));
    }

    /// A place drawn now that scrolls by a count of its own: where it is
    /// (set as it is laid out) and what moves it.
    pub fn name_own(&self, bounds: Rc<Cell<Bounds<Pixels>>>, wheel: Wheel) {
        self.live.borrow_mut().push(Scroller::Own(bounds, wheel, false));
    }

    /// The same, whose own listener zooms it at ⌘ and the wheel.
    pub fn name_own_zoom(&self, bounds: Rc<Cell<Bounds<Pixels>>>, wheel: Wheel) {
        self.live.borrow_mut().push(Scroller::Own(bounds, wheel, true));
    }

    /// One drawn now inside a page that scrolls. Said as it is painted, once
    /// where it stands is known, and after the page it is in.
    pub fn name_inner(&self, inner: Inner) {
        self.live.borrow_mut().push(Scroller::Inner(inner));
    }

    /// Something stands over the window in this draw: what is under it does
    /// not scroll.
    pub fn over(&self) {
        self.covered.set(true);
    }

    /// A scroller of what stands over the window.
    pub fn name_over(&self, handle: &ScrollHandle) {
        self.covered.set(true);
        self.over.borrow_mut().push(Scroller::Handle(handle.clone(), None));
    }

    /// What of a gesture was held back until its owner was known, to be
    /// added to the event its owner is given now.
    fn owed(&self) -> Point<Pixels> {
        self.owed.take()
    }

    /// One wheel event, in the capture phase: what to do with it. `side` is
    /// what goes sideways alone under the pointer, and `on_card` whether the
    /// pointer is on something that takes it from all that is under it.
    pub fn route(&self, e: &ScrollEvent, side: Option<Wheel>, on_card: bool) -> Route {
        let now = Instant::now();
        let since = self.last.get().map(|at| now.duration_since(at));
        let fresh = since.is_none_or(|since| since > GAP);
        self.last.set(Some(now));
        self.stretches.hear(e);
        self.owed.set(Point::default());
        let begins = match e.touch_phase {
            TouchPhase::Started => true,
            TouchPhase::Moved => fresh,
            TouchPhase::Ended | TouchPhase::Cancelled => false,
        };
        let covered = self.covered.get();
        let side = side.filter(|_| !covered);
        let list = if covered { self.over.borrow().clone() } else { self.live.borrow().clone() };
        let delta = e.delta.pixel_delta(px(20.));
        if begins {
            // A slow hand's first points are a gesture's all the same, though
            // each comes a while after the last.
            let slow = self.still.get() && e.touch_phase == TouchPhase::Moved && since.is_some_and(|since| since < Duration::from_secs(1));
            if !slow {
                self.gone.set(Point::default());
            }
            self.still.set(true);
            self.zoom.set(false);
            *self.owner.borrow_mut() = Owner::None;
        }
        let gone = self.gone.get() + delta;
        let mut told = false;
        if self.still.get() && gone != Point::default() {
            let held = command(&e.modifiers);
            let ends = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
            if side.is_some() && !held && !ends && e.delta.precise() && gone.x.abs().max(gone.y.abs()) < SURE {
                self.gone.set(gone);
                return Route::Stop;
            }
            told = true;
            self.still.set(false);
            self.gone.set(Point::default());
            self.owed.set(gone - delta);
            let across = gone.x.abs() > gone.y.abs();
            // The top scroller under the pointer with something to scroll,
            // or to zoom: a page that fits its room scrolls nowhere.
            let under = list.iter().rev().find(|s| s.contains(&e.position) && (s.scrolls(gone) || held && s.zooms())).cloned();
            self.zoom.set(held && under.as_ref().is_some_and(Scroller::zooms));
            self.owner_over.set(covered);
            *self.owner.borrow_mut() = match side.filter(|_| across && !self.zoom.get()) {
                Some(wheel) => Owner::Side(wheel),
                None => under.map_or(Owner::Nowhere, Owner::Some),
            };
        }
        // A gesture begun under what now stands over the window ends there.
        if covered && !self.owner_over.get() {
            self.zoom.set(false);
            *self.owner.borrow_mut() = Owner::None;
        }
        let owner = self.owner.borrow().clone();
        // What a gesture is stays what it began as: ⌘ let go while a zoom's
        // momentum runs does not send the page off, and ⌘ pressed for
        // something else while a page still runs does not zoom it.
        if self.zoom.get() {
            return match owner {
                _ if !command(&e.modifiers) => Route::Stop,
                Owner::Some(Scroller::Handle(_, Some(zoom))) => Route::Give(zoom, true),
                Owner::Some(Scroller::Inner(i)) => Route::Give(i.wheel, true),
                Owner::Some(Scroller::Own(bounds, wheel, _)) if !bounds.get().contains(&e.position) => Route::Give(wheel, true),
                _ => Route::Pass,
            };
        }
        match owner {
            Owner::None if covered && !on_card => Route::Stop,
            Owner::None => Route::Pass,
            // Begun over nothing that scrolls: it moves no scroller it is
            // carried onto, and what is not named has it.
            Owner::Nowhere => {
                if covered && !on_card || list.iter().any(|s| s.contains(&e.position)) {
                    Route::Stop
                } else {
                    Route::Pass
                }
            }
            Owner::Some(Scroller::Own(bounds, wheel, _)) => {
                if bounds.get().contains(&e.position) && !command(&e.modifiers) {
                    Route::Pass
                } else {
                    Route::Give(wheel, false)
                }
            }
            Owner::Some(Scroller::Inner(i)) => Route::Give(i.wheel, false),
            // Wherever the pointer is by now: it is what the gesture began on.
            Owner::Side(wheel) => Route::Give(wheel, false),
            Owner::Some(Scroller::Handle(owner, zoom)) => {
                let delta = delta + self.owed();
                let (at, most) = (owner.offset(), owner.max_offset());
                // A scroll down the page that leans a little stays down it.
                let dx = if zoom.is_none() || delta.x.abs() < delta.y.abs() * 0.35 { px(0.) } else { delta.x };
                let dy = if e.source == gpui::ScrollSource::Touch { self.stretches.pull(&owner, at.y, delta.y, told) } else { delta.y };
                let x = if dx == px(0.) { at.x } else { (at.x + dx).clamp(-most.x, px(0.)) };
                let to = point(x, (at.y + dy).clamp(-most.y, px(0.)));
                owner.set_offset(to);
                self.stretches.moved(delta, at, to);
                Route::Stop
            }
        }
    }

    /// Whether a touch at `at` is in the scroller the gesture routed last belongs
    /// to: one that lands while a fling still goes stops the fling when it is,
    /// and is a press of its own when it is not.
    pub fn owned_at(&self, at: &Point<Pixels>) -> bool {
        matches!(&*self.owner.borrow(), Owner::Some(s) if s.contains(at))
    }

    /// Whether the gesture routed last began over nothing that scrolls.
    pub fn nowhere(&self) -> bool {
        matches!(&*self.owner.borrow(), Owner::Nowhere)
    }

    /// Whether something named here stands over the window.
    pub fn covers(&self) -> bool {
        self.covered.get()
    }

    /// One wheel event heard in the capture phase and done with (`route`):
    /// what `router` does with each, for a window that has a router of its
    /// own and gives this one the events over a part of it.
    pub fn hear(&self, e: &ScrollEvent, on_card: bool, view: EntityId, window: &mut Window, cx: &mut App) {
        match self.route(e, gpui_component::scroll::side_under(window, cx), on_card) {
            Route::Stop => {
                cx.stop_propagation();
                cx.notify(view);
            }
            Route::Give(wheel, zooms) => {
                cx.stop_propagation();
                let mut e = e.clone();
                let owed = self.owed();
                if owed != Point::default() {
                    e.delta = ScrollDelta::Pixels(e.delta.pixel_delta(px(20.)) + owed);
                }
                if !zooms {
                    // A scroll, whatever is held now.
                    e.modifiers = gpui::Modifiers::default();
                }
                wheel(&e, window, cx);
            }
            Route::Pass => {}
        }
    }
}

/// The router of a window, a child of its root: a raw listener in the
/// capture phase, registered at paint, before any scroller hears the wheel.
/// `view` is drawn again as what it holds is scrolled. The view calls
/// `Scrollers::begin` as it begins to draw.
pub fn router(scrollers: &Rc<Scrollers>, view: EntityId) -> impl IntoElement {
    let scrollers = scrollers.clone();
    canvas(
        // The whole window's, under everything in it: where something takes
        // the pointer from this, it takes it from every scroller too.
        |_, window, _| window.insert_hitbox(Bounds::new(Point::default(), window.viewport_size()), HitboxBehavior::Normal),
        move |_, all, window, _| {
            window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                scrollers.hear(e, !all.should_handle_scroll(window), view, window, cx);
            });
        },
    )
    .absolute()
    .size_0()
}

/// A page turned by the wheel: a slide, a month, whatever is one at a time.
/// What counts is that the wheel was turned, and never how far: one stroke is
/// one page, a flick across the trackpad and a mouse's one notch alike, with
/// all that the system sends on after the finger lifts. A list or a sheet
/// scrolls by how far, and is no business of this.
#[derive(Default)]
#[allow(dead_code)] // the studio's, for what turns by the page
pub struct Turns {
    last: Option<Instant>,
    /// A finger is down, and the stroke is its own until it lifts.
    down: bool,
    /// The stroke has turned its page, or goes a way that turns none.
    done: bool,
    /// How far it has gone while its way is not told.
    gone: Point<Pixels>,
}

#[allow(dead_code)]
impl Turns {
    /// One wheel event: the page to go to, if this is what turns it, 1 the
    /// next and -1 the one before. `across` is whether a stroke sideways
    /// turns it too.
    pub fn hear(&mut self, e: &ScrollEvent, across: bool) -> Option<i32> {
        self.hear_at(e, across, Instant::now())
    }

    fn hear_at(&mut self, e: &ScrollEvent, across: bool, now: Instant) -> Option<i32> {
        let apart = self.last.replace(now).is_none_or(|at| now.saturating_duration_since(at) > GAP);
        match e.touch_phase {
            TouchPhase::Started => (self.down, self.done, self.gone) = (true, false, Point::default()),
            // What comes after belongs to the stroke: it runs on by itself.
            TouchPhase::Ended | TouchPhase::Cancelled => self.down = false,
            // A mouse says neither, and a finger may rest on its way.
            TouchPhase::Moved if apart && !self.down => (self.done, self.gone) = (false, Point::default()),
            TouchPhase::Moved => {}
        }
        if self.done {
            return None;
        }
        // A finger's first point says nothing of which way it goes; one that
        // lifts before the second meant it all the same.
        const TOLD: Pixels = px(2.);
        self.gone += e.delta.pixel_delta(px(20.));
        let (x, y) = (self.gone.x, self.gone.y);
        let least = if matches!(e.touch_phase, TouchPhase::Ended) { px(0.) } else { TOLD };
        if x.abs().max(y.abs()) <= least {
            return None;
        }
        self.done = true;
        let sideways = x.abs() > y.abs();
        if sideways && !across {
            return None;
        }
        Some(if if sideways { x } else { y } < px(0.) { 1 } else { -1 })
    }
}

/// Which of a list's `len` rows, each `each` high from one to the next, are
/// in sight or a row past it, `lead` down in what `handle` scrolls: only
/// these are built, with room for the rest above and below (`rows_in_sight`).
/// A row built is its closures, its strings and its words shaped, at every
/// draw: a commit of 4,920 files took 190 ms a draw for the thirty rows
/// anyone saw. The scroller holds a wheel turned past the end only as it is
/// laid out, so the place is held to the list here, or a frame came up empty.
#[allow(dead_code)] // the studio's, for a list that grows with use
pub fn sight(handle: &ScrollHandle, lead: f32, each: f32, len: usize) -> Range<usize> {
    let room = f32::from(handle.bounds().size.height);
    // Before the first layout nothing is known of the room.
    sight_of(-f32::from(handle.offset().y), if room > 0. { room } else { 1600. }, lead, each, len)
}

fn sight_of(at: f32, room: f32, lead: f32, each: f32, len: usize) -> Range<usize> {
    let at = (at.min(lead + len as f32 * each - room) - lead).max(0.);
    let first = ((at / each) as usize).saturating_sub(1).min(len);
    first..(((at + room) / each).ceil() as usize + 1).clamp(first, len)
}

/// A list's rows as `sight` has them: those in sight made by `row`, in a
/// column as tall as all `len` of them, `gap` between two.
#[allow(dead_code)] // the studio's, for a list that grows with use
pub fn rows_in_sight(handle: &ScrollHandle, lead: f32, each: f32, gap: f32, len: usize, mut row: impl FnMut(usize) -> AnyElement) -> Div {
    let seen = sight(handle, lead, each, len);
    let tall = (len as f32 * each - gap).max(0.);
    let mut col = div().relative().flex_shrink_0().w_full().h(px(tall)).flex().flex_col().gap(px(gap)).pt(px(seen.start as f32 * each));
    for ix in seen {
        col = col.child(row(ix));
    }
    col
}

/// Scroll `handle` as little as brings the row `ix` of such a list into
/// view: a row out of sight is not built, so the scroller has no child to
/// be told of.
#[allow(dead_code)] // the studio's, for a list that grows with use
pub fn show_row(handle: &ScrollHandle, lead: f32, each: f32, ix: usize) {
    let (room, off) = (f32::from(handle.bounds().size.height), -f32::from(handle.offset().y));
    let (top, foot) = (lead + ix as f32 * each, lead + (ix + 1) as f32 * each);
    if top < off {
        handle.set_offset(point(handle.offset().x, px(-(top - lead).max(0.))));
    } else if room > 0. && foot > off + room {
        handle.set_offset(point(handle.offset().x, px(room - foot)));
    }
}

/// Whether ⌘ is held, which is Ctrl off a Mac.
pub fn command(held: &gpui::Modifiers) -> bool {
    if cfg!(target_os = "macos") { held.platform } else { held.control }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{size, Modifiers, ScrollDelta};

    #[test]
    fn one_stroke_turns_one_page_however_far_it_goes() {
        let from = Instant::now();
        let at = |ms: u64| from + Duration::from_millis(ms);
        let of = |phase, by: f32| ScrollEvent { delta: ScrollDelta::Pixels(point(px(0.), px(by))), touch_phase: phase, ..Default::default() };
        let mut t = Turns::default();
        use TouchPhase::{Ended, Moved, Started};
        // The least there is of one turns it, and the rest of it nothing.
        assert_eq!(t.hear_at(&of(Started, 0.), false, at(0)), None);
        assert_eq!(t.hear_at(&of(Moved, -1.), false, at(5)), None);
        assert_eq!(t.hear_at(&of(Moved, -2.), false, at(10)), Some(1));
        assert!((2..40).all(|n| t.hear_at(&of(Moved, -90.), false, at(n * 10)).is_none()));
        // A finger that rests on its way, or turns back, is the same one.
        assert_eq!(t.hear_at(&of(Moved, -90.), false, at(1400)), None);
        assert_eq!(t.hear_at(&of(Moved, 90.), false, at(1410)), None);
        assert_eq!(t.hear_at(&of(Ended, 0.), false, at(1420)), None);
        // It runs on by itself after the finger lifts.
        assert!((0..60).all(|n| t.hear_at(&of(Moved, -40.), false, at(1430 + n * 16)).is_none()));
        // The next one, though the last still runs.
        assert_eq!(t.hear_at(&of(Started, 3.), false, at(2400)), Some(-1));
        // One so short that it is over before its way is told.
        t.hear_at(&of(Started, 0.), false, at(2600));
        assert_eq!(t.hear_at(&of(Moved, -1.), false, at(2610)), None);
        assert_eq!(t.hear_at(&of(Ended, 0.), false, at(2620)), Some(1));
        // A mouse's notches: each by itself a page, and a whirl of them one.
        let notch = |by: f32| ScrollEvent { delta: ScrollDelta::Lines(point(0., by)), ..Default::default() };
        t.hear_at(&of(Ended, 0.), false, at(2410));
        assert_eq!(t.hear_at(&notch(-1.), false, at(3000)), Some(1));
        assert_eq!(t.hear_at(&notch(-1.), false, at(3400)), Some(1));
        assert_eq!(t.hear_at(&notch(1.), false, at(3800)), Some(-1));
        assert_eq!([0, 30, 60, 90].map(|ms| t.hear_at(&notch(-3.), false, at(4200 + ms))), [Some(1), None, None, None]);
        // Sideways, only where that turns it.
        let side = ScrollEvent { delta: ScrollDelta::Pixels(point(px(-9.), px(0.))), ..Default::default() };
        assert_eq!((t.hear_at(&side, false, at(5000)), t.hear_at(&side, true, at(5400))), (None, Some(1)));
        // And one that goes sideways turns nothing by the little it strays.
        t.hear_at(&of(Started, 0.), false, at(6000));
        let strays = ScrollEvent { delta: ScrollDelta::Pixels(point(px(-9.), px(-3.))), ..Default::default() };
        assert!((1..9).all(|n| t.hear_at(&strays, false, at(6000 + n * 10)).is_none()));
    }

    fn event(cmd: bool, phase: TouchPhase) -> ScrollEvent {
        let modifiers = if cmd { Modifiers { platform: cfg!(target_os = "macos"), control: !cfg!(target_os = "macos"), ..Default::default() } } else { Modifiers::default() };
        ScrollEvent { position: point(px(50.), px(50.)), delta: ScrollDelta::Pixels(point(px(0.), px(-10.))), modifiers, touch_phase: phase, ..Default::default() }
    }

    fn over(zooms: bool) -> Scrollers {
        let all = Scrollers::default();
        let at = Rc::new(Cell::new(Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.)))));
        let nothing: Wheel = Rc::new(|_, _, _| {});
        if zooms { all.name_own_zoom(at, nothing) } else { all.name_own(at, nothing) }
        all
    }

    /// A gesture is a zoom or a scroll to its last event, whatever becomes
    /// of ⌘ on the way.
    #[test]
    fn a_gesture_stays_what_it_began_as() {
        let pages = over(true);
        assert!(matches!(pages.route(&event(true, TouchPhase::Started), None, false), Route::Pass));
        assert!(matches!(pages.route(&event(false, TouchPhase::Moved), None, false), Route::Stop));
        assert!(matches!(pages.route(&event(false, TouchPhase::Started), None, false), Route::Pass));
        assert!(matches!(pages.route(&event(true, TouchPhase::Moved), None, false), Route::Give(_, false)));
        // What does not zoom scrolls with ⌘ held.
        let code = over(false);
        assert!(matches!(code.route(&event(true, TouchPhase::Started), None, false), Route::Give(_, false)));
    }

    fn stroke(x: f32, y: f32, phase: TouchPhase) -> ScrollEvent {
        ScrollEvent { position: point(px(50.), px(50.)), delta: ScrollDelta::Pixels(point(px(x), px(y))), modifiers: Modifiers::default(), touch_phase: phase, ..Default::default() }
    }

    /// With something over the window nothing under it hears the wheel, up
    /// and down or sideways, and a gesture begun before ends there. What
    /// stands over it scrolls: a menu open, the page went from under it.
    #[test]
    fn nothing_scrolls_under_what_stands_over_the_window() {
        let page = over(false);
        let table: Wheel = Rc::new(|_, _, _| {});
        assert!(matches!(page.route(&event(false, TouchPhase::Started), None, false), Route::Pass));
        page.over();
        assert!(matches!(page.route(&event(false, TouchPhase::Moved), None, false), Route::Stop));
        assert!(matches!(page.route(&stroke(0., -9., TouchPhase::Started), None, false), Route::Stop));
        assert!(matches!(page.route(&stroke(-9., 0., TouchPhase::Started), Some(table), false), Route::Stop));
        // On the card itself it goes on to what the card holds.
        assert!(matches!(page.route(&stroke(0., -9., TouchPhase::Started), None, true), Route::Pass));
        page.begin();
        assert!(!page.covered.get());
    }

    /// A frame inside a page has a gesture begun over it while it has anything
    /// left that way, to the gesture's end; at its end the page has it.
    #[test]
    fn a_frame_at_its_end_leaves_the_gesture_to_the_page() {
        let named = |left: bool| {
            let page = over(false);
            let seen = Bounds::new(point(px(0.), px(0.)), gpui::size(px(80.), px(80.)));
            page.name_inner(Inner { seen, wheel: Rc::new(|_, _, _| {}), left: Rc::new(move |_, _| left), zooms: false });
            page
        };
        let frame = named(true);
        assert!(matches!(frame.route(&stroke(0., -9., TouchPhase::Started), None, false), Route::Give(_, false)));
        assert!(matches!(frame.route(&stroke(0., -9., TouchPhase::Moved), None, false), Route::Give(_, false)));
        assert!(matches!(named(false).route(&stroke(0., -9., TouchPhase::Started), None, false), Route::Pass));
    }

    /// Whose a stroke is is told from its first points together, and none
    /// of them is lost: a flick down that began a hair across did nothing.
    #[test]
    fn a_stroke_is_told_from_its_first_points_together() {
        let page = over(false);
        let table: Wheel = Rc::new(|_, _, _| {});
        let on = || Some(table.clone());
        assert!(matches!(page.route(&stroke(-2., -1., TouchPhase::Started), on(), false), Route::Stop));
        assert!(matches!(page.route(&stroke(0., -40., TouchPhase::Moved), on(), false), Route::Pass));
        assert_eq!(page.owed(), point(px(-2.), px(-1.)));
        assert!(matches!(page.route(&stroke(0., -40., TouchPhase::Moved), on(), false), Route::Pass));
        assert_eq!(page.owed(), Point::default());
        // And one that leans down as it begins is the table's.
        assert!(matches!(page.route(&stroke(-1., -2., TouchPhase::Started), on(), false), Route::Stop));
        assert!(matches!(page.route(&stroke(-9., 0., TouchPhase::Moved), on(), false), Route::Give(..)));
        assert_eq!(page.owed(), point(px(-1.), px(-2.)));
        // A touch let go before it is told is given all the same.
        assert!(matches!(page.route(&stroke(-3., 0., TouchPhase::Started), on(), false), Route::Stop));
        assert!(matches!(page.route(&stroke(0., 0., TouchPhase::Ended), on(), false), Route::Give(..)));
        assert_eq!(page.owed(), point(px(-3.), px(0.)));
    }

    /// A stroke across a wide table is the table's to its last event, and
    /// one down it is the page's. The page took both and moved up and down
    /// alone, so what a table hid at its right could not be reached.
    #[test]
    fn a_stroke_across_a_wide_table_is_the_tables() {
        let page = over(false);
        let table: Wheel = Rc::new(|_, _, _| {});
        let on = || Some(table.clone());
        let of_table = |r: Route| matches!(r, Route::Give(w, false) if Rc::ptr_eq(&w, &table));
        assert!(of_table(page.route(&stroke(-9., 2., TouchPhase::Started), on(), false)));
        assert!(of_table(page.route(&stroke(-1., 8., TouchPhase::Moved), on(), false)));
        // Carried off it, it is the table's still.
        assert!(of_table(page.route(&stroke(-9., 0., TouchPhase::Moved), None, false)));
        assert!(matches!(page.route(&stroke(2., -9., TouchPhase::Started), on(), false), Route::Pass));
        assert!(matches!(page.route(&stroke(-9., 0., TouchPhase::Moved), on(), false), Route::Pass));
        // A touch that begins without moving is whose its first travel says.
        assert!(matches!(page.route(&stroke(0., 0., TouchPhase::Started), on(), false), Route::Pass));
        assert!(of_table(page.route(&stroke(-9., 1., TouchPhase::Moved), on(), false)));
        // A page that zooms is zoomed with ⌘ held, whatever is under it.
        let mut held = stroke(-9., 0., TouchPhase::Started);
        held.modifiers = Modifiers { platform: cfg!(target_os = "macos"), control: !cfg!(target_os = "macos"), ..Default::default() };
        assert!(matches!(over(true).route(&held, on(), false), Route::Pass));
    }

    #[test]
    fn only_the_rows_in_sight_are_built() {
        // The top, somewhere down, the end, and a wheel turned past it.
        assert_eq!(sight_of(0., 260., 0., 26., 4920), 0..11);
        assert_eq!(sight_of(2600., 260., 0., 26., 4920), 99..111);
        let end = 4920. * 26. - 260.;
        assert_eq!(sight_of(end, 260., 0., 26., 4920), 4909..4920);
        assert_eq!(sight_of(end + 900., 260., 0., 26., 4920), 4909..4920);
        // Whatever the place, what shows is in it, and little else is.
        for at in (0..3000).map(|i| i as f32 * 1.7) {
            let seen = sight_of(at, 300., 6., 47., 200);
            let at = at.min(6. + 200. * 47. - 300.);
            assert!(seen.start as f32 * 47. + 6. <= at.max(6.) && (seen.end == 200 || seen.end as f32 * 47. + 6. >= at + 300.), "{at}: {seen:?}");
            assert!(seen.len() <= 10);
        }
        // A list shorter than its room, and none at all.
        assert_eq!(sight_of(0., 600., 0., 26., 3), 0..3);
        assert_eq!(sight_of(40., 600., 0., 26., 0), 0..0);
    }
}
