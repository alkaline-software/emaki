//! A model turned where it stands: Office's round handle in its middle, and
//! the ready views, each drawn as this model from there.

use std::sync::Arc;

use cursors::{Cursor, Pointer as _};
use gpui::*;
use gpui_component::{ActiveTheme as _, Icon, Sizable as _};
use serde_json::{json, Value};

use super::{Model, VIEWS};
use crate::i18n::{phrase, t};
use crate::office_ui::{Card, Cell, Cells, Face, Picked, Picker};
use crate::parts::draw;
use crate::ribbon::{call, does, named, Hue, Ribbon, Set};
use crate::widgets::{float_shadow, Lights as _};

pub enum ModelEvent {
    /// Turned: the model as it is now, to be put in place of the one there with its frame's middle where it was (`Model::size`).
    Turned(Model),
}

pub struct ModelView {
    now: Option<Model>,
    drag: Option<(Point<Pixels>, Model)>,
    drawn: Option<(Model, (u32, u32), Arc<RenderImage>)>,
    picker: Entity<Picker>,
    _picked: Subscription,
}

impl EventEmitter<ModelEvent> for ModelView {}

/// The handle's side.
const HANDLE: f32 = 34.;

impl ModelView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| Picker::new(window, cx));
        cx.observe(&picker, |_, _, cx| cx.notify()).detach();
        let _picked = cx.subscribe(&picker, |this, _, e: &Picked, cx| {
            this.run("model.view", &json!({ "id": e.key }), cx);
        });
        ModelView { now: None, drag: None, drawn: None, picker, _picked }
    }

    /// The model it is over, as the host has it: said whenever it is drawn. One being turned is its own till the button is let go.
    pub fn show(&mut self, model: &Model, _: &mut Context<Self>) {
        if self.drag.is_none() {
            self.now = Some(model.clone());
        }
    }

    /// One of the commands of its page (`owns`).
    pub fn run(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        let Some(now) = &self.now else { return false };
        let to = match cmd {
            "model.view" => now.viewed(with["id"].as_str().unwrap_or("front")),
            "model.reset" => now.viewed("front"),
            _ => return false,
        };
        self.now = Some(to.clone());
        cx.emit(ModelEvent::Turned(to));
        cx.notify();
        true
    }

    /// For a script: `turn=60,20`, `view=top`.
    pub fn step(&mut self, what: &str, with: &str, _: &mut Window, cx: &mut Context<Self>) -> bool {
        match what {
            "turn" => {
                let of: Vec<f32> = with.split(',').filter_map(|v| v.parse().ok()).collect();
                let (Some(now), [x, y]) = (&self.now, &of[..]) else { return false };
                let to = now.turned(*x, *y);
                self.now = Some(to.clone());
                cx.emit(ModelEvent::Turned(to));
                true
            }
            _ => self.run(&format!("model.{what}"), &json!({ "id": with }), cx),
        }
    }

    /// The card of ready views, from under a tool.
    pub fn drop_views(&mut self, tool: &'static str, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = &self.now else { return };
        // What a named cell of the card leaves for its picture.
        let (w, h) = (84. * window.scale_factor(), 64. * window.scale_factor());
        let cells = VIEWS
            .iter()
            .map(|(id, words, ..)| {
                let one = now.viewed(id);
                let picture = one.picture((w as u32, h as u32)).and_then(draw::shown);
                Cell { key: (*id).into(), words: t(words).to_string().into(), face: Face::Plain(picture) }
            })
            .collect();
        self.picker.update(cx, |p, cx| p.open(tool, under, Card::Cells(Cells { cells, across: 4, size: (92., 72.), named: true, chosen: None, more: Vec::new() }), window, cx));
    }

    /// The card put away. Whether it was out.
    pub fn put_away(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let out = self.picker.read(cx).out().is_some();
        self.picker.update(cx, |p, cx| p.close(window, cx));
        out
    }

    pub fn name(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        self.picker.read(cx).name(scrollers);
    }
}

impl Render for ModelView {
    /// As large as the frame the host puts it in.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(now) = self.now.clone() else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let entity = cx.entity();
        // It is drawn over the room its frame has, and past it as it is turned: the frame follows once it is let go.
        let was = self.drag.as_ref().map(|d| d.1.size());
        let (own, scale) = (now.size(), window.scale_factor());
        let held = entity.clone();
        let body = canvas(
            move |bounds, window, cx| {
                let frame = was.unwrap_or(own);
                let zoom = f32::from(bounds.size.width) / frame.0.max(1.);
                let (w, h) = (own.0 * zoom, own.1 * zoom);
                let size_px = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
                let _ = window;
                held.update(cx, |this, cx| {
                    let stale = this.drawn.as_ref().is_none_or(|d| d.0 != now || d.1 != size_px);
                    if stale {
                        let made = now.picture(size_px).and_then(draw::shown).map(|p| (now.clone(), size_px, p));
                        if let Some((_, _, was)) = std::mem::replace(&mut this.drawn, made) {
                            cx.defer(move |cx| cx.drop_image(was, None));
                        }
                    }
                    let picture = this.drawn.as_ref().map(|d| d.2.clone());
                    (picture, Bounds::centered_at(bounds.center(), size(px(w), px(h))))
                })
            },
            |_, (picture, at), window, _| {
                if let Some(picture) = picture {
                    let _ = window.paint_image(at, at, Corners::default(), picture, 0, false);
                }
            },
        )
        .absolute()
        .inset_0();
        // Heard over the whole window while the button is held: a listener is put in as things are painted.
        let follow = self.drag.is_some().then(|| {
            let entity = entity.clone();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (on, off) = (entity.clone(), entity.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            on.update(cx, |this, cx| {
                                if let Some((from, was)) = &this.drag {
                                    let by = e.position - *from;
                                    this.now = Some(was.turned(by.x.into(), by.y.into()));
                                    cx.notify();
                                }
                            });
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            off.update(cx, |this, cx| {
                                if this.drag.take().is_some() {
                                    if let Some(now) = this.now.clone() {
                                        cx.emit(ModelEvent::Turned(now));
                                    }
                                    cx.notify();
                                }
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        let room = window.viewport_size();
        let handle = div()
            .id("part-model-turn")
            .size(px(HANDLE))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.popover.opacity(0.92))
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            .pointer(Cursor::Turn)
            .lights("part-model-turn", theme.foreground.opacity(0.07))
            .child(Icon::default().path("icons/rotate.svg").with_size(px(18.)).text_color(theme.foreground))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(now) = this.now.clone() {
                        this.drag = Some((e.position, now));
                        cx.notify();
                    }
                }),
            );
        div()
            .relative()
            .size_full()
            .child(body)
            .children(follow)
            .child(div().absolute().inset_0().flex().items_center().justify_center().child(handle))
            .child(deferred(anchored().position(Point::default()).child(div().relative().w(room.width).h(room.height).child(self.picker.clone()))).with_priority(1))
            .into_any_element()
    }
}

/// A view with models in it.
pub trait Turns: Ribbon {
    fn model(&self) -> &Entity<ModelView>;
}

/// Whether a command is a model's: the host's `Ribbon::command` gives it to `ModelView::run`.
pub fn owns(cmd: &str) -> bool {
    cmd.starts_with("model.")
}

/// The page of tools of a model.
pub fn page<V: Turns>() -> Vec<Set<V>> {
    vec![named(
        Hue::Look,
        vec![
            call("part-model-views", "icons/cube.svg", phrase("3D Model Views"), |v: &mut V, window, cx| {
                let Some(under) = v.anchors().borrow().get("part-model-views").copied() else { return };
                v.model().clone().update(cx, |m, cx| m.drop_views("part-model-views", under, window, cx));
            }),
            does("part-model-reset", "icons/rotate-clockwise.svg", phrase("Reset 3D Model"), "model.reset", json!({})),
        ],
    )]
}
