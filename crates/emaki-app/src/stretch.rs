//! A long column of which only what is near the view is laid out and painted. A turn of the agent's is one item of the conversation's list, and one that ran for an hour holds a thousand pieces: drawn whole, each frame of a scroll laid all of them out.
//!
//! How tall a piece is, is kept from when it was last laid out, with a number that says all its height goes by. The column is as tall as its pieces, each measured once, so nothing moves as pieces come into view and leave it. A piece that says no such number (one that is open, one in motion) is laid out at every frame wherever it stands, and so is one that was drawn the frame before.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::*;

/// Pieces this far outside the view are drawn too: a small scroll back finds them as they were, and does not read their text again.
const AROUND: Pixels = px(400.);

/// One piece of the column.
pub(crate) struct Piece {
    /// The same for as long as it is the same piece.
    pub key: u64,
    /// All its height goes by, but for the column's width; none for one laid out at every frame.
    pub steady: Option<u64>,
}

/// What is kept of a column between frames.
#[derive(Default)]
pub(crate) struct Kept {
    width: Pixels,
    /// How much wider the column was than it was said to be.
    off: Pixels,
    heights: HashMap<u64, (u64, Pixels)>,
    drawn: HashSet<u64>,
}

type Draw = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

pub(crate) struct Stretch {
    width: Pixels,
    pieces: Rc<Vec<Piece>>,
    gap: Pixels,
    kept: Rc<RefCell<Kept>>,
    draw: Draw,
}

/// `width` is how wide the column will be: its height is told before anything says so.
pub(crate) fn stretch(width: Pixels, pieces: Vec<Piece>, gap: Pixels, kept: Rc<RefCell<Kept>>, draw: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static) -> Stretch {
    Stretch { width, pieces: Rc::new(pieces), gap, kept, draw: Rc::new(draw) }
}

/// The column as it is in this frame: how tall each piece is, and those laid out.
#[derive(Default)]
pub(crate) struct Laid {
    width: Option<Pixels>,
    heights: Vec<Pixels>,
    made: Vec<Option<AnyElement>>,
}

fn lay(draw: &Draw, i: usize, width: Pixels, window: &mut Window, cx: &mut App) -> (AnyElement, Pixels) {
    let mut el = div().w_full().flex().flex_col().child(draw(i, window, cx)).into_any_element();
    let size = el.layout_as_root(size(AvailableSpace::Definite(width), AvailableSpace::MinContent), window, cx);
    (el, size.height)
}

/// How much wider a column of `said` is than that, drawn `real` wide. Less than a point is the drawing's rounding to the screen's pixels, which words are not broken by: gone by, a word at a line's end went to the next line, and every piece was measured a second time at each new width.
fn beside(said: Pixels, real: Pixels) -> Pixels {
    let off = real - said;
    if off.abs() < px(1.) { px(0.) } else { off }
}

impl Laid {
    fn at(&mut self, width: Pixels, pieces: &[Piece], kept: &RefCell<Kept>, draw: &Draw, window: &mut Window, cx: &mut App) {
        if self.width.replace(width) == Some(width) {
            return;
        }
        self.made.clear();
        self.heights.clear();
        if kept.borrow().width != width {
            let mut kept = kept.borrow_mut();
            kept.width = width;
            kept.heights.clear();
        }
        for (i, piece) in pieces.iter().enumerate() {
            let known = {
                let kept = kept.borrow();
                piece.steady.filter(|_| !kept.drawn.contains(&piece.key)).and_then(|by| kept.heights.get(&piece.key).filter(|(was, _)| *was == by).map(|(_, h)| *h))
            };
            let (el, h) = match known {
                Some(h) => (None, h),
                None => {
                    let (el, h) = lay(draw, i, width, window, cx);
                    kept.borrow_mut().heights.insert(piece.key, (piece.steady.unwrap_or(0), h));
                    (Some(el), h)
                }
            };
            self.made.push(el);
            self.heights.push(h);
        }
    }
}

impl Element for Stretch {
    type RequestLayoutState = Laid;
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        // Here, and not as the column is asked its size (`request_measured_layout`): gpui lays nothing else out while it asks, and a piece made there ended the app.
        let mut laid = Laid::default();
        let width = self.width + self.kept.borrow().off;
        laid.at(width, &self.pieces, &self.kept, &self.draw, window, cx);
        let gaps = self.gap * self.pieces.len().saturating_sub(1) as f32;
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = laid.heights.iter().copied().fold(gaps, |all, h| all + h).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), laid)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, laid: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        // As wide as it was said to be, but where the page is laid out
        // another way than whoever said so knows of: right in the next frame.
        let off = beside(self.width, bounds.size.width);
        let was = std::mem::replace(&mut self.kept.borrow_mut().off, off);
        let mut moved = was != off;
        let width = if moved { bounds.size.width } else { laid.width.unwrap_or(bounds.size.width) };
        let view = window.content_mask().bounds;
        let (from, to) = (view.top() - AROUND, view.bottom() + AROUND);
        let mut top = bounds.top();
        let (mut out, mut drawn) = (Vec::new(), HashSet::new());
        for (i, piece) in self.pieces.iter().enumerate() {
            let h = laid.heights[i];
            let near = top + h >= from && top <= to;
            if near || piece.steady.is_none() {
                let mut el = match laid.made[i].take().filter(|_| laid.width == Some(width)) {
                    Some(el) => el,
                    None => {
                        let (el, now) = lay(&self.draw, i, width, window, cx);
                        if (now - h).abs() > px(0.5) {
                            moved = true;
                            self.kept.borrow_mut().heights.insert(piece.key, (piece.steady.unwrap_or(0), now));
                        }
                        el
                    }
                };
                el.prepaint_at(point(bounds.left(), top), window, cx);
                out.push(el);
                if near {
                    drawn.insert(piece.key);
                }
            }
            top += h + self.gap;
        }
        let mut kept = self.kept.borrow_mut();
        kept.drawn = drawn;
        // What is no longer in the column is let go now and then.
        if kept.heights.len() > self.pieces.len() * 2 + 64 {
            let here: HashSet<u64> = self.pieces.iter().map(|p| p.key).collect();
            kept.heights.retain(|key, _| here.contains(key));
        }
        // A height that was not as it was kept: right in the next frame.
        if moved {
            window.request_animation_frame();
        }
        out
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Self::RequestLayoutState, drawn: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        for el in drawn {
            el.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::beside;
    use gpui::px;

    /// The rounding of a drawn width is no other width; a column laid out another way is.
    #[test]
    fn a_width_rounded_to_the_screen_is_the_width_said() {
        for real in [625.5, 626., 626.5] {
            assert_eq!(beside(px(626.), px(real)), px(0.), "{real}");
        }
        assert_eq!((beside(px(626.), px(600.)), beside(px(626.), px(640.))), (px(-26.), px(14.)));
    }
}
