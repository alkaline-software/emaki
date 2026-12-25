use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    Action, Animation, AnimationExt as _, AnyElement, AnyView, App, AppContext, BoxShadow,
    Bounds, Context, ElementId, IntoElement, MouseButton, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, div, hsla,
    prelude::FluentBuilder, px,
};
use gpui_base::{
    Tooltip as BaseTooltip, TooltipOverlay as BaseTooltipOverlay,
    TooltipRequest as BaseTooltipRequest, TooltipTransition as BaseTooltipTransition,
};

use crate::{
    ActiveTheme, Placement, StyledExt,
    animation::{EffectTransition, ease_in_out_cubic, ease_out_cubic},
    kbd::Kbd,
    root::Root,
    text::Text,
};

pub(crate) fn init(_cx: &mut App) {
    // No app-level init needed — TooltipOverlay is per-window via Root.
}

/// Studio: how the application draws a hover's label, for the toolkit's
/// own (the search panel's), so a key named in it is drawn as the
/// application draws keys. Unset, the label is plain text.
static LABEL: std::sync::OnceLock<fn(SharedString, &mut Window, &mut App) -> AnyView> = std::sync::OnceLock::new();

/// The tooltip the window shows put away, and one coming called off: for
/// a list or a card that opens over its trigger. (Studio addition.)
pub fn hide_tooltips(window: &mut Window, cx: &mut App) {
    if let Some(overlay) = Root::tooltip_overlay(window, cx) {
        overlay.update(cx, |o, cx| o.hide(cx));
    }
}

/// Studio: set how a hover's label is drawn (`label`).
pub fn set_label(build: fn(SharedString, &mut Window, &mut App) -> AnyView) {
    let _ = LABEL.set(build);
}

/// Studio: a hover's label as the application draws it.
pub fn label(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    let text = text.into();
    match LABEL.get() {
        Some(build) => build(text, window, cx),
        None => Tooltip::new(text).build(window, cx),
    }
}

// ── Tooltip view (unchanged API) ────────────────────────────────────────────

enum TooltipContext {
    Text(Text),
    Element(Box<dyn Fn(&mut Window, &mut App) -> AnyElement>),
}

/// A Tooltip element that can display text or custom content,
/// with optional key binding information.
pub struct Tooltip {
    style: StyleRefinement,
    content: TooltipContext,
    key_binding: Option<Kbd>,
    action: Option<(Box<dyn Action>, Option<SharedString>)>,
}

impl Tooltip {
    /// Create a Tooltip with a text content.
    pub fn new(text: impl Into<Text>) -> Self {
        Self {
            style: StyleRefinement::default(),
            content: TooltipContext::Text(text.into()),
            key_binding: None,
            action: None,
        }
    }

    /// Create a Tooltip with a custom element.
    pub fn element<E, F>(builder: F) -> Self
    where
        E: IntoElement,
        F: Fn(&mut Window, &mut App) -> E + 'static,
    {
        Self {
            style: StyleRefinement::default(),
            key_binding: None,
            action: None,
            content: TooltipContext::Element(Box::new(move |window, cx| {
                builder(window, cx).into_any_element()
            })),
        }
    }

    /// Set Action to display key binding information for the tooltip if it exists.
    pub fn action(mut self, action: &dyn Action, context: Option<&str>) -> Self {
        self.action = Some((action.boxed_clone(), context.map(SharedString::new)));
        self
    }

    /// Set KeyBinding information for the tooltip.
    pub fn key_binding(mut self, key_binding: Option<Kbd>) -> Self {
        self.key_binding = key_binding;
        self
    }

    /// Build the tooltip and return it as an `AnyView`.
    pub fn build(self, _: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| self).into()
    }
}

impl FluentBuilder for Tooltip {}
impl Styled for Tooltip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key_binding = if let Some(key_binding) = &self.key_binding {
            Some(key_binding.clone())
        } else {
            if let Some((action, context)) = &self.action {
                Kbd::binding_for_action(
                    action.as_ref(),
                    context.as_ref().map(|s| s.as_ref()),
                    window,
                )
            } else {
                None
            }
        };

        div().child(
            // Wrap in a child, to ensure the left margin is applied to the tooltip
            BaseTooltip::new("tooltip-popup")
                .h_flex()
                .font_family(cx.theme().font_family.clone())
                // Room for the shadow, which `render_tooltip` lays under it.
                .m(MARGIN)
                .bg(cx.theme().tokens.popover)
                .text_color(cx.theme().popover_foreground)
                .bg(cx.theme().tokens.popover)
                .border_1()
                .border_color(cx.theme().border)
                .rounded(RADIUS)
                .justify_between()
                .py_0p5()
                .px_2()
                .text_sm()
                .gap_3()
                .refine_style(&self.style)
                .map(|this| {
                    this.child(div().map(|this| match self.content {
                        TooltipContext::Text(ref text) => this.child(text.clone()),
                        TooltipContext::Element(ref builder) => this.child(builder(window, cx)),
                    }))
                })
                .when_some(key_binding, |this, kbd| {
                    this.child(
                        div()
                            .text_xs()
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground)
                            .child(kbd.appearance(false)),
                    )
                }),
        )
    }
}

// ── Managed tooltip system ──────────────────────────────────────────────────

/// Duration of the slide-down enter animation.
const ENTER_DURATION: Duration = Duration::from_millis(160);
/// The room round a tooltip's card, and its corner. (Studio addition.)
const MARGIN: Pixels = px(12.);
const RADIUS: Pixels = px(6.);

/// The card's shadow at so much of its strength: `shadow_md`'s.
/// (Studio addition.)
fn shadow_at(amount: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow { color: hsla(0., 0., 0., 0.1 * amount), offset: gpui::point(px(0.), px(4.)), blur_radius: px(6.), spread_radius: px(-1.), inset: false },
        BoxShadow { color: hsla(0., 0., 0., 0.1 * amount), offset: gpui::point(px(0.), px(2.)), blur_radius: px(4.), spread_radius: px(-2.), inset: false },
    ]
}

/// How solid the card stands and how much of its shadow, at `t` from 0,
/// away, to 1, there. gpui adds up the alpha of what it lays on
/// something half clear, so over a window that lets what is under it
/// through, a card half there over its own shadow came out darker than
/// both and turned light only at its end. The body is whole before the
/// shadow comes, and the shadow goes before the body. (Studio addition.)
fn lift(t: f32) -> (f32, f32) {
    const BODY: f32 = 0.6;
    (ease_out_cubic((t / BODY).min(1.)), ease_out_cubic(((t - BODY) / (1. - BODY)).clamp(0., 1.)))
}

/// The card with its shadow under it, the two at `t` (`lift`), risen
/// `rise` short of its place. (Studio addition.)
fn lifted(content_view: AnyView, t: f32, rise: f32) -> gpui::Div {
    let (body, shadow) = lift(t);
    div()
        .relative()
        .top(px(rise))
        .opacity(body)
        .child(div().absolute().inset(MARGIN).rounded(RADIUS).shadow(shadow_at(shadow)))
        .child(content_view)
}
/// Duration of the position-slide animation when switching tooltips.
const SLIDE_DURATION: Duration = Duration::from_millis(200);
pub(crate) fn render_tooltip(
    content_view: AnyView,
    transition: BaseTooltipTransition,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    match transition {
        // Studio: in, the body solid before its shadow comes; out, the
        // shadow gone before the body fades where it stood.
        BaseTooltipTransition::Enter { epoch } => {
            return div()
                .with_animation(
                    ElementId::NamedInteger("tooltip-enter".into(), epoch as u64),
                    Animation::new(ENTER_DURATION),
                    move |d, t| d.child(lifted(content_view.clone(), t, 4. * (1. - ease_out_cubic(t)))),
                )
                .into_any_element();
        }
        BaseTooltipTransition::Leave { epoch } => {
            return div()
                .with_animation(
                    ElementId::NamedInteger("tooltip-leave".into(), epoch as u64),
                    Animation::new(gpui_base::TOOLTIP_LEAVE),
                    move |d, t| d.child(lifted(content_view.clone(), 1. - t, 0.)),
                )
                .into_any_element();
        }
        _ => {}
    }
    div().child(div().relative().child(div().absolute().inset(MARGIN).rounded(RADIUS).shadow(shadow_at(1.))).child(content_view)).map(|element| match transition {
        BaseTooltipTransition::Switch {
            epoch,
            previous,
            current,
        } => {
            let same_row = (current.origin.y - previous.origin.y).abs() < px(10.);
            if !same_row {
                return element.into_any_element();
            }
            let dx = current.center().x - previous.center().x;
            EffectTransition::new(SLIDE_DURATION)
                .ease(ease_in_out_cubic)
                .slide_x(-dx, px(0.))
                .apply(
                    element,
                    ElementId::NamedInteger("tooltip-slide".into(), epoch as u64),
                )
                .into_any_element()
        }
        _ => element.into_any_element(),
    })
}

// ── Extension trait for managed tooltips ─────────────────────────────────────

// ── Shared tooltip state for components ─────────────────────────────────────

/// Shared tooltip state that components (Button, Switch, Checkbox, Radio, etc.)
/// can embed to get `.tooltip()` support with minimal boilerplate.
#[derive(Default)]
pub(crate) struct ComponentTooltip {
    pub text: Option<(
        SharedString,
        Option<(Rc<Box<dyn Action>>, Option<SharedString>)>,
    )>,
    pub builder: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyView>>,
}

impl ComponentTooltip {
    /// Apply this tooltip to a `Stateful<Div>` (or any `ManagedTooltipExt` element).
    pub fn apply<E: ManagedTooltipExt>(self, el: E) -> E {
        if let Some(builder) = self.builder {
            el.managed_tooltip(move |window, cx| builder(window, cx))
        } else if let Some((text, action)) = self.text {
            el.managed_tooltip(move |window, cx| {
                Tooltip::new(text.clone())
                    .when_some(action.clone(), |this, (action, context)| {
                        this.action(
                            action.boxed_clone().as_ref(),
                            context.as_ref().map(|c| c.as_ref()),
                        )
                    })
                    .build(window, cx)
            })
        } else {
            el
        }
    }
}

// ── Internal managed tooltip trait ──────────────────────────────────────────

/// Public so an application's own element gets the tooltip a `Button`
/// has: one that comes in, and slides to the next element hovered on
/// the same row. (Studio addition: upstream keeps it to the crate.)
pub trait ManagedTooltipExt:
    StatefulInteractiveElement + crate::ElementExt + Sized
{
    fn managed_tooltip(
        self,
        build_tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.managed_tooltip_with_placement(None, build_tooltip)
    }

    fn managed_tooltip_at(
        self,
        placement: Placement,
        build_tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.managed_tooltip_with_placement(Some(placement), build_tooltip)
    }

    fn managed_tooltip_with_placement(
        self,
        preferred_placement: Option<Placement>,
        build_tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        let build_tooltip = Rc::new(build_tooltip);
        let trigger_bounds_cell: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
        let bounds_writer = trigger_bounds_cell.clone();

        self.on_prepaint(move |bounds, window, cx| {
            bounds_writer.set(bounds);
            // A hitbox of the trigger's own, which a view replayed from the
            // window's cache keeps with its id (Studio addition).
            let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal).id;
            // Drawn with the pointer on it: the tooltip showing is not
            // left without a trigger (`TooltipOverlay::claim_by`).
            if bounds.contains(&window.mouse_position()) {
                if let Some(overlay) = Root::tooltip_overlay(window, cx) {
                    overlay.read(cx).claim_by(hitbox);
                }
            }
        })
        .on_hover({
            let trigger_bounds_cell = trigger_bounds_cell.clone();
            let build_tooltip = build_tooltip.clone();
            move |hovered, window, cx| {
                // A finger has no pointer to hover with: after a tap gpui
                // keeps the pointer where the finger was, and what is under
                // it would show its tooltip and keep it. (Studio addition.)
                if *hovered && window.last_input_was_touch() {
                    return;
                }
                if let Some(overlay) = Root::tooltip_overlay(window, cx) {
                    if *hovered {
                        let bounds = trigger_bounds_cell.get();
                        overlay.update(cx, |o: &mut BaseTooltipOverlay, cx| {
                            let build = build_tooltip.clone();
                            let request = BaseTooltipRequest::new(bounds, move |window, cx| {
                                build(window, cx)
                            });
                            let request = match preferred_placement {
                                Some(placement) => request.placement(placement),
                                None => request,
                            };
                            o.request_show(request, window, cx);
                        });
                    } else {
                        overlay.update(cx, |o: &mut BaseTooltipOverlay, cx| {
                            o.request_hide_from(trigger_bounds_cell.get(), window, cx);
                        });
                    }
                }
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if let Some(overlay) = Root::tooltip_overlay(window, cx) {
                overlay.update(cx, |overlay, cx| {
                    overlay.hide(cx);
                });
            }
        })
    }
}

impl<E: StatefulInteractiveElement + crate::ElementExt> ManagedTooltipExt for E {}
