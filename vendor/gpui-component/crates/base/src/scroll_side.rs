//! What goes sideways inside a scroller that goes up and down, told to the
//! application. (Studio addition.)
//!
//! An application may give a whole gesture of the wheel to the scroller it
//! began in (a router in the capture phase, before any scroller hears it).
//! That router knows the scrollers the application drew, and a table or a
//! formula wider than its page is drawn deep inside one, so it was never
//! heard of: the page took every stroke over it, and what lay past its right
//! side could not be reached. Such a place says so as it is painted
//! (`name_side`), and the router asks which is under the pointer
//! (`side_under`).
//!
//! A room is held by a listener of the frame it was painted in, and goes with
//! it. A view drawn from the cache keeps its listeners and its hitboxes, and
//! so its rooms.

use std::rc::{Rc, Weak};

use gpui::{App, Bounds, Global, Hitbox, Pixels, ScrollEvent, Window, WindowId, point, px};

use crate::ScrollbarHandle;

/// What moves such a place, given a wheel's event.
pub type SideWheel = Rc<dyn Fn(&ScrollEvent, &mut Window, &mut App)>;

struct Room {
    window: WindowId,
    hitbox: Hitbox,
    bounds: Bounds<Pixels>,
    wheel: SideWheel,
}

#[derive(Default)]
struct Rooms {
    all: Vec<Weak<Room>>,
    /// How many there may be before those gone are taken out.
    most: usize,
}

impl Global for Rooms {}

/// A place that goes sideways alone, painted now: `bounds` of `hitbox`, and
/// what moves it. Called while painting.
pub fn name_side(hitbox: &Hitbox, bounds: Bounds<Pixels>, wheel: SideWheel, window: &mut Window, cx: &mut App) {
    let room = Rc::new(Room { window: window.window_handle().window_id(), hitbox: hitbox.clone(), bounds, wheel });
    let rooms = cx.default_global::<Rooms>();
    if rooms.all.len() >= rooms.most {
        rooms.all.retain(|r| r.strong_count() > 0);
        rooms.most = rooms.all.len() * 2 + 16;
    }
    rooms.all.push(Rc::downgrade(&room));
    window.on_mouse_event(move |_: &ScrollEvent, _, _, _| {
        let _held = &room;
    });
}

/// The same for a scroller with a handle, where it has more than shows.
pub fn name_side_handle<H: ScrollbarHandle + Clone>(hitbox: &Hitbox, handle: &H, window: &mut Window, cx: &mut App) {
    fn past<H: ScrollbarHandle>(handle: &H) -> Pixels {
        handle.content_size().width - handle.viewport_bounds().size.width
    }
    if past(handle) <= px(0.) {
        return;
    }
    let (view, handle, line) = (window.current_view(), handle.clone(), window.line_height());
    let wheel = move |e: &ScrollEvent, _: &mut Window, cx: &mut App| {
        let (at, most) = (handle.offset(), past(&handle).max(px(0.)));
        handle.set_offset(point((at.x + e.delta.pixel_delta(line).x).clamp(-most, px(0.)), at.y));
        cx.notify(view);
    };
    name_side(hitbox, hitbox.bounds, Rc::new(wheel), window, cx);
}

/// What moves the place under the pointer that goes sideways alone, with
/// nothing over it. Called as a wheel's event is heard.
pub fn side_under(window: &Window, cx: &App) -> Option<SideWheel> {
    let (id, at) = (window.window_handle().window_id(), window.mouse_position());
    let rooms = cx.try_global::<Rooms>()?;
    let under = |r: &Rc<Room>| r.window == id && r.bounds.contains(&at) && r.hitbox.should_handle_scroll(window);
    rooms.all.iter().rev().filter_map(Weak::upgrade).find(under).map(|r| r.wheel.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrollable_mask::horizontal_scroll_area;
    use gpui::{Context, IntoElement, ParentElement as _, Render, ScrollHandle, Styled as _, TestAppContext, div};

    struct Two {
        wide: ScrollHandle,
        fits: ScrollHandle,
    }

    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(100.))
                .child(div().h(px(40.)).child(horizontal_scroll_area("wide", &self.wide, &Default::default(), div().w(px(300.)).h(px(40.)))))
                .child(div().h(px(40.)).child(horizontal_scroll_area("fits", &self.fits, &Default::default(), div().w(px(50.)).h(px(40.)))))
        }
    }

    /// What is wider than its room is found under the pointer and moved to
    /// its end and no further; what fits is not found. Frame after frame,
    /// those of the frames before are gone.
    #[gpui::test]
    fn a_wide_place_is_found_under_the_pointer(cx: &mut TestAppContext) {
        let (wide, fits) = (ScrollHandle::new(), ScrollHandle::new());
        let (_, cx) = cx.add_window_view({
            let (wide, fits) = (wide.clone(), fits.clone());
            move |_, _| Two { wide, fits }
        });
        let stroke = |y: f32| ScrollEvent { position: point(px(10.), px(y)), delta: gpui::ScrollDelta::Pixels(point(px(-500.), px(0.))), ..Default::default() };
        for _ in 0..60 {
            cx.update(|window, cx| _ = window.draw(cx));
        }
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, gpui::Modifiers::default());
        cx.update(|window, cx| {
            let wheel = side_under(window, cx).expect("the wide one");
            wheel(&stroke(10.), window, cx);
            assert!(cx.global::<Rooms>().all.len() < 24);
        });
        assert_eq!(wide.offset().x, px(-200.));
        cx.simulate_mouse_move(point(px(10.), px(50.)), None, gpui::Modifiers::default());
        cx.update(|window, cx| assert!(side_under(window, cx).is_none()));
        assert_eq!(fits.offset().x, px(0.));
    }
}
