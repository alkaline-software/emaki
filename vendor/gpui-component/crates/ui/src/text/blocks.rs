//! A long document's blocks, those out of sight left unmade. The whole of it is laid out once, in the ordinary way, and where each block stood is kept; after that only the blocks in the pane and a little round it are made, each where it stood, until the text, its look or its width is another. Made whole at every frame, a document of twenty thousand lines took a quarter of a second to draw. (Studio addition.)

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement as _, IntoElement, LayoutId, ParentElement as _, Pixels,
    Size, Style, Styled as _, TextStyle, WeakEntity, Window, div, point, px, relative, size,
};

use super::{
    HeadingSpots, TextFind, TextViewState, TextViewStyle,
    document::{NodeRenderOptions, ParsedDocument},
    node::NodeContext,
};

/// The fewest blocks worth it: a shorter document is made whole.
const FEWEST: usize = 60;

/// How far past the pane the blocks are made, by its height each way.
const PAST: f32 = 0.5;

/// Where every block of a document stood when it was laid out whole.
pub(crate) struct Stood {
    document: Arc<ParsedDocument>,
    look: TextViewStyle,
    text: TextStyle,
    rem: Pixels,
    width: Pixels,
    /// Each block's top, from the document's, and its height.
    rows: Vec<(Pixels, Pixels)>,
    /// The headings in each block, their bounds from the document's corner.
    heads: Vec<(usize, u8, Bounds<Pixels>)>,
    /// The words that were being found and how many each block has.
    query: (String, bool),
    found: Vec<usize>,
    /// The blocks made wherever they are: what they hold is kept by being drawn (a fold), or arrives on its own (a picture).
    lively: Vec<usize>,
}

impl Stood {
    fn total(&self) -> Pixels {
        self.rows.last().map_or(px(0.), |(top, h)| *top + *h)
    }

    /// The block at `y`, from the document's top.
    pub(crate) fn at(&self, y: Pixels) -> usize {
        self.rows.partition_point(|(top, h)| *top + *h <= y).min(self.rows.len().saturating_sub(1))
    }

    /// A block's height is another: what is under it moves by as much. True where it was.
    fn set(&mut self, ix: usize, h: Pixels) -> bool {
        let by = h - self.rows[ix].1;
        if by.abs() < px(1.) {
            return false;
        }
        self.rows[ix].1 = h;
        self.rows[ix + 1..].iter_mut().for_each(|(top, _)| *top += by);
        self.heads.iter_mut().filter(|(at, ..)| *at > ix).for_each(|(_, _, b)| b.origin.y += by);
        true
    }

    /// The block the current match is in.
    fn current(&self, find: &TextFind) -> Option<usize> {
        let mut left = find.current();
        self.found.iter().position(|n| {
            let here = left < *n;
            left = left.saturating_sub(*n);
            here
        })
    }
}

/// What a view keeps from one frame to the next.
#[derive(Clone, Default)]
pub(crate) struct Kept(pub(crate) Rc<RefCell<Option<Stood>>>);

pub(crate) struct Blocks {
    pub(crate) document: Arc<ParsedDocument>,
    pub(crate) node_cx: NodeContext,
    pub(crate) state: WeakEntity<TextViewState>,
    pub(crate) kept: Kept,
    pub(crate) find: Option<TextFind>,
    pub(crate) headings: Option<HeadingSpots>,
    /// Nothing is left out: the caller's own element stands in it, or asks where every run is.
    pub(crate) whole: bool,
}

/// The blocks made this frame, in the document's order.
pub(crate) struct Made {
    /// Laid out by the frame itself, all of them, each with its id.
    flow: Option<Vec<LayoutId>>,
    items: Vec<(usize, AnyElement)>,
}

impl Blocks {
    fn make(&self, ix: usize, window: &mut Window, cx: &mut App) -> AnyElement {
        let blocks = &self.document.blocks;
        let slot = self.node_cx.edit.as_ref();
        // A run that reaches the last block has no gap under it.
        let run_last = slot.is_some_and(|slot| blocks.last().is_some_and(|b| slot.run_part(b.span()).is_some()));
        let is_last = ix + 1 == blocks.len() || (run_last && slot.is_some_and(|slot| slot.run_part(blocks[ix].span()) == Some(true)));
        blocks[ix].render_top(NodeRenderOptions { ix, is_last, ..Default::default() }, &self.node_cx, window, cx)
    }

    /// A block made at a width known, and its height.
    fn lay(&self, ix: usize, width: Pixels, window: &mut Window, cx: &mut App) -> (AnyElement, Pixels) {
        let mut item = div().w(width).child(self.make(ix, window, cx)).into_any_element();
        let room: Size<AvailableSpace> = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        let h = item.layout_as_root(room, window, cx).height;
        (item, h)
    }

    fn keeps(&self) -> bool {
        !self.whole && self.node_cx.edit.is_none() && self.document.blocks.len() >= FEWEST
    }

    fn query(&self) -> (String, bool) {
        self.find.as_ref().map(|f| (f.query(), f.case_sensitive())).unwrap_or_default()
    }

    /// Whether where the blocks stood is still where they stand, but for the width.
    fn stands(&self, window: &Window) -> bool {
        self.keeps()
            && self.kept.0.borrow().as_ref().is_some_and(|k| {
                Arc::ptr_eq(&k.document, &self.document) && k.rem == window.rem_size() && k.query == self.query() && k.look == self.node_cx.style && k.text == window.text_style()
            })
    }
}

impl IntoElement for Blocks {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Blocks {
    type RequestLayoutState = Made;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Made) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !self.stands(window) {
            *self.kept.0.borrow_mut() = None;
            let mut items: Vec<(usize, AnyElement)> = (0..self.document.blocks.len()).map(|ix| (ix, self.make(ix, window, cx))).collect();
            let ids: Vec<LayoutId> = items.iter_mut().map(|(_, item)| item.request_layout(window, cx)).collect();
            return (window.request_layout(style, ids.iter().copied(), cx), Made { flow: Some(ids), items });
        }
        let (lively, width) = self.kept.0.borrow().as_ref().map(|k| (k.lively.clone(), k.width)).unwrap_or_default();
        let items: Vec<(usize, AnyElement)> = lively
            .into_iter()
            .map(|ix| {
                let (item, h) = self.lay(ix, width, window, cx);
                self.kept.0.borrow_mut().as_mut().map(|k| k.set(ix, h));
                (ix, item)
            })
            .collect();
        style.size.height = self.kept.0.borrow().as_ref().map_or(px(0.), |k| k.total()).into();
        (window.request_layout(style, None, cx), Made { flow: None, items })
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, made: &mut Made, window: &mut Window, cx: &mut App) {
        let n = self.document.blocks.len();
        let stood = |rows: Vec<(Pixels, Pixels)>, window: &Window| Stood {
            document: self.document.clone(),
            look: self.node_cx.style.clone(),
            text: window.text_style(),
            rem: window.rem_size(),
            width: bounds.size.width,
            rows,
            heads: Vec::new(),
            query: self.query(),
            found: Vec::new(),
            lively: self.document.blocks.iter().enumerate().filter(|(_, b)| b.is_lively()).map(|(ix, _)| ix).collect(),
        };
        if let Some(ids) = &made.flow {
            if self.keeps() {
                let rows = ids
                    .iter()
                    .map(|id| {
                        let b = window.layout_bounds(*id);
                        (b.origin.y - bounds.origin.y, b.size.height)
                    })
                    .collect();
                *self.kept.0.borrow_mut() = Some(stood(rows, window));
            }
            for (_, item) in &mut made.items {
                item.prepaint(window, cx);
            }
            return;
        }
        let same = self.kept.0.borrow().as_ref().is_some_and(|k| (k.width - bounds.size.width).abs() < px(0.01));
        if !same {
            // Another width: all of it again, at this one. The room it was given is the last width's, so the next frame gives it its own.
            let mut rows = Vec::with_capacity(n);
            let mut top = px(0.);
            made.items = (0..n)
                .map(|ix| {
                    let (item, h) = self.lay(ix, bounds.size.width, window, cx);
                    rows.push((top, h));
                    top += h;
                    (ix, item)
                })
                .collect();
            for ((_, item), (top, _)) in made.items.iter_mut().zip(&rows) {
                item.prepaint_at(bounds.origin + point(px(0.), *top), window, cx);
            }
            *self.kept.0.borrow_mut() = Some(stood(rows, window));
            made.flow = Some(Vec::new());
            window.request_animation_frame();
            return;
        }
        let seen = window.content_mask().bounds;
        let past = seen.size.height * PAST;
        let (from, to) = (seen.top() - past - bounds.top(), seen.bottom() + past - bounds.top());
        // The ends of a selection too, wherever they are: what of its words an end takes is worked out as it is drawn.
        let mut ends: Vec<usize> = Vec::new();
        if let Some(state) = self.state.upgrade() {
            let state = state.read(cx);
            if let (Some((a, b)), Some(k)) = (state.selection_adapter.selection_points(cx), self.kept.0.borrow().as_ref()) {
                ends.extend([a, b].map(|p| k.at(p.y - bounds.top())));
            }
        }
        if let (Some(find), Some(k)) = (&self.find, self.kept.0.borrow().as_ref()) {
            ends.extend(k.current(find));
        }
        let mut wanted: Vec<usize> = {
            let kept = self.kept.0.borrow();
            let Some(k) = kept.as_ref() else { return };
            (k.at(from)..=k.at(to)).chain(ends).collect()
        };
        wanted.sort_unstable();
        wanted.dedup();
        wanted.retain(|ix| !made.items.iter().any(|(at, _)| at == ix));
        let mut moved = false;
        for ix in wanted {
            let (item, h) = self.lay(ix, bounds.size.width, window, cx);
            moved |= self.kept.0.borrow_mut().as_mut().is_some_and(|k| k.set(ix, h));
            made.items.push((ix, item));
        }
        made.items.sort_by_key(|(ix, _)| *ix);
        for (ix, item) in &mut made.items {
            let top = self.kept.0.borrow().as_ref().map_or(px(0.), |k| k.rows[*ix].0);
            item.prepaint_at(bounds.origin + point(px(0.), top), window, cx);
        }
        if moved {
            window.request_animation_frame();
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, made: &mut Made, _: &mut (), window: &mut Window, cx: &mut App) {
        let keeps = self.keeps();
        if made.flow.is_some() {
            let (mut heads, mut found) = (Vec::new(), Vec::new());
            for (ix, item) in &mut made.items {
                let (spot, seen) = (self.headings.as_ref().map_or(0, |h| h.painted_so_far()), self.find.as_ref().map_or(0, |f| f.seen()));
                item.paint(window, cx);
                if keeps {
                    if let Some(h) = &self.headings {
                        heads.extend(h.painted_since(spot).into_iter().map(|(level, b)| (*ix, level, Bounds::new(b.origin - bounds.origin, b.size))));
                    }
                    found.push(self.find.as_ref().map_or(0, |f| f.seen()) - seen);
                }
            }
            if let Some(k) = self.kept.0.borrow_mut().as_mut() {
                (k.heads, k.found) = (heads, found);
            }
            return;
        }
        // The blocks left out say, in their turn, what they would have as they were drawn: their headings and how many matches they have.
        let left_out = |from: usize, to: usize| {
            let kept = self.kept.0.borrow();
            let Some(k) = kept.as_ref() else { return };
            if let Some(h) = &self.headings {
                for (_, level, b) in k.heads.iter().filter(|(ix, ..)| (from..to).contains(ix)) {
                    h.painted(*level, Bounds::new(b.origin + bounds.origin, b.size));
                }
            }
            if let Some(f) = &self.find {
                f.pass(k.found.get(from..to.min(k.found.len())).map_or(0, |n| n.iter().sum()));
            }
        };
        let mut next = 0;
        for (ix, item) in &mut made.items {
            left_out(next, *ix);
            item.paint(window, cx);
            next = *ix + 1;
        }
        left_out(next, self.document.blocks.len());
    }
}

/// The document's own box, its blocks in it.
pub(crate) fn document(blocks: Blocks) -> AnyElement {
    div().id("document").w_full().child(blocks).into_any_element()
}
