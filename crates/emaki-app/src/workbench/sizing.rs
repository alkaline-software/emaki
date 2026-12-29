//! ⌘+, ⌘− and ⌘0 in a conversation: its words larger or smaller for this sitting (`docs/conversation.md`, Its size). What the settings say is what ⌘0 goes back to and what the next launch has.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::*;

/// The sizes a press goes through, as parts of the settings' size.
const STEPS: [f32; 9] = [0.7, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2.];
/// How far down the view the line stands that stays where it is.
const EYE: f32 = 0.3;

thread_local! {
    static BY: Cell<f32> = const { Cell::new(1.) };
}

/// A size of the conversation's, as large as it is now.
pub(crate) fn talk(size: f32) -> Pixels {
    match BY.get() {
        by if by == 1. => px(size),
        by => px((size * by * 2.).round() / 2.),
    }
}

/// Whether the conversation is drawn at another size than the settings', and how much.
pub(crate) fn resized() -> Option<f32> {
    Some(BY.get()).filter(|by| *by != 1.)
}

/// The size a press goes to from this one.
fn step(by: f32, closer: Option<bool>) -> f32 {
    match closer {
        None => 1.,
        Some(true) => STEPS.into_iter().find(|s| *s > by + 0.01).unwrap_or(by),
        Some(false) => STEPS.into_iter().rev().find(|s| *s < by - 0.01).unwrap_or(by),
    }
}

/// A piece of the conversation: its round, and which of the round's (none for the prompt).
type Spot = (usize, Option<u64>);

/// The reader's place, kept while the words change their size.
#[derive(Clone, Default)]
pub(crate) struct Hold(Rc<HoldInner>);

#[derive(Default)]
struct HoldInner {
    /// Where each piece was painted in this frame, while it is asked for.
    spots: RefCell<HashMap<Spot, Bounds<Pixels>>>,
    stage: RefCell<Stage>,
}

#[derive(Default, Clone, Copy)]
enum Stage {
    #[default]
    Off,
    /// Drawn once more as it is, to know what is under the eye.
    Look { to: f32 },
    /// Drawn in the new size: the piece `spot`, `along` of its height down, is to stand at `y` again.
    Keep { spot: Spot, along: f32, y: Pixels, until: Instant },
}

impl Hold {
    pub fn on(&self) -> bool {
        !matches!(*self.0.stage.borrow(), Stage::Off)
    }

    pub fn begin(&self) {
        self.0.spots.borrow_mut().clear();
    }

    /// A piece as it is drawn, saying where it stands while that is asked for.
    pub fn mark(&self, spot: Spot, el: AnyElement) -> AnyElement {
        if !self.on() {
            return el;
        }
        let inner = self.0.clone();
        div()
            .relative()
            // A prompt's bubble is as wide as its words.
            .when(spot.1.is_some(), |d| d.w_full())
            .child(el)
            .child(canvas(move |b, _, _| { inner.spots.borrow_mut().insert(spot, b); }, |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .into_any_element()
    }
}

impl Workbench {
    /// The conversation's size now.
    pub(crate) fn chat_px(&self) -> f32 {
        f32::from(talk(self.cfg.app.chat_px()))
    }

    /// ⌘+, ⌘− and ⌘0: the file's where one has the keyboard or the conversation's room, else the conversation's.
    pub(super) fn zoom(&mut self, closer: Option<bool>, window: &Window, cx: &mut Context<Self>) {
        if self.page != Page::Session {
            return;
        }
        if self.file_over() || self.file_keyed(window, cx) {
            return self.file_viewer.update(cx, |v, cx| v.zoom(closer, cx));
        }
        // From the size on its way, where a press comes before the last is drawn.
        let now = match *self.size_hold.0.stage.borrow() {
            Stage::Look { to } => to,
            _ => BY.get(),
        };
        let to = step(now, closer);
        if to == now || self.cli_shown() {
            return;
        }
        let end = self.detail.as_ref().is_none_or(|d| d.list.is_following_tail());
        if end {
            // At its end it stays at its end.
            self.size_to(to);
        } else {
            *self.size_hold.0.stage.borrow_mut() = Stage::Look { to };
        }
        cx.notify();
    }

    fn size_to(&mut self, by: f32) {
        let grown = by / BY.replace(by);
        if let Some(d) = self.detail.as_ref() {
            d.list.remeasure();
            // A card that scrolls by itself is as far down its own words.
            for body in d.body_scrolls.values() {
                let at = body.handle.offset();
                body.handle.set_offset(point(at.x, at.y * grown));
            }
        }
        // The conversations put away are measured anew as they come back.
        for d in self.stashed.values() {
            d.list.remeasure();
        }
    }

    /// After the conversation is painted, while its size changes.
    pub(crate) fn size_painted(&mut self, cx: &mut Context<Self>) {
        let stage = *self.size_hold.0.stage.borrow();
        let Some(list) = self.detail.as_ref().map(|d| d.list.clone()) else {
            *self.size_hold.0.stage.borrow_mut() = Stage::Off;
            return;
        };
        let view = list.viewport_bounds();
        let next = match stage {
            Stage::Off => return,
            Stage::Look { to } => {
                let y = view.top() + view.size.height * EYE;
                let away = |b: &Bounds<Pixels>| if y < b.top() { b.top() - y } else if y > b.bottom() { y - b.bottom() } else { px(0.) };
                let spot = self.size_hold.0.spots.borrow().iter().min_by(|a, b| away(a.1).partial_cmp(&away(b.1)).unwrap_or(std::cmp::Ordering::Equal)).map(|(s, b)| (*s, *b));
                self.size_to(to);
                match spot {
                    Some((spot, b)) => Stage::Keep { spot, along: ((y - b.top()) / b.size.height.max(px(1.))).clamp(0., 1.), y: y.clamp(b.top(), b.bottom()), until: Instant::now() + Duration::from_millis(400) },
                    None => Stage::Off,
                }
            }
            Stage::Keep { spot, along, y, until } => {
                let off = self.size_hold.0.spots.borrow().get(&spot).map(|b| b.top() + b.size.height * along - y);
                match off {
                    Some(off) if off.abs() > px(0.5) && Instant::now() < until => {
                        list.scroll_by(off);
                        stage
                    }
                    // Out of the drawing it is brought back into it first.
                    None if Instant::now() < until && spot.0 != list.logical_scroll_top().item_ix => {
                        list.scroll_to(ListOffset { item_ix: spot.0, offset_in_item: px(0.) });
                        stage
                    }
                    _ => Stage::Off,
                }
            }
        };
        *self.size_hold.0.stage.borrow_mut() = next;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    // Not all of it: `gpui::test` would stand in for the attribute.
    use super::{step, talk, BY, STEPS};
    use gpui::px;

    #[test]
    fn a_press_goes_a_size_on_and_nothing_goes_past_the_ends() {
        assert_eq!((step(1., Some(true)), step(1., Some(false)), step(1.5, None)), (1.1, 0.9, 1.));
        assert_eq!((step(2., Some(true)), step(0.7, Some(false))), (2., 0.7));
        let up_and_down = STEPS.into_iter().filter(|s| *s < 2.).all(|s| step(step(s, Some(true)), Some(false)) == s);
        assert!(up_and_down);
    }

    #[test]
    fn a_size_is_drawn_on_half_points() {
        BY.set(1.1);
        assert_eq!((talk(16.), talk(12.5)), (px(17.5), px(14.)));
        BY.set(1.);
        assert_eq!(talk(12.5), px(12.5));
    }
}
