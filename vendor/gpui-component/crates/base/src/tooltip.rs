use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, AnyView, App, Bounds, Context, Div, ElementId, HitboxId, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, RenderOnce, Role, Stateful, StatefulInteractiveElement, Styled,
    Task, Window, canvas, deferred, div, prelude::FluentBuilder as _, px,
};

use crate::{Placement, Positioner};

const WINDOW_MARGIN: Pixels = px(4.);
const GRACE_PERIOD: Duration = Duration::from_millis(300);
const SHOW_DELAY: Duration = Duration::from_millis(500);
/// How long a tooltip takes to fade out where it stood. (Studio addition:
/// upstream's went from one frame to the next.)
pub const LEAVE_DURATION: Duration = Duration::from_millis(120);

thread_local! {
    static ROOM: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, Pixels>> = Default::default();
}

/// Keeps every tooltip of `window` this far in from its edges. (Studio
/// addition: a window drawn as a card inside clear room for its shadow
/// had tooltips stand out past the card, in that room.)
pub fn keep_tooltips_in(window: &Window, margin: Pixels) {
    ROOM.with(|r| r.borrow_mut().insert(window.window_handle().window_id(), margin));
}

fn margin_of(window: &Window) -> Pixels {
    ROOM.with(|r| r.borrow().get(&window.window_handle().window_id()).copied()).unwrap_or(WINDOW_MARGIN)
}

type TooltipBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;
type TooltipRenderer = Rc<dyn Fn(AnyView, TooltipTransition, &mut Window, &mut App) -> AnyElement>;

/// An unstyled tooltip popup.
///
/// This corresponds to Base UI's `Tooltip.Popup`: it owns the accessible
/// tooltip role and accepts application-owned content and presentation.
#[derive(IntoElement)]
pub struct Tooltip {
    base: Stateful<Div>,
}

impl Tooltip {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: div().id(id).role(Role::Tooltip),
        }
    }
}

impl Styled for Tooltip {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for Tooltip {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(children);
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.base
    }
}

/// Content requested by a tooltip trigger.
#[derive(Clone)]
pub struct TooltipRequest {
    build: TooltipBuilder,
    trigger_bounds: Bounds<Pixels>,
    preferred_placement: Option<Placement>,
}

impl TooltipRequest {
    pub fn new(
        trigger_bounds: Bounds<Pixels>,
        build: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        Self {
            build: Rc::new(build),
            trigger_bounds,
            preferred_placement: None,
        }
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.preferred_placement = Some(placement);
        self
    }
}

/// Presentation transition requested by the Base tooltip lifecycle.
#[derive(Clone, Copy, Debug)]
pub enum TooltipTransition {
    Enter {
        epoch: usize,
    },
    Switch {
        epoch: usize,
        previous: Bounds<Pixels>,
        current: Bounds<Pixels>,
    },
    /// Going: drawn where it stood until `LEAVE_DURATION` is up, taking
    /// no pointer. (Studio addition.)
    Leave {
        epoch: usize,
    },
}

/// Per-window tooltip provider and overlay.
pub struct TooltipOverlay {
    content: Option<TooltipRequest>,
    /// The tooltip going, and its fade's epoch. (Studio addition.)
    leaving: Option<(TooltipRequest, usize)>,
    previous_bounds: Option<Bounds<Pixels>>,
    epoch: usize,
    had_recent_tooltip: bool,
    animation_epoch: usize,
    is_switching: bool,
    show_task: Option<Task<()>>,
    hide_task: Option<Task<()>>,
    renderer: TooltipRenderer,
    /// Whether a trigger under the pointer was drawn this frame
    /// (`claim`). (Studio addition: a tooltip whose trigger went away
    /// without the pointer leaving it, a sheet closed by a key or a
    /// show landing after its trigger had gone, stayed for good.)
    claimed: Rc<Cell<bool>>,
    /// The hitbox of the trigger that claimed last (Studio addition): a
    /// view the window replays from its cache lays nothing out and so
    /// claims nothing, but its hitboxes are replayed with their ids, so
    /// the pointer on this one says the trigger is still there.
    held: Rc<Cell<Option<HitboxId>>>,
    /// Where the trigger whose show is waiting stands (Studio addition).
    pending: Option<Bounds<Pixels>>,
}

impl TooltipOverlay {
    pub fn new() -> Self {
        Self {
            content: None,
            leaving: None,
            previous_bounds: None,
            epoch: 0,
            had_recent_tooltip: false,
            animation_epoch: 0,
            is_switching: false,
            show_task: None,
            hide_task: None,
            renderer: Rc::new(|view, _, _, _| div().child(view).into_any_element()),
            claimed: Rc::new(Cell::new(false)),
            held: Rc::new(Cell::new(None)),
            pending: None,
        }
    }

    pub fn render_with(
        mut self,
        renderer: impl Fn(AnyView, TooltipTransition, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.renderer = Rc::new(renderer);
        self
    }

    fn next_epoch(&mut self) -> usize {
        self.epoch += 1;
        self.epoch
    }

    /// The tooltip showing put away, fading where it stood. (Studio
    /// addition.)
    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(content) = self.content.take() else { return };
        self.animation_epoch += 1;
        let epoch = self.animation_epoch;
        self.leaving = Some((content, epoch));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE_DURATION + Duration::from_millis(20)).await;
            let _ = this.update(cx, |this, cx| {
                if this.leaving.as_ref().is_some_and(|(_, e)| *e == epoch) {
                    this.leaving = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn request_show(
        &mut self,
        content: TooltipRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hide_task = None;
        let was_visible = self.content.is_some();
        if was_visible || self.had_recent_tooltip {
            self.previous_bounds = self.content.as_ref().map(|content| content.trigger_bounds);
            self.content = Some(content);
            self.show_task = None;
            self.is_switching = was_visible;
            self.animation_epoch += 1;
            cx.notify();
            return;
        }

        let epoch = self.next_epoch();
        self.pending = Some(content.trigger_bounds);
        self.show_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SHOW_DELAY).await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.epoch == epoch {
                    this.content = Some(content);
                    this.leaving = None;
                    this.previous_bounds = None;
                    this.is_switching = false;
                    this.animation_epoch += 1;
                    cx.notify();
                }
            });
        }));
    }

    /// `request_hide`, from the trigger at `from` as the pointer leaves
    /// it (Studio addition): nothing, when another trigger's tooltip shows
    /// or waits. The pointer carried in one move from a trigger in one
    /// view onto one in another is heard entering the second before it
    /// is heard leaving the first, and the leaving hid the new tooltip.
    pub fn request_hide_from(&mut self, from: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.content.as_ref().map(|content| content.trigger_bounds);
        if showing.is_some_and(|b| b != from) || (showing.is_none() && self.pending.is_some_and(|b| b != from)) {
            return;
        }
        self.request_hide(window, cx);
    }

    pub fn request_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_task = None;
        if self.content.is_none() {
            return;
        }
        let epoch = self.next_epoch();
        self.had_recent_tooltip = true;
        self.hide_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(GRACE_PERIOD).await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.epoch == epoch {
                    this.let_go(cx);
                    this.previous_bounds = None;
                    this.had_recent_tooltip = false;
                    cx.notify();
                }
            });
        }));
    }

    /// Said by a trigger as it is drawn with the pointer on it: the
    /// tooltip showing still has something to belong to.
    pub fn claim(&self) {
        self.claimed.set(true);
    }

    /// `claim`, by a trigger with a hitbox of its own, which keeps the
    /// tooltip in the frames its view is replayed from the cache.
    pub fn claim_by(&self, hitbox: HitboxId) {
        self.claimed.set(true);
        self.held.set(Some(hitbox));
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        let changed = self.content.is_some()
            || self.previous_bounds.is_some()
            || self.had_recent_tooltip
            || self.show_task.is_some()
            || self.hide_task.is_some();
        self.let_go(cx);
        self.previous_bounds = None;
        self.had_recent_tooltip = false;
        self.is_switching = false;
        self.show_task = None;
        self.hide_task = None;
        if changed {
            cx.notify();
        }
    }
}

impl Default for TooltipOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for TooltipOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(content) = self.content.as_ref() else {
            // One going is drawn where it stood until its fade is done.
            let Some((leaving, epoch)) = self.leaving.as_ref() else {
                return div().into_any_element();
            };
            let view = (leaving.build)(window, cx);
            let rendered = (self.renderer)(view, TooltipTransition::Leave { epoch: *epoch }, window, cx);
            return deferred(
                TooltipPositioner::new(leaving.trigger_bounds).margin(margin_of(window))
                    .when_some(leaving.preferred_placement, |this, placement| this.placement(placement))
                    .child(rendered),
            )
            .with_priority(2)
            .into_any_element();
        };
        let view = (content.build)(window, cx);
        let transition = match (self.is_switching, self.previous_bounds) {
            (true, Some(previous)) => TooltipTransition::Switch {
                epoch: self.animation_epoch,
                previous,
                current: content.trigger_bounds,
            },
            _ => TooltipTransition::Enter {
                epoch: self.animation_epoch,
            },
        };
        let rendered = (self.renderer)(view, transition, window, cx);
        // Deferred, this is prepainted after every trigger in the window:
        // with none under the pointer drawn this frame, and no hide
        // already on its way, the tooltip has lost its trigger and goes.
        // A trigger in a view replayed from the window's cache is not
        // laid out and claims nothing; the pointer on the hitbox that
        // claimed last, which the replay keeps, says it is still there.
        self.claimed.set(false);
        let (claimed, held) = (self.claimed.clone(), self.held.clone());
        let this = cx.entity().downgrade();
        let orphan = canvas(
            move |_, window, cx| {
                if !claimed.get() && !held.get().is_some_and(|id| id.is_hovered(window)) {
                    let this = this.clone();
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |o, cx| {
                            if !o.claimed.get() && o.hide_task.is_none() {
                                o.hide(cx);
                            }
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        deferred(
            TooltipPositioner::new(content.trigger_bounds).margin(margin_of(window))
                .when_some(content.preferred_placement, |this, placement| {
                    this.placement(placement)
                })
                .child(div().relative().child(rendered).child(orphan)),
        )
        .with_priority(2)
        .into_any_element()
    }
}

/// An unstyled tooltip positioner with viewport-aware flipping and clamping.
///
/// This is a tooltip-named view of [`crate::Positioner`]'s side placement. It
/// adds no element of its own; the shared positioner is what gets rendered.
pub struct TooltipPositioner(Positioner);

impl TooltipPositioner {
    pub fn new(trigger_bounds: Bounds<Pixels>) -> Self {
        Self(Positioner::side(trigger_bounds).margin(WINDOW_MARGIN))
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.0 = self.0.placement(placement);
        self
    }

    /// (Studio addition.)
    pub fn margin(mut self, margin: Pixels) -> Self {
        self.0 = self.0.margin(margin);
        self
    }
}

impl ParentElement for TooltipPositioner {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.0.extend(elements);
    }
}

impl IntoElement for TooltipPositioner {
    type Element = Positioner;

    fn into_element(self) -> Self::Element {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, point, size};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[gpui::test]
    fn provider_owns_grace_switch_and_dismiss(cx: &mut gpui::TestAppContext) {
        let state = cx.update(|cx| cx.new(|_| TooltipOverlay::new()));
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            state.update(cx, |tooltip, cx| {
                tooltip.had_recent_tooltip = true;
                tooltip.request_show(
                    TooltipRequest::new(bounds(0., 0., 20., 20.), |_, _| {
                        panic!("content is not rendered by this lifecycle test")
                    }),
                    window,
                    cx,
                );
            });
        });
        cx.update(|_, cx| assert!(state.read(cx).content.is_some()));

        cx.update(|_, cx| {
            state.update(cx, |tooltip, cx| tooltip.hide(cx));
        });
        cx.update(|_, cx| assert!(state.read(cx).content.is_none()));
    }
}
