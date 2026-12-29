//! What a press drops from a control hangs from it: where the control goes, by
//! a window made wider or a row laid out anew, it goes too, in the same frame,
//! and where the control is gone, or a menu at the pointer has its window
//! changed under it, it is to be put away. (Studio addition.)
//!
//! A control has a [`mark`] in it. What opens under it keeps a [`Hung`] beside
//! the bounds or the point it opened at, asks it for where that is now
//! ([`Hung::bounds`], [`Hung::moved`]) as it is rendered, and is drawn through
//! [`Anchored::hangs`](crate::Anchored::hangs) or [`hanging`], which tie it at
//! the first drawing: nothing has to be known of the window as it opens.

use std::cell::{Cell, OnceCell};
use std::rc::{Rc, Weak};

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Position, Size, Style, Window, point, px, relative,
};

/// How many frames a window of another size is looked at for a control that
/// goes: a row that folds by a width it measured folds a frame late, and what
/// is gone from a frame is known to be with the one after. Two cards may hang
/// from one, and each counts.
const SETTLES: u8 = 4;
/// How far from a control's corner a point may be and still be the control's.
const NEAR: f32 = 14.;

/// Where a marked control was last drawn.
pub(crate) struct Spot {
    bounds: Cell<Bounds<Pixels>>,
}

/// Laid in a control, says where the control is for as long as it is drawn.
/// The control is `relative`, as the mark covers it.
pub fn mark(id: impl Into<ElementId>) -> Mark {
    Mark { id: id.into() }
}

/// See [`mark`].
pub struct Mark {
    id: ElementId,
}


impl Element for Mark {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "mark".into()))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style { position: Position::Absolute, ..Style::default() };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let Some(id) = id else { return };
        // The element's state lives as long as it is drawn, in a cached view too.
        window.with_element_state(id, |spot: Option<Rc<Spot>>, window| {
            let spot = spot.unwrap_or_else(|| {
                let spot = Rc::new(Spot { bounds: Cell::new(bounds) });
                window.marks.retain(|m| m.strong_count() > 0);
                window.marks.push(Rc::downgrade(&spot));
                spot
            });
            spot.bounds.set(bounds);
            ((), spot)
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// What a thing hangs under: a control by its bounds, or a point by a corner
/// of one.
#[derive(Clone, Copy)]
pub enum Hook {
    /// The bounds of a control, as an earlier frame said them.
    Control(Bounds<Pixels>),
    /// A point: a control's where one has a corner by it, else the pointer's.
    Point(Point<Pixels>),
}

impl From<Bounds<Pixels>> for Hook {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Hook::Control(bounds)
    }
}

impl From<Point<Pixels>> for Hook {
    fn from(at: Point<Pixels>) -> Self {
        Hook::Point(at)
    }
}

fn corners(b: Bounds<Pixels>) -> [Point<Pixels>; 4] {
    [b.bottom_left(), b.bottom_right(), b.origin, b.top_right()]
}

/// The tie, made as what hangs is first drawn.
struct Tie {
    /// The control, or none for a menu at the pointer.
    spot: Option<Weak<Spot>>,
    /// Which corner it hangs by, where that was as it was tied, and where it was last.
    corner: usize,
    from: Point<Pixels>,
    last: Cell<Point<Pixels>>,
    /// The whole of the control as it was last.
    whole: Cell<Option<Bounds<Pixels>>>,
    /// The window's size as it was tied.
    view: Size<Pixels>,
    /// It was said once that it came loose.
    loose: Cell<bool>,
    /// The window's size as it was last drawn, and how many frames more are asked for after another.
    drawn: Cell<Size<Pixels>>,
    due: Cell<u8>,
}

impl Tie {
    fn new(hook: Hook, window: &Window) -> Self {
        let off = |a: Point<Pixels>, b: Point<Pixels>| f32::from(a.x - b.x).abs().max(f32::from(a.y - b.y).abs());
        let live = || window.marks.iter().rev().filter_map(|m| Some((m, corners(m.upgrade()?.bounds.get()))));
        let found = match hook {
            Hook::Control(b) => live().find(|(_, at)| at.iter().zip(corners(b)).all(|(a, b)| off(*a, b) < 0.5)).map(|(m, at)| (m, 0, at[0])),
            Hook::Point(p) => live().flat_map(|(m, at)| (0..4).map(move |ix| (m, ix, at[ix]))).filter(|(.., at)| off(*at, p) <= NEAR).min_by(|a, b| off(a.2, p).total_cmp(&off(b.2, p))),
        };
        let (spot, corner, from) = match (found, hook) {
            (Some((m, corner, from)), _) => (Some(m.clone()), corner, from),
            (None, Hook::Control(b)) => (None, 0, b.bottom_left()),
            (None, Hook::Point(p)) => (None, 0, p),
        };
        Self { spot, corner, from, last: Cell::new(from), whole: Cell::new(None), view: window.viewport_size(), loose: Cell::new(false), drawn: Cell::new(window.viewport_size()), due: Cell::new(0) }
    }

    /// The control where it is, or where it was last: a card on its way out fades there once the control is gone.
    fn control(&self) -> Option<Bounds<Pixels>> {
        if let Some(spot) = self.spot.as_ref().and_then(Weak::upgrade) {
            self.whole.set(Some(spot.bounds.get()));
        }
        self.whole.get()
    }

    fn now(&self) -> Point<Pixels> {
        if let Some(b) = self.control() {
            self.last.set(corners(b)[self.corner]);
        }
        self.last.get()
    }

    fn holds(&self, window: &Window) -> bool {
        match &self.spot {
            Some(spot) => spot.strong_count() > 0,
            None => {
                let now = window.viewport_size();
                f32::from(now.width - self.view.width).abs() < 0.5 && f32::from(now.height - self.view.height).abs() < 0.5
            }
        }
    }
}

/// Kept by what opened, new each time it opens. See the head of this file.
#[derive(Clone, Default)]
pub struct Hung(Rc<OnceCell<Tie>>);

impl Hung {
    /// Where the control is now that was at `was` as this opened.
    pub fn bounds(&self, was: Bounds<Pixels>) -> Bounds<Pixels> {
        self.0.get().and_then(Tie::control).unwrap_or(was)
    }

    /// Where a place is now that was said as this opened.
    pub fn moved(&self, at: Point<Pixels>) -> Point<Pixels> {
        self.0.get().map_or(at, |tie| at + (tie.now() - tie.from))
    }
}

type Loose = Rc<dyn Fn(&mut Window, &mut App)>;

/// What an element hangs from, with where that was as the element was made: by
/// its layout the control may be elsewhere.
pub(crate) struct Hanging {
    hung: Hung,
    hook: Hook,
    seen: Option<Point<Pixels>>,
    loose: Option<Loose>,
}

impl Hanging {
    pub(crate) fn new(hung: &Hung, hook: Hook, loose: Option<Loose>) -> Self {
        Self { seen: hung.0.get().map(Tie::now), hung: hung.clone(), hook, loose }
    }

    /// How far the control has gone since the element was made. Where it has,
    /// or the window is another size, one more frame is asked for: what was
    /// measured by the control was measured by where it had been, and it may
    /// be drawn no more.
    pub(crate) fn since(&self, window: &mut Window, cx: &mut App) -> Point<Pixels> {
        let tie = self.hung.0.get_or_init(|| Tie::new(self.hook, window));
        let still = point(px(0.), px(0.));
        let by = self.seen.map_or(still, |seen| tie.now() - seen);
        let view = window.viewport_size();
        if tie.drawn.replace(view) != view {
            tie.due.set(SETTLES);
        }
        let due = tie.due.get();
        if by != still || due > 0 {
            tie.due.set(due.saturating_sub(1));
            window.on_next_frame(|window, _| window.refresh());
        }
        if let Some(loose) = self.loose.as_ref().filter(|_| !tie.holds(window) && !tie.loose.replace(true)) {
            let loose = loose.clone();
            window.defer(cx, move |window, cx| loose(window, cx));
        }
        by
    }
}

/// `child`, placed by where its control was as it was made, and drawn by where
/// it is. [`Anchored::hangs`](crate::Anchored::hangs) for one that is anchored.
pub fn hanging(hung: &Hung, hook: impl Into<Hook>, loose: impl Fn(&mut Window, &mut App) + 'static, child: impl IntoElement) -> HangingElement {
    HangingElement { hanging: Hanging::new(hung, hook.into(), Some(Rc::new(loose))), child: child.into_any_element() }
}

/// See [`hanging`].
pub struct HangingElement {
    hanging: Hanging,
    child: AnyElement,
}

impl Element for HangingElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let by = self.hanging.since(window, cx);
        window.with_element_offset(by, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, InteractiveElement as _, ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, anchored, div, size};

    /// A control at `x`, and a card from it.
    struct Row {
        x: f32,
        shows: bool,
        open: Option<(Hook, Hung)>,
    }

    impl Render for Row {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let this = cx.weak_entity();
            let card = self.open.as_ref().map(|(hook, hung)| {
                let at = match hook {
                    Hook::Control(was) => hung.bounds(*was).bottom_left(),
                    Hook::Point(at) => hung.moved(*at),
                };
                let card = div().debug_selector(|| "card".into()).w(px(50.)).h(px(20.));
                anchored().position(at).hangs(hung, *hook, move |_, cx| drop(this.update(cx, |row, cx| { row.open = None; cx.notify() }))).child(card)
            });
            let control = self.shows.then(|| div().absolute().left(px(self.x)).top(px(10.)).w(px(40.)).h(px(20.)).debug_selector(|| "control".into()).child(mark("control")));
            div().size_full().children(control).children(card)
        }
    }

    fn change(row: &crate::Entity<Row>, cx: &mut VisualTestContext, does: impl FnOnce(&mut Row)) {
        row.update(cx, |row, cx| {
            does(row);
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[crate::test]
    fn a_card_goes_where_its_control_goes_and_goes_away_with_it(cx: &mut TestAppContext) {
        let (row, cx) = cx.add_window_view(|_, _| Row { x: 100., shows: true, open: None });
        cx.run_until_parked();
        let at = cx.debug_bounds("control").unwrap();
        change(&row, cx, |row| row.open = Some((at.into(), Hung::default())));
        assert_eq!(cx.debug_bounds("card").unwrap().origin, at.bottom_left());
        change(&row, cx, |row| row.x = 260.);
        assert_eq!(cx.debug_bounds("card").unwrap().origin, point(px(260.), px(30.)));
        // Its control gone, it is still told of where that was last.
        let hung = row.read_with(cx, |row, _| row.open.as_ref().unwrap().1.clone());
        // The window's size is nothing to it while its control is there.
        cx.simulate_resize(size(px(500.), px(400.)));
        cx.run_until_parked();
        row.read_with(cx, |row, _| assert!(row.open.is_some()));
        change(&row, cx, |row| row.shows = false);
        change(&row, cx, |_| ());
        row.read_with(cx, |row, _| assert!(row.open.is_none()));
        assert_eq!(hung.bounds(at).origin, point(px(260.), px(10.)));
    }

    #[crate::test]
    fn a_point_by_a_corner_is_the_controls_and_another_the_windows(cx: &mut TestAppContext) {
        let (row, cx) = cx.add_window_view(|_, _| Row { x: 100., shows: true, open: None });
        cx.run_until_parked();
        change(&row, cx, |row| row.open = Some((point(px(100.), px(36.)).into(), Hung::default())));
        change(&row, cx, |row| row.x = 150.);
        assert_eq!(cx.debug_bounds("card").unwrap().origin, point(px(150.), px(36.)));
        // At the pointer it stays where it is, until the window changes.
        change(&row, cx, |row| row.open = Some((point(px(300.), px(200.)).into(), Hung::default())));
        change(&row, cx, |row| row.x = 100.);
        assert_eq!(cx.debug_bounds("card").unwrap().origin, point(px(300.), px(200.)));
        cx.simulate_resize(size(px(500.), px(400.)));
        cx.run_until_parked();
        row.read_with(cx, |row, _| assert!(row.open.is_none()));
    }
}
