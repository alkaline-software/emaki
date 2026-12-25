//! The keys of a file that is read: with the keyboard in the pane and in no
//! words, they move the page.

use super::*;

/// How far an arrow goes.
const LINE: f32 = 40.;

/// Where a key takes a page that is `at` down of `most`, its room `room` tall.
/// None for a key that moves none.
fn gone(key: &str, shift: bool, command: bool, at: f32, room: f32, most: f32) -> Option<f32> {
    // What was at the foot stays in sight at the head.
    let page = (room - LINE).max(LINE);
    let to = match (key, command) {
        ("up", true) | ("home", _) => 0.,
        ("down", true) | ("end", _) => most,
        ("up", false) => at - LINE,
        ("down", false) => at + LINE,
        ("pageup", _) => at - page,
        ("pagedown", _) => at + page,
        ("space", false) if shift => at - page,
        ("space", false) => at + page,
        _ => return None,
    };
    Some(to.clamp(0., most.max(0.)))
}

impl Pane {
    /// Whether the page is one these keys move: a text, a notebook or a page as
    /// it reads, drawn in the pane's own scroller.
    fn read_here(&self) -> bool {
        !self.writes_here() && self.view.as_ref().is_some_and(|v| match v.body {
            FileBody::Markdown(_) | FileBody::Notebook(_) => true,
            FileBody::Html(_) => self.html_web.is_none(),
            _ => false,
        })
    }

    /// A key heard by the pane itself: whether it moved the page.
    pub(super) fn read_key(&mut self, stroke: &Keystroke, window: &Window, cx: &mut Context<Self>) -> bool {
        let m = stroke.modifiers;
        if !self.focus.is_focused(window) || !self.read_here() || m.alt || m.function && !matches!(stroke.key.as_str(), "up" | "down" | "home" | "end" | "pageup" | "pagedown") {
            return false;
        }
        let at = self.scroll.offset();
        let room = f32::from(self.scroll.bounds().size.height);
        let Some(to) = gone(&stroke.key, m.shift, m.secondary(cx), -f32::from(at.y), room, f32::from(self.scroll.max_offset().y)) else { return false };
        // A glide on its way is over.
        self.glide += 1;
        self.scroll.set_offset(point(at.x, px(-to)));
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::gone;
    use core::prelude::v1::test;

    #[test]
    fn a_key_moves_a_page_that_is_read() {
        let go = |key, shift, command| gone(key, shift, command, 1000., 600., 5000.);
        assert_eq!(go("pagedown", false, false), Some(1560.));
        assert_eq!(go("space", false, false), Some(1560.));
        assert_eq!(go("space", true, false), Some(440.));
        assert_eq!(go("down", false, false), Some(1040.));
        assert_eq!(go("up", false, true), Some(0.));
        assert_eq!(go("end", false, false), Some(5000.));
        assert_eq!(go("a", false, false), None);
        // Held to the ends.
        assert_eq!(gone("pageup", false, false, 100., 600., 5000.), Some(0.));
        assert_eq!(gone("down", false, false, 0., 600., 0.), Some(0.));
    }
}
