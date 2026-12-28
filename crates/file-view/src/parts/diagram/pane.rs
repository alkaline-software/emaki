//! The text pane: a diagram's words as an outline, a line an item, beside
//! it. Return makes another, Tab takes one a level down and ⇧Tab up, and an
//! empty one goes at ⌫. What is written is on the diagram at once.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::input::{Backspace, Enter, IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp, OutdentInline};
use gpui_component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};

use super::{Add, Diagram};
use crate::i18n::t;
use crate::office_ui::{strip_button, Lit};
use crate::scroll::Scrollers;
use crate::widgets::{chosen, float_shadow, next_frame, swallow_click};

pub enum TextPaneEvent {
    /// The diagram as it is now, to be put in place of the one there.
    Changed(Diagram),
    /// The item the caret is in.
    Chosen(usize),
    /// A picture is asked for, for an item of a layout that has them.
    Picture(usize),
    /// Put away by its own button, or by Escape.
    Gone,
}

struct Line {
    field: Entity<InputState>,
    /// The words last put in it, to tell a person's from ours.
    said: String,
    _sub: Subscription,
}

pub struct TextPane {
    diagram: Option<Diagram>,
    lines: Vec<Line>,
    here: usize,
    out: bool,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl EventEmitter<TextPaneEvent> for TextPane {}

/// A break inside an item, as a line of one field shows it.
const BREAK: &str = " ↵ ";
const ROW: f32 = 28.;
pub(super) const WIDE: f32 = 250.;

impl TextPane {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        TextPane { diagram: None, lines: Vec::new(), here: 0, out: false, scroll: ScrollHandle::new(), focus: cx.focus_handle() }
    }

    pub fn is_out(&self) -> bool {
        self.out && self.diagram.is_some()
    }

    /// The item the caret was last in: what Add Shape, Promote and the rest are done to.
    pub fn here(&self) -> usize {
        self.here
    }

    /// Out or away, for the tool that turns it.
    pub fn turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.out = !self.out;
        if self.out {
            self.to(self.here, window, cx);
        }
        cx.notify();
    }

    /// The diagram chosen, at each change of it or of what is chosen, and
    /// none with no diagram chosen. A line that says what it said is left as
    /// it is, caret and all.
    pub fn show(&mut self, diagram: Option<Diagram>, window: &mut Window, cx: &mut Context<Self>) {
        let same = match (&self.diagram, &diagram) {
            (Some(a), Some(b)) => a == b && self.lines.len() == b.items().len(),
            (None, None) => true,
            _ => false,
        };
        self.diagram = diagram;
        if !same {
            self.lay(window, cx);
            cx.notify();
        }
    }

    /// A press on the diagram chose an item: the caret goes to its line, where the pane is out.
    pub fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.here = at.min(self.lines.len().saturating_sub(1));
        if self.is_out() {
            self.to(self.here, window, cx);
        }
        cx.notify();
    }

    /// Said to the window's router as it is drawn.
    pub fn name(&self, scrollers: &Scrollers) {
        if self.is_out() {
            scrollers.name(&self.scroll);
        }
    }

    /// The fields made to be the diagram's lines.
    fn lay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words: Vec<String> = self.diagram.iter().flat_map(|d| d.items()).map(|i| i.text.replace('\n', BREAK)).collect();
        self.lines.truncate(words.len());
        for (at, text) in words.into_iter().enumerate() {
            if let Some(line) = self.lines.get_mut(at) {
                if line.said != text {
                    line.said = text.clone();
                    line.field.update(cx, |s, cx| s.set_value(text, window, cx));
                }
                continue;
            }
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(format!("[{}]", t("Text"))));
            field.update(cx, |s, cx| s.set_value(text.clone(), window, cx));
            let _sub = cx.subscribe_in(&field, window, |this, field, e: &InputEvent, _, cx| {
                let Some(at) = this.lines.iter().position(|l| l.field == *field) else { return };
                match e {
                    InputEvent::Change => {
                        let now = field.read(cx).value().to_string();
                        if this.lines[at].said != now {
                            this.lines[at].said = now.clone();
                            this.change(|d| d.set_text(at, &now.replace(BREAK, "\n")), cx);
                        }
                    }
                    InputEvent::Focus if this.here != at => {
                        this.here = at;
                        cx.emit(TextPaneEvent::Chosen(at));
                        cx.notify();
                    }
                    _ => {}
                }
            });
            self.lines.push(Line { field, said: text, _sub });
        }
        self.here = self.here.min(self.lines.len().saturating_sub(1));
    }

    fn change(&mut self, change: impl FnOnce(&mut Diagram), cx: &mut Context<Self>) {
        let Some(d) = self.diagram.as_mut() else { return };
        change(d);
        cx.emit(TextPaneEvent::Changed(d.clone()));
        cx.notify();
    }

    /// The caret to a line's end.
    fn to(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.here = at;
        self.scroll.scroll_to_item(at);
        if let Some(line) = self.lines.get(at) {
            line.field.update(cx, |s, cx| {
                s.focus(window, cx);
                let end = s.value().len();
                s.set_selected_range(end..end, cx);
            });
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.here;
        // Under one that has things under it the new one is its first, as in an outline.
        let deeper = self.diagram.as_ref().is_some_and(|d| !d.under(at).is_empty());
        let mut to = None;
        self.change(
            |d| {
                to = if deeper { d.add(Some(at + 1), Add::Before) } else { d.add(Some(at), Add::After) };
            },
            cx,
        );
        self.lay(window, cx);
        if let Some(to) = to {
            self.to(to, window, cx);
        }
    }

    fn level(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.here;
        self.change(
            |d| {
                if down { d.demote(at) } else { d.promote(at) };
            },
            cx,
        );
        self.to(at, window, cx);
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.here.checked_add_signed(by).filter(|t| *t < self.lines.len()) {
            self.to(to, window, cx);
        }
    }
}

impl Render for TextPane {
    /// A card as tall as it needs to be, `WIDE` wide: the host lays it beside the diagram (`page`'s doc).
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let there = chosen("part-diagram-pane", self.is_out());
        let Some(diagram) = self.diagram.clone().filter(|_| there > 0.) else { return div().into_any_element() };
        let theme = cx.theme().clone();
        let pictures = diagram.layout().pictures();
        let tall = (f32::from(window.viewport_size().height) * 0.6).min(360.);
        let rows = self.lines.iter().zip(diagram.items()).enumerate().map(|(at, (line, item))| {
            let here = at == self.here;
            h_flex()
                .id(("part-diagram-line", at))
                .h(px(ROW))
                .flex_shrink_0()
                .pl(px(8. + 14. * f32::from(item.level)))
                // The bar's room, so it stands clear of the button at the end.
                .pr(px(14.))
                .gap(px(6.))
                .child(div().flex_shrink_0().size(px(if item.level == 0 { 5. } else { 4. })).rounded_full().bg(if here { theme.primary } else { theme.muted_foreground }))
                .child(div().flex_1().min_w_0().child(Input::new(&line.field).appearance(false).bordered(false).small()))
                .when(pictures && item.level == 0, |d| {
                    d.child(strip_button(format!("part-diagram-picture-{at}"), "icons/photo.svg", t("Insert Picture"), if item.picture.is_some() { Lit::On } else { Lit::Off }, true, &theme).on_click(cx.listener(move |_, _, window, cx| {
                        swallow_click(window, cx);
                        cx.emit(TextPaneEvent::Picture(at));
                    })))
                })
        });
        v_flex()
            .id("part-diagram-pane")
            .track_focus(&self.focus)
            .occlude()
            .min_h_0()
            .w(px(WIDE))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_size(px(12.5))
            .text_color(theme.popover_foreground)
            .shadow(float_shadow(&theme))
            .opacity(there)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex().h(px(34.)).flex_shrink_0().pl(px(12.)).pr(px(4.)).justify_between().child(div().font_weight(FontWeight::SEMIBOLD).child(t("Text Pane"))).child(strip_button("part-diagram-pane-close", "icons/close.svg", t("Close"), Lit::Off, true, &theme).on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.out = false;
                    cx.emit(TextPaneEvent::Gone);
                    cx.notify();
                }))),
            )
            .child(
                v_flex().relative().min_h_0().child(v_flex()
                    .id("part-diagram-lines")
                    .min_h_0()
                    .max_h(px(tall))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pb(px(8.))
                    .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                        cx.stop_propagation();
                        this.enter(window, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                        cx.stop_propagation();
                        this.level(true, window, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                        cx.stop_propagation();
                        this.level(false, window, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        cx.stop_propagation();
                        this.step(-1, window, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        cx.stop_propagation();
                        this.step(1, window, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &Backspace, window, cx| {
                        let at = this.here;
                        let empty = this.lines.get(at).is_some_and(|l| l.field.read(cx).value().is_empty());
                        if !empty || this.lines.len() < 2 {
                            return;
                        }
                        cx.stop_propagation();
                        this.change(
                            |d| {
                                d.remove(at);
                            },
                            cx,
                        );
                        this.lay(window, cx);
                        this.to(at.saturating_sub(1), window, cx);
                    }))
                    .children(rows))
                    .vertical_scrollbar(&self.scroll),
            )
            .when(there < 1., |d| d.child(next_frame()))
            .into_any_element()
    }
}

/// Where the pane stands beside a diagram drawn at `of` in a view as large
/// as `room`: at its left where there is room, else at its right, else under
/// it, and over its foot where there is none there either.
fn beside(of: Bounds<Pixels>, room: Size<Pixels>) -> Point<Pixels> {
    const APART: f32 = 12.;
    const LEAST: f32 = 150.;
    let (w, gap, edge) = (px(WIDE), px(APART), px(8.));
    let top = of.top().max(edge);
    if of.left() - w - gap >= edge {
        return point(of.left() - w - gap, top);
    }
    if of.right() + gap + w <= room.width - edge {
        return point(of.right() + gap, top);
    }
    let x = of.left().max(edge).min((room.width - w - edge).max(edge));
    point(x, (of.bottom() + gap).min(room.height - px(LEAST) - edge).max(edge))
}

impl TextPane {
    /// The pane where it stands beside the diagram, for the view the diagram is drawn in: `of` and `room` are in its own points.
    pub fn placed(this: &Entity<TextPane>, of: Bounds<Pixels>, room: Size<Pixels>) -> Div {
        let at = beside(of, room);
        // No lower than the view: its lines give way, and are scrolled to.
        v_flex().absolute().left(at.x).top(at.y).max_h((room.height - at.y - px(8.)).max(px(100.))).child(this.clone())
    }
}
