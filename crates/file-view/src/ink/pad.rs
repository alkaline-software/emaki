//! The trackpad drawn on with a finger, for whoever draws with it: a signature's sheet and the Draw page. It is taken, says where the finger is, and is let go of at a key or as the window is left. And how hard a tablet's pen is pressed.

use std::time::Instant;

use futures::StreamExt as _;
use gpui::{Context, Subscription, Window};

use crate::sys::{Finger, Fingers};

/// The trackpad, taken for as long as this is kept.
pub struct Pad {
    _pad: crate::sys::Trackpad,
    _left: Subscription,
}

/// The trackpad taken for a view: `hear` is told what it says and when, off the event it came in, and `Fingers::Key` where the window is left too. None on a system that says nothing of fingers.
pub fn take<V: 'static>(window: &mut Window, cx: &mut Context<V>, hear: fn(&mut V, Fingers, Instant, &mut Window, &mut Context<V>)) -> Option<Pad> {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<(Fingers, Instant)>();
    let pad = crate::sys::trackpad(window, move |f| drop(tx.unbounded_send((f, Instant::now()))));
    // The pointer is given back as the window is left.
    let left = cx.observe_window_activation(window, move |this, window, cx| {
        if !window.is_window_active() {
            hear(this, Fingers::Key, Instant::now(), window, cx);
        }
    });
    let pad = Pad { _pad: pad?, _left: left };
    cx.spawn_in(window, async move |this, cx| {
        while let Some((said, when)) = rx.next().await {
            if this.update_in(cx, |this, window, cx| hear(this, said, when, window, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    Some(pad)
}

/// A trackpad's shape: so many times as wide as it is tall.
pub const SHAPE: f32 = 1.6;

/// Where a finger is in a room so large: the whole of the trackpad is the room's height, in its middle.
pub fn on(f: Finger, (w, h): (f32, f32)) -> (f32, f32) {
    (((w - SHAPE * h) / 2. + f.at.0 * h).clamp(0., w), (f.at.1 * h).clamp(0., h))
}

/// How hard a tablet's pen is pressed in the event being heard, from 0 to 1. None for a mouse and a trackpad, which say nothing of it.
#[cfg(target_os = "macos")]
pub fn press() -> Option<f32> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: AppKit's own, on the main thread, where events are heard. What an event is asked it answers for its type: `subtype` is a mouse's.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let event: Option<Retained<AnyObject>> = msg_send![&*app, currentEvent];
        let event = event?;
        // `NSEventType`: the left button down, up and dragged.
        let kind: usize = msg_send![&*event, type];
        if !matches!(kind, 1 | 2 | 6) {
            return None;
        }
        // `NSEventSubtypeTabletPoint`.
        let sub: i16 = msg_send![&*event, subtype];
        if sub != 1 {
            return None;
        }
        let press: f32 = msg_send![&*event, pressure];
        Some(press.clamp(0., 1.))
    }
}

#[cfg(not(target_os = "macos"))]
pub fn press() -> Option<f32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trackpad_is_the_rooms_height_in_its_middle() {
        let f = |x: f32, y: f32| Finger { at: (x, y), down: true };
        assert_eq!(on(f(0., 0.), (420., 200.)), (50., 0.));
        assert_eq!(on(f(1.6, 1.), (420., 200.)), (370., 200.));
        assert_eq!(on(f(0., 0.5), (100., 200.)), (0., 100.));
    }
}
