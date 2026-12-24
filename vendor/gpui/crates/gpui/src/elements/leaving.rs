//! What goes fades where it stood. (Studio addition.)
//!
//! A sheet, a list or a card is drawn from what it is open on, and once that is
//! let go of there is nothing left to draw it from: each one came in over a
//! moment and went from one frame to the next. A `Leaving` is drawn whether
//! there is something in it or not, and in the frame its child is gone from it
//! takes what the child painted last, and paints that, paler each frame, until
//! it is away. Nothing has to be kept open for the look of it, and what goes
//! takes no press.

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Position, Style, Window, scene::PaintOperation,
};
use std::{
    ops::Range,
    panic,
    time::{Duration, Instant},
};

/// `child` while there is one, and for `length` after, what it painted last on
/// its way out. Drawn at every draw of the view it is in, which is not one the
/// window keeps between frames (`AnyView::cached`).
pub fn leaving(id: impl Into<ElementId>, length: Duration, child: Option<impl IntoElement>) -> Leaving {
    Leaving {
        id: id.into(),
        length,
        child: child.map(IntoElement::into_any_element),
    }
}

/// See [`leaving`].
pub struct Leaving {
    id: ElementId,
    length: Duration,
    child: Option<AnyElement>,
}

#[derive(Default)]
struct Left {
    /// Where in the frame before what is there was painted, and how many
    /// pictures the window had let go of then.
    painted: Option<(Range<usize>, usize)>,
    /// What it painted last, since when it has been going, and that number:
    /// a picture let go of since is not painted again.
    going: Option<(Vec<PaintOperation>, Instant, usize)>,
}

impl IntoElement for Leaving {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Leaving {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
    ) -> (LayoutId, ()) {
        let layout = match self.child.as_mut() {
            Some(child) => child.request_layout(window, cx),
            None => {
                let mut style = Style::default();
                style.position = Position::Absolute;
                window.request_layout(style, [], cx)
            }
        };
        (layout, ())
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
        if let Some(child) = self.child.as_mut() {
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = id else { return };
        let still = cx.reduce_motion();
        window.with_element_state(id, |left: Option<Left>, window| {
            let mut left = left.unwrap_or_default();
            if let Some(child) = self.child.as_mut() {
                let start = window.next_frame.scene.len();
                child.paint(window, cx);
                left.painted = Some((start..window.next_frame.scene.len(), window.pictures_dropped));
                left.going = None;
                return ((), left);
            }
            if let Some((was, pictures)) = left.painted.take().filter(|_| !still) {
                let painted = window.rendered_frame.scene.paint_operations.get(was);
                left.going = painted.map(|p| (p.to_vec(), Instant::now(), pictures));
            }
            if let Some((painted, since, pictures)) = left.going.take() {
                let gone = since.elapsed().as_secs_f32() / self.length.as_secs_f32().max(f32::EPSILON);
                if gone < 1. {
                    // Quick to begin with, as what a person sent away is.
                    let there = (1. - gone).powi(2);
                    let whole = pictures == window.pictures_dropped;
                    window.next_frame.scene.paint_again(&painted, there, whole);
                    window.request_animation_frame();
                    left.going = Some((painted, since, pictures));
                }
            }
            ((), left)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, InteractiveElement as _, ParentElement as _, Render, RequestFrameOptions, Styled as _, TestAppContext, div, px, rgb};

    struct Sheet {
        open: bool,
    }

    impl Render for Sheet {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(leaving("sheet", Duration::from_millis(40), self.open.then(|| div().id("in-it").size(px(50.)).bg(rgb(0xff0000)))))
        }
    }

    #[gpui::test]
    fn what_goes_is_painted_paler_and_then_is_gone(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| Sheet { open: true });
        let test_window = cx.test_window(window.into());
        let frame = |cx: &mut TestAppContext| -> Vec<f32> {
            test_window.simulate_frame_request(RequestFrameOptions::default());
            window
                .update(cx, |_, window, _| window.rendered_frame.scene.quads.iter().filter_map(|q| q.background.as_solid()).map(|c| c.a).collect())
                .unwrap()
        };
        assert_eq!(frame(cx), [1.]);
        window.update(cx, |sheet, _, cx| { sheet.open = false; cx.notify(); }).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(frame(cx).len(), 1, "it is there as it goes");
        std::thread::sleep(Duration::from_millis(15));
        // A frame asked for is drawn at the request after it.
        frame(cx);
        let paler = frame(cx);
        assert!(paler.len() == 1 && paler[0] < 1., "{paler:?}");
        std::thread::sleep(Duration::from_millis(40));
        frame(cx);
        assert!(frame(cx).is_empty());
        // Open again, it is whole at once.
        window.update(cx, |sheet, _, cx| { sheet.open = true; cx.notify(); }).unwrap();
        assert_eq!(frame(cx), [1.]);
    }
}
