//! Two views of one document, one over the other, each scrolled by itself (Word's Split), and the document alone, with no tools and nothing beside it (Word's Focus).
//!
//! What the pane works on is one of the two: its scroller and the places of its pages. The other is drawn from the same pictures and hears the wheel; a press in it changes the two about, and is then a press as any other.

use super::*;
use crate::office_ui::Lit as On;
use crate::widgets::swallow_click;

/// How much of the pane the least of the two has.
const LEAST: f32 = 0.12;
/// The bar between them, and the room it is taken in.
pub(super) const BAR: f32 = 7.;

pub(super) struct Split {
    /// The part of the height over the bar.
    at: f32,
    /// The other of the two: whether it is the one over the bar, where it is scrolled to, and where its pages are.
    pub(super) over: bool,
    pub(super) scroll: ScrollHandle,
    pub(super) places: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// The bar in the hand.
    held: bool,
}

/// What the other half draws beside its pages: what is chosen, and what is found.
pub(super) type Lit = Rc<Vec<(usize, wordcraft_geom::Rect)>>;

impl WordPane {
    pub(super) fn turn_split(&mut self, cx: &mut Context<Self>) {
        if self.split.take().is_none() {
            // Nothing moves as the bar comes: the half under it goes on where the one over it ends.
            let (off, tall) = (self.scroll.offset(), f32::from(self.scroll.bounds().size.height));
            let scroll = ScrollHandle::new();
            scroll.set_offset(point(off.x, off.y - px((tall / 2.).max(0.))));
            self.split = Some(Split { at: 0.5, over: false, scroll, places: Default::default(), held: false });
        }
        cx.notify();
    }

    pub(super) fn turn_alone(&mut self, cx: &mut Context<Self>) {
        self.alone = !self.alone;
        if self.alone {
            self.close_menu(cx);
        }
        // What stood beside the pages goes, and comes back as it was.
        let out = self.side.panel.is_out();
        let had = std::mem::replace(&mut self.had_side, self.alone && out);
        if self.alone && out {
            self.side.panel.turn(crate::panel::Beside::None);
        } else if !self.alone && had && !out {
            self.side.panel.turn(if self.side.panel.has_heads() { crate::panel::Beside::Contents } else { crate::panel::Beside::Pages });
        }
        if self.alone {
            self.set_tray(None, cx);
        }
        cx.notify();
    }

    /// Whether the document is seen by itself: the viewer has no row of tools over it then.
    pub fn is_alone(&self) -> bool {
        self.alone
    }

    /// The two halves change about: the one pressed is what the pane works on.
    fn swap_halves(&mut self) {
        if let Some(split) = &mut self.split {
            // The handles stay with their halves' work, and where each is goes over: the file's pane has the first of them.
            let (own, other) = (self.scroll.offset(), split.scroll.offset());
            self.scroll.set_offset(other);
            split.scroll.set_offset(own);
            std::mem::swap(&mut self.places, &mut split.places);
            split.over = !split.over;
        }
    }

    /// The pages made another size: the other half stays on what it shows.
    pub(super) fn hold_other(&self, layout: &DocLayout, was: &Scale, now: &Scale) {
        if let Some(split) = &self.split {
            let off = split.scroll.offset();
            let (_, y) = was.held(now, &layout.pages, (0., -f32::from(off.y)));
            split.scroll.set_offset(point(off.x, px(-y.max(0.))));
        }
    }

    /// Where each view is and how tall: whose pages are to be drawn.
    pub(super) fn views(&self) -> Vec<(f32, f32)> {
        let of = |s: &ScrollHandle| (-f32::from(s.offset().y), f32::from(s.bounds().size.height).max(600.));
        std::iter::once(of(&self.scroll)).chain(self.split.as_ref().map(|s| of(&s.scroll))).collect()
    }

    /// The other half's pages, as they stand in its own scroll.
    pub(super) fn other_half(&mut self, layout: &Arc<DocLayout>, scale: &Scale, marks: &Lit, cx: &mut Context<Self>) -> Option<AnyElement> {
        let split = self.split.as_ref()?;
        let (tops, (wide, whole)) = (scale.tops(&layout.pages), scale.whole(&layout.pages));
        let (at, view) = (-f32::from(split.scroll.offset().y), f32::from(split.scroll.bounds().size.height).max(600.));
        let from = split.scroll.bounds().origin + split.scroll.offset();
        *split.places.borrow_mut() = layout.pages.iter().enumerate().map(|(ix, page)| {
            let (w, h) = scale.size(page);
            Bounds::new(from + point(px(scale.left(&layout.pages, ix)), px(tops[ix])), size(px(w), px(h)))
        }).collect();
        let edge = cx.theme().border;
        let (sheet, all) = (self.as_sheet(), layout.pages.len());
        let pages: Vec<_> = (0..all).filter(|ix| tops[*ix] < at + view * 1.5 && tops[*ix] + scale.size(&layout.pages[*ix]).1 > at - view * 0.5).map(|ix| {
            let (page, zoom) = (&layout.pages[ix], scale.of(&layout.pages[ix]));
            let ((w, h), marks) = (scale.size(page), marks.clone());
            let (grid, cells) = (self.grid_lines(layout, ix), self.cell_lines(layout, ix));
            div()
                .id(("word-half-page", ix))
                .absolute()
                .top(px(tops[ix]))
                .left(px(scale.left(&layout.pages, ix)))
                .w(px(w))
                .h(px(h))
                .bg(gpui::white())
                .pointer(Cursor::Text)
                .children(self.drawn.get(&ix).map(|d| d.paint()))
                .child(div().absolute().inset_0().border_l_1().border_r_1().when(!sheet || ix == 0, |d| d.border_t_1()).when(!sheet || ix + 1 == all, |d| d.border_b_1()).border_color(edge))
                .child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                    super::views::paint_page_lines(&grid, &cells, zoom, bounds, window);
                    for (_, r) in marks.iter().filter(|(page, _)| *page == ix) {
                        let at = Bounds::new(bounds.origin + point(px(r.x * zoom), px(r.y * zoom)), size(px(r.w * zoom), px(r.h * zoom)));
                        window.paint_quad(fill(at, gpui::rgba(0x2f7cf650)));
                    }
                }).absolute().top_0().left_0().size_full())
        }).collect();
        let scroll = split.scroll.clone();
        Some(div().relative().size_full().child(
            div()
                .id("word-half")
                .size_full()
                .overflow_scroll()
                .track_scroll(&scroll)
                .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.swap_halves();
                    this.press(e, window, cx);
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.swap_halves();
                    this.right_press(e, window, cx);
                }))
                .child(div().relative().w(px(wide)).min_w_full().h(px(whole)).children(pages)),
        ).scrollbar(&scroll, gpui_component::scroll::ScrollbarAxis::Vertical).into_any_element())
    }

    /// The two of them and the bar between, taken up and down by the hand; let go at an end, or pressed twice, there is one again.
    pub(super) fn halves(&mut self, own: AnyElement, other: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let (Some(other), Some(split)) = (other, self.split.as_ref()) else { return own };
        let (at, held) = (split.at, split.held);
        let (first, last) = if split.over { (other, own) } else { (own, other) };
        let theme = cx.theme().clone();
        let room: Rc<Cell<Bounds<Pixels>>> = Default::default();
        let (seen, pane) = (room.clone(), cx.entity());
        v_flex()
            .size_full()
            .relative()
            .child(canvas(move |bounds, _, _| room.set(bounds), move |_, _, window, _| {
                if !held {
                    return;
                }
                let (pane, seen) = (pane.clone(), seen.clone());
                window.on_mouse_event({
                    let (pane, seen) = (pane.clone(), seen.clone());
                    move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            let b = seen.get();
                            let to = f32::from(e.position.y - b.top()) / f32::from(b.size.height).max(1.);
                            pane.update(cx, |this, cx| {
                                if let Some(split) = &mut this.split {
                                    split.at = to.clamp(0.02, 0.98);
                                }
                                cx.notify();
                            });
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    pane.update(cx, |this, cx| {
                        if let Some(split) = &mut this.split {
                            split.held = false;
                            if !(LEAST..=1. - LEAST).contains(&split.at) {
                                this.split = None;
                            }
                        }
                        cx.notify();
                    })
                });
            }).absolute().size_full())
            .child(div().w_full().min_h_0().h(gpui::relative(at)).child(first))
            .child(
                div()
                    .id("word-split-bar")
                    .flex_none()
                    .w_full()
                    .h(px(BAR))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_t_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .pointer(Cursor::RowHeight)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if e.click_count > 1 {
                            return this.turn_split(cx);
                        }
                        if let Some(split) = &mut this.split {
                            split.held = true;
                        }
                        cx.notify();
                    }))
                    .child(div().w(px(30.)).h(px(2.)).rounded(px(1.)).bg(theme.muted_foreground.opacity(0.5))),
            )
            .child(div().w_full().min_h_0().flex_1().child(last))
            .into_any_element()
    }

    /// The way back from Focus, at the corner of the pages.
    pub(super) fn way_back(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        self.alone.then(|| {
            let back = crate::office_ui::strip_button("word-alone-off", "icons/maximize.svg", t("Focus|view"), On::Off, true, &theme).on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                window.focus(&this.focus, cx);
                this.turn_alone(cx);
            }));
            div().absolute().top(px(10.)).right(px(18.)).child(back).into_any_element()
        })
    }
}
