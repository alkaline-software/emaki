//! What moves by itself in a window that is otherwise at rest. (Studio addition.)
//!
//! A mark that turns while something works changes a few of the window's
//! primitives and nothing else, and a window drawn again for it is laid out
//! and painted whole, thirty times a second for as long as the work takes. A
//! `Live` is painted as any element is when the window is drawn, and between
//! draws `Window::request_live_step` makes it again by itself, in the room it
//! was given, and puts what it paints in the place of what it painted before.

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};
use std::{panic, rc::Rc};

/// An element made by `build`, and made again by it at each live step
/// (`Window::request_live_step`). What it makes is of one shape and size
/// whenever it is asked: turned, faded or moved a little, never more or less
/// of it. It takes no press and keeps no state of its own: only what it
/// paints is taken from a step.
pub fn live<E: IntoElement>(build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Live {
    Live {
        build: Rc::new(move |window, cx| build(window, cx).into_any_element()),
    }
}

/// See [`live`].
pub struct Live {
    build: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

impl Element for Live {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut element = (self.build)(window, cx);
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let build = self.build.clone();
        window.paint_live_with(
            cx,
            |window, cx| element.paint(window, cx),
            move |window, cx| {
                let mut element = build(window, cx);
                window.with_prepaint_phase(|window| {
                    element.layout_as_root(bounds.size.into(), window, cx);
                    element.prepaint_at(bounds.origin, window, cx);
                });
                element.paint(window, cx);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppContext as _, Context, Entity, ParentElement as _, Render, RequestFrameOptions, Styled as _,
        StyleRefinement, TestAppContext, canvas, div, fill, px, rgb,
    };
    use std::cell::Cell;

    /// A box with something live in it, over one and under another, kept by
    /// the window between frames.
    struct Kept {
        phase: Rc<Cell<f32>>,
        drawn: Rc<Cell<usize>>,
        shape: Rc<Cell<bool>>,
    }

    impl Render for Kept {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            let (phase, shape, by_paint) = (self.phase.clone(), self.shape.clone(), self.phase.clone());
            div()
                .size_full()
                .bg(rgb(0xff0000))
                .child(live(move |_, _| {
                    let mark = div()
                        .size(px(10.))
                        .bg(rgb(0x00ff00))
                        .opacity(phase.get());
                    if shape.get() { mark.child(div().size(px(4.)).bg(rgb(0xffffff))) } else { mark }
                }))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, cx| {
                            let phase = by_paint.clone();
                            window.paint_live(cx, move |window, _| {
                                let mut at = bounds;
                                at.origin.x += px(phase.get() * 5.);
                                window.paint_quad(fill(at, rgb(0x0000ff)));
                            });
                        },
                    )
                    .size(px(6.)),
                )
                .child(div().size(px(20.)).bg(rgb(0xffff00)))
        }
    }

    struct Root {
        kept: Entity<Kept>,
        lead: usize,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // More or less before the kept view, so what is live in it stands
            // elsewhere in the frame than it did.
            div()
                .size_full()
                .children((0..self.lead).map(|_| div().absolute().size(px(3.)).bg(rgb(0x123456))))
                .child(crate::AnyView::from(self.kept.clone()).cached(StyleRefinement::default().size(px(100.))))
        }
    }

    fn quads(window: &Window) -> Vec<String> {
        window
            .rendered_frame
            .scene
            .quads
            .iter()
            .map(|q| format!("{:?} {:?} {:?}", q.order, q.bounds, q.background))
            .collect()
    }

    #[gpui::test]
    fn a_live_step_paints_what_a_whole_draw_would(cx: &mut TestAppContext) {
        let (phase, drawn, shape) = (Rc::new(Cell::new(1.)), Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        let window = cx.add_window({
            let (phase, drawn, shape) = (phase.clone(), drawn.clone(), shape.clone());
            move |_, cx| Root { kept: cx.new(|_| Kept { phase, drawn, shape }), lead: 0 }
        });
        let test_window = cx.test_window(window.into());
        test_window.simulate_frame_request(RequestFrameOptions { require_presentation: true, ..Default::default() });
        let step = |cx: &mut TestAppContext| {
            let said = Rc::new(Cell::new(None));
            let told = said.clone();
            window.update(cx, |_, window, _| window.request_live_step(move |moved, _, _| told.set(Some(moved)))).unwrap();
            test_window.simulate_frame_request(RequestFrameOptions { require_presentation: true, ..Default::default() });
            said.get()
        };
        for lead in [0, 3, 1] {
            // The kept view is replayed, not made, and what is live in it is
            // still found.
            window.update(cx, |root, _, cx| { root.lead = lead; cx.notify(); }).unwrap();
            test_window.simulate_frame_request(RequestFrameOptions { require_presentation: true, ..Default::default() });
            for at in [0.25, 0.75, 0.5] {
                let before = drawn.get();
                phase.set(at);
                assert_eq!(step(cx), Some(true));
                assert_eq!(drawn.get(), before, "no view is made for a step");
                let stepped = window.update(cx, |_, window, _| quads(window)).unwrap();
                window.update(cx, |root, _, cx| root.kept.update(cx, |_, cx| cx.notify())).unwrap();
                test_window.simulate_frame_request(RequestFrameOptions { require_presentation: true, ..Default::default() });
                assert_eq!(drawn.get(), before + 1);
                assert_eq!(stepped, window.update(cx, |_, window, _| quads(window)).unwrap());
            }
        }
        // What came to be of another shape is said to be, and the window is
        // drawn for it.
        shape.set(true);
        assert_eq!(step(cx), Some(false));
        // A step asked for with a change waiting is the change's draw.
        window.update(cx, |root, _, cx| root.kept.update(cx, |_, cx| cx.notify())).unwrap();
        assert_eq!(step(cx), Some(true));
    }
}
